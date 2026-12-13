mod common;

use common::{commit, git, new_repo};
use revitree_git::{list_commits, list_stashes, working_changes, ChangeKind, CommitOrder, CommitPage, LocalGit, LogQuery, RowItem};

fn query(max: u32) -> LogQuery {
    LogQuery {
        max_count: max,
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

fn hashes(page: &CommitPage) -> Vec<String> {
    page.rows.iter().filter_map(|r| match &r.item { RowItem::Commit { commit } => Some(commit.hash.clone()), _ => None }).collect()
}

/// main と2本のブランチを行き来し、マージを含む履歴を作る
fn branchy_repo() -> tempfile::TempDir {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    git(d, &["checkout", "-q", "-b", "f1"]);
    commit(d, "f1.txt", "f1-1");
    git(d, &["checkout", "-q", "main"]);
    commit(d, "b.txt", "b");
    git(d, &["checkout", "-q", "-b", "f2"]);
    commit(d, "f2.txt", "f2-1");
    git(d, &["checkout", "-q", "f1"]);
    commit(d, "f1b.txt", "f1-2");
    git(d, &["checkout", "-q", "main"]);
    git(d, &["merge", "-q", "--no-ff", "-m", "merge f1", "f1"]);
    commit(d, "c.txt", "c");
    git(d, &["merge", "-q", "--no-ff", "-m", "merge f2", "f2"]);
    commit(d, "d.txt", "d");
    dir
}

#[test]
fn 親と日本語の件名を読み_マージは親が2つ() {
    let dir = branchy_repo();
    let page = list_commits(&LocalGit::new().unwrap(), dir.path(), &query(100)).unwrap();
    assert!(!page.has_more && page.cursor.is_none());
    let commits: Vec<_> = page.rows.iter().filter_map(|r| match &r.item { RowItem::Commit { commit } => Some(commit), _ => None }).collect();
    assert_eq!(commits.len(), 9);
    assert_eq!(commits[0].subject, "d");
    assert!(commits.iter().any(|c| c.subject == "merge f1" && c.parents.len() == 2));
    assert!(commits.iter().all(|c| c.author_name == "Test" && c.author_time > 0));
}

#[test]
fn ページに分けて読んでもグラフは同じ() {
    let dir = branchy_repo();
    let git = LocalGit::new().unwrap();
    let whole = list_commits(&git, dir.path(), &query(100)).unwrap();
    for size in 1..=4 {
        let mut rows = vec![];
        let mut q = query(size);
        loop {
            let page = list_commits(&git, dir.path(), &q).unwrap();
            rows.extend(page.rows.clone());
            if !page.has_more {
                break;
            }
            q.skip += size;
            q.cursor = page.cursor.clone();
        }
        assert_eq!(rows, whole.rows, "{} 件ずつ", size);
    }
}

#[test]
fn 選んだブランチだけを読む() {
    let dir = branchy_repo();
    let mut q = query(100);
    q.branches = vec!["f2".into()];
    let page = list_commits(&LocalGit::new().unwrap(), dir.path(), &q).unwrap();
    let subjects: Vec<String> = page.rows.iter().filter_map(|r| match &r.item { RowItem::Commit { commit } => Some(commit.subject.clone()), _ => None }).collect();
    assert_eq!(subjects, vec!["f2-1", "b", "a"]);
}

#[test]
fn 未コミットの変更とスタッシュを行として置く() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    std::fs::write(d.join("a.txt"), "changed").unwrap();
    std::fs::write(d.join("未追跡.txt"), "new").unwrap();
    git(d, &["stash", "push", "-q", "--include-untracked", "-m", "途中"]);
    let b = commit(d, "b.txt", "b");
    std::fs::write(d.join("b.txt"), "changed").unwrap();

    let git_ = LocalGit::new().unwrap();
    let stashes = list_stashes(&git_, d).unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!((stashes[0].index, stashes[0].base_hash.as_str()), (0, a.as_str()));
    assert!(stashes[0].message.contains("途中"));

    let page = list_commits(&git_, d, &query(100)).unwrap();
    let kinds: Vec<&str> = page.rows.iter().map(|r| match &r.item { RowItem::WorkingChanges { .. } => "working", RowItem::Stash { .. } => "stash", RowItem::Commit { .. } => "commit" }).collect();
    assert_eq!(kinds, vec!["working", "commit", "stash", "commit"]);
    assert_eq!(hashes(&page), vec![b, a]);
    assert!(page.rows[0].graph.lines.iter().all(|l| l.dashed));
    assert!(matches!(page.rows[0].item, RowItem::WorkingChanges { file_count: 1 }));
}

#[test]
fn 名前の変更と未追跡のファイル() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "old name.txt", "a");
    git(d, &["mv", "old name.txt", "新しい 名前.txt"]);
    std::fs::write(d.join("未追跡.txt"), "x").unwrap();
    let git_ = LocalGit::new().unwrap();
    let files = working_changes(&git_, d, true).unwrap();
    assert!(files.iter().any(|f| f.kind == ChangeKind::Renamed && f.path == "新しい 名前.txt" && f.old_path.as_deref() == Some("old name.txt")));
    assert!(files.iter().any(|f| f.kind == ChangeKind::Untracked && f.path == "未追跡.txt"));
    assert!(!working_changes(&git_, d, false).unwrap().iter().any(|f| f.kind == ChangeKind::Untracked));
}

