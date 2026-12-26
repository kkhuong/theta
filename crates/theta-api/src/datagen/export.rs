//! What the leaf nets train on, worked out from a record without solving anything: a class's postflop minus check-down value,
//! its weight, and every input of the three nets (`theta_preflop::realize::leafnet`): the chip net's rows come from the two
//! ranges, the stack-to-pot ratio and who is out of position; the ICM net adds `icm_features` (pot, stacks, prizes); the
//! tournament net adds `tournament_features` (the payoffs' own value of the stacks after the hand). A net of another shape
//! starts from the same record: per-combo values, the exact board, both ranges, every decision before the next card.
//!
//! A line is what `leafnet_data` (two players) and `leafnet3_data` (three) write, so today's trainers read it.

use super::arrays;
use super::inputs::{Inputs, CLASS169};
use super::pays;
use super::record::Record;
use serde_json::{json, Value};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::realize::leafnet::{icm_features, tournament_features};

/// Each player's weight per hand class before the floor (the mean of a class's combos): the ranges a preflop solve hands to a net.
pub fn class_ranges(i: &Inputs) -> Result<Vec<Vec<f64>>, String> {
    let t = combos();
    i.players
        .iter()
        .map(|p| {
            let w: Vec<f64> = arrays::to_u16s(&p.range)?.iter().map(|&x| x as f64 / 10_000.0).collect();
            Ok(match i.range_format.as_str() {
                CLASS169 => w,
                _ => t.class_combos.iter().map(|c| c.iter().map(|&k| w[k as usize]).sum::<f64>() / c.len() as f64).collect(),
            })
        })
        .collect()
}

/// Per player and class: postflop minus check-down value (share of the pot, or of what the pot is worth), the check-down's
/// share, and the class's weight on the board.
pub struct Labels {
    pub delta: Vec<Vec<f64>>,
    pub checkdown: Vec<Vec<f64>>,
    pub weight: Vec<Vec<f64>>,
}

pub fn class_labels(r: &Record) -> Result<Labels, String> {
    let (i, o) = (&r.inputs, r.outputs.as_ref().ok_or("a failed solve has no labels")?);
    if o.level != "combo" {
        return Err("class-level values: labels are the source's own".into());
    }
    let (t, order, w) = (combos(), arrays::unblocked_combos(&arrays::board_cards(&i.board)?), i.solver_weights()?);
    let zero = || vec![vec![0.0; NUM_CLASSES]; i.players.len()];
    let mut l = Labels { delta: zero(), checkdown: zero(), weight: zero() };
    for (p, po) in o.players.iter().enumerate() {
        let (ev, down) = (arrays::to_f32s(&po.ev)?, arrays::to_f32s(&po.checkdown)?);
        for (k, &c) in order.iter().enumerate().filter(|(_, &c)| w[p][c] > 0.0) {
            let (class, x) = (t.class[c] as usize, w[p][c] as f64);
            l.weight[p][class] += x;
            l.delta[p][class] += x * (ev[k] as f64 - down[k] as f64) / i.pot_bb;
            l.checkdown[p][class] += x * down[k] as f64 / i.pot_bb;
        }
        for c in (0..NUM_CLASSES).filter(|&c| l.weight[p][c] > 0.0) {
            l.delta[p][c] /= l.weight[p][c];
            l.checkdown[p][c] /= l.weight[p][c];
        }
    }
    Ok(l)
}

/// The tournament net's features of a 2-way spot under any prizes, from the payoffs alone.
pub fn tour_features(i: &Inputs) -> Result<[[f64; 4]; 2], String> {
    let value = pays::value_of_stack(i)?;
    let b = i.behind();
    Ok(tournament_features(i.pot_bb, [b[0], b[1]], |p, s| value(p, s)))
}

/// One record as a trainer's line.
pub fn trainer_line(r: &Record) -> Result<Value, String> {
    let (i, o) = (&r.inputs, r.outputs.as_ref().ok_or("a failed solve has no labels")?);
    let (l, ranges) = (class_labels(r)?, class_ranges(i)?);
    let s = &o.solved_with;
    let mut line = json!({
        "n": r.n, "mix": r.mix, "net": r.tags.net, "pot_players": i.players.len(), "payoff": i.payoff.kind, "start": i.street(), "flop": i.board,
        "pot": i.pot_bb, "spr": i.eff_stack_bb() / i.pot_bb, "delta": l.delta, "weight": l.weight, "checkdown": l.checkdown,
        "exploitability_pct": o.exploitability_pct, "iterations": o.iterations, "seconds": o.seconds,
        "label_version": {"version": r.label_version, "engine_commit": r.code.git, "solver": r.code.solver, "rounding": s.rounding, "averaging": s.averaging,
                          "target_pct": i.solver.target_pct, "max_iterations": i.solver.max_iterations.max(i.solver.retry_max_iterations), "tree": i.tree.menu},
    });
    if let Some(r) = &i.rake {
        line["rake"] = json!(r);
    }
    if i.bunching.method != "none" {
        line["bunching"] = json!(i.bunching.method);
    }
    if i.players.len() != 2 {
        line["ranges"] = json!(ranges);
        line["behind"] = json!(i.behind());
        line["kind"] = json!(r.tags.source);
        return Ok(line);
    }
    (line["oop"], line["ip"]) = (json!(ranges[0]), json!(ranges[1]));
    let b = [i.players[0].behind_bb, i.players[1].behind_bb];
    if let Some(t) = pays::flop_icm(i)? {
        let kind = i.draw.as_ref().and_then(|d| d.provenance["tournament_kind"].as_str()).unwrap_or("tournament").to_string();
        line["icm"] = json!({"features": icm_features(i.pot_bb, b, &t.others, &t.payouts), "kind": kind, "behind": b, "others": t.others, "payouts": t.payouts});
    } else if i.payoff.kind != "chip" {
        line["tour"] = json!({"features": tour_features(i)?, "model": i.payoff.kind, "equity": i.payoff.model, "behind": b});
    }
    Ok(line)
}
