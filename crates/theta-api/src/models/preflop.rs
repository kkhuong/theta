//! Player models on seats of the enumerated preflop engine (`nash` `models`) and preflop trust
//! the read (`preflop_trust`). After GTOpen's Preflop Lab seat models and hero-mode trust dial
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0; ideas only, reimplemented here).
//!
//! A modelled seat's read is a whole strategy for each of its decisions:
//!
//! 1. the hand is first solved without models (the equilibrium, on a copy);
//! 2. each decision of the seat is classified (`SPOTS`: first in, facing limpers, facing an open,
//!    facing a 3-bet ...) and looked up in the model by position (the seat's name, its group
//!    (`EP`, `BTN` ...), then `any`);
//! 3. the model's frequencies become hand-class rows the way GTO Wizard's frequency lock fills
//!    them, by least EV loss: all-in, then raise, then call take the classes with the highest
//!    equilibrium EV gain of that action over what is left, until the model's share of the
//!    seat's range (as the model reaches the decision) takes it; the rest folds. Actions the
//!    model leaves out share the remainder in the equilibrium's proportions. A decision the
//!    model has nothing for plays the equilibrium (evidence `equilibrium`).
//!
//! Then the hand is solved with the reads locked (everyone else adapts: the maximal exploit), or
//! with `trust` below 1 as a restricted Nash response (theta-core `nash::rnr`).

use super::{resolve, value};
use crate::Output;
use serde_json::{json, Map, Value};
use theta_core::betting::{Action, ActionKind};
use theta_core::hands::{class_weight, NUM_CLASSES as N};
use theta_core::nash::{EquityModel, Hands, NodeKind, Solver};

const GROUPS: [&str; 4] = ["allin", "raise", "call", "fold"];

/// A seat name of theta's tables (`nash` `seats`), or BTN.
pub fn is_seat_name(s: &str) -> bool {
    matches!(s, "UTG" | "UTG+1" | "UTG+2" | "LJ" | "HJ" | "CO" | "BU" | "BTN" | "SB" | "BB")
}

/// The keys a seat's numbers are looked up under, most specific first.
fn position_keys(seat: &str) -> Vec<String> {
    let group = match seat {
        "BU" | "BTN" => "BTN",
        s if s.starts_with("UTG") || s.starts_with('U') && s[1..].parse::<u32>().is_ok() => "EP",
        s => s,
    };
    let mut keys = vec![seat.to_string()];
    for k in [group, "any"] {
        if !keys.iter().any(|x| x == k) {
            keys.push(k.to_string());
        }
    }
    keys
}

/// What happened before a decision of `actor` on the preflop street (`SPOTS`).
pub fn classify(path: &[Action], actor: usize) -> &'static str {
    let (mut raises, mut limpers) = (0usize, 0usize);
    let mut own: Option<(ActionKind, usize)> = None;
    for a in path.iter().filter(|a| a.street == 0) {
        if a.player as usize == actor {
            own = Some((a.kind, raises));
        }
        match a.kind {
            ActionKind::Raise => raises += 1,
            ActionKind::Call if raises == 0 => limpers += 1,
            _ => {}
        }
    }
    match own {
        None if raises == 0 && limpers == 0 => "rfi",
        None if raises == 0 => "vs_limp",
        None if raises == 1 => "vs_open",
        None => "cold_vs_3bet",
        Some((ActionKind::Raise, 0)) => "vs_3bet",
        Some((ActionKind::Raise, _)) => "vs_4bet",
        Some((_, 0)) => "limp_vs_raise",
        Some(_) => "call_vs_raise",
    }
}

fn group_of(a: &Action) -> usize {
    match a.kind {
        ActionKind::Raise if a.all_in => 0,
        ActionKind::Raise => 1,
        ActionKind::Check | ActionKind::Call => 2,
        ActionKind::Fold => 3,
    }
}

/// The models argument of `nash`.
struct Assignment {
    /// (seat index, seat name, profile)
    seats: Vec<(usize, String, Value)>,
    hero: Option<usize>,
    trust: Option<f64>,
    equilibrium_iterations: Option<usize>,
}

fn seat_index(names: &[String], key: &str) -> Result<usize, String> {
    let k = if key.eq_ignore_ascii_case("BTN") { "BU" } else { key };
    names
        .iter()
        .position(|n| n.eq_ignore_ascii_case(k))
        .or_else(|| key.parse::<usize>().ok().filter(|&i| i < names.len()))
        .ok_or_else(|| format!("models: no seat \"{key}\" at this table ({})", names.join(", ")))
}

