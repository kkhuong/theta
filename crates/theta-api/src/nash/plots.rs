//! HRC's node plots of a hand of the enumerated engine, as data (`plots`):
//!
//! * `hot_cold` — "Hot/Cold Equity Distribution" (`HandClassDistributionView`):
//!   for each player still in the pot after an action, the all-in equity of
//!   each hand of his range against the ranges of the others, from the best
//!   hand down;
//! * `range_vs_hands` — "Range vs Hand Equities" (`HandEquitiesPlot`): an action's range
//!   is rebuilt from nothing, best hand first, and after each hand the EV of
//!   chosen hands in another action is read.
//!
//! * `range_vs_players` — "Range vs Player Equities" (`PlayerEquitiesPlot`): every player's
//!   equity as the hands of an action's range are added, best first.
//!
//! * `range_vs_best_response` — "Range vs Best Response" (`BestResponsePlot`): as the
//!   range is rebuilt, the EV of its player and of a responding player with
//!   the response as it is and with the best one, and the width of that.
//!
//! The plots work on the solved tree itself, as in HRC: `range_vs_hands`
//! sets the decision's strategy hand by hand and puts it back at the end.

use super::*;
use theta_preflop::hands::{class_index, class_name};

#[cfg(test)]
#[path = "plots_tests.rs"]
mod tests;

use theta_preflop::range::fraction;

#[derive(Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum PlotArgs {
    HotCold {
        node: Selector,
        action: Selector,
    },
    RangeVsPlayers {
        node: Selector,
        action: Selector,
    },
    RangeVsBestResponse {
        node: Selector,
        action: Selector,
        response_node: Selector,
        response_action: Selector,
    },
    RangeVsHands {
        node: Selector,
        action: Selector,
        equity_node: Selector,
        equity_action: Selector,
        hands: Vec<String>,
    },
}

pub(crate) fn plots_schema() -> Value {
    let node = json!({"type": ["integer", "string"], "description": "The decision: its position among the decisions (0 = first) or its path."});
    let action = json!({"type": ["integer", "string"], "description": "The action: its index or its label."});
    json!({
        "type": "array", "default": [],
        "description": "Enumerated engine: HRC's node plots as data, computed after everything else and returned as \"plots\", \
                        one entry per plot with \"series\" of [x, y] points.",
        "items": {"oneOf": [
            {
                "type": "object", "additionalProperties": false, "required": ["type", "node", "action"],
                "description": "HRC's \"Hot/Cold Equity Distribution\" of the spot after an action (two or more players in \
                                the pot): per player a series over his range, x the share of the range from the best hand \
                                down, y the preflop all-in equity of the hand against the ranges of the first two other players.",
                "properties": {"type": {"const": "hot_cold"}, "node": node.clone(), "action": action.clone()}
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type", "node", "action"],
                "description": "HRC's \"Range vs Player Equities\": per player a series of 170 points, x the share of the \
                                hands that get to the action (in order of their EV, best first) and y the player's equity \
                                with only those hands taking the action, relative to the decision as it is played (in the \
                                display unit). Not for the first action of a decision.",
                "properties": {"type": {"const": "range_vs_players"}, "node": node.clone(), "action": action.clone()}
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type", "node", "action", "response_node", "response_action"],
                "description": "HRC's \"Range vs Best Response\": the range of node/action is rebuilt from nothing, best hand \
                                first; x is the share of all hands the action is then taken with. Five series: the EV of the \
                                range's player and of the responding player (the actor of response_node) with the response \
                                as it is played, the same two with the best response (best_response true), each relative \
                                to the hand as it is solved and in the display unit, and (axis \"range\") the share of hands \
                                in the best response range of response_action. The responding decision is the range's own, \
                                above it or below it. Neither action may be the first of its decision.",
                "properties": {"type": {"const": "range_vs_best_response"}, "node": node.clone(), "action": action.clone(),
                               "response_node": node.clone(), "response_action": action.clone()}
            },
            {
                "type": "object", "additionalProperties": false, "required": ["type", "node", "action", "equity_node", "equity_action", "hands"],
                "description": "HRC's \"Range vs Hand Equities\": the range of node/action is rebuilt from nothing, the hands \
                                with the highest EV first; after each hand, x is the share of all hands the action is then \
                                taken with and y the EV of each of the given hands at equity_node/equity_action against that \
                                decision's first action (in the display unit). Neither action may be the first of its decision.",
                "properties": {
                    "type": {"const": "range_vs_hands"}, "node": node.clone(), "action": action.clone(),
                    "equity_node": node.clone(), "equity_action": action.clone(),
                    "hands": {"type": "array", "items": {"type": "string"}, "maxItems": 20, "description": "Hand classes, like \"AKs\"; HRC allows 20."}
                }
            }
        ]}
    })
}

