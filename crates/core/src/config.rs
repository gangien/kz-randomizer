use std::env;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Debug)]
pub struct Config {
    pub sdhlt_tools_dir: PathBuf,
    pub map_dir: PathBuf,
    pub cstrike_dir: PathBuf,
    pub cs2_dir: Option<PathBuf>,
}

static CONFIG: OnceLock<Config> = OnceLock::new();

impl Config {
    pub fn init() -> Result<&'static Config, String> {
        if let Some(config) = CONFIG.get() {
            return Ok(config);
        }
        let config = Config::load()?;
        Ok(CONFIG.get_or_init(|| config))
    }

    pub fn get() -> &'static Config {
        CONFIG.get().expect("Config::init must be called before Config::get")
    }

    fn load() -> Result<Config, String> {
        if let Err(e) = dotenvy::dotenv() {
            if !e.not_found() {
                return Err(format!("could not read .env: {e}"));
            }
        }

        Ok(Config {
            sdhlt_tools_dir: path_var("SDHLT_TOOLS_DIR")?,
            map_dir: path_var("MAP_DIR")?,
            cstrike_dir: path_var("CSTRIKE_DIR")?,
            cs2_dir: env::var("CS2_DIR").ok().map(PathBuf::from),
        })
    }
}

fn path_var(name: &str) -> Result<PathBuf, String> {
    env::var(name)
        .map(PathBuf::from)
        .map_err(|_| format!("{name} is not set; add it to .env (see .env.example)"))
}