fn assignment(m: &Value, names: &[String]) -> Result<Assignment, String> {
    let o = m.as_object().ok_or("models: {seats: {seat: model}, hero, trust}")?;
    for k in o.keys() {
        if !["seats", "hero", "trust", "dir", "equilibrium_iterations"].contains(&k.as_str()) {
            return Err(format!("models: unknown field \"{k}\" (seats, hero, trust, dir, equilibrium_iterations)"));
        }
    }
    let dir = o.get("dir").and_then(Value::as_str);
    let mut seats = Vec::new();
    for (k, v) in o.get("seats").and_then(Value::as_object).ok_or("models.seats: {seat: model name or profile}")? {
        if v.is_null() {
            continue;
        }
        let i = seat_index(names, k)?;
        seats.push((i, names[i].clone(), resolve(v, dir)?));
    }
    seats.sort_by_key(|s| s.0);
    let hero = match o.get("hero").and_then(Value::as_str) {
        Some(h) => Some(seat_index(names, h)?),
        None => None,
    };
    if let Some(h) = hero {
        if seats.iter().any(|s| s.0 == h) {
            return Err(format!("models: the hero ({}) has a model; the hero is the one who adapts", names[h]));
        }
    }
    let trust = o.get("trust").and_then(Value::as_f64);
    if let Some(t) = trust {
        if !(0.0..=1.0).contains(&t) {
            return Err("models.trust: between 0 and 1".into());
        }
    }
    Ok(Assignment { seats, hero, trust, equilibrium_iterations: o.get("equilibrium_iterations").and_then(Value::as_u64).map(|x| x as usize) })
}

/// Puts the models of `m` on the solver's seats (see the module): locks the reads, or turns
/// trust the read on. `iterations`: the equilibrium pre-solve's (the call's own by default).
pub(crate) fn apply(solver: &mut Solver, m: &Value, iterations: usize) -> Result<(), String> {
    let names = crate::nash::seat_names(solver.setup.players(), solver.setup.skip_sb);
    let a = assignment(m, &names)?;
    if a.seats.is_empty() {
        return Ok(());
    }
    // 1. the equilibrium, on a copy
    let mut eq = solver.clone();
    eq.iterate(a.equilibrium_iterations.unwrap_or(iterations).max(1))?;
    // 2-3. the reads, top-down so that each decision knows how the read reaches it
    let mut reads: Vec<(usize, Vec<Hands>)> = Vec::new();
    let mut info = Vec::new();
    let mut by_node: std::collections::HashMap<usize, Vec<Hands>> = Default::default();
    for i in 0..solver.nodes.len() {
        let NodeKind::Decision(d) = &solver.nodes[i].kind else { continue };
        let Some((_, seat_name, profile)) = a.seats.iter().find(|s| s.0 == d.actor) else { continue };
        // The read's own reach of the decision.
        let mut reach = vec![1.0; N];
        let mut at = i;
        while let Some((parent, pos)) = solver.nodes[at].parent {
            if let Some(rows) = by_node.get(&parent) {
                for h in 0..N {
                    reach[h] *= rows[pos][h];
                }
            }
            at = parent;
        }
        let (rows, node_info) = read_rows(&eq, i, seat_name, profile, &reach)?;
        by_node.insert(i, rows.clone());
        reads.push((i, rows));
        info.push(node_info);
    }
    match a.trust {
        Some(p) => solver.set_trust(&reads, p)?,
        None => {
            for (i, rows) in &reads {
                solver.lock_strategy(*i, rows)?;
            }
        }
    }
    let seats: Map<String, Value> = a
        .seats
        .iter()
        .map(|(_, name, p)| (name.clone(), json!({"model": p["name"], "kind": p["kind"], "evidence": super::evidence_counts(p)})))
        .collect();
    let covered = info.iter().filter(|x| x["evidence"] != "equilibrium").count();
    solver.note = Some(
        json!({"seats": seats, "hero": a.hero.map(|h| names[h].clone()), "trust": a.trust, "decisions": info.len(), "modelled": covered,
               "nodes": info, "equilibrium_iterations": a.equilibrium_iterations.unwrap_or(iterations).max(1)})
        .to_string(),
    );
    Ok(())
}

