use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui::{self, RichText};
use kz_randomizer_core::config::{clean_path, config_dir, default_debug_dir, settings_file, Config, SavedSettings, Setting};

use crate::steam;

// Looking for files can take a while on a network drive, so that waits until someone stops typing
const TYPING_SECONDS: f64 = 0.4;

const SECTIONS: [(&str, &[Setting]); 3] = [
    ("GENERAL", &[Setting::DebugDir]),
    ("CS 1.6", &[Setting::SdhltToolsDir, Setting::CstrikeDir]),
    ("CS2", &[Setting::Cs2Dir]),
];

// Lets someone choose a folder, in a window with this title that starts in this folder
type ChooseFolder<'a> = &'a dyn Fn(&str, Option<&Path>) -> Option<PathBuf>;

type LoadConfig = Box<dyn Fn(&Path) -> Result<Config, String>>;

/// The tab for the settings that are different on every computer
pub struct EnvTab {
    dir: Result<PathBuf, String>,
    load: LoadConfig,
    config: Result<Config, String>,
    fields: [Field; Setting::ALL.len()],
    save_error: Option<String>,
    just_saved: bool,
}

struct Field {
    setting: Setting,
    // As it was in the file
    saved: String,
    text: String,
    typed_at: f64,
    // The folder that was looked at last, and what's wrong with it
    checked: Option<(String, Result<(), String>)>,
}

impl EnvTab {
    pub fn new() -> Self {
        EnvTab::with(config_dir(), Box::new(Config::load_from))
    }

    fn with(dir: Result<PathBuf, String>, load: LoadConfig) -> Self {
        let fields = Setting::ALL.map(|setting| Field { setting, saved: String::new(), text: String::new(), typed_at: f64::MIN, checked: None });
        let mut tab = EnvTab { dir, load, config: Err(String::new()), fields, save_error: None, just_saved: false };
        tab.refresh();
        tab
    }

    /// Reads the files again, in case they were changed outside the program. What's typed but not saved stays.
    pub fn refresh(&mut self) {
        self.config = self.dir.clone().and_then(|dir| (self.load)(&dir));
        for field in &mut self.fields {
            field.checked = None;
            if let Ok(config) = &self.config {
                let was_changed = field.is_changed();
                field.saved = config.saved.get(field.setting).unwrap_or_default();
                if !was_changed || !field.is_changed() {
                    field.text = field.saved.clone();
                }
            }
        }
    }

    pub fn has_changes(&self) -> bool {
        self.fields.iter().any(Field::is_changed)
    }

    fn undo(&mut self) {
        for field in &mut self.fields {
            field.text = field.saved.clone();
        }
        self.save_error = None;
        self.refresh();
    }

    fn save(&mut self) {
        let result = self.save_changes();
        self.just_saved = result.is_ok();
        self.save_error = result.err();
        if self.just_saved {
            self.refresh();
        }
    }

    // Starts from what's in the file now, so that a change someone else made to another setting isn't lost
    fn save_changes(&self) -> Result<(), String> {
        let dir = self.dir.as_ref().map_err(String::clone)?;
        let mut settings = SavedSettings::load(dir)?;
        for field in self.fields.iter().filter(|field| field.is_changed()) {
            settings.set(field.setting, &field.text)?;
        }
        settings.save(dir)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, building: bool, choose_folder: ChooseFolder) {
        if building {
            ui.label("A map is being built. You can change these settings when it's done.");
            ui.add_space(4.0);
        }
        ui.add_enabled_ui(!building, |ui| {
            let can_edit = self.config.is_ok();
            for (title, settings) in SECTIONS {
                steam::section(ui, title, |ui| {
                    for (i, &setting) in settings.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(10.0);
                        }
                        let field = self.fields.iter_mut().find(|field| field.setting == setting).unwrap();
                        ui.add_enabled_ui(can_edit, |ui| {
                            if field.show(ui, self.config.as_ref().ok(), choose_folder) {
                                self.just_saved = false;
                                self.save_error = None;
                            }
                        });
                    }
                });
            }
            self.save_section(ui);
        });
    }

    fn save_section(&mut self, ui: &mut egui::Ui) {
        let changed = self.has_changes();
        ui.horizontal(|ui| {
            if steam::save_button(ui, changed && self.config.is_ok()).clicked() {
                self.save();
            }
            let undo = match self.config {
                Ok(_) => ui.add_enabled(changed, egui::Button::new("Undo changes")).on_hover_text("Goes back to what's saved"),
                Err(_) => ui.button("Try again").on_hover_text("Reads the settings file again"),
            };
            if undo.clicked() {
                self.undo();
            }
            if self.has_changes() {
                ui.label("Not saved yet");
            } else if self.just_saved {
                ui.label(steam::good("✔ Saved. The next build uses it."));
            }
        });
        for error in self.config.as_ref().err().into_iter().chain(&self.save_error) {
            ui.add(egui::Label::new(steam::bad(ui, error)).wrap());
        }
        if let Ok(dir) = &self.dir {
            ui.add(egui::Label::new(steam::small(&format!("Settings file: {}", settings_file(dir).display()))).wrap());
        }
    }
}

