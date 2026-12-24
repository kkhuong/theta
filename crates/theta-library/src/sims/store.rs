//! Theta's own library folder and everything the Library lists at once.
//!
//! The folder: `index.json` (`{"format": "theta-library/1", "name", "entries": [..]}`), the solved
//! files beside it, and `favourites.json` (`{"format": "theta-library-favourites/1", "ids": [..]}`,
//! the favourites of every source, reference entries included: the reference folders are never
//! written). An index entry:
//!
//! ```json
//! {"id": "chipev-8max-25bb-btn-vs-bb", "file": "chipev_8max_25bb.theta", "format": "chipev",
//!  "stage": null, "players": 8, "depth": 25, "line": "F-F-F-F-F-R2-F",
//!  "exploitability_pct": 0.04, "ante": {"type": "bb", "bb": 1, "on_top": false},
//!  "tree": "Open 2bb · 3-bet 5bb · all-in", "version": "theta 0.8", "state": "included",
//!  "bytes": 1234, "grid": {"actions": [{"code": "R25", "freq": 13.7, "allin": true, "size": 25,
//!  "shares": [169 numbers]}, ..]}}
//! ```
//!
//! The title, the line in words and the seats come from the line. `state` is `included` (ships
//! with theta) or `downloaded`; an entry whose file is missing is listed as `remote`.

use super::line;
use super::pack::{self, Pack};
use super::{Ante, Entry, Format, Grid, Source, Stage, State};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const INDEX: &str = "index.json";
pub const FAVOURITES: &str = "favourites.json";
pub const INDEX_FORMAT: &str = "theta-library/1";
const FAVOURITES_FORMAT: &str = "theta-library-favourites/1";

/// Reads one index entry; `dir` is the library folder.
pub fn entry_of(record: &Value, dir: &Path) -> Result<Entry, String> {
    let id = record["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("an entry without an id")?;
    let bad = |what: String| format!("entry {id}: {what}");
    let format = record["format"]
        .as_str()
        .and_then(Format::from_id)
        .ok_or_else(|| bad("format: cash, chipev, icm or bounty".into()))?;
    let stage = match record["stage"].as_str() {
        None => format.staged().then_some(Stage::Other),
        Some(s) => Some(Stage::from_id(s).ok_or_else(|| bad(format!("stage {s:?}")))?),
    };
    let players = record["players"]
        .as_u64()
        .filter(|n| (2..=10).contains(n))
        .ok_or_else(|| bad("players: 2 to 10".into()))? as usize;
    let depth = record["depth"]
        .as_f64()
        .filter(|d| *d > 0.0)
        .ok_or_else(|| bad("depth: above 0".into()))?;
    let line_text = record["line"].as_str().unwrap_or("").to_string();
    let acts = line::parse(&line_text).map_err(&bad)?;
    let walk = line::walk(&acts, players, depth).map_err(&bad)?;
    let hero = walk
        .to_act
        .ok_or_else(|| bad("nobody acts after the line".into()))?;
    let name = line::name(&acts, players, depth, hero).map_err(&bad)?;
    let file = record["file"].as_str().unwrap_or("");
    let path = if file.is_empty() {
        PathBuf::new()
    } else {
        dir.join(file)
    };
    let on_disk = !file.is_empty() && path.is_file();
    let state = match record["state"].as_str().and_then(State::from_id) {
        _ if !on_disk => State::Remote,
        Some(State::Included) => State::Included,
        _ => State::Downloaded,
    };
    let bytes = record["bytes"]
        .as_u64()
        .or_else(|| std::fs::metadata(&path).ok().map(|m| m.len()));
    Ok(Entry {
        id: format!("theta:{id}"),
        title: record["title"]
            .as_str()
            .map(str::to_string)
            .unwrap_or(name.title),
        sub: record["sub"]
            .as_str()
            .map(str::to_string)
            .unwrap_or(name.sub),
        hero: name.hero,
        villain: name.villain,
        kind: name.kind,
        line: line_text,
        format,
        stage,
        players,
        depth,
        source: Source::Theta,
        pack: record["pack"]
            .as_str()
            .unwrap_or("Theta library")
            .to_string(),
        exploitability_pct: record["exploitability_pct"].as_f64(),
        ante: Ante::from_json(&record["ante"]).map_err(&bad)?,
        tree: record["tree"].as_str().unwrap_or("").to_string(),
        version: record["version"].as_str().unwrap_or("").to_string(),
        state,
        bytes,
        path: path.display().to_string(),
        grid: if record["grid"].is_object() {
            Some(Arc::new(Grid::from_json(&record["grid"]).map_err(&bad)?))
        } else {
            None
        },
    })
}

/// The entries of a library folder's index; a folder without one has none. Entries that cannot be
/// read are listed in the problems.
pub fn read_index(dir: &Path) -> Result<(Vec<Entry>, Vec<String>), String> {
    let file = dir.join(INDEX);
    if !file.is_file() {
        return Ok((Vec::new(), Vec::new()));
    }
    let v = read_json(&file)?;
    if v["format"].as_str() != Some(INDEX_FORMAT) {
        return Err(format!(
            "{}: not a theta library index ({INDEX_FORMAT})",
            file.display()
        ));
    }
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for r in v["entries"].as_array().into_iter().flatten() {
        match entry_of(r, dir) {
            Ok(e) => entries.push(e),
            Err(e) => problems.push(e),
        }
    }
    Ok((entries, problems))
}

fn read_json(file: &Path) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))
}

