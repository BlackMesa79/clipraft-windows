use super::*;
use crate::storage::{maintenance::delete_rows, sensitivity::Detection};
use rusqlite::{Transaction, TransactionBehavior};
use std::collections::BTreeSet;

pub(crate) struct TextEdit<'a> {
    pub(crate) permit: &'a Permit,
    pub(crate) text: &'a str,
    pub(crate) confirm_plain: bool,
}

impl Storage {
    pub(crate) fn create_record(&mut self, text: &str) -> Result<Outcome> {
        self.save_editor_text(text_for_write(text)?, None)
    }

    pub(crate) fn edit_record(&mut self, edit: TextEdit<'_>) -> Result<Outcome> {
        let permit = edit.permit;
        if permit.mode != Mode::Text {
            bail!("编辑权限已失效");
        }
        verify(&self.conn, permit)?;
        let draft = self.editable_text(&permit.id)?;
        if draft.text == unix_newlines(edit.text) {
            return Ok(Outcome::Unchanged {
                id: permit.id.clone(),
            });
        }
        if draft.rich && !edit.confirm_plain {
            bail!("请先确认保存后仅保留纯文本");
        }
        self.save_editor_text(text_for_write(edit.text)?, Some(permit))
    }

    pub(crate) fn edit_record_note(&mut self, permit: &Permit, text: &str) -> Result<Outcome> {
        if permit.mode != Mode::Note {
            bail!("备注编辑权限已失效");
        }
        if text.len() > NOTE_LIMIT || text.contains('\0') {
            bail!("备注不能超过 4 KiB 或包含 NUL 字符");
        }
        let text = unix_newlines(text);
        let note = (!text.trim().is_empty()).then_some(text.as_str());
        let pinyin = note.map(search::pinyin_text).unwrap_or_default();
        let id = &permit.id;
        let tx = self.conn.transaction()?;
        verify(&tx, permit)?;
        let changed = tx.execute(
            "UPDATE items SET note=?2,note_pinyin=?3,note_revision=note_revision+1 WHERE id=?1 AND note IS NOT ?2",
            params![id, note, pinyin],
        )?;
        tx.commit()?;
        if changed == 0 {
            return Ok(Outcome::Unchanged { id: id.clone() });
        }
        Ok(Outcome::saved(id.clone(), None))
    }

    fn save_editor_text(&mut self, text: String, permit: Option<&Permit>) -> Result<Outcome> {
        let clip = Clip::from_text(&text);
        let identity = SaveIdentity::new(&clip);
        let mut prepared = PreparedSave::new(&clip, identity, &self.key)?;
        let settings = self.load_settings()?;
        let detection = if permit.is_some_and(|permit| permit.version.sensitive) {
            Some(Detection::preserve_for_text(&text, &settings))
        } else {
            Detection::for_clip(&clip, &settings)
        };
        if let Some(detection) = &detection {
            prepared.search.clear();
            prepared.search_pinyin.clear();
            prepared.view.summary.clone_from(&detection.summary);
        }
        prepared.detection = detection;
        match self.commit_editor_text(&prepared, permit) {
            Ok((outcome, deleted)) => Ok(self.finish_editor_save(outcome, deleted)),
            Err(error) => {
                self.reclaim_editor_objects(prepared.blobs.into_keys().collect());
                Err(error)
            }
        }
    }

    fn commit_editor_text(
        &self,
        prepared: &PreparedSave,
        permit: Option<&Permit>,
    ) -> Result<(Outcome, BTreeSet<String>)> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let old = permit.map(|permit| verify(&tx, permit)).transpose()?;
        let id = &prepared.identity.id;
        if let Some(duplicate) = find_duplicate(&tx, id)? {
            return Ok((Outcome::Duplicate { id: duplicate }, BTreeSet::new()));
        }
        for (id, bytes) in &prepared.blobs {
            self.install_blob(id, bytes)?;
        }
        let now = unix_millis();
        insert_text(&tx, prepared, self.next_order()?, now)?;
        if let Some(permit) = permit {
            inherit_metadata(&tx, id, &permit.id)?;
        }
        apply_editor_detection(&tx, prepared, old, now)?;
        let replaced = permit.map(|permit| permit.id.clone());
        let deleted = delete_rows(&tx, replaced.as_slice())?.1;
        tx.commit()?;
        Ok((Outcome::saved(id.clone(), replaced), deleted))
    }

    fn finish_editor_save(&self, mut outcome: Outcome, deleted: BTreeSet<String>) -> Outcome {
        let deferred = self.reclaim_editor_objects(deleted);
        if let Outcome::Saved { warning, .. } = &mut outcome {
            *warning = deferred.then(|| "记录已保存，对象清理将在下次启动时重试。".into());
        }
        outcome
    }

    fn reclaim_editor_objects(&self, objects: BTreeSet<String>) -> bool {
        let mut cleanup = DeleteReport::default();
        self.reclaim_deleted(objects, &mut cleanup);
        let deferred = !cleanup.failed_blobs.is_empty();
        if deferred {
            crate::diag::write("editor unreferenced object cleanup deferred".into());
        }
        deferred
    }
}

fn find_duplicate(conn: &Connection, id: &str) -> Result<Option<String>> {
    let matched = conn
        .query_row(
            "SELECT id,expires_at FROM items WHERE id=?1 OR dedup_key=?1
            ORDER BY (expires_at IS NULL OR expires_at>?2) DESC,touched DESC,id LIMIT 1",
            params![id, unix_millis()],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, Option<i64>>(1)?)),
        )
        .optional()?;
    match matched {
        Some((_, Some(expires))) if expires <= unix_millis() => {
            bail!("相同内容的旧记录已到期，请等待清理后重试")
        }
        Some((id, _)) => Ok(Some(id)),
        None => Ok(None),
    }
}

fn insert_text(conn: &Connection, prepared: &PreparedSave, order: i64, now: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO items(id,view,touched,kind,created,used_at,size,search_text,search_pinyin,dedup_key,is_link)
            VALUES(?1,?2,?3,'text',?4,?4,?5,?6,?7,?1,?8)",
        params![prepared.identity.id, display_json(&prepared.view)?, order, now,
            prepared.view.size, prepared.search, prepared.search_pinyin, prepared.is_link],
    )?;
    prepared.insert_formats(conn)
}

fn inherit_metadata(conn: &Connection, id: &str, original: &str) -> Result<()> {
    conn.execute(
        "UPDATE items SET (touched,created,used_at,pinned,favorite,group_id,source_exe,source_title,note,note_pinyin,note_revision)=
          (SELECT touched,created,used_at,pinned,favorite,group_id,source_exe,source_title,note,note_pinyin,note_revision FROM items WHERE id=?2)
          WHERE id=?1",
        params![id, original],
    )?;
    Ok(())
}

fn apply_editor_detection(
    conn: &Connection,
    prepared: &PreparedSave,
    previous: Option<Version>,
    now: i64,
) -> Result<()> {
    let Some(detection) = &prepared.detection else {
        return Ok(());
    };
    let id = &prepared.identity.id;
    if let Some(previous) = previous.filter(|version| version.sensitive) {
        return sensitivity::write_mark(conn, id, detection, previous.expires_at);
    }
    sensitivity::apply_detection(conn, id, detection, now)
}
