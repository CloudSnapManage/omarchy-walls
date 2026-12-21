//! `config.json` loading/saving — 100% compatible with wallctl.py.
//!
//! Unknown keys present in the on-disk JSON are preserved (flattened into
//! `extra`) so round-tripping through the Rust tools never drops Python-era
//! settings.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::paths::config_path;

/// Config values, mirroring DEFAULT_CFG in wallctl.py plus the extensions
/// (hi_cache_enabled, pixmap_cache_mb, scan_workers, cache caps) used by GUI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub root: String,
    pub mode: String,
    pub outputs: String,
    pub thumb_width: u32,
    pub thumb_policy: String,
    pub page_size: u32,
    pub rotate_minutes: i64,
    pub card_scale: String,
    pub smooth_scroll: bool,
    pub scroll_speed: f64,
    pub prefetch_neighbors: bool,
    pub show_captions: bool,
    pub remember_position: bool,
    pub infinite_scroll: bool,
    pub infinite_unlimited: bool,
    pub infinite_max_items: u32,
    pub hi_cache_enabled: bool,
    pub pixmap_cache_mb: u32,
    #[serde(default = "default_scan_workers")]
    pub scan_workers: u32,
    #[serde(default = "default_max_thumbs_gb")]
    pub max_thumbs_gb: f64,
    #[serde(default = "default_max_hi_gb")]
    pub max_hi_gb: f64,
    /// Any other keys found in config.json (preserved verbatim on save).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

fn default_scan_workers() -> u32 {
    8
}
fn default_max_thumbs_gb() -> f64 {
    6.0
}
fn default_max_hi_gb() -> f64 {
    12.0
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            root: "/home/shrijan/Pictures/OFF CAMPUS".to_string(),
            mode: "fill".to_string(),
            outputs: String::new(),
            thumb_width: 420,
            thumb_policy: "lazy".to_string(),
            page_size: 60,
            rotate_minutes: 0,
            card_scale: "compact".to_string(),
            smooth_scroll: true,
            scroll_speed: 1.25,
            prefetch_neighbors: true,
            show_captions: true,
            remember_position: true,
            infinite_scroll: true,
            infinite_unlimited: true,
            infinite_max_items: 600,
            hi_cache_enabled: true,
            pixmap_cache_mb: 256,
            scan_workers: default_scan_workers(),
            max_thumbs_gb: default_max_thumbs_gb(),
            max_hi_gb: default_max_hi_gb(),
            extra: BTreeMap::new(),
        }
    }
}

const VALID_POLICIES: [&str; 3] = ["off", "lazy", "prebuild"];

pub fn load_config() -> AppConfig {
    let mut cfg = AppConfig::default();
    if let Ok(text) = std::fs::read_to_string(config_path()) {
        if let Ok(loaded) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(obj) = loaded.as_object() {
                macro_rules! f {
                    ($field:expr, $key:expr) => {
                        if let Some(v) = obj.get($key) {
                            $field = serde_json::from_value(v.clone()).unwrap_or_else(|_| $field.clone());
                        }
                    };
                }
                f!(cfg.root, "root");
                f!(cfg.mode, "mode");
                f!(cfg.outputs, "outputs");
                f!(cfg.thumb_width, "thumb_width");
                f!(cfg.thumb_policy, "thumb_policy");
                f!(cfg.page_size, "page_size");
                f!(cfg.rotate_minutes, "rotate_minutes");
                f!(cfg.card_scale, "card_scale");
                f!(cfg.smooth_scroll, "smooth_scroll");
                f!(cfg.scroll_speed, "scroll_speed");
                f!(cfg.prefetch_neighbors, "prefetch_neighbors");
                f!(cfg.show_captions, "show_captions");
                f!(cfg.remember_position, "remember_position");
                f!(cfg.infinite_scroll, "infinite_scroll");
                f!(cfg.infinite_unlimited, "infinite_unlimited");
                f!(cfg.infinite_max_items, "infinite_max_items");
                f!(cfg.hi_cache_enabled, "hi_cache_enabled");
                f!(cfg.pixmap_cache_mb, "pixmap_cache_mb");
                f!(cfg.scan_workers, "scan_workers");
                f!(cfg.max_thumbs_gb, "max_thumbs_gb");
                f!(cfg.max_hi_gb, "max_hi_gb");
                // Keep everything else in `extra`.
                let known = [
                    "root", "mode", "outputs", "thumb_width", "thumb_policy", "page_size",
                    "rotate_minutes", "card_scale", "smooth_scroll", "scroll_speed",
                    "prefetch_neighbors", "show_captions", "remember_position",
                    "infinite_scroll", "infinite_unlimited", "infinite_max_items",
                    "hi_cache_enabled", "pixmap_cache_mb", "scan_workers",
                    "max_thumbs_gb", "max_hi_gb",
                ];
                for (k, v) in obj {
                    if !known.contains(&k.as_str()) {
                        cfg.extra.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }
    // Sanitise thumb_policy to match Python behaviour.
    if !VALID_POLICIES.contains(&cfg.thumb_policy.as_str()) {
        cfg.thumb_policy = "lazy".to_string();
    }
    cfg
}

/// Atomically persist config (temp file + rename), same directory.
pub fn save_config(cfg: &AppConfig) -> std::io::Result<()> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let data = serde_json::to_string_pretty(cfg).unwrap();
    crate::cache::atomic_write(&path, data.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid_policy() {
        assert!(VALID_POLICIES.contains(&AppConfig::default().thumb_policy.as_str()));
    }

    #[test]
    fn extra_keys_roundtrip() {
        let mut cfg = AppConfig::default();
        cfg.extra.insert("legacy_key".into(), serde_json::json!(42));
        let s = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&s).unwrap();
        assert_eq!(back.extra.get("legacy_key"), Some(&serde_json::json!(42)));
    }
}
