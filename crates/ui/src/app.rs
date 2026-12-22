use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use kz_randomizer_core::pipeline::{build_map, is_valid_map_name, BuildError, BuildRequest};
use kz_randomizer_core::progress::Progress;
use kz_randomizer_core::settings::{GameType, InputFlags, InputSettings};

const DEFAULT_SETTINGS: &str = "R0EEAAAAAwAAAAAA";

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
    settings: InputSettings,
    settings_text: String,
    seed: String,
    map_name: String,
    status: Status,
}

impl Default for LauncherApp {
    fn default() -> Self {
        LauncherApp {
            settings: InputSettings::from_base64(DEFAULT_SETTINGS).unwrap(),
            settings_text: DEFAULT_SETTINGS.to_string(),
            seed: time_seed().to_string(),
            map_name: "out".to_string(),
            status: Status::Idle,
        }
    }
}

impl LauncherApp {
    fn start_build(&mut self, request: BuildRequest) {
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
        let settings_b64 = self.settings_text.trim().to_string();
        let settings = InputSettings::from_base64(&settings_b64).map_err(|e| format!("settings: {e}"))?;
        let seed = self.seed.trim().parse()
            .map_err(|_| format!("seed must be a whole number, got {:?}", self.seed))?;
        let map_name = self.map_name.trim().to_string();
        if !is_valid_map_name(&map_name) {
            return Err(BuildError::MapName(map_name).to_string());
        }
        Ok(BuildRequest { settings, seed, map_name, settings_b64 })
    }

    fn settings_controls(&mut self, ui: &mut egui::Ui) {
        let before = self.settings;

        ui.label("Game");
        ui.horizontal(|ui| {
            for game_type in GameType::ALL {
                ui.radio_value(&mut self.settings.game_type, game_type, game_name(game_type));
            }
        });
        ui.end_row();

        ui.label("Segments");
        ui.add(egui::Slider::new(&mut self.settings.segments, 1..=u8::MAX));
        ui.end_row();

        ui.label("Flags");
        ui.vertical(|ui| {
            for flag in InputFlags::ALL {
                let mut on = self.settings.has_flag(flag);
                if ui.checkbox(&mut on, flag_name(flag)).changed() {
                    self.settings.set_flag(flag, on);
                }
            }
        });
        ui.end_row();

        if self.settings != before {
            self.settings_text = self.settings.to_base64();
        }

        ui.label("Settings string");
        let text = egui::TextEdit::singleline(&mut self.settings_text).desired_width(f32::INFINITY);
        if ui.add(text).changed() {
            if let Ok(settings) = InputSettings::from_base64(&self.settings_text) {
                self.settings = settings;
            }
        }
        ui.end_row();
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
                    self.settings_controls(ui);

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
                match self.read_inputs() {
                    Ok(request) => {
                        let command = command_line(&request);
                        ui.horizontal(|ui| {
                            ui.label("Command");
                            if ui.button("Copy").clicked() {
                                ui.ctx().copy_text(command.clone());
                            }
                        });
                        ui.add(egui::Label::new(egui::RichText::new(&command).monospace()).wrap());

                        ui.add_space(8.0);
                        if ui.button("Build map").clicked() {
                            self.start_build(request);
                        }
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                        ui.add_space(8.0);
                        ui.add_enabled(false, egui::Button::new("Build map"));
                    }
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

fn game_name(game_type: GameType) -> &'static str {
    match game_type {
        GameType::CS16 => "CS 1.6",
        GameType::CS2KZ => "CS2 KZ",
        GameType::CS2Vanilla => "CS2 Vanilla",
    }
}

fn flag_name(flag: InputFlags) -> &'static str {
    match flag {
        InputFlags::LJRoom => "Long jump room",
        InputFlags::Timer => "Timer",
        InputFlags::EmbedTextures => "Embed textures",
        InputFlags::MatchBuild => "Match build version",
        InputFlags::StrafeRoom => "Strafe room",
    }
}

fn command_line(request: &BuildRequest) -> String {
    format!(
        "cargo run -p kz-randomizer -- --settings {} --seed {} --output {}",
        request.settings_b64, request.seed, request.map_name,
    )
}

fn time_seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
