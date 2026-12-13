//! 画面から呼ぶ command。revitree-git の関数をそのまま渡す(設計書 §1)。
//! Git の実行は待つことがあるので、どれも別スレッドで動かす(`async`)。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use revitree_git::{
    parse_ssh_repo, ssh_repo_key, AddTag, ConfigChange, DiffTool, ArchiveFormat, BranchSummary, CherryPick, CommitDetails, CommitPage, ConfigScope, CreateBranch, FileChange, FileContent, FileDiff, GitError, GitRunner, LocalGit,
    LogQuery, Merge, Pull, PushBranch, Refs, RepoInfo, ResetMode, SshGit, SshHost, Stash, TagDetails, UserConfig,
};
use serde::Serialize;
use tauri::State;

/// git の実行口。この PC の git は最初に使うときに版を確かめて作る。SSH の接続先は画面から登録する
#[derive(Default)]
pub struct Git {
    local: OnceLock<Result<LocalGit, GitError>>,
    hosts: Mutex<HashMap<String, SshHost>>,
}

impl Git {
    fn local(&self) -> Result<&LocalGit, GitError> {
        self.local.get_or_init(LocalGit::new).as_ref().map_err(|e| e.clone())
    }

    pub fn host(&self, id: &str) -> Result<SshHost, GitError> {
        self.hosts.lock().unwrap().get(id).cloned().ok_or_else(|| GitError::SshFailed { detail: format!("接続先 {} が登録されていません", id) })
    }
}

/// リポジトリのキーに合う実行口
pub enum Runner<'a> {
    Local(&'a LocalGit),
    Ssh(SshGit),
}

impl Runner<'_> {
    pub fn get(&self) -> &dyn GitRunner {
        match self {
            Runner::Local(g) => *g,
            Runner::Ssh(g) => g,
        }
    }
}

/// キーが `ssh://<接続先>/<パス>` なら SSH 先で、そうでなければこの PC で実行する(設計書 §1.2)
fn resolve<'a>(s: &'a Git, repo: &str) -> Result<(Runner<'a>, PathBuf), GitError> {
    match parse_ssh_repo(repo) {
        Some((id, path)) => Ok((Runner::Ssh(SshGit::new(s.host(id)?)), PathBuf::from(path))),
        None => Ok((Runner::Local(s.local()?), PathBuf::from(repo))),
    }
}

/// この PC のファイルやプログラムを使う操作は、SSH 先のリポジトリでは断る
fn local_only(repo: &str) -> Result<(), GitError> {
    if parse_ssh_repo(repo).is_some() {
        return Err(GitError::NotSupportedOverSsh);
    }
    Ok(())
}

#[tauri::command(async)]
pub fn open_repo(s: State<Git>, path: String) -> Result<RepoInfo, GitError> {
    let (g, p) = resolve(&s, &path)?;
    let mut info = revitree_git::open_repo(g.get(), &p)?;
    // SSH 先なら、最上位のフォルダを SSH のキーに戻す
    if let Some((id, _)) = parse_ssh_repo(&path) {
        info.root = ssh_repo_key(id, &info.root);
    }
    Ok(info)
}

/// URL のリポジトリを `parent` の下の `name` のフォルダにクローンして開く(FR-RP-09)。クローンはこの PC にだけ行う
#[tauri::command(async)]
pub fn clone_repo(s: State<Git>, url: String, parent: String, name: String) -> Result<RepoInfo, GitError> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(GitError::InvalidInput { detail: "フォルダ名が正しくありません".to_string() });
    }
    let dest = Path::new(&parent).join(name);
    let g = s.local()?;
    revitree_git::clone_repo(g, &url, &dest)?;
    revitree_git::open_repo(g, &dest)
}

