use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{self, Path, PathBuf};

use tempfile::NamedTempFile;

// Puts the saved settings in another folder, for tests
pub const CONFIG_DIR_VAR: &str = "KZ_RANDOMIZER_CONFIG_DIR";
const SETTINGS_FILE: &str = "settings.txt";
const HEADER: [&str; 2] = [
    "# The settings of KZ Randomizer's Env Settings tab. They win over the environment and .env.",
    "# Each line is NAME=path. Everything after the = is the path, so it needs no quotes.",
];

// A folder that's different on every computer
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    DebugDir,
    SdhltToolsDir,
    CstrikeDir,
    Cs2Dir,
}

impl Setting {
    pub const ALL: [Setting; 4] = [Setting::DebugDir, Setting::SdhltToolsDir, Setting::CstrikeDir, Setting::Cs2Dir];

    // What it's called in the settings file, in the environment and in .env
    pub fn name(self) -> &'static str {
        match self {
            Setting::DebugDir => "KZ_DEBUG_DIR",
            Setting::SdhltToolsDir => "SDHLT_TOOLS_DIR",
            Setting::CstrikeDir => "CSTRIKE_DIR",
            Setting::Cs2Dir => "CS2_DIR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Saved,
    Environment,
    DotEnv,
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Source::Saved => "the saved settings",
            Source::Environment => "the environment",
            Source::DotEnv => ".env",
        })
    }
}

// Every place a setting can come from. The program and the command line both build with Config::load.
#[derive(Debug)]
pub struct Config {
    pub saved: SavedSettings,
    environment: HashMap<&'static str, String>,
    // An unreadable .env only matters for a setting that's nowhere else
    dot_env: Result<HashMap<String, String>, String>,
}

impl Config {
    pub fn load() -> Result<Config, String> {
        Config::load_from(&config_dir()?)
    }

    // With the settings that are saved in this folder
    pub fn load_from(dir: &Path) -> Result<Config, String> {
        let started_in = env::current_dir().map_err(|e| format!("couldn't find the current folder: {e}"))?;
        Ok(Config::new(SavedSettings::load(dir)?, |name| env::var(name).ok(), read_dot_env(&started_in)))
    }

    pub fn new(saved: SavedSettings, environment: impl Fn(&str) -> Option<String>, dot_env: Result<HashMap<String, String>, String>) -> Config {
        let environment = Setting::ALL.iter().filter_map(|setting| Some((setting.name(), environment(setting.name())?))).collect();
        Config { saved, environment, dot_env }
    }

    pub fn value(&self, setting: Setting) -> Result<Option<(String, Source)>, String> {
        match self.saved.get(setting) {
            Some(value) => Ok(Some((value, Source::Saved))),
            None => self.fallback(setting),
        }
    }

    // What's used when nothing is saved
    pub fn fallback(&self, setting: Setting) -> Result<Option<(String, Source)>, String> {
        let (value, source) = match self.environment.get(setting.name()) {
            Some(value) => (Some(value), Source::Environment),
            None => (self.dot_env.as_ref().map_err(String::clone)?.get(setting.name()), Source::DotEnv),
        };
        // An empty variable also hides the one in .env
        Ok(value.filter(|value| !value.is_empty()).map(|value| (value.clone(), source)))
    }

    pub fn path(&self, setting: Setting) -> Result<PathBuf, String> {
        let (value, _) = self.value(setting)?
            .ok_or_else(|| format!("{} is not set; set it in the Env Settings tab, or add it to .env (see .env.example)", setting.name()))?;
        Ok(PathBuf::from(value))
    }

    // Where debug builds of CS 1.6 maps work
    pub fn debug_dir(&self) -> Result<PathBuf, String> {
        match self.value(Setting::DebugDir)? {
            Some((value, _)) => path::absolute(&value).map_err(|e| format!("{} can't be {value:?}: {e}", Setting::DebugDir.name())),
            None => default_debug_dir(),
        }
    }
}

