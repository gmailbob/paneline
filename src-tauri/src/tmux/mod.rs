//! tmux control-mode client. One long-lived `ssh <target> -- tmux -C new-session -A -s <name>`
//! process per connection; all panes/windows of that session are multiplexed over it.
//!
//! OWNER: agent "tmux". Public signatures of `Manager` are the contract; keep them.
use crate::error::{AppError, AppResult};
use crate::types::{ConnTarget, TmuxAction};
use std::sync::Arc;

pub mod protocol; // control-mode line parser (%begin/%end/%error, %output, notifications)

/// Abstraction over "emit an event to the UI" so the manager is testable without Tauri.
pub trait EventSink: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: serde_json::Value);
}

pub struct Manager {
    sink: Arc<dyn EventSink>,
}

impl Manager {
    pub fn new(sink: Arc<dyn EventSink>) -> Self {
        Self { sink }
    }

    /// Start (or attach to) tmux session `session` on `target`. Returns a new conn id.
    /// Emits EV_STATE (connecting -> connected), EV_LAYOUT, EV_RESTORE for every pane,
    /// then EV_OUTPUT as output arrives. Reconnects automatically (with backoff) if the
    /// ssh process dies unexpectedly, until `disconnect`.
    pub async fn connect(&self, target: ConnTarget, session: String) -> AppResult<String> {
        let _ = (&self.sink, target, session);
        Err(AppError::Tmux("connect: not implemented yet".into()))
    }

    /// Detach (tmux session keeps running on the server) and stop reconnecting.
    pub async fn disconnect(&self, conn_id: &str) -> AppResult<()> {
        Err(AppError::NotConnected(conn_id.into()))
    }

    /// Send composed text to a pane. Text is delivered as bytes (`send-keys -H`).
    /// `bracketed`: wrap in ESC[200~ ... ESC[201~ (the UI knows the pane's mode).
    /// `submit`: append CR (Enter) after the text.
    pub async fn send_input(&self, conn_id: &str, pane_id: &str, text: &str, bracketed: bool, submit: bool) -> AppResult<()> {
        let _ = (pane_id, text, bracketed, submit);
        Err(AppError::NotConnected(conn_id.into()))
    }

    /// Raw keystroke data exactly as xterm.js `onData` produced it (may contain escapes).
    pub async fn send_raw(&self, conn_id: &str, pane_id: &str, data: &str) -> AppResult<()> {
        let _ = (pane_id, data);
        Err(AppError::NotConnected(conn_id.into()))
    }

    /// Client size in cells (`refresh-client -C cols,rows`).
    pub async fn resize(&self, conn_id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let _ = (cols, rows);
        Err(AppError::NotConnected(conn_id.into()))
    }

    pub async fn action(&self, conn_id: &str, action: TmuxAction) -> AppResult<()> {
        let _ = action;
        Err(AppError::NotConnected(conn_id.into()))
    }

    /// Re-capture a pane and emit EV_RESTORE.
    pub async fn request_restore(&self, conn_id: &str, pane_id: &str) -> AppResult<()> {
        let _ = pane_id;
        Err(AppError::NotConnected(conn_id.into()))
    }
}
