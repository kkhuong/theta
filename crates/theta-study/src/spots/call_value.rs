//! Who folds to a bet that the solve hardly ever makes, when folds are set to a number: a nodelock to a frequency (`lock`), the exploit ladder
//! (`ladder`) and what the app shows of either, which it asks the server for.
//!
//! The EVs of the solve say who folds first wherever the bet is made. Where it hardly ever is, the few hands that bet are what the first
//! iterations left behind, and no range at all: ranked against them, QsQh folded on Jh9h7h5s4s and AhTc called. There the hands go by what
//! their call is worth, and this is different:
//!
//! - A hand whose bet somebody nodelocked bets as it was set to: that range is meant. The others still fill up, and so does play that is only held
//!   as solved (`earlier`).
//! - Only the bet faced counts, not what came before it. Over two streets, a usual river bet after
//!   an action hardly ever taken: filling the whole line mended 3 of 31 nodelocks by 1.3 % of the pot at most, moved 5 by up to 3.2 %, and two
//!   solves agreed no better.
//! - The betting range is filled up to [`BETS_AT_LEAST`]: every hand bets more often, by as much as is missing. A bet made that often is met by
//!   the solve's own range, and nothing changes.
//! - Only the call is looked at. What a raise would be worth is settled only for the hands that raise.
//!
//! A nodelock of the call where the player could also raise keeps the EVs of the solve, and their fault: no way tried was better in every
//! respect (results/lock_folds_2027-01-01, "Open").

use super::action::{Action, Kind, Taken};
use super::from_here::FIRST;
use super::{NodeKind, Spot, NUM_COMBOS};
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

/// What the call is worth over the fold, per hand (1326) that faces a bet, in the payoff's units. NaN: not in the range, or it meets no hand.
pub(super) struct CallValue(Vec<f64>);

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
        let as_they_are = set_on_purpose(spot, path)?;
        let filled = spot.engine.node_best_response_filled(
            path,
            player,
            BETS_AT_LEAST,
            &as_they_are,
            spot.threads,
        )?;
        let Some((worth, _)) = filled else {
            return Ok(None);
        };
        Ok(Some(CallValue(
            worth[call]
                .iter()
                .zip(&worth[fold])
                .map(|(call, fold)| call - fold)
                .collect(),
        )))
    }

    /// None: nothing is known of the hand.
    pub(super) fn over_the_fold(&self, hand: usize) -> Option<f64> {
        self.0.get(hand).copied().filter(|worth| worth.is_finite())
    }
}

/// The hands (1326) of the other player whose play at the decision before `path`, where he made the bet faced, somebody nodelocked: not those
/// that are only held as the solve had them, nor those a nodelock of other hands left so. Of a file's nodelock nobody knows which it named: all.
fn set_on_purpose(spot: &Spot, path: &str) -> Result<Vec<bool>, Error> {
    let before = path.rsplit_once(':').map_or(path, |(before, _)| before);
    if spot.kept.held.iter().any(|held| held == before) {
        return Ok(vec![false; NUM_COMBOS]);
    }
    let locked = spot.engine.lock_at(before)?;
    let listed = spot.kept.locked.iter().any(|locked| locked == before);
    if let Some(set) = spot.nodelocks.set.get(before).filter(|_| listed) {
        return Ok(set.named.clone());
    }
    if let Some((_, hands)) = locked {
        return Ok(hands);
    }
    Ok(vec![
        listed || spot.engine.has_pios_lock(before)?;
        NUM_COMBOS
    ])
}

/// Whether the bet faced at `path` is hardly ever made and was nodelocked in a file, which does not say which hands that nodelock named: all of
/// them are then taken as set, and who folds can be another than before the spot was saved.
pub(super) fn nodelocked_by_a_file(spot: &mut Spot, path: &str) -> Result<bool, Error> {
    let Some((before, _)) = path.rsplit_once(':') else {
        return Ok(false);
    };
    let is = |list: &[String]| list.iter().any(|at| at == before);
    if !is(&spot.kept.locked) || is(&spot.kept.held) || spot.nodelocks.set.contains_key(before) {
        return Ok(false);
    }
    Ok(how_often_bet(spot, path)?.is_some_and(hardly_made))
}

/// How often the other player makes the bet or raise faced at `path`, a share of the time. None: no bet is faced there.
pub(super) fn how_often_bet(spot: &mut Spot, path: &str) -> Result<Option<f64>, Error> {
    if path == FIRST {
        return Ok(None);
    }
    let Some((before, bet)) = path.rsplit_once(':') else {
        return Ok(None);
    };
    let NodeKind::Decision { .. } = spot.node(before)? else {
        return Ok(None);
    };
    let actions = super::read_node(spot, before, vec![], false)?.actions;
    let is_it = |taken: &&Taken| {
        taken.action.token == bet && matches!(taken.action.action, Kind::Bet | Kind::Raise)
    };
    Ok(actions.iter().find(is_it).and_then(|taken| taken.frequency))
}

/// A bet made this often is hardly ever made ([`BETS_AT_LEAST`]).
pub(super) fn hardly_made(often: f64) -> bool {
    often < f64::from(BETS_AT_LEAST)
}
