//! Custom-painted virtualized grid, preview overlay, settings modal, empty state.

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, Frame, Id, Layout, Margin, PointerButton,
    Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, TextureId, Ui, UiBuilder, Vec2,
};
use omarchy_walls_core::config::save_config;
use omarchy_walls_core::paths;

use crate::app::{
    fmt_count, GridLayout, PreviewState, ToastKind, WallsApp, C_ACCENT, C_ACCENT_HOVER,
    C_ACCENT_SOFT, C_ACCENT_TEXT, C_BG, C_BORDER, C_BORDER_STRONG, C_DANGER, C_FAV, C_MUTED,
    C_SLOT, C_SURFACE, C_SURFACE2, C_TEXT, FULL_WIDTH, HI_WIDTH,
    MAX_ZOOM, MIN_ZOOM,
};
use crate::decode_pool::{DecodeKey, Tier};

fn thumb_bucket(tile_w: f32) -> u32 {
    if tile_w >= 260.0 {
        420
    } else if tile_w >= 140.0 {
        260
    } else if tile_w >= 72.0 {
        160
    } else {
        96
    }
}

fn card_corner(card_w: f32) -> u8 {
    (card_w * 0.045).round().clamp(1.0, 10.0) as u8
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn paint_cover(
    painter: &egui::Painter,
    tex_id: TextureId,
    w: u32,
    h: u32,
    rect: Rect,
    corner: u8,
    alpha: f32,
) {
    if w == 0 || h == 0 || rect.width() < 1.0 || rect.height() < 1.0 {
        return;
    }
    let src_aspect = w as f32 / h as f32;
    let dst_aspect = rect.width() / rect.height().max(1.0);
    let uv = if src_aspect > dst_aspect {
        let frac = dst_aspect / src_aspect;
        let m = (1.0 - frac) * 0.5;
        Rect::from_min_max(pos2(m, 0.0), pos2(1.0 - m, 1.0))
    } else {
        let frac = src_aspect / dst_aspect;
        let m = (1.0 - frac) * 0.5;
        Rect::from_min_max(pos2(0.0, m), pos2(1.0, 1.0 - m))
    };
    let tint = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    painter.image(tex_id, rect, uv, tint);
    painter.rect_stroke(
        rect,
        CornerRadius::same(corner),
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, (20.0 * alpha) as u8),
        ),
        StrokeKind::Inside,
    );
}

fn section_title(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(text)
            .size(11.5)
            .strong()
            .color(C_ACCENT),
    );
    ui.add_space(6.0);
}

fn subtle_divider(ui: &mut Ui) {
    ui.add_space(10.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(
        r.x_range(),
        r.top(),
        Stroke::new(1.0, Color32::from_rgb(0x27, 0x2a, 0x2f)),
    );
    ui.add_space(2.0);
}

/// Accent-filled primary button that keeps proper hover/pressed states.
fn primary_button(
    ui: &mut Ui,
    text: RichText,
    min_size: Vec2,
    enabled: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.visuals.widgets.inactive.bg_fill = C_ACCENT;
        style.visuals.widgets.inactive.weak_bg_fill = C_ACCENT;
        style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
        style.visuals.widgets.hovered.bg_fill = C_ACCENT_HOVER;
        style.visuals.widgets.hovered.weak_bg_fill = C_ACCENT_HOVER;
        style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(0x76, 0xa1, 0xe8);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x76, 0xa1, 0xe8);
        style.visuals.widgets.active.bg_stroke = Stroke::NONE;
        ui.add_enabled(
            enabled,
            egui::Button::new(text)
                .min_size(min_size)
                .corner_radius(CornerRadius::same(7)),
        )
    })
    .inner
}

/// Outline/danger button used for destructive maintenance actions.
fn danger_button(
    ui: &mut Ui,
    text: RichText,
    min_size: Vec2,
    enabled: bool,
    solid: bool,
) -> egui::Response {
    ui.scope(|ui| {
        let style = ui.style_mut();
        if solid {
            style.visuals.widgets.inactive.bg_fill = C_DANGER;
            style.visuals.widgets.inactive.weak_bg_fill = C_DANGER;
            style.visuals.widgets.inactive.bg_stroke = Stroke::NONE;
            style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(0xff, 0xa0, 0x97);
            style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xff, 0xa0, 0x97);
            style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
            style.visuals.widgets.active.bg_fill = Color32::from_rgb(0xd8, 0x77, 0x6f);
            style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0xd8, 0x77, 0x6f);
            style.visuals.widgets.active.bg_stroke = Stroke::NONE;
        } else {
            style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2a, 0x1c, 0x1b);
            style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x2a, 0x1c, 0x1b);
            style.visuals.widgets.inactive.bg_stroke =
                Stroke::new(1.0, Color32::from_rgb(0x7c, 0x46, 0x41));
            style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x4a, 0x27, 0x24);
            style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x4a, 0x27, 0x24);
            style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, C_DANGER);
            style.visuals.widgets.active.bg_fill = Color32::from_rgb(0x59, 0x2e, 0x2a);
            style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x59, 0x2e, 0x2a);
            style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, C_DANGER);
        }
        ui.add_enabled(
            enabled,
            egui::Button::new(text)
                .min_size(min_size)
                .corner_radius(CornerRadius::same(7)),
        )
    })
    .inner
}

fn favorite_button(
    ui: &mut Ui,
    text: RichText,
    min_size: Vec2,
    is_fav: bool,
) -> egui::Response {
    if !is_fav {
        return ui.add(
            egui::Button::new(text)
                .min_size(min_size)
                .corner_radius(CornerRadius::same(8)),
        );
    }
    ui.scope(|ui| {
        let style = ui.style_mut();
        style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x34, 0x22, 0x21);
        style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(0x34, 0x22, 0x21);
        style.visuals.widgets.inactive.bg_stroke =
            Stroke::new(1.0, Color32::from_rgb(0x70, 0x46, 0x42));
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x45, 0x2b, 0x29);
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(0x45, 0x2b, 0x29);
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, C_FAV);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(0x52, 0x31, 0x2e);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x52, 0x31, 0x2e);
        style.visuals.widgets.active.bg_stroke = Stroke::new(1.0, C_FAV);
        ui.add(
            egui::Button::new(text)
                .min_size(min_size)
                .corner_radius(CornerRadius::same(8)),
        )
    })
    .inner
}

fn usage_bar(ui: &mut Ui, frac: f32, color: Color32, height: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, height), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same((height * 0.5).round() as u8), C_SURFACE2);
    let fw = (rect.width() * frac.clamp(0.0, 1.0)).max(0.0);
    if fw > 0.5 {
        let fill = Rect::from_min_size(rect.min, vec2(fw.max(height), rect.height()))
            .intersect(rect);
        p.rect_filled(
            fill,
            CornerRadius::same((height * 0.5).round() as u8),
            color,
        );
    }
}

fn fmt_gb(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 {
        format!("{:.0} GB", v.round())
    } else {
        format!("{:.1} GB", v)
    }
}

fn row_label(ui: &mut Ui, text: &str, width: f32) {
    ui.allocate_ui_with_layout(
        vec2(width, 26.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.add(
                egui::Label::new(RichText::new(text).size(12.5).color(C_MUTED))
                    .selectable(false),
            );
        },
    );
}

fn stat_block(ui: &mut Ui, color: Color32, label: &str, bytes: u64, sub: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
        let (r, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, color);
        ui.add(
            egui::Label::new(RichText::new(label).size(11.5).color(C_MUTED))
                .selectable(false),
        );
    });
    ui.add_space(2.0);
    ui.add(
        egui::Label::new(RichText::new(paths::fmt_bytes(bytes)).size(15.0).strong().color(C_TEXT))
            .selectable(false),
    );
    ui.add(
        egui::Label::new(RichText::new(sub).size(11.0).color(C_MUTED))
            .truncate()
            .selectable(false),
    );
}

