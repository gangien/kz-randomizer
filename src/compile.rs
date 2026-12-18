// Runs the SDHLT compile tools on the .map and copies the .bsp into Counter-Strike.
use std::fs;
use std::path::Path;
use std::process::Command;

pub fn create_bsp() -> Result<(), Box<dyn std::error::Error>> {
    let steps: [(&str, &[&str]); 4] = [
        ("sdHLCSG_x64.exe", &["-wadinclude", "kz_randomizer"]),
        ("sdHLBSP_x64.exe", &[]),
        ("sdHLVIS_x64.exe", &[]),
        ("sdHLRAD_x64.exe", &[]),
    ];
    let tools_dir = Path::new("../SDHLT/tools");
    let current_dir = Path::new("./");
    let map_name = "out";
    for (exe, extra) in steps {
        let status = Command::new(tools_dir.join(exe))
            .args(extra)          // options must come before the map name
            .arg(format!("{map_name}.map"))
            .current_dir(current_dir)
            .status();
    }

    let map_dir = Path::new(r"C:\Users\gangi\Documents\KZRandomizer");
    let cstrike_dir = Path::new(r"C:\Program Files (x86)\Steam\steamapps\common\Half-Life\cstrike");
    let from = map_dir.join(format!("{map_name}.bsp"));
    let to = cstrike_dir.join("maps").join(format!("{map_name}.bsp"));

    fs::copy(&from, &to)?;
    println!("copied {} -> {}", from.display(), to.display());
    Ok(())
}
