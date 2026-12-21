# Omarchy Walls

A fast, native wallpaper gallery for Omarchy. Omarchy Walls indexes folders of movie-frame wallpapers and gives you a virtualized, smoothly zoomable grid, a full-resolution preview overlay, and one-click applying through `swaybg` — plus a JSON/CLI surface for `eww` widgets and scripts.

Built in Rust with `eframe`/`egui` + `wgpu`, a SQLite index, and a shared core library used by both the desktop GUI and the `omarchy-walls` CLI.

## Features

- **Large libraries stay fast** — virtualized grid, background JPEG decoding with a bounded decode pool, priority queues, request generation cancellation, and separate grids for galleries or the whole library.
- **Smooth grid navigation** — cursor-anchored Ctrl+Scroll / pinch zoom (8%–250%), fit-all view, drag scrubber, optional smooth scrolling, adjustable card scale, hover previews, favorites, and captions.
- **Full-res preview** — double-click or press Enter for a zoomable/pannable preview with metadata, previous/next navigation, favorite toggle, copy path, and **Set Wallpaper**.
- **Two-level caches** — `thumbs/` (grid) and optional `hi/` (hover + preview) JPEG caches with size caps, plus an in-memory texture LRU budget, disk-usage breakdown, and pruning tools in Settings.
- **Filters & views** — library-wide search, All Photos, Favorites, and per-gallery chips; Shuffle and timed Auto-rotate.
- **Native Omarchy look** — compact dark, minimal UI with a restrained blue accent.
- **CLI + eww integration** — everything the GUI uses is also available headlessly as JSON-friendly commands.

## Workspace layout

```text
crates/
  core/   shared config, state, paths, SQLite index, scanner, decoder, cache pruner, wallpaper apply
  cli/    omarchy-walls-cli (installed as `omarchy-walls`)
  gui/    omarchy-walls-gui (eframe + egui + wgpu desktop app)
```

## Build

Requirements: Rust (stable, edition 2021), a C toolchain and SQLite dev/runtime support for the bundled `rusqlite` build, and Wayland for the GUI.

```bash
cargo build --release
cargo test -p omarchy-walls-core --release
```

Binaries are written to `target/release/omarchy-walls-gui` and `target/release/omarchy-walls-cli`.

## Install

```bash
install -m755 target/release/omarchy-walls-gui ~/.local/bin/omarchy-walls-gui
install -m755 target/release/omarchy-walls-cli ~/.local/bin/omarchy-walls
ln -sf omarchy-walls-gui ~/.local/bin/omarchy-movie-walls
```

Launch from your app launcher or:

```bash
omarchy-walls-gui
```

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| Scroll | Scroll grid · drag right scrubber to jump |
| Ctrl + Scroll | Zoom grid 0.08×–2.5× (cursor anchored) |
| Ctrl + 0 | Reset grid zoom to 100% |
| Ctrl + Shift + 0 | Fit entire gallery in view |
| Ctrl + F | Focus library-wide search (Esc clears) |
| Double-click / Enter | Open preview overlay (never applies) |
| ← / → | Previous / next image in preview |
| Wheel in preview | Zoom around cursor · drag to pan |
| F | Toggle favorite |
| Esc | Close overlay / clear search |
| R | Shuffle: set random wallpaper from the current view |
| Ctrl + , | Open settings |
| F11 | Toggle fullscreen |
| ? | Toggle the shortcut cheat sheet |

## Configuration & data

- **Config:** `$XDG_CONFIG_HOME/omarchy-movie-walls/config.json` (default `~/.config/omarchy-movie-walls/config.json`)
- **Cache/index/state:** `$XDG_CACHE_HOME/omarchy-movie-walls/` (default `~/.cache/omarchy-movie-walls/`)
  - `index.sqlite3` — wallpaper index
  - `state.json` — last gallery, page, and current wallpaper
  - `thumbs/`, `hi/` — thumbnail and hi-res caches
  - `swaybg.log` — apply log

Unknown keys in `config.json` are preserved across writes.

Key `config.json` fields:

| Field | Description |
| --- | --- |
| `root` | Root directory containing one subfolder per gallery |
| `mode`, `outputs` | `swaybg` scaling mode (`fill`, `fit`, `stretch`, `center`, `tile`) and optional output list |
| `thumb_width`, `thumb_policy` | Grid thumbnail width and policy (`off`, `lazy`, `prebuild`) |
| `rotate_minutes` | Auto-rotate interval in minutes (`0` = off) |
| `card_scale`, `smooth_scroll`, `scroll_speed`, `show_captions` | Grid presentation options |
| `remember_position`, `prefetch_neighbors`, `infinite_scroll` | Navigation and loading behavior |
| `hi_cache_enabled`, `pixmap_cache_mb`, `scan_workers` | Hi-res cache toggle, texture RAM budget, scan worker count |
| `max_thumbs_gb`, `max_hi_gb` | Disk cache budgets in GB |

## CLI

The installed `omarchy-walls` binary mirrors the headless tooling used by scripts and eww:

```bash
omarchy-walls sync [--root DIR] [--no-thumbs] [--human]
omarchy-walls warm --gallery __all__ [--thumb-width 420] [--hi-width 1280]
omarchy-walls prune [--dry-run] [--vacuum]
omarchy-walls set /path/to/wallpaper.jpg
omarchy-walls list --gallery S1E5 --page 1 --limit 24 --query ""
omarchy-walls eww-state --gallery __all__ --page 1
omarchy-walls galleries
omarchy-walls random --gallery __favorites__
omarchy-walls thumb <src> <dst> [--width 420]
omarchy-walls get-config
omarchy-walls set-config --root "/path/to/wallpapers" --rotate-minutes 30
omarchy-walls thumb-path /path/to/image.jpg
```

Aliases `scan` and `apply` are accepted for `sync` and `set`. Most commands emit JSON on stdout.

## License

MIT
