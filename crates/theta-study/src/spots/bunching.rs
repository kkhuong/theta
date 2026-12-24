//! The `bunching` argument of `postflop_solve` and `postflop_solve_multiway`: the folded players'
//! ranges and how their cards weight the solve (theta-postflop's `bunching` module).
//!
//! ```json
//! "bunching": {"folded": [{"seat": "U8", "range": "..."}, ...]}           // explicit ranges
//! "bunching": {"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20} // default table
//! "bunching": {"from_gtow": {"file": "full_8max_20bb.json", "line": "F-F-F-F-F-R2-F-C"}}
//! ```
//! plus `"method"` (`separable` default, `marginal`, `exact`) and `"counting"` (`"auto"`,
//! `"exact"` = groups of three, `{"groups": g}`, `{"samples": n}`).
//!
//! Moved from theta-api in refactor phase 6 with the postflop sessions. `from_preflop` reads the line of a saved or
//! live Monte Carlo hand, which are theta-api's sessions: it goes through the host ([`crate::host::preflop_line`]).

use serde_json::{json, Value};
use theta_postflop::bunching::{default_folded, range_from_classes, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "description": "The bunching effect: the cards of the players who folded before the flop are not random. Give the folded players' \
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
            "read_from": {"type": "object", "description": "In a save's settings: the file the folded ranges were read from (theta fills it in; the ranges themselves are kept)."},
            "method": {"type": "string", "enum": ["separable", "marginal", "exact"], "description": "separable (default): pairwise card model, \
                       about 5x the time per iteration, error ~0.5% of the effect; marginal: no cross terms between the live hands, ~1.3x the time, \
                       ~5% of the effect (multiway always uses it); exact: a weight per hand pair and board, O(hands^2), river and turn roots."},
            "counting": {"description": "\"auto\" (default: exact up to 3 folded players, 4 M sampled deals beyond), \"exact\" (exact groups of 3, \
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

/// Replaces the files a `bunching` argument names (`from_gtow`, `from_preflop`, a folded range from a GTO Wizard file)
/// by the folded ranges they give, as `folded` with `read_from` for the note ([`crate::inputs`]).
pub(crate) fn resolve(v: &mut Value) -> Result<(), String> {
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
    let ways = ["folded", "default", "from_gtow", "from_preflop"].iter().filter(|k| m.contains_key(**k)).count();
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
            let r = range(f.get("range").ok_or(format!("bunching.folded[{i}]: no range"))?).map_err(|e| format!("bunching.folded[{i}]: {e}"))?;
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
        let (f, d) = default_folded(table, &refs, depth)?;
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

/// What bunching will cost (`estimate`), from the folded players' count and the method.
pub fn estimate(v: &Value, hands: [usize; 2], board_len: usize) -> Result<Value, String> {
    let (f, _) = folded(v)?;
    let method = match v.get("method").and_then(Value::as_str) {
        None => BunchingMethod::Separable,
        Some(s) => BunchingMethod::parse(s)?,
    };
    let e = theta_postflop::bunching::estimate_game(f.len(), method, hands, board_len);
    let seats: Vec<Value> = f.iter().map(|(s, r)| json!({"seat": s, "combos": (r.combos() * 10.0).round() / 10.0})).collect();
    Ok(json!({
        "folded": f.len(), "seats": seats, "method": format!("{method:?}").to_lowercase(),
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
    let method = match v.get("method").and_then(Value::as_str) {
        None => BunchingMethod::Separable,
        Some(s) => BunchingMethod::parse(s)?,
    };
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
    let o = info.as_object_mut().unwrap();
    o.insert("folded".into(), json!(f.iter().map(|x| x.0.clone()).collect::<Vec<_>>()));
    o.insert("method".into(), json!(format!("{method:?}").to_lowercase()));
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
