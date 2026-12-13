//! Git の操作(設計書 §4)。成功なら空の値、失敗なら `GitError` を返す。
//! 競合で止まった操作は `GitError::Conflict` にし、解決は利用者に任せる。

use std::path::Path;

use serde::Deserialize;
use ts_rs::TS;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner};

/// 操作を実行する。失敗したとき、マージされていないファイルが残っていれば競合として返す
fn op(git: &dyn GitRunner, repo: &Path, args: &[&str]) -> Result<(), GitError> {
    op_env(git, repo, args, &[])
}

fn op_env(git: &dyn GitRunner, repo: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<(), GitError> {
    let out = git.run_env(repo, args, env)?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
    let unmerged = git.run(repo, &["ls-files", "-u"])?;
    if unmerged.status.success() && !unmerged.stdout.is_empty() {
        return Err(GitError::Conflict { stderr });
    }
    Err(GitError::Failed { code: out.status.code(), stderr })
}

/// リモートへ接続する操作の環境変数。利用者が SSH のコマンドを決めていなければ、入力を待たずに失敗させる(設計書 §1.1)
fn network_env(git: &dyn GitRunner, repo: &Path) -> Result<Vec<(&'static str, &'static str)>, GitError> {
    if std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some() {
        return Ok(vec![]);
    }
    let configured = git.run(repo, &["config", "--get", "core.sshCommand"])?;
    if configured.status.success() {
        return Ok(vec![]);
    }
    Ok(vec![("GIT_SSH_COMMAND", "ssh -o BatchMode=yes")])
}

fn net_op(git: &dyn GitRunner, repo: &Path, args: &[&str]) -> Result<(), GitError> {
    let env = network_env(git, repo)?;
    op_env(git, repo, args, &env)
}

/// 設定の値を消す。もともと無ければ(終了コード 5)何もしない
pub(crate) fn unset_config(git: &dyn GitRunner, repo: &Path, scope: &str, key: &str) -> Result<(), GitError> {
    let out = git.run(repo, &["config", scope, "--unset-all", key])?;
    if out.status.success() || out.status.code() == Some(5) {
        Ok(())
    } else {
        stdout_of(out).map(|_| ())
    }
}

fn sign_flag(sign: bool) -> Option<&'static str> {
    if sign { Some("-S") } else { None }
}

// ---------- ブランチ ----------

/// ブランチを作る(FR-BR-01)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CreateBranch {
    pub name: String,
    /// 作る位置(コミット・参照)
    pub at: String,
    /// 作ったあとチェックアウトする
    pub checkout: bool,
    /// 同じ名前のブランチがあれば置き換える
    pub force: bool,
}

pub fn create_branch(git: &dyn GitRunner, repo: &Path, a: &CreateBranch) -> Result<(), GitError> {
    if a.force {
        op(git, repo, &["branch", "-f", &a.name, &a.at])?;
    } else {
        op(git, repo, &["branch", &a.name, &a.at])?;
    }
    if a.checkout {
        checkout(git, repo, &a.name)?;
    }
    Ok(())
}

/// ブランチかコミットをチェックアウトする(FR-BR-02、FR-CM-01)
pub fn checkout(git: &dyn GitRunner, repo: &Path, target: &str) -> Result<(), GitError> {
    op(git, repo, &["checkout", "-q", target, "--"])
}

/// リモート追跡ブランチ(`origin/x`)からローカルブランチを作ってチェックアウトする(FR-BR-03)
pub fn checkout_remote_branch(git: &dyn GitRunner, repo: &Path, remote_branch: &str, local_name: &str) -> Result<(), GitError> {
    op(git, repo, &["checkout", "-q", "-b", local_name, remote_branch, "--"])
}

/// ブランチ名を変える(FR-BR-04)
pub fn rename_branch(git: &dyn GitRunner, repo: &Path, old: &str, new: &str) -> Result<(), GitError> {
    op(git, repo, &["branch", "-m", old, new])
}

/// ブランチを削除する。`also_on_remotes` に挙げたリモートのブランチも削除する(FR-BR-05)
pub fn delete_branch(git: &dyn GitRunner, repo: &Path, name: &str, force: bool, also_on_remotes: &[String]) -> Result<(), GitError> {
    op(git, repo, &["branch", if force { "-D" } else { "-d" }, name])?;
    for remote in also_on_remotes {
        delete_remote_branch(git, repo, remote, name)?;
    }
    Ok(())
}

