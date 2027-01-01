//! OWNER: agent "ssh". Helpers for `resolve` (`ssh -G` output) and `test_connection`.
use crate::error::{AppError, AppResult};
use crate::types::{HostDetails, TestResult};
use std::time::Duration;

pub const TEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Remote probe. Wrapped in `sh -c '...'` so it is POSIX sh whatever the login shell
/// (bash/zsh/fish/csh), on one line (csh rejects newlines inside quotes), and with no
/// single quotes or `!` inside. One `PL_*=` marker per fact; absent facts print nothing.
pub const TEST_SCRIPT: &str = concat!(
    "sh -c '",
    // Same PATH order as the attach command, plus Builder Toolbox (added only by interactive rc files).
    "PATH=\"$HOME/.local/bin:$HOME/.toolbox/bin:$PATH:/opt/homebrew/bin:/usr/local/bin\"; ",
    // A leading newline ends anything the shell's startup files printed without one. Then one
    // round trip to time: the app sends a line when it sees PL_OK.
    "echo; echo PL_OK; read -r x; echo PL_PONG; ",
    // Where there is `timeout`, a tool that hangs costs a few seconds, not the whole test.
    "t=; command -v timeout >/dev/null 2>&1 && t=\"timeout 5\"; ",
    "echo \"PL_OS=$(uname -sm 2>/dev/null)\"; ",
    "if [ -r /etc/os-release ]; then v=$(sed -n \"s/^PRETTY_NAME=//p\" /etc/os-release 2>/dev/null | head -n 1); ",
    "[ -n \"$v\" ] && echo \"PL_PRETTY=$v\"; fi; ",
    "v=$(sw_vers -productVersion 2>/dev/null) && [ -n \"$v\" ] && echo \"PL_MACOS=$v\"; ",
    "v=$(tmux -V 2>/dev/null) && [ -n \"$v\" ] && echo \"PL_TMUX=$v\"; ",
    "c=$(command -v claude 2>/dev/null); ",
    "for f in \"$HOME/.claude/local/claude\"; do [ -z \"$c\" ] && [ -x \"$f\" ] && c=$f; done; ",
    "x=$(command -v codex 2>/dev/null); ",
    "for f in \"$HOME/.npm-global/bin/codex\"; do [ -z \"$x\" ] && [ -x \"$f\" ] && x=$f; done; ",
    // Last resort: ask the user's interactive shell (its rc files may add other dirs to PATH).
    // That can take seconds, so it isn't done for the sake of Codex alone.
    "if [ -z \"$c\" ] && [ -n \"$SHELL\" ] && command -v timeout >/dev/null 2>&1; then ",
    "for f in $(timeout 5 \"$SHELL\" -ic \"command -v claude; command -v codex\" </dev/null 2>/dev/null); do ",
    "case \"$f\" in /*/claude) c=$f ;; /*/codex) [ -z \"$x\" ] && x=$f ;; esac; done; fi; ",
    // With the tool's own directory on PATH: an npm-installed one needs the `node` beside it.
    "[ -n \"$c\" ] && v=$(PATH=\"${c%/*}:$PATH\" $t \"$c\" --version </dev/null 2>/dev/null | head -n 1) && [ -n \"$v\" ] && echo \"PL_CLAUDE=$v\"; ",
    "[ -n \"$x\" ] && v=$(PATH=\"${x%/*}:$PATH\" $t \"$x\" --version </dev/null 2>/dev/null | head -n 1) && [ -n \"$v\" ] && echo \"PL_CODEX=$v\"; ",
    "exit 0'",
);

/// ssh's stderr verbatim (trimmed), or the exit status if stderr is empty.
pub fn stderr_or_status(out: &std::process::Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
    if err.is_empty() {
        format!("ssh exited with {}", out.status)
    } else {
        err
    }
}

/// Parse `ssh -G` output (lowercase `key value` lines).
pub fn parse_dump_g(text: &str) -> AppResult<HostDetails> {
    let mut d = HostDetails {
        port: 22,
        ..Default::default()
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let (k, v) = line.split_once(' ').unwrap_or((line, ""));
        let v = v.trim();
        match k {
            "hostname" => d.hostname = v.to_string(),
            "user" => d.user = v.to_string(),
            "port" => {
                d.port = v
                    .parse()
                    .map_err(|_| AppError::Ssh(format!("ssh -G: bad port {v:?}")))?
            }
            "identityfile" if !v.is_empty() => {
                // ssh lists a key once per spelling: "~/.ssh/a" and "/Users/me/.ssh/a".
                let f = super::expand_tilde(v);
                if !d.identity_files.contains(&f) {
                    d.identity_files.push(f);
                }
            }
            "proxyjump" => d.proxy_jump = (!v.is_empty() && v != "none").then(|| v.to_string()),
            _ => {}
        }
    }
    if d.hostname.is_empty() {
        return Err(AppError::Ssh("ssh -G printed no hostname".into()));
    }
    Ok(d)
}

/// The number in `<tool> --version` output, which comes as "2.0.1 (Claude Code)",
/// "claude 2.1.358.2171 (ASBX Claude Code, channel stable)" or "codex-cli 0.46.0". Output without
/// a number is kept as it is.
fn bare_version(s: String) -> String {
    s.split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_string)
        .unwrap_or(s)
}

