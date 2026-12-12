use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::runner::stdout_bytes;
use crate::{GitError, GitRunner};

/// ファイルの中身(設計書 §2.3)。バイナリなら `text` は null
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileContent {
    pub text: Option<String>,
    pub binary: bool,
    /// 読み取りに使った文字コード
    pub encoding: String,
}

/// あるリビジョンのファイルを読む。`rev` が null なら作業ツリーのファイル(設計書 §3 `file_at`、FR-DT-05〜07)。
/// `path` はリポジトリの最上位からのパス
pub fn file_at(git: &dyn GitRunner, repo: &Path, rev: Option<&str>, path: &str) -> Result<FileContent, GitError> {
    let bytes = match rev {
        Some(rev) => stdout_bytes(git.run(repo, &["show", &format!("{}:{}", rev, path)])?)?,
        None => std::fs::read(repo.join(path)).map_err(|e| GitError::Io { detail: e.to_string() })?,
    };
    Ok(decode(&bytes))
}

/// 先頭 8000 バイトに NUL があればバイナリとみなす(Git と同じ判定)。文字コードは UTF-8 だけを扱う
fn decode(bytes: &[u8]) -> FileContent {
    if bytes[..bytes.len().min(8000)].contains(&0) {
        return FileContent { text: None, binary: true, encoding: String::new() };
    }
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    FileContent { text: Some(String::from_utf8_lossy(body).into_owned()), binary: false, encoding: "utf-8".into() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn バイナリと_bom() {
        assert!(decode(b"PNG\0\x01").binary);
        assert_eq!(decode(b"\xEF\xBB\xBF\xE3\x81\x82").text.as_deref(), Some("あ"));
    }
}
