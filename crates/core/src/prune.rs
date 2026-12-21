//! Disk budget pruner — evicts oldest-accessed cache files and removes empty dirs.

use anyhow::Result;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};

/// Prune `root` so its total size fits within `max_bytes` (oldest atime first).
/// Returns `(removed_files, freed_bytes)`.
pub fn prune_cache_dir(root: &Path, max_bytes: u64, dry_run: bool) -> (usize, u64) {
    if !root.exists() {
        return (0, 0);
    }
    let mut entries: Vec<(u64, u64, PathBuf)> = Vec::new(); // (atime_secs, size, path)
    let mut total: u64 = 0;

    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if name.starts_with('.') || name.contains(".tmp.") {
            continue;
        }
        let md = match entry.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        let size = md.len();
        let atime = md
            .accessed()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        entries.push((atime, size, entry.path().to_path_buf()));
        total += size;
    }

    let mut removed = 0usize;
    let mut freed = 0u64;

    if max_bytes > 0 && total > max_bytes {
        entries.sort_by_key(|e| e.0);
        for (_, size, path) in &entries {
            if total <= max_bytes {
                break;
            }
            if !dry_run {
                if fs::remove_file(path).is_err() {
                    continue;
                }
            }
            total = total.saturating_sub(*size);
            freed += *size;
            removed += 1;
        }
    }

    if !dry_run {
        // Remove empty subdirectories (bottom-up), keep `root` itself.
        for entry in walkdir::WalkDir::new(root)
            .min_depth(1)
            .contents_first(true)
            .into_iter()
            .flatten()
        {
            if entry.file_type().is_dir() {
                if let Ok(mut rd) = fs::read_dir(entry.path()) {
                    if rd.next().is_none() {
                        let _ = fs::remove_dir(entry.path());
                    }
                }
            }
        }
    }

    (removed, freed)
}

/// SQLite hygiene: checkpoint WAL, ANALYZE, optional VACUUM.
pub fn sqlite_maintenance(conn: &Connection, vacuum: bool) -> Result<()> {
    conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
    conn.execute_batch("ANALYZE;")?;
    if vacuum {
        conn.execute_batch("VACUUM;")?;
    }
    Ok(())
}

/// Remove `.tmp` files or stale junk left by interrupted atomic writes.
pub fn clean_temp_files(root: &Path) -> usize {
    let mut n = 0;
    if !root.exists() {
        return 0;
    }
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') && name.contains(".tmp.") {
            if fs::remove_file(entry.path()).is_ok() {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prune_removes_oldest_and_empty_dirs() {
        let dir = std::env::temp_dir().join(format!("ow-prune-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sub = dir.join("aa").join("bb");
        fs::create_dir_all(&sub).unwrap();
        let f1 = sub.join("a.jpg");
        let f2 = sub.join("b.jpg");
        fs::write(&f1, vec![0u8; 100]).unwrap();
        fs::write(&f2, vec![0u8; 100]).unwrap();
        let (removed, freed) = prune_cache_dir(&dir, 150, false);
        assert_eq!(removed, 1);
        assert_eq!(freed, 100);
        assert!(f1.exists() ^ f2.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
