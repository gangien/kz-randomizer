use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use kz_randomizer_core::pipeline::{build_map, BuildError, BuildRequest};
use kz_randomizer_core::progress::Progress;
use kz_randomizer_core::settings::InputSettings;

// TODO: replace the raw settings string with controls for map type, difficulty, segments and flags.
const DEFAULT_SETTINGS: &str = "R0EEAAAAAQAAAAAA";

enum Message {
    Progress(Progress),
    Finished(Result<(), BuildError>),
}

enum Status {
    Idle,
    Building { receiver: Receiver<Message>, progress: Option<Progress> },
    Done,
    Failed(String),
}

pub struct LauncherApp {
    settings: String,
    seed: String,
    map_name: String,
    status: Status,
}

impl Default for LauncherApp {
    fn default() -> Self {
        LauncherApp {
            settings: DEFAULT_SETTINGS.to_string(),
            seed: time_seed().to_string(),
            map_name: "out".to_string(),
            status: Status::Idle,
        }
    }
}

impl LauncherApp {
    fn start_build(&mut self) {
        let request = match self.read_inputs() {
            Ok(request) => request,
            Err(e) => {
                self.status = Status::Failed(e);
                return;
            }
        };
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = build_map(&request, |progress| {
                let _ = sender.send(Message::Progress(progress));
            });
            let _ = sender.send(Message::Finished(result));
        });
        self.status = Status::Building { receiver, progress: None };
    }

    fn read_inputs(&self) -> Result<BuildRequest, String> {
        let settings = InputSettings::from_base64(&self.settings).map_err(|e| format!("settings: {e}"))?;
        let settings_b64 = self.settings.clone();
        let seed = self.seed.trim().parse()
            .map_err(|_| format!("seed must be a whole number, got {:?}", self.seed))?;
        Ok(BuildRequest { settings, seed, map_name: self.map_name.trim().to_string(), settings_b64 })
    }

    fn check_build(&mut self) {
        while let Status::Building { receiver, progress } = &mut self.status {
            self.status = match receiver.try_recv() {
                Ok(Message::Progress(latest)) => {
                    *progress = Some(latest);
                    continue;
                }
                Ok(Message::Finished(Ok(()))) => Status::Done,
                Ok(Message::Finished(Err(e))) => Status::Failed(e.to_string()),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Status::Failed("the build stopped unexpectedly".to_string()),
            };
        }
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.check_build();
        let building = matches!(self.status, Status::Building { .. });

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

                    ui.label("Map name");
                    ui.text_edit_singleline(&mut self.map_name);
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
                Status::Building { progress, .. } => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        match progress {
                            Some(progress) => ui.label(format!("{progress}…")),
                            None => ui.label("Starting…"),
                        };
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
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
}

fn time_seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
