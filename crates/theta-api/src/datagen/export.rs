//! What the leaf nets train on, worked out from a record without solving anything: a class's postflop minus check-down value,
//! its weight, and every input of the three nets (`theta_preflop::realize::leafnet`): the chip net's rows come from the two
//! ranges, the stack-to-pot ratio and who is out of position; the ICM net adds `icm_features` (pot, stacks, prizes); the
//! tournament net adds `tournament_features` (the payoffs' own value of the stacks after the hand). A net of another shape
//! starts from the same record: per-combo values, the exact board, both ranges, every decision before the next card.
//!
//! The trainers read these lines and no others: each has the number of its form and says what it was made for (`made_for`).

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use super::arrays;
use super::form::{Spot, View};
use super::record::Record;
use serde_json::{json, Value};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::realize::leafnet::{icm_features, LINE_FORM, MadeFor, tournament_features, tournament_features_icm};

/// Each player's weight per hand class before the floor (the mean of a class's combos): the ranges a preflop solve hands to a net.
/// The list has a hand outside the range at the floor (`beside.floor`): at the floor or under it is outside.
pub fn class_ranges(v: &View, floor: f64) -> Vec<Vec<f64>> {
    let t = combos();
    // Weights are drawn in ten-thousandths.
    let weight = |w: f32| if w as f64 > floor * (1.0 + 1e-6) { (w as f64 * 10_000.0).round() / 10_000.0 } else { 0.0 };
    v.weights.iter().map(|w| t.class_combos.iter().map(|c| c.iter().map(|&k| weight(w[k as usize])).sum::<f64>() / c.len() as f64).collect()).collect()
}

/// Per player and class: postflop minus check-down value (share of the pot, or of what the pot is worth), the check-down's
/// share, and the class's weight on the board.
pub struct Labels {
    pub delta: Vec<Vec<f64>>,
    pub checkdown: Vec<Vec<f64>>,
    pub weight: Vec<Vec<f64>>,
}

pub fn class_labels(r: &Record) -> Result<Labels, Error> {
    let (v, o) = (r.spot.view()?, r.outputs.as_ref().ok_or_else(|| err!("a failed solve has no labels"))?);
    let (t, order, w) = (combos(), arrays::unblocked_combos(&arrays::board_cards(&v.board)?), &v.weights);
    let zero = || vec![vec![0.0; NUM_CLASSES]; v.weights.len()];
    let mut l = Labels { delta: zero(), checkdown: zero(), weight: zero() };
    for (p, po) in o.players.iter().enumerate() {
        let (ev, down) = (arrays::to_f32s(&po.ev)?, arrays::to_f32s(&po.checkdown)?);
        for (k, &c) in order.iter().enumerate().filter(|(_, &c)| w[p][c] > 0.0) {
            let (class, x) = (t.class[c] as usize, w[p][c] as f64);
            l.weight[p][class] += x;
            l.delta[p][class] += x * (ev[k] as f64 - down[k] as f64) / v.pot;
            l.checkdown[p][class] += x * down[k] as f64 / v.pot;
        }
        for c in (0..NUM_CLASSES).filter(|&c| l.weight[p][c] > 0.0) {
            l.delta[p][c] /= l.weight[p][c];
            l.checkdown[p][c] /= l.weight[p][c];
        }
    }
    Ok(l)
}

/// The tournament net's features of a 2-way spot under any prizes, from the payoffs alone: a player's prize value when out of
/// position ends the hand with a stack and in position with the rest of the two players' chips.
pub fn tour_features(s: &Spot, v: &View) -> Result<[[f64; 4]; 2], Error> {
    let b = [v.behind[0], v.behind[1]];
    if v.payoff == "icm" {
        return Ok(tournament_features_icm(v.pot, b, &v.others, &v.payouts));
    }
    if s.inputs.0.players() != 2 {
        return Err(err!("the tournament net's features are of two players"));
    }
    let pays = s.inputs.0.paid()?.ok_or_else(|| err!("chips have no prize value"))?;
    let total = b[0] + b[1] + v.pot;
    Ok(tournament_features(v.pot, b, |p, x| pays.final_stacks([x.max(0.0), (total - x).max(0.0)], false, true).map_or(f64::NAN, |w| w[p])))
}

