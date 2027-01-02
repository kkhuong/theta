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
use super::{Ante, Entry, Format, Grid, GridRow, Source, Stage, State};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};

pub const INDEX: &str = "index.json";
pub const FAVOURITES: &str = "favourites.json";
pub const INDEX_FORMAT: &str = "theta-library/1";
const FAVOURITES_FORMAT: &str = "theta-library-favourites/1";

/// An index entry as it is written. What it leaves out is said or worked out in its place ([`entry_of`]).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    format: Format,
    stage: Option<Stage>,
    players: usize,
    depth: f64,
    #[serde(default)]
    line: String,
    #[serde(default)]
    file: String,
    state: Option<State>,
    bytes: Option<u64>,
    title: Option<String>,
    sub: Option<String>,
    pack: Option<String>,
    exploitability_pct: Option<f64>,
    ante: Option<Ante>,
    #[serde(default)]
    tree: String,
    #[serde(default)]
    version: String,
    grid: Option<Rows>,
}

/// (Beside the actions a grid may name its classes, which are always the same.)
#[derive(Deserialize)]
struct Rows {
    actions: Vec<GridRow>,
}

#[derive(Serialize, Deserialize)]
struct Index {
    format: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// Each one is read by itself ([`Record`]): a bad one is a problem of its own.
    entries: Vec<Value>,
    /// Names nobody here knows: told, and written back as they are.
    #[serde(flatten)]
    others: serde_json::Map<String, Value>,
}

/// The favourites of a library folder, ids of any source, and what of their file could not be read.
#[derive(Default)]
pub struct Favourites {
    pub ids: Vec<String>,
    pub problem: Option<String>,
    /// The file as a whole says nothing: it is put aside before another one is written.
    unreadable: bool,
}

/// Their file.
#[derive(Serialize, Deserialize)]
struct FavouritesFile<Id> {
    #[serde(default)]
    format: String,
    ids: Vec<Id>,
}

/// Reads one index entry; `dir` is the library folder.
pub fn entry_of(record: &Value, dir: &Path) -> Result<Entry, Error> {
    // (Which one is wrong, where it says that.)
    let named = record.get("id").and_then(Value::as_str).unwrap_or("without an id");
    let record: Record = theta_runtime::words::part(record).context(format_args!("entry {named}"))?;
    let id = record.id;
    if id.is_empty() {
        return Err(err!("an entry without an id"));
    }
    let (players, depth) = (record.players, record.depth);
    if !(2..=10).contains(&players) {
        return Err(err!("players: 2 to 10").context(format_args!("entry {id}")));
    }
    if depth <= 0.0 {
        return Err(err!("depth: above 0").context(format_args!("entry {id}")));
    }
    let acts = line::parse(&record.line).context(format_args!("entry {id}"))?;
    let walk = line::walk(&acts, players, depth).context(format_args!("entry {id}"))?;
    let hero = walk
        .to_act
        .ok_or_else(|| err!("nobody acts after the line"))
        .context(format_args!("entry {id}"))?;
    let name = line::name(&acts, players, depth, hero).context(format_args!("entry {id}"))?;
    let path = if record.file.is_empty() { PathBuf::new() } else { dir.join(&record.file) };
    let state = match record.state {
        _ if !path.is_file() => State::Remote,
        Some(State::Included) => State::Included,
        _ => State::Downloaded,
    };
    Ok(Entry {
        title: record.title.unwrap_or(name.title),
        sub: record.sub.unwrap_or(name.sub),
        hero: name.hero,
        villain: name.villain,
        kind: name.kind,
        line: record.line,
        format: record.format,
        stage: record.stage.or(record.format.staged().then_some(Stage::Other)),
        players,
        depth,
        source: Source::Theta,
        pack: record.pack.unwrap_or("Theta library".into()),
        exploitability_pct: record.exploitability_pct,
        ante: record.ante.unwrap_or(Ante::NOT_STATED).checked().context(format_args!("entry {id}"))?,
        tree: record.tree,
        version: record.version,
        state,
        bytes: record.bytes.or_else(|| std::fs::metadata(&path).ok().map(|m| m.len())),
        path: path.display().to_string(),
        grid: record.grid.map(|g| Grid::of(g.actions)).transpose().context(format_args!("entry {id}"))?.map(Arc::new),
        id: format!("theta:{id}"),
    })
}

/// The entries of a library folder's index; a folder without one has none. Entries that cannot be
/// read are listed in the problems.
pub fn read_index(dir: &Path) -> Result<(Vec<Entry>, Vec<String>), Error> {
    let file = dir.join(INDEX);
    if !file.is_file() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    let index = Index::read(&file)?;
    problems.extend(index.others.keys().map(|k| format!("unknown name `{k}` beside the entries: passed over")));
    for r in &index.entries {
        match entry_of(r, dir) {
            Ok(e) => entries.push(e),
            Err(e) => problems.push(e.to_string()),
        }
    }
    Ok((entries, problems))
}

