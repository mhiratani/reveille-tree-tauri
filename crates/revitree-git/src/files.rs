use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// 変更されたファイル(設計書 §2.3)。`old_path` は名前が変わったときだけ。
/// `additions` / `deletions` は追加・削除した行数で、バイナリと未追跡のファイルは null
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub additions: Option<u32>,
    pub deletions: Option<u32>,
}

impl FileChange {
    pub(crate) fn new(path: String, old_path: Option<String>, kind: ChangeKind) -> Self {
        FileChange { path, old_path, kind, additions: None, deletions: None }
    }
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
    let mut files = status_files(git, repo, include_untracked)?;
    // HEAD が無ければ比べる相手が無いので、行数は数えない
    if git.run(repo, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])?.status.success() {
        add_stats(git, repo, &["diff", "-M", "--numstat", "-z", "HEAD", "--"], &mut files)?;
    }
    Ok(files)
}

/// 未コミットの変更のファイルだけを読む。行数は数えない
pub(crate) fn status_files(git: &dyn GitRunner, repo: &Path, include_untracked: bool) -> Result<Vec<FileChange>, GitError> {
    let untracked = if include_untracked { "--untracked-files=all" } else { "--untracked-files=no" };
    let out = stdout_of(git.run(repo, &["status", "--porcelain=v1", "-z", untracked])?)?;
    parse_status(&out)
}

/// `args`(`--numstat -z` 付きの diff)を実行し、ファイルごとの行数を `files` に書き込む。パスで突き合わせる
pub(crate) fn add_stats(git: &dyn GitRunner, repo: &Path, args: &[&str], files: &mut [FileChange]) -> Result<(), GitError> {
    let stats = parse_numstat(&stdout_of(git.run(repo, args)?)?)?;
    for f in files.iter_mut() {
        if let Some(&(a, d)) = stats.get(&f.path) {
            f.additions = a;
            f.deletions = d;
        }
    }
    Ok(())
}

/// `--numstat -z` を読む。1件は「追加 TAB 削除 TAB パス NUL」、名前の変更は「追加 TAB 削除 TAB NUL 元のパス NUL 新しいパス NUL」。
/// バイナリは行数が「-」になる
fn parse_numstat(out: &str) -> Result<HashMap<String, (Option<u32>, Option<u32>)>, GitError> {
    let mut items = out.split('\0');
    let mut stats = HashMap::new();
    while let Some(entry) = items.next() {
        if entry.is_empty() {
            continue;
        }
        let mut f = entry.splitn(3, '\t');
        let (Some(a), Some(d), Some(path)) = (f.next(), f.next(), f.next()) else {
            return Err(GitError::Parse { detail: format!("numstat: {:?}", entry) });
        };
        let path = if path.is_empty() {
            items.next();
            items.next().ok_or_else(|| GitError::Parse { detail: format!("numstat: 新しいパスがない {:?}", entry) })?
        } else {
            path
        };
        stats.insert(path.to_string(), (a.parse().ok(), d.parse().ok()));
    }
    Ok(stats)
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
        files.push(FileChange::new(path.into(), old_path, kind));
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
    let mut revs = vec![from];
    revs.extend(to);
    revs.push("--");
    let args = [&["diff", "-M", "--name-status", "-z"][..], &revs].concat();
    let mut files = parse_name_status(&stdout_of(git.run(repo, &args)?)?)?;
    add_stats(git, repo, &[&["diff", "-M", "--numstat", "-z"][..], &revs].concat(), &mut files)?;
    Ok(files)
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
            files.push(FileChange::new(path, Some(first), kind));
        } else {
            files.push(FileChange::new(first, None, kind));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numstat_の名前の変更とバイナリ() {
        let stats = parse_numstat("-\t-\tb.bin\x001\t1\t\0old.txt\0新 しい.txt\0").unwrap();
        assert_eq!(stats["b.bin"], (None, None));
        assert_eq!(stats["新 しい.txt"], (Some(1), Some(1)));
        assert_eq!(stats.len(), 2);
    }

    #[test]
    fn name_status_の名前の変更は元のパスが先() {
        let files = parse_name_status("M\0a.txt\0R100\0古い.txt\0新しい.txt\0A\0b c.txt\0").unwrap();
        assert_eq!(files, vec![
            FileChange::new("a.txt".into(), None, ChangeKind::Modified),
            FileChange::new("新しい.txt".into(), Some("古い.txt".into()), ChangeKind::Renamed),
            FileChange::new("b c.txt".into(), None, ChangeKind::Added),
        ]);
    }

    #[test]
    fn 名前の変更は元のパスを続けて読む() {
        let files = parse_status("R  新しい名前.txt\0old name.txt\0 M a.txt\0?? 未追跡/b.txt\0UU c.txt\0").unwrap();
        assert_eq!(files, vec![
            FileChange::new("新しい名前.txt".into(), Some("old name.txt".into()), ChangeKind::Renamed),
            FileChange::new("a.txt".into(), None, ChangeKind::Modified),
            FileChange::new("未追跡/b.txt".into(), None, ChangeKind::Untracked),
            FileChange::new("c.txt".into(), None, ChangeKind::Conflicted),
        ]);
    }

    #[test]
    fn 追加してから作業ツリーで消したファイルは追加のまま() {
        assert_eq!(status_kind(b'A', b'M'), ChangeKind::Added);
        assert_eq!(status_kind(b'M', b'D'), ChangeKind::Deleted);
    }
}
