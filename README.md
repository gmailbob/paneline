# Paneline

Persistent remote terminals with lag-free typing. Paneline keeps your sessions alive in **tmux
on the server** and gives you a **local input line**: you type and edit locally, Enter sends the
whole line at once. Closing the app or losing the network never kills anything remotely.

- Connects with your system `ssh`: if `ssh <host>` works in your terminal, it works here.
- Talks to tmux in control mode, so scrolling, selection and copy are native (no tmux key
  bindings or mouse-mode quirks).
- The server only needs `sshd` and `tmux` 3.x.

## Run

```bash
npm install          # once
cargo tauri dev      # development (hot reload); the dev server binds 127.0.0.1:1420 only
cargo tauri build    # release app in src-tauri/target/release/bundle/
```

Requirements: Node 22, Rust (stable, 1.92 or newer), the Tauri CLI (`cargo install tauri-cli --version "^2"`).

## Use

1. Pick a host on the left: hosts come from `~/.ssh/config` (including `Include` files), plus
   connections you saved with **New connection** (a form, or paste an `ssh …` command).
2. **Test** shows latency, OS, tmux and Claude Code versions, or ssh's own error text.
3. **Connect** attaches to (or creates) the tmux session, `main` by default.
4. Type in the input line at the bottom:
   - **Enter** sends, **Shift+Enter** adds a new line, **↑/↓** walk your local history.
   - Short single-line text is typed as keys followed by Enter. Long or multi-line text is
     delivered as a paste (tmux adds bracketed-paste markers only if the program wants them),
     so a multi-line prompt to Claude Code arrives as one message.
5. **Raw mode** (`Ctrl+\``) sends every key straight to the remote: for Ctrl-C, Tab completion,
   arrow keys and full-screen programs. It switches on by itself while a pane is on the
   alternate screen (vim, less, htop) and off again when it leaves.
6. The quick keys (Esc, ^C, Tab, ↑, ↓, 1, 2, 3, ⏎) answer menus such as Claude Code's
   permission prompts without leaving the input line.

Shortcuts: `Cmd+T` new window, `Cmd+1…9` select window, `Cmd+K` focus the input line.

If the connection drops, Paneline reconnects by itself (1, 2, 5, 10 s backoff), re-attaches and
redraws every pane.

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
- Light theme only.
