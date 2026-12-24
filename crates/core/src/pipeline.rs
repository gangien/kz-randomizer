use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

use kz_generators::map_il_generator::MapGenerator;
use kz_generators::settings::{seed_to_base64, GameType, InputSettings};
use kz_map_il::map_il::MapIL;
use kz_targets::build_dir::BuildDir;
use kz_targets::compile::{GoldSrc, Source2, Target, TargetError};
use kz_targets::config::Config;
use kz_targets::progress::Progress;

// In a map name, this stands for the seed in base64
pub const SEED_TEMPLATE: &str = "{seed}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildRequest {
    pub settings: InputSettings,
    pub seed: u64,
    // Can have SEED_TEMPLATE in it
    pub map_name: String,
    pub settings_b64: String,
    // Keeps the files of the build. CS 1.6 maps are also built right in the folder for debug files.
    pub debug: bool,
}

impl BuildRequest {
    // The map name with everything filled in, without an ending
    pub fn file_name(&self) -> Result<String, BuildError> {
        let name = self.map_name.replace(SEED_TEMPLATE, &seed_to_base64(self.seed));
        if is_valid_map_name(&name) { Ok(name) } else { Err(BuildError::MapName(self.map_name.clone())) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub game_type: GameType,
    pub installed: PathBuf,
    // Where the files of a debug build are
    pub files: Option<PathBuf>,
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
            BuildError::MapName(name) => write!(f, "map name can only use letters, numbers, _, - and {SEED_TEMPLATE}, got {name:?}"),
            BuildError::Check(e) => write!(f, "could not start the build: {e}"),
            BuildError::Generate(e) => write!(f, "could not generate the map: {e}"),
            BuildError::WriteMap(e) => write!(f, "could not write the map: {e}"),
            BuildError::Compile(e) => write!(f, "could not compile the map: {e}"),
            BuildError::Install(e) => write!(f, "could not install the map: {e}"),
        }
    }
}

impl Error for BuildError {}

pub fn generate(request: &BuildRequest) -> Result<MapIL, BuildError> {
    MapGenerator::new(request.settings, request.seed, request.settings_b64.clone())
        .generate_map()
        .map_err(BuildError::Generate)
}

pub fn build_map(request: &BuildRequest, on_progress: impl FnMut(Progress)) -> Result<Built, BuildError> {
    request.file_name()?;
    let target = Config::load().and_then(|config| target_for(request, &config)).map_err(BuildError::Config)?;
    build_for(target.as_ref(), request, on_progress)
}

fn target_for(request: &BuildRequest, config: &Config) -> Result<Box<dyn Target>, String> {
    Ok(match request.settings.game_type {
        GameType::CS16 => Box::new(GoldSrc::from_config(config, request.debug)?),
        GameType::CS2KZ | GameType::CS2Vanilla => Box::new(Source2::from_config(config)?),
    })
}

fn build_for(target: &dyn Target, request: &BuildRequest, mut on_progress: impl FnMut(Progress)) -> Result<Built, BuildError> {
    let map_name = &request.file_name()?;
    target.check().map_err(BuildError::Check)?;

    on_progress(Progress::Generating);
    let map_il = generate(request)?;
    let mut build_dir = target.write(&map_il, map_name).map_err(BuildError::WriteMap)?;
    if request.debug {
        build_dir.keep();
    }
    let compiled = target.compile(&build_dir, map_name, &mut on_progress).map_err(|e| BuildError::Compile(keep_files(&mut build_dir, e)))?;

    on_progress(Progress::Copying);
    let installed = target.install(&compiled, map_name).map_err(|e| BuildError::Install(keep_files(&mut build_dir, e)))?;
    Ok(Built { game_type: request.settings.game_type, installed, files: request.debug.then(|| build_dir.source().to_path_buf()) })
}

fn keep_files(build_dir: &mut BuildDir, error: TargetError) -> TargetError {
    build_dir.keep();
    format!("{error}\nThe files of this build are in {}", build_dir.source().display()).into()
}

pub fn load_command(installed: &Path) -> String {
    format!("map {}", loaded_name(installed))
}

// The name that the game knows an installed map by
fn loaded_name(installed: &Path) -> String {
    installed.file_stem().unwrap_or_default().display().to_string()
}

pub fn launch_cs2(installed: &Path) -> Result<(), String> {
    Source2::from_config(&Config::load()?)?.launch(&loaded_name(installed)).map_err(|e| e.to_string())
}

