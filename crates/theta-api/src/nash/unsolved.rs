//! Hands the solver never updated at a decision, in the answers: `unsolved` of a decision, and its line in the text.
//!
//! Which hands those are says the engine (`theta_preflop::mc::Decision::shown`: no number, null in JSON). The averages of
//! a decision leave them out; how much of the range they are stands here.

use super::*;
use theta_preflop::mc::{share_of, share_of_classes, without_strategy};

/// Why a hand has no strategy: `unsolved.why`, which the pages show.
const WHY: &str = "at most one deal has reached them here";

/// The part of a decision's range that has no strategy.
pub(super) struct Unsolved {
    /// Of the player's range at the decision.
    share: f64,
    /// The hands as a range; None: per bucket of a card abstraction.
    hands: Option<String>,
}

impl Unsolved {
    /// Of a decision by hand class with the strategies `shown`; `reach`: the weight each class arrives with.
    pub(super) fn of_classes(
        shown: &[Vec<f64>],
        reach: impl FnOnce() -> Vec<f64>,
    ) -> Option<Unsolved> {
        let missing = without_strategy(shown);
        if missing.iter().all(|&m| m == 0.0) {
            return None;
        }
        let hands = std::array::from_fn(|c| missing[c] as f32);
        Some(Unsolved {
            share: share_of_classes(&missing, &reach()),
            hands: Some(format_range(&hands)),
        })
    }

    /// Of a decision by bucket: every bucket counts the same.
    pub(super) fn of_buckets(shown: &[Vec<f64>]) -> Option<Unsolved> {
        let missing = without_strategy(shown);
        missing.iter().any(|&m| m > 0.0).then(|| Unsolved {
            share: share_of(&missing, |_| 1.0),
            hands: None,
        })
    }

    /// Of a decision by combo; `missing`: 1 for a combo without a strategy.
    pub(super) fn of_combos(missing: &[f64], reach: &[f64]) -> Option<Unsolved> {
        let here: Vec<f64> = missing
            .iter()
            .zip(reach)
            .map(|(&m, &r)| if r > 0.0 { m } else { 0.0 })
            .collect();
        here.iter().any(|&m| m > 0.0).then(|| Unsolved {
            share: share_of(&here, |c| reach[c]),
            hands: Some(theta_preflop::range::format_combo_range(&here, 3)),
        })
    }

    pub(super) fn say(this: Option<Unsolved>, node: &mut Value, text: &mut String) {
        let Some(u) = this else { return };
        text.push_str(&format!(
            "  not solved {:>3.1}% of the range  {}\n",
            u.share * 100.0,
            u.hands.as_deref().unwrap_or("(buckets)")
        ));
        node["unsolved"] = json!({"share": u.share, "why": WHY});
        if let Some(hands) = u.hands {
            node["unsolved"]["hands"] = json!(hands);
        }
    }
}
