use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Generating,
    Compiling(&'static str),
    Copying,
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Progress::Generating => write!(f, "Generating the map"),
            Progress::Compiling(tool) => write!(f, "Running {tool}"),
            Progress::Copying => write!(f, "Copying the map into Counter-Strike"),
        }
    }
}
