//! One-off session management over a separate ssh round trip (not the control-mode
//! connection): list and kill tmux sessions on a host.
use super::protocol;
use crate::error::{AppError, AppResult};
use crate::ssh;
use crate::types::{ConnTarget, SessionInfo};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(20);

async fn run(target: &ConnTarget, body: &str) -> AppResult<std::process::Output> {
    let mut cmd = ssh::build_command(target, &["-T"], &protocol::remote_tmux(body))?;
    cmd.stdin(std::process::Stdio::null());
    match tokio::time::timeout(TIMEOUT, cmd.output()).await {
        Ok(r) => Ok(r?),
        Err(_) => Err(AppError::Ssh(format!(
            "timed out after {} s",
            TIMEOUT.as_secs()
        ))),
    }
}

fn stderr_text(out: &std::process::Output) -> String {
    let e = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if e.is_empty() {
        format!("exited with {}", out.status)
    } else {
        e
    }
}

/// All tmux sessions on the host; empty when no tmux server is running there.
pub async fn list(target: &ConnTarget) -> AppResult<Vec<SessionInfo>> {
    // "no server running" / "error connecting" mean no sessions; print a marker instead.
    let body = format!(
        "out=$(tmux -u list-sessions -F \"{}\" 2>&1) && printf \"%s\\n\" \"$out\" || \
case \"$out\" in *\"no server running\"*|*\"error connecting\"*) echo PL_NO_SERVER;; *) echo \"$out\" >&2; exit 1;; esac",
        protocol::sessions_format()
    );
    let out = run(target, &body).await?;
    if !out.status.success() {
        return Err(AppError::Tmux(stderr_text(&out)));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut v: Vec<SessionInfo> = text
        .lines()
        .filter_map(protocol::parse_session_line)
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.activity));
    Ok(v)
}

/// End one tmux session (exact name match).
pub async fn kill(target: &ConnTarget, name: &str) -> AppResult<()> {
    if !protocol::is_valid_session(name) {
        return Err(AppError::Invalid(format!("bad session name: {name:?}")));
    }
    // Quoted so a zsh login shell doesn't treat `=name` as a command lookup.
    let out = run(target, &format!("tmux kill-session -t \"={name}\"")).await?;
    if !out.status.success() {
        return Err(AppError::Tmux(stderr_text(&out)));
    }
    Ok(())
}