/// スカッシュしたときのコミットメッセージ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SquashMessage {
    /// 「Merge branch '<名前>'」の形
    Default,
    /// Git が用意する SQUASH_MSG(取り込んだコミットのメッセージの一覧)
    GitSquashMsg,
}

/// 現在のブランチにマージする(FR-BR-06、FR-CM-05)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Merge {
    pub target: String,
    pub no_fast_forward: bool,
    pub squash: bool,
    pub no_commit: bool,
    pub squash_message: SquashMessage,
    pub sign: bool,
}

pub fn merge(git: &dyn GitRunner, repo: &Path, a: &Merge) -> Result<(), GitError> {
    let mut args = vec!["merge", "--no-edit"];
    // --squash と --no-ff は一緒に使えない
    if a.squash {
        args.push("--squash");
    } else if a.no_fast_forward {
        args.push("--no-ff");
    }
    if a.no_commit && !a.squash {
        args.push("--no-commit");
    }
    args.extend(sign_flag(a.sign));
    args.push(&a.target);
    op(git, repo, &args)?;
    if a.squash && !a.no_commit {
        commit_squash(git, repo, a.squash_message, &format!("Merge branch '{}'", a.target), a.sign)?;
    }
    Ok(())
}

/// スカッシュで取り込んだ変更をコミットする。取り込む変更がなければ何もしない
fn commit_squash(git: &dyn GitRunner, repo: &Path, message: SquashMessage, default: &str, sign: bool) -> Result<(), GitError> {
    if git.run(repo, &["diff", "--cached", "--quiet"])?.status.success() {
        return Ok(());
    }
    let mut args = vec!["commit", "-q"];
    match message {
        SquashMessage::Default => args.extend(["-m", default]),
        SquashMessage::GitSquashMsg => args.push("--no-edit"),
    }
    args.extend(sign_flag(sign));
    op(git, repo, &args)
}

/// 現在のブランチを `onto` の上にリベースする(FR-BR-07、FR-CM-06)
pub fn rebase(git: &dyn GitRunner, repo: &Path, onto: &str, ignore_date: bool, sign: bool) -> Result<(), GitError> {
    let mut args = vec!["rebase"];
    if ignore_date {
        args.push("--ignore-date");
    }
    args.extend(sign_flag(sign));
    args.push(onto);
    op(git, repo, &args)
}

/// 強制プッシュの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PushForce {
    None,
    WithLease,
    Force,
}

/// ブランチをリモートにプッシュする(FR-BR-08)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PushBranch {
    pub name: String,
    pub remotes: Vec<String>,
    pub set_upstream: bool,
    pub force: PushForce,
}

pub fn push_branch(git: &dyn GitRunner, repo: &Path, a: &PushBranch) -> Result<(), GitError> {
    for remote in &a.remotes {
        let mut args = vec!["push", remote.as_str(), a.name.as_str()];
        if a.set_upstream {
            args.push("--set-upstream");
        }
        match a.force {
            PushForce::None => {}
            PushForce::WithLease => args.push("--force-with-lease"),
            PushForce::Force => args.push("--force"),
        }
        net_op(git, repo, &args)?;
    }
    Ok(())
}

/// リモートのブランチを削除する(FR-BR-09)
pub fn delete_remote_branch(git: &dyn GitRunner, repo: &Path, remote: &str, name: &str) -> Result<(), GitError> {
    net_op(git, repo, &["push", remote, "--delete", name])
}

/// リモートのブランチを、同じ名前のローカルブランチにフェッチする(FR-BR-10)
pub fn fetch_into_branch(git: &dyn GitRunner, repo: &Path, remote: &str, name: &str, force: bool) -> Result<(), GitError> {
    let refspec = format!("{}:{}", name, name);
    let mut args = vec!["fetch"];
    if force {
        args.push("-f");
    }
    args.extend([remote, refspec.as_str()]);
    net_op(git, repo, &args)
}

