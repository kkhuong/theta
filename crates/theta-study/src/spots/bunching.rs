//! The `bunching` argument of `postflop_solve` and `postflop_solve_multiway`: the folded players'
//! ranges and how their cards weight the solve (theta-postflop's `bunching` module).
//!
//! ```json
//! "bunching": {"folded": [{"seat": "U8", "range": "..."}, ...]}           // explicit ranges
//! "bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20} // default table
//! "bunching": {"from_gtow": {"file": "full_8max_20bb.json", "line": "F-F-F-F-F-R2-F-C"}}
//! ```
//! plus `"method"` (`marginal` default, `separable`, `exact`) and `"counting"` (`"auto"`,
//! `"exact"` = groups of three, `{"groups": g}`, `{"samples": n}`). `"bunching": "none"` (or `method: "none"`): off.
//!
//! **Left out** (the owner 2026-12-24: on by default): a solve that knows who folded, and with what ranges, models it with
//! the marginal method; otherwise it solves without and says so ([`why_none`]). What a solve can know by itself is the
//! preflop line of its two ranges ([`from_ranges`]: both read from one saved GTO Wizard tree at the line that closes the
//! betting) or the `seats` argument ([`from_seats`]: where the players of typed ranges sat; the charts give the folds).
//! Whoever builds a spot from a preflop line (the app's flop after a preflop line, My Hands) gives the folded
//! ranges, or the reason there are none ([`none_because`]). Never seats guessed from two typed ranges.
//! [`resolve`] writes the method into the arguments, so the solve cache's key and a save's settings hold it; a save of
//! before, without one, was solved with `separable` ([`of_a_save`]).
//!
//! Moved from theta-api in refactor phase 6 with the postflop sessions. `from_preflop` reads the line of a saved or
//! live Monte Carlo hand, which are theta-api's sessions: it goes through the host ([`crate::host::preflop_line`]).

pub(crate) mod argument;

use theta_runtime::error::{Context, Error};
use theta_runtime::fault::said;
use argument::{Around, Counted, Doubt, How, InATree, Info, Note, Used, Who, Word};
use serde::Deserialize;
use super::run::Info as Said;
use serde_json::{json, Value};
use theta_postflop::bunching::{chart_fold, misdealt_share, never_dealt, range_from_classes, Bunching, BunchingMethod, Counting};
use theta_preflop::positions::{self, Position, NAMES};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;

pub fn schema() -> Value {
    json!({
        "type": ["object", "string"], "additionalProperties": false,
        "description": "The bunching effect: the cards of the players who folded before the flop are not random. \"none\": off. Left out: on \
                        (method marginal) when both ranges come from one saved GTO Wizard tree at the line that closes the betting \
                        ({\"gtow\": {file, line, actor}}: the line says who folded) or seats says where the two sat, else off, and the answer's bunching says why. Otherwise give the folded players' \
                        folding ranges one of three ways: folded (explicit), default (theta's 8-max table from GTO Wizard ChipEV trees, BB ante 1bb, \
                        10-100bb) or from_gtow (a saved GTO Wizard tree and the preflop line). Every terminal is weighted by the folded players' \
                        chance of holding none of its cards. Theta kernel only (not the Pio algorithms). Also from_preflop: a solved preflop hand's line.",
        "properties": {
            "folded": {"type": "array", "description": "Each folded player: {seat (a name, for the report), range}. range: range text (\"22-55,A2o-A8o\", \
                       weights as \"AKo:0.5\"), {\"combos\": [1326 weights]}, {\"classes\": [169 weights, grid order AA AKs .. 22]} or {\"gtow\": {..}}. \
                       Ranges must be suit-symmetric (the same weight for every combo of a class).",
                       "items": {"type": "object", "additionalProperties": false, "required": ["range"],
                                 "properties": {"seat": {"type": "string"}, "range": {}}}},
            "default": {"type": "string", "enum": ["8max"], "description": "theta's default folding ranges (with in_pot and depth_bb): seats before the \
                        opener (the first seat in in_pot) folded when folded to; seats after it not in the pot folded facing its open."},
            "players": {"type": "integer", "minimum": 2, "maximum": 9, "description": "With default: players dealt in (default 8, or 9 with U9 in the pot). Fewer: only their seats, counted back from the BB (6: LJ HJ CO BTN SB BB). U9 plays as the charts' U8."},
            "raiser": {"type": "string", "description": "With default: the seat that raised first (default: the first seat in in_pot; with limped: nobody). Seats behind it folded facing its open, the others as if folded to (behind a limper: as facing that seat's open)."},
            "limped": {"type": "boolean", "description": "With default: somebody limped in before any raise. The charts have no limped pots: the seats behind the limper fold as they do to its open."},
            "three_bettor": {"type": "string", "description": "With default, a 3-bet pot: the seat that 3-bet. The seats behind it folded to two raises, nearly every hand, not the charts' folds to an open: they are left out."},
            "left_out": {"type": "array", "items": {"type": "string"}, "description": "With default: seats that folded after putting chips in (an opener that folded to a 3-bet): the charts do not know their hands, so their cards stay random."},
            "dead_sb": {"type": "boolean", "description": "With default: nobody sits in the small blind (players counts the others)."},
            "in_pot": {"type": "array", "items": {"type": "string"}, "description": "With default: the seats that saw the flop, our names (U9 U8 U7 LJ HJ CO BTN SB BB)."},
            "depth_bb": {"type": "number", "description": "With default: effective stack in big blinds (the nearest table: 10 15 20 25 30 40 50 60 80 100)."},
            "from_gtow": {"type": "object", "additionalProperties": false, "required": ["file", "line"],
                          "properties": {"file": {"type": "string", "description": "A GTO Wizard tree saved by poker-coach (kk/1)."},
                                         "line": {"type": "string", "description": "The preflop line to the flop, GTO Wizard codes (\"F-F-F-F-F-R2-F-C\"): every F is a folded player, with the range it folds there."}}},
            "from_preflop": {"type": "object", "additionalProperties": false, "required": ["file"],
                             "properties": {"file": {"type": "string", "description": "A solved preflop hand (nash's save, .hrcz, or a viewer save .hrcv), or \"live:<id>\"."},
                                            "node": {"description": "The decision (number or line, as the bunching operation's --node)."},
                                            "action": {"type": "integer", "description": "One of its actions (the node below it), as the bunching operation's --action."}},
                             "description": "The line of a solved preflop hand to the flop: every player who folded on it, with the range that folds there (the product of his strategies along the line)."},
            "reason": {"type": "string", "description": "With method none: why it is off, when that was not the user's choice (kept in the spot and shown in the answer)."},
            "by_default": {"type": "boolean", "description": "The method is the program's choice, not the user's (theta fills it in where no method is named): 2-way turns and rivers with folds too narrow for marginal are then solved with exact (a method you name stays)."},
            "read_from": {"type": "object", "description": "In a save's settings: what kind of source the folded ranges were read from, and its line (theta fills it in; the ranges themselves are kept, never a path)."},
            "method": {"type": "string", "enum": ["marginal", "separable", "exact", "none"], "description": "marginal (default): each hand's own weight, \
                       ~1.1x the time per iteration on GPUs and on Apple silicon; on other CPUs 1.35x on flops, 1.8x on turns and 2.2x on rivers (solves without have a faster river walk there), all but ~1% of what ignoring bunching loses; separable: also the pairs of cards between \
                       the two hands, ~5x the time, CPU only; exact: a weight per hand pair and board, right whatever the folds, 10-100x the time (more with wider ranges), CPU and GPU; \
                       none: off. Multiway is always marginal."},
            "counting": {"description": "\"auto\" (default: exact up to 3 folded players, sampled deals beyond: 500,000 for marginal, 4 M for separable and multiway), \"exact\" (exact groups of 3, \
                         independent of each other), {\"groups\": 1..3} or {\"samples\": n}."}
        }
    })
}

/// Weights per class in theta-preflop's class order (theta-library, saved hands) as a range.
fn classes_to_range(c: &[f64]) -> Result<Range, String> {
    let mut grid = vec![0.0; 169];
    for (k, &w) in c.iter().enumerate() {
        let name = theta_library::gtow::class(k);
        let gi = (0..169)
            .find(|&g| theta_postflop::range::grid_class_name(g / 13, g % 13) == name)
            .ok_or(format!("class {name}"))?;
        grid[gi] = w.clamp(0.0, 1.0);
    }
    Ok(range_from_classes(&grid)?)
}

/// Parse a range of a folded player.
fn range(v: &Value) -> Result<Range, String> {
    #[derive(serde::Deserialize)]
    struct Weights {
        combos: Option<Vec<f64>>,
        classes: Option<Vec<f64>>,
        gtow: Option<crate::gtow::Source>,
    }
    let given = match (v, v.as_object().and_then(|m| m.keys().next())) {
        (Value::Object(m), Some(way)) if m.len() == 1 => Weights::deserialize(v).map_err(|e| format!("{way}: {e}"))?,
        _ => Weights { combos: None, classes: None, gtow: None },
    };
    let w: Vec<f64> = match (v, given) {
        (Value::String(t), _) => theta_library::gtow::range_from_text(t)?,
        (_, Weights { combos: Some(w), .. }) => w,
        (_, Weights { classes: Some(c), .. }) => return Ok(range_from_classes(&c)?),
        (_, Weights { gtow: Some(src), .. }) => crate::gtow::weights(&src)?,
        _ => return Err("a folded range: text, {\"combos\": [1326]}, {\"classes\": [169]} or {\"gtow\": {..}}".into()),
    };
    if w.len() != 1326 || w.iter().any(|x| !(0.0..=1.0).contains(x)) {
        return Err("a folded range: 1326 weights in [0, 1]".into());
    }
    Ok(Range(w.iter().map(|&x| x as f32).collect()))
}

/// The method a `bunching` argument asks for (None: off); `marginal` when it names none.
pub fn method(v: &Value) -> Result<Option<BunchingMethod>, String> {
    How::of(v).map(|h| h.method())
}