/// 保存してある SSH の接続先を登録する。起動したとき、リポジトリを開く前に呼ぶ
#[tauri::command]
pub fn set_ssh_hosts(s: State<Git>, hosts: Vec<SshHost>) {
    *s.hosts.lock().unwrap() = hosts.into_iter().map(|h| (h.id.clone(), h)).collect();
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshRepoAdded {
    host: SshHost,
    info: RepoInfo,
}

/// SSH 先のリポジトリを追加する。つながること、リモートの Git が使えること、リポジトリであることを確かめてから登録する(FR-RP-02)
#[tauri::command(async)]
pub fn add_ssh_repo(s: State<Git>, host: String, user: String, port: Option<u16>, identity_file: String, path: String) -> Result<SshRepoAdded, GitError> {
    let host = SshHost::new(&host, &user, port, &identity_file).map_err(|detail| GitError::InvalidInput { detail })?;
    let path = match path.trim() {
        "/" => "/".to_string(),
        p => p.trim_end_matches('/').to_string(),
    };
    if !(path.starts_with('/') || path == "~" || path.starts_with("~/")) {
        return Err(GitError::InvalidInput { detail: "リモートのフォルダは、/ から始まる絶対パスか ~/ から始めて指定してください".into() });
    }
    SshGit::new(host.clone()).test_connection()?;
    s.hosts.lock().unwrap().insert(host.id.clone(), host.clone());
    let info = open_repo(s, ssh_repo_key(&host.id, &path))?;
    Ok(SshRepoAdded { host, info })
}

/// ~/.ssh/config の Host の別名(ワイルドカードを除く)。SSH の追加画面の候補に出す
#[tauri::command(async)]
pub fn list_ssh_config_hosts() -> Vec<String> {
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else { return vec![] };
    let Ok(text) = std::fs::read_to_string(Path::new(&home).join(".ssh").join("config")) else { return vec![] };
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((key, rest)) = line.split_once(|c: char| c.is_whitespace() || c == '=') else { continue };
        if !key.eq_ignore_ascii_case("host") {
            continue;
        }
        for h in rest.trim_start_matches(|c: char| c.is_whitespace() || c == '=').split_whitespace() {
            if !h.contains(['*', '?', '!']) && !hosts.iter().any(|x| x == h) {
                hosts.push(h.to_string());
            }
        }
    }
    hosts
}

#[tauri::command(async)]
pub fn list_refs(s: State<Git>, repo: String) -> Result<Refs, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::list_refs(g.get(), &p)
}

#[tauri::command(async)]
pub fn list_branch_summaries(s: State<Git>, repo: String) -> Result<Vec<BranchSummary>, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::list_branch_summaries(g.get(), &p)
}

#[tauri::command(async)]
pub fn list_commits(s: State<Git>, repo: String, query: LogQuery) -> Result<CommitPage, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::list_commits(g.get(), &p, &query)
}

#[tauri::command(async)]
pub fn list_stashes(s: State<Git>, repo: String) -> Result<Vec<Stash>, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::list_stashes(g.get(), &p)
}

#[tauri::command(async)]
pub fn working_changes(s: State<Git>, repo: String, untracked: bool) -> Result<Vec<FileChange>, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::working_changes(g.get(), &p, untracked)
}

#[tauri::command(async)]
pub fn commit_details(s: State<Git>, repo: String, hash: String, mailmap: bool, signature: bool) -> Result<CommitDetails, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::commit_details(g.get(), &p, &hash, mailmap, signature)
}

#[tauri::command(async)]
pub fn compare(s: State<Git>, repo: String, from: String, to: Option<String>) -> Result<Vec<FileChange>, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::compare(g.get(), &p, &from, to.as_deref())
}

#[tauri::command(async)]
pub fn file_at(s: State<Git>, repo: String, rev: Option<String>, path: String) -> Result<FileContent, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::file_at(g.get(), &p, rev.as_deref(), &path)
}

#[tauri::command(async)]
pub fn file_diff(s: State<Git>, repo: String, from: Option<String>, to: Option<String>, path: String, old_path: Option<String>, context: u32) -> Result<FileDiff, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::file_diff(g.get(), &p, from.as_deref(), to.as_deref(), &path, old_path.as_deref(), context)
}

#[tauri::command(async)]
pub fn open_diff_tool(s: State<Git>, repo: String, from: Option<String>, to: Option<String>, path: String, old_path: Option<String>) -> Result<(), GitError> {
    local_only(&repo)?;
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::open_diff_tool(g.get(), &p, from.as_deref(), to.as_deref(), &path, old_path.as_deref())
}

/// 作業中のファイルを OS の既定のアプリで開く(FR-DT-08)
#[tauri::command(async)]
pub fn open_in_editor(app: tauri::AppHandle, repo: String, path: String) -> Result<(), GitError> {
    use tauri_plugin_opener::OpenerExt;
    local_only(&repo)?;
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
    local_only(&path)?;
    if !Path::new(&path).is_dir() {
        return Err(GitError::Io { detail: format!("フォルダがない: {}", path) });
    }
    app.opener().open_path(path, None::<&str>).map_err(|e| GitError::Io { detail: e.to_string() })
}

