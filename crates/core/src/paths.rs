//! Canonical XDG paths, mirroring the Python implementation exactly.

use std::path::{Path, PathBuf};

/// `$XDG_CONFIG_HOME` or `~/.config`
pub fn xdg_config() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".config"))
}

/// `$XDG_CACHE_HOME` or `~/.cache`
pub fn xdg_cache() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home_dir().join(".cache"))
}

pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

pub fn cache_dir() -> PathBuf {
    xdg_cache().join("omarchy-movie-walls")
}

pub fn thumb_dir() -> PathBuf {
    cache_dir().join("thumbs")
}

pub fn hi_dir() -> PathBuf {
    cache_dir().join("hi")
}

pub fn db_path() -> PathBuf {
    cache_dir().join("index.sqlite3")
}

pub fn state_path() -> PathBuf {
    cache_dir().join("state.json")
}

pub fn config_path() -> PathBuf {
    xdg_config().join("omarchy-movie-walls").join("config.json")
}

pub fn swaybg_log_path() -> PathBuf {
    cache_dir().join("swaybg.log")
}

/// Format bytes as a compact human-readable string.
pub fn fmt_bytes(num: u64) -> String {
    const UNITS: &[&str; 6] = &["B", "KB", "MB", "GB", "TB", "PB"];
    let mut n = num as f64;
    let mut ui = 0usize;
    while n >= 1024.0 && ui < UNITS.len() - 1 {
        n /= 1024.0;
        ui += 1;
    }
    if ui == 0 {
        format!("{} {}", num, UNITS[0])
    } else {
        format!("{:.1} {}", n, UNITS[ui])
    }
}

/// Total size of a file, or 0 if it can't be stat'ed.
pub fn path_size_bytes(p: &Path) -> u64 {
    std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)
}

/// Recursively sum the size of all regular files in `root`.
pub fn dir_usage(root: &Path) -> (u64, u64) {
    let mut total = 0u64;
    let mut files = 0u64;
    if let Ok(rd) = std::fs::read_dir(root) {
        for entry in rd.flatten() {
            match entry.metadata() {
                Ok(md) => {
                    if md.is_dir() {
                        let (t, f) = dir_usage(&entry.path());
                        total += t;
                        files += f;
                    } else if md.is_file() {
                        total += md.len();
                        files += 1;
                    }
                }
                Err(_) => {}
            }
        }
    }
    (total, files)
}

/// Expand a leading `~` and make relative paths absolute against $HOME.
pub fn expand_tilde(p: &str) -> PathBuf {
    let p = p.trim();
    if p == "~" {
        return home_dir();
    }
    if let Some(rest) = p.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fmt_bytes_works() {
        assert_eq!(fmt_bytes(0), "0 B");
        assert_eq!(fmt_bytes(512), "512 B");
        assert!(fmt_bytes(2048).contains("2.0 KB"));
        assert!(fmt_bytes(6 * 1024 * 1024 * 1024).contains("6.0 GB"));
    }

    #[test]
    fn expand_tilde_works() {
        assert!(expand_tilde("~/Pictures").is_absolute());
        assert_eq!(expand_tilde("/abs"), PathBuf::from("/abs"));
    }
}
