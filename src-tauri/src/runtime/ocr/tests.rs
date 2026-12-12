use super::*;
use crate::runtime::test_support::Fixture;

static ENGINE_TEST: Mutex<()> = Mutex::new(());

#[test]
#[ignore = "设置 CLIPRAFT_OCR_LONG_IMAGE 指向本地长图，只检查尺寸与框位置"]
fn long_file_preview_and_ocr() {
    let path = std::env::var("CLIPRAFT_OCR_LONG_IMAGE").unwrap();
    let clip = file_record(&[path]);
    assert!(thumbnail::generate(&clip).large_png.is_some());
    let image = source_image(&clip).unwrap();
    assert!(image.height() > 16384);
    #[cfg(feature = "paddle-ocr")]
    let result = paddle::recognize(image).unwrap();
    #[cfg(not(feature = "paddle-ocr"))]
    let result = system::recognize(image, None).unwrap();
    println!("rows={}", result.rows.len());
    assert!(result
        .rows
        .iter()
        .all(|r| r.bounds.iter().all(|v| (0.0..=1.0).contains(v))));
}

fn file_record(paths: &[String]) -> Clip {
    Clip {
        formats: vec![crate::model::FormatData {
            name: "CF_HDROP".into(),
            bytes: crate::model::encode_hdrop(paths),
        }],
    }
}

#[test]
fn file_source_checks_path_type_count_and_privacy() {
    let fixture = Fixture::new("ocr-file");
    let state = fixture.state();
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".test-data")
        .join(format!("ocr-{}.PNG", std::process::id()));
    image::RgbImage::new(64, 32).save(&path).unwrap();
    let name = path.to_str().unwrap().to_owned();
    let record = file_record(std::slice::from_ref(&name));
    let id = record.hash();
    {
        let mut store = state.storage.lock().unwrap();
        store.save(&record).unwrap();
        assert!(store.preview_item(&id).unwrap().ocr_file);
        store
            .set_sensitive(std::slice::from_ref(&id), true, 0)
            .unwrap();
        let masked = store.preview_item(&id).unwrap();
        assert!(masked.ocr_file && masked.files.is_empty());
    }
    assert!(check_source(&state, &id, false).is_err());
    check_source(&state, &id, true).unwrap();
    assert_eq!(source_image(&record).unwrap().width(), 64);
    assert!(source_image(&file_record(&[name.clone(), name])).is_err());
    assert!(source_image(&file_record(&["C:/test.txt".into()])).is_err());
    assert!(source_image(&file_record(&["//invalid/share/a.png".into()])).is_err());
    std::fs::remove_file(path).unwrap();
    assert!(source_image(&record).is_err());
}

#[test]
fn no_engine_override() {
    let request = serde_json::json!({"id":"test","reveal":false,"engine":"windows"});
    assert!(serde_json::from_value::<Request>(request).is_err());
}

#[cfg(feature = "paddle-ocr")]
#[test]
#[ignore = "需要准备本地 PP-OCRv6 模型与中英文合成图"]
fn paddle_recognizes_file_and_history_image() {
    let _guard = ENGINE_TEST.lock().unwrap();
    let fixture = Fixture::new("paddle-file");
    let state = fixture.state();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join(".tools/paddle-check");
    let path = root.join("mixed.png");
    let file = file_record(&[path.to_str().unwrap().to_owned()]);
    let image = Clip {
        formats: vec![crate::model::FormatData {
            name: "PNG".into(),
            bytes: std::fs::read(&path).unwrap(),
        }],
    };
    for clip in [file, image] {
        state.storage.lock().unwrap().save(&clip).unwrap();
        let start = std::time::Instant::now();
        let output = run(&state, &clip.hash(), false, None).unwrap();
        println!("{} {:?} {:?}", clip.kind(), start.elapsed(), output.text);
        assert!(output.text.contains("图片文字") && output.text.contains("ClipRaft"));
        assert!(output.text.contains("GMT+8 06:12"));
        assert!(output.preview.starts_with("data:image/jpeg;"));
        assert_eq!(output.rows.len(), 3);
    }
}

#[test]
fn rejects_missing_and_non_image_records() {
    let fixture = Fixture::new("ocr-source");
    let state = fixture.state();
    let clip = Clip::from_text("test");
    assert!(check_source(&state, &clip.hash(), false).is_err());
    state.storage.lock().unwrap().save(&clip).unwrap();
    assert!(check_source(&state, &clip.hash(), true).is_err());
}

#[cfg(not(feature = "paddle-ocr"))]
#[test]
#[ignore = "需要 Windows OCR 语言包与本地合成图片"]
fn installed_engine_reads_synthetic_text() {
    let _guard = ENGINE_TEST.lock().unwrap();
    let fixture = Fixture::new("ocr-installed");
    let state = fixture.state();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.tools/o1-check");
    for (language, expected) in [("en-US", "CLIPRAFT"), ("zh-Hans-CN", "图片文字")] {
        let clip = Clip {
            formats: vec![crate::model::FormatData {
                name: "PNG".into(),
                bytes: std::fs::read(root.join(format!("{language}.png"))).unwrap(),
            }],
        };
        let id = clip.hash();
        {
            let mut store = state.storage.lock().unwrap();
            store.save(&clip).unwrap();
            store
                .set_sensitive(std::slice::from_ref(&id), true, 0)
                .unwrap();
        }
        assert!(run(&state, &id, false, Some(language.into()))
            .unwrap_err()
            .to_string()
            .contains("解锁"));
        let output = run(&state, &id, true, Some(language.into())).unwrap();
        assert_eq!(
            state.storage.lock().unwrap().load(&id).unwrap().formats,
            clip.formats
        );
        assert!(output.text.contains(expected), "{}", output.text);
    }
}