/// Turn the probe's stdout into a TestResult (ok only if the PL_OK marker came back).
pub fn parse_markers(stdout: &str, latency_ms: Option<u64>) -> TestResult {
    let (mut ok, mut uname, mut pretty, mut macos) = (false, None, None, None);
    let (mut tmux, mut claude, mut codex) = (None, None, None);
    for line in stdout.lines() {
        let line = line.trim_end_matches('\r');
        if line == "PL_OK" {
            ok = true;
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        let v = Some(v.to_string());
        match k {
            "PL_OS" => uname = v,
            "PL_PRETTY" => {
                pretty = v.map(|s| s.trim_matches(|c| c == '"' || c == '\'').to_string())
            }
            "PL_MACOS" => macos = v.map(|s| format!("macOS {s}")),
            "PL_TMUX" => tmux = v.map(|s| s.strip_prefix("tmux ").unwrap_or(&s).to_string()),
            "PL_CLAUDE" => claude = v.map(bare_version),
            "PL_CODEX" => codex = v.map(bare_version),
            _ => {}
        }
    }
    if !ok {
        return TestResult {
            error: Some(
                "connected, but the remote shell did not run the probe (no PL_OK marker)".into(),
            ),
            ..Default::default()
        };
    }
    let os = match (pretty.or(macos), uname) {
        (Some(p), Some(u)) => Some(format!("{p} ({u})")),
        (p, u) => p.or(u),
    };
    TestResult {
        ok: true,
        latency_ms,
        os,
        tmux_version: tmux,
        claude_version: claude,
        codex_version: codex,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ConnTarget;

    #[test]
    fn dump_g() {
        let d = parse_dump_g("user ec2-user\nhostname h.example\nport 2200\nidentityfile ~/.ssh/a\nidentityfile /abs/b\nidentityfile /abs/b\nproxyjump none\n").unwrap();
        assert_eq!(
            (d.hostname.as_str(), d.user.as_str(), d.port),
            ("h.example", "ec2-user", 2200)
        );
        assert_eq!(d.identity_files.len(), 2);
        assert!(!d.identity_files[0].starts_with('~'));
        assert_eq!(d.identity_files[1], "/abs/b");
        assert_eq!(d.proxy_jump, None);
        let d = parse_dump_g("hostname x\nproxyjump j1,j2\n").unwrap();
        assert_eq!((d.port, d.proxy_jump.as_deref()), (22, Some("j1,j2")));
        assert!(parse_dump_g("user x\n").is_err());
    }

    #[test]
    fn markers() {
        let r = parse_markers(
            "banner\r\nPL_OK\r\nPL_OS=Linux aarch64\nPL_PRETTY=\"Amazon Linux 2023\"\nPL_TMUX=tmux 3.6a\nPL_CLAUDE=2.0.1 (Claude Code)\nPL_CODEX=codex-cli 0.46.0\n",
            Some(42),
        );
        assert!(r.ok);
        assert_eq!(r.latency_ms, Some(42));
        assert_eq!(r.os.as_deref(), Some("Amazon Linux 2023 (Linux aarch64)"));
        assert_eq!(r.tmux_version.as_deref(), Some("3.6a"));
        assert_eq!(r.claude_version.as_deref(), Some("2.0.1"));
        assert_eq!(r.codex_version.as_deref(), Some("0.46.0"));

        let r = parse_markers("PL_OK\nPL_OS=Darwin arm64\nPL_MACOS=15.1\n", None);
        assert_eq!(r.os.as_deref(), Some("macOS 15.1 (Darwin arm64)"));
        assert_eq!((r.tmux_version, r.claude_version), (None, None));
        assert_eq!(r.codex_version, None);
        let v = bare_version("claude 2.1.358.2171 (ASBX Claude Code, channel stable)".into());
        assert_eq!(v, "2.1.358.2171");
        assert_eq!(bare_version("unknown".into()), "unknown");

        let r = parse_markers("hello\n", Some(1));
        assert!(!r.ok && r.error.is_some() && r.latency_ms.is_none());
    }

    #[test]
    fn script_is_safe_for_any_login_shell() {
        let inner = TEST_SCRIPT
            .strip_prefix("sh -c '")
            .unwrap()
            .strip_suffix('\'')
            .unwrap();
        assert!(!inner.contains(['\'', '\n', '!']));
    }

    #[test]
    fn script_runs_locally_under_sh() {
        // The probe itself, without ssh: proves it is valid POSIX sh and prints PL_OK.
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(TEST_SCRIPT)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        assert!(out.status.success());
        let r = parse_markers(&String::from_utf8_lossy(&out.stdout), None);
        assert!(r.ok && r.os.is_some(), "{r:?}");
    }

    /// Live, read-only: `cargo test --lib ssh::probe::tests::live_c8gn -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_c8gn() {
        let cfg = crate::ssh::default_config_path().unwrap();
        let names: Vec<String> = crate::ssh::list_config_hosts(&cfg)
            .unwrap()
            .into_iter()
            .map(|h| h.name)
            .collect();
        println!("config hosts: {names:?}");
        println!(
            "parse(\"ssh c8gn\"): {:?}",
            crate::ssh::parse_ssh_command("ssh c8gn")
        );
        let t = ConnTarget::Alias {
            alias: "c8gn".into(),
        };
        println!("resolve: {:#?}", crate::ssh::resolve(&t).await);
        println!(
            "test_connection: {:#?}",
            crate::ssh::test_connection(&t).await
        );
        let bad = ConnTarget::Manual {
            host: "nonexistent.invalid".into(),
            user: None,
            port: None,
            identity_file: None,
            proxy_jump: None,
            options: vec![],
        };
        println!(
            "test_connection(bad): {:#?}",
            crate::ssh::test_connection(&bad).await
        );
    }
}