/// The ways to name the folded players.
const SOURCES: [&str; 4] = ["folded", "default", "from_gtow", "from_preflop"];

/// The `bunching` of a spot whose preflop line nobody folded on: off, with its own reason ([`why_none`]).
pub const NOBODY: &str = "nobody folded";

/// Whether a `bunching` says that nobody folded, as a call says it ([`NOBODY`]) or as it is kept.
pub fn nobody_folded(v: &Value) -> bool {
    How::of(v).is_ok_and(|h| h.method().is_none() && h.reason.as_deref() == Some(argument::NOBODY_FOLDED))
}

/// A `bunching` that is off for a reason of its own, not by the user's choice.
pub fn none_because(why: &str) -> Value {
    json!({"method": "none", "reason": why})
}

/// Whether a `bunching` object is on but names no folded players (a method alone).
pub(crate) fn names_nobody(v: &Value) -> bool {
    v.as_object().is_some_and(|m| !SOURCES.iter().any(|k| m.contains_key(*k))) && !matches!(method(v), Ok(None))
}

/// Whether the folded players count by a method that the program chose.
pub(super) fn is_the_programs(v: &Value) -> bool {
    How::of(v).is_ok_and(|h| h.by_default && h.method().is_some())
}

/// What a `bunching` argument says of the play before the flop, for a file's summary.
#[derive(Default)]
pub(super) struct Before {
    pub line: Option<String>,
    pub raised: bool,
    pub three_bet: bool,
    pub limped: bool,
}

pub(super) fn before_the_flop(v: &Value) -> Before {
    // (One that cannot be read is refused by the solve and on opening.)
    let who = Who::read(v).unwrap_or_default();
    Before { line: who.read_from.and_then(|n| n.line), raised: who.raiser.is_some(), three_bet: who.three_bettor.is_some(), limped: who.limped == Some(true) }
}

/// Whether a `bunching` argument asks for bunching with method `m` (an argument that does not parse asks for none: the
/// solve gives its error).
pub fn is(v: Option<&Value>, m: BunchingMethod) -> bool {
    v.is_some_and(|v| How::of(v).is_ok_and(|h| h.is(m)))
}

pub fn method_name(m: BunchingMethod) -> String {
    format!("{m:?}").to_lowercase()
}

/// The `bunching` a spot without one is solved with, from its unresolved arguments: both ranges read from one saved GTO
/// Wizard tree at one line, which ends the preflop betting with only these two left, so the line's folds are the folded
/// players ([`NOBODY`]: a 2-way line). None: who folded is not known. The Pio algorithms promise Pio's
/// numbers: never.
pub(crate) fn from_ranges(spot: &Value) -> Option<Value> {
    let spot = Around::deserialize(spot).ok().filter(may_default)?;
    let source = |r: Option<Value>| -> Option<[String; 3]> {
        let g = InATree::deserialize(&r?).ok()?.gtow;
        let text = |s: Option<String>| s.map(|s| s.trim().to_string());
        Some([text(g.file)?, text(g.line).filter(|l| !l.is_empty())?, text(g.actor)?])
    };
    let ranges: Vec<Option<Value>> = match spot.players {
        Some(p) => p.into_iter().map(|p| p.range).collect(),
        None => vec![spot.oop_range, spot.ip_range],
    };
    let named: Vec<[String; 3]> = ranges.into_iter().map(source).collect::<Option<_>>()?;
    let [file, line, _] = named.first()?.clone();
    let live: Vec<&str> = named.iter().map(|x| x[2].as_str()).collect();
    if live.len() < 2 || named.iter().any(|x| x[0] != file || x[1] != line) || (1..live.len()).any(|i| live[..i].contains(&live[i])) {
        return None;
    }
    // The file's own errors are the ranges' to give.
    let tree = theta_library::gtow::Tree::load(&file).ok()?;
    // The betting is over, and everyone but these folded. A saved tree may lack spots (rare lines are not read), so a
    // line without a spot does not say so by itself: every seat of the tree has acted on the line, and those left have
    // answered its last raise.
    if tree.spots.iter().any(|s| s.line == line) {
        return None;
    }
    let codes: Vec<&str> = line.split('-').collect();
    let actors: Vec<&str> = (0..codes.len())
        .map(|k| tree.spots.iter().find(|s| s.line == codes[..k].join("-")).map(|s| s.actor.as_str()))
        .collect::<Option<_>>()?;
    let last = |who: &str| actors.iter().rposition(|a| *a == who);
    if tree.spots.iter().any(|s| last(&s.actor).is_none()) {
        return None;
    }
    let raise = codes.iter().rposition(|c| c.starts_with('R')).unwrap_or(0);
    let in_pot = |who: &str| last(who).is_some_and(|k| codes[k] != "F" && k >= raise);
    let folded = actors.iter().filter(|a| last(a).is_some_and(|k| codes[k] == "F")).count();
    let others = tree.spots.iter().any(|s| !live.contains(&s.actor.as_str()) && last(&s.actor).is_some_and(|k| codes[k] != "F"));
    if !live.iter().all(|w| in_pot(w)) || others {
        return None;
    }
    Some(if folded == 0 { json!(NOBODY) } else { json!({"from_gtow": {"file": file, "line": line}}) })
}

/// Why a solve runs without bunching (`run.bunching`'s reason), from its resolved arguments.
pub fn why_none(bunching: Option<&Value>, theta_kernel: bool) -> String {
    match bunching.filter(|b| !b.is_null()).map(|b| How::of(b).ok().and_then(|h| h.reason)) {
        Some(Some(why)) => return why,
        Some(None) => "off (asked for)",
        None if !theta_kernel => "Pio's algorithms do not model it",
        None => "who folded before the flop is not known: give seats (oop, ip) and big_blind, or bunching",
    }
    .into()
}

/// A saved spot opens with the bunching it was solved with, without the names no solve read.
pub fn keep_solved(spot: &mut Value) {
    // (Until 2026-12-27 a call's unknown names were passed over, and kept in its file: it opens as it was solved.)
    if let Some(b) = spot.get_mut("bunching") {
        let all = schema();
        let drop_from = |v: &mut Value, schema: &Value| {
            let names: Vec<String> = strangers(v, schema).cloned().collect();
            names.iter().for_each(|k| drop(v.as_object_mut().and_then(|m| m.shift_remove(k))));
        };
        drop_from(b, &all);
        b.get_mut("folded").and_then(Value::as_array_mut).into_iter().flatten().for_each(|f| drop_from(f, &all["properties"]["folded"]["items"]));
    }
}

/// The names `v` has and `schema` has not.
fn strangers<'a>(v: &'a Value, schema: &'a Value) -> impl Iterator<Item = &'a String> {
    v.as_object().into_iter().flat_map(|m| m.keys()).filter(|k| schema["properties"].get(k.as_str()).is_none())
}

/// Refuses a name in a `bunching` argument that nobody reads, and a value of another kind that would be passed over.
fn known(v: &Value) -> Result<(), String> {
    let all = schema();
    let of = |v: &Value, schema: &Value, at: &str| match strangers(v, schema).next() {
        Some(k) => Err(format!("{at}: unknown field `{k}` ({})", schema["properties"].as_object().unwrap().keys().cloned().collect::<Vec<_>>().join(", "))),
        None => Ok(()),
    };
    of(v, &all, "bunching")?;
    for (k, inner) in v.as_object().into_iter().flatten() {
        let (schema, at) = (&all["properties"][k.as_str()], format!("bunching.{k}"));
        match inner {
            Value::Array(l) if schema["items"].is_object() => l.iter().enumerate().try_for_each(|(i, x)| of(x, &schema["items"], &format!("{at}[{i}]")))?,
            _ if schema["properties"].is_object() => of(inner, schema, &at)?,
            _ => {}
        }
    }
    if v.is_object() { Who::read(v).map(drop) } else { Ok(()) }
}

/// Refuses a `bunching` of a file that no solve could read.
pub fn check(v: &Value) -> Result<(), String> {
    known(v)?;
    let how = How::of(v)?;
    if how.method().is_none() {
        return Ok(());
    }
    if let Some(c) = how.counting.filter(|c| !matches!(c, Counted::By(_)) && c.deals().is_none()) {
        return Err(format!("counting: {}: auto, exact or {{samples}}", json!(c)));
    }
    if how.method.is_none() {
        return Err("missing field `method`".into());
    }
    folded(v).map(drop)
}

/// The settings of a saved spot, as it was solved.
pub fn of_a_save(spot: &mut Value) {
    crate::inputs::without_paths(spot);
    keep_solved(spot);
}

/// What a file made with a line of the saved hand `file` says of it (`file_notes::Notes::from_preflop`): the id of its solve, and the line as every file
/// writes one. Null for a hand that is not saved as .theta.
fn the_hand(file: &str, steps: &[theta_preflop::mc::bunching::Step]) -> Option<Value> {
    #[derive(serde::Deserialize)]
    struct Solve {
        id: String,
    }
    use theta_preflop::betting::ActionKind;
    let summary = theta_runtime::stored::read_summary(&mut std::fs::File::open(file).ok()?).ok()?;
    let Solve { id } = Solve::deserialize(&summary).ok()?;
    let line: Vec<String> = steps.iter().map(|s| match s.action.kind {
        ActionKind::Fold => "f".into(),
        ActionKind::Check => "x".into(),
        ActionKind::Call => "c".into(),
        ActionKind::Raise => format!("b{}", theta_postflop::line::chips(s.action.grain.chips(s.action.amount))),
    }).collect();
    let index = theta_save::native::Index::read(&mut std::fs::File::open(file).ok()?).ok()?;
    Some(json!({"id": id, "line": line.join("-"), "fingerprint": theta_save::inputs::built_as(&index.settings)}))
}

