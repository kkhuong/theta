//! HRC's bubble factors (`ShowBubbleFactorsCommand.m418_a`, shown by the
//! "Bubble Factors" view and written into the JSON export's `equity.json`).
//!
//! For every ordered pair of players the hand is replayed without blinds:
//! the two move all-in, everybody else folds, and the first of the pair
//! either wins or loses. With `base` his equity before the hand,
//!
//! ```text
//! bubble_factor = (equity_base - equity_lose) / (equity_win - equity_base)
//! ```
//!
//! which is 1 in a chip-EV world and grows with what busting costs.

use crate::betting::{all_in_state, end_states_of, HandSetup};
use crate::nash::{EquityModel, Valuation};

/// HRC's message for a chip-EV hand.
pub const NOT_AVAILABLE: &str = "The bubble factor display is only available for hands calculated with a $EV equity model, \
chipEV calculations are not supported.";

/// The equity model HRC values the all-ins with: the hand's own for ICM
/// (with its bounties) and MTT ICM, and plain ICM with the same prizes and
/// bounties for a hand under Future Game Simulation.
pub fn model_for(model: &EquityModel) -> Result<EquityModel, String> {
    match model {
        EquityModel::ChipEv { .. } => Err(NOT_AVAILABLE.into()),
        EquityModel::Fgs { payouts, bounty, .. } => Ok(EquityModel::Icm { payouts: payouts.clone(), bounty: bounty.clone() }),
        other => Ok(other.clone()),
    }
}

/// `[i][j]`: the bubble factor of player `i` against player `j`; -1 on the
/// diagonal, as HRC has it. Seats are in action order.
///
/// A player who covers the other does not bust when he loses, and one
/// whose win gains him nothing gives a division by zero: the numbers are
/// HRC's, infinities and NaN included.
pub fn bubble_factors(setup: &HandSetup, model: &EquityModel) -> Result<Vec<Vec<f64>>, String> {
    let valuation = Valuation::new(model_for(model)?, setup)?;
    let n = setup.players();
    let base = valuation.start(setup)?;
    // The same stacks with no blinds or antes (`BasicHandContext` over an empty `BlindLevel`).
    let bare = HandSetup::new(setup.stacks.clone(), 0, 0, 0).with_compat(setup.compat);
    let mut out = vec![vec![-1.0; n]; n];
    for first in 0..n {
        for second in first + 1..n {
            let ends = end_states_of(&all_in_state(&bare, &[first, second]), None, &[]);
            // Outcome 1: the lower seat wins; outcome 2: the higher seat wins.
            let lower_wins = valuation.end(setup, &ends[1])?;
            let higher_wins = valuation.end(setup, &ends[2])?;
            out[first][second] = (base[first] - higher_wins[first]) / (lower_wins[first] - base[first]);
            out[second][first] = (base[second] - lower_wins[second]) / (higher_wins[second] - base[second]);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_stacks_on_the_bubble() {
        let setup = HandSetup::new(vec![100_000, 100_000, 100_000], 10_000, 5_000, 0).with_compat(crate::betting::Compat::Hrc);
        let model = EquityModel::Icm { payouts: vec![50.0, 30.0, 20.0], bounty: None };
        let f = bubble_factors(&setup, &model).unwrap();
        // Losing costs 33.33 - 20, winning gains 43.33 - 33.33 (two stacks of 2:1 share 50 + 30).
        for i in 0..3 {
            for j in 0..3 {
                if i == j {
                    assert_eq!(f[i][j], -1.0);
                } else {
                    assert!((f[i][j] - (100.0 / 3.0 - 20.0) / (130.0 / 3.0 - 100.0 / 3.0)).abs() < 1e-9, "{}", f[i][j]);
                }
            }
        }
        assert_eq!(bubble_factors(&setup, &EquityModel::ChipEv { rake: None }).unwrap_err(), NOT_AVAILABLE);
    }
}
