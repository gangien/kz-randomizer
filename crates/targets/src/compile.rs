use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use crate::build_dir::BuildDir;
use crate::config::path_var;
use crate::installed_maps::InstalledMaps;
use kz_map_il::map_il::MapIL;
use crate::output::{goldsrc, source2};
use crate::progress::Progress;

const WAD: &[u8] = include_bytes!("../../../kz_randomizer.wad");

const SDHLT_STEPS: [(&str, &str, &[&str]); 4] = [
    ("CSG", "sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
    ("BSP", "sdHLBSP_x64.exe", &[]),
    ("VIS", "sdHLVIS_x64.exe", &[]),
    ("RAD", "sdHLRAD_x64.exe", &[]),
];

pub type TargetError = Box<dyn Error + Send + Sync>;

// An engine that maps can be built for. A build calls these in this order.
pub trait Target {
    // Looks for anything that would stop the build, without changing any files
    fn check(&self, map_name: &str) -> Result<(), TargetError>;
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
    pub installed_maps: InstalledMaps,
}

impl GoldSrc {
    pub fn from_env() -> Result<GoldSrc, String> {
        Ok(GoldSrc {
            sdhlt_tools_dir: path_var("SDHLT_TOOLS_DIR")?,
            cstrike_dir: path_var("CSTRIKE_DIR")?,
            installed_maps: installed_maps()?,
        })
    }

    fn installed(&self, map_name: &str) -> PathBuf {
        self.cstrike_dir.join("maps").join(format!("{map_name}.bsp"))
    }
}

impl Target for GoldSrc {
    fn check(&self, map_name: &str) -> Result<(), TargetError> {
        for (_, exe, _) in SDHLT_STEPS {
            let tool = self.sdhlt_tools_dir.join(exe);
            if !tool.is_file() {
                return Err(format!("{} is missing; check SDHLT_TOOLS_DIR", tool.display()).into());
            }
        }
        let maps = self.cstrike_dir.join("maps");
        if !maps.is_dir() {
            return Err(format!("there is no folder {}; check CSTRIKE_DIR", maps.display()).into());
        }
        self.installed_maps.check(&self.installed(map_name))
    }

    fn write(&self, map_il: &MapIL, map_name: &str) -> Result<BuildDir, TargetError> {
        let build_dir = BuildDir::new(&env::temp_dir())?;
        fs::write(build_dir.source().join("kz_randomizer.wad"), WAD)?;
        goldsrc::to_map_file(map_il, build_dir.source().join(format!("{map_name}.map")))?;
        Ok(build_dir)
    }

    fn compile(&self, build_dir: &BuildDir, map_name: &str, on_progress: &mut dyn FnMut(Progress)) -> Result<PathBuf, TargetError> {
        let dir = build_dir.source();
        for (tool, exe, extra) in SDHLT_STEPS {
            on_progress(Progress::Compiling(tool));
            let status = Command::new(self.sdhlt_tools_dir.join(exe))
                .args(extra)
                .arg(format!("{map_name}.map"))
                .current_dir(dir)
                .status()
                .map_err(|e| format!("couldn't start {exe}: {e}"))?;

            if !status.success() {
                return Err(format!("{exe} failed: {status}{}", last_lines(&dir.join(format!("{map_name}.err")))).into());
            }
        }
        Ok(build_dir.output().join(format!("{map_name}.bsp")))
    }

    fn install(&self, compiled: &Path, map_name: &str) -> Result<PathBuf, TargetError> {
        install_map(&self.installed_maps, compiled, self.installed(map_name))
    }
}

pub struct Source2 {
    pub cs2_dir: PathBuf,
    pub installed_maps: InstalledMaps,
}

impl Source2 {
    pub fn from_env() -> Result<Source2, String> {
        Ok(Source2 { cs2_dir: path_var("CS2_DIR")?, installed_maps: installed_maps()? })
    }

    fn game(&self) -> PathBuf {
        self.cs2_dir.join("game")
    }

    fn compiler(&self) -> PathBuf {
        self.game().join("bin").join("win64").join("resourcecompiler.exe")
    }

    fn installed(&self, map_name: &str) -> PathBuf {
        self.game().join("csgo").join("maps").join(lowercase_name(map_name, "vpk"))
    }
}

impl Target for Source2 {
    fn check(&self, map_name: &str) -> Result<(), TargetError> {
        let compiler = self.compiler();
        if !compiler.is_file() {
            return Err(format!("{} is missing; install the CS2 Workshop Tools and check CS2_DIR", compiler.display()).into());
        }
        self.installed_maps.check(&self.installed(map_name))
    }

    fn write(&self, map_il: &MapIL, map_name: &str) -> Result<BuildDir, TargetError> {
        // The compiler skips maps that aren't in an addon, so this makes one instead of using the system's temporary folder
        let build_dir = BuildDir::split(&self.cs2_dir.join("content").join("csgo_addons"), &self.game().join("csgo_addons"))?;
        for dir in [build_dir.source(), build_dir.output()] {
            fs::create_dir(dir.join("maps"))?;
        }
        source2::to_vmap_file(map_il, build_dir.source().join("maps").join(lowercase_name(map_name, "vmap")))?;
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
            .args(["-world", "-phys", "-bakelighting", "-lightmapMaxResolution", "1024", "-lightmapVRadQuality", "0"])
            .arg("-outroot")
            .arg(self.game())
            .env("TEMP", &temp)
            .env("TMP", &temp)
            .current_dir(&maps);
        let status = run_with_log(&mut command, &log).map_err(|e| format!("couldn't run resourcecompiler.exe: {e}"))?;
        // It can skip a map and still exit as if it worked
        if !status.success() || !compiled.exists() {
            return Err(format!("resourcecompiler.exe failed: {status}{}", last_lines(&log)).into());
        }
        Ok(compiled)
    }

    fn install(&self, compiled: &Path, map_name: &str) -> Result<PathBuf, TargetError> {
        install_map(&self.installed_maps, compiled, self.installed(map_name))
    }
}

// CS2 maps are always lowercase
fn lowercase_name(map_name: &str, extension: &str) -> String {
    format!("{}.{extension}", map_name.to_ascii_lowercase())
}

fn installed_maps() -> Result<InstalledMaps, String> {
    Ok(InstalledMaps::new(path_var("LOCALAPPDATA")?.join("KZRandomizer").join("installed_maps.txt")))
}

fn install_map(installed_maps: &InstalledMaps, compiled: &Path, to: PathBuf) -> Result<PathBuf, TargetError> {
    installed_maps.claim(&to)?;
    fs::copy(compiled, &to).map_err(|e| format!("couldn't copy {} to {}: {e}", compiled.display(), to.display()))?;
    Ok(to)
}

// Shows what a tool prints, and saves it too
fn run_with_log(command: &mut Command, log: &Path) -> io::Result<ExitStatus> {
    let mut log = File::create(log)?;
    let mut child = command.stdout(Stdio::piped()).spawn()?;
    for line in BufReader::new(child.stdout.take().unwrap()).split(b'\n') {
        let mut line = line?;
        line.push(b'\n');
        let _ = io::stdout().write_all(&line);
        log.write_all(&line)?;
    }
    child.wait()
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
    use std::collections::HashSet;

    use kz_map_il::geometry::{Dimension, Point};
    use kz_map_il::map_il::{Block, BlockType, Direction, Ladder};
    use tempfile::{tempdir, TempDir};

    use super::*;

    fn goldsrc_in(dir: &TempDir) -> GoldSrc {
        GoldSrc {
            sdhlt_tools_dir: dir.path().join("tools"),
            cstrike_dir: dir.path().join("cstrike"),
            installed_maps: InstalledMaps::new(dir.path().join("list.txt")),
        }
    }

    fn source2_in(dir: &TempDir) -> Source2 {
        Source2 { cs2_dir: dir.path().join("cs2"), installed_maps: InstalledMaps::new(dir.path().join("list.txt")) }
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
            let message = error(target.check("test"));
            assert!(message.contains(exe) && message.contains("SDHLT_TOOLS_DIR"), "{message}");
            add_file(&target.sdhlt_tools_dir.join(exe));
        }
        assert!(error(target.check("test")).contains("CSTRIKE_DIR"));
        fs::create_dir_all(target.cstrike_dir.join("maps")).unwrap();
        assert!(target.check("test").is_ok());
    }

    #[test]
    fn source2_needs_the_workshop_tools() {
        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        assert!(error(target.check("test")).contains("Workshop Tools"));
        add_file(&target.compiler());
        assert!(target.check("test").is_ok());
        assert!(!target.cs2_dir.join("content").exists(), "a check shouldn't make folders");
    }

    // Installs a map twice, and tries to replace one that was already there
    fn check_replacing(target: &dyn Target, compiled: &Path, theirs: &Path) {
        add_file(compiled);
        add_file(theirs);
        assert!(error(target.check("de_dust2")).contains("already exists"));
        assert!(target.install(compiled, "de_dust2").is_err());

        for _ in 0..2 {
            assert!(target.check("KZ_Mine").is_ok());
            assert!(target.install(compiled, "KZ_Mine").unwrap().is_file());
        }
    }

    #[test]
    fn a_build_only_replaces_our_own_maps() {
        let dir = tempdir().unwrap();
        let target = goldsrc_in(&dir);
        SDHLT_STEPS.iter().for_each(|(_, exe, _)| add_file(&target.sdhlt_tools_dir.join(exe)));
        check_replacing(&target, &dir.path().join("a.bsp"), &target.cstrike_dir.join("maps").join("de_dust2.bsp"));

        let dir = tempdir().unwrap();
        let target = source2_in(&dir);
        add_file(&target.compiler());
        check_replacing(&target, &dir.path().join("a.vpk"), &target.game().join("csgo").join("maps").join("de_dust2.vpk"));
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
}