fn decision_of(solver: &Solver, selector: &Selector) -> Result<usize, String> {
    let decisions: Vec<usize> = (0..solver.nodes.len()).filter(|&i| solver.nodes[i].decision().is_some()).collect();
    match selector {
        Selector::Index(i) => decisions.get(*i).copied().ok_or_else(|| format!("there are only {} decisions", decisions.len())),
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            decisions
                .iter()
                .copied()
                .find(|&i| strip(&solver.nodes[i].path_string()).replace(' ', "") == wanted)
                .ok_or_else(|| format!("no decision is reached by \"{label}\""))
        }
    }
}

fn action_of(solver: &Solver, node: usize, selector: &Selector) -> Result<usize, String> {
    let children = &solver.nodes[node].decision().unwrap().children;
    let action = match selector {
        Selector::Index(i) => *i,
        Selector::Label(label) => {
            let wanted = strip(label).replace(' ', "");
            children
                .iter()
                .position(|&c| strip(&format_path(&solver.nodes[c].edge)).replace(' ', "") == wanted)
                .ok_or_else(|| format!("the decision has no action \"{label}\""))?
        }
    };
    if action >= children.len() {
        return Err(format!("the decision has {} actions", children.len()));
    }
    Ok(action)
}

/// `Double.compare(b, a)`: from the highest down, not-a-number first.
fn descending(a: f64, b: f64) -> std::cmp::Ordering {
    let bits = |x: f64| if x.is_nan() { 0x7ff8_0000_0000_0000u64 as i64 } else { x.to_bits() as i64 };
    if b < a {
        std::cmp::Ordering::Less
    } else if b > a {
        std::cmp::Ordering::Greater
    } else {
        bits(b).cmp(&bits(a))
    }
}

/// The range a player is in a spot with (`HandClassDistributionView.m402_a`):
/// what he took his last action with, counting his reach; every hand if he
/// has not acted.
fn range_at(solver: &Solver, mut node: usize, player: usize) -> [f32; NUM_CLASSES] {
    while let Some((parent, child)) = solver.nodes[node].parent {
        let d = solver.nodes[parent].decision().expect("a parent is a decision");
        if d.actor == player {
            let reach = solver.reach_classes(parent, player);
            let mut range = [0f32; NUM_CLASSES];
            for h in 0..NUM_CLASSES {
                range[h] = (reach[h] * d.strategy[child][h]) as f32;
            }
            return range;
        }
        node = parent;
    }
    [1.0; NUM_CLASSES]
}

fn hot_cold(solver: &Solver, node: usize, action: usize, seats: &[String]) -> Result<Value, String> {
    let child = solver.nodes[node].decision().unwrap().children[action];
    let players = solver.nodes[child].players.clone();
    if players.len() <= 1 {
        return Err("This plot is only available for spots with two or more active players.".into());
    }
    let ranges: Vec<[f32; NUM_CLASSES]> = players.iter().map(|&p| range_at(solver, child, p)).collect();
    let mut series = Vec::new();
    for (i, &player) in players.iter().enumerate() {
        let mut others = (0..players.len()).filter(|&j| j != i);
        let first = &ranges[others.next().expect("two players")];
        let second = others.next().map(|j| &ranges[j]);
        let mut hands: Vec<(f64, f64)> = Vec::new();
        for h in 0..NUM_CLASSES {
            if f64::from(ranges[i][h]) > 0.0 {
                if let Some(equity) = theta_preflop::rangetools::class_equity(h, first, second)? {
                    hands.push((equity, f64::from(class_weight(h) / 1326.0f32)));
                }
            }
        }
        hands.sort_by(|a, b| descending(a.0, b.0));
        let total: f64 = hands.iter().map(|h| h.1).sum();
        let mut points = Vec::with_capacity(hands.len() + 1);
        if let Some(best) = hands.first() {
            points.push(json!([0.0, best.0]));
            let mut x = 0.0;
            for hand in &hands {
                x += hand.1 / total;
                points.push(json!([x, hand.0]));
            }
        }
        series.push(json!({"player": player, "seat": seats[player], "range": fraction(&ranges[i]), "points": points}));
    }
    Ok(json!({"type": "hot_cold", "x_title": "Range", "y_title": "Hot/Cold Equity [%]", "series": series}))
}

