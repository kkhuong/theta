//! Save files of either format: HRC's `.hrcz` / `.hrcv` ([`crate::format`]) and theta's `.theta`
//! ([`theta_save::native`]). Reading tells them apart by their first bytes, writing goes by the
//! file's extension; [`convert`] turns one into the other.

use crate::format;
use serde_json::{json, Value};
use std::io::{Read, Seek};
use theta_save::native::{is_theta, is_theta_file, wants_theta, Index, Options, Precision};
use theta_save::Save;

/// Reads a `.hrcz` (or `.hrcv`) file, or theta's `.theta`, told apart by their first bytes.
pub(crate) fn read<R: Read + Seek>(mut reader: R) -> Result<Save, String> {
    theta_preflop::interrupt::phase("loading")?;
    let mut head = [0u8; 8];
    let start = reader.stream_position().map_err(|e| e.to_string())?;
    let theta = reader.read_exact(&mut head).is_ok() && is_theta(&head);
    reader.seek(std::io::SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    if theta {
        return Save::read_theta(reader);
    }
    format::read(reader)
}

pub(crate) fn read_file(path: impl AsRef<std::path::Path>) -> Result<Save, String> {
    let path = path.as_ref();
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    read(std::io::BufReader::new(file)).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes to a temporary file next to `path` and moves it into place: theta's `.theta` format
/// for a path ending in `.theta` or without an extension ([`wants_theta`]), HRC's `.hrcz`
/// otherwise.
pub(crate) fn write_file(save: &Save, path: impl AsRef<std::path::Path>) -> Result<(), String> {
    let path = path.as_ref();
    if wants_theta(path) {
        return save.write_theta_file(path, Options::default());
    }
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let file = std::fs::File::create(&temporary).map_err(failed)?;
    format::write(save, std::io::BufWriter::new(file))?;
    std::fs::rename(&temporary, path).map_err(failed)
}

/// Converts between `.hrcz`/`.hrcv` and `.theta` by the output's extension (see [`wants_theta`]).
pub fn convert(input: &str, output: &str, options: Options) -> Result<Value, String> {
    let started = std::time::Instant::now();
    let save = read_file(input)?;
    let read_ms = started.elapsed().as_millis() as u64;
    let started = std::time::Instant::now();
    let theta = wants_theta(output);
    if theta {
        save.write_theta_file(output, options)?;
    } else {
        if is_theta_file(input) && Precision::parse(&read_meta_precision(input)).ok() == Some(Precision::Strategy16) {
            return Err(format!("{input} holds 16-bit strategies only; a .hrcz needs the full numbers (write it with precision f32)"));
        }
        write_file(&save, output)?;
    }
    let bytes = |p: &str| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    Ok(json!({
        "input": input, "output": output, "format": if theta { "theta" } else { "hrcz" },
        "precision": if theta { options.precision.name() } else { "f32" },
        "nodes": save.nodes.len(), "input_bytes": bytes(input), "output_bytes": bytes(output),
        "read_ms": read_ms, "write_ms": started.elapsed().as_millis() as u64,
    }))
}

fn read_meta_precision(path: &str) -> String {
    std::fs::File::open(path)
        .ok()
        .and_then(|mut f| Index::read(&mut f).ok())
        .map_or_else(String::new, |i| i.precision().name().to_string())
}

/// The text of a save file's `settings.json` as the file spells it (a `.hrcz`), or the settings
/// of a `.theta` file written as JSON, without reading the nodes.
pub fn settings_text_of_file(path: impl AsRef<std::path::Path>) -> Result<String, String> {
    let path = path.as_ref();
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if is_theta_file(path) {
        let index = Index::read(&mut file).map_err(|e| format!("{}: {e}", path.display()))?;
        return serde_json::to_string_pretty(&index.settings).map_err(|e| e.to_string());
    }
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| format!("{}: not a save file: {e}", path.display()))?;
    let mut text = String::new();
    zip.by_name("settings.json").map_err(|e| format!("settings.json: {e}"))?.read_to_string(&mut text).map_err(|e| format!("settings.json: {e}"))?;
    Ok(text)
}

/// The settings of a save file of either format, without reading its nodes.
pub fn settings_of_file(path: impl AsRef<std::path::Path>) -> Result<Value, String> {
    let text = settings_text_of_file(path.as_ref())?;
    serde_json::from_str(&format::bare_nan_to_null(&text)).map_err(|e| format!("settings.json: {e}"))
}
