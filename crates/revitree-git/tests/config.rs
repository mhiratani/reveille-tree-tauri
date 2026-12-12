mod common;

use common::new_repo;
use revitree_git::{read_config, write_config, ConfigChange, ConfigScope, LocalGit};

#[test]
fn リポジトリの設定を書いて読み_消せる() {
    let dir = new_repo();
    let d = dir.path();
    let g = LocalGit::new().unwrap();
    let set = |key: &str, value: Option<&str>| ConfigChange { key: key.into(), value: value.map(Into::into) };
    write_config(&g, d, ConfigScope::Local, &[set("fetch.prune", Some("true")), set("user.signingKey", Some("鍵 A"))]).unwrap();
    let local = read_config(&g, d, Some(ConfigScope::Local)).unwrap();
    assert_eq!(local.get("fetch.prune").map(String::as_str), Some("true"));
    assert_eq!(local.get("user.signingkey").map(String::as_str), Some("鍵 A"), "キーは小文字で返る");
    // 有効な値にはリポジトリの設定も入る
    assert_eq!(read_config(&g, d, None).unwrap().get("fetch.prune").map(String::as_str), Some("true"));
    // 無いキーを消しても失敗しない
    write_config(&g, d, ConfigScope::Local, &[set("fetch.prune", None), set("fetch.prunetags", None)]).unwrap();
    assert!(!read_config(&g, d, Some(ConfigScope::Local)).unwrap().contains_key("fetch.prune"));
    assert!(write_config(&g, d, ConfigScope::Local, &[set("--add", Some("x"))]).is_err());
}
