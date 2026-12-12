//! アプリの設定(FR-AP-01〜06)。利用者が手で編集できる JSON ファイルに保存する(NFR-03)。
//! 中身の形は画面が決める。ここでは JSON のオブジェクトであることだけを確かめて読み書きする

use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::{AppHandle, Manager};

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("settings.json"))
}

/// JSON のオブジェクトとして読む。先頭の BOM は外す(メモ帳などで保存されたとき)
fn parse_object(text: &str) -> Result<Map<String, Value>, String> {
    match serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err("設定のファイルが JSON のオブジェクトではありません".into()),
        Err(e) => Err(format!("設定のファイルを JSON として読めません: {}", e)),
    }
}

/// 保存してある設定。ファイルがまだ無ければ空のオブジェクト
#[tauri::command(async)]
pub fn read_settings(app: AppHandle) -> Result<Map<String, Value>, String> {
    let path = settings_path(&app)?;
    match std::fs::read_to_string(&path) {
        Ok(text) => parse_object(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(e) => Err(format!("{}: {}", path.display(), e)),
    }
}

#[tauri::command(async)]
pub fn write_settings(app: AppHandle, settings: Map<String, Value>) -> Result<(), String> {
    let path = settings_path(&app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n").map_err(|e| format!("{}: {}", path.display(), e))
}

/// 設定のファイルを OS の既定のアプリで開く。まだ無ければ空のオブジェクトで作ってから開く
#[tauri::command(async)]
pub fn open_settings_file(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let path = settings_path(&app)?;
    if !path.exists() {
        write_settings(app.clone(), Map::new())?;
    }
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

/// 設定を選んだファイルに書き出す
#[tauri::command(async)]
pub fn export_settings(app: AppHandle, path: String) -> Result<(), String> {
    let settings = read_settings(app)?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n").map_err(|e| format!("{}: {}", path, e))
}

/// 選んだファイルの中身で設定を置き換え、読み込んだ設定を返す
#[tauri::command(async)]
pub fn import_settings(app: AppHandle, path: String) -> Result<Map<String, Value>, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {}", path, e))?;
    let settings = parse_object(&text)?;
    write_settings(app, settings.clone())?;
    Ok(settings)
}

/// 選んだファイルに JSON を書く(リポジトリの設定の書き出し、FR-CF-05)
#[tauri::command(async)]
pub fn write_json_file(path: String, value: Value) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&value).map_err(|e| e.to_string())?;
    std::fs::write(&path, text + "\n").map_err(|e| format!("{}: {}", path, e))
}

/// 選んだファイルを JSON のオブジェクトとして読む(リポジトリの設定の読み込み、FR-CF-05)
#[tauri::command(async)]
pub fn read_json_file(path: String) -> Result<Map<String, Value>, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {}", path, e))?;
    parse_object(&text)
}

/// URL をブラウザで開く(Issue へのリンク、FR-DT-13)。http と https だけを開く
#[tauri::command(async)]
pub fn open_url(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("http か https の URL だけを開けます: {}", url));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

/// インストールされているフォント
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FontInfo {
    /// CSS で指定する英語のファミリー名
    name: String,
    /// 画面に出す名前(日本語のフォントは日本語名)
    label: String,
    /// 等幅か
    mono: bool,
}

/// フォントの一覧を JSON で出力する PowerShell のスクリプト。
/// 等幅かどうかは、細い文字と太い文字を同じ数だけ並べた幅が等しいかで決める
const LIST_FONTS_SCRIPT: &str = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\r
Add-Type -AssemblyName System.Drawing\r
$bmp = New-Object System.Drawing.Bitmap 1, 1\r
$g = [System.Drawing.Graphics]::FromImage($bmp)\r
$out = foreach ($f in (New-Object System.Drawing.Text.InstalledFontCollection).Families) {\r
	$mono = $false\r
	if ($f.IsStyleAvailable([System.Drawing.FontStyle]::Regular)) {\r
		$font = New-Object System.Drawing.Font($f, 12)\r
		$mono = [Math]::Abs($g.MeasureString('iiiiiiiiii', $font).Width - $g.MeasureString('WWWWWWWWWW', $font).Width) -lt 1\r
		$font.Dispose()\r
	}\r
	[pscustomobject]@{ name = $f.GetName(1033); label = $f.Name; mono = $mono }\r
}\r
ConvertTo-Json -InputObject @($out) -Compress";

/// 一覧を作るのに数秒かかるので、一度作ったら使い回す
static FONTS: Mutex<Option<Vec<FontInfo>>> = Mutex::new(None);

#[tauri::command(async)]
pub fn list_fonts() -> Result<Vec<FontInfo>, String> {
    if let Some(list) = FONTS.lock().unwrap().as_ref() {
        return Ok(list.clone());
    }
    if !cfg!(windows) {
        return Ok(vec![]);
    }
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &crate::terminal::encode_powershell(LIST_FONTS_SCRIPT)]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let list = parse_fonts(&String::from_utf8_lossy(&out.stdout))?;
    *FONTS.lock().unwrap() = Some(list.clone());
    Ok(list)
}

/// スクリプトの出力を、名前の重複を除いて表示名の順に並べる
fn parse_fonts(json: &str) -> Result<Vec<FontInfo>, String> {
    let data: Vec<FontInfo> = serde_json::from_str(json.trim_start_matches('\u{feff}').trim()).map_err(|e| e.to_string())?;
    let mut fonts: Vec<FontInfo> = Vec::new();
    for f in data {
        if !f.name.is_empty() && !fonts.iter().any(|x| x.name == f.name) {
            fonts.push(FontInfo { label: if f.label.is_empty() { f.name.clone() } else { f.label }, ..f });
        }
    }
    fonts.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 設定は_json_のオブジェクトだけ() {
        assert!(parse_object("\u{feff}{\"a\":1}").unwrap().contains_key("a"));
        assert!(parse_object("[1]").is_err());
        assert!(parse_object("{").is_err());
    }

    #[test]
    fn フォントの一覧() {
        let f = parse_fonts(r#"[{"name":"Yu Gothic","label":"游ゴシック","mono":false},{"name":"Consolas","label":"","mono":true},{"name":"Yu Gothic","label":"x","mono":false}]"#).unwrap();
        assert_eq!(f.iter().map(|x| x.label.as_str()).collect::<Vec<_>>(), ["Consolas", "游ゴシック"]);
    }
}
