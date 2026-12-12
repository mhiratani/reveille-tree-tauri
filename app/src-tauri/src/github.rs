//! GitHub へのログインと、自分のリポジトリの一覧(FR-GH-01〜03)。
//! ログインは GitHub のデバイスフローで行い、トークンは Windows の資格情報マネージャーに置く。

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// GitHub に登録した OAuth App の Client ID。秘密の値ではない(デバイスフローは Client secret を使わない)
const CLIENT_ID: &str = "";
/// 非公開のリポジトリも一覧に出すため repo を求める
const SCOPE: &str = "repo";
const API: &str = "https://api.github.com";
const API_VERSION: &str = "2026-03-10";
const KEYRING_SERVICE: &str = "app.revitree.desktop";
const KEYRING_USER: &str = "github";

/// 資格情報マネージャーに置くトークン。期限の無いトークンなら refresh_token と expires_at は無い
#[derive(Serialize, Deserialize)]
struct StoredToken {
    access_token: String,
    refresh_token: Option<String>,
    /// アクセストークンが切れる時刻(UNIX 秒)
    expires_at: Option<u64>,
}

/// GitHub の token エンドポイントの応答。失敗も 200 で `error` に入って返る
#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    error: Option<String>,
    error_description: Option<String>,
    interval: Option<u64>,
}

/// ログインの最初に画面へ渡すもの。利用者は verification_uri を開いて user_code を入れる
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    #[serde(alias = "device_code")]
    device_code: String,
    #[serde(alias = "user_code")]
    user_code: String,
    #[serde(alias = "verification_uri")]
    verification_uri: String,
    #[serde(alias = "expires_in")]
    expires_in: u64,
    interval: u64,
}

/// ログインの待ち状態。画面は Pending なら interval 秒あけてもう一度確かめる
#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LoginState {
    Pending { interval: Option<u64> },
    Done { login: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GithubRepo {
    full_name: String,
    clone_url: String,
    ssh_url: String,
    private: bool,
    description: Option<String>,
    pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct ApiRepo {
    full_name: String,
    clone_url: String,
    ssh_url: String,
    private: bool,
    description: Option<String>,
    pushed_at: Option<String>,
}

#[derive(Deserialize)]
struct ApiUser {
    login: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn client_id() -> Result<&'static str, String> {
    if CLIENT_ID.is_empty() {
        return Err("GitHub の Client ID が組み込まれていません".into());
    }
    Ok(CLIENT_ID)
}

/// HTTP の実行口。Windows の証明書ストアとプロキシの設定を使う
fn http() -> Result<&'static reqwest::Client, String> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| reqwest::Client::builder().user_agent("ReveilleTree").build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| e.clone())
}

fn net_error(e: reqwest::Error) -> String {
    format!("GitHub に接続できません: {}", e)
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_USER).map_err(|e| format!("資格情報マネージャーを使えません: {}", e))
}

fn load_token() -> Result<Option<StoredToken>, String> {
    match entry()?.get_password() {
        Ok(text) => Ok(serde_json::from_str(&text).ok()),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("資格情報マネージャーから読めません: {}", e)),
    }
}

fn save_token(t: &StoredToken) -> Result<(), String> {
    let text = serde_json::to_string(t).map_err(|e| e.to_string())?;
    entry()?.set_password(&text).map_err(|e| format!("資格情報マネージャーに保存できません: {}", e))
}

fn delete_token() -> Result<(), String> {
    match entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("資格情報マネージャーから消せません: {}", e)),
    }
}

/// token エンドポイントを呼ぶ。JSON で受け取るため Accept を付ける
async fn token_request(form: &[(&str, &str)]) -> Result<TokenResponse, String> {
    let res = http()?.post("https://github.com/login/oauth/access_token").header("Accept", "application/json").form(form).send().await.map_err(net_error)?;
    res.json::<TokenResponse>().await.map_err(net_error)
}

fn stored_from(r: &TokenResponse, access: String) -> StoredToken {
    StoredToken { access_token: access, refresh_token: r.refresh_token.clone(), expires_at: r.expires_in.map(|s| now() + s) }
}

