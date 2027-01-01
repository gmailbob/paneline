//! OWNER: agent "ssh". `Host` names from an ssh_config file and its `Include`s.
use crate::error::AppResult;
use crate::types::{ConnTarget, HostEntry, HostSource};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// OpenSSH's own include depth limit (READCONF_MAX_DEPTH).
const MAX_DEPTH: usize = 16;

/// Non-wildcard `Host` names from `config_path` and every file it `Include`s, in file
/// order, de-duplicated. Relative `Include` paths resolve against `~/.ssh`.
pub fn list_hosts(config_path: &Path) -> AppResult<Vec<HostEntry>> {
    let base = dirs::home_dir()
        .map(|h| h.join(".ssh"))
        .or_else(|| config_path.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    Ok(host_names(config_path, &base)?
        .into_iter()
        .map(|alias| HostEntry {
            id: format!("cfg:{alias}"),
            name: alias.clone(),
            source: HostSource::SshConfig,
            target: ConnTarget::Alias { alias },
        })
        .collect())
}

/// Host aliases only. `include_base` is the directory relative `Include`s resolve against.
/// The top-level file must be readable; unreadable/missing includes are skipped (as OpenSSH does).
pub fn host_names(config_path: &Path, include_base: &Path) -> AppResult<Vec<String>> {
    let text = read_lossy(config_path)?;
    let mut st = Walk {
        base: include_base.to_path_buf(),
        visited: HashSet::new(),
        seen: HashSet::new(),
        out: vec![],
    };
    st.visited.insert(canon(config_path));
    st.walk_text(&text, 0);
    Ok(st.out)
}

/// A stray byte that isn't UTF-8 (a comment in an old encoding) must not hide every host.
fn read_lossy(path: &Path) -> std::io::Result<String> {
    Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
}

struct Walk {
    base: PathBuf,
    visited: HashSet<PathBuf>,
    seen: HashSet<String>,
    out: Vec<String>,
}

impl Walk {
    fn walk_file(&mut self, path: &Path, depth: usize) {
        if depth > MAX_DEPTH || !self.visited.insert(canon(path)) {
            return; // too deep or already read (cycle-safe)
        }
        if let Ok(text) = read_lossy(path) {
            self.walk_text(&text, depth);
        }
    }

    fn walk_text(&mut self, text: &str, depth: usize) {
        for line in text.lines() {
            let Some((kw, args)) = split_line(line) else {
                continue;
            };
            if kw.eq_ignore_ascii_case("host") {
                for name in args {
                    let skip = name.is_empty()
                        || name.contains('*')
                        || name.contains('?')
                        || name.starts_with('!');
                    if !skip && self.seen.insert(name.clone()) {
                        self.out.push(name);
                    }
                }
            } else if kw.eq_ignore_ascii_case("include") {
                for pat in args {
                    let pat = resolve_include(&pat, &self.base);
                    for file in glob(&pat) {
                        self.walk_file(&file, depth + 1);
                    }
                }
            }
        }
    }
}

fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

fn resolve_include(pat: &str, base: &Path) -> PathBuf {
    if let (Some(rest), Some(h)) = (pat.strip_prefix("~/"), dirs::home_dir()) {
        return h.join(rest);
    }
    let p = Path::new(pat);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

/// Split one config line into (keyword, args). Handles comments, `Keyword=value`,
/// and double-quoted arguments. Returns None for blank/comment lines.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let kw = line[..end].to_string();
    let mut rest = line[end..].trim_start();
    if let Some(r) = rest.strip_prefix('=') {
        rest = r.trim_start();
    }
    Some((kw, split_args(rest)))
}

fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut in_word = false;
    let mut quoted = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            '#' if !quoted && !in_word => break, // trailing comment
            c if c.is_whitespace() && !quoted => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    out
}

/// Expand a path pattern with `*`, `?` and `[...]` per component (like glob(3)):
/// results sorted, wildcards never match a leading `.`. Only existing files are returned.
fn glob(pattern: &Path) -> Vec<PathBuf> {
    let mut cur: Vec<PathBuf> = vec![PathBuf::new()];
    for comp in pattern.components() {
        let s = comp.as_os_str().to_string_lossy();
        let wild = matches!(comp, std::path::Component::Normal(_)) && s.contains(['*', '?', '[']);
        let mut next = vec![];
        for base in &cur {
            if !wild {
                next.push(base.join(comp.as_os_str()));
                continue;
            }
            let dir = if base.as_os_str().is_empty() {
                Path::new(".")
            } else {
                base.as_path()
            };
            let Ok(rd) = std::fs::read_dir(dir) else {
                continue;
            };
            let mut names: Vec<String> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.') && wildmatch(s.as_bytes(), n.as_bytes()))
                .collect();
            names.sort();
            next.extend(names.into_iter().map(|n| base.join(n)));
        }
        cur = next;
    }
    cur.into_iter().filter(|p| p.is_file()).collect()
}

