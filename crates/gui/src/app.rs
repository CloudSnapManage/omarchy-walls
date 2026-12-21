//! Application state, event loop, background tasks and top-level chrome.

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, ComboBox, Context, CornerRadius, Frame, Id, Key,
    Layout, Margin, Modifiers, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TextureOptions, Ui, Vec2,
};
use omarchy_walls_core::config::{load_config, save_config, AppConfig};
use omarchy_walls_core::scanner::SyncResult;
use omarchy_walls_core::warm::{warm_cache, WarmOptions, WarmResult};
use omarchy_walls_core::{cache, db, paths, scanner, state::AppState, wallpaper};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::decode_pool::{DecodeJob, DecodeKey, DecodePool, Tier};
use crate::texcache::TexCache;

pub const HI_WIDTH: u32 = 1280;
pub const FULL_WIDTH: u32 = 3840;
pub const MIN_ZOOM: f32 = 0.08;
pub const MAX_ZOOM: f32 = 2.5;

pub const C_BG: Color32 = Color32::from_rgb(0x11, 0x12, 0x13);
pub const C_TOP: Color32 = Color32::from_rgb(0x16, 0x17, 0x19);
pub const C_SURFACE: Color32 = Color32::from_rgb(0x1b, 0x1d, 0x20);
pub const C_SURFACE2: Color32 = Color32::from_rgb(0x26, 0x29, 0x2d);
pub const C_SURFACE3: Color32 = Color32::from_rgb(0x2f, 0x33, 0x38);
pub const C_SLOT: Color32 = Color32::from_rgb(0x19, 0x1b, 0x1e);
pub const C_BORDER: Color32 = Color32::from_rgb(0x30, 0x34, 0x39);
pub const C_BORDER_STRONG: Color32 = Color32::from_rgb(0x44, 0x49, 0x50);
pub const C_INPUT: Color32 = Color32::from_rgb(0x13, 0x15, 0x17);
pub const C_TEXT: Color32 = Color32::from_rgb(0xed, 0xef, 0xf2);
pub const C_MUTED: Color32 = Color32::from_rgb(0x98, 0x9e, 0xa6);
pub const C_ACCENT: Color32 = Color32::from_rgb(0x8a, 0xb4, 0xf8);
pub const C_ACCENT_HOVER: Color32 = Color32::from_rgb(0x9e, 0xc2, 0xfb);
pub const C_ACCENT_SOFT: Color32 = Color32::from_rgb(0x22, 0x33, 0x4b);
pub const C_ACCENT_TEXT: Color32 = Color32::from_rgb(0x0b, 0x2a, 0x55);
pub const C_DANGER: Color32 = Color32::from_rgb(0xf2, 0x8b, 0x82);
pub const C_FAV: Color32 = Color32::from_rgb(0xf2, 0x8b, 0x82);
pub const C_OK: Color32 = Color32::from_rgb(0x8f, 0xc7, 0xa2);

pub fn configure_theme(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = C_BG;
    visuals.window_fill = C_SURFACE;
    visuals.window_stroke = Stroke::new(1.0, C_BORDER);
    visuals.extreme_bg_color = C_INPUT;
    visuals.faint_bg_color = C_SURFACE;
    visuals.override_text_color = Some(C_TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(0x2b, 0x42, 0x63);
    visuals.selection.stroke = Stroke::new(1.0, C_ACCENT);
    visuals.hyperlink_color = C_ACCENT;
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.widgets.noninteractive.bg_fill = C_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, C_BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, C_TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);
    visuals.widgets.inactive.bg_fill = C_SURFACE2;
    visuals.widgets.inactive.weak_bg_fill = C_SURFACE2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, C_BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, C_TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.bg_fill = C_SURFACE3;
    visuals.widgets.hovered.weak_bg_fill = C_SURFACE3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, C_BORDER_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.25, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.bg_fill = Color32::from_rgb(0x3b, 0x41, 0x48);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x3b, 0x41, 0x48);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, C_ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.25, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    visuals.widgets.open.bg_fill = C_SURFACE2;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, C_BORDER_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, C_TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::same(7);
    ctx.set_visuals(visuals);
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(11.0, 5.0);
        style.spacing.interact_size = vec2(36.0, 30.0);
        style.spacing.icon_width = 16.0;
        style.spacing.icon_width_inner = 10.0;
        style.spacing.combo_width = 0.0;
        style.spacing.tooltip_width = 320.0;
        style.animation_time = 0.12;
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(13.5));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.0));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(11.5));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
        style.text_styles.insert(
            egui::TextStyle::Monospace,
            egui::FontId::monospace(12.0),
        );
    });
}

#[derive(Clone)]
pub struct ImageMeta {
    pub id: i64,
    pub gallery: String,
    pub path: String,
    pub name: String,
    pub thumb_path: String,
    pub size: u64,
    pub hay: String,
    pub tint: Color32,
}

fn tint_for(path: &str) -> Color32 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let r = 26 + ((h >> 8) % 38) as u8;
    let g = 28 + ((h >> 18) % 36) as u8;
    let b = 32 + ((h >> 28) % 42) as u8;
    Color32::from_rgb(r, g, b)
}

pub fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Copy)]
pub struct GridLayout {
    pub card_w: f32,
    pub thumb_h: f32,
    pub cell_h: f32,
    pub gap: f32,
    pub cols: usize,
    pub rows: usize,
    pub row_h: f32,
    pub content_h: f32,
}

impl GridLayout {
    pub fn compute(width: f32, zoom: f32, show_captions: bool, total: usize) -> Self {
        let card_w = (180.0 * zoom).max(6.0);
        let gap = (8.0 * zoom.sqrt()).clamp(1.5, 12.0);
        let thumb_h = (card_w * 9.0 / 16.0).round().max(5.0);
        let cap_h = if show_captions && card_w >= 88.0 {
            18.0
        } else {
            0.0
        };
        let cell_h = thumb_h + cap_h;
        let row_h = cell_h + gap;
        let cols = (((width + gap) / (card_w + gap)).floor() as usize).max(1);
        let rows = total.div_ceil(cols.max(1));
        let content_h = if total == 0 {
            0.0
        } else {
            rows as f32 * row_h + gap
        };
        Self {
            card_w,
            thumb_h,
            cell_h,
            gap,
            cols,
            rows,
            row_h,
            content_h,
        }
    }

