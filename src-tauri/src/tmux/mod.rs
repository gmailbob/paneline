//! tmux control-mode client. One long-lived `ssh <target> -- tmux -C new-session -A -s <name>`
//! process per connection; all panes/windows of that session are multiplexed over it.
//!
//! OWNER: agent "tmux". Public signatures of `Manager` are the contract; keep them.
//!
//! Structure: `Manager` keeps an `Arc<Mutex<HashMap<conn id, Conn>>>`. Each `Conn` has a
//! supervisor task (`client::supervise`) that runs one `Session` per ssh process and reconnects
//! with backoff. A session = writer task (command queue -> stdin) + reader loop (stdout ->
//! replies / notifications / events) + layout debouncer. See `client.rs` for the event-ordering
//! guarantees the UI can rely on.
use crate::error::{AppError, AppResult};
use crate::types::{ConnTarget, TmuxAction};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

mod client;
pub mod protocol;
pub mod sessions; // list / kill sessions over a one-off ssh call // control-mode line parser (%begin/%end/%error, %output, notifications)

/// Session name used when the user doesn't pick one.
pub const DEFAULT_SESSION: &str = "paneline";

/// Bytes of pasted text per `set-buffer` command (each byte may become 4 characters).
const PASTE_CHUNK: usize = 4096;
/// Gap between delivering composed text and the submitting Enter. Sent in the same burst, a
/// TUI such as Claude Code reads text+CR as one paste and inserts a newline instead of
/// submitting; a short pause makes the CR arrive as its own keypress.
const SUBMIT_GAP: std::time::Duration = std::time::Duration::from_millis(150);

/// Abstraction over "emit an event to the UI" so the manager is testable without Tauri.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: serde_json::Value);
}

pub struct Manager {
    sink: Arc<dyn EventSink>,
    conns: client::ConnMap,
}

fn check_pane(pane_id: &str) -> AppResult<()> {
    if protocol::is_pane_id(pane_id) {
        Ok(())
    } else {
        Err(AppError::Invalid(format!("bad pane id: {pane_id:?}")))
    }
}

fn check_window(window_id: &str) -> AppResult<()> {
    if protocol::is_window_id(window_id) {
        Ok(())
    } else {
        Err(AppError::Invalid(format!("bad window id: {window_id:?}")))
    }
}

impl Manager {
    pub fn new(sink: Arc<dyn EventSink>) -> Self {
        Self {
            sink,
            conns: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn conn(&self, conn_id: &str) -> AppResult<Arc<client::Conn>> {
        let map = self.conns.lock().unwrap_or_else(|e| e.into_inner());
        map.get(conn_id)
            .cloned()
            .ok_or_else(|| AppError::NotConnected(conn_id.into()))
    }

    /// Start (or attach to) tmux session `session` on `target`. Returns a new conn id.
    /// Without `create` the session has to exist, or the connection ends in `error`.
    /// Emits EV_STATE (connecting -> connected), EV_LAYOUT, EV_RESTORE for every pane,
    /// then EV_OUTPUT as output arrives. Reconnects automatically (with backoff) if the
    /// ssh process dies unexpectedly, until `disconnect`.
    pub async fn connect(
        &self,
        target: ConnTarget,
        session: String,
        create: bool,
    ) -> AppResult<String> {
        if !protocol::is_valid_session(&session) {
            return Err(AppError::Invalid(format!(
                "bad session name {session:?} (it can't be empty or contain ':')"
            )));
        }
        crate::ssh::target_args(&target)?; // validate before returning an id
        let id = uuid::Uuid::new_v4().to_string();
        let conn = Arc::new(client::Conn::new(
            id.clone(),
            session,
            create,
            self.sink.clone(),
        ));
        self.conns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), conn.clone());
        tokio::spawn(client::supervise(conn, target, self.conns.clone()));
        Ok(id)
    }

    /// Detach (tmux session keeps running on the server) and stop reconnecting.
    pub async fn disconnect(&self, conn_id: &str) -> AppResult<()> {
        self.conn(conn_id)?.stop().await;
        Ok(())
    }

    /// Detach from every session (the app is quitting), so no client of ours stays attached on
    /// a server. Takes up to `stop`'s own limits; the caller bounds the total.
    pub async fn disconnect_all(&self) {
        let conns: Vec<Arc<client::Conn>> = self
            .conns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        let mut stops = tokio::task::JoinSet::new();
        for c in conns {
            stops.spawn(async move { c.stop().await });
        }
        while stops.join_next().await.is_some() {}
    }

