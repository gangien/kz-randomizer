use std::error::Error;
use std::fmt;
use std::io;

use crate::compile::{create_bsp, create_vpk, Cs2Paths};
use crate::config::Config;
use crate::map_il_generator::MapGenerator;
use crate::progress::Progress;
use crate::settings::{GameType, InputSettings};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildRequest {
    pub settings: InputSettings,
    pub seed: u64,
    pub map_name: String,
    pub settings_b64: String,
}

#[derive(Debug)]
pub enum BuildError {
    Config(String),
    MapName(String),
    WriteMap(io::Error),
    Compile(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BuildError::Config(e) => write!(f, "config: {e}"),
            BuildError::MapName(name) => write!(f, "map name can only use letters, numbers, _ and -, got {name:?}"),
            BuildError::WriteMap(e) => write!(f, "could not write the map: {e}"),
            BuildError::Compile(e) => write!(f, "could not compile the map: {e}"),
        }
    }
}

impl Error for BuildError {}

pub fn build_map(request: &BuildRequest, mut on_progress: impl FnMut(Progress)) -> Result<(), BuildError> {
    let map_name = &request.map_name;
    if !is_valid_map_name(map_name) {
        return Err(BuildError::MapName(map_name.clone()));
    }
    let config = Config::init().map_err(BuildError::Config)?;

    on_progress(Progress::Generating);
    let map_il = MapGenerator::new(request.settings.clone(), request.seed, request.settings_b64.clone()).generate_map(request.seed);
    match request.settings.game_type {
        GameType::CS16 => {
            map_il.to_map_file(config.map_dir.join(format!("{map_name}.map"))).map_err(BuildError::WriteMap)?;
            create_bsp(map_name, on_progress).map_err(BuildError::Compile)
        }
        GameType::CS2KZ | GameType::CS2Vanilla => {
            let paths = Cs2Paths::new(map_name).map_err(BuildError::Config)?;
            map_il.to_vmap_file(&paths.vmap).map_err(BuildError::WriteMap)?;
            create_vpk(&paths, on_progress).map_err(BuildError::Compile)
        }
    }
}

pub fn is_valid_map_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::is_valid_map_name;

    #[test]
    fn map_names_cannot_leave_the_map_folder() {
        for name in ["out", "kz_random-12"] {
            assert!(is_valid_map_name(name), "{name:?}");
        }
        for name in ["", "out.map", "../out", "maps\\out", "C:out", "my map"] {
            assert!(!is_valid_map_name(name), "{name:?}");
        }
    }
}
