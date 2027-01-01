# Paneline — design

Paneline is a desktop client (Tauri 2 + SvelteKit SPA + TypeScript) for **persistent remote
terminals with lag-free typing**.

- **Persistence** comes from tmux on the server. The app holds one long-lived
  `ssh <target> -- tmux -C new-session -A -s <session>` process per connection and speaks
  **tmux control mode** over its stdin/stdout. Closing the app or losing the network never
  kills anything on the server; reconnecting re-attaches.
- **Low lag** comes from a **local input line** (the composer). You type and edit locally;
  Enter sends the whole line in one write. Raw mode passes individual keys through for
  Ctrl-C, arrows, Tab, full-screen programs and menus.
- Paneline runs the **system `ssh`** (never an SSH library): if `ssh <args>` works in the
  user's terminal it works in the app, with the same error text when it doesn't.
- Server requirements: `sshd` + `tmux` (3.1 or newer: `capture-pane -N`, `copy-mode -q`). Nothing
  else is installed on the server.

Non-goals (for now): mosh-style prediction, remote file editing, Claude-specific modes,
app themes beyond one light and one dark look, mobile.

## Layout

```
src-tauri/src/
  lib.rs, state.rs, commands.rs, error.rs, types.rs   architect (shared contract)
  settings.rs, open.rs, tray.rs                        architect (settings.json, open.json, menu bar)
  ssh/   mod.rs config.rs parse.rs store.rs           agent "ssh"
  tmux/  mod.rs protocol.rs (+ more files as needed)  agent "tmux"
src/
  lib/api.ts                                           architect (contract, mirrors types.rs)
  lib/**  routes/**  (all other UI files)              agent "ui"
```

Rules for everyone:

- Do not change `types.rs`, `api.ts`, `commands.rs`, `lib.rs`, `state.rs`, `error.rs` or the
  public signatures in `ssh/mod.rs` / `tmux/mod.rs`. If the contract is wrong, say so in your
  final report instead of changing it.
- Do not edit files owned by another agent. Adding a dependency is fine (`cargo add` /
  `npm install`), mention it in your report.
- No listening sockets, no TCP servers. The Vite dev server is loopback-only (`127.0.0.1:1420`).
- Terminal colours come from presets in `src/lib/themes.ts` (saved as `terminalTheme` in
  settings.json). The app chrome has one light and one dark look and follows the preset's
  `isDark`: use the variables in `app.css`, never literal colours.
- Do not commit; the architect commits.

## Backend contract

Commands (`commands.rs`, invoked from `api.ts`): `list_hosts`, `resolve_host`,
`parse_ssh_command`, `save_connection`, `delete_connection`, `test_connection`, `list_sessions`,
`kill_session`, `connect`,
`disconnect`, `send_input`, `send_raw`, `resize`, `tmux_action`, `request_restore`, `read_buffer`,
`write_clipboard`, `load_open`, `save_open`, the settings commands below, and `notify`,
`set_attention_count` (Dock badge), `set_tray_status`.

Events (backend → UI), payloads in `types.rs`:

- `pl://state` `{connId, status, message}` — connecting / connected / reconnecting / disconnected / error
- `pl://layout` `{connId, sessionName, windows[{id,index,name,active,panes[...]}]}` — full snapshot, sent on every change
- `pl://restore` `{connId, paneId, dataB64, cursorX, cursorY, alternate}` — full redraw of a pane
- `pl://output` `{connId, paneId, dataB64}` — raw pane output bytes
- `pl://buffer` `{connId, name}` — something was copied into a tmux buffer (`%paste-buffer-changed`,
  tmux 3.4+; not our own `paneline-*` buffers)

### ssh

- `ssh_program()`, `base_options()` (`BatchMode=yes`, `ConnectTimeout=10`,
  `ServerAliveInterval=15`, `ServerAliveCountMax=3`, `RemoteCommand=none`, `ControlMaster=no`),
  `target_args()`, `build_command()`
  are implemented in `ssh/mod.rs` and used by the tmux agent.
