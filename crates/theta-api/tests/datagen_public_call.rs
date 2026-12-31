//! A record against the program a user has: every trial kind (datagen/fixtures/kinds.json) solved as a record, then sent as the
//! call `datagen::call` writes to `postflop_solve` / `postflop_solve_multiway`. The same settings and the same number of
//! iterations: the first decision's actions, every hand's EV and the gains have to be the same to the rounding of f32. Then settings
//! are lost on purpose, one at a time, and each has to be seen; and the list itself is held against the spot that was drawn.

mod datagen_common;

use datagen_common::fixed_rules;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use theta_api::datagen::drawn::{floored, Drawn};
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
    i.run.pot_worth.as_ref().map_or(vec![[0.0, v.pot]; v.weights.len()], |w| w.lose_win().into_iter().map(|[lose, win]| [lose, win - lose]).collect())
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
    let i = Spot::of(m, d.clone())?;
    let o = solve_spot(&i, FlopDevice::Cpu)?.outputs;
    let said = called(m, d, o.iterations)?;
    Ok((i.clone(), of_record(&i, &o), said))
}

/// The spot as a user would call it, for as many iterations as the record took: the two stop rules differ under prizes, the game does not.
fn called(m: &Mix, d: &Drawn, iterations: u32) -> Result<Said, String> {
    let n = d.players.len();
    let (op, mut a) = call::call(d, &m.solve, &m.engine)?;
    let mut run = call::run(n, &m.solve, &m.engine, iterations)?;
    run[if n == 2 { "accuracy" } else { "target_exploitability" }] = json!(1e-9);
    a.as_object_mut().unwrap().extend(run.as_object().unwrap().clone());
    publicly(n, op, &a)
}

/// Every kind is the same game walked the same way, so it is equal after a few iterations as after many. (The solve is the last run
/// of the recipe but its length.)
fn short(m: &Mix) -> Mix {
    let mut m = m.clone();
    let few = if m.tags.pot_players > 2 { 4 } else { 8 };
    (m.solve.max_iterations, m.solve.target_pct, m.retry_max_iterations, m.engine.check_every) = (few, 1e-7, 0, few / 2);
    m
}

/// f32 values on one side: some ten-millionths of the pot, whatever the spot pays.
const BAR: f64 = 1e-5;

/// `spots` of each kind, `flops` of one that starts on the flop (seconds to a minute each).
fn compare(which: &dyn Fn(&Mix) -> bool, spots: u64, flops: u64) {
    fixed_rules();
    let mut bad = Vec::new();
    for m in kinds().iter().filter(|m| which(m)).map(short) {
        for n in 0..if m.tags.start == "flop" { flops } else { spots } {
            let (t, name) = (std::time::Instant::now(), format!("{} spot {n}", m.entry.name));
            match record_and_call(&m, &m.draw.drawn(n).unwrap()) {
                Err(e) => bad.push(format!("{name}: {e}")),
                Ok((i, a, b)) => match apart(&i, &a, &b) {
                    None => bad.push(format!("{name}: other hands or another tree")),
                    Some((ev, gain)) => {
                        eprintln!("{name}: EVs within {ev:.1e}, gains within {gain:.1e} of the pot ({:.0} s)", t.elapsed().as_secs_f64());
                        if ev > BAR || gain > BAR {
                            bad.push(format!("{name}: EVs {ev:.1e}, gains {gain:.1e} of the pot apart"));
                        }
                    }
                },
            }
        }
    }
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
}

fn large(m: &Mix) -> bool {
    m.tags.pot_players == 4 && m.tags.start == "flop"
}

#[test]
fn a_record_of_every_kind_is_what_the_public_operation_says() {
    compare(&|m| !large(m), 3, 1);
}

#[test]
#[ignore = "nightly: three flops of each kind (ci.yml runs the nightly_ tests on its schedule)"]
fn nightly_three_flops_of_every_kind_are_what_the_public_operation_says() {
    compare(&|m| m.tags.start == "flop" && !large(m), 0, 3);
}

/// (Minutes: the ends of a four-way flop, each valued in a field.)
#[test]
#[ignore = "minutes"]
fn a_record_of_a_four_way_flop_is_what_the_public_operation_says() {
    compare(&large, 0, 1);
}

