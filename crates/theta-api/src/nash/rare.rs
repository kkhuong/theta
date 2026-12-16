//! Lines the solution never plays: every preflop decision of a `nash` result gets how often the
//! hand reaches it (`reached`), and a decision reached less than 0.1 % of the time is marked as not
//! a strategy (`not_a_strategy`, shown as `<0.1%`), with the action that led off the solution
//! (`led_off`) and how to study the line (`study`).
//!
//! The solver works on a spot in proportion to how often hands reach it, so the ranges behind an
//! action the solution almost never takes are not a strategy: two solves of the same game can
//! disagree completely there. To study such a line, give the seat that left the solution a player
//! model that takes the action, then solve again: the result is how to play against that player,
//! not the equilibrium of the original game. `study.hook` names that seat, action and decision for
//! the player-model flow (`player_model` in the GUI, stream W27), which picks it up from there.
//!
//! How often a decision is reached: the product over the players of the share of their hands that
//! take every action of theirs on the way (hand classes weighted by their combos; card removal
//! between the players is left out). The idea and the 0.1 % line come from GTOpen
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0, docs/using_gtopen.md); this is theta's own code.

use serde_json::{json, Value};
use std::collections::HashMap;
use theta_preflop::betting::format_path;
use theta_preflop::hands::{class_weight, NUM_CLASSES};

/// A decision reached less often than this is not a strategy.
pub(crate) const RARE: f64 = 0.001;

/// One step of a line: the decision, the action taken there, its actor and the action's
/// strategy per hand class.
struct Step {
    parent: usize,
    actor: usize,
    label: String,
    strategy: Vec<f64>,
}

/// "<0.1%" below [`RARE`], else the share with one decimal.
pub(crate) fn reached_text(p: f64) -> String {
    if p < RARE { "<0.1%".into() } else { format!("{:.1}%", p * 100.0) }
}

/// Fills `reached`, `reached_text` and (rare decisions) `not_a_strategy`, `led_off` and `study`.
fn mark_one(node: &mut Value, steps: &[Step], seats: &[String], players: usize, path_of: &dyn Fn(usize) -> String) {
    let mut reach = vec![vec![1.0f64; NUM_CLASSES]; players];
    let mass = |r: &[f64]| (0..NUM_CLASSES).map(|c| r[c] * class_weight(c) as f64).sum::<f64>() / 1326.0;
    let mut p = 1.0;
    let mut led: Option<Value> = None;
    for s in steps {
        let before = p;
        // The action's frequency among the hands that reach this decision.
        let m0 = mass(&reach[s.actor]);
        for c in 0..NUM_CLASSES {
            reach[s.actor][c] *= s.strategy[c];
        }
        let m1 = mass(&reach[s.actor]);
        p = reach.iter().map(|r| mass(r)).product();
        if led.is_none() && before >= RARE && p < RARE {
            led = Some(json!({
                "seat": seats[s.actor], "player": s.actor, "action": s.label, "at": path_of(s.parent),
                "frequency": if m0 > 0.0 { m1 / m0 } else { 0.0 },
            }));
        }
    }
    node["reached"] = json!(p);
    node["reached_text"] = json!(reached_text(p));
    if p < RARE {
        node["not_a_strategy"] = json!(true);
        if let Some(l) = led {
            let note = format!(
                "Reached {} of the time: the solution leaves this line when {} takes {} ({} of the hands that get there). \
                 The ranges here are not a strategy; two solves can disagree completely. To study this line, give {} a player \
                 model that takes {} at that decision, then solve again: the result is how to play against that player, not \
                 the equilibrium of this game.",
                reached_text(p),
                l["seat"].as_str().unwrap_or(""),
                l["action"].as_str().unwrap_or(""),
                reached_text(l["frequency"].as_f64().unwrap_or(0.0)),
                l["seat"].as_str().unwrap_or(""),
                l["action"].as_str().unwrap_or("")
            );
            node["study"] = json!({
                "note": note,
                "steps": [
                    format!("Open player models for {} (the seat that left the solution).", l["seat"].as_str().unwrap_or("")),
                    format!("Make the model take {} at {} (as often as you think the player does).", l["action"].as_str().unwrap_or(""), if l["at"] == "[]" { "the first decision".to_string() } else { l["at"].as_str().unwrap_or("").to_string() }),
                    "Solve again (RE-SOLVE): the other seats then answer that player.".to_string(),
                ],
                "hook": {"flow": "player_model", "seat": l["player"], "seat_name": l["seat"], "action": l["action"], "path": l["at"]},
            });
            node["led_off"] = l;
        }
    }
}

/// The decisions of the enumerated engine's result (`nodes`, by `path`).
pub(crate) fn mark_exact(solver: &theta_preflop::nash::Solver, nodes: &mut [Value], seats: &[String]) {
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for (i, n) in solver.nodes.iter().enumerate() {
        if n.decision().is_some() {
            by_path.insert(n.path_string(), i);
        }
    }
    let players = solver.setup.players();
    let path_of = |i: usize| solver.nodes[i].path_string();
    for node in nodes.iter_mut().filter(|n| n["type"] == "decision") {
        let Some(&at) = node["path"].as_str().and_then(|p| by_path.get(p)) else { continue };
        let mut steps = Vec::new();
        let mut i = at;
        while let Some((parent, k)) = solver.nodes[i].parent {
            let d = solver.nodes[parent].decision().expect("a parent decides");
            let edge = format_path(&solver.nodes[i].edge);
            steps.push(Step { parent, actor: d.actor, label: edge.trim_start_matches('[').trim_end_matches(']').to_string(), strategy: d.strategy[k].to_vec() });
            i = parent;
        }
        steps.reverse();
        mark_one(node, &steps, seats, players, &path_of);
    }
}

