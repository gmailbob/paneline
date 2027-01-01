//! Per-connection machinery: supervisor (reconnect loop), one `Session` per ssh process, the
//! command queue (writer task + FIFO of pending replies) and the reader loop.
//!
//! OWNER: agent "tmux".
//!
//! Ordering guarantees (all events of one connection come from its reader task, in stdout order):
//! - `connected` is emitted before the first `layout`; `layout` before the `restore`s it triggers.
//! - No `output` for a pane before that pane's first `restore` of the current attach; output that
//!   tmux produced before the capture is contained in the restore data, output after it follows
//!   the restore event. So "reset + write restore, then append outputs" is always consistent.
//! - After a reconnect, `connected` -> `layout` -> `restore` for every pane again.
use super::EventSink;
use super::protocol::{self, Item, Notification, Parser, Reply};
use crate::error::{AppError, AppResult};
use crate::types::{
    BufferEvent, ConnStatus, ConnTarget, EV_BUFFER, EV_LAYOUT, EV_OUTPUT, EV_RESTORE, EV_STATE,
    LayoutEvent, OutputEvent, RestoreEvent, StateEvent,
};
use base64::Engine as _;
use std::collections::{HashMap, HashSet, VecDeque};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::ChildStdin;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

pub(crate) type ConnMap = Arc<Mutex<HashMap<String, Arc<Conn>>>>;

const BACKOFF: [Duration; 4] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
];
const LAYOUT_DEBOUNCE: Duration = Duration::from_millis(75);
/// A command is waiting and nothing at all has arrived for this long: the connection is dead.
const SILENCE_LIMIT: Duration = Duration::from_secs(20);
/// A command waits this long at most, even while other output keeps arriving.
const COMMAND_LIMIT: Duration = Duration::from_secs(120);
/// From starting ssh to tmux's first reply.
const ATTACH_LIMIT: Duration = Duration::from_secs(60);
const DETACH_GRACE: Duration = Duration::from_secs(2);
/// An attach that lasted at least this long resets the reconnect backoff.
const HEALTHY: Duration = Duration::from_secs(30);
const SEND_KEYS_CHUNK: usize = 1024;
const HISTORY_LINES: u32 = 2000;
const CLOSED: &str = "connection closed";
const NO_ANSWER: &str = "the server stopped answering";

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn emit<T: serde::Serialize>(sink: &Arc<dyn EventSink>, event: &str, payload: &T) {
    if let Ok(v) = serde_json::to_value(payload) {
        sink.emit(event, v);
    }
}

fn b64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

// ---------- command queue ----------

/// Called exactly once, synchronously on the reader task (so it may emit events in stream order).
type Completion = Box<dyn FnOnce(Result<Vec<Reply>, String>) + Send>;

struct Job {
    line: String,
    /// Number of replies the line produces (one per `;`-separated command). An `%error` ends
    /// the job early because tmux skips the rest of the line.
    expect: usize,
    done: Completion,
}

struct Pending {
    expect: usize,
    got: Vec<Reply>,
    done: Completion,
}

#[derive(Default)]
struct PendingQ {
    closed: bool,
    q: VecDeque<Pending>,
}

/// Writes jobs to tmux's stdin. Registers the pending entry *before* writing, so the FIFO order
/// of `PendingQ` is exactly the order of commands on the wire.
async fn writer_task(
    mut stdin: ChildStdin,
    mut rx: mpsc::UnboundedReceiver<Job>,
    pending: Arc<Mutex<PendingQ>>,
) {
    while let Some(job) = rx.recv().await {
        {
            let mut p = lock(&pending);
            if p.closed {
                drop(p);
                (job.done)(Err(CLOSED.into()));
                continue;
            }
            p.q.push_back(Pending {
                expect: job.expect,
                got: Vec::new(),
                done: job.done,
            });
        }
        let mut line = job.line;
        line.push('\n');
        if stdin.write_all(line.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
            break; // the reader sees EOF and fails everything pending
        }
    }
}

fn complete_reply(pending: &Mutex<PendingQ>, r: Reply) {
    let finished = {
        let mut p = lock(pending);
        let Some(front) = p.q.front_mut() else { return };
        let ok = r.ok;
        front.got.push(r);
        if !ok || front.got.len() >= front.expect {
            p.q.pop_front()
        } else {
            None
        }
    };
    if let Some(f) = finished {
        (f.done)(Ok(f.got));
    }
}