// tmp, in the folder the program was started from
pub fn default_debug_dir() -> Result<PathBuf, String> {
    path::absolute("tmp").map_err(|e| format!("couldn't find the folder for debug files: {e}"))
}

// What's in the .env of this folder, or else of the closest folder above it. There doesn't have to be one.
// It's kept out of the environment, where a line would stay after it's removed from the file.
fn read_dot_env(dir: &Path) -> Result<HashMap<String, String>, String> {
    let mut values = HashMap::new();
    let Some(file) = dir.ancestors().map(|dir| dir.join(".env")).find(|file| file.is_file()) else { return Ok(values) };
    let contents = fs::read(file).map_err(|e| format!("could not read .env: {e}"))?;
    for line in dotenvy::from_read_iter(contents.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&contents)) {
        let (name, value) = line.map_err(|e| format!("could not read .env: {e}"))?;
        values.entry(name).or_insert(value);
    }
    Ok(values)
}

// The folder that the settings of this user are saved in
pub fn config_dir() -> Result<PathBuf, String> {
    config_dir_from(|name| env::var_os(name))
}

fn config_dir_from(variable: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    let folder = |name| variable(name).filter(|value| !value.is_empty()).map(PathBuf::from);
    if let Some(dir) = folder(CONFIG_DIR_VAR) {
        return path::absolute(&dir).map_err(|e| format!("{CONFIG_DIR_VAR} can't be {}: {e}", dir.display()));
    }
    let (parent, needs) = if cfg!(windows) {
        (folder("LOCALAPPDATA"), "LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        (folder("HOME").map(|home| home.join("Library").join("Application Support")), "HOME")
    } else {
        // The XDG rules say to ignore a folder that isn't a full path
        let xdg = folder("XDG_CONFIG_HOME").filter(|dir| dir.is_absolute());
        (xdg.or_else(|| folder("HOME").map(|home| home.join(".config"))), "HOME")
    };
    parent.map(|dir| dir.join("KZRandomizer")).ok_or_else(|| format!("couldn't find the folder for settings: {needs} is not set"))
}

pub fn settings_file(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

// The settings file. It keeps the lines it doesn't know, which can be comments or settings of a newer version.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SavedSettings {
    lines: Vec<String>,
}

impl SavedSettings {
    // Without a file, nothing is saved yet
    pub fn load(dir: &Path) -> Result<SavedSettings, String> {
        let file = settings_file(dir);
        match fs::read(&file) {
            Ok(contents) => SavedSettings::parse(&contents)
                .map_err(|e| format!("couldn't read the saved settings in {}: {e}. Fix the file, or delete it to start over.", file.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(SavedSettings::default()),
            Err(e) => Err(format!("couldn't read the saved settings in {}: {e}", file.display())),
        }
    }

    fn parse(contents: &[u8]) -> Result<SavedSettings, String> {
        let text = std::str::from_utf8(contents).map_err(|_| "it isn't UTF-8 text")?;
        // Some editors put a byte order mark first
        let lines: Vec<String> = text.trim_start_matches('\u{feff}').lines().map(str::to_string).collect();
        let mut names = vec![];
        for (i, line) in lines.iter().enumerate() {
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let (name, value) = split_line(line).ok_or_else(|| format!("line {} isn't NAME=path", i + 1))?;
            if Setting::ALL.iter().any(|setting| setting.name() == name) {
                if names.contains(&name) {
                    return Err(format!("line {} sets {name} again", i + 1));
                }
                if value.contains(char::is_control) {
                    return Err(format!("line {} has a character that can't be in a path", i + 1));
                }
                names.push(name);
            }
        }
        Ok(SavedSettings { lines })
    }

    pub fn get(&self, setting: Setting) -> Option<String> {
        let (_, value) = self.lines.iter().filter_map(|line| split_line(line)).find(|(name, _)| *name == setting.name())?;
        Some(clean_path(value).to_string()).filter(|value| !value.is_empty())
    }

    // An empty value removes the setting
    pub fn set(&mut self, setting: Setting, value: &str) -> Result<(), String> {
        let value = clean_path(value);
        if value.contains(char::is_control) {
            return Err(format!("{} has a character that can't be in a path", setting.name()));
        }
        let line = format!("{}={value}", setting.name());
        let old = self.lines.iter().position(|line| split_line(line).is_some_and(|(name, _)| name == setting.name()));
        match old {
            Some(i) if value.is_empty() => {
                self.lines.remove(i);
            }
            Some(i) => self.lines[i] = line,
            None if value.is_empty() => {}
            None => self.lines.push(line),
        }
        Ok(())
    }

    // Writes a new file and then puts it in place of the old one, so a crash can't leave half a file
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let file = settings_file(dir);
        self.write(dir, &file).map_err(|e| format!("couldn't save the settings in {}: {e}", file.display()))
    }

    fn write(&self, dir: &Path, file: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut new = NamedTempFile::new_in(dir)?;
        if self.lines.first().map(String::as_str) != Some(HEADER[0]) {
            for line in HEADER {
                writeln!(new, "{line}")?;
            }
        }
        for line in &self.lines {
            writeln!(new, "{line}")?;
        }
        new.as_file().sync_all()?;
        new.persist(file)?;
        Ok(())
    }
}

fn split_line(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once('=')?;
    let name = name.trim();
    (!name.is_empty() && !name.starts_with('#')).then_some((name, value))
}

// Without the quotes that Windows puts around a copied path. No full path starts with a quote, so this can't break one.
pub fn clean_path(text: &str) -> &str {
    let text = text.trim();
    let unquoted = ['"', '\''].into_iter().find_map(|quote| text.strip_prefix(quote)?.strip_suffix(quote));
    unquoted.unwrap_or(text).trim()
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    const ODD_PATHS: [&str; 14] = [
        r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life\cstrike",
        r"C:\new\table\u0041\\double",
        r"C:\ends with a backslash\",
        r"C:\it's\'quoted'\folder's'",
        r"C:\Spiele\Zähler\日本語\Игры\🎮",
        r"C:\a=b\#1\$HOME\${HOME}\%TEMP%",
        r"C:\two  spaces\ and one first",
        r"\\server\share\cstrike",
        r"\\?\C:\long\path",
        "D:/forward/slashes",
        "C:\\non\u{a0}breaking",
        "/home/me/a \"quoted\" folder",
        "/home/me/back\\slash;semi,comma",
        "relative",
    ];

    fn saved(values: &[(Setting, &str)]) -> SavedSettings {
        let mut saved = SavedSettings::default();
        for (setting, value) in values {
            saved.set(*setting, value).unwrap();
        }
        saved
    }

    fn dot_env(values: &[(&str, &str)]) -> Result<HashMap<String, String>, String> {
        Ok(values.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect())
    }

    fn load_error(contents: impl AsRef<[u8]>) -> String {
        let dir = tempdir().unwrap();
        fs::write(settings_file(dir.path()), contents).unwrap();
        let message = SavedSettings::load(dir.path()).unwrap_err();
        assert!(message.contains(&settings_file(dir.path()).display().to_string()), "{message}");
        message
    }

    #[test]
    fn saved_settings_win_over_the_environment_and_then_dot_env() {
        let environment = |name: &str| (name != "CS2_DIR").then(|| "environment".to_string());
        let all = Setting::ALL.map(|setting| (setting.name(), "file"));
        let config = Config::new(saved(&[(Setting::SdhltToolsDir, "saved")]), environment, dot_env(&all));
        let value = |setting| config.value(setting).unwrap().unwrap();
        assert_eq!(value(Setting::SdhltToolsDir), ("saved".to_string(), Source::Saved));
        assert_eq!(value(Setting::CstrikeDir), ("environment".to_string(), Source::Environment));
        assert_eq!(value(Setting::Cs2Dir), ("file".to_string(), Source::DotEnv));
        // The tab shows what an empty field would use
        assert_eq!(config.fallback(Setting::SdhltToolsDir).unwrap().unwrap(), ("environment".to_string(), Source::Environment));
        assert_eq!(config.path(Setting::SdhltToolsDir).unwrap(), Path::new("saved"));
    }

    #[test]
    fn an_emptied_setting_falls_back() {
        let mut settings = saved(&[(Setting::Cs2Dir, "saved")]);
        settings.set(Setting::Cs2Dir, "  ").unwrap();
        assert_eq!(settings, SavedSettings::default());
        let by_hand = SavedSettings::parse(b"CS2_DIR=\n").unwrap();
        for settings in [settings, by_hand] {
            let config = Config::new(settings, |_| None, dot_env(&[("CS2_DIR", "file")]));
            assert_eq!(config.value(Setting::Cs2Dir).unwrap().unwrap(), ("file".to_string(), Source::DotEnv));
        }
    }

    #[test]
    fn a_setting_that_is_nowhere_says_where_to_set_it() {
        let config = Config::new(SavedSettings::default(), |_| None, dot_env(&[]));
        for setting in Setting::ALL {
            let message = config.path(setting).unwrap_err();
            assert!(message.contains(setting.name()) && message.contains("Env Settings tab") && message.contains(".env.example"), "{message}");
        }
        assert_eq!(config.debug_dir(), default_debug_dir());
        assert!(default_debug_dir().unwrap().ends_with("tmp"));
    }

    #[test]
    fn an_empty_variable_hides_the_one_in_dot_env() {
        let config = Config::new(SavedSettings::default(), |_| Some(String::new()), dot_env(&[("CS2_DIR", "file")]));
        assert_eq!(config.value(Setting::Cs2Dir), Ok(None));
    }

    #[test]
    fn a_broken_dot_env_only_matters_when_it_is_needed() {
        let config = Config::new(saved(&[(Setting::Cs2Dir, "saved")]), |_| None, Err("broken".to_string()));
        assert_eq!(config.path(Setting::Cs2Dir).unwrap(), Path::new("saved"));
        assert_eq!(config.path(Setting::CstrikeDir), Err("broken".to_string()));
    }

    #[test]
    fn dot_env_is_read_from_the_closest_folder_and_not_remembered() {
        let dir = tempdir().unwrap();
        let below = dir.path().join("a").join("b");
        fs::create_dir_all(&below).unwrap();
        let file = dir.path().join(".env");
        // The first of two lines with the same name wins, and a byte order mark isn't part of a name
        fs::write(&file, "\u{feff}CS2_DIR='C:\\a b'\r\n# comment\r\nCS2_DIR=second\r\nCSTRIKE_DIR=c\r\n").unwrap();
        assert_eq!(read_dot_env(&below), dot_env(&[("CS2_DIR", r"C:\a b"), ("CSTRIKE_DIR", "c")]));
        assert!(env::var("CS2_DIR").as_deref() != Ok(r"C:\a b"));
        fs::write(&file, "CSTRIKE_DIR=c").unwrap();
        assert_eq!(read_dot_env(&below), dot_env(&[("CSTRIKE_DIR", "c")]));
        fs::write(&file, "CSTRIKE_DIR='c").unwrap();
        assert!(read_dot_env(&below).unwrap_err().starts_with("could not read .env: "));
    }

    #[test]
    fn odd_paths_survive_saving_and_loading() {
        let dir = tempdir().unwrap();
        for path in ODD_PATHS {
            let settings = saved(&Setting::ALL.map(|setting| (setting, path)));
            settings.save(dir.path()).unwrap();
            let loaded = SavedSettings::load(dir.path()).unwrap();
            for setting in Setting::ALL {
                assert_eq!(loaded.get(setting).as_deref(), Some(path));
            }
        }
    }

    #[test]
    fn quotes_around_a_whole_path_are_dropped() {
        for text in [r#""C:\my games\it's""#, r"'C:\my games\it's'", "  C:\\my games\\it's\t"] {
            assert_eq!(saved(&[(Setting::Cs2Dir, text)]).get(Setting::Cs2Dir).as_deref(), Some(r"C:\my games\it's"));
        }
        let by_hand = SavedSettings::parse("\u{feff}CS2_DIR = 'C:\\my games'\r\n".as_bytes()).unwrap();
        assert_eq!(by_hand.get(Setting::Cs2Dir).as_deref(), Some(r"C:\my games"));
        assert_eq!(clean_path("\""), "\"");
    }

    #[test]
    fn a_line_break_cannot_add_a_setting() {
        let mut settings = SavedSettings::default();
        assert!(settings.set(Setting::Cs2Dir, "a\nCSTRIKE_DIR=b").unwrap_err().contains("CS2_DIR"));
        assert_eq!(settings, SavedSettings::default());
    }

    #[test]
    fn without_a_file_nothing_is_saved() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert_eq!(SavedSettings::load(&missing), Ok(SavedSettings::default()));
        assert!(!missing.exists(), "loading shouldn't make the folder");
    }

    #[test]
    fn a_broken_file_is_an_error() {
        assert!(load_error("CS2_DIR=a\nnonsense\n").contains("line 2"));
        assert!(load_error("=a").contains("line 1"));
        assert!(load_error("CS2_DIR=a\nCS2_DIR=b").contains("line 2 sets CS2_DIR again"));
        assert!(load_error([0; 20]).contains("line 1"));
        assert!(load_error(b"CS2_DIR=\xff\xfe").contains("UTF-8"));
        let dir = tempdir().unwrap();
        fs::create_dir(settings_file(dir.path())).unwrap();
        assert!(SavedSettings::load(dir.path()).unwrap_err().contains("couldn't read the saved settings"));
        assert!(Config::load_from(dir.path()).is_err());
    }

    #[test]
    fn unknown_lines_survive_a_save() {
        let dir = tempdir().unwrap();
        fs::write(settings_file(dir.path()), "# mine\r\nCSS_DIR = D:\\css \r\n\r\nCS2_DIR=old\r\nLAST=1").unwrap();
        for value in ["new", "newer"] {
            let mut settings = SavedSettings::load(dir.path()).unwrap();
            settings.set(Setting::Cs2Dir, value).unwrap();
            settings.save(dir.path()).unwrap();
        }
        let expected = format!("{}\n{}\n# mine\nCSS_DIR = D:\\css \n\nCS2_DIR=newer\nLAST=1\n", HEADER[0], HEADER[1]);
        assert_eq!(fs::read_to_string(settings_file(dir.path())).unwrap(), expected);
    }

    #[test]
    fn a_save_makes_the_folder_and_leaves_only_the_file() {
        let test = tempdir().unwrap();
        let dir = test.path().join("a").join("b");
        for value in ["first", "second"] {
            saved(&[(Setting::Cs2Dir, value)]).save(&dir).unwrap();
            assert_eq!(SavedSettings::load(&dir).unwrap().get(Setting::Cs2Dir).as_deref(), Some(value));
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_save_keeps_the_old_file() {
        let dir = tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "a file").unwrap();
        let message = saved(&[(Setting::Cs2Dir, "a")]).save(&blocked).unwrap_err();
        assert!(message.contains("couldn't save the settings"), "{message}");
        assert_eq!(fs::read_to_string(&blocked).unwrap(), "a file");
    }

    #[test]
    fn the_settings_folder_can_be_moved_with_a_variable() {
        let dir = tempdir().unwrap();
        let every = |name: &str| Some(if name == CONFIG_DIR_VAR { dir.path().join("mine") } else { dir.path().join(name) }.into_os_string());
        assert_eq!(config_dir_from(every).unwrap(), dir.path().join("mine"));

        let standard = |name: &str| if name == CONFIG_DIR_VAR { Some(OsString::new()) } else { every(name) };
        let expected = if cfg!(windows) {
            dir.path().join("LOCALAPPDATA")
        } else if cfg!(target_os = "macos") {
            dir.path().join("HOME").join("Library").join("Application Support")
        } else {
            dir.path().join("XDG_CONFIG_HOME")
        };
        assert_eq!(config_dir_from(standard).unwrap(), expected.join("KZRandomizer"));
        assert!(config_dir_from(|_| None).unwrap_err().contains("is not set"));
    }
}