    pub fn item_at(
        &self,
        pos: Pos2,
        grid_rect: Rect,
        scroll_y: f32,
        total: usize,
    ) -> Option<usize> {
        if !grid_rect.contains(pos) {
            return None;
        }
        let col = ((pos.x - grid_rect.left()) / (self.card_w + self.gap)).floor() as isize;
        let cy = scroll_y + (pos.y - grid_rect.top());
        let row = (cy / self.row_h).floor() as isize;
        if col < 0 || row < 0 || col as usize >= self.cols {
            return None;
        }
        let idx = row as usize * self.cols + col as usize;
        if idx < total {
            Some(idx)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Ok,
    Error,
}

pub struct Toast {
    pub msg: String,
    pub kind: ToastKind,
    pub created: f64,
}

pub struct PreviewState {
    /// Image indices (into `WallsApp::images`) in current view order.
    pub order: Vec<usize>,
    pub pos: usize,
    pub zoom: f32,
    pub pan: Vec2,
    pub opened_at: f64,
    pub last_activity: f64,
    pub full_requested: bool,
}

#[derive(Default, Clone, Copy)]
pub struct DiskUsage {
    pub thumbs_bytes: u64,
    pub thumbs_files: u64,
    pub hi_bytes: u64,
    pub hi_files: u64,
    pub db_bytes: u64,
}

pub enum AppEvent {
    Progress {
        label: String,
        done: usize,
        total: usize,
    },
    Library {
        images: Vec<ImageMeta>,
        favorites: HashSet<String>,
        error: Option<String>,
    },
    SyncDone(Result<SyncResult, String>),
    WarmDone(Result<WarmResult, String>),
    ApplyDone {
        path: String,
        result: Result<(), String>,
    },
    Disk(DiskUsage),
    Cleared {
        label: String,
        files: usize,
        bytes: u64,
        tier: Option<Tier>,
    },
    Orphans {
        removed: usize,
        bytes: u64,
    },
    ResetDone(Result<(), String>),
}

pub struct WallsApp {
    pub cfg: AppConfig,
    pub images: Vec<ImageMeta>,
    pub favorites: HashSet<String>,
    pub filtered: Vec<usize>,
    pub galleries: Vec<(String, usize)>,
    pub active_chip: String,
    pub search_text: String,
    pub debounced_query: String,
    pub search_changed_at: f64,
    pub loading: bool,
    pub library_loaded_once: bool,
    pub library_error: Option<String>,

    pub pool: DecodePool,
    pub cache: TexCache,
    pub failed: HashSet<DecodeKey>,

    pub zoom: f32,
    pub scroll_y: f32,
    pub pending_restore: Option<usize>,
    pub last_scroll_at: f64,
    pub last_grid_size: Vec2,
    pub hovered: Option<usize>,
    pub hover_start: Option<f64>,
    pub selected: Option<usize>,
    pub visible_start: usize,

    pub preview: Option<PreviewState>,
    pub settings_open: bool,
    pub settings_confirm_reset: bool,
    pub cheat_open: bool,
    pub toasts: Vec<Toast>,
    pub task_running: Option<String>,
    pub task_progress: Option<(String, usize, usize)>,
    pub disk: Option<DiskUsage>,

    evt_tx: Sender<AppEvent>,
    evt_rx: Receiver<AppEvent>,

    pub current_wallpaper: Option<String>,
    pub state_snapshot: AppState,
    pub state_mtime: Option<SystemTime>,
    last_state_check: f64,
    pub last_pointer: Option<Pos2>,
    pub auto_rotate_last: Instant,
    pub fullscreen: bool,
    pub cfg_dirty_at: Option<f64>,

    pub grid_fade_start: f64,
    pub grid_bucket_last: u32,
    pub grid_tex_allowed: bool,
}

pub fn load_library(thumb_width: u32) -> Result<(Vec<ImageMeta>, HashSet<String>), String> {
    let Some(conn) = db::open_readonly().map_err(|e| e.to_string())? else {
        return Ok((Vec::new(), HashSet::new()));
    };
    let rows = db::all_images(&conn).map_err(|e| e.to_string())?;
    let favs = db::favorite_paths(&conn).unwrap_or_default();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let name = r.path.rsplit('/').next().unwrap_or(&r.path).to_string();
        let thumb_path = r
            .thumb_path
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| cache::thumb_path(&r.path, thumb_width).to_string_lossy().to_string());
        let hay = format!("{} {} {}", r.path, r.gallery, name).to_lowercase();
        let tint = tint_for(&r.path);
        out.push(ImageMeta {
            id: r.id,
            gallery: r.gallery,
            path: r.path,
            name,
            thumb_path,
            size: r.size.max(0) as u64,
            hay,
            tint,
        });
    }
    Ok((out, favs))
}

impl WallsApp {
    pub fn new(ctx: &Context) -> Self {
        let cfg = load_config();
        let state = AppState::load();
        let (evt_tx, evt_rx) = channel();
        let workers = (cfg.scan_workers as usize).clamp(2, 6);
        let pool = DecodePool::new(ctx.clone(), workers);
        let cache = TexCache::new(cfg.pixmap_cache_mb);
        let mut active_chip = state
            .last_gallery
            .clone()
            .unwrap_or_else(|| "__all__".to_string());
        if !active_chip.starts_with("__") {
            // validated once the library loads
        }
        if active_chip.is_empty() {
            active_chip = "__all__".to_string();
        }
        let app = Self {
            cfg,
            images: Vec::new(),
            favorites: HashSet::new(),
            filtered: Vec::new(),
            galleries: Vec::new(),
            active_chip,
            search_text: String::new(),
            debounced_query: String::new(),
            search_changed_at: 0.0,
            loading: true,
            library_loaded_once: false,
            library_error: None,
            pool,
            cache,
            failed: HashSet::new(),
            zoom: 1.0,
            scroll_y: 0.0,
            pending_restore: None,
            last_scroll_at: -10.0,
            last_grid_size: Vec2::new(1000.0, 700.0),
            hovered: None,
            hover_start: None,
            selected: None,
            visible_start: 0,
            preview: None,
            settings_open: false,
            settings_confirm_reset: false,
            cheat_open: false,
            toasts: Vec::new(),
            task_running: None,
            task_progress: None,
            disk: None,
            evt_tx,
            evt_rx,
            current_wallpaper: state.current.clone(),
            state_snapshot: state,
            state_mtime: None,
            last_state_check: 0.0,
            last_pointer: None,
            auto_rotate_last: Instant::now(),
            fullscreen: false,
            cfg_dirty_at: None,
            grid_fade_start: -10.0,
            grid_bucket_last: 0,
            grid_tex_allowed: true,
        };
        Self::spawn_library_load(app.evt_tx.clone(), app.cfg.thumb_width);
        app
    }

    fn spawn_library_load(tx: Sender<AppEvent>, thumb_width: u32) {
        std::thread::spawn(move || {
            let (images, favorites, error) = match load_library(thumb_width) {
                Ok((i, f)) => (i, f, None),
                Err(e) => (Vec::new(), HashSet::new(), Some(e)),
            };
            let _ = tx.send(AppEvent::Library {
                images,
                favorites,
                error,
            });
        });
    }

    pub fn toast(&mut self, msg: impl Into<String>, kind: ToastKind, now: f64) {
        self.toasts.push(Toast {
            msg: msg.into(),
            kind,
            created: now,
        });
        if self.toasts.len() > 5 {
            let drop = self.toasts.len() - 5;
            self.toasts.drain(0..drop);
        }
    }

    pub fn refresh_galleries(&mut self) {
        let mut map: BTreeMap<String, usize> = BTreeMap::new();
        for im in &self.images {
            *map.entry(im.gallery.clone()).or_insert(0) += 1;
        }
        let mut v: Vec<(String, usize)> = map.into_iter().collect();
        v.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        self.galleries = v;
    }

    pub fn rebuild_filtered(&mut self) {
        let q = self.debounced_query.to_lowercase();
        let chip = self.active_chip.clone();
        self.filtered.clear();
        if !q.is_empty() {
            for (i, im) in self.images.iter().enumerate() {
                if im.hay.contains(&q) {
                    self.filtered.push(i);
                }
            }
        } else if chip == "__all__" {
            self.filtered.extend(0..self.images.len());
        } else if chip == "__favorites__" {
            for (i, im) in self.images.iter().enumerate() {
                if self.favorites.contains(&im.path) {
                    self.filtered.push(i);
                }
            }
        } else {
            for (i, im) in self.images.iter().enumerate() {
                if im.gallery == chip {
                    self.filtered.push(i);
                }
            }
        }
        self.pool.bump_generation();
        self.scroll_y = 0.0;
        self.hovered = None;
        self.hover_start = None;
        self.visible_start = 0;
    }

