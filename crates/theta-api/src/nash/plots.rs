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
//!
//! The computation is theta-study's (`theta_study::plots`, refactor phase 6); here the argument, its schema
//! and the decisions and actions it names.

use super::*;
use theta_study::plots::{hot_cold, range_vs_best_response, range_vs_hands, range_vs_players};

#[cfg(test)]
#[path = "plots_tests.rs"]
mod tests;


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
                .ok_or_else(|| super::amounts::not_found("no decision is reached by", label, decisions.iter().map(|&i| solver.nodes[i].path_string())))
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
