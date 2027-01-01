// Typed wrapper around the Rust backend. OWNER: architect.
// Mirrors src-tauri/src/types.rs and commands.rs — keep in sync.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

export type ConnTarget =
  | { kind: "alias"; alias: string }
  | {
      kind: "manual";
      host: string;
      user: string | null;
      port: number | null;
      identityFile: string | null;
      proxyJump: string | null;
      options: [string, string][];
    };

export type HostSource = "sshConfig" | "saved";
export interface HostEntry {
  id: string;
  name: string;
  source: HostSource;
  target: ConnTarget;
}
/** `error`: one of the two sources couldn't be read; the other's hosts are still there. */
export interface HostList {
  hosts: HostEntry[];
  error: string | null;
}
export interface HostDetails {
  hostname: string;
  user: string;
  port: number;
  identityFiles: string[];
  proxyJump: string | null;
}
export interface SavedConnection {
  id: string;
  name: string;
  target: ConnTarget;
}
export interface TestResult {
  ok: boolean;
  latencyMs: number | null;
  os: string | null;
  tmuxVersion: string | null;
  /** Coding agents found on the host; bare version numbers. */
  claudeVersion: string | null;
  codexVersion: string | null;
  error: string | null;
}

/** One tmux session on a host. `created`/`activity` are Unix seconds; `attached` counts clients (incl. Paneline). */
export interface SessionInfo {
  name: string;
  windows: number;
  attached: number;
  created: number;
  activity: number;
}
/** Per-Mac settings (<app config dir>/settings.json). Host ids are HostEntry.id. */
export interface Settings {
  hiddenHosts: string[];
  /** Hosts that post no macOS notifications / Dock badge. */
  mutedHosts: string[];
  workingHosts: string[];
  terminalTheme: string | null;
  /** Terminal font id (see fonts.ts); null = system monospace. */
  terminalFont: string | null;
  /** Terminal font size in points (10–20); null = default. */
  terminalFontSize: number | null;
  /** The chosen preset is dark (kept by `setAppearance`, read by the backend at launch). */
  dark: boolean;
  /** The left panel is closed. */
  sidebarHidden: boolean;
}
export interface PaneInfo {
  id: string;
  index: number;
  active: boolean;
  width: number;
  height: number;
  title: string;
  currentCommand: string;
}
export interface WindowInfo {
  id: string;
  index: number;
  name: string;
  active: boolean;
  panes: PaneInfo[];
}
export type ConnStatus =
  "connecting" | "connected" | "reconnecting" | "disconnected" | "error";

export type TmuxAction =
  | { type: "newWindow" }
  | { type: "selectWindow"; windowId: string }
  | { type: "selectPane"; paneId: string }
  | { type: "killWindow"; windowId: string }
  | { type: "renameWindow"; windowId: string; name: string };

export interface OutputEvent {
  connId: string;
  paneId: string;
  dataB64: string;
}
export interface StateEvent {
  connId: string;
  status: ConnStatus;
  message: string | null;
}
export interface LayoutEvent {
  connId: string;
  sessionName: string;
  windows: WindowInfo[];
}
export interface RestoreEvent {
  connId: string;
  paneId: string;
  dataB64: string;
  cursorX: number;
  cursorY: number;
  alternate: boolean;
}

/** Something on the server was copied into tmux buffer `name`. */
export interface BufferEvent {
  connId: string;
  name: string;
}
/** One connection as it was when the app was last used. */
export interface OpenConn {
  hostId: string;
  label: string;
  target: ConnTarget;
  session: string;
  /** Unsent text by pane id. */
  drafts: Record<string, string>;
  lastPane: string;
}
export interface OpenState {
  conns: OpenConn[];
  /** Index of the connection in view. */
  shown: number | null;
}

