use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// スタッシュ(設計書 §2.2)。`index` は `stash@{n}` の n、`base_hash` は元にしたコミット
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Stash {
    pub index: u32,
    pub hash: String,
    pub base_hash: String,
    pub message: String,
    pub time: i64,
}

/// スタッシュの一覧を新しい順に読む(設計書 §3 `list_stashes`、FR-HS-03)
pub fn list_stashes(git: &dyn GitRunner, repo: &Path) -> Result<Vec<Stash>, GitError> {
    let out = stdout_of(git.run(repo, &["stash", "list", "--format=%x1e%H%x00%P%x00%gd%x00%ct%x00%gs"])?)?;
    out.split('\x1e').filter(|r| !r.trim().is_empty()).map(parse_stash).collect()
}

fn parse_stash(record: &str) -> Result<Stash, GitError> {
    let record = record.trim_end_matches(['\n', '\r']);
    let bad = || GitError::Parse { detail: format!("stash list: {:?}", record) };
    let f: Vec<&str> = record.splitn(5, '\0').collect();
    if f.len() != 5 {
        return Err(bad());
    }
    let index = f[2].strip_prefix("stash@{").and_then(|s| s.strip_suffix('}')).and_then(|s| s.parse().ok()).ok_or_else(bad)?;
    Ok(Stash {
        index,
        hash: f[0].into(),
        base_hash: f[1].split(' ').next().filter(|s| !s.is_empty()).ok_or_else(bad)?.into(),
        time: f[3].parse().map_err(|_| bad())?,
        message: f[4].into(),
    })
}