/// Replaces the files a `bunching` argument names (`from_gtow`, `from_preflop`, a folded range from a GTO Wizard file)
/// by the folded ranges they give, as `folded` with `read_from` for the note ([`crate::inputs`]), and writes the method.
pub(crate) fn resolve(v: &mut Value) -> Result<(), String> {
    known(v)?;
    let how = How::of(v)?;
    let Some(m) = how.method() else {
        // A reason stays with the spot: a save opened again must not read as the user's choice.
        if v != NOBODY {
            *v = how.reason.map_or(json!("none"), |why| none_because(&why));
        }
        return Ok(());
    };
    // The program's choice of method, not the user's: none named, or the calling program says so.
    let own = how.by_default || how.method.is_none();
    if let Some(o) = v.as_object_mut() {
        o.shift_remove("by_default");
    }
    let who = Who::read(v)?;
    // A line on which the charts know no folded seat: off, and the spot says why.
    if who.default.is_some() {
        let (known, note) = folded(v)?;
        if known.is_empty() {
            *v = if note.left_out.is_some() { none_because(ONLY_UNKNOWN) } else { json!(NOBODY) };
            return Ok(());
        }
    }
    v["method"] = json!(method_name(m));
    if own {
        v["by_default"] = json!(true);
    }
    let map = v.as_object_mut().ok_or("bunching: an object")?;
    if m == BunchingMethod::Marginal && !map.contains_key("counting") {
        map.insert("counting".into(), json!("auto"));
    }
    // (In place: whoever listed the folds finds them as they were typed.)
    for f in map.get_mut("folded").and_then(Value::as_array_mut).into_iter().flatten().filter_map(|f| f.get_mut("range")) {
        crate::inputs::resolve_range(f).map_err(|e| format!("bunching.folded: {e}"))?;
    }
    if who.from_gtow.is_none() && who.from_preflop.is_none() {
        return Ok(());
    }
    let (folded, note) = folded(v)?;
    // Both sources give a weight per class, the same for its combos: `combos` holds the very numbers (f32 as f64).
    let folded: Vec<Value> = folded.iter().map(|(seat, r)| json!({"seat": seat, "range": {"combos": r.0}})).collect();
    let map = v.as_object_mut().ok_or("bunching: an object")?;
    map.shift_remove("from_gtow");
    map.shift_remove("from_preflop");
    map.insert("folded".into(), Value::Array(folded));
    map.insert("read_from".into(), json!(note));
    Ok(())
}

/// A preflop line by its seats, for the charts (`bunching.default`): who is dealt in, who is in the pot, who raised first,
/// who 3-bet. 
struct SeatLine {
    dealt: Vec<Position>,
    in_pot: Vec<Position>,
    raiser: Option<Position>,
    three_bettor: Option<Position>,
    /// The first seat that limped in, where somebody did before any raise.
    limper: Option<Position>,
    left_out: Vec<Position>,
}

impl SeatLine {
    fn of(who: &Who, in_pot: &[String]) -> Result<SeatLine, String> {
        let at = |s: &str| Position::read(s).map_err(|e| format!("bunching: {e}"));
        let one = |k: &str, s: &Option<String>| s.as_deref().map(|s| Position::read(s).map_err(|e| format!("bunching.{k}: {e}"))).transpose();
        let (limped, dead) = (who.limped.unwrap_or(false), who.dead_sb.unwrap_or(false));
        let mut pot: Vec<Position> = in_pot.iter().map(|s| at(s)).collect::<Result<_, _>>()?;
        pot.sort_unstable();
        pot.dedup();
        if pot.len() < 2 {
            return Err("bunching.in_pot: name at least two seats in the pot".into());
        }
        let left_out: Vec<Position> = who.left_out.iter().flatten().map(|s| at(s)).collect::<Result<_, _>>()?;
        let n = who.players.unwrap_or(if pot[0] == Position::U9 { 9 } else { 8 });
        if !(2..=9 - dead as usize).contains(&n) {
            return Err(format!("bunching.players: 2 to {}", 9 - dead as usize));
        }
        let dealt: Vec<Position> = Position::ALL.into_iter().skip(9 - n - dead as usize).filter(|&s| !(dead && s == Position::SB)).collect();
        let raiser = one("raiser", &who.raiser)?.or(if limped { None } else { Some(pot[0]) });
        let three_bettor = one("three_bettor", &who.three_bettor)?;
        for &s in pot.iter().chain(&left_out).chain(&raiser).chain(&three_bettor) {
            if !dealt.contains(&s) {
                return Err(format!("bunching: {} is no seat of a {n}-handed table ({})", s.name(), dealt.iter().map(|k| k.name()).collect::<Vec<_>>().join(" ")));
            }
        }
        if raiser == Some(Position::BB) && !limped {
            return Err("bunching: the BB cannot open".into());
        }
        // They raised, so they are in the pot or folded later with chips in: any other seat is a slip.
        for (k, s) in [("raiser", raiser), ("three_bettor", three_bettor)] {
            if let Some(s) = s.filter(|s| !pot.contains(s) && !left_out.contains(s)) {
                return Err(format!("bunching.{k}: {} is neither in the pot nor in left_out", s.name()));
            }
        }
        if three_bettor.is_some_and(|t| raiser.is_none_or(|r| r == t)) {
            return Err("bunching.three_bettor: a seat other than the first raiser's".into());
        }
        // (The BB does not limp. One that limped and folded later is among `left_out`.)
        let limper = pot.iter().chain(&left_out).copied().filter(|&s| s != Position::BB && limped).min();
        Ok(SeatLine { dealt, in_pot: pot, raiser, three_bettor, limper, left_out })
    }

    /// Whether the charts have the range a folded seat folded: not one that put chips in first, and none behind a 3-bettor
    /// (those fold nearly every hand, close to random cards; the charts' folds to an open there are worse than none:
    /// results/bunching_default_2026-12-24, the review). Nor the BB in an unraised pot: it had nothing to fold to before the flop.
    fn charted(&self, s: Position) -> bool {
        !self.left_out.contains(&s) && self.raiser != Some(s) && self.three_bettor != Some(s) && self.behind_3bet(s).is_none() && !(s == Position::BB && self.raiser.is_none())
    }

    /// The 3-bettor a seat first acted behind. (A limper that 3-bets, or the blinds' 3-bet of a late open: nobody first acts behind it.)
    fn behind_3bet(&self, s: Position) -> Option<Position> {
        self.three_bettor.filter(|&t| s > t && self.raiser.is_some_and(|r| r < t))
    }

    fn folded(&self) -> impl Iterator<Item = Position> + '_ {
        self.dealt.iter().copied().filter(|s| !self.in_pot.contains(s))
    }

    /// The folded seats the charts know, each with the seat whose open it faced (None: folded to). Behind a limper: as facing
    /// that seat's open. The charts have no limped pots, and with the folds of an unopened pot there a strategy can lose more
    /// than with no bunching at all (results/bunching_everywhere_2026-12-24, "Limped pots").
    fn known(&self) -> Vec<(&'static str, Option<&'static str>)> {
        let faced = |s: Position| self.raiser.filter(|&r| r < s).or(self.limper.filter(|&l| l < s));
        self.folded().filter(|&s| self.charted(s)).map(|s| (s.name(), faced(s).map(Position::name))).collect()
    }

    /// The folded seats they do not know, whose cards stay random.
    fn unknown(&self) -> Vec<String> {
        self.folded().filter(|&s| !self.charted(s)).map(|s| s.name().to_string()).collect()
    }
}

/// Why the charts have no folded range at all for a line whose folded seats are all unknown.
pub(crate) const ONLY_UNKNOWN: &str = "everyone who folded had put chips in or faced a 3-bet, and the charts have no range for that";

/// Whether the charts know any folded seat of a `bunching.default` line (an error of the line: no).
pub(crate) fn charts_know(v: &Value) -> bool {
    folded(v).is_ok_and(|f| !f.0.is_empty())
}

/// `postflop_solve`'s `seats`: where the players of two typed ranges sat, so that the charts can say who folded.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Seats {
    #[serde(default)]
    pub oop: Option<String>,
    #[serde(default)]
    pub ip: Option<String>,
    #[serde(default)]
    pub in_pot: Option<Vec<String>>,
    #[serde(default)]
    pub players: Option<usize>,
    #[serde(default)]
    pub depth_bb: Option<f64>,
    #[serde(default)]
    pub pot_type: Option<PotType>,
    #[serde(default)]
    pub raiser: Option<String>,
    #[serde(default)]
    pub three_bettor: Option<String>,
    #[serde(default)]
    pub left_out: Option<Vec<String>>,
    #[serde(default)]
    pub dead_sb: Option<bool>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum PotType {
    Auto,
    Limped,
    Raised,
    #[serde(rename = "3bet")]
    ThreeBet,
}

impl Seats {
    /// The two players in the pot, who acts first after the flop first; None where these seats do not say both. `at_the_table`: as [`Seats::check`]'s.
    pub(super) fn of_two(&self, at_the_table: Option<usize>) -> Option<[String; 2]> {
        match (&self.oop, &self.ip) {
            (Some(oop), Some(ip)) => Some([oop.to_uppercase(), ip.to_uppercase()]),
            _ => in_order(self.in_pot.as_deref()?, self.players.or(at_the_table)),
        }
    }

    /// Whether they say who is in the pot.
    fn names_somebody(&self) -> bool {
        self.in_pot.is_some() || self.oop.is_some() || self.ip.is_some()
    }

    /// The table they say.
    pub fn table(&self) -> positions::Table {
        positions::Table { dealt_in: self.players, dead_sb: self.dead_sb.unwrap_or(false) }
    }