impl Index {
    fn read(file: &Path) -> Result<Index, Error> {
        Index::of(file, &std::fs::read(file).context(file.display())?)
    }

    fn of(file: &Path, held: &[u8]) -> Result<Index, Error> {
        let index: Index = serde_json::from_slice(held).context(file.display())?;
        if index.format == INDEX_FORMAT { Ok(index) } else { Err(err!("{}: not a theta library index ({INDEX_FORMAT})", file.display())) }
    }
}

fn pretty(v: &impl Serialize) -> Result<Vec<u8>, Error> {
    Ok((serde_json::to_string_pretty(v)? + "\n").into_bytes())
}

/// Adds an entry to a library folder's index, or replaces the entry of the same id. The record is
/// checked first (as [`read_index`] reads it).
pub fn upsert(dir: &Path, record: &Value) -> Result<(), Error> {
    entry_of(record, dir)?;
    let file = dir.join(INDEX);
    std::fs::create_dir_all(dir).context(dir.display())?;
    theta_runtime::files::change(&file, |old| {
        let mut index = match old {
            Some(old) => Index::of(&file, old)?,
            None => Index { format: INDEX_FORMAT.into(), name: Some("Theta library".into()), entries: vec![], others: Default::default() },
        };
        match index.entries.iter_mut().find(|r| r["id"] == record["id"]) {
            Some(old) => *old = record.clone(),
            None => index.entries.push(record.clone()),
        }
        Ok((Some(pretty(&index)?), ()))
    })
}

/// The favourites of a library folder. A bad one never loses the others.
pub fn favourites(dir: &Path) -> Favourites {
    let file = dir.join(FAVOURITES);
    match std::fs::read(&file) {
        Ok(bytes) => favourites_in(&file, Some(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => favourites_in(&file, None),
        Err(e) => Favourites { ids: vec![], problem: Some(format!("the favourites cannot be read: {}: {e}", file.display())), unreadable: true },
    }
}

fn favourites_in(file: &Path, held: Option<&[u8]>) -> Favourites {
    let Some(held) = held else { return Favourites::default() };
    match serde_json::from_slice::<FavouritesFile<Value>>(held).map_err(|e| format!("{}: {e}", file.display())) {
        Ok(FavouritesFile { ids, .. }) => {
            let all = ids.len();
            let ids: Vec<String> = ids.into_iter().filter_map(|id| Some(id.as_str()?.to_string())).collect();
            let bad = all - ids.len();
            let problem = (bad > 0).then(|| format!("{}: {bad} of {all} ids are no text and are left out", file.display()));
            Favourites { ids, problem, unreadable: false }
        }
        Err(e) => Favourites { ids: vec![], problem: Some(format!("the favourites cannot be read: {e}")), unreadable: true },
    }
}


/// Marks or unmarks a favourite; returns the favourites.
pub fn set_favourite(dir: &Path, id: &str, on: bool) -> Result<Favourites, Error> {
    let id = &pack::normalise_id(id);
    let file = dir.join(FAVOURITES);
    std::fs::create_dir_all(dir).context(dir.display())?;
    theta_runtime::files::change(&file, |old| {
        let Favourites { mut ids, mut problem, unreadable } = favourites_in(&file, old);
        if let Some(old) = old.filter(|_| unreadable) {
            let aside = theta_runtime::files::put_aside(&file, old).map_err(|e| err!("{}: it cannot be read, and not be put aside ({e}): nothing was changed", file.display()))?;
            problem = problem.map(|p| format!("{p}. The file is kept as {}, and a new one is begun", aside.display()));
        }
        ids.retain(|x| pack::normalise_id(x) != *id);
        if on {
            ids.insert(0, id.to_string());
        }
        let kept = FavouritesFile { format: FAVOURITES_FORMAT.into(), ids };
        Ok((Some(pretty(&kept)?), Favourites { ids: kept.ids, problem, unreadable: false }))
    })
}

/// A pack read from a file with its entries (what a cache keeps of a file).
pub type ReadPack = (Arc<Pack>, Arc<Vec<Entry>>);

/// Reads a pack file and lists its entries; `Ok(None)`: not a pack.
pub fn read_pack(path: &Path) -> Result<Option<ReadPack>, Error> {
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
        read: &mut dyn FnMut(&Path) -> Result<Option<ReadPack>, Error>,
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
                Err(e) => problems.push((dir.display().to_string(), e.to_string())),
            }
            let read = self::favourites(dir);
            problems.extend(read.problem.map(|e| (dir.join(FAVOURITES).display().to_string(), e)));
            favourites = read.ids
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
                    Err(e) => problems.push((f.display().to_string(), e.to_string())),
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
        self.favourites.contains(&id)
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