/// The read of one decision from the model, and what was used.
fn read_rows(eq: &Solver, node: usize, seat_name: &str, profile: &Value, reach: &[f64]) -> Result<(Vec<Hands>, Value), String> {
    let n_path = &eq.nodes[node];
    let NodeKind::Decision(d) = &n_path.kind else { unreachable!() };
    let actor = d.actor;
    let spot = classify(&n_path.path, actor);
    let children = d.children.clone();
    let k = children.len();
    let acts: Vec<Action> = children.iter().map(|&c| eq.nodes[c].edge[0]).collect();
    let group: Vec<usize> = acts.iter().map(group_of).collect();
    let present = |g: usize| group.contains(&g);
    let labels: Vec<String> = acts.iter().map(|a| a.to_string()).collect();
    let base = json!({"path": n_path.path_string(), "seat": seat_name, "spot": spot, "actions": labels});

    // The model's entry: by position, spot first, then the position's "any" spot.
    let keys = position_keys(seat_name);
    let entry = keys
        .iter()
        .find_map(|p| profile["preflop"].get(p).and_then(|s| s.get(spot)).map(|e| (p.clone(), spot, e)))
        .or_else(|| keys.iter().find_map(|p| profile["preflop"].get(p).and_then(|s| s.get("any")).map(|e| (p.clone(), "any", e))));
    let Some((pos_key, spot_key, entry)) = entry else {
        let mut v = base;
        v["evidence"] = json!("equilibrium");
        return Ok((d.strategy.clone(), v));
    };

    let w: Vec<f64> = {
        let w: Vec<f64> = (0..N).map(|h| class_weight(h) as f64 * reach[h]).collect();
        if w.iter().sum::<f64>() > 0.0 { w } else { (0..N).map(|h| class_weight(h) as f64).collect() }
    };
    let total_w: f64 = w.iter().sum();
    // The equilibrium's share of each group, as the read reaches the decision.
    let mut eq_share = [0.0; 4];
    for i in 0..k {
        for h in 0..N {
            eq_share[group[i]] += w[h] * d.strategy[i][h] / total_w;
        }
    }
    // The model's numbers, moved onto the groups this tree has.
    let mut given: [Option<f64>; 4] = [None; 4];
    let mut evidence: Map<String, Value> = Map::new();
    for (g, name) in GROUPS.iter().enumerate() {
        if let Some((v, e, n)) = entry.get(*name).and_then(value) {
            given[g] = Some(v);
            evidence.insert(name.to_string(), json!({"value": v, "evidence": e, "n": n}));
        }
    }
    let mut merge = |from: usize, to: usize| {
        if !present(from) {
            if let Some(v) = given[from].take() {
                given[to] = Some(given[to].unwrap_or(0.0) + v);
            }
        }
    };
    merge(0, 1);
    merge(1, 0);
    merge(2, 3);
    merge(3, 2);
    let mut target = [0.0; 4];
    let given_sum: f64 = (0..4).filter(|&g| present(g)).filter_map(|g| given[g]).sum();
    let missing: Vec<usize> = (0..4).filter(|&g| present(g) && given[g].is_none()).collect();
    for g in 0..4 {
        if present(g) {
            target[g] = given[g].unwrap_or(0.0);
        }
    }
    if given_sum > 1.0 || missing.is_empty() {
        let s = given_sum.max(1e-12);
        for t in target.iter_mut() {
            *t /= s;
        }
    } else {
        let rest = 1.0 - given_sum;
        let eq_missing: f64 = missing.iter().map(|&g| eq_share[g]).sum();
        for &g in &missing {
            target[g] = if eq_missing > 1e-12 { rest * eq_share[g] / eq_missing } else { rest / missing.len() as f64 };
            evidence.insert(GROUPS[g].to_string(), json!({"value": target[g], "evidence": "estimated", "note": "the remainder, in the equilibrium's proportions"}));
        }
    }

    // The EV of each action for each class, at equilibrium.
    let mut ev: Vec<Hands> = Vec::with_capacity(k);
    for &c in &children {
        ev.push(eq.hand_evs_at(c, actor)?.into_iter().map(|x| if x.is_nan() { f64::NEG_INFINITY } else { x }).collect());
    }
    // A preferred raise size, when the model gives one.
    let bb = eq.setup.big_blind as f64;
    let faced = n_path.path.iter().filter(|a| a.street == 0 && a.kind == ActionKind::Raise).map(|a| a.amount).max();
    let preferred: Option<usize> = {
        let want = match faced {
            None => entry.get("raise_to_bb").and_then(value).map(|x| x.0 * bb),
            Some(f) => entry.get("raise_x").and_then(value).map(|x| x.0 * f as f64),
        };
        want.and_then(|want| (0..k).filter(|&i| group[i] == 1).min_by(|&x, &y| {
            let dx = (acts[x].amount as f64 - want).abs();
            let dy = (acts[y].amount as f64 - want).abs();
            dx.total_cmp(&dy)
        }))
    };
    let best_in = |g: usize, h: usize| -> Option<usize> {
        if g == 1 {
            if let Some(p) = preferred {
                return Some(p);
            }
        }
        (0..k).filter(|&i| group[i] == g).max_by(|&x, &y| ev[x][h].total_cmp(&ev[y][h]).then(y.cmp(&x)))
    };

    let order: Vec<usize> = (0..4).filter(|&g| present(g)).collect();
    let mut rows = vec![vec![0.0; N]; k];
    let mut left = vec![1.0f64; N];
    for (step, &g) in order.iter().enumerate() {
        let last = step + 1 == order.len();
        if last {
            for h in 0..N {
                let a = best_in(g, h).expect("present");
                rows[a][h] += left[h];
                left[h] = 0.0;
            }
            break;
        }
        let later: Vec<usize> = order[step + 1..].to_vec();
        let score = |h: usize| {
            let mine = (0..k).filter(|&i| group[i] == g).map(|i| ev[i][h]).fold(f64::NEG_INFINITY, f64::max);
            let other = (0..k).filter(|&i| later.contains(&group[i])).map(|i| ev[i][h]).fold(f64::NEG_INFINITY, f64::max);
            if mine == f64::NEG_INFINITY { f64::NEG_INFINITY } else if other == f64::NEG_INFINITY { f64::INFINITY } else { mine - other }
        };
        let scores: Vec<f64> = (0..N).map(score).collect();
        let mut sorted: Vec<usize> = (0..N).collect();
        sorted.sort_by(|&x, &y| scores[y].total_cmp(&scores[x]).then(x.cmp(&y)));
        let mut need = target[g] * total_w;
        let mut cut = f64::NEG_INFINITY;
        let mut share = vec![0.0; N];
        for &h in &sorted {
            if w[h] <= 0.0 {
                continue;
            }
            if need <= 1e-12 {
                cut = scores[h];
                break;
            }
            let s = left[h].min(need / w[h]);
            share[h] = s;
            need -= s * w[h];
            if s < left[h] {
                cut = scores[h];
                break;
            }
        }
        for h in 0..N {
            if w[h] <= 0.0 {
                // Classes the read never brings here: by the same cut, for a complete strategy.
                share[h] = if scores[h] > cut { left[h] } else { 0.0 };
            }
            if share[h] > 0.0 {
                let a = best_in(g, h).expect("present");
                rows[a][h] += share[h];
                left[h] -= share[h];
            }
        }
    }
    // Rounding: every class adds up to exactly 1.
    for h in 0..N {
        let s: f64 = (0..k).map(|i| rows[i][h]).sum();
        for row in rows.iter_mut() {
            row[h] = (row[h] / s).clamp(0.0, 1.0);
        }
        let s2: f64 = (0..k).map(|i| rows[i][h]).sum();
        let fix = (0..k).max_by(|&x, &y| rows[x][h].total_cmp(&rows[y][h])).unwrap_or(0);
        rows[fix][h] += 1.0 - s2;
    }
    let achieved: Map<String, Value> = order
        .iter()
        .map(|&g| {
            let f: f64 = (0..k).filter(|&i| group[i] == g).map(|i| (0..N).map(|h| w[h] * rows[i][h]).sum::<f64>()).sum::<f64>() / total_w;
            (GROUPS[g].to_string(), json!((f * 1e4).round() / 1e4))
        })
        .collect();
    let mut v = base;
    v["evidence"] = json!(if evidence.values().any(|e| e["evidence"] == "measured") { "measured" } else { "estimated" });
    v["model_position"] = json!(pos_key);
    v["model_spot"] = json!(spot_key);
    v["targets"] = Value::Object(evidence);
    v["frequencies"] = Value::Object(achieved);
    v["equilibrium"] = json!(order.iter().map(|&g| (GROUPS[g].to_string(), json!((eq_share[g] * 1e4).round() / 1e4))).collect::<Map<String, Value>>());
    Ok((rows, v))
}

