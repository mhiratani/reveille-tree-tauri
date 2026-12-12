//! ReViTree の Git の操作。インストールされている `git` を実行し、出力を解析して型で返す。
//! IF は develop-docs/ReViTree_Git操作_設計書.md に従う。

mod error;
mod model;
mod repo;
mod runner;

pub use error::GitError;
pub use model::{Head, RepoInfo};
pub use repo::open_repo;
pub use runner::{GitRunner, GitVersion, LocalGit, MIN_GIT_VERSION};
