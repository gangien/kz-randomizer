use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tempfile::{Builder, TempDir};

use crate::compile::TargetError;

const PREFIX: &str = "kz_randomizer_tmp_";
const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);

// The folders that one build works in. Temporary ones are deleted when this is dropped, unless keep was called.
pub struct BuildDir {
    source: Folder,
    output: Option<TempDir>,
}

enum Folder {
    Temporary(TempDir),
    Existing(PathBuf),
}

impl BuildDir {
    pub fn new(parent: &Path) -> Result<BuildDir, TargetError> {
        Ok(BuildDir { source: Folder::Temporary(make_dir(parent, None)?), output: None })
    }

    // Works in this folder itself. Its files are never deleted, but the next build can replace them.
    pub fn existing(dir: &Path) -> Result<BuildDir, TargetError> {
        create_dir(dir)?;
        Ok(BuildDir { source: Folder::Existing(dir.to_path_buf()), output: None })
    }

    // Two folders with the same name, for a compiler that wants its input and output apart
    pub fn split(source_parent: &Path, output_parent: &Path) -> Result<BuildDir, TargetError> {
        let source = make_dir(source_parent, None)?;
        let output = make_dir(output_parent, source.path().file_name().and_then(|name| name.to_str()))?;
        Ok(BuildDir { source: Folder::Temporary(source), output: Some(output) })
    }

    pub fn source(&self) -> &Path {
        match &self.source {
            Folder::Temporary(dir) => dir.path(),
            Folder::Existing(dir) => dir,
        }
    }

    pub fn output(&self) -> &Path {
        self.output.as_ref().map_or(self.source(), |output| output.path())
    }

    // Leaves the files for someone to look at. A later build deletes temporary folders once they're a day old.
    pub fn keep(&mut self) {
        if let Folder::Temporary(dir) = &mut self.source {
            dir.disable_cleanup(true);
        }
        if let Some(output) = &mut self.output {
            output.disable_cleanup(true);
        }
    }
}

fn create_dir(dir: &Path) -> Result<(), TargetError> {
    fs::create_dir_all(dir).map_err(|e| format!("couldn't create {}: {e}", dir.display()).into())
}

fn make_dir(parent: &Path, name: Option<&str>) -> Result<TempDir, TargetError> {
    create_dir(parent)?;
    delete_leftovers(parent, KEEP_FOR);
    let dir = match name {
        Some(name) => Builder::new().prefix(name).rand_bytes(0).tempdir_in(parent),
        None => Builder::new().prefix(PREFIX).tempdir_in(parent),
    };
    Ok(dir?)
}

// Deletes the folders of builds that failed or were cut off. If one can't be deleted, the next build tries again.
fn delete_leftovers(parent: &Path, older_than: Duration) {
    let Ok(entries) = fs::read_dir(parent) else { return };
    for entry in entries.flatten() {
        let ours = entry.file_name().to_string_lossy().starts_with(PREFIX) && entry.file_type().is_ok_and(|kind| kind.is_dir());
        let age = entry.metadata().and_then(|data| data.modified()).ok().and_then(|time| time.elapsed().ok());
        if ours && age.is_some_and(|age| age >= older_than) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn both_folders_have_the_same_name_and_are_deleted() {
        let test = tempfile::tempdir().unwrap();
        let (content, game) = (test.path().join("content"), test.path().join("game"));
        let build_dir = BuildDir::split(&content, &game).unwrap();
        fs::write(build_dir.source().join("a.vmap"), "").unwrap();
        fs::write(build_dir.output().join("a.vpk"), "").unwrap();
        assert_eq!(names(&content), names(&game));
        assert!(names(&content)[0].starts_with(PREFIX));
        drop(build_dir);
        assert!(names(&content).is_empty() && names(&game).is_empty());
    }

    #[test]
    fn a_folder_can_be_kept() {
        let test = tempfile::tempdir().unwrap();
        let mut build_dir = BuildDir::new(test.path()).unwrap();
        fs::write(build_dir.source().join("a.log"), "").unwrap();
        build_dir.keep();
        let path = build_dir.source().to_path_buf();
        drop(build_dir);
        assert!(path.join("a.log").exists());
    }

    #[test]
    fn an_existing_folder_is_used_as_it_is() {
        let test = tempfile::tempdir().unwrap();
        let dir = test.path().join("tmp");
        for file in ["a.map", "b.map"] {
            let build_dir = BuildDir::existing(&dir).unwrap();
            assert_eq!((build_dir.source(), build_dir.output()), (dir.as_path(), dir.as_path()));
            fs::write(build_dir.source().join(file), "").unwrap();
        }
        assert_eq!(names(&dir), ["a.map", "b.map"]);
    }

    #[test]
    fn only_old_folders_of_ours_are_leftovers() {
        let test = tempfile::tempdir().unwrap();
        let old = test.path().join("kz_randomizer_tmp_old");
        fs::create_dir_all(old.join("maps")).unwrap();
        fs::create_dir(test.path().join("kz_randomizer")).unwrap();
        fs::create_dir(test.path().join("someone_elses_addon")).unwrap();
        fs::write(test.path().join("kz_randomizer_tmp_file"), "").unwrap();

        delete_leftovers(test.path(), KEEP_FOR);
        assert!(old.exists(), "it's less than a day old");

        delete_leftovers(test.path(), Duration::ZERO);
        assert_eq!(names(test.path()), ["kz_randomizer", "kz_randomizer_tmp_file", "someone_elses_addon"]);
    }
}
