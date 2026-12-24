mod app;
mod env_tab;
mod hammer;
mod steam;

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icon.png is a valid PNG");
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("KZ Randomizer")
            .with_icon(icon.clone())
            .with_inner_size([600.0, 790.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KZ Randomizer",
        options,
        Box::new(move |cc| Ok(Box::new(app::LauncherApp::new(&cc.egui_ctx, &icon)))),
    )
}
