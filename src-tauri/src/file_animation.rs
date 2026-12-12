mod metadata;
#[cfg(test)]
mod tests;

use crate::{local_preview_file, runtime::State, storage::Storage};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use tauri::{ipc::Response, WebviewWindow};

const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

pub(crate) fn bounded_gif(bytes: &[u8]) -> bool {
    bytes.len() as u64 <= MAX_FILE_BYTES && metadata::Format::Gif.is_bounded_animation(bytes)
}

struct Source {
    path: PathBuf,
    has_poster: bool,
    failed_preview: bool,
}

#[derive(serde::Serialize)]
pub(crate) struct Availability {
    animated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    poster: Option<Vec<u8>>,
}

fn source(storage: &Mutex<Storage>, id: &str) -> Option<Source> {
    let item = storage.lock().ok()?.preview_item(id).ok()?;
    if item.kind != "files"
        || item.sensitive
        || item
            .expires_at
            .is_some_and(|expiry| expiry <= crate::storage::unix_millis())
    {
        return None;
    }
    let [path] = item.files.as_slice() else {
        return None;
    };
    Some(Source {
        path: PathBuf::from(path),
        has_poster: item.thumbnail.is_some() || item.preview.is_some(),
        failed_preview: item.ocr_file && item.placeholder.is_some(),
    })
}

fn read_animation(path: &Path) -> Option<Vec<u8>> {
    let (mut file, size) = local_preview_file::open(path)?;
    if !(metadata::SIGNATURE_BYTES as u64..=MAX_FILE_BYTES).contains(&size) {
        return None;
    }
    let mut signature = [0; metadata::SIGNATURE_BYTES];
    file.read_exact(&mut signature).ok()?;
    let format = metadata::Format::from_signature(&signature)?;
    let mut bytes = Vec::with_capacity(size as usize);
    bytes.extend_from_slice(&signature);
    file.take(MAX_FILE_BYTES - signature.len() as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 != size || !format.is_bounded_animation(&bytes) {
        return None;
    }
    Some(bytes)
}

fn load<T>(
    storage: &Mutex<Storage>,
    id: &str,
    prepare: impl FnOnce(Vec<u8>, bool) -> T,
) -> Option<T> {
    let original = source(storage, id)?;
    let bytes = read_animation(&original.path)?;
    let result = prepare(bytes, original.has_poster);
    // 读取文件时不持有数据库锁，返回前复查记录的路径与可见状态。
    (source(storage, id)?.path == original.path).then_some(result)
}

fn availability(storage: &Mutex<Storage>, id: &str) -> Option<Availability> {
    let original = source(storage, id)?;
    if let Some(bytes) = read_animation(&original.path) {
        let poster = if original.has_poster {
            None
        } else {
            crate::thumbnail::animation_poster(&bytes)
        };
        return (source(storage, id)?.path == original.path).then_some(Availability {
            animated: true,
            poster,
        });
    }
    if original.has_poster || !original.failed_preview {
        return None;
    }
    // 旧记录可能只缓存了长图解码失败提示。按需重试，不改写历史。
    let poster = crate::thumbnail::recover_file_preview(&original.path)?;
    (source(storage, id)?.path == original.path).then_some(Availability {
        animated: false,
        poster: Some(poster),
    })
}

async fn for_window<T: Send + 'static>(
    window: WebviewWindow,
    state: Arc<State>,
    id: String,
    prepare: impl FnOnce(&Mutex<Storage>, &str) -> Option<T> + Send + 'static,
) -> Option<T> {
    if !matches!(window.label(), "main" | "preview") {
        return None;
    }
    tauri::async_runtime::spawn_blocking(move || prepare(&state.storage, &id))
        .await
        .ok()
        .flatten()
}

#[tauri::command]
pub(crate) async fn check_file_animation(
    id: String,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<Option<Availability>, String> {
    Ok(for_window(window, state.inner().clone(), id, availability).await)
}

#[tauri::command]
pub(crate) async fn load_file_animation(
    id: String,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
) -> Result<Response, &'static str> {
    for_window(window, state.inner().clone(), id, |storage, id| {
        load(storage, id, |bytes, _| bytes)
    })
    .await
    .map(Response::new)
    .ok_or("动图源文件已变化或无法播放")
}
