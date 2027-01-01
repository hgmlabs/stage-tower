mod profiles;
mod remote;
mod ssh;
mod storage;
mod update;
use tauri::Manager;

fn main() -> std::process::ExitCode {
    if std::env::var_os(ssh::prompts::SOCKET).is_some() {
        return ssh::dialog::helper();
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(ssh::Sessions::default())
        .setup(|app| {
            let directory = match std::env::var_os("DEPLOY_TOWER_DATA_DIR") {
                Some(path) => path.into(),
                None => app.path().app_data_dir()?,
            };
            app.manage(storage::Storage::open(directory).map_err(std::io::Error::other)?);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            update::check_app_update,
            update::install_app_update,
            profiles::list_servers,
            profiles::projects::add_project,
            profiles::projects::rename_project,
            profiles::projects::remove_project,
            profiles::add_server,
            profiles::edit_server,
            profiles::remove_server,
            profiles::forget_credential,
            profiles::select_identity_file,
            profiles::alias::import_alias,
            ssh::connect,
            ssh::disconnect,
            ssh::identity::switch_user,
            ssh::identity::cancel_switch,
            ssh::terminal::open_terminal,
            ssh::terminal::resize_terminal,
            ssh::terminal::close_terminal,
            remote::workspace::remember_choice,
            remote::workspace::last_folder,
            remote::workspace::remember_folder,
            remote::browse,
            remote::resolve_folder,
            remote::branches::branches,
            remote::branches::save_base,
            remote::inspect::inspect_branch,
            remote::review::review,
            remote::review::cancel_review,
            remote::deploy::deploy,
            remote::history::unresolved_runs,
            remote::status::run_status,
            remote::status::acknowledge_run,
            remote::history::list_runs
        ])
        .build(tauri::generate_context!())
        .expect("Stage Tower could not start")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<ssh::Sessions>().shutdown();
            }
        });
    std::process::ExitCode::SUCCESS
}
