// Runs the real command line with settings in a test folder, in a folder with its own .env
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use kz_randomizer_core::config::{SavedSettings, Setting, CONFIG_DIR_VAR};
use kz_randomizer_core::settings::{GameType, InputFlags, InputSettings, MapType};

struct TestDir(PathBuf);

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

// The error of a CS2 build. None of the folders exist, so it always stops before it makes a map.
fn build_error(dir: &Path, environment: Option<&Path>) -> String {
    let settings = InputSettings::new(GameType::CS2KZ, MapType::Simple, 0, 1, 1 << InputFlags::EmbedTextures as u32).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_kz-randomizer"));
    command.args(["--settings", &settings.to_base64(), "--seed", "1", "--output", "test"]);
    command.current_dir(dir).env(CONFIG_DIR_VAR, dir.join("config")).env_remove("CS2_DIR");
    if let Some(folder) = environment {
        command.env("CS2_DIR", folder);
    }
    let output = command.output().unwrap();
    assert!(!output.status.success());
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn the_command_line_uses_saved_settings_then_the_environment_then_dot_env() {
    let dir = TestDir(std::env::temp_dir().join(format!("kz_randomizer_cli_test_{}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let folder = |name: &str| dir.0.join(name);
    let uses = |error: &str, name: &str| error.contains(&folder(name).join("game").display().to_string());

    // An empty .env, so that one above the test's folder isn't read
    fs::write(folder(".env"), "").unwrap();
    let error = build_error(&dir.0, None);
    assert!(error.contains("CS2_DIR is not set") && error.contains("Env Settings tab"), "{error}");

    fs::write(folder(".env"), format!("CS2_DIR='{}'", folder("in dot env").display())).unwrap();
    let error = build_error(&dir.0, None);
    assert!(uses(&error, "in dot env"), "{error}");
    let error = build_error(&dir.0, Some(&folder("in environment")));
    assert!(uses(&error, "in environment"), "{error}");

    let mut saved = SavedSettings::default();
    saved.set(Setting::Cs2Dir, &folder("it's saved").display().to_string()).unwrap();
    saved.save(&folder("config")).unwrap();
    let error = build_error(&dir.0, Some(&folder("in environment")));
    assert!(uses(&error, "it's saved"), "{error}");

    fs::write(folder("config").join("settings.txt"), "nonsense").unwrap();
    let error = build_error(&dir.0, None);
    assert!(error.contains("line 1 isn't NAME=path"), "{error}");
}