- `config::list_hosts`: `Host` names from `~/.ssh/config` and `Include`d files (globs,
  relative to `~/.ssh`), skipping patterns containing `*`, `?` or starting with `!`.
  `Match` blocks are ignored for listing. Order as in the file, de-duplicated.
- `resolve`: run `ssh -G <target_args>` and read `hostname`, `user`, `port`,
  `identityfile` (all), `proxyjump`.
- `parse::parse`: split like a shell (`shell-words`), accept an optional leading `ssh`,
  flags `-p -i -l -J -o` (also attached forms like `-p2222`, `-oKey=Value`), `user@host`,
  `host`, ignore `-t/-T/-A/-v/-4/-6/-C`. Reject anything else, a remote command, and `-o` keys not on the allowlist
  (`Port, User, IdentityFile, IdentitiesOnly, ProxyJump, ServerAliveInterval,
ServerAliveCountMax, ConnectTimeout, StrictHostKeyChecking, UserKnownHostsFile,
HostKeyAlias, AddKeysToAgent, Compression, IPQoS`). Never allow `ProxyCommand`,
  `LocalCommand`, `PermitLocalCommand`, `KnownHostsCommand`, `Match`.
  If the result has only a host (no other flags) and that host is a ~/.ssh/config alias,
  return `Alias`, else `Manual`.
- `store::Store`: JSON array in `<app config dir>/connections.json`, atomic write
  (temp file + rename).
- `test_connection`: one `ssh` round trip with a remote script printing markers
  (`uname -sm`, `/etc/os-release` PRETTY_NAME, `tmux -V`, `claude --version`,
  `codex --version`), 20 s timeout;
  `error` = ssh's stderr verbatim when it fails.

### tmux (control mode)

