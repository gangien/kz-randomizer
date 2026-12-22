use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use kz_generators::map_il_generator::MapGenerator;
use kz_generators::settings::{GameType, InputSettings};
use kz_map_il::map_il::MapIL;
use kz_targets::build_dir::BuildDir;
use kz_targets::compile::{GoldSrc, Source2, Target, TargetError};
use kz_targets::config::load_env;
use kz_targets::progress::Progress;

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
    Check(TargetError),
    Generate(String),
    WriteMap(TargetError),
    Compile(TargetError),
    Install(TargetError),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            BuildError::Config(e) => write!(f, "config: {e}"),
            BuildError::MapName(name) => write!(f, "map name can only use letters, numbers, _ and -, got {name:?}"),
            BuildError::Check(e) => write!(f, "could not start the build: {e}"),
            BuildError::Generate(e) => write!(f, "could not generate the map: {e}"),
            BuildError::WriteMap(e) => write!(f, "could not write the map: {e}"),
            BuildError::Compile(e) => write!(f, "could not compile the map: {e}"),
            BuildError::Install(e) => write!(f, "could not install the map: {e}"),
        }
    }
}

impl Error for BuildError {}

// Makes the map in memory, without needing any config, files or compilers
pub fn generate(request: &BuildRequest) -> Result<MapIL, BuildError> {
    MapGenerator::new(request.settings, request.seed, request.settings_b64.clone())
        .generate_map()
        .map_err(BuildError::Generate)
}

// Returns the map file that the game loads
pub fn build_map(request: &BuildRequest, on_progress: impl FnMut(Progress)) -> Result<PathBuf, BuildError> {
    if !is_valid_map_name(&request.map_name) {
        return Err(BuildError::MapName(request.map_name.clone()));
    }
    let target = target_for(request.settings.game_type).map_err(BuildError::Config)?;
    build_for(target.as_ref(), request, on_progress)
}

fn target_for(game_type: GameType) -> Result<Box<dyn Target>, String> {
    load_env()?;
    Ok(match game_type {
        GameType::CS16 => Box::new(GoldSrc::from_env()?),
        GameType::CS2KZ | GameType::CS2Vanilla => Box::new(Source2::from_env()?),
    })
}

fn build_for(target: &dyn Target, request: &BuildRequest, mut on_progress: impl FnMut(Progress)) -> Result<PathBuf, BuildError> {
    let map_name = &request.map_name;
    target.check(map_name).map_err(BuildError::Check)?;

    on_progress(Progress::Generating);
    let map_il = generate(request)?;
    let mut build_dir = target.write(&map_il, map_name).map_err(BuildError::WriteMap)?;
    let compiled = target.compile(&build_dir, map_name, &mut on_progress).map_err(|e| BuildError::Compile(keep_files(&mut build_dir, e)))?;

    on_progress(Progress::Copying);
    target.install(&compiled, map_name).map_err(|e| BuildError::Install(keep_files(&mut build_dir, e)))
}

fn keep_files(build_dir: &mut BuildDir, error: TargetError) -> TargetError {
    build_dir.keep();
    format!("{error}\nThe files of this build are kept for a day, in {}", build_dir.source().display()).into()
}

// What to type in the game's console to play a map that build_map installed
pub fn load_command(installed: &Path) -> String {
    format!("map {}", installed.file_stem().unwrap_or_default().display())
}

