use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui;
use kz_randomizer_core::pipeline::{build_map, launch_cs2, load_command, BuildError, BuildRequest, Built, SEED_TEMPLATE};
use kz_randomizer_core::progress::Progress;
use kz_randomizer_core::settings::{GameType, GeneratorType, InputFlags, InputSettings, Length, MapType, MIN_JUMP_SEGMENTS, VERSION};

use crate::env_tab::EnvTab;
use crate::output_window::OutputWindow;
use crate::{hammer, steam};

enum Message {
    Progress(Progress),
    Finished(Result<Built, BuildError>),
}

enum Status {
    Idle,
    Building { receiver: Receiver<Message>, progress: Option<Progress> },
    Done(Built),
    Failed(String),
}

const DEFAULT_JUMP_SEGMENTS: u8 = 10;
// The ones that are on when the program starts
const DEFAULT_GENERATORS: [GeneratorType; 4] = [GeneratorType::Wander, GeneratorType::Column, GeneratorType::Evolve, GeneratorType::Bhop];

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Map,
    EnvSettings,
}

pub struct LauncherApp {
    tab: Tab,
    env_tab: EnvTab,
    settings: InputSettings,
    settings_text: String,
    seed: String,
    debug: bool,
    map_name: String,
    status: Status,
    launch_error: Option<String>,
    // Only for debug builds, until it's closed
    output: Option<OutputWindow>,
    icon: Arc<egui::IconData>,
}

impl LauncherApp {
    pub fn new(ctx: &egui::Context, icon: Arc<egui::IconData>) -> Self {
        steam::apply_style(ctx);
        let flags = 1 << InputFlags::EmbedTextures as u32 | 1 << InputFlags::Timer as u32;
        let mut settings = InputSettings::new(GameType::CS16, MapType::Simple, 0, DEFAULT_JUMP_SEGMENTS, flags).unwrap();
        for generator in GeneratorType::ALL {
            settings.set_generator(generator, DEFAULT_GENERATORS.contains(&generator));
        }
        LauncherApp {
            tab: Tab::Map,
            env_tab: EnvTab::new(),
            settings,
            settings_text: settings.to_base64(),
            seed: time_seed().to_string(),
            debug: false,
            map_name: "out".to_string(),
            status: Status::Idle,
            launch_error: None,
            output: None,
            icon,
        }
    }

