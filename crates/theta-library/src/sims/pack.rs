//! Reference packs, read in place from the user's folders (never copied into theta): what the
//! Library lists of them and the ranges they give.
//!
//! Two formats, both one file per solver run, hands in chart order (AA AKs .. 22, [`grid_classes`]):
//!
//! - **Range Library pack**: `{src, depth, model, ante, anteEach, anteBB, note, nodes, seats?}`,
//!   `nodes: [[line, seat, [[code, freq, allin, size], ..], [enc, ..], reach]]`, the actions most
//!   aggressive first, `enc` one character per hand and action (the index in `0-9A-Za-z` times 2 %,
//!   2 % steps; the fold is not stored: 100 % less the rest), `reach` the same encoding of how much
//!   of each hand gets there. 8-max (or `seats` for a live table).
//! - **kk/1 tree** (saved GTO Wizard and Octopi preflop trees): `{meta, nodes}`, `meta` with `n`,
//!   `stacks`, `bbAnte` / `ante` + `anteType`, `icm`, `model`, `source`, `date`, `order` (the hand
//!   order); `nodes` keyed by name, each `{line, actor, actions: [{code, size, allin, freq}], f:
//!   [[169 % per action]], reach?: [169 shares]}`. Postflop and skipped nodes are left out.
//!
//! Every pack becomes entries: one per 2-way decision of its tree (first in, vs a limp, vs an
//! open, vs 3-, 4- and 5-bets; multiway lines are left out), read-only, source labelled.

use super::line::{self, Kind};
use super::{grid_classes, Ante, AnteKind, Entry, Format, Grid, GridAction, Source, Stage, State};
use serde_json::Value;
use theta_preflop::positions::Position;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// One decision of a pack.
#[derive(Clone, Debug)]
pub struct PackNode {
    pub line: String,
    pub seat: usize,
    pub grid: Arc<Grid>,
    /// How much of each hand (chart order, 0..1) arrives at the decision, when the pack has it.
    pub reach: Option<Vec<f32>>,
}

/// A reference pack read from a file.
#[derive(Clone, Debug)]
pub struct Pack {
    pub path: PathBuf,
    pub source: Source,
    /// The solver behind it ("GTOW", "Octopi", "GTOWLib"..).
    pub origin: String,
    pub players: usize,
    pub depth: f64,
    pub format: Format,
    pub stage: Option<Stage>,
    pub ante: Ante,
    pub date: String,
    pub nodes: Vec<PackNode>,
    index: HashMap<String, usize>,
}

fn decode(enc: &str) -> Result<Vec<f32>, String> {
    if enc.len() != 169 {
        return Err(format!("an encoded row of {} hands, not 169", enc.len()));
    }
    enc.bytes()
        .map(|b| {
            ALPHABET
                .iter()
                .position(|&a| a == b)
                .map(|i| (i as f32 * 2.0 / 100.0).min(1.0))
                .ok_or(format!("bad character {:?}", b as char))
        })
        .collect()
}

/// The fold row: what the other actions leave.
fn residual(rows: &[Option<Vec<f32>>]) -> Vec<f32> {
    (0..169)
        .map(|k| (1.0 - rows.iter().flatten().map(|r| r[k]).sum::<f32>()).clamp(0.0, 1.0))
        .collect()
}

fn depth_from_name(path: &Path) -> Option<f64> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let i = name.find("bb")?;
    let digits: String = name[..i]
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse::<f64>().ok().filter(|d| *d > 0.0)
}

fn check_order(meta: &Value, path: &Path) -> Result<(), String> {
    if let Some(order) = meta["order"].as_array() {
        let ours = grid_classes();
        if order.len() != 169
            || order
                .iter()
                .zip(&ours)
                .any(|(a, b)| a.as_str() != Some(b.as_str()))
        {
            return Err(format!(
                "{}: the hands are not in chart order",
                path.display()
            ));
        }
    }
    Ok(())
}

/// A pack's `model` that names a cash game, by the whole word.
fn is_cash(model: &str) -> bool {
    model.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "cash" || w == "cashgame")
}