pub fn is_valid_map_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    use super::{build_for, generate, is_valid_map_name, load_command, BuildError, BuildRequest};
    use kz_generators::map_il_generator::MapGenerator;
    use kz_generators::settings::{GameType, InputFlags, InputSettings, MapType, MAX_SEGMENTS, VERSION};
    use kz_map_il::map_il::MapIL;
    use kz_targets::build_dir::BuildDir;
    use kz_targets::compile::{Target, TargetError};
    use kz_targets::output::{goldsrc, source2};
    use kz_targets::progress::Progress;

    const FEWEST_FLAGS: u32 = 1 << InputFlags::EmbedTextures as u32;

    fn every_flag() -> u32 {
        InputFlags::ALL.iter().map(|flag| 1 << *flag as u32).sum()
    }

    fn request(game_type: GameType, segments: u8, flags: u32, seed: u64) -> BuildRequest {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, segments, flags).unwrap();
        BuildRequest { settings, seed, map_name: "test".to_string(), settings_b64: settings.to_base64() }
    }

    // FNV-1a, because the standard library's hash can change between Rust versions
    struct Hash(u64);

    impl Write for Hash {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            for byte in bytes {
                self.0 = (self.0 ^ *byte as u64).wrapping_mul(0x100000001b3);
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // Writes down the steps it's asked to do, and fails at one of them
    struct FakeTarget {
        dir: tempfile::TempDir,
        steps: RefCell<Vec<&'static str>>,
        fails_at: &'static str,
    }

    impl FakeTarget {
        fn step(&self, name: &'static str) -> Result<(), TargetError> {
            self.steps.borrow_mut().push(name);
            if name == self.fails_at { Err("broken".into()) } else { Ok(()) }
        }
    }

    impl Target for FakeTarget {
        fn check(&self, _map_name: &str) -> Result<(), TargetError> {
            self.step("check")
        }

        fn write(&self, _map_il: &MapIL, _map_name: &str) -> Result<BuildDir, TargetError> {
            self.step("write")?;
            BuildDir::new(self.dir.path())
        }

        fn compile(&self, build_dir: &BuildDir, map_name: &str, on_progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, TargetError> {
            assert!(build_dir.source().is_dir());
            on_progress(Progress::Compiling("tool"));
            self.step("compile")?;
            Ok(PathBuf::from("compiled").join(map_name))
        }

        fn install(&self, compiled: &Path, _map_name: &str) -> Result<PathBuf, TargetError> {
            self.step("install")?;
            Ok(Path::new("installed").join(compiled))
        }
    }

    fn fake_target(fails_at: &'static str) -> FakeTarget {
        FakeTarget { dir: tempfile::tempdir().unwrap(), steps: RefCell::default(), fails_at }
    }

    fn build_with(target: &FakeTarget) -> (Result<PathBuf, BuildError>, Vec<Progress>) {
        let mut progress = vec![];
        let result = build_for(target, &request(GameType::CS16, 1, FEWEST_FLAGS, 1), |step| progress.push(step));
        (result, progress)
    }

    #[test]
    fn a_build_does_every_step_and_returns_the_installed_map() {
        let target = fake_target("nothing");
        let (result, progress) = build_with(&target);
        assert_eq!(result.unwrap(), Path::new("installed").join("compiled").join("test"));
        assert_eq!(*target.steps.borrow(), ["check", "write", "compile", "install"]);
        assert_eq!(progress, [Progress::Generating, Progress::Compiling("tool"), Progress::Copying]);
        assert_eq!(fs::read_dir(&target.dir).unwrap().count(), 0, "the build should clean up");
    }

    #[test]
    fn a_build_stops_at_the_step_that_fails() {
        let all = ["check", "write", "compile", "install"];
        let errors = [
            "could not start the build: broken",
            "could not write the map: broken",
            "could not compile the map: broken",
            "could not install the map: broken",
        ];
        for (i, error) in errors.into_iter().enumerate() {
            let target = fake_target(all[i]);
            let message = build_with(&target).0.unwrap_err().to_string();
            assert_eq!(message.lines().next(), Some(error));
            assert_eq!(*target.steps.borrow(), all[..=i]);

            // From compiling on, there are files that can help to find out what went wrong
            let kept: Vec<PathBuf> = fs::read_dir(&target.dir).unwrap().map(|entry| entry.unwrap().path()).collect();
            assert_eq!(kept.len(), if i < 2 { 0 } else { 1 });
            assert!(kept.iter().all(|dir| message.contains(&dir.display().to_string())), "{message}");
        }
    }

    #[test]
    fn the_load_command_is_the_file_name_without_its_ending() {
        assert_eq!(load_command(&Path::new("maps").join("kz_test-1.bsp")), "map kz_test-1");
    }

    #[test]
    fn every_kind_of_map_can_be_generated() {
        for game_type in GameType::ALL {
            for flags in [FEWEST_FLAGS, every_flag()] {
                for segments in [0, 1, 2, MAX_SEGMENTS].into_iter().filter(|segments| *segments >= game_type.min_segments()) {
                    for seed in [0, 1, 2, u64::MAX] {
                        let request = request(game_type, segments, flags, seed);
                        if let Err(e) = generate(&request) {
                            panic!("{request:?}: {e}");
                        }
                    }
                }
            }
        }
    }

    // The version is on a wall, both by itself and in the settings string, so a new one would change the saved maps
    fn generate_without_version(request: &BuildRequest) -> MapIL {
        let settings = InputSettings { major: 0, minor: 0, revision: 0, build: 0, ..request.settings };
        let generator = MapGenerator::new(settings, request.seed, settings.to_base64());
        MapGenerator { version: "0.0.0.0".to_string(), ..generator }.generate_map().unwrap()
    }

    #[test]
    fn a_seed_keeps_giving_the_same_map() {
        let saved_maps = [
            (GameType::CS16, 0xe5ab072ffc6f2893),
            (GameType::CS2KZ, 0xf3dde02d29394576),
            (GameType::CS2Vanilla, 0x1e4a8817eeddc293),
        ];
        for (game_type, saved) in saved_maps {
            let map_il = generate_without_version(&request(game_type, 3, every_flag(), 1234));
            let mut hash = Hash(0xcbf29ce484222325);
            match game_type {
                GameType::CS16 => goldsrc::write_map(&mut hash, &map_il).unwrap(),
                GameType::CS2KZ | GameType::CS2Vanilla => source2::write_vmap(&mut hash, &map_il).unwrap(),
            }
            assert_eq!(hash.0, saved, "{game_type:?} maps have changed. If that's on purpose, raise the version in Cargo.toml and save the new number here: {:#x}", hash.0);
        }
    }

    #[test]
    fn the_wall_shows_the_version_that_made_the_map() {
        let mut request = request(GameType::CS16, 1, FEWEST_FLAGS, 1);
        request.settings.major = 255;
        request.settings_b64 = request.settings.to_base64();
        let text: String = generate(&request).unwrap().text_blocks.iter().map(|block| block.character).collect();
        assert!(text.contains(&format!("Version: {VERSION}")) && text.contains(&request.settings_b64), "{text}");
    }

    // The game works out which way a ladder faces from the middle of its entity, so two in one would break both
    #[test]
    fn every_ladder_is_written_on_its_own() {
        let flags = FEWEST_FLAGS | 1 << InputFlags::LadderRoom as u32;
        for (flags, ladders) in [(FEWEST_FLAGS, 0), (flags, 10)] {
            let mut map = vec![];
            goldsrc::write_map(&mut map, &generate(&request(GameType::CS16, 2, flags, 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            let entities: Vec<&str> = map.split("\"classname\"").filter(|entity| entity.starts_with(" \"func_ladder\"")).collect();
            assert_eq!(entities.len(), ladders);
            assert!(entities.iter().all(|entity| entity.matches(" AAATRIGGER ").count() == 6));
            assert_eq!(map.matches(" KZ_LADDER ").count(), ladders);

            for game_type in [GameType::CS2KZ, GameType::CS2Vanilla] {
                let mut map = vec![];
                source2::write_vmap(&mut map, &generate(&request(game_type, 2, flags, 1)).unwrap()).unwrap();
                // Once for each ladder, and once in the list of everything the map uses
                let uses = String::from_utf8(map).unwrap().matches("toolsinvisibleladder.vmat").count();
                assert_eq!(uses, if ladders == 0 { 0 } else { ladders + 1 });
            }
        }
    }

    // The names and the entity are what the CS2KZ plugin looks for, as long as the map has no mapping API version
    #[test]
    fn timer_zones_are_written_the_way_the_plugin_expects() {
        for (game_type, zones) in [(GameType::CS2KZ, 1), (GameType::CS2Vanilla, 0)] {
            let mut map = vec![];
            source2::write_vmap(&mut map, &generate(&request(game_type, 2, every_flag(), 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            for (class, name) in [
                ("trigger_multiple", "timer_startzone"), ("trigger_multiple", "timer_endzone"),
                ("info_teleport_destination", "timer_start"), ("info_teleport_destination", "timer_jumpstat_area"),
            ] {
                let properties = format!("\"classname\" \"string\" \"{class}\"\n\"targetname\" \"string\" \"{name}\"\n");
                assert_eq!(map.matches(&properties).count(), zones, "{game_type:?} {name}");
            }
            assert_eq!(map.matches("\"func_brush\"\n\"Solidity\" \"string\" \"1\"").count(), zones * 2, "the pads shouldn't be solid");
            assert!(!map.contains("timer_mapping_api_version"));
        }
    }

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
