//! OWNER: agent "tmux". Pure parsing (unit-tested), no I/O.
//!
//! tmux control mode (`tmux -C`) speaks a line protocol on stdout:
//! - command replies: `%begin <time> <num> <flags>`, body lines, then `%end|%error <time> <num> <flags>`.
//!   Body lines are raw (not escaped). Replies never interleave with notifications (tmux queues
//!   both through one ordered output list), so inside a block every line is body.
//!   A command line with several commands (`a ; b`) yields one reply per command; if one fails,
//!   tmux skips the rest of that line (no reply for them).
//! - notifications: lines starting with `%` outside a block (`%output %3 data`, `%window-add @1`, ...).
//!   `%output` data escapes bytes < 0x20 and `\` as `\ooo` (three octal digits).
//!
//! Also here: the formats we ask tmux for (`list-windows -F`, `list-panes -F`, `display -p`) and
//! their parsers, plus command-line helpers (quoting, hex `send-keys`, id validation).
use crate::types::{PaneInfo, WindowInfo};

/// One command reply (`%begin` .. `%end`/`%error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub num: u64,
    /// false for `%error`.
    pub ok: bool,
    /// Guard flags: 1 = a command this client wrote to stdin; 0 = anything else that ran for
    /// this client (the initial `new-session`, and hook commands such as a user's
    /// `set-hook after-new-window ...`). Only flags=1 replies belong to our FIFO.
    pub flags: u32,
    /// Body lines without the trailing `\n`, raw bytes.
    pub lines: Vec<Vec<u8>>,
}

