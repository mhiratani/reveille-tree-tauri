mod common;

use common::{commit, git, new_repo};
use revitree_git::{commit_details, compare, file_at, read_user, tag_details, ChangeKind, FileChange, LocalGit};

fn fc(path: &str, old: Option<&str>, kind: ChangeKind, additions: u32, deletions: u32) -> FileChange {
    FileChange { path: path.into(), old_path: old.map(Into::into), kind, additions: Some(additions), deletions: Some(deletions) }
}

#[test]
fn 未コミットの変更は_head_との行数を数え_未追跡は数えない() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "1\n2\n");
    std::fs::write(d.join("a.txt"), "1\n二\n3\n").unwrap();
    std::fs::write(d.join("新規.txt"), "x\n").unwrap();
    let files = revitree_git::working_changes(&LocalGit::new().unwrap(), d, true).unwrap();
    assert_eq!(files[0], fc("a.txt", None, ChangeKind::Modified, 2, 1));
    assert_eq!((files[1].kind, files[1].additions), (ChangeKind::Untracked, None));
}

#[test]
fn 最初のコミットはすべて追加_名前の変更は元のパスつき() {
    let dir = new_repo();
    let d = dir.path();
    let root = commit(d, "a.txt", "最初\n\n本文の1行目\n本文の2行目");
    git(d, &["mv", "a.txt", "名前 変更.txt"]);
    git(d, &["commit", "-q", "-m", "rename"]);
    let renamed = git(d, &["rev-parse", "HEAD"]);
    let g = LocalGit::new().unwrap();

    let first = commit_details(&g, d, &root, false, false).unwrap();
    assert_eq!(first.commit.subject, "最初");
    assert_eq!(first.body, "最初\n\n本文の1行目\n本文の2行目");
    assert_eq!(first.files, vec![fc("a.txt", None, ChangeKind::Added, 4, 0)]);
    assert!(first.signer.is_none() && first.commit.signature.is_none());

    let second = commit_details(&g, d, &renamed, false, false).unwrap();
    assert_eq!(second.files, vec![fc("名前 変更.txt", Some("a.txt"), ChangeKind::Renamed, 0, 0)]);
}

#[test]
fn マージコミットは最初の親との差() {
    let dir = new_repo();
    let d = dir.path();
    commit(d, "a.txt", "a");
    git(d, &["checkout", "-q", "-b", "f"]);
    commit(d, "f.txt", "f");
    git(d, &["checkout", "-q", "main"]);
    commit(d, "b.txt", "b");
    git(d, &["merge", "-q", "--no-ff", "-m", "merge", "f"]);
    let merge = git(d, &["rev-parse", "HEAD"]);
    let details = commit_details(&LocalGit::new().unwrap(), d, &merge, false, false).unwrap();
    assert_eq!(details.commit.parents.len(), 2);
    assert_eq!(details.files, vec![fc("f.txt", None, ChangeKind::Added, 1, 0)]);
}

#[test]
fn 二点の比較と作業ツリーとの比較() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    let b = commit(d, "b.txt", "b");
    std::fs::write(d.join("a.txt"), "changed").unwrap();
    let g = LocalGit::new().unwrap();
    assert_eq!(compare(&g, d, &a, Some(&b)).unwrap(), vec![fc("b.txt", None, ChangeKind::Added, 1, 0)]);
    assert_eq!(compare(&g, d, &b, None).unwrap(), vec![fc("a.txt", None, ChangeKind::Modified, 1, 1)]);
}

#[test]
fn リビジョンと作業ツリーのファイルを読む() {
    let dir = new_repo();
    let d = dir.path();
    std::fs::create_dir(d.join("フォルダ")).unwrap();
    let a = commit(d, "フォルダ/日本語.txt", "一行目\n二行目");
    std::fs::write(d.join("フォルダ/日本語.txt"), "作業中").unwrap();
    std::fs::write(d.join("bin.dat"), b"\x00\x01\x02").unwrap();
    git(d, &["add", "bin.dat"]);
    git(d, &["commit", "-q", "-m", "bin"]);
    let g = LocalGit::new().unwrap();
    assert_eq!(file_at(&g, d, Some(&a), "フォルダ/日本語.txt").unwrap().text.as_deref(), Some("一行目\n二行目"));
    assert_eq!(file_at(&g, d, None, "フォルダ/日本語.txt").unwrap().text.as_deref(), Some("作業中"));
    assert!(file_at(&g, d, Some("HEAD"), "bin.dat").unwrap().binary);
}

#[test]
fn 注釈付きタグだけが中身を返す() {
    let dir = new_repo();
    let d = dir.path();
    let a = commit(d, "a.txt", "a");
    git(d, &["tag", "-a", "v1.0", "-m", "リリース\n\n説明"]);
    git(d, &["tag", "light"]);
    let g = LocalGit::new().unwrap();
    let tag = tag_details(&g, d, "v1.0").unwrap().unwrap();
    assert_eq!((tag.target_hash.as_str(), tag.tagger_name.as_str(), tag.tagger_email.as_str()), (a.as_str(), "Test", "test@example.com"));
    assert_eq!(tag.message, "リリース\n\n説明");
    assert!(!tag.signed && tag.time > 0);
    assert_eq!(tag_details(&g, d, "light").unwrap(), None);
    assert!(tag_details(&g, d, "none").is_err());
}

#[test]
fn リポジトリのユーザー設定を読む() {
    let dir = new_repo();
    let user = read_user(&LocalGit::new().unwrap(), dir.path()).unwrap();
    assert_eq!(user.local.name.as_deref(), Some("Test"));
    assert_eq!(user.local.email.as_deref(), Some("test@example.com"));
}
