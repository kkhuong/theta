//! Save files of either format: HRC's `.hrcz` / `.hrcv` ([`crate::format`]) and theta's `.theta`
//! ([`theta_save::native`]). Reading tells them apart by their first bytes, writing goes by the
//! file's extension; [`convert`] turns one into the other.

use crate::format;
use serde_json::Value;
use std::io::{Read, Seek};
use theta_save::native::{is_theta, is_theta_file, wants_theta, Index, Options, Precision};
use theta_save::{inputs, Save};

/// Reads a `.hrcz` (or `.hrcv`) file, or theta's `.theta`, told apart by their first bytes.
pub(crate) fn read<R: Read + Seek>(mut reader: R) -> Result<Save, String> {
    theta_preflop::interrupt::phase("loading")?;
    let mut head = [0u8; 8];
    let start = reader.stream_position().map_err(|e| e.to_string())?;
    let theta = reader.read_exact(&mut head).is_ok() && is_theta(&head);
    reader
        .seek(std::io::SeekFrom::Start(start))
        .map_err(|e| e.to_string())?;
    if theta {
        return Save::read_theta(reader).map_err(String::from);
    }
    format::read(reader)
}

/// A hand of the Monte Carlo engine: nearly everything that reads a saved hand walks its nodes' numbers, which one of the enumerated engine has elsewhere.
pub(crate) fn read_file(path: impl AsRef<std::path::Path>) -> Result<Save, String> {
    let save = read_any(&path)?;
    match save.enumerated {
        Some(_) => Err(theta_save::enumerated::refused(&path.as_ref().display().to_string())),
        None => Ok(save),
    }
}

/// A hand of either engine.
pub fn read_any(path: impl AsRef<std::path::Path>) -> Result<Save, String> {
    let path = path.as_ref();
    let file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display())))?;
    read(std::io::BufReader::new(file)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes to a temporary file next to `path` and moves it into place: theta's `.theta` format
/// for a path ending in `.theta` or without an extension ([`wants_theta`]), HRC's `.hrcz`
/// otherwise. The `.hrcz` goes through `theta_save::write_file_atomically` (a temporary of this
/// call's own, the last flush checked, synced before the rename). Until 2026-12-22 it was one
/// shared `<path>.tmp` (two writers, or a stale one, clashed), flushed only on drop (a failed
/// write was lost and the truncated file replaced the good one) and never synced.
pub(crate) fn write_file(save: &Save, path: impl AsRef<std::path::Path>) -> Result<(), String> {
    let path = path.as_ref();
    if wants_theta(path) {
        return write_theta(save, path, Options::default());
    }
    if save.enumerated.is_some() {
        return Err(theta_save::enumerated::NOT_HRCZ.into());
    }
    theta_save::write_file_atomically(path, |out| Ok(format::write(save, out)?)).map_err(String::from)
}

/// `save` as a `.theta` file needs it, where it came from an `.hrcz` or its card groups were changed: what it is built from, its fingerprint, how it is
/// dealt on (HRC's files do not say it: as a new hand) and its game in words.
pub fn for_theta(save: &Save) -> Result<std::borrow::Cow<'_, Save>, String> {
    let dealt = inputs::Method::among(&save.settings)?.is_some();
    let whole = inputs::listed(&save.settings) && inputs::built_as(&save.settings).is_some() && (dealt || save.enumerated.is_some());
    if whole && !save.game.is_null() {
        return Ok(std::borrow::Cow::Borrowed(save));
    }
    let mut save = save.clone();
    let (setup, model) = crate::settings::hand_of(&save.settings)?;
    if !whole {
        let list = match inputs::Inputs::among(&save.settings)? {
            Some(l) => l,
            None => crate::settings::inputs_of(&save.settings)?,
        };
        let subtree = crate::settings::subtree_of(&save.settings, setup.players())?;
        let built_as = theta_save::of_a_save(&save, &setup, &model, subtree.as_ref(), &list.to_value()?)?;
        inputs::put_built_as(&mut save.settings, Some(built_as));
        inputs::put_list(&mut save.settings, &list)?;
        if !dealt {
            // (A decision's first number is how often it was updated.)
            let updates = save.nodes.iter().filter_map(|n| match &n.body {
                theta_save::Body::Decision { data: Some(d), .. } => d.values.first().map(|v| v.round() as u64),
                _ => None,
            });
            let method = inputs::Method::of_a_new_hand(updates.sum());
            inputs::put_method(&mut save.settings, &method)?;
        }
    }
    if save.game.is_null() {
        save.spell_out(&setup, &model);
    }
    Ok(std::borrow::Cow::Owned(save))
}

/// A `.theta` file of a hand of either format ([`for_theta`]).
pub fn write_theta(save: &Save, path: &std::path::Path, options: Options) -> Result<(), String> {
    for_theta(save)?.write_theta_file(path, options).map_err(String::from)
}

