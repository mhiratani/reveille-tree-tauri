mod common;

use common::{commit, git, init, new_repo};
use revitree_git::{list_refs, LocalGit, Remote, RemoteBranch};

#[test]
fn ブランチ_上流_リモート_タグを読む() {
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let dir = new_repo();
    let d = dir.path();
    let first = commit(d, "a.txt", "最初");
    git(d, &["tag", "軽量"]);
    git(d, &["tag", "-a", "注釈付き", "-m", "リリース"]);
    let second = commit(d, "b.txt", "二番目");
    git(d, &["branch", "feature/日本語"]);
    let url = remote.path().to_string_lossy().replace('\\', "/");
    git(d, &["remote", "add", "origin", &url]);
    git(d, &["remote", "set-url", "--push", "origin", "https://example.com/push.git"]);
    git(d, &["remote", "add", "team/origin", &url]);
    git(d, &["push", "-q", &url, "main"]);
    git(d, &["fetch", "-q", "origin"]);
    git(d, &["fetch", "-q", "team/origin"]);
    git(d, &["branch", "-q", "--set-upstream-to=origin/main", "main"]);
    git(d, &["remote", "set-head", "origin", "main"]);

    let refs = list_refs(&LocalGit::new().unwrap(), d).unwrap();
    let main = refs.branches.iter().find(|b| b.name == "main").unwrap();
    assert_eq!(main.hash, second);
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    assert!(refs.branches.iter().any(|b| b.name == "feature/日本語" && b.upstream.is_none()));
    assert!(refs.remote_branches.contains(&RemoteBranch { remote: "origin".into(), name: "main".into(), hash: second.clone() }));
    assert!(refs.remote_branches.contains(&RemoteBranch { remote: "origin".into(), name: "HEAD".into(), hash: second.clone() }));
    assert!(refs.remote_branches.contains(&RemoteBranch { remote: "team/origin".into(), name: "main".into(), hash: second.clone() }));
    let light = refs.tags.iter().find(|t| t.name == "軽量").unwrap();
    let annotated = refs.tags.iter().find(|t| t.name == "注釈付き").unwrap();
    assert!(!light.annotated && light.hash == first);
    assert!(annotated.annotated && annotated.hash == first);
    assert!(refs.remotes.contains(&Remote { name: "origin".into(), fetch_url: url.clone(), push_url: Some("https://example.com/push.git".into()) }));
    assert!(refs.remotes.contains(&Remote { name: "team/origin".into(), fetch_url: url, push_url: None }));
}

#[test]
fn コミットのないリポジトリでも読める() {
    let dir = tempfile::tempdir().unwrap();
    init(dir.path());
    let refs = list_refs(&LocalGit::new().unwrap(), dir.path()).unwrap();
    assert!(refs.branches.is_empty() && refs.tags.is_empty() && refs.remotes.is_empty());
}

#[test]
fn ブランチの一覧は新しい順で_最後のコミットの件名を持つ() {
    let remote = tempfile::tempdir().unwrap();
    common::git(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let dir = common::new_repo();
    let d = dir.path();
    common::commit(d, "a.txt", "古いコミット");
    common::git(d, &["checkout", "-q", "-b", "機能/新しい"]);
    std::fs::write(d.join("b.txt"), "b").unwrap();
    common::git(d, &["add", "b.txt"]);
    // 並びはコミッターの日時で決まる。同じ秒に作ると順が決まらないので、コミッターの日時も先に進める
    let st = std::process::Command::new("git")
        .args(["-c", "user.name=作成者", "commit", "-q", "--date=2100-01-01T00:00:00", "-m", "新しいコミット"])
        .env("GIT_COMMITTER_DATE", "2090-01-01T00:00:00")
        .current_dir(d)
        .status()
        .unwrap();
    assert!(st.success());
    common::git(d, &["remote", "add", "origin", &remote.path().to_string_lossy()]);
    common::git(d, &["push", "-q", "origin", "main"]);
    let g = revitree_git::LocalGit::new().unwrap();
    let list = revitree_git::list_branch_summaries(&g, d).unwrap();
    let names: Vec<_> = list.iter().map(|b| (b.remote.as_deref(), b.name.as_str(), b.subject.as_str())).collect();
    assert_eq!(names[0], (None, "機能/新しい", "新しいコミット"));
    assert!(names.contains(&(Some("origin"), "main", "古いコミット")));
    assert!(names.contains(&(None, "main", "古いコミット")));
    assert_eq!(list.len(), 3);
}
