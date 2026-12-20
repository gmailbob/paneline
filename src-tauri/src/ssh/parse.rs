//! OWNER: agent "ssh". Pasted `ssh ...` command line -> ConnTarget, allowlisted flags only.
use crate::error::{AppError, AppResult};
use crate::types::ConnTarget;

/// `-o` keys Paneline passes through (canonical spelling).
const ALLOWED_OPTIONS: &[&str] = &[
    "Port",
    "User",
    "IdentityFile",
    "IdentitiesOnly",
    "ProxyJump",
    "ServerAliveInterval",
    "ServerAliveCountMax",
    "ConnectTimeout",
    "StrictHostKeyChecking",
    "UserKnownHostsFile",
    "HostKeyAlias",
    "AddKeysToAgent",
    "Compression",
    "IPQoS",
];

/// Flags accepted and dropped (they don't change where we connect).
const IGNORED_FLAGS: &[char] = &['t', 'T', 'A', 'v', '4', '6', 'C'];
/// Flags that take a value.
const VALUE_FLAGS: &[char] = &['p', 'i', 'l', 'J', 'o'];

/// Reject `-o` keys that are not on the allowlist (e.g. ProxyCommand, LocalCommand).
pub fn check_option(key: &str) -> AppResult<()> {
    canonical_option(key).map(|_| ())
}

fn canonical_option(key: &str) -> AppResult<&'static str> {
    ALLOWED_OPTIONS
        .iter()
        .find(|k| k.eq_ignore_ascii_case(key))
        .copied()
        .ok_or_else(|| AppError::Invalid(format!("ssh option not allowed: {key}")))
}

pub fn parse(cmdline: &str) -> AppResult<ConnTarget> {
    let aliases = crate::ssh::default_config_path()
        .and_then(|p| super::config::host_names(&p, p.parent()?).ok())
        .unwrap_or_default();
    parse_with_aliases(cmdline, &aliases)
}

/// `parse` with an explicit list of ~/.ssh/config aliases (injectable for tests).
pub fn parse_with_aliases(cmdline: &str, aliases: &[String]) -> AppResult<ConnTarget> {
    let words = shell_words::split(cmdline.trim())
        .map_err(|e| AppError::Invalid(format!("cannot parse command line: {e}")))?;
    let mut it = words.into_iter().peekable();
    if it.peek().is_some_and(|w| is_ssh_program(w)) {
        it.next();
    }

    let mut dest: Option<String> = None;
    let mut user = None;
    let mut port = None;
    let mut identity_file = None;
    let mut proxy_jump = None;
    let mut options: Vec<(String, String)> = vec![];
    let mut end_of_flags = false;

    while let Some(w) = it.next() {
        if !end_of_flags && w == "--" {
            end_of_flags = true;
            continue;
        }
        if end_of_flags || !w.starts_with('-') || w == "-" {
            if dest.is_some() {
                return Err(AppError::Invalid(format!(
                    "remote commands are not supported (got {w:?} after the host); Paneline runs tmux itself"
                )));
            }
            dest = Some(w);
            continue;
        }
        // Flag cluster, e.g. -vT, -p2222, -oUser=bob, -Ap 22.
        let body: Vec<char> = w[1..].chars().collect();
        let mut i = 0;
        while i < body.len() {
            let f = body[i];
            if IGNORED_FLAGS.contains(&f) {
                i += 1;
                continue;
            }
            if !VALUE_FLAGS.contains(&f) {
                return Err(AppError::Invalid(format!(
                    "ssh flag -{f} is not supported (allowed: -p -i -l -J -o; ignored: -t -T -A -v -4 -6 -C)"
                )));
            }
            let attached: String = body[i + 1..].iter().collect();
            let val = if !attached.is_empty() {
                attached
            } else {
                it.next()
                    .ok_or_else(|| AppError::Invalid(format!("ssh flag -{f} needs a value")))?
            };
            if val.is_empty() || val.starts_with('-') || val.contains(['\n', '\r', '\0']) {
                return Err(AppError::Invalid(format!("bad value for -{f}: {val:?}")));
            }
            match f {
                'p' => port = Some(parse_port(&val)?),
                'i' => identity_file = Some(val),
                'l' => user = Some(val),
                'J' => proxy_jump = Some(val),
                _ => options.push(parse_option(&val)?),
            }
            break; // a value flag consumes the rest of the cluster
        }
    }

    let dest = dest.ok_or_else(|| AppError::Invalid("no host given".into()))?;
    let (dest_user, host, dest_port) = split_destination(&dest)?;
    let had_user_at = dest_user.is_some();
    // As in OpenSSH: -l wins over user@host; -p wins over ssh://host:port.
    let user = user.or(dest_user);
    let port = port.or(dest_port);

    let only_host = !had_user_at
        && user.is_none()
        && port.is_none()
        && identity_file.is_none()
        && proxy_jump.is_none()
        && options.is_empty();
    if only_host && aliases.iter().any(|a| a == &host) {
        return Ok(ConnTarget::Alias { alias: host });
    }
    Ok(ConnTarget::Manual {
        host,
        user,
        port,
        identity_file,
        proxy_jump,
        options,
    })
}

