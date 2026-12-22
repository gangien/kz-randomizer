use std::env;
use std::path::PathBuf;

// Adds what's in .env to the environment. Variables that are already set win, and there doesn't have to be a .env.
pub fn load_env() -> Result<(), String> {
    match dotenvy::dotenv() {
        Err(e) if !e.not_found() => Err(format!("could not read .env: {e}")),
        _ => Ok(()),
    }
}

pub fn path_var(name: &str) -> Result<PathBuf, String> {
    env::var(name)
        .ok()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| format!("{name} is not set; add it to .env (see .env.example)"))
}