    pub fn request_thumb(&mut self, meta_idx: usize, width: u32) {
        let Some(m) = self.images.get(meta_idx) else {
            return;
        };
        let key = DecodeKey {
            tier: Tier::Thumb,
            path: m.path.clone(),
            width,
        };
        if self.failed.contains(&key) || self.cache.contains(&key) || self.pool.is_pending(&key) {
            return;
        }
        let thumb_path = PathBuf::from(&m.thumb_path);
        self.pool.request(
            DecodeJob {
                key,
                gen: self.pool.generation(),
                thumb_path,
                thumb_width: self.cfg.thumb_width,
                policy: self.cfg.thumb_policy.clone(),
                hi_enabled: self.cfg.hi_cache_enabled,
            },
            false,
        );
    }

    pub fn request_thumb_path(&mut self, path: &str, thumb_path: &str, width: u32) {
        let key = DecodeKey {
            tier: Tier::Thumb,
            path: path.to_string(),
            width,
        };
        if self.failed.contains(&key) || self.cache.contains(&key) || self.pool.is_pending(&key) {
            return;
        }
        self.pool.request(
            DecodeJob {
                key,
                gen: self.pool.generation(),
                thumb_path: PathBuf::from(thumb_path),
                thumb_width: self.cfg.thumb_width,
                policy: self.cfg.thumb_policy.clone(),
                hi_enabled: self.cfg.hi_cache_enabled,
            },
            true,
        );
    }

    pub fn request_hi(&mut self, path: &str) {
        let key = DecodeKey {
            tier: Tier::Hi,
            path: path.to_string(),
            width: HI_WIDTH,
        };
        if self.failed.contains(&key) || self.cache.contains(&key) || self.pool.is_pending(&key) {
            return;
        }
        self.pool.request(
            DecodeJob {
                key,
                gen: self.pool.generation(),
                thumb_path: PathBuf::new(),
                thumb_width: self.cfg.thumb_width,
                policy: self.cfg.thumb_policy.clone(),
                hi_enabled: self.cfg.hi_cache_enabled,
            },
            true,
        );
    }

    pub fn request_full(&mut self, path: &str) {
        let key = DecodeKey {
            tier: Tier::Full,
            path: path.to_string(),
            width: FULL_WIDTH,
        };
        if self.failed.contains(&key) || self.cache.contains(&key) || self.pool.is_pending(&key) {
            return;
        }
        self.pool.request(
            DecodeJob {
                key,
                gen: self.pool.generation(),
                thumb_path: PathBuf::new(),
                thumb_width: self.cfg.thumb_width,
                policy: self.cfg.thumb_policy.clone(),
                hi_enabled: self.cfg.hi_cache_enabled,
            },
            true,
        );
    }

    pub fn toggle_favorite_by_image(&mut self, image_idx: usize, now: f64) {
        if self.task_running.is_some() {
            self.toast("Busy — wait for the current task first", ToastKind::Info, now);
            return;
        }
        let Some(meta) = self.images.get(image_idx).cloned() else {
            return;
        };
        let res = scanner::open_db_writable()
            .and_then(|conn| wallpaper::toggle_favorite(&conn, &meta.path).map_err(Into::into));
        match res {
            Ok(is_fav) => {
                if is_fav {
                    self.favorites.insert(meta.path.clone());
                } else {
                    self.favorites.remove(&meta.path);
                }
                if self.active_chip == "__favorites__" && self.debounced_query.is_empty() {
                    let sy = self.scroll_y;
                    self.rebuild_filtered();
                    self.scroll_y = sy;
                }
                self.toast(
                    if is_fav {
                        format!("♥ Added to favorites: {}", meta.name)
                    } else {
                        format!("Removed from favorites: {}", meta.name)
                    },
                    ToastKind::Info,
                    now,
                );
            }
            Err(e) => self.toast(format!("Favorite failed: {e:#}"), ToastKind::Error, now),
        }
    }

    pub fn reload_state(&mut self) {
        let st = AppState::load();
        self.current_wallpaper = st.current.clone();
        self.state_snapshot.current = st.current;
        self.state_snapshot.gallery = st.gallery;
        self.state_snapshot.updated_at = st.updated_at;
        self.state_mtime = std::fs::metadata(paths::state_path())
            .ok()
            .and_then(|m| m.modified().ok());
    }

    pub fn save_session(&mut self) {
        if !self.cfg.remember_position {
            return;
        }
        let mut st = AppState::load();
        st.last_gallery = Some(self.active_chip.clone());
        let page_size = self.cfg.page_size.max(1) as usize;
        let page = (self.visible_start / page_size) as u32 + 1;
        st.last_page = page.max(1);
        self.state_snapshot.last_gallery = st.last_gallery.clone();
        self.state_snapshot.last_page = st.last_page;
        let _ = st.save();
    }

    pub fn open_settings(&mut self, now: f64) {
        self.settings_open = true;
        self.settings_confirm_reset = false;
        self.spawn_disk_usage();
        let _ = now;
    }

    pub fn spawn_disk_usage(&mut self) {
        let tx = self.evt_tx.clone();
        std::thread::spawn(move || {
            let usage = compute_disk_usage();
            let _ = tx.send(AppEvent::Disk(usage));
        });
    }

