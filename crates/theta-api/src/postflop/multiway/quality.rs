//! How good a solve with three and more players is (`theta_runtime::quality`), from each player's gain.

use serde::Deserialize;
use serde_json::{json, Value};
use theta_study::rarespots::lines::reached_text;
use theta_runtime::gains::max64;
use theta_runtime::quality::{
    Gain, GainOf, Known, Limit, Measured, NotGood, Problem, Quality, ToDo,
};

/// A decision the hand comes to less often than this is not vouched for by the gain of the hand.
const SELDOM: f64 = 0.01;

/// What is said beside the hand's gain at a decision. (Of 2,817 decisions the hand comes to more often than [`SELDOM`], in hands that are good, 446 had a gain
/// of their own above 0.3 %, 5.7 % at worst.)
const OF_THE_HAND: &str = " (that is the whole hand's: of this decision alone nobody measured it)";

/// `pot`: what it is worth in the unit of the gains.
pub fn of_hand(gains: &[f64], pot: f64, iterations: u64) -> Quality {
    Quality::of(measured(gains, pot, iterations))
}

fn measured(gains: &[f64], pot: f64, iterations: u64) -> Measured {
    // (A gain just below 0 is rounding; a NaN stays one.)
    let largest = 100.0 * gains.iter().copied().fold(0.0, max64) / pot;
    let gain = if iterations == 0 {
        Known::NotMeasured(NotGood::NOT_SOLVED.into())
    } else {
        Known::Gain(Gain::new(GainOf::Hand, Limit::Multiway, largest))
    };
    Measured {
        pot_value: Some(pot),
        to_do: Some(ToDo::solve_on_to(Limit::Multiway.good())),
        ..gain.into()
    }
}

/// What a decision's entry says of its place; a card or the end of the hand has no `reached`.
#[derive(Deserialize)]
struct Entry {
    path: String,
    reached: Option<f64>,
}

/// Into the entries of decisions. The gain is the whole hand's: what can be won from one decision on is not measured with three players, and a decision the
/// hand hardly ever comes to can be far off while the hand is good.
pub fn put(nodes: &mut [Value], gains: &[f64], pot: f64, iterations: u64) {
    for node in nodes {
        let Ok(Entry {
            path,
            reached: Some(reached),
        }) = Entry::deserialize(&*node)
        else {
            continue;
        };
        let mut known = measured(gains, pot, iterations);
        if reached < SELDOM {
            let text = format!("the hand comes here {} of the time, and with three players nobody measures how well such a decision is solved", reached_text(reached));
            known.not_good.push(NotGood {
                line: Some(path),
                ..NotGood::new(Problem::Unknown, text)
            });
        }
        let mut quality = Quality::of(known);
        quality.text.push_str(OF_THE_HAND);
        node["quality"] = json!(quality);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::quality::Verdict;

    #[test]
    fn the_worst_player_counts() {
        let of = |gains: &[f64]| of_hand(gains, 20.0, 10).verdict;
        assert_eq!(
            [
                &[0.01, 0.0, 0.03][..],
                &[0.0, 0.3, 0.0],
                &[0.0, 0.0, 3.0],
                &[0.0, f64::NAN, 0.0]
            ]
            .map(of),
            [
                Verdict::Good,
                Verdict::Rough,
                Verdict::NotConverged,
                Verdict::NotMeasured
            ]
        );
        assert_eq!(
            of_hand(&[0.0; 3], 20.0, 0).verdict,
            Verdict::NotMeasured,
            "nothing was solved"
        );
    }
}
