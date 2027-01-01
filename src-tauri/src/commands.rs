//! Thin #[tauri::command] layer. OWNER: architect.
use crate::error::AppResult;
use crate::ssh;
use crate::state::AppState;
use crate::types::*;
use tauri::State;

#[tauri::command]
pub async fn list_hosts(state: State<'_, AppState>) -> AppResult<HostList> {
    let mut hosts = vec![];
    let mut errors = vec![];
    if let Some(p) = ssh::default_config_path().filter(|p| p.exists()) {
        match ssh::list_config_hosts(&p) {
            Ok(h) => hosts = h,
            Err(e) => errors.push(format!("~/.ssh/config: {e}")),
        }
    }
    match state.store.list() {
        Ok(saved) => hosts.extend(saved.into_iter().map(|s| HostEntry {
            id: s.id,
            name: s.name,
            source: HostSource::Saved,
            target: s.target,
        })),
        Err(e) => errors.push(format!("Saved connections (connections.json): {e}")),
    }
    Ok(HostList {
        hosts,
        error: (!errors.is_empty()).then(|| errors.join("\n")),
    })
}

#[tauri::command]
pub async fn resolve_host(target: ConnTarget) -> AppResult<HostDetails> {
    ssh::resolve(&target).await
}

#[tauri::command]
pub fn parse_ssh_command(cmdline: String) -> AppResult<ConnTarget> {
    ssh::parse_ssh_command(&cmdline)
}

#[tauri::command]
pub fn save_connection(
    state: State<'_, AppState>,
    conn: SavedConnection,
) -> AppResult<SavedConnection> {
    state.store.save(conn)
}

#[tauri::command]
pub fn delete_connection(state: State<'_, AppState>, id: String) -> AppResult<()> {
    state.store.delete(&id)
}

#[tauri::command]
pub async fn test_connection(target: ConnTarget) -> AppResult<TestResult> {
    ssh::test_connection(&target).await
}

#[tauri::command]
pub async fn connect(
    state: State<'_, AppState>,
    target: ConnTarget,
    session: Option<String>,
    create: bool,
) -> AppResult<String> {
    let session = session
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| crate::tmux::DEFAULT_SESSION.into());
    state.tmux.connect(target, session, create).await
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>, conn_id: String) -> AppResult<()> {
    state.tmux.disconnect(&conn_id).await
}

#[tauri::command]
pub async fn send_input(
    state: State<'_, AppState>,
    conn_id: String,
    pane_id: String,
    text: String,
    bracketed: bool,
    submit: bool,
) -> AppResult<()> {
    state
        .tmux
        .send_input(&conn_id, &pane_id, &text, bracketed, submit)
        .await
}

#[tauri::command]
pub async fn send_raw(
    state: State<'_, AppState>,
    conn_id: String,
    pane_id: String,
    data: String,
) -> AppResult<()> {
    state.tmux.send_raw(&conn_id, &pane_id, &data).await
}

#[tauri::command]
pub async fn resize(
    state: State<'_, AppState>,
    conn_id: String,
    cols: u16,
    rows: u16,
) -> AppResult<()> {
    state.tmux.resize(&conn_id, cols, rows).await
}

#[tauri::command]
pub async fn tmux_action(
    state: State<'_, AppState>,
    conn_id: String,
    action: TmuxAction,
) -> AppResult<()> {
    state.tmux.action(&conn_id, action).await
}

#[tauri::command]
pub async fn request_restore(
    state: State<'_, AppState>,
    conn_id: String,
    pane_id: String,
) -> AppResult<()> {
    state.tmux.request_restore(&conn_id, &pane_id).await
}

#[tauri::command]
pub async fn list_sessions(target: ConnTarget) -> AppResult<Vec<SessionInfo>> {
    crate::tmux::sessions::list(&target).await
}

