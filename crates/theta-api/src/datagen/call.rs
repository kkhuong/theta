//! A drawn spot as the call a user would make: `postflop_solve` for two players, `postflop_solve_multiway` for three and more.
//! The generator sets nothing up itself: the call is filled in by the code that fills in the page's and a file's
//! (`theta_study::spots`), and a record holds what came of it. Everything that decides the game is said here, so that no
//! default of the program is asked: a default may change, a recipe may not.

use super::arrays;
use super::drawn::{floored, Drawn, CLASS169, MAX_PLAYERS};
use super::mixes::Engine;
use serde_json::{json, Value};
use theta_preflop::realize::Settings;
use theta_study::spots::min_bet::{MinBet, Unbound};

/// (The operation, its arguments without how it is run) of a spot.
pub fn call(d: &Drawn, s: &Settings, e: &Engine) -> Result<(&'static str, Value), String> {
    let two = d.players.len() == 2;
    let mut a = json!({"board": d.board, "pot": d.pot_bb, "bets": bets(s, two), "cap": s.bets.cap});
    // Bets are multiples of a hundredth of a big blind.
    a[if two { "chip_unit" } else { "round_to" }] = json!(0.01);
    // No smallest bet: every recipe so far is of such trees, its records are drawn again to check them and the shipped nets were taught on them. One with
    // no-limit's smallest bet (`spots::min_bet`) is a new recipe, which has to say so.
    a["caps"] = json!({"min_bet": MinBet::By(Unbound::None)});
    let ranges = d.players.iter().map(|p| range(&d.range_format, &p.2, s.floor)).collect::<Result<Vec<_>, String>>()?;
    let behind: Vec<f64> = d.players.iter().map(|p| p.1).collect();
    if two {
        a["stack"] = json!(behind[0].min(behind[1]));
        (a["oop_range"], a["ip_range"]) = (json!(ranges[0]), json!(ranges[1]));
    } else {
        a["players"] = d.players.iter().zip(&ranges).map(|(p, r)| json!({"name": p.0, "stack": p.1, "range": r})).collect();
    }
    if let Some(r) = &d.rake {
        if !r.on_folds {
            return Err("rake that spares pots won by a fold: no call says that".into());
        }
        a["rake"] = json!({"fraction": r.pct / 100.0, "cap": r.cap_bb});
    }
    // The blinds and the ante of every spot, whether or not its payoffs read them: said, never filled in.
    let t = &d.table;
    t.ante.check()?;
    (a["small_blind"], a["big_blind"]) = (json!(t.blinds.sb), json!(t.blinds.bb));
    (a["ante"], a["ante_type"]) = (json!(t.ante.bb), json!(t.ante.ante_type()));
    payoffs(d, &behind, two, &mut a)?;
    a["bunching"] = folded(d, e)?;
    Ok((if two { "postflop_solve" } else { "postflop_solve_multiway" }, a))
}

/// The arguments that say how the call is run: the recipe's method and stop, on the CPU, nothing cached.
pub fn run(players: usize, s: &Settings, e: &Engine, max_iterations: u32) -> Result<Value, String> {
    let variant = match (e.algorithm.as_str(), e.averaging) {
        ("dcfr", 2) => "dcfr",
        ("dcfr", 3) => "dcfr-g3",
        ("dcfr", 4) => "dcfr-g4",
        ("dcfr+", 4) => "dcfr+",
        (a, g) => return Err(format!("{a} with averages weighted by t^{g}: no call says that")),
    };
    Ok(if players == 2 {
        let storage = match e.storage.as_str() {
            "16-bit" => "16bit",
            other => other,
        };
        json!({"algorithm": "theta", "cfr_variant": variant, "storage": storage, "accuracy": s.target_pct, "accuracy_of": super::form::ACCURACY_OF, "max_iterations": max_iterations, "check_every": e.check_every, "device": "cpu", "cache": false})
    } else {
        json!({"algorithm": variant, "compress": e.storage == "16-bit", "target_exploitability": s.target_pct, "iterations": max_iterations, "check_every": e.check_every, "hand_evs": true, "cache": false})
    })
}

/// Sizes for every street, the empty ones said too (a street left out gets the program's own). No donk sizes: as the bets.
fn bets(s: &Settings, two: bool) -> Value {
    let b = &s.bets;
    let mut out = json!({});
    for (street, sizes) in [("flop", &b.flop), ("turn", &b.turn), ("river", &b.river)] {
        out[street] = if two {
            let with_allin = |v: &[f64]| v.iter().map(|x| json!(x)).chain(b.allin.then(|| json!("a"))).collect::<Vec<Value>>();
            let mut m = json!({"bet": with_allin(sizes), "raise": with_allin(&b.raise)});
            if !b.donk.is_empty() {
                m["donk"] = json!(b.donk);
            }
            m
        } else {
            json!({"bet": sizes, "raise": b.raise, "allin": b.allin})
        };
    }
    out
}

/// 1,326 weights as text, in the order both operations read (card = rank * 4 + suit; the higher card first).
fn range(format: &str, w: &[u16], floor: f64) -> Result<String, String> {
    Ok(floored(format, w, floor)?.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(" "))
}

