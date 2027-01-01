//! How good a solve with three and more players is (`theta_runtime::quality`), from each player's gain.

use theta_runtime::gains::max64;
use theta_runtime::quality::{pct, Do, Gain, Measured, NotGood, Of, Quality, ToDo, What, GOOD_GAIN_PCT};

/// `pot`: what it is worth in the unit of the gains; `target`: what the solve was to reach, % of the pot (None: under a tournament model it has none).
pub fn of_hand(gains: &[f64], pot: f64, iterations: u64, target: Option<f64>) -> Quality {
    // (A gain just below 0 is rounding; a NaN stays one.)
    let largest = 100.0 * gains.iter().copied().fold(0.0, max64) / pot;
    let target = target.filter(|t| *t > 0.0);
    let missed = target.filter(|t| largest > *t).map(|t| NotGood::new(What::Stopped, format!("it was to get to {}, and ended before", pct(t))));
    Quality::of(Measured {
        gain: (iterations > 0).then(|| Gain { target_pct: target, ..Gain::counted(Of::Hand, largest) }),
        pot_value: Some(pot),
        not_good: missed.into_iter().chain((iterations == 0).then(NotGood::not_solved)).collect(),
        to_do: Some(ToDo { what: Do::SolveOn, text: format!("Solve on to {} of the pot", pct(GOOD_GAIN_PCT)), accuracy: Some(GOOD_GAIN_PCT), iterations: None }),
        ..Measured::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::quality::Verdict;

    #[test]
    fn the_worst_player_counts() {
        let of = |gains: &[f64]| of_hand(gains, 20.0, 10, Some(0.3)).verdict;
        assert_eq!([&[0.01, 0.0, 0.05][..], &[0.0, 0.3, 0.0], &[0.0, 0.0, 3.0], &[0.0, f64::NAN, 0.0]].map(of), [Verdict::Good, Verdict::Rough, Verdict::NotConverged, Verdict::NotMeasured]);
        assert_eq!(of_hand(&[0.0; 3], 20.0, 0, None).verdict, Verdict::NotMeasured, "nothing was solved");
    }
}
