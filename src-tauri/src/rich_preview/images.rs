use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    fs,
    io::{Cursor, Read},
    path::PathBuf,
};
const MAX_FILE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_TOTAL_READ: u64 = 40 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_TOTAL_PIXELS: u64 = 32 * 1024 * 1024;
const MAX_TOTAL_PREVIEW: usize = 4 * 1024 * 1024;
const MAX_SIDE: u32 = 8192;
const MAX_ANIMATIONS: usize = 2;
#[derive(Default)]
pub(super) struct Budget {
    read: u64,
    pixels: u64,
    output: usize,
    animations: usize,
}
pub(super) fn load(source: &str, budget: &mut Budget) -> Result<String, &'static str> {
    let bytes = read_source(source, budget)?;
    let (width, height) = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(|_| "图片格式无法识别")?
        .into_dimensions()
        .map_err(|_| "图片无法解码")?;
    let pixels = u64::from(width) * u64::from(height);
    if width > MAX_SIDE
        || height > MAX_SIDE
        || pixels > MAX_IMAGE_PIXELS
        || budget.pixels + pixels > MAX_TOTAL_PIXELS
    {
        return Err("图片超过预览解码限制");
    }
    budget.pixels += pixels;
    if let Some(animation) = animation_preview(&bytes, budget) {
        return Ok(animation);
    }
    let preview = crate::thumbnail::rich_image(&bytes).ok_or("图片无法解码或生成预览")?;
    if budget.output + preview.len() > MAX_TOTAL_PREVIEW {
        return Err("图文图片总量超过预览限制");
    }
    budget.output += preview.len();
    let mime = crate::thumbnail::preview_mime(&preview).ok_or("图片预览格式无法识别")?;
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(preview)))
}

fn animation_preview(bytes: &[u8], budget: &mut Budget) -> Option<String> {
    if !bytes.starts_with(b"GIF8")
        || budget.animations >= MAX_ANIMATIONS
        || !crate::file_animation::bounded_gif(bytes)
    {
        return None;
    }
    // 混排只传重新编码的帧，丢弃原注释及应用扩展。超出总量时沿用静态预览。
    let mut options = gif::DecodeOptions::new();
    options.check_frame_consistency(true);
    let mut decoder = options.read_info(bytes).ok()?;
    let mut output = Vec::new();
    let palette = decoder.global_palette().unwrap_or_default();
    let mut encoder =
        gif::Encoder::new(&mut output, decoder.width(), decoder.height(), palette).ok()?;
    encoder.set_repeat(decoder.repeat()).ok()?;
    while let Some(frame) = decoder.read_next_frame().ok()? {
        encoder.write_frame(frame).ok()?;
        if budget.output + encoder.get_ref().len() >= MAX_TOTAL_PREVIEW {
            return None;
        }
    }
    encoder.into_inner().ok()?;
    budget.animations += 1;
    budget.output += output.len();
    Some(format!("data:image/gif;base64,{}", STANDARD.encode(output)))
}
fn read_source(source: &str, budget: &mut Budget) -> Result<Vec<u8>, &'static str> {
    let url = tauri::Url::parse(source).map_err(|_| "图片地址不受支持，未读取资源")?;
    let bytes = match url.scheme() {
        "file" => read_local(&url, budget)?,
        "data" => read_embedded(source, budget)?,
        "http" | "https" => return Err("外部图片未加载（预览不联网）"),
        _ => return Err("图片地址不受支持，未读取资源"),
    };
    budget.read += bytes.len() as u64;
    Ok(bytes)
}
fn local_path(url: &tauri::Url) -> Result<PathBuf, &'static str> {
    if url.host_str().is_some() || url.query().is_some() || url.fragment().is_some() {
        return Err("不读取网络或特殊文件地址");
    }
    let path = url.to_file_path().map_err(|()| "本地图片路径无效")?;
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if !matches!(
        extension.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "bmp" | "webp"
    ) {
        return Err("仅预览受支持的本地图片文件");
    }
    crate::local_preview_file::check_path(&path)?;
    Ok(path)
}
fn read_local(url: &tauri::Url, budget: &Budget) -> Result<Vec<u8>, &'static str> {
    let path = local_path(url)?;
    let file = fs::File::open(path).map_err(|_| "原图片已失效或无读取权限")?;
    let metadata = file.metadata().map_err(|_| "无法读取图片文件信息")?;
    if !metadata.is_file() {
        return Err("图片路径不是普通文件");
    }
    if metadata.len() > MAX_FILE_BYTES || budget.read + metadata.len() > MAX_TOTAL_READ {
        return Err("图片文件超过预览读取限制");
    }
    let remaining = MAX_FILE_BYTES.min(MAX_TOTAL_READ.saturating_sub(budget.read));
    let mut bytes = Vec::new();
    file.take(remaining + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "图片读取失败")?;
    if bytes.len() as u64 > remaining {
        return Err("图片文件超过预览读取限制");
    }
    Ok(bytes)
}
fn read_embedded(source: &str, budget: &Budget) -> Result<Vec<u8>, &'static str> {
    let (header, payload) = source.split_once(',').ok_or("内嵌图片数据无效")?;
    if !matches!(
        header,
        "data:image/png;base64"
            | "data:image/jpeg;base64"
            | "data:image/gif;base64"
            | "data:image/webp;base64"
            | "data:image/bmp;base64"
    ) {
        return Err("内嵌图片格式不受支持");
    }
    let remaining = MAX_FILE_BYTES.min(MAX_TOTAL_READ.saturating_sub(budget.read));
    if payload.len() as u64 > remaining.saturating_mul(4) / 3 + 4 {
        return Err("内嵌图片超过预览限制");
    }
    let bytes = STANDARD.decode(payload).map_err(|_| "内嵌图片数据无效")?;
    if bytes.len() as u64 > remaining {
        return Err("内嵌图片超过预览限制");
    }
    Ok(bytes)
}
