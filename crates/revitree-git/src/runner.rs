use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::GitError;

/// 対応する最も古い Git(要求仕様書 PRE-02)
pub const MIN_GIT_VERSION: GitVersion = GitVersion { major: 2, minor: 40, patch: 0 };

/// Git の版
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct GitVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl GitVersion {
    /// `git version 2.47.0.windows.2` のような `git --version` の出力を読む
    pub fn parse(output: &str) -> Option<GitVersion> {
        let rest = output.trim().strip_prefix("git version ")?;
        let mut nums = rest.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u32>());
        let major = nums.next()?.ok()?;
        let minor = nums.next()?.ok()?;
        let patch = nums.next().and_then(|n| n.ok()).unwrap_or(0);
        Some(GitVersion { major, minor, patch })
    }
}

/// Git を実行する口(設計書 §1)。SSH 先は同じ trait の別の実装で足す
pub trait GitRunner {
    /// `cwd` で git を実行し、終了コードに関わらず結果を返す
    fn run(&self, cwd: &Path, args: &[&str]) -> Result<Output, GitError> {
        self.run_env(cwd, args, &[])
    }

    /// 環境変数を足して git を実行する
    fn run_env(&self, cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Output, GitError>;

    /// 作業ツリーのファイルを読む。`path` はリポジトリの最上位からのパス
    fn read_file(&self, cwd: &Path, path: &str) -> Result<Vec<u8>, GitError> {
        std::fs::read(cwd.join(path)).map_err(|e| GitError::Io { detail: e.to_string() })
    }

    /// SSH 先のリポジトリか。この PC のファイルやプログラムを使う操作は行えない
    fn is_remote(&self) -> bool {
        false
    }
}

/// どの git の実行にも付ける引数。機械向けの出力に、日本語のパスのエスケープや色の制御文字が混ざらないようにする(設計書 §1.1)
pub(crate) const COMMON_ARGS: [&str; 7] = ["-c", "core.quotepath=false", "-c", "color.ui=false", "-c", "log.showSignature=false", "--no-pager"];

/// この PC の `git` を実行する
pub struct LocalGit {
    program: String,
}

impl LocalGit {
    /// PATH 上の `git` を使う。版が古ければ `UnsupportedGitVersion` を返す
    pub fn new() -> Result<LocalGit, GitError> {
        LocalGit::with_program("git")
    }

    pub fn with_program(program: &str) -> Result<LocalGit, GitError> {
        let git = LocalGit { program: program.to_string() };
        let out = git.command(Path::new("."), &["--version"]).output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::GitNotFound,
            _ => GitError::Io { detail: e.to_string() },
        })?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let version = GitVersion::parse(&text).ok_or_else(|| GitError::Parse { detail: format!("git --version: {}", text.trim()) })?;
        if version < MIN_GIT_VERSION {
            return Err(GitError::UnsupportedGitVersion { found: text.trim().to_string() });
        }
        Ok(git)
    }

    fn command<S: AsRef<OsStr>>(&self, cwd: &Path, args: &[S]) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(COMMON_ARGS)
            .args(args)
            .current_dir(cwd)
            // 認証は Git Credential Manager に任せ、端末での入力は待たない
            .env("GIT_TERMINAL_PROMPT", "0")
            // status がインデックスを書き換えないようにする。書き換えるとフォルダの監視が拾い、再読み込みが繰り返される
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // 画面のアプリから呼んだとき、コンソールのウィンドウを出さない
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }
}

impl GitRunner for LocalGit {
    fn run_env(&self, cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Output, GitError> {
        let mut cmd = self.command(cwd, args);
        cmd.envs(env.iter().copied());
        cmd.output().map_err(|e| GitError::Io { detail: e.to_string() })
    }
}

/// 成功したときの標準出力をバイト列のまま返し、失敗なら `Failed` にする
pub(crate) fn stdout_bytes(out: Output) -> Result<Vec<u8>, GitError> {
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(GitError::Failed { code: out.status.code(), stderr: String::from_utf8_lossy(&out.stderr).trim().to_string() })
    }
}

/// 成功したときの標準出力を返し、失敗なら `Failed` にする
pub(crate) fn stdout_of(out: Output) -> Result<String, GitError> {
    if out.status.success() {
        String::from_utf8(out.stdout).map_err(|e| GitError::Parse { detail: e.to_string() })
    } else {
        Err(GitError::Failed { code: out.status.code(), stderr: String::from_utf8_lossy(&out.stderr).trim().to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_version() {
        assert_eq!(GitVersion::parse("git version 2.47.0.windows.2\n"), Some(GitVersion { major: 2, minor: 47, patch: 0 }));
        assert_eq!(GitVersion::parse("git version 2.40.1"), Some(GitVersion { major: 2, minor: 40, patch: 1 }));
        assert_eq!(GitVersion::parse("git version 2.39"), Some(GitVersion { major: 2, minor: 39, patch: 0 }));
        assert_eq!(GitVersion::parse("hello"), None);
        assert!(GitVersion::parse("git version 2.39.5").unwrap() < MIN_GIT_VERSION);
    }
}
