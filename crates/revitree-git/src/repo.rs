use std::path::Path;

use crate::runner::stdout_of;
use crate::{GitError, GitRunner, Head, RepoInfo};

/// フォルダをリポジトリとして開く(設計書 §3 `open_repo`、FR-RP-01)
pub fn open_repo(git: &dyn GitRunner, path: &Path) -> Result<RepoInfo, GitError> {
    let top = git.run(path, &["rev-parse", "--show-toplevel"])?;
    if !top.status.success() {
        return Err(GitError::NotARepository);
    }
    let root = stdout_of(top)?.trim_end_matches(['\r', '\n']).to_string();
    let head = read_head(git, Path::new(&root))?;
    Ok(RepoInfo { root, head })
}

/// HEAD がブランチを指しているか、切り離されているか、まだコミットがないかを調べる
pub(crate) fn read_head(git: &dyn GitRunner, root: &Path) -> Result<Head, GitError> {
    // HEAD がブランチを指していなければ(切り離されていれば)終了コード 1 になる
    let sym = git.run(root, &["symbolic-ref", "-q", "HEAD"])?;
    let verify = git.run(root, &["rev-parse", "-q", "--verify", "HEAD^{commit}"])?;
    let hash = if verify.status.success() { Some(stdout_of(verify)?.trim().to_string()) } else { None };
    match sym.status.code() {
        Some(0) => {
            let full = stdout_of(sym)?.trim().to_string();
            let name = full.strip_prefix("refs/heads/").unwrap_or(&full).to_string();
            Ok(if hash.is_some() { Head::Branch { name } } else { Head::Unborn { name } })
        }
        Some(1) => hash.map(|hash| Head::Detached { hash }).ok_or_else(|| GitError::Parse { detail: "HEAD がブランチもコミットも指していない".to_string() }),
        code => Err(GitError::Failed { code, stderr: String::from_utf8_lossy(&sym.stderr).trim().to_string() }),
    }
}
