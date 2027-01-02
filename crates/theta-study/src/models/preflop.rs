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

use super::profile::{name_of, Act, Evidence, List, Profile};
use super::{resolve, Part};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use theta_preflop::betting::{Action, ActionKind};
use theta_preflop::hands::{class_weight, NUM_CLASSES as N};
use theta_preflop::nash::{EquityModel, Hands, NodeKind, Solver};
use theta_preflop::named::seats_of;
use theta_preflop::positions::{self, our_button, our_names, seat_names};

const GROUPS: [Act; 4] = [Act::Allin, Act::Raise, Act::Call, Act::Fold];

/// A seat name of theta's tables (`nash` `seats`), or BTN.
pub fn is_seat_name(s: &str) -> bool {
    s == "BTN" || seat_names(9, false).iter().any(|x| x == s)
}

/// The keys a seat's numbers are looked up under, most specific first.
fn position_keys(seat: &str) -> Vec<String> {
    let mut keys = vec![seat.to_string()];
    for k in [positions::group_of(seat), "any"] {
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
pub fn situation(eq: &Solver, path: &[Action], actor: usize) -> Option<super::corrections::Situation> {
    let pre: Vec<&Action> = path.iter().filter(|a| a.street == 0).collect();
    let last = pre.iter().rev().find(|a| a.kind == ActionKind::Raise)?;
    let names = seat_names(eq.setup.players(), eq.setup.skip_sb);
    let stacks = &eq.setup.stacks;
    let bb = eq.setup.big_blind as f64;
    let own = stacks[actor] as f64;
    let folded: Vec<usize> = pre.iter().filter(|a| a.kind == ActionKind::Fold).map(|a| a.player as usize).collect();
    let other = (0..stacks.len()).filter(|&i| i != actor && !folded.contains(&i)).map(|i| stacks[i] as f64).fold(0.0, f64::max);
    Some(super::corrections::Situation {
        raiser: positions::group_of(&names[last.player as usize]).to_string(),
        faced_bb: (last.amount as f64).min(own) / bb,
        effective_bb: own.min(other) / bb,
    })
}

/// The models argument of `nash`.
struct Assignment {
    /// (seat index, seat name, profile)
    seats: Vec<(usize, String, Profile)>,
    hero: Option<usize>,
    trust: Option<f64>,
    equilibrium_iterations: Option<usize>,
}

/// The seat a name means: one of `names`, or that seat's other name (ours, and UTG, UTG+1, BU as profiles and older files have them).
fn seat_index(names: &[String], key: &str) -> Result<usize, String> {
    let dead_sb = !names.iter().any(|n| n == "SB");
    let ours = our_names(names.len(), dead_sb).unwrap_or_default();
    [names, &ours, &seat_names(names.len(), dead_sb)]
        .iter()
        .find_map(|list| list.iter().position(|n| our_button(n).eq_ignore_ascii_case(our_button(key))))
        .or_else(|| key.parse::<usize>().ok().filter(|&i| i < names.len()))
        .ok_or_else(|| format!("models: no seat \"{key}\" at this table ({})", ours.join(", ")))
}

fn assignment(m: &Value, names: &[String]) -> Result<Assignment, String> {
    #[derive(Deserialize)]
    struct Given {
        seats: Option<Map<String, Value>>,
        hero: Option<String>,
        trust: Option<f64>,
        dir: Option<String>,
        equilibrium_iterations: Option<usize>,
    }
    for k in m.as_object().ok_or("models: {seats: {seat: model}, hero, trust}")?.keys() {
        if !["seats", "hero", "trust", "dir", "equilibrium_iterations"].contains(&k.as_str()) {
            return Err(format!("models: unknown field \"{k}\" (seats, hero, trust, dir, equilibrium_iterations)"));
        }
    }
    let given: Given = theta_runtime::words::part(m).map_err(|e| format!("models.{e}"))?;
    let mut seats = Vec::new();
    for (k, v) in given.seats.ok_or("models.seats: {seat: model name or profile}")?.iter().filter(|x| !x.1.is_null()) {
        let i = seat_index(names, k)?;
        let profile = resolve(v, given.dir.as_deref())?;
        super::must_play(&profile, Part::Preflop).map_err(|e| format!("models.seats.{}: {e}", names[i]))?;
        seats.push((i, names[i].clone(), profile));
    }
    seats.sort_by_key(|s| s.0);
    let hero = given.hero.map(|h| seat_index(names, &h)).transpose()?;
    if let Some(h) = hero.filter(|h| seats.iter().any(|s| s.0 == *h)) {
        return Err(format!("models: the hero ({}) has a model; the hero is the one who adapts", names[h]));
    }
    if given.trust.is_some_and(|t| !(0.0..=1.0).contains(&t)) {
        return Err("models.trust: between 0 and 1".into());
    }
    Ok(Assignment { seats, hero, trust: given.trust, equilibrium_iterations: given.equilibrium_iterations })
}

/// Puts the models of `m` on the solver's seats (see the module): locks the reads, or turns
/// trust the read on. `iterations`: the equilibrium pre-solve's (the call's own by default).
pub fn apply(solver: &mut Solver, m: &Value, iterations: usize) -> Result<(), String> {
    let names = seat_names(solver.setup.players(), solver.setup.skip_sb);
    let a = assignment(m, &names)?;
    if a.seats.is_empty() {
        return Ok(());
    }
    // 1. the equilibrium, on a copy
    theta_preflop::interrupt::phase("equilibrium")?;
    let mut eq = solver.clone();
    eq.iterate(a.equilibrium_iterations.unwrap_or(iterations).max(1))?;
    // 2-3. the reads, top-down so that each decision knows how the read reaches it
    let mut reads: Vec<(usize, Vec<Hands>)> = Vec::new();
    let (mut info, mut modelled) = (Vec::new(), 0usize);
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
        let (rows, node_info, by_model) = read_rows(&eq, i, seat_name, profile, &reach)?;
        by_node.insert(i, rows.clone());
        reads.push((i, rows));
        info.push(node_info);
        modelled += by_model as usize;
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
        .map(|(_, name, p)| (name.clone(), json!({"model": p.name, "kind": p.kind, "evidence": super::evidence_counts(p)})))
        .collect();
    solver.note = Some(
        json!({"seats": seats, "hero": a.hero.map(|h| names[h].clone()), "trust": a.trust, "decisions": info.len(), "modelled": modelled,
               "nodes": info, "equilibrium_iterations": a.equilibrium_iterations.unwrap_or(iterations).max(1)})
        .to_string(),
    );
    Ok(())
}

/// The same reads at another level of trust, solved on from here with large steps again.
pub fn trust_again(solver: &mut Solver, level: f64) -> Result<(), String> {
    solver.set_trust_level(level)?;
    solver.restart();
    Ok(())
}

/// A number of the model as a decision used it.
#[derive(Serialize)]
struct Used {
    value: f64,
    evidence: Evidence,
    /// (Null: not counted.)
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<Option<u64>>,
    /// The model's own, where a raise correction moved it.
    #[serde(skip_serializing_if = "Option::is_none")]
    uncorrected: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'static str>,
}

/// The read of one decision from the model, what was used, and whether the model had anything for it.
fn read_rows(eq: &Solver, node: usize, seat_name: &str, profile: &Profile, reach: &[f64]) -> Result<(Vec<Hands>, Value, bool), String> {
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
    let entry = [spot, "any"].into_iter().find_map(|spot| keys.iter().find_map(|p| Some((p.clone(), spot, profile.preflop.of(p)?.of(spot)?))));
    let Some((pos_key, spot_key, entry)) = entry else {
        let mut v = base;
        v["evidence"] = json!("equilibrium");
        return Ok((d.own.strategy.clone(), v, false));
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
            eq_share[group[i]] += w[h] * d.own.strategy[i][h] / total_w;
        }
    }
    // The model's numbers, moved onto the groups this tree has.
    let mut given: [Option<f64>; 4] = [None; 4];
    let mut used: List<Act, Used> = List::default();
    for (g, act) in GROUPS.iter().enumerate() {
        if let Some(x) = entry.of(act) {
            given[g] = Some(x.value);
            used.push(*act, Used { value: x.value, evidence: x.evidence, n: Some(x.n), uncorrected: None, note: None });
        }
    }
    // Raise corrections (profile version 2): the entry's numbers moved by who raised, the size
    // faced and the effective stack, and optionally shaped by hand group (`super::corrections`).
    let mut correction: Option<Value> = None;
    let mut hand_given: Option<Vec<[Option<f64>; 4]>> = None;
    if let Some(table) = profile.corrections.as_ref().and_then(|c| c.of(&pos_key)?.of(spot_key)) {
        if let Some(sit) = situation(eq, &n_path.path, actor) {
            // `given` is in GROUPS order (allin, raise, call, fold); the table in (fold, call, raise, allin).
            let flip = |x: [Option<f64>; 4]| [x[3], x[2], x[1], x[0]];
            let applied = super::corrections::tilt(table, &sit, flip(given));
            given = flip(applied.given);
            hand_given = applied.hands.map(|v| v.into_iter().map(flip).collect());
            for (g, act) in GROUPS.iter().enumerate().filter(|_| applied.applied) {
                if let (Some(x), Some(at)) = (given[g], used.0.iter_mut().find(|u| u.0 == *act).map(|u| &mut u.1)) {
                    at.uncorrected = Some(at.value);
                    at.value = x;
                    if let Some((evidence, n)) = applied.cell {
                        (at.evidence, at.n) = (evidence, Some(n));
                    }
                }
            }
            correction = Some(applied.info);
        }
    }
    let present4 = [present(0), present(1), present(2), present(3)];
    let (target, missing) = targets(given, &present4, &eq_share);
    for &g in &missing {
        used.put(GROUPS[g], Used { value: target[g], evidence: Evidence::Estimated, n: None, uncorrected: None, note: Some("the remainder, in the equilibrium's proportions") });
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
            None => entry.of(&Act::RaiseToBb).map(|x| x.value * bb),
            Some(f) => entry.of(&Act::RaiseX).map(|x| x.value * f as f64),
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
            (name_of(GROUPS[g]), json!((f * 1e4).round() / 1e4))
        })
        .collect();
    let mut v = base;
    v["evidence"] = json!(if used.0.iter().any(|u| u.1.evidence == Evidence::Measured) { Evidence::Measured } else { Evidence::Estimated });
    v["model_position"] = json!(pos_key);
    v["model_spot"] = json!(spot_key);
    v["targets"] = json!(used);
    v["frequencies"] = Value::Object(achieved);
    if let Some(c) = correction {
        v["correction"] = c;
    }
    v["equilibrium"] = json!(order.iter().map(|&g| (name_of(GROUPS[g]), json!((eq_share[g] * 1e4).round() / 1e4))).collect::<Map<String, Value>>());
    Ok((rows, v, true))
}

