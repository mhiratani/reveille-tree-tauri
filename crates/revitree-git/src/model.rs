use serde::Serialize;
use ts_rs::TS;

/// 開いたリポジトリ(設計書 §2.1)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RepoInfo {
    /// 作業ツリーの最上位のフォルダ
    pub root: String,
    pub head: Head,
}

/// HEAD の状態
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum Head {
    /// ブランチをチェックアウトしている
    Branch { name: String },
    /// HEAD が切り離されている
    Detached { hash: String },
    /// まだコミットのないブランチ
    Unborn { name: String },
}
