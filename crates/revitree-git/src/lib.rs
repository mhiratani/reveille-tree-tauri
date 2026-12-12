//! ReViTree の Git の操作。インストールされている `git` を実行し、出力を解析して型で返す。
//! IF は develop-docs/ReViTree_Git操作_設計書.md に従う。

mod config;
mod content;
mod details;
mod diff;
mod error;
mod files;
mod graph;
mod log;
mod model;
mod ops;
mod refs;
mod repo;
mod runner;
mod ssh;
mod stash;

pub use error::GitError;
pub use config::{list_diff_tools, read_config, read_user, write_config, ConfigChange, DiffTool, UserConfig, UserIdentity};
pub use content::{file_at, FileContent};
pub use details::{commit_details, tag_details, CommitDetails, TagDetails};
pub use diff::{file_diff, open_diff_tool, DiffLine, FileDiff, Hunk, LineKind};
pub use files::{compare, working_changes, ChangeKind, FileChange};
pub use graph::{GraphCell, GraphLine};
pub use log::{list_commits, Commit, CommitOrder, CommitPage, LogQuery, Row, RowItem, SignatureStatus};
pub use model::{Head, RepoInfo};
pub use ops::*;
pub use refs::{list_branch_summaries, list_refs, Branch, BranchSummary, Refs, Remote, RemoteBranch, Tag};
pub use repo::open_repo;
pub use runner::{GitRunner, GitVersion, LocalGit, MIN_GIT_VERSION};
pub use ssh::{cd_target, parse_ssh_repo, sh_quote, ssh_args, ssh_repo_key, SshGit, SshHost, SSH_PREFIX};
pub use stash::{list_stashes, Stash};
