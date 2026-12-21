//! `swaybg` apply logic — matches wallctl.py `apply_swaybg` + `cmd_apply`.
//!
//! - Spawns detached swaybg process (one per output, or one global)
//! - Waits 250 ms, verifies it stayed alive, falls back to global output
//! - Kills old swaybg instances (only ones that existed before this apply)
//! - Appends stderr to `swaybg.log`
//! - Updates state.json and runs the `wallpaper-changed` hook if executable

use anyhow::{anyhow, bail, Result};
use std::fs::OpenOptions;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::paths::{self, expand_tilde};
use crate::state::AppState;

/// Locate `swaybg` on PATH.
fn which_swaybg() -> Option<PathBuf> {
    if let Some(paths_env) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths_env) {
            let cand = dir.join("swaybg");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// PIDs of currently running `swaybg` processes.
fn swaybg_pids() -> Vec<i32> {
    let out = Command::new("pgrep").arg("-x").arg("swaybg").output();
    match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .split_whitespace()
            .filter_map(|s| s.parse::<i32>().ok())
            .collect(),
        _ => Vec::new(),
    }
}

fn spawn_swaybg(image: &str, mode: &str, output: Option<&str>) -> Result<std::process::Child> {
    let mut cmd = Command::new("swaybg");
    if let Some(o) = output {
        cmd.arg("-o").arg(o);
    }
    cmd.arg("-i").arg(image).arg("-m").arg(mode);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    // Detach into its own session so it survives our exit.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    // Append stderr to swaybg.log (via shell redirection is complex with spawn;
    // open the log file and hand it to the child).
    let log_path = paths::swaybg_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(logf) = OpenOptions::new().create(true).append(true).open(&log_path) {
        if let Ok(err_clone) = logf.try_clone() {
            cmd.stderr(Stdio::from(err_clone));
        }
    }

    cmd.spawn().map_err(|e| anyhow!("failed to spawn swaybg: {e}"))
}

/// Apply an image as the wallpaper using `swaybg`, then persist state + hook.
/// `gallery` defaults to the image's parent directory name.
pub fn apply_wallpaper(image: &str, mode: &str, outputs_csv: &str, gallery: Option<&str>) -> Result<()> {
    let p = expand_tilde(image);
    if !p.is_file() {
        bail!("Image not found: {}", p.display());
    }
    if which_swaybg().is_none() {
        bail!("swaybg is not installed or not in PATH");
    }
    let image_path = p.to_string_lossy().to_string();

    let old_pids = swaybg_pids();
    let outputs: Vec<String> = outputs_csv
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();

    let mut procs: Vec<std::process::Child> = Vec::new();
    if outputs.is_empty() {
        procs.push(spawn_swaybg(&image_path, mode, None)?);
    } else {
        for o in &outputs {
            match spawn_swaybg(&image_path, mode, Some(o)) {
                Ok(c) => procs.push(c),
                Err(_) => {}
            }
        }
    }

    std::thread::sleep(Duration::from_millis(250));
    let mut alive: Vec<std::process::Child> = Vec::new();
    for mut c in procs {
        match c.try_wait() {
            Ok(None) => alive.push(c),
            _ => {}
        }
    }

    // If explicit output names all failed, retry on all outputs.
    if alive.is_empty() && !outputs.is_empty() {
        if let Ok(c) = spawn_swaybg(&image_path, mode, None) {
            std::thread::sleep(Duration::from_millis(250));
            let mut c = c;
            if let Ok(None) = c.try_wait() {
                alive.push(c);
            }
        }
    }

    if alive.is_empty() {
        let tail = std::fs::read_to_string(paths::swaybg_log_path())
            .ok()
            .and_then(|s| s.lines().last().map(|l| l.to_string()))
            .unwrap_or_default();
        bail!(
            "swaybg exited immediately ({})",
            if tail.is_empty() { "check swaybg.log".to_string() } else { tail }
        );
    }

    // Retire only previous swaybg instances.
    let alive_pids: std::collections::HashSet<i32> =
        alive.iter().map(|c| c.id() as i32).collect();
    for pid in old_pids {
        if !alive_pids.contains(&pid) {
            unsafe {
                libc::kill(pid, libc::SIGTERM);
            }
        }
    }

    // Detach children so they stay alive when we exit (double-fork style).
    // Since we used process_group(0) they keep running after we drop them.

    // Update state.json
    let mut state = AppState::load();
    state.current = Some(image_path.clone());
    state.gallery = Some(
        gallery
            .map(|s| s.to_string())
            .or_else(|| p.parent().and_then(|d| d.file_name()).map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_else(|| "General".to_string()),
    );
    state.updated_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = state.save();

    // Run hook if executable.
    let hook = paths::xdg_config()
        .join("omarchy")
        .join("hooks")
        .join("wallpaper-changed");
    if hook.is_file() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(md) = std::fs::metadata(&hook) {
                if md.permissions().mode() & 0o111 != 0 {
                    let _ = Command::new(&hook)
                        .arg(&image_path)
                        .arg(state.gallery.as_deref().unwrap_or(""))
                        .spawn();
                }
            }
        }
    }

    Ok(())
}

/// Alias kept for parity with earlier code.
pub fn apply_swaybg(image_path: &str, mode: &str, outputs_csv: &str) -> Result<()> {
    apply_wallpaper(image_path, mode, outputs_csv, None)
}

/// Pick a random image path from `gallery` (or `__all__`) using SQLite ORDER BY RANDOM.
pub fn random_image(conn: &rusqlite::Connection, gallery: &str) -> Result<(String, String)> {
    let row: Option<(String, String)> = if gallery.is_empty() || gallery == "__all__" {
        conn.query_row(
            "SELECT path, gallery FROM images ORDER BY RANDOM() LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    } else if gallery == "__favorites__" || gallery == "Favorites" {
        conn.query_row(
            "SELECT i.path, i.gallery FROM images i JOIN favorites f ON f.path = i.path ORDER BY RANDOM() LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    } else {
        conn.query_row(
            "SELECT path, gallery FROM images WHERE gallery = ? ORDER BY RANDOM() LIMIT 1",
            [gallery],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok()
    };
    row.ok_or_else(|| anyhow!("No indexed images found. Choose a folder and scan first."))
}

/// Toggle favorite status for a path. Returns the new favorite state.
pub fn toggle_favorite(conn: &rusqlite::Connection, path: &str) -> Result<bool> {
    let exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM favorites WHERE path = ?",
        [path],
        |r| r.get(0),
    )?;
    if exists > 0 {
        conn.execute("DELETE FROM favorites WHERE path = ?", [path])?;
        Ok(false)
    } else {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        conn.execute(
            "INSERT OR REPLACE INTO favorites (path, added_at) VALUES (?, ?)",
            rusqlite::params![path, now],
        )?;
        Ok(true)
    }
}

/// Human "time ago" not needed; placeholder to keep imports used.
#[allow(dead_code)]
fn _unused(_: Instant) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_favorite_in_memory() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::init_db(&conn).unwrap();
        let on = toggle_favorite(&conn, "/tmp/x.jpg").unwrap();
        assert!(on);
        let off = toggle_favorite(&conn, "/tmp/x.jpg").unwrap();
        assert!(!off);
    }
}