    /// Refuses a seat the table does not have, more players than were dealt in, and OOP and IP the wrong way round. `at_the_table`: [`super::icm::dealt_in`].
    pub(super) fn check(&self, at_the_table: Option<usize>) -> Result<(), Error> {
        let lists = [&self.in_pot, &self.left_out].into_iter().flatten().flatten();
        let all = [&self.oop, &self.ip, &self.raiser, &self.three_bettor].into_iter().flatten().chain(lists);
        let strange = all.into_iter().find_map(|s| Position::read(s).err().map(|unknown| (s, unknown)));
        let of = |s: &String| [("oop", &self.oop), ("ip", &self.ip), ("raiser", &self.raiser), ("three_bettor", &self.three_bettor)].iter().find(|(_, x)| x.as_ref() == Some(s)).map_or("in_pot, left_out", |x| x.0);
        if let Some((s, unknown)) = strange {
            return Err(Error::from(unknown).context(of(s)));
        }
        let mut table = self.table();
        // (A table of more players may be one short of its seats: a list of the others can leave some out.)
        table.dealt_in = table.dealt_in.or(at_the_table.filter(|&n| n == 2));
        let two = self.two();
        table.check_order(&two).map_err(|e| wrong_seats("oop, ip", e))?;
        self.check_pot(table, &two)
    }

    /// The seats of `oop` and `ip`.
    pub(super) fn two(&self) -> [Option<Position>; 2] {
        [&self.oop, &self.ip].map(|s| Position::of(s.as_deref()?))
    }

    /// Refuses an `in_pot` with more players than were dealt in at `table`, a seat it does not have, or others than the `players` (`None`: whose seats nobody
    /// knows).
    pub fn check_pot(&self, table: positions::Table, players: &[Option<Position>]) -> Result<(), Error> {
        let Some(names) = &self.in_pot else { return Ok(()) };
        let in_pot: Vec<Position> = names.iter().map(|s| Position::read(s)).collect::<Result<_, _>>().context("in_pot")?;
        table.check_seats(&in_pot).and_then(|()| table.check_in_pot(&in_pot, players)).map_err(|e| wrong_seats("in_pot", e))
    }
}

/// Refuses folds (`bunching`) that name others in the pot than the `players` of `table`, as [`Seats::check_pot`]. (Names no table has are `bunching`'s to refuse.)
pub fn check_pot_of_folds(bunching: Option<&Value>, table: positions::Table, players: &[Option<Position>]) -> Result<(), Error> {
    let in_pot = bunching.filter(|b| b.is_object()).and_then(|b| Who::read(b).ok()?.in_pot).unwrap_or_default();
    match in_pot.iter().map(|s| Position::of(s)).collect::<Option<Vec<_>>>() {
        Some(in_pot) if !in_pot.is_empty() => table.check_in_pot(&in_pot, players).map_err(|e| wrong_seats("bunching.in_pot", e)),
        _ => Ok(()),
    }
}

/// What is wrong with the seats at `place` of a call, for a program and in the app's words.
pub fn wrong_seats(place: &str, e: positions::WrongSeats) -> Error {
    use positions::WrongSeats::*;
    let fault = match e {
        OutOfOrder { first: Position::SB, later: Position::BB, dealt_in: None } => said::seats_order_of_the_blinds(),
        OutOfOrder { .. } | NoRoom { .. } => said::seats_order(),
        _ => said::seats_of_the_table(),
    };
    fault.error(format!("{place}: {e}")).caused_by(e)
}

pub fn seats_schema() -> Value {
    let seat = |d: &str| json!({"type": "string", "enum": NAMES, "description": d});
    json!({
        "type": "object", "additionalProperties": false,
        "description": "Who sat where before the flop. With typed ranges this is how the bunching effect knows the folded players: their ranges come from Theta's 8-max charts (bunching's default). \
                        Not needed when bunching, or two {\"gtow\"} ranges at one line, name them.",
        "properties": {
            "oop": seat("The out-of-position player's seat."),
            "ip": seat("The in-position player's seat."),
            "in_pot": {"type": "array", "items": {"type": "string", "enum": NAMES}, "description": "In place of oop and ip: every seat that saw the flop (3-way pots)."},
            "players": {"type": "integer", "minimum": 2, "maximum": 9, "description": "Players dealt in. Left out: the table's (table_stacks, or other_stacks and the pot's) when the spot has one, else 8 (9 with U9 in the pot)."},
            "depth_bb": {"type": "number", "exclusiveMinimum": 0, "description": "The effective stack before the flop, in big blinds: it picks the chart. Left out: by the spot's stack, pot and big_blind."},
            "pot_type": {"type": "string", "enum": ["auto", "limped", "raised", "3bet"], "default": "auto",
                         "description": "auto: from the pot in big blinds per player in it (up to 2 limped, from 5 a 3-bet pot). In a 3-bet pot the later seat 3-bet unless three_bettor says otherwise."},
            "raiser": seat("The seat that raised first (default: the first seat in the pot)."),
            "three_bettor": seat("The seat that 3-bet."),
            "left_out": {"type": "array", "items": {"type": "string", "enum": NAMES}, "description": "Seats that folded after putting chips in."},
            "dead_sb": {"type": "boolean", "description": "Nobody sat in the small blind: in table_stacks the place before the big blind is then the button's. Three or more players: without it, and without a player called BTN there, that place is the small blind's."}
        }
    })
}

/// The `bunching` that a spot's `seats` say; None without them (or in a mode without bunching). An error: seats that no
/// table has, or no way to tell the stacks' depth.
pub(crate) fn from_seats(spot: &Value) -> Result<Option<Value>, String> {
    let Ok(around) = Around::deserialize(spot) else { return Ok(None) };
    let given = match &around.seats {
        Value::Null => None,
        v if v.is_object() => Some(theta_runtime::words::part::<Seats>(v).map_err(|e| format!("seats.{e}").replacen("seats.unknown", "seats: unknown", 1))?),
        _ => return Err("seats: an object (oop, ip)".into()),
    };
    let named = super::blinds::Blinds::of(spot);
    // (What the call says beside, who sat in the small blind, is said of the table's places.)
    let of_the_table = || seats_of_table(&around, given.as_ref());
    let s = match &given {
        Some(given) if given.names_somebody() => given.clone(),
        Some(_) | None => match of_the_table() {
            Some(_) if !named.as_ref().is_ok_and(|b| b.named) => return Ok(None),
            Some(seats) => seats,
            None if given.is_none() => return Ok(None),
            None => return Err("seats: oop and ip (or in_pot)".into()),
        },
    };
    let mut pot: Vec<&str> = match (&s.in_pot, &s.oop, &s.ip) {
        (Some(v), ..) => v.iter().map(String::as_str).collect(),
        (None, Some(oop), Some(ip)) => vec![oop, ip],
        _ => return Err("seats: oop and ip (or in_pot)".into()),
    };
    let at = |x: &str| Position::read(x).map_err(|e| format!("seats: {e}"));
    for x in &pot {
        at(x)?;
    }
    pot.sort_by_key(|x| Position::of(x));
    if pot.len() < 2 || pot.windows(2).any(|w| w[0].eq_ignore_ascii_case(w[1])) {
        return Err("seats: two players in one seat".into());
    }
    // Stacks before the flop: what is behind and an even share of the pot; the second biggest stack is the effective one.
    let pot_chips = around.pot.ok_or("seats: the spot has no pot")?;
    let stack = match &around.players {
        Some(p) => {
            let mut x: Vec<f64> = p.iter().filter_map(|q| q.stack).collect();
            x.sort_by(|a, b| b.total_cmp(a));
            *x.get(1).ok_or("seats: the spot has no stacks")?
        }
        None => around.stack.ok_or("seats: the spot has no stack")?,
    } + pot_chips / pot.len() as f64;
    let blinds = named?;
    let (depth, pot_bb) = match (s.depth_bb.filter(|x| *x > 0.0), blinds.named) {
        (Some(depth), false) => (depth, pot_chips * depth / stack),
        (depth, true) => (depth.unwrap_or(stack / blinds.big), pot_chips / blinds.big),
        // (A spot in chips read at the default blinds would take the charts of thousands of big blinds.)
        (None, false) => return Err("seats: give the spot's small_blind and big_blind (in chips), or depth_bb: the charts go by the stacks before the flop".into()),
    };
    let each_bb = pot_bb / pot.len() as f64;
    let first = pot[0];
    let last = pot[pot.len() - 1];
    let players = s.players.or_else(|| {
        // The tournament's table, where the spot has it: every seat, or the others beside the pot's.
        let count = |l: &Option<Vec<Value>>| l.as_ref().map(Vec::len).filter(|n| *n > 0);
        let table = around.table.as_ref();
        let all = table.and_then(|t| count(&t.table_stacks)).or(count(&around.table_stacks));
        let n = all.or_else(|| Some(table.and_then(|t| count(&t.other_stacks)).or(count(&around.others))? + pot.len()))?;
        // Never fewer seats than the first one in the pot needs.
        Some(n.min(9).max(9 - at(first).ok()? as usize))
    });
    if players == Some(2) {
        return Ok(may_default(&around).then(|| json!(NOBODY)));
    }
    let kind = match s.pot_type.unwrap_or(PotType::Auto) {
        PotType::Auto if s.three_bettor.is_some() => PotType::ThreeBet,
        PotType::Auto if each_bb <= LIMPED_EACH_BB && s.raiser.is_none() => PotType::Limped,
        PotType::Auto if each_bb >= THREE_BET_EACH_BB => PotType::ThreeBet,
        PotType::Auto => PotType::Raised,
        said => said,
    };
    let who = Who {
        default: Some("8max".into()),
        in_pot: Some(pot.iter().map(|x| x.to_string()).collect()),
        depth_bb: Some((depth * 1e3).round() / 1e3),
        players,
        raiser: s.raiser.clone(),
        left_out: s.left_out.clone(),
        dead_sb: s.dead_sb,
        limped: (kind == PotType::Limped).then_some(true),
        three_bettor: (kind == PotType::ThreeBet).then(|| s.three_bettor.clone().unwrap_or(last.into())),
        ..Who::default()
    };
    let mut out = who.argument();
    out["by_default"] = json!(true);
    out["read_from"] = json!(Note::of("seats"));
    // An error of the line (a seat the table does not have) is given even where the mode leaves bunching off.
    folded(&out).map_err(|e| e.replacen("bunching", "seats", 1))?;
    Ok(may_default(&around).then_some(out))
}