- Spawn: `ssh::build_command(target, &[], "tmux -C new-session -A -s <session>")` with
  stdin/stdout/stderr piped. Verify empirically whether `-C` works without a TTY; if a TTY
  is needed use `-tt` + `-CC` and handle the DCS wrapper (`ESC P1000p` … `ESC \`) and CRLF.
  `session` can be any name tmux allows (no control characters, no `:`); unusual ones go through
  `printf %b` as octal. For a new session the UI accepts letters, digits, `-`, `_` and `.` only.
- Protocol: replies are `%begin <ts> <num> <flags>` … `%end|%error <ts> <num> <flags>`, one per
  command, in order. Notifications: `%output %<pane> <data>` (octal escapes `\ooo` for bytes
  < 0x20 and `\\`), `%extended-output`, `%window-add`, `%window-close`, `%unlinked-window-*`,
  `%window-renamed`, `%layout-change`, `%session-changed`, `%session-window-changed`,
  `%window-pane-changed`, `%pane-mode-changed`, `%sessions-changed`, `%exit`, `%pause`,
  `%continue`. Unknown lines are ignored.
- Layout snapshot via `list-windows -F` and `list-panes -s -F` with a printable separator (`:|:`;
  tmux 3.4 and 3.5a print control characters as octal escapes); emit
  `pl://layout` after attach and whenever a window/pane/layout notification arrives (debounced).
- Restore a pane: `capture-pane -p -e -N -t <pane> -S -2000` (and `-a` if `#{alternate_on}`),
  `display -p -t <pane>` for the cursor and the terminal modes; emit `pl://restore`. On the
  alternate screen the captured history belongs to the normal one and is written there.
  Lines from capture-pane are joined with `\r\n`.
- Input: typed text and raw keys go through `send-keys -t <pane> -H <hex bytes>`, chunked
  (≤ 1024 bytes per command). `send_input(bracketed=true)` means "deliver as a paste":
  `set-buffer` (octal-escaped double-quoted chunks) + `paste-buffer -p -d`, so tmux adds
  bracketed-paste markers only if the pane's program enabled them. `send_raw`: xterm data as-is.
  The UI sends everything for a connection through one ordered queue and merges raw keys
  while a send is in flight.
- Size: `refresh-client -C <cols>x<rows>`, then `select-window` (the current one). With several
  clients on a window tmux follows only the latest, and a control client isn't made the latest
  by resizing; `select-window` does that and recalculates the size.
- After a pane's size has changed the UI asks for a restore (200 ms after the last change): tmux
  and xterm each reflow their own copy and the two differ.
- Reconnect: if ssh dies and the user didn't disconnect, emit `reconnecting`, retry with
  backoff 1, 2, 5, 10, 10 … s (reset only after an attach that lasted 30 s), re-attach,
  re-send the last size, re-emit layout and restore every pane. A bare `%exit` (session
  killed, last window closed, detached elsewhere) ends in `disconnected` instead of silently
  creating a new session. `disconnect` sends `detach-client` (then kills ssh) and emits
  `disconnected`. Quitting the app does this for every connection (3 s at most). Reply blocks with flags 0 (from the user's tmux hooks) are ignored.
- Flow control: `refresh-client -f pause-after=…` is optional; not required for v1.

### sessions

- `list_sessions` / `kill_session` run a one-off `ssh -T` call (not the control-mode
  connection) with the same remote preamble as attach (`~/.local/bin` first on PATH, tmux
  version check, UTF-8). "No server running" means an empty list. Kill uses the exact-match
  target `-t "=name:"` (the colon keeps tmux 3.7 from reading `web.1` as a pane of `web`).
- The default session name is `paneline` (`tmux::DEFAULT_SESSION`).

### settings

- `get_settings`, `set_host_hidden`, `set_host_muted`, `mark_host_working`, `set_terminal_theme`,
  `set_terminal_font`, `set_sidebar_hidden`; stored in
  `<app config dir>/settings.json` (`hiddenHosts`, `workingHosts`, host ids from `HostEntry.id`).
- `load_open` / `save_open`: `open.json` (mode 0600), the open connections and unsent text, saved
  by the UI as they change. At launch the UI connects to them with `create: false`, which attaches
  to existing sessions only.
- `set_appearance(dark)` sets the window's light / dark appearance and remembers it. At launch the
  window is created in `lib.rs` with it, and the page gets the saved settings in
  `__PANELINE_SETTINGS__` before it loads, so the first frame already looks right.
- The window's size and position are kept by `tauri-plugin-window-state` (not its visibility: the
  app is often quit while its window is closed to the Dock).
- The UI only runs `list_sessions` automatically for hosts in `workingHosts`; a host is added
  after a successful Test, session listing or connect.

## UI

- Left sidebar (⌘B closes / reopens it): Hosts (from ssh config + saved), "New connection" (form / paste-a-command
  tab, Test button showing ssh's own error text), active connection with status dot.
- Main: tab bar of tmux windows (+ new window), pane switcher when a window has several panes
  (only the active pane is rendered in v1), xterm.js terminal (fit addon), reconnect banner.
- Bottom: composer, with a fixed height in every mode so the terminal never resizes because of it:
  three lines of input, the quick keys as a 5×3 keypad beside it, then Raw and Send. Enter sends,
  Shift+Enter newline, local history (↑/↓ at the edges). Unsent text is kept per pane. ⌘E opens
  the same draft in a popup editor, which stays on that pane until closed. In raw mode the quick
  keys and Send are disabled: the keyboard sends everything itself.
  One short plain line is sent as keys + CR; anything else, and text pasted in raw mode, goes
  through tmux's `paste-buffer -p`, which knows whether the program wants bracketed pastes.
  Raw-mode toggle (Ctrl+`), auto-on while the pane is on the alternate screen unless there is
  unsent text for it. Outside raw mode
  the mouse stays with the terminal (selection) even if the program asks for it; only the wheel
  is passed on.
- Clipboard: text copied on the server is written with `write_clipboard`. OSC 52 counts only from
  the pane in view, and never from replayed output. tmux doesn't say where a buffer
  (`pl://buffer`) came from, so that counts only within 10 s of the user doing something in the
  pane in view. There is deliberately no way for a server to read the clipboard.
- Links (`lib/links.ts`): http(s) only, ⌘-click. tmux doesn't say which lines it wrapped, so a link
  that runs to the last column may go on in the next line if that looks like part of a link.
- Clean, native-feeling: system UI font for chrome, SF Mono/Menlo for terminal.