/// Converts between `.hrcz`/`.hrcv` and `.theta` by the output's extension (see [`wants_theta`]).
pub fn convert(input: &str, output: &str, options: Options) -> Result<Converted, String> {
    let started = std::time::Instant::now();
    let save = read_any(input)?;
    if save.enumerated.is_some() && options.precision == Precision::Strategy16 {
        return Err("a hand of the enumerated engine is kept whole: precision strategy16 is for hands of the Monte Carlo engine".into());
    }
    let read_ms = started.elapsed().as_millis() as u64;
    let started = std::time::Instant::now();
    let theta = wants_theta(output);
    if theta {
        write_theta(&save, output.as_ref(), options)?;
    } else {
        if is_theta_file(input)
            && read_meta_precision(input) == Some(Precision::Strategy16)
        {
            return Err(format!("{input} holds 16-bit strategies only; a .hrcz needs the full numbers (write it with precision f32)"));
        }
        write_file(&save, output)?;
    }
    let bytes = |p: &str| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    Ok(Converted {
        input: input.into(), output: output.into(), format: if theta { "theta" } else { "hrcz" },
        precision: if theta { options.precision.name() } else { "f32" },
        nodes: save.nodes.len(), input_bytes: bytes(input), output_bytes: bytes(output),
        read_ms, write_ms: started.elapsed().as_millis() as u64,
    })
}

/// What [`convert`] did.
#[derive(serde::Serialize)]
pub struct Converted {
    pub input: String,
    pub output: String,
    pub format: &'static str,
    pub precision: &'static str,
    pub nodes: usize,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub read_ms: u64,
    pub write_ms: u64,
}

fn read_meta_precision(path: &str) -> Option<Precision> {
    std::fs::File::open(path)
        .ok()
        .and_then(|mut f| Index::read(&mut f).ok())
        .map(|i| i.precision())
}

/// Why a file's settings are not read, each with its text.
#[derive(Debug)]
pub enum NoSettings {
    /// The file itself, which the text names.
    File(String),
    /// What is in it: the text names no file.
    Entry(String),
}

impl From<NoSettings> for String {
    fn from(e: NoSettings) -> String {
        let (NoSettings::File(e) | NoSettings::Entry(e)) = e;
        e
    }
}

/// The text of a save file's `settings.json` as the file spells it (a `.hrcz`), or the settings
/// of a `.theta` file written as JSON, without reading the nodes.
pub fn settings_text_of_file(path: impl AsRef<std::path::Path>) -> Result<String, NoSettings> {
    let of_entry = |e: &dyn std::fmt::Display| NoSettings::Entry(format!("settings.json: {e}"));
    let path = path.as_ref();
    let mut file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display())))
        .map_err(NoSettings::File)?;
    if is_theta_file(path) {
        let index = Index::read(&mut file).map_err(|e| NoSettings::File(format!("{}: {e}", path.display())))?;
        return serde_json::to_string_pretty(&inputs::without_ours(&index.settings)).map_err(|e| NoSettings::Entry(e.to_string()));
    }
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|e| theta_runtime::fault::said::file_unreadable(&path.display().to_string()).text(format!("{}: {}", path.display(), crate::format::not_a_save(&e))))
        .map_err(NoSettings::File)?;
    let mut text = String::new();
    zip.by_name("settings.json")
        .map_err(|e| of_entry(&e))?
        .read_to_string(&mut text)
        .map_err(|e| of_entry(&e))?;
    Ok(text)
}

/// The settings of a save file of either format, without reading its nodes; a `.theta` file's with what the hand is built from.
pub fn settings_of_file(path: impl AsRef<std::path::Path>) -> Result<Value, NoSettings> {
    let path = path.as_ref();
    if is_theta_file(path) {
        let of_file = |e: String| NoSettings::File(format!("{}: {e}", path.display()));
        let mut file = std::fs::File::open(path).map_err(|e| of_file(e.to_string()))?;
        return Index::read(&mut file).map(|i| i.settings).map_err(|e| of_file(e.into()));
    }
    let text = settings_text_of_file(path)?;
    serde_json::from_str(&format::bare_nan_to_null(&text))
        .map_err(|e| NoSettings::Entry(format!("settings.json: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `write_file` goes through a temporary file of its own: a `<path>.tmp` already there (another
    /// writer's, or one left behind; here a folder, which no file can be created over) is not in its
    /// way. Until 2026-12-22 every `.hrcz` write used that one name and failed ("Is a directory").
    #[test]
    fn write_file_uses_a_temporary_file_of_its_own() {
        let dir = theta_runtime::tempdir::TempDir::new("hrc-files-write");
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/mc_hu_simple_tree.hrcz"
        );
        let save = read_file(fixture).unwrap();
        let target = dir.join("hand.hrcz");
        std::fs::create_dir_all(dir.join("hand.hrcz.tmp")).unwrap();
        write_file(&save, &target).unwrap();
        assert_eq!(read_file(&target).unwrap().nodes.len(), save.nodes.len());
        let left: Vec<String> = std::fs::read_dir(&*dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left.len(), 2, "only the file and the folder: {left:?}");
    }
}
