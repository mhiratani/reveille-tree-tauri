//! 画面から呼ぶ command。revitree-git の関数をそのまま渡す(設計書 §1)。
//! Git の実行は待つことがあるので、どれも別スレッドで動かす(`async`)。

use std::path::Path;
use std::sync::OnceLock;

use revitree_git::{
    AddTag, ArchiveFormat, BranchSummary, CherryPick, CommitDetails, CommitPage, FileDiff, ConfigScope, CreateBranch, FileChange, FileContent, GitError, LocalGit, LogQuery, Merge, PushBranch, Pull, Refs,
    RepoInfo, ResetMode, Stash, TagDetails, UserConfig,
};
use tauri::State;

/// git の実行口。最初に使うときに版を確かめて作る
#[derive(Default)]
pub struct Git(OnceLock<Result<LocalGit, GitError>>);

fn git<'a>(s: &'a State<Git>) -> Result<&'a LocalGit, GitError> {
    s.0.get_or_init(LocalGit::new).as_ref().map_err(|e| e.clone())
}

#[tauri::command(async)]
pub fn open_repo(s: State<Git>, path: String) -> Result<RepoInfo, GitError> {
    revitree_git::open_repo(git(&s)?, Path::new(&path))
}

#[tauri::command(async)]
pub fn list_refs(s: State<Git>, repo: String) -> Result<Refs, GitError> {
    revitree_git::list_refs(git(&s)?, Path::new(&repo))
}

#[tauri::command(async)]
pub fn list_branch_summaries(s: State<Git>, repo: String) -> Result<Vec<BranchSummary>, GitError> {
    revitree_git::list_branch_summaries(git(&s)?, Path::new(&repo))
}

#[tauri::command(async)]
pub fn list_commits(s: State<Git>, repo: String, query: LogQuery) -> Result<CommitPage, GitError> {
    revitree_git::list_commits(git(&s)?, Path::new(&repo), &query)
}

#[tauri::command(async)]
pub fn list_stashes(s: State<Git>, repo: String) -> Result<Vec<Stash>, GitError> {
    revitree_git::list_stashes(git(&s)?, Path::new(&repo))
}

#[tauri::command(async)]
pub fn working_changes(s: State<Git>, repo: String, untracked: bool) -> Result<Vec<FileChange>, GitError> {
    revitree_git::working_changes(git(&s)?, Path::new(&repo), untracked)
}

#[tauri::command(async)]
pub fn commit_details(s: State<Git>, repo: String, hash: String, mailmap: bool, signature: bool) -> Result<CommitDetails, GitError> {
    revitree_git::commit_details(git(&s)?, Path::new(&repo), &hash, mailmap, signature)
}

#[tauri::command(async)]
pub fn compare(s: State<Git>, repo: String, from: String, to: Option<String>) -> Result<Vec<FileChange>, GitError> {
    revitree_git::compare(git(&s)?, Path::new(&repo), &from, to.as_deref())
}

#[tauri::command(async)]
pub fn file_at(s: State<Git>, repo: String, rev: Option<String>, path: String) -> Result<FileContent, GitError> {
    revitree_git::file_at(git(&s)?, Path::new(&repo), rev.as_deref(), &path)
}

#[tauri::command(async)]
pub fn file_diff(s: State<Git>, repo: String, from: Option<String>, to: Option<String>, path: String, old_path: Option<String>, context: u32) -> Result<FileDiff, GitError> {
    revitree_git::file_diff(git(&s)?, Path::new(&repo), from.as_deref(), to.as_deref(), &path, old_path.as_deref(), context)
}

#[tauri::command(async)]
pub fn open_diff_tool(s: State<Git>, repo: String, from: Option<String>, to: Option<String>, path: String, old_path: Option<String>) -> Result<(), GitError> {
    revitree_git::open_diff_tool(git(&s)?, Path::new(&repo), from.as_deref(), to.as_deref(), &path, old_path.as_deref())
}

/// 作業中のファイルを OS の既定のアプリで開く(FR-DT-08)
#[tauri::command(async)]
pub fn open_in_editor(app: tauri::AppHandle, repo: String, path: String) -> Result<(), GitError> {
    use tauri_plugin_opener::OpenerExt;
    let file = Path::new(&repo).join(&path);
    if !file.is_file() {
        return Err(GitError::Io { detail: format!("作業中のファイルがない: {}", path) });
    }
    app.opener().open_path(file.to_string_lossy(), None::<&str>).map_err(|e| GitError::Io { detail: e.to_string() })
}

