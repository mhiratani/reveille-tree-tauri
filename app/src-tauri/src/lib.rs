//! ReViTree のアプリ本体。画面からの呼び出しを revitree-git の関数へ渡し、リポジトリの変化を知らせる。

mod commands;
mod github;
mod settings;
mod terminal;
mod watch;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(commands::Git::default())
        .manage(watch::RepoWatcher::default())
        .invoke_handler(tauri::generate_handler![
            commands::open_repo,
            commands::set_ssh_hosts,
            commands::add_ssh_repo,
            commands::list_ssh_config_hosts,
            commands::list_refs,
            commands::list_branch_summaries,
            commands::list_commits,
            commands::list_stashes,
            commands::working_changes,
            commands::commit_details,
            commands::compare,
            commands::file_at,
            commands::file_diff,
            commands::open_diff_tool,
            commands::open_in_editor,
            commands::open_folder,
            commands::tag_details,
            commands::read_user,
            commands::create_branch,
            commands::checkout,
            commands::checkout_remote_branch,
            commands::rename_branch,
            commands::delete_branch,
            commands::merge,
            commands::rebase,
            commands::push_branch,
            commands::delete_remote_branch,
            commands::fetch_into_branch,
            commands::pull,
            commands::archive,
            commands::add_tag,
            commands::delete_tag,
            commands::push_tag,
            commands::cherry_pick,
            commands::revert,
            commands::drop_commit,
            commands::reset,
            commands::stash_push,
            commands::stash_apply,
            commands::stash_pop,
            commands::stash_drop,
            commands::stash_branch,
            commands::clean_untracked,
            commands::restore_file,
            commands::fetch,
            commands::add_remote,
            commands::clone_repo,
            github::github_user,
            github::github_login_start,
            github::github_login_check,
            github::github_logout,
            github::github_repos,
            commands::edit_remote,
            commands::remove_remote,
            commands::prune_remote,
            commands::set_user,
            commands::unset_user,
            watch::watch_repo,
            terminal::open_terminal,
            commands::read_git_config,
            commands::write_git_config,
            commands::list_diff_tools,
            settings::read_settings,
            settings::write_settings,
            settings::open_settings_file,
            settings::export_settings,
            settings::import_settings,
            settings::list_fonts,
            settings::write_json_file,
            settings::read_json_file,
            settings::open_url,
        ])
        .run(tauri::generate_context!())
        .expect("ReViTree を起動できない");
}