impl Field {
    fn is_changed(&self) -> bool {
        clean_path(&self.text) != self.saved
    }

    // Where to start choosing: the folder that's used now, or else the closest one above it that exists
    fn start_folder(&self, config: Option<&Config>) -> Option<PathBuf> {
        let typed = clean_path(&self.text).to_string();
        let folder = if typed.is_empty() { config?.fallback(self.setting).ok()??.0 } else { typed };
        let folder = Path::new(&folder);
        folder.ancestors().find(|dir| folder.is_absolute() && dir.is_dir()).map(Path::to_path_buf)
    }

    // Returns true if it was edited
    fn show(&mut self, ui: &mut egui::Ui, config: Option<&Config>, choose_folder: ChooseFolder) -> bool {
        ui.horizontal(|ui| {
            ui.label(RichText::new(label(self.setting)).strong());
            ui.label(steam::small(self.setting.name()));
        });
        let mut edited = false;
        ui.horizontal(|ui| {
            // From the right, so the text gets the space that the button leaves
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let browse = ui.button("Browse…").clicked();
                if ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(f32::INFINITY)).changed() {
                    self.typed_at = ui.input(|i| i.time);
                    edited = true;
                }
                if browse && let Some(folder) = choose_folder(label(self.setting), self.start_folder(config).as_deref()) {
                    self.text = folder.display().to_string();
                    // It's not being typed, so it can be checked right away
                    self.typed_at = f64::MIN;
                    edited = true;
                }
            });
        });
        if let Some(config) = config {
            self.show_check(ui, config);
        }
        ui.add(egui::Label::new(steam::small(hint(self.setting))).wrap());
        let links = links(self.setting);
        if !links.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for (text, url) in links {
                    ui.hyperlink_to(*text, *url).on_hover_text(*url);
                }
            });
        }
        edited
    }

    // Shows which folder is used, and whether it looks right
    fn show_check(&mut self, ui: &mut egui::Ui, config: &Config) {
        let typed = clean_path(&self.text).to_string();
        if !typed.is_empty() {
            return self.show_folder_check(ui, typed, true);
        }
        let uses = if self.is_changed() { "Empty, so once it's saved it uses" } else { "Empty, so it uses" };
        match config.fallback(self.setting) {
            Ok(Some((value, source))) => {
                ui.add(egui::Label::new(format!("{uses} {value} from {source}")).wrap());
                self.show_folder_check(ui, value, false);
            }
            Ok(None) if self.setting == Setting::DebugDir => {
                let text = default_debug_dir().map_or_else(|e| e, |dir| format!("{uses} {}", dir.display()));
                ui.add(egui::Label::new(text).wrap());
            }
            Ok(None) => {
                ui.label("Not set");
            }
            Err(e) => {
                ui.add(egui::Label::new(steam::bad(ui, &e)).wrap());
            }
        }
    }

    fn show_folder_check(&mut self, ui: &mut egui::Ui, folder: String, typed: bool) {
        if self.checked.as_ref().is_none_or(|(checked, _)| *checked != folder) {
            let wait = self.typed_at + TYPING_SECONDS - ui.input(|i| i.time);
            if wait > 0.0 {
                ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
                ui.label("Checking…");
                return;
            }
            let path = Path::new(&folder);
            // The program and the command line can be started from different folders
            let result = if typed && !path.is_absolute() {
                Err("This has to be a full path, from the drive or the root on".to_string())
            } else {
                self.setting.check(path)
            };
            self.checked = Some((folder, result));
        }
        if let Some((_, result)) = &self.checked {
            let text = match result {
                Ok(()) => steam::good("✔ Looks right"),
                Err(e) => steam::bad(ui, &format!("✖ {e}")),
            };
            ui.add(egui::Label::new(text).wrap());
        }
    }
}

fn label(setting: Setting) -> &'static str {
    match setting {
        Setting::DebugDir => "Folder for debug files",
        Setting::SdhltToolsDir => "SDHLT tools folder",
        Setting::CstrikeDir => "Counter-Strike 1.6 folder",
        Setting::Cs2Dir => "Counter-Strike 2 folder",
    }
}

