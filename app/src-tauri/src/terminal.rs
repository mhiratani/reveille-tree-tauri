//! リポジトリのフォルダでターミナルを開く(FR-RP-08)。
//! Windows Terminal があればその PowerShell のタブで、無ければ PowerShell のウィンドウを単独で開く

use std::path::Path;
use std::process::Command;

#[tauri::command]
pub fn open_terminal(repo: String) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("ターミナルを開く機能は、いまは Windows だけに対応しています".into());
    }
    if !Path::new(&repo).is_dir() {
        return Err(format!("フォルダがありません: {}", repo));
    }
    // パスはスクリプトに埋めて -EncodedCommand で渡す。コマンドラインに置かないので、記号や空白を含むパスでも解釈されない
    let script = format!("Set-Location -LiteralPath '{}'", repo.replace('\'', "''"));
    let encoded = encode_powershell(&script);
    let ps_args = ["-NoLogo", "-NoExit", "-EncodedCommand", encoded.as_str()];
    let wt = Command::new("wt.exe").args(["--title", "ReViTree", "powershell.exe"]).args(ps_args).current_dir(&repo).spawn();
    if wt.is_ok() {
        return Ok(());
    }
    open_console(&repo, &encoded).map_err(|e| format!("ターミナルを開けませんでした: {}", e))
}

#[cfg(windows)]
fn open_console(repo: &str, encoded: &str) -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Base64 は cmd.exe にとって特別な記号を含まないので、そのまま start へ渡せる
    Command::new("cmd.exe")
        .raw_arg(format!("/d /c start \"ReViTree\" powershell.exe -NoLogo -NoExit -EncodedCommand {}", encoded))
        .current_dir(repo)
        .spawn()
        .map(|_| ())
}

#[cfg(not(windows))]
fn open_console(_repo: &str, _encoded: &str) -> std::io::Result<()> {
    Err(std::io::Error::other("Windows だけに対応"))
}

/// powershell.exe の -EncodedCommand に渡す形(UTF-16LE の Base64)にする
fn encode_powershell(script: &str) -> String {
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
}