fn is_ssh_program(w: &str) -> bool {
    let base = w.rsplit(['/', '\\']).next().unwrap_or(w);
    base == "ssh" || base.eq_ignore_ascii_case("ssh.exe")
}

fn parse_port(s: &str) -> AppResult<u16> {
    match s.parse::<u16>() {
        Ok(p) if p > 0 => Ok(p),
        _ => Err(AppError::Invalid(format!("bad port: {s:?}"))),
    }
}

/// `Key=Value` or `Key Value` (as ssh accepts) -> (canonical key, value).
fn parse_option(s: &str) -> AppResult<(String, String)> {
    let s = s.trim();
    let end = s
        .find(|c: char| c == '=' || c.is_whitespace())
        .unwrap_or(s.len());
    let key = &s[..end];
    let mut val = s[end..].trim_start();
    if let Some(v) = val.strip_prefix('=') {
        val = v.trim_start();
    }
    let key = canonical_option(key)?;
    if val.is_empty() {
        return Err(AppError::Invalid(format!("ssh option {key} needs a value")));
    }
    if key == "Port" {
        parse_port(val)?;
    }
    Ok((key.to_string(), val.to_string()))
}

/// `[user@]host` or `ssh://[user@]host[:port]` -> (user, host, port).
fn split_destination(d: &str) -> AppResult<(Option<String>, String, Option<u16>)> {
    let (rest, uri) = match d.strip_prefix("ssh://") {
        Some(r) => (r.trim_end_matches('/'), true),
        None => (d, false),
    };
    let (user, hostport) = match rest.rfind('@') {
        Some(i) => (Some(rest[..i].to_string()), &rest[i + 1..]),
        None => (None, rest),
    };
    let (host, port) = if uri {
        if let Some(h) = hostport.strip_prefix('[') {
            // [v6]:port
            let (h, tail) = h
                .split_once(']')
                .ok_or_else(|| AppError::Invalid(format!("bad host: {d:?}")))?;
            let port = match tail.strip_prefix(':') {
                Some(p) => Some(parse_port(p)?),
                None if tail.is_empty() => None,
                None => return Err(AppError::Invalid(format!("bad host: {d:?}"))),
            };
            (h.to_string(), port)
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), Some(parse_port(p)?)),
                None => (hostport.to_string(), None),
            }
        }
    } else {
        (hostport.to_string(), None)
    };
    if user.as_deref() == Some("") {
        return Err(AppError::Invalid(format!("empty user in {d:?}")));
    }
    if host.is_empty()
        || host.starts_with('-')
        || host.contains(|c: char| c.is_whitespace() || c.is_control())
    {
        return Err(AppError::Invalid(format!("bad host: {d:?}")));
    }
    Ok((user, host, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> AppResult<ConnTarget> {
        parse_with_aliases(s, &["myalias".to_string(), "c8gn".to_string()])
    }

    fn manual(host: &str) -> ConnTarget {
        ConnTarget::Manual {
            host: host.into(),
            user: None,
            port: None,
            identity_file: None,
            proxy_jump: None,
            options: vec![],
        }
    }

    fn err(s: &str) -> String {
        match p(s) {
            Err(AppError::Invalid(m)) => m,
            other => panic!("expected Invalid for {s:?}, got {other:?}"),
        }
    }

    #[test]
    fn full_command() {
        let t = p("ssh -p 2222 -i ~/.ssh/id_ed25519 -J jump@bastion -o ServerAliveInterval=30 bob@example.com").unwrap();
        assert_eq!(
            t,
            ConnTarget::Manual {
                host: "example.com".into(),
                user: Some("bob".into()),
                port: Some(2222),
                identity_file: Some("~/.ssh/id_ed25519".into()),
                proxy_jump: Some("jump@bastion".into()),
                options: vec![("ServerAliveInterval".into(), "30".into())],
            }
        );
    }

    #[test]
    fn attached_and_clustered_flags() {
        let t =
            p("-p2222 -lalice -oStrictHostKeyChecking=no -o 'connecttimeout 5' -vvvT -Ai key host")
                .unwrap();
        assert_eq!(
            t,
            ConnTarget::Manual {
                host: "host".into(),
                user: Some("alice".into()),
                port: Some(2222),
                identity_file: Some("key".into()),
                proxy_jump: None,
                options: vec![
                    ("StrictHostKeyChecking".into(), "no".into()),
                    ("ConnectTimeout".into(), "5".into()),
                ],
            }
        );
    }

    #[test]
    fn alias_detection() {
        assert_eq!(
            p("ssh myalias").unwrap(),
            ConnTarget::Alias {
                alias: "myalias".into()
            }
        );
        assert_eq!(
            p("ssh -t -v c8gn").unwrap(),
            ConnTarget::Alias {
                alias: "c8gn".into()
            }
        );
        assert_eq!(
            p("/usr/bin/ssh -- myalias").unwrap(),
            ConnTarget::Alias {
                alias: "myalias".into()
            }
        );
        assert_eq!(p("other").unwrap(), manual("other"));
        // Anything besides the host => Manual, even for an alias.
        assert!(matches!(
            p("ssh -p 22 myalias").unwrap(),
            ConnTarget::Manual { .. }
        ));
        assert!(matches!(
            p("ssh me@myalias").unwrap(),
            ConnTarget::Manual { .. }
        ));
    }

    #[test]
    fn user_precedence_and_uri() {
        let ConnTarget::Manual { user, host, .. } = p("ssh -l first second@h").unwrap() else {
            panic!()
        };
        assert_eq!((user.as_deref(), host.as_str()), (Some("first"), "h"));
        let ConnTarget::Manual { user, host, .. } = p("ssh a@b@h").unwrap() else {
            panic!()
        };
        assert_eq!((user.as_deref(), host.as_str()), (Some("a@b"), "h"));
        let ConnTarget::Manual {
            user, host, port, ..
        } = p("ssh ssh://u@h.example:2200").unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (user.as_deref(), host.as_str(), port),
            (Some("u"), "h.example", Some(2200))
        );
        let ConnTarget::Manual { host, port, .. } = p("ssh://[::1]:22").unwrap() else {
            panic!()
        };
        assert_eq!((host.as_str(), port), ("::1", Some(22)));
    }

    #[test]
    fn rejects_bad_input() {
        assert!(err("ssh host ls -la").contains("remote commands"));
        assert!(err("ssh host -- tmux attach").contains("remote commands"));
        assert!(err("ssh -o ProxyCommand='nc %h %p' host").contains("not allowed: ProxyCommand"));
        assert!(err("ssh -oLocalCommand=id host").contains("not allowed"));
        assert!(err("ssh -o PermitLocalCommand=yes host").contains("not allowed"));
        assert!(err("ssh -o KnownHostsCommand=x host").contains("not allowed"));
        assert!(err("ssh -o Match=all host").contains("not allowed"));
        assert!(err("ssh -L 8080:localhost:80 host").contains("-L is not supported"));
        assert!(err("ssh -F /tmp/cfg host").contains("-F"));
        assert!(err("ssh -vF cfg host").contains("-F"));
        assert!(err("ssh -p").contains("needs a value"));
        assert!(err("ssh -p 99999 host").contains("bad port"));
        assert!(err("ssh -p 0 host").contains("bad port"));
        assert!(err("ssh -o Port=abc host").contains("bad port"));
        assert!(err("ssh -o User host").contains("needs a value"));
        assert!(err("ssh -l -oProxyCommand=x host").contains("bad value"));
        assert!(err("ssh").contains("no host"));
        assert!(err("").contains("no host"));
        assert!(err("ssh @host").contains("empty user"));
        assert!(err("ssh 'unterminated").contains("cannot parse"));
    }

    #[test]
    fn check_option_allowlist() {
        assert!(check_option("IdentitiesOnly").is_ok());
        assert!(check_option("ipqos").is_ok());
        for k in [
            "ProxyCommand",
            "LocalCommand",
            "PermitLocalCommand",
            "KnownHostsCommand",
            "Match",
            "RemoteCommand",
            "",
        ] {
            assert!(check_option(k).is_err(), "{k} should be rejected");
        }
    }
}
