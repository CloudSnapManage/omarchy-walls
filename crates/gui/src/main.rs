//! omarchy-walls-gui — GPU-accelerated Wayland UI via eframe + egui + wgpu.

mod app;
mod decode_pool;
mod texcache;
mod views;

use eframe::egui;

fn main() -> eframe::Result {
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("warn,omarchy_walls_gui=info"),
    )
    .init();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Omarchy Walls")
            .with_app_id("omarchy-walls")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Omarchy Walls",
        options,
        Box::new(|cc| {
            app::configure_theme(&cc.egui_ctx);
            Ok(Box::new(app::WallsApp::new(&cc.egui_ctx)))
        }),
    )
}
