//! The saved ranges library: named ranges in folders, kept by HRC in
//! `rangesdata/custom.json` (`oI` a range, `oK` a folder, `fq` the library).
//! HRC ships no ranges of its own; the library starts as an empty folder
//! `Custom`.
//!
//! File form: `{"name": "Custom", "folders": [..], "ranges": [{"name": "UTG
//! open", "range": "22+, ATs+"}]}`. A range is kept as the text the user
//! entered; [`theta_preflop::range::parse_range`] reads it.

use crate::jfmt::Gson;
use crate::library_file::{json, list, object, text, LibraryFileError};
use crate::organize::OrganizeError;
use crate::structure::{descend, name_parts};
use serde_json::Value;
use std::path::Path;
use theta_runtime::error::{Context, Error};

/// A named range (`oI`). `None` is Java's `null`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedRange {
    pub name: Option<String>,
    pub range: Option<String>,
}

/// A folder of ranges (`oK`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RangeFolder {
    pub name: Option<String>,
    pub folders: Vec<RangeFolder>,
    pub ranges: Vec<SavedRange>,
}

impl SavedRange {
    /// `getNewCustomRangesData`: an unset range called "New Custom".
    pub fn new_custom() -> Self {
        SavedRange {
            name: Some("New Custom".into()),
            range: None,
        }
    }

    pub fn from_json(v: &Value) -> Result<Self, LibraryFileError> {
        let o = object(v, "a saved range")?;
        let mut r = SavedRange::default();
        if let Some(x) = o.get("name") {
            r.name = text(x, "name")?;
        }
        if let Some(x) = o.get("range") {
            r.range = text(x, "range")?;
        }
        Ok(r)
    }

    pub fn to_gson(&self) -> Gson {
        let mut o = Vec::new();
        if let Some(n) = &self.name {
            o.push(("name".to_string(), Gson::Str(n.clone())));
        }
        if let Some(r) = &self.range {
            o.push(("range".to_string(), Gson::Str(r.clone())));
        }
        Gson::Obj(o)
    }
}

impl RangeFolder {
    pub fn new(name: &str) -> Self {
        RangeFolder {
            name: Some(name.to_string()),
            ..Default::default()
        }
    }

    pub fn from_json(v: &Value) -> Result<Self, LibraryFileError> {
        let o = object(v, "a range folder")?;
        let mut f = RangeFolder::default();
        if let Some(x) = o.get("name") {
            f.name = text(x, "name")?;
        }
        for folder in list(o, "folders")? {
            f.folders.push(RangeFolder::from_json(folder)?);
        }
        for range in list(o, "ranges")? {
            f.ranges.push(SavedRange::from_json(range)?);
        }
        Ok(f)
    }

    pub fn to_gson(&self) -> Gson {
        let mut o = Vec::new();
        if let Some(n) = &self.name {
            o.push(("name".to_string(), Gson::Str(n.clone())));
        }
        o.push((
            "folders".to_string(),
            Gson::Arr(self.folders.iter().map(|f| f.to_gson()).collect()),
        ));
        o.push((
            "ranges".to_string(),
            Gson::Arr(self.ranges.iter().map(|r| r.to_gson()).collect()),
        ));
        Gson::Obj(o)
    }

    /// `getRangesCount`: ranges in this folder and below.
    pub fn ranges_count(&self) -> usize {
        self.ranges.len() + self.folders.iter().map(|f| f.ranges_count()).sum::<usize>()
    }

    /// Every range below this folder with its path, folder names joined by `/`.
    pub fn list(&self) -> Vec<(String, &SavedRange)> {
        fn walk<'a>(f: &'a RangeFolder, prefix: &str, out: &mut Vec<(String, &'a SavedRange)>) {
            for r in &f.ranges {
                out.push((format!("{prefix}{}", r.name.clone().unwrap_or_default()), r));
            }
            for g in &f.folders {
                walk(
                    g,
                    &format!("{prefix}{}/", g.name.clone().unwrap_or_default()),
                    out,
                );
            }
        }
        let mut out = Vec::new();
        walk(self, "", &mut out);
        out
    }
}

/// `parseRanges`: the content of a ranges file.
pub fn parse_ranges(text: &str) -> Result<RangeFolder, LibraryFileError> {
    RangeFolder::from_json(&json(text)?)
}

/// `saveRanges`: the text of a ranges file.
pub fn save_ranges(folder: &RangeFolder) -> String {
    folder.to_gson().pretty()
}

/// `addCustomRanges`: files a range under the folders its name spells out
/// (`"6max/UTG/open"`, `/` or `\`; parts of fewer than two characters are
/// skipped), creating them as needed, and leaves the last part as its name.
/// An error where HRC throws (no name, or no part left).
pub fn add_custom_range(root: &mut RangeFolder, mut r: SavedRange) -> Result<(), OrganizeError> {
    let item = "range";
    let name = r.name.clone().ok_or(OrganizeError::Unnamed { item })?;
    let parts = name_parts(&name);
    let Some((last, folders)) = parts.split_last() else {
        return Err(OrganizeError::ShortName { item });
    };
    let mut at = root;
    for part in folders {
        at = descend(
            at,
            part,
            |f| f.name.clone(),
            |f| &mut f.folders,
            RangeFolder::new,
        );
    }
    r.name = Some(last.clone());
    at.ranges.push(r);
    Ok(())
}

/// The folder HRC's export writes (`writeRanges(file, selection, name)`).
pub fn export_folder(
    name: &str,
    ranges: Vec<SavedRange>,
    folders: Vec<RangeFolder>,
) -> RangeFolder {
    RangeFolder {
        name: Some(name.to_string()),
        folders,
        ranges,
    }
}

/// Reads a ranges file; a missing file is an empty folder `Custom`, as in HRC.
pub fn read_library(path: &Path) -> Result<RangeFolder, Error> {
    if !path.exists() {
        return Ok(RangeFolder::new("Custom"));
    }
    let text = std::fs::read_to_string(path).context(path.display())?;
    parse_ranges(&text).context(path.display())
}
