//! GitHub にリポジトリを作る(FR-RM-09)。
//! ログインは Git Credential Manager に任せ、`git credential fill` で受け取った資格情報で GitHub の API を呼ぶ。資格情報はどこにも保存しない。

use std::io::Write;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};

const API_VERSION: &str = "2026-03-10";

/// 作ったリポジトリ
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedRepo {
    #[serde(alias = "full_name")]
    full_name: String,
    #[serde(alias = "clone_url")]
    clone_url: String,
    #[serde(alias = "html_url")]
    html_url: String,
}

/// GitHub の失敗の応答。errors に名前の重複などの理由が入る
#[derive(Deserialize)]
struct ApiError {
    message: Option<String>,
    #[serde(default)]
    errors: Vec<ApiErrorItem>,
}

#[derive(Deserialize)]
struct ApiErrorItem {
    message: Option<String>,
}

/// github.com の資格情報を Git Credential Manager から受け取る。保存されていなければ Git Credential Manager がログインの画面を出す
fn github_password() -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.args(["credential", "fill"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("git を起動できません: {}", e))?;
    child.stdin.take().ok_or("git に書き込めません")?.write_all(b"protocol=https\nhost=github.com\n\n").map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("GitHub にログインできませんでした: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.strip_prefix("password=").map(str::to_string))
        .filter(|p| !p.is_empty())
        .ok_or_else(|| "GitHub にログインできませんでした".to_string())
}

/// ログインしている人の GitHub アカウントにリポジトリを作る。中身は空のままにする(push で入れる)
#[tauri::command]
pub async fn github_create_repo(name: String, description: String, private: bool) -> Result<CreatedRepo, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("リポジトリ名を入れてください".into());
    }
    let token = tauri::async_runtime::spawn_blocking(github_password).await.map_err(|e| e.to_string())??;
    // Windows の証明書ストアとプロキシの設定を使う
    let client = reqwest::Client::builder().user_agent("ReveilleTree").build().map_err(|e| e.to_string())?;
    let res = client
        .post("https://api.github.com/user/repos")
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .json(&serde_json::json!({ "name": name, "description": description.trim(), "private": private }))
        .send()
        .await
        .map_err(|e| format!("GitHub に接続できません: {}", e))?;
    let status = res.status();
    let text = res.text().await.map_err(|e| format!("GitHub に接続できません: {}", e))?;
    if status.is_success() {
        return serde_json::from_str(&text).map_err(|_| format!("GitHub の応答を読めません: {}", text));
    }
    let detail = serde_json::from_str::<ApiError>(&text)
        .map(|e| {
            let mut parts: Vec<String> = e.message.into_iter().collect();
            parts.extend(e.errors.into_iter().filter_map(|x| x.message));
            parts.join(" / ")
        })
        .unwrap_or(text);
    Err(match status.as_u16() {
        401 => format!("GitHub のログインが通りませんでした: {}", detail),
        403 => format!("このログインではリポジトリを作れません: {}", detail),
        422 => format!("この名前では作れません(同じ名前のリポジトリがあるかもしれません): {}", detail),
        _ => format!("GitHub が {} を返しました: {}", status, detail),
    })
}
