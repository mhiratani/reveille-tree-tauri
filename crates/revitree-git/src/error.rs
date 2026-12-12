use serde::Serialize;
use ts_rs::TS;

/// Git の操作の失敗(設計書 §2.5)
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[ts(export)]
pub enum GitError {
    #[error("git が見つからない")]
    GitNotFound,
    #[error("Git が古い ({found})")]
    UnsupportedGitVersion { found: String },
    #[error("リポジトリではない")]
    NotARepository,
    #[error("git が終了コード {code:?} で失敗した: {stderr}")]
    Failed { code: Option<i32>, stderr: String },
    #[error("競合した: {stderr}")]
    Conflict { stderr: String },
    #[error("git の出力を解析できない: {detail}")]
    Parse { detail: String },
    #[error("入出力に失敗した: {detail}")]
    Io { detail: String },
    #[error("差分エディタが設定されていない")]
    DiffToolNotConfigured,
    #[error("SSH でつながらない: {detail}")]
    SshFailed { detail: String },
    #[error("SSH 先に git が無い")]
    RemoteGitNotFound,
    #[error("SSH 先のリポジトリでは行えない")]
    NotSupportedOverSsh,
    #[error("入力が正しくない: {detail}")]
    InvalidInput { detail: String },
}