/// 実行した git のサブコマンドを覚える
struct Recording {
    inner: LocalGit,
    calls: std::cell::RefCell<Vec<String>>,
}

impl revitree_git::GitRunner for Recording {
    fn run_env(&self, cwd: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> Result<std::process::Output, revitree_git::GitError> {
        self.calls.borrow_mut().push(args.first().unwrap_or(&"").to_string());
        self.inner.run_env(cwd, args, env)
    }
}

#[test]
fn 続きのページは_log_だけを実行し_境目のスタッシュも出る() {
    let dir = new_repo();
    let d = dir.path();
    // c1〜c4 のそれぞれを元にしたスタッシュを作る
    for i in 1..=4 {
        commit(d, "a.txt", &format!("c{}", i));
        std::fs::write(d.join("a.txt"), format!("s{}", i)).unwrap();
        git(d, &["stash", "push", "-q", "-m", &format!("s{}", i)]);
    }
    commit(d, "a.txt", "c5");
    std::fs::write(d.join("a.txt"), "working").unwrap();
    let g = Recording { inner: LocalGit::new().unwrap(), calls: Default::default() };
    let whole = list_commits(&g, d, &query(100)).unwrap();
    assert_eq!(whole.rows.iter().filter(|r| matches!(r.item, RowItem::Stash { .. })).count(), 4);
    for size in 1..=3 {
        let mut rows = vec![];
        let mut q = query(size);
        let mut first = true;
        loop {
            g.calls.borrow_mut().clear();
            let page = list_commits(&g, d, &q).unwrap();
            if !first {
                assert_eq!(*g.calls.borrow(), vec!["log"], "{} 件ずつ", size);
            }
            first = false;
            rows.extend(page.rows.clone());
            if !page.has_more {
                break;
            }
            q.skip += size;
            q.cursor = page.cursor.clone();
        }
        assert_eq!(rows, whole.rows, "{} 件ずつ", size);
    }
}

#[test]
fn commit_graph_を作り_足しても履歴は同じ() {
    let dir = branchy_repo();
    let d = dir.path();
    let g = LocalGit::new().unwrap();
    let before = list_commits(&g, d, &query(100)).unwrap();
    revitree_git::write_commit_graph(&g, d).unwrap();
    assert!(d.join(".git/objects/info/commit-graphs/commit-graph-chain").exists());
    assert_eq!(list_commits(&g, d, &query(100)).unwrap(), before);
    // 足しても(変わりがなくても)失敗しない
    commit(d, "e.txt", "e");
    revitree_git::write_commit_graph(&g, d).unwrap();
    revitree_git::write_commit_graph(&g, d).unwrap();
    assert_eq!(hashes(&list_commits(&g, d, &query(100)).unwrap()).len(), 10);
}