    pub fn spawn_sync(&mut self) {
        if self.task_running.is_some() {
            return;
        }
        let cfg = self.cfg.clone();
        let tx = self.evt_tx.clone();
        self.task_running = Some("Syncing library…".into());
        self.task_progress = None;
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<SyncResult> {
                let root = paths::expand_tilde(&cfg.root);
                if !root.is_dir() {
                    anyhow::bail!("Root folder not found: {}", root.display());
                }
                let conn = scanner::open_db_writable()?;
                scanner::sync_index(&conn, &cfg, &root, None)
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AppEvent::SyncDone(res));
        });
    }

    pub fn spawn_warm(&mut self) {
        if self.task_running.is_some() {
            return;
        }
        let cfg = self.cfg.clone();
        let tx = self.evt_tx.clone();
        self.task_running = Some("Warming cache…".into());
        self.task_progress = None;
        std::thread::spawn(move || {
            let res = (|| -> anyhow::Result<WarmResult> {
                let conn = scanner::open_db_writable()?;
                let opts = WarmOptions {
                    gallery: "__all__".into(),
                    thumb_width: cfg.thumb_width,
                    hi_width: HI_WIDTH,
                    skip_hi: !cfg.hi_cache_enabled,
                    workers: cfg.scan_workers.max(1) as usize,
                    limit: None,
                };
                let tx2 = tx.clone();
                let progress = move |done: usize, total: usize| {
                    if done == total || done % 100 == 0 {
                        let _ = tx2.send(AppEvent::Progress {
                            label: "Warming cache…".into(),
                            done,
                            total,
                        });
                    }
                };
                warm_cache(&conn, &cfg, &opts, Some(&progress))
            })()
            .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AppEvent::WarmDone(res));
        });
    }

    pub fn spawn_apply(&mut self, path: String, gallery: String) {
        let mode = self.cfg.mode.clone();
        let outputs = self.cfg.outputs.clone();
        let tx = self.evt_tx.clone();
        self.task_running = Some("Setting wallpaper…".into());
        self.task_progress = None;
        std::thread::spawn(move || {
            let result = wallpaper::apply_wallpaper(&path, &mode, &outputs, Some(&gallery))
                .map_err(|e| format!("{e:#}"));
            let _ = tx.send(AppEvent::ApplyDone { path, result });
        });
    }

    pub fn shuffle(&mut self, now: f64, auto: bool) {
        if self.task_running.is_some() {
            if !auto {
                self.toast("Busy — wait for the current task first", ToastKind::Info, now);
            }
            return;
        }
        let pool: Vec<usize> = if self.filtered.is_empty() {
            (0..self.images.len()).collect()
        } else {
            self.filtered.clone()
        };
        if pool.is_empty() {
            self.toast("No images to shuffle", ToastKind::Info, now);
            return;
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(0);
        let idx = nanos % pool.len();
        let meta = self.images[pool[idx]].clone();
        self.spawn_apply(meta.path, meta.gallery);
    }

    pub fn spawn_clear(&mut self, what: &'static str, tier: Option<Tier>) {
        if self.task_running.is_some() {
            return;
        }
        self.task_running = Some(format!("Clearing {what}…"));
        self.task_progress = None;
        let tx = self.evt_tx.clone();
        std::thread::spawn(move || {
            let dir = match what {
                "thumbnails" => paths::thumb_dir(),
                "hi-res cache" => paths::hi_dir(),
                _ => PathBuf::new(),
            };
            let (files, bytes) = clear_dir(&dir);
            let _ = tx.send(AppEvent::Cleared {
                label: format!("Cleared {what}"),
                files,
                bytes,
                tier,
            });
        });
    }

    pub fn spawn_prune_orphans(&mut self) {
        if self.task_running.is_some() {
            return;
        }
        let thumb_width = self.cfg.thumb_width;
        let tx = self.evt_tx.clone();
        self.task_running = Some("Pruning orphan cache files…".into());
        self.task_progress = None;
        std::thread::spawn(move || match prune_orphans(thumb_width) {
            Ok((removed, bytes)) => {
                let _ = tx.send(AppEvent::Orphans { removed, bytes });
            }
            Err(e) => {
                let _ = tx.send(AppEvent::Orphans {
                    removed: 0,
                    bytes: 0,
                });
                log::warn!("prune orphans failed: {e}");
            }
        });
    }

    pub fn spawn_reset(&mut self) {
        if self.task_running.is_some() {
            return;
        }
        let tx = self.evt_tx.clone();
        self.task_running = Some("Resetting index & state…".into());
        self.task_progress = None;
        std::thread::spawn(move || {
            let res = (|| -> Result<(), String> {
                let dbp = paths::db_path();
                let files = [
                    dbp.clone(),
                    PathBuf::from(format!("{}-wal", dbp.display())),
                    PathBuf::from(format!("{}-shm", dbp.display())),
                    paths::state_path(),
                ];
                for p in files {
                    match std::fs::remove_file(&p) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(format!("remove {}: {e}", p.display())),
                    }
                }
                Ok(())
            })();
            let _ = tx.send(AppEvent::ResetDone(res));
        });
    }

    fn handle_poll(&mut self, ctx: &Context, now: f64) {
        while let Ok(ev) = self.evt_rx.try_recv() {
            match ev {
                AppEvent::Progress { label, done, total } => {
                    self.task_running = Some(label.clone());
                    self.task_progress = Some((label, done, total));
                    ctx.request_repaint();
                }
                AppEvent::Library {
                    images,
                    favorites,
                    error,
                } => {
                    let first_load = !self.library_loaded_once;
                    let old_scroll = self.scroll_y;
                    self.images = images;
                    self.favorites = favorites;
                    self.loading = false;
                    self.library_loaded_once = true;
                    self.library_error = error;
                    self.refresh_galleries();
                    if !self.active_chip.starts_with("__")
                        && !self.galleries.iter().any(|(g, _)| g == &self.active_chip)
                    {
                        self.active_chip = "__all__".to_string();
                    }
                    let want_restore = first_load
                        && self.cfg.remember_position
                        && self.state_snapshot.last_page > 1
                        && self
                            .state_snapshot
                            .last_gallery
                            .as_deref()
                            .map(|g| g == self.active_chip)
                            .unwrap_or(false);
                    self.rebuild_filtered();
                    if want_restore && !self.filtered.is_empty() {
                        let idx = (self.state_snapshot.last_page.saturating_sub(1)
                            * self.cfg.page_size.max(1)) as usize;
                        self.pending_restore = Some(idx.min(self.filtered.len() - 1));
                    } else if !first_load && old_scroll > 0.0 {
                        self.scroll_y = old_scroll;
                    }
                    self.spawn_disk_usage();
                    ctx.request_repaint();
                }
                AppEvent::SyncDone(res) => {
                    self.task_running = None;
                    self.task_progress = None;
                    match res {
                        Ok(r) => {
                            self.toast(
                                format!(
                                    "Synced {} images · {} galleries ({} new/changed, {} removed, {} thumbs built)",
                                    r.total, r.galleries, r.indexed_changed, r.removed, r.thumbs_built
                                ),
                                ToastKind::Ok,
                                now,
                            );
                            Self::spawn_library_load(self.evt_tx.clone(), self.cfg.thumb_width);
                        }
                        Err(e) => self.toast(format!("Sync failed: {e}"), ToastKind::Error, now),
                    }
                    ctx.request_repaint();
                }
                AppEvent::WarmDone(res) => {
                    self.task_running = None;
                    self.task_progress = None;
                    match res {
                        Ok(r) => self.toast(
                            format!(
                                "Warmed cache: {} thumbs built, {} hi-res built ({} skipped, {} failed)",
                                r.thumbs_built, r.hi_built, r.thumbs_skipped + r.hi_skipped, r.failed
                            ),
                            if r.failed > 0 {
                                ToastKind::Info
                            } else {
                                ToastKind::Ok
                            },
                            now,
                        ),
                        Err(e) => self.toast(format!("Warm failed: {e}"), ToastKind::Error, now),
                    }
                    ctx.request_repaint();
                }
                AppEvent::ApplyDone { path, result } => {
                    self.task_running = None;
                    self.task_progress = None;
                    match result {
                        Ok(()) => {
                            let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                            self.toast(format!("Wallpaper set: {name}"), ToastKind::Ok, now);
                            self.reload_state();
                        }
                        Err(e) => {
                            self.toast(format!("Set wallpaper failed: {e}"), ToastKind::Error, now)
                        }
                    }
                    ctx.request_repaint();
                }
                AppEvent::Disk(d) => {
                    self.disk = Some(d);
                    ctx.request_repaint();
                }
                AppEvent::Cleared {
                    label,
                    files,
                    bytes,
                    tier,
                } => {
                    self.task_running = None;
                    self.task_progress = None;
                    if let Some(t) = tier {
                        self.cache.remove_tier(t);
                    }
                    self.failed.clear();
                    self.toast(
                        format!("{label}: removed {} files ({})", files, paths::fmt_bytes(bytes)),
                        ToastKind::Ok,
                        now,
                    );
                    self.spawn_disk_usage();
                    ctx.request_repaint();
                }
                AppEvent::Orphans { removed, bytes } => {
                    self.task_running = None;
                    self.task_progress = None;
                    self.toast(
                        format!(
                            "Pruned {} orphan cache files ({})",
                            removed,
                            paths::fmt_bytes(bytes)
                        ),
                        ToastKind::Ok,
                        now,
                    );
                    self.spawn_disk_usage();
                    ctx.request_repaint();
                }
                AppEvent::ResetDone(res) => {
                    self.task_running = None;
                    self.task_progress = None;
                    match res {
                        Ok(()) => {
                            self.pool.bump_generation();
                            self.cache.clear();
                            self.failed.clear();
                            self.images.clear();
                            self.favorites.clear();
                            self.filtered.clear();
                            self.galleries.clear();
                            self.preview = None;
                            self.selected = None;
                            self.pending_restore = None;
                            self.hovered = None;
                            self.hover_start = None;
                            self.library_loaded_once = true;
                            self.active_chip = "__all__".to_string();
                            self.debounced_query.clear();
                            self.search_text.clear();
                            self.search_changed_at = 0.0;
                            self.state_snapshot = AppState::default();
                            self.current_wallpaper = None;
                            self.state_mtime = None;
                            self.toast(
                                "Index, favorites, and state reset. Click Sync Now to rebuild.",
                                ToastKind::Ok,
                                now,
                            );
                            self.spawn_disk_usage();
                        }
                        Err(e) => self.toast(format!("Reset failed: {e}"), ToastKind::Error, now),
                    }
                    ctx.request_repaint();
                }
            }
        }

        // Decode results → GPU textures (UI thread only uploads; never decodes).
        while let Some(out) = self.pool.try_recv() {
            if !self.pool.accept(&out.key) {
                continue;
            }
            match out.data {
                Ok((rgba, w, h)) => {
                    if w == 0 || h == 0 {
                        continue;
                    }
                    let img = egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        &rgba,
                    );
                    let handle = ctx.load_texture(
                        format!("{:?}:{}:{}", out.key.tier, out.key.path, out.key.width),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.cache.insert(out.key, handle, w, h);
                    ctx.request_repaint();
                }
                Err(e) => {
                    log::debug!("decode failed {:?}: {e}", out.key);
                    self.failed.insert(out.key);
                }
            }
        }
    }

    pub fn begin_frame(&mut self, ctx: &Context, now: f64) {
        self.handle_poll(ctx, now);
        // Keep texture cap in sync with settings slider.
        self.cache.set_cap_mb(self.cfg.pixmap_cache_mb);

        // Debounced library-wide search.
        if self.search_text != self.debounced_query
            && now - self.search_changed_at >= 0.22
            && self.search_changed_at > 0.0
        {
            self.debounced_query = self.search_text.clone();
            self.search_changed_at = 0.0;
            self.rebuild_filtered();
        }

        // Auto-rotate timer.
        if self.cfg.rotate_minutes > 0 && self.preview.is_none() && self.task_running.is_none() {
            let dur = Duration::from_secs((self.cfg.rotate_minutes.max(1) as u64) * 60);
            if self.auto_rotate_last.elapsed() >= dur {
                self.auto_rotate_last = Instant::now();
                self.shuffle(now, true);
            }
        }

        // Refresh active wallpaper from state.json (~1 Hz).
        if now - self.last_state_check > 1.0 {
            self.last_state_check = now;
            let p = paths::state_path();
            match std::fs::metadata(&p).and_then(|m| m.modified()) {
                Ok(m) => {
                    if self.state_mtime != Some(m) {
                        self.state_mtime = Some(m);
                        self.reload_state();
                    }
                }
                Err(_) => {
                    if self.current_wallpaper.is_some() {
                        self.current_wallpaper = None;
                        self.state_mtime = None;
                    }
                }
            }
        }

        // Debounced config save.
        if let Some(t) = self.cfg_dirty_at {
            if now - t > 0.35 {
                self.cfg_dirty_at = None;
                let _ = save_config(&self.cfg);
            }
        }

        self.handle_shortcuts(ctx, now);

        let needs_fast_repaint = !self.toasts.is_empty()
            || self.preview.is_some()
            || self.task_running.is_some()
            || self.pool.pending_thumbs() > 0
            || self.cfg.rotate_minutes > 0
            || (now - self.last_scroll_at) < 0.5
            || (self.search_text != self.debounced_query && self.search_changed_at > 0.0)
            || self.loading;
        if needs_fast_repaint {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(Duration::from_millis(400));
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context, now: f64) {
        let search_id = Id::new("search_box");
        let search_focused = ctx.memory(|m| m.has_focus(search_id));
        let (ctrl, shift, keys) = ctx.input(|i| {
            let k = |key: Key| i.key_pressed(key);
            (
                i.modifiers.ctrl,
                i.modifiers.shift,
                ShortcutKeys {
                    f: k(Key::F),
                    r: k(Key::R),
                    enter: k(Key::Enter),
                    esc: k(Key::Escape),
                    question: k(Key::Questionmark),
                    f11: k(Key::F11),
                    left: k(Key::ArrowLeft),
                    right: k(Key::ArrowRight),
                    num0: k(Key::Num0),
                    comma: k(Key::Comma),
                    equals: k(Key::Equals) || k(Key::Plus),
                    minus: k(Key::Minus),
                    space: k(Key::Space),
                },
            )
        });
        let _ = shift;
        let overlay_open = self.preview.is_some() || self.settings_open || self.cheat_open;
        if ctrl && keys.f {
            ctx.memory_mut(|m| m.request_focus(search_id));
            return;
        }
        if ctrl && keys.num0 {
            if shift {
                self.fit_all();
            } else {
                self.zoom = 1.0;
            }
            return;
        }
        if ctrl && keys.equals {
            self.zoom = (self.zoom * 1.12).clamp(MIN_ZOOM, MAX_ZOOM);
            return;
        }
        if ctrl && keys.minus {
            self.zoom = (self.zoom / 1.12).clamp(MIN_ZOOM, MAX_ZOOM);
            return;
        }
        if ctrl && keys.comma {
            if !self.settings_open {
                self.open_settings(now);
            }
            return;
        }
        if keys.f11 {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            return;
        }

        // Esc: overlays handle themselves via Modal::should_close; here clear search/selection.
        if keys.esc && !overlay_open {
            if !self.search_text.is_empty() {
                self.search_text.clear();
                self.debounced_query.clear();
                self.search_changed_at = 0.0;
                self.rebuild_filtered();
                if search_focused {
                    ctx.memory_mut(|m| m.surrender_focus(search_id));
                }
            } else if self.selected.is_some() && !search_focused {
                self.selected = None;
            }
            return;
        }

        // Preview navigation.
        if self.preview.is_some() && !self.settings_open && !self.cheat_open {
            if keys.left {
                self.preview_nav(-1, now);
            }
            if keys.right {
                self.preview_nav(1, now);
            }
            if keys.space {
                if let Some(pv) = self.preview.as_mut() {
                    pv.last_activity = now;
                }
            }
        }

        if search_focused {
            return;
        }

        if !overlay_open {
            if keys.f {
                let target = self.selected.or_else(|| self.visible_center_image());
                if let Some(idx) = target {
                    self.toggle_favorite_by_image(idx, now);
                }
            } else if keys.enter {
                if let Some(sel) = self.selected {
                    if let Some(pos) = self.filtered.iter().position(|&i| i == sel) {
                        self.open_preview_at_pos(pos, now);
                    }
                } else if !self.filtered.is_empty() {
                    self.open_preview_at_pos(0, now);
                }
            } else if keys.r {
                self.shuffle(now, false);
            } else if keys.question {
                self.cheat_open = true;
            }
        } else if self.preview.is_some() && !self.settings_open && !self.cheat_open {
            if keys.f {
                if let Some(pv) = &self.preview {
                    if let Some(&img_idx) = pv.order.get(pv.pos) {
                        self.toggle_favorite_by_image(img_idx, now);
                    }
                }
            } else if keys.question {
                self.cheat_open = true;
            }
        }
    }

    pub fn fit_all(&mut self) {
        let total = self.filtered.len();
        let w = self.last_grid_size.x.max(1.0);
        let h = self.last_grid_size.y.max(1.0);
        if total == 0 {
            self.zoom = 1.0;
            self.scroll_y = 0.0;
            return;
        }
        // Binary search the largest zoom (0.08x..=1.0x) whose full content
        // height fits inside the viewport.
        let fits = |z: f32| {
            let l = GridLayout::compute(w, z, self.cfg.show_captions, total);
            l.content_h <= h + 0.5
        };
        let (mut lo, mut hi) = (MIN_ZOOM, 1.0_f32);
        if fits(1.0) {
            lo = 1.0;
        } else if !fits(MIN_ZOOM) {
            lo = MIN_ZOOM;
        } else {
            for _ in 0..22 {
                let mid = (lo + hi) * 0.5;
                if fits(mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
        }
        self.zoom = lo.clamp(MIN_ZOOM, 1.0);
        self.scroll_y = 0.0;
    }

    fn visible_center_image(&mut self) -> Option<usize> {
        self.filtered.get(self.visible_start).copied()
    }

    pub fn open_preview_at_pos(&mut self, pos: usize, now: f64) {
        if self.filtered.is_empty() {
            return;
        }
        let order = self.filtered.clone();
        let pos = pos.min(order.len() - 1);
        self.pool.bump_generation();
        self.preview = Some(PreviewState {
            order,
            pos,
            zoom: 1.0,
            pan: Vec2::ZERO,
            opened_at: now,
            last_activity: now,
            full_requested: false,
        });
        self.load_preview_assets(now);
    }

    pub fn open_preview_for_image(&mut self, image_idx: usize, now: f64) {
        let order = self.filtered.clone();
        let pos = order.iter().position(|&i| i == image_idx).unwrap_or(0);
        self.pool.bump_generation();
        self.preview = Some(PreviewState {
            order,
            pos,
            zoom: 1.0,
            pan: Vec2::ZERO,
            opened_at: now,
            last_activity: now,
            full_requested: false,
        });
        self.load_preview_assets(now);
    }

    pub fn preview_nav(&mut self, delta: i32, now: f64) {
        let Some(pv) = self.preview.as_mut() else {
            return;
        };
        if pv.order.is_empty() {
            return;
        }
        let n = pv.order.len() as i32;
        let next = (pv.pos as i32 + delta).rem_euclid(n) as usize;
        pv.pos = next;
        pv.zoom = 1.0;
        pv.pan = Vec2::ZERO;
        pv.opened_at = now;
        pv.last_activity = now;
        pv.full_requested = false;
        // Cancel any queued/in-flight hi/full decode for the previous image.
        self.pool.bump_generation();
        self.load_preview_assets(now);
    }

    pub fn load_preview_assets(&mut self, _now: f64) {
        let Some((image_idx, path, thumb_path)) = self.preview.as_ref().and_then(|pv| {
            pv.order
                .get(pv.pos)
                .map(|&idx| self.images.get(idx).cloned())
                .flatten()
                .map(|m| (m.id, m.path, m.thumb_path))
        }) else {
            return;
        };
        let _ = image_idx;
        self.request_thumb_path(&path, &thumb_path, 420);
        self.request_hi(&path);
    }

    pub fn close_preview(&mut self) {
        if let Some(pv) = self.preview.take() {
            if let Some(&img_idx) = pv.order.get(pv.pos) {
                self.selected = Some(img_idx);
            }
            self.pool.bump_generation();
            self.hover_start = None;
        }
    }

    fn top_bar_ui(&mut self, ui: &mut Ui, now: f64) {
        let row_w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let (mark_rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            let mp = ui.painter();
            mp.rect_filled(mark_rect, CornerRadius::same(5), C_ACCENT_SOFT);
            mp.rect_stroke(
                mark_rect,
                CornerRadius::same(5),
                Stroke::new(1.0, Color32::from_rgb(0x4a, 0x67, 0x93)),
                egui::StrokeKind::Inside,
            );
            mp.circle_filled(mark_rect.min + vec2(6.0, 6.5), 1.8, C_ACCENT);
            mp.line_segment(
                [
                    mark_rect.min + vec2(3.5, 14.5),
                    mark_rect.min + vec2(8.5, 9.0),
                ],
                Stroke::new(1.4, C_ACCENT),
            );
            mp.line_segment(
                [
                    mark_rect.min + vec2(8.5, 9.0),
                    mark_rect.min + vec2(11.5, 12.5),
                ],
                Stroke::new(1.4, C_ACCENT),
            );
            mp.line_segment(
                [
                    mark_rect.min + vec2(11.5, 12.5),
                    mark_rect.min + vec2(15.5, 8.0),
                ],
                Stroke::new(1.4, C_ACCENT),
            );
            ui.add_space(1.0);
            ui.label(RichText::new("Omarchy Walls").size(14.0).strong().color(C_TEXT));
            ui.add_space(8.0);

            let search_w = (row_w - 540.0).clamp(140.0, 420.0);
            let search_id = Id::new("search_box");
            let resp = ui.add(
                TextEdit::singleline(&mut self.search_text)
                    .id(search_id)
                    .hint_text("Search filenames, tags, paths…")
                    .desired_width(search_w)
                    .margin(Margin::symmetric(10, 5)),
            );
            if resp.changed() {
                self.search_changed_at = now;
                if self.search_text.is_empty() {
                    self.debounced_query.clear();
                    self.search_changed_at = 0.0;
                    self.rebuild_filtered();
                }
            }
            if resp.has_focus()
                && ui
                    .ctx()
                    .input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
            {
                self.search_text.clear();
                self.debounced_query.clear();
                self.search_changed_at = 0.0;
                resp.surrender_focus();
                self.rebuild_filtered();
            }
            if !self.search_text.is_empty()
                && ui
                    .add(
                        egui::Button::new(RichText::new("×").size(14.0))
                            .min_size(vec2(28.0, 30.0)),
                    )
                    .on_hover_text("Clear search (Esc)")
                    .clicked()
            {
                self.search_text.clear();
                self.debounced_query.clear();
                self.search_changed_at = 0.0;
                self.rebuild_filtered();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                if ui
                    .add(
                        egui::Button::new("?")
                            .min_size(vec2(30.0, 30.0))
                            .corner_radius(CornerRadius::same(7)),
                    )
                    .on_hover_text("Keyboard shortcuts")
                    .clicked()
                {
                    self.cheat_open = true;
                }
                if ui
                    .button("Settings")
                    .on_hover_text("Cache, root folder & maintenance (Ctrl+,)")
                    .clicked()
                {
                    self.open_settings(now);
                }

                let mut mins = self.cfg.rotate_minutes;
                ComboBox::from_id_salt("rotate_combo")
                    .selected_text(if mins <= 0 {
                        "Auto-rotate · Off".to_string()
                    } else {
                        format!("Auto-rotate · {mins} min")
                    })
                    .show_ui(ui, |ui| {
                        for (label, val) in [
                            ("Off", 0i64),
                            ("Every 5 minutes", 5),
                            ("Every 15 minutes", 15),
                            ("Every 30 minutes", 30),
                            ("Every 60 minutes", 60),
                        ] {
                            if ui.selectable_label(mins == val, label).clicked() {
                                mins = val;
                            }
                        }
                    });
                if mins != self.cfg.rotate_minutes {
                    self.cfg.rotate_minutes = mins;
                    self.auto_rotate_last = Instant::now();
                    self.cfg_dirty_at = Some(now);
                    self.toast(
                        if mins == 0 {
                            "Auto-rotate off".to_string()
                        } else {
                            format!("Auto-rotate every {mins} min")
                        },
                        ToastKind::Info,
                        now,
                    );
                }

                if ui
                    .button("Shuffle")
                    .on_hover_text("Set a random wallpaper from the current view (R)")
                    .clicked()
                {
                    self.shuffle(now, false);
                }
            });
        });

        ui.add_space(7.0);

        // Second row: gallery navigation on the left, background task status on the right.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let has_task = self.task_running.is_some();
            let reserve = if has_task { 210.0 } else { 0.0 };
            let strip_w = (ui.available_width() - reserve).max(120.0);
            let strip_rect =
                Rect::from_min_size(ui.cursor().min, vec2(strip_w, 28.0));
            ui.allocate_rect(strip_rect, Sense::hover());
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(strip_rect)
                    .layout(Layout::left_to_right(Align::Center)),
                |ui| {
                    ScrollArea::horizontal()
                        .id_salt("gallery_chips")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                                let all_count = self.images.len();
                                let fav_count = self.favorites.len();
                                self.chip_ui(ui, "All Photos", "__all__", all_count);
                                self.chip_ui(ui, "♥ Favorites", "__favorites__", fav_count);
                                let galleries = self.galleries.clone();
                                for (g, c) in &galleries {
                                    self.chip_ui(ui, g, g, *c);
                                }
                            });
                        });
                },
            );
            if let Some(task) = self.task_running.clone() {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(7.0, 0.0);
                    let text = match &self.task_progress {
                        Some((_, done, total)) if *total > 0 => {
                            format!("{task}  {done}/{total}")
                        }
                        _ => task,
                    };
                    ui.add(
                        egui::Label::new(RichText::new(text).size(11.5).color(C_MUTED))
                            .truncate(),
                    );
                    ui.spinner();
                });
            }
        });
    }

    fn chip_ui(&mut self, ui: &mut Ui, label: &str, key: &str, count: usize) {
        let active = self.active_chip == key;
        let label_color = if active {
            C_ACCENT
        } else {
            Color32::from_rgb(0xd2, 0xd6, 0xdb)
        };
        let count_color = if active {
            Color32::from_rgb(0x8b, 0xad, 0xde)
        } else {
            C_MUTED
        };
        let mut job = egui::text::LayoutJob::default();
        job.append(
            label,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(12.5),
                color: label_color,
                ..Default::default()
            },
        );
        job.append(
            &format!("  {}", fmt_count(count)),
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(11.5),
                color: count_color,
                ..Default::default()
            },
        );
        let galley = ui.painter().layout_job(job);
        let size = vec2((galley.size().x + 22.0).max(38.0), 28.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let hovered = resp.hovered();
        let pressed = resp.is_pointer_button_down_on();
        let fill = if active {
            if pressed {
                Color32::from_rgb(0x1c, 0x2b, 0x40)
            } else if hovered {
                Color32::from_rgb(0x28, 0x3c, 0x58)
            } else {
                C_ACCENT_SOFT
            }
        } else if pressed {
            C_SURFACE3
        } else if hovered {
            C_SURFACE2
        } else {
            C_SURFACE
        };
        let stroke = if active {
            Stroke::new(
                1.0,
                if hovered {
                    C_ACCENT
                } else {
                    Color32::from_rgb(0x4a, 0x67, 0x93)
                },
            )
        } else if hovered {
            Stroke::new(1.0, C_BORDER_STRONG)
        } else {
            Stroke::new(1.0, C_BORDER)
        };
        let p = ui.painter();
        p.rect_filled(rect, CornerRadius::same(14), fill);
        p.rect_stroke(rect, CornerRadius::same(14), stroke, egui::StrokeKind::Inside);
        if resp.has_focus() {
            p.rect_stroke(
                rect.expand(1.5),
                CornerRadius::same(15),
                Stroke::new(1.5, C_ACCENT),
                egui::StrokeKind::Outside,
            );
        }
        p.galley(rect.center() - galley.size() * 0.5, galley, C_TEXT);
        if hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                ui.is_enabled(),
                active,
                label,
            )
        });
        if resp.clicked() && !active {
            self.active_chip = key.to_string();
            self.rebuild_filtered();
            self.save_session();
        }
    }

    fn cheat_modal(&mut self, ctx: &Context, _now: f64) {
        let screen = ctx.content_rect();
        let modal_w = (screen.width() - 48.0).clamp(420.0, 580.0);
        let mut modal = egui::Modal::new(Id::new("cheat_modal"));
        modal.backdrop_color = Color32::from_black_alpha(170);
        modal.frame = Some(
            Frame::new()
                .fill(C_SURFACE)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::same(22))
                .stroke(Stroke::new(1.0, C_BORDER_STRONG)),
        );
        let mut close = false;
        let resp = modal.show(ctx, |ui| {
            ui.set_min_width(modal_w);
            ui.set_max_width(modal_w);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Keyboard shortcuts")
                        .size(20.0)
                        .strong()
                        .color(C_TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(12.0);

            let groups: [(&str, &[(&str, &str)]); 3] = [
                (
                    "Grid & library",
                    &[
                        ("Scroll", "Scroll grid · drag right scrubber to jump"),
                        ("Ctrl + Scroll", "Zoom grid 0.08×–2.5× (cursor anchored)"),
                        ("Ctrl + 0", "Reset grid zoom to 100%"),
                        ("Ctrl + Shift + 0", "Fit entire gallery in view"),
                        ("Ctrl + F", "Focus library-wide search (Esc clears)"),
                        ("Double-click / Enter", "Open preview overlay (never applies)"),
                    ],
                ),
                (
                    "Preview",
                    &[
                        ("← / →", "Previous / next image in preview"),
                        ("Wheel in preview", "Zoom around cursor · drag to pan"),
                        ("F", "Toggle favorite"),
                        ("Esc", "Close overlay / clear search"),
                    ],
                ),
                (
                    "General",
                    &[
                        ("R", "Shuffle: set random wallpaper from view"),
                        ("Ctrl + ,", "Open settings"),
                        ("F11", "Toggle fullscreen"),
                        ("?", "Toggle this cheat sheet"),
                    ],
                ),
            ];
            for (gi, (title, rows)) in groups.iter().enumerate() {
                if gi > 0 {
                    ui.add_space(8.0);
                }
                ui.label(
                    RichText::new(*title)
                        .size(11.5)
                        .strong()
                        .color(C_ACCENT),
                );
                ui.add_space(4.0);
                for (k, v) in rows.iter() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
                        ui.allocate_ui_with_layout(
                            vec2(186.0, 24.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                Frame::new()
                                    .fill(C_SURFACE2)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(7, 3))
                                    .stroke(Stroke::new(1.0, C_BORDER))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(*k)
                                                    .size(11.5)
                                                    .strong()
                                                    .color(C_TEXT),
                                            )
                                            .selectable(false),
                                        );
                                    });
                            },
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(*v).size(12.5).color(C_MUTED),
                            )
                            .selectable(false),
                        );
                    });
                    ui.add_space(3.0);
                }
            }
            ui.add_space(8.0);
            Frame::new()
                .fill(Color32::from_rgb(0x18, 0x1a, 0x1d))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(11, 8))
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Double-clicking a tile only opens the in-window preview. Use “Set Wallpaper” inside the preview to apply.",
                            )
                            .size(11.5)
                            .color(C_MUTED),
                        )
                        .wrap(),
                    );
                });
        });
        if close || resp.should_close() {
            self.cheat_open = false;
        }
    }

    fn toast_overlay(&mut self, ctx: &Context, now: f64) {
        self.toasts.retain(|t| now - t.created < 3.8);
        if self.toasts.is_empty() {
            return;
        }
        let bottom_offset = if self.preview.is_some() {
            -104.0
        } else {
            -22.0
        };
        egui::Area::new(Id::new("toasts"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, bottom_offset))
            .interactable(false)
            .show(ctx, |ui| {
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    for t in &self.toasts {
                        let age = (now - t.created) as f32;
                        let alpha = if age > 3.1 {
                            ((3.8 - age) / 0.7).clamp(0.0, 1.0)
                        } else {
                            1.0
                        };
                        let dot = match t.kind {
                            ToastKind::Info => C_ACCENT,
                            ToastKind::Ok => C_OK,
                            ToastKind::Error => C_DANGER,
                        };
                        let a = |c: Color32| {
                            Color32::from_rgba_unmultiplied(
                                c.r(),
                                c.g(),
                                c.b(),
                                (c.a() as f32 * alpha) as u8,
                            )
                        };
                        Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(
                                C_SURFACE.r(),
                                C_SURFACE.g(),
                                C_SURFACE.b(),
                                (alpha * 246.0) as u8,
                            ))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(13, 9))
                            .stroke(Stroke::new(
                                1.0,
                                Color32::from_rgba_unmultiplied(
                                    C_BORDER_STRONG.r(),
                                    C_BORDER_STRONG.g(),
                                    C_BORDER_STRONG.b(),
                                    (alpha * 255.0) as u8,
                                ),
                            ))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(9.0, 0.0);
                                    let (dot_rect, _) = ui.allocate_exact_size(
                                        vec2(7.0, 7.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        3.5,
                                        a(dot),
                                    );
                                    ui.label(
                                        RichText::new(&t.msg)
                                            .size(13.0)
                                            .color(a(C_TEXT)),
                                    );
                                });
                            });
                    }
                });
            });
    }

    fn overlays(&mut self, ctx: &Context, now: f64) {
        if self.preview.is_some() {
            self.preview_modal(ctx, now);
        }
        if self.settings_open {
            self.settings_modal(ctx, now);
        }
        if self.cheat_open {
            self.cheat_modal(ctx, now);
        }
        self.toast_overlay(ctx, now);
    }
}