/// A setting that does not reach the call is another game, and the comparison sees it: each is lost on the call's side alone.
/// (Another storage moves the EVs by hardly more than f32's rounding: the solve's own word for it is compared instead, below.)
#[test]
fn a_lost_setting_is_seen() {
    fixed_rules();
    let ms = kinds();
    let named = |s: &str| short(ms.iter().find(|m| m.entry.name.ends_with(s)).unwrap_or_else(|| panic!("no kind {s}")));
    type Lose = fn(&mut Drawn, &mut Mix);
    let losses: [(&str, &str, Lose); 13] = [
        ("trial-rake", "the rake", |d, _| d.rake = None),
        ("trial-rake", "the rake's cap", |d, _| d.rake.as_mut().unwrap().cap_bb = None),
        ("trial-icm", "another player's stack", |d, _| {
            let s = d.payoff.stacks_bb.as_mut().unwrap();
            *s.last_mut().unwrap() *= 3.0;
        }),
        ("trial-icm", "a prize", |d, _| d.payoff.ladder.as_mut().unwrap()[0] *= 3.0),
        ("trial-fgs", "how the button moves", |d, _| d.table.moving_button = true),
        ("trial-fgs", "who pays the ante", |d, _| d.table.ante.kind = if d.table.ante.kind == "all" { "bb" } else { "all" }.into()),
        ("trial-fgs", "the ante", |d, _| d.table.ante = theta_api::datagen::drawn::Ante { kind: "none".into(), bb: 0.0 }),
        ("trial-fgs", "the small blind", |d, _| d.table.blinds.sb = 0.25),
        ("trial-fgs", "the depth", |d, _| d.payoff.model.as_mut().unwrap()["depth"] = json!(2)),
        ("trial-progressive-turn", "whose bounty is whose", |d, _| d.payoff.model.as_mut().unwrap()["bounty"]["bounties"].as_array_mut().unwrap().swap(0, 1)),
        ("trial-knockout", "the bounty", |d, _| d.payoff.model.as_mut().unwrap()["bounty"]["amount"] = json!(1.0)),
        ("trial-rake", "the averaging weight", |_, m| m.engine.averaging = 2),
        ("trial-turn-other-tree", "the folded players", |d, m| {
            d.folded.clear();
            m.engine.bunching.method = "none".into();
        }),
    ];
    let mut unseen = Vec::new();
    for (kind, what, lose) in losses {
        let m = named(kind);
        let d = m.draw.drawn(0).unwrap();
        let i = Spot::of(&m, d.clone()).unwrap();
        let o = solve_spot(&i, FlopDevice::Cpu).unwrap().outputs;
        let (mut d2, mut m2) = (d.clone(), m.clone());
        lose(&mut d2, &mut m2);
        let far = apart(&i, &of_record(&i, &o), &called(&m2, &d2, o.iterations).unwrap());
        eprintln!("{what} lost in {kind}: {far:?}");
        if far.is_some_and(|(ev, gain)| ev <= BAR && gain <= BAR) {
            unseen.push(format!("{what} lost in {kind}: {far:?}"));
        }
    }
    let m = named("trial-turn-other-tree");
    let mut i = Spot::of(&m, m.draw.drawn(0).unwrap()).unwrap();
    let ran = solve_spot(&i, FlopDevice::Cpu).unwrap().outputs.solved_with;
    i.run.storage = "f32".into();
    let why = theta_api::datagen::solve::not_as_asked(&i, &i.view().unwrap(), &ran, "cpu").unwrap();
    assert!(why.contains("storage"), "{why}");
    assert!(unseen.is_empty(), "not seen:\n{}", unseen.join("\n"));
}

