//! OWNER: agent "ssh". Saved connections in <app config dir>/connections.json.
use crate::error::AppResult;
use crate::types::SavedConnection;
use std::path::PathBuf;

pub struct Store {
    pub path: PathBuf,
}

impl Store {
    pub fn new(path: PathBuf) -> Self { Self { path } }
    pub fn list(&self) -> AppResult<Vec<SavedConnection>> { Ok(vec![]) }
    /// Insert or replace by id. Empty id => generate a uuid. Returns the stored item.
    pub fn save(&self, conn: SavedConnection) -> AppResult<SavedConnection> { Ok(conn) }
    pub fn delete(&self, id: &str) -> AppResult<()> { let _ = id; Ok(()) }
}