/// The seats of a spot's two players, OOP and IP, where its settings name them: `seats`, a tournament table's places, or the folds' `in_pot`. Also where bunching is off.
pub(super) fn two_seats(typed: Option<&super::SolveArgs>) -> crate::worst_gain::Seats {
    let a = typed?;
    if let Some(two) = a.seats.as_ref().and_then(|seats| seats.of_two(a.at_the_table())) {
        return Some(two);
    }
    let places = |t: &super::icm::TableArgs| {
        let (n, two) = (t.table_stacks.as_ref()?.len(), t.seats?);
        named_places(&two, positions::Table::of_two_places(a.seats.as_ref().and_then(|s| s.dead_sb), n, two[1]))
    };
    let table = a.table.as_ref().filter(|_| a.blinds().is_ok_and(|b| b.named)).and_then(places).unwrap_or_default();
    let folds = a.bunching.as_ref().filter(|b| b.is_object()).and_then(|b| Who::read(b).ok()?.in_pot);
    let dealt_in = a.seats.as_ref().and_then(|s| s.players).or(a.at_the_table());
    [table.in_pot, folds].into_iter().flatten().find_map(|pot| in_order(&pot, dealt_in))
}

/// The names of two seats in the order they act after the flop (`dealt_in`: [`Position::after_flop`]); None: not two, or no seats.
fn in_order(pot: &[String], dealt_in: Option<usize>) -> Option<[String; 2]> {
    let [a, b] = pot else { return None };
    let mut two = [Position::of(a)?, Position::of(b)?];
    two.sort_by_key(|p| p.after_flop(dealt_in));
    Some(two.map(|p| p.name().to_string()))
}

/// The `seats` of a spot whose tournament table says where the players sit (`table.table_stacks` with `table.seats`, or 3-way
/// `table_stacks` with every player's `seat`), with what `given` says beside: where the blinds are named they turn the folded players on by themselves, at a
/// depth nobody guessed.
fn seats_of_table(spot: &Around, given: Option<&Seats>) -> Option<Seats> {
    let dead_sb = given.and_then(|s| s.dead_sb);
    let seats = match &spot.players {
        Some(players) => {
            let (n, places) = (spot.table_stacks.as_ref().map(Vec::len).filter(|&n| n > 0)?, players.iter().map(|p| p.seat).collect::<Option<Vec<_>>>()?);
            let names: Vec<Option<Position>> = players.iter().map(|p| positions::Table::default().named(p.name.as_deref()?)).collect();
            named_places(&places, positions::Table::of_places(dead_sb, n, &places, &names))
        }
        None => {
            let table = spot.table.as_ref()?;
            let places = <[usize; 2]>::try_from(table.seats.clone()?).ok()?;
            named_places(&places, positions::Table::of_two_places(dead_sb, table.table_stacks.as_ref()?.len(), places[1]))
        }
    }?;
    let given = given.cloned().unwrap_or_default();
    Some(Seats { in_pot: seats.in_pot, players: seats.players, dead_sb: seats.dead_sb, ..given })
}

/// Who sits at the places `places` of `table`, in preflop order, the big blind last.
fn named_places(places: &[usize], table: positions::Table) -> Option<Seats> {
    let (n, dead) = (table.dealt_in?, table.dead_sb);
    if n + usize::from(dead) > 9 || places.iter().any(|&p| p >= n) {
        return None;
    }
    let names = places.iter().map(|&p| Some(Position::at(p, n, dead)?.name().to_string())).collect::<Option<_>>()?;
    Some(Seats { in_pot: Some(names), players: Some(n), dead_sb: Some(dead), ..Seats::default() })
}

/// The pot per player in it, in big blinds, that `seats.pot_type` auto reads as limped (up to) and as 3-bet (from). A limped pot
/// has at most 4 for two players (1bb of antes and the small blind in it), a min-raise and a call at least 4.5; a 3-bet pot
/// at 15bb about 11, a raise to 3 and a call at most 8.5.
const LIMPED_EACH_BB: f64 = 2.0;
const THREE_BET_EACH_BB: f64 = 5.0;

/// Whether a spot may take bunching nobody asked for: not with Pio's algorithms, which promise another program's numbers.
fn may_default(spot: &Around) -> bool {
    is_theta(spot.algorithm.as_deref())
}

fn is_theta(algorithm: Option<&str>) -> bool {
    algorithm.is_none_or(|a| a == "theta")
}

/// The folded players `(seat, range)` and a note on where they came from.
fn folded(v: &Value) -> Result<(Vec<(String, Range)>, Note), String> {
    let who = Who::of(v)?;
    if let Some(p) = &who.from_preflop {
        let file = p.file.as_deref().ok_or("bunching.from_preflop.file: a saved hand (.hrcz / .hrcv) or \"live:<id>\"")?;
        let node = p.node.as_ref().map(|v| v.as_str().map_or_else(|| v.to_string(), String::from)).unwrap_or_default();
        let (b, names, line) = crate::host::preflop_line(file, &node, p.action)?;
        let mut out = vec![];
        for (k, step) in b.steps.iter().enumerate() {
            if step.action.kind != theta_preflop::betting::ActionKind::Fold {
                continue;
            }
            let player = step.action.player;
            // The folding range: the product of the player's strategies along the line, the fold included.
            let mut reach = vec![1.0f64; 169];
            for s in b.steps[..=k].iter().filter(|s| s.action.player == player) {
                for (r, &x) in reach.iter_mut().zip(&s.strategy) {
                    *r *= x;
                }
            }
            out.push((names.get(player as usize).cloned().unwrap_or(format!("P{player}")), classes_to_range(&reach)?));
        }
        return Ok((out, Note { line: Some(line), hand: Some(json!(the_hand(file, &b.steps))), ..Note::of("from_preflop") }));
    }
    if let Some(list) = who.folded {
        let mut out = vec![];
        for (i, f) in list.into_iter().enumerate() {
            let seat = f.seat.unwrap_or(format!("folded {}", i + 1));
            let r = range(&f.range.ok_or(format!("bunching.folded[{i}]: no range"))?).map_err(|e| theta_runtime::fault::said::folded_range(&seat, &e).text(format!("bunching.folded[{i}]: {e}")))?;
            out.push((seat, r));
        }
        // Ranges read from a file before (`resolve`) keep the note of where they came from.
        return Ok((out, who.read_from.unwrap_or(Note::of("folded"))));
    }
    if let Some(table) = &who.default {
        let in_pot = who.in_pot.as_ref().ok_or("bunching.default needs in_pot (e.g. [\"BTN\", \"BB\"])")?;
        let depth = who.depth_bb.ok_or("bunching.default needs depth_bb")?;
        let line = SeatLine::of(&who, in_pot)?;
        let (mut f, mut d) = (vec![], depth);
        for (seat, raiser) in line.known() {
            let (r, at) = chart_fold(table, depth * crate::defaults::now().chart_depth, raiser, seat)?;
            d = at;
            f.push((seat.to_string(), r));
        }
        let left_out = Some(line.unknown()).filter(|l| !l.is_empty());
        let note = "GTO Wizard custom trees, 8-max ChipEV, equal stacks, BB ante 1bb";
        return Ok((f, Note { table: Some(table.clone()), depth_bb: Some(d), note: Some(note.into()), left_out, ..Note::of("default") }));
    }
    let g = who.from_gtow.as_ref();
    let file = g.and_then(|g| g.file.as_deref()).ok_or("bunching.from_gtow.file")?;
    let line = g.and_then(|g| g.line.as_deref()).ok_or("bunching.from_gtow.line")?;
    let tree = theta_library::gtow::Tree::load(file)?;
    let mut out = vec![];
    for (actor, classes) in tree.folded_on_line(line)? {
        let c: Vec<f64> = (0..169).map(|k| classes[k] as f64).collect();
        out.push((actor, classes_to_range(&c)?));
    }
    Ok((out, Note { line: Some(line.into()), ..Note::of("from_gtow") }))
}

// ---------------------------------------------------------------- narrow folds

/// Where the marginal method can no longer be trusted: the share of the deals it gives to the wrong hands
/// (theta-cards' `misdealt_share`), per pair of players in the pot. Set on 15,285 random spots, chips and payouts, 2-way and 3-way, and 495 lines
/// of real charts (results/bunching_everywhere_2026-12-24): Theta's charts never pass 0.4 %; under 0.5 % the EVs were within 0.31 % of the
/// pot in 99 spots of 100, above it the error is about as large as the share.
const NARROW_SHARE: f64 = 0.005;

/// The same on a flop whose folded ranges the user typed (or read from a file one by one): of 50 random spots with a share of 0.2 to 0.5 %
/// some had EVs off by up to 1.17 % of the pot. The charts' folds and those of a preflop line stay at [`NARROW_SHARE`]: with them marginal
/// was within 0.06 % of the pot of exact on flops.
const NARROW_SHARE_TYPED_FLOP: f64 = 0.002;

/// Whether a resolved `bunching` lists its folded ranges by hand: not the charts' (`default`), nor a line's (`from_gtow`,
/// `from_preflop`, which [`resolve`] turns into `folded` with `read_from`).
fn typed(v: &Value) -> bool {
    Who::read(v).is_ok_and(|w| w.folded.is_some() && w.read_from.is_none())
}

/// What a solve does whose folds are too narrow for the marginal method. **The one place to change**:
/// `Exact` solves a 2-way turn or river with `exact` instead, and warns on a flop (too slow) and in 3-way pots (none there).
#[derive(Clone, Copy, PartialEq, Debug)]
#[allow(dead_code)]
enum OnNarrow {
    Warn,
    Exact,
}
/// (The owner, 2026-12-24: exact by itself on rivers and turns, a warning only on flops.)
const ON_NARROW: OnNarrow = OnNarrow::Exact;

/// How far a solve with the marginal method can be trusted ([`narrow`]).
pub struct Narrow {
    share: f64,
    players: usize,
    /// Cards on the board.
    cards: usize,
    /// [`typed`] folds.
    typed: bool,
    /// Why `exact`, to be used by itself here, could not run.
    pub refused: Option<String>,
}

