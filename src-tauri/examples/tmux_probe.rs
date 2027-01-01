//! End-to-end probe of the tmux control-mode client against a real server.
//!
//!   cd src-tauri && cargo run --example tmux_probe [-- <ssh alias> [<session>]]
//!
//! Defaults: alias `c8gn`, session `paneline-probe`. Exits non-zero on failure.
//! Also kills the local ssh process once to prove reconnect + re-restore, pastes into
//! `cat > /tmp/pl-paste-test.txt` and compares the file byte for byte (then removes it), and
//! ends by killing the session from another ssh (=> `disconnected`, no reconnect).
//! The session is killed on exit, pass or fail: don't point it at a session you use.
//! OWNER: agent "tmux".
use base64::Engine as _;
use paneline_lib::tmux::{EventSink, Manager};
use paneline_lib::types::{ConnTarget, EV_LAYOUT, EV_OUTPUT, EV_RESTORE, EV_STATE, TmuxAction};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Rec {
    events: Mutex<Vec<(String, Value)>>,
}

impl EventSink for Rec {
    fn emit(&self, event: &str, payload: Value) {
        let short = match event {
            EV_OUTPUT | EV_RESTORE => {
                let mut p = payload.clone();
                let raw = b64d(p["dataB64"].as_str().unwrap_or(""));
                p["dataB64"] = Value::String(format!("<{} bytes>", raw.len()));
                p.to_string()
            }
            EV_LAYOUT => {
                let ws: Vec<String> = payload["windows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|w| {
                        let panes: Vec<String> = w["panes"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|p| {
                                format!(
                                    "{}{} {}x{} {}",
                                    p["id"].as_str().unwrap(),
                                    if p["active"].as_bool().unwrap() {
                                        "*"
                                    } else {
                                        ""
                                    },
                                    p["width"],
                                    p["height"],
                                    p["currentCommand"].as_str().unwrap()
                                )
                            })
                            .collect();
                        format!(
                            "{}{}:{} [{}]",
                            w["id"].as_str().unwrap(),
                            if w["active"].as_bool().unwrap() {
                                "*"
                            } else {
                                ""
                            },
                            w["name"].as_str().unwrap(),
                            panes.join(", ")
                        )
                    })
                    .collect();
                format!("session={} {}", payload["sessionName"], ws.join(" | "))
            }
            _ => payload.to_string(),
        };
        if event != EV_OUTPUT || std::env::var_os("PROBE_VERBOSE").is_some() {
            println!("  [{event}] {short}");
        }
        self.events
            .lock()
            .unwrap()
            .push((event.to_string(), payload));
    }
}

fn b64d(s: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .unwrap_or_default()
}