impl Reply {
    /// Body as text (lossy UTF-8), lines joined with `\n`. Used for error messages.
    pub fn text(&self) -> String {
        let v: Vec<String> = self
            .lines
            .iter()
            .map(|l| String::from_utf8_lossy(l).into_owned())
            .collect();
        v.join("\n")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    Output {
        pane: String,
        data: Vec<u8>,
    },
    ExtendedOutput {
        pane: String,
        data: Vec<u8>,
    },
    WindowAdd {
        window: String,
    },
    WindowClose {
        window: String,
    },
    WindowRenamed {
        window: String,
        name: String,
    },
    UnlinkedWindowAdd {
        window: String,
    },
    UnlinkedWindowClose {
        window: String,
    },
    UnlinkedWindowRenamed {
        window: String,
        name: String,
    },
    LayoutChange {
        window: String,
        layout: String,
    },
    SessionChanged {
        session: String,
        name: String,
    },
    SessionRenamed {
        name: String,
    },
    SessionWindowChanged {
        session: String,
        window: String,
    },
    WindowPaneChanged {
        window: String,
        pane: String,
    },
    PaneModeChanged {
        pane: String,
    },
    SessionsChanged,
    /// Something was copied (tmux 3.4 and newer).
    PasteBufferChanged {
        name: String,
    },
    Exit {
        reason: Option<String>,
    },
    Pause {
        pane: String,
    },
    Continue {
        pane: String,
    },
    /// Any other `%...` line (or a non-`%` line outside a block); ignored by the client.
    Other(String),
}

impl Notification {
    /// Whether this notification can change the window/pane snapshot (=> refresh layout).
    pub fn affects_layout(&self) -> bool {
        use Notification::*;
        matches!(
            self,
            WindowAdd { .. }
                | WindowClose { .. }
                | WindowRenamed { .. }
                | UnlinkedWindowAdd { .. }
                | UnlinkedWindowClose { .. }
                | UnlinkedWindowRenamed { .. }
                | LayoutChange { .. }
                | SessionChanged { .. }
                | SessionRenamed { .. }
                | SessionWindowChanged { .. }
                | WindowPaneChanged { .. }
                | PaneModeChanged { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Reply(Reply),
    Notify(Notification),
}

/// Groups lines into replies and notifications. Feed it one line at a time (without `\n`).
#[derive(Debug, Default)]
pub struct Parser {
    block: Option<Block>,
}

#[derive(Debug)]
struct Block {
    num: u64,
    flags: u32,
    /// `<time> <num> <flags>` of the `%begin`
    guard: Vec<u8>,
    lines: Vec<Vec<u8>>,
}

impl Parser {
    pub fn new() -> Self {
        Self::default()
    }

    /// True while inside a `%begin` block.
    pub fn in_block(&self) -> bool {
        self.block.is_some()
    }

    pub fn feed(&mut self, line: &[u8]) -> Option<Item> {
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        if let Some(b) = &mut self.block {
            // tmux writes the same `<time> <num> <flags>` on %begin and its %end/%error; a body
            // line (e.g. captured pane text) only ends the block if it repeats all three.
            for (tag, ok) in [(&b"%end "[..], true), (&b"%error "[..], false)] {
                if line
                    .strip_prefix(tag)
                    .is_some_and(|rest| rest == b.guard.as_slice())
                {
                    let Block {
                        num, flags, lines, ..
                    } = self.block.take().unwrap();
                    return Some(Item::Reply(Reply {
                        num,
                        ok,
                        flags,
                        lines,
                    }));
                }
            }
            b.lines.push(line.to_vec());
            return None;
        }
        if let Some(rest) = line.strip_prefix(b"%begin ") {
            let (num, flags) = guard_fields(rest).unwrap_or((u64::MAX, 1));
            self.block = Some(Block {
                num,
                flags,
                guard: rest.to_vec(),
                lines: Vec::new(),
            });
            return None;
        }
        Some(Item::Notify(parse_notification(line)))
    }
}

/// `<time> <num> <flags>` -> (num, flags). Missing/unparsable flags count as 1 (ours).
fn guard_fields(rest: &[u8]) -> Option<(u64, u32)> {
    let s = std::str::from_utf8(rest).ok()?;
    let mut it = s.split(' ');
    let _time = it.next()?;
    let num = it.next()?.parse().ok()?;
    Some((num, it.next().and_then(|f| f.parse().ok()).unwrap_or(1)))
}

/// Decode tmux's `\ooo` escapes to raw bytes. Malformed escapes are kept literally.
pub fn decode_octal(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if b == b'\\'
            && i + 4 <= s.len()
            && s[i + 1..i + 4].iter().all(|c| (b'0'..=b'7').contains(c))
        {
            let v = (s[i + 1] - b'0') as u32 * 64
                + (s[i + 2] - b'0') as u32 * 8
                + (s[i + 3] - b'0') as u32;
            out.push((v & 0xff) as u8);
            i += 4;
        } else {
            out.push(b);
            i += 1;
        }
    }
    out
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Split off the first space-separated word.
fn word(s: &[u8]) -> (&[u8], &[u8]) {
    match s.iter().position(|&c| c == b' ') {
        Some(p) => (&s[..p], &s[p + 1..]),
        None => (s, &[]),
    }
}

pub fn parse_notification(line: &[u8]) -> Notification {
    use Notification::*;
    let (tag, rest) = word(line);
    let (a, after_a) = word(rest);
    let (b, _) = word(after_a);
    match tag {
        b"%output" => Output {
            pane: lossy(a),
            data: decode_octal(after_a),
        },
        b"%extended-output" => {
            // %extended-output %pane age ... : data
            let data = match find(rest, b" : ") {
                Some(p) => decode_octal(&rest[p + 3..]),
                None => Vec::new(),
            };
            ExtendedOutput {
                pane: lossy(a),
                data,
            }
        }
        b"%window-add" => WindowAdd { window: lossy(a) },
        b"%window-close" => WindowClose { window: lossy(a) },
        b"%window-renamed" => WindowRenamed {
            window: lossy(a),
            name: lossy(after_a),
        },
        b"%unlinked-window-add" => UnlinkedWindowAdd { window: lossy(a) },
        b"%unlinked-window-close" => UnlinkedWindowClose { window: lossy(a) },
        b"%unlinked-window-renamed" => UnlinkedWindowRenamed {
            window: lossy(a),
            name: lossy(after_a),
        },
        b"%layout-change" => LayoutChange {
            window: lossy(a),
            layout: lossy(b),
        },
        b"%session-changed" => SessionChanged {
            session: lossy(a),
            name: lossy(after_a),
        },
        b"%session-renamed" => SessionRenamed { name: lossy(rest) },
        b"%session-window-changed" => SessionWindowChanged {
            session: lossy(a),
            window: lossy(b),
        },
        b"%window-pane-changed" => WindowPaneChanged {
            window: lossy(a),
            pane: lossy(b),
        },
        b"%pane-mode-changed" => PaneModeChanged { pane: lossy(a) },
        b"%sessions-changed" => SessionsChanged,
        b"%paste-buffer-changed" => PasteBufferChanged { name: lossy(rest) },
        b"%exit" => Exit {
            reason: if rest.is_empty() {
                None
            } else {
                Some(lossy(rest))
            },
        },
        b"%pause" => Pause { pane: lossy(a) },
        b"%continue" => Continue { pane: lossy(a) },
        _ => Other(lossy(line)),
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---------- formats ----------

/// Field separator in our `-F` formats. Printable on purpose: tmux 3.4 and 3.5a print control
/// characters in command output as octal escapes (`\037`), which would make every line
/// unparsable. Session names can't contain `:`, and free-text fields (window name, pane title)
/// come last, where they may contain anything.
pub const SEP: &str = ":|:";

/// `list-windows -F` format: session, window id, index, active, name (name last: may contain anything).
pub fn windows_format() -> String {
    [
        "#{session_name}",
        "#{window_id}",
        "#{window_index}",
        "#{window_active}",
        "#{window_name}",
    ]
    .join(SEP)
}

/// `list-panes -s -F` format; title last.
pub fn panes_format() -> String {
    [
        "#{window_id}",
        "#{pane_id}",
        "#{pane_index}",
        "#{pane_active}",
        "#{pane_width}",
        "#{pane_height}",
        "#{pane_current_command}",
        "#{pane_title}",
    ]
    .join(SEP)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRow {
    pub session: String,
    pub id: String,
    pub index: u32,
    pub active: bool,
    pub name: String,
}

pub fn parse_window_line(line: &[u8]) -> Option<WindowRow> {
    let s = String::from_utf8_lossy(line);
    let f: Vec<&str> = s.splitn(5, SEP).collect();
    if f.len() != 5 || !is_window_id(f[1]) {
        return None;
    }
    Some(WindowRow {
        session: f[0].to_string(),
        id: f[1].to_string(),
        index: f[2].parse().ok()?,
        active: f[3] == "1",
        name: f[4].to_string(),
    })
}

/// -> (window id, pane)
pub fn parse_pane_line(line: &[u8]) -> Option<(String, PaneInfo)> {
    let s = String::from_utf8_lossy(line);
    let f: Vec<&str> = s.splitn(8, SEP).collect();
    if f.len() != 8 || !is_window_id(f[0]) || !is_pane_id(f[1]) {
        return None;
    }
    Some((
        f[0].to_string(),
        PaneInfo {
            id: f[1].to_string(),
            index: f[2].parse().ok()?,
            active: f[3] == "1",
            width: f[4].parse().ok()?,
            height: f[5].parse().ok()?,
            current_command: f[6].to_string(),
            title: f[7].to_string(),
        },
    ))
}

/// Combine `list-windows` and `list-panes -s` replies into (session name, windows), sorted by index.
/// Unparsable lines are skipped.
pub fn build_layout(window_lines: &[Vec<u8>], pane_lines: &[Vec<u8>]) -> (String, Vec<WindowInfo>) {
    let mut session = String::new();
    let mut windows: Vec<WindowInfo> = Vec::new();
    for l in window_lines {
        if let Some(w) = parse_window_line(l) {
            if session.is_empty() {
                session = w.session.clone();
            }
            windows.push(WindowInfo {
                id: w.id,
                index: w.index,
                name: w.name,
                active: w.active,
                panes: Vec::new(),
            });
        }
    }
    for l in pane_lines {
        if let Some((wid, p)) = parse_pane_line(l)
            && let Some(w) = windows.iter_mut().find(|w| w.id == wid)
        {
            w.panes.push(p);
        }
    }
    windows.sort_by_key(|w| w.index);
    for w in &mut windows {
        w.panes.sort_by_key(|p| p.index);
    }
    (session, windows)
}

/// Pane state needed to redraw it faithfully (`display -p -t <pane> <pane_state_format()>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneState {
    pub cursor_x: u16,
    pub cursor_y: u16,
    pub alternate: bool,
    pub cursor_keys_app: bool, // DECCKM
    pub keypad_app: bool,      // DECKPAM
    pub cursor_visible: bool,
    pub mouse_standard: bool,
    pub mouse_button: bool,
    pub mouse_all: bool,
    pub mouse_sgr: bool,
    pub wrap: bool,
    pub scroll_upper: u16,
    pub scroll_lower: u16,
    pub height: u16,
    /// Where the cursor returns to on the normal screen when the alternate one is left.
    pub saved_cursor: Option<(u16, u16)>,
}

pub fn pane_state_format() -> String {
    [
        "#{cursor_x}",
        "#{cursor_y}",
        "#{alternate_on}",
        "#{keypad_cursor_flag}",
        "#{keypad_flag}",
        "#{cursor_flag}",
        "#{mouse_standard_flag}",
        "#{mouse_button_flag}",
        "#{mouse_all_flag}", // mode 1003; `mouse_any_flag` is "any mouse mode is on"
        "#{mouse_sgr_flag}",
        "#{wrap_flag}",
        "#{scroll_region_upper}",
        "#{scroll_region_lower}",
        "#{pane_height}",
        "#{alternate_saved_x}",
        "#{alternate_saved_y}",
    ]
    .join(" ")
}

/// Parse the `display -p` line. The first three fields are required; the rest default sensibly.
pub fn parse_pane_state(line: &[u8]) -> Option<PaneState> {
    let s = String::from_utf8_lossy(line);
    let f: Vec<&str> = s.trim().split(' ').collect();
    if f.len() < 3 {
        return None;
    }
    let num = |i: usize| f.get(i).and_then(|v| v.parse::<u16>().ok());
    let flag = |i: usize, default: bool| f.get(i).map(|v| *v == "1").unwrap_or(default);
    let height = num(13).unwrap_or(0);
    Some(PaneState {
        cursor_x: num(0)?,
        cursor_y: num(1)?,
        alternate: f[2] == "1",
        cursor_keys_app: flag(3, false),
        keypad_app: flag(4, false),
        cursor_visible: flag(5, true),
        mouse_standard: flag(6, false),
        mouse_button: flag(7, false),
        mouse_all: flag(8, false),
        mouse_sgr: flag(9, false),
        wrap: flag(10, true),
        scroll_upper: num(11).unwrap_or(0),
        scroll_lower: num(12).unwrap_or(height.saturating_sub(1)),
        height,
        saved_cursor: num(14).zip(num(15)),
    })
}

/// Bytes that rebuild a pane on a freshly reset terminal (the UI then moves the cursor).
/// `main`: `capture-pane -p -e -N -S -2000`: history, then what is visible now. The alternate
/// screen has no history of its own: what comes before it there is the normal screen's.
/// `saved_normal`: `capture-pane -p -e -N -a -q` (the normal screen saved behind the alternate one;
/// only used when `st.alternate`).
/// Self-contained: on the alternate screen the data itself switches xterm to the alternate buffer
/// (`ESC[?1049h`), so leaving it later restores the normal screen. Terminal modes tmux exposes
/// (app cursor keys, keypad, mouse, wrap, scroll region, cursor visibility) are re-applied at the end.
pub fn restore_data(st: &PaneState, main: &[Vec<u8>], saved_normal: &[Vec<u8>]) -> Vec<u8> {
    fn join(out: &mut Vec<u8>, lines: &[Vec<u8>]) {
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(l);
        }
        out.extend_from_slice(b"\x1b[0m");
    }
    let mut out = Vec::new();
    let mut visible = main;
    if st.alternate {
        let (history, screen) = main.split_at(main.len().saturating_sub(st.height.into()));
        visible = screen;
        join(&mut out, &[history, saved_normal].concat());
        if let Some((x, y)) = st.saved_cursor {
            out.extend_from_slice(format!("\x1b[{};{}H", y + 1, x + 1).as_bytes());
        }
        out.extend_from_slice(b"\x1b[?1049h\x1b[H\x1b[2J");
    }
    join(&mut out, visible);
    if st.height > 0
        && st.scroll_lower > st.scroll_upper
        && (st.scroll_upper != 0 || st.scroll_lower + 1 != st.height)
    {
        out.extend_from_slice(
            format!("\x1b[{};{}r", st.scroll_upper + 1, st.scroll_lower + 1).as_bytes(),
        );
    }
    let modes: [(bool, &[u8]); 8] = [
        (st.cursor_keys_app, b"\x1b[?1h"),
        (st.keypad_app, b"\x1b="),
        (!st.wrap, b"\x1b[?7l"),
        (st.mouse_standard, b"\x1b[?1000h"),
        (st.mouse_button, b"\x1b[?1002h"),
        (st.mouse_all, b"\x1b[?1003h"),
        (st.mouse_sgr, b"\x1b[?1006h"),
        (!st.cursor_visible, b"\x1b[?25l"),
    ];
    for (on, seq) in modes {
        if on {
            out.extend_from_slice(seq);
        }
    }
    out
}

// ---------- command-line helpers ----------

/// Quote an argument for the tmux command parser (single quotes; `'` as `'\''`).
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// `send-keys -t <pane> -H <hex>...` commands, at most `chunk` bytes each.
///
/// Another client may have left the pane in copy mode (scrolled up in a terminal, say). Keys
/// would then run that mode's bindings instead of reaching the program, and some of those open a
/// prompt our client can't answer, which blocks its command queue for good. So leave any mode
/// first; this does nothing when there is none.
pub fn send_keys_commands(pane: &str, data: &[u8], chunk: usize) -> Vec<String> {
    if data.is_empty() {
        return Vec::new();
    }
    let keys = data.chunks(chunk.max(1)).map(|c| {
        let mut s = String::with_capacity(24 + c.len() * 3);
        s.push_str("send-keys -t ");
        s.push_str(pane);
        s.push_str(" -H");
        for b in c {
            s.push_str(&format!(" {b:02x}"));
        }
        s
    });
    std::iter::once(format!("copy-mode -q -t {pane}"))
        .chain(keys)
        .collect()
}

/// Remote command for one connection. POSIX sh (wrapped in `sh -c` so the login shell
/// doesn't matter). Prefers a user-installed tmux in ~/.local/bin, and fails with a clear
/// message (on stderr, shown verbatim by the UI) when tmux is missing or older than 3.1,
/// whose control mode lacks the commands and formats Paneline uses. `-u` forces UTF-8
/// output: without a UTF-8 locale tmux rewrites non-ASCII text as `_`. A missing locale is
/// set to C.UTF-8 so programs in new panes get UTF-8 too (a GUI app's ssh sends no LANG).
/// The `echo` ends whatever the user's shell startup files printed without a newline; glued to
/// it, tmux's first line would not be recognised.
/// `session` must already be validated with `is_valid_session`.
pub fn attach_command(session: &str) -> String {
    // tmux expands formats in `-s`.
    let name = sh_word(&session.replace('#', "##"));
    remote_tmux(&format!("echo; exec tmux -u -C new-session -A -s {name}"))
}

/// Like `attach_command`, for a session that should be there: without it this fails with a clear
/// message instead of creating an empty one under the old name.
pub fn attach_existing_command(session: &str) -> String {
    let target = sh_word(&format!("={session}:"));
    remote_tmux(&format!(
        "tmux has-session -t {target} 2>/dev/null || {{ \
echo \"Paneline: that session is no longer running on this host.\" >&2; exit 96; }}; \
echo; exec tmux -u -C attach-session -t {target}"
    ))
}

/// Buffers that Paneline itself fills to deliver a paste.
pub const OWN_BUFFER_PREFIX: &str = "paneline-";

/// Prints a buffer as it is (in control mode, tmux 3.4 and newer).
pub fn show_buffer_command(name: &str) -> String {
    format!("show-buffer -b {}", quote(name))
}

/// `kill-session` for exactly this session. The colon ends the session part: without it tmux
/// 3.7 and newer can read `web.1` as pane 1 of the session `web`.
pub fn kill_command(session: &str) -> String {
    remote_tmux(&format!(
        "tmux kill-session -t {}",
        sh_word(&format!("={session}:"))
    ))
}

/// A word for the POSIX sh script inside `sh -c '...'`, where single quotes can't be used.
/// Anything unusual goes through `printf %b` as octal, so no shell ever interprets it.
fn sh_word(s: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.=:".contains(&b);
    if s.bytes().all(plain) {
        return format!("\"{s}\"");
    }
    let octal: String = s.bytes().map(|b| format!("\\0{b:03o}")).collect();
    format!("\"$(printf %b \"{octal}\")\"")
}

/// `sh -c '<preamble>; <body>'` where the preamble puts ~/.local/bin first on PATH (and
/// Homebrew's directories last: a Mac's non-interactive shell doesn't have them), fails
/// clearly when tmux is missing (exit 97) or older than 3.1 (exit 98), and sets a UTF-8
/// locale when none is set. `body` must not contain single quotes.
pub fn remote_tmux(body: &str) -> String {
    debug_assert!(!body.contains('\''));
    format!(
        "sh -c 'PATH=\"$HOME/.local/bin:$PATH:/opt/homebrew/bin:/usr/local/bin\"; \
v=$(tmux -V 2>/dev/null) || {{ echo \"Paneline: tmux is not installed on this host.\" >&2; exit 97; }}; \
case \"$v\" in \"tmux 0.\"*|\"tmux 1.\"*|\"tmux 2.\"*|\"tmux 3.0\"*) \
echo \"Paneline: $v on this host is too old. Paneline needs tmux 3.1 or newer (tested with 3.6a).\" >&2; exit 98;; esac; \
[ -n \"$LC_ALL$LC_CTYPE$LANG\" ] || export LANG=C.UTF-8; \
{body}'"
    )
}

/// `list-sessions` format, fields separated by `SEP`.
pub fn sessions_format() -> String {
    [
        "#{session_name}",
        "#{session_windows}",
        "#{session_attached}",
        "#{session_created}",
        "#{session_activity}",
    ]
    .join(SEP)
}

pub fn parse_session_line(line: &str) -> Option<crate::types::SessionInfo> {
    let f: Vec<&str> = line.trim_end_matches('\r').split(SEP).collect();
    if f.len() != 5 || f[0].is_empty() {
        return None;
    }
    Some(crate::types::SessionInfo {
        name: f[0].to_string(),
        windows: f[1].parse().ok()?,
        attached: f[2].parse().ok()?,
        created: f[3].parse().ok()?,
        activity: f[4].parse().ok()?,
    })
}

pub fn is_pane_id(s: &str) -> bool {
    s.len() > 1 && s.starts_with('%') && s[1..].bytes().all(|b| b.is_ascii_digit())
}

pub fn is_window_id(s: &str) -> bool {
    s.len() > 1 && s.starts_with('@') && s[1..].bytes().all(|b| b.is_ascii_digit())
}

/// Session names tmux can have: anything but control characters and `:`. (For a new session the
/// UI accepts letters, digits, `-`, `_` and `.` only.)
pub fn is_valid_session(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(|c| c.is_control() || c == ':')
}

/// Argument for `rename-window`: no control characters; `#` doubled (tmux expands formats in names).
pub fn window_name_arg(name: &str) -> Option<String> {
    if name.is_empty() || name.chars().any(|c| c.is_control()) {
        return None;
    }
    Some(quote(&name.replace('#', "##")))
}

/// Double-quoted tmux argument with every byte outside a safe set written as `\ooo`
/// (tmux's parser decodes octal escapes in double quotes; verified on tmux 3.6a). `~` is not
/// safe: at the start of an argument tmux expands it to a home directory even in quotes.
pub fn dq_octal(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len() * 2 + 2);
    s.push('"');
    for &b in data {
        if b.is_ascii_alphanumeric() || b" .,:;-_+=/@%^&*()[]{}<>?!|`'".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("\\{b:03o}"));
        }
    }
    s.push('"');
    s
}

/// Deliver `text` as a paste: load it into a tmux buffer (in chunks) and run
/// `paste-buffer -p`, so tmux adds bracketed-paste markers only if the program in the
/// pane enabled them. paste-buffer turns LF into CR itself.
pub fn paste_commands(pane: &str, text: &str, buffer: &str, chunk: usize) -> Vec<String> {
    // NUL can't go through set-buffer: tmux 3.6a accepts "\000" but silently ends the
    // argument there, dropping the rest of the chunk. Terminals drop NUL on paste anyway.
    let body = text.replace("\r\n", "\n").replace('\0', "");
    let mut cmds: Vec<String> = Vec::new();
    for (i, c) in body.as_bytes().chunks(chunk.max(1)).enumerate() {
        let flag = if i == 0 { "" } else { "-a " };
        cmds.push(format!("set-buffer {flag}-b {buffer} {}", dq_octal(c)));
    }
    if cmds.is_empty() {
        return cmds;
    }
    cmds.push(format!("paste-buffer -p -d -b {buffer} -t {pane}"));
    cmds
}

/// Composer text -> bytes: newlines become CR (what a terminal sends on paste), optional
/// bracketed-paste wrapper, optional trailing CR.
pub fn input_bytes(text: &str, bracketed: bool, submit: bool) -> Vec<u8> {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    let mut out = Vec::with_capacity(body.len() + 13);
    if bracketed {
        out.extend_from_slice(b"\x1b[200~");
    }
    out.extend_from_slice(body.as_bytes());
    if bracketed {
        out.extend_from_slice(b"\x1b[201~");
    }
    if submit {
        out.push(b'\r');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_lines() {
        let s = parse_session_line("paneline:|:2:|:1:|:1797654725:|:1797654800").unwrap();
        assert_eq!(
            (s.name.as_str(), s.windows, s.attached, s.created),
            ("paneline", 2, 1, 1797654725)
        );
        assert!(parse_session_line("garbage").is_none());
        assert!(
            parse_session_line("x_2_1_3_4").is_none(),
            "separator rewritten as _ must not parse"
        );
    }

    #[test]
    fn attach_command_shape() {
        let c = attach_command("main");
        assert!(c.starts_with("sh -c '"));
        assert!(c.ends_with("echo; exec tmux -u -C new-session -A -s \"main\"'"));
        assert_eq!(c.matches('\'').count(), 2, "only the outer single quotes");
        assert!(c.contains("tmux 1.") && c.contains("$HOME/.local/bin"));
    }

    #[test]
    fn session_names_reach_tmux_unchanged() {
        assert!(
            attach_existing_command("dev")
                .ends_with("exec tmux -u -C attach-session -t \"=dev:\"'")
        );
        assert!(kill_command("web.1").ends_with("tmux kill-session -t \"=web.1:\"'"));
        // Through the user's login shell, then sh: whatever the name, one intact argument.
        for name in [
            "my work é",
            "a'b\"c`d",
            "$(touch x);&|!~",
            "50% \\0101",
            "-x",
            "=zsh",
        ] {
            let script = format!("sh -c 'printf \"[%s]\" {}'", sh_word(name));
            for shell in ["sh", "bash", "zsh", "csh"] {
                let Ok(out) = std::process::Command::new(shell)
                    .args(["-c", &script])
                    .output()
                else {
                    continue; // not installed here
                };
                assert_eq!(
                    String::from_utf8_lossy(&out.stdout),
                    format!("[{name}]"),
                    "{shell}"
                );
            }
        }
    }

    #[test]
    fn paste_commands_quote_and_chunk() {
        assert_eq!(dq_octal(b"a b\n\"$#\\"), "\"a b\\012\\042\\044\\043\\134\"");
        let c = paste_commands("%3", "ab\r\ncd", "pl-1", 3);
        assert_eq!(
            c,
            vec![
                "set-buffer -b pl-1 \"ab\\012\"".to_string(),
                "set-buffer -a -b pl-1 \"cd\"".to_string(),
                "paste-buffer -p -d -b pl-1 -t %3".to_string(),
            ]
        );
        assert!(paste_commands("%3", "", "pl-1", 3).is_empty());
        assert_eq!(
            paste_commands("%3", "a\0b", "pl-1", 8)[0],
            "set-buffer -b pl-1 \"ab\""
        );
        assert!(paste_commands("%3", "\0", "pl-1", 8).is_empty());
    }

    fn feed_all(p: &mut Parser, lines: &[&[u8]]) -> Vec<Item> {
        lines.iter().filter_map(|l| p.feed(l)).collect()
    }

    #[test]
    fn octal_decode() {
        assert_eq!(decode_octal(br"a\134b\015\012"), b"a\\b\r\n");
        assert_eq!(decode_octal(br"\033[?2004h"), b"\x1b[?2004h");
        assert_eq!(decode_octal(b"plain \xe2\x9c\x93"), b"plain \xe2\x9c\x93");
        // malformed / truncated escapes are kept literally
        assert_eq!(decode_octal(br"x\9y\01"), br"x\9y\01");
        assert_eq!(decode_octal(br"\"), br"\");
        assert_eq!(decode_octal(br"\000\177\015"), b"\x00\x7f\r");
    }

    #[test]
    fn grouping_with_interleaved_output() {
        let mut p = Parser::new();
        let items = feed_all(
            &mut p,
            &[
                b"%begin 1797640415 271 0",
                b"%end 1797640415 271 0",
                b"%window-add @0",
                b"%output %0 hi\\015\\012",
                b"%begin 1797640415 277 1",
                b"0: bash* (1 panes) [80x24]",
                b"%output %0 not a notification inside a block",
                b"%end 1797640415 999 1", // different number: body
                b"%end 1797640416 277 1", // same number, different time: body
                b"%end 1797640415 277 1",
                b"%output %1 x",
                b"%begin 1797640415 278 1",
                b"parse error: unknown command: bogus",
                b"%error 1797640415 278 1",
            ],
        );
        assert_eq!(items.len(), 6);
        assert_eq!(
            items[0],
            Item::Reply(Reply {
                num: 271,
                ok: true,
                flags: 0,
                lines: vec![]
            })
        );
        assert_eq!(
            items[1],
            Item::Notify(Notification::WindowAdd {
                window: "@0".into()
            })
        );
        assert_eq!(
            items[2],
            Item::Notify(Notification::Output {
                pane: "%0".into(),
                data: b"hi\r\n".to_vec()
            })
        );
        match &items[3] {
            Item::Reply(r) => {
                assert!(r.ok);
                assert_eq!((r.num, r.flags), (277, 1));
                assert_eq!(r.lines.len(), 4);
                assert_eq!(r.lines[1], b"%output %0 not a notification inside a block");
            }
            x => panic!("{x:?}"),
        }
        assert_eq!(
            items[4],
            Item::Notify(Notification::Output {
                pane: "%1".into(),
                data: b"x".to_vec()
            })
        );
        match &items[5] {
            Item::Reply(r) => {
                assert!(!r.ok);
                assert_eq!(r.text(), "parse error: unknown command: bogus");
            }
            x => panic!("{x:?}"),
        }
        assert!(!p.in_block());
    }

    #[test]
    fn hook_reply_has_flags_zero() {
        // tmux 3.6a with `set-hook after-new-window ...`: our new-window (flags 1), then the hook's block (flags 0).
        let mut p = Parser::new();
        let items = feed_all(
            &mut p,
            &[
                b"%begin 9 278 1",
                b"%end 9 278 1",
                b"%begin 9 279 0",
                b"%end 9 279 0",
            ],
        );
        let flags: Vec<u32> = items
            .iter()
            .map(|i| match i {
                Item::Reply(r) => r.flags,
                _ => 99,
            })
            .collect();
        assert_eq!(flags, vec![1, 0]);
    }

    #[test]
    fn empty_body_lines_kept() {
        let mut p = Parser::new();
        let items = feed_all(&mut p, &[b"%begin 1 5 1", b"", b"a", b"", b"%end 1 5 1"]);
        assert_eq!(
            items,
            vec![Item::Reply(Reply {
                num: 5,
                ok: true,
                flags: 1,
                lines: vec![vec![], b"a".to_vec(), vec![]]
            })]
        );
    }

    #[test]
    fn notifications() {
        use Notification::*;
        let n = |l: &[u8]| parse_notification(l);
        assert_eq!(
            n(b"%output %12 "),
            Output {
                pane: "%12".into(),
                data: vec![]
            }
        );
        assert_eq!(
            n(b"%output %1 a b  c"),
            Output {
                pane: "%1".into(),
                data: b"a b  c".to_vec()
            }
        );
        assert_eq!(
            n(b"%extended-output %3 15 : x\\033y"),
            ExtendedOutput {
                pane: "%3".into(),
                data: b"x\x1by".to_vec()
            }
        );
        assert_eq!(
            n(b"%window-renamed @0 my name"),
            WindowRenamed {
                window: "@0".into(),
                name: "my name".into()
            }
        );
        assert_eq!(
            n(b"%layout-change @0 a87d,100x30,0,0,0 a87d,100x30,0,0,0 *"),
            LayoutChange {
                window: "@0".into(),
                layout: "a87d,100x30,0,0,0".into()
            }
        );
        assert_eq!(
            n(b"%session-changed $0 paneline-dev"),
            SessionChanged {
                session: "$0".into(),
                name: "paneline-dev".into()
            }
        );
        assert_eq!(
            n(b"%session-window-changed $0 @1"),
            SessionWindowChanged {
                session: "$0".into(),
                window: "@1".into()
            }
        );
        assert_eq!(
            n(b"%window-pane-changed @1 %4"),
            WindowPaneChanged {
                window: "@1".into(),
                pane: "%4".into()
            }
        );
        assert_eq!(
            n(b"%unlinked-window-close @1"),
            UnlinkedWindowClose {
                window: "@1".into()
            }
        );
        assert_eq!(n(b"%sessions-changed"), SessionsChanged);
        assert_eq!(n(b"%exit"), Exit { reason: None });
        assert_eq!(
            n(b"%exit detached"),
            Exit {
                reason: Some("detached".into())
            }
        );
        assert_eq!(n(b"%pause %2"), Pause { pane: "%2".into() });
        assert_eq!(
            n(b"%client-detached /dev/x"),
            Other("%client-detached /dev/x".into())
        );
        assert_eq!(
            n(b"%paste-buffer-changed buffer12"),
            PasteBufferChanged {
                name: "buffer12".into()
            }
        );
        assert!(n(b"%window-add @3").affects_layout());
        assert!(!n(b"%output %1 x").affects_layout());
        assert!(!n(b"%sessions-changed").affects_layout());
    }

    #[test]
    fn layout_parsing() {
        let w = |s: &str| s.replace('|', SEP).into_bytes();
        let wl = vec![w("dev|@1|1|0|logs"), w("dev|@0|0|1|ba|sh"), w("garbage")];
        let pl = vec![
            w("@0|%0|0|0|60|30|bash|host"),
            w("@1|%2|0|1|100|30|tail|t|x"),
            w("@0|%1|1|1|39|30|vim|"),
            w("@9|%7|0|1|1|1|x|y"), // unknown window: dropped
            w("@0|%x|0|1|1|1|x|y"), // bad id: dropped
        ];
        let (session, ws) = build_layout(&wl, &pl);
        assert_eq!(session, "dev");
        assert_eq!(ws.len(), 2);
        assert_eq!(ws[0].id, "@0");
        assert_eq!(ws[0].name, "ba:|:sh");
        assert!(ws[0].active);
        assert_eq!(
            ws[0]
                .panes
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>(),
            vec!["%0", "%1"]
        );
        assert_eq!(ws[0].panes[1].current_command, "vim");
        assert!(ws[0].panes[1].active);
        assert_eq!(ws[0].panes[0].width, 60);
        assert_eq!(ws[1].panes[0].title, "t:|:x");
        assert!(!ws[1].active);
    }

    #[test]
    fn pane_state() {
        let st = parse_pane_state(b"29 7 0 0 0 1 0 0 0 0 1 0 39 40").unwrap();
        assert_eq!(
            (st.cursor_x, st.cursor_y, st.alternate, st.height),
            (29, 7, false, 40)
        );
        assert!(st.cursor_visible && st.wrap && !st.cursor_keys_app);
        let st = parse_pane_state(b"0 4 1").unwrap();
        assert!(st.alternate && st.cursor_visible);
        assert!(parse_pane_state(b"x y").is_none());
    }

    #[test]
    fn restore_bytes() {
        let st = parse_pane_state(b"2 1 0 0 0 1 0 0 0 0 1 0 1 2").unwrap();
        let d = restore_data(&st, &[b"a".to_vec(), b"b".to_vec()], &[]);
        assert_eq!(d, b"a\r\nb\x1b[0m");
        // on the alternate screen: history and the saved screen go to the normal one, with the
        // cursor where it was, so leaving vim looks as it does in tmux
        let st = parse_pane_state(b"0 0 1 0 0 1 0 0 0 0 1 0 1 2 4 1").unwrap();
        assert_eq!(st.saved_cursor, Some((4, 1)));
        let l = |s: &str| s.as_bytes().to_vec();
        let d = restore_data(
            &st,
            &[l("h1"), l("h2"), l("A"), l("B")],
            &[l("n1"), l("n2")],
        );
        assert_eq!(
            d,
            b"h1\r\nh2\r\nn1\r\nn2\x1b[0m\x1b[2;5H\x1b[?1049h\x1b[H\x1b[2JA\r\nB\x1b[0m"
        );
        // never saved: tmux prints the largest unsigned number
        let st = parse_pane_state(b"0 0 1 0 0 1 0 0 0 0 1 0 1 2 4294967295 4294967295").unwrap();
        assert_eq!(st.saved_cursor, None);
        let st = parse_pane_state(b"0 0 1 1 1 0 0 0 0 1 1 0 1 2").unwrap();
        let d = restore_data(
            &st,
            &[b"ALT".to_vec(), vec![]],
            &[b"1".to_vec(), b"2".to_vec()],
        );
        assert_eq!(
            d,
            b"1\r\n2\x1b[0m\x1b[?1049h\x1b[H\x1b[2JALT\r\n\x1b[0m\x1b[?1h\x1b=\x1b[?1006h\x1b[?25l"
        );
        // scroll region smaller than the pane
        let st = parse_pane_state(b"0 0 0 0 0 1 0 0 0 0 1 1 20 40").unwrap();
        assert!(restore_data(&st, &[], &[]).ends_with(b"\x1b[2;21r"));
    }

    #[test]
    fn helpers() {
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(window_name_arg("a#b").unwrap(), "'a##b'");
        assert!(window_name_arg("a\nb").is_none());
        assert!(window_name_arg("").is_none());
        let cmds = send_keys_commands("%3", b"ab\r", 2);
        assert_eq!(
            cmds,
            vec![
                "copy-mode -q -t %3",
                "send-keys -t %3 -H 61 62",
                "send-keys -t %3 -H 0d"
            ]
        );
        assert_eq!(send_keys_commands("%3", &[0u8; 2500], 1024).len(), 4);
        assert!(send_keys_commands("%3", b"", 1024).is_empty());
        assert!(is_pane_id("%12") && !is_pane_id("%") && !is_pane_id("%1;x") && !is_pane_id("@1"));
        assert!(is_window_id("@0") && !is_window_id("@a"));
        assert!(is_valid_session("paneline-dev_1.2") && is_valid_session("my work é"));
        assert!(!is_valid_session(" ") && !is_valid_session("a\nb") && !is_valid_session("a:b"));
        assert_eq!(dq_octal(b"~/src ~"), "\"\\176/src \\176\"");
        assert_eq!(input_bytes("a\nb", true, true), b"\x1b[200~a\rb\x1b[201~\r");
        assert_eq!(input_bytes("ls", false, false), b"ls");
        assert_eq!(input_bytes("x\r\n", false, true), b"x\r\r");
    }
}
