use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::fs;

const WEBP: &str = "UklGRogAAABXRUJQVlA4WAoAAAACAAAAHwAAHwAAQU5JTQYAAAAAAAAAAABBTk1GKgAAAAAAAAAAAB8AAB8AACwBAAJWUDhMEQAAAC8fwAcAB1CQQhek/4GI6H8AAEFOTUYqAAAAAAAAAAAAHwAAHwAALAEAAFZQOEwRAAAALx/ABwAHUJiCFLr/gYjofwAA";

fn gif(width: u16, height: u16, frames: usize, delay: u16) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder =
        gif::Encoder::new(&mut bytes, width, height, &[200, 0, 0, 0, 0, 200]).unwrap();
    for frame in 0..frames {
        encoder
            .write_frame(&gif::Frame {
                width: 1,
                height: 1,
                delay,
                buffer: vec![(frame % 2) as u8].into(),
                ..Default::default()
            })
            .unwrap();
    }
    drop(encoder);
    bytes
}

fn file_record(paths: &[&Path]) -> crate::model::Clip {
    let paths: Vec<_> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    crate::model::Clip {
        formats: vec![crate::model::FormatData {
            name: "CF_HDROP".into(),
            bytes: crate::model::encode_hdrop(&paths),
        }],
    }
}

#[test]
fn mixed_html_keeps_bounded_gif_frames_and_reverts_to_still_when_over_budget() {
    let image = format!(
        "<img src='data:image/gif;base64,{}'>",
        STANDARD.encode(gif(24, 24, 3, 10))
    );
    let html = format!("前{image}中{image}后{image}");
    let record = crate::model::Clip {
        formats: vec![crate::model::FormatData {
            name: "HTML Format".into(),
            bytes: html.into_bytes(),
        }],
    };
    let mut preview = crate::rich_preview::from_clip(&record).unwrap();
    preview.resolve_images();
    let sources: Vec<_> = preview
        .blocks
        .iter()
        .filter_map(|block| match block {
            crate::rich_preview::Block::Image { src, .. } => src.as_ref(),
            _ => None,
        })
        .collect();
    assert_eq!(sources.len(), 3);
    for src in &sources[..2] {
        let bytes = STANDARD
            .decode(src.strip_prefix("data:image/gif;base64,").unwrap())
            .unwrap();
        assert!(bounded_gif(&bytes));
        let mut decoder = gif::Decoder::new(&bytes[..]).unwrap();
        for _ in 0..3 {
            assert_eq!(decoder.read_next_frame().unwrap().unwrap().delay, 10);
        }
    }
    assert!(!sources[2].starts_with("data:image/gif"));
}