fn write_json(file: &Path, v: &Value) -> Result<(), String> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = file.with_extension("json.tmp");
    std::fs::write(
        &tmp,
        serde_json::to_string_pretty(v).map_err(|e| e.to_string())? + "\n",
    )
    .map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, file).map_err(|e| format!("{}: {e}", file.display()))
}

/// Adds an entry to a library folder's index, or replaces the entry of the same id. The record is
/// checked first (as [`read_index`] reads it).
pub fn upsert(dir: &Path, record: &Value) -> Result<(), String> {
    entry_of(record, dir)?;
    let file = dir.join(INDEX);
    let mut v = if file.is_file() {
        read_json(&file)?
    } else {
        json!({"format": INDEX_FORMAT, "name": "Theta library", "entries": []})
    };
    let list = v["entries"]
        .as_array_mut()
        .ok_or("the index has no entries list")?;
    let id = record["id"].as_str().unwrap_or("");
    match list.iter_mut().find(|r| r["id"].as_str() == Some(id)) {
        Some(old) => *old = record.clone(),
        None => list.push(record.clone()),
    }
    write_json(&file, &v)
}

/// The favourites of a library folder (ids of any source).
pub fn favourites(dir: &Path) -> Vec<String> {
    read_json(&dir.join(FAVOURITES))
        .ok()
        .and_then(|v| {
            v["ids"].as_array().map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
        })
        .unwrap_or_default()
}

/// Marks or unmarks a favourite; returns the favourites.
pub fn set_favourite(dir: &Path, id: &str, on: bool) -> Result<Vec<String>, String> {
    let id = &pack::normalise_id(id);
    let mut ids = favourites(dir);
    ids.retain(|x| pack::normalise_id(x) != *id);
    if on {
        ids.insert(0, id.to_string());
    }
    write_json(
        &dir.join(FAVOURITES),
        &json!({"format": FAVOURITES_FORMAT, "ids": ids}),
    )?;
    Ok(ids)
}

/// A pack read from a file with its entries (what a cache keeps of a file).
pub type ReadPack = (Arc<Pack>, Arc<Vec<Entry>>);

/// Reads a pack file and lists its entries; `Ok(None)`: not a pack.
pub fn read_pack(path: &Path) -> Result<Option<ReadPack>, String> {
    Ok(Pack::read(path)?.map(|p| {
        let entries = p.entries();
        (Arc::new(p), Arc::new(entries))
    }))
}

/// Everything the Library lists: Theta's folder and the reference folders.
pub struct Catalog {
    pub entries: Vec<Entry>,
    pub packs: Vec<Arc<Pack>>,
    pub favourites: Vec<String>,
    /// (file or folder, what is wrong)
    pub problems: Vec<(String, String)>,
}

