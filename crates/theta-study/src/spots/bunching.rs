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
//! betting). Whoever builds a spot from a preflop line (the app's flop after a preflop line, My Hands) gives the folded
//! ranges. Never seats guessed from two typed ranges.
//! [`resolve`] writes the method into the arguments, so the solve cache's key and a save's settings hold it; a save of
//! before, without one, was solved with `separable` ([`of_a_save`]).
//!
//! Moved from theta-api in refactor phase 6 with the postflop sessions. `from_preflop` reads the line of a saved or
//! live Monte Carlo hand, which are theta-api's sessions: it goes through the host ([`crate::host::preflop_line`]).

use serde_json::{json, Value};
use theta_postflop::bunching::{default_folded, range_from_classes, Bunching, BunchingMethod, Counting, SEATS_8MAX};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;

pub fn schema() -> Value {
    json!({
        "type": ["object", "string"], "additionalProperties": false,
        "description": "The bunching effect: the cards of the players who folded before the flop are not random. \"none\": off. Left out: on \
                        (method marginal) when both ranges come from one saved GTO Wizard tree at the line that closes the betting \
                        ({\"gtow\": {file, line, actor}}: the line says who folded), else off, and the answer's bunching says why. Otherwise give the folded players' \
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
            "players": {"type": "integer", "minimum": 2, "maximum": 8, "description": "With default: players dealt in (default 8). Fewer: only their seats, counted back from the BB (6: LJ HJ CO BTN SB BB)."},
            "three_bettor": {"type": "string", "description": "With default, a 3-bet pot: the seat in the pot that 3-bet. The seats behind it folded to two raises, nearly every hand, not the charts' folds to an open: they are left out."},
            "in_pot": {"type": "array", "items": {"type": "string"}, "description": "With default: the seats that saw the flop, our names (U8 U7 LJ HJ CO BTN SB BB)."},
            "depth_bb": {"type": "number", "description": "With default: effective stack in big blinds (the nearest table: 10 15 20 25 30 40 50 60 80 100)."},
            "from_gtow": {"type": "object", "additionalProperties": false, "required": ["file", "line"],
                          "properties": {"file": {"type": "string", "description": "A GTO Wizard tree saved by poker-coach (kk/1)."},
                                         "line": {"type": "string", "description": "The preflop line to the flop, GTO Wizard codes (\"F-F-F-F-F-R2-F-C\"): every F is a folded player, with the range it folds there."}}},
            "from_preflop": {"type": "object", "additionalProperties": false, "required": ["file"],
                             "properties": {"file": {"type": "string", "description": "A solved preflop hand (nash's save, .hrcz, or a viewer save .hrcv), or \"live:<id>\"."},
                                            "node": {"description": "The decision (number or line, as the bunching operation's --node)."},
                                            "action": {"type": "integer", "description": "One of its actions (the node below it), as the bunching operation's --action."}},
                             "description": "The line of a solved preflop hand to the flop: every player who folded on it, with the range that folds there (the product of his strategies along the line)."},
            "by_default": {"type": "boolean", "description": "The calling program's default, not the user's choice: off in HRC mode (which promises HRC's numbers)."},
            "read_from": {"type": "object", "description": "In a save's settings: the file the folded ranges were read from (theta fills it in; the ranges themselves are kept)."},
            "method": {"type": "string", "enum": ["marginal", "separable", "exact", "none"], "description": "marginal (default): each hand's own weight, \
                       ~1.13x the time per iteration, CPU and GPU, all but ~1% of what ignoring bunching loses; separable: also the pairs of cards between \
                       the two hands, ~5x the time, CPU only; exact: a weight per hand pair and board, O(hands^2), river and turn roots, CPU and GPU; \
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
/// players ([`NOBODY`]: a heads-up line). None: who folded is not known. HRC mode and the Pio algorithms promise other
/// programs' numbers: never.
pub(crate) fn from_ranges(spot: &Value) -> Option<Value> {
    if theta_preflop::compat::hrc() || !matches!(spot["algorithm"].as_str(), None | Some("theta")) {
        return None;
    }
    let source = |who: &str| -> Option<(String, String, String)> {
        let g = &spot[who]["gtow"];
        let text = |k: &str| g[k].as_str().map(|s| s.trim().to_string());
        Some((text("file")?, text("line").filter(|l| !l.is_empty())?, text("actor")?))
    };
    let ((file, line, oop), (f2, l2, ip)) = (source("oop_range")?, source("ip_range")?);
    if file != f2 || line != l2 || oop == ip {
        return None;
    }
    // The file's own errors are the ranges' to give.
    let tree = theta_library::gtow::Tree::load(&file).ok()?;
    // The betting is over, and everyone but these two folded. A saved tree may lack spots (rare lines are not read), so a
    // line without a spot does not say so by itself: every seat of the tree has acted on the line, and the two left have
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
    let others = tree.spots.iter().any(|s| s.actor != oop && s.actor != ip && last(&s.actor).is_some_and(|k| codes[k] != "F"));
    if !in_pot(&oop) || !in_pot(&ip) || others {
        return None;
    }
    Some(if folded == 0 { json!(NOBODY) } else { json!({"from_gtow": {"file": file, "line": line}}) })
}

/// Why a solve runs without bunching (`run.bunching`'s reason), from its resolved arguments.
pub fn why_none(bunching: Option<&Value>, theta_kernel: bool) -> &'static str {
    match bunching {
        Some(b) if b == NOBODY => "nobody folded before the flop",
        Some(b) if !b.is_null() => "off (asked for)",
        _ if !theta_kernel => "Pio's algorithms do not model it",
        _ if theta_preflop::compat::hrc() => "HRC mode",
        _ => "who folded before the flop is not known (only the ranges in the pot are)",
    }
}

/// The settings of a saved spot, as it was solved: a save names its method since 2026-12-24; one from before without a
/// method was solved with the default of then, `separable`.
pub fn of_a_save(spot: &mut Value) {
    if let Some(b) = spot.get_mut("bunching").and_then(Value::as_object_mut) {
        b.entry("method").or_insert(json!("separable"));
        // Marginal counted 4 M deals then, 500,000 now: a save names its counting since ([`resolve`]).
        if b["method"] == "marginal" && !b.contains_key("counting") {
            let folded = b.get("folded").and_then(Value::as_array).map_or(usize::MAX, Vec::len);
            b.insert("counting".into(), if folded > 3 { json!({"samples": theta_postflop::bunching::DEFAULT_SAMPLES}) } else { json!("auto") });
        }
    }
}

/// Replaces the files a `bunching` argument names (`from_gtow`, `from_preflop`, a folded range from a GTO Wizard file)
/// by the folded ranges they give, as `folded` with `read_from` for the note ([`crate::inputs`]), and writes the method.
pub(crate) fn resolve(v: &mut Value) -> Result<(), String> {
    let Some(m) = method(v)? else {
        if v != NOBODY {
            *v = json!("none");
        }
        return Ok(());
    };
    if v.as_object_mut().and_then(|o| o.shift_remove("by_default")) == Some(json!(true)) && theta_preflop::compat::hrc() {
        *v = json!("none");
        return Ok(());
    }
    v["method"] = json!(method_name(m));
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
        return Ok((out, json!({"source": "from_preflop", "file": file, "line": line})));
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
        let (mut f, d) = default_folded(table, &refs, depth)?;
        // A shorter table: the seats dealt in, counted back from the BB (the table's are 8-max).
        let n = m.get("players").and_then(Value::as_u64).unwrap_or(8) as usize;
        if !(2..=8).contains(&n) {
            return Err("bunching.players: 2 to 8".into());
        }
        let seats = &SEATS_8MAX[8 - n..];
        if let Some(s) = in_pot.iter().find(|s| !seats.iter().any(|x| x.eq_ignore_ascii_case(s))) {
            return Err(format!("bunching: {s} is no seat of a {n}-handed table ({})", seats.join(" ")));
        }
        // Behind a 3-bettor the folds are nearly every hand, close to random cards; the charts' folds to an open there are worse
        // than none (results/bunching_default_2026-12-24, the review).
        let mut last = SEATS_8MAX.len();
        if let Some(t) = m.get("three_bettor").filter(|t| !t.is_null()) {
            let t = t.as_str().ok_or("bunching.three_bettor: a seat in the pot")?;
            let at = |s: &str| SEATS_8MAX.iter().position(|x| x.eq_ignore_ascii_case(s));
            last = at(t).filter(|&k| in_pot.iter().any(|s| at(s) == Some(k)) && in_pot.iter().any(|s| at(s) < Some(k))).ok_or(format!("bunching.three_bettor: {t} is no seat in the pot behind the opener"))?;
        }
        f.retain(|(s, _)| seats.contains(&s.as_str()) && SEATS_8MAX.iter().position(|x| x == s) < Some(last));
        return Ok((f, json!({"source": "default", "table": table, "depth_bb": d,
                             "note": "GTO Wizard custom trees, 8-max ChipEV, equal stacks, BB ante 1bb"})));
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
    Ok((out, json!({"source": "from_gtow", "file": file, "line": line})))
}

/// The run report's `bunching`: what was used (`info` = the estimate's, which [`build`] filled), or none and why.
pub fn used(info: &Value, on: bool, why: &str) -> Value {
    if !on {
        return json!({"method": "none", "reason": why});
    }
    let mut out = json!({"method": info["method"], "folded": info["folded"], "source": info["source"], "counting": info["counting"]});
    for k in ["file", "line", "depth_bb"] {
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
        m => Some(format!("bunching: {m}, folded {}", seats.join(" "))),
    }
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

/// Build the tables for a spot on `board`; `multiway` forces the marginal model.
pub fn build(v: &Value, board: &str, multiway: bool) -> Result<(std::sync::Arc<Bunching>, Value), String> {
    let (f, mut info) = folded(v)?;
    let method = method(v)?.ok_or("bunching is off")?;
    let method = if multiway { BunchingMethod::Marginal } else { method };
    let counting = match v.get("counting") {
        None | Some(Value::Null) => Counting::Auto,
        Some(Value::String(s)) if s == "auto" => Counting::Auto,
        Some(Value::String(s)) if s == "exact" => Counting::Groups(3),
        Some(Value::Object(o)) if o.contains_key("groups") => Counting::Groups(o["groups"].as_u64().ok_or("counting.groups: 1 to 3")? as usize),
        Some(Value::Object(o)) if o.contains_key("samples") => Counting::Sampled(o["samples"].as_u64().ok_or("counting.samples: a count")?),
        Some(_) => return Err("bunching.counting: \"auto\", \"exact\", {\"groups\": g} or {\"samples\": n}".into()),
    };
    let cards = parse_board(board)?;
    // Three players and more: the long solves keep the finer count (and the numbers of their older saves).
    let counting = if multiway && counting == Counting::Auto && f.len() > 3 { Counting::Sampled(theta_postflop::bunching::DEFAULT_SAMPLES) } else { counting };
    let ranges: Vec<Range> = f.iter().map(|x| x.1.clone()).collect();
    let t0 = std::time::Instant::now();
    let k = key(&ranges, method, counting, &cards);
    let cached = CACHE.lock().unwrap().iter().find(|(x, _)| *x == k).map(|(_, b)| b.clone());
    let b = match cached {
        Some(b) => b,
        None => {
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