/// The EV of each hand class in an action against the decision's first, in
/// single precision (`NashActionRange.m221_a`).
fn action_ev(solver: &Solver, node: usize, action: usize) -> Result<Vec<f32>, String> {
    let evs = solver.action_evs(node)?;
    Ok((0..NUM_CLASSES).map(|h| (evs[action][h] - evs[0][h]) as f32).collect())
}

#[allow(clippy::too_many_arguments)]
fn range_vs_hands(
    solver: &mut Solver,
    node: usize,
    action: usize,
    equity_node: usize,
    equity_action: usize,
    hands: &[String],
    factor: f64,
) -> Result<Value, String> {
    if action == 0 || equity_action == 0 {
        return Err("range_vs_hands: the first action of a decision has no EVs (HRC fails on it too)".into());
    }
    if hands.len() > 20 {
        return Err("range_vs_hands: at most 20 hands".into());
    }
    let classes: Vec<usize> =
        hands.iter().map(|h| class_index(h.trim()).ok_or_else(|| format!("\"{h}\" is not a hand class"))).collect::<Result<_, _>>()?;
    // `C_do`: by EV from the highest down.
    let ev = action_ev(solver, node, action)?;
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| descending(f64::from(ev[a]), f64::from(ev[b])));
    let d = solver.nodes[node].decision().unwrap();
    let actor = d.actor;
    let actions = d.children.len();
    let saved: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|h| (0..actions).map(|a| d.strategy[a][h]).collect()).collect();
    let mut only = vec![0.0; actions];
    only[0] = 1.0;
    for h in 0..NUM_CLASSES {
        solver.set_class_strategy(node, h, &only)?;
    }
    only[0] = 0.0;
    only[action] = 1.0;
    let mut series: Vec<Vec<Value>> = vec![Vec::with_capacity(NUM_CLASSES); classes.len()];
    let mut failure = None;
    for &h in &order {
        solver.set_class_strategy(node, h, &only)?;
        // `NodeActionRange.m341_a`: the share of all hands the action is taken with.
        let reach = solver.reach_classes(node, actor);
        let d = solver.nodes[node].decision().unwrap();
        let mut played = [0f32; NUM_CLASSES];
        for c in 0..NUM_CLASSES {
            played[c] = (reach[c] * d.strategy[action][c]) as f32;
        }
        let x = f64::from(fraction(&played));
        match action_ev(solver, equity_node, equity_action) {
            Ok(values) => {
                for (points, &class) in series.iter_mut().zip(&classes) {
                    points.push(json!([x, f64::from(values[class]) * factor]));
                }
            }
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    for (h, strategy) in saved.iter().enumerate() {
        solver.set_class_strategy(node, h, strategy)?;
    }
    if let Some(error) = failure {
        return Err(error);
    }
    let series: Vec<Value> =
        classes.iter().zip(series).map(|(&class, points)| json!({"hand": class_name(class), "points": points})).collect();
    Ok(json!({"type": "range_vs_hands", "order": order.iter().map(|&h| class_name(h)).collect::<Vec<_>>(), "series": series}))
}

/// `PlayerEquitiesPlot.m400_b`.
fn range_vs_players(solver: &Solver, node: usize, action: usize, seats: &[String], factor: f64) -> Result<Value, String> {
    if action == 0 {
        return Err("range_vs_players: the first action of a decision has no EVs (HRC fails on it too)".into());
    }
    let d = solver.nodes[node].decision().unwrap();
    let (actor, child, first) = (d.actor, d.children[action], d.children[0]);
    let reach = solver.reach_classes(node, actor);
    // How often each hand of the player gets to the action's node.
    let mut weight = solver.hand_evs_of(child, actor, actor)?.1;
    for h in 0..NUM_CLASSES {
        weight[h] *= reach[h];
    }
    let mut total = 0.0;
    for w in &weight {
        total += w;
    }
    let ev = action_ev(solver, node, action)?;
    let played: Vec<f32> = (0..NUM_CLASSES).map(|h| (reach[h] * d.strategy[action][h]) as f32).collect();
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| descending(f64::from(ev[a]), f64::from(ev[b])));
    let mut series = Vec::new();
    for player in 0..solver.setup.players() {
        let here = solver.node_ev(node, player)?;
        let folding = solver.node_ev(first, player)?;
        let base = folding - here;
        let mut values = solver.hand_evs_of(child, player, actor)?.0;
        let mut points = Vec::with_capacity(NUM_CLASSES + 1);
        points.push(json!([0.0, base * factor]));
        let mut sum = 0.0;
        for h in 0..NUM_CLASSES {
            values[h] -= folding;
            sum -= values[h] * f64::from(played[h]) * weight[h] / total;
        }
        let start = sum;
        let mut x = 0.0;
        for &h in &order {
            x += weight[h] / total;
            sum += weight[h] / total * values[h];
            points.push(json!([x, (sum - start + base) * factor]));
        }
        series.push(json!({"player": player, "seat": seats[player], "points": points}));
    }
    Ok(json!({"type": "range_vs_players", "order": order.iter().map(|&h| class_name(h)).collect::<Vec<_>>(), "series": series}))
}