/// The models block of a `nash` result: the seats, what each decision used and, with trust the
/// read on and a hero, the readout (in the result's units via `convert`).
pub(crate) fn describe(solver: &Solver, convert: &dyn Fn(&mut [f64]), out: &mut Value) {
    let Some(note) = solver.note.as_deref().and_then(|n| serde_json::from_str::<Value>(n).ok()) else { return };
    let mut m = note;
    if let (Some((p, seats)), Some(hero)) = (solver.trust(), m["hero"].as_str()) {
        let names = crate::nash::seat_names(solver.setup.players(), solver.setup.skip_sb);
        if let Some(h) = names.iter().position(|n| n == hero) {
            if let Ok(r) = solver.trust_readout(h) {
                let heads_up_chip = solver.setup.players() == 2 && matches!(solver.valuation.model, EquityModel::ChipEv { rake: None }) && seats.len() == 1;
                let worst = if heads_up_chip { solver.exploitability(seats[0]).ok().map(|x| r.ev_vs_mix - x) } else { None };
                let mut vals = vec![r.ev_vs_read, r.ev_vs_mix, r.ev_vs_adapting, worst.unwrap_or(0.0), solver.exploitability(h).unwrap_or(f64::NAN)];
                convert(&mut vals);
                m["trust_readout"] = json!({"trust": p, "hero": hero, "ev_vs_read": vals[0], "ev_vs_mix": vals[1], "ev_vs_adapting": vals[2],
                    "worst_case": if worst.is_some() { json!(vals[3]) } else { Value::Null },
                    "hero_exploitability": vals[4],
                    "note": "the hero's EV (start equity included, as ev) against the modelled seats playing their models, the trust-weighted mixture, and their free (adapting) types; worst_case: heads-up chip EV only"});
            }
        }
    }
    out["models"] = m;
}

