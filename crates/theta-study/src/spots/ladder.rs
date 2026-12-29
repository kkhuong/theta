//! Exploit ladders (`postflop_ladder`, `postflop_ladders`): "what if this player over-folds by 5, 10, 20 points?" on a
//! solved 2-way spot, after the node-locking method of the owner's coaching notes (poker-coach/tools/NODELOCK.md):
//!
//! - the **whole decision** is locked: the leak moves `points` of the player's range from one kind of action to
//!   another, in the order the leak gives (an over-folder folds his lowest call EV first), and every other hand keeps
//!   its solved mix (theta-postflop's `ladder::step`);
//! - the player's **earlier decisions** on the line are locked at their solved strategy (GTO Wizard's "lock this
//!   player's previous nodes"), so he cannot dodge the leak by playing differently before it;
//! - each step is solved again, warm-started from the step before, on one private copy of the spot (the spot itself is
//!   not changed; when memory is short the spot is written to a `.theta` file while the copy runs, and read back);
//! - per step: the locked decision as played, both players' EV (root and at the decision), the other player's replies
//!   (his decision before this one on the street and his decisions right after it: frequencies, per hand class) and the
//!   lines that change most on the street; each step's tree is saved as a `.theta` file that `postflop_load` opens.
//!
//! The ladder is kept with the spot (`postflop_ladders`) and saved in its `.theta` file.

use super::aim::Goal;
use super::aside::Aside;
use super::{describe_action, get, street_chips, grid_classes, mean, node_report, resolve, results_json, run_solver, save_spot, NodeKind, Spot, NUM_COMBOS};
use crate::Output;
use serde::Deserialize;
use theta_runtime::gains::Rule;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use theta_postflop::ladder::{self as pl, Kind, Leak};

pub fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    Some(match name {
        "postflop_ladder" => ladder(args),
        "postflop_ladders" => ladders(args),
        _ => return None,
    })
}

fn yes() -> bool {
    true
}

fn num(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1e5).round() / 1e5)
    } else {
        Value::Null
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LadderArgs {
    handle: String,
    line: String,
    #[serde(default)]
    leak: Option<String>,
    #[serde(default)]
    steps: Option<Vec<f64>>,
    #[serde(default = "yes")]
    earlier_at_theory: bool,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    accuracy_of: Option<Rule>,
    #[serde(default)]
    max_iterations: Option<u64>,
    #[serde(default)]
    save_to: Option<String>,
    #[serde(default = "yes")]
    keep_trees: bool,
    #[serde(default)]
    precision: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    lines: Option<usize>,
}

pub fn ladder_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle", "line"],
        "properties": {
            "handle": {"type": "string", "description": "A spot from postflop_solve or postflop_load (theta's kernel)."},
            "line": {"type": "string", "description": "The decision of the player with the leak, as postflop_node's line."},
            "leak": {"type": "string", "enum": ["overfold", "overcall", "underbluff", "passive"], "default": "overfold",
                     "description": "overfold: calls become folds, lowest call EV over the fold first (GTO Wizard's overfold ladder). overcall: folds become calls, highest call EV first. underbluff: bets and raises with the least equity become checks (folds facing a bet). passive: bets and raises become checks or calls, the smallest EV gain of the bet first (100 points: never bets or raises here)."},
            "steps": {"type": "array", "items": {"type": "number"}, "default": [5, 10, 20],
                      "description": "Points of the player's range (by reach at the decision) the leak moves at each step, 0 to 100; a step larger than what the range has is capped (applied)."},
            "earlier_at_theory": {"type": "boolean", "default": true, "description": "Lock the player's earlier decisions on the line at their solved strategy (unless locked already), so he cannot dodge the leak before it."},
            "accuracy_of": crate::accuracy::schema_again(),
            "accuracy": crate::accuracy::schema_of_the_target_again(),
            "max_iterations": {"type": "integer", "description": "Iterations per step at most. Default: the spot's own limit, at least 2000 on a flop and 1200 on a turn or a river."},
            "save_to": {"type": "string", "description": "Folder for the steps' trees (step-5.theta, ...; one that is there already stays, and the new one is step-5-2.theta). Default: theta's cache folder, ladders/<handle>-<time>."},
            "keep_trees": {"type": "boolean", "default": true, "description": "Save each step's solved tree (postflop_load opens it)."},
            "precision": {"type": "string", "enum": ["f32", "strategy16"], "default": "strategy16", "description": "The step trees' precision (as postflop_save): strategy16 (smaller, for viewing) or f32 (exact, to lock further)."},
            "name": {"type": "string", "description": "A name for the ladder. It goes into a file saved from the spot: whoever opens it reads it."},
            "lines": {"type": "integer", "default": 5, "description": "How many of the lines that change most to list per step."},
        }
    })
}