/// `HandEvs.m2453_a(reach).m2452_a().a_double`: the EV over the hands, each
/// weighted by its weight times the reach.
fn weighted(evs: &(Vec<f64>, Vec<f64>), reach: &[f64]) -> f64 {
    let (mut sum, mut total) = (0.0, 0.0);
    for h in 0..NUM_CLASSES {
        let weight = evs.1[h] * reach[h];
        if weight > 0.0 {
            sum += weight * evs.0[h];
            total += weight;
        }
    }
    if total == 0.0 {
        f64::NAN
    } else {
        sum / total
    }
}

/// `BestResponsePlot.m399_a`. Series: the EV of the range's player and of the responding
/// player against the response as it is played, the same two against the
/// best response, and the width of the best response range.
fn range_vs_best_response(
    solver: &mut Solver,
    node: usize,
    action: usize,
    response: usize,
    response_action: usize,
    seats: &[String],
    factor: f64,
) -> Result<Value, String> {
    if action == 0 || response_action == 0 {
        return Err("range_vs_best_response: the first action of a decision has no EVs (HRC fails on it too)".into());
    }
    let actor = solver.nodes[node].decision().unwrap().actor;
    let responder = solver.nodes[response].decision().unwrap().actor;
    // Whether the responding decision is the range's own or above it.
    let mut above = false;
    let mut at = node;
    loop {
        if at == response {
            above = true;
            break;
        }
        match solver.nodes[at].parent {
            Some((parent, _)) => at = parent,
            None => break,
        }
    }
    let actions = solver.nodes[node].decision().unwrap().children.len();
    let response_actions = solver.nodes[response].decision().unwrap().children.len();
    let locks: Vec<bool> = (0..response_actions).map(|a| solver.is_locked(response, a)).collect();
    for a in 0..response_actions {
        solver.set_locked(response, a, false)?;
    }
    let d = solver.nodes[node].decision().unwrap();
    let saved: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|h| (0..actions).map(|a| d.strategy[a][h]).collect()).collect();
    let mut changed = false;
    let mut series: Vec<Vec<Value>> = vec![Vec::with_capacity(NUM_CLASSES); 5];
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    let mut work = |solver: &mut Solver, changed: &mut bool| -> Result<(), String> {
        let ev = action_ev(solver, node, action)?;
        order.sort_by(|&a, &b| descending(f64::from(ev[a]), f64::from(ev[b])));
        let players = [actor, responder];
        let mut start = [0.0; 2];
        for (slot, &player) in start.iter_mut().zip(&players) {
            *slot = if above {
                weighted(&solver.hand_evs_of(response, player, responder)?, &solver.reach_classes(response, responder))
            } else {
                weighted(&solver.hand_evs_of(node, player, actor)?, &solver.reach_classes(node, actor))
            };
        }
        *changed = true;
        let mut only = vec![0.0; actions];
        only[0] = 1.0;
        for h in 0..NUM_CLASSES {
            solver.set_class_strategy(node, h, &only)?;
        }
        only[0] = 0.0;
        only[action] = 1.0;
        for &h in &order {
            let before = solver.reach_classes(response, responder);
            solver.set_class_strategy(node, h, &only)?;
            let reach = solver.reach_classes(node, actor);
            let d = solver.nodes[node].decision().unwrap();
            let mut played = [0f32; NUM_CLASSES];
            for c in 0..NUM_CLASSES {
                played[c] = (reach[c] * d.strategy[action][c]) as f32;
            }
            let x = f64::from(fraction(&played));
            // The best response range: the hands whose EV in the responding action is not below the first action's.
            let values = action_ev(solver, response, response_action)?;
            let mut best = [0f32; NUM_CLASSES];
            for c in 0..NUM_CLASSES {
                if values[c] >= 0.0 {
                    best[c] = before[c] as f32;
                }
            }
            series[4].push(json!([x, f64::from(fraction(&best))]));
            let there = solver.reach_classes(response, responder);
            let ideal = [weighted(&solver.response_evs(response, actor)?, &there), weighted(&solver.response_evs(response, responder)?, &there)];
            let current = [
                weighted(&solver.hand_evs_of(response, actor, responder)?, &there),
                weighted(&solver.hand_evs_of(response, responder, responder)?, &there),
            ];
            if above {
                for k in 0..2 {
                    series[k].push(json!([x, (current[k] - start[k]) * factor]));
                    series[k + 2].push(json!([x, (ideal[k] - start[k]) * factor]));
                }
                continue;
            }
            let here = solver.reach_classes(node, actor);
            for (k, &player) in players.iter().enumerate() {
                let own = solver.hand_evs_of(node, player, actor)?;
                let gain = ideal[k] - current[k];
                let value = weighted(&own, &here);
                // `NashDecisionNode.m2324_a`: the weight of the responding decision, seen from the range's.
                let mut weight = solver.node_weight(response, player)?;
                let (mut up, mut index) = solver.nodes[response].parent.ok_or("the responding decision is the first of the hand")?;
                loop {
                    if index == 0 {
                        let children = solver.nodes[up].decision().unwrap().children.clone();
                        for &child in &children[1..] {
                            weight -= solver.node_weight(child, player)?;
                        }
                    }
                    if up == node {
                        break;
                    }
                    let (parent, i) = solver.nodes[up].parent.ok_or("the range's decision is not on the way to the responding decision (HRC fails here too)")?;
                    up = parent;
                    index = i;
                }
                let mut total = 0.0;
                for h in 0..NUM_CLASSES {
                    total += own.1[h] * here[h];
                }
                let share = weight / total;
                series[k].push(json!([x, (value - start[k]) * factor]));
                series[k + 2].push(json!([x, (value + gain * share - start[k]) * factor]));
            }
        }
        Ok(())
    };
    let result = work(solver, &mut changed);
    if changed {
        for (h, strategy) in saved.iter().enumerate() {
            solver.set_class_strategy(node, h, strategy)?;
        }
    }
    for (a, &locked) in locks.iter().enumerate() {
        solver.set_locked(response, a, locked)?;
    }
    result?;
    let labels = [
        (actor, false, "ev"), (responder, false, "ev"), (actor, true, "ev"), (responder, true, "ev"), (responder, true, "range"),
    ];
    let series: Vec<Value> = labels
        .iter()
        .zip(series)
        .map(|(&(player, best, axis), points)| json!({"player": player, "seat": seats[player], "best_response": best, "axis": axis, "points": points}))
        .collect();
    Ok(json!({"type": "range_vs_best_response", "order": order.iter().map(|&h| class_name(h)).collect::<Vec<_>>(), "series": series}))
}