/// The measure for a resolved `bunching` and the live ranges (1326 weights each); None: another method, or none. The tables it counts
/// are the solve's own ([`build`] keeps them).
pub fn narrow(v: &Value, board: &str, live: &[Vec<f32>]) -> Result<Option<Narrow>, String> {
    // (Exact's own weights see what cannot be dealt.)
    if live.len() == 2 && is(Some(v), BunchingMethod::Exact) {
        return Ok(None);
    }
    let (tables, _) = build(v, board, live.len() > 2)?;
    let hands: Vec<Vec<((u8, u8), f32)>> =
        live.iter().map(|w| w.iter().enumerate().filter(|x| *x.1 > 0.0).map(|(i, &x)| (theta_postflop::cards::combo_cards(i), x)).collect()).collect();
    let cards = parse_board(board)?;
    let lists: Vec<&[((u8, u8), f32)]> = hands.iter().map(Vec::as_slice).collect();
    // Every deal of the marginal weights is one that cannot come (AK against KQ on a king with KK folded).
    if live.len() == 2 && never_dealt(&tables, &cards, lists[0], lists[1]) {
        let why = "the folded players always hold a card that one of the two needs";
        return Err(super::said::no_deal_folded(2, why).text(format!("bunching: no pair of live hands can be dealt on this board: {why}")));
    }
    if live.len() == 2 && !is(Some(v), BunchingMethod::Marginal) {
        return Ok(None);
    }
    let share = misdealt_share(&tables, &cards, &lists);
    Ok(Some(Narrow { share, players: live.len(), cards: cards.len(), typed: typed(v), refused: None }))
}

/// A player's range as the engine has it (1326 weights, theta's combo order), before the tree is built.
fn live_range(e: &mut super::Engine, who: &str) -> Result<Vec<f32>, String> {
    let text = e.cmd(&format!("show_range {who}"))?;
    let w: Vec<f32> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if w.len() == super::NUM_COMBOS { Ok(w) } else { Err(format!("the {who} range: {} weights", w.len())) }
}

/// [`narrow`] for a 2-way spot whose ranges are set in the engine.
pub(super) fn narrow_of(v: &Value, board: &str, e: &mut super::Engine) -> Result<Option<Narrow>, String> {
    let live = [live_range(e, "OOP")?, live_range(e, "IP")?];
    narrow(v, board, &live)
}

/// Sets the weights of a resolved `bunching` in the engine; `estimate` (its cost) becomes the whole report on them.
pub(super) fn set(v: &Value, board: &str, e: &mut super::Engine, estimate: &mut Value) -> Result<Info, String> {
    if !is(Some(v), BunchingMethod::Exact) {
        drop_large(None);
    }
    let (tables, info) = build(v, board, false)?;
    e.check_deals_weighed(&tables)?;
    e.set_bunching(&tables)?;
    let mut whole = json!(info);
    if let (Some(i), Some(m)) = (whole.as_object_mut(), estimate.as_object()) {
        for (k, v) in m {
            i.entry(k.clone()).or_insert(v.clone());
        }
    }
    *estimate = whole;
    Ok(info)
}

impl Narrow {
    fn over(&self) -> bool {
        let limit = if self.typed && self.cards == 3 { NARROW_SHARE_TYPED_FLOP } else { NARROW_SHARE };
        self.share > limit * (self.players * (self.players - 1) / 2) as f64
    }

    /// The `bunching` to solve with in place of `v` ([`ON_NARROW`]); None: `v` as it is.
    pub fn instead(&self, v: &Value) -> Option<Value> {
        self.instead_by(v, ON_NARROW)
    }

    fn instead_by(&self, v: &Value, on: OnNarrow) -> Option<Value> {
        // `marginal` by the user's own word stays (`resolve` keeps `by_default` on the others).
        (on == OnNarrow::Exact && self.over() && self.players == 2 && self.cards > 3 && How::of(v).is_ok_and(|h| h.by_default)).then(|| {
            let mut v = v.clone();
            v["method"] = json!("exact");
            v["counting"] = json!("auto");
            v
        })
    }

    /// Why a solve took `exact` by itself ([`Narrow::instead`]).
    pub fn why_exact(&self) -> String {
        format!("exact by itself: the players who folded often held cards both of you need, and the fast method could be off here by about {} % of the pot", self.about())
    }

    /// The measure for the run report's `bunching`, and the warning where the method is unsure.
    pub(super) fn doubt(&self) -> Doubt {
        Doubt {
            misdealt_share: Some((self.share * 1e5).round() / 1e5),
            // (A refusal over memory ends with the whole estimate.)
            why_not_exact: self.refused.as_ref().and_then(|why| Some(why.split(" Estimate: ").next()?.into())),
            warning: self.over().then(|| self.text()),
            exploitability: self.over().then(|| "against the approximate model, not the true deals".into()),
        }
    }

    /// [`Narrow::doubt`] into the `bunching` of an estimate or a multiway answer.
    pub fn report(&self, used: &mut Value) {
        if let (Some(used), Value::Object(doubt)) = (used.as_object_mut(), json!(self.doubt())) {
            used.extend(doubt);
        }
    }

    fn about(&self) -> String {
        let pct = self.share * 100.0;
        if pct >= 10.0 { format!("{pct:.0}") } else { format!("{pct:.1}") }
    }

    fn text(&self) -> String {
        let about = self.about();
        let then = match (self.players, self.cards) {
            _ if self.refused.is_some() => " Method \"exact\" could not run here.",
            (2, 3) => " Method \"exact\" is right, but slow from a flop.",
            (2, _) => " Use method \"exact\".",
            _ => " (3 and more players have no exact method.)",
        };
        let you = if self.players == 2 { "both of you need" } else { "several of you need" };
        format!("The players who folded often held cards {you}. EVs here can be off by about {about} % of the pot, and the exploitability shown does not see it.{then}")
    }
}

/// Which saved preflop hand the folds of a resolved `bunching` came from (null: none).
pub(super) fn from_hand(v: &Value) -> Value {
    #[derive(Deserialize)]
    struct ReadFrom {
        read_from: Option<Note>,
    }
    ReadFrom::deserialize(v).ok().and_then(|r| r.read_from?.hand).unwrap_or_default()
}

/// [`of_run`] for a multiway answer.
pub fn used(info: Option<&Info>, why: &str) -> Value {
    json!(of_run(info, why))
}

/// The run report's `bunching`: what was used (`info` = the estimate's, which [`build`] filled), or none and why.
pub(super) fn of_run(info: Option<&Info>, why: &str) -> Used {
    let Some(Info { note, folded, method, counting, .. }) = info else {
        return Used { method: "none".into(), reason: Some(why.into()), ..Used::default() };
    };
    Used::of(note.clone(), folded.clone(), method.clone(), json!(counting))
}

/// [`of_run`] for a set of solves from one resolved spot (a flop report), whose own runs are not kept.
pub fn used_by(spot: &Value) -> Value {
    json!(of_solves(spot))
}

pub(crate) fn of_solves(spot: &Value) -> Used {
    #[derive(serde::Deserialize)]
    struct Solved {
        algorithm: Option<String>,
        bunching: Option<Value>,
    }
    let Ok(Solved { algorithm, bunching }) = Solved::deserialize(spot) else { return of_run(None, "") };
    let on = bunching.as_ref().and_then(|b| Some((How::of(b).ok()?, folded(b).ok()?)));
    match on.and_then(|(how, folds)| Some((how.method()?, how.counting, folds))) {
        Some((m, counting, (f, note))) => Used::of(note, f.into_iter().map(|x| x.0).collect(), method_name(m), json!(counting)),
        None => of_run(None, &why_none(bunching.as_ref(), is_theta(algorithm.as_deref()))),
    }
}

/// The flops of a report whose `bunching_warning` says that the folds are too narrow, as a line of a text answer.
pub fn narrow_flops_text(flops: &[String]) -> String {
    format!("bunching unsure (the players who folded often held cards both players need, so EVs can be off): {}", flops.join(", "))
}

/// A solve's lines of text on bunching: [`used_text`], the warning, and why it took exact by itself.
pub(super) fn run_text(u: &Used) -> String {
    [Some(u.text()), u.doubt.warning.as_ref().map(|w| format!("warning: {w}")), u.why_exact.clone()].into_iter().flatten().map(|l| format!("\n{l}")).collect()
}

/// What a resolved `bunching` adds to a solve, for its estimate.
pub(super) struct Cost {
    /// Held beside the tree: the weights on every board and the folded players' tables.
    pub held: u64,
    /// The most the building of those tables takes, before the tree exists.
    pub building: u64,
    /// Of that, what a small solve still has in memory when it runs: the marginal method's sums of the sampled deals (one table a thread), or its joint tables. The
    /// allocator keeps the freed blocks (a Mac's river held 47 MB more than without, 2026-12-26). The exact method's are smaller than what it then keeps.
    pub freed: u64,
    /// Counting the folded players' cards, before the first iteration.
    pub seconds: f64,
    /// Time per iteration against the same solve without.
    pub time_factor: f64,
    /// Why `exact` cannot run (its weights over `THETA_BUNCHING_EXACT_MB`).
    pub refused: Option<String>,
}

pub(super) fn cost(v: Option<&Value>, hands: [usize; 2], board_len: usize) -> Result<Cost, String> {
    let Some(v) = v else { return Ok(Cost { held: 0, building: 0, freed: 0, seconds: 0.0, time_factor: 1.0, refused: None }) };
    let (folds, how) = (folded(v)?.0.len(), How::of(v)?);
    let method = how.method().ok_or("bunching is off")?;
    let e = theta_postflop::bunching::estimate_game(folds, method, hands, board_len);
    let sampled = Bunching::estimate_sampled(folds);
    // Counted by sampled deals where the call says so (or, above three folds, by itself).
    let tables = if how.counting.is_some_and(|c| c.deals().is_some()) { &sampled } else { &e.tables };
    Ok(Cost { held: e.weight_bytes + tables.kept_bytes, building: tables.peak_bytes, freed: if method == BunchingMethod::Exact { 0 } else { tables.peak_bytes }, seconds: e.tables.seconds, time_factor: e.time_factor, refused: e.refused })
}