pub fn ladders_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle"],
        "properties": {
            "handle": {"type": "string"},
            "index": {"type": "integer", "description": "One ladder (0 = the first run): the whole record, or its export."},
            "format": {"type": "string", "enum": ["json", "csv"], "default": "json", "description": "With index: the export's format (the text of the reply; file writes it)."},
            "file": {"type": "string", "description": "With index: write the export to this file."},
            "remove": {"type": "boolean", "default": false, "description": "With index: forget the ladder (its step trees stay on disk)."},
        }
    })
}

/// The short name of an action: f, x, c, bNN / rNN (% of the pot), allin.
fn short(a: &Value) -> String {
    match a["action"].as_str().unwrap_or("") {
        "fold" => "f".into(),
        "check" => "x".into(),
        "call" => "c".into(),
        k => {
            if a["allin"] == true {
                "allin".into()
            } else {
                format!("{}{:.0}", if k == "raise" { "r" } else { "b" }, a["pct_pot"].as_f64().unwrap_or(0.0))
            }
        }
    }
}

fn kind_of(a: &Value) -> Kind {
    match a["action"].as_str().unwrap_or("") {
        "fold" => Kind::Fold,
        "check" | "call" => Kind::Passive,
        _ => Kind::Aggressive,
    }
}

fn who(p: usize) -> &'static str {
    if p == 0 {
        "OOP"
    } else {
        "IP"
    }
}

/// A decision's actions (described) and, per action, its frequency over the player's range; per hand class too.
struct Freqs {
    player: usize,
    actions: Vec<Value>,
    freq: Vec<f64>,
    /// The player's range mass at the decision (combos).
    mass: f64,
    grid: Map<String, Value>,
}

fn freqs(spot: &mut Spot, path: &str, classes: bool) -> Result<Freqs, String> {
    let NodeKind::Decision { player, pot, invested, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let children = spot.children(path)?;
    let strat = spot.strategy(path)?;
    let range = spot.range(player, path)?.into_iter().next().unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
    let all: Vec<usize> = (0..NUM_COMBOS).collect();
    let actions: Vec<Value> = children
        .iter()
        .map(|c| {
            let mut d = describe_action(c, player, pot, invested, spot.tree_stack, street_chips(path));
            d["short"] = json!(short(&d));
            d
        })
        .collect();
    let freq: Vec<f64> = (0..children.len()).map(|k| strat.get(k).and_then(|r| mean(r, &range, &all)).unwrap_or(0.0)).collect();
    let mut grid = Map::new();
    if classes {
        for c in grid_classes() {
            let idx: Vec<usize> = (0..NUM_COMBOS).filter(|&i| spot.classes[i] == c && range[i] > 0.0).collect();
            if idx.is_empty() {
                continue;
            }
            let combos: f64 = idx.iter().map(|&i| range[i]).sum();
            let s: Vec<Value> = (0..children.len()).map(|k| strat.get(k).and_then(|r| mean(r, &range, &idx)).map(num).unwrap_or(Value::Null)).collect();
            grid.insert(c, json!({"combos": num(combos), "strategy": s}));
        }
    }
    let mass = range.iter().filter(|x| x.is_finite()).sum();
    Ok(Freqs { player, actions, freq, mass, grid })
}

fn freqs_json(f: &Freqs) -> Value {
    json!(f.actions.iter().zip(&f.freq).map(|(a, &x)| json!({"label": a["label"], "short": a["short"], "token": a["token"], "frequency": num(x)})).collect::<Vec<_>>())
}

/// The decisions of the street from `start` on (not past a card), with their line in words; at most `limit`.
fn street_walk(spot: &mut Spot, start: &str, limit: usize) -> Result<Vec<(String, Vec<String>, usize)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![(start.to_string(), Vec::<String>::new())];
    while let Some((path, labels)) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let NodeKind::Decision { player, pot, invested, .. } = spot.node(&path)? else { continue };
        let children = spot.children(&path)?;
        out.push((path.clone(), labels.clone(), player));
        for c in children.iter().rev() {
            let mut l = labels.clone();
            let d = describe_action(c, player, pot, invested, spot.tree_stack, street_chips(&path));
            l.push(format!("{} {}", who(player), short(&d)));
            stack.push((format!("{path}:{c}"), l));
        }
    }
    Ok(out)
}

