//! Exploit ladders (`postflop_ladder`, `postflop_ladders`): "what if this player over-folds by 5, 10, 20 points?" on a
//! solved 2-way spot, after the node-locking method of the owner's coaching notes (poker-coach/tools/NODELOCK.md):
//!
//! - the **whole decision** is locked: the leak moves `points` of the player's range from one kind of action to
//!   another, in the order the leak gives (an over-folder folds his lowest call EV first), and every other hand keeps
//!   its solved mix (`leak::step`);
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
use super::call_value::CallValue;
use super::lock::is_card_name;
use theta_postflop::settle::range_frequencies_by_row;
use super::ladder_record::{num, HandClass, Grid, Ladder, Line, Played, Reply, Row, Run, Side, Theory, Units};
use super::action::{Action, Kind};
use super::leak::{self, ActionGroup, Leak};
use super::{get, grid_classes, mean, quality, read_node, resolve, run_solver, save_spot, NodeKind, Spot, NUM_COMBOS};
use crate::Output;
use serde::Deserialize;
use theta_runtime::gains::Rule;
use theta_runtime::quality::Quality;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    precision: Option<theta_runtime::stored::Precision>,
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
fn short(a: &Action) -> String {
    match a.action {
        Kind::Fold => "f".into(),
        Kind::Check => "x".into(),
        Kind::Call => "c".into(),
        _ if a.is_allin() => "allin".into(),
        k => format!("{}{:.0}", if k == Kind::Raise { "r" } else { "b" }, a.pct_pot.unwrap_or(0.0)),
    }
}

fn kind_of(a: &Action) -> ActionGroup {
    match a.action {
        Kind::Fold => ActionGroup::Fold,
        Kind::Check | Kind::Call => ActionGroup::Passive,
        Kind::Bet | Kind::Raise => ActionGroup::Aggressive,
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
    actions: Vec<Action>,
    freq: Vec<f64>,
    /// The player's range mass at the decision (combos).
    mass: f64,
    grid: Grid,
}

fn freqs(spot: &mut Spot, path: &str, classes: bool) -> Result<Freqs, String> {
    let NodeKind::Decision { player, .. } = spot.node(path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let actions = spot.actions(path)?;
    let strat = spot.strategy(path)?;
    let range = spot.range(player, path)?.into_iter().next().unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
    // (No hand gets there: no frequencies, which is not 0 %.)
    let freq = Some(range_frequencies_by_row(&strat, &range)).filter(|f| !f.is_empty()).unwrap_or_else(|| vec![f64::NAN; actions.len()]);
    let mut grid = Grid::new();
    if classes {
        for c in grid_classes() {
            let idx: Vec<usize> = (0..NUM_COMBOS).filter(|&i| spot.classes[i] == c && range[i] > 0.0).collect();
            if idx.is_empty() {
                continue;
            }
            let combos: f64 = idx.iter().map(|&i| range[i]).sum();
            let strategy = (0..actions.len()).map(|k| strat.get(k).and_then(|r| mean(r, &range, &idx)).and_then(num)).collect();
            grid.push((c, HandClass { combos: num(combos), strategy }));
        }
    }
    let mass = range.iter().filter(|x| x.is_finite()).sum();
    Ok(Freqs { player, actions, freq, mass, grid })
}

fn played(f: &Freqs) -> Vec<Played> {
    f.actions.iter().zip(&f.freq).map(|(a, &x)| Played { label: a.label.clone(), short: short(a), token: a.token.clone(), frequency: num(x) }).collect()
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
            let d = spot.action(&path, c, player, pot, invested);
            l.push(format!("{} {}", who(player), short(&d)));
            stack.push((format!("{path}:{c}"), l));
        }
    }
    Ok(out)
}

