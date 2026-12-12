//! SSH 先のリポジトリで git を実行する(設計書 §1.2、FR-RP-02)。
//! この PC の `ssh` でつなぎ、リモートのシェルで `cd <フォルダ> && git …` を実行する

use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::runner::{GitVersion, MIN_GIT_VERSION, COMMON_ARGS};
use crate::{GitError, GitRunner};

/// SSH の接続先。鍵ファイルはパスだけを持ち、中身やパスフレーズは持たない
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SshHost {
    /// 識別子。リポジトリのキー `ssh://<id>/<パス>` に使う
    pub id: String,
    /// ホスト名、または ~/.ssh/config の Host の別名
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
    /// 秘密鍵のパス。無ければ ssh の既定とエージェントに任せる
    pub identity_file: Option<String>,
}

impl SshHost {
    /// 入力から接続先を作る。ホスト名・ユーザー名に使えない文字があれば理由を返す
    pub fn new(host: &str, user: &str, port: Option<u16>, identity_file: &str) -> Result<SshHost, String> {
        let host = host.trim();
        let user = user.trim();
        let identity_file = identity_file.trim();
        if host.is_empty() {
            return Err("ホスト名(または ~/.ssh/config の Host 名)を入力してください".into());
        }
        if port == Some(0) {
            return Err("ポート番号が正しくありません".into());
        }
        let id = format!("{}{}{}", if user.is_empty() { String::new() } else { format!("{}@", user) }, host, port.map(|p| format!(":{}", p)).unwrap_or_default());
        // 識別子はキーの一部になり、ssh の引数にもなるので、記号を限る
        if !id.chars().all(|c| c.is_ascii_alphanumeric() || "._@:-[]".contains(c)) || host.starts_with('-') || user.starts_with('-') {
            return Err("ホスト名かユーザー名に使えない文字があります".into());
        }
        Ok(SshHost {
            id,
            host: host.into(),
            user: (!user.is_empty()).then(|| user.into()),
            port,
            identity_file: (!identity_file.is_empty()).then(|| identity_file.into()),
        })
    }
}

pub const SSH_PREFIX: &str = "ssh://";

/// `ssh://<id>/<パス>` を接続先の識別子とリモートのパスに分ける。SSH のキーでなければ None
pub fn parse_ssh_repo(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix(SSH_PREFIX)?;
    let slash = rest.find('/')?;
    let (id, path) = rest.split_at(slash);
    (!id.is_empty()).then_some((id, path))
}

/// 接続先とリモートのフォルダからキーを作る。`~` から始まるフォルダは `ssh://<id>/~/…` にする
pub fn ssh_repo_key(host_id: &str, remote_path: &str) -> String {
    format!("{}{}{}{}", SSH_PREFIX, host_id, if remote_path.starts_with('/') { "" } else { "/" }, remote_path)
}

/// ssh の引数(接続先まで)。`batch` なら入力を求めずに失敗させる(画面の裏で実行するとき、入力待ちで止まらないように)
pub fn ssh_args(host: &SshHost, batch: bool) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if batch {
        // 鍵は ssh-agent か、パスフレーズの無い鍵を使う前提
        args.extend(["-o", "BatchMode=yes", "-o", "ConnectTimeout=15"].map(String::from));
    }
    // 初めてつなぐホストの鍵だけ自動で受け入れる。鍵が変わっていればつながない
    args.extend(["-o", "StrictHostKeyChecking=accept-new"].map(String::from));
    if let Some(port) = host.port {
        args.extend(["-p".to_string(), port.to_string()]);
    }
    if let Some(key) = &host.identity_file {
        args.extend(["-i".to_string(), key.clone(), "-o".to_string(), "IdentitiesOnly=yes".to_string()]);
    }
    args.push(match &host.user {
        Some(user) => format!("{}@{}", user, host.host),
        None => host.host.clone(),
    });
    args
}

/// POSIX のシェルの単一引用符
pub fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// リモートの `cd` の先。先頭の `~` は引用符に入れず、リモートのシェルに展開させる
pub fn cd_target(path: &str) -> String {
    let p = path.strip_prefix('/').filter(|p| *p == "~" || p.starts_with("~/")).unwrap_or(path);
    if p == "~" {
        "~".into()
    } else if let Some(rest) = p.strip_prefix("~/") {
        format!("~/{}", sh_quote(rest))
    } else {
        sh_quote(p)
    }
}

/// SSH 先で git を実行する口
pub struct SshGit {
    host: SshHost,
    /// ssh の実行ファイルと、その先頭に付ける引数(テストで差し替える)
    program: Vec<String>,
}

