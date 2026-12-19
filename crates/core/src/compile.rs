use std::fs;
use std::process::Command;

use crate::config::Config;
use crate::progress::Progress;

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
