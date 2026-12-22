use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use crate::compile::TargetError;

// A list of the maps we've put in the games, so that a build never replaces a map from somewhere else
pub struct InstalledMaps {
    list: PathBuf,
}

impl InstalledMaps {
    pub fn new(list: PathBuf) -> InstalledMaps {
        InstalledMaps { list }
    }

    // Fails if there's a map at this path that isn't on the list
    pub fn check(&self, map: &Path) -> Result<(), TargetError> {
        if map.try_exists()? && !self.contains(&list_entry(map)?)? {
            return Err(format!("{} already exists, and there's no record of this program making it; use another map name", map.display()).into());
        }
        Ok(())
    }

    // Call this before writing the map. If the write then fails halfway, the next build can still replace it.
    pub fn claim(&self, map: &Path) -> Result<(), TargetError> {
        self.check(map)?;
        let entry = list_entry(map)?;
        if !self.contains(&entry)? {
            fs::create_dir_all(self.list.parent().unwrap_or(Path::new("")))?;
            writeln!(OpenOptions::new().create(true).append(true).open(&self.list)?, "{entry}")?;
        }
        Ok(())
    }

    fn contains(&self, entry: &str) -> io::Result<bool> {
        match fs::read_to_string(&self.list) {
            Ok(list) => Ok(list.lines().any(|line| line == entry)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }
}

// The same file always gives the same text, however its path is written
fn list_entry(map: &Path) -> io::Result<String> {
    let folder = map.parent().unwrap_or(Path::new("")).canonicalize()?;
    Ok(folder.join(map.file_name().unwrap_or_default()).to_string_lossy().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_maps_on_the_list_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let installed = InstalledMaps::new(dir.path().join("settings").join("list.txt"));
        let (theirs, ours) = (dir.path().join("de_dust2.bsp"), dir.path().join("kz_ours.bsp"));

        fs::write(&theirs, "").unwrap();
        assert!(installed.check(&theirs).unwrap_err().to_string().contains("already exists"));
        assert!(installed.claim(&theirs).is_err());

        assert!(installed.check(&ours).is_ok());
        installed.claim(&ours).unwrap();
        fs::write(&ours, "").unwrap();
        installed.claim(&ours).unwrap();
        assert!(installed.check(&theirs).is_err());
        assert_eq!(fs::read_to_string(&installed.list).unwrap().lines().count(), 1);
    }

    #[test]
    fn the_same_file_can_be_written_in_different_ways() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("maps")).unwrap();
        let installed = InstalledMaps::new(dir.path().join("list.txt"));
        installed.claim(&dir.path().join("maps").join("kz_ours.bsp")).unwrap();
        fs::write(dir.path().join("maps").join("kz_ours.bsp"), "").unwrap();
        assert!(installed.check(&dir.path().join("maps").join("..").join("MAPS").join("KZ_Ours.bsp")).is_ok());
    }
}