/// The solve stops where its record says: at the first check within the target, by the gain the record names, and not before; or at
/// the cap. Another target or another gain stops elsewhere.
#[test]
fn a_solve_stops_by_the_rule_and_the_target_it_states() {
    fixed_rules();
    let ms = kinds();
    let mut seen = [false; 2];
    // (A record from before 2026-12-28 of two players for chips says the mean: it is solved again by it. New ones never do.)
    for (name, target, rule) in [("trial-turn-other-tree", 1.0, "largest gain"), ("trial-turn-other-tree", 1.0, "mean gain"), ("trial-progressive-turn", 2.0, "largest gain"), ("trial-river-exact-bunching", 0.5, "largest gain"), ("trial-3way-progressive", 5.0, "largest gain")] {
        let m = ms.iter().find(|m| m.entry.name.ends_with(name)).unwrap();
        let mut i = Spot::of(m, m.draw.drawn(0).unwrap()).unwrap();
        assert_eq!(i.run.target.accuracy_of, "largest gain", "{name}: the generator's rule, whatever the app is set to");
        i.run.target.accuracy_of = rule.into();
        i.run.target.accuracy_pct = target;
        let solve = |i: &Spot| solve_spot(i, FlopDevice::Cpu).unwrap().outputs;
        let o = solve(&i);
        let pot = i.view().unwrap().pot;
        let gains: Vec<f64> = o.players.iter().map(|p| p.gain / pot * 100.0).collect();
        let (mean, largest) = (gains.iter().sum::<f64>() / gains.len() as f64, gains.iter().copied().fold(f64::MIN, f64::max));
        let by = if i.run.target.accuracy_of == "mean gain" { mean } else { largest };
        assert!((by - o.exploitability_pct).abs() < 1e-3 && (mean - largest).abs() > 1e-3, "{name}: {gains:?} give {by}, stated {}", o.exploitability_pct);
        seen[usize::from(i.run.target.accuracy_of == "mean gain")] = true;
        assert!(o.converged && o.curve.iter().all(|c| (c.1 <= target) == (c.0 == o.iterations)), "{name}: {:?}", o.curve);
        i.run.target.accuracy_pct = target / 4.0;
        assert!(solve(&i).iterations > o.iterations, "{name}: a tighter target");
        i.run.target.max_iterations = i.run.check_every;
        let capped = solve(&i);
        assert!(!capped.converged && capped.iterations == i.run.check_every, "{name}: the cap");
        i.run.target.accuracy_of = "mean gain".into();
        if !name.contains("progressive") {
            continue;
        }
        assert!(solve_spot(&i, FlopDevice::Cpu).unwrap_err().contains("a stop at the"), "{name}: another rule");
    }
    assert_eq!(seen, [true; 2]);
}

/// The drawn spot against the finished list, field by field and without the call between them: what a fault in the call would change
/// on both sides of the comparisons above.
#[test]
fn the_list_says_what_was_drawn() {
    fixed_rules();
    let all = kinds();
    for m in all.iter().chain(mixes::builtin()) {
        for n in 0..40 {
            let d = m.draw.drawn(n).unwrap();
            let s = Spot::of(m, d.clone()).unwrap_or_else(|e| panic!("{} {n}: {e}", m.entry.name));
            let (l, v, at) = (s.inputs.json(), s.view().unwrap(), format!("{} spot {n}", m.entry.name));
            let f = |x: &Value| x.as_f64().unwrap();
            let list = |x: &Value| x.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<f64>>();
            // Money.
            let t = &d.table;
            assert_eq!((f(&l["small_blind"]), f(&l["big_blind"]), f(&l["ante"])), (t.blinds.sb, t.blinds.bb, t.ante.bb), "{at}");
            let payer = match t.ante.kind.as_str() {
                "bb" => "big_blind_ante_first",
                "bb_blind_first" => "big_blind_blind_first",
                _ => "every_player",
            };
            assert_eq!(l["ante_type"], payer, "{at}");
            match &d.rake {
                None => assert!(l["rake"].is_null(), "{at}"),
                Some(r) => assert_eq!((f(&l["rake"]["fraction"]), l["rake"]["cap"].as_f64(), &l["rake"]["on_folds"]), (r.pct / 100.0, r.cap_bb, &json!(r.on_folds)), "{at}"),
            }
            // Cards, hands, pot, bets.
            assert_eq!((v.board.as_str(), v.pot, l["rules"].as_str()), (d.board.as_str(), d.pot_bb, Some("fixed")), "{at}");
            for (p, x) in d.players.iter().enumerate() {
                assert_eq!(v.weights[p], floored(&d.range_format, &x.2, m.solve.floor).unwrap(), "{at} player {p}");
            }
            for (k, sizes) in [&m.solve.bets.flop, &m.solve.bets.turn, &m.solve.bets.river].into_iter().enumerate() {
                // (A street before the spot starts has no bets.)
                if k + 3 < v.board.len() / 2 {
                    continue;
                }
                for p in 0..d.players.len() {
                    let menu = &l["tree"]["bets"][p][k];
                    assert_eq!((list(&menu["bet"]), list(&menu["raise"]), &menu["allin"]), (sizes.clone(), m.solve.bets.raise.clone(), &json!(m.solve.bets.allin)), "{at}");
                }
            }
            assert_eq!(l["tree"]["bets_and_raises_per_street"], json!(m.solve.bets.cap), "{at}");
            // Who folded, where it counts.
            if m.engine.bunching.method == "none" {
                assert!(l["bunching"].is_null(), "{at}");
            } else {
                assert_eq!((&l["bunching"]["method"], v.folded.len()), (&json!(m.engine.bunching.method), d.folded.len()), "{at}");
                let samples = m.engine.bunching.samples;
                let counted = if samples == 0 { json!({"groups_of": 3, "deals": null}) } else { json!({"groups_of": null, "deals": samples}) };
                assert_eq!(l["bunching"]["counted"], counted, "{at}");
            }
            // Stacks and what they are worth.
            let own: Vec<f64> = d.players.iter().map(|p| p.1).collect();
            let (p, table) = (&d.payoff, &l["payoffs"]);
            if p.kind == "chip" {
                let least = own.iter().copied().fold(f64::INFINITY, f64::min);
                assert!(table.is_null() && list(&l["tree"]["stacks"]) == if own.len() == 2 { vec![least; 2] } else { own }, "{at}");
                continue;
            }
            let (stacks, seats) = (p.stacks_bb.as_ref().unwrap(), table["seats"].as_array().unwrap());
            let (behind, model) = (list(&table["behind"]), &table["model"]);
            assert_eq!(seats.iter().map(|s| behind[s.as_u64().unwrap() as usize]).collect::<Vec<_>>(), own, "{at}");
            match (&t.stacks_bb, &t.places) {
                (Some(all), Some(places)) => assert_eq!((&behind, seats), (all, &places.iter().map(|x| json!(x)).collect::<Vec<_>>()), "{at}"),
                _ => assert_eq!(behind.iter().copied().chain(model.get("other_stacks").map(list).unwrap_or_default()).collect::<Vec<_>>(), *stacks, "{at}"),
            }
            assert_eq!((list(&model["payouts"]), &table["moving_button"]), (p.ladder.clone().unwrap(), &json!(t.moving_button)), "{at}");
            let said = p.model.clone().unwrap_or(Value::Null);
            let name = if stacks.len() > 10 { "mtt_icm" } else { said["model"].as_str().unwrap_or("icm") };
            assert_eq!(model["name"], name, "{at}");
            assert_eq!(model.get("depth"), said.get("depth"), "{at}");
            assert_eq!(model.get("depth_3way"), said.get("depth_3way"), "{at}");
            match &said["bounty"] {
                Value::Null => assert!(model["bounty"].is_null(), "{at}"),
                b => assert_eq!(&model["bounty"], b, "{at}"),
            }
            if name == "mtt_icm" {
                assert_eq!((&model["method"], &model["method_chosen"], f(&model["other_bounty"])), (&json!("de"), &json!("by_hand"), 0.0), "{at}");
            }
        }
    }
}