/// Computes the plots, in order, on the solved hand.
pub(crate) fn run(plots: &[PlotArgs], solver: &mut Solver, seats: &[String], factor: f64) -> Result<Vec<Value>, String> {
    let mut out = Vec::with_capacity(plots.len());
    for plot in plots {
        let (node, action) = match plot {
            PlotArgs::HotCold { node, action }
            | PlotArgs::RangeVsPlayers { node, action }
            | PlotArgs::RangeVsBestResponse { node, action, .. }
            | PlotArgs::RangeVsHands { node, action, .. } => {
                let node = decision_of(solver, node)?;
                (node, action_of(solver, node, action)?)
            }
        };
        let mut value = match plot {
            PlotArgs::HotCold { .. } => hot_cold(solver, node, action, seats)?,
            PlotArgs::RangeVsPlayers { .. } => range_vs_players(solver, node, action, seats, factor)?,
            PlotArgs::RangeVsBestResponse { response_node, response_action, .. } => {
                let response = decision_of(solver, response_node)?;
                let response_action = action_of(solver, response, response_action)?;
                let mut value = range_vs_best_response(solver, node, action, response, response_action, seats, factor)?;
                value["response_node"] = json!(solver.nodes[response].path_string());
                value["response_action"] = json!(response_action);
                value
            }
            PlotArgs::RangeVsHands { equity_node, equity_action, hands, .. } => {
                let equity_node = decision_of(solver, equity_node)?;
                let equity_action = action_of(solver, equity_node, equity_action)?;
                let mut value = range_vs_hands(solver, node, action, equity_node, equity_action, hands, factor)?;
                value["equity_node"] = json!(solver.nodes[equity_node].path_string());
                value["equity_action"] = json!(equity_action);
                value
            }
        };
        value["node"] = json!(solver.nodes[node].path_string());
        value["action"] = json!(action);
        out.push(value);
    }
    Ok(out)
}
