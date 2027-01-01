//! SSH: host discovery, manual-command parsing, saved connections, connection test,
//! and building the `ssh` process. Paneline ALWAYS runs the system `ssh` binary so
//! that "works in my terminal" == "works in the app".
//!
//! OWNER: agent "ssh". Public signatures below are the contract; keep them.
use crate::error::{AppError, AppResult};
use crate::types::{ConnTarget, HostDetails, HostEntry, SavedConnection, TestResult};
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub mod config; // ~/.ssh/config host listing (+Include)
pub mod parse; // "ssh -p 22 -i k user@host" -> ConnTarget (allowlisted flags)
mod probe;
pub mod store; // saved connections JSON // `ssh -G` output parsing + test_connection script/markers

/// Path to the `ssh` executable (Windows: System32\OpenSSH\ssh.exe if present, else PATH).
pub fn ssh_program() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(win) = std::env::var_os("WINDIR") {
            let p = PathBuf::from(win)
                .join("System32")
                .join("OpenSSH")
                .join("ssh.exe");
            if p.exists() {
                return p;
            }
        }
        return PathBuf::from("ssh.exe");
    }
    #[cfg(not(windows))]
    PathBuf::from("ssh")
}

/// Options Paneline adds to every ssh invocation. They must not change *whether* a
/// host is reachable compared to the user's terminal (no auth/host-key changes).
pub fn base_options() -> Vec<String> {
    [
        "-o",
        "BatchMode=yes",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        // Ours is the command that runs, whatever the config has for interactive logins.
        "-o",
        "RemoteCommand=none",
        // An existing shared connection is still used, but ours never becomes one that the
        // user's terminals depend on: disconnecting would cut them off.
        "-o",
        "ControlMaster=no",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Extra arguments for short one-off calls (test, session list): no TTY, even if the config says
/// RequestTTY, and none of its port forwardings, which would clash with a connection that is open.
pub const ONE_OFF: &[&str] = &["-T", "-o", "ClearAllForwardings=yes"];

/// PATH for ssh. An app started from the Dock has only the system directories, so a
/// `ProxyCommand` or `Match exec` in the user's config wouldn't find tools that work in their
/// terminal. Appended, so nothing that is found today changes.
fn tool_path() -> std::ffi::OsString {
    let mut dirs: Vec<PathBuf> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let home = dirs::home_dir().unwrap_or_default();
    for d in [
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        home.join(".local/bin"),
        home.join(".toolbox/bin"),
    ] {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    std::env::join_paths(dirs).unwrap_or_else(|_| std::env::var_os("PATH").unwrap_or_default())
}

fn ssh_command() -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new(ssh_program());
    #[cfg(not(windows))]
    cmd.env("PATH", tool_path());
    cmd.kill_on_drop(true);
    cmd
}

/// Destination arguments for a target, i.e. everything after `ssh <base_options>`
/// and before `--`. Alias -> [alias]; Manual -> [-l user, -p port, -i id, -J jump, -o k=v..., host].
pub fn target_args(target: &ConnTarget) -> AppResult<Vec<String>> {
    // Targets also arrive straight from the UI / connections.json (not only via `parse`), so
    // every value is checked here: no control characters (newlines would start a new
    // ssh_config line inside `-o`), no whitespace in host names.
    let bad = |s: &str| s.chars().any(char::is_control);
    let bad_host =
        |h: &str| h.is_empty() || h.starts_with('-') || bad(h) || h.contains(char::is_whitespace);
    match target {
        ConnTarget::Alias { alias } => {
            if bad_host(alias) {
                return Err(AppError::Invalid(format!("bad host alias: {alias:?}")));
            }
            Ok(vec![alias.clone()])
        }
        ConnTarget::Manual {
            host,
            user,
            port,
            identity_file,
            proxy_jump,
            options,
        } => {
            if bad_host(host) {
                return Err(AppError::Invalid(format!("bad host: {host:?}")));
            }
            let values = [
                user.as_deref(),
                identity_file.as_deref(),
                proxy_jump.as_deref(),
            ];
            if let Some(v) = values
                .into_iter()
                .flatten()
                .chain(options.iter().map(|(_, v)| v.as_str()))
                .find(|v| bad(v))
            {
                return Err(AppError::Invalid(format!(
                    "control character in ssh argument: {v:?}"
                )));
            }
            let mut a = Vec::new();
            if let Some(u) = user {
                a.push("-l".into());
                a.push(u.clone());
            }
            if let Some(p) = port {
                a.push("-p".into());
                a.push(p.to_string());
            }
            if let Some(i) = identity_file {
                a.push("-i".into());
                a.push(expand_tilde(i));
            }
            if let Some(j) = proxy_jump {
                a.push("-J".into());
                a.push(j.clone());
            }
            for (k, v) in options {
                parse::check_option(k)?;
                a.push("-o".into());
                a.push(format!("{k}={v}"));
            }
            a.push(host.clone());
            Ok(a)
        }
    }
}

/// `ssh <base_options> [extra] <target_args> -- <remote_command>` as a tokio Command.
/// stdin/stdout/stderr are NOT configured here; the caller decides.
pub fn build_command(
    target: &ConnTarget,
    extra: &[&str],
    remote_command: &str,
) -> AppResult<tokio::process::Command> {
    let mut cmd = ssh_command();
    cmd.args(base_options());
    cmd.args(extra);
    cmd.args(target_args(target)?);
    cmd.arg("--").arg(remote_command);
    Ok(cmd)
}

pub fn expand_tilde(p: &str) -> String {
    if let (Some(rest), Some(h)) = (p.strip_prefix("~/"), dirs::home_dir()) {
        return h.join(rest).to_string_lossy().into_owned();
    }
    p.to_string()
}

/// Default ssh config path (~/.ssh/config, %USERPROFILE%\.ssh\config on Windows).
pub fn default_config_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".ssh").join("config"))
}

