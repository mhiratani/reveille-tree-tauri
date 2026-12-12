use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ops::{scope_flag, unset_config};
use crate::runner::stdout_of;
use crate::{ConfigScope, GitError, GitRunner};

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

/// Git の設定の一覧を読む(設計書 §3 `read_config`、FR-CF-02)。`scope` が null なら、すべての範囲を合わせた有効な値。
/// キーは Git が返すとおり(セクション名と変数名は小文字)。同じキーが複数あれば最後の値にする
pub fn read_config(git: &dyn GitRunner, repo: &Path, scope: Option<ConfigScope>) -> Result<BTreeMap<String, String>, GitError> {
    let mut args = vec!["config"];
    if let Some(scope) = scope {
        args.push(scope_flag(scope));
    }
    args.extend(["-z", "--list"]);
    let out = git.run(repo, &args)?;
    // グローバルの設定ファイルがまだ無いと失敗する。そのときは何も設定されていないとみなす
    if !out.status.success() && scope == Some(ConfigScope::Global) && out.stdout.is_empty() {
        return Ok(BTreeMap::new());
    }
    Ok(parse_config_list(&stdout_of(out)?))
}

/// `config -z --list` の出力(`キー\n値\0` の並び)を読む。値の無いキー(`キー\0`)は空文字にする
fn parse_config_list(text: &str) -> BTreeMap<String, String> {
    text.split('\0')
        .filter(|e| !e.is_empty())
        .map(|e| match e.split_once('\n') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (e.to_string(), String::new()),
        })
        .collect()
}

/// 設定の変更。`value` が null なら消す
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConfigChange {
    pub key: String,
    pub value: Option<String>,
}

/// Git の設定を書き換える(設計書 §4 `write_config`、FR-CF-01)。同じキーが複数あっても1つの値に置き換える
pub fn write_config(git: &dyn GitRunner, repo: &Path, scope: ConfigScope, changes: &[ConfigChange]) -> Result<(), GitError> {
    for c in changes {
        // キーを git のオプションとして読ませない
        if c.key.is_empty() || c.key.starts_with('-') || !c.key.contains('.') {
            return Err(GitError::InvalidInput { detail: format!("設定のキーが正しくありません: {}", c.key) });
        }
        match &c.value {
            Some(v) => {
                let out = git.run(repo, &["config", scope_flag(scope), "--replace-all", &c.key, v])?;
                stdout_of(out)?;
            }
            None => unset_config(git, repo, scope_flag(scope), &c.key)?,
        }
    }
    Ok(())
}

/// 差分エディタとして選べるツール
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DiffTool {
    pub name: String,
    pub description: String,
    /// この PC で使えるか(Git が実行ファイルを見つけたか)
    pub available: bool,
}

/// Git が知っている差分ツールの一覧(FR-DT-15)。`difftool --tool-help` の出力のうち、字下げされた行をツールとして読む。
/// 最初の字下げの塊が使えるツール、2つめが使えないツール
pub fn list_diff_tools(git: &dyn GitRunner, repo: &Path) -> Result<Vec<DiffTool>, GitError> {
    let out = git.run(repo, &["difftool", "--tool-help"])?;
    Ok(parse_tool_help(&String::from_utf8_lossy(&out.stdout)))
}

fn parse_tool_help(text: &str) -> Vec<DiffTool> {
    let mut tools = Vec::new();
    let mut block = 0;
    let mut in_block = false;
    for line in text.lines() {
        let indented = line.starts_with('\t') || line.starts_with("  ");
        if indented && !line.trim().is_empty() {
            if !in_block {
                block += 1;
                in_block = true;
            }
            let t = line.trim();
            let (name, desc) = t.split_once(char::is_whitespace).map(|(n, d)| (n, d.trim())).unwrap_or((t, ""));
            tools.push(DiffTool { name: name.to_string(), description: desc.to_string(), available: block == 1 });
        } else {
            in_block = false;
        }
    }
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 設定の一覧() {
        let m = parse_config_list("user.name\n名前\0core.bare\0a.b\nx\0a.b\ny\0");
        assert_eq!(m.get("user.name").map(String::as_str), Some("名前"));
        assert_eq!(m.get("core.bare").map(String::as_str), Some(""));
        assert_eq!(m.get("a.b").map(String::as_str), Some("y"));
    }

    #[test]
    fn 差分ツールの一覧() {
        let text = "'git difftool --tool=<tool>' may be set to one of the following:\n\t\tvscode           Use Visual Studio Code (requires a graphical session)\n\t\twinmerge         Use WinMerge\n\nThe following tools are valid, but not currently available:\n\t\tmeld             Use Meld\n\nSome of the tools listed above only work in a windowed\nenvironment.\n";
        let t = parse_tool_help(text);
        assert_eq!(t.iter().map(|x| (x.name.as_str(), x.available)).collect::<Vec<_>>(), [("vscode", true), ("winmerge", true), ("meld", false)]);
        assert_eq!(t[1].description, "Use WinMerge");
    }
}
