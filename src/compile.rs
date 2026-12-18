// Runs the SDHLT compile tools on the .map and copies the .bsp into Counter-Strike.
use std::fs;
use std::process::Command;

use crate::config::Config;

// The error is Send + Sync so a UI can run the compile on a background thread.
pub fn create_bsp() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let steps: [(&str, &[&str]); 4] = [
        ("sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
        ("sdHLBSP_x64.exe", &[]),
        ("sdHLVIS_x64.exe", &[]),
        ("sdHLRAD_x64.exe", &[]),
    ];
    let config = Config::get();
    let map_name = "out";
    for (exe, extra) in steps {
        let status = Command::new(config.sdhlt_tools_dir.join(exe))
            .args(extra)          // options must come before the map name
            .arg(format!("{map_name}.map"))
            .current_dir(&config.map_dir)
            .status();
    }

    let from = config.map_dir.join(format!("{map_name}.bsp"));
    let to = config.cstrike_dir.join("maps").join(format!("{map_name}.bsp"));

    fs::copy(&from, &to)?;
    println!("copied {} -> {}", from.display(), to.display());
    Ok(())
}
