//! リポジトリのフォルダでターミナルを開く(FR-RP-08)。
//! Windows Terminal があればその PowerShell のタブで、無ければ PowerShell のウィンドウを単独で開く。
//! SSH 先のリポジトリなら、そのターミナルから ssh でつなぎ、リモートのフォルダでログインシェルを開く

use std::path::Path;
use std::process::Command;

use revitree_git::{cd_target, parse_ssh_repo, sh_quote, ssh_args};
use tauri::State;

use crate::commands::Git;

/// `rebase` があれば、そのリビジョンの上への対話的リベースを始める(FR-BR-07)。終わったあともシェルは開いたままにする
#[tauri::command]
pub fn open_terminal(s: State<Git>, repo: String, rebase: Option<String>) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("ターミナルを開く機能は、いまは Windows だけに対応しています".into());
    }
    if let Some(onto) = &rebase {
        if onto.is_empty() || onto.starts_with('-') {
            return Err(format!("リベース先が正しくありません: {}", onto));
        }
    }
    let (script, cwd) = match parse_ssh_repo(&repo) {
        Some((id, path)) => {
            let host = s.host(id).map_err(|e| e.to_string())?;
            // 入力を求めてよい(パスワードやパスフレーズを打てる)ので、BatchMode は付けない
            let run = rebase.as_deref().map(|onto| format!("git rebase -i {}; ", sh_quote(onto))).unwrap_or_default();
            let remote = format!("cd {} && {}exec \"$SHELL\" -l", cd_target(path), run);
            let mut args = vec!["ssh".to_string(), "-t".to_string()];
            args.extend(ssh_args(&host, false));
            args.push(remote);
            (command_script(&args.iter().map(|a| arg_quote(a)).collect::<Vec<_>>().join(" ")), None)
        }
        None => {
            if !Path::new(&repo).is_dir() {
                return Err(format!("フォルダがありません: {}", repo));
            }
            let mut script = format!("Set-Location -LiteralPath {}", ps_quote(&repo));
            if let Some(onto) = &rebase {
                script.push_str(&format!("\n& git rebase -i {}", ps_quote(onto)));
            }
            (script, Some(repo.as_str()))
        }
    };
    // スクリプトは -EncodedCommand で渡す。コマンドラインに置かないので、記号や空白を含むパスでも解釈されない
    let encoded = encode_powershell(&script);
    let ps_args = ["-NoLogo", "-NoExit", "-EncodedCommand", encoded.as_str()];
    let mut wt = Command::new("wt.exe");
    wt.args(["--title", "ReViTree", "powershell.exe"]).args(ps_args);
    if let Some(dir) = cwd {
        wt.current_dir(dir);
    }
    if wt.spawn().is_ok() {
        return Ok(());
    }
    open_console(cwd, &encoded).map_err(|e| format!("ターミナルを開けませんでした: {}", e))
}

/// コマンドラインを cmd.exe の遅延展開(!VAR!)で実行するスクリプト。
/// 展開した結果の & | < > ^ % は解釈されないので、パスやホスト名の記号がコマンドとして動かない
fn command_script(command_line: &str) -> String {
    format!("[Environment]::SetEnvironmentVariable('REVITREE_CMD', {})\n& cmd.exe /d /v:on /c '!REVITREE_CMD!'", ps_quote(command_line))
}

#[cfg(windows)]
fn open_console(cwd: Option<&str>, encoded: &str) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Base64 は cmd.exe にとって特別な記号を含まないので、そのまま start へ渡せる
    let mut cmd = Command::new("cmd.exe");
    cmd.raw_arg(format!("/d /c start \"ReViTree\" powershell.exe -NoLogo -NoExit -EncodedCommand {}", encoded));
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    cmd.spawn().map(|_| ())
}

#[cfg(not(windows))]
fn open_console(_cwd: Option<&str>, _encoded: &str) -> std::io::Result<()> {
    Err(std::io::Error::other("Windows だけに対応"))
}

/// PowerShell の単一引用符の文字列。' と、PowerShell が同じく引用符とみなす ‘ ’ ‚ ‛ は2つ重ねる
fn ps_quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// Windows のコマンドラインの1引数(CRT の解釈の規則)。空白か " を含むときだけ引用符で囲む
fn arg_quote(s: &str) -> String {
    if !s.is_empty() && !s.contains(|c: char| c.is_whitespace() || c == '"') {
        return s.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in s.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(backslashes * 2));
    out.push('"');
    out
}

/// powershell.exe の -EncodedCommand に渡す形(UTF-16LE の Base64)にする
pub fn encode_powershell(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    base64(&bytes)
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_の端数() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foob"), "Zm9vYg==");
    }

    #[test]
    fn powershell_の形() {
        // "a" は UTF-16LE で 61 00
        assert_eq!(encode_powershell("a"), "YQA=");
    }

    #[test]
    fn 引用符() {
        assert_eq!(ps_quote("C:\\it's"), "'C:\\it''s'");
        assert_eq!(ps_quote("a\u{2019}b"), "'a\u{2019}\u{2019}b'");
        assert_eq!(arg_quote("me@srv"), "me@srv");
        assert_eq!(arg_quote("cd '/a b' && exec \"$SHELL\" -l"), "\"cd '/a b' && exec \\\"$SHELL\\\" -l\"");
        assert_eq!(arg_quote("C:\\a b\\"), "\"C:\\a b\\\\\"");
        assert_eq!(arg_quote(""), "\"\"");
    }
}