fn is_card(t: &str) -> bool {
    let b = t.as_bytes();
    b.len() == 2 && b"23456789TJQKA".contains(&b[0].to_ascii_uppercase()) && b"cdhs".contains(&b[1])
}

/// The start of `path`'s street: the path up to its last card (or the root).
fn street_start(path: &str) -> String {
    let tokens: Vec<&str> = path.split(':').collect();
    match tokens.iter().rposition(|t| is_card(t)) {
        Some(i) => tokens[..=i].join(":"),
        None => tokens[..2.min(tokens.len())].join(":"),
    }
}

/// The other player's replies around `path`: his decision before it on the street (if any) and his decisions right after
/// each action of it.
fn reply_paths(spot: &mut Spot, path: &str, player: usize) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let tokens: Vec<&str> = path.split(':').collect();
    let start = street_start(path).split(':').count();
    for end in (start.max(2)..tokens.len()).rev() {
        let p = tokens[..end].join(":");
        if let NodeKind::Decision { player: q, .. } = spot.node(&p)? {
            if q != player {
                out.push((p, "before".to_string()));
                break;
            }
        }
    }
    for c in spot.children(path)? {
        let p = format!("{path}:{c}");
        if let NodeKind::Decision { player: q, .. } = spot.node(&p)? {
            if q != player {
                out.push((p, format!("after {c}")));
            }
        }
    }
    Ok(out)
}

fn line_text(spot: &mut Spot, path: &str) -> String {
    // A path in words, short: "OOP x, IP b33".
    let tokens: Vec<&str> = path.split(':').collect();
    let mut words = Vec::new();
    for end in 2..tokens.len() {
        let p = tokens[..end].join(":");
        match spot.node(&p) {
            Ok(NodeKind::Decision { player, pot, invested, .. }) => {
                let d = describe_action(tokens[end], player, pot, invested, spot.tree_stack, street_chips(&p));
                words.push(format!("{} {}", who(player), short(&d)));
            }
            _ => words.push(tokens[end].to_string()),
        }
    }
    if words.is_empty() {
        "root".into()
    } else {
        words.join(", ")
    }
}

/// What a step (or theory) looks like: the locked decision, the EVs, the replies, the street's frequencies.
struct Reading {
    node: Value,
    game_value: [f64; 2],
    node_ev: [f64; 2],
    replies: Vec<Value>,
    street: Vec<(f64, Vec<f64>)>,
}

fn read(spot: &mut Spot, path: &str, replies: &[(String, String)], street: &[(String, Vec<String>, usize)]) -> Result<Reading, String> {
    let r = results_json(spot);
    let gv = [r["game_value"]["oop"].as_f64().unwrap_or(f64::NAN), r["game_value"]["ip"].as_f64().unwrap_or(f64::NAN)];
    let rep = node_report(spot, path, vec![], false)?;
    let nev = [rep["players"]["oop"]["ev"].as_f64().unwrap_or(f64::NAN), rep["players"]["ip"]["ev"].as_f64().unwrap_or(f64::NAN)];
    let node = freqs_json(&freqs(spot, path, false)?);
    let mut out = Vec::new();
    for (p, at) in replies {
        let f = freqs(spot, p, true)?;
        out.push(json!({"path": p, "at": at, "line": line_text(spot, p), "player": who(f.player), "actions": freqs_json(&f), "grid": f.grid}));
    }
    let mut st = Vec::new();
    for (p, _, _) in street {
        let f = freqs(spot, p, false)?;
        st.push((f.mass, f.freq));
    }
    Ok(Reading { node, game_value: gv, node_ev: nev, replies: out, street: st })
}

/// The lines whose frequencies changed most against theory: (path, words, player, action, before, after).
fn top_lines(spot_locked: &[String], street: &[(String, Vec<String>, usize)], base: &[(f64, Vec<f64>)], now: &[(f64, Vec<f64>)], labels: &[Vec<Value>], top: usize) -> Vec<Value> {
    let mass0: [f64; 2] = [0, 1].map(|p| street.iter().zip(base).filter(|(s, _)| s.2 == p).map(|(_, b)| b.0).fold(0.0, f64::max));
    let mut all = Vec::new();
    for (k, ((path, words, player), (b, n))) in street.iter().zip(base.iter().zip(now)).enumerate() {
        if spot_locked.contains(path) || mass0[*player] <= 0.0 || b.0 / mass0[*player] < 0.01 {
            continue;
        }
        for (a, (x, y)) in b.1.iter().zip(&n.1).enumerate() {
            let d = y - x;
            if d.abs() >= 0.005 {
                let act = &labels[k][a];
                all.push((d.abs(), json!({"path": path, "line": if words.is_empty() { "root".to_string() } else { words.join(", ") }, "player": who(*player),
                    "action": act["short"], "label": act["label"], "before": num(*x), "after": num(*y), "change": num(d)})));
            }
        }
    }
    all.sort_by(|x, y| y.0.total_cmp(&x.0));
    all.into_iter().take(top).map(|x| x.1).collect()
}

