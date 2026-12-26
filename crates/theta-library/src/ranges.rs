//! The saved ranges library: named ranges in folders, kept by HRC in
//! `rangesdata/custom.json` (`oI` a range, `oK` a folder, `fq` the library).
//! HRC ships no ranges of its own; the library starts as an empty folder
//! `Custom`.
//!
//! File form: `{"name": "Custom", "folders": [..], "ranges": [{"name": "UTG
//! open", "range": "22+, ATs+"}]}`. A range is kept as the text the user
//! entered; [`theta_preflop::range::parse_range`] reads it.

use crate::jfmt::Gson;
use crate::structure::{descend, name_parts};
use serde_json::Value;
use std::path::Path;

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

fn string(v: &Value, what: &str) -> Result<Option<String>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        Value::Number(n) => Ok(Some(n.to_string())),
        Value::Bool(b) => Ok(Some(b.to_string())),
        _ => Err(format!("{what}: expected a string")),
    }
}

impl SavedRange {
    /// `getNewCustomRangesData`: an unset range called "New Custom".
    pub fn new_custom() -> Self {
        SavedRange {
            name: Some("New Custom".into()),
            range: None,
        }
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("a saved range must be a JSON object")?;
        let mut r = SavedRange::default();
        if let Some(x) = o.get("name") {
            r.name = string(x, "name")?;
        }
        if let Some(x) = o.get("range") {
            r.range = string(x, "range")?;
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

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v
            .as_object()
            .ok_or("a range folder must be a JSON object")?;
        let mut f = RangeFolder::default();
        if let Some(x) = o.get("name") {
            f.name = string(x, "name")?;
        }
        if let Some(x) = o.get("folders").filter(|x| !x.is_null()) {
            for e in x.as_array().ok_or("folders: expected an array")? {
                f.folders.push(RangeFolder::from_json(e)?);
            }
        }
        if let Some(x) = o.get("ranges").filter(|x| !x.is_null()) {
            for e in x.as_array().ok_or("ranges: expected an array")? {
                f.ranges.push(SavedRange::from_json(e)?);
            }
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

    /// HRC's copy constructor `oK(oK)`: a deep copy without the ranges that
    /// have no text.
    pub fn copy_without_empty(&self) -> Self {
        RangeFolder {
            name: self.name.clone(),
            folders: self
                .folders
                .iter()
                .map(|f| f.copy_without_empty())
                .collect(),
            ranges: self
                .ranges
                .iter()
                .filter(|r| r.range.as_deref().is_some_and(|t| !t.is_empty()))
                .cloned()
                .collect(),
        }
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
pub fn parse_ranges(text: &str) -> Result<RangeFolder, String> {
    RangeFolder::from_json(
        &serde_json::from_str::<Value>(text).map_err(|e| format!("not JSON: {e}"))?,
    )
}

/// `saveRanges`: the text of a ranges file.
pub fn save_ranges(folder: &RangeFolder) -> String {
    folder.to_gson().pretty()
}

/// `addCustomRanges`: files a range under the folders its name spells out
/// (`"6max/UTG/open"`, `/` or `\`; parts of fewer than two characters are
/// skipped), creating them as needed, and leaves the last part as its name.
/// An error where HRC throws (no name, or no part left).
pub fn add_custom_range(root: &mut RangeFolder, mut r: SavedRange) -> Result<(), String> {
    let name = r.name.clone().ok_or("the range has no name")?;
    let parts = name_parts(&name);
    let Some((last, folders)) = parts.split_last() else {
        return Err("the range's name is too short".into());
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
pub fn read_library(path: &Path) -> Result<RangeFolder, String> {
    if !path.exists() {
        return Ok(RangeFolder::new("Custom"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_ranges(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes a ranges file (`writeRanges`).
pub fn write_library(path: &Path, folder: &RangeFolder) -> Result<(), String> {
    theta_runtime::files::write_whole(path, save_ranges(folder))
        .map_err(|e| format!("{}: {e}", path.display()))
}
