//! file_diff を本物のリポジトリで確かめる(設計書 §3、§6)
mod common;

use common::{commit, git, new_repo};
use revitree_git::{file_diff, LineKind, LocalGit};

fn kinds(d: &revitree_git::FileDiff) -> Vec<(LineKind, String)> {
    d.hunks.iter().flat_map(|h| h.lines.iter().map(|l| (l.kind, l.text.clone()))).collect()
}

#[test]
fn コミットの間_作業ツリー_最初のコミット_未追跡() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "1\n2\n3\n");
    let b = commit(d, "a.txt", "1\n二\n3\n");
    let g = LocalGit::new().unwrap();

    let between = file_diff(&g, d, Some(&a), Some(&b), "a.txt", None, 3).unwrap();
    assert_eq!(kinds(&between), vec![(LineKind::Context, "1".into()), (LineKind::Removed, "2".into()), (LineKind::Added, "二".into()), (LineKind::Context, "3".into())]);

    std::fs::write(d.join("a.txt"), "1\n二\n3\n4\n").unwrap();
    let worktree = file_diff(&g, d, Some(&b), None, "a.txt", None, 0).unwrap();
    assert_eq!(kinds(&worktree), vec![(LineKind::Added, "4".into())]);
    assert_eq!(worktree.hunks[0].lines[0].new, Some(4));

    let root = file_diff(&g, d, None, Some(&a), "a.txt", None, 3).unwrap();
    assert_eq!(root.hunks[0].lines.len(), 3);
    assert!(root.hunks[0].lines.iter().all(|l| l.kind == LineKind::Added));

    std::fs::write(d.join("新しい ファイル.txt"), "x\n").unwrap();
    let untracked = file_diff(&g, d, None, None, "新しい ファイル.txt", None, 3).unwrap();
    assert_eq!(kinds(&untracked), vec![(LineKind::Added, "x".into())]);
}

#[test]
fn 名前の変更とバイナリ() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "old.txt", "1\n2\n3\n4\n5\n");
    git(d, &["mv", "old.txt", "new.txt"]);
    std::fs::write(d.join("new.txt"), "1\n2\n3\n4\n五\n").unwrap();
    git(d, &["commit", "-qam", "rename"]);
    let b = git(d, &["rev-parse", "HEAD"]);
    let g = LocalGit::new().unwrap();
    let renamed = file_diff(&g, d, Some(&a), Some(&b), "new.txt", Some("old.txt"), 0).unwrap();
    assert_eq!(kinds(&renamed), vec![(LineKind::Removed, "5".into()), (LineKind::Added, "五".into())]);

    std::fs::write(d.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
    git(d, &["add", "bin.dat"]);
    git(d, &["commit", "-qm", "bin"]);
    let c = git(d, &["rev-parse", "HEAD"]);
    let bin = file_diff(&g, d, Some(&b), Some(&c), "bin.dat", None, 3).unwrap();
    assert!(bin.binary && bin.hunks.is_empty());
}
