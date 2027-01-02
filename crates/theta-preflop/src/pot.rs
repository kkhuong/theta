//! What the pot of a decision before the flop is worth to the player to act: what the quiz, the nodelocks and a solve's accuracy hold a loss against.
//! (After the flop: theta-study's `spots::icm::Payoffs::pot_swing`; both by [`pot_swing`].)

use crate::betting::{BettingState, EndState, HandSetup};
use crate::grain::Grain;
use crate::nash::{EquityModel, Valuation};
pub use theta_payout::pot::{pot_swing, PotScale, PotScales};
use theta_runtime::error::Error;

/// How a hand's pots are valued.
#[derive(Clone)]
pub enum Pots {
    /// The pot is its chips.
    Chips,
    Payoffs(Box<Valuation>),
}

impl Pots {
    /// A model that plays the hands to come is taken as the ICM it is built on: what a pot is worth then costs no solve for every decision.
    pub fn of(model: &EquityModel, setup: &HandSetup) -> Result<Pots, Error> {
        let model = match model {
            EquityModel::ChipEv { .. } => return Ok(Pots::Chips),
            EquityModel::Fgs {
                payouts, bounty, ..
            } => EquityModel::Icm {
                payouts: payouts.clone(),
                bounty: bounty.clone(),
            },
            EquityModel::Continuation { payouts, .. } => EquityModel::Icm {
                payouts: payouts.clone(),
                bounty: None,
            },
            other => other.clone(),
        };
        Ok(Pots::Payoffs(Box::new(Valuation::new(model, setup)?)))
    }

    /// What the pot of each of these decisions (who acts, and the table there) is worth to him, in the engine's unit. None: nothing
    /// ([`pot_swing`]), or an end that cannot be valued.
    pub fn swings(
        &self,
        setup: &HandSetup,
        decisions: &[(usize, &BettingState)],
    ) -> Vec<Option<f64>> {
        let Pots::Payoffs(valuation) = self else {
            let chips = |table: &BettingState| Grain::ONE.chips(table.pot());
            return decisions
                .iter()
                .map(|(_, table)| Some(chips(table)))
                .collect();
        };
        let winners = |table: &BettingState| -> Vec<usize> {
            (0..table.stacks.len())
                .filter(|&seat| !table.is_folded(seat))
                .collect()
        };
        // (All ends together: a big field is valued many tables at a time.)
        let ends: Vec<EndState> = decisions
            .iter()
            .flat_map(|(_, table)| {
                winners(table)
                    .into_iter()
                    .map(|winner| pot_won_by(table, winner))
            })
            .collect();
        let mut valued = valuation.end_many(setup, &ends).into_iter();
        decisions
            .iter()
            .map(|(player, table)| {
                let winners = winners(table);
                let ended: Vec<_> = valued.by_ref().take(winners.len()).collect();
                let won_by = winners
                    .into_iter()
                    .zip(ended)
                    .map(|(winner, equities)| Some((winner, equities.ok()?)));
                pot_swing(*player, &won_by.collect::<Option<Vec<_>>>()?)
            })
            .collect()
    }
}

/// The end of the hand where `winner` takes the pot of `table` and no more chips go in.
fn pot_won_by(table: &BettingState, winner: usize) -> EndState {
    let mut stacks = table.stacks.clone();
    stacks[winner] += table.pot();
    let busted_by = stacks
        .iter()
        .map(|&stack| (stack <= 0).then(|| vec![winner]))
        .collect();
    EndState {
        stacks,
        split: false,
        busted_by,
        contestants: 1,
    }
}
