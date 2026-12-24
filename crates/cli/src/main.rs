use std::env;
use std::path::Path;
use std::process::ExitCode;

use kz_randomizer_core::pipeline::{build_map, load_command, BuildRequest};
use kz_randomizer_core::progress::Progress;
use kz_randomizer_core::settings::{InputSettings, VERSION};

fn main() -> ExitCode {
    if env::args().skip(1).any(|arg| arg == "--version" || arg == "-V") {
        println!("KZ Randomizer {VERSION}");
        return ExitCode::SUCCESS;
    }

    let request = match parse_args(env::args().skip(1)) {
        Ok(request) => request,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    println!("settings = {:?}", request.settings);
    if let Some(warning) = InputSettings::version_warning(&request.settings_b64) {
        eprintln!("warning: {warning}");
    }
    let on_progress = |progress| match progress {
        // The build already printed this
        Progress::Output(_) => {}
        progress => println!("{progress}"),
    };
    match build_map(&request, on_progress) {
        Ok(built) => {
            println!("Done: the map is at {}", built.installed.display());
            println!("To play it, type this in the game's console: {}", load_command(&built.installed));
            if let Some(files) = built.files {
                println!("The files of this build are in {}", files.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<BuildRequest, String> {
    let mut settingsStr = String::new();
    let mut seed = String::new();
    let mut outputPattern = String::new();
    let mut debug = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--settings" => {
                let value = args.next();
                println!("settingsStr = {:?}", value);
                settingsStr = value.ok_or("--settings needs a value")?;
            }
            "--seed" => {
                let value = args.next();
                println!("seed = {:?}", value);
                seed = value.ok_or("--seed needs a value")?;
            }
            "--output" => {
                let value = args.next();
                println!("output = {:?}", value);
                outputPattern = value.ok_or("--output needs a value")?;
            }
            "--debug" => debug = true,
            other => println!("unknown argument: {other}"),
        }
    }
    if settingsStr.is_empty() {
        return Err("no settings specified".to_string());
    }
    if seed.is_empty() {
        return Err("no seed".to_string());
    }
    if outputPattern.is_empty() {
        return Err("no output".to_string());
    }
    let settings = InputSettings::from_base64(&settingsStr).map_err(|e| format!("settings: {e}"))?;
    let seed = seed.trim().parse().map_err(|_| format!("seed must be a whole number, got {seed:?}"))?;
    let map_name = Path::new(&outputPattern).with_extension("").display().to_string();
    Ok(BuildRequest { settings, seed, map_name, settings_b64: settingsStr, debug })
}
