//! What was open when the app was last used, in <app config dir>/open.json: connections, and the
//! text that was typed but not sent. Readable by the user only, as that text can be anything.
use crate::error::AppResult;
use crate::types::OpenState;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct OpenStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl OpenStore {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            lock: Mutex::new(()),
        }
    }

    /// Nothing, if the file is missing or damaged: it is only a convenience.
    pub fn load(&self) -> OpenState {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// Atomic replace (temp file + rename).
    pub fn save(&self, state: &OpenState) -> AppResult<()> {
        let _g = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let tmp = self.path.with_extension("json.tmp");
        let _ = std::fs::remove_file(&tmp); // the mode below applies to a new file only
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
            .open(&tmp)?
            .write_all(&serde_json::to_vec_pretty(state)?)?;
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ConnTarget, OpenConn};

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("pl-open-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("open.json");
        let st = OpenStore::new(path.clone());
        assert_eq!(st.load(), OpenState::default());
        let s = OpenState {
            conns: vec![OpenConn {
                host_id: "cfg:dev".into(),
                label: "dev".into(),
                target: ConnTarget::Alias {
                    alias: "dev".into(),
                },
                session: "paneline".into(),
                drafts: [("%1".to_string(), "line one\nzwei é".to_string())].into(),
                last_pane: "%1".into(),
            }],
            shown: Some(0),
        };
        st.save(&OpenState::default()).unwrap();
        st.save(&s).unwrap();
        assert_eq!(st.load(), s);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(st.load(), OpenState::default());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