/// 使えるアクセストークン。切れかけていればリフレッシュトークンで取り直し、取り直せなければログアウトする
async fn access_token() -> Result<String, String> {
    let Some(t) = load_token()? else { return Err("GitHub にログインしていません".into()) };
    match (t.expires_at, &t.refresh_token) {
        (Some(at), Some(refresh)) if now() + 60 >= at => {
            let r = token_request(&[("client_id", client_id()?), ("grant_type", "refresh_token"), ("refresh_token", refresh)]).await?;
            match r.access_token.clone() {
                Some(access) => {
                    save_token(&stored_from(&r, access.clone()))?;
                    Ok(access)
                }
                None => {
                    delete_token()?;
                    Err("GitHub のログインの期限が切れました。もう一度ログインしてください".into())
                }
            }
        }
        _ => Ok(t.access_token),
    }
}

async fn api_get(token: &str, path: &str) -> Result<reqwest::Response, String> {
    let res = http()?
        .get(format!("{}{}", API, path))
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", API_VERSION)
        .send()
        .await
        .map_err(net_error)?;
    if res.status() == reqwest::StatusCode::UNAUTHORIZED {
        // 取り消されたトークンは持っていても使えないので消す
        delete_token()?;
        return Err("GitHub のログインが無効になりました。もう一度ログインしてください".into());
    }
    if !res.status().is_success() {
        return Err(format!("GitHub が {} を返しました", res.status()));
    }
    Ok(res)
}

/// ログインしていればユーザー名。していなければ null
#[tauri::command]
pub async fn github_user() -> Result<Option<String>, String> {
    if load_token()?.is_none() {
        return Ok(None);
    }
    let token = access_token().await?;
    let user: ApiUser = api_get(&token, "/user").await?.json().await.map_err(net_error)?;
    Ok(Some(user.login))
}

/// デバイスフローを始める(FR-GH-01)
#[tauri::command]
pub async fn github_login_start() -> Result<DeviceCode, String> {
    let res = http()?
        .post("https://github.com/login/device/code")
        .header("Accept", "application/json")
        .form(&[("client_id", client_id()?), ("scope", SCOPE)])
        .send()
        .await
        .map_err(net_error)?;
    let text = res.text().await.map_err(net_error)?;
    serde_json::from_str::<DeviceCode>(&text).map_err(|_| match serde_json::from_str::<TokenResponse>(&text) {
        Ok(TokenResponse { error: Some(e), error_description, .. }) => format!("GitHub がログインを始められません: {}", error_description.unwrap_or(e)),
        _ => format!("GitHub の応答を読めません: {}", text),
    })
}

/// 利用者がコードを入れたかを確かめる。入れていればトークンを保存してユーザー名を返す
#[tauri::command]
pub async fn github_login_check(device_code: String) -> Result<LoginState, String> {
    let r = token_request(&[("client_id", client_id()?), ("device_code", &device_code), ("grant_type", "urn:ietf:params:oauth:grant-type:device_code")]).await?;
    if let Some(access) = r.access_token.clone() {
        save_token(&stored_from(&r, access))?;
        return Ok(LoginState::Done { login: github_user().await?.unwrap_or_default() });
    }
    match r.error.as_deref() {
        Some("authorization_pending") => Ok(LoginState::Pending { interval: None }),
        Some("slow_down") => Ok(LoginState::Pending { interval: r.interval }),
        Some("expired_token") => Err("コードの期限が切れました。もう一度ログインしてください".into()),
        Some("access_denied") => Err("GitHub でログインが取り消されました".into()),
        Some(e) => Err(format!("GitHub にログインできません: {}", r.error_description.clone().unwrap_or_else(|| e.to_string()))),
        None => Err("GitHub の応答を読めません".into()),
    }
}

/// ログアウトする。この PC に置いたトークンを消すだけで、GitHub 側の許可は残る(FR-GH-03)
#[tauri::command]
pub fn github_logout() -> Result<(), String> {
    delete_token()
}

/// 自分が見られるリポジトリを、最近 push した順に返す(FR-GH-02)
#[tauri::command]
pub async fn github_repos() -> Result<Vec<GithubRepo>, String> {
    let token = access_token().await?;
    let mut out = Vec::new();
    // 1ページ 100 件。多すぎる一覧は 1000 件で打ち切る
    for page in 1..=10 {
        let list: Vec<ApiRepo> = api_get(&token, &format!("/user/repos?per_page=100&sort=pushed&page={}", page)).await?.json().await.map_err(net_error)?;
        let n = list.len();
        out.extend(list.into_iter().map(|r| GithubRepo { full_name: r.full_name, clone_url: r.clone_url, ssh_url: r.ssh_url, private: r.private, description: r.description, pushed_at: r.pushed_at }));
        if n < 100 {
            break;
        }
    }
    Ok(out)
}