fn is_valid_map_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    use super::{build_for, generate, is_valid_map_name, load_command, target_for, BuildError, BuildRequest, Built};
    use kz_generators::map_il_generator::MapGenerator;
    use kz_generators::segment::SegmentIndex;
    use kz_generators::settings::{GameType, GeneratorType, InputFlags, InputSettings, Length, MapType, MAX_JUMP_SEGMENTS, MIN_JUMP_SEGMENTS, VERSION};
    use kz_map_il::map_il::MapIL;
    use kz_targets::build_dir::BuildDir;
    use kz_targets::compile::{Target, TargetError};
    use kz_targets::config::{Config, SavedSettings, Setting};
    use kz_targets::output::{goldsrc, source2};
    use kz_targets::progress::Progress;

    const FEWEST_FLAGS: u32 = 1 << InputFlags::EmbedTextures as u32;

    fn every_flag() -> u32 {
        InputFlags::ALL.iter().map(|flag| 1 << *flag as u32).sum()
    }

    fn request(game_type: GameType, jump_segments: u8, flags: u32, seed: u64) -> BuildRequest {
        let settings = InputSettings::new(game_type, MapType::Simple, 0, jump_segments, flags).unwrap();
        BuildRequest { settings, seed, map_name: "test".to_string(), settings_b64: settings.to_base64(), debug: false }
    }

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
        fn check(&self) -> Result<(), TargetError> {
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

    fn build_with(target: &FakeTarget, debug: bool) -> (Result<Built, BuildError>, Vec<Progress>) {
        let mut progress = vec![];
        let request = BuildRequest { debug, ..request(GameType::CS16, 1, FEWEST_FLAGS, 1) };
        let result = build_for(target, &request, |step| progress.push(step));
        (result, progress)
    }

    #[test]
    fn a_build_does_every_step_and_returns_the_installed_map() {
        let target = fake_target("nothing");
        let (result, progress) = build_with(&target, false);
        assert_eq!(result.unwrap(), Built { game_type: GameType::CS16, installed: Path::new("installed").join("compiled").join("test"), files: None });
        assert_eq!(*target.steps.borrow(), ["check", "write", "compile", "install"]);
        assert_eq!(progress, [Progress::Generating, Progress::Compiling("tool"), Progress::Copying]);
        assert_eq!(fs::read_dir(&target.dir).unwrap().count(), 0, "the build should clean up");
    }

    #[test]
    fn a_debug_build_keeps_its_files() {
        let target = fake_target("nothing");
        let files = build_with(&target, true).0.unwrap().files.unwrap();
        assert!(files.starts_with(&target.dir) && files.is_dir());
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
            let message = build_with(&target, false).0.unwrap_err().to_string();
            assert_eq!(message.lines().next(), Some(error));
            assert_eq!(*target.steps.borrow(), all[..=i]);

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
        std::thread::scope(|scope| {
            for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
                scope.spawn(move || {
                    for flags in [FEWEST_FLAGS, every_flag()] {
                        for jump_segments in [MIN_JUMP_SEGMENTS, 2, MAX_JUMP_SEGMENTS] {
                            for seed in [0, 1, 2, u64::MAX] {
                                let mut request = request(game_type, jump_segments, flags, seed);
                                request.settings.set_length(length);
                                request.settings_b64 = request.settings.to_base64();
                                if let Err(e) = generate(&request) {
                                    panic!("{request:?}: {e}");
                                }
                            }
                        }
                    }
                });
            }
        });
    }

    fn generate_without_version(request: &BuildRequest) -> MapIL {
        let settings = InputSettings { major: 0, minor: 0, revision: 0, build: 0, ..request.settings };
        let generator = MapGenerator::new(settings, request.seed, settings.to_base64());
        MapGenerator { version: "0.0.0.0".to_string(), ..generator }.generate_map().unwrap()
    }

    #[test]
    fn a_seed_keeps_giving_the_same_map() {
        let saved_maps = [
            (GameType::CS16, 0x27fdb2598fd810ac),
            (GameType::CS2KZ, 0xcb485bf28d539cd1),
            (GameType::CS2Vanilla, 0x2234f20f13f4fd18),
        ];
        for (game_type, saved) in saved_maps {
            let map_il = generate_without_version(&request(game_type, 2, every_flag(), 1234));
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

    #[test]
    fn every_ladder_is_written_on_its_own() {
        let flags = FEWEST_FLAGS | 1 << InputFlags::LadderRoom as u32;
        for (flags, in_ladder_room) in [(FEWEST_FLAGS, 0), (flags, 10)] {
            // Jump rooms can also have ladders
            let ladders_in = |map_il: &MapIL| {
                let ladder_room = (SegmentIndex::Ladder as usize).to_string();
                assert_eq!(map_il.ladders.iter().filter(|ladder| ladder.block.group_id == ladder_room).count(), in_ladder_room);
                map_il.ladders.len()
            };
            let map_il = generate(&request(GameType::CS16, 1, flags, 1)).unwrap();
            let ladders = ladders_in(&map_il);
            let mut map = vec![];
            goldsrc::write_map(&mut map, &map_il).unwrap();
            let map = String::from_utf8(map).unwrap();
            let entities: Vec<&str> = map.split("\"classname\"").filter(|entity| entity.starts_with(" \"func_ladder\"")).collect();
            assert_eq!(entities.len(), ladders);
            assert!(entities.iter().all(|entity| entity.matches(" AAATRIGGER ").count() == 6));
            assert_eq!(map.matches(" KZ_LADDER ").count(), ladders);

            for game_type in [GameType::CS2KZ, GameType::CS2Vanilla] {
                let map_il = generate(&request(game_type, 1, flags, 1)).unwrap();
                let ladders = ladders_in(&map_il);
                let mut map = vec![];
                source2::write_vmap(&mut map, &map_il).unwrap();
                let uses = String::from_utf8(map).unwrap().matches("toolsinvisibleladder.vmat").count();
                assert_eq!(uses, if ladders == 0 { 0 } else { ladders + 1 });
            }
        }
    }

    #[test]
    fn all_cs2_text_has_a_black_background() {
        for game_type in [GameType::CS2KZ, GameType::CS2Vanilla] {
            let mut map = vec![];
            source2::write_vmap(&mut map, &generate(&request(game_type, 1, every_flag(), 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            let texts = |justify: u8| map.matches(&format!("\"justify_horizontal\" \"string\" \"{justify}\"")).count();
            // Lines on a wall have their own, and so does each box that has a letter on all four sides
            let (lines, sides) = (texts(0), texts(1));
            assert!(lines > 0 && sides > 0);
            // The map also has a list of its materials
            assert_eq!(map.matches("black_unlit.vmat").count(), lines + sides / 4 + 1);
        }
    }

    #[test]
    fn players_cannot_leave_through_the_sky_in_cs2() {
        for game_type in [GameType::CS2KZ, GameType::CS2Vanilla] {
            let mut map = vec![];
            source2::write_vmap(&mut map, &generate(&request(game_type, 1, every_flag(), 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            let sky = map.matches("toolsskybox.vmat").count();
            assert!(sky > 1);
            assert_eq!(map.matches("toolsplayerclip.vmat").count(), sky);
        }
    }

    #[test]
    fn cs2_maps_have_the_timer_that_its_script_looks_for() {
        for (game_type, flags, timers) in [
            (GameType::CS2Vanilla, every_flag(), 1), (GameType::CS2Vanilla, FEWEST_FLAGS, 0),
            (GameType::CS2KZ, every_flag(), 1), (GameType::CS2KZ, FEWEST_FLAGS, 0),
        ] {
            let mut map = vec![];
            source2::write_vmap(&mut map, &generate(&request(game_type, 1, flags, 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            for (class, name) in [
                ("func_button", "kz_timer_start"), ("func_button", "kz_timer_stop"),
                ("custom_hud_layout", "kz_timer_layout"), ("point_script", "kz_timer_script"),
            ] {
                let properties = format!("\"classname\" \"string\" \"{class}\"\n\"targetname\" \"string\" \"{name}\"\n");
                assert_eq!(map.matches(&properties).count(), timers, "{game_type:?} {name}");
            }
        }
    }

    // The names and the entity are what the CS2KZ plugin looks for, as long as the map has no mapping API version
    #[test]
    fn timer_zones_are_written_the_way_the_plugin_expects() {
        for (game_type, zones) in [(GameType::CS2KZ, 1), (GameType::CS2Vanilla, 0)] {
            let mut map = vec![];
            source2::write_vmap(&mut map, &generate(&request(game_type, 1, every_flag(), 1)).unwrap()).unwrap();
            let map = String::from_utf8(map).unwrap();
            for (class, name) in [
                ("trigger_multiple", "timer_startzone"), ("trigger_multiple", "timer_endzone"),
                ("info_teleport_destination", "timer_start"), ("info_teleport_destination", "timer_jumpstat_area"),
            ] {
                let properties = format!("\"classname\" \"string\" \"{class}\"\n\"targetname\" \"string\" \"{name}\"\n");
                assert_eq!(map.matches(&properties).count(), zones, "{game_type:?} {name}");
            }
            let backgrounds = map.matches("black_unlit.vmat").count() - 1;
            assert_eq!(map.matches("\"func_brush\"\n\"Solidity\" \"string\" \"1\"").count(), zones * 2 + backgrounds, "the pads shouldn't be solid");
            assert!(!map.contains("timer_mapping_api_version"));
        }
    }

    #[test]
    fn a_map_name_can_have_the_seed_in_it() {
        let named = |map_name: &str, seed| BuildRequest { map_name: map_name.to_string(), ..request(GameType::CS16, 1, FEWEST_FLAGS, seed) };
        assert_eq!(named("kz_{seed}", 1234).file_name().unwrap(), "kz_0gQAAAAAAAA");
        assert_eq!(named("{seed}-{seed}", 0).file_name().unwrap(), "AAAAAAAAAAA-AAAAAAAAAAA");
        assert_eq!(named("kz_seed", 1234).file_name().unwrap(), "kz_seed");
        assert!((0..1000).all(|i| named("{seed}", u64::MAX / 1000 * i).file_name().is_ok()));
        for wrong in ["{Seed}", "{seed", "kz_{length}", "{}"] {
            assert_eq!(named(wrong, 1).file_name().unwrap_err().to_string(), format!("map name can only use letters, numbers, _, - and {{seed}}, got {wrong:?}"));
        }

        let built = build_for(&fake_target("nothing"), &named("kz_{seed}", 1234), |_| {}).unwrap();
        assert_eq!(load_command(&built.installed), "map kz_0gQAAAAAAAA");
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

    #[test]
    fn every_game_is_built_with_the_folders_of_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        for (game_type, needs) in [(GameType::CS16, Setting::SdhltToolsDir), (GameType::CS2KZ, Setting::Cs2Dir), (GameType::CS2Vanilla, Setting::Cs2Dir)] {
            let mut saved = SavedSettings::default();
            let config = |saved: &SavedSettings| Config::new(saved.clone(), |_| None, Ok(HashMap::new()));
            let request = request(game_type, 1, FEWEST_FLAGS, 1);
            let message = target_for(&request, &config(&saved)).err().unwrap();
            assert!(message.contains(needs.name()) && message.contains("Env Settings tab"), "{message}");

            for setting in Setting::ALL {
                saved.set(setting, &dir.path().join(setting.name()).display().to_string()).unwrap();
            }
            let message = target_for(&request, &config(&saved)).unwrap().check().unwrap_err().to_string();
            assert!(message.contains(&dir.path().join(needs.name()).display().to_string()), "{message}");
        }
    }

    #[test]
    fn every_bhop_block_is_written_with_something_that_sends_you_back() {
        for (game_type, length) in GameType::ALL.into_iter().flat_map(|game_type| Length::ALL.map(|length| (game_type, length))) {
            let mut request = request(game_type, 1, every_flag(), 1);
            request.settings.set_length(length);
            request.settings.jump_segments = game_type.max_jump_segments(length);
            for generator in GeneratorType::ALL {
                request.settings.set_generator(generator, generator == GeneratorType::Bhop);
            }
            let map_il = generate(&request).unwrap();
            let blocks: usize = map_il.bhop_chains.iter().map(|chain| chain.blocks.len()).sum();
            let other_teleporters = map_il.teleport_trigger.len();
            assert!(blocks >= request.settings.jump_segments as usize * 10);

            let mut map = vec![];
            if game_type == GameType::CS16 {
                goldsrc::write_map(&mut map, &map_il).unwrap();
                let map = String::from_utf8(map).unwrap();
                let entities: Vec<&str> = map.split("\"classname\" \"").skip(1).collect();
                let brushes = |class: &str| -> usize {
                    entities.iter().filter(|entity| entity.starts_with(class)).map(|entity| entity.lines().filter(|line| line.starts_with("( ")).count() / 6).sum()
                };
                assert_eq!((brushes("func_door"), brushes("trigger_teleport")), (blocks, blocks + other_teleporters));
                let with_blocks = entities.iter().filter(|entity| entity.starts_with("func_") || entity.starts_with("trigger_teleport")).count();
                assert!(with_blocks <= 300, "{length:?}: {with_blocks} entities with blocks");
                // Much more than there are in a chain, so nobody lands on a block that they made sink themselves
                assert!(entities.iter().filter(|entity| entity.starts_with("func_door")).count() >= 24);
            } else {
                source2::write_vmap(&mut map, &map_il).unwrap();
                let map = String::from_utf8(map).unwrap();
                let count = |text: &str| map.matches(text).count();
                assert_eq!(count("\"classname\" \"string\" \"trigger_teleport\""), blocks + other_teleporters);
                assert_eq!((count("\"inputName\" \"string\" \"Enable\""), count("\"inputName\" \"string\" \"Disable\"")), (blocks, blocks));
            }
        }
    }
}