fn fail_all(pending: &Mutex<PendingQ>) {
    let drained: Vec<Pending> = {
        let mut p = lock(pending);
        p.closed = true;
        p.q.drain(..).collect()
    };
    for f in drained {
        (f.done)(Err(CLOSED.into()));
    }
}

/// All replies must be `%end`, and all expected replies must be there.
fn check_replies(rs: Result<Vec<Reply>, String>, expect: usize) -> Result<Vec<Reply>, String> {
    let rs = rs?;
    if let Some(bad) = rs.iter().find(|r| !r.ok) {
        let t = bad.text();
        return Err(if t.is_empty() {
            "tmux command failed".into()
        } else {
            t
        });
    }
    if rs.len() < expect {
        return Err("tmux: missing reply".into());
    }
    Ok(rs)
}

/// One line, starting with a command name. tmux sends no reply at all for a blank or
/// comment-only line (and detaches on an empty one), which would desync the FIFO.
fn is_command_line(line: &str) -> bool {
    line.starts_with(|c: char| c.is_ascii_lowercase()) && !line.contains(['\n', '\r'])
}

// ---------- session (one ssh process) ----------

#[derive(Default)]
struct SessState {
    /// Panes whose restore was emitted during this attach (output for them is forwarded).
    restored: HashSet<String>,
    /// Panes with a restore in flight.
    restoring: HashSet<String>,
    /// Last emitted layout (identical snapshots are not re-emitted within one attach).
    last_layout: Option<serde_json::Value>,
}

pub(crate) struct Session {
    conn_id: String,
    sink: Arc<dyn EventSink>,
    jobs: mpsc::UnboundedSender<Job>,
    layout_kick: mpsc::UnboundedSender<()>,
    state: Mutex<SessState>,
    /// When something last arrived from the server.
    last_rx: Mutex<Instant>,
    /// Tells the reader loop to give this connection up.
    dead: Notify,
    /// The session's current name, shared with `Conn` for re-attaching.
    session: Arc<Mutex<String>>,
}

impl Session {
    fn submit(&self, line: String, expect: usize, done: Completion) {
        if !is_command_line(&line) {
            done(Err("invalid command".into()));
            return;
        }
        if let Err(mpsc::error::SendError(job)) = self.jobs.send(Job { line, expect, done }) {
            (job.done)(Err(CLOSED.into()));
        }
    }

    fn submit_rx(
        &self,
        line: String,
        expect: usize,
    ) -> oneshot::Receiver<Result<Vec<Reply>, String>> {
        let (tx, rx) = oneshot::channel();
        self.submit(
            line,
            expect,
            Box::new(move |r| {
                let _ = tx.send(r);
            }),
        );
        rx
    }

    /// Wait for a command's outcome. Giving up on a command means giving up on the connection:
    /// left in the pipe it could still run later, after the user has been told that it failed
    /// and has sent the text again.
    async fn outcome<T>(&self, mut rx: oneshot::Receiver<Result<T, String>>) -> AppResult<T> {
        let start = Instant::now();
        loop {
            let quiet_since = (*lock(&self.last_rx)).max(start);
            let limit = (quiet_since + SILENCE_LIMIT).min(start + COMMAND_LIMIT);
            match tokio::time::timeout_at(limit, &mut rx).await {
                Ok(Ok(r)) => return r.map_err(AppError::Tmux),
                Ok(Err(_)) => return Err(AppError::Tmux(CLOSED.into())),
                Err(_) => {
                    let now = Instant::now();
                    let quiet_since = (*lock(&self.last_rx)).max(start);
                    if now >= quiet_since + SILENCE_LIMIT || now >= start + COMMAND_LIMIT {
                        self.dead.notify_one();
                        return Err(AppError::Tmux(format!(
                            "{NO_ANSWER}; check the terminal before sending this again"
                        )));
                    }
                }
            }
        }
    }

    async fn wait(
        &self,
        rx: oneshot::Receiver<Result<Vec<Reply>, String>>,
        expect: usize,
    ) -> AppResult<Vec<Reply>> {
        check_replies(Ok(self.outcome(rx).await?), expect).map_err(AppError::Tmux)
    }

