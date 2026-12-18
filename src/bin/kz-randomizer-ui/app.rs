use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use kz_randomizer::pipeline::{build_map, BuildError, BuildRequest};

// TODO: replace the raw settings string with controls for map type, difficulty, segments and flags.
const DEFAULT_SETTINGS: &str = "AAAAAAAAAAAAAAAAAAAAAEtaR0FSQU5EAAABBAIAAAA";

/// Where the last build is up to.
enum Status {
    Idle,
    /// A build is running on a background thread; its result arrives on this channel.
    Building(Receiver<Result<(), BuildError>>),
    Done,
    Failed(String),
}

pub struct LauncherApp {
    settings: String,
    seed: String,
    output: String,
    status: Status,
}

impl Default for LauncherApp {
    fn default() -> Self {
        LauncherApp {
            settings: DEFAULT_SETTINGS.to_string(),
            seed: time_seed().to_string(),
            output: "out".to_string(),
            status: Status::Idle,
        }
    }
}

impl LauncherApp {
    /// Run the pipeline on a background thread, so the window keeps redrawing while SDHLT runs.
    fn start_build(&mut self) {
        let request = BuildRequest {
            settings: self.settings.clone(),
            seed: self.seed.clone(),
            output: self.output.clone(),
        };
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(build_map(&request));   // the window may have closed; nothing to do then
        });
        self.status = Status::Building(receiver);
    }

    /// Pick up the result once the background build finishes.
    fn check_build(&mut self) {
        if let Status::Building(receiver) = &self.status {
            self.status = match receiver.try_recv() {
                Ok(Ok(())) => Status::Done,
                Ok(Err(e)) => Status::Failed(e.to_string()),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Status::Failed("the build stopped unexpectedly".to_string()),
            };
        }
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.check_build();
        let building = matches!(self.status, Status::Building(_));

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("KZ Randomizer");
            ui.add_space(8.0);

            ui.add_enabled_ui(!building, |ui| {
                egui::Grid::new("inputs").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Settings");
                    ui.add(egui::TextEdit::singleline(&mut self.settings).desired_width(f32::INFINITY));
                    ui.end_row();

                    ui.label("Seed");
                    ui.horizontal(|ui| {
                        ui.text_edit_singleline(&mut self.seed);
                        if ui.button("New").clicked() {
                            self.seed = time_seed().to_string();
                        }
                    });
                    ui.end_row();

                    ui.label("Output");
                    ui.text_edit_singleline(&mut self.output);   // TODO: not used by the pipeline yet
                    ui.end_row();
                });

                ui.add_space(8.0);
                if ui.button("Build map").clicked() {
                    self.start_build();
                }
            });

            ui.add_space(8.0);
            match &self.status {
                Status::Idle => {}
                Status::Building(_) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Building…");
                    });
                }
                Status::Done => {
                    ui.label("Done: the map was compiled and copied into Counter-Strike.");
                }
                Status::Failed(message) => {
                    ui.colored_label(ui.visuals().error_fg_color, message);
                }
            }
        });

        if building {
            // Nothing else wakes the window while the build runs, so check again shortly.
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

/// The default seed: seconds since 1970, as the README describes.
fn time_seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