/// The preflop decisions of the Monte Carlo engine's result, when they are by hand class (a
/// whole hand; a postflop calculation has no preflop decision).
pub(crate) fn mark_mc(solver: &theta_preflop::mc::McSolver, nodes: &mut [Value], seats: &[String]) {
    use theta_preflop::mc::NodeKind as McNode;
    if solver.subtree().is_some() || !solver.buckets_are_classes(0) {
        return;
    }
    let parents = solver.parents();
    let mut by_path: HashMap<String, usize> = HashMap::new();
    for (i, n) in solver.nodes.iter().enumerate() {
        if matches!(&n.kind, McNode::Decision(d) if d.street == 0) {
            by_path.insert(n.path_string(), i);
        }
    }
    let players = solver.setup.players();
    let path_of = |i: usize| solver.nodes[i].path_string();
    for node in nodes.iter_mut().filter(|n| n["type"] == "decision") {
        let Some(&at) = node["path"].as_str().and_then(|p| by_path.get(p)) else { continue };
        let mut steps = Vec::new();
        let mut i = at;
        while let Some(parent) = parents[i] {
            let McNode::Decision(d) = &solver.nodes[parent].kind else { break };
            let Some(k) = d.children.iter().position(|&c| c == i) else { break };
            if d.buckets() != NUM_CLASSES {
                return;
            }
            let edge = format_path(&solver.nodes[i].edge);
            let strategy: Vec<f64> = (0..NUM_CLASSES).map(|c| d.average(c)[k]).collect();
            steps.push(Step { parent, actor: d.actor, label: edge.trim_start_matches('[').trim_end_matches(']').to_string(), strategy });
            i = parent;
        }
        steps.reverse();
        mark_one(node, &steps, seats, players, &path_of);
    }
}

/// One preflop decision of a saved hand read lazily (`load` with `lazy`): the same marks from
/// the file's strategies along the line.
pub(crate) fn mark_saved(save: &theta_save::Save, at: usize, node: &mut Value, seats: &[String], path_of: &dyn Fn(usize) -> String) {
    let Ok(line) = super::saved_line::line_to(save, at) else { return };
    let mut steps = Vec::new();
    for (parent, k) in line {
        let theta_save::Body::Decision { player, children, .. } = &save.nodes[parent].body else { return };
        let Ok(strategy) = super::saved_line::action_strategy(save, parent, k) else { return };
        if strategy.len() != NUM_CLASSES {
            return;
        }
        let Some(child) = children[k] else { return };
        let edge = format_path(&save.nodes[child].actions);
        steps.push(Step { parent, actor: usize::from(*player), label: edge.trim_start_matches('[').trim_end_matches(']').to_string(), strategy });
    }
    mark_one(node, &steps, seats, seats.len(), path_of);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_frequency_and_the_action_that_led_off() {
        // Two players: the first raises 1 % of the time (AA only is 6/1326 = 0.45 %, so use a
        // weight), the second then calls half of that range. 0.45 % x 50 % = 0.23 %: reached. A
        // further raise by the first player that AA takes 10 % of the time: 0.023 %: not a strategy.
        let only_aa = |w: f64| {
            let mut s = vec![0.0; NUM_CLASSES];
            s[theta_preflop::hands::class_index("AA").unwrap()] = w;
            s
        };
        let seats = vec!["SB".to_string(), "BB".to_string()];
        let steps = vec![
            Step { parent: 0, actor: 0, label: "R300".into(), strategy: only_aa(1.0) },
            Step { parent: 1, actor: 1, label: "R900".into(), strategy: vec![0.5; NUM_CLASSES] },
        ];
        let mut node = json!({"type": "decision"});
        mark_one(&mut node, &steps, &seats, 2, &|i| format!("[{i}]"));
        let p = node["reached"].as_f64().unwrap();
        assert!((p - 6.0 / 1326.0 * 0.5).abs() < 1e-12);
        assert_eq!(node["reached_text"], "0.2%");
        assert!(node.get("not_a_strategy").is_none());
        let mut deeper = steps;
        deeper.push(Step { parent: 2, actor: 0, label: "R2500".into(), strategy: only_aa(0.1) });
        let mut node = json!({"type": "decision"});
        mark_one(&mut node, &deeper, &seats, 2, &|i| format!("[{i}]"));
        assert_eq!(node["not_a_strategy"], true);
        assert_eq!(node["reached_text"], "<0.1%");
        assert_eq!(node["led_off"]["seat"], "SB");
        assert_eq!(node["led_off"]["action"], "R2500");
        assert_eq!(node["led_off"]["at"], "[2]");
        assert!((node["led_off"]["frequency"].as_f64().unwrap() - 0.1).abs() < 1e-12, "AA takes it 10 % of the time");
        assert_eq!(node["study"]["hook"]["flow"], "player_model");
        assert_eq!(node["study"]["hook"]["seat"], 0);
        assert!(node["study"]["note"].as_str().unwrap().contains("player model"));
        assert_eq!(reached_text(0.000999), "<0.1%");
        assert_eq!(reached_text(0.001), "0.1%");
    }
}
