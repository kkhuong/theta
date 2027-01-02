//! HRC's small data files: the built-in structure library (`structures.json`) and the template of
//! the HTML range export (`htmlexport.template`), from `$THETA_DATA_DIR`, the source tree or the
//! copies built into the program. Moved here from theta-library in refactor phase 3; theta-library's
//! structure library and HTML export read them through [`data_file`].

use theta_preflop::native::data_dirs;
use theta_runtime::err;
use theta_runtime::error::Error;

/// The text of one of HRC's small data files (`structures.json`,
/// `htmlexport.template`): from `THETA_DATA_DIR` or the source tree when there, else the copies built into
/// the program.
pub fn data_file(name: &str) -> Result<String, Error> {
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
    Err(err!(
        "{name} not found (looked in {}); copy it from the HRC jar or set THETA_DATA_DIR",
        dirs.iter()
            .map(|d| d.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}