/// リモートのブランチを現在のブランチにプルする(FR-BR-11)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Pull {
    pub remote: String,
    pub name: String,
    pub no_fast_forward: bool,
    pub squash: bool,
    pub squash_message: SquashMessage,
    pub sign: bool,
}

pub fn pull(git: &dyn GitRunner, repo: &Path, a: &Pull) -> Result<(), GitError> {
    // 利用者の pull.rebase の設定に関わらずマージで取り込む
    let mut args = vec!["pull", "--no-rebase", "--no-edit"];
    if a.squash {
        args.push("--squash");
    } else if a.no_fast_forward {
        args.push("--no-ff");
    }
    args.extend(sign_flag(a.sign));
    args.extend([a.remote.as_str(), a.name.as_str()]);
    net_op(git, repo, &args)?;
    if a.squash {
        commit_squash(git, repo, a.squash_message, &format!("Merge branch '{}' of {}", a.name, a.remote), a.sign)?;
    }
    Ok(())
}

/// アーカイブの形式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ArchiveFormat {
    Zip,
    Tar,
}

/// 参照の内容をアーカイブに書き出す(FR-BR-13)
pub fn archive(git: &dyn GitRunner, repo: &Path, target: &str, format: ArchiveFormat, output: &Path) -> Result<(), GitError> {
    let format = match format {
        ArchiveFormat::Zip => "--format=zip",
        ArchiveFormat::Tar => "--format=tar",
    };
    let output = output.to_string_lossy();
    op(git, repo, &["archive", format, "-o", &output, target])
}

// ---------- タグ ----------

/// タグを付ける(FR-TG-01)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AddTag {
    pub name: String,
    pub at: String,
    /// 注釈付き。false なら軽量タグ
    pub annotated: bool,
    pub message: String,
    pub force: bool,
    /// 付けたあとプッシュするリモート
    pub push_to: Vec<String>,
    /// 注釈付きタグに署名する
    pub sign: bool,
}

pub fn add_tag(git: &dyn GitRunner, repo: &Path, a: &AddTag) -> Result<(), GitError> {
    let mut args = vec!["tag"];
    if a.force {
        args.push("-f");
    }
    if a.annotated {
        args.extend([if a.sign { "-s" } else { "-a" }, "-m", a.message.as_str()]);
    }
    args.extend([a.name.as_str(), a.at.as_str()]);
    op(git, repo, &args)?;
    push_tag(git, repo, &a.name, &a.push_to)
}

/// タグを削除する。`also_on_remotes` に挙げたリモートのタグも削除する(FR-TG-02)
pub fn delete_tag(git: &dyn GitRunner, repo: &Path, name: &str, also_on_remotes: &[String]) -> Result<(), GitError> {
    op(git, repo, &["tag", "-d", name])?;
    let refname = format!("refs/tags/{}", name);
    for remote in also_on_remotes {
        net_op(git, repo, &["push", remote, "--delete", &refname])?;
    }
    Ok(())
}

/// タグをリモートにプッシュする(FR-TG-03)
pub fn push_tag(git: &dyn GitRunner, repo: &Path, name: &str, remotes: &[String]) -> Result<(), GitError> {
    let refname = format!("refs/tags/{}", name);
    for remote in remotes {
        net_op(git, repo, &["push", remote, &refname])?;
    }
    Ok(())
}

// ---------- コミット ----------

/// チェリーピックする(FR-CM-02)。`mainline` はマージコミットのときに使う親の番号(1 から)
#[derive(Debug, Clone, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CherryPick {
    pub hash: String,
    pub record_origin: bool,
    pub no_commit: bool,
    pub mainline: Option<u32>,
    pub sign: bool,
}

pub fn cherry_pick(git: &dyn GitRunner, repo: &Path, a: &CherryPick) -> Result<(), GitError> {
    let mainline = a.mainline.map(|m| m.to_string());
    let mut args = vec!["cherry-pick"];
    if a.record_origin {
        args.push("-x");
    }
    if a.no_commit {
        args.push("--no-commit");
    }
    if let Some(m) = &mainline {
        args.extend(["-m", m.as_str()]);
    }
    args.extend(sign_flag(a.sign));
    args.push(&a.hash);
    op(git, repo, &args)
}