/// A list of spots that names less than it needs, or another payoff than it is filed under, is refused in words.
#[test]
fn a_valuation_that_leaves_something_out_or_is_of_another_kind_is_refused() {
    fixed_rules();
    let ms = kinds();
    let refused = |kind: &str, f: &dyn Fn(&mut Drawn)| {
        let m = ms.iter().find(|m| m.entry.name.ends_with(kind)).unwrap();
        let mut d = m.draw.drawn(0).unwrap();
        f(&mut d);
        Spot::of(m, d).unwrap_err()
    };
    let without = |part: &'static str, k: &'static str| move |d: &mut Drawn| drop(d.payoff.model.as_mut().unwrap().pointer_mut(part).unwrap().as_object_mut().unwrap().shift_remove(k));
    for (kind, part, k) in [("trial-fgs", "", "depth"), ("trial-fgs", "", "depth_3way"), ("trial-progressive-turn", "/bounty", "factor")] {
        let e = refused(kind, &without(part, k));
        assert!(e.contains(k) && e.contains("name every setting"), "{kind}: {e}");
    }
    let e = refused("trial-fgs", &|d| d.payoff.model.as_mut().unwrap()["model"] = json!("icm"));
    assert!(e.contains("a fgs payoff whose model is icm"), "{e}");
    let e = refused("trial-icm", &|d| {
        d.payoff.kind = "fgs".into();
        d.payoff.model = Some(json!({"model": "fgs", "payouts": d.payoff.ladder, "depth": 1, "depth_3way": 1}));
    });
    assert!(e.contains("tagged icm"), "{e}");
    let e = refused("trial-fgs", &|d| d.payoff.model.as_mut().unwrap()["depth_rules"] = json!("auto"));
    assert!(e.contains("depth_rules"), "{e}");
    let e = refused("trial-fgs", &|d| d.payoff.ladder.as_mut().unwrap()[0] += 1.0);
    assert!(e.contains("payoff.ladder says"), "{e}");
    let e = refused("trial-rake", &|d| d.rake.as_mut().unwrap().on_folds = false);
    assert!(e.contains("won by a fold"), "{e}");
}
