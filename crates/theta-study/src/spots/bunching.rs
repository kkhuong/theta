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

use serde_json::{json, Value};
use theta_postflop::bunching::{chart_fold, misdealt_share, never_dealt, range_from_classes, Bunching, BunchingMethod, Counting, SEATS_9MAX};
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
            "by_default": {"type": "boolean", "description": "The method is the program's choice, not the user's (theta fills it in where no method is named): 2-way turns and rivers with folds too narrow for marginal are then solved with exact (a method you name stays). From a calling program also: off in HRC mode (which promises HRC's numbers)."},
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
    range_from_classes(&grid)
}

/// Parse a range of a folded player.
fn range(v: &Value) -> Result<Range, String> {
    let w: Vec<f64> = match v {
        Value::String(t) => theta_library::gtow::range_from_text(t)?,
        Value::Object(m) if m.len() == 1 && m.contains_key("combos") => serde_json::from_value(m["combos"].clone()).map_err(|e| format!("combos: {e}"))?,
        Value::Object(m) if m.len() == 1 && m.contains_key("classes") => {
            let c: Vec<f64> = serde_json::from_value(m["classes"].clone()).map_err(|e| format!("classes: {e}"))?;
            return range_from_classes(&c);
        }
        Value::Object(m) if m.len() == 1 && m.contains_key("gtow") => {
            let src: crate::gtow::Source = serde_json::from_value(m["gtow"].clone()).map_err(|e| format!("gtow: {e}"))?;
            crate::gtow::weights(&src)?
        }
        _ => return Err("a folded range: text, {\"combos\": [1326]}, {\"classes\": [169]} or {\"gtow\": {..}}".into()),
    };
    if w.len() != 1326 || w.iter().any(|x| !(0.0..=1.0).contains(x)) {
        return Err("a folded range: 1326 weights in [0, 1]".into());
    }
    Ok(Range(w.iter().map(|&x| x as f32).collect()))
}

/// The method a `bunching` argument asks for (None: off); `marginal` when it names none.
pub fn method(v: &Value) -> Result<Option<BunchingMethod>, String> {
    match v {
        Value::Null => Ok(None),
        Value::String(s) if matches!(s.as_str(), "none" | "off" | NOBODY) => Ok(None),
        Value::Object(m) => match m.get("method") {
            None | Some(Value::Null) => Ok(Some(BunchingMethod::default())),
            Some(Value::String(s)) if s == "none" => Ok(None),
            Some(Value::String(s)) => BunchingMethod::parse(s).map(Some),
            Some(_) => Err("bunching.method: marginal, separable, exact or none".into()),
        },
        _ => Err("bunching: \"none\", or an object naming the folded players (folded, default, from_gtow or from_preflop)".into()),
    }
}

/// The ways to name the folded players.
const SOURCES: [&str; 4] = ["folded", "default", "from_gtow", "from_preflop"];

/// The `bunching` of a spot whose preflop line nobody folded on: off, with its own reason ([`why_none`]).
pub const NOBODY: &str = "nobody folded";

/// A `bunching` that is off for a reason of its own, not by the user's choice.
pub fn none_because(why: &str) -> Value {
    json!({"method": "none", "reason": why})
}

/// Whether a `bunching` object is on but names no folded players (a method alone).
pub(crate) fn names_nobody(v: &Value) -> bool {
    v.as_object().is_some_and(|m| !SOURCES.iter().any(|k| m.contains_key(*k))) && !matches!(method(v), Ok(None))
}

/// Whether a `bunching` argument asks for bunching with method `m` (an argument that does not parse asks for none: the
/// solve gives its error).
pub fn is(v: Option<&Value>, m: BunchingMethod) -> bool {
    v.is_some_and(|v| method(v) == Ok(Some(m)))
}

fn method_name(m: BunchingMethod) -> String {
    format!("{m:?}").to_lowercase()
}