/// Hosts from ~/.ssh/config (non-wildcard `Host` names, following `Include`).
pub fn list_config_hosts(config_path: &Path) -> AppResult<Vec<HostEntry>> {
    config::list_hosts(config_path)
}

/// Effective settings via `ssh -G <target_args>` (OpenSSH does all config resolution).
pub async fn resolve(target: &ConnTarget) -> AppResult<HostDetails> {
    let mut cmd = ssh_command();
    cmd.arg("-G").args(target_args(target)?);
    cmd.stdin(Stdio::null());
    let out = tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output())
        .await
        .map_err(|_| AppError::Ssh("ssh -G timed out".into()))??;
    if !out.status.success() {
        return Err(AppError::Ssh(probe::stderr_or_status(&out)));
    }
    let mut d = probe::parse_dump_g(&String::from_utf8_lossy(&out.stdout))?;
    // `ssh -G` also lists OpenSSH's default candidates (id_rsa, id_ecdsa_sk, ...) whether
    // or not they exist; show only the files ssh can actually use.
    d.identity_files.retain(|f| Path::new(f).is_file());
    Ok(d)
}

/// Parse a pasted ssh command line into a target (allowlisted flags only).
pub fn parse_ssh_command(cmdline: &str) -> AppResult<ConnTarget> {
    parse::parse(cmdline)
}

/// One short connection: reachability, latency, OS, tmux and agent versions.
///
/// Latency is the round trip once connected: the probe answers `PL_PONG` to a line we send after
/// its `PL_OK`. Whatever arrived before the time limit counts, so a tool that hangs on the host
/// doesn't turn a working connection into a failed one.
pub async fn test_connection(target: &ConnTarget) -> AppResult<TestResult> {
    use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _, BufReader};
    let failed = |error: String| {
        Ok(TestResult {
            error: Some(error),
            ..Default::default()
        })
    };
    let mut cmd = build_command(target, ONE_OFF, probe::TEST_SCRIPT)?;
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return failed(format!("failed to run ssh: {e}")),
    };
    let (Some(mut stdin), Some(stdout), Some(mut stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return failed("failed to run ssh: no pipes".into());
    };
    let err_task = tokio::spawn(async move {
        let mut v = Vec::new();
        let _ = stderr.read_to_end(&mut v).await;
        v
    });
    let mut text = String::new();
    let mut latency = None;
    let probe = async {
        let mut reader = BufReader::new(stdout);
        let mut line = Vec::new();
        let mut asked = None;
        while reader.read_until(b'\n', &mut line).await.unwrap_or(0) > 0 {
            match line.trim_ascii_end() {
                b"PL_OK" => {
                    asked = Some(std::time::Instant::now());
                    let _ = stdin.write_all(b"\n").await;
                    let _ = stdin.flush().await;
                }
                b"PL_PONG" => latency = asked.map(|t| t.elapsed().as_millis() as u64),
                _ => {}
            }
            text.push_str(&String::from_utf8_lossy(&line));
            line.clear();
        }
        child.wait().await
    };
    let status = tokio::time::timeout(probe::TEST_TIMEOUT, probe).await;
    let parsed = probe::parse_markers(&text, latency);
    match status {
        _ if parsed.ok => Ok(parsed),
        Err(_) => failed(format!(
            "timed out after {} s",
            probe::TEST_TIMEOUT.as_secs()
        )),
        Ok(Ok(st)) if st.success() => Ok(parsed),
        Ok(st) => {
            let err = err_task.await.unwrap_or_default();
            let err = String::from_utf8_lossy(&err).trim().to_string();
            failed(match (err.is_empty(), st) {
                (false, _) => err,
                (true, Ok(st)) => format!("ssh exited with {st}"),
                (true, Err(e)) => format!("ssh: {e}"),
            })
        }
    }
}

pub use store::Store;
pub type Saved = SavedConnection;

#[cfg(test)]
mod tests {
    use super::*;

    fn manual(host: &str, user: Option<&str>, options: Vec<(&str, &str)>) -> ConnTarget {
        ConnTarget::Manual {
            host: host.into(),
            user: user.map(Into::into),
            port: None,
            identity_file: None,
            proxy_jump: None,
            options: options
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
        }
    }

    #[test]
    fn target_args_validates_every_value() {
        assert_eq!(
            target_args(&manual("h", Some("bob"), vec![("Port", "22")])).unwrap(),
            ["-l", "bob", "-o", "Port=22", "h"]
        );
        assert!(
            target_args(&manual(
                "h",
                None,
                vec![("User", "x\nProxyCommand=touch /tmp/x")]
            ))
            .is_err()
        );
        assert!(target_args(&manual("h", Some("a\rb"), vec![])).is_err());
        assert!(target_args(&manual("h", None, vec![("ProxyCommand", "x")])).is_err());
        assert!(target_args(&manual("h x", None, vec![])).is_err());
        assert!(target_args(&manual("-oProxyCommand=x", None, vec![])).is_err());
        assert!(
            target_args(&ConnTarget::Alias {
                alias: "c8gn".into()
            })
            .is_ok()
        );
        assert!(
            target_args(&ConnTarget::Alias {
                alias: "a\nb".into()
            })
            .is_err()
        );
        assert!(target_args(&ConnTarget::Alias { alias: "".into() }).is_err());
    }
}