/// コミットを打ち消すコミットを作る(FR-CM-03)
pub fn revert(git: &dyn GitRunner, repo: &Path, hash: &str, mainline: Option<u32>, sign: bool) -> Result<(), GitError> {
    let mainline = mainline.map(|m| m.to_string());
    let mut args = vec!["revert", "--no-edit"];
    if let Some(m) = &mainline {
        args.extend(["-m", m.as_str()]);
    }
    args.extend(sign_flag(sign));
    args.push(hash);
    op(git, repo, &args)
}

/// 現在のブランチからコミットを取り除く(FR-CM-04)
pub fn drop_commit(git: &dyn GitRunner, repo: &Path, hash: &str, sign: bool) -> Result<(), GitError> {
    let parent = format!("{}^", hash);
    let mut args = vec!["rebase"];
    args.extend(sign_flag(sign));
    args.extend(["--onto", parent.as_str(), hash]);
    op(git, repo, &args)
}

/// リセットの種類
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

/// 現在のブランチを `to` まで戻す。`to` が HEAD なら未コミットの変更を取り消す(FR-CM-07、FR-WT-01)
pub fn reset(git: &dyn GitRunner, repo: &Path, to: &str, mode: ResetMode) -> Result<(), GitError> {
    let mode = match mode {
        ResetMode::Soft => "--soft",
        ResetMode::Mixed => "--mixed",
        ResetMode::Hard => "--hard",
    };
    op(git, repo, &["reset", "-q", mode, to, "--"])
}

// ---------- スタッシュと作業ツリー ----------

/// 未コミットの変更をスタッシュする(FR-ST-01)
pub fn stash_push(git: &dyn GitRunner, repo: &Path, message: &str, include_untracked: bool) -> Result<(), GitError> {
    let mut args = vec!["stash", "push", "-q"];
    if include_untracked {
        args.push("--include-untracked");
    }
    if !message.is_empty() {
        args.extend(["--message", message]);
    }
    op(git, repo, &args)
}

fn stash_ref(index: u32) -> String {
    format!("stash@{{{}}}", index)
}

/// スタッシュを適用する(FR-ST-02)
pub fn stash_apply(git: &dyn GitRunner, repo: &Path, index: u32, restore_index: bool) -> Result<(), GitError> {
    let r = stash_ref(index);
    let mut args = vec!["stash", "apply", "-q"];
    if restore_index {
        args.push("--index");
    }
    args.push(&r);
    op(git, repo, &args)
}

/// スタッシュをポップする(FR-ST-03)
pub fn stash_pop(git: &dyn GitRunner, repo: &Path, index: u32, restore_index: bool) -> Result<(), GitError> {
    let r = stash_ref(index);
    let mut args = vec!["stash", "pop", "-q"];
    if restore_index {
        args.push("--index");
    }
    args.push(&r);
    op(git, repo, &args)
}

/// スタッシュを削除する(FR-ST-04)
pub fn stash_drop(git: &dyn GitRunner, repo: &Path, index: u32) -> Result<(), GitError> {
    op(git, repo, &["stash", "drop", "-q", &stash_ref(index)])
}

/// スタッシュからブランチを作る(FR-ST-05)
pub fn stash_branch(git: &dyn GitRunner, repo: &Path, index: u32, name: &str) -> Result<(), GitError> {
    op(git, repo, &["stash", "branch", name, &stash_ref(index)])
}

/// 未追跡のファイルを削除する。`directories` なら未追跡のフォルダも削除する(FR-WT-02)
pub fn clean_untracked(git: &dyn GitRunner, repo: &Path, directories: bool) -> Result<(), GitError> {
    op(git, repo, &["clean", "-q", if directories { "-fd" } else { "-f" }])
}

/// ファイルをあるリビジョンの内容に戻す(FR-DT-09)
pub fn restore_file(git: &dyn GitRunner, repo: &Path, rev: &str, path: &str) -> Result<(), GitError> {
    op(git, repo, &["checkout", rev, "--", path])
}

/// commit-graph を作り、前の commit-graph に無いコミットを足す(FR-HS-20)。並び順を付けた履歴の先頭を、履歴全体をたどらずに読めるようにする
pub fn write_commit_graph(git: &dyn GitRunner, repo: &Path) -> Result<(), GitError> {
    op(git, repo, &["commit-graph", "write", "--reachable", "--split", "--no-progress"])
}

