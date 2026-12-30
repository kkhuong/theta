//! The operations of the Sims Library (`theta_library::sims`): list and search the spots of
//! theta's library folder and the user's reference folders (`library_spots`), one spot with its
//! chart, the same spot from the other sources and how to re-solve it (`library_spot`), and a
//! favourite or the removal of a download (`library_mark`). Stateless: every call names the
//! folders (the app passes its settings), and reference folders are only read.

use crate::{parse, Operation, Output};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;
use theta_runtime::registry::{Limits, Registry};
use theta_library::sims::line::{self, Kind};
use theta_library::sims::pack::Pack;
use theta_library::sims::search::{self, parse_query, Filter};
use theta_library::sims::store::{self, Catalog};
use theta_library::sims::{grid_classes, AnteKind, Entry, Format, Source, Stage, State};
use theta_preflop::hands;
use theta_preflop::range;

pub(crate) fn operations() -> Vec<Operation> {
    vec![
        Operation {
            name: "library_spots",
            description: "The Sims Library: list and search ready-made solutions from theta's library folder and the \
                          user's reference folders (Range Library packs, saved GTO Wizard and Octopi preflop trees; \
                          read in place, read-only). A query (\"BTN vs BB 25bb ICM bubble\") is read into filters; \
                          with no exact match the near spots (other depths, stages, formats) come back. Returns the \
                          spots (source, exploitability, ante structure, tree, version, download state, file), the \
                          tree's counts by format, stage, players and depth, the sources and the favourites.",
            input_schema: spots_schema(),
        },
        Operation {
            name: "library_spot",
            description: "One spot of the Sims Library: its chart (each action's share of the 169 hands, most \
                          aggressive first), every setting, the same spot from the other sources, and how to \
                          re-solve it: a Theta spot by its file, a reference spot by the nash arguments of its game \
                          with the line's earlier decisions locked to the pack's ranges.",
            input_schema: spot_schema(),
        },
        Operation {
            name: "library_mark",
            description: "Marks or unmarks a Sims Library spot as a favourite (any source; kept in the library \
                          folder's favourites.json), or removes a downloaded Theta spot's file.",
            input_schema: mark_schema(),
        },
    ]
}

