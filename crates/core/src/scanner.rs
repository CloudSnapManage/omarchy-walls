//! Parallel directory scanner — mirrors `wallctl.py cmd_scan`.
//!
//! Walks the configured root folder: each top-level subdirectory becomes a
//! gallery; images directly under root go to "General". Only new/changed files
//! are written to SQLite (stat-only for unchanged files), and rows whose source
//! files disappeared are removed.

use anyhow::{Context, Result};
use rayon::prelude::*;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::cache::{self, is_image_ext};
use crate::config::AppConfig;
use crate::db;

/// Summary printed by the CLI (same keys as the Python `scan`).
#[derive(Debug, Default, serde::Serialize)]
pub struct SyncResult {
    pub galleries: i64,
    pub total: i64,
    pub policy: String,
    pub indexed_changed: usize,
    pub removed: usize,
    pub thumbs_built: usize,
    pub thumbs_failed: usize,
}

struct Candidate {
    gallery: String,
    path: PathBuf,
    path_str: String,
    mtime_secs: f64,
    mtime_ns: u128,
    size: i64,
}

/// Recursively collect candidate image files under `root`.
fn collect_candidates(root: &Path) -> Vec<Candidate> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(root) else {
        return out;
    };
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            let gallery = name.clone();
            for w in walkdir::WalkDir::new(entry.path())
                .into_iter()
                .flatten()
            {
                if w.file_type().is_dir() {
                    continue;
                }
                // skip hidden directories anywhere in the path
                if w.path().components().any(|c| {
                    c.as_os_str().to_string_lossy().starts_with('.')
                }) {
                    continue;
                }
                if !w.file_type().is_file() {
                    continue;
                }
                let p = w.path();
                if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                    if !is_image_ext(ext) {
                        continue;
                    }
                } else {
                    continue;
                }
                let Ok(md) = w.metadata() else { continue };
                let (secs, ns) = mtime_of(&md);
                out.push(Candidate {
                    gallery: gallery.clone(),
                    path_str: p.to_string_lossy().to_string(),
                    path: p.to_path_buf(),
                    mtime_secs: secs,
                    mtime_ns: ns,
                    size: md.len() as i64,
                });
            }
        } else if ft.is_file() {
            if let Some(ext) = entry.path().extension().and_then(|e| e.to_str()) {
                if !is_image_ext(ext) {
                    continue;
                }
            } else {
                continue;
            }
            let Ok(md) = entry.metadata() else { continue };
            let (secs, ns) = mtime_of(&md);
            out.push(Candidate {
                gallery: "General".to_string(),
                path_str: entry.path().to_string_lossy().to_string(),
                path: entry.path(),
                mtime_secs: secs,
                mtime_ns: ns,
                size: md.len() as i64,
            });
        }
    }
    out.sort_by(|a, b| a.path_str.cmp(&b.path_str));
    out
}

fn mtime_of(md: &std::fs::Metadata) -> (f64, u128) {
    match md.modified() {
        Ok(t) => match t.duration_since(UNIX_EPOCH) {
            Ok(d) => (d.as_secs_f64(), d.as_nanos()),
            Err(_) => (0.0, 0),
        },
        Err(_) => (0.0, 0),
    }
}

