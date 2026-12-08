use super::{crypto, display_json, search_text, unix_millis, Storage};
use crate::model::{self, Clip, FormatData, ItemView};
use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const VERSION: i64 = 5;
pub(super) const PRE_EDITOR_VERSION: i64 = 4;
pub(super) const EDITOR_SCHEMA: &str = include_str!("record_editor.sql");
const V0: &str = "CREATE TABLE items(id TEXT PRIMARY KEY, view TEXT NOT NULL, touched INTEGER NOT NULL);
CREATE TABLE formats(item TEXT NOT NULL REFERENCES items(id), name TEXT NOT NULL, inline BLOB, blob TEXT, PRIMARY KEY(item,name));";
const V1: &str = "CREATE TABLE groups(id INTEGER PRIMARY KEY, name TEXT NOT NULL, sort INTEGER NOT NULL, created INTEGER NOT NULL);
CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL);
ALTER TABLE items ADD COLUMN kind TEXT NOT NULL DEFAULT 'text';
ALTER TABLE items ADD COLUMN created INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN used_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN size INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN favorite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN group_id INTEGER REFERENCES groups(id);
ALTER TABLE items ADD COLUMN source_exe TEXT;
ALTER TABLE items ADD COLUMN source_title TEXT;
ALTER TABLE items ADD COLUMN sensitive INTEGER NOT NULL DEFAULT 0;
ALTER TABLE items ADD COLUMN expires_at INTEGER;
ALTER TABLE items ADD COLUMN search_text TEXT NOT NULL DEFAULT '';
ALTER TABLE items ADD COLUMN thumbnail TEXT;
ALTER TABLE items ADD COLUMN preview TEXT;
CREATE INDEX items_order ON items(pinned DESC,touched DESC,id ASC);
CREATE INDEX items_created ON items(created);
CREATE INDEX items_group ON items(group_id);
CREATE INDEX items_thumbnail ON items(thumbnail);
CREATE INDEX items_preview ON items(preview);";

/// checkpoint 返回成功并不代表完成；busy 或残留 WAL 都必须中止升级。
fn backup(conn: &Connection, root: &Path, version: i64) -> Result<PathBuf> {
    let (busy, frames, checkpointed): (i64, i64, i64) =
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
    if busy != 0 || frames != 0 || checkpointed != 0 {
        bail!("数据库备份失败：数据库正被占用，请关闭其他实例后重试，原数据未改动");
    }
    let base = format!("history.db.bak-v{version}");
    let mut attempt = 0u64;
    loop {
        let name = if attempt == 0 {
            base.clone()
        } else {
            format!("{base}-{}-{attempt}", unix_millis())
        };
        let path = root.join(name);
        // create_new 避免覆盖已有备份，包括同一毫秒内的重试。
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                let result = (|| -> io::Result<()> {
                    io::copy(&mut fs::File::open(root.join("history.db"))?, &mut file)?;
                    file.sync_all()
                })();
                result.with_context(|| {
                    format!(
                        "数据库备份失败，原数据未改动；未完成的备份位于 {}",
                        path.display()
                    )
                })?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            Err(error) => return Err(error).context("数据库备份失败，原数据未改动"),
        }
    }
}

