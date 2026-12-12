use super::{Choice, Recognition};
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{codecs::jpeg::JpegEncoder, DynamicImage};
use serde::Serialize;

const TILE: u32 = 1408;
const MARGIN: u32 = 96;
const MAX_TILES: u32 = 24;

#[derive(Debug, Serialize)]
pub(super) struct Row {
    pub text: String,
    pub bounds: [f64; 4],
}

impl Row {
    pub fn new(text: String, points: impl Iterator<Item = (f64, f64)>, size: (u32, u32)) -> Self {
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        let bounds = points.fold([1., 1., 0., 0.], |b: [f64; 4], (x, y)| {
            let (x, y) = ((x / w).clamp(0., 1.), (y / h).clamp(0., 1.));
            [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
        });
        Self { text, bounds }
    }
    fn position(mut self, top: u32, height: u32, total: u32, start: u32) -> Option<Self> {
        let [left, y, right, bottom] = self.bounds;
        if self.text.trim().is_empty() || left >= right || y >= bottom {
            return None;
        }
        let offset = |v: f64| f64::from(top) + v * f64::from(height);
        let center = offset((bottom + y) / 2.);
        // 相邻分段共享边缘，按文字中心归属保留一次。
        if total > TILE + 2 * MARGIN
            && !(f64::from(start)..f64::from(start + TILE)).contains(&center)
        {
            return None;
        }
        self.bounds = [
            left,
            offset(y) / f64::from(total),
            right,
            offset(bottom) / f64::from(total),
        ];
        Some(self)
    }
}

// 原图与识别预览统一在白底上合成透明像素。
fn opaque(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return image;
    }
    let mut pixels = image.into_rgba8();
    for pixel in pixels.pixels_mut() {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = (255 - (255 - u16::from(*channel)) * alpha / 255) as u8;
        }
        pixel[3] = 255;
    }
    DynamicImage::ImageRgba8(pixels)
}

fn preview(image: &DynamicImage) -> Result<String> {
    const PREVIEW_PIXELS: f64 = 8_000_000.;
    let (width, height) = (f64::from(image.width()), f64::from(image.height()));
    let scale = (PREVIEW_PIXELS / (width * height))
        .sqrt()
        .min(16000. / width.max(height))
        .min(1.);
    let rgb = if scale < 1. {
        image
            .thumbnail(
                (width * scale).max(1.) as u32,
                (height * scale).max(1.) as u32,
            )
            .into_rgb8()
    } else {
        image.to_rgb8()
    };
    let mut encoded = Vec::new();
    JpegEncoder::new_with_quality(&mut encoded, 90).encode_image(&rgb)?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        STANDARD.encode(encoded)
    ))
}

pub(super) fn analyze(
    image: DynamicImage,
    language: String,
    languages: Vec<Choice>,
    mut read: impl FnMut(DynamicImage) -> Result<Vec<Row>>,
) -> Result<Recognition> {
    let image = opaque(image);
    let (width, height) = (image.width(), image.height());
    let preview = preview(&image)?;
    let rows = if height > TILE + 2 * MARGIN && height > width * 2 {
        let mut rows = Vec::new();
        ensure!(height.div_ceil(TILE) <= MAX_TILES, "图片过长，请分段识别");
        for start in (0..height).step_by(TILE as usize) {
            let top = start.saturating_sub(MARGIN);
            let h = (start + TILE + MARGIN).min(height) - top;
            let tile = image.crop_imm(0, top, width, h);
            rows.extend(
                read(tile)?
                    .into_iter()
                    .filter_map(|r| r.position(top, h, height, start)),
            );
        }
        rows
    } else {
        read(image)?
            .into_iter()
            .filter_map(|r| r.position(0, 1, 1, 0))
            .collect()
    };
    let text = rows
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Recognition {
        text,
        language,
        languages,
        rows,
        preview,
    })
}

#[test]
fn overlapping_tiles_keep_each_line_once() {
    let row = |y: f64| {
        Row::new(
            "文字".into(),
            [(10., y), (110., y + 16.)].into_iter(),
            (120, 1504),
        )
    };
    assert!(row(1402.).position(0, 1504, 3000, 0).is_none());
    let line = row(90.).position(TILE - MARGIN, 1504, 3000, TILE).unwrap();
    assert!((line.bounds[1] - 1402. / 3000.).abs() < 0.00001);
}
