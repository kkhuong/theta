//! Hands the solver never updated at a decision, in the answers: `unsolved` of a decision, and its line in the text.
//!
//! Which hands those are says the engine (`theta_preflop::mc::Decision::shown`: no number, null in JSON). The averages of
//! a decision leave them out; how much of the range they are stands here. HRC mode has none: HRC shows every action equally often.

use super::*;
use theta_preflop::mc::McSolver;

/// The part of a decision's range that has no strategy.
pub(super) struct Unsolved {
    /// Of the player's range at the decision.
    share: f64,
    /// The hands as a range; None: per bucket of a card abstraction.
    hands: Option<String>,
}

impl Unsolved {
    /// Of a decision by hand class with the strategies `shown`; `reach`: the weight each class arrives with.
    pub(super) fn of_classes(shown: &[Vec<f64>], reach: impl FnOnce() -> Vec<f64>) -> Option<Unsolved> {
        let missing: Vec<f64> = shown.iter().map(|row| f64::from(row[0].is_nan())).collect();
        if missing.iter().all(|&m| m == 0.0) {
            return None;
        }
        let reach = reach();
        let hands = std::array::from_fn(|c| missing[c] as f32);
        Some(Unsolved { share: share(&missing, |c| reach[c] * class_weight(c) as f64), hands: Some(format_range(&hands)) })
    }

    /// Of a decision by bucket: every bucket counts the same.
    pub(super) fn of_buckets(shown: &[Vec<f64>]) -> Option<Unsolved> {
        let missing: Vec<f64> = shown.iter().map(|row| f64::from(row[0].is_nan())).collect();
        missing.iter().any(|&m| m > 0.0).then(|| Unsolved { share: share(&missing, |_| 1.0), hands: None })
    }

    /// Of a decision by combo; `missing`: 1 for a combo without a strategy.
    pub(super) fn of_combos(missing: &[f64], reach: &[f64]) -> Option<Unsolved> {
        let here: Vec<f64> = missing.iter().zip(reach).map(|(&m, &r)| if r > 0.0 { m } else { 0.0 }).collect();
        here.iter().any(|&m| m > 0.0).then(|| Unsolved { share: share(&here, |c| reach[c]), hands: Some(theta_preflop::range::format_combo_range(&here, 3)) })
    }

    pub(super) fn say(this: Option<Unsolved>, node: &mut Value, text: &mut String) {
        let Some(u) = this else { return };
        text.push_str(&format!("  not solved {:>3.1}% of the range  {}\n", u.share * 100.0, u.hands.as_deref().unwrap_or("(buckets no deal has reached)")));
        node["unsolved"] = json!({"share": u.share});
        if let Some(hands) = u.hands {
            node["unsolved"]["hands"] = json!(hands);
        }
    }
}

/// The share of `missing` (1 or 0 each) in the range; all of it where nothing of the range gets here.
fn share(missing: &[f64], weight: impl Fn(usize) -> f64) -> f64 {
    or_nothing(mean_of_the_solved(missing, weight))
}

/// The reach of the player to act at a decision by hand class, for [`Unsolved::of_classes`]: along the lines of a whole hand.
pub(super) fn reach_at(solver: &McSolver, lines: Option<&theta_preflop::rare::McLines>, index: usize) -> Vec<f64> {
    let actor = solver.nodes[index].decision().map_or(0, |d| d.actor);
    let mut reach = vec![1.0; NUM_CLASSES];
    for step in lines.and_then(|l| l.line(index)).into_iter().flatten().filter(|s| s.actor == actor) {
        reach.iter_mut().zip(&step.strategy).for_each(|(r, s)| *r *= s);
    }
    reach
}
