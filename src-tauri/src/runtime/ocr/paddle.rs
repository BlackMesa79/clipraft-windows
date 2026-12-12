use super::{
    page::{self, Row},
    Recognition,
};
use anyhow::{bail, Context, Result};
use image::DynamicImage;
use pure_onnx_ocr::{OcrEngine, OcrEngineBuilder};
use serde::Deserialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const MODELS: &str = include_str!("../../../ocr-models.json");
const MAX_MODEL_BYTES: u64 = 24 * 1024 * 1024;
const MAX_SIDE: u32 = 1600;
const MIN_CONFIDENCE: f32 = 0.5;

#[derive(Deserialize)]
struct Assets {
    onnx: String,
    yml: String,
}
#[derive(Deserialize)]
struct Manifest {
    small_det: Assets,
    small_rec: Assets,
}

fn model_root() -> Result<PathBuf> {
    if cfg!(any(test, debug_assertions)) {
        return Ok(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.tools/ocr"));
    }
    let exe = std::env::current_exe()?;
    Ok(exe.parent().context("无法定位程序目录")?.join("ocr"))
}

fn verified(path: &Path, expected: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .context("未找到 PaddleOCR 模型，请将 ocr 目录与程序一起解压")?
        .take(MAX_MODEL_BYTES)
        .read_to_end(&mut bytes)?;
    if crate::model::digest(&bytes) != expected {
        bail!("PaddleOCR 模型校验失败，请重新解压对应版本的 ocr 目录");
    }
    Ok(bytes)
}

fn assets(root: &Path, hashes: &Assets) -> Result<(Vec<u8>, String)> {
    let model = verified(&root.join("inference.onnx"), &hashes.onnx)?;
    let config = verified(&root.join("inference.yml"), &hashes.yml)?;
    Ok((model, String::from_utf8(config)?))
}

fn load() -> Result<OcrEngine> {
    let manifest: Manifest = serde_json::from_str(MODELS)?;
    let root = model_root()?;
    let (det, det_config) = assets(&root.join("small_det"), &manifest.small_det)?;
    let (rec, rec_config) = assets(&root.join("small_rec"), &manifest.small_rec)?;
    OcrEngineBuilder::new()
        .det_model_bytes(det)
        .det_config_yaml(det_config)
        .rec_model_bytes(rec)
        .rec_config_yaml(rec_config)
        .det_limit_side_len(MAX_SIDE)
        .inference_threads(1)
        .plan_cache_capacity(1, 3)
        .build()
        .context("无法初始化 PaddleOCR 模型")
}

fn prepare(image: DynamicImage) -> DynamicImage {
    // 检测器自身会缩放，但识别阶段从输入图像裁剪，需同时约束原图开销。
    const MAX_SOURCE_SIDE: u32 = 4096;
    if image.width().max(image.height()) > MAX_SOURCE_SIDE {
        image.thumbnail(MAX_SOURCE_SIDE, MAX_SOURCE_SIDE)
    } else {
        image
    }
}

fn separate_time(text: &str) -> Result<String> {
    // 只分开粘连的时区和两位小时，保留原有标点、数字及带分钟的偏移量。
    let joined = regex::Regex::new(
        r"((?:UTC|GMT)[+＋−-](?:1[0-4]|0?[0-9]))((?:[01][0-9]|2[0-3])[:：][0-5][0-9])",
    )?;
    Ok(joined.replace_all(text, "$1 $2").into_owned())
}

pub(super) fn recognize(image: DynamicImage) -> Result<Recognition> {
    let engine = load()?;
    page::analyze(image, String::new(), Vec::new(), |tile| {
        read(&engine, prepare(tile))
    })
}

fn read(engine: &OcrEngine, image: DynamicImage) -> Result<Vec<Row>> {
    let results = engine
        .run_from_image(&image)
        .context("PaddleOCR 识别失败")?;
    let mut rows = Vec::new();
    for line in results
        .into_iter()
        .filter(|r| r.confidence >= MIN_CONFIDENCE)
    {
        let points = line.bounding_box.exterior().0.iter().map(|p| (p.x, p.y));
        rows.push(Row::new(
            separate_time(line.text.trim())?,
            points,
            (image.width(), image.height()),
        ));
    }
    Ok(rows)
}

#[cfg(test)]
#[test]
fn preserves_time_offsets_and_existing_spaces() {
    assert_eq!(
        separate_time("GMT+806:12到期 UTC-1123:45 GMT+08:00 09:00 UTC+8 11:10").unwrap(),
        "GMT+8 06:12到期 UTC-11 23:45 GMT+08:00 09:00 UTC+8 11:10"
    );
}
