# Paneline

Persistent remote terminals with lag-free typing. Paneline keeps your sessions alive in **tmux
on the server** and gives you a **local input line**: you type and edit locally, Enter sends the
whole line at once. Closing the app or losing the network never kills anything remotely.

- Connects with your system `ssh`: if `ssh <host>` works in your terminal, it works here.
- Talks to tmux in control mode, so scrolling, selection and copy are native (no tmux key
  bindings or mouse-mode quirks).
- The server only needs `sshd` and `tmux` 3.1 or newer.

## Run

```bash
npm install          # once
cargo tauri dev      # development (hot reload); the dev server binds 127.0.0.1:1420 only
cargo tauri build    # release app in src-tauri/target.noindex/release/bundle/
```

Requirements: Node 22, Rust (stable, 1.92 or newer), the Tauri CLI (`cargo install tauri-cli --version "^2"`).

## Use

1. Pick a host on the left: hosts come from `~/.ssh/config` (including `Include` files), plus
   connections you saved with **New connection** (a form, or paste an `ssh …` command).
   Hosts you don't use as shells (git-only servers, for example) can be hidden from the row's
   ⋯ button or right-click menu; they move to a collapsed **Hidden** group.
2. **Test** shows latency, OS, tmux version and the coding agents it finds (Claude Code, Codex),
   or ssh's own error text.
3. **Connect** attaches to (or creates) the tmux session, `paneline` by default. The
   **Sessions** list under it shows every tmux session on the host, to attach to or end one.
   It loads by itself only for hosts that have worked before; otherwise click **Load sessions**,
   so just selecting a host never runs ssh against it.
4. Type in the input line at the bottom:
   - **Enter** sends, **Shift+Enter** adds a new line, **↑/↓** walk your local history.
   - Each window keeps its own unsent text.
   - The input is always three lines high, so the terminal above it never moves while you type.
     For something longer, **⤢** (`Cmd+E`) opens the same text in a popup editor: there Enter adds
     a line, `Cmd+Enter` sends, and Esc closes it and keeps the text.
   - Short single-line text is typed as keys followed by Enter. Long or multi-line text is
     delivered as a paste (tmux adds bracketed-paste markers only if the program wants them),
     so a multi-line prompt to Claude Code arrives as one message. So is what you paste in raw
     mode.
   - Text that couldn't be sent comes back to the input line, or stays in the history (**↑**).
5. **Raw mode** (`Ctrl+\``) sends every key straight to the remote: for Ctrl-C, Tab completion,
   arrow keys and full-screen programs. While it's on, a notice takes the input line's place
   so it's clear where typing goes. It switches on by itself while a pane is on the
   alternate screen (vim, less, htop) and off again when it leaves, but not while there is
   unsent text in the input line.
6. The quick keys beside the input (Esc, ^C, Tab, ↑ ↓ ← →, ⌫ delete, ⌦ forward delete, 1, 2, 3, ⏎)
   answer menus such as Claude Code's permission prompts and edit the remote line without
   leaving the input line. They are greyed out in raw mode, where your keyboard sends them itself.
7. Some programs (Codex, for example) take over the mouse. While the input line is in use,
   dragging still selects text and the wheel scrolls the program; in raw mode the program gets
   the whole mouse (hold `Option` while dragging to select anyway).
8. Text that a program copies on the server goes to the Mac clipboard: what it puts into tmux's
   buffer right after you did something in its window (needs tmux 3.4 or newer), or sends as
   OSC 52 while its window is in view. Servers can't read the clipboard.
9. `Cmd`-click opens a web link in the browser, also one that is wrapped over several lines.
10. Paneline opens what was open when you quit: connections, the one in view, and unsent text. A
    session that has ended meanwhile is not created again; Paneline says so and offers it. Close a
    connection (✕) to leave it out.

Shortcuts: `Cmd+T` new window, `Cmd+1…9` select window, `Cmd+K` focus the input line (also
leaves raw mode), `Cmd+F` find in the terminal (`Enter` goes up, `Shift+Enter` down), `Cmd+E`
popup editor, `Cmd+B` close or reopen the left panel (its button shows a dot when another
connection has news).

If the same session is also open somewhere else, its size follows Paneline when you resize the
window or come back to it.

If the connection drops, Paneline reconnects by itself (1, 2, 5, 10 s backoff), re-attaches and
redraws every pane.

## Where Paneline keeps things

Everything stays on your Mac, in `~/Library/Application Support/dev.bobchou.paneline/`:
`connections.json` (saved connections), `settings.json` (hidden hosts, hosts that worked,
appearance), `open.json` (what was open, with unsent text; readable by you only) and
`.window-state.json` (the window's size and position).
Paneline writes nothing on the servers; tmux sessions are the only thing it leaves running.

## How it works

See [DESIGN.md](DESIGN.md). In short: one `ssh <target> -- tmux -C new-session -A -s <name>`
process per connection; replies (`%begin … %end`) are matched to commands in order; pane output
(`%output`) is decoded and written to xterm.js; input goes through `send-keys -H` (hex bytes) or
`set-buffer` + `paste-buffer -p`.

## Development

```bash
cd src-tauri
cargo test --lib                                              # unit tests
cargo run --example tmux_probe -- <ssh-alias> paneline-dev    # end-to-end probe against a real host
npm run check                                                 # (repo root) Svelte/TypeScript checks
```

`npm run dev` alone serves the UI in a browser with a mock backend.

## Known limitations

- No typing prediction inside full-screen programs: keys in raw mode still take a round trip.
- One pane per window is shown at a time (a pane switcher appears when a window is split).
- Unknown host keys and passphrase prompts aren't handled in-app yet: connect once with `ssh`
  in a terminal (or use ssh-agent) first.
- Closing the window doesn't quit: Paneline keeps running, and stays connected, in the Dock and
  the menu bar (the `>_` icon shows how many connections are up). Click the Dock icon or "Show
  Paneline" to bring it back; ⌘Q or "Quit Paneline" quits and detaches from every session.
- Background windows get a dot on their tab (and their connection in the sidebar): grey for new
  output, amber when a program rings the bell or sends a notification (OSC 9 / OSC 777). An
  amber one also posts a macOS notification and counts on the Dock badge. For Claude Code, pick
  "Terminal bell" or "iTerm2" under `/config` → Notifications; iTerm2 style includes Claude's
  message in the notification.
  To keep a host quiet, use its ⋯ button (or right-click) → Mute notifications (its dots still show).
- The app has one light and one dark look and uses the one that matches the terminal's colours. The
  terminal has 16 colour presets (palette button in the sidebar footer): Paneline Light,
  One Light/Dark, Solarized Light/Dark, Catppuccin Latte/Mocha, Gruvbox Light/Dark,
  Rosé Pine Dawn/Rosé Pine, Tokyo Night Day/Tokyo Night, Everforest Light, Dracula, Ubuntu. The same popover sets the terminal font (from popular coding fonts installed
  on the Mac) and size; ⌘+ / ⌘− / ⌘0 change the size.
