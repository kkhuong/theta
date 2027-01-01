//! The operations around the solvers (`theta-library`): tournament structures,
//! the saved ranges library, and the export of a range of a solved hand.

use crate::Output;
use theta_preflop::cards::Board;
use theta_preflop::hands;
use theta_preflop::nash::{EquityModel, NodeKind, Solver};
use theta_preflop::range;
use theta_library::export::{self, RangeEv};
use theta_runtime::quality::Quality;
use theta_library::ranges::{self, SavedRange};
use theta_library::structure::{self, BountyType, StructureEditor, StructureFolder, TournamentStructure};
use theta_library::units::Unit;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

fn bounty_name(t: Option<BountyType>) -> &'static str {
    match t {
        Some(BountyType::Ko) => "ko",
        Some(BountyType::Pko) => "pko",
        _ => "none",
    }
}

/// The structure library named by `library`: HRC's built-in one or a file.
fn open_library(library: &str) -> Result<StructureFolder, String> {
    if library == "builtin" {
        structure::builtin()
    } else {
        structure::read_library(Path::new(library))
    }
}

/// What the operations report about one structure.
fn describe(s: &TournamentStructure) -> Result<Value, String> {
    let editor = StructureEditor::from_structure(s)?;
    Ok(json!({
        "name": s.name(),
        "payouts": s.payouts()?,
        "paid_places": s.paid_spots(),
        "bounty_type": bounty_name(s.bounty_type),
        "bounty": if s.bounty_type == Some(BountyType::Ko) { json!(s.bounty) } else { Value::Null },
        "progressive_factor": if s.bounty_type == Some(BountyType::Pko) { json!(s.progressive_factor) } else { Value::Null },
        "chips": s.chips,
        "problem": editor.verify()?,
    }))
}