impl Pack {
    /// Reads a pack. `Ok(None)`: the file is JSON of another kind (a folder of packs holds other
    /// files too).
    pub fn read(path: &Path) -> Result<Option<Pack>, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let v: Value =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Pack::from_json(&v, path)
    }

    pub fn from_json(v: &Value, path: &Path) -> Result<Option<Pack>, String> {
        let pack = if v["nodes"].is_array() && v["src"].is_string() {
            Pack::range_library(v, path)?
        } else if v["nodes"].is_object() && v["meta"].is_object() {
            match Pack::kk1(v, path)? {
                Some(p) => p,
                None => return Ok(None),
            }
        } else {
            return Ok(None);
        };
        Ok(Some(pack))
    }

    fn finish(mut self) -> Pack {
        self.nodes.sort_by(|a, b| {
            a.line
                .split('-')
                .count()
                .cmp(&b.line.split('-').count())
                .then(a.line.cmp(&b.line))
        });
        self.index = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.line.clone(), i))
            .collect();
        self
    }

    fn range_library(v: &Value, path: &Path) -> Result<Pack, String> {
        let err = |what: &str| format!("{}: {what}", path.display());
        let origin = v["src"].as_str().unwrap_or("").to_string();
        let depth = v["depth"]
            .as_f64()
            .filter(|d| *d > 0.0)
            .ok_or_else(|| err("no depth"))?;
        let players = v["seats"].as_array().map_or(8, |s| s.len());
        let model = v["model"].as_str().unwrap_or("").to_ascii_lowercase();
        let (format, stage) = if model.contains("icm") {
            (Format::Icm, Some(Stage::Other))
        } else {
            (Format::ChipEv, None)
        };
        // (A cash game has none unless its pack says one.)
        let said = v["ante"].as_str().unwrap_or("");
        let ante = if said.trim().is_empty() && is_cash(&model) { Ante::NONE } else { Ante::from_text(said) };
        let source = Source::RangeLibrary;
        let mut nodes = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, n) in v["nodes"].as_array().into_iter().flatten().enumerate() {
            let bad = |what: &str| err(&format!("node {i}: {what}"));
            let line = n[0].as_str().ok_or_else(|| bad("no line"))?.to_string();
            let seat = n[1].as_u64().ok_or_else(|| bad("no seat"))? as usize;
            if seat >= players || !seen.insert(line.clone()) {
                continue;
            }
            let acts = n[2].as_array().ok_or_else(|| bad("no actions"))?;
            let encs = n[3].as_array().ok_or_else(|| bad("no hands"))?;
            let mut actions = Vec::new();
            let mut rows: Vec<Option<Vec<f32>>> = Vec::new();
            for (q, a) in acts.iter().enumerate() {
                let code = a[0]
                    .as_str()
                    .ok_or_else(|| bad("an action without a code"))?
                    .to_string();
                let fold = code == "F";
                actions.push(GridAction {
                    code,
                    freq: a[1].as_f64().unwrap_or(0.0),
                    allin: a[2].as_i64().unwrap_or(0) != 0,
                    size: a[3].as_f64().unwrap_or(0.0),
                });
                let enc = encs.get(q).and_then(Value::as_str).unwrap_or("");
                rows.push(if fold || enc.is_empty() {
                    None
                } else {
                    Some(decode(enc).map_err(|e| bad(&e))?)
                });
            }
            let fold = residual(&rows);
            let shares = rows
                .into_iter()
                .map(|r| r.unwrap_or_else(|| fold.clone()))
                .collect();
            let reach = n[4]
                .as_str()
                .filter(|s| s.len() == 169)
                .map(decode)
                .transpose()
                .map_err(|e| bad(&e))?;
            nodes.push(PackNode {
                line,
                seat,
                grid: Arc::new(Grid { actions, shares }.sorted()),
                reach,
            });
        }
        Ok(Pack {
            path: path.to_path_buf(),
            source,
            origin,
            players,
            depth,
            format,
            stage,
            ante,
            date: String::new(),
            nodes,
            index: HashMap::new(),
        }
        .finish())
    }

    fn kk1(v: &Value, path: &Path) -> Result<Option<Pack>, String> {
        let m = &v["meta"];
        let err = |what: &str| format!("{}: {what}", path.display());
        check_order(m, path)?;
        let origin_text = m["source"]
            .as_str()
            .or(m["solver"].as_str())
            .unwrap_or("")
            .to_string();
        let lower = origin_text.to_ascii_lowercase();
        let source = if lower.contains("octopi") {
            Source::OctopiPack
        } else if lower.contains("gtow")
            || lower.contains("wizard")
            || path.to_string_lossy().to_ascii_lowercase().contains("gtow")
        {
            Source::GtowPack
        } else {
            return Ok(None);
        };
        let players = m["n"].as_u64().unwrap_or(8) as usize;
        let stacks: Vec<f64> = m["stacks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_f64)
            .collect();
        let depth = depth_from_name(path)
            .or_else(|| stacks.iter().cloned().reduce(f64::max))
            .ok_or_else(|| err("no depth"))?;
        let model = m["model"]
            .as_str()
            .or(m["type"].as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let (format, stage) = if m["icm"].as_bool() == Some(true) || model.contains("icm") {
            (Format::Icm, Some(Stage::Other))
        } else if is_cash(&model) {
            (Format::Cash, None)
        } else {
            (Format::ChipEv, None)
        };
        let ante_type = m["anteType"].as_str().unwrap_or("").to_ascii_uppercase();
        let on_top = m["anteOnTop"]
            .as_bool()
            .unwrap_or(source == Source::OctopiPack);
        let [each, of_bb] = ["ante", "bbAnte"].map(|k| m[k].as_f64());
        let ante = |kind, bb| Ante { kind, bb, on_top };
        let ante = match (each.filter(|x| *x > 0.0), of_bb.filter(|x| *x > 0.0)) {
            (Some(x), _) if ante_type == "REGULAR" => ante(AnteKind::Each, x),
            (_, Some(x)) => ante(AnteKind::BigBlind, x),
            (Some(x), None) if ante_type.starts_with("BB_ANTE") => ante(AnteKind::BigBlind, x),
            // (An ante, and not whose; or no word of one.)
            (Some(x), None) => ante(AnteKind::NotStated, x),
            (None, None) if each.is_none() && of_bb.is_none() && format != Format::Cash => ante(AnteKind::NotStated, 0.0),
            (None, None) => Ante::NONE,
        };
        let mut nodes = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (name, g) in v["nodes"].as_object().into_iter().flatten() {
            let preflop = g["street"].as_str().is_none_or(|s| s == "preflop");
            if g["post"].as_bool() == Some(true)
                || g["skipped"].as_bool() == Some(true)
                || !preflop
                || !g["actions"].is_array()
            {
                continue;
            }
            let bad = |what: &str| err(&format!("node {name:?}: {what}"));
            let line = g["line"].as_str().unwrap_or("").to_string();
            let Some(seat) = g["actor"].as_str().and_then(|a| Position::at_table(a, players)).map(|p| p as usize + players - 9) else {
                continue;
            };
            if !seen.insert(line.clone()) {
                continue;
            }
            let mut actions = Vec::new();
            let mut rows: Vec<Option<Vec<f32>>> = Vec::new();
            for (q, a) in g["actions"].as_array().into_iter().flatten().enumerate() {
                let code = a["code"]
                    .as_str()
                    .ok_or_else(|| bad("an action without a code"))?
                    .to_string();
                actions.push(GridAction {
                    code,
                    freq: a["freq"].as_f64().unwrap_or(0.0),
                    allin: a["allin"].as_bool().unwrap_or(false),
                    size: a["size"].as_f64().unwrap_or(0.0),
                });
                let row = g["f"]
                    .get(q)
                    .and_then(Value::as_array)
                    .filter(|r| r.len() == 169);
                rows.push(row.map(|r| {
                    r.iter()
                        .map(|x| (x.as_f64().unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32)
                        .collect()
                }));
            }
            if actions.is_empty() {
                continue;
            }
            // A missing row (usually the fold) is what the others leave.
            let missing = rows.iter().filter(|r| r.is_none()).count();
            let fill = residual(&rows);
            let shares = rows
                .into_iter()
                .map(|r| {
                    r.unwrap_or_else(|| {
                        if missing == 1 {
                            fill.clone()
                        } else {
                            vec![0.0; 169]
                        }
                    })
                })
                .collect();
            let reach = g["reach"]
                .as_array()
                .filter(|r| r.len() == 169)
                .map(|r| r.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect());
            nodes.push(PackNode {
                line,
                seat,
                grid: Arc::new(Grid { actions, shares }.sorted()),
                reach,
            });
        }
        let origin = if source == Source::OctopiPack {
            "Octopi".to_string()
        } else {
            "GTOW".to_string()
        };
        let date = m["date"].as_str().unwrap_or("").to_string();
        Ok(Some(
            Pack {
                path: path.to_path_buf(),
                source,
                origin,
                players,
                depth,
                format,
                stage,
                ante,
                date,
                nodes,
                index: HashMap::new(),
            }
            .finish(),
        ))
    }

    /// What makes two packs the same run (an older save of it is left out of the Library):
    /// source, solver, table, depth, format and ante.
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}",
            self.source.id(),
            self.origin,
            self.players,
            self.depth,
            self.format.id(),
            self.ante.text()
        )
    }

    pub fn node(&self, line: &str) -> Option<&PackNode> {
        self.index.get(line).map(|&i| &self.nodes[i])
    }

    /// "GTOW · 2026-12-08", "Range Library · GTOWLib".
    pub fn label(&self) -> String {
        let mut parts = vec![if self.source == Source::RangeLibrary {
            format!("{} · {}", self.source.label(), self.origin)
        } else {
            self.source.label().to_string()
        }];
        if !self.date.is_empty() {
            parts.push(self.date.clone());
        }
        parts.join(" · ")
    }

    /// The betting tree in words, from the sizes the pack uses: "Open 2bb · 3-bet 5bb, 6bb · all-in".
    pub fn tree_text(&self) -> String {
        let mut by_kind: Vec<(Kind, Vec<f64>)> = vec![
            (Kind::Open, vec![]),
            (Kind::VsOpen, vec![]),
            (Kind::Vs3bet, vec![]),
        ];
        let mut jam = false;
        for n in &self.nodes {
            let Ok(acts) = line::parse(&n.line) else {
                continue;
            };
            let Ok(name) = line::name(&acts, self.players, self.depth, n.seat) else {
                continue;
            };
            for a in &n.grid.actions {
                if a.allin {
                    jam = true;
                } else if a.code.starts_with('R') {
                    if let Some((_, sizes)) = by_kind.iter_mut().find(|(k, _)| *k == name.kind) {
                        if !sizes.iter().any(|s| (s - a.size).abs() < 1e-6) {
                            sizes.push(a.size);
                        }
                    }
                }
            }
        }
        let mut parts = Vec::new();
        for (kind, mut sizes) in by_kind {
            if sizes.is_empty() {
                continue;
            }
            sizes.sort_by(|a, b| a.total_cmp(b));
            sizes.truncate(3);
            let word = match kind {
                Kind::Open => "Open",
                Kind::VsOpen => "3-bet",
                _ => "4-bet",
            };
            parts.push(format!(
                "{word} {}",
                sizes
                    .iter()
                    .map(|s| format!("{}bb", super::num_text(*s)))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if jam {
            parts.push("all-in".into());
        }
        parts.join(" · ")
    }

    /// The Library's entries of the pack: its 2-way decisions. Their ids name the pack by its file
    /// name; [`super::store::Catalog`] renames them by the path inside the reference folder.
    pub fn entries(&self) -> Vec<Entry> {
        let tree = self.tree_text();
        let pack = self.label();
        let bytes = std::fs::metadata(&self.path).ok().map(|m| m.len());
        let mut out = Vec::new();
        for n in &self.nodes {
            let Ok(acts) = line::parse(&n.line) else {
                continue;
            };
            let Ok(name) = line::name(&acts, self.players, self.depth, n.seat) else {
                continue;
            };
            if name.kind == Kind::Multiway {
                continue;
            }
            out.push(Entry {
                id: ref_id(&file_name(&self.path), &n.line),
                title: name.title,
                sub: name.sub,
                hero: name.hero,
                villain: name.villain,
                kind: name.kind,
                line: n.line.clone(),
                format: self.format,
                stage: self.stage,
                players: self.players,
                depth: self.depth,
                source: self.source,
                pack: pack.clone(),
                exploitability_pct: None,
                ante: self.ante,
                tree: tree.clone(),
                version: if self.date.is_empty() {
                    "—".into()
                } else {
                    self.date.clone()
                },
                state: State::Local,
                bytes,
                path: self.path.display().to_string(),
                grid: Some(n.grid.clone()),
            });
        }
        out
    }

    /// A seat's range at the end of `line` (chart order, 0..1): the product, over the seat's
    /// decisions on the line, of how much of each hand took the action played. `None` when a
    /// decision of the line is not in the pack.
    pub fn range(&self, seat: usize, line_text: &str) -> Option<Vec<f32>> {
        let tokens: Vec<&str> = line_text.split('-').filter(|t| !t.is_empty()).collect();
        let acts = line::parse(line_text).ok()?;
        let walk = line::walk(&acts, self.players, self.depth).ok()?;
        let mut out = vec![1.0f32; 169];
        for (i, &(s, _)) in walk.steps.iter().enumerate() {
            if s != seat {
                continue;
            }
            let node = self.node(&tokens[..i].join("-"))?;
            let q = node.grid.actions.iter().position(|a| a.code == tokens[i])?;
            for (o, x) in out.iter_mut().zip(&node.grid.shares[q]) {
                *o *= x;
            }
        }
        Some(out)
    }
}

/// The JSON files of a folder and its subfolders (three deep) that may be packs; names starting
/// with `.` or `_` are skipped. A folder that cannot be read is listed in the problems.
/// The id of a reference spot: `ref:<pack>#<line>`, `pack` the pack's path inside its reference
/// folder with `/` between folders (never an absolute path or the OS separator), so the same pack
/// has the same id on every OS and wherever the folder lives (favourites keep working).
pub fn ref_id(pack: &str, line: &str) -> String {
    format!("ref:{}#{}", pack.replace('\\', "/"), line)
}

/// A reference-spot id with `\` read as `/` (ids made on, or typed on, Windows).
pub fn normalise_id(id: &str) -> String {
    match id.strip_prefix("ref:") {
        Some(rest) => match rest.rfind('#') {
            Some(i) => ref_id(&rest[..i], &rest[i + 1..]),
            None => format!("ref:{}", rest.replace('\\', "/")),
        },
        None => id.to_string(),
    }
}

/// `file`'s path inside the reference folder `root`, folders joined by `/`; a file outside
/// `root` (or `root` the file itself): its file name.
pub fn rel_name(root: &Path, file: &Path) -> String {
    match file.strip_prefix(root) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        _ => file_name(file),
    }
}

fn file_name(file: &Path) -> String {
    // A Windows path read on another OS is one component: split on `\` too.
    let s = file.to_string_lossy();
    s.rsplit(['/', '\\']).next().unwrap_or_default().to_string()
}

pub fn list_files(dir: &Path) -> (Vec<PathBuf>, Vec<(PathBuf, String)>) {
    let mut problems = Vec::new();
    let mut files = Vec::new();
    fn walk(
        dir: &Path,
        depth: usize,
        files: &mut Vec<PathBuf>,
        problems: &mut Vec<(PathBuf, String)>,
    ) {
        let list = match std::fs::read_dir(dir) {
            Ok(l) => l,
            Err(e) => {
                problems.push((dir.to_path_buf(), e.to_string()));
                return;
            }
        };
        let mut entries: Vec<_> = list.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            if name.starts_with('.') || name.starts_with('_') {
                continue;
            }
            if p.is_dir() {
                if depth < 3 {
                    walk(&p, depth + 1, files, problems);
                }
            } else if name.ends_with(".json") {
                files.push(p);
            }
        }
    }
    walk(dir, 0, &mut files, &mut problems);
    (files, problems)
}

