//! OWNER: agent "ssh".
use crate::error::{AppError, AppResult};
use crate::types::ConnTarget;

/// Reject `-o` keys that are not on the allowlist (e.g. ProxyCommand, LocalCommand).
pub fn check_option(key: &str) -> AppResult<()> {
    Err(AppError::Invalid(format!("ssh option not allowed: {key}")))
}

pub fn parse(cmdline: &str) -> AppResult<ConnTarget> {
    let _ = cmdline;
    Err(AppError::Invalid("parse: not implemented yet".into()))
}