fn hint(setting: Setting) -> &'static str {
    match setting {
        Setting::DebugDir => "Debug builds of CS 1.6 maps work here and leave their files. It's made if it doesn't exist.",
        Setting::SdhltToolsDir => "The map compiler: the folder with sdHLCSG_x64.exe, sdHLBSP_x64.exe, sdHLVIS_x64.exe and sdHLRAD_x64.exe.",
        Setting::CstrikeDir => r"The game's cstrike folder, such as ...\common\Half-Life\cstrike. Maps go in its maps folder.",
        Setting::Cs2Dir => r"The folder with CS2's game and content folders, such as ...\common\Counter-Strike Global Offensive. It needs the CS2 Workshop Tools.",
    }
}

// Where to get what has to be in the folder
fn links(setting: Setting) -> &'static [(&'static str, &'static str)] {
    match setting {
        Setting::DebugDir => &[],
        Setting::SdhltToolsDir => &[("Download SDHLT", "https://github.com/seedee/SDHLT/releases/latest")],
        Setting::CstrikeDir => &[("Counter-Strike on Steam", "https://store.steampowered.com/app/10/")],
        Setting::Cs2Dir => &[
            ("Counter-Strike 2 on Steam", "https://store.steampowered.com/app/730/"),
            ("How to install the Workshop Tools", "https://developer.valvesoftware.com/wiki/Counter-Strike_2_Workshop_Tools/Installing_and_Launching_Tools"),
        ],
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use kz_randomizer_core::config::Source;

    use super::*;

    // A folder that's deleted when the test ends
    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> TestDir {
            static MADE: AtomicU32 = AtomicU32::new(0);
            let name = format!("kz_randomizer_ui_test_{}_{}", std::process::id(), MADE.fetch_add(1, Ordering::Relaxed));
            let dir = std::env::temp_dir().join(name);
            fs::create_dir(&dir).unwrap();
            TestDir(dir)
        }

        fn write(&self, text: &str) {
            fs::write(settings_file(&self.0), text).unwrap();
        }

        fn read(&self) -> SavedSettings {
            SavedSettings::load(&self.0).unwrap()
        }

        // With a made-up .env, so that the real one isn't read
        fn tab(&self) -> EnvTab {
            let load = |dir: &Path| {
                let dot_env = HashMap::from([("CS2_DIR".to_string(), "from the file".to_string())]);
                Ok(Config::new(SavedSettings::load(dir)?, |_| None, Ok(dot_env)))
            };
            EnvTab::with(Ok(self.0.clone()), Box::new(load))
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn field(tab: &mut EnvTab, setting: Setting) -> &mut Field {
        tab.fields.iter_mut().find(|field| field.setting == setting).unwrap()
    }

    // Every text the tab draws, and where
    fn frame(ctx: &egui::Context, tab: &mut EnvTab, building: bool, time: f64, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
        frame_choosing(ctx, tab, building, time, events, &|_, _| panic!("nobody asked for a folder"))
    }

    fn frame_choosing(
        ctx: &egui::Context, tab: &mut EnvTab, building: bool, time: f64, events: Vec<egui::Event>, choose_folder: ChooseFolder,
    ) -> Vec<(String, egui::Pos2)> {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 2000.0)));
        let output = ctx.run(egui::RawInput { screen_rect, time: Some(time), events, ..Default::default() }, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, building, choose_folder));
        });
        let texts = output.shapes.iter().filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_string(), text.visual_bounding_rect().center())),
            _ => None,
        });
        texts.collect()
    }

    fn joined(texts: &[(String, egui::Pos2)]) -> String {
        texts.iter().map(|(text, _)| text.as_str()).collect::<Vec<_>>().join("\n")
    }

    fn drawn(tab: &mut EnvTab, building: bool) -> String {
        joined(&frame(&egui::Context::default(), tab, building, 0.0, vec![]))
    }

    fn click(pos: egui::Pos2) -> Vec<egui::Event> {
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        vec![egui::Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn saving_writes_only_what_was_changed() {
        let dir = TestDir::new();
        dir.write("CS2_DIR=old\nCSTRIKE_DIR=old\nNEWER=1\n");
        let mut tab = dir.tab();
        assert!(!tab.has_changes());
        field(&mut tab, Setting::Cs2Dir).text = r#" "C:\it's new\" "#.to_string();
        assert!(tab.has_changes());
        // Meanwhile, someone changes another setting
        dir.write("CS2_DIR=old\nCSTRIKE_DIR=theirs\nNEWER=1\n");
        tab.save();
        assert_eq!((tab.has_changes(), &tab.save_error), (false, &None));
        assert_eq!(dir.read().get(Setting::Cs2Dir).as_deref(), Some(r"C:\it's new\"));
        assert_eq!(field(&mut tab, Setting::Cs2Dir).text, r"C:\it's new\");
        assert_eq!(field(&mut tab, Setting::CstrikeDir).text, "theirs");
        assert!(fs::read_to_string(settings_file(&dir.0)).unwrap().contains("NEWER=1"));
    }

    #[test]
    fn clicking_a_link_opens_its_page() {
        let dir = TestDir::new();
        for (text, url) in Setting::ALL.into_iter().flat_map(links) {
            let (mut tab, ctx) = (dir.tab(), egui::Context::default());
            let texts = frame(&ctx, &mut tab, false, 0.0, vec![]);
            let link = texts.iter().find(|(drawn, _)| drawn == text).unwrap().1;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 2000.0))), time: Some(1.0), events: click(link), ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| tab.show(ui, false, &|_, _| None));
            });
            let opened: Vec<&str> = output.platform_output.commands.iter().filter_map(|command| match command {
                egui::OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
                _ => None,
            }).collect();
            assert_eq!(opened, [*url]);
        }
    }

    #[test]
    fn a_build_uses_what_the_tab_saved() {
        let dir = TestDir::new();
        let mut tab = dir.tab();
        field(&mut tab, Setting::Cs2Dir).text = "saved in the tab".to_string();
        tab.save();
        // Builds use Config::load, which is this with the user's folder
        let value = Config::load_from(&dir.0).unwrap().value(Setting::Cs2Dir).unwrap();
        assert!(value == Some(("saved in the tab".to_string(), Source::Saved)), "it uses something else");
    }

    #[test]
    fn a_path_can_be_typed_and_saved_but_not_during_a_build() {
        let dir = TestDir::new();
        let mut tab = dir.tab();
        let ctx = egui::Context::default();
        let find = |texts: &[(String, egui::Pos2)], text: &str| texts.iter().find(|(drawn, _)| drawn == text).unwrap().1;
        let folder = dir.0.display().to_string();

        let first = frame(&ctx, &mut tab, false, 0.0, vec![]);
        let in_field = find(&first, label(Setting::CstrikeDir)) + egui::vec2(0.0, 24.0);
        frame(&ctx, &mut tab, false, 1.0, click(in_field));
        let typed = frame(&ctx, &mut tab, false, 1.1, vec![egui::Event::Text(folder.clone())]);
        assert_eq!(field(&mut tab, Setting::CstrikeDir).text, folder);
        assert!(joined(&typed).contains("Checking…") && !joined(&typed).contains("there is no folder"));
        let later = frame(&ctx, &mut tab, false, 2.0, vec![]);
        assert!(joined(&later).contains("there is no folder") && joined(&later).contains("Not saved yet"));

        let building = frame(&ctx, &mut tab, true, 3.0, vec![]);
        frame(&ctx, &mut tab, true, 3.1, click(find(&building, "SAVE")));
        assert_eq!(dir.read(), SavedSettings::default());
        frame(&ctx, &mut tab, false, 4.0, vec![]);
        frame(&ctx, &mut tab, false, 4.1, click(find(&later, "SAVE")));
        assert_eq!(dir.read().get(Setting::CstrikeDir), Some(folder));
        assert!(joined(&frame(&ctx, &mut tab, false, 5.0, vec![])).contains("✔ Saved."));
    }

    #[test]
    fn a_folder_can_be_chosen_but_not_during_a_build() {
        let dir = TestDir::new();
        let game = dir.0.join("cstrike");
        fs::create_dir_all(game.join("maps")).unwrap();
        // It isn't there, so choosing starts in the folder it would be in
        dir.write(&format!("CSTRIKE_DIR={}\n", dir.0.join("gone").join("cstrike").display()));
        let mut tab = dir.tab();
        let ctx = egui::Context::default();
        let first = frame(&ctx, &mut tab, false, 0.0, vec![]);
        let below = first.iter().find(|(text, _)| text == label(Setting::CstrikeDir)).unwrap().1.y;
        let browse = first.iter().find(|(text, pos)| text == "Browse…" && pos.y > below).unwrap().1;
        assert_eq!(joined(&first).matches("Browse…").count(), Setting::ALL.len());

        // While a map is being built, frame() panics if this opens the window
        frame(&ctx, &mut tab, true, 1.0, vec![]);
        frame(&ctx, &mut tab, true, 1.1, click(browse));
        frame(&ctx, &mut tab, false, 2.0, vec![]);

        frame_choosing(&ctx, &mut tab, false, 2.1, click(browse), &|title, start| {
            assert_eq!((title, start), ("Counter-Strike 1.6 folder", Some(dir.0.as_path())));
            None
        });
        assert!(!tab.has_changes(), "closing the window without choosing changes nothing");

        let chosen = frame_choosing(&ctx, &mut tab, false, 3.0, click(browse), &|_, _| Some(game.clone()));
        assert_eq!(field(&mut tab, Setting::CstrikeDir).text, game.display().to_string());
        assert!(joined(&chosen).contains("✔ Looks right") && joined(&chosen).contains("Not saved yet"), "{}", joined(&chosen));
        tab.save();
        assert_eq!(dir.read().get(Setting::CstrikeDir), Some(game.display().to_string()));
    }

    #[test]
    fn choosing_starts_in_the_folder_that_is_used() {
        let dir = TestDir::new();
        let mut tab = dir.tab();
        let used = dir.0.clone();
        let config = Config::new(SavedSettings::default(), |_| Some(used.display().to_string()), Ok(HashMap::new()));
        let field = field(&mut tab, Setting::Cs2Dir);
        assert_eq!(field.start_folder(Some(&config)), Some(dir.0.clone()));
        field.text = "not a full path".to_string();
        assert_eq!(field.start_folder(Some(&config)), None);
        field.text = String::new();
        assert_eq!(field.start_folder(None), None);
    }

    #[test]
    fn undo_goes_back_to_what_is_saved() {
        let dir = TestDir::new();
        dir.write("CS2_DIR=old\n");
        let mut tab = dir.tab();
        for text in ["new", ""] {
            field(&mut tab, Setting::Cs2Dir).text = text.to_string();
            tab.undo();
            assert_eq!(field(&mut tab, Setting::Cs2Dir).text, "old");
        }
        assert_eq!(dir.read().get(Setting::Cs2Dir).as_deref(), Some("old"));
    }

    #[test]
    fn reading_the_files_again_keeps_what_is_being_typed() {
        let dir = TestDir::new();
        dir.write("CS2_DIR=old\nCSTRIKE_DIR=old\n");
        let mut tab = dir.tab();
        field(&mut tab, Setting::Cs2Dir).text = "typed".to_string();
        dir.write("CS2_DIR=newer\nCSTRIKE_DIR=newer\n");
        tab.refresh();
        assert_eq!(field(&mut tab, Setting::Cs2Dir).text, "typed");
        assert_eq!(field(&mut tab, Setting::CstrikeDir).text, "newer");
        tab.undo();
        assert_eq!(field(&mut tab, Setting::Cs2Dir).text, "newer");
    }

    #[test]
    fn a_broken_file_is_shown_and_not_overwritten() {
        let dir = TestDir::new();
        let mut tab = dir.tab();
        field(&mut tab, Setting::Cs2Dir).text = "typed".to_string();
        dir.write("nonsense");
        tab.save();
        assert!(drawn(&mut tab, false).contains("line 1 isn't NAME=path"));
        tab.refresh();
        assert!(tab.config.is_err() && drawn(&mut tab, false).contains("Try again"));
        assert_eq!(fs::read_to_string(settings_file(&dir.0)).unwrap(), "nonsense");
        dir.write("");
        tab.refresh();
        assert_eq!(field(&mut tab, Setting::Cs2Dir).text, "typed");
        tab.save();
        assert_eq!(dir.read().get(Setting::Cs2Dir).as_deref(), Some("typed"));
    }

    #[test]
    fn every_setting_is_shown_with_where_it_comes_from() {
        let dir = TestDir::new();
        let missing = dir.0.join("tools");
        dir.write(&format!("SDHLT_TOOLS_DIR={}\nCSTRIKE_DIR=half\n", missing.display()));
        let mut tab = dir.tab();
        let text = drawn(&mut tab, false);
        for setting in Setting::ALL {
            assert_eq!(text.matches(label(setting)).count(), 1, "{text}");
        }
        assert!(text.contains("Empty, so it uses from the file from .env"), "{text}");
        assert!(text.contains(&format!("{} is missing", missing.join("sdHLCSG_x64.exe").display())), "{text}");
        assert!(text.contains("This has to be a full path"), "{text}");
        assert!(text.contains(&default_debug_dir().unwrap().display().to_string()), "{text}");
        assert!(text.contains(&settings_file(&dir.0).display().to_string()), "{text}");
        assert!(!text.contains("A map is being built") && drawn(&mut tab, true).contains("A map is being built"));
    }
}
