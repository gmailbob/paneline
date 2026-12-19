//! OWNER: agent "ssh".
use crate::error::AppResult;
use crate::types::HostEntry;
use std::path::Path;

pub fn list_hosts(config_path: &Path) -> AppResult<Vec<HostEntry>> {
    let _ = config_path;
    Ok(vec![])
}