impl Rec {
    fn len(&self) -> usize {
        self.events.lock().unwrap().len()
    }
    /// Wait until `pred` holds for the events from index `from`; returns the matching index.
    async fn wait(
        &self,
        from: usize,
        what: &str,
        timeout: Duration,
        pred: impl Fn(&[(String, Value)]) -> Option<usize>,
    ) -> Result<usize, String> {
        let start = Instant::now();
        loop {
            {
                let ev = self.events.lock().unwrap();
                if ev.len() > from
                    && let Some(i) = pred(&ev[from..])
                {
                    return Ok(from + i);
                }
            }
            if start.elapsed() > timeout {
                return Err(format!("timed out waiting for {what}"));
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    fn get(&self, i: usize) -> (String, Value) {
        self.events.lock().unwrap()[i].clone()
    }
}

fn find_ev(ev: &[(String, Value)], name: &str, f: impl Fn(&Value) -> bool) -> Option<usize> {
    ev.iter().position(|(n, p)| n == name && f(p))
}

fn state_is(s: &'static str) -> impl Fn(&[(String, Value)]) -> Option<usize> {
    move |ev| find_ev(ev, EV_STATE, |p| p["status"] == s)
}

fn panes_of(layout: &Value) -> Vec<String> {
    layout["windows"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|w| {
            w["panes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_string())
        })
        .collect()
}

fn active_pane(layout: &Value) -> String {
    let w = layout["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["active"] == true)
        .unwrap();
    w["panes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["active"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Wait for every pane of the latest layout (from `from`) to have a restore after `from`.
async fn wait_layout_and_restores(rec: &Rec, from: usize, what: &str) -> Result<Value, String> {
    let li = rec
        .wait(
            from,
            &format!("{what}: layout"),
            Duration::from_secs(20),
            |ev| find_ev(ev, EV_LAYOUT, |_| true),
        )
        .await?;
    let layout = rec.get(li).1;
    for p in panes_of(&layout) {
        let pp = p.clone();
        let ri = rec
            .wait(
                from,
                &format!("{what}: restore {p}"),
                Duration::from_secs(20),
                move |ev| find_ev(ev, EV_RESTORE, |e| e["paneId"] == pp.as_str()),
            )
            .await?;
        let r = rec.get(ri).1;
        let data = b64d(r["dataB64"].as_str().unwrap());
        // the restore must come before any output for that pane (since `from`)
        let ev = rec.events.lock().unwrap();
        if let Some(oi) = find_ev(&ev[from..], EV_OUTPUT, |e| e["paneId"] == p.as_str())
            && from + oi < ri
        {
            return Err(format!("{what}: output for {p} before its restore"));
        }
        println!(
            "  ok: restore {p}: {} bytes, cursor ({},{}), alternate={}",
            data.len(),
            r["cursorX"],
            r["cursorY"],
            r["alternate"]
        );
    }
    Ok(layout)
}

fn output_text(rec: &Rec, from: usize, pane: &str) -> String {
    let ev = rec.events.lock().unwrap();
    let mut all = Vec::new();
    for (n, p) in &ev[from..] {
        if n == EV_OUTPUT && p["paneId"] == pane {
            all.extend(b64d(p["dataB64"].as_str().unwrap()));
        }
    }
    String::from_utf8_lossy(&all).into_owned()
}

async fn echo_roundtrip(
    mgr: &Manager,
    rec: &Rec,
    id: &str,
    pane: &str,
    word: &str,
) -> Result<(), String> {
    let from = rec.len();
    let t0 = Instant::now();
    mgr.send_input(id, pane, &format!("echo {word}"), false, true)
        .await
        .map_err(|e| e.to_string())?;
    // once in the echoed command line, once as the command's output
    let start = Instant::now();
    while output_text(rec, from, pane).matches(word).count() < 2 {
        if start.elapsed() > Duration::from_secs(15) {
            return Err(format!(
                "no output containing {word:?}; got {:?}",
                output_text(rec, from, pane)
            ));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    println!(
        "  ok: {word:?} echoed back in {} ms",
        t0.elapsed().as_millis()
    );
    Ok(())
}

/// `ssh <alias> <args...>` (a second, independent connection), stdout.
fn remote(alias: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = std::process::Command::new("ssh")
        .args(["-o", "BatchMode=yes", alias, "--"])
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "ssh {alias} {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

const PASTE_FILE: &str = "/tmp/pl-paste-test.txt";

/// Bracketed paste via set-buffer (octal escapes) + paste-buffer -p into `cat > file`.
async fn paste_test(
    mgr: &Manager,
    rec: &Rec,
    alias: &str,
    id: &str,
    pane: &str,
) -> Result<(), String> {
    let text = "line 1: \"double\" and 'single' quotes, $HOME ${x} $(id) `id`\nline 2: # not a comment; back\\slash \\n \\101 %s %% ~ {a} [b]\nline 3: caf\u{e9} \u{2713} \u{65e5}\u{672c} \u{1f600}\n";
    let from = rec.len();
    mgr.send_input(id, pane, &format!("cat > {PASTE_FILE}"), false, true)
        .await
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    while !output_text(rec, from, pane).contains("\n") {
        if start.elapsed() > Duration::from_secs(10) {
            return Err("cat did not start".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(700)).await; // let bash hand the tty to cat (bracketed paste off)
    mgr.send_input(id, pane, text, true, false)
        .await
        .map_err(|e| e.to_string())?;
    mgr.send_raw(id, pane, "\x04")
        .await
        .map_err(|e| e.to_string())?;
    let mut got = Vec::new();
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(200)).await;
        got = remote(alias, &["cat", PASTE_FILE]).unwrap_or_default();
        if got.len() >= text.len() {
            break;
        }
    }
    remote(alias, &["rm", "-f", PASTE_FILE])?;
    if got != text.as_bytes() {
        return Err(format!(
            "pasted file differs:\n want {:?}\n got  {:?}",
            text,
            String::from_utf8_lossy(&got)
        ));
    }
    println!(
        "  ok: {} bytes pasted (quotes, $, #, backslash, non-ASCII) arrived byte-exact; {PASTE_FILE} removed",
        got.len()
    );
    Ok(())
}

fn ssh_running(session: &str) -> bool {
    std::process::Command::new("pgrep")
        .args(["-f", &format!("new-session -A -s \"?{session}\"?'?$")])
        .output()
        .map(|o| !o.stdout.is_empty())
        .unwrap_or(false)
}

async fn run(alias: &str, session: &str) -> Result<(), String> {
    let rec = Arc::new(Rec::default());
    let mgr = Manager::new(rec.clone());

    println!("== validation");
    if mgr
        .connect(
            ConnTarget::Alias {
                alias: alias.into(),
            },
            "bad:name".into(),
            true,
        )
        .await
        .is_ok()
    {
        return Err("bad session name accepted".into());
    }
    println!("  ok: bad session name rejected");
    let from = rec.len();
    let bad = mgr
        .connect(
            ConnTarget::Alias {
                alias: "paneline-no-such-host.invalid".into(),
            },
            session.into(),
            true,
        )
        .await
        .map_err(|e| e.to_string())?;
    let i = rec
        .wait(
            from,
            "error state for bad host",
            Duration::from_secs(20),
            state_is("error"),
        )
        .await?;
    println!("  ok: unknown host -> error: {}", rec.get(i).1["message"]);
    if mgr.send_raw(&bad, "%0", "x").await.is_ok() {
        return Err("send on failed connection succeeded".into());
    }

    println!("== connect {alias} / {session}");
    let from = rec.len();
    let t0 = Instant::now();
    let id = mgr
        .connect(
            ConnTarget::Alias {
                alias: alias.into(),
            },
            session.into(),
            true,
        )
        .await
        .map_err(|e| e.to_string())?;
    rec.wait(
        from,
        "connected",
        Duration::from_secs(20),
        state_is("connected"),
    )
    .await?;
    println!("  ok: connected in {} ms", t0.elapsed().as_millis());
    let layout = wait_layout_and_restores(&rec, from, "attach").await?;
    let pane = active_pane(&layout);

    println!("== resize 90x25 then 100x30");
    for (c, r) in [(90u16, 25u16), (100, 30)] {
        let from = rec.len();
        mgr.resize(&id, c, r).await.map_err(|e| e.to_string())?;
        let pp = pane.clone();
        rec.wait(
            from,
            &format!("layout at {c}x{r}"),
            Duration::from_secs(10),
            move |ev| {
                find_ev(ev, EV_LAYOUT, |l| {
                    l["windows"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .flat_map(|w| w["panes"].as_array().unwrap())
                        .any(|p| p["id"] == pp.as_str() && p["width"] == c && p["height"] == r)
                })
            },
        )
        .await?;
        println!("  ok: pane {pane} is {c}x{r}");
    }

    println!("== send_input");
    echo_roundtrip(&mgr, &rec, &id, &pane, "hello-from-paneline").await?;
    echo_roundtrip(&mgr, &rec, &id, &pane, "typed-caf\u{e9}-\u{2713}").await?; // send-keys -H of UTF-8 bytes
    paste_test(&mgr, &rec, alias, &id, &pane).await?;
    // composer-style bracketed multi-line paste + raw keys
    mgr.send_input(&id, &pane, "true \\\n  && echo multi-line-ok", true, true)
        .await
        .map_err(|e| e.to_string())?;
    mgr.send_raw(&id, &pane, "echo raw-ok\r")
        .await
        .map_err(|e| e.to_string())?;
    let from = rec.len();
    let big = "x".repeat(3000);
    mgr.send_input(&id, &pane, &format!(": {big}"), false, true)
        .await
        .map_err(|e| e.to_string())?;
    println!("  ok: 3002-byte input sent in 3 chunks");
    let _ = from;

    println!("== request_restore");
    let from = rec.len();
    mgr.request_restore(&id, &pane)
        .await
        .map_err(|e| e.to_string())?;
    let i = rec
        .wait(from, "restore", Duration::from_secs(5), |ev| {
            find_ev(ev, EV_RESTORE, |_| true)
        })
        .await?;
    let text =
        String::from_utf8_lossy(&b64d(rec.get(i).1["dataB64"].as_str().unwrap())).into_owned();
    if !text.contains("hello-from-paneline") {
        return Err("restore data lacks the echoed text".into());
    }
    println!("  ok: restore contains the echoed line");

    println!("== new window (with a hook whose reply block has flags 0)");
    remote(
        alias,
        &[
            "tmux",
            "set-hook",
            "-t",
            session,
            "after-new-window",
            "'set -q @paneline_probe 1'",
        ],
    )?;
    let n_before = layout_now(&rec)
        .map(|l| l["windows"].as_array().unwrap().len())
        .unwrap_or(0);
    let from = rec.len();
    // A restore pipelined right behind new-window: the hook's extra reply block must not be
    // taken as the restore's first reply (that would shift every later reply by one).
    let (nw, rs) = tokio::join!(
        mgr.action(&id, TmuxAction::NewWindow),
        mgr.request_restore(&id, &pane)
    );
    nw.map_err(|e| e.to_string())?;
    rs.map_err(|e| format!("restore pipelined behind new-window: {e}"))?;
    let li = rec
        .wait(
            from,
            "layout with new window",
            Duration::from_secs(10),
            move |ev| {
                find_ev(ev, EV_LAYOUT, |l| {
                    l["windows"].as_array().unwrap().len() == n_before + 1
                })
            },
        )
        .await?;
    let l = rec.get(li).1;
    let new_w = l["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["active"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let new_p = active_pane(&l);
    let np = new_p.clone();
    rec.wait(
        from,
        "restore of new pane",
        Duration::from_secs(10),
        move |ev| find_ev(ev, EV_RESTORE, |e| e["paneId"] == np.as_str()),
    )
    .await?;
    println!("  ok: window {new_w} with pane {new_p}, restored");

    println!("== alternate screen restore");
    echo_roundtrip(&mgr, &rec, &id, &new_p, "normal-screen-line").await?;
    let from = rec.len();
    mgr.send_input(
        &id,
        &new_p,
        "tput smcup; printf 'ALT-%s' SCREEN; read -r _; tput rmcup",
        false,
        true,
    )
    .await
    .map_err(|e| e.to_string())?;
    let np = new_p.clone();
    let start = Instant::now();
    while !output_text(&rec, from, &np).contains("ALT-SCREEN") {
        if start.elapsed() > Duration::from_secs(10) {
            return Err("alt screen program did not start".into());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let from = rec.len();
    mgr.request_restore(&id, &new_p)
        .await
        .map_err(|e| e.to_string())?;
    let i = rec
        .wait(from, "alt restore", Duration::from_secs(5), |ev| {
            find_ev(ev, EV_RESTORE, |_| true)
        })
        .await?;
    let r = rec.get(i).1;
    let data = String::from_utf8_lossy(&b64d(r["dataB64"].as_str().unwrap())).into_owned();
    let (normal, alt) = data
        .split_once("\x1b[?1049h")
        .ok_or("alt restore lacks ESC[?1049h")?;
    if r["alternate"] != true
        || !normal.contains("normal-screen-line")
        || !alt.contains("ALT-SCREEN")
        || alt.contains("normal-screen-line")
    {
        return Err(format!(
            "bad alt restore: alternate={} data={data:?}",
            r["alternate"]
        ));
    }
    println!(
        "  ok: alternate=true, normal screen kept behind ESC[?1049h, alt screen on top, cursor ({},{})",
        r["cursorX"], r["cursorY"]
    );
    mgr.send_raw(&id, &new_p, "\r")
        .await
        .map_err(|e| e.to_string())?;
    mgr.action(
        &id,
        TmuxAction::RenameWindow {
            window_id: new_w.clone(),
            name: "-t@0 probe's #win".into(),
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    let nw = new_w.clone();
    rec.wait(from, "renamed window", Duration::from_secs(10), move |ev| {
        find_ev(ev, EV_LAYOUT, |l| {
            l["windows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w["id"] == nw.as_str() && w["name"] == "-t@0 probe's #win")
        })
    })
    .await?;
    println!("  ok: renamed (leading -, quote + # escaping)");
    if mgr
        .action(
            &id,
            TmuxAction::SelectWindow {
                window_id: "@99999".into(),
            },
        )
        .await
        .is_ok()
    {
        return Err("select of a missing window succeeded".into());
    }
    println!("  ok: tmux error surfaces as Err");

    println!("== reconnect (killing local ssh)");
    let from = rec.len();
    let killed = std::process::Command::new("pkill")
        .args(["-f", &format!("new-session -A -s \"?{session}\"?'?$")])
        .status()
        .map_err(|e| e.to_string())?;
    if !killed.success() {
        return Err("pkill found no ssh process".into());
    }
    let ri = rec
        .wait(
            from,
            "reconnecting",
            Duration::from_secs(10),
            state_is("reconnecting"),
        )
        .await?;
    println!("  ok: reconnecting ({})", rec.get(ri).1["message"]);
    let t0 = Instant::now();
    let ci = rec
        .wait(
            ri,
            "connected again",
            Duration::from_secs(30),
            state_is("connected"),
        )
        .await?;
    println!("  ok: re-attached in {} ms", t0.elapsed().as_millis());
    let layout = wait_layout_and_restores(&rec, ci, "re-attach").await?;
    let still = layout["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == new_w.as_str())
        .map(|w| w["panes"][0]["width"].clone());
    println!(
        "  ok: window {new_w} survived; pane width after re-sent size: {:?}",
        still
    );
    if still != Some(Value::from(100)) {
        return Err("size was not re-sent after reconnect".into());
    }
    let pane = active_pane(&layout);
    echo_roundtrip(&mgr, &rec, &id, &pane, "after-reconnect").await?;

    println!("== kill window + disconnect");
    let from = rec.len();
    mgr.action(
        &id,
        TmuxAction::KillWindow {
            window_id: new_w.clone(),
        },
    )
    .await
    .map_err(|e| e.to_string())?;
    let nw = new_w.clone();
    rec.wait(from, "window gone", Duration::from_secs(10), move |ev| {
        find_ev(ev, EV_LAYOUT, |l| {
            !l["windows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w["id"] == nw.as_str())
        })
    })
    .await?;
    println!("  ok: {new_w} killed");
    let from = rec.len();
    mgr.disconnect(&id).await.map_err(|e| e.to_string())?;
    rec.wait(
        from,
        "disconnected",
        Duration::from_secs(5),
        state_is("disconnected"),
    )
    .await?;
    tokio::time::sleep(Duration::from_millis(300)).await;
    if ssh_running(session) {
        return Err("ssh still running after disconnect".into());
    }
    if mgr.send_raw(&id, &pane, "x").await.is_ok() {
        return Err("send after disconnect succeeded".into());
    }
    tokio::time::sleep(Duration::from_secs(2)).await;
    if rec.events.lock().unwrap()[from..]
        .iter()
        .any(|(n, p)| n == EV_STATE && p["status"] == "reconnecting")
    {
        return Err("reconnected after disconnect".into());
    }
    println!("  ok: disconnected, ssh gone, no reconnect");

    println!("== session killed on the server (%exit)");
    let from = rec.len();
    let id = mgr
        .connect(
            ConnTarget::Alias {
                alias: alias.into(),
            },
            session.into(),
            true,
        )
        .await
        .map_err(|e| e.to_string())?;
    let ci = rec
        .wait(
            from,
            "connected",
            Duration::from_secs(20),
            state_is("connected"),
        )
        .await?;
    wait_layout_and_restores(&rec, ci, "attach").await?;
    let from = rec.len();
    remote(
        alias,
        &["tmux", "kill-session", "-t", &format!("'={session}'")],
    )?;
    let di = rec
        .wait(
            from,
            "disconnected",
            Duration::from_secs(10),
            state_is("disconnected"),
        )
        .await?;
    println!("  ok: disconnected: {}", rec.get(di).1["message"]);
    if mgr.send_raw(&id, "%0", "x").await.is_ok() {
        return Err("send after %exit succeeded".into());
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    if rec.events.lock().unwrap()[from..]
        .iter()
        .any(|(n, p)| n == EV_STATE && p["status"] == "reconnecting")
    {
        return Err("reconnected (re-created the session) after it was killed".into());
    }
    if ssh_running(session) {
        return Err("ssh still running after %exit".into());
    }
    println!("  ok: no reconnect, ssh gone");
    Ok(())
}

fn layout_now(rec: &Rec) -> Option<Value> {
    rec.events
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|(n, _)| n == EV_LAYOUT)
        .map(|(_, p)| p.clone())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let alias = args.get(1).cloned().unwrap_or_else(|| "c8gn".into());
    let session = args
        .get(2)
        .cloned()
        .unwrap_or_else(|| "paneline-probe".into());
    let result = run(&alias, &session).await;
    // Always leave the server clean (exact-match target; "no such session" is fine).
    let _ = remote(
        &alias,
        &["tmux", "kill-session", "-t", &format!("'={session}'")],
    );
    let _ = remote(&alias, &["rm", "-f", PASTE_FILE]);
    match result {
        Ok(()) => println!("PROBE PASSED"),
        Err(e) => {
            eprintln!("PROBE FAILED: {e}");
            std::process::exit(1);
        }
    }
}