struct ShortcutKeys {
    f: bool,
    r: bool,
    enter: bool,
    esc: bool,
    question: bool,
    f11: bool,
    left: bool,
    right: bool,
    num0: bool,
    comma: bool,
    equals: bool,
    minus: bool,
    space: bool,
}

impl eframe::App for WallsApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time);
        self.begin_frame(&ctx, now);

        egui::Panel::top("topbar")
            .frame(
                Frame::new()
                    .fill(C_TOP)
                    .inner_margin(Margin::symmetric(14, 10))
                    .stroke(Stroke::new(1.0, C_BORDER)),
            )
            .show(ui, |ui| self.top_bar_ui(ui, now));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(C_BG))
            .show(ui, |ui| {
                if self.loading {
                    ui.centered_and_justified(|ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing = vec2(10.0, 0.0);
                            ui.add(egui::Spinner::new().size(18.0));
                            ui.label(
                                RichText::new("Loading wallpaper library…")
                                    .size(13.5)
                                    .color(C_MUTED),
                            );
                        });
                    });
                } else if self.images.is_empty() {
                    self.empty_state_ui(ui, now);
                } else if self.filtered.is_empty() {
                    self.no_results_ui(ui, now);
                } else {
                    self.grid_ui(ui, now);
                }
            });

        self.overlays(&ctx, now);
    }

    fn on_exit(&mut self) {
        self.save_session();
        let _ = save_config(&self.cfg);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0x11 as f32 / 255.0, 0x12 as f32 / 255.0, 0x13 as f32 / 255.0, 1.0]
    }
}