// ---------- リモート ----------

/// フェッチする。`remote` が null ならすべてのリモート(FR-RM-01、FR-RM-02)
pub fn fetch(git: &dyn GitRunner, repo: &Path, remote: Option<&str>, prune: bool, prune_tags: bool) -> Result<(), GitError> {
    let mut args = vec!["fetch", remote.unwrap_or("--all")];
    if prune {
        args.push("--prune");
    }
    if prune_tags {
        args.push("--prune-tags");
    }
    net_op(git, repo, &args)
}

/// URL のリポジトリを `dest` にクローンする(FR-RP-09)。`dest` は無いか空のフォルダに限る
pub fn clone_repo(git: &dyn GitRunner, url: &str, dest: &Path) -> Result<(), GitError> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('-') {
        return Err(GitError::InvalidInput { detail: "クローンする URL が正しくありません".to_string() });
    }
    if dest.exists() && std::fs::read_dir(dest).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(GitError::InvalidInput { detail: format!("{} は空のフォルダではありません", dest.display()) });
    }
    let parent = dest.parent().filter(|p| p.is_dir()).ok_or_else(|| GitError::InvalidInput { detail: "保存先のフォルダがありません".to_string() })?;
    let dest = dest.to_string_lossy();
    net_op(git, parent, &["clone", "-q", "--", url, &dest])
}

/// リモートを追加する。`push_url` があればプッシュ用の URL を別にする(FR-RM-03)
pub fn add_remote(git: &dyn GitRunner, repo: &Path, name: &str, fetch_url: &str, push_url: Option<&str>, fetch_now: bool) -> Result<(), GitError> {
    op(git, repo, &["remote", "add", name, fetch_url])?;
    if let Some(push) = push_url {
        op(git, repo, &["remote", "set-url", "--push", name, push])?;
    }
    if fetch_now {
        fetch(git, repo, Some(name), false, false)?;
    }
    Ok(())
}

/// リモートの名前と URL を変える。`push_url` が null ならプッシュ用の URL をフェッチ用と同じに戻す(FR-RM-04)
pub fn edit_remote(git: &dyn GitRunner, repo: &Path, old: &str, new: &str, fetch_url: &str, push_url: Option<&str>) -> Result<(), GitError> {
    if old != new {
        op(git, repo, &["remote", "rename", old, new])?;
    }
    op(git, repo, &["remote", "set-url", new, fetch_url])?;
    match push_url {
        Some(push) => op(git, repo, &["remote", "set-url", "--push", new, push]),
        None => unset_config(git, repo, "--local", &format!("remote.{}.pushurl", new)),
    }
}

/// リモートを削除する(FR-RM-05)
pub fn remove_remote(git: &dyn GitRunner, repo: &Path, name: &str) -> Result<(), GitError> {
    op(git, repo, &["remote", "remove", name])
}

/// リモートにもう無いリモート追跡ブランチを消す(FR-RM-06)
pub fn prune_remote(git: &dyn GitRunner, repo: &Path, name: &str) -> Result<(), GitError> {
    net_op(git, repo, &["remote", "prune", name])
}

// ---------- ユーザー ----------

/// 設定の範囲
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ConfigScope {
    Local,
    Global,
}

pub(crate) fn scope_flag(scope: ConfigScope) -> &'static str {
    match scope {
        ConfigScope::Local => "--local",
        ConfigScope::Global => "--global",
    }
}

/// ユーザー名とメールアドレスを設定する(FR-CF-01)
pub fn set_user(git: &dyn GitRunner, repo: &Path, scope: ConfigScope, name: &str, email: &str) -> Result<(), GitError> {
    op(git, repo, &["config", scope_flag(scope), "user.name", name])?;
    op(git, repo, &["config", scope_flag(scope), "user.email", email])
}

/// ユーザー名とメールアドレスの設定を消す(FR-CF-01)
pub fn unset_user(git: &dyn GitRunner, repo: &Path, scope: ConfigScope) -> Result<(), GitError> {
    unset_config(git, repo, scope_flag(scope), "user.name")?;
    unset_config(git, repo, scope_flag(scope), "user.email")
}
