use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::config::Config;
use crate::progress::Progress;

const CS2_ADDON: &str = "kz_randomizer";

pub struct Cs2Paths {
    pub vmap: PathBuf,
    compiler: PathBuf,
    game: PathBuf,
    compiled: PathBuf,
    installed: PathBuf,
}

impl Cs2Paths {
    pub fn new(map_name: &str) -> Result<Cs2Paths, String> {
        let cs2 = Config::get().cs2_dir.as_ref().ok_or("CS2_DIR is not set; add it to .env (see .env.example)")?;
        let map_name = map_name.to_ascii_lowercase();
        let game = cs2.join("game");
        let content_maps = cs2.join("content").join("csgo_addons").join(CS2_ADDON).join("maps");
        let game_maps = game.join("csgo_addons").join(CS2_ADDON).join("maps");
        let paths = Cs2Paths {
            vmap: content_maps.join(format!("{map_name}.vmap")),
            compiler: game.join("bin").join("win64").join("resourcecompiler.exe"),
            compiled: game_maps.join(format!("{map_name}.vpk")),
            installed: game.join("csgo").join("maps").join(format!("{map_name}.vpk")),
            game,
        };
        if !paths.compiler.is_file() {
            return Err(format!("{} is missing; install the CS2 Workshop Tools and check CS2_DIR", paths.compiler.display()));
        }
        if paths.installed.exists() && !paths.vmap.exists() {
            return Err(format!("CS2 already has a map called {map_name}; use another name"));
        }
        for dir in [&content_maps, &game_maps] {
            fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()))?;
        }
        Ok(paths)
    }
}

pub fn create_vpk(paths: &Cs2Paths, mut on_progress: impl FnMut(Progress)) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    // So a failed compile can't leave the last map to be copied
    if paths.compiled.exists() {
        fs::remove_file(&paths.compiled)?;
    }

    on_progress(Progress::Compiling("resourcecompiler"));
    let status = Command::new(&paths.compiler)
        .args(["-fshallow", "-quiet", "-noassert", "-nop4"])
        .arg("-i")
        .arg(&paths.vmap)
        .args(["-world", "-phys", "-bakelighting", "-lightmapMaxResolution", "1024", "-lightmapVRadQuality", "0"])
        .arg("-outroot")
        .arg(&paths.game)
        .current_dir(paths.vmap.parent().unwrap())
        .status()
        .map_err(|e| format!("couldn't start resourcecompiler.exe: {e}"))?;
    if !status.success() || !paths.compiled.exists() {
        return Err(format!("resourcecompiler.exe failed: {status}").into());
    }

    on_progress(Progress::Copying);
    fs::copy(&paths.compiled, &paths.installed)
        .map_err(|e| format!("couldn't copy {} to {}: {e}", paths.compiled.display(), paths.installed.display()))?;
    Ok(())
}

pub fn create_bsp(map_name: &str, mut on_progress: impl FnMut(Progress)) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let steps: [(&str, &str, &[&str]); 4] = [
        ("CSG", "sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
        ("BSP", "sdHLBSP_x64.exe", &[]),
        ("VIS", "sdHLVIS_x64.exe", &[]),
        ("RAD", "sdHLRAD_x64.exe", &[]),
    ];
    let config = Config::get();
    for (tool, exe, extra) in steps {
        on_progress(Progress::Compiling(tool));
        let status = Command::new(config.sdhlt_tools_dir.join(exe))
            .args(extra)
            .arg(format!("{map_name}.map"))
            .current_dir(&config.map_dir)
            .status()
            .map_err(|e| format!("couldn't start {exe}: {e}"))?;

        if !status.success() {
            return Err(format!("{exe} failed: {status}").into());
        }
    }

    on_progress(Progress::Copying);
    let from = config.map_dir.join(format!("{map_name}.bsp"));
    let to = config.cstrike_dir.join("maps").join(format!("{map_name}.bsp"));
    fs::copy(&from, &to)
        .map_err(|e| format!("couldn't copy {} to {}: {e}", from.display(), to.display()))?;
    Ok(())
}
