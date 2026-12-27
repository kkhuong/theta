//! The **solver id** of a build: a hash of everything in this repository that can change a label. `build.rs` works it out from
//! the files it compiles and writes it into the program; `labels` works it out again from a checkout.
//!
//! What is hashed: the generator's own files that draw, write down, value and solve a spot ([`GENERATOR`]); every file under
//! `src/`, the `build.rs` and the `Cargo.toml` of every theta crate those files use, and of every theta crate those use; every
//! file one of them embeds (`include_str!`, `include_bytes!`) but [`NOT_LABELS`]; the workspace's `Cargo.toml` and `Cargo.lock`;
//! and the cargo features of the build. The crates are read from the sources and the manifests, so a new dependency is in without
//! a word here (tests/datagen_solver_id.rs checks that against cargo's own answer).
//!
//! How: SHA-256 over one line per file, `<path from theta/ with forward slashes> <SHA-256 of its contents, CR LF read as LF>`,
//! sorted by path, then a line `features <names, sorted>`; the first 40 hex digits. No clock, no absolute path, no order of a
//! folder's listing and no line end goes in, so every machine gives the same id for the same code.
//!
//! This file is compiled twice (build.rs includes it), so it uses std and sha2 alone.

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The generator's files a label comes from (the others store, check, export or upload records). Every module of theta-api they
/// use must be here too (tests/datagen_solver_id.rs).
pub const GENERATOR: [&str; 13] = [
    "crates/theta-api/build.rs",
    "crates/theta-api/src/datagen/arrays.rs",
    "crates/theta-api/src/datagen/call.rs",
    "crates/theta-api/src/datagen/draw.rs",
    "crates/theta-api/src/datagen/draw_list.rs",
    "crates/theta-api/src/datagen/draw_v3.rs",
    "crates/theta-api/src/datagen/draw_v4.rs",
    "crates/theta-api/src/datagen/drawn.rs",
    "crates/theta-api/src/datagen/form.rs",
    "crates/theta-api/src/datagen/mixes.rs",
    "crates/theta-api/src/datagen/solve.rs",
    "crates/theta-api/src/postflop",
    "crates/theta-api/src/postflop.rs",
];

/// Embedded files that change no label, each with its reason.
pub const NOT_LABELS: [(&str, &str); 2] =
    [("datagen/mixes.json", "every record has its recipe's own hash (mix_sha256)"), ("version.txt", "the program's version, in every record as code.version")];

/// (the solver id, the files hashed) of the theta folder `root`.
pub fn solver_id(root: &Path, features: &[String]) -> Result<(String, Vec<String>), String> {
    let mut files: BTreeSet<String> = BTreeSet::new();
    let mut crates: BTreeSet<String> = BTreeSet::new();
    let mut todo: Vec<String> = GENERATOR.iter().chain(&["Cargo.toml", "Cargo.lock", "crates/theta-api/Cargo.toml"]).map(|s| s.to_string()).collect();
    while let Some(path) = todo.pop() {
        let at = root.join(&path);
        if at.is_dir() {
            for e in std::fs::read_dir(&at).map_err(|e| format!("{path}: {e}"))? {
                let name = e.map_err(|e| format!("{path}: {e}"))?.file_name().into_string().map_err(|n| format!("{path}: {n:?}"))?;
                if !name.starts_with('.') {
                    todo.push(format!("{path}/{name}"));
                }
            }
            continue;
        }
        if !files.insert(path.clone()) || !path.ends_with(".rs") {
            continue;
        }
        let text = String::from_utf8(std::fs::read(&at).map_err(|e| format!("{path}: {e}"))?).map_err(|_| format!("{path}: not UTF-8"))?;
        for inside in embedded(&text) {
            let p = from_folder(&path, &inside).ok_or_else(|| format!("{path} embeds {inside}, outside theta/"))?;
            // (A name in a comment or a test's text may be no file.)
            if !NOT_LABELS.iter().any(|n| n.0 == p) && root.join(&p).is_file() {
                todo.push(p);
            }
        }
        // The crates the generator's files name; their own are read from their manifests.
        // windows: made here with '/', on every system
        if path.starts_with("crates/theta-api/") {
            for c in named_crates(&text) {
                add_crate(root, &c, &mut crates, &mut todo)?;
            }
        }
    }
    let mut text = String::new();
    for f in &files {
        let bytes = std::fs::read(root.join(f)).map_err(|e| format!("{f}: {e}"))?;
        text += &format!("{f} {}\n", hex(&unix_lines(bytes)));
    }
    let mut features = features.to_vec();
    features.sort();
    text += &format!("features {}\n", features.join(" "));
    Ok((hex(text.as_bytes())[..40].to_string(), files.into_iter().collect()))
}