pub(super) fn upgrade(
    storage: &mut Storage,
    root: &Path,
    mut before_commit: impl FnMut(&Transaction<'_>) -> Result<()>,
) -> Result<()> {
    let mut version: i64 = storage
        .conn
        .pragma_query_value(None, "user_version", |r| r.get(0))?;
    if !(0..=VERSION).contains(&version) {
        bail!("数据库版本 {version} 不受支持（当前最高 {VERSION}），请使用匹配版本，原数据未改动");
    }
    if version == VERSION {
        return Ok(());
    }
    let has_items: bool = storage.conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='items')",
        [],
        |r| r.get(0),
    )?;
    let backup = if has_items {
        // 独占模式跨事务持锁，封住 checkpoint 与文件复制之间的其他实例写入窗口。
        storage
            .conn
            .execute_batch("PRAGMA locking_mode=EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
            .context("数据库升级未开始：数据库被占用，无法取得独占锁，原数据未改动")?;
        Some(backup(&storage.conn, root, version)?)
    } else {
        None
    };
    // 整次升级共用一个事务，后段失败时连同前段 DDL、回填和版本号一起回滚。
    let tx = storage
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .context("数据库升级未开始：无法取得写锁，原数据未改动")?;
    let result = (|| -> Result<()> {
        while version < VERSION {
            match version {
                0 => {
                    if !has_items {
                        tx.execute_batch(V0)?;
                    }
                    migrate_v1(&tx, &storage.blobs, &storage.key)?;
                }
                1 => migrate_v2(&tx)?,
                2 => tx.execute_batch("CREATE INDEX formats_blob ON formats(blob);
                    CREATE INDEX items_touched ON items(touched DESC,id ASC);
                    CREATE INDEX items_expiry ON items(expires_at) WHERE expires_at IS NOT NULL;
                    CREATE INDEX items_retention ON items(used_at,touched) WHERE pinned=0 AND favorite=0 AND group_id IS NULL;")?,
                3 => migrate_v4(&tx, &storage.blobs, &storage.key)?,
                PRE_EDITOR_VERSION => tx.execute_batch(EDITOR_SCHEMA)?,
                _ => bail!("缺少从版本 {version} 升级的迁移步骤"),
            }
            tx.pragma_update(None, "user_version", version + 1)?;
            before_commit(&tx)?;
            version += 1;
        }
        // 显式 COMMIT，使提交错误也走下面显式回滚和中文错误路径。
        tx.execute_batch("COMMIT")?;
        Ok(())
    })();
    if let Err(error) = result {
        let location = backup
            .as_ref()
            .map(|p| format!("备份位于 {}", p.display()))
            .unwrap_or_else(|| "这是新数据库，没有旧数据需要备份".into());
        match tx.rollback() {
            Ok(()) => bail!("数据库升级失败，已回滚，原数据未改动，{location}。原因：{error}"),
            Err(rollback) => bail!("数据库升级失败，回滚状态无法确认，请保留原库及备份，{location}。原因：{error}；回滚错误：{rollback}"),
        }
    }
    drop(tx);
    if has_items {
        storage.conn.execute_batch(
            "PRAGMA locking_mode=NORMAL; BEGIN; SELECT count(*) FROM sqlite_master; COMMIT;",
        )?;
    }
    Ok(())
}

pub(super) fn migrate_v1(tx: &Transaction<'_>, blobs: &Path, key: &[u8; 32]) -> Result<()> {
    tx.execute_batch(V1)?;
    let now = unix_millis();
    let rows = {
        let mut items = tx.prepare("SELECT id,view FROM items")?;
        let rows = items.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut formats = tx.prepare("SELECT name,length(inline),blob FROM formats WHERE item=?1")?;
    for (id, json) in rows {
        let mut view: ItemView = serde_json::from_str(&json).context("旧记录展示数据无法解析")?;
        let mut size = 0i64;
        let mut clip = Clip::default();
        for row in formats.query_map([&id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })? {
            let (name, inline_length, blob) = row?;
            let blob_path = blob
                .as_deref()
                .filter(|b| model::is_hash(b))
                .map(|b| blobs.join(b));
            // 此函数仅由 v0 → v1 调用：v0 旧库只含 CM01，故可减固定开销。
            // CM02 不适用该估算；新记录保存时直接统计明文，后续迁移不回填 size。
            // 统计外部格式只读取文件元数据，不解密，也不计缩略图/预览。
            let length = inline_length.unwrap_or_else(|| {
                blob_path
                    .as_ref()
                    .and_then(|p| fs::metadata(p).ok())
                    .map(|m| {
                        m.len()
                            .saturating_sub(crypto::BLOB_OVERHEAD)
                            .min(i64::MAX as u64) as i64
                    })
                    .unwrap_or(0)
            });
            size = size.saturating_add(length);
            // 搜索提取仅加载所需文本/路径；图片和 RTF 二进制不读取。
            if name == "CF_UNICODETEXT" || name == "CF_HDROP" {
                let bytes = if inline_length.is_some() {
                    tx.query_row(
                        "SELECT inline FROM formats WHERE item=?1 AND name=?2",
                        params![id, name],
                        |r| r.get::<_, Vec<u8>>(0),
                    )
                    .ok()
                } else {
                    blob_path.and_then(|p| fs::read(p).ok()).and_then(|b| {
                        crypto::decrypt(key, blob.as_deref().unwrap_or_default(), &b).ok()
                    })
                };
                if let Some(bytes) = bytes {
                    clip.formats.push(FormatData { name, bytes });
                }
            }
        }
        // kind 延续旧记录分类；富文本标记可以仅从格式名判断，无需读取 blob。
        if view.kind == "text"
            && !view.formats.iter().any(|n| n == "CF_UNICODETEXT")
            && view
                .formats
                .iter()
                .any(|n| n == "HTML Format" || n == "Rich Text Format")
        {
            view.kind = "rich".into();
        }
        let search = if view.kind == "image" {
            String::new()
        } else {
            search_text(&clip)
        };
        tx.execute("UPDATE items SET view=?2,kind=?3,created=?4,used_at=?4,size=?5,search_text=?6,thumbnail=?7,preview=?8 WHERE id=?1",
            params![id, display_json(&view)?, view.kind, now, size, search, view.thumbnail, view.preview])?;
    }
    Ok(())
}

fn migrate_v2(tx: &Transaction<'_>) -> Result<()> {
    tx.execute_batch(
        "ALTER TABLE items ADD COLUMN dedup_key TEXT;
        CREATE INDEX items_dedup_key ON items(dedup_key);",
    )?;
    let ids = {
        let mut items = tx.prepare("SELECT id FROM items")?;
        let rows = items.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    // 仅读取所需内联格式；外置、缺失或损坏时保留旧 id，不读取图片/blob。
    let mut formats = tx.prepare(
        "SELECT name,inline FROM formats WHERE item=?1 AND name IN ('CF_HDROP','Preferred DropEffect')",
    )?;
    for id in ids {
        let clip = formats
            .query_map([&id], |r| {
                Ok(FormatData {
                    name: r.get(0)?,
                    bytes: r.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()
            .ok()
            .map(|formats| Clip { formats });
        let dedup_key = clip
            .and_then(|c| c.file_dedup_key())
            .unwrap_or_else(|| id.clone());
        tx.execute(
            "UPDATE items SET dedup_key=?2 WHERE id=?1",
            params![id, dedup_key],
        )?;
    }
    Ok(())
}

fn v4_is_link(
    tx: &Transaction<'_>,
    blobs: &Path,
    key: &[u8; 32],
    id: &str,
    kind: &str,
    search_text: &str,
) -> Result<bool> {
    if kind != "text" {
        return Ok(false);
    }
    let format = tx
        .query_row(
            "SELECT inline,blob FROM formats WHERE item=?1 AND name='CF_UNICODETEXT'",
            [id],
            |r| {
                Ok((
                    r.get::<_, Option<Vec<u8>>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                ))
            },
        )
        .optional()?;
    let bytes = format.and_then(|(inline, blob)| {
        inline.or_else(|| {
            let blob = blob.filter(|b| model::is_hash(b))?;
            let encrypted = fs::read(blobs.join(&blob)).ok()?;
            crypto::decrypt(key, &blob, &encrypted).ok()
        })
    });
    if let Some(bytes) = bytes {
        let clip = Clip {
            formats: vec![FormatData {
                name: "CF_UNICODETEXT".into(),
                bytes,
            }],
        };
        return Ok(super::search::is_link(
            kind,
            &clip.text().unwrap_or_default(),
        ));
    }
    // 完整载荷不可用才回退；is_link 的 8KiB 上限确保可接受文本远短于
    // 16KiB 搜索截断边界（包括 UTF-8 边界回退），不会将截断前缀认作链接。
    Ok(super::search::is_link(kind, search_text))
}

fn migrate_v4(tx: &Transaction<'_>, blobs: &Path, key: &[u8; 32]) -> Result<()> {
    tx.execute_batch(
        "ALTER TABLE items ADD COLUMN search_pinyin TEXT NOT NULL DEFAULT '';
        ALTER TABLE items ADD COLUMN is_link INTEGER NOT NULL DEFAULT 0;
        CREATE INDEX items_link ON items(is_link,pinned DESC,touched DESC,id ASC);",
    )?;
    // 分页回填，避免一次把所有 16KiB 搜索文本加载进内存。
    let mut last_id: Option<String> = None;
    loop {
        let rows = {
            let mut stmt = tx.prepare("SELECT id,kind,search_text FROM items WHERE ?1 IS NULL OR id>?1 ORDER BY id LIMIT 128")?;
            let rows = stmt.query_map([&last_id], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if rows.is_empty() {
            break;
        }
        for (id, kind, text) in rows {
            tx.execute(
                "UPDATE items SET search_pinyin=?2,is_link=?3 WHERE id=?1",
                params![
                    id,
                    super::search::pinyin_text(&text),
                    v4_is_link(tx, blobs, key, &id, &kind, &text)?
                ],
            )?;
            last_id = Some(id);
        }
    }
    create_v4_fts(tx)
}

fn create_v4_fts(conn: &Connection) -> Result<()> {
    // items 的隐式 rowid 会被 VACUUM 改写；显式 INTEGER PRIMARY KEY 保证映射稳定。
    conn.execute_batch("CREATE TABLE items_fts_map (
            search_id INTEGER PRIMARY KEY,
            item_id TEXT NOT NULL UNIQUE REFERENCES items(id)
        );
        CREATE VIRTUAL TABLE items_fts USING fts5(search_text,search_pinyin,tokenize='trigram');
        INSERT INTO items_fts_map(item_id) SELECT id FROM items ORDER BY id;
        INSERT INTO items_fts(rowid,search_text,search_pinyin)
            SELECT m.search_id,i.search_text,i.search_pinyin FROM items i JOIN items_fts_map m ON m.item_id=i.id;
        CREATE TRIGGER items_search_insert AFTER INSERT ON items BEGIN
            INSERT INTO items_fts_map(item_id) VALUES(new.id);
            INSERT INTO items_fts(rowid,search_text,search_pinyin)
                SELECT search_id,new.search_text,new.search_pinyin FROM items_fts_map WHERE item_id=new.id;
        END;
        CREATE TRIGGER items_search_delete BEFORE DELETE ON items BEGIN
            DELETE FROM items_fts WHERE rowid=(SELECT search_id FROM items_fts_map WHERE item_id=old.id);
            DELETE FROM items_fts_map WHERE item_id=old.id;
        END;
        CREATE TRIGGER items_search_update AFTER UPDATE OF search_text,search_pinyin ON items BEGIN
            UPDATE items_fts SET search_text=new.search_text,search_pinyin=new.search_pinyin
                WHERE rowid=(SELECT search_id FROM items_fts_map WHERE item_id=new.id);
        END;
        INSERT INTO items_fts(items_fts) VALUES('integrity-check');")?;
    Ok(())
}

#[cfg(test)]
pub(super) fn strip_editor_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "DROP TRIGGER items_search_insert; DROP TRIGGER items_search_delete;
        DROP TRIGGER items_search_update; DROP TABLE items_fts; DROP TABLE items_fts_map;
        DROP TRIGGER items_edit_insert; DROP TRIGGER items_edit_privacy;
        ALTER TABLE items DROP COLUMN note;
        ALTER TABLE items DROP COLUMN note_pinyin;
        ALTER TABLE items DROP COLUMN note_revision;
        ALTER TABLE items DROP COLUMN edit_stamp;",
    )?;
    create_v4_fts(conn)?;
    conn.pragma_update(None, "user_version", PRE_EDITOR_VERSION)?;
    Ok(())
}
