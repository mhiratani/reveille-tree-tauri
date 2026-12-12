//! 一時フォルダに本物のリポジトリを作って open_repo を確かめる(設計書 §6)

mod common;

use common::{commit, git, new_repo};
use revitree_git::{open_repo, GitError, Head, LocalGit};

#[test]
fn コミットのないリポジトリは_unborn() {
    let dir = new_repo();
    let info = open_repo(&LocalGit::new().unwrap(), dir.path()).unwrap();
    assert_eq!(info.head, Head::Unborn { name: "main".into() });
}

#[test]
fn ブランチを指している() {
    let dir = new_repo();
    commit(dir.path(), "a.txt", "a");
    git(dir.path(), &["checkout", "-q", "-b", "機能/日本語-ブランチ"]);
    let info = open_repo(&LocalGit::new().unwrap(), dir.path()).unwrap();
    assert_eq!(info.head, Head::Branch { name: "機能/日本語-ブランチ".into() });
}

#[test]
fn 切り離された_head() {
    let dir = new_repo();
    commit(dir.path(), "a.txt", "a");
    commit(dir.path(), "b.txt", "b");
    git(dir.path(), &["checkout", "-q", "--detach", "HEAD~1"]);
    let info = open_repo(&LocalGit::new().unwrap(), dir.path()).unwrap();
    match info.head {
        Head::Detached { hash } => assert_eq!(hash.len(), 40),
        other => panic!("{:?}", other),
    }
}

#[test]
fn サブフォルダから開くと最上位を返す() {
    let dir = new_repo();
    commit(dir.path(), "a.txt", "a");
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let info = open_repo(&LocalGit::new().unwrap(), &sub).unwrap();
    let expected = std::fs::canonicalize(dir.path()).unwrap();
    assert_eq!(std::fs::canonicalize(&info.root).unwrap(), expected);
}

#[test]
fn リポジトリでないフォルダ() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(open_repo(&LocalGit::new().unwrap(), dir.path()), Err(GitError::NotARepository));
}

#[test]
fn git_が無い() {
    assert_eq!(LocalGit::with_program("no-such-git-revitree").err(), Some(GitError::GitNotFound));
}
