use super::*;
use std::{
    io::Cursor,
    sync::atomic::{AtomicUsize, Ordering},
};

const MASTER: [u8; 32] = [89; 32];
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        Self(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../.test-data")
                .join(format!(
                    "record-editor-{}-{}-{}",
                    std::process::id(),
                    unix_millis(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                )),
        )
    }
    fn open(&self) -> Storage {
        Storage::open(&self.0, &MASTER).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.0.exists() {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
}

fn saved(outcome: Outcome) -> String {
    match outcome {
        Outcome::Saved { id, .. } => id,
        _ => panic!("应返回已保存"),
    }
}

fn open(store: &Storage, id: &str, mode: Mode) -> Permit {
    store.editor_draft(id, mode, true).unwrap().unwrap().0
}

fn replace(
    store: &mut Storage,
    permit: &Permit,
    text: &str,
    confirm_plain: bool,
) -> Result<Outcome> {
    store.edit_record(TextEdit {
        permit,
        text,
        confirm_plain,
    })
}

fn query(store: &Storage, word: &str) -> Vec<String> {
    store
        .list_page(
            &ListFilter {
                query: Some(word.into()),
                ..Default::default()
            },
            0,
            30,
        )
        .unwrap()
        .into_iter()
        .map(|item| item.id)
        .collect()
}

#[test]
fn text_replaces_payload_and_keeps_metadata_note_and_order() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = saved(store.create_record("正文\n第二行 😀").unwrap());
    let note = open(&store, &id, Mode::Note);
    store.edit_record_note(&note, "工作备注 hello").unwrap();
    store.conn.execute("UPDATE items SET created=10,used_at=15,touched=135,pinned=1,favorite=1,source_exe='notepad' WHERE id=?1", [&id]).unwrap();
    assert_eq!(
        store.load(&id).unwrap().text().as_deref(),
        Some("正文\r\n第二行 😀")
    );
    let permit = open(&store, &id, Mode::Text);
    assert!(matches!(
        replace(&mut store, &permit, "正文\n第二行 😀", false).unwrap(),
        Outcome::Unchanged { .. }
    ));
    let updated = saved(replace(&mut store, &permit, "https://example.com/", false).unwrap());
    assert_ne!(id, updated);
    let view = store.preview_item(&updated).unwrap();
    assert!(view.is_link && view.pinned && view.favorite);
    assert_eq!(
        (view.created, view.used_at, view.source_exe.as_deref()),
        (10, 15, Some("notepad"))
    );
    assert_eq!(
        store.visible_record_note(&updated).unwrap().as_deref(),
        Some("工作备注 hello")
    );
    assert_eq!(
        query(&store, "example hello"),
        std::slice::from_ref(&updated)
    );
    assert!(store.load_for_paste(&id).is_err());
    assert!(query(&store, "第二行").is_empty());
    let permit = open(&store, &updated, Mode::Text);
    let plain = saved(replace(&mut store, &permit, "后续正文", false).unwrap());
    assert!(!store.preview_item(&plain).unwrap().is_link);
}

#[test]
fn duplicate_and_rich_conversion_preserve_old_until_confirmed() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let mut clip = Clip::from_text("old");
    clip.formats.push(model::FormatData {
        name: "Rich Text Format".into(),
        bytes: b"test".to_vec(),
    });
    let id = clip.hash();
    store.save(&clip).unwrap();
    let other = saved(store.create_record("existing").unwrap());
    let permit = open(&store, &id, Mode::Text);
    assert!(replace(&mut store, &permit, "changed", false).is_err());
    assert!(
        matches!(replace(&mut store, &permit, "existing", true).unwrap(), Outcome::Duplicate { id } if id == other)
    );
    assert_eq!(store.load(&id).unwrap().formats.len(), 2);
    let changed = saved(replace(&mut store, &permit, "与原记录不同", true).unwrap());
    assert_eq!(store.load(&changed).unwrap().formats.len(), 1);
    assert!(store.load(&id).is_err());
}

