use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Generating,
    Compiling(&'static str),
    // What a tool prints, as soon as it does. This can stop in the middle of a line.
    Output(String),
    Copying,
}

impl fmt::Display for Progress {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Progress::Generating => write!(f, "Generating the map"),
            Progress::Compiling(tool) => write!(f, "Running {tool}"),
            Progress::Output(text) => f.write_str(text),
            Progress::Copying => write!(f, "Copying the map into Counter-Strike"),
        }
    }
}