#[tauri::command(async)]
pub fn tag_details(s: State<Git>, repo: String, name: String) -> Result<Option<TagDetails>, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::tag_details(g.get(), &p, &name)
}

#[tauri::command(async)]
pub fn read_user(s: State<Git>, repo: String) -> Result<UserConfig, GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::read_user(g.get(), &p)
}

#[tauri::command(async)]
pub fn create_branch(s: State<Git>, repo: String, args: CreateBranch) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::create_branch(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn checkout(s: State<Git>, repo: String, target: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::checkout(g.get(), &p, &target)
}

#[tauri::command(async)]
pub fn checkout_remote_branch(s: State<Git>, repo: String, remote_branch: String, local_name: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::checkout_remote_branch(g.get(), &p, &remote_branch, &local_name)
}

#[tauri::command(async)]
pub fn rename_branch(s: State<Git>, repo: String, old: String, new: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::rename_branch(g.get(), &p, &old, &new)
}

#[tauri::command(async)]
pub fn delete_branch(s: State<Git>, repo: String, name: String, force: bool, also_on_remotes: Vec<String>) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::delete_branch(g.get(), &p, &name, force, &also_on_remotes)
}

#[tauri::command(async)]
pub fn merge(s: State<Git>, repo: String, args: Merge) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::merge(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn rebase(s: State<Git>, repo: String, onto: String, ignore_date: bool, sign: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::rebase(g.get(), &p, &onto, ignore_date, sign)
}

#[tauri::command(async)]
pub fn push_branch(s: State<Git>, repo: String, args: PushBranch) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::push_branch(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn delete_remote_branch(s: State<Git>, repo: String, remote: String, name: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::delete_remote_branch(g.get(), &p, &remote, &name)
}

/// commit-graph を作り、増えたコミットを足す(FR-HS-20)。画面は参照が動いたときに裏で呼ぶ
#[tauri::command(async)]
pub fn write_commit_graph(s: State<Git>, repo: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::write_commit_graph(g.get(), &p)
}

#[tauri::command(async)]
pub fn fetch_into_branch(s: State<Git>, repo: String, remote: String, name: String, force: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::fetch_into_branch(g.get(), &p, &remote, &name, force)
}

#[tauri::command(async)]
pub fn pull(s: State<Git>, repo: String, args: Pull) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::pull(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn archive(s: State<Git>, repo: String, target: String, format: ArchiveFormat, output: String) -> Result<(), GitError> {
    // 保存先はこの PC のパスなので、SSH 先の git には書かせられない
    local_only(&repo)?;
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::archive(g.get(), &p, &target, format, Path::new(&output))
}

#[tauri::command(async)]
pub fn add_tag(s: State<Git>, repo: String, args: AddTag) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::add_tag(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn delete_tag(s: State<Git>, repo: String, name: String, also_on_remotes: Vec<String>) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::delete_tag(g.get(), &p, &name, &also_on_remotes)
}

#[tauri::command(async)]
pub fn push_tag(s: State<Git>, repo: String, name: String, remotes: Vec<String>) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::push_tag(g.get(), &p, &name, &remotes)
}

#[tauri::command(async)]
pub fn cherry_pick(s: State<Git>, repo: String, args: CherryPick) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::cherry_pick(g.get(), &p, &args)
}

#[tauri::command(async)]
pub fn revert(s: State<Git>, repo: String, hash: String, mainline: Option<u32>, sign: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::revert(g.get(), &p, &hash, mainline, sign)
}

#[tauri::command(async)]
pub fn drop_commit(s: State<Git>, repo: String, hash: String, sign: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::drop_commit(g.get(), &p, &hash, sign)
}

#[tauri::command(async)]
pub fn reset(s: State<Git>, repo: String, to: String, mode: ResetMode) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::reset(g.get(), &p, &to, mode)
}

#[tauri::command(async)]
pub fn stash_push(s: State<Git>, repo: String, message: String, include_untracked: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::stash_push(g.get(), &p, &message, include_untracked)
}

#[tauri::command(async)]
pub fn stash_apply(s: State<Git>, repo: String, index: u32, restore_index: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::stash_apply(g.get(), &p, index, restore_index)
}