pub fn structures_schema() -> Value {
    object(
        json!({
            "library": {
                "type": "string",
                "description": "\"builtin\" for the structures HRC ships, or the path of a structure library file \
                                (HRC's structuredata/custom.json)."
            }
        }),
        &["library"],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuresArgs {
    library: String,
}

pub fn structures(a: StructuresArgs) -> Result<Output, String> {
    let lib = open_library(&a.library)?;
    let mut list = Vec::new();
    let mut text = String::new();
    for (path, s) in lib.list() {
        let mut d = describe(s).map_err(|e| format!("{path}: {e}"))?;
        text.push_str(&format!("{path:<40} {}\n", list_text(&s.payouts().map_err(|e| format!("{path}: {e}"))?)));
        d["path"] = json!(path);
        list.push(d);
    }
    Ok(Output { json: json!({"name": lib.name(), "count": list.len(), "structures": list}), text: text.trim_end().to_string() })
}

fn list_text(values: &[f64]) -> String {
    values.iter().map(|v| json!(v).to_string()).collect::<Vec<_>>().join(", ")
}

pub fn structure_schema() -> Value {
    object(
        json!({
            "structure": {
                "type": "string",
                "description": "One of: prizes from first place down (\"50,30,20\"); the path of a built-in structure as \
                                the structures operation lists it (\"STT Full/50/30/20\"); a structure in HRC's JSON form \
                                ({\"prizes\": {\"1\": 60, \"2\": 10, \"5\": 10}, \"bountyType\": \"KO\", \"bounty\": 5}); \
                                or a tournament in SharkScope's JSON."
            },
            "name": {"type": "string", "description": "Name to give it."},
            "bounty_type": {"type": "string", "enum": ["none", "ko", "pko"], "description": "Replaces the structure's bounty mode."},
            "bounty": {"type": "number", "description": "ko: the bounty on every player."},
            "progressive_factor": {"type": "number", "description": "pko: share of a bounty paid out (HRC's default 0.5)."},
            "chips": {"type": "number", "description": "Chips in play in the whole tournament."},
            "save_to": {
                "type": "string",
                "description": "Add the structure to this library file, under the folders its name spells out \
                                (\"MTT/Sunday/180 Man\"), as HRC's \"save structure\" does."
            }
        }),
        &["structure"],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructureArgs {
    structure: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    bounty_type: Option<String>,
    #[serde(default)]
    bounty: Option<f64>,
    #[serde(default)]
    progressive_factor: Option<f64>,
    #[serde(default)]
    chips: Option<f64>,
    #[serde(default)]
    save_to: Option<String>,
}

/// Reads the `structure` argument in any of its forms.
fn read_structure(text: &str) -> Result<TournamentStructure, String> {
    let t = text.trim();
    if t.starts_with('{') {
        let v: Value = serde_json::from_str(t).map_err(|e| format!("structure is not JSON: {e}"))?;
        return match structure::parse_sharkscope(&v)? {
            Some(s) => Ok(s),
            None => TournamentStructure::from_json(&v),
        };
    }
    let numbers: Result<Vec<f64>, _> = t.split(',').map(|p| p.trim().parse::<f64>()).collect();
    if let Ok(payouts) = numbers {
        if payouts.iter().any(|p| !p.is_finite() || *p < 0.0) {
            return Err("prizes must be non-negative numbers".into());
        }
        let mut editor = StructureEditor::default();
        for (i, p) in payouts.iter().enumerate() {
            editor.set_prize(i as i32 + 1, *p)?;
        }
        return Ok(editor.structure_data("Unnamed"));
    }
    let lib = structure::builtin()?;
    let found = lib.list().into_iter().find(|(path, _)| path == t).map(|(_, s)| s.clone());
    found.ok_or_else(|| format!("\"{t}\" is neither a list of prizes, JSON, nor a built-in structure (see the structures operation)"))
}

pub fn structure_op(a: StructureArgs) -> Result<Output, String> {
    let mut s = read_structure(&a.structure)?;
    if let Some(t) = &a.bounty_type {
        s.bounty_type = Some(match t.as_str() {
            "none" => BountyType::None,
            "ko" => BountyType::Ko,
            "pko" => BountyType::Pko,
            _ => return Err("bounty_type must be none, ko or pko".into()),
        });
    }
    if a.bounty.is_some() {
        s.bounty = a.bounty;
    }
    if a.progressive_factor.is_some() {
        s.progressive_factor = a.progressive_factor;
    }
    if a.chips.is_some() {
        s.chips = a.chips;
    }
    for x in [s.bounty, s.progressive_factor, s.chips].into_iter().flatten() {
        if !x.is_finite() || x < 0.0 {
            return Err("bounty, progressive_factor and chips must be non-negative numbers".into());
        }
    }
    if s.bounty_type.is_none() {
        return Err("the structure's bountyType is not one of NONE, KO, PKO".into());
    }
    // HRC's own round trip: into the editor, which tidies the prize steps, and out again.
    let editor = StructureEditor::from_structure(&s)?;
    let name = a.name.clone().or_else(|| s.name()).unwrap_or_else(|| "Unnamed".into());
    let normal = editor.structure_data(&name);
    let payouts = normal.payouts()?;
    let problem = editor.verify()?;
    let description = editor.description()?;
    let hrc_json = normal.to_gson().pretty();

    // The equity model of the nash operation that this structure stands for (`kR`).
    let mut equity = json!({"model": "icm", "payouts": payouts});
    let mut note = None;
    match normal.bounty_type {
        Some(BountyType::Pko) => {
            equity["bounty"] = json!({"type": "progressive", "factor": editor.progressive_factor()});
            note = Some("progressive knockout: add \"bounties\", the bounty on each player in seat order, to equity.bounty");
        }
        _ if normal.bounty.unwrap_or(0.0) > 0.0 => {
            equity["bounty"] = json!({"type": "knockout", "amount": normal.bounty});
        }
        _ => {}
    }
    let mut value = json!({
        "name": normal.name(),
        "payouts": payouts,
        "paid_places": editor.number_prizes(),
        "total": editor.total()?,
        "bounty_type": bounty_name(normal.bounty_type),
        "chips": normal.chips,
        "problem": problem,
        "description": description,
        "structure": serde_json::from_str::<Value>(&hrc_json).map_err(|e| e.to_string())?,
        "hrc_json": hrc_json,
        "equity": equity,
    });
    if let Some(n) = note {
        value["note"] = json!(n);
    }
    let mut text = description.clone();
    text.push_str(&format!("\npayouts: {}", list_text(&payouts)));
    if let Some(p) = &problem {
        text.push_str(&format!("\nproblem: {p}"));
    }
    if let Some(file) = &a.save_to {
        if let Some(p) = &problem {
            return Err(format!("not saved: {p}"));
        }
        let path = Path::new(file);
        let mut lib = structure::read_library(path)?;
        structure::add_custom_structure(&mut lib, normal)?;
        structure::write_library(path, &lib)?;
        value["saved_to"] = json!(file);
        text.push_str(&format!("\nsaved to {file}"));
    }
    Ok(Output { json: value, text })
}

pub fn saved_ranges_schema() -> Value {
    object(
        json!({
            "file": {"type": "string", "description": "A ranges library file (HRC's rangesdata/custom.json, or an export of it)."},
            "add_name": {
                "type": "string",
                "description": "With add_range: save a range under this name; folders are spelled out with / (\"6max/UTG/open\")."
            },
            "add_range": {"type": "string", "description": "The range to save, in HRC notation."}
        }),
        &["file"],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedRangesArgs {
    file: String,
    #[serde(default)]
    add_name: Option<String>,
    #[serde(default)]
    add_range: Option<String>,
}

pub fn saved_ranges(a: SavedRangesArgs) -> Result<Output, String> {
    let path = Path::new(&a.file);
    let mut lib = ranges::read_library(path)?;
    match (&a.add_name, &a.add_range) {
        (Some(name), Some(text)) => {
            range::parse_range(text, theta_preflop::compat::mode()).ok_or("add_range is not a valid range")?;
            ranges::add_custom_range(&mut lib, SavedRange { name: Some(name.clone()), range: Some(text.clone()) })?;
            ranges::write_library(path, &lib)?;
        }
        (None, None) => {}
        _ => return Err("add_name and add_range go together".into()),
    }
    let mut list = Vec::new();
    let mut text = String::new();
    for (path, r) in lib.list() {
        let parsed = r.range.as_deref().and_then(|t| range::parse_range(t, theta_preflop::compat::mode()));
        let combos: Option<f64> =
            parsed.map(|p| (0..hands::NUM_CLASSES).map(|c| p[c] as f64 * hands::class_weight(c) as f64).sum());
        text.push_str(&format!("{path:<32} {}\n", r.range.as_deref().unwrap_or("")));
        list.push(json!({"path": path, "name": r.name, "range": r.range, "combos": combos}));
    }
    Ok(Output { json: json!({"name": lib.name, "count": list.len(), "ranges": list}), text: text.trim_end().to_string() })
}

/// The `export` argument of the nash operation.
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct ExportArgs {
    #[serde(default = "default_format")]
    format: String,
    /// Path of the decision as the result lists it; the first decision if empty.
    #[serde(default)]
    node: String,
    /// Index of the action among the decision's actions; all but the first if absent.
    #[serde(default)]
    action: Option<usize>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default = "default_display")]
    display: String,
    #[serde(default)]
    file: Option<String>,
    /// Monte Carlo, a decision after the flop: the board.
    #[serde(default)]
    board: Option<String>,
    /// Monte Carlo, a decision after the flop, csv: per combo or per hand class.
    #[serde(default = "default_detail")]
    detail: String,
}

fn default_detail() -> String {
    "combo".into()
}

impl ExportArgs {
    /// The decision exported, by path ("" or a number: as `export_ranges` reads it).
    pub(crate) fn node(&self) -> &str {
        &self.node
    }
}

impl ExportArgs {
    pub(crate) fn display(&self) -> &str {
        &self.display
    }
}

fn default_format() -> String {
    "html".into()
}

fn default_display() -> String {
    "table_equity".into()
}

pub fn export_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "description": "Also export a decision's range as HRC's range view does (\"Export\" there). With the Monte Carlo \
                        engine the EV is the one the node has sampled for the action, against its first action, and n/a \
                        for a hand never dealt there. A decision after the flop (of a whole hand with board, or of a \
                        postflop calculation) is exported in this port's own layout, HRC's export being broken there: \
                        csv has a line per combo on the board (Hand,Class,Reach,Strategy,Played,EV), html the 13x13 \
                        table as a summary per hand class, each combo weighted by how often the player arrives with it.",
        "properties": {
            "format": {"type": "string", "enum": ["html", "csv"], "default": "html",
                       "description": "html: HRC's page with the 13x13 table (frequency, hand, EV against folding). \
                                       csv: Hand,Played,EV with the frequency counting how often the hand gets there."},
            "node": {"type": "string", "default": "", "description": "Path of the decision as in the result's nodes; empty for the first decision. Monte Carlo: also its position among the decisions (\"3\")."},
            "action": {"type": "integer", "description": "Index of the action in the decision's list, from 1 (0, the fold, has no EVs). \
                                                           Without it html holds every action from 1 on; csv needs it."},
            "title": {"type": "string", "description": "With action: heading of the page; HRC asks the user for it."},
            "display": {"type": "string", "enum": ["table_equity", "regular_prizes"], "default": "table_equity",
                        "description": "Tournament models: EVs in percent of the table's equity before the hand (HRC's default) \
                                        or of the regular prizes. Chip EV is always in big blinds."},
            "file": {"type": "string", "description": "Write the export to this file instead of returning it."},
            "board": {"type": "string", "description": "Monte Carlo, a decision after the flop: the board cards up to the \
                                                        decision's street at least (\"As9c7h\", with turn, with river). \
                                                        A postflop calculation has its own, which this may extend."},
            "detail": {"type": "string", "enum": ["combo", "class"], "default": "combo",
                       "description": "Monte Carlo, a decision after the flop, csv: a line per combo, or HRC's Hand,Played,EV \
                                       per hand class (Played: the mean of reach times strategy over the class's combos on \
                                       the board; EV: weighted by reach)."}
        }
    })
}

/// The unit HRC shows this hand's results in (`bH.c`).
fn unit_of(solver: &Solver, display: &str) -> Result<Unit, String> {
    let payouts = match &solver.valuation.model {
        EquityModel::ChipEv { rake } => return Ok(Unit::for_chip_ev(solver.setup.big_blind, rake.is_some())),
        EquityModel::Icm { payouts, .. }
        | EquityModel::MttIcm { payouts, .. }
        | EquityModel::Fgs { payouts, .. }
        | EquityModel::Continuation { payouts, .. } => payouts.clone(),
        EquityModel::Milestone { seats, seat_value, extra, .. } => theta_preflop::satellite::payouts(*seats, *seat_value, extra),
    };
    match display {
        "table_equity" => Ok(Unit::for_table_equity(&solver.start_equity()?)),
        "regular_prizes" => Ok(Unit::for_regular_prizes(&payouts)),
        _ => Err("export.display must be table_equity or regular_prizes".into()),
    }
}

/// An export with how good its numbers are over them: the first line of a csv, and of the page an html shows. HRC mode writes what HRC does.
fn headed(content: String, quality: &Quality) -> String {
    if theta_preflop::compat::mode().is_hrc() {
        return content;
    }
    match content.find("<body").and_then(|at| Some(at + content[at..].find('>')? + 1)) {
        Some(at) => format!("{}\n<p>{}</p>{}", &content[..at], quality.text, &content[at..]),
        // (A page begins with a tag, a table with a column's name.)
        None if content.trim_start().starts_with('<') => format!("<p>{}</p>\n{content}", quality.text),
        None => format!("# {}\n{content}", quality.text),
    }
}

/// Runs the nash operation's `export` on its solved hand.
pub fn export(solver: &Solver, a: &ExportArgs, quality: &Quality) -> Result<Value, String> {
    let wanted = a.node.trim();
    let found = solver.nodes.iter().enumerate().find(|(_, n)| {
        matches!(n.kind, NodeKind::Decision(_)) && (wanted.is_empty() || n.path_string().trim() == wanted)
    });
    let (index, node) = found.ok_or_else(|| format!("export.node: no decision with the path \"{wanted}\""))?;
    let NodeKind::Decision(d) = &node.kind else { unreachable!() };
    let unit = unit_of(solver, &a.display)?;
    let label = |action: usize| {
        let edge = theta_preflop::betting::format_path(&solver.nodes[d.children[action]].edge);
        format!("{} {}", node.path_string(), edge).trim().to_string()
    };
    let content = match a.format.as_str() {
        "html" => {
            let template = export::template()?;
            match a.action {
                Some(action) => {
                    let r = RangeEv::of_nash(solver, index, action)?;
                    export::html(&template, &r, &unit, &a.title.clone().unwrap_or_else(|| label(action)))
                }
                None => {
                    let mut ranges = Vec::new();
                    for action in 1..d.children.len() {
                        ranges.push((label(action), RangeEv::of_nash(solver, index, action)?));
                    }
                    export::html_many(&template, &ranges, &unit)
                }
            }
        }
        "csv" => {
            let action = a.action.ok_or("export.action is needed for csv")?;
            export::csv(&RangeEv::of_nash_reached(solver, index, action)?, &unit)
        }
        _ => return Err("export.format must be html or csv".into()),
    };
    let content = headed(content, quality);
    let mut out = json!({"format": a.format, "node": node.path_string(), "unit": unit.label().trim()});
    match &a.file {
        Some(file) => {
            std::fs::write(file, &content).map_err(|e| format!("{file}: {e}"))?;
            out["file"] = json!(file);
        }
        None => out["content"] = json!(content),
    }
    Ok(out)
}

/// The unit HRC shows a Monte Carlo hand's results in (`bH.c`, the same choice as for the other engine).
pub(crate) fn mc_unit_of(solver: &theta_preflop::mc::McSolver, display: &str) -> Result<Unit, String> {
    export_unit(&solver.valuation.model, solver.setup.big_blind, display, || solver.start_equity())
}

/// The unit of a range export: big blinds for chip EV, else percent of the players' equity
/// before the hand (`start`) or of the prizes.
pub(crate) fn export_unit(
    model: &EquityModel,
    big_blind: i64,
    display: &str,
    start: impl FnOnce() -> Result<Vec<f64>, String>,
) -> Result<Unit, String> {
    let payouts = match model {
        EquityModel::ChipEv { rake } => return Ok(Unit::for_chip_ev(big_blind, rake.is_some())),
        EquityModel::Icm { payouts, .. }
        | EquityModel::MttIcm { payouts, .. }
        | EquityModel::Fgs { payouts, .. }
        | EquityModel::Continuation { payouts, .. } => payouts.clone(),
        EquityModel::Milestone { seats, seat_value, extra, .. } => theta_preflop::satellite::payouts(*seats, *seat_value, extra),
    };
    match display {
        "table_equity" => Ok(Unit::for_table_equity(&start()?)),
        "regular_prizes" => Ok(Unit::for_regular_prizes(&payouts)),
        _ => Err("export.display must be table_equity or regular_prizes".into()),
    }
}

/// What the range export of a Monte Carlo hand reads: the decisions with their ranges, and how
/// the hand names and shows them.
pub(crate) struct RangeNodes<'a> {
    pub tree: &'a dyn theta_library::export::RangeTree,
    /// The decisions in the order their numbers count them: node and path as the result lists it.
    pub decisions: Vec<(usize, String)>,
    /// The text of an action of a decision.
    pub edge: Box<dyn Fn(usize, usize) -> String + 'a>,
    pub unit: Unit,
    /// The board of a postflop calculation.
    pub own: Option<Vec<theta_preflop::cards::CardSet>>,
}

