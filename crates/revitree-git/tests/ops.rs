//! 操作の関数を本物のリポジトリで確かめる(設計書 §4、§6)
mod common;

use std::path::Path;

use common::{commit, git, new_repo};
use revitree_git::*;

fn g() -> LocalGit {
    LocalGit::new().unwrap()
}

fn branches(d: &Path) -> Vec<String> {
    list_refs(&g(), d).unwrap().branches.into_iter().map(|b| b.name).collect()
}

fn head(d: &Path) -> String {
    git(d, &["rev-parse", "HEAD"])
}

fn subject(d: &Path, rev: &str) -> String {
    git(d, &["log", "-1", "--format=%s", rev])
}

fn merge_args(target: &str) -> Merge {
    Merge { target: target.into(), no_fast_forward: false, squash: false, no_commit: false, squash_message: SquashMessage::Default, sign: false }
}

/// main から f を分け、両方に1つずつコミットする
fn diverged() -> tempfile::TempDir {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    git(d, &["checkout", "-q", "-b", "f"]);
    commit(d, "f.txt", "f");
    git(d, &["checkout", "-q", "main"]);
    commit(d, "b.txt", "b");
    dir
}

#[test]
fn ブランチを作る_置き換える_名前を変える_削除する() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    let b = commit(d, "b.txt", "b");
    create_branch(&g(), d, &CreateBranch { name: "x".into(), at: a.clone(), checkout: false, force: false }).unwrap();
    assert!(branches(d).contains(&"x".to_string()));
    assert!(create_branch(&g(), d, &CreateBranch { name: "x".into(), at: b.clone(), checkout: false, force: false }).is_err());
    create_branch(&g(), d, &CreateBranch { name: "x".into(), at: b.clone(), checkout: true, force: true }).unwrap();
    assert_eq!(open_repo(&g(), d).unwrap().head, Head::Branch { name: "x".into() });
    rename_branch(&g(), d, "x", "名前/変更").unwrap();
    checkout(&g(), d, "main").unwrap();
    delete_branch(&g(), d, "名前/変更", false, &[]).unwrap();
    assert_eq!(branches(d), vec!["main"]);
}

#[test]
fn マージされていないブランチは強制でなければ消せない() {
    let dir = diverged();
    let d = dir.path();
    assert!(matches!(delete_branch(&g(), d, "f", false, &[]), Err(GitError::Failed { .. })));
    delete_branch(&g(), d, "f", true, &[]).unwrap();
}

#[test]
fn 早送りしないマージは親が2つ() {
    let dir = diverged();
    let d = dir.path();
    merge(&g(), d, &Merge { no_fast_forward: true, ..merge_args("f") }).unwrap();
    assert_eq!(git(d, &["log", "-1", "--format=%P", "HEAD"]).split(' ').count(), 2);
}

#[test]
fn スカッシュは1つのコミットにまとめ_既定のメッセージを付ける() {
    let dir = diverged();
    let d = dir.path();
    merge(&g(), d, &Merge { squash: true, ..merge_args("f") }).unwrap();
    assert_eq!(subject(d, "HEAD"), "Merge branch 'f'");
    assert_eq!(git(d, &["log", "-1", "--format=%P", "HEAD"]).split(' ').count(), 1);
    assert!(d.join("f.txt").exists());
}

#[test]
fn 競合したマージは_conflict() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    git(d, &["checkout", "-q", "-b", "f"]);
    commit(d, "a.txt", "f の内容");
    git(d, &["checkout", "-q", "main"]);
    commit(d, "a.txt", "main の内容");
    assert!(matches!(merge(&g(), d, &merge_args("f")), Err(GitError::Conflict { .. })));
}

#[test]
fn リベースとコミットの取り除き() {
    let dir = diverged();
    let d = dir.path();
    checkout(&g(), d, "f").unwrap();
    rebase(&g(), d, "main", false, false).unwrap();
    assert_eq!(git(d, &["log", "--format=%s", "HEAD"]).lines().collect::<Vec<_>>(), vec!["f", "b", "a"]);
    let b = git(d, &["rev-parse", "HEAD~1"]);
    drop_commit(&g(), d, &b, false).unwrap();
    assert_eq!(git(d, &["log", "--format=%s", "HEAD"]).lines().collect::<Vec<_>>(), vec!["f", "a"]);
}