#[tauri::command(async)]
pub fn stash_pop(s: State<Git>, repo: String, index: u32, restore_index: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::stash_pop(g.get(), &p, index, restore_index)
}

#[tauri::command(async)]
pub fn stash_drop(s: State<Git>, repo: String, index: u32) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::stash_drop(g.get(), &p, index)
}

#[tauri::command(async)]
pub fn stash_branch(s: State<Git>, repo: String, index: u32, name: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::stash_branch(g.get(), &p, index, &name)
}

#[tauri::command(async)]
pub fn clean_untracked(s: State<Git>, repo: String, directories: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::clean_untracked(g.get(), &p, directories)
}

#[tauri::command(async)]
pub fn restore_file(s: State<Git>, repo: String, rev: String, path: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::restore_file(g.get(), &p, &rev, &path)
}

#[tauri::command(async)]
pub fn fetch(s: State<Git>, repo: String, remote: Option<String>, prune: bool, prune_tags: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::fetch(g.get(), &p, remote.as_deref(), prune, prune_tags)
}

#[tauri::command(async)]
pub fn add_remote(s: State<Git>, repo: String, name: String, fetch_url: String, push_url: Option<String>, fetch_now: bool) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::add_remote(g.get(), &p, &name, &fetch_url, push_url.as_deref(), fetch_now)
}

#[tauri::command(async)]
pub fn edit_remote(s: State<Git>, repo: String, old: String, new: String, fetch_url: String, push_url: Option<String>) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::edit_remote(g.get(), &p, &old, &new, &fetch_url, push_url.as_deref())
}

#[tauri::command(async)]
pub fn remove_remote(s: State<Git>, repo: String, name: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::remove_remote(g.get(), &p, &name)
}

#[tauri::command(async)]
pub fn prune_remote(s: State<Git>, repo: String, name: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::prune_remote(g.get(), &p, &name)
}

#[tauri::command(async)]
pub fn set_user(s: State<Git>, repo: String, scope: ConfigScope, name: String, email: String) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::set_user(g.get(), &p, scope, &name, &email)
}

#[tauri::command(async)]
pub fn unset_user(s: State<Git>, repo: String, scope: ConfigScope) -> Result<(), GitError> {
    let (g, p) = resolve(&s, &repo)?;
    revitree_git::unset_user(g.get(), &p, scope)
}

/// Git の設定を読むリポジトリ。リポジトリを指定しないとき(グローバルの設定)は、どのリポジトリにも入っていないフォルダで実行する
fn config_target<'a>(s: &'a Git, repo: &Option<String>) -> Result<(Runner<'a>, PathBuf), GitError> {
    match repo {
        Some(repo) => resolve(s, repo),
        None => Ok((Runner::Local(s.local()?), std::env::temp_dir())),
    }
}

/// Git の設定の一覧(FR-CF-02)。`scope` が null なら有効な値
#[tauri::command(async)]
pub fn read_git_config(s: State<Git>, repo: Option<String>, scope: Option<ConfigScope>) -> Result<std::collections::BTreeMap<String, String>, GitError> {
    let (g, p) = config_target(&s, &repo)?;
    revitree_git::read_config(g.get(), &p, scope)
}

/// Git の設定を書き換える(FR-CF-01)
#[tauri::command(async)]
pub fn write_git_config(s: State<Git>, repo: Option<String>, scope: ConfigScope, changes: Vec<ConfigChange>) -> Result<(), GitError> {
    let (g, p) = config_target(&s, &repo)?;
    revitree_git::write_config(g.get(), &p, scope, &changes)
}

/// この PC の Git が知っている差分ツール(FR-DT-15)。
/// `difftool --tool-help` はツールごとに実行ファイルを探すので、1分を超えることがある。一度調べたら使い回す
#[tauri::command(async)]
pub fn list_diff_tools(s: State<Git>) -> Result<Vec<DiffTool>, GitError> {
    static TOOLS: Mutex<Option<Vec<DiffTool>>> = Mutex::new(None);
    if let Some(tools) = TOOLS.lock().unwrap().as_ref() {
        return Ok(tools.clone());
    }
    let tools = revitree_git::list_diff_tools(s.local()?, &std::env::temp_dir())?;
    *TOOLS.lock().unwrap() = Some(tools.clone());
    Ok(tools)
}
