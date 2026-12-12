use super::{State, LISTENER};
#[cfg(not(feature = "paddle-ocr"))]
mod layout;
#[cfg(feature = "paddle-ocr")]
mod paddle;
mod page;
#[cfg(not(feature = "paddle-ocr"))]
mod system;
use crate::{
    clipboard,
    model::{image_priority, Clip},
    platform,
    storage::ListFilter,
    thumbnail,
};
use anyhow::{anyhow, bail, Context, Result};
use image::DynamicImage;
use serde::Serialize;
use std::sync::{atomic::Ordering, Arc, Mutex};
static RECOGNITION: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests;

#[derive(Debug, Serialize)]
struct Choice {
    tag: String,
    name: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct Recognition {
    text: String,
    preview: String,
    rows: Vec<page::Row>,
    language: String,
    languages: Vec<Choice>,
}

fn check_source(state: &State, id: &str, reveal: bool) -> Result<()> {
    let store = state.storage.lock().map_err(|_| anyhow!("存储不可用"))?;
    if !store.matches_record(id, &ListFilter::default())? {
        bail!("图片已删除或到期");
    }
    let item = store.preview_item(id)?;
    if item.kind != "image" && !item.ocr_file {
        bail!("请选择图片记录");
    }
    if item.sensitive && !reveal {
        bail!("请先解锁敏感图片");
    }
    Ok(())
}

fn source_image(clip: &Clip) -> Result<DynamicImage> {
    if let Some(drop) = clip.get("CF_HDROP") {
        let files = crate::model::decode_hdrop(drop).context("图片文件记录无效")?;
        let [path] = files.as_slice() else {
            bail!("请选择单张图片文件")
        };
        return thumbnail::ocr_file(std::path::Path::new(path));
    }
    image_priority()
        .into_iter()
        .find_map(|name| thumbnail::decode_format(name, clip.get(name)?))
        .context("图片无法解码或超过资源限制")
}

fn run(state: &State, id: &str, reveal: bool, language: Option<String>) -> Result<Recognition> {
    let _guard = RECOGNITION
        .try_lock()
        .map_err(|_| anyhow!("正在识别其他图片，请稍后再试"))?;
    check_source(state, id, reveal)?;
    let clip = state
        .storage
        .lock()
        .map_err(|_| anyhow!("存储不可用"))?
        .load_for_paste(id)?;
    let image = source_image(&clip)?;
    drop(clip);
    #[cfg(feature = "paddle-ocr")]
    let result = {
        if language.is_some() {
            bail!("此版本由 PaddleOCR 自动识别语言");
        }
        paddle::recognize(image)?
    };
    #[cfg(not(feature = "paddle-ocr"))]
    let result = system::recognize(image, language.as_deref())?;
    check_source(state, id, reveal)?;
    Ok(result)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Request {
    id: String,
    reveal: bool,
    language: Option<String>,
}

fn main_only(window: &tauri::WebviewWindow, state: &State) -> Result<(), String> {
    if window.label() != "main" || state.smoke {
        return Err("仅主窗口可以识别图片文字".into());
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn recognize_image(
    request: Request,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<Recognition, String> {
    main_only(&window, &state)?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        run(&state, &request.id, request.reveal, request.language)
    })
    .await
    .map_err(|_| "识别任务中断".to_string())?
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn copy_ocr_text(
    text: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<(), String> {
    main_only(&window, &state)?;
    if text.trim().is_empty() || text.contains('\0') || text.len() > crate::sensitive::SCAN_LIMIT {
        return Err("复制内容为空、包含无效字符或超过 64 KiB".into());
    }
    let clip = Clip::from_text(&text.replace("\r\n", "\n").replace('\n', "\r\n"));
    clipboard::write(
        platform::hwnd(LISTENER.load(Ordering::Acquire)),
        &clip,
        true,
    )
    .map_err(|error| error.to_string())
}