/// リポジトリのフォルダをエクスプローラーで開く
#[tauri::command(async)]
pub fn open_folder(app: tauri::AppHandle, path: String) -> Result<(), GitError> {
    use tauri_plugin_opener::OpenerExt;
    if !Path::new(&path).is_dir() {
        return Err(GitError::Io { detail: format!("フォルダがない: {}", path) });
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| GitError::Io { detail: e.to_string() })
}

#[tauri::command(async)]
pub fn tag_details(s: State<Git>, repo: String, name: String) -> Result<Option<TagDetails>, GitError> {
    revitree_git::tag_details(git(&s)?, Path::new(&repo), &name)
}

#[tauri::command(async)]
pub fn read_user(s: State<Git>, repo: String) -> Result<UserConfig, GitError> {
    revitree_git::read_user(git(&s)?, Path::new(&repo))
}

#[tauri::command(async)]
pub fn create_branch(s: State<Git>, repo: String, args: CreateBranch) -> Result<(), GitError> {
    revitree_git::create_branch(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn checkout(s: State<Git>, repo: String, target: String) -> Result<(), GitError> {
    revitree_git::checkout(git(&s)?, Path::new(&repo), &target)
}

#[tauri::command(async)]
pub fn checkout_remote_branch(s: State<Git>, repo: String, remote_branch: String, local_name: String) -> Result<(), GitError> {
    revitree_git::checkout_remote_branch(git(&s)?, Path::new(&repo), &remote_branch, &local_name)
}

#[tauri::command(async)]
pub fn rename_branch(s: State<Git>, repo: String, old: String, new: String) -> Result<(), GitError> {
    revitree_git::rename_branch(git(&s)?, Path::new(&repo), &old, &new)
}

#[tauri::command(async)]
pub fn delete_branch(s: State<Git>, repo: String, name: String, force: bool, also_on_remotes: Vec<String>) -> Result<(), GitError> {
    revitree_git::delete_branch(git(&s)?, Path::new(&repo), &name, force, &also_on_remotes)
}

#[tauri::command(async)]
pub fn merge(s: State<Git>, repo: String, args: Merge) -> Result<(), GitError> {
    revitree_git::merge(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn rebase(s: State<Git>, repo: String, onto: String, ignore_date: bool, sign: bool) -> Result<(), GitError> {
    revitree_git::rebase(git(&s)?, Path::new(&repo), &onto, ignore_date, sign)
}

#[tauri::command(async)]
pub fn push_branch(s: State<Git>, repo: String, args: PushBranch) -> Result<(), GitError> {
    revitree_git::push_branch(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn delete_remote_branch(s: State<Git>, repo: String, remote: String, name: String) -> Result<(), GitError> {
    revitree_git::delete_remote_branch(git(&s)?, Path::new(&repo), &remote, &name)
}

#[tauri::command(async)]
pub fn fetch_into_branch(s: State<Git>, repo: String, remote: String, name: String, force: bool) -> Result<(), GitError> {
    revitree_git::fetch_into_branch(git(&s)?, Path::new(&repo), &remote, &name, force)
}

#[tauri::command(async)]
pub fn pull(s: State<Git>, repo: String, args: Pull) -> Result<(), GitError> {
    revitree_git::pull(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn archive(s: State<Git>, repo: String, target: String, format: ArchiveFormat, output: String) -> Result<(), GitError> {
    revitree_git::archive(git(&s)?, Path::new(&repo), &target, format, Path::new(&output))
}

#[tauri::command(async)]
pub fn add_tag(s: State<Git>, repo: String, args: AddTag) -> Result<(), GitError> {
    revitree_git::add_tag(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn delete_tag(s: State<Git>, repo: String, name: String, also_on_remotes: Vec<String>) -> Result<(), GitError> {
    revitree_git::delete_tag(git(&s)?, Path::new(&repo), &name, &also_on_remotes)
}

#[tauri::command(async)]
pub fn push_tag(s: State<Git>, repo: String, name: String, remotes: Vec<String>) -> Result<(), GitError> {
    revitree_git::push_tag(git(&s)?, Path::new(&repo), &name, &remotes)
}

#[tauri::command(async)]
pub fn cherry_pick(s: State<Git>, repo: String, args: CherryPick) -> Result<(), GitError> {
    revitree_git::cherry_pick(git(&s)?, Path::new(&repo), &args)
}

#[tauri::command(async)]
pub fn revert(s: State<Git>, repo: String, hash: String, mainline: Option<u32>, sign: bool) -> Result<(), GitError> {
    revitree_git::revert(git(&s)?, Path::new(&repo), &hash, mainline, sign)
}

#[tauri::command(async)]
pub fn drop_commit(s: State<Git>, repo: String, hash: String, sign: bool) -> Result<(), GitError> {
    revitree_git::drop_commit(git(&s)?, Path::new(&repo), &hash, sign)
}

#[tauri::command(async)]
pub fn reset(s: State<Git>, repo: String, to: String, mode: ResetMode) -> Result<(), GitError> {
    revitree_git::reset(git(&s)?, Path::new(&repo), &to, mode)
}

#[tauri::command(async)]
pub fn stash_push(s: State<Git>, repo: String, message: String, include_untracked: bool) -> Result<(), GitError> {
    revitree_git::stash_push(git(&s)?, Path::new(&repo), &message, include_untracked)
}

#[tauri::command(async)]
pub fn stash_apply(s: State<Git>, repo: String, index: u32, restore_index: bool) -> Result<(), GitError> {
    revitree_git::stash_apply(git(&s)?, Path::new(&repo), index, restore_index)
}

#[tauri::command(async)]
pub fn stash_pop(s: State<Git>, repo: String, index: u32, restore_index: bool) -> Result<(), GitError> {
    revitree_git::stash_pop(git(&s)?, Path::new(&repo), index, restore_index)
}

#[tauri::command(async)]
pub fn stash_drop(s: State<Git>, repo: String, index: u32) -> Result<(), GitError> {
    revitree_git::stash_drop(git(&s)?, Path::new(&repo), index)
}

#[tauri::command(async)]
pub fn stash_branch(s: State<Git>, repo: String, index: u32, name: String) -> Result<(), GitError> {
    revitree_git::stash_branch(git(&s)?, Path::new(&repo), index, &name)
}

#[tauri::command(async)]
pub fn clean_untracked(s: State<Git>, repo: String, directories: bool) -> Result<(), GitError> {
    revitree_git::clean_untracked(git(&s)?, Path::new(&repo), directories)
}

#[tauri::command(async)]
pub fn restore_file(s: State<Git>, repo: String, rev: String, path: String) -> Result<(), GitError> {
    revitree_git::restore_file(git(&s)?, Path::new(&repo), &rev, &path)
}

#[tauri::command(async)]
pub fn fetch(s: State<Git>, repo: String, remote: Option<String>, prune: bool, prune_tags: bool) -> Result<(), GitError> {
    revitree_git::fetch(git(&s)?, Path::new(&repo), remote.as_deref(), prune, prune_tags)
}

#[tauri::command(async)]
pub fn add_remote(s: State<Git>, repo: String, name: String, fetch_url: String, push_url: Option<String>, fetch_now: bool) -> Result<(), GitError> {
    revitree_git::add_remote(git(&s)?, Path::new(&repo), &name, &fetch_url, push_url.as_deref(), fetch_now)
}

#[tauri::command(async)]
pub fn edit_remote(s: State<Git>, repo: String, old: String, new: String, fetch_url: String, push_url: Option<String>) -> Result<(), GitError> {
    revitree_git::edit_remote(git(&s)?, Path::new(&repo), &old, &new, &fetch_url, push_url.as_deref())
}

#[tauri::command(async)]
pub fn remove_remote(s: State<Git>, repo: String, name: String) -> Result<(), GitError> {
    revitree_git::remove_remote(git(&s)?, Path::new(&repo), &name)
}

#[tauri::command(async)]
pub fn prune_remote(s: State<Git>, repo: String, name: String) -> Result<(), GitError> {
    revitree_git::prune_remote(git(&s)?, Path::new(&repo), &name)
}

#[tauri::command(async)]
pub fn set_user(s: State<Git>, repo: String, scope: ConfigScope, name: String, email: String) -> Result<(), GitError> {
    revitree_git::set_user(git(&s)?, Path::new(&repo), scope, &name, &email)
}

#[tauri::command(async)]
pub fn unset_user(s: State<Git>, repo: String, scope: ConfigScope) -> Result<(), GitError> {
    revitree_git::unset_user(git(&s)?, Path::new(&repo), scope)
}
