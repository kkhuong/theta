//! How good a play was, judged against a solve: what the features that judge a play share (Play, Practice, the hand review).
//! They may not use each other, so it is a crate of its own below them; it knows no solver, only numbers.
//!
//! [`grade`] is the EV loss of the action taken: give the EV of every action for the hand held
//! (any units, from theta's solve at that node) and theta's frequency of each for that hand.
//!
//! [`verdict`] is the one rule (the owner, 2027-01-02). The quiz judges by it; Play, Practice and the hand review still by [`grade`], which goes when
//! they have moved over.
//!
//! - `ev_loss`: EV of the best action minus EV of the action taken (>= 0).
//! - `counted_loss`: what a review counts as a mistake. An action theta itself plays at least
//!   `MIX_THRESHOLD` of the time with that hand is part of its equilibrium mix: its small EV
//!   gap to the best action is solver noise (in an exact equilibrium mixed actions have equal
//!   EV), so it counts 0. Otherwise the full `ev_loss`. A player who always plays theta's most
//!   frequent action therefore loses exactly 0.

pub mod verdict;

use serde::Serialize;

/// theta's frequency from which an action counts as part of its mix.
pub const MIX_THRESHOLD: f64 = 0.10;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Graded {
    /// Index of the highest-EV action.
    pub best: usize,
    pub ev_loss: f64,
    pub counted_loss: f64,
    /// "best", "in mix", "small mistake" (counted loss under `small`), "mistake".
    pub verdict: &'static str,
}

/// Grade `chosen` given each action's EV and theta's frequencies (same order). Actions with a
/// non-finite EV (not reachable) are ignored for the best. `small` is the loss under which a
/// mistake is called small (same units as `evs`).
pub fn grade(evs: &[f64], freqs: &[f64], chosen: usize, small: f64) -> Graded {
    let mut best = chosen;
    for (i, &e) in evs.iter().enumerate() {
        if e.is_finite() && (!evs[best].is_finite() || e > evs[best]) {
            best = i;
        }
    }
    let ev_loss = if evs[chosen].is_finite() && evs[best].is_finite() {
        (evs[best] - evs[chosen]).max(0.0)
    } else {
        0.0
    };
    let in_mix = freqs.get(chosen).copied().unwrap_or(0.0) >= MIX_THRESHOLD;
    let counted_loss = if in_mix { 0.0 } else { ev_loss };
    let verdict = if chosen == best || ev_loss == 0.0 {
        "best"
    } else if in_mix {
        "in mix"
    } else if counted_loss < small {
        "small mistake"
    } else {
        "mistake"
    };
    Graded {
        best,
        ev_loss,
        counted_loss,
        verdict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grading() {
        let g = grade(&[0.0, 1.0, 0.9], &[0.0, 0.6, 0.4], 2, 0.5);
        assert_eq!(g.best, 1);
        assert!((g.ev_loss - 0.1).abs() < 1e-12);
        assert_eq!(g.counted_loss, 0.0);
        assert_eq!(g.verdict, "in mix");
        let g = grade(&[0.0, 1.0, 0.9], &[0.0, 0.6, 0.4], 0, 0.5);
        assert_eq!(g.counted_loss, 1.0);
        assert_eq!(g.verdict, "mistake");
        // The most frequent action never counts.
        let g = grade(&[0.5, 0.49], &[0.3, 0.7], 1, 0.5);
        assert_eq!(g.counted_loss, 0.0);
    }
}
