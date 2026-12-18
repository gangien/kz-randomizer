use std::env;

use kz_randomizer::compile::create_bsp;
use kz_randomizer::config::Config;
use kz_randomizer::generator::MapGenerator;
use kz_randomizer::settings::InputSettings;

fn main() {
    let config = match Config::init() {
        Ok(config) => config,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };

    let args: Vec<String> = env::args().collect();

    let mut iter = args.iter().skip(1);     // skip the program path
    let mut settingsStr = "";
    let mut seed = "";
    let mut outputPattern = "";
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--settings" => {
                let value = iter.next();
                println!("settingsStr = {:?}", value);
                settingsStr = value.unwrap();
            }
            "--seed" => {
                let value = iter.next();     // step forward: take the next element
                println!("seed = {:?}", value);
                seed = value.unwrap();
            }
            "--output" => {
                let value = iter.next();
                println!("output = {:?}", value);
                outputPattern = value.unwrap();
            }
            other => println!("unknown argument: {other}"),
        }
    }
    if(settingsStr == "") {
        eprintln!("no settings specified");
        return;
    }
    if(seed == "") {
        eprintln!("no seed");
        return;
    }
    if(outputPattern == "") {
        eprintln!("no output");
        return;
    }
    let settingResult = InputSettings::from_base64(settingsStr);
    if(settingResult.is_err()) {
        eprintln!("{}", settingResult.unwrap_err());
        return;
    }
    let settings = settingResult.unwrap();

    println!("settings = {:?}", settings);

    let mut generator = MapGenerator::new(String::from(seed));
    let level = generator.generate_map();

    level.to_map_file(config.map_dir.join("out.map")).unwrap();

    create_bsp().expect("TODO: panic message");
}