// ---------------------------------------------------------------------------
// Maintenance helpers (run on background threads)
// ---------------------------------------------------------------------------

fn list_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !dir.exists() {
        return out;
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if ft.is_file() {
                out.push(e.path());
            }
        }
    }
    out
}

fn cleanup_empty_dirs(root: &Path) {
    if !root.exists() {
        return;
    }
    let mut dirs = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            if let Ok(ft) = e.file_type() {
                if ft.is_dir() {
                    let p = e.path();
                    dirs.push(p.clone());
                    stack.push(p);
                }
            }
        }
    }
    dirs.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for d in dirs {
        if let Ok(mut rd) = std::fs::read_dir(&d) {
            if rd.next().is_none() {
                let _ = std::fs::remove_dir(&d);
            }
        }
    }
}

fn clear_dir(dir: &Path) -> (usize, u64) {
    let mut files = 0usize;
    let mut bytes = 0u64;
    for f in list_files(dir) {
        if let Ok(md) = std::fs::metadata(&f) {
            let sz = md.len();
            if std::fs::remove_file(&f).is_ok() {
                files += 1;
                bytes += sz;
            }
        }
    }
    cleanup_empty_dirs(dir);
    (files, bytes)
}

fn dir_stats(dir: &Path) -> (u64, u64) {
    let mut bytes = 0u64;
    let mut files = 0u64;
    for f in list_files(dir) {
        if let Ok(md) = std::fs::metadata(&f) {
            bytes += md.len();
            files += 1;
        }
    }
    (bytes, files)
}