/// fnmatch-style matcher for one path component: `*`, `?`, `[abc]`, `[a-z]`, `[!x]`.
fn wildmatch(p: &[u8], s: &[u8]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(b'*') => (0..=s.len()).any(|i| wildmatch(&p[1..], &s[i..])),
        Some(b'?') => !s.is_empty() && wildmatch(&p[1..], &s[1..]),
        Some(b'[') => {
            let Some(&c) = s.first() else { return false };
            match class(&p[1..], c) {
                Some((hit, rest)) => hit && wildmatch(rest, &s[1..]),
                None => c == b'[' && wildmatch(&p[1..], &s[1..]), // unterminated: literal '['
            }
        }
        Some(&pc) => s.first() == Some(&pc) && wildmatch(&p[1..], &s[1..]),
    }
}

/// Parse a bracket class starting after '['. Returns (matched, pattern after ']').
fn class(p: &[u8], c: u8) -> Option<(bool, &[u8])> {
    let (neg, mut i) = match p.first() {
        Some(b'!') | Some(b'^') => (true, 1),
        _ => (false, 0),
    };
    let start = i;
    let mut hit = false;
    while i < p.len() {
        if p[i] == b']' && i > start {
            return Some((hit != neg, &p[i + 1..]));
        }
        if i + 2 < p.len() && p[i + 1] == b'-' && p[i + 2] != b']' {
            hit |= p[i] <= c && c <= p[i + 2];
            i += 3;
        } else {
            hit |= p[i] == c;
            i += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("paneline-ssh-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn lists_hosts_with_includes_and_skips_patterns() {
        let d = tmpdir("cfg");
        fs::create_dir_all(d.join("conf.d")).unwrap();
        fs::write(
            d.join("config"),
            "# comment\n\
             host alpha beta\n  HostName a.example\n\
             Host *.corp !nope gam?a delta\n\
             INCLUDE conf.d/*.conf\n\
             Include \"extra file\"\n\
             Host=epsilon # trailing\n\
             Match host foo\n  User x\n\
             Host alpha\n",
        )
        .unwrap();
        fs::write(d.join("conf.d/10-a.conf"), "Host zeta\nInclude config\n").unwrap(); // cycle back
        fs::write(
            d.join("conf.d/20-b.conf"),
            "Host eta\nInclude conf.d/*.conf\n",
        )
        .unwrap();
        fs::write(d.join("conf.d/.hidden.conf"), "Host hidden\n").unwrap();
        fs::write(d.join("conf.d/skip.txt"), "Host notincluded\n").unwrap();
        fs::write(d.join("extra file"), "Host theta\n").unwrap();

        let names = host_names(&d.join("config"), &d).unwrap();
        assert_eq!(
            names,
            ["alpha", "beta", "delta", "zeta", "eta", "theta", "epsilon"]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn absolute_include_and_missing_include() {
        let d = tmpdir("abs");
        let other = d.join("other");
        fs::write(&other, "Host one\n").unwrap();
        fs::write(
            d.join("config"),
            format!(
                "Include {}\nInclude /nonexistent/paneline/*\nHost two\n",
                other.display()
            ),
        )
        .unwrap();
        assert_eq!(
            host_names(&d.join("config"), Path::new("/nonexistent")).unwrap(),
            ["one", "two"]
        );
        let entries = list_hosts(&d.join("config")).unwrap();
        assert_eq!(entries[1].id, "cfg:two");
        assert_eq!(entries[1].name, "two");
        assert_eq!(
            entries[1].target,
            ConnTarget::Alias {
                alias: "two".into()
            }
        );
        assert_eq!(entries[1].source, HostSource::SshConfig);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn missing_top_level_is_error() {
        assert!(host_names(Path::new("/nonexistent/paneline/config"), Path::new("/")).is_err());
    }

    #[test]
    fn wildmatch_cases() {
        assert!(wildmatch(b"*.conf", b"a.conf"));
        assert!(!wildmatch(b"*.conf", b"a.conf.bak"));
        assert!(wildmatch(b"h?st", b"host"));
        assert!(wildmatch(b"[a-c]x", b"bx"));
        assert!(!wildmatch(b"[!a-c]x", b"bx"));
        assert!(wildmatch(b"*", b""));
    }
}