/// [`cost`] of the method that will run ([`settle`]'s choice, without solving), for a spot whose ranges are set in `e`; `v` as given, off too.
pub(super) fn expected_cost(v: Option<&Value>, board: &str, e: &mut super::Engine, hands: [usize; 2], cards: usize) -> Result<Cost, String> {
    let v = v.filter(|b| matches!(method(b), Ok(Some(_))));
    let instead = v.filter(|b| may_switch(b, cards)).map(|b| Ok::<_, String>(narrow_of(b, board, e)?.and_then(|n| n.instead(b)))).transpose()?.flatten();
    match instead.map(|b| cost(Some(&b), hands, cards)).transpose()? {
        Some(c) if c.refused.is_none() => Ok(c),
        _ => cost(v, hands, cards),
    }
}

/// The program's own marginal counts up to three folded players exactly, which takes 240 MB for a moment: over the solve's memory limit it
/// samples deals, as it does for more players.
pub(super) fn sampled_where_tight(v: &Value, limit_mb: f64) -> Option<Value> {
    let how = How::of(v).ok()?;
    let auto = how.by_default && how.counting == Some(Counted::By(Word::Auto)) && how.is(BunchingMethod::Marginal);
    let c = auto.then(|| cost(Some(v), [0, 0], 5).ok()).flatten()?;
    (c.building as f64 / 1e6 > limit_mb).then(|| {
        let mut v = v.clone();
        v["counting"] = json!({"samples": theta_postflop::bunching::auto_samples(BunchingMethod::Marginal)});
        v
    })
}

/// The method a solve (or its estimate) runs with ([`settle`]).
pub(super) enum Settled {
    /// The answer, solved with exact by itself.
    Exact(Box<(super::Spot, Said)>),
    /// As given; how narrow the folds are, where that was measured.
    AsGiven(Option<Narrow>),
}

/// Measures the folds of the spot whose ranges are set in `e`, and solves (or estimates) with exact where [`Narrow::instead`] says so. An
/// estimate needs the measure only where it can change the method; a save keeps the method it was solved with.
pub(super) fn settle(v: &Value, a: &super::SolveArgs, e: &mut super::Engine, cards: usize, handle: Option<&str>) -> Result<Settled, String> {
    if a.estimate_only && (a.saved || !may_switch(v, cards)) {
        return Ok(Settled::AsGiven(None));
    }
    let mut n = narrow_of(v, &a.board, e)?;
    if let Some((n, instead)) = n.as_mut().filter(|_| !a.saved).and_then(|n| n.instead(v).map(|b| (n, b))) {
        // Where exact cannot run (its weights over the memory limit, say) the cheap method does, with the warning.
        match super::build_and_solve(&super::SolveArgs { bunching: Some(instead), ..a.clone() }, handle) {
            Ok((_, Said::Counted { estimate })) if a.estimate_only && estimate.cannot_run.is_some() => n.refused = estimate.cannot_run,
            Ok((spot, mut info)) => {
                match &mut info {
                    Said::Counted { estimate } => estimate.bunching["why_exact"] = json!(n.why_exact()),
                    Said::Solved(s) => s.run.bunching.iter_mut().for_each(|b| b.why_exact = Some(n.why_exact())),
                }
                return Ok(Settled::Exact(Box::new((spot, info))));
            }
            Err(why) => n.refused = Some(why),
        }
    }
    Ok(Settled::AsGiven(n))
}

/// Whether [`Narrow::instead`] can turn `v` into exact on a board of `cards` cards: an estimate measures the folds only then.
pub(super) fn may_switch(v: &Value, cards: usize) -> bool {
    ON_NARROW == OnNarrow::Exact && cards > 3 && How::of(v).is_ok_and(|h| h.by_default && h.is(BunchingMethod::Marginal))
}

/// The hands each folded player of a resolved `bunching` may hold (none without one): what a check of the cards needs,
/// without the tables [`build`] counts.
pub(super) fn folded_hands(v: Option<&Value>) -> Result<Vec<Vec<u64>>, String> {
    let Some(v) = v.filter(|v| !matches!(method(v), Ok(None))) else {
        return Ok(vec![]);
    };
    let ranges: Vec<Range> = folded(v)?.0.into_iter().map(|(_, r)| r).collect();
    if ranges.len() > Bunching::MAX_FOLDED {
        return Err(format!("at most {} folded players", Bunching::MAX_FOLDED));
    }
    let hands = theta_postflop::bunching::hand_masks(&ranges);
    match hands.iter().position(Vec::is_empty) {
        Some(i) => Err(format!("folded range {} is empty", i + 1)),
        None => Ok(hands),
    }
}

/// What bunching will cost (`estimate`), from the folded players' count and the method.
pub fn estimate(v: &Value, hands: [usize; 2], board_len: usize) -> Result<Value, String> {
    let (f, _) = folded(v)?;
    let method = method(v)?.ok_or("bunching is off")?;
    let e = theta_postflop::bunching::estimate_game(f.len(), method, hands, board_len);
    let seats: Vec<Value> = f.iter().map(|(s, r)| json!({"seat": s, "combos": (r.combos() * 10.0).round() / 10.0})).collect();
    Ok(json!({
        "folded": f.len(), "seats": seats, "method": method_name(method),
        "tables_bytes_peak": e.tables.peak_bytes, "tables_seconds": e.tables.seconds,
        "weights_bytes": e.weight_bytes, "time_factor": e.time_factor, "refused": e.refused,
    }))
}

/// The last tables built, by folded ranges, model, counting and flop: spots on the same flop
/// (turns and rivers of one study, a re-solve) reuse them.
static CACHE: std::sync::Mutex<Vec<(u64, std::sync::Arc<Bunching>)>> = std::sync::Mutex::new(Vec::new());
const CACHE_SIZE: usize = 8;
/// Tables larger than this (exact's, up to 370 MB; exact counts of three folded players are 2 MB) are kept one at a time, and only
/// until a solve with another method.
const CACHE_LARGE: u64 = 32 << 20;

/// Drops the large tables but the one of `keep`.
fn drop_large(keep: Option<u64>) {
    CACHE.lock().unwrap().retain(|(k, b)| Some(*k) == keep || b.memory_bytes() <= CACHE_LARGE);
}

fn key(ranges: &[Range], method: BunchingMethod, counting: Counting, flop: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for r in ranges {
        for x in &r.0 {
            x.to_bits().hash(&mut h);
        }
    }
    format!("{method:?} {counting:?}").hash(&mut h);
    let mut f = flop[..3].to_vec();
    f.sort_unstable();
    f.hash(&mut h);
    h.finish()
}

/// How a `bunching` argument has the folded hands counted.
fn counting(how: &How) -> Result<Counting, String> {
    Ok(match &how.counting {
        None | Some(Counted::By(Word::Auto)) => crate::defaults::now().deals.map_or(Counting::Auto, Counting::Sampled),
        Some(Counted::By(Word::Exact)) => Counting::Groups(3),
        Some(Counted::Groups { groups }) => Counting::Groups(groups.as_u64().filter(|g| (1..=3).contains(g)).ok_or("counting.groups: 1 to 3")? as usize),
        Some(c @ Counted::Samples { .. }) => Counting::Sampled(c.deals().filter(|n| *n > 0).ok_or("counting.samples: a count above 0")?),
        Some(Counted::Unread(_)) => return Err("bunching.counting: \"auto\", \"exact\", {\"groups\": g} or {\"samples\": n}".into()),
    })
}

/// Who folded with which hands, the method and the count of a `bunching` argument, nothing left to fill in (`resolved` saves it).
pub(super) fn in_full(v: &Value, many: bool) -> Result<(Vec<(String, Range)>, String, Counting), String> {
    let (folded, _) = folded(v)?;
    let how = How::of(v)?;
    let method = how.method().ok_or("bunching is off")?;
    let method = if many { BunchingMethod::Marginal } else { method };
    let counting = match counting(&how)? {
        Counting::Auto if many && folded.len() > 3 => Counting::Sampled(theta_postflop::bunching::DEFAULT_SAMPLES),
        Counting::Auto if folded.len() > 3 && method != BunchingMethod::Exact => Counting::Sampled(theta_postflop::bunching::auto_samples(method)),
        Counting::Auto => Counting::Groups(3),
        c => c,
    };
    Ok((folded, method_name(method), counting))
}

/// Build the tables for a spot on `board`; `multiway` forces the marginal model.
pub fn build(v: &Value, board: &str, multiway: bool) -> Result<(std::sync::Arc<Bunching>, Info), String> {
    let (f, note) = folded(v)?;
    let how = How::of(v)?;
    let method = how.method().ok_or("bunching is off")?;
    let method = if multiway { BunchingMethod::Marginal } else { method };
    let counting = counting(&how)?;
    let cards = parse_board(board)?;
    if !(3..=5).contains(&cards.len()) {
        return Err(theta_runtime::fault::said::board("The board has the wrong number of cards.").text(format!("bunching: the board '{board}' has {} cards: 3 to 5", cards.len())));
    }
    // Three players and more: the long solves keep the finer count (and the numbers of their older saves).
    let counting = if multiway && counting == Counting::Auto && f.len() > 3 { Counting::Sampled(theta_postflop::bunching::DEFAULT_SAMPLES) } else { counting };
    let ranges: Vec<Range> = f.iter().map(|x| x.1.clone()).collect();
    let t0 = std::time::Instant::now();
    let k = key(&ranges, method, counting, &cards);
    let cached = CACHE.lock().unwrap().iter().find(|(x, _)| *x == k).map(|(_, b)| b.clone());
    let b = match cached {
        Some(b) => b,
        None => {
            // Not two large tables at a time.
            if method == BunchingMethod::Exact {
                drop_large(None);
            }
            let b = std::sync::Arc::new(Bunching::build(&ranges, &cards, method, counting)?);
            let mut c = CACHE.lock().unwrap();
            if c.len() >= CACHE_SIZE {
                c.remove(0);
            }
            c.push((k, b.clone()));
            b
        }
    };
    if b.rho_mask(cards.iter().fold(0u64, |m, &c| m | 1 << c)) == 0.0 {
        return Err(theta_runtime::fault::said::folded_board().text(format!("bunching: the folded players hold a card of the board {board} on every deal: this board cannot come with these folded ranges")));
    }
    let counting = match b.counting() {
        Counting::Sampled(n) => format!("sampled ({n} deals)"),
        Counting::Groups(_) if b.is_exact_count() => "exact".to_string(),
        Counting::Groups(_) => format!("exact groups {:?}, independent of each other", b.groups()),
        Counting::Auto => "auto".into(),
    };
    let folded = f.into_iter().map(|x| x.0).collect();
    let info = Info { note, folded, method: method_name(method), counting, tables_bytes: b.memory_bytes(), build_seconds: (t0.elapsed().as_secs_f64() * 1000.0).round() / 1000.0 };
    Ok((b, info))
}

