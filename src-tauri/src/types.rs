//! Shared types between the Rust backend and the web UI.
//! OWNER: architect. Change only by agreement; mirrored in `src/lib/api.ts`.
use serde::{Deserialize, Serialize};

/// Where to SSH to. Either an alias from ~/.ssh/config, or manually entered fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnTarget {
    /// `ssh <alias>`; everything else comes from ~/.ssh/config.
    #[serde(rename_all = "camelCase")]
    Alias { alias: String },
    /// Manually entered: `ssh [-l user] [-p port] [-i identity] [-J jump] [-o K=V]... host`
    #[serde(rename_all = "camelCase")]
    Manual {
        host: String,
        user: Option<String>,
        port: Option<u16>,
        identity_file: Option<String>,
        proxy_jump: Option<String>,
        /// Allowlisted `-o Key=Value` options only (see ssh::parse).
        #[serde(default)]
        options: Vec<(String, String)>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HostSource {
    SshConfig,
    Saved,
}

/// One row in the connection picker.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostEntry {
    /// Stable id: `cfg:<alias>` for ssh_config hosts, the saved connection's uuid otherwise.
    pub id: String,
    pub name: String,
    pub source: HostSource,
    pub target: ConnTarget,
}

/// Effective settings as OpenSSH resolves them (`ssh -G`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostDetails {
    pub hostname: String,
    pub user: String,
    pub port: u16,
    pub identity_files: Vec<String>,
    pub proxy_jump: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedConnection {
    pub id: String,
    pub name: String,
    pub target: ConnTarget,
}

/// Hosts from both sources. `error` is set when one of them couldn't be read; the other's hosts
/// are still there.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostList {
    pub hosts: Vec<HostEntry>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestResult {
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub os: Option<String>,
    pub tmux_version: Option<String>,
    /// Coding agents found on the host; bare version numbers.
    pub claude_version: Option<String>,
    pub codex_version: Option<String>,
    /// ssh's own stderr (verbatim, trimmed) when the test failed.
    pub error: Option<String>,
}

/// One tmux session on a host (for the session manager in host details).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub name: String,
    pub windows: u32,
    /// Number of clients attached right now (Paneline's own connection counts).
    pub attached: u32,
    /// Unix seconds.
    pub created: i64,
    /// Unix seconds of the last activity.
    pub activity: i64,
}

// ---------- tmux / live session ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaneInfo {
    pub id: String, // "%3"
    pub index: u32,
    pub active: bool,
    pub width: u16,
    pub height: u16,
    pub title: String,
    pub current_command: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub id: String, // "@1"
    pub index: u32,
    pub name: String,
    pub active: bool,
    pub panes: Vec<PaneInfo>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnStatus {
    Connecting,
    Connected,
    Reconnecting,
    Disconnected,
    Error,
}

/// Actions on the tmux session.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TmuxAction {
    NewWindow,
    #[serde(rename_all = "camelCase")]
    SelectWindow {
        window_id: String,
    },
    #[serde(rename_all = "camelCase")]
    SelectPane {
        pane_id: String,
    },
    #[serde(rename_all = "camelCase")]
    KillWindow {
        window_id: String,
    },
    #[serde(rename_all = "camelCase")]
    RenameWindow {
        window_id: String,
        name: String,
    },
}

// ---------- events (backend -> UI) ----------
pub const EV_OUTPUT: &str = "pl://output";
pub const EV_STATE: &str = "pl://state";
pub const EV_LAYOUT: &str = "pl://layout";
pub const EV_RESTORE: &str = "pl://restore";
pub const EV_BUFFER: &str = "pl://buffer";

/// Something on the server was copied into tmux buffer `name`; read it with `read_buffer`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BufferEvent {
    pub conn_id: String,
    pub name: String,
}

/// What was open when the app was last used (open.json), to open it again.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OpenState {
    pub conns: Vec<OpenConn>,
    /// Index of the connection in view.
    pub shown: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenConn {
    pub host_id: String,
    pub label: String,
    pub target: ConnTarget,
    pub session: String,
    /// Unsent text by pane id.
    #[serde(default)]
    pub drafts: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub last_pane: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputEvent {
    pub conn_id: String,
    pub pane_id: String,
    /// Raw pane bytes, base64 (may split UTF-8 sequences; the UI writes bytes to xterm).
    pub data_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StateEvent {
    pub conn_id: String,
    pub status: ConnStatus,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutEvent {
    pub conn_id: String,
    pub session_name: String,
    pub windows: Vec<WindowInfo>,
}

/// Full redraw of one pane (on attach / reconnect / explicit request).
/// The UI resets the terminal, writes `data_b64`, then moves the cursor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreEvent {
    pub conn_id: String,
    pub pane_id: String,
    pub data_b64: String,
    pub cursor_x: u16,
    pub cursor_y: u16,
    pub alternate: bool,
}