    pub(crate) async fn exec(&self, line: String) -> AppResult<Vec<Reply>> {
        self.wait(self.submit_rx(line, 1), 1).await
    }

    /// Pipeline several commands (one line each) and wait for all of them.
    pub(crate) async fn exec_all(&self, lines: Vec<String>) -> AppResult<()> {
        let rxs: Vec<_> = lines.into_iter().map(|l| self.submit_rx(l, 1)).collect();
        let mut first_err = None;
        for rx in rxs {
            if let Err(e) = self.wait(rx, 1).await {
                first_err.get_or_insert(e);
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    pub(crate) fn kick_layout(&self) {
        let _ = self.layout_kick.send(());
    }

    fn on_output(&self, pane: String, data: Vec<u8>) {
        if data.is_empty() || !lock(&self.state).restored.contains(&pane) {
            return; // not restored yet: this output is part of the upcoming capture
        }
        emit(
            &self.sink,
            EV_OUTPUT,
            &OutputEvent {
                conn_id: self.conn_id.clone(),
                pane_id: pane,
                data_b64: b64(&data),
            },
        );
    }

    /// Snapshot windows/panes, emit EV_LAYOUT, then restore panes not restored yet in this attach.
    fn refresh_layout(self: &Arc<Self>) {
        let line = format!(
            "list-windows -F {} ; list-panes -s -F {}",
            protocol::quote(&protocol::windows_format()),
            protocol::quote(&protocol::panes_format())
        );
        let me = Arc::clone(self);
        self.submit(
            line,
            2,
            Box::new(move |r| {
                let Ok(rs) = check_replies(r, 2) else { return };
                let (session_name, windows) = protocol::build_layout(&rs[0].lines, &rs[1].lines);
                let panes: HashSet<String> = windows
                    .iter()
                    .flat_map(|w| w.panes.iter().map(|p| p.id.clone()))
                    .collect();
                if !session_name.is_empty() {
                    lock(&me.session).clone_from(&session_name);
                }
                let ev = LayoutEvent {
                    conn_id: me.conn_id.clone(),
                    session_name,
                    windows,
                };
                let value = serde_json::to_value(&ev).ok();
                let (todo, changed) = {
                    let mut st = lock(&me.state);
                    let changed = value.is_none() || st.last_layout != value;
                    st.last_layout = value.clone();
                    st.restored.retain(|p| panes.contains(p));
                    st.restoring.retain(|p| panes.contains(p));
                    let mut v: Vec<String> = panes
                        .iter()
                        .filter(|p| !st.restored.contains(*p) && !st.restoring.contains(*p))
                        .cloned()
                        .collect();
                    v.sort();
                    (v, changed)
                };
                if changed {
                    match value {
                        Some(v) => me.sink.emit(EV_LAYOUT, v),
                        None => emit(&me.sink, EV_LAYOUT, &ev),
                    }
                }
                for p in todo {
                    me.restore(p, None);
                }
            }),
        );
    }

    /// One line, three commands, executed atomically by tmux (no pane output in between):
    /// pane state (cursor, modes), visible screen (+ history), saved normal screen (if alternate).
    pub(crate) fn restore(
        self: &Arc<Self>,
        pane: String,
        notify: Option<oneshot::Sender<Result<(), String>>>,
    ) {
        let line = format!(
            "display -p -t {pane} {} ; capture-pane -p -e -N -t {pane} -S -{HISTORY_LINES} ; capture-pane -p -e -N -a -q -t {pane}",
            protocol::quote(&protocol::pane_state_format())
        );
        lock(&self.state).restoring.insert(pane.clone());
        let me = Arc::clone(self);
        self.submit(
            line,
            3,
            Box::new(move |r| {
                let result = check_replies(r, 3).and_then(|rs| {
                    let st = rs[0]
                        .lines
                        .first()
                        .and_then(|l| protocol::parse_pane_state(l))
                        .ok_or("tmux: bad pane state")?;
                    let data = protocol::restore_data(&st, &rs[1].lines, &rs[2].lines);
                    emit(
                        &me.sink,
                        EV_RESTORE,
                        &RestoreEvent {
                            conn_id: me.conn_id.clone(),
                            pane_id: pane.clone(),
                            data_b64: b64(&data),
                            cursor_x: st.cursor_x,
                            cursor_y: st.cursor_y,
                            alternate: st.alternate,
                        },
                    );
                    Ok(())
                });
                {
                    let mut s = lock(&me.state);
                    s.restoring.remove(&pane);
                    if result.is_ok() {
                        s.restored.insert(pane);
                    }
                }
                if let Some(n) = notify {
                    let _ = n.send(result);
                }
            }),
        );
    }
}

async fn debounce_task(sess: Arc<Session>, mut rx: mpsc::UnboundedReceiver<()>) {
    while rx.recv().await.is_some() {
        tokio::time::sleep(LAYOUT_DEBOUNCE).await;
        while rx.try_recv().is_ok() {}
        sess.refresh_layout();
    }
}

async fn stopped(rx: &mut watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

pub(crate) fn refresh_client_cmd(cols: u16, rows: u16) -> String {
    format!("refresh-client -C {cols}x{rows}")
}

/// Makes this client the one whose size the current window takes.
///
/// With `window-size latest` (tmux's default) and several clients on a window, only the latest
/// client's size counts. A terminal client becomes the latest by typing; a control client like
/// ours doesn't, so once anything else attached, our `refresh-client -C` changed nothing.
/// Selecting the window that is already current changes nothing else, and tmux (checked in the
/// sources of 3.2a to 3.6a) then marks the client as latest and recalculates the size, in that
/// order. `switch-client` does those two the other way round.
const CLAIM_SIZE_CMD: &str = "select-window";

struct Outcome {
    attached: bool,
    /// Attached for at least `HEALTHY`.
    healthy: bool,
    /// tmux itself ended this client with a bare `%exit` (tmux 3.6a: the session was killed,
    /// its last window closed, or the client was detached from elsewhere). Reconnecting would
    /// silently create a new session (`new-session -A`) or fight the detach, so the supervisor
    /// stops instead. `%exit <reason>` (e.g. "too far behind") still reconnects.
    tmux_exit: bool,
    message: String,
}

/// Run one ssh + `tmux -C` process until it exits or `stop` is set.
/// `create`: start the session if it isn't there.
async fn run_session(
    conn: &Arc<Conn>,
    target: &ConnTarget,
    create: bool,
    stop_rx: &mut watch::Receiver<bool>,
) -> Outcome {
    let fail = |m: String| Outcome {
        attached: false,
        healthy: false,
        tmux_exit: false,
        message: m,
    };
    if *stop_rx.borrow_and_update() {
        return fail("stopped".into());
    }
    let remote = {
        let name = lock(&conn.session);
        if create {
            protocol::attach_command(&name)
        } else {
            protocol::attach_existing_command(&name)
        }
    };
    // -T: never a pty, even with `RequestTTY force` in the user's config (a pty would echo our
    // commands back and turn LF into CRLF, breaking the control-mode stream).
    let mut cmd = match crate::ssh::build_command(target, &["-T"], &remote) {
        Ok(c) => c,
        Err(e) => return fail(e.to_string()),
    };
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return fail(format!("failed to start ssh: {e}")),
    };
    let (Some(stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.start_kill();
        return fail("failed to start ssh: no pipes".into());
    };

    let (jobs_tx, jobs_rx) = mpsc::unbounded_channel();
    let (kick_tx, kick_rx) = mpsc::unbounded_channel();
    let pending = Arc::new(Mutex::new(PendingQ::default()));
    let sess = Arc::new(Session {
        conn_id: conn.id.clone(),
        sink: conn.sink.clone(),
        jobs: jobs_tx,
        layout_kick: kick_tx,
        state: Mutex::new(SessState::default()),
        last_rx: Mutex::new(Instant::now()),
        dead: Notify::new(),
        session: conn.session.clone(),
    });
    let writer: JoinHandle<()> = tokio::spawn(writer_task(stdin, jobs_rx, pending.clone()));
    let debouncer: JoinHandle<()> = tokio::spawn(debounce_task(sess.clone(), kick_rx));
    let stderr_task: JoinHandle<Vec<u8>> = tokio::spawn(async move {
        let mut all = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = stderr.read(&mut buf).await {
            if n == 0 {
                break;
            }
            all.extend_from_slice(&buf[..n]);
            if all.len() > 16384 {
                all.drain(..all.len() - 8192);
            }
        }
        all
    });

    let mut reader = BufReader::new(stdout);
    let mut parser = Parser::new();
    let mut buf: Vec<u8> = Vec::new();
    let mut initial_done = false;
    let mut attached = false;
    let mut attached_at: Option<Instant> = None;
    let mut initial_error: Option<String> = None;
    let mut exit_reason: Option<String> = None;
    let mut stopping = false;
    let mut gave_up: Option<&str> = None;
    let attach_deadline = Instant::now() + ATTACH_LIMIT;
    let mut deadline = Instant::now();

    loop {
        // `read_until` is cancel-safe as long as `buf` is kept across iterations (it is).
        let n = tokio::select! {
            r = reader.read_until(b'\n', &mut buf) => r.unwrap_or(0),
            _ = stopped(stop_rx), if !stopping => {
                stopping = true;
                deadline = Instant::now() + DETACH_GRACE;
                if !attached {
                    break;
                }
                sess.submit("detach-client".into(), 1, Box::new(|_| {}));
                continue;
            }
            _ = tokio::time::sleep_until(deadline), if stopping => break,
            _ = sess.dead.notified() => {
                gave_up = Some(NO_ANSWER);
                break;
            }
            _ = tokio::time::sleep_until(attach_deadline), if !initial_done => {
                gave_up = Some("tmux didn't answer within a minute");
                break;
            }
        };
        if n == 0 {
            break; // EOF
        }
        *lock(&sess.last_rx) = Instant::now();
        let line = buf.strip_suffix(b"\n").unwrap_or(&buf);
        match parser.feed(line) {
            None => {}
            Some(Item::Reply(r)) => {
                if !initial_done {
                    // The first block is the reply to `new-session` itself, not to one of ours.
                    initial_done = true;
                    if r.ok {
                        attached = true;
                        attached_at = Some(Instant::now());
                        *lock(&conn.live) = Some(sess.clone());
                        conn.emit_state(ConnStatus::Connected, None);
                        if let Some((c, r)) = *lock(&conn.size) {
                            sess.submit(refresh_client_cmd(c, r), 1, Box::new(|_| {}));
                        }
                        sess.refresh_layout();
                    } else {
                        initial_error = Some(r.text());
                    }
                } else if r.flags != 0 {
                    complete_reply(&pending, r);
                }
                // flags 0 after attach: a hook's command (e.g. `set-hook after-new-window`), not ours.
            }
            Some(Item::Notify(n)) => match n {
                Notification::Output { pane, data }
                | Notification::ExtendedOutput { pane, data } => sess.on_output(pane, data),
                Notification::Exit { reason } => exit_reason = Some(reason.unwrap_or_default()),
                Notification::Pause { pane } if protocol::is_pane_id(&pane) => {
                    sess.submit(
                        format!("refresh-client -A '{pane}:continue'"),
                        1,
                        Box::new(|_| {}),
                    );
                }
                Notification::PasteBufferChanged { name }
                    if !name.starts_with(protocol::OWN_BUFFER_PREFIX) =>
                {
                    emit(
                        &conn.sink,
                        EV_BUFFER,
                        &BufferEvent {
                            conn_id: conn.id.clone(),
                            name,
                        },
                    );
                }
                n if n.affects_layout() => sess.kick_layout(),
                _ => {}
            },
        }
        buf.clear();
    }

    // Tear down: no new commands, fail what is in flight, stop helper tasks, reap ssh.
    {
        let mut live = lock(&conn.live);
        if live.as_ref().is_some_and(|s| Arc::ptr_eq(s, &sess)) {
            *live = None;
        }
    }
    if gave_up.is_some() {
        let _ = child.start_kill(); // at once: nothing still in the pipe may be delivered
    }
    fail_all(&pending);
    writer.abort();
    debouncer.abort();
    let status = match tokio::time::timeout(Duration::from_millis(1500), child.wait()).await {
        Ok(Ok(st)) => Some(st),
        _ => {
            let _ = child.start_kill();
            child.wait().await.ok()
        }
    };
    let err = match tokio::time::timeout(Duration::from_millis(500), stderr_task).await {
        Ok(Ok(v)) => String::from_utf8_lossy(&v).trim().to_string(),
        _ => String::new(),
    };
    let message = if let Some(e) = initial_error.filter(|e| !e.is_empty()) {
        e
    } else if let Some(m) = gave_up {
        m.to_string()
    } else if let Some(r) = exit_reason.as_deref() {
        // before stderr, which may only hold ssh warnings ("Permanently added ... to known hosts")
        if r.is_empty() {
            "the tmux session ended (closed or killed on the server) or was detached elsewhere"
                .to_string()
        } else {
            format!("tmux exited: {r}")
        }
    } else if !err.is_empty() {
        err
    } else if let Some(st) = status.filter(|_| !stopping) {
        format!("{CLOSED} (ssh {st})")
    } else {
        CLOSED.to_string()
    };
    let healthy = attached_at.is_some_and(|t| t.elapsed() >= HEALTHY);
    Outcome {
        attached,
        healthy,
        tmux_exit: attached && exit_reason.as_deref() == Some(""),
        message,
    }
}

// ---------- connection (survives reconnects) ----------

pub(crate) struct Conn {
    pub(crate) id: String,
    /// Name to attach to; follows a rename, so reconnecting doesn't create the old name anew.
    session: Arc<Mutex<String>>,
    /// Whether the first attach may create the session.
    create: bool,
    sink: Arc<dyn EventSink>,
    live: Mutex<Option<Arc<Session>>>,
    size: Mutex<Option<(u16, u16)>>,
    stop_tx: watch::Sender<bool>,
    done_tx: watch::Sender<bool>,
}

impl Conn {
    pub(crate) fn new(id: String, session: String, create: bool, sink: Arc<dyn EventSink>) -> Self {
        Self {
            id,
            session: Arc::new(Mutex::new(session)),
            create,
            sink,
            live: Mutex::new(None),
            size: Mutex::new(None),
            stop_tx: watch::channel(false).0,
            done_tx: watch::channel(false).0,
        }
    }

    fn emit_state(&self, status: ConnStatus, message: Option<String>) {
        emit(
            &self.sink,
            EV_STATE,
            &StateEvent {
                conn_id: self.id.clone(),
                status,
                message,
            },
        );
    }

    /// The attached session, or NotConnected while connecting/reconnecting.
    pub(crate) fn live(&self) -> AppResult<Arc<Session>> {
        lock(&self.live)
            .clone()
            .ok_or_else(|| AppError::NotConnected(format!("{} (not attached)", self.id)))
    }

    pub(crate) async fn exec_lines(&self, lines: Vec<String>) -> AppResult<()> {
        self.live()?.exec_all(lines).await
    }

    pub(crate) async fn send_bytes(&self, pane: &str, data: &[u8]) -> AppResult<()> {
        let s = self.live()?;
        s.exec_all(protocol::send_keys_commands(pane, data, SEND_KEYS_CHUNK))
            .await
    }

    /// Remembers the size (re-sent on every attach); applies it now if attached, and has the
    /// current window follow it even if another client attached or typed after us.
    pub(crate) async fn resize(&self, cols: u16, rows: u16) -> AppResult<()> {
        *lock(&self.size) = Some((cols, rows));
        match self.live() {
            Ok(s) => {
                s.exec(refresh_client_cmd(cols, rows)).await?;
                // Best effort: the size itself has been accepted.
                s.submit(CLAIM_SIZE_CMD.into(), 1, Box::new(|_| {}));
                Ok(())
            }
            Err(_) => Ok(()),
        }
    }

    pub(crate) async fn restore(&self, pane: &str) -> AppResult<()> {
        let s = self.live()?;
        let (tx, rx) = oneshot::channel();
        s.restore(pane.to_string(), Some(tx));
        s.outcome(rx).await
    }

    /// Ask the supervisor to detach and stop; wait until it has emitted `disconnected`.
    pub(crate) async fn stop(&self) {
        self.stop_tx.send_replace(true);
        let mut done = self.done_tx.subscribe();
        let _ = tokio::time::timeout(Duration::from_secs(5), done.wait_for(|v| *v)).await;
    }
}

/// Connection lifetime: attach, and re-attach with backoff (1, 2, 5, 10, 10 … s) after an
/// unexpected exit. A first attempt that never attaches ends in `error` (ssh's stderr as message).
pub(crate) async fn supervise(conn: Arc<Conn>, target: ConnTarget, conns: ConnMap) {
    let mut stop_rx = conn.stop_tx.subscribe();
    conn.emit_state(ConnStatus::Connecting, None);
    let mut ever_attached = false;
    let mut attempt = 0usize;
    let (status, message) = loop {
        let create = conn.create || ever_attached;
        let out = run_session(&conn, &target, create, &mut stop_rx).await;
        if *stop_rx.borrow_and_update() {
            break (ConnStatus::Disconnected, None);
        }
        if out.attached {
            ever_attached = true;
        }
        if out.healthy {
            attempt = 0; // a brief attach (flapping link) keeps backing off
        }
        if !ever_attached {
            break (ConnStatus::Error, Some(out.message));
        }
        if out.tmux_exit {
            break (ConnStatus::Disconnected, Some(out.message));
        }
        conn.emit_state(ConnStatus::Reconnecting, Some(out.message));
        let delay = BACKOFF[attempt.min(BACKOFF.len() - 1)];
        attempt += 1;
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = stopped(&mut stop_rx) => break (ConnStatus::Disconnected, None),
        }
    };
    lock(&conns).remove(&conn.id);
    conn.emit_state(status, message);
    conn.done_tx.send_replace(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(num: u64, ok: bool, body: &str) -> Reply {
        Reply {
            num,
            ok,
            flags: 1,
            lines: if body.is_empty() {
                vec![]
            } else {
                vec![body.as_bytes().to_vec()]
            },
        }
    }

    fn push(q: &Mutex<PendingQ>, expect: usize) -> oneshot::Receiver<Result<Vec<Reply>, String>> {
        let (tx, rx) = oneshot::channel();
        lock(q).q.push_back(Pending {
            expect,
            got: vec![],
            done: Box::new(move |r| {
                let _ = tx.send(r);
            }),
        });
        rx
    }

    #[test]
    fn queue_matches_in_order_with_groups_and_errors() {
        let q = Mutex::new(PendingQ::default());
        let mut a = push(&q, 1);
        let mut b = push(&q, 3); // group whose 2nd command fails -> 3rd never replies
        let mut c = push(&q, 2);
        complete_reply(&q, reply(1, true, "a"));
        assert_eq!(a.try_recv().unwrap().unwrap()[0].lines[0], b"a");
        complete_reply(&q, reply(2, true, "b1"));
        assert!(b.try_recv().is_err()); // still waiting
        complete_reply(&q, reply(3, false, "no alternate screen"));
        let rb = b.try_recv().unwrap();
        assert_eq!(check_replies(rb, 3).unwrap_err(), "no alternate screen");
        complete_reply(&q, reply(4, true, "c1"));
        complete_reply(&q, reply(5, true, "c2"));
        let rc = check_replies(c.try_recv().unwrap(), 2).unwrap();
        assert_eq!(rc.len(), 2);
        // a stray reply with nothing pending is ignored
        complete_reply(&q, reply(6, true, ""));
        assert!(lock(&q).q.is_empty());
    }

    #[test]
    fn fail_all_closes_queue() {
        let q = Mutex::new(PendingQ::default());
        let mut a = push(&q, 1);
        fail_all(&q);
        assert_eq!(a.try_recv().unwrap().unwrap_err(), CLOSED);
        assert!(lock(&q).closed);
        assert_eq!(
            check_replies(Ok(vec![]), 1).unwrap_err(),
            "tmux: missing reply"
        );
    }

    #[test]
    fn only_command_lines_are_sent() {
        assert!(is_command_line("display -p x"));
        for l in [
            "",
            "   ",
            "# comment",
            " display -p x",
            "a\nb",
            "send-keys x\r",
            "%begin",
        ] {
            assert!(!is_command_line(l), "{l:?}");
        }
    }

    #[test]
    fn refresh_client_syntax() {
        assert_eq!(refresh_client_cmd(100, 30), "refresh-client -C 100x30");
    }
}
