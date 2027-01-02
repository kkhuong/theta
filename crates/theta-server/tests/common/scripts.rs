//! The app's scripts, for the tests that read them as text.

use std::path::Path;

/// The scripts below `folder`, those of a page's parts too: the name of each ("postflop/side.js") and its text.
pub fn scripts(folder: &Path) -> Vec<(String, String)> {
    let mut found = vec![];
    for entry in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap()) {
        let (name, path) = (entry.file_name().into_string().unwrap(), entry.path());
        if path.is_dir() {
            let below = scripts(&path).into_iter();
            found.extend(below.map(|(part, text)| (format!("{name}/{part}"), text)));
        } else if name.ends_with(".js") {
            found.push((name, std::fs::read_to_string(&path).unwrap()));
        }
    }
    found
}
