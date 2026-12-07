use std::io::Cursor;

pub(super) const SIGNATURE_BYTES: usize = 12;
const MAX_SIDE: u32 = 4096;
const MAX_CANVAS_PIXELS: u64 = 2 * 1024 * 1024;
const MAX_CYCLE_PIXELS: u64 = 64 * 1024 * 1024;
const MAX_FRAMES: u32 = 240;
const MAX_DURATION_MS: u64 = 60_000;

pub(super) enum Format {
    Gif,
    Webp,
}

impl Format {
    pub(super) fn from_signature(bytes: &[u8; SIGNATURE_BYTES]) -> Option<Self> {
        match bytes {
            [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some(Self::Gif),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => Some(Self::Webp),
            _ => None,
        }
    }

    pub(super) fn is_bounded_animation(&self, bytes: &[u8]) -> bool {
        match self {
            Self::Gif => check_gif(bytes),
            Self::Webp => check_webp(bytes),
        }
        .is_some()
    }
}

fn canvas_pixels(width: u32, height: u32) -> Option<u64> {
    let pixels = u64::from(width) * u64::from(height);
    (width <= MAX_SIDE && height <= MAX_SIDE && (1..=MAX_CANVAS_PIXELS).contains(&pixels))
        .then_some(pixels)
}

fn within_cycle(pixels: u64, frames: u32, duration_ms: u64) -> bool {
    frames <= MAX_FRAMES
        && pixels * u64::from(frames) <= MAX_CYCLE_PIXELS
        && duration_ms <= MAX_DURATION_MS
}

fn check_gif(bytes: &[u8]) -> Option<()> {
    let mut options = gif::DecodeOptions::new();
    options.check_frame_consistency(true);
    options.skip_frame_decoding(true);
    let mut decoder = options.read_info(bytes).ok()?;
    let pixels = canvas_pixels(decoder.width().into(), decoder.height().into())?;
    let mut frames = 0;
    let mut duration_ms = 0;
    while let Some(frame) = decoder.next_frame_info().ok()? {
        frames += 1;
        duration_ms += u64::from(frame.delay) * 10;
        if !within_cycle(pixels, frames, duration_ms) || frame.width == 0 || frame.height == 0 {
            return None;
        }
    }
    (frames > 1).then_some(())
}

fn check_webp(bytes: &[u8]) -> Option<()> {
    let body_size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    if u64::from(body_size) + 8 != bytes.len() as u64 {
        return None;
    }
    let decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let pixels = canvas_pixels(width, height)?;
    let frames = decoder.num_frames();
    if !decoder.is_animated()
        || frames <= 1
        || !within_cycle(pixels, frames, decoder.loop_duration())
    {
        return None;
    }
    check_webp_chunk_bounds(bytes.get(SIGNATURE_BYTES..)?, width, height)
}

fn check_webp_chunk_bounds(mut chunks: &[u8], width: u32, height: u32) -> Option<()> {
    // 元数据解码器只汇总帧数和时长，另外验证所有分块长度及每帧画面边界。
    while !chunks.is_empty() {
        let tag = chunks.get(..4)?;
        let size = u32::from_le_bytes(chunks.get(4..8)?.try_into().ok()?) as usize;
        let (chunk, rest) = chunks.get(8..)?.split_at_checked(size)?;
        if tag == b"ANMF" && !webp_frame_fits(chunk, width, height)? {
            return None;
        }
        chunks = rest.get(size % 2..)?;
    }
    Some(())
}

fn webp_frame_fits(chunk: &[u8], width: u32, height: u32) -> Option<bool> {
    let [x, y, frame_width, frame_height] = chunk.get(..12)?.as_chunks::<3>().0 else {
        return None;
    };
    let number = |[a, b, c]: [u8; 3]| u32::from_le_bytes([a, b, c, 0]);
    Some(
        2 * number(*x) + 1 + number(*frame_width) <= width
            && 2 * number(*y) + 1 + number(*frame_height) <= height,
    )
}
