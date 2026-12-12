use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// 変更されたファイル(設計書 §2.3)。`old_path` は名前が変わったときだけ
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}

/// 変更の種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    TypeChanged,
    Untracked,
    Conflicted,
}

/// 未コミットの変更(作業ツリーとインデックス)を HEAD と比べて読む(設計書 §3 `working_changes`、FR-HS-04)
pub fn working_changes(git: &dyn GitRunner, repo: &Path, include_untracked: bool) -> Result<Vec<FileChange>, GitError> {
    let untracked = if include_untracked { "--untracked-files=all" } else { "--untracked-files=no" };
    let out = stdout_of(git.run(repo, &["status", "--porcelain=v1", "-z", untracked])?)?;
    parse_status(&out)
}

/// `status --porcelain=v1 -z` を読む。名前の変更とコピーは「新しいパス NUL 元のパス」の2項目になる
fn parse_status(out: &str) -> Result<Vec<FileChange>, GitError> {
    let mut items = out.split('\0').filter(|s| !s.is_empty());
    let mut files = vec![];
    while let Some(entry) = items.next() {
        if entry.len() < 4 || !entry.is_char_boundary(2) {
            return Err(GitError::Parse { detail: format!("status: {:?}", entry) });
        }
        let (xy, path) = (&entry[..2], &entry[3..]);
        let (x, y) = (xy.as_bytes()[0], xy.as_bytes()[1]);
        let kind = status_kind(x, y);
        let old_path = if x == b'R' || x == b'C' {
            Some(items.next().ok_or_else(|| GitError::Parse { detail: format!("status: 元のパスがない {:?}", entry) })?.to_string())
        } else {
            None
        };
        files.push(FileChange { path: path.into(), old_path, kind });
    }
    Ok(files)
}

/// インデックス(X)と作業ツリー(Y)の状態を、HEAD との比較としての1つの種類にまとめる
fn status_kind(x: u8, y: u8) -> ChangeKind {
    match (x, y) {
        (b'?', b'?') => ChangeKind::Untracked,
        (b'U', _) | (_, b'U') | (b'A', b'A') | (b'D', b'D') => ChangeKind::Conflicted,
        (b'R', _) => ChangeKind::Renamed,
        (b'C', _) => ChangeKind::Copied,
        (b'A', _) => ChangeKind::Added,
        (b'D', _) | (_, b'D') => ChangeKind::Deleted,
        (b'T', _) | (_, b'T') => ChangeKind::TypeChanged,
        _ => ChangeKind::Modified,
    }
}

/// 2つの点の間で変わったファイルを読む。`to` が null なら作業ツリーと比べる(設計書 §3 `compare`、FR-DT-02、FR-DT-03)
pub fn compare(git: &dyn GitRunner, repo: &Path, from: &str, to: Option<&str>) -> Result<Vec<FileChange>, GitError> {
    let mut args = vec!["diff", "-M", "--name-status", "-z", from];
    if let Some(to) = to {
        args.push(to);
    }
    args.push("--");
    parse_name_status(&stdout_of(git.run(repo, &args)?)?)
}

/// `--name-status -z` を読む。名前の変更とコピーは「状態 NUL 元のパス NUL 新しいパス」になる
pub(crate) fn parse_name_status(out: &str) -> Result<Vec<FileChange>, GitError> {
    let mut items = out.split('\0').filter(|s| !s.is_empty());
    let mut files = vec![];
    let missing = |s: &str| GitError::Parse { detail: format!("name-status: パスがない {:?}", s) };
    while let Some(status) = items.next() {
        let kind = match status.as_bytes().first() {
            Some(b'A') => ChangeKind::Added,
            Some(b'M') => ChangeKind::Modified,
            Some(b'D') => ChangeKind::Deleted,
            Some(b'R') => ChangeKind::Renamed,
            Some(b'C') => ChangeKind::Copied,
            Some(b'T') => ChangeKind::TypeChanged,
            Some(b'U') => ChangeKind::Conflicted,
            _ => return Err(GitError::Parse { detail: format!("name-status: {:?}", status) }),
        };
        let first = items.next().ok_or_else(|| missing(status))?.to_string();
        if kind == ChangeKind::Renamed || kind == ChangeKind::Copied {
            let path = items.next().ok_or_else(|| missing(status))?.to_string();
            files.push(FileChange { path, old_path: Some(first), kind });
        } else {
            files.push(FileChange { path: first, old_path: None, kind });
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_status_の名前の変更は元のパスが先() {
        let files = parse_name_status("M\0a.txt\0R100\0古い.txt\0新しい.txt\0A\0b c.txt\0").unwrap();
        assert_eq!(files, vec![
            FileChange { path: "a.txt".into(), old_path: None, kind: ChangeKind::Modified },
            FileChange { path: "新しい.txt".into(), old_path: Some("古い.txt".into()), kind: ChangeKind::Renamed },
            FileChange { path: "b c.txt".into(), old_path: None, kind: ChangeKind::Added },
        ]);
    }

    #[test]
    fn 名前の変更は元のパスを続けて読む() {
        let files = parse_status("R  新しい名前.txt\0old name.txt\0 M a.txt\0?? 未追跡/b.txt\0UU c.txt\0").unwrap();
        assert_eq!(files, vec![
            FileChange { path: "新しい名前.txt".into(), old_path: Some("old name.txt".into()), kind: ChangeKind::Renamed },
            FileChange { path: "a.txt".into(), old_path: None, kind: ChangeKind::Modified },
            FileChange { path: "未追跡/b.txt".into(), old_path: None, kind: ChangeKind::Untracked },
            FileChange { path: "c.txt".into(), old_path: None, kind: ChangeKind::Conflicted },
        ]);
    }

    #[test]
    fn 追加してから作業ツリーで消したファイルは追加のまま() {
        assert_eq!(status_kind(b'A', b'M'), ChangeKind::Added);
        assert_eq!(status_kind(b'M', b'D'), ChangeKind::Deleted);
    }
}
