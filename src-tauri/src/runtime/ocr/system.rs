use super::{
    layout,
    page::{self, Row},
    Choice, Recognition,
};
use anyhow::{bail, Context, Result};
use image::DynamicImage;
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Security::Cryptography::CryptographicBuffer,
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};

struct Apartment;
impl Apartment {
    fn open() -> Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

fn languages() -> Result<Vec<Choice>> {
    let installed = OcrEngine::AvailableRecognizerLanguages()?;
    let mut choices = Vec::new();
    for index in 0..installed.Size()? {
        let language = installed.GetAt(index)?;
        choices.push(Choice {
            tag: language.LanguageTag()?.to_string(),
            name: language.DisplayName()?.to_string(),
        });
    }
    if choices.is_empty() {
        bail!("未安装 OCR 语言，请在 Windows 语言设置中添加中文或其他语言的光学字符识别功能");
    }
    Ok(choices)
}

fn engine(choices: &[Choice], requested: Option<&str>) -> Result<OcrEngine> {
    let tag = match requested {
        Some(tag) if choices.iter().any(|c| c.tag == tag) => tag,
        Some(_) => bail!("所选 OCR 语言未安装"),
        None => match OcrEngine::TryCreateFromUserProfileLanguages() {
            Ok(engine) => return Ok(engine),
            Err(_) => &choices[0].tag,
        },
    };
    let language = Language::CreateLanguage(&tag.into())?;
    OcrEngine::TryCreateFromLanguage(&language).context("无法加载所选 OCR 语言")
}

fn bitmap(image: DynamicImage) -> Result<SoftwareBitmap> {
    let limit = OcrEngine::MaxImageDimension()?;
    let side = image.width().max(image.height());
    let image = if side > limit {
        image.thumbnail(limit, limit)
    } else if side <= (limit / 2).min(1200) {
        // 小截图先放大，让细笔画有足够的采样点。
        image.resize_exact(
            image.width() * 2,
            image.height() * 2,
            image::imageops::FilterType::CatmullRom,
        )
    } else {
        image
    };
    let (width, height) = (image.width(), image.height());
    let pixels = image.into_luma8();
    let buffer = CryptographicBuffer::CreateFromByteArray(pixels.as_raw())?;
    Ok(SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        width as i32,
        height as i32,
    )?)
}

pub(super) fn recognize(image: DynamicImage, requested: Option<&str>) -> Result<Recognition> {
    let _apartment = Apartment::open().context("无法初始化 Windows OCR")?;
    let languages = languages()?;
    let engine = engine(&languages, requested)?;
    let language = engine.RecognizerLanguage()?.LanguageTag()?.to_string();
    page::analyze(image, language.clone(), languages, |tile| {
        read(&engine, tile, &language)
    })
}

fn read(engine: &OcrEngine, image: DynamicImage, language: &str) -> Result<Vec<Row>> {
    let bitmap = bitmap(image).context("无法准备识别图片")?;
    let size = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
    let result = engine
        .RecognizeAsync(&bitmap)?
        .get()
        .context("Windows 文字识别失败")?;
    let lines = result.Lines()?;
    let mut rows = Vec::new();
    for index in 0..lines.Size()? {
        let line = lines.GetAt(index)?;
        let words = line.Words()?;
        let mut points = Vec::new();
        for i in 0..words.Size()? {
            let r = words.GetAt(i)?.BoundingRect()?;
            points.push((f64::from(r.X), f64::from(r.Y)));
            points.push((f64::from(r.X + r.Width), f64::from(r.Y + r.Height)));
        }
        rows.push(Row::new(
            layout::line(&line, language)?,
            points.into_iter(),
            size,
        ));
    }
    Ok(rows)
}
