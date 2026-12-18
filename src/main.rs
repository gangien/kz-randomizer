// Command-line front end: reads the arguments into a BuildRequest and runs the pipeline.
use std::env;
use std::process::ExitCode;

use kz_randomizer::pipeline::{build_map, BuildRequest};

fn main() -> ExitCode {
    let request = match parse_args(env::args().skip(1)) {   // skip the program path
        Ok(request) => request,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    match build_map(&request) {
        Ok(()) => ExitCode::SUCCESS,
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
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--settings" => {
                let value = args.next();
                println!("settingsStr = {:?}", value);
                settingsStr = value.ok_or("--settings needs a value")?;
            }
            "--seed" => {
                let value = args.next();     // step forward: take the next element
                println!("seed = {:?}", value);
                seed = value.ok_or("--seed needs a value")?;
            }
            "--output" => {
                let value = args.next();
                println!("output = {:?}", value);
                outputPattern = value.ok_or("--output needs a value")?;
            }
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
    Ok(BuildRequest { settings: settingsStr, seed, output: outputPattern })
}
