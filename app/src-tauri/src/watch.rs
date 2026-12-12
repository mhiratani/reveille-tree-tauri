//! 開いているリポジトリのフォルダの変化を監視し、`repo-changed` で画面に知らせる(設計書 §5、FR-HS-15)

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Mutex;
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, State};

/// 監視しているリポジトリ。別のリポジトリを開いたら置き換える
#[derive(Default)]
pub struct RepoWatcher(Mutex<Option<notify::RecommendedWatcher>>);

/// 変化が続いている間は待ち、落ち着いてから1回だけ知らせる
const QUIET: Duration = Duration::from_millis(300);

/// 履歴の表示に関係しない .git の中の変化(オブジェクトの追加、ロック、reflog)は無視する
fn relevant(path: &Path) -> bool {
    let p = path.to_string_lossy().replace('\\', "/");
    !(p.contains("/.git/objects/") || p.contains("/.git/logs/") || p.ends_with(".lock"))
}

#[tauri::command]
pub fn watch_repo(app: AppHandle, state: State<RepoWatcher>, path: String) -> Result<(), String> {
    // SSH 先のフォルダは監視できない。前のリポジトリの監視だけ止める
    if revitree_git::parse_ssh_repo(&path).is_some() {
        *state.0.lock().map_err(|e| e.to_string())? = None;
        return Ok(());
    }
    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        if let Ok(event) = res {
            if event.paths.iter().any(|p| relevant(p)) {
                let _ = tx.send(());
            }
        }
    })
    .map_err(|e| e.to_string())?;
    watcher.watch(Path::new(&path), RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    let repo = PathBuf::from(&path);
    // 監視を置き換えると送り手が消え、このスレッドも終わる
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            while rx.recv_timeout(QUIET).is_ok() {}
            let _ = app.emit("repo-changed", repo.to_string_lossy().to_string());
        }
    });
    *state.0.lock().map_err(|e| e.to_string())? = Some(watcher);
    Ok(())
}
