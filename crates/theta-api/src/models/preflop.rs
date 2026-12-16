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
//! with `trust` below 1 as a restricted Nash response (theta-preflop `nash::rnr`).

use super::{resolve, value};
use crate::Output;
use serde_json::{json, Map, Value};
use theta_preflop::betting::{Action, ActionKind};
use theta_preflop::hands::{class_weight, NUM_CLASSES as N};
use theta_preflop::nash::{EquityModel, Hands, NodeKind, Solver};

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

/// The model's numbers (GROUPS order, merged onto the groups the tree has) as the decision's
/// target shares; groups the model leaves out share the remainder in the equilibrium's proportions
/// (returned as `missing`).
fn targets(mut given: [Option<f64>; 4], present: &[bool; 4], eq_share: &[f64; 4]) -> ([f64; 4], Vec<usize>) {
    let mut merge = |from: usize, to: usize| {
        if !present[from] {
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
    let given_sum: f64 = (0..4).filter(|&g| present[g]).filter_map(|g| given[g]).sum();
    let missing: Vec<usize> = (0..4).filter(|&g| present[g] && given[g].is_none()).collect();
    for g in 0..4 {
        if present[g] {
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
        }
    }
    (target, missing)
}

/// The context of a decision facing a raise (for raise corrections): the last raiser's position
/// group, the raise-to (at most the player's stack) and the effective stack (the player's stack
/// and the largest other stack not folded), in big blinds, stacks before blinds and antes.
pub(crate) fn situation(eq: &Solver, path: &[Action], actor: usize) -> Option<super::corrections::Situation> {
    let pre: Vec<&Action> = path.iter().filter(|a| a.street == 0).collect();
    let last = pre.iter().rev().find(|a| a.kind == ActionKind::Raise)?;
    let names = crate::nash::seat_names(eq.setup.players(), eq.setup.skip_sb);
    let stacks = &eq.setup.stacks;
    let bb = eq.setup.big_blind as f64;
    let own = stacks[actor] as f64;
    let folded: Vec<usize> = pre.iter().filter(|a| a.kind == ActionKind::Fold).map(|a| a.player as usize).collect();
    let other = (0..stacks.len()).filter(|&i| i != actor && !folded.contains(&i)).map(|i| stacks[i] as f64).fold(0.0, f64::max);
    Some(super::corrections::Situation {
        raiser: theta_history::vault::position_key(&names[last.player as usize]).to_string(),
        faced_bb: (last.amount as f64).min(own) / bb,
        effective_bb: own.min(other) / bb,
    })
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
    // Raise corrections (profile version 2): the entry's numbers moved by who raised, the size
    // faced and the effective stack, and optionally shaped by hand group (`super::corrections`).
    let mut correction: Option<Value> = None;
    let mut hand_given: Option<Vec<[Option<f64>; 4]>> = None;
    if let Some(table) = profile.get("corrections").and_then(|c| c.get(pos_key.as_str())).and_then(|t| t.get(spot_key)) {
        if let Some(sit) = situation(eq, &n_path.path, actor) {
            // `given` is in GROUPS order (allin, raise, call, fold); the table in (fold, call, raise, allin).
            let flip = |x: [Option<f64>; 4]| [x[3], x[2], x[1], x[0]];
            let applied = super::corrections::tilt(table, &sit, flip(given));
            given = flip(applied.given);
            hand_given = applied.hands.map(|v| v.into_iter().map(flip).collect());
            if applied.info["applied"] == true {
                for (g, name) in GROUPS.iter().enumerate() {
                    if let (Some(x), Some(e)) = (given[g], evidence.get_mut(*name)) {
                        e["uncorrected"] = e["value"].clone();
                        e["value"] = json!(x);
                        if applied.info.get("cell").is_some() {
                            e["evidence"] = applied.info["evidence"].clone();
                            e["n"] = applied.info["n"].clone();
                        }
                    }
                }
            }
            correction = Some(applied.info);
        }
    }
    let present4 = [present(0), present(1), present(2), present(3)];
    let (target, missing) = targets(given, &present4, &eq_share);
    for &g in &missing {
        evidence.insert(GROUPS[g].to_string(), json!({"value": target[g], "evidence": "estimated", "note": "the remainder, in the equilibrium's proportions"}));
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
    // Fills the classes of `members` by least EV loss until each group's share `target` of the
    // members' weight `total` is reached.
    let fill = |members: &[bool], target: &[f64; 4], total_w: f64, rows: &mut [Hands], left: &mut [f64]| {
    for (step, &g) in order.iter().enumerate() {
        let last = step + 1 == order.len();
        if last {
            for h in 0..N {
                if !members[h] {
                    continue;
                }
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
        let mut sorted: Vec<usize> = (0..N).filter(|&h| members[h]).collect();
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
            if !members[h] {
                continue;
            }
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
    };
    let all = [true; N];
    let mut rows = vec![vec![0.0; N]; k];
    let mut left = vec![1.0f64; N];
    fill(&all, &target, total_w, &mut rows, &mut left);
    if let Some(hg) = &hand_given {
        // Hand groups: each group's own shares (the hand table's), fitted so the totals stay the
        // corrected ones, then filled inside the group by least EV loss. Groups the read never
        // reaches keep the whole-range fill.
        let groups: Vec<&str> = (0..N).map(super::corrections::class_group).collect();
        let names: Vec<&str> = super::corrections::HANDS.iter().map(|x| x.0).collect();
        let members: Vec<Vec<bool>> = names.iter().map(|g| (0..N).map(|h| groups[h] == *g).collect()).collect();
        let weights: Vec<f64> = members.iter().map(|m| (0..N).filter(|&h| m[h]).map(|h| w[h]).sum()).collect();
        let mut trows: Vec<[f64; 4]> = hg.iter().map(|x| targets(*x, &present4, &eq_share).0).collect();
        super::corrections::fit(&mut trows, &weights, &target);
        for (gi, m) in members.iter().enumerate() {
            if weights[gi] <= 1e-12 {
                continue;
            }
            for h in (0..N).filter(|&h| m[h]) {
                for row in rows.iter_mut() {
                    row[h] = 0.0;
                }
                left[h] = 1.0;
            }
            fill(m, &trows[gi], weights[gi], &mut rows, &mut left);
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
    if let Some(c) = correction {
        v["correction"] = c;
    }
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
        use theta_preflop::betting::Action as A;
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

    /// Models without raise corrections play exactly as before corrections existed: the results of
    /// the build before them (commit 8849f60, `results/models_raise_2026-12-15/golden.py`), presets,
    /// a VAULT model of version 1, locked and with trust, every class's strategy to the last bit.
    #[test]
    fn models_without_corrections_are_bit_identical() {
        let text = include_str!("../../tests/data/models_v1.json");
        let cases: Value = serde_json::from_str(text).unwrap();
        for (name, case) in cases.as_object().unwrap() {
            let r = crate::call_uncached("nash", &case["args"]).unwrap().json;
            // Both sides through the same parser (the fixture was written by Python's shortest repr).
            let now: Value = serde_json::from_str(&serde_json::to_string(&json!({"nodes": r["nodes"], "ev": r["ev"], "models": r["models"]})).unwrap()).unwrap();
            assert_eq!(now["ev"], case["ev"], "{name}: ev");
            assert_eq!(now["nodes"], case["nodes"], "{name}: strategies");
            assert_eq!(now["models"], case["models"], "{name}: models block");
        }
    }

    /// A BB model facing the SB's 2.5bb open, 20bb deep (raise to 2.5bb = 12.5 % of 20bb: size
    /// 10-20 %, stack 20-35bb), with a correction table of one cell.
    fn corrected_model(cell: Value, hands: Option<Value>) -> Value {
        let n = |x: f64, n: u64| json!({"value": x, "evidence": "measured", "n": n});
        let mut table = json!({"base": {"fold": n(0.5, 400), "call": n(0.3, 400), "raise": n(0.0, 400), "allin": n(0.2, 400)}, "cells": [cell]});
        if let Some(h) = hands {
            table["hands"] = h;
            table["hands_base"] = json!({"fold": n(0.5, 300), "call": n(0.3, 300), "raise": n(0.0, 300), "allin": n(0.2, 300)});
        }
        json!({"version": 2, "preflop": {"BB": {"vs_open": {"fold": n(0.5, 400), "call": n(0.3, 400), "raise": n(0.0, 400), "allin": n(0.2, 400)}}},
               "corrections": {"BB": {"vs_open": table}}})
    }

    /// The BB's decision facing the 2.5bb open (`full`: every class's strategy).
    fn bb_vs_open(model: &Value) -> (Value, Value) {
        let mut a = hu();
        a["models"] = json!({"seats": {"BB": model}});
        a["full"] = json!(true);
        let r = crate::call("nash", &a).unwrap().json;
        let info = r["models"]["nodes"].as_array().unwrap().iter().find(|n| n["spot"] == "vs_open" && n["path"].as_str().unwrap().contains("R2.5")).unwrap().clone();
        let node = r["nodes"].as_array().unwrap().iter().find(|x| x["seat"] == "BB" && x["path"].as_str().unwrap_or("") == info["path"].as_str().unwrap()).unwrap().clone();
        (info, node)
    }

    #[test]
    fn corrections_move_the_answer_the_measured_way() {
        let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 60});
        let f = |x: &Value, a: &str| x["frequencies"][a].as_f64().unwrap();
        let (plain, _) = bb_vs_open(&corrected_model(json!({"stack": "<12bb", "fold": n(0.9), "call": n(0.1)}), None));
        assert_eq!(plain["correction"]["applied"], false, "{plain}");
        assert_eq!(plain["correction"]["evidence"], "fallback");
        assert!((f(&plain, "fold") - 0.5).abs() < 1e-3, "{plain}");
        // Facing this raise at this depth the player folds more, calls less and jams less.
        let cell = json!({"stack": "20-35bb", "fold": n(0.7), "call": n(0.22), "raise": n(0.0), "allin": n(0.08)});
        let (corr, _) = bb_vs_open(&corrected_model(cell, None));
        let c = &corr["correction"];
        assert_eq!(c["applied"], true, "{corr}");
        assert_eq!(c["note"], "Corrected for this raise");
        assert_eq!(c["situation"]["raiser"], "SB");
        assert_eq!(c["situation"]["size"], "10-20%");
        assert_eq!(c["situation"]["stack"], "20-35bb");
        assert_eq!(c["evidence"], "measured");
        assert_eq!(c["n"], 60);
        assert!((f(&corr, "fold") - 0.7).abs() < 1e-3 && f(&corr, "fold") > f(&plain, "fold"), "fold up: {corr}");
        assert!((f(&corr, "call") - 0.22).abs() < 1e-3 && f(&corr, "call") < f(&plain, "call"), "call down: {corr}");
        assert!((f(&corr, "allin") - 0.08).abs() < 1e-3 && f(&corr, "allin") < f(&plain, "allin"), "jam down: {corr}");
        assert_eq!(corr["targets"]["fold"]["uncorrected"], 0.5);
        // The other way: this raiser at this size, more defence and more jams.
        let cell = json!({"raiser": "SB", "size": "10-20%", "fold": n(0.3), "call": n(0.4), "raise": n(0.0), "allin": n(0.3)});
        let (up, _) = bb_vs_open(&corrected_model(cell, None));
        assert_eq!(up["correction"]["cell"]["raiser"], "SB");
        assert!(f(&up, "fold") < f(&plain, "fold") && f(&up, "call") > f(&plain, "call") && f(&up, "allin") > f(&plain, "allin"), "{up}");
        // An edited model (estimated numbers) is corrected on top of the edit, the same way.
        let mut edited = corrected_model(json!({"stack": "20-35bb", "fold": n(0.7), "call": n(0.22), "raise": n(0.0), "allin": n(0.08)}), None);
        edited["preflop"]["BB"]["vs_open"] = json!({"fold": 0.4, "call": 0.4, "allin": 0.2});
        let (e, _) = bb_vs_open(&edited);
        assert!(f(&e, "fold") > 0.4 && f(&e, "call") < 0.4 && f(&e, "allin") < 0.2, "{e}");
    }

    #[test]
    fn hand_rows_pick_which_hands_take_each_action() {
        let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 40});
        let cell = json!({"stack": "20-35bb", "fold": n(0.5), "call": n(0.3), "raise": n(0.0), "allin": n(0.2)});
        // Measured: offsuit trash jams far more than the base, pairs always call.
        let hands = json!([{"hand": "offsuit_other", "fold": n(0.3), "call": n(0.0), "raise": n(0.0), "allin": n(0.7)},
                           {"hand": "pair", "fold": n(0.0), "call": n(1.0), "raise": n(0.0), "allin": n(0.0)}]);
        let (without, plain) = bb_vs_open(&corrected_model(cell.clone(), None));
        let (with, node) = bb_vs_open(&corrected_model(cell, Some(hands)));
        for a in ["fold", "call", "allin"] {
            assert!((with["frequencies"][a].as_f64().unwrap() - without["frequencies"][a].as_f64().unwrap()).abs() < 2e-3, "totals kept, {a}: {with}");
        }
        assert_eq!(with["correction"]["hands"]["groups"].as_array().unwrap().len(), 2);
        let share = |node: &Value, start: &str, class: &str| -> f64 {
            node["actions"].as_array().unwrap().iter().filter(|x| x["action"].as_str().unwrap_or("").starts_with(start))
                .map(|x| x["strategy"][theta_preflop::hands::class_index(class).unwrap()].as_f64().unwrap_or(0.0)).sum()
        };
        // The group's share (all combos; the read reaches every hand here): offsuit trash jams far
        // more, its best hands first (least EV loss inside the group); every pair calls.
        let group = |node: &Value, start: &str, g: &str| -> f64 {
            let (mut s, mut w) = (0.0, 0.0);
            for c in (0..N).filter(|&c| super::super::corrections::class_group(c) == g) {
                let name = theta_preflop::hands::class_name(c);
                s += class_weight(c) as f64 * share(node, start, &name);
                w += class_weight(c) as f64;
            }
            s / w
        };
        assert!(group(&node, "R", "offsuit_other") > group(&plain, "R", "offsuit_other") + 0.3, "offsuit trash jams: {node}");
        assert!(share(&node, "R", "K9o") >= share(&node, "R", "72o"), "the best of the group first");
        assert!(group(&node, "C", "pair") > 0.99, "pairs call: {node}");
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
