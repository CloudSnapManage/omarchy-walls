//! omarchy-walls-core — shared foundation for the native Wayland GUI + CLI.
//!
//! Workspace crates: core, cli, gui

pub mod cache;
pub mod config;
pub mod db;
pub mod decode;
pub mod list;
pub mod paths;
pub mod prune;
pub mod scanner;
pub mod state;
pub mod wallpaper;
pub mod warm;

pub use config::AppConfig;
pub use state::AppState;
