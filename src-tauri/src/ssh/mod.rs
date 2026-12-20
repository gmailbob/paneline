//! SSH: host discovery, manual-command parsing, saved connections, connection test,
//! and building the `ssh` process. Paneline ALWAYS runs the system `ssh` binary so
//! that "works in my terminal" == "works in the app".
//!
//! OWNER: agent "ssh". Public signatures below are the contract; keep them.
use crate::error::{AppError, AppResult};
use crate::types::{ConnTarget, HostDetails, HostEntry, SavedConnection, TestResult};
use std::path::{Path, PathBuf};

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
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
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
    let mut cmd = tokio::process::Command::new(ssh_program());
    cmd.args(base_options());
    cmd.args(extra);
    cmd.args(target_args(target)?);
    cmd.arg("--").arg(remote_command);
    cmd.kill_on_drop(true);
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
    let mut cmd = tokio::process::Command::new(ssh_program());
    cmd.arg("-G").args(target_args(target)?);
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true);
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

/// One non-interactive round trip: reachability, latency, OS, tmux & claude versions.
pub async fn test_connection(target: &ConnTarget) -> AppResult<TestResult> {
    // -T: never request a TTY, even if the user's config says RequestTTY.
    let mut cmd = build_command(target, &["-T"], probe::TEST_SCRIPT)?;
    cmd.stdin(std::process::Stdio::null());
    let start = std::time::Instant::now();
    let out = match tokio::time::timeout(probe::TEST_TIMEOUT, cmd.output()).await {
        Err(_) => {
            return Ok(TestResult {
                error: Some(format!(
                    "timed out after {} s",
                    probe::TEST_TIMEOUT.as_secs()
                )),
                ..Default::default()
            });
        }
        Ok(Err(e)) => {
            return Ok(TestResult {
                error: Some(format!("failed to run ssh: {e}")),
                ..Default::default()
            });
        }
        Ok(Ok(out)) => out,
    };
    let elapsed = start.elapsed().as_millis() as u64;
    if !out.status.success() {
        return Ok(TestResult {
            error: Some(probe::stderr_or_status(&out)),
            ..Default::default()
        });
    }
    Ok(probe::parse_markers(
        &String::from_utf8_lossy(&out.stdout),
        elapsed,
    ))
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
