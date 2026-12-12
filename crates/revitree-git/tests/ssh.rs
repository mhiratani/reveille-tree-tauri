//! SSH 先での実行。ssh の代わりに Git for Windows の sh を使い、最後の引数(リモートのコマンド)をそのまま実行させる
mod common;

use std::path::{Path, PathBuf};

use common::{commit, new_repo};
use revitree_git::{file_at, list_commits, open_repo, CommitOrder, GitError, GitRunner, LogQuery, SshGit, SshHost};

/// git のある場所から、同じ Git for Windows の sh.exe を探す。無ければテストを飛ばす
fn sh() -> Option<PathBuf> {
    let out = std::process::Command::new("git").arg("--exec-path").output().ok()?;
    let exec = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    exec.ancestors().map(|p| p.join("bin").join("sh.exe")).find(|p| p.is_file())
}

fn fake(script: &str) -> Option<SshGit> {
    let sh = sh()?;
    let host = SshHost::new("example", "", None, "").unwrap();
    Some(SshGit::with_program(host, vec![sh.to_string_lossy().into_owned(), "-c".into(), script.into(), "ssh".into()]))
}

/// 引数の最後を sh で実行する、つながった ssh の代わり
const RUN_LAST: &str = r#"for a; do last=$a; done; eval "$last""#;

fn posix(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

#[test]
fn ssh_先で開いて履歴とファイルを読める() {
    let Some(g) = fake(RUN_LAST) else { return };
    let dir = new_repo();
    commit(dir.path(), "名前 a.txt", "中身\n");
    std::fs::write(dir.path().join("名前 a.txt"), "変更\n").unwrap();
    let root = posix(dir.path());
    let info = open_repo(&g, Path::new(&root)).unwrap();
    assert!(g.is_remote());
    let page = list_commits(&g, Path::new(&info.root), &query()).unwrap();
    assert_eq!(page.rows.len(), 2, "コミットと未コミットの変更");
    let text = file_at(&g, Path::new(&info.root), None, "名前 a.txt").unwrap().text.unwrap();
    assert_eq!(text, "変更\n");
    g.test_connection().unwrap();
}

#[test]
fn つながらなければ_ssh_の失敗として返す() {
    let Some(g) = fake("echo 'Permission denied (publickey).' >&2; exit 255") else { return };
    match g.test_connection() {
        Err(GitError::SshFailed { detail }) => assert!(detail.contains("Permission denied")),
        other => panic!("{:?}", other),
    }
}

#[test]
fn リモートに_git_が無いことを見分ける() {
    let Some(g) = fake("exit 127") else { return };
    assert!(matches!(g.test_connection(), Err(GitError::RemoteGitNotFound)));
}

fn query() -> LogQuery {
    LogQuery {
        max_count: 50,
        skip: 0,
        order: CommitOrder::Date,
        branches: vec![],
        remotes: vec![],
        tags: true,
        reflog: false,
        first_parent: false,
        mailmap: false,
        signature: false,
        working_changes: true,
        untracked: true,
        stashes: true,
        cursor: None,
    }
}