/// The models' names of [`Solver::note`] as a file keeps them, and as they are shown out of one.
pub fn for_a_file(note: &mut Value) {
    for (_, seat) in note.get_mut("seats").and_then(Value::as_object_mut).into_iter().flatten().filter(|(_, s)| s.is_object()) {
        seat["model"] = json!(super::name_in_a_file(&seat["model"]));
    }
}

/// The arguments of a call without what its models are called: a `nash` solve is the same under any name. (Other operations' are left as they are.)
pub fn without_names(operation: &str, args: &mut Map<String, Value>) {
    let models = args.get_mut("models").filter(|_| operation == "nash");
    for (_, model) in models.and_then(|m| m.get_mut("seats")).and_then(Value::as_object_mut).into_iter().flatten() {
        if let Some(m) = model.as_object_mut() {
            m.remove("name");
        }
    }
}

/// An answer the cache kept, for this call: under the names its models have here ([`rename`]). None: the call `saves`, and the kept file has another name in it.
pub fn under_the_calls_names(operation: &str, kept: &Value, models: &Value, saves: bool) -> Option<Value> {
    let mut answer = kept.clone();
    let other = operation == "nash" && rename(&mut answer, models);
    (!(other && saves)).then_some(answer)
}

/// An answer of `nash` solved for a call that differs in the models' names alone, under those of `models` (the call's, profiles in place of names). Whether
/// one was another.
fn rename(answer: &mut Value, models: &Value) -> bool {
    let names: Vec<String> = answer["seats"].as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
    let mut other = false;
    for (seat, profile) in models["seats"].as_object().into_iter().flatten().filter(|(_, p)| p.is_object()) {
        let Ok(i) = seat_index(&names, seat) else { continue };
        let name = json!(profile["name"].as_str().unwrap_or("inline"));
        if let Some(said) = answer.pointer_mut(&format!("/models/seats/{}/model", names[i])) {
            other |= *said != name;
            *said = name;
        }
    }
    other
}