    /// Send composed text to a pane.
    /// `bracketed` = deliver as a paste: via a tmux buffer and `paste-buffer -p`, so tmux
    /// adds bracketed-paste markers only when the pane's program enabled them (the UI
    /// can't know after a restore). Otherwise the text is typed as keys (`send-keys -H`).
    /// `submit`: press Enter (CR) afterwards, as a separate keypress after `SUBMIT_GAP`.
    pub async fn send_input(
        &self,
        conn_id: &str,
        pane_id: &str,
        text: &str,
        bracketed: bool,
        submit: bool,
    ) -> AppResult<()> {
        check_pane(pane_id)?;
        let conn = self.conn(conn_id)?;
        if !text.is_empty() {
            if bracketed {
                let buf = format!("paneline-{}", uuid::Uuid::new_v4().simple());
                let r = conn
                    .exec_lines(protocol::paste_commands(pane_id, text, &buf, PASTE_CHUNK))
                    .await;
                if r.is_err() {
                    // paste-buffer -d deletes only on success; don't leave the text on the server.
                    let _ = conn
                        .exec_lines(vec![format!("delete-buffer -b {buf}")])
                        .await;
                }
                r?;
            } else {
                conn.send_bytes(pane_id, &protocol::input_bytes(text, false, false))
                    .await?;
            }
            if submit {
                // The await above returns once tmux has written the text to the pane.
                tokio::time::sleep(SUBMIT_GAP).await;
            }
        }
        if submit {
            conn.send_bytes(pane_id, b"\r").await?;
        }
        Ok(())
    }

    /// Raw keystroke data exactly as xterm.js `onData` produced it (may contain escapes).
    pub async fn send_raw(&self, conn_id: &str, pane_id: &str, data: &str) -> AppResult<()> {
        check_pane(pane_id)?;
        let conn = self.conn(conn_id)?;
        conn.send_bytes(pane_id, data.as_bytes()).await
    }

    /// Client size in cells (`refresh-client -C cols,rows`).
    pub async fn resize(&self, conn_id: &str, cols: u16, rows: u16) -> AppResult<()> {
        if !(1..=10000).contains(&cols) || !(1..=10000).contains(&rows) {
            return Err(AppError::Invalid(format!("bad size {cols}x{rows}")));
        }
        self.conn(conn_id)?.resize(cols, rows).await
    }

    pub async fn action(&self, conn_id: &str, action: TmuxAction) -> AppResult<()> {
        let cmd = match &action {
            TmuxAction::NewWindow => "new-window".to_string(),
            TmuxAction::SelectWindow { window_id } => {
                check_window(window_id)?;
                format!("select-window -t {window_id}")
            }
            TmuxAction::SelectPane { pane_id } => {
                check_pane(pane_id)?;
                format!("select-pane -t {pane_id}")
            }
            TmuxAction::KillWindow { window_id } => {
                check_window(window_id)?;
                format!("kill-window -t {window_id}")
            }
            TmuxAction::RenameWindow { window_id, name } => {
                check_window(window_id)?;
                let arg = protocol::window_name_arg(name).ok_or_else(|| {
                    AppError::Invalid(
                        "window name must be non-empty, without control characters".into(),
                    )
                })?;
                format!("rename-window -t {window_id} -- {arg}") // `--`: a name like "-t@0" is not flags
            }
        };
        let sess = self.conn(conn_id)?.live()?;
        let r = sess.exec(cmd).await;
        sess.kick_layout(); // not every action produces a notification for our own client
        r.map(|_| ())
    }

    /// The text of a tmux buffer (see EV_BUFFER).
    pub async fn read_buffer(&self, conn_id: &str, name: &str) -> AppResult<String> {
        let sess = self.conn(conn_id)?.live()?;
        let replies = sess.exec(protocol::show_buffer_command(name)).await?;
        Ok(replies.first().map(|r| r.text()).unwrap_or_default())
    }

    /// Re-capture a pane and emit EV_RESTORE.
    pub async fn request_restore(&self, conn_id: &str, pane_id: &str) -> AppResult<()> {
        check_pane(pane_id)?;
        self.conn(conn_id)?.restore(pane_id).await
    }
}
