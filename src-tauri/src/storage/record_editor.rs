use super::*;
use serde::{Deserialize, Serialize};
use std::io::Read;

mod write;
pub(crate) use write::TextEdit;
#[cfg(test)]
mod tests;

const TEXT_FORMAT: &str = "CF_UNICODETEXT";
const TEXT_LIMIT: usize = crate::sensitive::SCAN_LIMIT;
const NOTE_LIMIT: usize = 4 * 1024;
const UTF16_LIMIT: usize = (TEXT_LIMIT + 1) * 2;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    Text,
    Note,
}

#[derive(Clone, PartialEq, Eq)]
struct Version {
    stamp: Vec<u8>,
    note_revision: i64,
    sensitive: bool,
    expires_at: Option<i64>,
}

#[derive(Clone)]
pub(crate) struct Permit {
    id: String,
    mode: Mode,
    version: Version,
}

#[derive(Serialize)]
pub(crate) struct Draft {
    text: String,
    rich: bool,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(crate) enum Outcome {
    Saved {
        id: String,
        #[serde(skip)]
        replaced: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
    },
    Unchanged {
        id: String,
    },
    Duplicate {
        id: String,
    },
}

impl Outcome {
    fn saved(id: String, replaced: Option<String>) -> Self {
        Self::Saved {
            id,
            replaced,
            warning: None,
        }
    }
}

fn current(conn: &Connection, id: &str) -> Result<Version> {
    conn.query_row(
        "SELECT edit_stamp,note_revision,sensitive=1,expires_at FROM items
         WHERE id=?1 AND (expires_at IS NULL OR expires_at>?2)",
        params![id, unix_millis()],
        |row| {
            Ok(Version {
                stamp: row.get(0)?,
                note_revision: row.get(1)?,
                sensitive: row.get(2)?,
                expires_at: row.get(3)?,
            })
        },
    )
    .optional()?
    .context("记录已删除或到期，请重新选择")
}

fn verify(conn: &Connection, permit: &Permit) -> Result<Version> {
    let newest = current(conn, &permit.id)?;
    let original = &permit.version;
    if newest.stamp != original.stamp
        || (permit.mode == Mode::Note && newest.note_revision != original.note_revision)
    {
        bail!("记录已变化，请重新打开编辑器");
    }
    Ok(newest)
}

fn unix_newlines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn text_for_write(text: &str) -> Result<String> {
    if text.trim().is_empty() || text.contains('\0') {
        bail!("正文不能为空或包含 NUL 字符");
    }
    if text.len() > TEXT_LIMIT {
        bail!("正文不能超过 64 KiB");
    }
    let text = unix_newlines(text).replace('\n', "\r\n");
    if text.len() > TEXT_LIMIT {
        bail!("正文不能超过 64 KiB");
    }
    Ok(text)
}

fn text_clip(text: &str) -> Clip {
    Clip {
        formats: vec![model::FormatData {
            name: TEXT_FORMAT.into(),
            bytes: text
                .encode_utf16()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect(),
        }],
    }
}

impl Storage {
    pub(crate) fn editor_draft(
        &self,
        id: &str,
        mode: Mode,
        reveal: bool,
    ) -> Result<Option<(Permit, Draft)>> {
        let version = current(&self.conn, id)?;
        if version.sensitive && !reveal {
            return Ok(None);
        }
        let draft = match mode {
            Mode::Text => self.editable_text(id)?,
            Mode::Note => Draft {
                text: self.read_record_note(id)?.unwrap_or_default(),
                rich: false,
            },
        };
        Ok(Some((
            Permit {
                id: id.into(),
                mode,
                version,
            },
            draft,
        )))
    }

    pub(super) fn read_record_note(&self, id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT note FROM items WHERE id=?1", [id], |row| row.get(0))?)
    }

    pub(crate) fn visible_record_note(&self, id: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row(
            "SELECT note FROM items WHERE id=?1 AND sensitive<>1 AND (expires_at IS NULL OR expires_at>?2)",
            params![id, unix_millis()],
            |row| row.get::<_, Option<String>>(0),
        ).optional()?.flatten())
    }

    fn editable_text(&self, id: &str) -> Result<Draft> {
        let (plain, rich, unsupported): (bool, bool, bool) = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM formats WHERE item=?1 AND name=?2),
                EXISTS(SELECT 1 FROM formats WHERE item=?1 AND name IN ('HTML Format','Rich Text Format')),
                EXISTS(SELECT 1 FROM formats WHERE item=?1 AND name NOT IN (?2,'HTML Format','Rich Text Format'))",
            params![id, TEXT_FORMAT],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        if !plain || unsupported {
            bail!("此记录没有可编辑的纯文本正文");
        }
        let bytes = self.read_text_format(id)?;
        let (words, remainder) = bytes.as_chunks::<2>();
        if !remainder.is_empty() {
            bail!("正文编码无效，无法无损编辑");
        }
        let units: Vec<u16> = words
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .take_while(|unit| *unit != 0)
            .collect();
        let text = String::from_utf16(&units).context("正文编码无效，无法无损编辑")?;
        if text.len() > TEXT_LIMIT {
            bail!("现有正文超过 64 KiB，无法编辑");
        }
        Ok(Draft {
            text: unix_newlines(&text),
            rich,
        })
    }

    fn read_text_format(&self, id: &str) -> Result<Vec<u8>> {
        let (inline, blob): (Option<Vec<u8>>, Option<String>) = self.conn.query_row(
            "SELECT CASE WHEN length(inline)<=?3 THEN inline END,blob FROM formats WHERE item=?1 AND name=?2",
            params![id, TEXT_FORMAT, UTF16_LIMIT],
            |row| Ok((row.get(0)?,row.get(1)?)),
        )?;
        if let Some(bytes) = inline {
            return Ok(bytes);
        }
        let blob = blob
            .filter(|hash| model::is_hash(hash))
            .context("正文过长或格式不完整")?;
        let max_cipher = UTF16_LIMIT as u64 + crypto::BLOB_OVERHEAD + 8;
        let mut bytes = Vec::new();
        fs::File::open(self.blobs.join(&blob))?
            .take(max_cipher + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > max_cipher {
            bail!("现有正文超过编辑上限");
        }
        crypto::decrypt_with_limit(&self.key, &blob, &bytes, UTF16_LIMIT)
            .context("正文超过编辑上限或无法读取")
    }
}