impl WallsApp {
    // -----------------------------------------------------------------------
    // Virtualized grid
    // -----------------------------------------------------------------------
    pub fn grid_ui(&mut self, ui: &mut Ui, now: f64) {
        let ctx = ui.ctx().clone();
        let rect = ui.max_rect();
        let rail_w = 26.0;
        let pad = 14.0;
        let grid_rect = Rect::from_min_max(
            pos2(rect.left() + pad, rect.top() + 8.0),
            pos2(rect.right() - rail_w - pad, rect.bottom() - 12.0),
        );
        if grid_rect.width() <= 20.0 || grid_rect.height() <= 20.0 {
            return;
        }
        self.last_grid_size = grid_rect.size();
        let total = self.filtered.len();
        let mut layout =
            GridLayout::compute(grid_rect.width(), self.zoom, self.cfg.show_captions, total);

        let interactive = self.preview.is_none() && !self.settings_open && !self.cheat_open;
        let resp = if interactive {
            ui.interact(
                grid_rect,
                ui.id().with("walls_grid"),
                Sense::CLICK | Sense::DRAG,
            )
        } else {
            ui.interact(
                grid_rect,
                ui.id().with("walls_grid"),
                Sense::HOVER,
            )
        };

        let hover_pos = ctx.input(|i| i.pointer.hover_pos());
        let over_grid = interactive && hover_pos.map(|p| grid_rect.contains(p)).unwrap_or(false);
        let (scroll_delta, zoom_delta) =
            ctx.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        let scroll_speed = (self.cfg.scroll_speed as f32).clamp(0.2, 4.0);

        if let Some(idx) = self.pending_restore.take() {
            let row = idx / layout.cols.max(1);
            self.scroll_y = row as f32 * layout.row_h;
        }

        // Ctrl+wheel / pinch: cursor-anchored zoom. In egui 0.38 Ctrl+wheel
        // arrives as zoom_factor_delta (zoom_delta()) and smooth_scroll_delta
        // is zero, so both sources must be checked.
        if over_grid && (zoom_delta - 1.0).abs() > 1e-4 {
            let new_zoom = (self.zoom * zoom_delta).clamp(MIN_ZOOM, MAX_ZOOM);
            if (new_zoom - self.zoom).abs() > 1e-5 {
                let p = hover_pos.unwrap_or(grid_rect.center());
                let l1 = layout;
                let l2 = GridLayout::compute(
                    grid_rect.width(),
                    new_zoom,
                    self.cfg.show_captions,
                    total,
                );
                let cy = self.scroll_y + (p.y - grid_rect.top());
                let row = (cy / l1.row_h).floor().max(0.0);
                let within = cy - row * l1.row_h;
                let new_scroll =
                    row * l2.row_h + within * (l2.row_h / l1.row_h) - (p.y - grid_rect.top());
                self.zoom = new_zoom;
                layout = l2;
                self.scroll_y = new_scroll;
                self.last_scroll_at = now;
                ctx.request_repaint();
            }
        } else if over_grid && scroll_delta.y.abs() > 0.01 {
            self.scroll_y -= scroll_delta.y * scroll_speed;
            self.last_scroll_at = now;
            ctx.request_repaint();
        }

        let max_scroll = (layout.content_h - grid_rect.height()).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);

        // Hover tracking + 75 ms hi-res debounce.
        let hovered_idx = if interactive {
            hover_pos.and_then(|p| layout.item_at(p, grid_rect, self.scroll_y, total))
        } else {
            None
        };
        if hovered_idx != self.hovered {
            self.hovered = hovered_idx;
            self.hover_start = hovered_idx.map(|_| now);
        } else if hovered_idx.is_some() && self.hover_start.is_none() {
            self.hover_start = Some(now);
        }

