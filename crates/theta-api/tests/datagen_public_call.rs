//! A record against the program a user has: every trial kind (datagen/fixtures/kinds.json) solved as a record, then sent as the
//! call `datagen::call` writes to `postflop_solve` / `postflop_solve_multiway`. The same settings and the same number of
//! iterations: the first decision's actions, every hand's EV and the gains have to be the same, in chips to the rounding of f32. Then settings are lost on
//! purpose, one at a time, and each has to be seen.

mod datagen_common;

use datagen_common::fixed_rules;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use theta_api::datagen::drawn::Drawn;
use theta_api::datagen::form::Spot;
use theta_api::datagen::mixes::{self, Mix};
use theta_api::datagen::solve::{solve_spot, Outputs};
use theta_api::datagen::{arrays, call};
use theta_postflop::realize::FlopDevice;

fn kinds() -> Vec<Mix> {
    mixes::parse(include_str!("../../../datagen/fixtures/kinds.json")).unwrap()
}

/// What both sides say of a solve: per player each hand's value, the gains (both in the unit of the prizes, chips without), and
/// the first decision's actions as chips put in.
#[derive(Clone)]
struct Said {
    ev: Vec<BTreeMap<String, f64>>,
    gains: Vec<f64>,
    actions: usize,
}

/// Per player: what losing the pot leaves and what winning it adds (chips: 0 and the pot).
fn worth(i: &Spot) -> Vec<[f64; 2]> {
    let v = i.view().unwrap();
    i.run().unwrap().pot_worth.as_ref().map_or(vec![[0.0, v.pot]; v.weights.len()], |w| w.lose_win().into_iter().map(|[lose, win]| [lose, win - lose]).collect())
}

fn of_record(i: &Spot, o: &Outputs) -> Said {
    let (v, w) = (i.view().unwrap(), worth(i));
    let order = arrays::unblocked_combos(&arrays::board_cards(&v.board).unwrap());
    let ev = o.players.iter().zip(&w).map(|(p, [lose, swing])| {
        // Chips of a pot-sized swing to the prize.
        order.iter().zip(arrays::to_f32s(&p.ev).unwrap()).filter(|(_, x)| x.is_finite()).map(|(&c, x)| (name(c), x as f64 * swing / v.pot + lose)).collect()
    });
    Said { ev: ev.collect(), gains: o.players.iter().zip(&w).map(|(p, [_, swing])| p.gain * swing / v.pot).collect(), actions: o.decisions[0].actions.len() }
}

/// A combo's name whatever card comes first.
fn name(c: usize) -> String {
    sorted(&arrays::combo_name(c))
}

fn sorted(s: &str) -> String {
    let (a, b) = s.split_at(2);
    if a < b { format!("{a}{b}") } else { format!("{b}{a}") }
}

fn publicly(n: usize, op: &str, a: &Value) -> Result<Said, String> {
    let r = theta_api::call(op, a)?.json;
    if n > 2 {
        let players = r["players"].as_array().unwrap();
        let ev = players.iter().map(|p| p["hand_evs"].as_object().unwrap().iter().map(|(h, v)| (sorted(h), v.as_f64().unwrap())).collect()).collect();
        return Ok(Said { ev, gains: players.iter().map(|p| p["best_response_gain"].as_f64().unwrap()).collect(), actions: r["nodes"][0]["actions"].as_array().unwrap().len() });
    }
    let handle = r["handle"].clone();
    let node = theta_api::call("postflop_node", &json!({"handle": handle, "line": "", "hands": true}))?.json;
    theta_api::call("postflop_close", &json!({"handle": handle}))?;
    let ev = ["oop", "ip"].map(|p| {
        let (w, v) = (&node["players"][p]["range"], &node["players"][p]["hand_ev"]);
        (0..1326).filter(|&c| w[c].as_f64().is_some_and(|w| w > 0.0)).filter_map(|c| Some((name(c), v[c].as_f64()?))).collect()
    });
    let g = &node["results"]["gain"];
    Ok(Said { ev: ev.into(), gains: vec![g["oop"].as_f64().unwrap(), g["ip"].as_f64().unwrap()], actions: node["actions"].as_array().unwrap().len() })
}

/// The largest difference of a value and of a gain, as shares of what the pot is worth; None: other hands or another tree.
fn apart(i: &Spot, a: &Said, b: &Said) -> Option<(f64, f64)> {
    if a.actions != b.actions || a.ev.iter().zip(&b.ev).any(|(x, y)| !x.keys().eq(y.keys())) {
        return None;
    }
    let (mut ev, mut gain) = (0f64, 0f64);
    for (p, [_, swing]) in worth(i).into_iter().enumerate() {
        ev = a.ev[p].values().zip(b.ev[p].values()).map(|(v, w)| (v - w).abs() / swing).fold(ev, f64::max);
        gain = gain.max((a.gains[p] - b.gains[p]).abs() / swing);
    }
    Some((ev, gain))
}

