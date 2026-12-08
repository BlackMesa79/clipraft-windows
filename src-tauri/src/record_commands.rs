use crate::{
    owner_flush,
    runtime::{self, State},
    storage::record_editor::{Draft, Mode, Outcome, Permit, TextEdit},
};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::{AppHandle, Manager, WebviewWindow};

#[derive(Default)]
pub(crate) struct EditorSession(Mutex<HashMap<String, Permit>>);

impl EditorSession {
    fn issue(&self, permit: Permit) -> Result<String> {
        let mut nonce = [0u8; 32];
        getrandom::fill(&mut nonce).map_err(|_| anyhow!("系统随机数不可用"))?;
        let token = crate::model::digest(&nonce);
        self.0
            .lock()
            .map_err(|_| anyhow!("编辑会话不可用"))?
            .insert(token.clone(), permit);
        Ok(token)
    }

    fn permit(&self, token: &str) -> Result<Permit> {
        let session = self.0.lock().map_err(|_| anyhow!("编辑会话不可用"))?;
        session
            .get(token)
            .cloned()
            .ok_or_else(|| anyhow!("编辑会话已失效，请重新打开编辑器"))
    }

    fn close(&self, token: &str) -> Result<()> {
        self.0
            .lock()
            .map_err(|_| anyhow!("编辑会话不可用"))?
            .remove(token);
        Ok(())
    }
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum EditorResponse {
    Locked,
    Ready {
        token: String,
        #[serde(flatten)]
        draft: Draft,
    },
}

#[derive(Deserialize)]
pub(crate) struct OpenRequest {
    id: String,
    mode: Mode,
    reveal: bool,
}

#[derive(Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub(crate) enum Request {
    Create {
        text: String,
    },
    Text {
        token: String,
        text: String,
        confirm_plain: bool,
    },
    Note {
        token: String,
        text: String,
    },
}

fn main_only(window: &WebviewWindow, state: &State) -> Result<(), String> {
    if window.label() != "main" || state.smoke {
        return Err("此窗口不能操作记录编辑器".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn open_record_editor(
    request: OpenRequest,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<EditorResponse, String> {
    main_only(&window, &state)?;
    let state = state.inner().clone();
    run_editor_task(move || {
        let store = state.storage.lock().map_err(|_| anyhow!("存储不可用"))?;
        let Some((permit, draft)) =
            store.editor_draft(&request.id, request.mode, request.reveal)?
        else {
            return Ok(EditorResponse::Locked);
        };
        Ok(EditorResponse::Ready {
            token: state.editor.issue(permit)?,
            draft,
        })
    })
    .await
}

#[tauri::command]
pub(crate) fn close_record_editor(
    token: String,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<(), String> {
    main_only(&window, &state)?;
    state
        .editor
        .close(&token)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn preview_record_note(
    id: String,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<Option<String>, String> {
    main_only(&window, &state)?;
    let state = state.inner().clone();
    run_editor_task(move || {
        state
            .storage
            .lock()
            .map_err(|_| anyhow!("存储不可用"))?
            .visible_record_note(&id)
    })
    .await
}

#[tauri::command]
pub(crate) async fn record_matches_filter(
    id: String,
    filter: crate::storage::ListFilter,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<bool, String> {
    main_only(&window, &state)?;
    let state = state.inner().clone();
    run_editor_task(move || {
        state
            .storage
            .lock()
            .map_err(|_| anyhow!("存储不可用"))?
            .matches_record(&id, &filter)
    })
    .await
}

#[tauri::command]
pub(crate) async fn save_record(
    request: Request,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<Outcome, String> {
    main_only(&window, &state)?;
    let app = window.app_handle().clone();
    let state = state.inner().clone();
    run_editor_task(move || save(&app, &state, request)).await
}

async fn run_editor_task<T: Send + 'static>(
    task: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || task().map_err(|error| error.to_string()))
        .await
        .map_err(|_| "记录任务失败".to_string())?
}

fn save(app: &AppHandle, state: &State, request: Request) -> Result<Outcome> {
    let _change = runtime::history_gate::begin(state)?;
    let create = matches!(request, Request::Create { .. });
    let mut outcome = write_record(state, request)?;
    if let Outcome::Saved { warning, .. } = &mut outcome {
        if create && runtime::maintain_manual_history(state).is_err() {
            append_warning(warning, "记录已保存，历史保留策略暂未执行。");
        }
        if runtime::refresh(app, state).is_err() {
            append_warning(warning, "记录已保存，刷新失败，请重试刷新。");
        }
    }
    Ok(outcome)
}

fn append_warning(warning: &mut Option<String>, message: &str) {
    crate::diag::write(message.to_owned());
    warning.get_or_insert_with(String::new).push_str(message);
}

fn write_record(state: &State, request: Request) -> Result<Outcome> {
    let _paste = state
        .paste_edit
        .lock()
        .map_err(|_| anyhow!("粘贴状态不可用"))?;
    let mut context = state
        .capture_context
        .lock()
        .map_err(|_| anyhow!("采集上下文不可用"))?;
    let mut store = state.storage.lock().map_err(|_| anyhow!("存储不可用"))?;
    let outcome = match request {
        Request::Create { text } => store.create_record(&text)?,
        Request::Text {
            token,
            text,
            confirm_plain,
        } => {
            let permit = state.editor.permit(&token)?;
            store.edit_record(TextEdit {
                permit: &permit,
                text: &text,
                confirm_plain,
            })?
        }
        Request::Note { token, text } => {
            store.edit_record_note(&state.editor.permit(&token)?, &text)?
        }
    };
    if let Outcome::Saved {
        replaced: Some(id), ..
    } = &outcome
    {
        owner_flush::invalidate_deleted(&mut context, std::slice::from_ref(id));
        runtime::new_paste_intent();
    }
    Ok(outcome)
}