/// Runs the `export` argument on a hand of the Monte Carlo engine (HRC's
/// range view on `McActionRange`). `node` is the path of a preflop decision
/// or its position among the decisions. Unlike a hand of the enumerated
/// engine, the first action can be exported too: its EVs are all 0.
///
/// A decision after the flop is exported per combo on the board
/// (`theta_library::export::ComboRange`, this port's own design); `settings`
/// are the hand's, which name its abstraction.
pub fn export_mc(solver: &theta_preflop::mc::McSolver, a: &ExportArgs, settings: &Value, quality: &Quality) -> Result<Value, String> {
    let source = RangeNodes {
        tree: solver,
        decisions: (0..solver.nodes.len())
            .filter(|&i| solver.nodes[i].decision().is_some())
            .map(|i| (i, solver.nodes[i].path_string()))
            .collect(),
        edge: Box::new(|node, action| {
            let d = solver.nodes[node].decision().expect("a decision");
            theta_preflop::betting::format_path(&solver.nodes[d.children[action]].edge)
        }),
        unit: mc_unit_of(solver, &a.display)?,
        own: solver.subtree().map(|s| s.boards.clone()),
    };
    export_ranges(&source, a, settings, quality)
}

/// The range export of a decision of `source`; see [`export_mc`].
pub(crate) fn export_ranges(source: &RangeNodes, a: &ExportArgs, settings: &Value, quality: &Quality) -> Result<Value, String> {
    use theta_library::export::ComboRange;
    let wanted = a.node.trim();
    let decisions = &source.decisions;
    let by_number = wanted.parse::<usize>().ok().and_then(|i| decisions.get(i));
    let (index, path) = by_number
        .or_else(|| decisions.iter().find(|(_, path)| wanted.is_empty() || path.trim() == wanted))
        .ok_or_else(|| format!("export.node: no decision with the path \"{wanted}\""))?;
    let index = *index;
    let solver = source.tree;
    let d = solver
        .stored(index)
        .ok_or("export.node: the file has no strategies for this decision (a viewer save keeps those of its first street)")?;
    let unit = source.unit.clone();
    let label = |action: usize| format!("{} {}", path, (source.edge)(index, action)).trim().to_string();
    if a.detail != "combo" && a.detail != "class" {
        return Err("export.detail must be combo or class".into());
    }
    // After the flop: the board, and the range of an action per combo on it.
    let own = source.own.clone();
    let boards = match &a.board {
        _ if d.street == 0 => Vec::new(),
        Some(text) => {
            let board = Board::parse(text).filter(|b| b.streets.len() > 1).ok_or("export.board: three to five cards, like As9c7h")?.streets;
            if own.as_ref().is_some_and(|own| own.len() > board.len() || own.iter().zip(&board).any(|(a, b)| a != b)) {
                return Err("export.board: it must start with the board of the calculation".into());
            }
            board
        }
        None => own.ok_or("export.board is needed for a decision after the flop")?,
    };
    if d.street > 0 && boards.len() <= d.street {
        return Err(format!("export.board: the decision is on street {}, give a board of {} cards", d.street, d.street + 2));
    }
    let mut source: Option<Option<theta_preflop::abstraction::AbstractionSet>> = None;
    let mut buckets = |street: usize, player: usize| -> Result<Vec<i32>, String> {
        if source.is_none() {
            source = Some(crate::nash::bucket_source(settings)?);
        }
        match source.as_ref().and_then(Option::as_ref) {
            None => Ok(theta_preflop::hands::combos().class.iter().map(|&c| i32::from(c)).collect()),
            Some(set) => set
                .combo_buckets(street, &boards[..=street], player)?
                .ok_or_else(|| format!("the abstraction has no buckets on street {street}")),
        }
    };
    let mut combos_of = |action: usize| ComboRange::of_mc(solver, index, action, &boards, &mut buckets);
    let content = match a.format.as_str() {
        "html" => {
            let template = export::template()?;
            let mut range = |action: usize| -> Result<RangeEv, String> {
                if d.street == 0 { RangeEv::of_mc(solver, index, action) } else { Ok(combos_of(action)?.by_class()) }
            };
            match a.action {
                Some(action) => export::html(&template, &range(action)?, &unit, &a.title.clone().unwrap_or_else(|| label(action))),
                None => {
                    let mut ranges = Vec::new();
                    for action in 1..d.children.len() {
                        ranges.push((label(action), range(action)?));
                    }
                    export::html_many(&template, &ranges, &unit)
                }
            }
        }
        "csv" => {
            let action = a.action.ok_or("export.action is needed for csv")?;
            if d.street == 0 {
                export::csv(&RangeEv::of_mc_reached(solver, index, action)?, &unit)
            } else if a.detail == "class" {
                export::csv(&combos_of(action)?.by_class_reached(), &unit)
            } else {
                export::csv_combos(&combos_of(action)?, &unit)
            }
        }
        _ => return Err("export.format must be html or csv".into()),
    };
    let content = headed(content, quality);
    let mut out = json!({"format": a.format, "node": path, "unit": unit.label().trim()});
    if d.street > 0 {
        out["board"] = json!(Board { streets: boards[..=d.street].to_vec() }.to_string_by_street());
        out["layout"] = json!(if a.format == "csv" && a.detail == "combo" { "combos" } else { "classes_weighted_by_reach" });
    }
    match &a.file {
        Some(file) => {
            std::fs::write(file, &content).map_err(|e| format!("{file}: {e}"))?;
            out["file"] = json!(file);
        }
        None => out["content"] = json!(content),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::call;
    use serde_json::json;

    #[test]
    fn structure_from_prizes_and_json() {
        let s = call("structure", &json!({"structure": "60,10,10,10,10,0", "bounty_type": "ko", "bounty": 5})).unwrap();
        assert_eq!(s.json["payouts"], json!([60.0, 10.0, 10.0, 10.0, 10.0]));
        assert_eq!(s.json["structure"]["prizes"], json!({"1": 60.0, "2": 10.0, "6": 0.0}));
        assert_eq!(
            s.json["equity"],
            json!({"model": "icm", "payouts": [60.0, 10.0, 10.0, 10.0, 10.0], "bounty": {"type": "knockout", "amount": 5.0}})
        );
        assert!(s.text.contains("5.00$ bounty (KO)"));
        // The equity model is what the nash operation takes.
        let nash = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "equity": s.json["equity"]});
        call("nash", &nash).unwrap();

        let j = call("structure", &json!({"structure": "{\"prizes\": {\"1\": 20, \"2\": 30}}"})).unwrap();
        assert_eq!(j.json["problem"], "Payout for place 2 can't be larger than for place 1.");
        assert!(call("structure", &json!({"structure": "no such thing"})).is_err());
    }

    #[test]
    fn libraries_on_disk() {
        let dir = theta_runtime::tempdir::TempDir::new("library-test");
        let file = dir.join("structures.json").to_string_lossy().to_string();
        call("structure", &json!({"structure": "50,30,20", "name": "Mine/Sit and go", "save_to": file})).unwrap();
        let list = call("structures", &json!({"library": file})).unwrap();
        assert_eq!(list.json["structures"][0]["path"], "Mine/Sit and go");
        assert_eq!(list.json["structures"][0]["payouts"], json!([50.0, 30.0, 20.0]));

        let file = dir.join("ranges.json").to_string_lossy().to_string();
        call("saved_ranges", &json!({"file": file, "add_name": "6max/UTG open", "add_range": "22+, ATs+"})).unwrap();
        let list = call("saved_ranges", &json!({"file": file})).unwrap();
        assert_eq!(
            list.json["ranges"],
            json!([{"path": "6max/UTG open", "name": "UTG open", "range": "22+, ATs+", "combos": 94.0}])
        );
        assert!(call("saved_ranges", &json!({"file": file, "add_name": "x"})).is_err());
    }

    #[test]
    fn export_of_a_solved_hand() {
        let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 50,
                          "export": {"format": "csv", "action": 1}});
        let csv = call("nash", &hand).unwrap().json["export"]["content"].as_str().unwrap().to_string();
        assert!(csv.starts_with("Hand,Played,EV\n22,1.000,"));
        assert_eq!(csv.lines().count(), 170);
        // The page needs HRC's template, which is not in the repository.
        if theta_library::export::template().is_ok() {
            let mut page = hand.clone();
            page["export"] = json!({"title": "SB push", "action": 1});
            let html = call("nash", &page).unwrap().json["export"]["content"].as_str().unwrap().to_string();
            assert!(html.contains("<h2>SB push</h2>") && html.matches("<td class=").count() == 169);
        }
        // A Monte Carlo hand: the EVs are those sampled at the node.
        let mut mc = hand.clone();
        mc["engine"] = json!("monte_carlo");
        mc["iterations"] = json!(20000);
        mc["threads"] = json!(1);
        let csv = call("nash", &mc).unwrap().json["export"]["content"].as_str().unwrap().to_string();
        assert!(csv.starts_with("Hand,Played,EV\n22,") && csv.lines().count() == 170);
    }
}
