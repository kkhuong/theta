//! HRC's small data files: the built-in structure library (`structures.json`) and the template of
//! the HTML range export (`htmlexport.template`), from `$THETA_DATA_DIR`, the source tree or the
//! copies built into the program. Moved here from theta-library in refactor phase 3; theta-library's
//! structure library and HTML export read them through [`data_file`].

use std::path::PathBuf;

/// Directories searched for HRC's data files: `$THETA_DATA_DIR`, then
/// `theta-preflop`'s `data` directory in the source tree.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(dir) = std::env::var("THETA_DATA_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    dirs.push(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../theta-preflop/data"
    )));
    dirs
}

/// The text of one of HRC's small data files (`structures.json`,
/// `htmlexport.template`): from `THETA_DATA_DIR` or the source tree when there, else the copies built into
/// the program.
pub fn data_file(name: &str) -> Result<String, String> {
    let dirs = data_dirs();
    for dir in &dirs {
        if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
            return Ok(text);
        }
    }
    // The copies built into the program.
    match name {
        "structures.json" => {
            return Ok(include_str!("../../theta-preflop/data/structures.json").to_string())
        }
        "htmlexport.template" => {
            return Ok(include_str!("../../theta-preflop/data/htmlexport.template").to_string())
        }
        _ => {}
    }
    Err(format!(
        "{name} not found (looked in {}); copy it from the HRC jar or set THETA_DATA_DIR",
        dirs.iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
