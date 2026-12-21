//! `state.json` loading/saving — mirrors wallctl.py `_save_session` / `_restore_session`.

use serde::{Deserialize, Serialize};

use crate::paths::state_path;

/// Mirrors wallctl.py's state dict:
/// { "last_gallery": ..., "last_page": ..., "current": ..., "gallery": ..., "updated_at": ... }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppState {
    #[serde(default)]
    pub last_gallery: Option<String>,
    #[serde(default = "default_page")]
    pub last_page: u32,
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub gallery: Option<String>,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_page() -> u32 {
    1
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            last_gallery: None,
            last_page: 1,
            current: None,
            gallery: None,
            updated_at: 0,
        }
    }
}

impl AppState {
    pub fn load() -> Self {
        if let Ok(text) = std::fs::read_to_string(state_path()) {
            serde_json::from_str(&text).unwrap_or_default()
        } else {
            AppState::default()
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        crate::cache::atomic_write(
            &state_path(),
            serde_json::to_string_pretty(self).unwrap().as_bytes(),
        )
    }
}

/// Load state from disk.
pub fn load_state() -> AppState {
    AppState::load()
}

/// Save state to disk atomically.
pub fn save_state(state: &AppState) -> std::io::Result<()> {
    state.save()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_default() {
        let s = AppState::default();
        let txt = serde_json::to_string_pretty(&s).unwrap();
        let parsed: AppState = serde_json::from_str(&txt).unwrap();
        assert_eq!(s, parsed);
    }
}
