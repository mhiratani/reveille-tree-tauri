use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// Git のユーザー名とメールアドレス。設定されていない項目は null
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UserIdentity {
    pub name: Option<String>,
    pub email: Option<String>,
}

/// リポジトリとグローバルのユーザー設定
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UserConfig {
    pub local: UserIdentity,
    pub global: UserIdentity,
}

/// ユーザー名とメールアドレスを、リポジトリとグローバルのそれぞれで読む(設計書 §3 `read_user`、FR-CF-01、FR-CF-02)
pub fn read_user(git: &dyn GitRunner, repo: &Path) -> Result<UserConfig, GitError> {
    let read = |scope: &str| -> Result<UserIdentity, GitError> {
        Ok(UserIdentity { name: get(git, repo, scope, "user.name")?, email: get(git, repo, scope, "user.email")? })
    };
    Ok(UserConfig { local: read("--local")?, global: read("--global")? })
}

/// 設定の値を読む。設定されていなければ(終了コード 1)null
fn get(git: &dyn GitRunner, repo: &Path, scope: &str, key: &str) -> Result<Option<String>, GitError> {
    let out = git.run(repo, &["config", scope, "--get", key])?;
    if out.status.code() == Some(1) {
        return Ok(None);
    }
    Ok(Some(stdout_of(out)?.trim_end_matches(['\n', '\r']).to_string()))
}
