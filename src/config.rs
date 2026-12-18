// Machine-specific settings, read once from .env (or the environment) and shared globally.
use std::env;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug)]
pub struct Config {
    /// Folder holding the SDHLT compile tools (sdHLCSG_x64.exe etc.).
    pub sdhlt_tools_dir: PathBuf,
    /// Folder the .map is written to and the .bsp is compiled in.
    pub map_dir: PathBuf,
    /// The game's cstrike folder; the .bsp is copied into its maps folder.
    pub cstrike_dir: PathBuf,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

impl Config {
    /// Load the config from .env and the environment. Call once, at the start of main.
    pub fn init() -> Result<&'static Config, String> {
        if let Some(config) = CONFIG.get() {
            return Ok(config);
        }
        let config = Config::load()?;
        Ok(CONFIG.get_or_init(|| config))
    }

    /// The global config. Panics if `Config::init` hasn't been called.
    pub fn get() -> &'static Config {
        CONFIG.get().expect("Config::init must be called before Config::get")
    }

    fn load() -> Result<Config, String> {
        // A missing .env file is fine: the variables can also come from the environment.
        if let Err(e) = dotenvy::dotenv() {
            if !e.not_found() {
                return Err(format!("could not read .env: {e}"));
            }
        }

        Ok(Config {
            sdhlt_tools_dir: path_var("SDHLT_TOOLS_DIR")?,
            map_dir: path_var("MAP_DIR")?,
            cstrike_dir: path_var("CSTRIKE_DIR")?,
        })
    }
}

fn path_var(name: &str) -> Result<PathBuf, String> {
    env::var(name)
        .map(PathBuf::from)
        .map_err(|_| format!("{name} is not set; add it to .env (see .env.example)"))
}