fn record_and_call(m: &Mix, d: &Drawn) -> Result<(Spot, Said, Said), String> {
    let (s, e) = (m.solve.as_ref().unwrap(), m.engine.as_ref().unwrap());
    let i = Spot::of(m, d.clone())?;
    let o = solve_spot(&i, FlopDevice::Cpu)?.outputs;
    let n = i.beside.players.len();
    let (op, mut a) = call::call(d, s, e)?;
    // As many iterations as the record took: the two stop rules differ under prizes, the game does not.
    let mut run = call::run(n, s, e, o.iterations)?;
    run[if n == 2 { "accuracy" } else { "target_exploitability" }] = json!(1e-9);
    a.as_object_mut().unwrap().extend(run.as_object().unwrap().clone());
    let said = publicly(n, op, &a)?;
    Ok((i.clone(), of_record(&i, &o), said))
}

#[test]
fn a_record_of_every_kind_is_what_the_public_operation_says() {
    fixed_rules();
    let mut bad = Vec::new();
    for mut m in kinds() {
        // Two players under prizes: the record counts prizes from losing the pot, the operation from nothing. The same game, other
        // last digits, and 16-bit rows round by them: the same within the solves' accuracy, so solved to it. All others are the same
        // game walked the same way, equal after a few iterations as after many.
        let prizes = m.tags.pot_players == 2 && m.tags.payoff != "chip";
        let few = if m.tags.pot_players > 2 { 4 } else { 20 };
        if !prizes {
            (m.solve.as_mut().unwrap().max_iterations, m.retry_max_iterations, m.engine.as_mut().unwrap().check_every) = (few, 0, few / 2);
        }
        let t = std::time::Instant::now();
        let d = m.draw.as_ref().unwrap().drawn(0).unwrap();
        match record_and_call(&m, &d) {
            Err(e) => bad.push(format!("{}: {e}", m.entry.name)),
            Ok((i, a, b)) => match apart(&i, &a, &b) {
                None => bad.push(format!("{}: other hands or another tree", m.entry.name)),
                Some((ev, gain)) => {
                    eprintln!("{}: EVs within {ev:.1e}, gains within {gain:.1e} of the pot ({:.0} s)", m.entry.name, t.elapsed().as_secs_f64());
                    // f32 values on one side: some millionths of the pot.
                    let bar = if prizes { m.accuracy_target_pct / 100.0 } else { 1e-5 };
                    if ev > bar || gain > bar {
                        bad.push(format!("{}: EVs {ev:.1e}, gains {gain:.1e} of the pot apart", m.entry.name));
                    }
                }
            },
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

/// A setting that does not reach the call is another game, and the comparison sees it.
#[test]
fn a_lost_setting_is_seen() {
    fixed_rules();
    let ms = kinds();
    let named = |s: &str| ms.iter().find(|m| m.entry.name.ends_with(s)).unwrap_or_else(|| panic!("no kind {s}"));
    type Lose = fn(&mut Drawn, &mut Mix);
    let losses: [(&str, &str, Lose); 5] = [
        ("trial-rake", "the rake", |d, _| d.rake = None),
        ("trial-icm", "another player's stack", |d, _| {
            let s = d.payoff.stacks_bb.as_mut().unwrap();
            *s.last_mut().unwrap() *= 3.0;
        }),
        ("trial-icm", "a prize", |d, _| d.payoff.ladder.as_mut().unwrap()[0] *= 3.0),
        ("trial-rake", "the averaging weight", |_, m| m.engine.as_mut().unwrap().averaging = 2),
        ("trial-turn-other-tree", "the folded players", |d, m| {
            d.folded.clear();
            m.engine.as_mut().unwrap().bunching.method = "none".into();
        }),
    ];
    for (kind, what, lose) in losses {
        let m = named(kind);
        let d = m.draw.as_ref().unwrap().drawn(0).unwrap();
        let i = Spot::of(m, d.clone()).unwrap();
        let o = solve_spot(&i, FlopDevice::Cpu).unwrap().outputs;
        let (mut d2, mut m2) = (d.clone(), m.clone());
        lose(&mut d2, &mut m2);
        let (s, e) = (m2.solve.as_ref().unwrap(), m2.engine.as_ref().unwrap());
        let (op, mut a) = call::call(&d2, s, e).unwrap();
        let mut run = call::run(2, s, e, o.iterations).unwrap();
        run["accuracy"] = json!(1e-9);
        a.as_object_mut().unwrap().extend(run.as_object().unwrap().clone());
        let far = apart(&i, &of_record(&i, &o), &publicly(2, op, &a).unwrap());
        assert!(far.is_none_or(|(ev, gain)| ev > 1e-4 || gain > 1e-4), "{what} lost in {kind}: not seen ({far:?})");
    }
}
