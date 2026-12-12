//! open_diff_tool を、ツールの代わりに中身を書き出すコマンドで確かめる(設計書 §6)
mod common;

use common::{commit, git, new_repo};
use revitree_git::{open_diff_tool, GitError, LocalGit};

#[test]
fn 設定が無ければ起動しない_設定があれば変更前と変更後を渡す() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "前\n");
    let b = commit(d, "a.txt", "後\n");
    let g = LocalGit::new().unwrap();
    // 利用者の全体の設定を読まないようにする
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("GIT_CONFIG_GLOBAL", home.path().join("none"));
    std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
    assert_eq!(open_diff_tool(&g, d, Some(&a), Some(&b), "a.txt", None), Err(GitError::DiffToolNotConfigured));

    let out = d.join("out.txt");
    git(d, &["config", "diff.tool", "copy"]);
    git(d, &["config", "difftool.copy.cmd", &format!("cat \"$LOCAL\" \"$REMOTE\" > '{}'", out.to_string_lossy().replace('\\', "/"))]);
    open_diff_tool(&g, d, Some(&a), Some(&b), "a.txt", None).unwrap();
    assert_eq!(std::fs::read_to_string(&out).unwrap().replace("\r\n", "\n"), "前\n後\n");
}