fn add_crate(root: &Path, name: &str, crates: &mut BTreeSet<String>, todo: &mut Vec<String>) -> Result<(), String> {
    let dir = format!("crates/{name}");
    if name == "theta-api" || !root.join(&dir).is_dir() || !crates.insert(name.to_string()) {
        return Ok(());
    }
    let manifest = format!("{dir}/Cargo.toml");
    let text = std::fs::read_to_string(root.join(&manifest)).map_err(|e| format!("{manifest}: {e}"))?;
    todo.extend([format!("{dir}/src"), manifest]);
    if root.join(&dir).join("build.rs").is_file() {
        todo.push(format!("{dir}/build.rs"));
    }
    for c in path_dependencies(&text) {
        add_crate(root, &c, crates, todo)?;
    }
    Ok(())
}

/// The theta crates of a manifest's `[dependencies]`, `[build-dependencies]` and `[target.*.dependencies]`.
fn path_dependencies(manifest: &str) -> Vec<String> {
    let mut on = false;
    let mut out = Vec::new();
    for l in manifest.lines().map(str::trim) {
        if let Some(section) = l.strip_prefix('[') {
            on = section.contains("dependencies") && !section.contains("dev-dependencies");
        }
        let name = l.trim_start_matches('[').split(['=', '.', ' ', ']']).next().unwrap_or("");
        if on && name.starts_with("theta-") {
            out.push(name.to_string());
        }
    }
    out
}

/// The theta crates a source names (`theta_postflop::...`).
fn named_crates(text: &str) -> BTreeSet<String> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    text.split(|c: char| !word(c)).filter(|w| w.starts_with("theta_")).map(|w| w.replace('_', "-")).collect()
}

/// The files a source embeds by a plain name.
fn embedded(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for call in ["include_str!(\"", "include_bytes!(\""] {
        out.extend(text.split(call).skip(1).filter_map(|t| t.split_once('"')).map(|(name, _)| name.to_string()));
    }
    out
}

/// `inside`, as named by the file `path`, from theta/ (None: outside it).
fn from_folder(path: &str, inside: &str) -> Option<String> {
    let mut at: Vec<&str> = path.split('/').collect();
    at.pop();
    for part in inside.split('/') {
        match part {
            "." => {}
            ".." => drop(at.pop()?),
            x => at.push(x),
        }
    }
    Some(at.join("/"))
}

/// Text with CR LF read as LF (a checkout on Windows); a file with a zero byte is not text and stays as it is.
fn unix_lines(bytes: Vec<u8>) -> Vec<u8> {
    if bytes.contains(&0) {
        return bytes;
    }
    let mut out = Vec::with_capacity(bytes.len());
    for (i, &b) in bytes.iter().enumerate() {
        if !(b == b'\r' && bytes.get(i + 1) == Some(&b'\n')) {
            out.push(b);
        }
    }
    out
}

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// theta/, from the folder of the theta-api crate.
pub fn theta_folder(theta_api: &str) -> PathBuf {
    let mut p = PathBuf::from(theta_api);
    p.pop();
    p.pop();
    p
}
