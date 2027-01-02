//! A nodelock by painting: the hands of one action are given ("KsKd calls half the time"), and the decision's other actions
//! get what is left of each hand as every nodelock gives it out (`lock::share_rest`, `lock::keep_from_folding`).

use super::action::Action;
use super::exploit::Fit;
use super::lock::{
    action_index, action_values, fold_of, hands_named, is_dealt, keep_from_folding, share_rest,
    ONE_HAND,
};
use super::{read_node, row, Spot, NUM_COMBOS};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use theta_postflop::settle::range_frequencies_by_row;
use theta_runtime::err;
use theta_runtime::error::{Context, Error};

/// The `painted` argument of postflop_lock.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Painted {
    action: String,
    /// How often each hand takes the action, 0 to 1. The hands left out play as they did.
    hands: BTreeMap<String, f64>,
}

/// The decision that is painted, and where its rows go.
pub(super) struct Canvas<'a> {
    pub path: &'a str,
    pub player: usize,
    /// The cards there, and whether the same is painted on every other runout (`LockArgs::all_runouts`).
    pub board: &'a str,
    pub all_runouts: bool,
    pub actions: &'a [Action],
    /// The line in words, as `read_node` takes it.
    pub labels: &'a [String],
    /// Per action, how often each hand takes it.
    pub strategy: &'a mut [Vec<f64>],
    /// The hands that the nodelock names.
    pub named: &'a mut [bool],
}

/// What could not be as painted.
#[derive(Default)]
pub(super) struct Missed {
    /// Hands whose other actions have no EV: they share the rest equally.
    pub without_ev: usize,
    /// The action is taken more or less often than painted, for some hands never fold.
    pub fit: Option<Fit>,
}

impl Painted {
    /// How often each hand named takes the action; the more exact name wins ("AhKh" over "AKs" over "all").
    fn weights(&self, spot: &Spot, on: &Canvas) -> Result<HashMap<usize, f64>, Error> {
        let mut by_hand: HashMap<usize, (u8, f64)> = HashMap::new();
        for (name, &weight) in &self.hands {
            if !(0.0..=1.0).contains(&weight) {
                return Err(err!("painted \"{name}\": {weight} is not between 0 and 1"));
            }
            let (exactness, hands) = hands_named(spot, name);
            if hands.is_empty() {
                return Err(err!(
                    "painted: \"{name}\" is not \"all\", a hand class or a hand"
                ));
            }
            if exactness == ONE_HAND
                && !is_dealt(spot, name, on.board, on.all_runouts).context("painted")?
            {
                continue;
            }
            for hand in hands {
                let had = by_hand.entry(hand).or_insert((exactness, weight));
                if had.0 <= exactness {
                    *had = (exactness, weight);
                }
            }
        }
        Ok(by_hand
            .into_iter()
            .map(|(hand, (_, weight))| (hand, weight))
            .collect())
    }

    /// Paints the decision. A hand that never folds (`lock::unbeaten_at`) folds only where the fold is what was painted.
    pub(super) fn paint(&self, spot: &mut Spot, on: Canvas) -> Result<Missed, Error> {
        let painted = action_index(on.actions, &self.action)?;
        let weights = self.weights(spot, &on)?;
        let node = read_node(spot, on.path, on.labels.to_vec(), true)?;
        let known = |ev: f64| (!ev.is_nan()).then_some(ev);
        let values: HashMap<usize, Vec<Option<f64>>> =
            action_values(spot, on.path, on.player, &node)?
                .into_iter()
                .map(|(hand, _, evs)| (hand, evs.into_iter().map(known).collect()))
                .collect();
        let mut missed = Missed::default();
        let mut set = vec![None; on.actions.len()];
        for (&hand, &weight) in &weights {
            on.named[hand] = true;
            // (A hand that is not there has no EVs, and nothing to share.)
            let Some(evs) = values.get(&hand) else {
                continue;
            };
            set[painted] = Some(weight);
            missed.without_ev += usize::from(share_rest(on.strategy, hand, &set, evs));
        }
        let Some(fold) = fold_of(on.actions).filter(|&fold| fold != painted) else {
            return Ok(missed);
        };
        let range =
            row(&spot.range(on.player, on.path), 0).unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
        // (Empty: no hand gets there, and nothing can be missed.)
        let asked = range_frequencies_by_row(on.strategy, &range);
        let asked = asked.get(painted).copied().unwrap_or(0.0);
        keep_from_folding(
            spot,
            on.path,
            on.player,
            on.labels,
            on.strategy,
            fold,
            &[painted],
        )?;
        missed.fit = Fit::short_of(
            spot,
            on.path,
            on.player,
            on.strategy,
            painted,
            asked,
            on.actions,
        )?
        .map(Fit::nearest_there_is);
        Ok(missed)
    }
}