pub fn compute_disk_usage() -> DiskUsage {
    let (tb, tf) = dir_stats(&paths::thumb_dir());
    let (hb, hf) = dir_stats(&paths::hi_dir());
    let dbp = paths::db_path();
    let mut db_bytes = 0u64;
    for p in [
        dbp.clone(),
        PathBuf::from(format!("{}-wal", dbp.display())),
        PathBuf::from(format!("{}-shm", dbp.display())),
    ] {
        if let Ok(md) = std::fs::metadata(&p) {
            db_bytes += md.len();
        }
    }
    DiskUsage {
        thumbs_bytes: tb,
        thumbs_files: tf,
        hi_bytes: hb,
        hi_files: hf,
        db_bytes,
    }
}

fn prune_orphans(thumb_width: u32) -> Result<(usize, u64), String> {
    let Some(conn) = db::open_readonly().map_err(|e| e.to_string())? else {
        return Ok((0, 0));
    };
    let rows = db::all_images(&conn).map_err(|e| e.to_string())?;
    if rows.is_empty() {
        return Ok((0, 0));
    }
    let mut valid_thumbs: HashSet<String> = HashSet::new();
    let mut valid_hi: HashSet<String> = HashSet::new();
    for r in &rows {
        valid_thumbs.insert(
            cache::thumb_path(&r.path, thumb_width)
                .to_string_lossy()
                .to_string(),
        );
        if let Some(t) = &r.thumb_path {
            if !t.is_empty() {
                valid_thumbs.insert(t.clone());
            }
        }
        valid_hi.insert(cache::hi_path(&r.path, HI_WIDTH).to_string_lossy().to_string());
    }
    let mut removed = 0usize;
    let mut bytes = 0u64;
    for (dir, valid) in [
        (paths::thumb_dir(), &valid_thumbs),
        (paths::hi_dir(), &valid_hi),
    ] {
        for f in list_files(&dir) {
            let s = f.to_string_lossy().to_string();
            if !valid.contains(&s) {
                let sz = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
                if std::fs::remove_file(&f).is_ok() {
                    removed += 1;
                    bytes += sz;
                }
            }
        }
        cleanup_empty_dirs(&dir);
    }
    Ok((removed, bytes))
}

// Keep `pos2` referenced (used by views module helpers).
#[allow(dead_code)]
fn _p() -> Pos2 {
    pos2(0.0, 0.0)
}

#[allow(dead_code)]
fn _r() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}