    fn start_build(&mut self, request: BuildRequest) {
        self.output = request.debug.then(|| OutputWindow::new(&request.file_name().unwrap_or_default(), self.icon.clone()));
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = build_map(&request, |progress| {
                let _ = sender.send(Message::Progress(progress));
            });
            let _ = sender.send(Message::Finished(result));
        });
        self.status = Status::Building { receiver, progress: None };
        self.launch_error = None;
    }

    fn read_inputs(&self) -> Result<BuildRequest, String> {
        let settings_b64 = self.settings_text.trim().to_string();
        let settings = InputSettings::from_base64(&settings_b64).map_err(|e| format!("settings: {e}"))?;
        let seed = self.seed.trim().parse()
            .map_err(|_| format!("seed must be a whole number, got {:?}", self.seed))?;
        let map_name = self.map_name.trim().to_string();
        let request = BuildRequest { settings, seed, map_name, settings_b64, debug: self.debug };
        request.file_name().map_err(|e| e.to_string())?;
        Ok(request)
    }

    fn settings_controls(&mut self, ui: &mut egui::Ui) {
        let before = self.settings;

        ui.label("Game");
        ui.horizontal(|ui| {
            for game_type in GameType::ALL {
                if ui.radio(self.settings.game_type == game_type, game_name(game_type)).clicked() {
                    self.settings.set_game_type(game_type);
                }
            }
        });
        ui.end_row();

        ui.label("Jump segments");
        let most = self.settings.game_type.max_jump_segments(self.settings.length);
        ui.add(egui::Slider::new(&mut self.settings.jump_segments, MIN_JUMP_SEGMENTS..=most));
        ui.end_row();

        ui.label("Length");
        ui.horizontal(|ui| {
            for length in Length::ALL {
                if ui.radio(self.settings.length == length, format!("{length:?}")).clicked() {
                    self.settings.set_length(length);
                }
            }
        });
        ui.end_row();

        ui.label("Flags");
        ui.vertical(|ui| {
            let game_type = self.settings.game_type;
            for flag in InputFlags::ALL {
                let mut on = self.settings.has_flag(flag);
                let mut checkbox = ui.checkbox(&mut on, flag_name(flag));
                if flag == InputFlags::Timer && game_type == GameType::CS2KZ {
                    checkbox = checkbox.on_hover_text("For playing without the CS2KZ plugin, which has its own timer");
                }
                if checkbox.changed() {
                    self.settings.set_flag(flag, on);
                }
            }
        });
        ui.end_row();

        ui.label("Generators");
        egui::Grid::new("generators").num_columns(3).spacing([16.0, 4.0]).show(ui, |ui| {
            for row in GeneratorType::ALL.chunks(3) {
                for &generator in row {
                    let mut on = self.settings.has_generator(generator);
                    let checkbox = egui::Checkbox::new(&mut on, generator.generator().name());
                    let checkbox = ui.add_enabled(generator.supports(self.settings.game_type), checkbox)
                        .on_disabled_hover_text(format!("It can't make {} maps", game_name(self.settings.game_type)));
                    if checkbox.changed() {
                        self.settings.set_generator(generator, on);
                    }
                }
                ui.end_row();
            }
        });
        ui.end_row();

        if self.settings != before {
            self.settings.set_current_version();
            self.settings_text = self.settings.to_base64();
        }

        ui.label("Settings string");
        ui.vertical(|ui| {
            let text = egui::TextEdit::singleline(&mut self.settings_text).desired_width(f32::INFINITY);
            if ui.add(text).changed() {
                if let Ok(settings) = InputSettings::from_base64(&self.settings_text) {
                    self.settings = settings;
                }
            }
            if let Some(warning) = InputSettings::version_warning(&self.settings_text) {
                ui.add(egui::Label::new(steam::small(&warning).color(ui.visuals().error_fg_color)).wrap());
            }
        });
        ui.end_row();
    }

    fn build_controls(&mut self, ui: &mut egui::Ui) {
        ui.label("Seed");
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.seed);
            if ui.button("New").clicked() {
                self.seed = time_seed().to_string();
            }
            ui.checkbox(&mut self.debug, "Debug").on_hover_text("Shows everything the build prints in a window of its own, and keeps the files of the build. CS 1.6 maps are built right in the folder for debug files, which is in the Env Settings tab. The files of CS2 maps are kept for a day.");
        });
        ui.end_row();

        ui.label("Map name");
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.map_name)
                .on_hover_text(format!("{SEED_TEMPLATE} becomes the seed in base64. The names of CS2 maps are always lowercase, so there it can't be turned back into the seed."));
            let has_seed = self.map_name.contains(SEED_TEMPLATE);
            if !has_seed && ui.button("Add seed").clicked() {
                self.map_name = format!("{}_{SEED_TEMPLATE}", self.map_name.trim());
            }
        });
        ui.end_row();
    }

    fn build_section(&mut self, ui: &mut egui::Ui) {
        let request = self.read_inputs();
        if let Ok(request) = &request {
            let command = command_line(request);
            steam::section(ui, "COMMAND", |ui| {
                ui.add(egui::Label::new(egui::RichText::new(&command).monospace()).wrap());
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(command);
                }
            });
        }

        if let Status::Building { progress, .. } = &self.status {
            steam::section(ui, "BUILDING", |ui| {
                ui.horizontal(|ui| {
                    hammer::show(ui);
                    ui.add_space(8.0);
                    match progress {
                        Some(progress) => ui.label(steam::title(&format!("{progress}…"))),
                        None => ui.label(steam::title("Starting…")),
                    };
                });
            });
            return;
        }

        ui.horizontal(|ui| {
            let clicked = steam::build_button(ui, request.is_ok()).clicked();
            ui.add_space(8.0);
            self.launch_button(ui);
            match request {
                Ok(request) => {
                    if clicked {
                        self.start_build(request);
                    }
                }
                Err(e) => {
                    ui.add(egui::Label::new(egui::RichText::new(e).color(ui.visuals().error_fg_color)).wrap());
                }
            }
        });
        self.show_status(ui);
    }

    // Only for CS2 maps, once they're built
    fn launch_button(&mut self, ui: &mut egui::Ui) {
        let Status::Done(built) = &self.status else { return };
        if built.game_type == GameType::CS16 {
            return;
        }
        if steam::launch_button(ui).on_hover_text("Starts CS2 on this map with -insecure, so without VAC. Restart the game before you play online.").clicked() {
            self.launch_error = launch_cs2(&built.installed).err();
        }
        ui.add_space(8.0);
    }

    fn show_status(&self, ui: &mut egui::Ui) {
        match &self.status {
            Status::Idle | Status::Building { .. } => {}
            Status::Done(built) => {
                ui.add(egui::Label::new(done_text(built)).wrap());
                if let Some(e) = &self.launch_error {
                    ui.add(egui::Label::new(egui::RichText::new(format!("could not launch the game: {e}")).color(ui.visuals().error_fg_color)).wrap());
                }
            }
            Status::Failed(message) => {
                ui.add(egui::Label::new(egui::RichText::new(message).color(ui.visuals().error_fg_color)).wrap());
            }
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        // Builds only use what's saved, so this shows that there's something left to save
        let env_name = if self.env_tab.has_changes() { "ENV SETTINGS *" } else { "ENV SETTINGS" };
        for (tab, name) in [(Tab::Map, "MAP"), (Tab::EnvSettings, env_name)] {
            if steam::tab(ui, name, self.tab == tab).clicked() && self.tab != tab {
                self.tab = tab;
                self.env_tab.refresh();
            }
        }
    }

    fn check_build(&mut self) {
        while let Status::Building { receiver, progress } = &mut self.status {
            self.status = match receiver.try_recv() {
                Ok(Message::Progress(Progress::Output(text))) => {
                    if let Some(output) = &mut self.output {
                        output.add(&text);
                    }
                    continue;
                }
                Ok(Message::Progress(latest)) => {
                    if let Some(output) = &mut self.output {
                        output.add_step(&latest.to_string());
                    }
                    *progress = Some(latest);
                    continue;
                }
                Ok(Message::Finished(Ok(built))) => Status::Done(built),
                Ok(Message::Finished(Err(e))) => Status::Failed(e.to_string()),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Status::Failed("the build stopped unexpectedly".to_string()),
            };
            if let Some(output) = &mut self.output {
                match &self.status {
                    Status::Done(built) => output.add_step(&done_text(built)),
                    Status::Failed(message) => output.add_step(&format!("Failed: {message}")),
                    Status::Idle | Status::Building { .. } => {}
                }
            }
        }
    }
}