/// The seats that play a model, by number, each with the model's name.
pub fn modelled(solver: &Solver) -> Vec<(usize, String)> {
    #[derive(Deserialize)]
    struct Note {
        seats: std::collections::BTreeMap<String, Plays>,
    }
    #[derive(Deserialize)]
    struct Plays {
        model: String,
    }
    let note = solver.note.as_deref().and_then(|n| serde_json::from_str::<Note>(n).ok());
    let names = seat_names(solver.setup.players(), solver.setup.skip_sb);
    note.into_iter().flat_map(|n| n.seats).filter_map(|(seat, plays)| Some((names.iter().position(|n| *n == seat)?, plays.model))).collect()
}

/// The models block of a `nash` result: the seats, what each decision used and, with trust the
/// read on and a hero, the readout (in the result's units via `convert`).
pub fn describe(solver: &Solver, convert: &dyn Fn(&mut [f64]), out: &mut Value) {
    let Some(note) = solver.note.as_deref().and_then(|n| serde_json::from_str::<Value>(n).ok()).filter(Value::is_object) else { return };
    #[derive(Deserialize)]
    struct Exploits {
        hero: String,
    }
    let hero = Exploits::deserialize(&note).ok().map(|e| e.hero);
    let mut m = note;
    if let (Some((p, seats)), Some(hero)) = (solver.trust(), &hero) {
        let names = seat_names(solver.setup.players(), solver.setup.skip_sb);
        if let Ok(h) = seat_index(&names, hero) {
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
    let names = seat_names(solver.setup.players(), solver.setup.skip_sb);
    show_seats(&mut m, &names, &seats_of(&solver.setup));
    out["models"] = m;
}

/// The seats of the models' part of an answer as a person reads them; the note in the file keeps the names the profiles go by.
fn show_seats(m: &mut Value, names: &[String], shown: &[String]) {
    let of = |name: &str| names.iter().position(|n| n == name).map_or(name.to_string(), |i| shown[i].clone());
    match m {
        Value::Array(list) => list.iter_mut().for_each(|x| show_seats(x, names, shown)),
        Value::Object(map) => {
            // (A key that is a seat's name is a seat.)
            *map = std::mem::take(map).into_iter().map(|(key, x)| (of(&key), x)).collect();
            for key in ["seat", "hero"] {
                if let Some(Value::String(name)) = map.get_mut(key) {
                    *name = of(name);
                }
            }
            map.values_mut().for_each(|x| show_seats(x, names, shown));
        }
        _ => {}
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seat_is_found_by_any_of_its_names() {
        for (players, dead_sb) in [(2, false), (3, true), (6, false), (8, false), (9, false), (9, true)] {
            let (ours, tables) = (our_names(players, dead_sb).unwrap(), seat_names(players, dead_sb));
            for i in 0..players {
                for names in [&ours, &tables] {
                    assert_eq!((seat_index(names, &ours[i]), seat_index(names, &tables[i])), (Ok(i), Ok(i)), "{players} {dead_sb} {names:?}");
                }
            }
        }
        assert!(seat_index(&our_names(6, false).unwrap(), "U9").unwrap_err().contains("LJ, HJ, CO, BTN, SB, BB"));
        let mut m = json!({"seats": {"BU": {"model": "nit"}}, "hero": "UTG", "nodes": [{"seat": "BU", "path": "[]"}], "trust_readout": {"hero": "UTG"}});
        let (tables, ours) = (seat_names(8, false), our_names(8, false).unwrap());
        show_seats(&mut m, &tables, &ours);
        assert_eq!(m, json!({"seats": {"BTN": {"model": "nit"}}, "hero": "U8", "nodes": [{"seat": "BTN", "path": "[]"}], "trust_readout": {"hero": "U8"}}));
    }

    #[test]
    fn classify_spots() {
        use theta_preflop::betting::Action as A;
        let act = |player: u8, kind: ActionKind, all_in: bool| A { street: 0, player, kind, amount: 0, all_in, grain: Default::default() };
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
}
