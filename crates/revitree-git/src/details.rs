use std::path::Path;

use serde::Serialize;
use ts_rs::TS;

use crate::files::{add_stats, parse_name_status};
use crate::log::parse_commit_fields;
use crate::runner::stdout_of;
use crate::{Commit, FileChange, GitError, GitRunner};

/// コミットの詳細(設計書 §2.2)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CommitDetails {
    pub commit: Commit,
    /// メッセージの全文
    pub body: String,
    /// 署名した人。署名を読まないとき・署名がないときは null
    pub signer: Option<String>,
    /// 最初の親(親がなければ空の状態)から変わったファイル
    pub files: Vec<FileChange>,
}

/// 注釈付きタグの中身
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TagDetails {
    pub name: String,
    pub target_hash: String,
    pub tagger_name: String,
    pub tagger_email: String,
    pub time: i64,
    pub message: String,
    /// 署名が付いているか
    pub signed: bool,
}

/// コミットの詳細と変わったファイルを読む(設計書 §3 `commit_details`、FR-DT-01)
pub fn commit_details(git: &dyn GitRunner, repo: &Path, hash: &str, mailmap: bool, signature: bool) -> Result<CommitDetails, GitError> {
    let names = if mailmap { "%aN%x00%aE%x00%at%x00%cN%x00%cE%x00%ct" } else { "%an%x00%ae%x00%at%x00%cn%x00%ce%x00%ct" };
    let sig = if signature { "%G?%x00%GS" } else { "%x00" };
    let format = format!("--format=%H%x00%P%x00{}%x00{}%x00%s%x00%B", names, sig);
    let out = stdout_of(git.run(repo, &["show", "-s", &format, hash, "--"])?)?;
    let f: Vec<&str> = out.splitn(12, '\0').collect();
    if f.len() != 12 {
        return Err(GitError::Parse { detail: format!("show: {:?}", out) });
    }
    // 署名者の項目を除いた並びは list_commits と同じ
    let commit = parse_commit_fields(&[f[0], f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[10]])?;
    let signer = if f[9].is_empty() { None } else { Some(f[9].to_string()) };
    let body = f[11].trim_end_matches(['\n', '\r']).to_string();
    // マージコミットは最初の親との差を見せる。親がなければ空の状態から作られたファイルになる
    let revs: Vec<&str> = match commit.parents.first() {
        Some(parent) => vec![parent, hash, "--"],
        None => vec!["--root", "--no-commit-id", hash, "--"],
    };
    let mut files = parse_name_status(&stdout_of(git.run(repo, &[&["diff-tree", "-r", "-M", "-z", "--name-status"][..], &revs].concat())?)?)?;
    add_stats(git, repo, &[&["diff-tree", "-r", "-M", "-z", "--numstat"][..], &revs].concat(), &mut files)?;
    Ok(CommitDetails { commit, body, signer, files })
}

/// タグの中身を読む。軽量タグなら null(設計書 §3 `tag_details`、FR-DT-11)
pub fn tag_details(git: &dyn GitRunner, repo: &Path, name: &str) -> Result<Option<TagDetails>, GitError> {
    let refname = format!("refs/tags/{}", name);
    let format = "--format=%(objecttype)%00%(*objectname)%00%(taggername)%00%(taggeremail)%00%(taggerdate:unix)%00%(contents:signature)%00%(contents)";
    let out = stdout_of(git.run(repo, &["for-each-ref", format, &refname])?)?;
    if out.is_empty() {
        return Err(GitError::Failed { code: None, stderr: format!("タグ {} がない", name) });
    }
    let f: Vec<&str> = out.splitn(7, '\0').collect();
    if f.len() != 7 {
        return Err(GitError::Parse { detail: format!("for-each-ref: {:?}", out) });
    }
    if f[0] != "tag" {
        return Ok(None);
    }
    // %(contents) は署名も含むので、署名の部分を取り除く
    let contents = f[6].strip_suffix('\n').unwrap_or(f[6]);
    let message = contents.strip_suffix(f[5]).unwrap_or(contents).trim_end().to_string();
    Ok(Some(TagDetails {
        name: name.into(),
        target_hash: f[1].into(),
        tagger_name: f[2].into(),
        tagger_email: f[3].trim_start_matches('<').trim_end_matches('>').into(),
        time: f[4].parse().map_err(|_| GitError::Parse { detail: format!("taggerdate: {:?}", f[4]) })?,
        message,
        signed: !f[5].is_empty(),
    }))
}
