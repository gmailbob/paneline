//! OWNER: architect.
mod commands;
pub mod error;
pub mod settings;
pub mod ssh;
mod state;
pub mod tmux;
pub mod types;

use std::sync::Arc;
use tauri::Manager as _;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            std::fs::create_dir_all(&dir)?;
            let store = ssh::Store::new(dir.join("connections.json"));
            let settings = settings::SettingsStore::new(dir.join("settings.json"));
            let sink = Arc::new(state::TauriSink(app.handle().clone()));
            app.manage(state::AppState {
                store,
                settings,
                tmux: tmux::Manager::new(sink),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_hosts,
            commands::resolve_host,
            commands::parse_ssh_command,
            commands::save_connection,
            commands::delete_connection,
            commands::test_connection,
            commands::connect,
            commands::disconnect,
            commands::send_input,
            commands::send_raw,
            commands::resize,
            commands::tmux_action,
            commands::request_restore,
            commands::list_sessions,
            commands::kill_session,
            commands::get_settings,
            commands::set_host_hidden,
            commands::mark_host_working,
            commands::set_terminal_theme,
            commands::set_terminal_font,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
