//! The parts of HRC around its solvers: tournament structures and the
//! structure library, the saved ranges library, the units results are shown
//! in, and the HTML and CSV exports of a range.

pub mod archive;
pub mod export;
pub mod gtow;
pub mod jfmt;
pub mod organize;
pub mod ranges;
pub mod spot;
pub mod structure;
pub mod units;

use std::path::PathBuf;

/// Directories searched for HRC's data files: `$THETA_DATA_DIR`, then
/// `theta-core`'s `data` directory in the source tree.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = std::env::var("THETA_DATA_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    dirs.push(PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../theta-core/data")));
    dirs
}

/// The text of one of HRC's small data files (`structures.json`,
/// `htmlexport.template`). They are HRC's and not part of this repository;
/// the error says where they are looked for.
pub fn data_file(name: &str) -> Result<String, String> {
    let dirs = data_dirs();
    for dir in &dirs {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            return Ok(text);
        }
    }
    Err(format!(
        "{name} not found (looked in {}); copy it from the HRC jar or set THETA_DATA_DIR",
        dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")
    ))
}