export const api = {
  listHosts: () => invoke<HostList>("list_hosts"),
  resolveHost: (target: ConnTarget) =>
    invoke<HostDetails>("resolve_host", { target }),
  parseSshCommand: (cmdline: string) =>
    invoke<ConnTarget>("parse_ssh_command", { cmdline }),
  saveConnection: (conn: SavedConnection) =>
    invoke<SavedConnection>("save_connection", { conn }),
  deleteConnection: (id: string) => invoke<void>("delete_connection", { id }),
  testConnection: (target: ConnTarget) =>
    invoke<TestResult>("test_connection", { target }),
  /** tmux sessions on the host (empty if no tmux server runs there). One ssh round trip. */
  listSessions: (target: ConnTarget) =>
    invoke<SessionInfo[]>("list_sessions", { target }),
  /** End a tmux session on the host (`kill-session`). Its programs are terminated. */
  killSession: (target: ConnTarget, name: string) =>
    invoke<void>("kill_session", { target, name }),
  getSettings: () => invoke<Settings>("get_settings"),
  setHostMuted: (id: string, muted: boolean) =>
    invoke<Settings>("set_host_muted", { id, muted }),
  setHostHidden: (id: string, hidden: boolean) =>
    invoke<Settings>("set_host_hidden", { id, hidden }),
  markHostWorking: (id: string) =>
    invoke<Settings>("mark_host_working", { id }),
  /** Terminal colour preset id (lowercase slug, see themes.ts); null = default light theme. */
  setTerminalTheme: (id: string | null) =>
    invoke<Settings>("set_terminal_theme", { id }),
  /** Terminal font id (slug, see fonts.ts) and size (10–20); null = default for either. */
  /** macOS notification. */
  notify: (title: string, body: string) =>
    invoke<void>("notify", { title, body }),
  /** Dock badge count (0 clears it). */
  setAttentionCount: (count: number) =>
    invoke<void>("set_attention_count", { count }),
  /** Menu-bar menu status line. */
  setTrayStatus: (connected: number, total: number) =>
    invoke<void>("set_tray_status", { connected, total }),
  setTerminalFont: (font: string | null, size: number | null) =>
    invoke<Settings>("set_terminal_font", { font, size }),
  /** Light or dark title bar and menus, matching the terminal preset; kept for the next launch. */
  setAppearance: (dark: boolean) => invoke<void>("set_appearance", { dark }),
  setSidebarHidden: (hidden: boolean) =>
    invoke<Settings>("set_sidebar_hidden", { hidden }),
  /** Without `create`, a session that doesn't exist (any more) is an error. */
  connect: (target: ConnTarget, session: string, create: boolean) =>
    invoke<string>("connect", { target, session, create }),
  disconnect: (connId: string) => invoke<void>("disconnect", { connId }),
  sendInput: (
    connId: string,
    paneId: string,
    text: string,
    bracketed: boolean,
    submit: boolean,
  ) => invoke<void>("send_input", { connId, paneId, text, bracketed, submit }),
  sendRaw: (connId: string, paneId: string, data: string) =>
    invoke<void>("send_raw", { connId, paneId, data }),
  resize: (connId: string, cols: number, rows: number) =>
    invoke<void>("resize", { connId, cols, rows }),
  tmuxAction: (connId: string, action: TmuxAction) =>
    invoke<void>("tmux_action", { connId, action }),
  /** What was open when the app was last used. */
  loadOpen: () => invoke<OpenState>("load_open"),
  saveOpen: (open: OpenState) => invoke<void>("save_open", { open }),
  /** Text of a tmux buffer on the server (see `onBuffer`). */
  readBuffer: (connId: string, name: string) =>
    invoke<string>("read_buffer", { connId, name }),
  writeClipboard: (text: string) => invoke<void>("write_clipboard", { text }),
  /** Open a web link in the default browser. */
  openUrl: (url: string) => openUrl(url),
  requestRestore: (connId: string, paneId: string) =>
    invoke<void>("request_restore", { connId, paneId }),
};

export const events = {
  onOutput: (cb: (e: OutputEvent) => void): Promise<UnlistenFn> =>
    listen<OutputEvent>("pl://output", (e) => cb(e.payload)),
  onState: (cb: (e: StateEvent) => void): Promise<UnlistenFn> =>
    listen<StateEvent>("pl://state", (e) => cb(e.payload)),
  onLayout: (cb: (e: LayoutEvent) => void): Promise<UnlistenFn> =>
    listen<LayoutEvent>("pl://layout", (e) => cb(e.payload)),
  onBuffer: (cb: (e: BufferEvent) => void): Promise<UnlistenFn> =>
    listen<BufferEvent>("pl://buffer", (e) => cb(e.payload)),
  onRestore: (cb: (e: RestoreEvent) => void): Promise<UnlistenFn> =>
    listen<RestoreEvent>("pl://restore", (e) => cb(e.payload)),
};

/** base64 -> bytes (for xterm.write). */
export function b64ToBytes(b64: string): Uint8Array {
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}
