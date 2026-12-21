//! omarchy-walls-cli — fast headless tools for omarchy-walls.
//!
//! Drop-in compatible with the legacy `wallctl.py` commands (`scan`, `apply`,
//! `random`, `list`, `galleries`, `thumb`, `get-config`, `set-config`,
//! `eww-state`) plus the new Rust suite: `sync`, `warm`, `prune`, `set`.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use omarchy_walls_core::config::{load_config, save_config, AppConfig};
use omarchy_walls_core::db;
use omarchy_walls_core::decode;
use omarchy_walls_core::list::query_page;
use omarchy_walls_core::paths;
use omarchy_walls_core::prune;
use omarchy_walls_core::scanner;
use omarchy_walls_core::wallpaper;
use omarchy_walls_core::warm::{warm_cache, WarmOptions};
use std::path::Path;
use std::time::Duration;

#[derive(Parser)]
#[command(name = "omarchy-walls", version, about = "Fast headless tools for omarchy-walls")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Incrementally scan wallpaper root folders and update the index
    #[command(visible_alias = "scan")]
    Sync {
        /// Root directory to scan (defaults to config.root)
        #[arg(long)]
        root: Option<String>,
        /// Skip thumbnail prebuild even if thumb_policy=prebuild
        #[arg(long)]
        no_thumbs: bool,
        /// Override thumb policy: off, lazy, prebuild
        #[arg(long)]
        thumb_policy: Option<String>,
        /// Print human-readable output instead of JSON
        #[arg(long)]
        human: bool,
    },

    /// Parallel pre-generation of missing thumbs/ and hi/ JPEGs
    Warm {
        /// Gallery name or __all__ (or __favorites__)
        #[arg(long, default_value = "__all__")]
        gallery: String,
        /// Thumbnail width in px
        #[arg(long, default_value_t = 420)]
        thumb_width: u32,
        /// Hi-res width in px
        #[arg(long, default_value_t = 1280)]
        hi_width: u32,
        /// Skip hi-res generation (thumbs only)
        #[arg(long)]
        skip_hi: bool,
        /// Number of parallel workers (0 = auto)
        #[arg(long, default_value_t = 0)]
        workers: usize,
        /// Limit number of frames processed (debug/testing)
        #[arg(long)]
        limit: Option<usize>,
    },

    /// Evict oldest-accessed cache files to fit budgets; checkpoint + ANALYZE DB
    Prune {
        /// Max thumbs directory size in GB (defaults to config max_thumbs_gb)
        #[arg(long)]
        max_thumbs_gb: Option<f64>,
        /// Max hi directory size in GB (defaults to config max_hi_gb)
        #[arg(long)]
        max_hi_gb: Option<f64>,
        /// Run SQLite VACUUM after pruning
        #[arg(long)]
        vacuum: bool,
        /// Show what would be removed without deleting anything
        #[arg(long)]
        dry_run: bool,
    },

    /// Apply an image as the wallpaper (swaybg) and update state.json
    #[command(visible_alias = "apply")]
    Set {
        /// Image path
        #[arg(value_name = "PATH")]
        path: String,
        /// Gallery override (defaults to image's parent folder)
        #[arg(long)]
        gallery: Option<String>,
    },

    /// List indexed images (JSON) for a gallery + optional full-library search
    List {
        #[arg(long, default_value = "__all__")]
        gallery: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        limit: Option<u32>,
        #[arg(long, default_value = "")]
        query: String,
    },

    /// JSON state for the eww widget (galleries + one page of items)
    EwwState {
        #[arg(long, default_value = "__all__")]
        gallery: String,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long, default_value = "")]
        query: String,
    },

    /// List galleries with live counts (JSON)
    Galleries,

    /// Pick a random wallpaper from a gallery (or __all__/__favorites__) and apply it
    Random {
        #[arg(long, default_value = "__all__")]
        gallery: String,
    },

    /// Build a single thumbnail at a specific path
    Thumb {
        src: String,
        dst: String,
        #[arg(long, default_value_t = 420)]
        width: u32,
    },

    /// Print the current config as JSON
    GetConfig,

    /// Update config values and save config.json
    SetConfig {
        #[arg(long)]
        root: Option<String>,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long)]
        outputs: Option<String>,
        #[arg(long)]
        rotate_minutes: Option<i64>,
        #[arg(long)]
        thumb_policy: Option<String>,
        #[arg(long)]
        page_size: Option<u32>,
        #[arg(long)]
        thumb_width: Option<u32>,
        #[arg(long)]
        hi_cache_enabled: Option<bool>,
        #[arg(long)]
        pixmap_cache_mb: Option<u32>,
    },

    /// Print the cache-path for an image (debug helper)
    ThumbPath {
        src: String,
        #[arg(long, default_value_t = 420)]
        width: u32,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let cfg = load_config();

    match cli.command {
        Commands::Sync {
            root,
            no_thumbs,
            thumb_policy,
            human,
        } => {
            let root = root.unwrap_or_else(|| cfg.root.clone());
            let root_path = paths::expand_tilde(&root);
            if !root_path.is_dir() {
                bail!("Wallpaper root does not exist: {}", root_path.display());
            }
            let policy = if no_thumbs {
                Some("off".to_string())
            } else {
                thumb_policy
            };
            let conn = scanner::open_db_writable()?;
            // max performance: use a wider busy timeout for concurrent GUI access
            let res = scanner::sync_index(&conn, &cfg, &root_path, policy.as_deref())?;
            if human {
                println!(
                    "Indexed {} images in {} galleries ({} changed, {} removed, {} thumbs built, {} failed)",
                    res.total, res.galleries, res.indexed_changed, res.removed, res.thumbs_built, res.thumbs_failed
                );
            } else {
                println!("{}", serde_json::to_string_pretty(&res)?);
            }
        }

        Commands::Warm {
            gallery,
            thumb_width,
            hi_width,
            skip_hi,
            workers,
            limit,
        } => {
            let conn = scanner::open_db_writable()?;
            let cpu = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4);
            let workers = if workers == 0 {
                cpu.clamp(2, 8)
            } else {
                workers
            };
            let opts = WarmOptions {
                gallery,
                thumb_width,
                hi_width,
                skip_hi,
                workers,
                limit,
            };
            let last = std::sync::Mutex::new((0usize, std::time::Instant::now()));
            let progress = move |done: usize, total: usize| {
                let mut st = last.lock().unwrap();
                if done == total || done % 100 == 0 || st.1.elapsed() > Duration::from_millis(500) {
                    eprint!("\rWarming {done}/{total}");
                    use std::io::Write;
                    let _ = std::io::stderr().flush();
                    st.0 = done;
                    st.1 = std::time::Instant::now();
                }
            };
            let res = warm_cache(&conn, &cfg, &opts, Some(&progress))?;
            eprintln!();
            println!("{}", serde_json::to_string_pretty(&res)?);
        }

        Commands::Prune {
            max_thumbs_gb,
            max_hi_gb,
            vacuum,
            dry_run,
        } => {
            let mt = max_thumbs_gb.unwrap_or(cfg.max_thumbs_gb);
            let mh = max_hi_gb.unwrap_or(cfg.max_hi_gb);
            let max_t = (mt.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64;
            let max_h = (mh.max(0.0) * 1024.0 * 1024.0 * 1024.0) as u64;
            let (tr, tf) = prune::prune_cache_dir(&paths::thumb_dir(), max_t, dry_run);
            let (hr, hf) = prune::prune_cache_dir(&paths::hi_dir(), max_h, dry_run);

            // SQLite hygiene: WAL checkpoint + ANALYZE (+ optional VACUUM)
            let mut db_ok = false;
            if paths::db_path().exists() {
                let conn = rusqlite::Connection::open(paths::db_path())?;
                db::init_db(&conn)?;
                prune::sqlite_maintenance(&conn, vacuum)?;
                db_ok = true;
            }
            let report = serde_json::json!({
                "dry_run": dry_run,
                "thumbs_removed": tr,
                "thumbs_freed_bytes": tf,
                "thumbs_freed_human": paths::fmt_bytes(tf),
                "hi_removed": hr,
                "hi_freed_bytes": hf,
                "hi_freed_human": paths::fmt_bytes(hf),
                "sqlite_maintained": db_ok,
                "vacuum": vacuum,
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }

        Commands::Set { path, gallery } => {
            do_set(&cfg, &path, gallery.as_deref())?;
        }

        Commands::List {
            gallery,
            page,
            limit,
            query,
        } => {
            let page_size = limit.unwrap_or(cfg.page_size).max(1);
            let _ = page_size;
            let Some(conn) = db::open_readonly()? else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "page": 1, "page_size": cfg.page_size, "total": 0, "pages": 1,
                        "policy": cfg.thumb_policy, "items": []
                    }))?
                );
                return Ok(());
            };
            let lim = limit.unwrap_or(cfg.page_size);
            let res = query_page(&conn, &cfg, &gallery, page, lim, &query)?;
            println!("{}", serde_json::to_string_pretty(&res)?);
        }

        Commands::EwwState {
            gallery,
            page,
            query,
        } => {
            let Some(conn) = db::open_readonly()? else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "galleries": [], "items": [], "page": 1, "pages": 1, "total": 0
                    }))?
                );
                return Ok(());
            };
            let gals: Vec<serde_json::Value> = db::query_galleries(&conn)?
                .into_iter()
                .map(|(name, count)| serde_json::json!({"name": name, "count": count}))
                .collect();
            let res = query_page(&conn, &cfg, &gallery, page, cfg.page_size, &query)?;
            let items: Vec<serde_json::Value> = res
                .items
                .iter()
                .map(|it| {
                    serde_json::json!({
                        "id": it.id, "gallery": it.gallery, "name": it.name,
                        "path": it.path, "thumb": it.thumb, "thumb_target": it.thumb_target
                    })
                })
                .collect();
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({
                    "galleries": gals, "items": items,
                    "page": res.page, "pages": res.pages, "total": res.total
                }))?
            );
        }

        Commands::Galleries => {
            let Some(conn) = db::open_readonly()? else {
                println!("[]");
                return Ok(());
            };
            let gals: Vec<serde_json::Value> = db::query_galleries(&conn)?
                .into_iter()
                .map(|(name, count)| serde_json::json!({"name": name, "count": count}))
                .collect();
            println!("{}", serde_json::to_string(&gals)?);
        }

        Commands::Random { gallery } => {
            let Some(conn) = db::open_readonly()? else {
                bail!("No indexed images found. Choose a folder and scan first.");
            };
            let (path_str, gal) = wallpaper::random_image(&conn, &gallery)?;
            do_set(&cfg, &path_str, Some(&gal))?;
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({"gallery": gal, "path": path_str}))?
            );
        }

        Commands::Thumb { src, dst, width } => {
            let ok = decode::write_scaled_jpeg(Path::new(&src), Path::new(&dst), width, 82).is_ok();
            println!("{}", serde_json::to_string(&serde_json::json!({"ok": ok, "thumb": dst}))?);
            if !ok {
                std::process::exit(1);
            }
        }

        Commands::GetConfig => {
            println!("{}", serde_json::to_string_pretty(&cfg)?);
        }

        Commands::SetConfig {
            root,
            mode,
            outputs,
            rotate_minutes,
            thumb_policy,
            page_size,
            thumb_width,
            hi_cache_enabled,
            pixmap_cache_mb,
        } => {
            let mut c = cfg.clone();
            if let Some(v) = root { c.root = v; }
            if let Some(v) = mode { c.mode = v; }
            if let Some(v) = outputs { c.outputs = v; }
            if let Some(v) = rotate_minutes { c.rotate_minutes = v.max(0); }
            if let Some(v) = thumb_policy { c.thumb_policy = v; }
            if let Some(v) = page_size { c.page_size = v.clamp(12, 240); }
            if let Some(v) = thumb_width { c.thumb_width = v.max(64); }
            if let Some(v) = hi_cache_enabled { c.hi_cache_enabled = v; }
            if let Some(v) = pixmap_cache_mb { c.pixmap_cache_mb = v.clamp(64, 2048); }
            save_config(&c)?;
            println!("{}", serde_json::to_string_pretty(&c)?);
        }

        Commands::ThumbPath { src, width } => {
            println!("{}", omarchy_walls_core::cache::thumb_path(&src, width).display());
        }
    }
    Ok(())
}

fn do_set(cfg: &AppConfig, path_str: &str, gallery: Option<&str>) -> Result<()> {
    wallpaper::apply_wallpaper(path_str, &cfg.mode, &cfg.outputs, gallery)
        .with_context(|| format!("failed to apply wallpaper {path_str}"))?;
    println!(
        "{}",
        serde_json::to_string(&serde_json::json!({
            "ok": true, "path": path_str,
            "gallery": gallery.unwrap_or("")
        }))?
    );
    Ok(())
}