/// Every pack in a folder ([`list_files`]); files that are not packs are skipped, a pack that
/// cannot be read is listed in the problems.
pub fn read_folder(dir: &Path) -> (Vec<Pack>, Vec<(PathBuf, String)>) {
    let mut packs = Vec::new();
    let (files, mut problems) = list_files(dir);
    for f in files {
        match Pack::read(&f) {
            Ok(Some(p)) => packs.push(p),
            Ok(None) => {}
            Err(e) => problems.push((f, e)),
        }
    }
    (packs, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_ids_do_not_depend_on_the_path_separator() {
        // Runs on every OS: a Windows path is just text on macOS/Linux, and `\` is read as `/`.
        assert_eq!(
            ref_id(r"mtt\8max\pack_20.json", "R2"),
            "ref:mtt/8max/pack_20.json#R2"
        );
        assert_eq!(
            normalise_id(r"ref:mtt\8max\pack_20.json#R2"),
            "ref:mtt/8max/pack_20.json#R2"
        );
        assert_eq!(
            normalise_id(r"ref:C:\Temp\x/pack_20.json#F-R2"),
            "ref:C:/Temp/x/pack_20.json#F-R2"
        );
        assert_eq!(
            normalise_id("ref:pack_20.json#"),
            "ref:pack_20.json#",
            "the root line is empty"
        );
        assert_eq!(
            normalise_id(r"theta:a\b"),
            r"theta:a\b",
            "only reference ids"
        );
        assert_eq!(
            file_name(Path::new(r"C:\Users\x\Temp\pack_20.json")),
            "pack_20.json"
        );
        assert_eq!(file_name(Path::new("/refs/x/pack_20.json")), "pack_20.json");
        let root = Path::new("folder").join("refs");
        assert_eq!(
            rel_name(&root, &root.join("mtt").join("8max").join("pack_20.json")),
            "mtt/8max/pack_20.json"
        );
        assert_eq!(
            rel_name(&root.join("pack_20.json"), &root.join("pack_20.json")),
            "pack_20.json",
            "a file given itself"
        );
        assert_eq!(
            rel_name(Path::new("/elsewhere"), &root.join("pack_20.json")),
            "pack_20.json"
        );
    }

    #[test]
    fn decodes_two_percent_steps() {
        let mut enc = "0".repeat(167);
        enc.push_str("Pp");
        let row = decode(&enc).unwrap();
        assert_eq!(row[0], 0.0);
        assert!((row[167] - 0.5).abs() < 1e-6, "P is 25 x 2 %");
        assert_eq!(row[168], 1.0, "above 100 % is capped");
        assert!(decode("0").is_err());
        assert!(decode(&"!".repeat(169)).is_err());
    }

    #[test]
    fn depth_from_file_names() {
        assert_eq!(
            depth_from_name(Path::new("/x/full_8max_25bb_2026-12-08.json")),
            Some(25.0)
        );
        assert_eq!(
            depth_from_name(Path::new("/x/octopi_cev_8max_40bb.json")),
            Some(40.0)
        );
        assert_eq!(depth_from_name(Path::new("/x/pack.json")), None);
    }

    #[test]
    fn ante_texts_of_the_range_library() {
        let a = Ante::from_text("1bb BB ante, from the stack");
        assert_eq!(
            a,
            Ante {
                kind: AnteKind::BigBlind,
                bb: 1.0,
                on_top: false
            }
        );
        assert_eq!(a.text(), "BB ante 1bb · from stack");
        let a = Ante::from_text("0.125bb ante from each player, on top of the stack");
        assert_eq!(
            a,
            Ante {
                kind: AnteKind::Each,
                bb: 0.125,
                on_top: true
            }
        );
        assert_eq!(a.text(), "0.125bb each · on top");
        assert_eq!(Ante::from_text("no ante").text(), "No ante");
        // What a text does not say.
        for text in ["none", "None", "without ante", "0bb"] {
            assert_eq!(Ante::from_text(text), Ante::NONE, "{text}");
        }
        for text in ["1 bb BB ante", "BB ante 1 bb", "1bb big blind ante", "BB ante, 1bb"] {
            let a = Ante::from_text(text);
            assert_eq!((a.kind, a.bb), (AnteKind::BigBlind, 1.0), "{text}");
        }
        assert!(is_cash("cash game") && is_cash("chip ev, cash") && !is_cash("cashless") && !is_cash("chipev"));
        for (text, bb) in [("", 0.0), ("antes", 0.0), ("1 bb ante", 1.0), ("0.125 bb ante", 0.125), ("1 big blind ante", 1.0), ("1bb ante", 1.0), ("0.125bb ante, from the stack", 0.125)] {
            let a = Ante::from_text(text);
            assert_eq!((a.kind, a.bb), (AnteKind::NotStated, bb), "{text}");
            assert!(a.text().contains("not stated"), "{}", a.text());
        }
    }
}