/// Runs a Library operation; `None` for any other name.
pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    Some(match name {
        "library_spots" => parse(args).and_then(spots),
        "library_spot" => parse(args).and_then(spot),
        "library_mark" => parse(args).and_then(mark),
        _ => return None,
    })
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn folders_schema() -> Value {
    json!({
        "library": {"type": "string", "description": "theta's library folder (index.json and the solved files; favourites.json is kept there). Leave out for reference sources only."},
        "reference": {
            "type": "array",
            "description": "Reference folders or pack files, read-only: Range Library packs and saved GTO Wizard / Octopi preflop trees (kk/1). Folders are read three levels deep; names starting with . or _ are skipped.",
            "items": {"type": "object", "properties": {"path": {"type": "string"}}, "required": ["path"], "additionalProperties": false}
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefFolder {
    path: String,
}

/// A pack file read before: its size and time when read, and what it gave.
type Cached = (u64, Option<std::time::SystemTime>, Option<store::ReadPack>);

/// The packs read, so that the app's every search does not parse the folders again (a long-running
/// server); a file is read again when its size or time changes. At most 400 files, idle ones go
/// after an hour.
fn pack_cache() -> &'static Registry<PathBuf, Cached> {
    static CACHE: OnceLock<&'static Registry<PathBuf, Cached>> = OnceLock::new();
    CACHE.get_or_init(|| Registry::new("library.packs", Limits { max_entries: 400, idle: Some(Duration::from_secs(3600)), ..Default::default() }).global())
}

fn read_cached(path: &Path) -> Result<Option<store::ReadPack>, String> {
    let meta = std::fs::metadata(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display())))?;
    let (len, time) = (meta.len(), meta.modified().ok());
    if let Some((l, t, read)) = pack_cache().get(path) {
        if l == len && t == time {
            return Ok(read);
        }
    }
    let read = store::read_pack(path)?;
    pack_cache().insert(path.to_path_buf(), (len, time, read.clone()), len);
    Ok(read)
}

fn catalog(library: &Option<String>, reference: &[RefFolder]) -> Catalog {
    let refs: Vec<PathBuf> = reference.iter().map(|r| PathBuf::from(&r.path)).collect();
    Catalog::load_with(library.as_deref().map(Path::new), &refs, &mut read_cached)
}

pub fn spots_schema() -> Value {
    let mut props = folders_schema();
    let more = json!({
        "query": {"type": "string", "description": "A search read into filters: seats (U9..BB), depth (25bb), format (ICM, chipEV, cash, bounty), stage (near bubble, bubble, ITM, final table), players (8-max, 6-max, HU), source (theta, GTOW, Octopi, range library), decision (open, limp, 3-bet, 4-bet); other words must be in the spot's name. The tokens read come back in tokens."},
        "format": {"type": "string", "enum": ["cash", "chipev", "icm", "bounty"]},
        "stage": {"type": "string", "enum": ["near_bubble", "bubble", "itm", "final_table", "other"]},
        "players": {"type": "integer", "minimum": 2, "maximum": 10},
        "depth": {"type": "number", "exclusiveMinimum": 0, "description": "Stack depth in big blinds."},
        "kind": {"type": "string", "enum": ["open", "vs_limp", "vs_open", "vs_3bet", "vs_4bet", "vs_5bet"]},
        "sources": {"type": "array", "items": {"type": "string", "enum": ["theta", "range_library", "gtow", "octopi"]}, "description": "Sources shown (default all). The tree's counts follow them."},
        "favourites_only": {"type": "boolean", "default": false},
        "on_disk_only": {"type": "boolean", "default": false, "description": "Only spots whose solution is on this computer (included, downloaded, reference)."},
        "limit": {"type": "integer", "minimum": 1, "default": 500, "description": "Most spots returned (count is the number found)."},
        "charts": {"type": "boolean", "default": false, "description": "Each spot with a small chart (chart: per action 169 characters, 2 % steps, the Range Library's encoding) for lists of small 13x13s."}
    });
    props.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    object(props, &[])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotsArgs {
    #[serde(default)]
    library: Option<String>,
    #[serde(default)]
    reference: Vec<RefFolder>,
    #[serde(default)]
    query: String,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    stage: Option<String>,
    #[serde(default)]
    players: Option<usize>,
    #[serde(default)]
    depth: Option<f64>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    sources: Option<Vec<String>>,
    #[serde(default)]
    favourites_only: bool,
    #[serde(default)]
    on_disk_only: bool,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    charts: bool,
}

fn default_limit() -> usize {
    500
}

fn parse_sources(list: &Option<Vec<String>>) -> Result<Vec<Source>, String> {
    list.iter().flatten().map(|s| Source::from_id(s).ok_or(format!("source {s:?}: theta, range_library, gtow or octopi"))).collect()
}

pub fn spots(a: SpotsArgs) -> Result<Output, String> {
    let c = catalog(&a.library, &a.reference);
    let sources = parse_sources(&a.sources)?;
    let base = Filter {
        format: a.format.as_deref().map(|f| Format::from_id(f).ok_or(format!("format {f:?}"))).transpose()?,
        stage: a.stage.as_deref().map(|s| Stage::from_id(s).ok_or(format!("stage {s:?}"))).transpose()?,
        players: a.players,
        depth: a.depth,
        kind: a.kind.as_deref().map(|k| Kind::from_id(k).ok_or(format!("kind {k:?}"))).transpose()?,
        sources: sources.clone(),
        favourites_only: a.favourites_only,
        on_disk_only: a.on_disk_only,
        ..Filter::default()
    };
    let (query, tokens) = parse_query(&a.query);
    let filter = base.clone().and(&query);
    let fav = |e: &Entry| c.is_favourite(&e.id);
    let mut found: Vec<&Entry> = c.entries.iter().filter(|e| filter.matches(e, fav(e))).collect();
    search::sort(&mut found);
    let count = found.len();
    found.truncate(a.limit);
    // Near spots only for a search that found nothing.
    let near: Vec<Value> = if count == 0 && !a.query.trim().is_empty() {
        search::near(&c.entries, &filter, &fav, 12)
            .into_iter()
            .map(|(group, list)| json!({"group": group, "label": search::near_label(group), "spots": list.iter().map(|e| e.to_json(fav(e), false)).collect::<Vec<_>>()}))
            .collect()
    } else {
        Vec::new()
    };
    let shown: Vec<&Entry> = c.entries.iter().filter(|e| sources.is_empty() || sources.contains(&e.source)).collect();
    let source_counts: Vec<Value> = Source::ALL
        .iter()
        .map(|s| json!({"id": s.id(), "label": s.label(), "reference": s.reference(), "count": c.entries.iter().filter(|e| e.source == *s).count()}))
        .collect();
    let state_count = |st: State| c.entries.iter().filter(|e| e.state == st).count();
    let favourites: Vec<Value> = c.favourites.iter().filter_map(|id| c.find(id)).map(|e| e.to_json(true, false)).collect();
    let mut text = format!("{count} spots of {}\n", c.entries.len());
    for e in &found {
        text.push_str(&format!("{:<22} {:<34} {:<14} {:>4}bb {:<12} {}\n", e.title, e.sub, e.source.label(), e.depth, e.expl_text(), e.ante.text()));
    }
    Ok(Output {
        json: json!({
            "count": count,
            "total": c.entries.len(),
            "counts": {"included": state_count(State::Included), "downloaded": state_count(State::Downloaded), "remote": state_count(State::Remote), "local": state_count(State::Local), "favourites": favourites.len()},
            "sources": source_counts,
            "tree": search::tree(&shown),
            "tokens": tokens.iter().map(|t| json!({"field": t.field, "text": t.text})).collect::<Vec<_>>(),
            "spots": found.iter().map(|e| {
                let mut v = e.to_json(fav(e), false);
                if a.charts {
                    v["chart"] = e.grid.as_deref().map(theta_library::sims::Grid::compact).unwrap_or(Value::Null);
                }
                v
            }).collect::<Vec<_>>(),
            "near": near,
            "favourites": favourites,
            "problems": c.problems.iter().map(|(p, e)| json!({"path": p, "error": e})).collect::<Vec<_>>(),
        }),
        text: text.trim_end().to_string(),
    })
}

pub fn spot_schema() -> Value {
    let mut props = folders_schema();
    props["id"] = json!({"type": "string", "description": "The spot's id, as library_spots lists it."});
    props["line"] = json!({"type": "string", "description": "A reference spot: instead of the spot, the decision of its pack after this line (pack tokens, \"F-F-R2\"): node is null when the pack has no decision there (the hand ended or the line left the pack); table is the state of the hand after the line, in big blinds, as detail \"table\" of nash has it."});
    object(props, &["id"])
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpotArgs {
    #[serde(default)]
    library: Option<String>,
    #[serde(default)]
    reference: Vec<RefFolder>,
    id: String,
    #[serde(default)]
    line: Option<String>,
}

/// A range in theta's notation from 169 shares in chart order.
fn range_text(shares: &[f32]) -> String {
    let mut r = [0f32; hands::NUM_CLASSES];
    for (name, x) in grid_classes().iter().zip(shares) {
        if let Some(c) = hands::class_index(name) {
            r[c] = (*x).clamp(0.0, 1.0);
        }
    }
    range::format_range(&r)
}

fn bb_text(x: f64) -> String {
    let t = format!("{x:.3}");
    format!("{}bb", t.trim_end_matches('0').trim_end_matches('.'))
}

/// The sizes of a pack's tree for theta's simple tree (open, 3-bet, 4-bet, 5-bet): the sizes the
/// spot's line played, then the ones the pack uses most.
fn tree_sizes(pack: &Pack, entry: &Entry) -> Vec<Value> {
    let mut common: Vec<Vec<f64>> = vec![Vec::new(); 4];
    for n in &pack.nodes {
        let Ok(acts) = line::parse(&n.line) else { continue };
        let level = acts.iter().filter(|a| matches!(a, line::Act::Raise(_))).count();
        if level < 4 {
            for a in n.grid.actions.iter().filter(|a| a.code.starts_with('R') && !a.allin) {
                common[level].push(a.size);
            }
        }
    }
    let mut sizes: Vec<Option<f64>> = common
        .iter()
        .map(|list| {
            let mut best: Option<(f64, usize)> = None;
            for &x in list {
                let n = list.iter().filter(|y| (*y - x).abs() < 1e-6).count();
                if best.map_or(true, |(_, m)| n > m) {
                    best = Some((x, n));
                }
            }
            best.map(|(x, _)| x)
        })
        .collect();
    if let Ok(acts) = line::parse(&entry.line) {
        for (i, x) in acts.iter().filter_map(|a| if let line::Act::Raise(x) = a { Some(*x) } else { None }).enumerate() {
            if i < 4 && x < pack.depth - 1.0 {
                sizes[i] = Some(x);
            }
        }
    }
    // The spot's own raise, if it has one short of all-in, is the size at its level.
    if let (Ok(acts), Some(node)) = (line::parse(&entry.line), pack.node(&entry.line)) {
        let level = acts.iter().filter(|a| matches!(a, line::Act::Raise(_))).count();
        let raise = node.grid.actions.iter().filter(|a| a.code.starts_with('R') && !a.allin).max_by(|a, b| a.freq.total_cmp(&b.freq));
        if let (true, Some(r)) = (level < 4, raise) {
            sizes[level] = Some(r.size);
        }
    }
    sizes.into_iter().map(|s| s.map_or(json!("all-in"), |x| json!(bb_text(x)))).collect()
}

/// Every seat's stack before the hand: a pack's depth, and its ante where that comes on top.
fn pack_stacks(e: &Entry) -> Vec<f64> {
    let mut stacks = vec![e.depth; e.players];
    if e.ante.on_top {
        match e.ante.kind {
            AnteKind::Each => stacks.iter_mut().for_each(|s| *s += e.ante.bb),
            AnteKind::BigBlind => stacks[e.players - 1] += e.ante.bb,
            AnteKind::None | AnteKind::NotStated => {}
        }
    }
    stacks
}

/// The arguments of `nash` that set up a reference spot's game for theta (stacks, blinds, the
/// ante as the pack has it, a simple tree with the pack's sizes) and the locks that make the line
/// arrive with the pack's ranges: every decision on the line before the spot, its action played
/// locked to the pack's frequencies. Notes say what could not be carried over.
fn reference_resolve(pack: &Pack, e: &Entry) -> Value {
    let n = e.players;
    let mut notes = Vec::new();
    // The ante as far as the pack states it: the form asks for the rest.
    let (ante, ante_type) = match e.ante.kind {
        AnteKind::None => (Some(0.0), None),
        AnteKind::Each => (Some(e.ante.bb), Some("regular")),
        AnteKind::BigBlind => {
            notes.push("The pack does not say whether a big blind short of both posts the blind or the ante first: choose it.".to_string());
            (Some(e.ante.bb), None)
        }
        AnteKind::NotStated => {
            notes.push(if e.ante.bb > 0.0 { "The pack does not say who posts its ante: choose it." } else { "The pack does not say its ante: enter it, or choose None." }.to_string());
            (Some(e.ante.bb).filter(|x| *x > 0.0), None)
        }
    };
    if e.ante.on_top && e.ante.kind == AnteKind::NotStated && e.ante.bb > 0.0 {
        notes.push(format!("The pack's ante comes on top of the stacks: they are {}bb without it. Add it to the stacks of whoever posts it.", e.depth));
    }
    if e.format == Format::Icm || e.format == Format::Bounty {
        notes.push("The pack has no payouts: chip EV until the payouts are set.".to_string());
    }
    // Limps in the line (calls before the first raise) need limps in the tree, and the SB's complete.
    let limps = line::parse(&e.line).unwrap_or_default().iter().take_while(|a| !matches!(a, line::Act::Raise(_))).filter(|a| matches!(a, line::Act::Call)).count();
    let mut nash = json!({
        "stacks": pack_stacks(e), "big_blind": 1, "small_blind": 0.5,
        "equity": {"model": "chip_ev"},
        "tree": {"type": "simple", "preflop_sizes": tree_sizes(pack, e), "allowed_flats_per_raise": [limps.min(2), 1, 1, 1, 0], "allow_sb_complete": true},
    });
    // The locks go by the names of the decisions, which who posts the ante does not change.
    let mut named = nash.clone();
    (named["ante"], named["ante_type"]) = (json!(ante.unwrap_or(0.0)), json!(ante_type.unwrap_or("bb_blind_first")));
    if let Some(x) = ante {
        nash["ante"] = json!(x);
    }
    if let Some(kind) = ante_type {
        nash["ante_type"] = json!(kind);
    }
    let (locks, more) = line_locks(pack, e, &named);
    notes.extend(more);
    if !locks.is_empty() {
        nash["locks"] = Value::Array(locks);
    }
    let names = theta_preflop::positions::names(n);
    let mut ranges = Vec::new();
    let seats: Vec<usize> = [Some(e.hero.as_str()), e.villain.as_deref()].into_iter().flatten().filter_map(|s| names.iter().position(|x| *x == s)).collect();
    for s in seats {
        if let Some(r) = pack.range(s, &e.line) {
            ranges.push(json!({"seat": names[s], "range": range_text(&r)}));
        }
    }
    json!({"kind": "reference", "name": format!("{} · {}bb · from {}", e.title, e.depth, e.source.label()), "nash": nash, "ranges": ranges, "notes": notes})
}

/// The locks of the decisions on a reference spot's line, mapped onto theta's tree of `nash`
/// (`tree_preview`): fold, check and call by kind, a raise to the nearest size (all-in by size).
fn line_locks(pack: &Pack, e: &Entry, nash: &Value) -> (Vec<Value>, Vec<String>) {
    let mut notes = Vec::new();
    let tokens: Vec<&str> = e.line.split('-').filter(|t| !t.is_empty()).collect();
    if tokens.is_empty() {
        return (Vec::new(), notes);
    }
    let mut preview_args = nash.clone();
    preview_args["engine"] = json!("monte_carlo");
    let preview = match crate::call("tree_preview", &json!({"nash": preview_args, "limit": 400_000})) {
        Ok(p) => p.json,
        Err(err) => {
            notes.push(format!("The line was not locked: {err}"));
            return (Vec::new(), notes);
        }
    };
    let decisions = preview["decisions"].as_array().cloned().unwrap_or_default();
    let mut at = 0usize;
    let mut locks = Vec::new();
    for (i, tok) in tokens.iter().enumerate() {
        let Some(d) = decisions.get(at) else {
            notes.push(format!("Theta's tree ends before {}.", tokens[..=i].join("-")));
            break;
        };
        let edges = d["actions"].as_array().cloned().unwrap_or_default();
        let kind_of = |x: &Value| x["kind"].as_str().unwrap_or("").to_string();
        let pick = match line::parse(tok).ok().and_then(|a| a.first().copied()) {
            Some(line::Act::Fold) => edges.iter().position(|x| kind_of(x) == "fold"),
            Some(line::Act::Check) => edges.iter().position(|x| kind_of(x) == "check"),
            Some(line::Act::Call) => edges.iter().position(|x| kind_of(x) == "call").or_else(|| edges.iter().position(|x| kind_of(x) == "check")),
            Some(line::Act::Raise(to)) => {
                let jam = to >= pack.depth - 1.0;
                edges
                    .iter()
                    .enumerate()
                    .filter(|(_, x)| kind_of(x) == "raise")
                    .min_by(|(_, a), (_, b)| {
                        let cost = |x: &Value| {
                            let allin = x["all_in"].as_bool().unwrap_or(false);
                            if jam && allin { 0.0 } else { (x["amount_bb"].as_f64().unwrap_or(0.0) - to).abs() + if allin != jam { 1000.0 } else { 0.0 } }
                        };
                        cost(a).total_cmp(&cost(b))
                    })
                    .map(|(j, _)| j)
            }
            None => None,
        };
        let Some(j) = pick else {
            notes.push(format!("Theta's tree has no {tok} at {}.", d["path"].as_str().unwrap_or("?")));
            break;
        };
        let edge = &edges[j];
        if let Some(node) = pack.node(&tokens[..i].join("-")) {
            if let Some(q) = node.grid.actions.iter().position(|a| a.code == *tok) {
                locks.push(json!({"node": d["path"], "action": edge["action"], "range": range_text(&node.grid.shares[q])}));
            }
        }
        match edge["child"].as_u64() {
            Some(c) => at = c as usize,
            None => {
                if i + 1 < tokens.len() {
                    notes.push("Theta's tree ends before the spot.".into());
                }
                break;
            }
        }
    }
    (locks, notes)
}

/// The table after a line of a reference pack, in big blinds: equal stacks, blinds of 0.5 and 1 and the pack's ante; one it does not state is none.
fn pack_table(e: &Entry, line: &str) -> Result<theta_preflop::table::Table, String> {
    let (ante, payer) = match e.ante.kind {
        AnteKind::Each => (e.ante.bb, "regular"),
        AnteKind::BigBlind => (e.ante.bb, "bb_ante_first"),
        AnteKind::None | AnteKind::NotStated => (0.0, "regular"),
    };
    // The line's sizes go along: the hand is counted as finely as they need.
    let sizes: Vec<String> = line.split('-').filter_map(|t| t.strip_prefix('R')).map(|x| format!("{x}bb")).collect();
    let hand = crate::nash::handconfig::hand_of_arguments(&parse(&json!({"stacks": pack_stacks(e), "big_blind": 1, "small_blind": 0.5, "ante": ante, "ante_type": payer, "tree": {"type": "simple", "preflop_sizes": sizes}}))?)?;
    let grain = hand.grain;
    let mut at = theta_preflop::table::Line::new(&hand);
    for token in line.split('-').filter(|t| !t.is_empty()) {
        // A pack names an all-in by the stack before the ante.
        let most = at.at.actor.map_or(0, |p| at.at.state.stacks[p] + at.at.state.bets[p]);
        let token = match token.strip_prefix('R').and_then(|x| x.parse::<f64>().ok()) {
            Some(to) => format!("R{}", grain.chips(grain.units(to).min(most))),
            None => token.to_string(),
        };
        at = at.follow(&token).map_err(|why| format!("line {line:?}: {why}"))?;
    }
    Ok(at.table())
}

pub fn spot(a: SpotArgs) -> Result<Output, String> {
    let c = catalog(&a.library, &a.reference);
    let e = c.find(&a.id).ok_or_else(|| format!("no spot {:?} in the library or the reference folders", a.id))?;
    if let Some(at) = &a.line {
        let pack = c.pack_of(e).ok_or("line: only a reference spot's pack can be walked")?;
        let names = theta_preflop::positions::names(pack.players);
        let node = pack.node(at).map(|n| {
            json!({"line": n.line, "seat": n.seat, "actor": names.get(n.seat), "grid": n.grid.to_json(),
                   "reach": n.reach.as_ref().map(|r| r.iter().map(|x| (*x as f64 * 1e4).round() / 1e4).collect::<Vec<_>>())})
        });
        let text = match pack.node(at) {
            Some(n) => n.grid.actions.iter().map(|x| format!("{} {:.1}%", x.label(), x.freq)).collect::<Vec<_>>().join(", "),
            None => format!("no decision after {at:?} in the pack"),
        };
        return Ok(Output { json: json!({"spot": e.to_json(c.is_favourite(&e.id), false), "node": node, "seats": names, "table": pack_table(e, at)?}), text });
    }
    let others: Vec<Value> = search::same_spot(&c.entries, e).iter().map(|o| o.to_json(c.is_favourite(&o.id), false)).collect();
    let resolve = match c.pack_of(e) {
        Some(pack) => reference_resolve(pack, e),
        None => json!({"kind": "theta", "path": e.path, "on_disk": e.state.on_disk()}),
    };
    let mut text = format!("{} · {}\n{} · {} · {}bb · {}\n{} · Expl {} · {} · {}", e.title, e.sub, e.format.label(), theta_library::sims::players_label(e.players), e.depth, e.source.label(), e.ante.text(), e.expl_text(), e.tree, e.version);
    if let Some(g) = &e.grid {
        for a in &g.actions {
            text.push_str(&format!("\n{:<14} {:>5.1}%", a.label(), a.freq));
        }
    }
    Ok(Output { json: json!({"spot": e.to_json(c.is_favourite(&e.id), true), "others": others, "resolve": resolve}), text })
}

pub fn mark_schema() -> Value {
    object(
        json!({
            "library": {"type": "string", "description": "theta's library folder: favourites.json is kept there, downloads are removed from it."},
            "id": {"type": "string", "description": "The spot's id, as library_spots lists it."},
            "favourite": {"type": "boolean", "description": "Mark (true) or unmark (false) the spot as a favourite. Any source."},
            "remove": {"type": "boolean", "description": "true: delete a downloaded Theta spot's file (it stays listed and downloads again). Included and reference spots cannot be removed."}
        }),
        &["library", "id"],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarkArgs {
    library: String,
    id: String,
    #[serde(default)]
    favourite: Option<bool>,
    #[serde(default)]
    remove: bool,
}

pub fn mark(a: MarkArgs) -> Result<Output, String> {
    let dir = Path::new(&a.library);
    let mut removed = false;
    if a.remove {
        let c = Catalog::load(Some(dir), &[]);
        let e = c.find(&a.id).ok_or_else(|| {
            if a.id.starts_with("ref:") { "a reference spot is read-only: it cannot be removed".to_string() } else { format!("no spot {:?} in the library", a.id) }
        })?;
        match e.state {
            State::Downloaded => {
                let path = PathBuf::from(&e.path);
                if !path.starts_with(dir) {
                    return Err(format!("{} is not in the library folder", path.display()));
                }
                std::fs::remove_file(&path).map_err(|err| format!("{}: {err}", path.display()))?;
                removed = true;
            }
            State::Included => return Err("an included spot ships with theta: it cannot be removed".into()),
            _ => return Err("the spot is not downloaded".into()),
        }
    }
    let favourites = match a.favourite {
        Some(on) => store::set_favourite(dir, &a.id, on)?,
        None => store::favourites(dir),
    };
    let favourite = favourites.contains(&a.id);
    Ok(Output {
        json: json!({"id": a.id, "favourite": favourite, "removed": removed, "favourites": favourites}),
        text: format!("{}{}{}", a.id, if favourite { " ★" } else { "" }, if removed { " (download removed)" } else { "" }),
    })
}

#[cfg(test)]
mod tests {
    use crate::call;
    use serde_json::json;

    #[test]
    fn an_empty_library_lists_nothing_and_says_why() {
        let dir = theta_runtime::tempdir::TempDir::new("simslib");
        let out = call("library_spots", &json!({"library": dir.path(), "query": "BTN vs BB 25bb ICM bubble"})).unwrap().json;
        assert_eq!((out["count"].as_u64(), out["total"].as_u64()), (Some(0), Some(0)));
        let tokens: Vec<&str> = out["tokens"].as_array().unwrap().iter().map(|t| t["text"].as_str().unwrap()).collect();
        assert_eq!(tokens, ["BTN", "BB", "25bb", "MTT ICM", "Bubble"]);
        assert_eq!(out["tree"].as_array().unwrap().len(), 4, "every format, with 0");
        let err = call("library_spot", &json!({"library": dir.path(), "id": "theta:nothing"})).unwrap_err();
        assert!(err.contains("no spot"), "{err}");
        let m = call("library_mark", &json!({"library": dir.path(), "id": "ref:/x.json#F", "favourite": true})).unwrap().json;
        assert_eq!(m["favourite"], true);
        assert!(call("library_mark", &json!({"library": dir.path(), "id": "ref:/x.json#F", "remove": true})).unwrap_err().contains("read-only"));
        assert!(call("library_spots", &json!({"sources": ["pio"]})).is_err());
    }

    /// A synthetic heads-up Range Library pack (numbers from a formula, no real pack's): the BB
    /// against the SB's open to 2bb. Re-solving it locks the SB's open to the pack's range, and
    /// theta solves with that lock.
    #[test]
    fn a_reference_spot_resolves_with_its_ranges() {
        let dir = theta_runtime::tempdir::TempDir::new("simslib-ref");
        const AL: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
        let enc = |seed: usize| -> String { (0..169).map(|k| AL[(k * 7 + seed) % 26] as char).collect() };
        let pack = json!({"src": "GTOW", "depth": 10, "model": "chip EV", "ante": "1bb BB ante, from the stack", "seats": ["SB", "BB"],
            "nodes": [["", 0, [["R10", 20.0, 1, 10], ["R2", 40.0, 0, 2], ["F", 40.0, 0, 0]], [enc(1), enc(2), ""], ""],
                      ["R2", 1, [["R10", 30.0, 1, 10], ["C", 50.0, 0, 2], ["F", 20.0, 0, 0]], [enc(3), enc(4), ""], ""]]});
        let file = dir.path().join("pack_hu_10.json");
        std::fs::write(&file, pack.to_string()).unwrap();
        let reference = json!([{"path": dir.path()}]);
        let list = call("library_spots", &json!({"reference": reference, "query": "SB vs BB"})).unwrap().json;
        assert_eq!(list["count"], 1, "{list}");
        let id = list["spots"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(list["spots"][0]["title"], "SB vs BB");
        assert_eq!(list["spots"][0]["players_label"], "Heads-up");
        assert!(list["spots"][0].get("chart").is_none(), "no chart unless asked");
        let charts = call("library_spots", &json!({"reference": reference, "query": "SB vs BB", "charts": true})).unwrap().json;
        let chart = &charts["spots"][0]["chart"];
        assert_eq!(chart["enc"].as_array().unwrap().len(), chart["actions"].as_array().unwrap().len());
        assert_eq!(chart["enc"][0].as_str().unwrap().len(), 169, "{chart}");
        let out = call("library_spot", &json!({"reference": reference, "id": id})).unwrap().json;
        let r = &out["resolve"];
        assert_eq!(r["kind"], "reference");
        assert_eq!(r["nash"]["tree"]["preflop_sizes"][0], "2bb");
        let locks = r["nash"]["locks"].as_array().unwrap();
        assert_eq!(locks.len(), 1, "{r}");
        assert_eq!((locks[0]["node"].as_str(), locks[0]["action"].as_str()), (Some("[]"), Some("R2")));
        assert_eq!(out["spot"]["grid"]["actions"].as_array().unwrap().len(), 3);
        let node = call("library_spot", &json!({"reference": reference, "id": id, "line": ""})).unwrap().json;
        assert_eq!((node["node"]["actor"].as_str(), node["node"]["grid"]["actions"].as_array().map(Vec::len)), (Some("SB"), Some(3)));
        let end = call("library_spot", &json!({"reference": reference, "id": id, "line": "R2-C"})).unwrap().json;
        assert!(end["node"].is_null());
        assert_eq!((&node["table"]["to_call"], &end["table"]["then"], &end["table"]["bets"]), (&json!(0.5), &json!("street"), &json!([2.0, 2.0])));
        assert!(call("library_spot", &json!({"reference": reference, "id": id, "line": "C-X-F-F-F"})).unwrap_err().contains("after the end"));
        // An all-in is named by the stack before the ante: the big blind has 9. (Tests run in HRC mode, which counts in hundredths.)
        let jam = call("library_spot", &json!({"reference": reference, "id": id, "line": "R2.25-R10"})).unwrap().json["table"].clone();
        assert_eq!((&jam["pot"], &jam["to_call"], &jam["all_in"]), (&json!(12.25), &json!(6.75), &json!([false, true])));
        let mut nash = r["nash"].clone();
        nash["iterations"] = json!(30);
        nash["nodes"] = json!({"depth": 0});
        // The pack says the big blind posts it, not in which order: that is asked, never guessed.
        assert_eq!((&nash["ante"], nash.get("ante_type")), (&json!(1.0), None));
        assert!(r["notes"].to_string().contains("choose it"), "{}", r["notes"]);
        assert!(call("nash", &nash).unwrap_err().contains("ante_type"));
        nash["ante_type"] = json!("bb_blind_first");
        call("nash", &nash).unwrap();
    }
}
