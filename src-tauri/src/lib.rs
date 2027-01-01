//! OWNER: architect.
mod commands;
pub mod error;
pub mod settings;
pub mod ssh;
mod state;
pub mod tmux;
mod tray;
pub mod types;

use std::sync::Arc;
use std::time::Duration;
use tauri::{Manager as _, RunEvent, WindowEvent};
/// How long quitting may wait for the servers to confirm that we detached.
const QUIT_GRACE: Duration = Duration::from_secs(3);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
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
            app.manage(tray::setup(app.handle())?);
            Ok(())
        })
        // Closing the window hides it; the app keeps running (and connected) in the Dock and
        // the menu bar until ⌘Q or the tray's Quit.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event
                && window.label() == "main"
                && !tray::quitting()
            {
                api.prevent_close();
                let _ = window.hide();
            }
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
            commands::set_host_muted,
            commands::mark_host_working,
            commands::set_terminal_theme,
            commands::set_terminal_font,
            commands::set_tray_status,
            commands::notify,
            commands::set_attention_count,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| match event {
            // Dock icon clicked while the window is hidden.
            RunEvent::Reopen { .. } => tray::show_main(app),
            RunEvent::ExitRequested { .. } => tray::set_quitting(),
            RunEvent::Exit => {
                let state = app.state::<state::AppState>();
                let _ = tauri::async_runtime::block_on(async {
                    tokio::time::timeout(QUIT_GRACE, state.tmux.disconnect_all()).await
                });
            }
            _ => {}
        });
}
