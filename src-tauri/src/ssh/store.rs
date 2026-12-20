//! OWNER: agent "ssh". Saved connections in <app config dir>/connections.json.
use crate::error::AppResult;
use crate::types::SavedConnection;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// Serialises read-modify-write cycles (Tauri may run commands concurrently).
static LOCK: Mutex<()> = Mutex::new(());

pub struct Store {
    pub path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// All saved connections; a missing (or empty) file is an empty list.
    pub fn list(&self) -> AppResult<Vec<SavedConnection>> {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.read()
    }

    /// Insert or replace by id. Empty id => generate a uuid. Returns the stored item.
    pub fn save(&self, mut conn: SavedConnection) -> AppResult<SavedConnection> {
        super::target_args(&conn.target)?; // validate host + option allowlist before persisting
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if conn.id.trim().is_empty() {
            conn.id = uuid::Uuid::new_v4().to_string();
        }
        let mut all = self.read()?;
        match all.iter_mut().find(|c| c.id == conn.id) {
            Some(slot) => *slot = conn.clone(),
            None => all.push(conn.clone()),
        }
        self.write(&all)?;
        Ok(conn)
    }

    /// Remove by id; unknown ids are not an error.
    pub fn delete(&self, id: &str) -> AppResult<()> {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.read()?;
        let before = all.len();
        all.retain(|c| c.id != id);
        if all.len() != before {
            self.write(&all)?;
        }
        Ok(())
    }

    fn read(&self) -> AppResult<Vec<SavedConnection>> {
        match std::fs::read_to_string(&self.path) {
            Ok(s) if s.trim().is_empty() => Ok(vec![]),
            Ok(s) => Ok(serde_json::from_str(&s)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }

    /// Atomic replace: write a temp file next to the target, fsync, rename over it.
    fn write(&self, all: &[SavedConnection]) -> AppResult<()> {
        let dir = self
            .path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(std::path::Path::new("."));
        std::fs::create_dir_all(dir)?;
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "connections.json".into());
        let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
        let res = (|| -> AppResult<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&serde_json::to_vec_pretty(all)?)?;
            f.write_all(b"\n")?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&tmp, &self.path)?;
            Ok(())
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ConnTarget;

    fn conn(id: &str, name: &str, host: &str) -> SavedConnection {
        SavedConnection {
            id: id.into(),
            name: name.into(),
            target: ConnTarget::Manual {
                host: host.into(),
                user: Some("u".into()),
                port: Some(2222),
                identity_file: None,
                proxy_jump: None,
                options: vec![("ServerAliveInterval".into(), "30".into())],
            },
        }
    }

    #[test]
    fn round_trip() {
        let dir = std::env::temp_dir().join(format!("paneline-store-{}", uuid::Uuid::new_v4()));
        let store = Store::new(dir.join("sub").join("connections.json"));
        assert!(store.list().unwrap().is_empty()); // missing file

        let a = store.save(conn("", "A", "a.example")).unwrap();
        assert_eq!(uuid::Uuid::parse_str(&a.id).unwrap().get_version_num(), 4);
        let b = store
            .save(SavedConnection {
                id: "fixed".into(),
                name: "B".into(),
                target: ConnTarget::Alias { alias: "b".into() },
            })
            .unwrap();
        assert_eq!(store.list().unwrap().len(), 2);

        // Replace by id keeps position.
        store.save(conn(&a.id, "A2", "a2.example")).unwrap();
        let all = store.list().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].id.as_str(), all[0].name.as_str()),
            (a.id.as_str(), "A2")
        );
        assert_eq!(all[1].target, b.target);

        // Persisted as a JSON array, no temp files left behind.
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&store.path).unwrap()).unwrap();
        assert!(raw.is_array());
        assert_eq!(
            std::fs::read_dir(store.path.parent().unwrap())
                .unwrap()
                .count(),
            1
        );

        store.delete("fixed").unwrap();
        store.delete("nope").unwrap();
        let all = store.list().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "A2");

        // Disallowed options are refused before anything is written.
        let mut bad = conn("", "bad", "h");
        if let ConnTarget::Manual { options, .. } = &mut bad.target {
            options.push(("ProxyCommand".into(), "nc %h %p".into()));
        }
        assert!(store.save(bad).is_err());
        assert_eq!(store.list().unwrap().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