#[test]
fn チェリーピックとリバート() {
    let dir = diverged();
    let d = dir.path();
    let f = git(d, &["rev-parse", "f"]);
    cherry_pick(&g(), d, &CherryPick { hash: f.clone(), record_origin: true, no_commit: false, mainline: None, sign: false }).unwrap();
    assert!(git(d, &["log", "-1", "--format=%B"]).contains(&format!("cherry picked from commit {}", f)));
    revert(&g(), d, "HEAD", None, false).unwrap();
    assert!(!d.join("f.txt").exists());
}

#[test]
fn リセットの種類() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    commit(d, "b.txt", "b");
    reset(&g(), d, &a, ResetMode::Soft).unwrap();
    assert_eq!(head(d), a);
    assert!(!git(d, &["diff", "--cached", "--name-only"]).is_empty());
    reset(&g(), d, "HEAD", ResetMode::Mixed).unwrap();
    assert!(git(d, &["diff", "--cached", "--name-only"]).is_empty());
    std::fs::write(d.join("a.txt"), "changed").unwrap();
    reset(&g(), d, "HEAD", ResetMode::Hard).unwrap();
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "a");
}

#[test]
fn スタッシュの一連の操作() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    std::fs::write(d.join("a.txt"), "1").unwrap();
    std::fs::write(d.join("未追跡.txt"), "u").unwrap();
    stash_push(&g(), d, "一つ目", true).unwrap();
    assert!(!d.join("未追跡.txt").exists());
    std::fs::write(d.join("a.txt"), "2").unwrap();
    stash_push(&g(), d, "", false).unwrap();
    assert_eq!(list_stashes(&g(), d).unwrap().len(), 2);
    stash_apply(&g(), d, 1, false).unwrap();
    assert!(d.join("未追跡.txt").exists());
    reset(&g(), d, "HEAD", ResetMode::Hard).unwrap();
    clean_untracked(&g(), d, false).unwrap();
    assert!(!d.join("未追跡.txt").exists());
    stash_pop(&g(), d, 0, false).unwrap();
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "2");
    reset(&g(), d, "HEAD", ResetMode::Hard).unwrap();
    stash_branch(&g(), d, 0, "スタッシュから").unwrap();
    assert_eq!(open_repo(&g(), d).unwrap().head, Head::Branch { name: "スタッシュから".into() });
    assert!(list_stashes(&g(), d).unwrap().is_empty());
}

#[test]
fn スタッシュの削除() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    std::fs::write(d.join("a.txt"), "1").unwrap();
    stash_push(&g(), d, "", false).unwrap();
    stash_drop(&g(), d, 0).unwrap();
    assert!(list_stashes(&g(), d).unwrap().is_empty());
}

#[test]
fn ファイルを戻し_フォルダごと未追跡を消す() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "最初");
    commit(d, "a.txt", "二番目");
    restore_file(&g(), d, &a, "a.txt").unwrap();
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "最初");
    std::fs::create_dir(d.join("tmp")).unwrap();
    std::fs::write(d.join("tmp/x.txt"), "x").unwrap();
    clean_untracked(&g(), d, true).unwrap();
    assert!(!d.join("tmp").exists());
}

#[test]
fn タグを付け_プッシュし_削除する() {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    add_remote(&g(), d, "origin", &remote.path().to_string_lossy(), None, false).unwrap();
    add_tag(&g(), d, &AddTag { name: "v1".into(), at: a.clone(), annotated: true, message: "リリース".into(), force: false, push_to: vec!["origin".into()], sign: false }).unwrap();
    add_tag(&g(), d, &AddTag { name: "light".into(), at: a.clone(), annotated: false, message: String::new(), force: false, push_to: vec![], sign: false }).unwrap();
    assert!(tag_details(&g(), d, "v1").unwrap().is_some());
    assert_eq!(tag_details(&g(), d, "light").unwrap(), None);
    assert!(git(remote.path(), &["tag"]).lines().any(|t| t == "v1"));
    push_tag(&g(), d, "light", &["origin".into()]).unwrap();
    delete_tag(&g(), d, "v1", &["origin".into()]).unwrap();
    assert_eq!(git(remote.path(), &["tag"]), "light");
}

