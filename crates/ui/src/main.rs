use std::sync::Arc;

mod app;
mod env_tab;
mod hammer;
mod output_window;
mod steam;

fn main() -> eframe::Result {
    let icon = Arc::new(eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icon.png is a valid PNG"));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("KZ Randomizer")
            .with_icon(icon.clone())
            // High enough for the whole Map tab during a build, with the CT hammering at the bottom
            .with_inner_size([600.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KZ Randomizer",
        options,
        Box::new(|cc| Ok(Box::new(app::LauncherApp::new(&cc.egui_ctx, icon)))),
    )
}