#[cfg(test)]
mod narrow_tests {
    use super::*;

    fn measure(folded: &str, board: &str, live: &[&str]) -> Narrow {
        let v = json!({"folded": [{"seat": "HJ", "range": folded}], "method": "marginal"});
        narrow(&v, board, &live.iter().map(|t| Range::parse(t).unwrap().0).collect::<Vec<_>>()).unwrap().unwrap()
    }

    /// The reviewer's spot (theta-clear-errors: EV 78.3 shown for 67.8), and folds that are wide.
    #[test]
    fn narrow_folds_are_told_from_wide_ones() {
        let (river, turn, flop) = ("Kh7d2c5s9h", "Kh7d2c5s", "Kh7d2c");
        for (board, says) in [(river, "Use method \"exact\""), (turn, "Use method \"exact\""), (flop, "slow from a flop")] {
            let n = measure("KK", board, &["AK,88", "KQ,66"]);
            assert!(n.over() && n.text().contains(says) && n.text().contains("11 %"), "{board}: {} {}", n.share, n.text());
            let doubt = n.doubt();
            assert!(doubt.warning.is_some() && doubt.exploitability.is_some());
        }
        let wide = measure("22-66,A2o-A9o,K2o-KJo,Q2o-QTo,J2o-J9o,T2o-T8o,92o-97o,82o-86o,72o-76o,62o-65o", river, &["22+,A2s+,KTs+,ATo+", "22-JJ,A2s-AJs,K5s+,Q8s+,KTo+"]);
        let doubt = wide.doubt();
        assert!(!wide.over() && doubt.warning.is_none() && doubt.misdealt_share.unwrap() > 0.0, "{}", wide.share);
        let three = measure("KK", river, &["AK,88", "KQ,66", "JJ,TT"]);
        assert!(three.over() && three.text().contains("no exact method"), "{}", three.text());
    }

    /// Typed folds on a flop are held to a stricter share than the charts' and a line's; on a turn or river all are alike.
    #[test]
    fn typed_folds_on_a_flop_are_warned_of_sooner() {
        let typed_of = |b: Value| typed(&b);
        let list = json!([{"seat": "HJ", "range": "KK"}]);
        assert!(typed_of(json!({"folded": list})));
        assert!(!typed_of(json!({"folded": list, "read_from": {"source": "from_gtow", "line": "F-R2-F-C"}})));
        assert!(!typed_of(json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "read_from": {"source": "seats"}})));
        assert!(!typed_of(json!({"from_gtow": {"file": "x", "line": "F"}})));
        let over = |share: f64, players: usize, cards: usize, typed: bool| Narrow { share, players, cards, typed, refused: None }.over();
        let between = (NARROW_SHARE_TYPED_FLOP + NARROW_SHARE) / 2.0;
        assert!(over(between, 2, 3, true) && !over(between, 2, 3, false));
        assert!(!over(between, 2, 4, true) && !over(between, 2, 5, true));
        assert!(!over(NARROW_SHARE_TYPED_FLOP * 0.9, 2, 3, true) && over(NARROW_SHARE * 1.1, 2, 3, false) && over(NARROW_SHARE * 1.1, 2, 5, true));
        // Three players: three pairs.
        assert!(!over(NARROW_SHARE_TYPED_FLOP * 2.0, 3, 3, true) && over(NARROW_SHARE_TYPED_FLOP * 3.1, 3, 3, true));
    }

    /// The switch to exact, when it is thrown: 2-way turns and rivers only, only where the folds are narrow.
    #[test]
    fn the_switch_is_one_place() {
        let v = json!({"folded": [{"seat": "HJ", "range": "KK"}], "method": "marginal", "counting": "auto", "by_default": true});
        let by = |board: &str, live: &[&str], on| measure("KK", board, live).instead_by(&v, on).map(|v| v["method"].clone());
        let two = ["AK,88", "KQ,66"];
        assert_eq!(by("Kh7d2c5s9h", &two, OnNarrow::Exact), Some(json!("exact")));
        assert_eq!(by("Kh7d2c5s", &two, OnNarrow::Exact), Some(json!("exact")));
        assert_eq!(by("Kh7d2c", &two, OnNarrow::Exact), None);
        assert_eq!(by("Kh7d2c5s9h", &["AK,88", "KQ,66", "JJ"], OnNarrow::Exact), None);
        assert_eq!(by("Kh7d2c5s9h", &["88", "66"], OnNarrow::Exact), None);
        assert_eq!(by("Kh7d2c5s9h", &two, OnNarrow::Warn), None);
        // Marginal by the user's own word stays.
        let mut mine = v.clone();
        mine.as_object_mut().unwrap().remove("by_default");
        assert_eq!(measure("KK", "Kh7d2c5s9h", &two).instead(&mine), None);
        assert!(measure("KK", "Kh7d2c5s9h", &two).instead(&v).is_some());
    }
}

#[cfg(test)]
mod argument_tests {
    use super::*;

    /// The names the readers know are the ones a call may have: one in the schema alone would be taken and passed over.
    #[test]
    fn the_readers_know_every_name_of_the_schema() {
        let read = json!({"folded": [], "default": "8max", "in_pot": [], "depth_bb": 1, "players": 2, "raiser": "CO", "left_out": [], "dead_sb": true, "limped": true, "three_bettor": "BB",
                          "from_gtow": {"file": "f", "line": "F"}, "from_preflop": {"file": "f", "node": 1, "action": 1}, "read_from": {}});
        let mut names: Vec<String> = Who::read(&read).unwrap().argument().as_object().unwrap().keys().cloned().collect();
        names.extend(["method", "counting", "by_default", "reason"].map(String::from));
        names.sort();
        let mut all: Vec<String> = schema()["properties"].as_object().unwrap().keys().cloned().collect();
        all.sort();
        assert_eq!(names, all);
    }

    /// One thing wrong at a time in arguments that are right: a name nobody knows and a value of another kind are refused, by name.
    #[test]
    fn a_misspelled_name_or_another_kind_is_refused() {
        let folds = json!({"folded": [{"seat": "HJ", "range": "KK"}], "method": "marginal", "counting": "auto", "by_default": true});
        let charts = json!({"default": "8max", "in_pot": ["CO", "BB"], "depth_bb": 20, "players": 8, "raiser": "CO", "left_out": ["HJ"], "dead_sb": false, "limped": false, "method": "exact"});
        for right in [folds, charts] {
            check(&right).unwrap();
            theta_runtime::words::each_wrong(&right, &mut |at, what, v| {
                let refused = check(v).is_err();
                assert!(refused || !matches!(what, "unknown" | "of another kind") || at.is_empty(), "{at} {what}: {v}");
            });
        }
        assert_eq!(check(&json!({"default": "8max", "in_pot": ["CO", "BB"], "depth_b": 20, "method": "exact"})).unwrap_err().split(" (").next(), Some("bunching: unknown field `depth_b`"));
        assert_eq!(check(&json!({"default": "8max", "in_pot": ["CO", "BB"], "method": "exact"})).unwrap_err(), "bunching.default needs depth_bb");
    }
}

#[cfg(test)]
mod seat_tests {
    use super::*;

    #[test]
    fn the_two_seats_of_a_spot() {
        let two = |mut v: Value| {
            v.as_object_mut().unwrap().extend(json!({"board": "Ks7d2c", "pot": 1, "stack": 1, "oop_range": "AA", "ip_range": "KK"}).as_object().unwrap().clone());
            two_seats(Some(&crate::parse(&v).unwrap())).map(|s| s.join(" "))
        };
        let is = |s: &str| Some(s.to_string());
        assert_eq!(two(json!({"seats": {"oop": "BB", "ip": "btn"}, "bunching": "none"})), is("BB BTN"));
        assert_eq!(two(json!({"seats": {"oop": "BB", "ip": "SB", "players": 2}})), is("BB SB"));
        // Any order: who acts first after the flop is OOP.
        assert_eq!(two(json!({"bunching": {"default": "8max", "in_pot": ["CO", "BB"]}})), is("BB CO"));
        assert_eq!(two(json!({"bunching": {"in_pot": ["BTN", "HJ"]}})), is("HJ BTN"));
        assert_eq!(two(json!({"seats": {"in_pot": ["SB", "BB"]}})), is("SB BB"));
        assert_eq!(two(json!({"seats": {"in_pot": ["BTN", "BB"], "players": 2}})), is("BB BTN"));
        assert_eq!(two(json!({"seats": {"in_pot": ["SB", "BB"], "players": 2}})), is("BB SB"));
        assert_eq!(two(json!({"bunching": {"in_pot": ["CO", "BTN", "BB"]}})), None);
        assert_eq!(two(json!({"bunching": "none"})), None);
    }
}
