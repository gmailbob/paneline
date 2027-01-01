//! OWNER: architect.
use crate::ssh::Store;
use crate::tmux::{EventSink, Manager};
use tauri::{AppHandle, Emitter};

pub struct AppState {
    pub store: Store,
    pub settings: crate::settings::SettingsStore,
    pub open: crate::open::OpenStore,
    pub tmux: Manager,
}

pub struct TauriSink(pub AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        let _ = self.0.emit(event, payload);
    }
}