/// The start of `path`'s street: the path up to its last card (or the root).
fn street_start(path: &str) -> String {
    let tokens: Vec<&str> = path.split(':').collect();
    match tokens.iter().rposition(|t| is_card_name(t)) {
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
    let mut words = Vec::new();
    for (at, token) in super::steps(path) {
        match spot.node(&at) {
            Ok(NodeKind::Decision { player, pot, invested, .. }) => {
                let d = spot.action(&at, token, player, pot, invested);
                words.push(format!("{} {}", who(player), short(&d)));
            }
            _ => words.push(token.to_string()),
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
    node: Vec<Played>,
    game_value: [f64; 2],
    node_ev: [f64; 2],
    replies: Vec<Reply>,
    street: Vec<(f64, Vec<f64>)>,
}

fn read(spot: &mut Spot, path: &str, replies: &[(String, String)], street: &[(String, Vec<String>, usize)]) -> Result<Reading, String> {
    let gv = spot.results.ev;
    let nev = read_node(spot, path, vec![], false)?.values.map(|v| v.ev.unwrap_or(f64::NAN));
    let node = played(&freqs(spot, path, false)?);
    let mut out = Vec::new();
    for (p, at) in replies {
        let f = freqs(spot, p, true)?;
        out.push(Reply { path: p.clone(), at: at.clone(), line: line_text(spot, p), player: Side::of(f.player), actions: played(&f), grid: f.grid });
    }
    let mut st = Vec::new();
    for (p, _, _) in street {
        let f = freqs(spot, p, false)?;
        st.push((f.mass, f.freq));
    }
    Ok(Reading { node, game_value: gv, node_ev: nev, replies: out, street: st })
}

/// The lines whose frequencies changed most against theory: (path, words, player, action, before, after).
fn top_lines(spot_locked: &[String], street: &[(String, Vec<String>, usize)], base: &[(f64, Vec<f64>)], now: &[(f64, Vec<f64>)], labels: &[Vec<Played>], top: usize) -> Vec<Line> {
    let mass0: [f64; 2] = [0, 1].map(|p| street.iter().zip(base).filter(|(s, _)| s.2 == p).map(|(_, b)| b.0).fold(0.0, f64::max));
    let mut all = Vec::new();
    for (k, ((path, words, player), (b, n))) in street.iter().zip(base.iter().zip(now)).enumerate() {
        if spot_locked.contains(path) || mass0[*player] <= 0.0 || b.0 / mass0[*player] < 0.01 {
            continue;
        }
        // (The most aggressive first, as everywhere: a decision lists its fold first and its biggest size last.)
        for (a, (x, y)) in b.1.iter().zip(&n.1).enumerate().rev() {
            let d = y - x;
            if d.abs() >= 0.005 {
                let act = &labels[k][a];
                let line = if words.is_empty() { "root".to_string() } else { words.join(", ") };
                // (To a millionth: the two actions of a decision change alike, and stay in that order.)
                all.push(((d.abs() * 1e6).round(), Line { path: path.clone(), line, player: Side::of(*player), action: act.short.clone(), label: act.label.clone(), before: num(*x), after: num(*y), change: num(d) }));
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
pub(super) fn private_copy(spot: &mut Spot) -> Result<(Spot, bool, Option<Vec<String>>), String> {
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
        return Ok((copy?, true, None));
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
    let strategy16 = a.precision != Some(theta_runtime::stored::Precision::F32);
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
    let node = read_node(&mut spot, &path, vec![], true)?;
    let kinds: Vec<ActionGroup> = node.actions.iter().map(|a| kind_of(&a.action)).collect();
    let (from, to) = leak.moves(&kinds)?;
    let strat = spot.strategy(&path)?;
    let weight = spot.range(player, &path)?.into_iter().next().unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
    let equity: HashMap<usize, f64> = node.hands.iter().filter_map(|h| Some((h.at, h.equity?))).collect();
    let mut key = vec![f64::NAN; NUM_COMBOS];
    // Who folds more or less to a bet that is hardly ever made: as with a nodelock to a frequency.
    let actions = spot.actions(&path)?;
    let call = match leak {
        Leak::Overfold | Leak::Overcall => CallValue::at(&spot, &path, player, &actions)?,
        Leak::Underbluff | Leak::Passive => None,
    };
    for (i, _, ev) in super::lock::action_values(&mut spot, &path, player, &node)? {
        let at = |k: usize| ev.get(k).copied().unwrap_or(f64::NAN);
        let call_over_fold = |called: usize, fold: usize| call.as_ref().map_or(at(called) - at(fold), |call| call.over_the_fold(i).unwrap_or(f64::NAN));
        key[i] = match leak {
            Leak::Overfold => call_over_fold(from[0], to),
            Leak::Overcall => -call_over_fold(to, from[0]),
            Leak::Underbluff => equity.get(&i).copied().unwrap_or(f64::NAN),
            Leak::Passive => from.iter().map(|&k| at(k)).fold(f64::NEG_INFINITY, f64::max) - at(to),
        };
    }
    // A hand that nothing in the other's range beats on the river leaks into no fold (`crate::unbeaten`).
    let mut kept = 0.0;
    if kinds[to] == ActionGroup::Fold {
        for (i, never) in super::lock::unbeaten_at(&mut spot, &path, player)?.into_iter().enumerate() {
            if never && key[i].is_finite() {
                key[i] = f64::NAN;
                kept += weight[i];
            }
        }
    }
    let planned: Vec<leak::Step> = steps.iter().map(|&p| leak::step(&strat, &weight, &key, &from, to, p)).collect::<Result<_, _>>()?;
    // The player's earlier decisions on the line, at their solved strategy.
    let mut earlier = Vec::new();
    if a.earlier_at_theory {
        for p in super::decisions_before(&mut spot, &path)? {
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
    let labels: Vec<Vec<Played>> = street.iter().map(|(p, _, _)| freqs(&mut spot, p, false).map(|f| played(&f))).collect::<Result<_, _>>()?;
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
                row.why_less = Some(crate::models::postflop::NEVER_FOLDS.into());
            }
        }
    }
    let words = line_text(&mut spot, &path);
    let record = Ladder {
        name: a.name.clone().unwrap_or_else(|| format!("{} {} at {}", who(player), leak.name(), words)),
        path, line: words, player: Side::of(player), leak,
        from: from.iter().map(|&k| short(&node.actions[k].action)).collect(), to: short(&node.actions[to].action),
        steps, earlier_at_theory: a.earlier_at_theory, earlier_locked: earlier.iter().map(|e| e.0.clone()).collect(),
        accuracy, accuracy_from: accuracy_from.into(), accuracy_of: rule, max_iterations: max, units: if spot.general { Units::Payouts } else { Units::Chips },
        save_to: Some(dir.to_string_lossy().into()), cancelled,
        created: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        theory: Theory { points: 0.0, applied: 0.0, node: theory.node, game_value: theory.game_value.into(), node_ev: theory.node_ev.into(), replies: theory.replies },
        rows,
    };
    let mut out = json!(record);
    out["handle"] = json!(a.handle);
    out["index"] = json!(spot.kept.ladders.len());
    let mut text = record.text();
    of_the_ladder(&record, &spot).put(&mut out, &mut text);
    spot.kept.ladders.push(record);
    if let Some(why) = left_out {
        let warnings: Vec<String> = why.iter().map(|w| format!("the ladder's steps are solved without {w}")).collect();
        warnings.iter().for_each(|w| text.push_str(&format!("warning: {w}\n")));
        out["warnings"] = json!(warnings);
    }
    Ok(Output { text, json: out })
}

#[allow(clippy::too_many_arguments)]
fn run_steps(
    copy: &mut Spot, path: &str, earlier: &[(String, Vec<Vec<f64>>)], steps: &[f64], planned: &[leak::Step], accuracy: f64, max: u64,
    replies: &[(String, String)], street: &[(String, Vec<String>, usize)], labels: &[Vec<Played>], theory: &Reading, top: usize, dir: &Path,
    keep: bool, strategy16: bool,
) -> Result<(Vec<Row>, bool), String> {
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
        if run.iterations > 0 {
            copy.aimed(accuracy, max, None, true);
        }
        let r = read(copy, path, replies, street)?;
        let lines = top_lines(&copy.kept.locked, street, &theory.street, &r.street, labels, top);
        let file = if keep {
            let f = step_file(dir, &fmt_points(pts))?;
            save_spot(copy, &f.to_string_lossy(), strategy16).inspect_err(|_| drop(std::fs::remove_file(&f)))?;
            Some(f.to_string_lossy().into_owned())
        } else {
            None
        };
        let since = |x: [f64; 2], y: [f64; 2]| [y[0] - x[0], y[1] - x[1]].into();
        let crate::worst_gain::Sides { worst_gain, weaker_side } = copy.sides();
        rows.push(Row {
            points: pts, applied: num(plan.applied), available: num(plan.available), node: r.node,
            game_value: r.game_value.into(), change: since(theory.game_value, r.game_value), node_ev: r.node_ev.into(), node_ev_change: since(theory.node_ev, r.node_ev),
            replies: r.replies, lines, file, why_less: None,
            run: Run {
                iterations: run.iterations, converged: run.converged, exploitability_pct: num(copy.results.exploitability / copy.scale * 100.0),
                seconds: num(started.elapsed().as_secs_f64()), worst_gain, weaker_side,
                cfr_variant: run.cfr_variant.as_deref().map(theta_postflop::kernel::CfrVariant::parse).transpose()?,
            },
        });
        if run.cancelled {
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

/// How good a ladder is: the least good of the spot it starts from and its steps, each a solve of its own.
fn of_the_ladder(ladder: &Ladder, spot: &Spot) -> Quality {
    let limit = quality::limit_of(spot);
    let steps = ladder.rows.iter().map(|row| (format!("step {}", row.points), Quality::of_gain(limit, row.run.worst_gain.as_ref().map(|side| side.gain_pct))));
    Quality::worst_of(std::iter::once(("at theory".to_string(), quality::of_hand(spot))).chain(steps))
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
            .map(|(i, r)| json!({"index": i, "name": r.name, "path": r.path, "line": r.line, "player": r.player, "leak": r.leak, "steps": r.steps, "cancelled": r.cancelled}))
            .collect();
        let text = if list.is_empty() { "no ladders".to_string() } else { spot.kept.ladders.iter().enumerate().map(|(i, l)| format!("{i}: {}", l.name)).collect::<Vec<_>>().join("\n") };
        return Ok(Output { text, json: json!({"handle": a.handle, "ladders": list}) });
    };
    let record = spot.kept.ladders.get(i).cloned().ok_or_else(|| format!("no ladder {i} (this spot has {})", spot.kept.ladders.len()))?;
    if a.remove {
        spot.kept.ladders.remove(i);
        return Ok(Output { text: format!("removed ladder {i}"), json: json!({"handle": a.handle, "removed": i, "count": spot.kept.ladders.len()}) });
    }
    let quality = of_the_ladder(&record, &spot);
    // An export is for others to read: without the folders of this computer, as in a saved file.
    let given = super::ladder_record::of_a_file(record.clone());
    let (text, format) = match a.format.as_deref() {
        // (The file says how good it is too.)
        None | Some("json") => {
            let mut export = json!(given);
            export["quality"] = json!(quality);
            (serde_json::to_string_pretty(&export).unwrap_or_default(), "json")
        }
        Some("csv") => (given.csv(), "csv"),
        Some(o) => return Err(format!("format {o:?}: json or csv")),
    };
    if let Some(f) = &a.file {
        theta_runtime::files::write_over(f.as_ref(), &text).map_err(|e| format!("{f}: {e}"))?;
    }
    Ok(Output { text, json: json!({"quality": quality, "handle": a.handle, "index": i, "format": format, "file": a.file, "ladder": record}) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A decision no hand gets to has no frequencies: that is not 0 % of each action.
    #[test]
    fn no_hands_have_no_frequencies() {
        super::super::solve(&json!({"handle": "ladder_without_hands", "board": "Kh7d2c9s4h", "pot": 10, "stack": 30, "oop_range": "AA,QQ", "ip_range": "KK,JJ",
            "bets": {"river": {"bet": "50", "raise": "60"}}, "max_iterations": 20, "accuracy": 0.0})).unwrap();
        super::super::lock::lock(&json!({"handle": "ladder_without_hands", "line": "", "strategy": {"all": [1.0, 0.0]}, "max_iterations": 0})).unwrap();
        let spot = get("ladder_without_hands").unwrap();
        let mut spot = spot.lock().unwrap();
        for (line, hands) in [("bet 50, raise 60", false), ("check", true)] {
            let path = resolve(&mut spot, line).unwrap().0;
            assert!(played(&freqs(&mut spot, &path, false).unwrap()).iter().all(|p| p.frequency.is_some() == hands), "{line}");
        }
        drop(spot);
        super::super::spots().remove("ladder_without_hands");
    }

    /// Two actions that change alike: the more aggressive one first.
    #[test]
    fn equal_changes_go_from_the_most_aggressive_action_on() {
        let act = |short: &str| Played { label: short.into(), short: short.into(), token: short.into(), frequency: None };
        let street = [("r:0:b5".to_string(), vec!["bet 50".to_string()], 0)];
        let line = |names: &[&str], before: Vec<f64>, now: Vec<f64>| -> Vec<String> {
            let labels = [names.iter().map(|n| act(n)).collect::<Vec<_>>()];
            top_lines(&[], &street, &[(1.0, before)], &[(1.0, now)], &labels, 9).into_iter().map(|l| l.action).collect()
        };
        assert_eq!(line(&["fold", "call"], vec![0.4, 0.6], vec![0.5, 0.5]), ["call", "fold"]);
        assert_eq!(line(&["fold", "call", "r60", "r100"], vec![0.25; 4], vec![0.3, 0.2, 0.3, 0.2]), ["r100", "r60", "call", "fold"]);
        assert_eq!(line(&["fold", "call", "r60"], vec![0.5, 0.3, 0.2], vec![0.2, 0.5, 0.3]), ["fold", "call", "r60"]);
    }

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