impl SshGit {
    pub fn new(host: SshHost) -> SshGit {
        SshGit { host, program: vec!["ssh".into()] }
    }

    /// ssh の代わりに使うプログラムを指定する(テスト用)。最後の引数にリモートで実行するコマンドが渡る
    pub fn with_program(host: SshHost, program: Vec<String>) -> SshGit {
        SshGit { host, program }
    }

    /// リモートのシェルでコマンドを実行する
    pub fn run_remote(&self, command: &str) -> Result<Output, GitError> {
        let mut cmd = Command::new(&self.program[0]);
        cmd.args(&self.program[1..]).args(ssh_args(&self.host, true)).arg(command).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => GitError::SshFailed { detail: "ssh が見つかりません。OpenSSH クライアントを入れてください".into() },
            _ => GitError::Io { detail: e.to_string() },
        })?;
        // ssh 自体の失敗(つながらない・認証できない)は 255 で終わる
        if out.status.code() == Some(255) {
            return Err(GitError::SshFailed { detail: String::from_utf8_lossy(&out.stderr).trim().to_string() });
        }
        Ok(out)
    }

    /// つながるか、リモートの Git が使えるかを確かめる
    pub fn test_connection(&self) -> Result<(), GitError> {
        let out = self.run_remote("git --version")?;
        if out.status.code() == Some(127) {
            return Err(GitError::RemoteGitNotFound);
        }
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let version = GitVersion::parse(&text).ok_or_else(|| GitError::Failed { code: out.status.code(), stderr: String::from_utf8_lossy(&out.stderr).trim().to_string() })?;
        if version < MIN_GIT_VERSION {
            return Err(GitError::UnsupportedGitVersion { found: text.trim().to_string() });
        }
        Ok(())
    }

    fn cd(cwd: &Path) -> String {
        cd_target(&cwd.to_string_lossy().replace('\\', "/"))
    }
}

impl GitRunner for SshGit {
    fn run_env(&self, cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<Output, GitError> {
        let mut command = format!("cd {} && GIT_TERMINAL_PROMPT=0 GIT_OPTIONAL_LOCKS=0", SshGit::cd(cwd));
        for (k, v) in env {
            command.push_str(&format!(" {}={}", k, sh_quote(v)));
        }
        command.push_str(" git");
        for a in COMMON_ARGS.iter().chain(args) {
            command.push(' ');
            command.push_str(&sh_quote(a));
        }
        self.run_remote(&command)
    }

    fn read_file(&self, cwd: &Path, path: &str) -> Result<Vec<u8>, GitError> {
        let out = self.run_remote(&format!("cd {} && cat -- {}", SshGit::cd(cwd), sh_quote(path)))?;
        if out.status.success() {
            Ok(out.stdout)
        } else {
            Err(GitError::Io { detail: String::from_utf8_lossy(&out.stderr).trim().to_string() })
        }
    }

    fn is_remote(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 引用符() {
        assert_eq!(sh_quote("a b"), "'a b'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(cd_target("/home/u/p q"), "'/home/u/p q'");
        assert_eq!(cd_target("/~"), "~");
        assert_eq!(cd_target("/~/src/a b"), "~/'src/a b'");
        assert_eq!(cd_target("~/x"), "~/'x'");
    }

    #[test]
    fn キー() {
        assert_eq!(parse_ssh_repo("ssh://u@h:22/home/u/p"), Some(("u@h:22", "/home/u/p")));
        assert_eq!(parse_ssh_repo("ssh://h/~/p"), Some(("h", "/~/p")));
        assert_eq!(parse_ssh_repo("C:/x"), None);
        assert_eq!(ssh_repo_key("h", "~/p"), "ssh://h/~/p");
        assert_eq!(ssh_repo_key("h", "/srv/p"), "ssh://h/srv/p");
    }

    #[test]
    fn 接続先() {
        let h = SshHost::new(" srv ", "me", Some(2222), "").unwrap();
        assert_eq!(h.id, "me@srv:2222");
        assert_eq!(ssh_args(&h, true), ["-o", "BatchMode=yes", "-o", "ConnectTimeout=15", "-o", "StrictHostKeyChecking=accept-new", "-p", "2222", "me@srv"]);
        assert!(SshHost::new("-oProxyCommand=x", "", None, "").is_err());
        assert!(SshHost::new("a b", "", None, "").is_err());
        assert!(SshHost::new("", "", None, "").is_err());
    }
}
