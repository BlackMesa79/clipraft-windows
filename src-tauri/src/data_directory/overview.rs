use super::{database, files};
use anyhow::{Context, Result};
use serde::Serialize;
use std::path::Path;

#[derive(Serialize)]
pub(crate) struct StorageOverview {
    kinds: Vec<KindUsage>,
    directory_bytes: u64,
}

#[derive(Serialize)]
struct KindUsage {
    kind: String,
    count: u64,
    bytes: u64,
}

pub(super) fn storage_overview(root: &Path) -> Result<StorageOverview> {
    Ok(StorageOverview {
        kinds: record_usage(root).context("无法统计历史记录")?,
        directory_bytes: files::directory_size(root).context("无法统计数据目录")?,
    })
}

fn record_usage(root: &Path) -> Result<Vec<KindUsage>> {
    let conn = database::read_live(root)?;
    let mut query = conn.prepare("SELECT kind, count(*), sum(size) FROM items GROUP BY kind")?;
    let rows = query.query_map([], |row| {
        Ok(KindUsage {
            kind: row.get(0)?,
            count: row.get(1)?,
            bytes: row.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