#[test]
fn リモートとのやり取り() {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.path().to_string_lossy().to_string();
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    add_remote(&g(), d, "origin", &url, Some("https://example.com/push.git"), false).unwrap();
    edit_remote(&g(), d, "origin", "upstream", &url, None).unwrap();
    let refs = list_refs(&g(), d).unwrap();
    assert_eq!(refs.remotes, vec![Remote { name: "upstream".into(), fetch_url: url.clone(), push_url: None }]);
    push_branch(&g(), d, &PushBranch { name: "main".into(), remotes: vec!["upstream".into()], set_upstream: true, force: PushForce::None }).unwrap();
    assert_eq!(list_refs(&g(), d).unwrap().branches[0].upstream.as_deref(), Some("upstream/main"));

    // 別の作業コピーからプッシュした変更を、フェッチとプルで取り込む
    let other = tempfile::tempdir().unwrap();
    git(other.path(), &["clone", "-q", &url, "."]);
    common::init(other.path());
    commit(other.path(), "b.txt", "b");
    git(other.path(), &["push", "-q", "origin", "main"]);
    git(other.path(), &["push", "-q", "origin", "main:topic"]);
    fetch(&g(), d, None, true, false).unwrap();
    pull(&g(), d, &Pull { remote: "upstream".into(), name: "main".into(), no_fast_forward: false, squash: false, squash_message: SquashMessage::Default, sign: false }).unwrap();
    assert!(d.join("b.txt").exists());
    fetch_into_branch(&g(), d, "upstream", "topic", false).unwrap();
    assert!(branches(d).contains(&"topic".to_string()));
    checkout_remote_branch(&g(), d, "upstream/topic", "topic2").unwrap();
    checkout(&g(), d, "main").unwrap();

    delete_remote_branch(&g(), d, "upstream", "topic").unwrap();
    prune_remote(&g(), d, "upstream").unwrap();
    remove_remote(&g(), d, "upstream").unwrap();
    assert!(list_refs(&g(), d).unwrap().remotes.is_empty());
}

#[test]
fn ユーザー設定_ローカル() {
    let dir = new_repo();
    let d = dir.path();
    set_user(&g(), d, ConfigScope::Local, "山田 太郎", "taro@example.com").unwrap();
    let user = read_user(&g(), d).unwrap();
    assert_eq!(user.local, UserIdentity { name: Some("山田 太郎".into()), email: Some("taro@example.com".into()) });
    unset_user(&g(), d, ConfigScope::Local).unwrap();
    unset_user(&g(), d, ConfigScope::Local).unwrap();
    assert_eq!(read_user(&g(), d).unwrap().local, UserIdentity::default());
}

#[test]
fn アーカイブを書き出す() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    let out = tempfile::tempdir().unwrap();
    let file = out.path().join("出力.zip");
    archive(&g(), d, "main", ArchiveFormat::Zip, &file).unwrap();
    assert!(std::fs::metadata(&file).unwrap().len() > 0);
}

#[test]
fn クローンして開き_空でないフォルダには入れない() {
    let src = new_repo();
    let hash = commit(src.path(), "a.txt", "最初");
    let out = tempfile::tempdir().unwrap();
    let dest = out.path().join("写し");
    clone_repo(&g(), &src.path().to_string_lossy(), &dest).unwrap();
    assert_eq!(git(&dest, &["rev-parse", "HEAD"]), hash);
    assert!(open_repo(&g(), &dest).is_ok());
    // 2回目は空でないフォルダなので断る
    assert!(matches!(clone_repo(&g(), &src.path().to_string_lossy(), &dest), Err(GitError::InvalidInput { .. })));
    assert!(matches!(clone_repo(&g(), "--upload-pack=x", &out.path().join("別")), Err(GitError::InvalidInput { .. })));
}