/// One record as a trainer's line.
pub fn trainer_line(r: &Record) -> Result<Value, Error> {
    let (v, o) = (r.spot.view()?, r.outputs.as_ref().ok_or_else(|| err!("a failed solve has no labels"))?);
    let (l, ranges, run, b) = (class_labels(r)?, class_ranges(&v, r.spot.beside.floor), &r.spot.run, &r.spot.beside);
    let s = &o.solved_with;
    let list = r.spot.inputs.json();
    let mut line = json!({
        "form": LINE_FORM, "n": r.n, "mix": r.mix, "net": r.tags.net, "pot_players": v.weights.len(), "payoff": v.payoff, "start": v.street(), "flop": v.board,
        "pot": v.pot, "spr": v.eff_stack() / v.pot, "delta": l.delta, "weight": l.weight, "checkdown": l.checkdown,
        "exploitability_pct": o.exploitability_pct, "iterations": o.iterations, "seconds": o.seconds,
        "blinds": [list["small_blind"], list["big_blind"]], "ante": v.ante.0, "ante_type": v.ante.1,
        "label_version": {"version": r.label_version, "engine_commit": r.code.git, "solver": r.code.solver, "rounding": s.rounding, "averaging": s.averaging,
                          "target_pct": run.target.accuracy_pct, "max_iterations": run.target.max_iterations, "tree": b.menu},
        "made_for": made_for(r, &v)?,
        // Made by a program whose answers are no labels: the trainers take it for a trial of their own only.
        "trial": super::labels::Labels::builtin().made_by(r.label_version, &r.code).is_err(),
    });
    if !list["rake"].is_null() {
        line["rake"] = list["rake"].clone();
    }
    if v.bunching != "none" {
        line["bunching"] = json!(v.bunching);
    }
    if v.weights.len() != 2 {
        line["ranges"] = json!(ranges);
        line["behind"] = json!(v.behind);
        line["kind"] = json!(r.tags.source);
        return Ok(line);
    }
    (line["oop"], line["ip"]) = (json!(ranges[0]), json!(ranges[1]));
    let behind = [v.behind[0], v.behind[1]];
    if v.payoff == "icm" {
        let kind = b.draw.provenance["tournament_kind"].as_str().unwrap_or("tournament").to_string();
        // The trainers read prizes as shares of what is paid.
        let sum: f64 = v.payouts.iter().sum();
        let payouts: Vec<f64> = v.payouts.iter().map(|x| x / sum).collect();
        line["icm"] = json!({"features": icm_features(v.pot, behind, &v.others, &payouts), "kind": kind, "behind": behind, "others": v.others, "payouts": payouts});
    } else if v.payoff != "chip" {
        line["tour"] = json!({"features": tour_features(&r.spot, &v)?, "model": v.payoff, "equity": list["payoffs"]["model"], "behind": behind});
    }
    Ok(line)
}

/// What a label was made for, in one object: a data file and a net trained on it say this of themselves. The payoff's method is the
/// one the solve used (`method`) and why (`method_chosen`), as in a saved game.
pub fn made_for(r: &Record, v: &View) -> Result<MadeFor, Error> {
    let paid: Paid = theta_runtime::words::part(&r.spot.inputs.json()["payoffs"]["model"]).context("inputs.payoffs.model")?;
    let Model { name: model, method, method_chosen } = paid.unwrap_or_default();
    Ok(MadeFor {
        poker_game: theta_runtime::poker::GAME.into(), betting: theta_runtime::poker::BETTING.into(),
        net: r.tags.net.clone(), pot_players: v.weights.len(), start: v.street().into(), payoff: v.payoff.clone(), game: r.tags.game.clone(), tree: r.spot.beside.menu.clone(),
        ante: v.ante.0, ante_type: v.ante.1.clone(), rake: v.most_rake > 0.0, bunching: v.bunching.clone(),
        model, method, method_chosen,
    })
}

/// None: chips.
type Paid = Option<Model>;

/// What a line says of the payoff model.
#[derive(serde::Deserialize, Default)]
struct Model {
    name: Option<String>,
    method: Option<String>,
    method_chosen: Option<String>,
}