fn payoffs(d: &Drawn, behind: &[f64], two: bool, a: &mut Value) -> Result<(), String> {
    let p = &d.payoff;
    if p.kind == "chip" {
        a["equity"] = json!({"model": "chip_ev"});
        return Ok(());
    }
    let n = behind.len();
    let (Some(ladder), Some(stacks)) = (&p.ladder, &p.stacks_bb) else { return Err(format!("a {} payoff needs a ladder and every stack left", p.kind)) };
    let others = &stacks[n..];
    // More players left than one table holds: tournament ICM of the field, by the integral that is right at every size.
    let field = stacks.len() > MAX_PLAYERS;
    a["equity"] = match &p.model {
        Some(m) => m.clone(),
        None if field => json!({"model": "mtt_icm", "payouts": ladder, "other_stacks": others, "method": "de"}),
        None => json!({"model": "icm", "payouts": ladder}),
    };
    let t = &d.table;
    if two {
        let mut table = match (&t.stacks_bb, &t.places) {
            (Some(s), Some(at)) => json!({"table_stacks": s, "seats": at}),
            _ => json!({"stacks": behind, "other_stacks": if field { &[] } else { others }}),
        };
        table["moving_button"] = json!(t.moving_button);
        a["table"] = table;
        return Ok(());
    }
    match (&t.stacks_bb, &t.places) {
        (Some(s), Some(at)) => {
            a["table_stacks"] = json!(s);
            at.iter().enumerate().for_each(|(p, seat)| a["players"][p]["seat"] = json!(seat));
        }
        _ if !field => a["others"] = json!(others),
        _ => {}
    }
    a["moving_button"] = json!(t.moving_button);
    Ok(())
}

/// The folded players whose cards are out of the deck. Off is said: the program turns it on by itself where it knows who folded.
fn folded(d: &Drawn, e: &Engine) -> Result<Value, String> {
    if e.bunching.method == "none" {
        return Ok(json!({"method": "none"}));
    }
    if d.folded.is_empty() {
        return Err(format!("bunching {}: the spot names nobody who folded", e.bunching.method));
    }
    let list = d
        .folded
        .iter()
        .map(|f| Ok(json!({"seat": f.seat, "range": {"combos": floored(CLASS169, &arrays::to_u16s(&f.range)?, 0.0)?}})))
        .collect::<Result<Vec<_>, String>>()?;
    let counting = if e.bunching.samples == 0 { json!({"groups": 3}) } else { json!({"samples": e.bunching.samples}) };
    Ok(json!({"folded": list, "method": e.bunching.method, "counting": counting}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datagen::drawn::Ante;
    use crate::datagen::{draw_v3, mixes};

    fn kinds() -> Vec<mixes::Mix> {
        mixes::parse(include_str!("../../../../datagen/fixtures/kinds.json")).unwrap()
    }

    /// Every trial kind and every recipe is a call its operation takes, with every name spelled as the operation spells it, and
    /// nothing left for the program to fill in.
    #[test]
    fn every_kind_is_a_call_the_operations_take() {
        theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
        assert!(!draw_v3::STAGES.is_empty());
        for m in kinds().iter().chain(mixes::builtin()) {
            let (s, e) = (&m.solve, &m.engine);
            let d = m.draw.drawn(3).unwrap();
            let n = d.players.len();
            let (op, mut a) = call(&d, s, e).unwrap_or_else(|x| panic!("mix {}: {x}", m.id()));
            a.as_object_mut().unwrap().extend(run(n, s, e, 40).unwrap().as_object().unwrap().clone());
            // (The multiway operation takes a cache switch and no estimate alone; its reader is the whole check.)
            let read = if op == "postflop_solve" {
                a["estimate_only"] = json!(true);
                crate::call(op, &a).map(|_| ())
            } else {
                crate::postflop::multiway::parse(&a).map(|_| ())
            };
            read.unwrap_or_else(|x| panic!("mix {} ({}): {x}", m.id(), m.entry.name));
        }
    }

    /// A stack, a prize, the rake, a folded range: each changes the call.
    #[test]
    fn a_setting_of_the_spot_is_a_setting_of_the_call() {
        let ms = kinds();
        let m = ms.iter().find(|m| m.tags.payoff == "icm" && m.tags.pot_players == 2 && m.tags.start == "flop").unwrap();
        let d = m.draw.drawn(1).unwrap();
        let of = |d: &Drawn| call(d, &m.solve, &m.engine).unwrap().1;
        let first = of(&d);
        let edits: [fn(&mut Drawn); 8] = [
            |d| d.table.ante.bb += 0.5,
            |d| d.table.ante = Ante { kind: if d.table.ante.kind == "all" { "bb" } else { "all" }.into(), bb: d.table.ante.bb.max(0.1) },
            |d| d.table.blinds.sb = 0.25,
            |d| *d.payoff.stacks_bb.as_mut().unwrap().last_mut().unwrap() += 1.0,
            |d| d.payoff.ladder.as_mut().unwrap()[0] += 1.0,
            |d| d.players[1].1 += 1.0,
            |d| d.pot_bb += 1.0,
            |d| *d.players[0].2.iter_mut().find(|w| **w > 0).unwrap() -= 1,
        ];
        for (k, f) in edits.into_iter().enumerate() {
            let mut other = d.clone();
            f(&mut other);
            assert_ne!(of(&other), first, "edit {k}");
        }
    }
}
