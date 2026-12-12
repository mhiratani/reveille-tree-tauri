//! ReViTree の Git の操作。インストールされている `git` を実行し、出力を解析して型で返す。
//! IF は develop-docs/ReViTree_Git操作_設計書.md に従う。

mod error;
mod files;
mod graph;
mod log;
mod model;
mod refs;
mod repo;
mod runner;
mod stash;

pub use error::GitError;
pub use files::{working_changes, ChangeKind, FileChange};
pub use graph::{GraphCell, GraphLine};
pub use log::{list_commits, Commit, CommitOrder, CommitPage, LogQuery, Row, RowItem, SignatureStatus};
pub use model::{Head, RepoInfo};
pub use refs::{list_refs, Branch, Refs, Remote, RemoteBranch, Tag};
pub use repo::open_repo;
pub use runner::{GitRunner, GitVersion, LocalGit, MIN_GIT_VERSION};
pub use stash::{list_stashes, Stash};
