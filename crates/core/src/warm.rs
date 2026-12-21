//! Parallel pre-generation of persistent `thumbs/` and `hi/` JPEGs (rayon).

use anyhow::{bail, Result};
use rayon::prelude::*;
use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::cache;
use crate::config::AppConfig;
use crate::decode;

#[derive(Debug, Clone)]
pub struct WarmOptions {
    pub gallery: String,
    pub thumb_width: u32,
    pub hi_width: u32,
    pub skip_hi: bool,
    pub workers: usize,
    /// Optional cap on how many rows to process (testing / quick bursts).
    pub limit: Option<usize>,
}

impl Default for WarmOptions {
    fn default() -> Self {
        Self {
            gallery: "__all__".to_string(),
            thumb_width: 420,
            hi_width: 1280,
            skip_hi: false,
            workers: 8,
            limit: None,
        }
    }
}

#[derive(Debug, Default, serde::Serialize)]
pub struct WarmResult {
    pub total: usize,
    pub thumbs_built: usize,
    pub thumbs_skipped: usize,
    pub hi_built: usize,
    pub hi_skipped: usize,
    pub failed: usize,
}

struct WarmRow {
    src: String,
    thumb: PathBuf,
    hi: PathBuf,
}

/// Pre-generate missing thumbs + hi-res frames for the selected gallery.
/// `progress(done, total)` is called from worker threads.
pub fn warm_cache(
    conn: &Connection,
    cfg: &AppConfig,
    opts: &WarmOptions,
    progress: Option<&(dyn Fn(usize, usize) + Sync)>,
) -> Result<WarmResult> {
    if opts.thumb_width == 0 || opts.hi_width == 0 {
        bail!("widths must be > 0");
    }
    let favorites_mode = opts.gallery == "__favorites__" || opts.gallery == "Favorites";
    let all_mode = opts.gallery.is_empty() || opts.gallery == "__all__";

    let rows: Vec<(String, Option<String>)> = if favorites_mode {
        let mut stmt = conn.prepare(
            "SELECT i.path, i.thumb_path FROM images i JOIN favorites f ON f.path = i.path ORDER BY i.path COLLATE NOCASE",
        )?;
        let it = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        it.collect::<rusqlite::Result<Vec<_>>>()?
    } else if all_mode {
        let mut stmt = conn.prepare("SELECT path, thumb_path FROM images ORDER BY path COLLATE NOCASE")?;
        let it = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        it.collect::<rusqlite::Result<Vec<_>>>()?
    } else {
        let mut stmt = conn.prepare(
            "SELECT path, thumb_path FROM images WHERE gallery = ? ORDER BY path COLLATE NOCASE",
        )?;
        let it = stmt.query_map([&opts.gallery], |r| Ok((r.get(0)?, r.get(1)?)))?;
        it.collect::<rusqlite::Result<Vec<_>>>()?
    };

    let mut jobs: Vec<WarmRow> = Vec::with_capacity(rows.len());
    for (src, db_thumb) in rows {
        if !std::path::Path::new(&src).is_file() {
            continue;
        }
        let thumb = if opts.thumb_width == cfg.thumb_width {
            db_thumb
                .filter(|t| !t.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| cache::thumb_path(&src, opts.thumb_width))
        } else {
            cache::thumb_path(&src, opts.thumb_width)
        };
        let hi = cache::hi_path(&src, opts.hi_width);
        jobs.push(WarmRow { src, thumb, hi });
    }
    if let Some(limit) = opts.limit {
        jobs.truncate(limit);
    }

    let total = jobs.len();
    let done = AtomicUsize::new(0);
    let ok = AtomicUsize::new(0);

    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(opts.workers.max(1))
        .thread_name(|i| format!("walls-warm-{i}"))
        .build()?;

    let result = pool.install(|| {
        jobs.par_iter()
            .map(|job| {
                let mut built = 0usize;
                let mut skipped = 0usize;
                let mut failed = 0usize;
                let src = std::path::Path::new(&job.src);

                // Thumb tier: rebuild if missing or older than the source.
                let need_thumb = thumb_needs_rebuild(src, &job.thumb);
                if need_thumb {
                    match decode::write_scaled_jpeg(src, &job.thumb, opts.thumb_width, 82) {
                        Ok(()) => built += 1,
                        Err(_) => failed += 1,
                    }
                } else {
                    skipped += 1;
                }

                // Hi tier: generated once and reused forever.
                let hi_enabled = cfg.hi_cache_enabled && !opts.skip_hi;
                let mut hi_built = 0usize;
                let mut hi_skipped = 0usize;
                if hi_enabled {
                    if job.hi.is_file() {
                        hi_skipped += 1;
                    } else {
                        match decode::write_scaled_jpeg(src, &job.hi, opts.hi_width, 88) {
                            Ok(()) => hi_built += 1,
                            Err(_) => failed += 1,
                        }
                    }
                } else {
                    hi_skipped += 1;
                }

                let d = done.fetch_add(1, Ordering::Relaxed) + 1;
                if built + hi_built > 0 {
                    ok.fetch_add(1, Ordering::Relaxed);
                }
                if let Some(cb) = progress {
                    cb(d, total);
                }
                (built, skipped, hi_built, hi_skipped, failed)
            })
            .collect::<Vec<_>>()
    });

    let mut out = WarmResult {
        total,
        ..Default::default()
    };
    for (tb, ts, hb, hs, f) in result {
        out.thumbs_built += tb;
        out.thumbs_skipped += ts;
        out.hi_built += hb;
        out.hi_skipped += hs;
        out.failed += f;
    }
    Ok(out)
}

/// A thumb needs rebuilding if missing/empty or older than the source file.
fn thumb_needs_rebuild(src: &std::path::Path, thumb: &std::path::Path) -> bool {
    let Ok(tmd) = std::fs::metadata(thumb) else {
        return true;
    };
    if tmd.len() == 0 {
        return true;
    }
    let Ok(smd) = std::fs::metadata(src) else {
        return true;
    };
    match (tmd.modified(), smd.modified()) {
        (Ok(tm), Ok(sm)) => tm < sm,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_rebuild_detection() {
        let dir = std::env::temp_dir().join(format!("ow-warm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src.jpg");
        let dst = dir.join("dst.jpg");
        assert!(thumb_needs_rebuild(&src, &dst));
        std::fs::write(&src, b"abc").unwrap();
        std::fs::write(&dst, b"abc").unwrap();
        assert!(!thumb_needs_rebuild(&src, &dst));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
