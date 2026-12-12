use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::repo::read_head;
use crate::runner::stdout_of;
use crate::{GitError, GitRunner, Head};

/// 参照の一覧(設計書 §2.1)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Refs {
    pub head: Head,
    pub branches: Vec<Branch>,
    pub remote_branches: Vec<RemoteBranch>,
    pub tags: Vec<Tag>,
    pub remotes: Vec<Remote>,
}

/// ローカルブランチ
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Branch {
    pub name: String,
    pub hash: String,
    /// 上流ブランチ(`origin/main` の形)。なければ null
    pub upstream: Option<String>,
}

/// リモート追跡ブランチ。リモートの HEAD は `name` が `HEAD`
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RemoteBranch {
    pub remote: String,
    pub name: String,
    pub hash: String,
}

/// タグ。`hash` は指しているコミット
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Tag {
    pub name: String,
    pub hash: String,
    pub annotated: bool,
}

/// リモート。`push_url` はフェッチ用と同じなら null
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: Option<String>,
}

/// ブランチ・リモート追跡ブランチ・タグ・リモートを読む(設計書 §3 `list_refs`、FR-HS-02)
pub fn list_refs(git: &dyn GitRunner, repo: &Path) -> Result<Refs, GitError> {
    let head = read_head(git, repo)?;
    let remotes = list_remotes(git, repo)?;
    // 参照名に改行と NUL は使えないので、1行1参照・NUL 区切りで読む
    let out = stdout_of(git.run(repo, &[
        "for-each-ref",
        "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(*objectname)%00%(upstream:short)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ])?)?;
    let mut refs = Refs { head, branches: vec![], remote_branches: vec![], tags: vec![], remotes: vec![] };
    for line in out.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.split('\0').collect();
        if f.len() != 5 {
            return Err(GitError::Parse { detail: format!("for-each-ref: {:?}", line) });
        }
        let (refname, hash, objtype, peeled, upstream) = (f[0], f[1], f[2], f[3], f[4]);
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            refs.branches.push(Branch { name: name.into(), hash: hash.into(), upstream: non_empty(upstream) });
        } else if let Some(rest) = refname.strip_prefix("refs/remotes/") {
            if let Some((remote, name)) = split_remote(rest, &remotes) {
                refs.remote_branches.push(RemoteBranch { remote, name, hash: hash.into() });
            }
        } else if let Some(name) = refname.strip_prefix("refs/tags/") {
            // 注釈付きタグは、タグのオブジェクトではなく指しているコミットを返す
            let annotated = objtype == "tag";
            let target = if annotated && !peeled.is_empty() { peeled } else { hash };
            refs.tags.push(Tag { name: name.into(), hash: target.into(), annotated });
        }
    }
    refs.remotes = remotes;
    Ok(refs)
}

/// ブランチの一覧に出す、ブランチと最後のコミットの情報
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BranchSummary {
    /// ブランチ名。リモート追跡ブランチはリモート名を除いた名前
    pub name: String,
    /// リモート追跡ブランチならリモート名。ローカルブランチは null
    pub remote: Option<String>,
    pub hash: String,
    /// 上流ブランチ(`origin/main` の形)。ローカルブランチで設定があるときだけ
    pub upstream: Option<String>,
    /// 最後のコミットの件名・作成者・コミット日時(Unix 時刻・秒)
    pub subject: String,
    pub author_name: String,
    pub commit_time: i64,
}

/// ブランチとリモート追跡ブランチを、最後のコミットが新しい順に読む(設計書 §3 `list_branch_summaries`、FR-BR-02)。
/// リモートの HEAD は除く
pub fn list_branch_summaries(git: &dyn GitRunner, repo: &Path) -> Result<Vec<BranchSummary>, GitError> {
    let remotes = list_remotes(git, repo)?;
    let out = stdout_of(git.run(repo, &[
        "for-each-ref",
        "--sort=-committerdate",
        "--format=%(refname)%00%(objectname)%00%(upstream:short)%00%(committerdate:unix)%00%(authorname)%00%(contents:subject)",
        "refs/heads",
        "refs/remotes",
    ])?)?;
    let mut list = vec![];
    for line in out.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = line.splitn(6, '\0').collect();
        if f.len() != 6 {
            return Err(GitError::Parse { detail: format!("for-each-ref: {:?}", line) });
        }
        let (name, remote) = if let Some(name) = f[0].strip_prefix("refs/heads/") {
            (name.to_string(), None)
        } else if let Some((remote, name)) = f[0].strip_prefix("refs/remotes/").and_then(|r| split_remote(r, &remotes)) {
            if name == "HEAD" {
                continue;
            }
            (name, Some(remote))
        } else {
            continue;
        };
        list.push(BranchSummary {
            name,
            remote,
            hash: f[1].into(),
            upstream: non_empty(f[2]),
            commit_time: f[3].parse().map_err(|_| GitError::Parse { detail: format!("for-each-ref の日時: {:?}", f[3]) })?,
            author_name: f[4].into(),
            subject: f[5].into(),
        });
    }
    Ok(list)
}

/// `remote -v` の出力からリモートを読む
fn list_remotes(git: &dyn GitRunner, repo: &Path) -> Result<Vec<Remote>, GitError> {
    let out = stdout_of(git.run(repo, &["remote", "-v"])?)?;
    let mut remotes: Vec<Remote> = vec![];
    for line in out.lines() {
        let Some((name, rest)) = line.split_once('\t') else { continue };
        let (url, kind) = if let Some(u) = rest.strip_suffix(" (fetch)") {
            (u, "fetch")
        } else if let Some(u) = rest.strip_suffix(" (push)") {
            (u, "push")
        } else {
            continue;
        };
        let idx = match remotes.iter().position(|r| r.name == name) {
            Some(i) => i,
            None => {
                remotes.push(Remote { name: name.into(), fetch_url: String::new(), push_url: None });
                remotes.len() - 1
            }
        };
        let r = &mut remotes[idx];
        if kind == "fetch" {
            r.fetch_url = url.into();
        } else {
            r.push_url = Some(url.into());
        }
    }
    for r in remotes.iter_mut() {
        if r.push_url.as_deref() == Some(r.fetch_url.as_str()) {
            r.push_url = None;
        }
    }
    Ok(remotes)
}

/// `origin/feature/x` を、登録されているリモート名で `origin` と `feature/x` に分ける。リモート名にも `/` を使えるので、長い名前から合わせる
fn split_remote(rest: &str, remotes: &[Remote]) -> Option<(String, String)> {
    remotes
        .iter()
        .filter_map(|r| rest.strip_prefix(r.name.as_str()).and_then(|s| s.strip_prefix('/')).map(|name| (r.name.len(), r.name.clone(), name.to_string())))
        .max_by_key(|(len, _, _)| *len)
        .map(|(_, remote, name)| (remote, name))
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() { None } else { Some(s.to_string()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn remote(name: &str) -> Remote {
        Remote { name: name.into(), fetch_url: String::new(), push_url: None }
    }

    #[test]
    fn リモート名に斜線を含んでも長い名前から合わせる() {
        let remotes = [remote("origin"), remote("team/origin")];
        assert_eq!(split_remote("team/origin/main", &remotes), Some(("team/origin".into(), "main".into())));
        assert_eq!(split_remote("origin/feature/x", &remotes), Some(("origin".into(), "feature/x".into())));
        assert_eq!(split_remote("unknown/main", &remotes), None);
    }
}
