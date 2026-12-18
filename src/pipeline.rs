// The steps from inputs to a playable map, shared by every front end:
// the command line (main.rs) now, a UI later.
//
// Nothing in here reads arguments, prints errors or exits; it returns a BuildError instead,
// so each front end decides how to show it.
use std::error::Error;
use std::fmt;
use std::io;

use crate::compile::create_bsp;
use crate::config::Config;
use crate::generator::MapGenerator;
use crate::settings::InputSettings;

/// What to build, as the user typed it.
#[derive(Debug, Clone)]
pub struct BuildRequest {
    /// The base64 settings string.
    pub settings: String,
    /// The seed, a whole number.
    pub seed: String,
    /// Where to write the map. TODO: not used yet, the map is always out.map in MAP_DIR.
    pub output: String,
}

#[derive(Debug)]
pub enum BuildError {
    /// .env is missing or incomplete.
    Config(String),
    /// The settings string couldn't be read.
    Settings(String),
    /// The seed isn't a whole number.
    Seed(String),
    /// The .map file couldn't be written.
    WriteMap(io::Error),
    /// Compiling the .bsp or copying it into the game failed.
    Compile(Box<dyn Error + Send + Sync>),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BuildError::Config(e) => write!(f, "config: {e}"),
            BuildError::Settings(e) => write!(f, "settings: {e}"),
            BuildError::Seed(seed) => write!(f, "seed must be a whole number, got {seed:?}"),
            BuildError::WriteMap(e) => write!(f, "could not write the map: {e}"),
            BuildError::Compile(e) => write!(f, "could not compile the map: {e}"),
        }
    }
}

impl Error for BuildError {}


pub fn build_map(request: &BuildRequest) -> Result<(), BuildError> {
    let config = Config::init().map_err(BuildError::Config)?;

    let settings = InputSettings::from_base64(&request.settings).map_err(BuildError::Settings)?;
    println!("settings = {:?}", settings);

    let seed: u64 = request.seed.trim().parse()
        .map_err(|_| BuildError::Seed(request.seed.clone()))?;

    let mut generator = MapGenerator::new(seed);
    let level = generator.generate_map();

    level.to_map_file(config.map_dir.join("out.map")).map_err(BuildError::WriteMap)?;

    create_bsp().map_err(BuildError::Compile)?;
    Ok(())
}