/// The `bunching` a spot without one is solved with, from its unresolved arguments: both ranges read from one saved GTO
/// Wizard tree at one line, which ends the preflop betting with only these two left, so the line's folds are the folded
/// players ([`NOBODY`]: a 2-way line). None: who folded is not known. HRC mode and the Pio algorithms promise other
/// programs' numbers: never.
pub(crate) fn from_ranges(spot: &Value) -> Option<Value> {
    if !may_default(spot) {
        return None;
    }
    let source = |r: &Value| -> Option<(String, String, String)> {
        let g = &r["gtow"];
        let text = |k: &str| g[k].as_str().map(|s| s.trim().to_string());
        Some((text("file")?, text("line").filter(|l| !l.is_empty())?, text("actor")?))
    };
    let ranges: Vec<&Value> = match spot["players"].as_array() {
        Some(p) => p.iter().map(|p| &p["range"]).collect(),
        None => vec![&spot["oop_range"], &spot["ip_range"]],
    };
    let named: Vec<(String, String, String)> = ranges.into_iter().map(source).collect::<Option<_>>()?;
    let (file, line, _) = named.first()?.clone();
    let live: Vec<&str> = named.iter().map(|x| x.2.as_str()).collect();
    if live.len() < 2 || named.iter().any(|x| x.0 != file || x.1 != line) || (1..live.len()).any(|i| live[..i].contains(&live[i])) {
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
pub fn why_none(bunching: Option<&Value>, theta_kernel: bool) -> &str {
    match bunching {
        Some(b) if b["reason"].is_string() => b["reason"].as_str().unwrap_or(""),
        Some(b) if b == NOBODY => "nobody folded before the flop",
        Some(b) if !b.is_null() => "off (asked for)",
        _ if !theta_kernel => "Pio's algorithms do not model it",
        _ if theta_preflop::compat::hrc() => "HRC mode",
        _ => "who folded before the flop is not known: give seats (oop, ip) and big_blind, or bunching",
    }
}

/// A saved spot was solved with its bunching: HRC mode, where a caller's default is off, does not take that back.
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
    if let Some(b) = spot.get_mut("bunching").and_then(Value::as_object_mut).filter(|_| theta_preflop::compat::hrc()) {
        b.shift_remove("by_default");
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
    for k in ["from_gtow", "from_preflop"] {
        of(&v[k], &all["properties"][k], &format!("bunching.{k}"))?;
    }
    for (i, f) in v["folded"].as_array().into_iter().flatten().enumerate() {
        of(f, &all["properties"]["folded"]["items"], &format!("bunching.folded[{i}]"))?;
        if !(f["seat"].is_null() || f["seat"].is_string()) {
            return Err(format!("bunching.folded[{i}].seat: a name, not {}", f["seat"]));
        }
    }
    let action = &v["from_preflop"]["action"];
    if !(action.is_null() || action.is_u64()) {
        return Err(format!("bunching.from_preflop.action: a number of the decision's actions, not {action}"));
    }
    Ok(())
}

/// Refuses a `bunching` of a file that no solve could read.
pub fn check(v: &Value) -> Result<(), String> {
    known(v)?;
    let Some(_) = method(v)? else { return Ok(()) };
    let samples = v["counting"].is_null() || v["counting"].as_str().is_some_and(|c| c == "auto" || c == "exact") || v["counting"]["samples"].is_u64();
    if !samples {
        return Err(format!("counting: {}: auto, exact or {{samples}}", v["counting"]));
    }
    if v["method"].is_null() {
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
    use theta_preflop::betting::ActionKind;
    let Some(s) = std::fs::File::open(file).ok().and_then(|mut f| theta_runtime::stored::read_summary(&mut f).ok()).filter(|s| s["id"].is_string()) else { return None };
    let line: Vec<String> = steps.iter().map(|s| match s.action.kind {
        ActionKind::Fold => "f".into(),
        ActionKind::Check => "x".into(),
        ActionKind::Call => "c".into(),
        ActionKind::Raise => format!("b{}", theta_postflop::line::chips(s.action.grain.chips(s.action.amount))),
    }).collect();
    let index = theta_save::native::Index::read(&mut std::fs::File::open(file).ok()?).ok()?;
    Some(json!({"id": s["id"], "line": line.join("-"), "fingerprint": theta_save::inputs::built_as(&index.settings)}))
}

/// Replaces the files a `bunching` argument names (`from_gtow`, `from_preflop`, a folded range from a GTO Wizard file)
/// by the folded ranges they give, as `folded` with `read_from` for the note ([`crate::inputs`]), and writes the method.
pub(crate) fn resolve(v: &mut Value) -> Result<(), String> {
    known(v)?;
    let Some(m) = method(v)? else {
        // A reason stays with the spot: a save opened again must not read as the user's choice.
        if v["reason"].is_string() {
            *v = none_because(v["reason"].as_str().unwrap_or(""));
        } else if v != NOBODY {
            *v = json!("none");
        }
        return Ok(());
    };
    // The program's choice of method, not the user's: none named, or the calling program says so.
    let own = v["by_default"] == true || v.get("method").is_none_or(Value::is_null);
    if v.as_object_mut().and_then(|o| o.shift_remove("by_default")) == Some(json!(true)) && theta_preflop::compat::hrc() {
        *v = none_because("HRC mode");
        return Ok(());
    }
    // A line on which the charts know no folded seat: off, and the spot says why.
    if v.get("default").is_some() && folded(v)?.0.is_empty() {
        let line = folded(v)?.1;
        *v = if line.get("left_out").is_some() { none_because(ONLY_UNKNOWN) } else { json!(NOBODY) };
        return Ok(());
    }
    v["method"] = json!(method_name(m));
    // Not in HRC mode, where the mark turns bunching off when these settings are read again (a save opened).
    if own && !theta_preflop::compat::hrc() {
        v["by_default"] = json!(true);
    }
    if m == BunchingMethod::Marginal && v.get("counting").is_none() {
        v["counting"] = json!("auto");
    }
    if let Some(list) = v.get_mut("folded").and_then(Value::as_array_mut) {
        for f in list.iter_mut().filter(|f| f.get("range").is_some()) {
            crate::inputs::resolve_range(&mut f["range"]).map_err(|e| format!("bunching.folded: {e}"))?;
        }
    }
    if v.get("from_gtow").is_none() && v.get("from_preflop").is_none() {
        return Ok(());
    }
    let (folded, note) = folded(v)?;
    // Both sources give a weight per class, the same for its combos: `combos` holds the very numbers (f32 as f64).
    let folded: Vec<Value> = folded.iter().map(|(seat, r)| json!({"seat": seat, "range": {"combos": r.0}})).collect();
    let m = v.as_object_mut().ok_or("bunching: an object")?;
    m.shift_remove("from_gtow");
    m.shift_remove("from_preflop");
    m.insert("folded".into(), Value::Array(folded));
    m.insert("read_from".into(), note);
    Ok(())
}

/// A preflop line by its seats, for the charts (`bunching.default`): who is dealt in, who is in the pot, who raised first,
/// who 3-bet. Seats are places in [`SEATS_9MAX`].
struct Line {
    dealt: Vec<usize>,
    in_pot: Vec<usize>,
    raiser: Option<usize>,
    three_bettor: Option<usize>,
    /// The first seat that limped in, where somebody did before any raise.
    limper: Option<usize>,
    left_out: Vec<usize>,
}

impl Line {
    fn of(m: &serde_json::Map<String, Value>, in_pot: &[&str]) -> Result<Line, String> {
        let at = |s: &str| SEATS_9MAX.iter().position(|x| x.eq_ignore_ascii_case(s)).ok_or(format!("bunching: unknown seat '{s}' ({})", SEATS_9MAX.join(" ")));
        let one = |k: &str| -> Result<Option<usize>, String> {
            match m.get(k) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => at(v.as_str().ok_or(format!("bunching.{k}: a seat"))?).map(Some).map_err(|e| e.replacen("bunching", &format!("bunching.{k}"), 1)),
            }
        };
        let flag = |k: &str| m.get(k).and_then(Value::as_bool).unwrap_or(false);
        let mut pot: Vec<usize> = in_pot.iter().map(|s| at(s)).collect::<Result<_, _>>()?;
        pot.sort_unstable();
        pot.dedup();
        if pot.len() < 2 {
            return Err("bunching.in_pot: name at least two seats in the pot".into());
        }
        let left_out: Vec<usize> = match m.get("left_out").filter(|v| !v.is_null()) {
            None => vec![],
            Some(v) => v.as_array().ok_or("bunching.left_out: a list of seats")?.iter().map(|s| at(s.as_str().unwrap_or(""))).collect::<Result<_, _>>()?,
        };
        let dead = flag("dead_sb");
        let n = m.get("players").and_then(Value::as_u64).map_or(if pot[0] == 0 { 9 } else { 8 }, |n| n as usize);
        if !(2..=9 - dead as usize).contains(&n) {
            return Err(format!("bunching.players: 2 to {}", 9 - dead as usize));
        }
        let dealt: Vec<usize> = (9 - n - dead as usize..9).filter(|&s| !(dead && s == 7)).collect();
        let raiser = one("raiser")?.or(if flag("limped") { None } else { Some(pot[0]) });
        let three_bettor = one("three_bettor")?;
        for &s in pot.iter().chain(&left_out).chain(&raiser).chain(&three_bettor) {
            if !dealt.contains(&s) {
                return Err(format!("bunching: {} is no seat of a {n}-handed table ({})", SEATS_9MAX[s], dealt.iter().map(|&k| SEATS_9MAX[k]).collect::<Vec<_>>().join(" ")));
            }
        }
        if raiser == Some(8) && !flag("limped") {
            return Err("bunching: the BB cannot open".into());
        }
        // They raised, so they are in the pot or folded later with chips in: any other seat is a slip.
        for (k, s) in [("raiser", raiser), ("three_bettor", three_bettor)] {
            if let Some(s) = s.filter(|s| !pot.contains(s) && !left_out.contains(s)) {
                return Err(format!("bunching.{k}: {} is neither in the pot nor in left_out", SEATS_9MAX[s]));
            }
        }
        if three_bettor.is_some_and(|t| raiser.is_none_or(|r| r == t)) {
            return Err("bunching.three_bettor: a seat other than the first raiser's".into());
        }
        // (The BB does not limp. One that limped and folded later is among `left_out`.)
        let limper = pot.iter().chain(&left_out).copied().filter(|&s| s != 8 && flag("limped")).min();
        Ok(Line { dealt, in_pot: pot, raiser, three_bettor, limper, left_out })
    }

    /// Whether the charts have the range a folded seat folded: not one that put chips in first, and none behind a 3-bettor
    /// (those fold nearly every hand, close to random cards; the charts' folds to an open there are worse than none:
    /// results/bunching_default_2026-12-24, the review). Nor the BB in an unraised pot: it had nothing to fold to before the flop.
    fn charted(&self, s: usize) -> bool {
        !self.left_out.contains(&s) && self.raiser != Some(s) && self.three_bettor != Some(s) && self.behind_3bet(s).is_none() && !(s == 8 && self.raiser.is_none())
    }

    /// The 3-bettor a seat first acted behind. (A limper that 3-bets, or the blinds' 3-bet of a late open: nobody first acts behind it.)
    fn behind_3bet(&self, s: usize) -> Option<usize> {
        self.three_bettor.filter(|&t| s > t && self.raiser.is_some_and(|r| r < t))
    }

    fn folded(&self) -> impl Iterator<Item = usize> + '_ {
        self.dealt.iter().copied().filter(|s| !self.in_pot.contains(s))
    }

    /// The folded seats the charts know, each with the seat whose open it faced (None: folded to). Behind a limper: as facing
    /// that seat's open. The charts have no limped pots, and with the folds of an unopened pot there a strategy can lose more
    /// than with no bunching at all (results/bunching_everywhere_2026-12-24, "Limped pots").
    fn known(&self) -> Vec<(&'static str, Option<&'static str>)> {
        let faced = |s: usize| self.raiser.filter(|&r| r < s).or(self.limper.filter(|&l| l < s));
        self.folded().filter(|&s| self.charted(s)).map(|s| (SEATS_9MAX[s], faced(s).map(|r| SEATS_9MAX[r]))).collect()
    }

    /// The folded seats they do not know, whose cards stay random.
    fn unknown(&self) -> Vec<&'static str> {
        self.folded().filter(|&s| !self.charted(s)).map(|s| SEATS_9MAX[s]).collect()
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
    /// Refuses a seat no table has.
    pub(super) fn check(&self) -> Result<(), String> {
        let lists = [&self.in_pot, &self.left_out].into_iter().flatten().flatten();
        let all = [&self.oop, &self.ip, &self.raiser, &self.three_bettor].into_iter().flatten().chain(lists);
        let strange = all.into_iter().find(|s| !SEATS_9MAX.iter().any(|x| x.eq_ignore_ascii_case(s)));
        let of = |s: &String| [("oop", &self.oop), ("ip", &self.ip), ("raiser", &self.raiser), ("three_bettor", &self.three_bettor)].iter().find(|(_, x)| x.as_ref() == Some(s)).map_or("in_pot, left_out", |x| x.0);
        strange.map_or(Ok(()), |s| Err(format!("{}: unknown seat '{s}' ({})", of(s), SEATS_9MAX.join(" "))))
    }
}

pub fn seats_schema() -> Value {
    let seat = |d: &str| json!({"type": "string", "enum": SEATS_9MAX, "description": d});
    json!({
        "type": "object", "additionalProperties": false,
        "description": "Who sat where before the flop. With typed ranges this is how the bunching effect knows the folded players: their ranges come from Theta's 8-max charts (bunching's default). \
                        Not needed when bunching, or two {\"gtow\"} ranges at one line, name them.",
        "properties": {
            "oop": seat("The out-of-position player's seat."),
            "ip": seat("The in-position player's seat."),
            "in_pot": {"type": "array", "items": {"type": "string", "enum": SEATS_9MAX}, "description": "In place of oop and ip: every seat that saw the flop (3-way pots)."},
            "players": {"type": "integer", "minimum": 2, "maximum": 9, "description": "Players dealt in. Left out: the table's (table_stacks, or other_stacks and the pot's) when the spot has one, else 8 (9 with U9 in the pot)."},
            "depth_bb": {"type": "number", "exclusiveMinimum": 0, "description": "The effective stack before the flop, in big blinds: it picks the chart. Left out: by the spot's stack, pot and big_blind."},
            "pot_type": {"type": "string", "enum": ["auto", "limped", "raised", "3bet"], "default": "auto",
                         "description": "auto: from the pot in big blinds per player in it (up to 2 limped, from 5 a 3-bet pot). In a 3-bet pot the later seat 3-bet unless three_bettor says otherwise."},
            "raiser": seat("The seat that raised first (default: the first seat in the pot)."),
            "three_bettor": seat("The seat that 3-bet."),
            "left_out": {"type": "array", "items": {"type": "string", "enum": SEATS_9MAX}, "description": "Seats that folded after putting chips in."},
            "dead_sb": {"type": "boolean", "description": "Nobody sat in the small blind."}
        }
    })
}

/// The `bunching` that a spot's `seats` say; None without them (or in a mode without bunching). An error: seats that no
/// table has, or no way to tell the stacks' depth.
pub(crate) fn from_seats(spot: &Value) -> Result<Option<Value>, String> {
    let given = spot.get("seats").filter(|s| !s.is_null()).cloned();
    let Some(s) = given.or_else(|| seats_of_table(spot)) else { return Ok(None) };
    let s = s.as_object().ok_or("seats: an object (oop, ip)")?;
    let known = seats_schema();
    if let Some(k) = s.keys().find(|k| known["properties"].get(k.as_str()).is_none()) {
        return Err(format!("seats: unknown field `{k}` ({})", known["properties"].as_object().unwrap().keys().cloned().collect::<Vec<_>>().join(", ")));
    }
    let text = |k: &str| s.get(k).and_then(Value::as_str);
    let mut pot: Vec<&str> = match s.get("in_pot").and_then(Value::as_array) {
        Some(v) => v.iter().map(|x| x.as_str().ok_or("seats.in_pot: seats")).collect::<Result<_, _>>()?,
        None => vec![text("oop").ok_or("seats: oop and ip (or in_pot)")?, text("ip").ok_or("seats: oop and ip (or in_pot)")?],
    };
    let at = |x: &str| SEATS_9MAX.iter().position(|y| y.eq_ignore_ascii_case(x)).ok_or(format!("seats: unknown seat '{x}' ({})", SEATS_9MAX.join(" ")));
    for x in &pot {
        at(x)?;
    }
    pot.sort_by_key(|x| at(x).unwrap_or(0));
    if pot.len() < 2 || pot.windows(2).any(|w| w[0].eq_ignore_ascii_case(w[1])) {
        return Err("seats: two players in one seat".into());
    }
    // Stacks before the flop: what is behind and an even share of the pot; the second biggest stack is the effective one.
    let num = |v: &Value| v.as_f64();
    let pot_chips = num(&spot["pot"]).ok_or("seats: the spot has no pot")?;
    let stack = match spot["players"].as_array() {
        Some(p) => {
            let mut x: Vec<f64> = p.iter().filter_map(|q| num(&q["stack"])).collect();
            x.sort_by(|a, b| b.total_cmp(a));
            *x.get(1).ok_or("seats: the spot has no stacks")?
        }
        None => num(&spot["stack"]).ok_or("seats: the spot has no stack")?,
    } + pot_chips / pot.len() as f64;
    let positive = |k: &str| s.get(k).and_then(Value::as_f64).filter(|x| *x > 0.0);
    let blinds = super::blinds::Blinds::of(spot)?;
    let (depth, pot_bb) = match (positive("depth_bb"), blinds.named) {
        (Some(depth), false) => (depth, pot_chips * depth / stack),
        (depth, true) => (depth.unwrap_or(stack / blinds.big), pot_chips / blinds.big),
        // (A spot in chips read at the default blinds would take the charts of thousands of big blinds.)
        (None, false) => return Err("seats: give the spot's small_blind and big_blind (in chips), or depth_bb: the charts go by the stacks before the flop".into()),
    };
    let each_bb = pot_bb / pot.len() as f64;
    let first = pot[0];
    let last = pot[pot.len() - 1];
    let players = s.get("players").and_then(Value::as_u64).or_else(|| {
        // The tournament's table, where the spot has it: every seat, or the others beside the pot's.
        let list = |v: &Value| v.as_array().filter(|l| !l.is_empty()).map(Vec::len);
        let table = list(&spot["table"]["table_stacks"]).or(list(&spot["table_stacks"]));
        let n = table.or_else(|| Some(list(&spot["table"]["other_stacks"]).or(list(&spot["others"]))? + pot.len()))?;
        // Never fewer seats than the first one in the pot needs.
        Some((n.min(9) as u64).max(9 - at(first).ok()? as u64))
    });
    if players == Some(2) {
        return Ok(may_default(spot).then(|| json!(NOBODY)));
    }
    let mut out = json!({"default": "8max", "in_pot": pot, "depth_bb": (depth * 1e3).round() / 1e3});
    let m = out.as_object_mut().unwrap();
    for (k, v) in [("players", players.map(|n| json!(n))), ("raiser", s.get("raiser").cloned()), ("left_out", s.get("left_out").cloned()), ("dead_sb", s.get("dead_sb").cloned())] {
        if let Some(v) = v.filter(|v| !v.is_null()) {
            m.insert(k.into(), v);
        }
    }
    let kind = match text("pot_type").unwrap_or("auto") {
        "auto" if s.contains_key("three_bettor") => "3bet",
        "auto" if each_bb <= LIMPED_EACH_BB && !s.contains_key("raiser") => "limped",
        "auto" if each_bb >= THREE_BET_EACH_BB => "3bet",
        "auto" => "raised",
        k @ ("limped" | "raised" | "3bet") => k,
        _ => return Err("seats.pot_type: auto, limped, raised or 3bet".into()),
    };
    match kind {
        "limped" => {
            m.insert("limped".into(), json!(true));
        }
        "3bet" => {
            m.insert("three_bettor".into(), json!(text("three_bettor").unwrap_or(last)));
        }
        _ => {}
    }
    m.insert("by_default".into(), json!(true));
    m.insert("read_from".into(), json!({"source": "seats"}));
    // An error of the line (a seat the table does not have) is given even where the mode leaves bunching off.
    folded(&out).map_err(|e| e.replacen("bunching", "seats", 1))?;
    Ok(may_default(spot).then_some(out))
}

/// The seats of a spot's two players, OOP and IP, where its settings name them: `seats`, a tournament table's places, or the folds' `in_pot`. Also where bunching is off.
pub(super) fn two_seats(typed: Option<&super::SolveArgs>) -> crate::worst_gain::Seats {
    let (a, none) = (typed?, Seats::default());
    let own = a.seats.as_ref().unwrap_or(&none);
    if let (Some(oop), Some(ip)) = (&own.oop, &own.ip) {
        return Some([oop.to_uppercase(), ip.to_uppercase()]);
    }
    let table = a.table.as_ref().filter(|_| a.blinds().is_ok_and(|b| b.named)).and_then(|t| at_the_table(t.table_stacks.as_ref()?.len(), &t.seats?)).unwrap_or_default();
    let folds = a.bunching.as_ref().and_then(|b| serde_json::from_value(b["in_pot"].clone()).ok());
    let two: [String; 2] = [&own.in_pot, &table.in_pot, &folds].into_iter().find_map(|v| v.clone()?.try_into().ok())?;
    // The first to act after the flop is OOP. (A two-handed table's small blind has the button: named by `seats` only.)
    let at = |x: &str| SEATS_9MAX.iter().position(|y| y.eq_ignore_ascii_case(x)).map(|i| (i + 2) % SEATS_9MAX.len());
    let [a, b] = [at(&two[0])?, at(&two[1])?];
    if table.players == Some(2) || own.players == Some(2) {
        return None;
    }
    Some(if a < b { two } else { let [x, y] = two; [y, x] })
}

/// The `seats` of a spot whose tournament table says where the players sit (`table.table_stacks` with `table.seats`, or 3-way
/// `table_stacks` with every player's `seat`) and that names its blinds: they turn the folded players on by themselves, at a depth nobody guessed.
fn seats_of_table(spot: &Value) -> Option<Value> {
    super::blinds::Blinds::of(spot).ok().filter(|b| b.named)?;
    let (stacks, places): (_, Vec<usize>) = match spot["players"].as_array() {
        Some(p) => (spot["table_stacks"].as_array()?, p.iter().map(|p| p["seat"].as_u64().map(|s| s as usize)).collect::<Option<Vec<_>>>()?),
        None => (spot["table"]["table_stacks"].as_array()?, serde_json::from_value(spot["table"]["seats"].clone()).ok()?),
    };
    Some(json!(at_the_table(stacks.len(), &places)?))
}

/// Who sits at the places `places` of a table of `n`, in preflop order, the big blind last.
fn at_the_table(n: usize, places: &[usize]) -> Option<Seats> {
    // The last to act after the flop sits right before the big blind only when nobody is in the small blind.
    let dead = n > 2 && places.last() == Some(&(n - 2));
    if n + usize::from(dead) > 9 || places.iter().any(|&p| p >= n) {
        return None;
    }
    let names = places.iter().map(|&p| SEATS_9MAX[8 - (n - 1 - p) - usize::from(dead && p + 1 < n)].to_string()).collect();
    Some(Seats { in_pot: Some(names), players: Some(n), dead_sb: Some(dead), ..Seats::default() })
}

/// The pot per player in it, in big blinds, that `seats.pot_type` auto reads as limped (up to) and as 3-bet (from). A limped pot
/// has at most 4 for two players (1bb of antes and the small blind in it), a min-raise and a call at least 4.5; a 3-bet pot
/// at 15bb about 11, a raise to 3 and a call at most 8.5.
const LIMPED_EACH_BB: f64 = 2.0;
const THREE_BET_EACH_BB: f64 = 5.0;

/// Whether a spot may take bunching nobody asked for: not in HRC mode nor with Pio's algorithms, which promise other
/// programs' numbers.
fn may_default(spot: &Value) -> bool {
    !theta_preflop::compat::hrc() && matches!(spot["algorithm"].as_str(), None | Some("theta"))
}

/// The folded players `(seat, range)` and a note on where they came from.
fn folded(v: &Value) -> Result<(Vec<(String, Range)>, Value), String> {
    let m = v.as_object().ok_or("bunching: an object")?;
    let ways = SOURCES.iter().filter(|k| m.contains_key(**k)).count();
    if ways == 0 {
        return Err("bunching: who folded is not known from the two ranges; name the folded players: exactly one of folded, default, from_gtow, from_preflop".into());
    }
    if ways != 1 {
        return Err("bunching: give exactly one of folded, default, from_gtow, from_preflop".into());
    }
    if let Some(p) = m.get("from_preflop") {
        let file = p.get("file").and_then(Value::as_str).ok_or("bunching.from_preflop.file: a saved hand (.hrcz / .hrcv) or \"live:<id>\"")?;
        let node = p.get("node").map(|v| match v {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }).unwrap_or_default();
        let action = p.get("action").and_then(Value::as_u64).map(|x| x as usize);
        let (b, names, line) = crate::host::preflop_line(file, &node, action)?;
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
        return Ok((out, json!({"source": "from_preflop", "line": line, "hand": the_hand(file, &b.steps)})));
    }
    if let Some(list) = m.get("folded") {
        let list = list.as_array().ok_or("bunching.folded: an array")?;
        let mut out = vec![];
        for (i, f) in list.iter().enumerate() {
            let seat = f.get("seat").and_then(Value::as_str).map(str::to_string).unwrap_or(format!("folded {}", i + 1));
            let r = range(f.get("range").ok_or(format!("bunching.folded[{i}]: no range"))?).map_err(|e| theta_runtime::fault::said::folded_range(&seat, &e).text(format!("bunching.folded[{i}]: {e}")))?;
            out.push((seat, r));
        }
        // Ranges read from a file before (`resolve`) keep the note of where they came from.
        let note = m.get("read_from").filter(|n| n.is_object()).cloned().unwrap_or(json!({"source": "folded"}));
        return Ok((out, note));
    }
    if let Some(t) = m.get("default") {
        let table = t.as_str().ok_or("bunching.default: \"8max\"")?;
        let in_pot: Vec<String> = serde_json::from_value(m.get("in_pot").cloned().ok_or("bunching.default needs in_pot (e.g. [\"BTN\", \"BB\"])")?)
            .map_err(|e| format!("bunching.in_pot: {e}"))?;
        let depth = m.get("depth_bb").and_then(Value::as_f64).ok_or("bunching.default needs depth_bb")?;
        let refs: Vec<&str> = in_pot.iter().map(String::as_str).collect();
        let line = Line::of(m, &refs)?;
        let (mut f, mut d) = (vec![], depth);
        for (seat, raiser) in line.known() {
            let (r, at) = chart_fold(table, depth * crate::defaults::now().chart_depth, raiser, seat)?;
            d = at;
            f.push((seat.to_string(), r));
        }
        let mut note = json!({"source": "default", "table": table, "depth_bb": d, "note": "GTO Wizard custom trees, 8-max ChipEV, equal stacks, BB ante 1bb"});
        if !line.unknown().is_empty() {
            note["left_out"] = json!(line.unknown());
        }
        return Ok((f, note));
    }
    let g = &m["from_gtow"];
    let file = g.get("file").and_then(Value::as_str).ok_or("bunching.from_gtow.file")?;
    let line = g.get("line").and_then(Value::as_str).ok_or("bunching.from_gtow.line")?;
    let tree = theta_library::gtow::Tree::load(file)?;
    let mut out = vec![];
    for (actor, classes) in tree.folded_on_line(line)? {
        let c: Vec<f64> = (0..169).map(|k| classes[k] as f64).collect();
        out.push((actor, classes_to_range(&c)?));
    }
    Ok((out, json!({"source": "from_gtow", "line": line})))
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
    v.get("folded").is_some() && !v["read_from"].is_object()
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
pub(super) fn set(v: &Value, board: &str, e: &mut super::Engine, estimate: &mut Value) -> Result<(), String> {
    if !is(Some(v), BunchingMethod::Exact) {
        drop_large(None);
    }
    let (tables, mut info) = build(v, board, false)?;
    e.check_deals_weighed(&tables)?;
    e.set_bunching(&tables)?;
    if let (Some(i), Some(m)) = (info.as_object_mut(), estimate.as_object()) {
        for (k, v) in m {
            i.entry(k.clone()).or_insert(v.clone());
        }
    }
    *estimate = info;
    Ok(())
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
        (on == OnNarrow::Exact && v["by_default"] == true && self.over() && self.players == 2 && self.cards > 3).then(|| {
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

    /// Writes the measure into the run report's `bunching`, and the warning where the method is unsure.
    pub fn report(&self, used: &mut Value) {
        used["misdealt_share"] = json!((self.share * 1e5).round() / 1e5);
        // Exact by itself was to run and could not.
        if let Some(why) = &self.refused {
            // (A refusal over memory ends with the whole estimate.)
            used["why_not_exact"] = json!(why.split(" Estimate: ").next());
        }
        if self.over() {
            used["warning"] = json!(self.text());
            used["exploitability"] = json!("against the approximate model, not the true deals");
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

/// The run report's `bunching`: what was used (`info` = the estimate's, which [`build`] filled), or none and why.
pub fn used(info: &Value, on: bool, why: &str) -> Value {
    if !on {
        return json!({"method": "none", "reason": why});
    }
    let mut out = json!({"method": info["method"], "folded": info["folded"], "source": info["source"], "counting": info["counting"]});
    for k in ["line", "depth_bb", "left_out"] {
        if let Some(x) = info.get(k) {
            out[k] = x.clone();
        }
    }
    out
}

/// [`used`] for a set of solves from one resolved spot (a flop report), whose own runs are not kept.
pub fn used_by(spot: &Value) -> Value {
    let theta = matches!(spot["algorithm"].as_str(), None | Some("theta"));
    match folded(&spot["bunching"]) {
        Ok((f, mut info)) if method(&spot["bunching"]).is_ok_and(|m| m.is_some()) => {
            info["method"] = spot["bunching"]["method"].clone();
            info["counting"] = spot["bunching"]["counting"].clone();
            info["folded"] = json!(f.iter().map(|x| x.0.clone()).collect::<Vec<_>>());
            used(&info, true, "")
        }
        _ => used(&Value::Null, false, why_none(spot.get("bunching"), theta)),
    }
}

/// [`used`] as one line of a text answer.
pub fn used_text(used: &Value) -> Option<String> {
    let seats: Vec<&str> = used["folded"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    match used["method"].as_str()? {
        "none" => Some(format!("bunching: none, {}", used["reason"].as_str().unwrap_or(""))),
        m => {
            let out: Vec<&str> = used["left_out"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            Some(format!("bunching: {m}, folded {}{}", seats.join(" "), if out.is_empty() { String::new() } else { format!(" (random cards: {})", out.join(" ")) }))
        }
    }
}

/// The flops of a report whose `bunching_warning` says that the folds are too narrow, as a line of a text answer.
pub fn narrow_flops_text(flops: &Value) -> Option<String> {
    let names: Vec<&str> = flops.as_array()?.iter().filter_map(Value::as_str).collect();
    Some(format!("bunching unsure (the players who folded often held cards both players need, so EVs can be off): {}", names.join(", ")))
}

/// A solve's lines of text on bunching: [`used_text`], the warning, and why it took exact by itself.
pub(super) fn run_text(used: &Value) -> String {
    let warning = used["warning"].as_str().map(|w| format!("warning: {w}"));
    [used_text(used), warning, used["why_exact"].as_str().map(String::from)].into_iter().flatten().map(|l| format!("\n{l}")).collect()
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
    let folds = folded(v)?.0.len();
    let e = theta_postflop::bunching::estimate_game(folds, method(v)?.ok_or("bunching is off")?, hands, board_len);
    let sampled = Bunching::estimate_sampled(folds);
    // Counted by sampled deals where the call says so (or, above three folds, by itself).
    let tables = if v["counting"]["samples"].is_u64() { &sampled } else { &e.tables };
    Ok(Cost { held: e.weight_bytes + tables.kept_bytes, building: tables.peak_bytes, freed: if is(Some(v), BunchingMethod::Exact) { 0 } else { tables.peak_bytes }, seconds: e.tables.seconds, time_factor: e.time_factor, refused: e.refused })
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
    let auto = v["by_default"] == true && v["counting"] == "auto" && is(Some(v), BunchingMethod::Marginal);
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
    Exact(Box<(super::Spot, Value)>),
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
            Ok((_, info)) if info["estimate"]["cannot_run"].is_string() && a.estimate_only => n.refused = info["estimate"]["cannot_run"].as_str().map(String::from),
            Ok((spot, mut info)) => {
                info[if a.estimate_only { "estimate" } else { "run" }]["bunching"]["why_exact"] = json!(n.why_exact());
                return Ok(Settled::Exact(Box::new((spot, info))));
            }
            Err(why) => n.refused = Some(why),
        }
    }
    Ok(Settled::AsGiven(n))
}

/// Whether [`Narrow::instead`] can turn `v` into exact on a board of `cards` cards: an estimate measures the folds only then.
pub(super) fn may_switch(v: &Value, cards: usize) -> bool {
    ON_NARROW == OnNarrow::Exact && v["by_default"] == true && cards > 3 && is(Some(v), BunchingMethod::Marginal)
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
fn counting(v: &Value) -> Result<Counting, String> {
    let filled = || crate::defaults::now().deals.map_or(Counting::Auto, Counting::Sampled);
    Ok(match v.get("counting") {
        None | Some(Value::Null) => filled(),
        Some(Value::String(s)) if s == "auto" => filled(),
        Some(Value::String(s)) if s == "exact" => Counting::Groups(3),
        Some(Value::Object(o)) if o.contains_key("groups") => Counting::Groups(o["groups"].as_u64().filter(|g| (1..=3).contains(g)).ok_or("counting.groups: 1 to 3")? as usize),
        Some(Value::Object(o)) if o.contains_key("samples") => Counting::Sampled(o["samples"].as_u64().filter(|n| *n > 0).ok_or("counting.samples: a count above 0")?),
        Some(_) => return Err("bunching.counting: \"auto\", \"exact\", {\"groups\": g} or {\"samples\": n}".into()),
    })
}

/// Who folded with which hands, the method and the count of a `bunching` argument, nothing left to fill in (`resolved` saves it).
pub(super) fn in_full(v: &Value, many: bool) -> Result<(Vec<(String, Range)>, String, Counting), String> {
    let (folded, _) = folded(v)?;
    let method = method(v)?.ok_or("bunching is off")?;
    let method = if many { BunchingMethod::Marginal } else { method };
    let counting = match counting(v)? {
        Counting::Auto if many && folded.len() > 3 => Counting::Sampled(theta_postflop::bunching::DEFAULT_SAMPLES),
        Counting::Auto if folded.len() > 3 && method != BunchingMethod::Exact => Counting::Sampled(theta_postflop::bunching::auto_samples(method)),
        Counting::Auto => Counting::Groups(3),
        c => c,
    };
    Ok((folded, method_name(method), counting))
}

/// Build the tables for a spot on `board`; `multiway` forces the marginal model.
pub fn build(v: &Value, board: &str, multiway: bool) -> Result<(std::sync::Arc<Bunching>, Value), String> {
    let (f, mut info) = folded(v)?;
    let method = method(v)?.ok_or("bunching is off")?;
    let method = if multiway { BunchingMethod::Marginal } else { method };
    let counting = counting(v)?;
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
    let o = info.as_object_mut().unwrap();
    o.insert("folded".into(), json!(f.iter().map(|x| x.0.clone()).collect::<Vec<_>>()));
    o.insert("method".into(), json!(method_name(method)));
    o.insert("counting".into(), json!(match b.counting() {
        Counting::Sampled(n) => format!("sampled ({n} deals)"),
        Counting::Groups(_) if b.is_exact_count() => "exact".to_string(),
        Counting::Groups(_) => format!("exact groups {:?}, independent of each other", b.groups()),
        Counting::Auto => "auto".into(),
    }));
    o.insert("tables_bytes".into(), json!(b.memory_bytes()));
    o.insert("build_seconds".into(), json!((t0.elapsed().as_secs_f64() * 1000.0).round() / 1000.0));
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
            let mut used = json!({"method": "marginal"});
            n.report(&mut used);
            assert!(used["warning"].is_string() && used["exploitability"].is_string());
        }
        let wide = measure("22-66,A2o-A9o,K2o-KJo,Q2o-QTo,J2o-J9o,T2o-T8o,92o-97o,82o-86o,72o-76o,62o-65o", river, &["22+,A2s+,KTs+,ATo+", "22-JJ,A2s-AJs,K5s+,Q8s+,KTo+"]);
        let mut used = json!({"method": "marginal"});
        wide.report(&mut used);
        assert!(!wide.over() && used.get("warning").is_none() && used["misdealt_share"].as_f64().unwrap() > 0.0, "{}", wide.share);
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
        assert_eq!(two(json!({"bunching": {"in_pot": ["CO", "BTN", "BB"]}})), None);
        assert_eq!(two(json!({"bunching": "none"})), None);
    }
}