/// A new folder for a ladder of the handle `safe` started at `secs`. One of its own: two ladders of one handle started within a second
/// wrote into one another's steps.
fn new_ladder_dir(ladders: &Path, safe: &str, secs: u64) -> Result<PathBuf, String> {
    let mut n = 1;
    loop {
        let dir = ladders.join(if n == 1 { format!("{safe}-{secs}") } else { format!("{safe}-{secs}-{n}") });
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
}

fn ladder_dir(a: &LadderArgs) -> Result<PathBuf, String> {
    let dir = match &a.save_to {
        Some(d) => PathBuf::from(d),
        None => {
            let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let safe: String = a.handle.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
            let ladders = theta_runtime::cache::cache_dir().unwrap_or_else(std::env::temp_dir).join("ladders");
            std::fs::create_dir_all(&ladders).map_err(|e| format!("{}: {e}", ladders.display()))?;
            return new_ladder_dir(&ladders, &safe, secs);
        }
    };
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// A private copy of the spot, exact (a `.theta` file in f32 and back). When the machine has less free memory than
/// the spot holds, the spot itself goes to the file while the copy runs (`spilled`: read it back at the end). Last, what of the spot the
/// copy has not (`saving::left_out`; null: nothing), for the answer.
pub(super) fn private_copy(spot: &mut Spot) -> Result<(Spot, bool, Value), String> {
    let need_mb = spot.resident_bytes() as f64 / 1048576.0;
    let free_mb = super::available_memory_mb(&mut spot.engine).unwrap_or(f64::INFINITY);
    if need_mb * 1.2 > free_mb {
        if !spot.spillable() {
            return Err(format!("a ladder needs a second copy of the tree ({need_mb:.0} MB) and {free_mb:.0} MB are free; this spot cannot be set aside in a file (GPU or upi state)"));
        }
        spot.spill()?;
        let aside = spot.spilled.take().expect("just set aside");
        let copy = spot.read_aside(&aside);
        spot.spilled = Some(aside);
        return Ok((copy?, true, Value::Null));
    }
    let (aside, left_out) = Aside::write(spot)?;
    Ok((spot.read_aside(&aside)?, false, left_out))
}

/// The file of a step's tree in `dir`: `step-5.theta`, or `step-5-2.theta` where another ladder's lies there (its answer names it).
fn step_file(dir: &Path, points: &str) -> Result<PathBuf, String> {
    let mut n = 1;
    loop {
        let file = dir.join(if n == 1 { format!("step-{points}.theta") } else { format!("step-{points}-{n}.theta") });
        match std::fs::File::create_new(&file) {
            Ok(_) => return Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(format!("{}: {e}", file.display())),
        }
    }
}

fn ladder(args: &Value) -> Result<Output, String> {
    let a: LadderArgs = crate::parse(args)?;
    let leak = Leak::parse(a.leak.as_deref().unwrap_or("overfold"))?;
    let mut steps = a.steps.clone().unwrap_or_else(|| vec![5.0, 10.0, 20.0]);
    if steps.is_empty() || steps.iter().any(|s| !(s.is_finite() && *s > 0.0 && *s <= 100.0)) {
        return Err("steps: points between 0 (excluded) and 100".into());
    }
    steps.sort_by(f64::total_cmp);
    steps.dedup();
    let strategy16 = match a.precision.as_deref() {
        None | Some("strategy16") => true,
        Some("f32") => false,
        Some(o) => return Err(format!("precision {o:?}: f32 or strategy16")),
    };
    let top = a.lines.unwrap_or(5);
    let shared = get(&a.handle)?;
    let mut spot = shared.lock().unwrap();
    if !spot.fast {
        return Err("a ladder needs a spot solved with theta's kernel (algorithm \"theta\", the default)".into());
    }
    spot.engine.may_edit_locks()?;
    // The steps are read against the spot as solved: to its own accuracy, or the difference would be the solves'.
    let Goal { accuracy, max, from: accuracy_from } = spot.goal(a.accuracy, a.max_iterations);
    let (path, _) = resolve(&mut spot, &a.line)?;
    let NodeKind::Decision { player, .. } = spot.node(&path)? else {
        return Err(format!("{path} is not a decision"));
    };
    // The leak on the solved strategy: which actions, and the order hands leak in.
    let report = node_report(&mut spot, &path, vec![], true)?;
    let actions: Vec<Value> = report["actions"].as_array().cloned().unwrap_or_default();
    let kinds: Vec<Kind> = actions.iter().map(kind_of).collect();
    let (from, to) = leak.moves(&kinds)?;
    let strat = spot.strategy(&path)?;
    let weight = spot.range(player, &path)?.into_iter().next().unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
    let equity: HashMap<&str, f64> = report["hands"].as_array().into_iter().flatten().filter_map(|h| Some((h["hand"].as_str()?, h["equity"].as_f64()?))).collect();
    let mut key = vec![f64::NAN; NUM_COMBOS];
    for (i, _, ev) in super::lock::action_values(&mut spot, &path, player, &report)? {
        let at = |k: usize| ev.get(k).copied().unwrap_or(f64::NAN);
        key[i] = match leak {
            Leak::Overfold => at(from[0]) - at(to),
            Leak::Overcall => -(at(to) - at(from[0])),
            Leak::Underbluff => equity.get(spot.hands[i].as_str()).copied().unwrap_or(f64::NAN),
            Leak::Passive => from.iter().map(|&k| at(k)).fold(f64::NEG_INFINITY, f64::max) - at(to),
        };
    }
    // A hand that nothing in the other's range beats on the river leaks into no fold (`theta_postflop::unbeaten`).
    let mut kept = 0.0;
    if kinds[to] == Kind::Fold {
        for (i, never) in super::lock::unbeaten_at(&mut spot, &path, player)?.into_iter().enumerate() {
            if never && key[i].is_finite() {
                key[i] = f64::NAN;
                kept += weight[i];
            }
        }
    }
    let planned: Vec<pl::Step> = steps.iter().map(|&p| pl::step(&strat, &weight, &key, &from, to, p)).collect::<Result<_, _>>()?;
    // The player's earlier decisions on the line, at their solved strategy.
    let mut earlier = Vec::new();
    if a.earlier_at_theory {
        let tokens: Vec<&str> = path.split(':').collect();
        for end in 2..tokens.len() {
            let p = tokens[..end].join(":");
            if spot.kept.locked.contains(&p) {
                continue;
            }
            if let NodeKind::Decision { player: q, .. } = spot.node(&p)? {
                if q == player {
                    earlier.push((p.clone(), spot.strategy(&p)?));
                }
            }
        }
    }
    // Theory, read on the spot itself.
    let replies = reply_paths(&mut spot, &path, player)?;
    let street = street_walk(&mut spot, &street_start(&path), 400)?;
    let labels: Vec<Vec<Value>> = street.iter().map(|(p, _, _)| freqs(&mut spot, p, false).map(|f| f.actions)).collect::<Result<_, _>>()?;
    let theory = read(&mut spot, &path, &replies, &street)?;
    if a.keep_trees {
        let ante = spot.kept.inputs.as_ref().map(|i| i.ante);
        ante.map_or(Ok(()), super::blinds::for_a_file).map_err(|e| format!("{e}. The ladder keeps its steps' trees as files: keep_trees false, or say the ante when the spot is solved or saved (postflop_save)"))?;
    }
    let dir = ladder_dir(&a)?;
    let (mut copy, spilled, left_out) = private_copy(&mut spot)?;
    // (A step that iterates nothing keeps the rule of the solve it shows.)
    copy.stop_by(a.accuracy_of.filter(|_| max > 0));
    let rule = copy.stops_by();
    let result = run_steps(&mut copy, &path, &earlier, &steps, &planned, accuracy, max, &replies, &street, &labels, &theory, top, &dir, a.keep_trees, strategy16);
    drop(copy);
    if spilled {
        spot.reload()?;
    }
    let (mut rows, cancelled) = result?;
    if kept > 0.0 {
        for (row, (&asked, plan)) in rows.iter_mut().zip(steps.iter().zip(&planned)) {
            // (Not where the range had no more to move anyway.)
            if plan.applied + 0.01 < asked.min(plan.available) {
                row["why_less"] = json!(crate::models::postflop::NEVER_FOLDS);
            }
        }
    }
    let words = line_text(&mut spot, &path);
    let record = json!({
        "name": a.name.clone().unwrap_or_else(|| format!("{} {} at {}", who(player), leak.name(), words)),
        "path": path, "line": words, "player": who(player), "leak": leak.name(),
        "from": from.iter().map(|&k| short(&actions[k])).collect::<Vec<_>>(), "to": short(&actions[to]),
        "steps": steps, "earlier_at_theory": a.earlier_at_theory, "earlier_locked": earlier.iter().map(|e| e.0.clone()).collect::<Vec<_>>(),
        "accuracy": accuracy, "accuracy_from": accuracy_from, "accuracy_of": rule, "max_iterations": max, "units": if spot.general { "payouts" } else { "chips" },
        "save_to": dir.to_string_lossy(), "cancelled": cancelled,
        "created": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "theory": {"points": 0, "applied": 0, "node": theory.node, "game_value": {"oop": num(theory.game_value[0]), "ip": num(theory.game_value[1])},
                   "node_ev": {"oop": num(theory.node_ev[0]), "ip": num(theory.node_ev[1])}, "replies": theory.replies},
        "rows": rows,
    });
    spot.kept.ladders.push(record.clone());
    let index = spot.kept.ladders.len() - 1;
    let mut out = record.clone();
    out["handle"] = json!(a.handle);
    out["index"] = json!(index);
    let mut text = ladder_text(&record);
    if let Some(why) = left_out.as_array() {
        out["warnings"] = why.iter().filter_map(Value::as_str).map(|w| json!(format!("the ladder's steps are solved without {w}"))).collect();
        out["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).for_each(|w| text.push_str(&format!("warning: {w}\n")));
    }
    Ok(Output { text, json: out })
}

#[allow(clippy::too_many_arguments)]
fn run_steps(
    copy: &mut Spot, path: &str, earlier: &[(String, Vec<Vec<f64>>)], steps: &[f64], planned: &[pl::Step], accuracy: f64, max: u64,
    replies: &[(String, String)], street: &[(String, Vec<String>, usize)], labels: &[Vec<Value>], theory: &Reading, top: usize, dir: &Path,
    keep: bool, strategy16: bool,
) -> Result<(Vec<Value>, bool), String> {
    for (p, rows) in earlier {
        copy.engine.fast_lock(p, rows, None)?;
        if !copy.kept.locked.contains(p) {
            copy.kept.locked.push(p.clone());
        }
    }
    let control = theta_runtime::control::current();
    let mut rows = Vec::new();
    for (k, (&pts, plan)) in steps.iter().zip(planned).enumerate() {
        copy.engine.fast_lock(path, &plan.rows, None)?;
        if !copy.kept.locked.iter().any(|l| l == path) {
            copy.kept.locked.push(path.to_string());
        }
        // Progress: the step's solve, with which step it is.
        let inner = control.clone().map(|c| {
            let outer = c.progress.clone();
            let n = steps.len();
            theta_runtime::control::Control {
                cancel: c.cancel.clone(),
                progress: outer.map(|f| -> theta_runtime::control::ProgressFn {
                    std::sync::Arc::new(move |v: &Value| {
                        let mut v = v.clone();
                        v["ladder"] = json!({"step": k + 1, "steps": n, "points": pts});
                        f(&v)
                    })
                }),
            }
        });
        let started = std::time::Instant::now();
        let run = match inner {
            Some(c) => theta_runtime::control::under(c, || run_solver(copy, accuracy, max, None, None))?,
            None => run_solver(copy, accuracy, max, None, None)?,
        };
        if run["iterations"].as_u64() > Some(0) {
            copy.aimed(accuracy, max, None, true);
        }
        let r = read(copy, path, replies, street)?;
        let lines = top_lines(&copy.kept.locked, street, &theory.street, &r.street, labels, top);
        let file = if keep {
            let f = step_file(dir, &fmt_points(pts))?;
            save_spot(copy, &f.to_string_lossy(), strategy16).inspect_err(|_| drop(std::fs::remove_file(&f)))?;
            Value::String(f.to_string_lossy().into_owned())
        } else {
            Value::Null
        };
        let d = |x: f64, y: f64| num(y - x);
        let mut row = json!({
            "points": pts, "applied": num(plan.applied), "available": num(plan.available),
            "node": r.node,
            "game_value": {"oop": num(r.game_value[0]), "ip": num(r.game_value[1])},
            "change": {"oop": d(theory.game_value[0], r.game_value[0]), "ip": d(theory.game_value[1], r.game_value[1])},
            "node_ev": {"oop": num(r.node_ev[0]), "ip": num(r.node_ev[1])},
            "node_ev_change": {"oop": d(theory.node_ev[0], r.node_ev[0]), "ip": d(theory.node_ev[1], r.node_ev[1])},
            "replies": r.replies, "lines": lines, "file": file,
            "run": {"iterations": run["iterations"], "converged": run["converged"], "exploitability_pct": num(copy.results.exploitability / copy.scale * 100.0), "seconds": num(started.elapsed().as_secs_f64())},
        });
        crate::worst_gain::put(&mut row["run"], copy.results.gain, copy.scale, &super::bunching::two_seats(&copy.kept.spec));
        if let Some(v) = run.get("cfr_variant") {
            row["run"]["cfr_variant"] = v.clone();
        }
        rows.push(row);
        if run["cancelled"] == true {
            return Ok((rows, true));
        }
    }
    Ok((rows, false))
}

fn fmt_points(p: f64) -> String {
    if p.fract() == 0.0 {
        format!("{p:.0}")
    } else {
        format!("{p}").replace('.', "_")
    }
}

/// The ladder as a table: step, the locked decision, EV both players, the first reply.
fn ladder_text(r: &Value) -> String {
    let mut s = format!("{}: {} -> {}, steps in points of {}'s range\n", r["name"].as_str().unwrap_or(""),
        r["from"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("/")).unwrap_or_default(), r["to"].as_str().unwrap_or(""), r["player"].as_str().unwrap_or(""));
    let mix = |n: &Value| n.as_array().into_iter().flatten().map(|a| format!("{} {:.0}%", a["short"].as_str().unwrap_or(""), a["frequency"].as_f64().unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(" ");
    let reply = |rs: &Value| rs.as_array().and_then(|v| v.first()).map(|x| format!("{} after {}: {}", x["player"].as_str().unwrap_or(""), x["line"].as_str().unwrap_or(""), mix(&x["actions"]))).unwrap_or_default();
    let t = &r["theory"];
    s.push_str(&format!("theory  | {} | EV OOP {:.3} IP {:.3} | {}\n", mix(&t["node"]), t["game_value"]["oop"].as_f64().unwrap_or(0.0), t["game_value"]["ip"].as_f64().unwrap_or(0.0), reply(&t["replies"])));
    for row in r["rows"].as_array().into_iter().flatten() {
        s.push_str(&format!("+{:<6} | {} | EV OOP {:+.3} IP {:+.3} | {}\n", row["applied"].as_f64().unwrap_or(0.0), mix(&row["node"]),
            row["change"]["oop"].as_f64().unwrap_or(0.0), row["change"]["ip"].as_f64().unwrap_or(0.0), reply(&row["replies"])));
        if let Some(l) = row["lines"].as_array().and_then(|v| v.first()) {
            s.push_str(&format!("         most changed: {} after {}: {} {:+.0} pts\n", l["player"].as_str().unwrap_or(""), l["line"].as_str().unwrap_or(""), l["action"].as_str().unwrap_or(""), l["change"].as_f64().unwrap_or(0.0) * 100.0));
        }
    }
    if r["accuracy"].as_f64() > Some(0.0) && r["max_iterations"].as_u64() > Some(0) {
        let short: Vec<String> = r["rows"].as_array().into_iter().flatten().filter(|x| x["run"]["converged"] == false).map(|x| format!("+{}", x["points"])).collect();
        let run = json!({"target_exploitability_pct": r["accuracy"], "accuracy_of": r["accuracy_of"], "target_from": r["accuracy_from"], "converged": short.is_empty(), "iterations": 1, "cancelled": r["cancelled"]});
        crate::accuracy::went_to(&run).into_iter().for_each(|l| s.push_str(&format!("{l}\n")));
        if !short.is_empty() {
            s.push_str(&format!("(the steps {})\n", short.join(", ")));
        }
    }
    if r["cancelled"] == true {
        s.push_str("cancelled: the steps above were solved\n");
    }
    s
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LaddersArgs {
    handle: String,
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    format: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    remove: bool,
}

/// A ladder as CSV: one row per step (theory first).
pub fn ladder_csv(r: &Value) -> String {
    let t = &r["theory"];
    let node_cols: Vec<String> = t["node"].as_array().into_iter().flatten().map(|a| format!("{} {}", r["player"].as_str().unwrap_or(""), a["short"].as_str().unwrap_or(""))).collect();
    let reply = t["replies"].as_array().and_then(|v| v.first()).cloned().unwrap_or(Value::Null);
    let reply_cols: Vec<String> = reply["actions"].as_array().into_iter().flatten().map(|a| format!("{} {} {}", reply["player"].as_str().unwrap_or(""), reply["at"].as_str().unwrap_or(""), a["short"].as_str().unwrap_or(""))).collect();
    let mut head = vec!["step".to_string(), "points".into(), "applied".into()];
    head.extend(node_cols.iter().cloned());
    head.extend(["ev_oop".into(), "ev_ip".into(), "change_oop".into(), "change_ip".into()]);
    head.extend(reply_cols.iter().cloned());
    head.push("file".into());
    let q = |s: &str| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() };
    let mut out = head.iter().map(|h| q(h)).collect::<Vec<_>>().join(",") + "\n";
    let f = |v: &Value| v.as_f64().map(|x| format!("{x}")).unwrap_or_default();
    let mut line = |label: &str, row: &Value, change: [&Value; 2]| {
        let mut c = vec![label.to_string(), f(&row["points"]), f(&row["applied"])];
        c.extend(row["node"].as_array().into_iter().flatten().map(|a| f(&a["frequency"])));
        c.extend([f(&row["game_value"]["oop"]), f(&row["game_value"]["ip"]), f(change[0]), f(change[1])]);
        let rep = row["replies"].as_array().and_then(|v| v.first()).cloned().unwrap_or(Value::Null);
        c.extend(rep["actions"].as_array().into_iter().flatten().map(|a| f(&a["frequency"])));
        c.push(row["file"].as_str().unwrap_or("").to_string());
        out.push_str(&(c.iter().map(|x| q(x)).collect::<Vec<_>>().join(",") + "\n"));
    };
    line("theory", t, [&json!(0), &json!(0)]);
    for row in r["rows"].as_array().into_iter().flatten() {
        line(&format!("+{}", f(&row["points"])), row, [&row["change"]["oop"], &row["change"]["ip"]]);
    }
    out
}

fn ladders(args: &Value) -> Result<Output, String> {
    let a: LaddersArgs = crate::parse(args)?;
    let shared = get(&a.handle)?;
    let mut spot = shared.lock().unwrap();
    let Some(i) = a.index else {
        if a.remove || a.file.is_some() || a.format.is_some() {
            return Err("give the index of a ladder".into());
        }
        let list: Vec<Value> = spot
            .kept.ladders
            .iter()
            .enumerate()
            .map(|(i, r)| json!({"index": i, "name": r["name"], "path": r["path"], "line": r["line"], "player": r["player"], "leak": r["leak"], "steps": r["steps"], "cancelled": r["cancelled"]}))
            .collect();
        let text = if list.is_empty() { "no ladders".to_string() } else { list.iter().map(|l| format!("{}: {}", l["index"], l["name"].as_str().unwrap_or(""))).collect::<Vec<_>>().join("\n") };
        return Ok(Output { text, json: json!({"handle": a.handle, "ladders": list}) });
    };
    let record = spot.kept.ladders.get(i).cloned().ok_or_else(|| format!("no ladder {i} (this spot has {})", spot.kept.ladders.len()))?;
    if a.remove {
        spot.kept.ladders.remove(i);
        return Ok(Output { text: format!("removed ladder {i}"), json: json!({"handle": a.handle, "removed": i, "count": spot.kept.ladders.len()}) });
    }
    let (text, format) = match a.format.as_deref() {
        None | Some("json") => (serde_json::to_string_pretty(&record).unwrap_or_default(), "json"),
        Some("csv") => (ladder_csv(&record), "csv"),
        Some(o) => return Err(format!("format {o:?}: json or csv")),
    };
    if let Some(f) = &a.file {
        std::fs::write(f, &text).map_err(|e| format!("{f}: {e}"))?;
    }
    Ok(Output { text, json: json!({"handle": a.handle, "index": i, "format": format, "file": a.file, "ladder": record}) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_ladders_in_one_second_have_a_folder_each() {
        let ladders = theta_runtime::tempdir::TempDir::new("ladder-dirs");
        let dirs = [0, 1, 2].map(|_| new_ladder_dir(&ladders, "spot", 1_767_000_000).unwrap());
        let names = dirs.each_ref().map(|d| d.file_name().unwrap().to_str().unwrap());
        assert_eq!(names, ["spot-1767000000", "spot-1767000000-2", "spot-1767000000-3"]);
        assert!(dirs.iter().all(|d| d.is_dir()));
        // Another reason than a folder that is there ends it.
        assert!(new_ladder_dir(&ladders.join("missing"), "spot", 1).is_err());
    }
}
