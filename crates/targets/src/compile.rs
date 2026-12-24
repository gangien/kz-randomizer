use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::build_dir::BuildDir;
use crate::config::{Config, Setting};
use kz_map_il::map_il::MapIL;
use crate::output::{goldsrc, source2};
use crate::progress::Progress;
use crate::vpk::{self, NewFile};

const WAD: &[u8] = include_bytes!("../assets/kz_randomizer.wad");

const SDHLT_STEPS: [(&str, &str, &[&str]); 4] = [
    ("CSG", "sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
    // Hull 2 is for big monsters, which these maps don't have. Without it, there's space for a third more blocks.
    ("BSP", "sdHLBSP_x64.exe", &["-nohull2"]),
    ("VIS", "sdHLVIS_x64.exe", &[]),
    ("RAD", "sdHLRAD_x64.exe", &[]),
];

// The timer of CS2 maps: a script, and what it shows on the HUD
const TIMER_FILES: [(&str, &str); 3] = [
    ("maps/scripts/kz_randomizer_timer.js", include_str!("../assets/cs2_timer/kz_randomizer_timer.js")),
    ("panorama/layout/custom_game/kz_randomizer_timer.xml", include_str!("../assets/cs2_timer/kz_randomizer_timer.xml")),
    ("panorama/styles/custom_game/kz_randomizer_timer.css", include_str!("../assets/cs2_timer/kz_randomizer_timer.css")),
];

// CS2 sets these again when a map starts, and then runs this file in its casual game mode.
// Its custom game mode never ends the freeze time.
const LAUNCH_CONFIG: &str = "gamemode_casual_server.cfg";
const LAUNCH_SETTINGS: &str = "// Made by KZ Randomizer, for its launch button\nmp_freezetime 0\nmp_roundtime 60\n";

pub type TargetError = Box<dyn Error + Send + Sync>;

impl Setting {
    // Looks for what a build needs in the folder, without changing any files
    pub fn check(self, dir: &Path) -> Result<(), String> {
        match self {
            // A build makes the folder, so only what's already there can be wrong
            Setting::DebugDir => match dir.ancestors().find(|dir| dir.exists()) {
                Some(dir) if dir.is_dir() => Ok(()),
                Some(file) => Err(format!("{} is not a folder", file.display())),
                None => Err(format!("{} can't be made", dir.display())),
            },
            Setting::SdhltToolsDir => {
                let missing = SDHLT_STEPS.iter().map(|(_, exe, _)| dir.join(exe)).find(|tool| !tool.is_file());
                missing.map_or(Ok(()), |tool| Err(format!("{} is missing", tool.display())))
            }
            Setting::CstrikeDir => {
                let maps = dir.join("maps");
                if maps.is_dir() { Ok(()) } else { Err(format!("there is no folder {}", maps.display())) }
            }
            Setting::Cs2Dir => {
                let compiler = cs2_program(dir, "resourcecompiler.exe");
                if compiler.is_file() { Ok(()) } else { Err(format!("{} is missing; it comes with the CS2 Workshop Tools", compiler.display())) }
            }
        }
    }

    // The same, with an error that says what to change
    fn check_for_build(self, dir: &Path) -> Result<(), TargetError> {
        self.check(dir).map_err(|e| self.wrong(&e))
    }

    fn wrong(self, error: &str) -> TargetError {
        format!("{error}; check {} in the Env Settings tab or .env", self.name()).into()
    }
}

fn cs2_program(cs2_dir: &Path, exe: &str) -> PathBuf {
    cs2_dir.join("game").join("bin").join("win64").join(exe)
}

// An engine that maps can be built for. A build calls these in this order.
pub trait Target {
    // Looks for anything that would stop the build, without changing any files
    fn check(&self) -> Result<(), TargetError>;
    // Returns the temporary folder that the map is in
    fn write(&self, map_il: &MapIL, map_name: &str) -> Result<BuildDir, TargetError>;
    // Returns the compiled map, which is still in the temporary folder
    fn compile(&self, build_dir: &BuildDir, map_name: &str, on_progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, TargetError>;
    // Returns the copy that the game loads
    fn install(&self, compiled: &Path, map_name: &str) -> Result<PathBuf, TargetError>;
}

pub struct GoldSrc {
    pub sdhlt_tools_dir: PathBuf,
    pub cstrike_dir: PathBuf,
    pub work_dir: PathBuf,
    // Builds in the work folder itself, instead of a temporary folder in it
    pub debug: bool,
}

impl GoldSrc {
    pub fn from_config(config: &Config, debug: bool) -> Result<GoldSrc, String> {
        Ok(GoldSrc {
            sdhlt_tools_dir: config.path(Setting::SdhltToolsDir)?,
            cstrike_dir: config.path(Setting::CstrikeDir)?,
            work_dir: if debug { config.debug_dir()? } else { env::temp_dir() },
            debug,
        })
    }

    fn installed(&self, map_name: &str) -> PathBuf {
        self.cstrike_dir.join("maps").join(format!("{map_name}.bsp"))
    }
}

impl Target for GoldSrc {
    fn check(&self) -> Result<(), TargetError> {
        Setting::SdhltToolsDir.check_for_build(&self.sdhlt_tools_dir)?;
        Setting::CstrikeDir.check_for_build(&self.cstrike_dir)?;
        if self.debug {
            Setting::DebugDir.check_for_build(&self.work_dir)?;
        }
        Ok(())
    }

    fn write(&self, map_il: &MapIL, map_name: &str) -> Result<BuildDir, TargetError> {
        let build_dir = if self.debug { BuildDir::existing(&self.work_dir)? } else { BuildDir::new(&self.work_dir)? };
        fs::write(build_dir.source().join("kz_randomizer.wad"), WAD)?;
        goldsrc::to_map_file(map_il, build_dir.source().join(format!("{map_name}.map")))?;
        Ok(build_dir)
    }

    fn compile(&self, build_dir: &BuildDir, map_name: &str, on_progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, TargetError> {
        let dir = build_dir.source();
        for (tool, exe, extra) in SDHLT_STEPS {
            on_progress(Progress::Compiling(tool));
            let mut command = Command::new(self.sdhlt_tools_dir.join(exe));
            command
                .args(extra)
                // A name that starts with - would be an option without the folder
                .arg(format!(".\\{map_name}.map"))
                .current_dir(dir);
            let status = run_tool(command, None, on_progress).map_err(|e| format!("couldn't run {exe}: {e}"))?;

            if !status.success() {
                return Err(format!("{exe} failed: {status}{}", last_lines(&dir.join(format!("{map_name}.err")))).into());
            }
        }
        Ok(build_dir.output().join(format!("{map_name}.bsp")))
    }

    fn install(&self, compiled: &Path, map_name: &str) -> Result<PathBuf, TargetError> {
        install_map(compiled, self.installed(map_name))
    }
}

pub struct Source2 {
    pub cs2_dir: PathBuf,
}

impl Source2 {
    pub fn from_config(config: &Config) -> Result<Source2, String> {
        Ok(Source2 { cs2_dir: config.path(Setting::Cs2Dir)? })
    }

    fn game(&self) -> PathBuf {
        self.cs2_dir.join("game")
    }

    fn compiler(&self) -> PathBuf {
        cs2_program(&self.cs2_dir, "resourcecompiler.exe")
    }

    fn cs2(&self) -> PathBuf {
        cs2_program(&self.cs2_dir, "cs2.exe")
    }

    // Starts the game on a map, with VAC turned off
    pub fn launch(&self, map_name: &str) -> Result<(), TargetError> {
        let cs2 = self.cs2();
        if !cs2.is_file() {
            return Err(Setting::Cs2Dir.wrong(&format!("{} is missing", cs2.display())));
        }
        // Someone's own settings for this game mode stay as they are
        let config = self.game().join("csgo").join("cfg").join(LAUNCH_CONFIG);
        if !config.exists() {
            fs::write(&config, LAUNCH_SETTINGS).map_err(|e| format!("couldn't write {}: {e}", config.display()))?;
        }
        self.launch_command(map_name).spawn().map_err(|e| format!("couldn't start cs2.exe: {e}"))?;
        Ok(())
    }

    fn launch_command(&self, map_name: &str) -> Command {
        let cs2 = self.cs2();
        let mut command = Command::new(&cs2);
        // Steam's steam_appid.txt is in this folder. Without it, the game can't tell Steam which game it is.
        command.args(["-insecure", "+game_type", "0", "+game_mode", "0", "+map", map_name]).current_dir(cs2.parent().unwrap());
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
    }

    fn installed(&self, map_name: &str) -> PathBuf {
        self.game().join("csgo").join("maps").join(lowercase_name(map_name, "vpk"))
    }
}

impl Target for Source2 {
    fn check(&self) -> Result<(), TargetError> {
        Setting::Cs2Dir.check_for_build(&self.cs2_dir)
    }

    fn write(&self, map_il: &MapIL, map_name: &str) -> Result<BuildDir, TargetError> {
        // The compiler skips maps that aren't in an addon, so this makes one instead of using the system's temporary folder
        let build_dir = BuildDir::split(&self.cs2_dir.join("content").join("csgo_addons"), &self.game().join("csgo_addons"))?;
        for dir in [build_dir.source(), build_dir.output()] {
            fs::create_dir(dir.join("maps"))?;
        }
        source2::to_vmap_file(map_il, build_dir.source().join("maps").join(lowercase_name(map_name, "vmap")))?;
        if source2::has_timer(map_il) {
            for (path, contents) in TIMER_FILES {
                let file = build_dir.source().join(path);
                fs::create_dir_all(file.parent().unwrap())?;
                fs::write(file, contents)?;
            }
        }
        Ok(build_dir)
    }

    fn compile(&self, build_dir: &BuildDir, map_name: &str, on_progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, TargetError> {
        let maps = build_dir.source().join("maps");
        let compiled = build_dir.output().join("maps").join(lowercase_name(map_name, "vpk"));
        let log = build_dir.source().join("compile.log");
        // The compiler leaves files in the system's temporary folder, so it gets one that's deleted with the rest
        let temp = build_dir.source().join("temp");
        fs::create_dir(&temp)?;

        on_progress(Progress::Compiling("resourcecompiler"));
        let mut command = Command::new(self.compiler());
        command
            .args(["-fshallow", "-quiet", "-noassert", "-nop4"])
            .arg("-i")
            .arg(maps.join(lowercase_name(map_name, "vmap")))
            .args(TIMER_FILES.iter().map(|(path, _)| build_dir.source().join(path)).filter(|file| file.exists()))
            .args(["-world", "-phys", "-bakelighting", "-lightmapMaxResolution", "1024", "-lightmapVRadQuality", "0"])
            .arg("-outroot")
            .arg(self.game())
            .env("TEMP", &temp)
            .env("TMP", &temp)
            .current_dir(&maps);
        let status = run_tool(command, Some(&log), on_progress).map_err(|e| format!("couldn't run resourcecompiler.exe: {e}"))?;
        // It can skip a map and still exit as if it worked
        if !status.success() || !compiled.exists() {
            return Err(format!("resourcecompiler.exe failed: {status}{}", last_lines(&log)).into());
        }
        pack_timer(build_dir, &compiled)?;
        Ok(compiled)
    }

    fn install(&self, compiled: &Path, map_name: &str) -> Result<PathBuf, TargetError> {
        install_map(compiled, self.installed(map_name))
    }
}

// The compiler doesn't put the timer in the map, so this does
fn pack_timer(build_dir: &BuildDir, map: &Path) -> Result<(), TargetError> {
    let mut files = vec![];
    for (source, _) in TIMER_FILES {
        if !build_dir.source().join(source).exists() {
            continue;
        }
        let (path, extension) = source.rsplit_once('.').unwrap();
        let extension = format!("v{extension}_c");
        let compiled = build_dir.output().join(format!("{path}.{extension}"));
        let contents = fs::read(&compiled).map_err(|e| format!("couldn't read {}: {e}", compiled.display()))?;
        files.push(NewFile { path: path.to_string(), extension, contents });
    }
    if !files.is_empty() {
        fs::write(map, vpk::add_files(&fs::read(map)?, &files)?)?;
    }
    Ok(())
}

// CS2 maps are always lowercase
fn lowercase_name(map_name: &str, extension: &str) -> String {
    format!("{}.{extension}", map_name.to_ascii_lowercase())
}

fn install_map(compiled: &Path, to: PathBuf) -> Result<PathBuf, TargetError> {
    fs::copy(compiled, &to).map_err(|e| format!("couldn't copy {} to {}: {e}", compiled.display(), to.display()))?;
    Ok(to)
}

// Prints what a tool prints and passes it on, and can save it too. That's both its normal output and its errors.
fn run_tool(mut command: Command, log: Option<&Path>, on_progress: &mut dyn FnMut(Progress)) -> io::Result<ExitStatus> {
    let mut log = log.map(File::create).transpose()?;
    let (mut output, input) = io::pipe()?;
    let mut child = command.stdout(input.try_clone()?).stderr(input).spawn()?;
    // The output only ends when nothing can write to it any more, and the command still could
    drop(command);

    let mut buffer = [0; 4096];
    let mut unread = vec![];
    loop {
        let size = output.read(&mut buffer)?;
        if size == 0 {
            break;
        }
        let mut terminal = io::stdout();
        let _ = terminal.write_all(&buffer[..size]).and_then(|_| terminal.flush());
        if let Some(log) = &mut log {
            log.write_all(&buffer[..size])?;
        }
        unread.extend_from_slice(&buffer[..size]);
        let text = take_text(&mut unread);
        if !text.is_empty() {
            on_progress(Progress::Output(text));
        }
    }
    if !unread.is_empty() {
        on_progress(Progress::Output(String::from_utf8_lossy(&unread).into_owned()));
    }
    child.wait()
}

// Everything up to a letter that isn't complete yet
fn take_text(bytes: &mut Vec<u8>) -> String {
    let end = match std::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => e.valid_up_to(),
        _ => bytes.len(),
    };
    let rest = bytes.split_off(end);
    String::from_utf8_lossy(&std::mem::replace(bytes, rest)).into_owned()
}

// The end of a tool's log, which is where the reason it failed is. Starts with a line break, and is empty without a log.
fn last_lines(log: &Path) -> String {
    let log = fs::read(log).unwrap_or_default();
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<&str> = log.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
    lines[lines.len().saturating_sub(6)..].iter().map(|line| format!("\n{line}")).collect()
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use kz_map_il::geometry::{Dimension, Point};
    use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
    use tempfile::{tempdir, TempDir};

    use super::*;
    use crate::config::SavedSettings;

    fn goldsrc_in(dir: &TempDir) -> GoldSrc {
        GoldSrc {
            sdhlt_tools_dir: dir.path().join("tools"),
            cstrike_dir: dir.path().join("cstrike"),
            work_dir: dir.path().join("work"),
            debug: false,
        }
    }

    fn source2_in(dir: &TempDir) -> Source2 {
        Source2 { cs2_dir: dir.path().join("cs2") }
    }

    fn add_file(file: &Path) {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "").unwrap();
    }

    fn error(result: Result<(), TargetError>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn goldsrc_needs_its_tools_and_the_game() {
        let dir = tempdir().unwrap();
        let target = goldsrc_in(&dir);
        for (_, exe, _) in SDHLT_STEPS {
            let message = error(target.check());
            assert!(message.contains(exe) && message.contains("SDHLT_TOOLS_DIR"), "{message}");
            add_file(&target.sdhlt_tools_dir.join(exe));
        }
        assert!(error(target.check()).contains("CSTRIKE_DIR"));
        fs::create_dir_all(target.cstrike_dir.join("maps")).unwrap();
        assert!(target.check().is_ok());
    }

    #[test]
    fn goldsrc_builds_in_its_work_folder() {
        let dir = tempdir().unwrap();
        let build_dir = goldsrc_in(&dir).write(&MapIL::default(), "KZ_Mine").unwrap();
        assert_eq!(build_dir.source().parent(), Some(dir.path().join("work").as_path()));
        assert!(build_dir.source().join("KZ_Mine.map").is_file());
    }

    #[test]
    fn a_goldsrc_debug_build_makes_no_folder_of_its_own() {
        let dir = tempdir().unwrap();
        let target = GoldSrc { debug: true, ..goldsrc_in(&dir) };
        drop(target.write(&MapIL::default(), "KZ_Mine").unwrap());
        assert!(target.work_dir.join("KZ_Mine.map").is_file());
    }

    #[test]
    fn source2_needs_the_workshop_tools() {
        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        assert!(error(target.check()).contains("Workshop Tools"));
        add_file(&target.compiler());
        assert!(target.check().is_ok());
        assert!(!target.cs2_dir.join("content").exists(), "a check shouldn't make folders");
    }

    #[test]
    fn the_timer_goes_in_the_compiled_map() {
        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        let point = Some(Point { x: 0, y: 0, z: 0 });
        for (timer, files) in [(None, 0), (point, TIMER_FILES.len())] {
            let map_il = MapIL { timer_start: timer, timer_end: timer, ..MapIL::default() };
            let build_dir = target.write(&map_il, "kz_mine").unwrap();
            assert_eq!(TIMER_FILES.iter().filter(|(path, _)| build_dir.source().join(path).is_file()).count(), files);

            // An empty .vpk
            let map = build_dir.output().join("maps").join("kz_mine.vpk");
            let empty: Vec<u8> = [0x55aa1234u32, 2, 1, 0, 0, 0, 0].iter().flat_map(|n| n.to_le_bytes()).chain([0]).collect();
            fs::write(&map, &empty).unwrap();
            assert_eq!(pack_timer(&build_dir, &map).is_err(), files > 0, "the compiled timer is still missing");
            for compiled in ["maps/scripts/kz_randomizer_timer.vjs_c", "panorama/layout/custom_game/kz_randomizer_timer.vxml_c", "panorama/styles/custom_game/kz_randomizer_timer.vcss_c"] {
                add_file(&build_dir.output().join(compiled));
            }
            pack_timer(&build_dir, &map).unwrap();
            let packed = fs::read(&map).unwrap();
            assert_eq!(packed.windows(19).filter(|w| w == b"kz_randomizer_timer").count(), files);
        }
    }

    #[test]
    fn a_launch_keeps_existing_settings() {
        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        let config = target.game().join("csgo").join("cfg").join(LAUNCH_CONFIG);
        add_file(&config);
        // This isn't a program, so it can't start
        add_file(&target.cs2());
        assert!(target.launch("kz_mine").is_err());
        assert_eq!(fs::read_to_string(&config).unwrap(), "");
        fs::remove_file(&config).unwrap();
        assert!(target.launch("kz_mine").is_err());
        assert_eq!(fs::read_to_string(&config).unwrap(), LAUNCH_SETTINGS);
    }

    #[test]
    fn cs2_is_launched_in_insecure_mode_on_the_map() {
        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        assert!(error(target.launch("kz_mine")).contains("CS2_DIR"));

        let command = target.launch_command("kz_mine");
        assert_eq!(command.get_program(), target.cs2().as_os_str());
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["-insecure", "+game_type", "0", "+game_mode", "0", "+map", "kz_mine"]);
        assert_eq!(command.get_current_dir(), target.cs2().parent());
    }

    #[test]
    fn installing_a_map_replaces_the_old_one() {
        let dir = tempdir().unwrap();
        let (goldsrc, source2) = (goldsrc_in(&dir), source2_in(&dir));
        let compiled = dir.path().join("compiled");
        for (target, installed) in [(&goldsrc as &dyn Target, goldsrc.installed("KZ_Mine")), (&source2, source2.installed("KZ_Mine"))] {
            add_file(&installed);
            for contents in ["first", "second"] {
                fs::write(&compiled, contents).unwrap();
                assert_eq!(target.install(&compiled, "KZ_Mine").unwrap(), installed);
                assert_eq!(fs::read_to_string(&installed).unwrap(), contents);
            }
        }
    }

    #[test]
    fn everything_a_tool_prints_is_passed_on_and_saved() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("a.log");
        let command = || {
            let (shell, option) = if cfg!(windows) { ("cmd", "/C") } else { ("sh", "-c") };
            let mut command = Command::new(shell);
            command.args([option, "echo first&& echo second>&2&& echo third&& exit 3"]);
            command
        };
        for log in [Some(log.as_path()), None] {
            let mut printed = String::new();
            let status = run_tool(command(), log, &mut |progress| match progress {
                Progress::Output(text) => printed += &text,
                other => panic!("{other:?}"),
            }).unwrap();
            assert_eq!(status.code(), Some(3));
            assert_eq!(printed.split_whitespace().collect::<Vec<_>>(), ["first", "second", "third"]);
            if let Some(log) = log {
                assert_eq!(fs::read_to_string(log).unwrap(), printed);
            }
        }
        assert!(run_tool(Command::new(dir.path().join("missing")), None, &mut |_| {}).is_err());
    }

    #[test]
    fn letters_are_not_cut_in_two() {
        let mut bytes = "é".as_bytes()[..1].to_vec();
        assert_eq!(take_text(&mut bytes), "");
        bytes.extend([&"é".as_bytes()[1..], b"a"].concat());
        assert_eq!((take_text(&mut bytes).as_str(), bytes.len()), ("éa", 0));
        // Not every tool prints UTF-8
        bytes.extend(b"\xe9a");
        assert_eq!((take_text(&mut bytes).as_str(), bytes.len()), ("\u{fffd}a", 0));
    }

    #[test]
    fn a_tools_last_lines_go_in_the_error() {
        let dir = tempdir().unwrap();
        let log = dir.path().join("a.err");
        assert_eq!(last_lines(&log), "");
        fs::write(&log, "1\r\n2\r\n\r\n3\r\n4\r\n5\r\n  6\r\n7\r\n\r\n").unwrap();
        assert_eq!(last_lines(&log), "\n2\n3\n4\n5\n6\n7");
    }

    #[test]
    fn every_block_texture_is_in_the_wad() {
        let block = |block_type| Block { block_type, origin: Point::default(), size: Dimension { w: 16, h: 16, d: 16 }, group_id: "0".to_string() };
        let types = [BlockType::Jump, BlockType::Bhop, BlockType::Structure, BlockType::Sky, BlockType::Wall, BlockType::Floor, BlockType::Trigger];
        let map_il = MapIL {
            blocks: types.map(block).to_vec(),
            ladders: vec![Ladder { block: block(BlockType::Structure), direction: Direction::East }],
            ..MapIL::default()
        };
        let mut map = vec![];
        goldsrc::write_map(&mut map, &map_il).unwrap();
        let map = String::from_utf8(map).unwrap();

        // A face is three points in brackets, then its texture
        let textures: HashSet<&str> = map.lines().filter(|line| line.starts_with("( ")).map(|line| line.split(' ').nth(15).unwrap()).collect();
        assert!(textures.contains("KZ_LADDER"));
        for texture in textures {
            let name = [texture.as_bytes(), &[0]].concat();
            assert!(WAD.windows(name.len()).any(|bytes| bytes == name), "{texture}");
        }
    }

    #[test]
    fn a_setting_is_checked_like_a_build_does() {
        let dir = tempdir().unwrap();
        let (goldsrc, source2) = (goldsrc_in(&dir), source2_in(&dir));
        let same = |setting: Setting, dir: &Path, target: &dyn Target| {
            let (check, build) = (setting.check(dir).unwrap_err(), error(target.check()));
            assert_eq!(build, format!("{check}; check {} in the Env Settings tab or .env", setting.name()));
        };
        same(Setting::SdhltToolsDir, &goldsrc.sdhlt_tools_dir, &goldsrc);
        SDHLT_STEPS.iter().for_each(|(_, exe, _)| add_file(&goldsrc.sdhlt_tools_dir.join(exe)));
        assert_eq!(Setting::SdhltToolsDir.check(&goldsrc.sdhlt_tools_dir), Ok(()));
        same(Setting::CstrikeDir, &goldsrc.cstrike_dir, &goldsrc);
        fs::create_dir_all(goldsrc.cstrike_dir.join("maps")).unwrap();
        assert_eq!(Setting::CstrikeDir.check(&goldsrc.cstrike_dir), Ok(()));
        same(Setting::Cs2Dir, &source2.cs2_dir, &source2);
        add_file(&source2.compiler());
        assert_eq!(Setting::Cs2Dir.check(&source2.cs2_dir), Ok(()));
    }

    #[test]
    fn the_debug_folder_does_not_have_to_exist_yet() {
        let dir = tempdir().unwrap();
        assert_eq!(Setting::DebugDir.check(&dir.path().join("a").join("b")), Ok(()));
        assert!(!dir.path().join("a").exists());
        let file = dir.path().join("file");
        fs::write(&file, "").unwrap();
        for wrong in [file.clone(), file.join("below")] {
            assert!(Setting::DebugDir.check(&wrong).unwrap_err().contains("is not a folder"));
        }
    }

    #[test]
    fn a_debug_build_uses_the_debug_folder_of_the_settings() {
        let dir = tempdir().unwrap();
        let mut saved = SavedSettings::default();
        for setting in Setting::ALL {
            saved.set(setting, &dir.path().join(setting.name()).display().to_string()).unwrap();
        }
        let config = Config::new(saved, |_| None, Ok(HashMap::new()));
        let target = GoldSrc::from_config(&config, true).unwrap();
        assert_eq!(target.work_dir, dir.path().join("KZ_DEBUG_DIR"));
        assert_eq!(target.sdhlt_tools_dir, dir.path().join("SDHLT_TOOLS_DIR"));
        assert_eq!(target.cstrike_dir, dir.path().join("CSTRIKE_DIR"));
        assert_eq!(GoldSrc::from_config(&config, false).unwrap().work_dir, env::temp_dir());
        assert_eq!(Source2::from_config(&config).unwrap().cs2_dir, dir.path().join("CS2_DIR"));
    }
}