/// Incrementally sync the SQLite index with the filesystem.
/// `policy_override` is "off" | "lazy" | "prebuild" or None (use config).
pub fn sync_index(
    conn: &Connection,
    cfg: &AppConfig,
    root: &Path,
    policy_override: Option<&str>,
) -> Result<SyncResult> {
    let policy = policy_override
        .unwrap_or(&cfg.thumb_policy)
        .to_string();
    let thumb_w = cfg.thumb_width;

    let candidates = collect_candidates(root);

    // Load existing rows: path -> (mtime_secs, size)
    let mut existing: HashMap<String, (f64, i64)> = HashMap::new();
    {
        let mut stmt = conn.prepare("SELECT path, mtime, size FROM images")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        for row in rows {
            let (p, mt, sz) = row?;
            existing.insert(p, (mt, sz));
        }
    }

    let mut upserts: Vec<Candidate> = Vec::new();
    let mut seen: HashSet<String> = HashSet::with_capacity(candidates.len());
    let mut thumb_jobs: Vec<(PathBuf, PathBuf)> = Vec::new();

    for c in candidates {
        seen.insert(c.path_str.clone());
        let tpath = cache::thumb_path(&c.path_str, thumb_w);
        let prev = existing.get(&c.path_str);
        let changed = match prev {
            None => true,
            Some((mt, sz)) => (*sz != c.size) || (mt - c.mtime_secs).abs() > 1e-6,
        };
        if changed {
            upserts.push(c);
        } else if policy == "prebuild" && !tpath.is_file() {
            thumb_jobs.push((c.path.clone(), tpath));
        }
    }

    let removed: Vec<String> = existing
        .keys()
        .filter(|p| !seen.contains(*p))
        .cloned()
        .collect();

    // Write in a transaction (chunked like Python).
    {
        let tx = conn.unchecked_transaction()?;
        let mut stmt = tx.prepare(
            r#"
            INSERT INTO images (gallery, path, mtime, size, thumb_path)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(path) DO UPDATE SET
                gallery = excluded.gallery,
                mtime = excluded.mtime,
                size = excluded.size,
                thumb_path = excluded.thumb_path
            "#,
        )?;
        for c in &upserts {
            let tp = cache::thumb_path(&c.path_str, thumb_w);
            stmt.execute(params![
                c.gallery,
                c.path_str,
                c.mtime_secs,
                c.size,
                tp.to_string_lossy().to_string()
            ])?;
            if policy == "prebuild" && !tp.is_file() {
                thumb_jobs.push((c.path.clone(), tp));
            }
        }
        drop(stmt);
        {
            let mut del = tx.prepare("DELETE FROM images WHERE path = ?")?;
            for p in &removed {
                del.execute(params![p])?;
            }
        }
        tx.commit()?;
    }

    // Also remove favorites for deleted images.
    if !removed.is_empty() {
        if let Ok(tx) = conn.unchecked_transaction() {
            for p in &removed {
                let _ = tx.execute("DELETE FROM favorites WHERE path = ?", params![p]);
            }
            let _ = tx.commit();
        }
    }

    let mut thumbs_built = 0usize;
    let mut thumbs_failed = 0usize;
    if policy == "prebuild" && !thumb_jobs.is_empty() {
        let results: Vec<bool> = thumb_jobs
            .par_iter()
            .map(|(src, dst)| {
                crate::decode::write_scaled_jpeg(src, dst, thumb_w, 82).is_ok()
            })
            .collect();
        for ok in results {
            if ok {
                thumbs_built += 1;
            } else {
                thumbs_failed += 1;
            }
        }
    }

    let total: i64 = conn.query_row("SELECT COUNT(*) FROM images", [], |r| r.get(0))?;
    let galleries: i64 = conn.query_row(
        "SELECT COUNT(DISTINCT gallery) FROM images",
        [],
        |r| r.get(0),
    )?;

    Ok(SyncResult {
        galleries,
        total,
        policy,
        indexed_changed: upserts.len(),
        removed: removed.len(),
        thumbs_built,
        thumbs_failed,
    })
}

/// Open (and initialise) the index database with the required pragmas.
pub fn open_db_writable() -> Result<Connection> {
    let path = crate::paths::db_path();
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).ok();
    }
    let conn = Connection::open(&path)
        .with_context(|| format!("open db {}", path.display()))?;
    db::init_db(&conn)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_gallery_and_general() {
        let root = std::env::temp_dir().join(format!("ow-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("S01E01")).unwrap();
        std::fs::write(root.join("S01E01/a.jpg"), b"x").unwrap();
        std::fs::write(root.join("root.jpg"), b"y").unwrap();
        std::fs::write(root.join("note.txt"), b"z").unwrap();

        let conn = Connection::open_in_memory().unwrap();
        db::init_db(&conn).unwrap();
        let cfg = AppConfig::default();
        let res = sync_index(&conn, &cfg, &root, Some("off")).unwrap();
        assert_eq!(res.total, 2);
        assert_eq!(res.indexed_changed, 2);
        let gals: Vec<String> = conn
            .prepare("SELECT gallery FROM images ORDER BY gallery")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        assert_eq!(gals, vec!["General".to_string(), "S01E01".to_string()]);
        // Second scan: no changes
        let res2 = sync_index(&conn, &cfg, &root, Some("off")).unwrap();
        assert_eq!(res2.indexed_changed, 0);
        assert_eq!(res2.total, 2);
        let _ = std::fs::remove_dir_all(&root);
    }
}