impl eframe::App for LauncherApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.check_build();
        let building = matches!(self.status, Status::Building { .. });
        // Someone can come back from changing .env, or from installing the tools
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.env_tab.refresh();
        }

        egui::TopBottomPanel::top("header").frame(steam::header_frame()).show_separator_line(false).show(ctx, |ui| {
            steam::tab_bar(ui, |ui| {
                ui.set_min_height(34.0);
                self.tabs(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(steam::version(VERSION)));
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(4.0);
                if self.tab == Tab::EnvSettings {
                    return self.env_tab.show(ui, building, &|title, start| choose_folder(frame, title, start));
                }
                ui.add_enabled_ui(!building, |ui| {
                    steam::section(ui, "MAP SETTINGS", |ui| {
                        egui::Grid::new("settings").num_columns(2).min_col_width(84.0).spacing([16.0, 8.0]).show(ui, |ui| {
                            self.settings_controls(ui);
                        });
                    });
                    steam::section(ui, "BUILD", |ui| {
                        egui::Grid::new("build").num_columns(2).min_col_width(84.0).spacing([16.0, 8.0]).show(ui, |ui| {
                            self.build_controls(ui);
                        });
                    });
                });
                self.build_section(ui);
            });
        });

        if self.output.as_mut().is_some_and(|output| !output.show(ctx)) {
            self.output = None;
        }

        if building {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
    }
}

// Opens the system's own window for this, and waits until it's closed. The program can't be used until then.
fn choose_folder(frame: &eframe::Frame, title: &str, start: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title(title).set_parent(frame);
    if let Some(start) = start {
        dialog = dialog.set_directory(start);
    }
    dialog.pick_folder()
}

fn done_text(built: &Built) -> String {
    let mut text = format!("Done: the map is at {}. To play it, type this in the game's console: {}", built.installed.display(), load_command(&built.installed));
    if let Some(files) = &built.files {
        text += &format!("\nThe files of this build are in {}", files.display());
    }
    text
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
        InputFlags::LadderRoom => "Ladder room",
    }
}

fn command_line(request: &BuildRequest) -> String {
    // In PowerShell, braces without quotes would be code
    let quote = if request.map_name.contains(SEED_TEMPLATE) { "\"" } else { "" };
    format!(
        "cargo run -p kz-randomizer -- --settings {} --seed {}{} --output {quote}{}{quote}",
        request.settings_b64, request.seed, if request.debug { " --debug" } else { "" }, request.map_name,
    )
}

fn time_seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