#[tauri::command]
pub async fn kill_session(target: ConnTarget, name: String) -> AppResult<()> {
    crate::tmux::sessions::kill(&target, &name).await
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppResult<crate::settings::Settings> {
    state.settings.get()
}

/// Hide or unhide a host in the sidebar. Returns the updated settings.
#[tauri::command]
pub fn set_host_hidden(
    state: State<'_, AppState>,
    id: String,
    hidden: bool,
) -> AppResult<crate::settings::Settings> {
    state
        .settings
        .update(|s| crate::settings::set_hidden(s, &id, hidden))
}

/// Mute or unmute a host's notifications (bell / OSC 9 / 777). Returns the updated settings.
#[tauri::command]
pub fn set_host_muted(
    state: State<'_, AppState>,
    id: String,
    muted: bool,
) -> AppResult<crate::settings::Settings> {
    state
        .settings
        .update(|s| crate::settings::set_muted(s, &id, muted))
}

/// Remember that a host connected / listed sessions successfully. Returns the updated settings.
#[tauri::command]
pub fn mark_host_working(
    state: State<'_, AppState>,
    id: String,
) -> AppResult<crate::settings::Settings> {
    state
        .settings
        .update(|s| crate::settings::mark_working(s, &id))
}

/// Pick the terminal colour preset (None = default). Returns the updated settings.
#[tauri::command]
pub fn set_terminal_theme(
    state: State<'_, AppState>,
    id: Option<String>,
) -> AppResult<crate::settings::Settings> {
    if let Some(t) = id.as_ref().filter(|t| !crate::settings::valid_theme_id(t)) {
        return Err(crate::error::AppError::Invalid(format!(
            "bad theme id: {t:?}"
        )));
    }
    state.settings.update(|s| s.terminal_theme = id)
}

/// Post a macOS notification (a background pane rang the bell or sent OSC 9 / 777).
#[tauri::command]
pub fn notify(app: tauri::AppHandle, title: String, body: String) -> AppResult<()> {
    use tauri_plugin_notification::NotificationExt as _;
    let clip = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    app.notification()
        .builder()
        .title(clip(&title, 120))
        .body(clip(&body, 400))
        .show()
        .map_err(|e| crate::error::AppError::Invalid(format!("notification failed: {e}")))
}

/// Dock badge: number of windows waiting for attention (0 clears it).
#[tauri::command]
pub fn set_attention_count(app: tauri::AppHandle, count: u32) -> AppResult<()> {
    use tauri::Manager as _;
    if let Some(w) = app.get_webview_window("main") {
        w.set_badge_count((count > 0).then_some(i64::from(count)))
            .map_err(|e| crate::error::AppError::Invalid(format!("badge failed: {e}")))?;
    }
    Ok(())
}

/// Status line of the menu-bar icon's menu: how many connections are up.
#[tauri::command]
pub fn set_tray_status(tray: State<'_, crate::tray::Tray>, connected: u32, total: u32) {
    tray.set_status(connected, total);
}

/// Pick the terminal font (None = system monospace) and size (None = default). Returns the
/// updated settings.
#[tauri::command]
pub fn set_terminal_font(
    state: State<'_, AppState>,
    font: Option<String>,
    size: Option<u8>,
) -> AppResult<crate::settings::Settings> {
    if let Some(f) = font
        .as_ref()
        .filter(|f| !crate::settings::valid_theme_id(f))
    {
        return Err(crate::error::AppError::Invalid(format!(
            "bad font id: {f:?}"
        )));
    }
    if let Some(n) = size.filter(|n| !crate::settings::FONT_SIZES.contains(n)) {
        return Err(crate::error::AppError::Invalid(format!(
            "font size {n} out of range"
        )));
    }
    state.settings.update(|s| {
        s.terminal_font = font;
        s.terminal_font_size = size;
    })
}

/// Light or dark title bar and menus (app-wide on macOS).
pub fn theme(dark: bool) -> tauri::Theme {
    if dark {
        tauri::Theme::Dark
    } else {
        tauri::Theme::Light
    }
}

/// What shows until the page has drawn itself: `--surface` in src/app.css.
pub fn background(dark: bool) -> tauri::window::Color {
    if dark {
        tauri::window::Color(0x1f, 0x20, 0x24, 0xff)
    } else {
        tauri::window::Color(0xff, 0xff, 0xff, 0xff)
    }
}

/// The app follows the terminal preset: `dark` is whether that is a dark one. Remembered for
/// the next launch.
#[tauri::command]
pub fn set_appearance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    dark: bool,
) -> AppResult<()> {
    use tauri::Manager as _;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_theme(Some(theme(dark)));
        let _ = w.set_background_color(Some(background(dark)));
    }
    if state.settings.get()?.dark != dark {
        state.settings.update(|s| s.dark = dark)?;
    }
    Ok(())
}

/// Open or close the left panel. Returns the updated settings.
#[tauri::command]
pub fn set_sidebar_hidden(
    state: State<'_, AppState>,
    hidden: bool,
) -> AppResult<crate::settings::Settings> {
    state.settings.update(|s| s.sidebar_hidden = hidden)
}

/// What was open when the app was last used.
#[tauri::command]
pub fn load_open(state: State<'_, AppState>) -> OpenState {
    state.open.load()
}

#[tauri::command]
pub fn save_open(state: State<'_, AppState>, open: OpenState) -> AppResult<()> {
    if crate::tray::quitting() {
        return Ok(()); // quitting disconnects everything; that isn't the user closing it
    }
    state.open.save(&open)
}

/// The text of a tmux buffer on the server (announced by `pl://buffer`).
#[tauri::command]
pub async fn read_buffer(
    state: State<'_, AppState>,
    conn_id: String,
    name: String,
) -> AppResult<String> {
    state.tmux.read_buffer(&conn_id, &name).await
}

/// Put text on the Mac clipboard (the web view may only do that during a click or key press).
/// Deliberately no command reads it: a server can offer text, never see what is there.
#[tauri::command]
pub async fn write_clipboard(text: String) -> AppResult<()> {
    use tokio::io::AsyncWriteExt as _;
    let mut child = tokio::process::Command::new("/usr/bin/pbcopy")
        .env("LC_CTYPE", "UTF-8") // else it takes the text for Mac Roman
        .stdin(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(text.as_bytes()).await?;
    }
    let status = child.wait().await?;
    if status.success() {
        Ok(())
    } else {
        Err(crate::error::AppError::Invalid(format!("pbcopy: {status}")))
    }
}