struct Fixture(PathBuf);
impl Fixture {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("clipraft-u9-{name}-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn detection_uses_signatures_and_accepts_both_animated_formats() {
    let fixture = Fixture::new("formats");
    let gif_path = fixture.0.join("测试名称.jpg");
    let webp_path = fixture.0.join("sample");
    let original_gif = gif(2, 2, 2, 10);
    let original_webp = STANDARD.decode(WEBP).unwrap();
    fs::write(&gif_path, &original_gif).unwrap();
    fs::write(&webp_path, &original_webp).unwrap();
    assert_eq!(read_animation(&gif_path).unwrap(), original_gif);
    assert_eq!(read_animation(&webp_path).unwrap(), original_webp);
    let poster = crate::thumbnail::animation_poster(&original_webp).unwrap();
    assert!(matches!(
        crate::thumbnail::preview_mime(&poster),
        Some("image/png" | "image/jpeg")
    ));
}

#[test]
fn still_frames_truncation_and_resource_excess_are_rejected() {
    let fixture = Fixture::new("limits");
    let path = fixture.0.join("test.gif");
    for bytes in [
        gif(2, 2, 1, 10),
        gif(2, 2, 2, 3001),
        gif(2, 2, 241, 1),
        gif(2048, 2048, 2, 10),
        gif(1024, 1024, 65, 10),
    ] {
        fs::write(&path, bytes).unwrap();
        assert!(read_animation(&path).is_none());
    }
    let mut incomplete = gif(2, 2, 2, 10);
    incomplete.truncate(incomplete.len() - 5);
    fs::write(&path, incomplete).unwrap();
    assert!(read_animation(&path).is_none());
    let oversize = fs::OpenOptions::new().write(true).open(&path).unwrap();
    oversize.set_len(MAX_FILE_BYTES + 1).unwrap();
    drop(oversize);
    assert!(read_animation(&path).is_none());
    let mut webp = STANDARD.decode(WEBP).unwrap();
    webp.pop();
    fs::write(&path, &webp).unwrap();
    assert!(read_animation(&path).is_none());
    let declared_size = (webp.len() as u32 - 8).to_le_bytes();
    webp[4..8].copy_from_slice(&declared_size);
    fs::write(&path, &webp).unwrap();
    assert!(read_animation(&path).is_none());
    let mut webp = STANDARD.decode(WEBP).unwrap();
    let second_frame = webp.windows(4).rposition(|tag| tag == b"ANMF").unwrap();
    webp[second_frame + 14] = 255;
    fs::write(&path, &webp).unwrap();
    assert!(read_animation(&path).is_none());
}

#[test]
fn stale_placeholder_recovers_a_local_poster_without_playback() {
    let fixture = Fixture::new("old-preview");
    let path = fixture.0.join("long.png");
    fs::write(&path, b"invalid").unwrap();
    let storage = Mutex::new(Storage::open(&fixture.0, &[5; 32]).unwrap());
    let clip = file_record(&[&path]);
    storage.lock().unwrap().save(&clip).unwrap();
    assert!(availability(&storage, &clip.hash()).is_none());
    image::RgbImage::new(24, 19336).save(&path).unwrap();
    let still = availability(&storage, &clip.hash()).unwrap();
    assert!(!still.animated && still.poster.is_some());
    storage
        .lock()
        .unwrap()
        .set_sensitive(&[clip.hash()], true, 0)
        .unwrap();
    assert!(availability(&storage, &clip.hash()).is_none());
}

#[test]
fn record_lookup_denies_sensitive_multifile_and_missing_sources() {
    let fixture = Fixture::new("records");
    let path = fixture.0.join("source.gif");
    fs::write(&path, gif(2, 2, 2, 10)).unwrap();
    let storage = Mutex::new(Storage::open(&fixture.0, &[5; 32]).unwrap());
    let single = file_record(&[&path]);
    let multi = file_record(&[&path, &fixture.0.join("other.gif")]);
    storage.lock().unwrap().save(&single).unwrap();
    storage.lock().unwrap().save(&multi).unwrap();
    assert!(load(&storage, &single.hash(), |_, _| ()).is_some());
    assert!(load(&storage, &multi.hash(), |_, _| ()).is_none());
    let extless_path = fixture.0.join("extensionless");
    fs::copy(&path, &extless_path).unwrap();
    let extless = file_record(&[&extless_path]);
    storage.lock().unwrap().save(&extless).unwrap();
    assert_eq!(
        load(&storage, &extless.hash(), |_, has_poster| has_poster),
        Some(false)
    );
    fs::remove_file(&path).unwrap();
    assert!(load(&storage, &single.hash(), |_, _| ()).is_none());
    fs::write(&path, gif(2, 2, 2, 10)).unwrap();
    storage
        .lock()
        .unwrap()
        .set_sensitive(&[single.hash()], true, 60)
        .unwrap();
    assert!(load(&storage, &single.hash(), |_, _| ()).is_none());
}

#[test]
fn special_and_nonlocal_sources_are_rejected() {
    for path in [
        r"\\server\share\source.gif",
        r"C:\images\source.gif:stream",
        r"C:\images\..\source.gif",
        r"C:source.gif",
    ] {
        assert!(local_preview_file::check_path(Path::new(path)).is_err());
    }
}
