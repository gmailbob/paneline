//! Small per-Mac app settings in <app config dir>/settings.json
//! (~/Library/Application Support/dev.bobchou.paneline/settings.json on macOS).
use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Host ids (`HostEntry.id`) hidden from the main host list.
    pub hidden_hosts: Vec<String>,
    /// Host ids whose bells / notifications post no macOS notification and no Dock badge.
    pub muted_hosts: Vec<String>,
    /// Host ids that have connected or answered a session listing at least once; only these
    /// get an automatic session listing when opened.
    pub working_hosts: Vec<String>,
    /// Terminal colour preset id (see src/lib/themes.ts); None = the default light theme.
    pub terminal_theme: Option<String>,
    /// Terminal font id (see src/lib/fonts.ts); None = the system monospace (SF Mono).
    pub terminal_font: Option<String>,
    /// Terminal font size in points; None = the default (13).
    pub terminal_font_size: Option<u8>,
    /// The chosen preset is a dark one, so the app is dark too. Written by the UI (which knows
    /// the presets); read at launch, before the UI has loaded.
    pub dark: bool,
    /// The left panel is closed.
    pub sidebar_hidden: bool,
}

/// Font sizes the UI offers.
pub const FONT_SIZES: std::ops::RangeInclusive<u8> = 10..=20;

pub struct SettingsStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl SettingsStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    pub fn get(&self) -> AppResult<Settings> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    fn read(&self) -> AppResult<Settings> {
        match std::fs::read(&self.path) {
            Ok(b) if !b.iter().all(u8::is_ascii_whitespace) => Ok(serde_json::from_slice(&b)?),
            Ok(_) => Ok(Settings::default()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Read-modify-write with an atomic replace (temp file + rename).
    pub fn update(&self, f: impl FnOnce(&mut Settings)) -> AppResult<Settings> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut s = self.read()?;
        f(&mut s);
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&s)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(s)
    }
}

fn set_member(list: &mut Vec<String>, id: &str, present: bool) {
    list.retain(|x| x != id);
    if present {
        list.push(id.to_string());
    }
}

pub fn set_hidden(s: &mut Settings, id: &str, hidden: bool) {
    set_member(&mut s.hidden_hosts, id, hidden);
}

pub fn set_muted(s: &mut Settings, id: &str, muted: bool) {
    set_member(&mut s.muted_hosts, id, muted);
}

pub fn mark_working(s: &mut Settings, id: &str) {
    if !s.working_hosts.iter().any(|x| x == id) {
        s.working_hosts.push(id.to_string());
    }
}

/// Theme and font ids are short slugs chosen by the UI; reject anything else so the file stays sane.
pub fn valid_theme_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 40
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("pl-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let st = SettingsStore::new(dir.join("settings.json"));
        assert!(st.get().unwrap().hidden_hosts.is_empty());
        st.update(|s| set_hidden(s, "cfg:git.example.com", true))
            .unwrap();
        st.update(|s| {
            set_hidden(s, "cfg:git.example.com", true);
            mark_working(s, "cfg:c8gn");
            mark_working(s, "cfg:c8gn");
        })
        .unwrap();
        let s = st.get().unwrap();
        assert_eq!(s.hidden_hosts, vec!["cfg:git.example.com"]);
        st.update(|s| set_muted(s, "cfg:c8gn", true)).unwrap();
        assert_eq!(st.get().unwrap().muted_hosts, vec!["cfg:c8gn"]);
        assert_eq!(s.working_hosts, vec!["cfg:c8gn"]);
        st.update(|s| set_hidden(s, "cfg:git.example.com", false))
            .unwrap();
        assert!(st.get().unwrap().hidden_hosts.is_empty());
        st.update(|s| s.terminal_theme = Some("one-dark".into()))
            .unwrap();
        assert_eq!(
            st.get().unwrap().terminal_theme.as_deref(),
            Some("one-dark")
        );
        assert!(valid_theme_id("tokyo-night") && !valid_theme_id("../x") && !valid_theme_id(""));
        st.update(|s| {
            s.terminal_font = Some("jetbrains-mono".into());
            s.terminal_font_size = Some(15);
        })
        .unwrap();
        let s = st.get().unwrap();
        assert_eq!(
            (s.terminal_font.as_deref(), s.terminal_font_size),
            (Some("jetbrains-mono"), Some(15))
        );
        assert_eq!(s.terminal_theme.as_deref(), Some("one-dark"));
        assert!(!s.dark && !s.sidebar_hidden);
        st.update(|s| {
            s.dark = true;
            s.sidebar_hidden = true;
        })
        .unwrap();
        let s = st.get().unwrap();
        assert!(s.dark && s.sidebar_hidden);
        // Written by an older version: the new fields default to off.
        std::fs::write(dir.join("settings.json"), r#"{"terminalTheme":"one-dark"}"#).unwrap();
        let s = st.get().unwrap();
        assert!(!s.dark && !s.sidebar_hidden && s.terminal_theme.is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