impl Catalog {
    /// Reads Theta's library folder (if any) and every reference folder or pack file.
    pub fn load(library: Option<&Path>, reference: &[PathBuf]) -> Catalog {
        Catalog::load_with(library, reference, &mut read_pack)
    }

    /// As [`Catalog::load`], with the packs read by `read` (a cache). Of several saves of the same
    /// run ([`Pack::key`]) only the newest is listed.
    pub fn load_with(
        library: Option<&Path>,
        reference: &[PathBuf],
        read: &mut dyn FnMut(&Path) -> Result<Option<ReadPack>, String>,
    ) -> Catalog {
        let mut entries = Vec::new();
        let mut problems = Vec::new();
        let mut favourites = Vec::new();
        if let Some(dir) = library {
            match read_index(dir) {
                Ok((list, bad)) => {
                    entries.extend(list);
                    problems.extend(
                        bad.into_iter()
                            .map(|e| (dir.join(INDEX).display().to_string(), e)),
                    );
                }
                Err(e) => problems.push((dir.display().to_string(), e)),
            }
            favourites = self::favourites(dir)
                .iter()
                .map(|f| pack::normalise_id(f))
                .collect();
        }
        // (pack, its entries, its name in the ids: the path inside its reference folder)
        let mut read_packs: Vec<(Arc<Pack>, Arc<Vec<Entry>>, String)> = Vec::new();
        for r in reference {
            let (files, bad) = if r.is_file() {
                (vec![r.clone()], Vec::new())
            } else {
                pack::list_files(r)
            };
            problems.extend(bad.into_iter().map(|(p, e)| (p.display().to_string(), e)));
            for f in files {
                match read(&f) {
                    Ok(Some((p, list))) => read_packs.push((p, list, pack::rel_name(r, &f))),
                    Ok(None) if r.is_file() => problems.push((
                        f.display().to_string(),
                        "not a Range Library pack or a kk/1 tree".into(),
                    )),
                    Ok(None) => {}
                    Err(e) => problems.push((f.display().to_string(), e)),
                }
            }
        }
        // The newest save of each run: by date, then file name (dates in names sort).
        read_packs.sort_by(|(a, ..), (b, ..)| {
            a.key()
                .cmp(&b.key())
                .then(b.date.cmp(&a.date))
                .then(b.path.cmp(&a.path))
        });
        read_packs.dedup_by(|(a, ..), (b, ..)| a.key() == b.key());
        let mut packs = Vec::new();
        let mut names = std::collections::HashSet::new();
        for (p, list, name) in read_packs {
            // Two reference folders with a pack at the same place: the second keeps its full path.
            let name = if names.insert(name.clone()) {
                name
            } else {
                p.path.to_string_lossy().replace('\\', "/")
            };
            entries.extend(list.iter().map(|e| Entry {
                id: pack::ref_id(&name, &e.line),
                ..e.clone()
            }));
            packs.push(p);
        }
        Catalog {
            entries,
            packs,
            favourites,
            problems,
        }
    }

    /// The entry with the id; a reference id is read with `\\` as `/`, and may also name its pack
    /// by the pack's absolute path (ids saved before they were made relative).
    pub fn find(&self, id: &str) -> Option<&Entry> {
        let id = pack::normalise_id(id);
        self.entries.iter().find(|e| e.id == id).or_else(|| {
            if !id.starts_with("ref:") {
                return None;
            }
            self.entries
                .iter()
                .find(|e| e.source.reference() && pack::ref_id(&e.path, &e.line) == id)
        })
    }

    pub fn is_favourite(&self, id: &str) -> bool {
        let id = pack::normalise_id(id);
        self.favourites.iter().any(|f| *f == id)
    }

    /// The pack a reference entry comes from.
    pub fn pack_of(&self, e: &Entry) -> Option<&Pack> {
        if !e.source.reference() {
            return None;
        }
        self.packs
            .iter()
            .find(|p| p.path.display().to_string() == e.path)
            .map(|p| p.as_ref())
    }
}