// ---------------------------------------------------------------- preflop_trust

pub(crate) fn trust_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["hand"],
        "properties": {
            "hand": {"type": "object", "description": "nash's arguments (enumerated engine) with models: {seats: {seat: model}, hero: seat}."},
            "trust": {"type": "number", "minimum": 0, "maximum": 1, "description": "One level (default: hand.models.trust, else 1)."},
            "sweep": {"description": "true: the levels 1, .9, .8, .7, .5, .25, 0; or a list of levels. Each is warm-started from the last.", "type": ["boolean", "array"], "items": {"type": "number"}},
        }
    })
}

const SWEEP: [f64; 7] = [1.0, 0.9, 0.8, 0.7, 0.5, 0.25, 0.0];

pub(crate) fn trust_op(args: &Value) -> Result<Output, String> {
    super::only(args, &["hand", "trust", "sweep"])?;
    let mut hand = args.get("hand").cloned().ok_or("missing field `hand` (nash's arguments)")?;
    let levels: Vec<f64> = match args.get("sweep") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {
            vec![args.get("trust").and_then(Value::as_f64).or_else(|| hand["models"]["trust"].as_f64()).unwrap_or(1.0)]
        }
        Some(Value::Bool(true)) => SWEEP.to_vec(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| "sweep: true or a list of levels".to_string())?,
    };
    if levels.is_empty() || levels.iter().any(|p| !(0.0..=1.0).contains(p)) {
        return Err("trust levels are between 0 and 1".into());
    }
    if !hand["models"].is_object() || hand["models"]["hero"].as_str().is_none() {
        return Err("hand.models needs seats and a hero (the seat that exploits the models)".into());
    }
    hand["models"]["trust"] = json!(levels[0]);
    let a: crate::nash::NashArgs = crate::parse(&hand)?;
    let crate::nash::Prepared::Enumerated(mut prepared) = crate::nash::prepare(a)? else {
        return Err("preflop_trust needs the enumerated engine".into());
    };
    let iterations = prepared.first + prepared.traced;
    let control = crate::control::current();
    let started = std::time::Instant::now();
    let mut points = Vec::new();
    let mut last = Value::Null;
    let mut cancelled = false;
    for (i, &p) in levels.iter().enumerate() {
        if i > 0 {
            prepared.solver.set_trust_level(p)?;
            prepared.solver.restart();
        }
        let t0 = std::time::Instant::now();
        let chunk = 10usize;
        let mut done = 0;
        while done < iterations {
            if control.as_ref().is_some_and(|c| c.cancel.load(std::sync::atomic::Ordering::Relaxed)) {
                cancelled = true;
                break;
            }
            let n = chunk.min(iterations - done);
            prepared.solver.iterate(n)?;
            done += n;
            if let Some(f) = control.as_ref().and_then(|c| c.progress.clone()) {
                f(&json!({"status": format!("Trust {:.0}% ({} of {}): iteration {done}/{iterations}", p * 100.0, i + 1, levels.len()),
                          "fraction": (i as f64 + done as f64 / iterations as f64) / levels.len() as f64, "trust": p, "level": i, "levels": levels.len(),
                          "elapsed_ms": started.elapsed().as_millis() as u64, "points": points.clone()}));
            }
        }
        let out = crate::nash::report(&mut prepared.solver, &prepared.view, &prepared.trace, &prepared.json_settings, cancelled)?;
        let mut pt = out.json["models"]["trust_readout"].clone();
        if pt.is_object() {
            pt["iterations"] = json!(done);
            pt["seconds"] = json!((t0.elapsed().as_secs_f64() * 10.0).round() / 10.0);
            points.push(pt);
        }
        last = out.json;
        if cancelled {
            break;
        }
    }
    let hero = hand["models"]["hero"].clone();
    let mut text = format!("preflop trust the read: {} exploits the models\n  trust  vs read  vs mix  vs adapting  worst case\n", hero.as_str().unwrap_or(""));
    for p in &points {
        text.push_str(&format!(
            "  {:>4.0}%  {:>7.4}  {:>7.4}  {:>11.4}  {:>10}\n",
            p["trust"].as_f64().unwrap_or(0.0) * 100.0,
            p["ev_vs_read"].as_f64().unwrap_or(0.0),
            p["ev_vs_mix"].as_f64().unwrap_or(0.0),
            p["ev_vs_adapting"].as_f64().unwrap_or(0.0),
            p["worst_case"].as_f64().map(|x| format!("{x:.4}")).unwrap_or("-".into())
        ));
    }
    Ok(Output {
        json: json!({"hero": hero, "points": points, "trust": levels.get(points.len().saturating_sub(1)), "cancelled": cancelled,
                     "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0, "result": last,
                     "unit": last["unit"].clone(),
                     "note": "EVs are the hero's in the result's unit (ev, start equity included); the last level's solve is under result"}),
        text: text.trim_end().into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hu() -> Value {
        // Heads-up, 20 bb, 1 bb ante paid by the big blind from his stack (bb_ante_first), chip EV,
        // a simple tree (2.5 bb opens, all-in re-raises, flats allowed).
        json!({"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_ante_first",
               "equity": {"model": "chip_ev"}, "iterations": 300,
               "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}})
    }

    fn strategies(r: &Value) -> Vec<Value> {
        r["nodes"].as_array().unwrap().iter().map(|n| n["actions"].clone()).collect()
    }

    #[test]
    fn classify_spots() {
        use theta_core::betting::Action as A;
        let act = |player: u8, kind: ActionKind, all_in: bool| A { street: 0, player, kind, amount: 0, all_in };
        assert_eq!(classify(&[], 0), "rfi");
        assert_eq!(classify(&[act(0, ActionKind::Fold, false), act(1, ActionKind::Call, false)], 2), "vs_limp");
        assert_eq!(classify(&[act(0, ActionKind::Raise, false)], 1), "vs_open");
        assert_eq!(classify(&[act(0, ActionKind::Raise, false), act(1, ActionKind::Raise, false)], 2), "cold_vs_3bet");
        assert_eq!(classify(&[act(0, ActionKind::Raise, false), act(1, ActionKind::Raise, false)], 0), "vs_3bet");
        assert_eq!(classify(&[act(0, ActionKind::Raise, false), act(1, ActionKind::Raise, false), act(0, ActionKind::Raise, true)], 1), "vs_4bet");
        assert_eq!(classify(&[act(0, ActionKind::Call, false), act(1, ActionKind::Raise, false)], 0), "limp_vs_raise");
        assert_eq!(classify(&[act(0, ActionKind::Raise, false), act(1, ActionKind::Call, false), act(2, ActionKind::Raise, false)], 1), "call_vs_raise");
        assert_eq!(position_keys("UTG+1"), ["UTG+1", "EP", "any"]);
        assert_eq!(position_keys("BU"), ["BU", "BTN", "any"]);
    }

    #[test]
    fn models_lock_the_seat_and_hit_the_numbers() {
        let mut a = hu();
        a["models"] = json!({"seats": {"SB": {"preflop": {"SB": {"rfi": {"raise": 0.3, "call": 0.2}}}}}});
        let r = crate::call("nash", &a).unwrap().json;
        let m = &r["models"];
        assert_eq!(m["seats"]["SB"]["model"], "inline");
        let rfi = m["nodes"].as_array().unwrap().iter().find(|n| n["spot"] == "rfi").unwrap();
        // The model's numbers as the seat's range takes them (the rest folds).
        assert!((rfi["frequencies"]["raise"].as_f64().unwrap() - 0.3).abs() < 1e-3, "{rfi}");
        assert!((rfi["frequencies"]["call"].as_f64().unwrap() - 0.2).abs() < 1e-3, "{rfi}");
        assert!((rfi["frequencies"]["fold"].as_f64().unwrap() - 0.5).abs() < 1e-3, "{rfi}");
        assert_eq!(rfi["targets"]["fold"]["evidence"], "estimated");
        // Decisions the model has nothing for play the equilibrium.
        assert!(m["nodes"].as_array().unwrap().iter().any(|n| n["evidence"] == "equilibrium"));
        // The node's strategy in the result is the model's.
        let first = &r["nodes"][0];
        assert_eq!(first["seat"], "SB");
    }

    #[test]
    fn trust_one_is_the_locked_solve_and_zero_the_unlocked() {
        let model = json!({"preflop": {"any": {"rfi": {"raise": 0.15, "call": 0.0}, "limp_vs_raise": {"fold": 0.8}, "vs_3bet": {"fold": 0.7}}}});
        let mut locked = hu();
        locked["models"] = json!({"seats": {"SB": model}, "hero": "BB"});
        let locked_r = crate::call("nash", &locked).unwrap().json;
        let mut one = locked.clone();
        one["models"]["trust"] = json!(1.0);
        let one_r = crate::call("nash", &one).unwrap().json;
        assert_eq!(strategies(&locked_r), strategies(&one_r), "trust 1 = the locked solve");
        assert_eq!(locked_r["ev"], one_r["ev"]);

        let plain = crate::call("nash", &hu()).unwrap().json;
        let mut zero = locked.clone();
        zero["models"]["trust"] = json!(0.0);
        let zero_r = crate::call("nash", &zero).unwrap().json;
        assert_eq!(strategies(&plain), strategies(&zero_r), "trust 0 = the unlocked solve");
        assert_eq!(plain["ev"], zero_r["ev"]);

        let ro = &one_r["models"]["trust_readout"];
        let rz = &zero_r["models"]["trust_readout"];
        assert!(ro["ev_vs_read"].as_f64().unwrap() > rz["ev_vs_read"].as_f64().unwrap(), "the exploit earns more against the read: {ro} {rz}");
        assert!(rz["worst_case"].as_f64().unwrap() >= ro["worst_case"].as_f64().unwrap() - 1e-9, "and risks more: {ro} {rz}");
    }

    #[test]
    fn sweep_trades_exploit_for_safety() {
        let model = json!({"preflop": {"any": {"rfi": {"raise": 0.15, "call": 0.0}, "vs_3bet": {"fold": 0.8}}}});
        let mut hand = hu();
        hand["models"] = json!({"seats": {"SB": model}, "hero": "BB"});
        let r = crate::call("preflop_trust", &json!({"hand": hand, "sweep": [1.0, 0.5, 0.0]})).unwrap().json;
        let pts = r["points"].as_array().unwrap();
        assert_eq!(pts.len(), 3);
        let read: Vec<f64> = pts.iter().map(|p| p["ev_vs_read"].as_f64().unwrap()).collect();
        let worst: Vec<f64> = pts.iter().map(|p| p["worst_case"].as_f64().unwrap()).collect();
        assert!(read[0] >= read[1] - 1e-6 && read[1] >= read[2] - 1e-6, "{read:?}");
        assert!(worst[2] >= worst[1] - 1e-6 && worst[1] >= worst[0] - 1e-6, "{worst:?}");
        assert!(r["result"]["nodes"].is_array());
    }
}
