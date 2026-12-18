// Window front end: an egui app that fills in a BuildRequest and runs the same pipeline as the
// command line.
mod app;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("KZ Randomizer")
            .with_inner_size([480.0, 260.0]),
        ..Default::default()
    };
    eframe::run_native(
        "KZ Randomizer",
        options,
        Box::new(|_cc| Ok(Box::new(app::LauncherApp::default()))),
    )
}