        // Right scrubber rail.
        let rail_rect = Rect::from_min_max(
            pos2(rect.right() - rail_w + 4.0, grid_rect.top() + 6.0),
            pos2(rect.right() - 8.0, grid_rect.bottom() - 6.0),
        );
        let rail_resp = if interactive {
            ui.interact(
                rail_rect.expand2(vec2(8.0, 0.0)),
                ui.id().with("walls_scrubber"),
                Sense::CLICK | Sense::DRAG,
            )
        } else {
            ui.interact(
                rail_rect.expand2(vec2(8.0, 0.0)),
                ui.id().with("walls_scrubber"),
                Sense::HOVER,
            )
        };
        let view_frac = (grid_rect.height() / layout.content_h.max(1.0)).clamp(0.05, 1.0);
        let thumb_h = (rail_rect.height() * view_frac)
            .max(26.0)
            .min(rail_rect.height().max(1.0));
        if interactive
            && (rail_resp.dragged() || rail_resp.clicked())
            && rail_rect.height() > thumb_h
        {
            if let Some(p) = rail_resp.interact_pointer_pos() {
                let f = ((p.y - rail_rect.top() - thumb_h * 0.5)
                    / (rail_rect.height() - thumb_h))
                    .clamp(0.0, 1.0);
                self.scroll_y = f * max_scroll;
                self.last_scroll_at = now;
                ctx.request_repaint();
            }
        }
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);

        let first_row = ((self.scroll_y / layout.row_h).floor() as isize - 1).max(0) as usize;
        let last_row = ((((self.scroll_y + grid_rect.height()) / layout.row_h).ceil() as usize) + 1)
            .min(layout.rows);
        self.visible_start =
            ((self.scroll_y / layout.row_h).floor() as usize).saturating_mul(layout.cols);

        let painter = ui.painter_at(grid_rect);
        let bucket = thumb_bucket(layout.card_w);

        let mut visible: Vec<(usize, usize, Rect, Rect)> =
            Vec::with_capacity((last_row.saturating_sub(first_row) + 1) * layout.cols);
        for row in first_row..last_row {
            for col in 0..layout.cols {
                let fidx = row * layout.cols + col;
                if fidx >= total {
                    break;
                }
                let img_idx = self.filtered[fidx];
                let x = grid_rect.left() + col as f32 * (layout.card_w + layout.gap);
                let y = grid_rect.top() - self.scroll_y
                    + layout.gap
                    + row as f32 * layout.row_h;
                let thumb_rect = Rect::from_min_size(pos2(x, y), vec2(layout.card_w, layout.thumb_h));
                let cell_rect = Rect::from_min_size(pos2(x, y), vec2(layout.card_w, layout.cell_h));
                if thumb_rect.bottom() < grid_rect.top() - 2.0
                    || thumb_rect.top() > grid_rect.bottom() + 2.0
                {
                    continue;
                }
                visible.push((fidx, img_idx, thumb_rect, cell_rect));
            }
        }

        // Below ~0.13x a huge fraction of the 14k library is on screen at
        // once; keep drawing tinted slots instead of flooding the texture
        // cache with thousands of tiny decodes. Normal zoom levels (>=~25%)
        // stay well below this cap.
        let allow_textures = layout.card_w >= 18.0 && visible.len() <= 2200;

        // Track discrete thumbnail-bucket / texture-mode transitions so newly
        // arriving images can fade in over their placeholder tint. At rest
        // alpha is 1.0 and no extra work or repaint is added.
        if self.grid_bucket_last == 0 {
            self.grid_bucket_last = bucket;
            self.grid_tex_allowed = allow_textures;
        } else if self.grid_bucket_last != bucket || self.grid_tex_allowed != allow_textures {
            self.grid_bucket_last = bucket;
            self.grid_tex_allowed = allow_textures;
            self.grid_fade_start = now;
        }
        let fade_t = (((now - self.grid_fade_start) / 0.16).clamp(0.0, 1.0)) as f32;
        let tex_alpha = fade_t * fade_t * (3.0 - 2.0 * fade_t);
        if allow_textures && tex_alpha < 1.0 {
            ctx.request_repaint();
        }

        // Fallback order is the same for every tile this frame; compute once.
        let mut bucket_fallbacks = [420u32, 260, 160, 96];
        bucket_fallbacks.sort_by_key(|w| (*w as i32 - bucket as i32).unsigned_abs());

        for (fidx, img_idx, thumb_rect, cell_rect) in &visible {
            let meta = &self.images[*img_idx];
            let corner = card_corner(layout.card_w);
            painter.rect_filled(*thumb_rect, CornerRadius::same(corner), C_SLOT);
            let mut painted_image = false;
            if allow_textures {
                let key = DecodeKey {
                    tier: Tier::Thumb,
                    path: meta.path.clone(),
                    width: bucket,
                };
                let hovered = self.hovered == Some(*fidx);
                if hovered && self.cfg.hi_cache_enabled {
                    let hkey = DecodeKey {
                        tier: Tier::Hi,
                        path: meta.path.clone(),
                        width: HI_WIDTH,
                    };
                    if let Some(e) = self.cache.get(&hkey) {
                        let (id, w, h) = (e.handle.id(), e.w, e.h);
                        paint_cover(&painter, id, w, h, *thumb_rect, corner, tex_alpha);
                        painted_image = true;
                    }
                }
                if !painted_image {
                    if let Some(e) = self.cache.get(&key) {
                        let (id, w, h) = (e.handle.id(), e.w, e.h);
                        paint_cover(&painter, id, w, h, *thumb_rect, corner, tex_alpha);
                        painted_image = true;
                    } else {
                        // While a new zoom bucket decodes, reuse any cached
                        // thumbnail for this image instead of flashing the tint.
                        for w in bucket_fallbacks {
                            if w == bucket {
                                continue;
                            }
                            let fkey = DecodeKey {
                                tier: Tier::Thumb,
                                path: meta.path.clone(),
                                width: w,
                            };
                            if let Some(e) = self.cache.get(&fkey) {
                                let (id, fw, fh) = (e.handle.id(), e.w, e.h);
                                paint_cover(&painter, id, fw, fh, *thumb_rect, corner, tex_alpha);
                                painted_image = true;
                                break;
                            }
                        }
                    }
                }
            }
            if !painted_image {
                painter.rect_filled(*thumb_rect, CornerRadius::same(corner), meta.tint);
                if layout.card_w >= 36.0 {
                    painter.rect_stroke(
                        *thumb_rect,
                        CornerRadius::same(corner),
                        Stroke::new(1.0, Color32::from_white_alpha(10)),
                        StrokeKind::Inside,
                    );
                }
            }

            // Hover: soft lift overlay + light border.
            let is_hovered = self.hovered == Some(*fidx);
            let is_selected = self.selected == Some(*img_idx);
            let is_active = self.current_wallpaper.as_deref() == Some(meta.path.as_str());
            if is_hovered && !is_selected && !is_active {
                painter.rect_filled(
                    *thumb_rect,
                    CornerRadius::same(corner),
                    Color32::from_white_alpha(10),
                );
                painter.rect_stroke(
                    *thumb_rect,
                    CornerRadius::same(corner),
                    Stroke::new(1.25, Color32::from_white_alpha(78)),
                    StrokeKind::Inside,
                );
            }

            // Selection: neutral focus ring (distinct from active wallpaper).
            if is_selected {
                let stroke = (layout.card_w * 0.012).clamp(1.2, 2.0);
                painter.rect_filled(
                    *thumb_rect,
                    CornerRadius::same(corner),
                    Color32::from_white_alpha(8),
                );
                painter.rect_stroke(
                    *thumb_rect,
                    CornerRadius::same(corner),
                    Stroke::new(stroke, Color32::from_rgb(0xdc, 0xe0, 0xe6)),
                    StrokeKind::Inside,
                );
            }

            // Active wallpaper: accent ring + badge (scaled to the card).
            if is_active {
                let stroke = (layout.card_w * 0.014).clamp(1.2, 2.5);
                painter.rect_stroke(
                    *thumb_rect,
                    CornerRadius::same(corner),
                    Stroke::new(stroke, C_ACCENT),
                    StrokeKind::Inside,
                );
                if layout.card_w >= 68.0 {
                    let pill_w = 66.0;
                    let pill_h = 18.0;
                    let pill = Rect::from_min_size(
                        thumb_rect.min + vec2(6.0, 6.0),
                        vec2(pill_w, pill_h),
                    );
                    painter.rect_filled(pill, CornerRadius::same(9), C_ACCENT);
                    painter.text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        "Wallpaper",
                        egui::FontId::proportional(9.5),
                        C_ACCENT_TEXT,
                    );
                } else if layout.card_w >= 28.0 {
                    let r = (layout.card_w * 0.09).clamp(3.0, 5.0);
                    painter.circle_filled(
                        thumb_rect.min + vec2(r + 5.0, r + 5.0),
                        r,
                        C_ACCENT,
                    );
                }
            }

            // Favorite badge with a legible backing circle.
            if self.favorites.contains(&meta.path) && layout.card_w >= 26.0 {
                let r = (layout.card_w * 0.068).clamp(8.5, 13.0);
                let c = pos2(thumb_rect.right() - r - 6.0, thumb_rect.top() + r + 6.0);
                painter.circle_filled(c, r, Color32::from_rgba_unmultiplied(10, 11, 12, 165));
                painter.circle_stroke(
                    c,
                    r,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 26)),
                );
                painter.text(
                    c + vec2(0.0, -0.3),
                    Align2::CENTER_CENTER,
                    "♥",
                    egui::FontId::proportional(r * 1.3),
                    C_FAV,
                );
            }

            if self.cfg.show_captions && layout.card_w >= 88.0 {
                let max_chars = ((layout.card_w - 4.0) / 6.4) as usize;
                let label = truncate_chars(&meta.name, max_chars.max(4));
                let _ = cell_rect;
                painter.text(
                    pos2(thumb_rect.left() + 1.0, thumb_rect.bottom() + 3.0),
                    Align2::LEFT_TOP,
                    label,
                    egui::FontId::proportional(11.0),
                    Color32::from_rgb(0xa4, 0xaa, 0xb2),
                );
            }
        }

        // Texture requests (after painting; bounded and center-out).
        if interactive && allow_textures {
            if let Some(fidx) = self.hovered {
                if self.cfg.hi_cache_enabled {
                    if let Some(t0) = self.hover_start {
                        if now - t0 >= 0.075 {
                            if let Some(&img_idx) = self.filtered.get(fidx) {
                                let path = self.images[img_idx].path.clone();
                                self.request_hi(&path);
                            }
                        }
                    }
                }
            }
            let max_pending = 72usize;
            if self.pool.pending_thumbs() < max_pending {
                let center = grid_rect.center();
                let mut missing: Vec<(f32, usize)> = Vec::new();
                for (fidx, img_idx, thumb_rect, _) in &visible {
                    let meta = &self.images[*img_idx];
                    let key = DecodeKey {
                        tier: Tier::Thumb,
                        path: meta.path.clone(),
                        width: bucket,
                    };
                    if self.cache.contains(&key)
                        || self.pool.is_pending(&key)
                        || self.failed.contains(&key)
                    {
                        continue;
                    }
                    let d = thumb_rect.center().distance_sq(center);
                    missing.push((d, *fidx));
                }
                missing.sort_by(|a, b| {
                    a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
                });
                let mut sent = 0usize;
                for (_, fidx) in missing {
                    if self.pool.pending_thumbs() >= max_pending || sent >= 24 {
                        break;
                    }
                    if let Some(&img_idx) = self.filtered.get(fidx) {
                        self.request_thumb(img_idx, bucket);
                        sent += 1;
                    }
                }
            }
        }

        // Grid click interactions: double-click opens preview ONLY.
        if interactive && resp.double_clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some(fidx) = layout.item_at(p, grid_rect, self.scroll_y, total) {
                    self.open_preview_at_pos(fidx, now);
                }
            }
        } else if interactive && resp.clicked() {
            if let Some(p) = resp.interact_pointer_pos() {
                if let Some(fidx) = layout.item_at(p, grid_rect, self.scroll_y, total) {
                    if let Some(&img_idx) = self.filtered.get(fidx) {
                        self.selected = Some(img_idx);
                    }
                }
            }
        }

        // Paint scrubber rail + floating pill on the full central painter.
        let full = ui.painter();
        let track = Rect::from_center_size(
            pos2(rail_rect.center().x, rail_rect.center().y),
            vec2(6.0, rail_rect.height()),
        );
        full.rect_filled(track, CornerRadius::same(3), Color32::from_white_alpha(16));
        let frac = if max_scroll > 0.0 {
            (self.scroll_y / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb_top = rail_rect.top() + (rail_rect.height() - thumb_h) * frac;
        let thumb_r = Rect::from_min_size(
            pos2(track.left() - 2.0, thumb_top),
            vec2(10.0, thumb_h),
        );
        let thumb_color = if rail_resp.hovered() || rail_resp.dragged() {
            C_ACCENT
        } else {
            Color32::from_rgb(0x64, 0x6a, 0x72)
        };
        full.rect_filled(thumb_r, CornerRadius::same(5), thumb_color);

        if max_scroll > 0.0 || rail_resp.hovered() {
            let first = (self.visible_start.min(total.saturating_sub(1))) + 1;
            let text = format!("{} / {} · {:.0}%", fmt_count(first), fmt_count(total), self.zoom * 100.0);
            let galley = full.layout_no_wrap(
                text,
                egui::FontId::proportional(11.0),
                C_TEXT,
            );
            let size = galley.size();
            let pill_rect = Rect::from_min_size(
                pos2(
                    rail_rect.left() - 14.0 - size.x - 16.0,
                    thumb_r.center().y - size.y * 0.5 - 6.0,
                ),
                size + vec2(16.0, 12.0),
            );
            let pill_rect = pill_rect.intersect(Rect::from_min_max(
                pos2(rect.left() + 4.0, rect.top() + 4.0),
                rect.max - vec2(4.0, 4.0),
            ));
            full.rect_filled(
                pill_rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(C_SURFACE.r(), C_SURFACE.g(), C_SURFACE.b(), 242),
            );
            full.rect_stroke(
                pill_rect,
                CornerRadius::same(8),
                Stroke::new(1.0, C_BORDER),
                StrokeKind::Inside,
            );
            full.galley(pill_rect.min + vec2(8.0, 6.0), galley, C_TEXT);
        }
    }

    // -----------------------------------------------------------------------
    // Empty state
    // -----------------------------------------------------------------------
    pub fn empty_state_ui(&mut self, ui: &mut Ui, now: f64) {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, C_BG);
        let card_w = (rect.width() - 48.0).clamp(300.0, 560.0);
        let card_h = 316.0_f32.min((rect.height() - 32.0).max(220.0));
        let card = Rect::from_center_size(rect.center(), vec2(card_w, card_h));
        let p = ui.painter();
        p.rect_filled(card, CornerRadius::same(14), C_SURFACE);
        p.rect_stroke(
            card,
            CornerRadius::same(14),
            Stroke::new(1.0, C_BORDER),
            StrokeKind::Inside,
        );
        // Picture glyph drawn with primitives (no font dependency).
        let icon = Rect::from_center_size(pos2(card.center().x, card.top() + 56.0), vec2(64.0, 44.0));
        p.rect_stroke(
            icon,
            CornerRadius::same(9),
            Stroke::new(1.75, C_ACCENT),
            StrokeKind::Inside,
        );
        p.circle_filled(pos2(icon.left() + 17.0, icon.top() + 14.0), 4.0, C_ACCENT);
        p.line_segment(
            [
                pos2(icon.left() + 9.0, icon.bottom() - 10.0),
                pos2(icon.left() + 27.0, icon.center().y + 1.0),
            ],
            Stroke::new(1.75, C_ACCENT),
        );
        p.line_segment(
            [
                pos2(icon.left() + 27.0, icon.center().y + 1.0),
                pos2(icon.left() + 39.0, icon.bottom() - 11.0),
            ],
            Stroke::new(1.75, C_ACCENT),
        );
        p.line_segment(
            [
                pos2(icon.left() + 34.0, icon.bottom() - 10.0),
                pos2(icon.right() - 9.0, icon.center().y - 1.0),
            ],
            Stroke::new(1.75, C_ACCENT),
        );

        let inner = Rect::from_min_max(
            pos2(card.left() + 26.0, card.top()),
            pos2(card.right() - 26.0, card.bottom()),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.set_max_width(inner.width());
                ui.add_space(98.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("No wallpapers indexed yet")
                            .size(20.0)
                            .strong()
                            .color(C_TEXT),
                    )
                    .selectable(false),
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!(
                            "Scan {} to index every gallery subfolder.",
                            self.cfg.root
                        ))
                        .size(12.5)
                        .color(C_MUTED),
                    )
                    .wrap()
                    .selectable(false),
                );
                if let Some(err) = self.library_error.clone() {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(RichText::new(err).size(12.0).color(C_DANGER))
                            .wrap()
                            .selectable(false),
                    );
                }
                ui.add_space(10.0);
                if let Some(task) = self.task_running.clone() {
                    ui.add(
                        egui::Label::new(RichText::new(task).size(12.0).color(C_MUTED))
                            .wrap()
                            .selectable(false),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new("Each top-level subfolder becomes a gallery chip.")
                                .size(11.5)
                                .color(C_MUTED),
                        )
                        .wrap()
                        .selectable(false),
                    );
                }
            },
        );

        let busy = self.task_running.is_some();
        let row_w = card.width() - 52.0;
        let btn_rect = Rect::from_min_size(
            pos2(card.left() + 26.0, card.bottom() - 54.0),
            vec2(row_w, 36.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(btn_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                let total = 140.0 + 10.0 + 110.0;
                ui.add_space(((row_w - total) * 0.5).max(0.0));
                if primary_button(
                    ui,
                    RichText::new(if busy { "Syncing…" } else { "Sync Now" })
                        .strong()
                        .color(C_ACCENT_TEXT),
                    vec2(140.0, 36.0),
                    !busy,
                )
                .clicked()
                {
                    self.spawn_sync();
                }
                ui.add_space(10.0);
                if ui
                    .add(
                        egui::Button::new("Settings")
                            .min_size(vec2(110.0, 36.0))
                            .corner_radius(CornerRadius::same(7)),
                    )
                    .clicked()
                {
                    self.open_settings(now);
                }
            },
        );
    }

    // -----------------------------------------------------------------------
    // No search results / empty favorites
    // -----------------------------------------------------------------------
    pub fn no_results_ui(&mut self, ui: &mut Ui, now: f64) {
        let _ = now;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, C_BG);
        let card_w = (rect.width() - 48.0).clamp(300.0, 560.0);
        let card = Rect::from_center_size(rect.center(), vec2(card_w, 274.0));
        let p = ui.painter();
        p.rect_filled(card, CornerRadius::same(14), C_SURFACE);
        p.rect_stroke(
            card,
            CornerRadius::same(14),
            Stroke::new(1.0, C_BORDER),
            StrokeKind::Inside,
        );
        let searching = !self.debounced_query.is_empty();
        let favorites_empty =
            !searching && self.active_chip == "__favorites__" && self.favorites.is_empty();
        let (title, body) = if searching {
            (
                format!("No matches for “{}”", truncate_chars(&self.search_text, 36)),
                "Search checks filenames, episode tags and full paths across the whole library. Press Esc to clear.".to_string(),
            )
        } else if favorites_empty {
            (
                "No favorites yet".to_string(),
                "Press F on a photo, or use ♥ Favorite while previewing, to pin it here.".to_string(),
            )
        } else {
            (
                "Nothing to show".to_string(),
                "This view is empty. Switch to All Photos or run Sync.".to_string(),
            )
        };
        let inner = Rect::from_min_max(
            pos2(card.left() + 28.0, card.top()),
            pos2(card.right() - 28.0, card.bottom()),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(inner)
                .layout(Layout::top_down(Align::Center)),
            |ui| {
                ui.set_max_width(inner.width());
                ui.add_space(56.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(20.0)
                            .strong()
                            .color(C_TEXT),
                    )
                    .selectable(false),
                );
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(RichText::new(body).size(12.5).color(C_MUTED))
                        .wrap()
                        .selectable(false),
                );
            },
        );
        let row_w = card.width() - 56.0;
        let btn_rect = Rect::from_min_size(
            pos2(card.left() + 28.0, card.bottom() - 56.0),
            vec2(row_w, 36.0),
        );
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(btn_rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                let bw = 170.0;
                ui.add_space(((row_w - bw) * 0.5).max(0.0));
                if searching {
                    if primary_button(
                        ui,
                        RichText::new("Clear Search")
                            .strong()
                            .color(C_ACCENT_TEXT),
                        vec2(bw, 36.0),
                        true,
                    )
                    .clicked()
                    {
                        self.search_text.clear();
                        self.debounced_query.clear();
                        self.search_changed_at = 0.0;
                        self.rebuild_filtered();
                    }
                } else if primary_button(
                    ui,
                    RichText::new("Show All Photos")
                        .strong()
                        .color(C_ACCENT_TEXT),
                    vec2(bw, 36.0),
                    true,
                )
                .clicked()
                {
                    self.active_chip = "__all__".to_string();
                    self.rebuild_filtered();
                    self.save_session();
                }
            },
        );
    }

    // -----------------------------------------------------------------------
    // Preview overlay (in-window modal; never applies on open)
    // -----------------------------------------------------------------------
    pub fn preview_modal(&mut self, ctx: &egui::Context, now: f64) {
        if self.preview.is_none() {
            return;
        }
        let screen = ctx.content_rect();
        let size = vec2(
            (screen.width() - 48.0).clamp(420.0, 1800.0),
            (screen.height() - 48.0).clamp(320.0, 1200.0),
        );
        let mut modal = egui::Modal::new(Id::new("preview_modal"));
        modal.backdrop_color = Color32::from_black_alpha(224);
        modal.frame = Some(Frame::NONE);
        let mut close = false;
        let resp = modal.show(ctx, |ui| {
            let (area_rect, img_resp) =
                ui.allocate_exact_size(size, Sense::CLICK | Sense::DRAG);
            let Some(mut pv) = self.preview.take() else {
                return;
            };
            let Some(&image_idx) = pv.order.get(pv.pos) else {
                self.preview = Some(pv);
                close = true;
                return;
            };
            if image_idx >= self.images.len() {
                self.preview = Some(pv);
                close = true;
                return;
            }
            let meta = self.images[image_idx].clone();

            let pointer = ctx.input(|i| i.pointer.hover_pos());
            if let Some(p) = pointer {
                let moved = self
                    .last_pointer
                    .map(|lp| (lp - p).length() > 0.6)
                    .unwrap_or(true);
                if moved {
                    pv.last_activity = now;
                    self.last_pointer = Some(p);
                }
            }
            let any_input = ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(e, egui::Event::Key { pressed: true, .. })
                        || matches!(e, egui::Event::MouseWheel { .. })
                        || matches!(e, egui::Event::PointerButton { pressed: true, .. })
                })
            });
            if any_input {
                pv.last_activity = now;
            }

            // Keep HUD visible while the pointer is over any HUD surface.
            let top_rect = Rect::from_min_max(
                pos2(area_rect.left() + 16.0, area_rect.top() + 16.0),
                pos2(
                    area_rect.left() + 16.0 + (area_rect.width() * 0.62).min(520.0),
                    area_rect.top() + 118.0,
                ),
            );
            let nav_h = 56.0f32;
            let left_nav_rect = Rect::from_min_size(
                pos2(area_rect.left() + 12.0, area_rect.center().y - nav_h * 0.5),
                vec2(36.0, nav_h),
            );
            let right_nav_rect = Rect::from_min_size(
                pos2(area_rect.right() - 48.0, area_rect.center().y - nav_h * 0.5),
                vec2(36.0, nav_h),
            );
            let bar_w = 600.0f32.min(area_rect.width() - 24.0);
            let bar_rect = Rect::from_center_size(
                pos2(area_rect.center().x, area_rect.bottom() - 36.0),
                vec2(bar_w, 56.0),
            );
            if let Some(p) = pointer {
                if bar_rect.contains(p)
                    || left_nav_rect.contains(p)
                    || right_nav_rect.contains(p)
                    || top_rect.contains(p)
                {
                    pv.last_activity = now;
                }
            }
            let age = now - pv.last_activity;
            let hud_alpha = (((3.0 - age) / 0.35).clamp(0.0, 1.0)) as f32;
            let hud_visible = hud_alpha > 0.01;

            let key_full = DecodeKey {
                tier: Tier::Full,
                path: meta.path.clone(),
                width: FULL_WIDTH,
            };
            let key_hi = DecodeKey {
                tier: Tier::Hi,
                path: meta.path.clone(),
                width: HI_WIDTH,
            };
            // Any grid thumbnail already in the texture cache gives an instant
            // placeholder while the 1280px hi-res / full-res decode runs.
            let fallback_thumbs: Vec<DecodeKey> = [420u32, 260, 160, 96]
                .iter()
                .map(|&w| DecodeKey {
                    tier: Tier::Thumb,
                    path: meta.path.clone(),
                    width: w,
                })
                .collect();

            // Asset requests: thumb immediately, hi right away, full when idle/zoomed.
            self.request_thumb_path(&meta.path, &meta.thumb_path, 420);
            self.request_hi(&meta.path);
            let elapsed = now - pv.opened_at;
            if (elapsed > 0.45 || pv.zoom > 1.12) && !pv.full_requested {
                pv.full_requested = true;
                self.request_full(&meta.path);
            }

            // Choose the best loaded texture.
            let mut draw_key: Option<DecodeKey> = None;
            let mut quality: &'static str = "Loading…";
            if self.cache.contains(&key_full) {
                draw_key = Some(key_full.clone());
                quality = "Full-res";
            } else if self.cache.contains(&key_hi) {
                draw_key = Some(key_hi.clone());
                quality = "Hi-res 1280";
            } else {
                for k in &fallback_thumbs {
                    if self.cache.contains(k) {
                        draw_key = Some(k.clone());
                        quality = if k.width >= 420 { "Thumbnail 420" } else { "Thumbnail" };
                        break;
                    }
                }
            }
            let draw: Option<(TextureId, u32, u32)> = draw_key
                .as_ref()
                .and_then(|k| self.cache.get(k).map(|e| (e.handle.id(), e.w, e.h)));
            let (tex_w, tex_h) = draw.map(|(_, w, h)| (w as f32, h as f32)).unwrap_or((16.0, 9.0));

            let fit_scale = ((area_rect.width() - 24.0) / tex_w)
                .min((area_rect.height() - 24.0) / tex_h)
                .max(0.005);
            let fit_w = tex_w * fit_scale;
            let fit_h = tex_h * fit_scale;

            // Wheel/pinch zoom anchored at cursor.
            let over_area = pointer.map(|p| area_rect.contains(p)).unwrap_or(false);
            let scroll_delta = ctx.input(|i| i.smooth_scroll_delta);
            let pinch = ctx.input(|i| i.zoom_delta());
            let mut factor_opt: Option<f32> = None;
            if over_area {
                if (pinch - 1.0).abs() > 1e-4 {
                    factor_opt = Some(pinch);
                } else if scroll_delta.y.abs() > 0.01 {
                    factor_opt = Some((1.0018_f32).powf(scroll_delta.y));
                }
            }
            if let Some(factor) = factor_opt {
                let old_zoom = pv.zoom;
                let new_zoom = (old_zoom * factor).clamp(1.0, 8.0);
                if (new_zoom - old_zoom).abs() > 1e-5 {
                    let c = area_rect.center();
                    let cursor = pointer.unwrap_or(c);
                    let rel = cursor - c - pv.pan;
                    pv.pan += rel * (1.0 - new_zoom / old_zoom);
                    pv.zoom = new_zoom;
                    pv.last_activity = now;
                }
                // egui smooths wheel notches over multiple frames; keep
                // repainting until the accumulated delta is fully applied.
                ctx.request_repaint();
            }

            // Drag to pan.
            if img_resp.dragged_by(PointerButton::Primary) {
                pv.pan += img_resp.drag_delta();
                pv.last_activity = now;
            }
            if pv.zoom <= 1.0001 {
                pv.pan = Vec2::ZERO;
            } else {
                let disp_w = fit_w * pv.zoom;
                let disp_h = fit_h * pv.zoom;
                let max_px = ((disp_w - area_rect.width()) * 0.5).max(0.0);
                let max_py = ((disp_h - area_rect.height()) * 0.5).max(0.0);
                pv.pan.x = pv.pan.x.clamp(-max_px, max_px);
                pv.pan.y = pv.pan.y.clamp(-max_py, max_py);
            }

            // Double-click toggles fit ↔ ~2.2x around cursor.
            if img_resp.double_clicked() {
                let c = area_rect.center();
                let cursor = img_resp.interact_pointer_pos().unwrap_or(c);
                if pv.zoom > 1.01 {
                    pv.zoom = 1.0;
                    pv.pan = Vec2::ZERO;
                } else {
                    let new_zoom = 2.2_f32;
                    let rel = cursor - c - pv.pan;
                    pv.pan += rel * (1.0 - new_zoom / pv.zoom);
                    pv.zoom = new_zoom;
                }
                pv.last_activity = now;
            }

            // Paint image panel.
            let painter = ui.painter_at(area_rect);
            painter.rect_filled(
                area_rect,
                CornerRadius::same(14),
                Color32::from_rgb(0x0a, 0x0b, 0x0c),
            );
            painter.rect_stroke(
                area_rect,
                CornerRadius::same(14),
                Stroke::new(1.0, Color32::from_white_alpha(22)),
                StrokeKind::Inside,
            );
            let disp_w = fit_w * pv.zoom;
            let disp_h = fit_h * pv.zoom;
            let img_rect = Rect::from_center_size(area_rect.center() + pv.pan, vec2(disp_w, disp_h));
            if let Some((id, _, _)) = draw {
                painter.image(
                    id,
                    img_rect,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            } else {
                // Placeholder skeleton tinted from the image's library entry.
                let sk_w = (area_rect.width() * 0.42).clamp(160.0, 520.0);
                let sk_h = (sk_w * 9.0 / 16.0).min(area_rect.height() * 0.45);
                let sk = Rect::from_center_size(area_rect.center(), vec2(sk_w, sk_h));
                painter.rect_filled(sk, CornerRadius::same(10), meta.tint);
                painter.rect_stroke(
                    sk,
                    CornerRadius::same(10),
                    Stroke::new(1.0, Color32::from_white_alpha(18)),
                    StrokeKind::Inside,
                );
                painter.text(
                    sk.center(),
                    Align2::CENTER_CENTER,
                    "Loading image…",
                    egui::FontId::proportional(13.0),
                    Color32::from_rgb(0xc8, 0xcc, 0xd2),
                );
            }

            // HUD: metadata top-left, side navigation, controls bottom-center.
            let mut nav_delta: i32 = 0;
            let mut fav_clicked = false;
            let mut apply_clicked = false;
            let mut copy_clicked = false;

            if hud_visible {
                let tex_dims = draw
                    .map(|(_, w, h)| format!("{w}×{h}"))
                    .unwrap_or_else(|| "—".to_string());

                // Metadata card (compact, clear hierarchy, truncating labels).
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(top_rect)
                        .layout(Layout::top_down(Align::LEFT)),
                    |ui| {
                        ui.set_max_width(top_rect.width());
                        ui.multiply_opacity(hud_alpha);
                        let inner_w = (top_rect.width() - 24.0).max(120.0);
                        Frame::new()
                            .fill(Color32::from_black_alpha(168))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 9))
                            .stroke(Stroke::new(1.0, Color32::from_white_alpha(26)))
                            .show(ui, |ui| {
                                ui.set_max_width(inner_w);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&meta.name)
                                            .size(15.5)
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                                ui.add_space(2.0);
                                let info = format!(
                                    "{}  ·  {}  ·  {}  ·  {}",
                                    meta.gallery,
                                    paths::fmt_bytes(meta.size),
                                    tex_dims,
                                    quality
                                );
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(info)
                                            .size(12.0)
                                            .color(Color32::from_rgb(0xcf, 0xd3, 0xd8)),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                                ui.add_space(1.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&meta.path)
                                            .size(11.0)
                                            .color(Color32::from_rgb(0x9a, 0xa1, 0xaa)),
                                    )
                                    .truncate()
                                    .selectable(false),
                                );
                            });
                    },
                );

                // Side navigation arrows, vertically centered.
                let nav_button = |ui: &mut Ui, rect: Rect, label: &str| -> bool {
                    ui.scope_builder(
                        UiBuilder::new()
                            .max_rect(rect)
                            .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                        |ui| {
                            ui.multiply_opacity(hud_alpha);
                            let style = ui.style_mut();
                            style.visuals.widgets.inactive.bg_fill =
                                Color32::from_black_alpha(150);
                            style.visuals.widgets.inactive.weak_bg_fill =
                                Color32::from_black_alpha(150);
                            style.visuals.widgets.inactive.bg_stroke =
                                Stroke::new(1.0, Color32::from_white_alpha(30));
                            style.visuals.widgets.hovered.bg_fill =
                                Color32::from_black_alpha(205);
                            style.visuals.widgets.hovered.weak_bg_fill =
                                Color32::from_black_alpha(205);
                            style.visuals.widgets.hovered.bg_stroke =
                                Stroke::new(1.0, Color32::from_white_alpha(74));
                            style.visuals.widgets.active.bg_fill = C_ACCENT_SOFT;
                            style.visuals.widgets.active.weak_bg_fill = C_ACCENT_SOFT;
                            style.visuals.widgets.active.bg_stroke =
                                Stroke::new(1.0, C_ACCENT);
                            ui.add(
                                egui::Button::new(
                                    RichText::new(label)
                                        .size(16.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .min_size(rect.size())
                                .corner_radius(CornerRadius::same(9)),
                            )
                        },
                    )
                    .inner
                    .clicked()
                };
                if nav_button(ui, left_nav_rect, "<") {
                    nav_delta = -1;
                }
                if nav_button(ui, right_nav_rect, ">") {
                    nav_delta = 1;
                }

                // Bottom action bar.
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(bar_rect)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| {
                        ui.multiply_opacity(hud_alpha);
                        Frame::new()
                            .fill(Color32::from_black_alpha(190))
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(Margin::symmetric(12, 8))
                            .stroke(Stroke::new(1.0, Color32::from_white_alpha(28)))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(7.0, 0.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(format!(
                                                "{} / {}",
                                                fmt_count(pv.pos + 1),
                                                fmt_count(pv.order.len())
                                            ))
                                            .size(12.0)
                                            .color(Color32::from_rgb(0xcf, 0xd3, 0xd8)),
                                        )
                                        .selectable(false),
                                    );
                                    ui.separator();
                                    if primary_button(
                                        ui,
                                        RichText::new("Set Wallpaper")
                                            .size(13.0)
                                            .strong()
                                            .color(C_ACCENT_TEXT),
                                        vec2(0.0, 32.0),
                                        self.task_running.is_none(),
                                    )
                                    .on_hover_text("Set as wallpaper using current fill mode")
                                    .clicked()
                                    {
                                        apply_clicked = true;
                                    }
                                    let is_fav = self.favorites.contains(&meta.path);
                                    if favorite_button(
                                        ui,
                                        RichText::new(if is_fav {
                                            "♥ Favorited"
                                        } else {
                                            "♥ Favorite"
                                        })
                                        .size(13.0)
                                        .color(if is_fav { C_FAV } else { C_TEXT }),
                                        vec2(0.0, 32.0),
                                        is_fav,
                                    )
                                    .on_hover_text("Toggle favorite (F)")
                                    .clicked()
                                    {
                                        fav_clicked = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new("Copy Path")
                                                .min_size(vec2(0.0, 32.0))
                                                .corner_radius(CornerRadius::same(8)),
                                        )
                                        .on_hover_text("Copy image path to clipboard")
                                        .clicked()
                                    {
                                        copy_clicked = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new("Close")
                                                .min_size(vec2(0.0, 32.0))
                                                .corner_radius(CornerRadius::same(8)),
                                        )
                                        .on_hover_text("Close preview (Esc)")
                                        .clicked()
                                    {
                                        close = true;
                                    }
                                });
                            });
                    },
                );
            }

            self.preview = Some(pv);
            if nav_delta != 0 {
                self.preview_nav(nav_delta, now);
            } else {
                if fav_clicked {
                    self.toggle_favorite_by_image(image_idx, now);
                }
                if apply_clicked && self.task_running.is_none() {
                    self.spawn_apply(meta.path.clone(), meta.gallery.clone());
                }
                if copy_clicked {
                    ctx.copy_text(meta.path.clone());
                    self.toast("Copied path to clipboard", ToastKind::Info, now);
                }
            }
        });
        if close || resp.should_close() {
            self.close_preview();
        }
    }

    // -----------------------------------------------------------------------
    // In-window settings modal
    // -----------------------------------------------------------------------
    pub fn settings_modal(&mut self, ctx: &egui::Context, now: f64) {
        let screen = ctx.content_rect();
        let modal_w = (screen.width() - 56.0).clamp(540.0, 720.0);
        let scroll_h = (screen.height() - 196.0).clamp(220.0, 620.0);
        let mut modal = egui::Modal::new(Id::new("settings_modal"));
        modal.backdrop_color = Color32::from_black_alpha(176);
        modal.frame = Some(
            Frame::new()
                .fill(C_SURFACE)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(Margin::symmetric(22, 20))
                .stroke(Stroke::new(1.0, C_BORDER_STRONG)),
        );
        let confirm_was_open = self.settings_confirm_reset;
        let mut close_clicked = false;
        let resp = modal.show(ctx, |ui| {
            ui.set_min_width(modal_w);
            ui.set_max_width(modal_w);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Settings")
                        .size(20.0)
                        .strong()
                        .color(C_TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new("Done")
                                .min_size(vec2(64.0, 30.0))
                                .corner_radius(CornerRadius::same(7)),
                        )
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });
            ui.add_space(4.0);

            ui.allocate_ui_with_layout(
                vec2(modal_w, scroll_h),
                Layout::top_down(Align::LEFT),
                |ui| {
            ScrollArea::vertical()
                .id_salt("settings_scroll")
                .max_height(scroll_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(modal_w);

                    // ---------------- Disk usage ----------------
                    section_title(ui, "Disk usage");
                    if let Some(d) = self.disk {
                        let total = (d.thumbs_bytes + d.hi_bytes + d.db_bytes).max(1);
                        let c_thumbs = C_ACCENT;
                        let c_hi = Color32::from_rgb(0x53, 0x72, 0x9c);
                        let c_db = Color32::from_rgb(0x59, 0x60, 0x69);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(vec2(modal_w, 10.0), Sense::hover());
                        let bp = ui.painter();
                        bp.rect_filled(bar_rect, CornerRadius::same(5), C_SURFACE2);
                        let segs = [
                            (d.thumbs_bytes, c_thumbs),
                            (d.hi_bytes, c_hi),
                            (d.db_bytes, c_db),
                        ];
                        let mut x = bar_rect.left();
                        for (i, (bytes, col)) in segs.iter().enumerate() {
                            if *bytes == 0 {
                                continue;
                            }
                            let mut w = bar_rect.width() * (*bytes as f32 / total as f32);
                            if i < 2 {
                                w = w.max(2.0);
                            }
                            let right = (x + w).min(bar_rect.right());
                            let seg = Rect::from_min_max(
                                pos2(x, bar_rect.top()),
                                pos2(right, bar_rect.bottom()),
                            );
                            if seg.width() > 0.5 {
                                bp.rect_filled(seg, CornerRadius::same(5), *col);
                            }
                            x = right;
                        }
                        ui.add_space(10.0);
                        let thumbs_sub = format!(
                            "{} files · cap {}",
                            fmt_count(d.thumbs_files as usize),
                            fmt_gb(self.cfg.max_thumbs_gb)
                        );
                        let hi_sub = format!(
                            "{} files · cap {}",
                            fmt_count(d.hi_files as usize),
                            fmt_gb(self.cfg.max_hi_gb)
                        );
                        ui.columns(3, |cols| {
                            stat_block(
                                &mut cols[0],
                                c_thumbs,
                                "Thumbnails",
                                d.thumbs_bytes,
                                &thumbs_sub,
                            );
                            stat_block(
                                &mut cols[1],
                                c_hi,
                                "Hi-res cache",
                                d.hi_bytes,
                                &hi_sub,
                            );
                            stat_block(
                                &mut cols[2],
                                c_db,
                                "Index DB",
                                d.db_bytes,
                                "SQLite index",
                            );
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0));
                            ui.add_space(4.0);
                            ui.label(RichText::new("Measuring cache…").size(12.5).color(C_MUTED));
                        });
                    }
                    ui.add_space(12.0);

                    let ram_used = self.cache.used_bytes() as u64;
                    let ram_cap = self.cache.cap_bytes().max(1) as u64;
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("RAM textures")
                                .size(12.5)
                                .color(C_TEXT),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} / {} · {} textures",
                                paths::fmt_bytes(ram_used),
                                paths::fmt_bytes(ram_cap),
                                fmt_count(self.cache.len())
                            ))
                            .size(11.5)
                            .color(C_MUTED),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new("Refresh usage")
                                        .min_size(vec2(0.0, 26.0))
                                        .corner_radius(CornerRadius::same(7)),
                                )
                                .on_hover_text("Re-measure cache sizes on disk")
                                .clicked()
                            {
                                self.spawn_disk_usage();
                            }
                        });
                    });
                    ui.add_space(5.0);
                    usage_bar(ui, ram_used as f32 / ram_cap as f32, C_ACCENT, 6.0);

                    subtle_divider(ui);

                    // ---------------- Cache & memory ----------------
                    section_title(ui, "Cache & memory");
                    let mut hi_changed = false;
                    if ui
                        .checkbox(
                            &mut self.cfg.hi_cache_enabled,
                            RichText::new("Hi-res cache for hover & preview").size(13.0),
                        )
                        .on_hover_text("1280 px JPEG used for grid hover and the preview overlay")
                        .changed()
                    {
                        hi_changed = true;
                    }
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(
                                    "1280 px JPEG used for grid hover previews and the preview overlay.",
                                )
                                .size(11.5)
                                .color(C_MUTED),
                            )
                            .wrap()
                            .selectable(false),
                        );
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        row_label(ui, "Texture RAM budget", 172.0);
                        ui.spacing_mut().slider_width = 270.0;
                        let r = ui.add(
                            egui::Slider::new(&mut self.cfg.pixmap_cache_mb, 64..=2048)
                                .suffix(" MB"),
                        );
                        if r.changed() {
                            self.cache.set_cap_mb(self.cfg.pixmap_cache_mb);
                            self.cfg_dirty_at = Some(now);
                        }
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        row_label(ui, "Cache caps", 172.0);
                        ui.add(
                            egui::Label::new(RichText::new("Thumbs").size(12.0).color(C_MUTED))
                                .selectable(false),
                        );
                        let r = ui.add(
                            egui::DragValue::new(&mut self.cfg.max_thumbs_gb)
                                .speed(0.5)
                                .range(0.5..=128.0)
                                .suffix(" GB"),
                        );
                        if r.changed() {
                            self.cfg_dirty_at = Some(now);
                        }
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(RichText::new("Hi-res").size(12.0).color(C_MUTED))
                                .selectable(false),
                        );
                        let r = ui.add(
                            egui::DragValue::new(&mut self.cfg.max_hi_gb)
                                .speed(0.5)
                                .range(0.5..=256.0)
                                .suffix(" GB"),
                        );
                        if r.changed() {
                            self.cfg_dirty_at = Some(now);
                        }
                    });
                    if hi_changed {
                        self.cfg_dirty_at = Some(now);
                        self.failed.clear();
                    }

                    subtle_divider(ui);

                    // ---------------- Library root ----------------
                    section_title(ui, "Library root");
                    let save_w = 116.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                        let w = (ui.available_width() - save_w - 8.0).max(160.0);
                        if ui
                            .add(
                                TextEdit::singleline(&mut self.cfg.root)
                                    .desired_width(w)
                                    .margin(Margin::symmetric(9, 5)),
                            )
                            .changed()
                        {
                            self.cfg_dirty_at = Some(now);
                        }
                        let busy = self.task_running.is_some();
                        if primary_button(
                            ui,
                            RichText::new("Save & Sync")
                                .size(13.0)
                                .strong()
                                .color(C_ACCENT_TEXT),
                            vec2(save_w, 30.0),
                            !busy,
                        )
                        .clicked()
                        {
                            let _ = save_config(&self.cfg);
                            self.cfg_dirty_at = None;
                            self.spawn_sync();
                        }
                    });
                    ui.add_space(5.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Each top-level subfolder becomes a gallery chip; images directly in the root go to “General”.",
                            )
                            .size(11.5)
                            .color(C_MUTED),
                        )
                        .wrap()
                        .selectable(false),
                    );

                    subtle_divider(ui);

                    // ---------------- Maintenance ----------------
                    section_title(ui, "Maintenance");
                    let busy = self.task_running.is_some();
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(7.0, 7.0);
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Sync")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text("Incrementally rescan the root folder")
                            .clicked()
                        {
                            let _ = save_config(&self.cfg);
                            self.cfg_dirty_at = None;
                            self.spawn_sync();
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Warm Cache")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text("Pre-generate missing thumbs and hi-res JPEGs")
                            .clicked()
                        {
                            self.spawn_warm();
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Clear Thumbs")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text("Delete all cached grid thumbnails")
                            .clicked()
                        {
                            self.spawn_clear("thumbnails", Some(Tier::Thumb));
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Clear Hi-res")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text("Delete all cached 1280 px hi-res JPEGs")
                            .clicked()
                        {
                            self.spawn_clear("hi-res cache", Some(Tier::Hi));
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Clear RAM")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text("Drop all uploaded textures")
                            .clicked()
                        {
                            self.cache.clear();
                            self.toast("Cleared texture RAM cache", ToastKind::Info, now);
                            self.spawn_disk_usage();
                        }
                        if ui
                            .add_enabled(
                                !busy,
                                egui::Button::new("Prune Orphans")
                                    .min_size(vec2(0.0, 30.0))
                                    .corner_radius(CornerRadius::same(7)),
                            )
                            .on_hover_text(
                                "Delete cached thumbs/hi files not matching any indexed image",
                            )
                            .clicked()
                        {
                            self.spawn_prune_orphans();
                        }
                    });

                    ui.add_space(12.0);
                    // Destructive operation in its own clearly separated card.
                    Frame::new()
                        .fill(Color32::from_rgb(0x23, 0x18, 0x17))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 12))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(0x55, 0x32, 0x2f)))
                        .show(ui, |ui| {
                            ui.set_min_width((modal_w - 30.0).max(200.0));
                            ui.set_max_width((modal_w - 30.0).max(200.0));
                            ui.label(
                                RichText::new("Danger zone")
                                    .size(11.5)
                                    .strong()
                                    .color(C_DANGER),
                            );
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Resetting deletes the SQLite index (favorites and metadata) and state.json. Wallpaper files and cached thumbs/hi-res files are kept.",
                                    )
                                    .size(11.5)
                                    .color(Color32::from_rgb(0xb9, 0xa9, 0xa6)),
                                )
                                .wrap()
                                .selectable(false),
                            );
                            ui.add_space(9.0);
                            if danger_button(
                                ui,
                                RichText::new("Reset Index & State")
                                    .size(13.0)
                                    .color(C_DANGER),
                                vec2(0.0, 32.0),
                                !busy,
                                false,
                            )
                            .clicked()
                            {
                                self.settings_confirm_reset = true;
                            }
                        });

                    if let Some(task) = self.task_running.clone() {
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0));
                            ui.add_space(2.0);
                            let text = match &self.task_progress {
                                Some((_, d, t)) if *t > 0 => format!("{task}  {d}/{t}"),
                                _ => task,
                            };
                            ui.label(RichText::new(text).size(12.5).color(C_TEXT));
                            if let Some((_, d, t)) = self.task_progress {
                                if t > 0 {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{:.0}%",
                                                (d as f32 / t as f32 * 100.0).clamp(0.0, 100.0)
                                            ))
                                            .size(11.5)
                                            .color(C_MUTED),
                                        );
                                    });
                                }
                            }
                        });
                        if let Some((_, d, t)) = self.task_progress {
                            if t > 0 {
                                ui.add_space(5.0);
                                usage_bar(ui, d as f32 / t as f32, C_ACCENT, 6.0);
                            }
                        }
                    }

                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(
                                "Cache settings save automatically. Use Shuffle and Auto-rotate from the top bar.",
                            )
                            .size(11.5)
                            .color(C_MUTED),
                        )
                        .wrap()
                        .selectable(false),
                    );
                    ui.add_space(2.0);
                });
                },
            );
        });
        if (close_clicked || resp.should_close()) && !confirm_was_open {
            self.settings_open = false;
            self.settings_confirm_reset = false;
            let _ = save_config(&self.cfg);
            self.cfg_dirty_at = None;
        }

        if self.settings_confirm_reset {
            let busy = self.task_running.is_some();
            let mut confirm_modal = egui::Modal::new(Id::new("reset_confirm_modal"));
            confirm_modal.backdrop_color = Color32::from_black_alpha(140);
            confirm_modal.frame = Some(
                Frame::new()
                    .fill(C_SURFACE)
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(20))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(0x6a, 0x3d, 0x39))),
            );
            let c_resp = confirm_modal.show(ctx, |ui| {
                let w = 400.0_f32.min(screen.width() - 80.0).max(280.0);
                ui.set_min_width(w);
                ui.set_max_width(w);
                ui.label(
                    RichText::new("Reset index & state?")
                        .size(17.0)
                        .strong()
                        .color(C_TEXT),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            "This deletes the SQLite index, favorites, and state.json. Wallpaper files and cached thumbs/hi-res remain.",
                        )
                        .size(12.5)
                        .color(C_MUTED),
                    )
                    .wrap()
                    .selectable(false),
                );
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                    if danger_button(
                        ui,
                        RichText::new("Confirm Reset")
                            .size(13.0)
                            .strong()
                            .color(Color32::from_rgb(0x2a, 0x0e, 0x0b)),
                        vec2(118.0, 32.0),
                        !busy,
                        true,
                    )
                    .clicked()
                    {
                        self.settings_confirm_reset = false;
                        self.spawn_reset();
                    }
                    if ui
                        .add(
                            egui::Button::new("Cancel")
                                .min_size(vec2(72.0, 32.0))
                                .corner_radius(CornerRadius::same(7)),
                        )
                        .clicked()
                    {
                        self.settings_confirm_reset = false;
                    }
                });
            });
            if c_resp.should_close() {
                self.settings_confirm_reset = false;
            }
        }
    }
}

// Keep PreviewState imported for readers/tests of this module's signatures.
#[allow(dead_code)]
fn _preview_state_type(_: Option<&PreviewState>) {}
