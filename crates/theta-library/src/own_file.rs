//! A person's library file (ranges, or structures) as it is changed: one change at a time, and only a file that is one. A file of the other kind or of
//! another program has names this library would not write back, so it is refused before anything is written.

use crate::library_file::json;
use crate::organize::Folder;
use serde_json::Value;
use std::path::Path;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use theta_runtime::fault::said;

/// Has `edit` change the library at `path` (an empty one where there is no file) and writes it when `edit` says that it changed. Nobody else changes the
/// file meanwhile ([`theta_runtime::files::change`]). Returns the library as it is now, and what `edit` gave.
pub fn change<F: Folder, R>(path: &Path, edit: impl FnOnce(&mut F) -> Result<(bool, R), Error>) -> Result<(F, R), Error> {
    theta_runtime::files::change(path, |old| {
        let mut root = library(path, old)?;
        let (changed, out) = edit(&mut root)?;
        Ok((changed.then(|| root.text().into_bytes()), (root, out)))
    })
}

/// The library at `path` as it is now, to look at: nobody waits for that.
pub fn read<F: Folder>(path: &Path) -> Result<F, Error> {
    library(path, theta_runtime::files::held(path)?.as_deref())
}

/// The library in a file a person named, HRC's own included. A file that is not there is an error: only [`change`] begins one.
pub fn named<F: Folder>(path: &Path) -> Result<F, Error> {
    let text = std::fs::read_to_string(path).map_err(|why| said::unopened(path.display(), why))?;
    F::parse(&text).context(path.display())
}

/// The library a file holds; an empty one where there is no file.
fn library<F: Folder>(path: &Path, held: Option<&[u8]>) -> Result<F, Error> {
    held.map_or_else(|| Ok(F::named("Custom")), |held| own(held).context(path.display()))
}

/// The library a file holds, if it holds nothing else.
fn own<F: Folder>(held: &[u8]) -> Result<F, Error> {
    let refused = |why: &dyn std::fmt::Display| err!("this is no file of {}, and it is left as it is ({why})", F::KIND);
    let text = std::str::from_utf8(held).map_err(|e| refused(&e))?;
    let folder = json(text).map_err(|e| refused(&e))?;
    if let Some(name) = unknown::<F>(&folder) {
        return Err(refused(&format_args!("it has \"{name}\"")));
    }
    F::parse(text).map_err(|e| refused(&e))
}

/// The first name in a folder, or below it, that a library of this kind does not have.
fn unknown<F: Folder>(folder: &Value) -> Option<String> {
    let other = |v: &Value, known: &[&str]| v.as_object()?.keys().find(|k| !known.contains(&k.as_str())).cloned();
    let all = |list: &str| folder[list].as_array().into_iter().flatten();
    other(folder, &["name", "folders", F::LIST])
        .or_else(|| all(F::LIST).find_map(|item| other(item, F::ITEM)))
        .or_else(|| all("folders").find_map(unknown::<F>))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ranges::{add_custom_range, RangeFolder, SavedRange};
    use crate::structure::StructureFolder;

    fn add(path: &Path, name: &str) -> Result<(), Error> {
        change(path, |root: &mut RangeFolder| {
            add_custom_range(root, SavedRange { name: Some(name.into()), range: Some("22+".into()) })?;
            Ok((true, ()))
        })
        .map(|_| ())
    }

    /// Twenty at once were all "ok", and six to twelve of them in the file.
    #[test]
    fn changes_at_once_are_all_kept() {
        let dir = theta_runtime::tempdir::TempDir::new("own-file");
        let path = dir.path().join("ranges.json");
        std::thread::scope(|scope| {
            for i in 0..20 {
                let path = &path;
                scope.spawn(move || add(path, &format!("open {i:02}")).unwrap());
            }
        });
        let root: RangeFolder = read(&path).unwrap();
        let mut names: Vec<String> = root.list().into_iter().map(|(name, _)| name).collect();
        names.sort();
        assert_eq!(names, (0..20).map(|i| format!("open {i:02}")).collect::<Vec<_>>());
    }

    /// A file of structures, and one of another program, took a range and lost everything else.
    #[test]
    fn a_file_of_another_kind_is_refused_and_left() {
        let dir = theta_runtime::tempdir::TempDir::new("own-file");
        let path = dir.path().join("x.json");
        let structures = r#"{"name": "Custom", "folders": [{"name": "MTT", "folders": [], "structures": []}], "structures": []}"#;
        for held in [structures, r#"{"name": "app", "version": "1.0.0"}"#, r#"{"name": "a", "ranges": [{"name": "b", "range": "AA", "note": "mine"}]}"#, "[1, 2]", "no JSON", ""] {
            std::fs::write(&path, held).unwrap();
            let why = add(&path, "open").unwrap_err().to_string();
            assert!(why.contains("this is no file of ranges"), "{why}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), held);
        }
        std::fs::write(&path, structures).unwrap();
        assert!(change(&path, |_: &mut StructureFolder| Ok((true, ()))).is_ok());
    }
}