#[test]
fn comments_search_hide_refresh_and_reopen_without_paste_changes() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = saved(store.create_record(&"正文".repeat(10_500)).unwrap());
    let first = open(&store, &id, Mode::Note);
    let stale = open(&store, &id, Mode::Note);
    store.edit_record_note(&first, "上海交通 检查备注").unwrap();
    assert!(store.edit_record_note(&stale, "旧草稿").is_err());
    for word in ["shanghai", "shjt", "交通", "检查备"] {
        assert_eq!(query(&store, word), std::slice::from_ref(&id));
    }
    store
        .set_sensitive(std::slice::from_ref(&id), true, 10)
        .unwrap();
    assert!(query(&store, "交通").is_empty());
    assert!(query(&store, "检查备").is_empty());
    assert!(store
        .editor_draft(&id, Mode::Note, false)
        .unwrap()
        .is_none());
    assert!(store.display_detail(&id).unwrap().note.is_none());
    assert!(store.reveal_detail(&id).unwrap().note.is_some());
    let original_expiry = store.preview_item(&id).unwrap().expires_at;
    let permit = open(&store, &id, Mode::Text);
    let new_id = saved(replace(&mut store, &permit, "已编辑", false).unwrap());
    assert_eq!(
        store.preview_item(&new_id).unwrap().expires_at,
        original_expiry
    );
    assert!(store.preview_item(&new_id).unwrap().sensitive);
    store
        .set_sensitive(std::slice::from_ref(&new_id), false, 0)
        .unwrap();
    drop(store);
    let mut store = fixture.open();
    assert_eq!(query(&store, "检查备"), std::slice::from_ref(&new_id));
    assert_eq!(
        store.load_for_paste(&new_id).unwrap().text().as_deref(),
        Some("已编辑")
    );
    let note = open(&store, &new_id, Mode::Note);
    store.edit_record_note(&note, "  ").unwrap();
    assert!(store.visible_record_note(&new_id).unwrap().is_none());
    assert!(query(&store, "检查备").is_empty());
}

#[test]
fn bounded_loading_and_incarnation_reject_invalid_or_recreated_drafts() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    for invalid in [" \n ", "\0", &"a".repeat(TEXT_LIMIT + 1)] {
        assert!(store.create_record(invalid).is_err());
    }
    let text = "a".repeat(TEXT_LIMIT);
    let id = saved(store.create_record(&text).unwrap());
    assert_eq!(
        store
            .editor_draft(&id, Mode::Text, false)
            .unwrap()
            .unwrap()
            .1
            .text
            .len(),
        TEXT_LIMIT
    );
    let original = open(&store, &id, Mode::Text);
    store.delete(std::slice::from_ref(&id)).unwrap();
    assert_eq!(saved(store.create_record(&text).unwrap()), id);
    assert!(replace(&mut store, &original, "重采集后的旧草稿", false).is_err());
    let now = open(&store, &id, Mode::Text);
    store
        .conn
        .execute("UPDATE items SET expires_at=0 WHERE id=?1", [&id])
        .unwrap();
    assert!(replace(&mut store, &now, "到期后", false).is_err());
    let oversized = Clip::from_text(&"x".repeat(TEXT_LIMIT + 1));
    store.save(&oversized).unwrap();
    assert!(store
        .editor_draft(&oversized.hash(), Mode::Text, false)
        .is_err());
}

#[test]
fn failed_replacement_rolls_back_rows_and_reclaims_only_unreferenced_objects() {
    let fixture = Fixture::new();
    let mut store = fixture.open();
    let id = saved(store.create_record("要保留的正文").unwrap());
    let permit = open(&store, &id, Mode::Text);
    store.conn.execute_batch("CREATE TRIGGER deny_delete BEFORE DELETE ON items BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    let text = "z".repeat(40_000);
    let blob = model::digest(&Clip::from_text(&text).formats[0].bytes);
    assert!(replace(&mut store, &permit, &text, false).is_err());
    assert!(!store.blobs.join(&blob).exists());
    assert_eq!(
        store.load(&id).unwrap().text().as_deref(),
        Some("要保留的正文")
    );
    assert_eq!(store.list().unwrap().len(), 1);
}

#[test]
fn v4_password_snapshot_upgrades_in_staging_and_preserves_history() {
    let source = Fixture::new();
    let restore = Fixture::new();
    let mut store = source.open();
    let id = saved(store.create_record("旧版存档正文").unwrap());
    migrations::strip_editor_schema(&store.conn).unwrap();
    store
        .conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    drop(store);
    let mut archive = Vec::new();
    crate::archive::bundle::export(&source.0, &MASTER, &mut archive, b"synthetic-pass").unwrap();
    crate::archive::bundle::restore(&mut Cursor::new(archive), &restore.0, b"synthetic-pass")
        .unwrap();
    Storage::verify_snapshot(&restore.0, &MASTER).unwrap();
    let store = restore.open();
    assert_eq!(query(&store, "存档正文"), std::slice::from_ref(&id));
    assert!(store.visible_record_note(&id).unwrap().is_none());
    assert!(!restore.0.join("history.db.bak-v4").exists());
}
