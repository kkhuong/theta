//! Who folds to a bet that the solve hardly ever makes, when folds are set to a number: a nodelock to a frequency (`lock`), the exploit ladder
//! (`ladder`) and what the app shows of either, which it asks the server for.
//!
//! The EVs of the solve say who folds first wherever the bet is made. Where it hardly ever is, the few hands that bet are what the first
//! iterations left behind, and no range at all: ranked against them, QsQh folded on Jh9h7h5s4s and AhTc called. There the hands go by what
//! their call is worth, and this is different:
//!
//! - Only the bet faced counts, not what came before it, and not one that is nodelocked: somebody set that. Over two streets, a usual river bet after
//!   an action hardly ever taken: filling the whole line mended 3 of 31 nodelocks by 1.3 % of the pot at most, moved 5 by up to 3.2 %, and two
//!   solves agreed no better.
//! - The betting range is filled up to [`BETS_AT_LEAST`]: every hand bets more often, by as much as is missing. A bet made that often is met by
//!   the solve's own range, and nothing changes.
//! - Only the call is looked at. What a raise would be worth is settled only for the hands that raise.
//!
//! A nodelock of the call where the player could also raise keeps the EVs of the solve, and their fault: no way tried was better in every
//! respect (results/lock_folds_2027-01-01, "Open").

use super::action::{Action, Kind};
use super::Spot;
use theta_runtime::error::Error;

/// How often the other player is taken to bet at least, a share of the time (0.01: 1 % of the time).
///
/// Measured on 60 rivers and 12 turns, each solved twice, by DCFR and DCFR+ (results/lock_folds_2027-01-01). Wrong hands: those that fold give
/// away over 1 % of the pot against the cheapest as many. Apart: the two solves' EVs after the nodelock, over 1 % of the pot.
///
/// | Folds to           | Ranked by           | Nodelocks | Wrong hands | Worst, % of the pot | Apart | Worst, % of the pot |
/// |--------------------|---------------------|-----------|-------------|---------------------|-------|---------------------|
/// | the usual bet      | both ways the same  | 72        | 0           | 0.0                 | 0     | 0.5                 |
/// | a bet hardly made  | the solve's EVs     | 45        | 16          | 8.4                 | 15    | 9.9                 |
/// |                    | the call, filled up | 45        | 0           | 1.0                 | 3     | 1.5                 |
///
/// The solve's EVs took wrong hands only against bets made under 0.1 % of the time, and two solves were apart only under 0.3 %. Every hand
/// betting 1 % more often against any bet mends as much, but moved 7 of 72 nodelocks against the usual bet by over 1 % of the pot (13 % at
/// worst): it put hands that lose the same by a fold in another order.
const BETS_AT_LEAST: f32 = 0.01;

/// What the call is worth over the fold, per hand (1326) that faces a bet, in the payoff's units.
pub(super) struct CallValue {
    fold: usize,
    call: usize,
    actions: usize,
    /// NaN: not in the range, or it meets no hand.
    over_the_fold: Vec<f64>,
}

impl CallValue {
    /// At the decision `path` of `player`, whose actions are `actions`. None: he faces no bet there, or one that the solve makes often enough for its
    /// own EVs to say who folds.
    pub(super) fn at(
        spot: &Spot,
        path: &str,
        player: usize,
        actions: &[Action],
    ) -> Result<Option<CallValue>, Error> {
        let place = |kind: Kind| actions.iter().position(|a| a.action == kind);
        let (Some(fold), Some(call)) = (place(Kind::Fold), place(Kind::Call)) else {
            return Ok(None);
        };
        let Some((worth, _)) =
            spot.engine
                .node_best_response_filled(path, player, BETS_AT_LEAST, spot.threads)?
        else {
            return Ok(None);
        };
        let over_the_fold = worth[call]
            .iter()
            .zip(&worth[fold])
            .map(|(call, fold)| call - fold)
            .collect();
        Ok(Some(CallValue {
            fold,
            call,
            actions: actions.len(),
            over_the_fold,
        }))
    }

    #[cfg(test)]
    pub(super) fn given(
        fold: usize,
        call: usize,
        actions: usize,
        over_the_fold: Vec<f64>,
    ) -> CallValue {
        CallValue {
            fold,
            call,
            actions,
            over_the_fold,
        }
    }

    /// None: nothing is known of the hand.
    pub(super) fn of(&self, hand: usize) -> Option<f64> {
        self.over_the_fold
            .get(hand)
            .copied()
            .filter(|worth| worth.is_finite())
    }

    /// As the worth of each action: the fold 0, the call what it is worth, and no word of the raises.
    pub(super) fn per_action(&self, hand: usize) -> Vec<Option<f64>> {
        let mut worth = vec![None; self.actions];
        if let Some(over_the_fold) = self.of(hand) {
            worth[self.fold] = Some(0.0);
            worth[self.call] = Some(over_the_fold);
        }
        worth
    }
}
