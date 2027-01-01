//! Which hands take an action when it is set to a share of the range: the order of a nodelock to a frequency (`postflop_lock`), of one action or
//! of all of them. The app shows what this gives (`preview`); it ranks nothing itself.

use super::call_value::CallValue;
use std::collections::HashMap;

/// A hand of the decision.
pub(super) struct Hand {
    /// Its place among the 1326.
    pub at: usize,
    /// How much of it is in the range there.
    pub weight: f64,
    /// What each action is worth to it. None: no EV is known.
    pub worth: Vec<Option<f64>>,
    /// Nothing in the other player's range beats it (`lock::unbeaten_at`).
    pub never_folds: bool,
}

/// Less of a hand, or of the range, than this is nothing left.
const NOTHING_LEFT: f64 = 1e-9;

/// How often each hand takes one action, for the range to take it `share` of the time: the hands that gain most by it first, the last one in part.
/// In that order, by the hand's place among `hands`.
pub(super) fn one_action(hands: &[Hand], action: usize, share: f64) -> Vec<(usize, f64)> {
    let mut order: Vec<(usize, f64)> = hands
        .iter()
        .enumerate()
        .map(|(i, hand)| (i, gain_of(&hand.worth, action)))
        .collect();
    order.sort_by(|x, y| y.1.total_cmp(&x.1));
    let mut left = share * hands.iter().map(|hand| hand.weight).sum::<f64>();
    let take = |(i, _): (usize, f64)| {
        let weight = hands[i].weight;
        let taken = if weight <= 0.0 {
            0.0
        } else {
            (left / weight).clamp(0.0, 1.0)
        };
        left -= taken * weight;
        (i, taken)
    };
    order.into_iter().map(take).collect()
}

/// The mix of each hand (its place among the 1326) that gives every action its share of the range. `shares`: one per action, adding up to 1.
///
/// - Against a bet hardly ever made (`call`) the folds are given out first, by what the call is worth.
/// - Then hand by hand, the largest gain over the best other action first, the last hand of an action in part.
/// - A hand that never folds goes before all others, so that they leave it room in what is not a fold; they make up for it. Where they cannot, the
///   fold stays under its share.
/// - An action that no hand has an EV for says nothing of who would take it first: every hand takes it as often.
pub(super) fn all_actions(
    hands: &[Hand],
    shares: &[f64],
    fold: Option<usize>,
    call: Option<&CallValue>,
) -> HashMap<usize, Vec<f64>> {
    let live: Vec<&Hand> = hands.iter().filter(|hand| hand.weight > 0.0).collect();
    let all: f64 = live.iter().map(|hand| hand.weight).sum();
    let mut given = Given {
        mix: vec![vec![0.0; shares.len()]; live.len()],
        left: vec![1.0; live.len()],
        needed: shares.iter().map(|share| share * all).collect(),
    };
    let barred = |hand: usize, action: usize| live[hand].never_folds && Some(action) == fold;
    let known: Vec<bool> = (0..shares.len())
        .map(|action| live.iter().any(|hand| hand.worth[action].is_some()))
        .collect();
    for action in (0..shares.len()).filter(|&action| !known[action]) {
        for hand in (0..live.len()).filter(|&hand| !barred(hand, action)) {
            given.take(hand, action, shares[action], live[hand].weight);
        }
        given.needed[action] = 0.0;
    }
    let mut folds_first = Vec::new();
    if let (Some(fold), Some(call)) = (fold.filter(|&fold| known[fold]), call) {
        folds_first.extend(
            (0..live.len())
                .filter(|&hand| !barred(hand, fold))
                .filter_map(|hand| Some((hand, fold, -call.of(live[hand].at)?))),
        );
        folds_first.sort_by(|x, y| y.2.total_cmp(&x.2));
    }
    let folded = (!folds_first.is_empty()).then_some(fold).flatten();
    // (A fold that is given out already is no alternative any more.)
    let gain = |hand: usize, action: usize| {
        let left: Vec<Option<f64>> = live[hand]
            .worth
            .iter()
            .enumerate()
            .map(|(k, worth)| worth.filter(|_| Some(k) != folded))
            .collect();
        gain_of(&left, action)
    };
    let mut by_gain: Vec<(usize, usize, f64)> = (0..live.len())
        .flat_map(|hand| (0..shares.len()).map(move |action| (hand, action)))
        .filter(|&(hand, action)| {
            Some(action) != folded && !barred(hand, action) && live[hand].worth[action].is_some()
        })
        .map(|(hand, action)| (hand, action, gain(hand, action)))
        .collect();
    by_gain.sort_by(|x, y| {
        live[y.0]
            .never_folds
            .cmp(&live[x.0].never_folds)
            .then(y.2.total_cmp(&x.2))
    });
    for (hand, action, _) in folds_first.into_iter().chain(by_gain) {
        given.take(hand, action, 1.0, live[hand].weight);
    }
    // What a hand has left (one without the EV of an action that others have it for): the actions still short, then its best one.
    let mut last: Vec<usize> = (0..live.len()).collect();
    last.sort_by_key(|&hand| !live[hand].never_folds);
    for hand in last {
        let may = || (0..shares.len()).filter(|&action| !barred(hand, action));
        for action in may() {
            given.take(hand, action, 1.0, live[hand].weight);
        }
        let worth = |action: usize| live[hand].worth[action].unwrap_or(f64::NEG_INFINITY);
        if let Some(best) = may().reduce(|x, y| if worth(y) > worth(x) { y } else { x }) {
            given.mix[hand][best] += std::mem::take(&mut given.left[hand]);
        }
    }
    live.iter().map(|hand| hand.at).zip(given.mix).collect()
}

/// What has been given out of the shares so far.
struct Given {
    /// Per hand, how often it takes each action.
    mix: Vec<Vec<f64>>,
    /// Per hand, how much of it has no action yet.
    left: Vec<f64>,
    /// Per action, how much of the range it still needs.
    needed: Vec<f64>,
}

impl Given {
    /// The hand takes the action as often as it has room for and the action needs, at most `most` of the time.
    fn take(&mut self, hand: usize, action: usize, most: f64, weight: f64) {
        let taken = (self.needed[action].max(0.0) / weight)
            .min(self.left[hand])
            .min(most);
        if self.left[hand] <= NOTHING_LEFT || self.needed[action] <= NOTHING_LEFT {
            return;
        }
        self.mix[hand][action] += taken;
        self.left[hand] -= taken;
        self.needed[action] -= taken * weight;
    }
}

/// What an action is worth to a hand over its best other one; the least there is where it has no EV (a hand that meets nobody), so that it comes
/// last. Never a NaN: a sort whose order contradicts itself panics.
pub(super) fn gain_of(worth: &[Option<f64>], action: usize) -> f64 {
    let of = |k: usize| worth.get(k).copied().flatten().filter(|x| x.is_finite());
    let other = (0..worth.len())
        .filter(|&k| k != action)
        .filter_map(of)
        .reduce(f64::max);
    match (of(action), other) {
        (Some(mine), Some(other)) => mine - other,
        (Some(_), None) => f64::INFINITY,
        (None, _) => f64::NEG_INFINITY,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hand(at: usize, weight: f64, worth: &[Option<f64>]) -> Hand {
        Hand {
            at,
            weight,
            worth: worth.to_vec(),
            never_folds: false,
        }
    }

    fn known(at: usize, weight: f64, worth: &[f64]) -> Hand {
        hand(
            at,
            weight,
            &worth.iter().copied().map(Some).collect::<Vec<_>>(),
        )
    }

    fn nuts(hand: Hand) -> Hand {
        Hand {
            never_folds: true,
            ..hand
        }
    }

    /// To a ten-thousandth.
    fn near(mix: &[f64]) -> Vec<f64> {
        mix.iter().map(|x| (x * 1e4).round() / 1e4).collect()
    }

    /// The share of the range that takes each action.
    fn taken(hands: &[Hand], mixes: &HashMap<usize, Vec<f64>>, action: usize) -> f64 {
        let all: f64 = hands.iter().map(|hand| hand.weight).sum();
        hands
            .iter()
            .map(|hand| hand.weight * mixes[&hand.at][action])
            .sum::<f64>()
            / all
    }

    /// Three hands at a check, a bet and an all-in.
    fn three() -> [Hand; 3] {
        [
            known(0, 1.0, &[1.0, 3.0, 2.0]),
            known(1, 0.5, &[2.0, 1.0, 0.0]),
            known(2, 1.0, &[0.0, 0.5, 1.0]),
        ]
    }

    #[test]
    fn every_action_gets_its_share_and_the_best_hand_bets_first() {
        let mixes = all_actions(&three(), &[0.4, 0.5, 0.1], None, None);
        assert_eq!(
            near(&[0, 1, 2].map(|k| taken(&three(), &mixes, k))),
            [0.4, 0.5, 0.1]
        );
        assert_eq!(
            near(&all_actions(&three(), &[0.6, 0.4, 0.0], None, None)[&0]),
            [0.0, 1.0, 0.0]
        );
    }

    /// After "always check" nobody has an EV of the bets: a bet of 50 % was 0 %.
    #[test]
    fn an_action_nobody_has_an_ev_for_is_taken_by_every_hand_as_often() {
        let only_checks = three().map(|x| hand(x.at, x.weight, &[x.worth[0], None, None]));
        let mixes = all_actions(&only_checks, &[0.5, 0.5, 0.0], None, None);
        assert_eq!(near(&mixes[&1]), [0.5, 0.5, 0.0]);
        let mut one_without = three();
        one_without[0].worth[1] = None;
        let mixes = all_actions(&one_without, &[0.3, 0.6, 0.1], None, None);
        assert_eq!(
            near(&[0, 1, 2].map(|k| taken(&one_without, &mixes, k))),
            [0.3, 0.6, 0.1]
        );
    }

    /// The others make up for the nuts, as far as they can; placed after a set of kings, the nuts had only the raise left, and 80 % was missed.
    #[test]
    fn the_nuts_never_fold_and_the_others_make_up_for_them() {
        let facing = || {
            [
                nuts(known(0, 1.0, &[0.0, 9.0])),
                known(1, 1.0, &[0.0, 5.0]),
                known(2, 1.0, &[0.0, -4.0]),
            ]
        };
        let fold = |hands: &[Hand], shares: &[f64]| all_actions(hands, shares, Some(0), None);
        let mixes = fold(&facing(), &[2.0 / 3.0, 1.0 / 3.0]);
        assert_eq!(
            [0, 1, 2].map(|at| near(&mixes[&at])),
            [[0.0, 1.0], [1.0, 0.0], [1.0, 0.0]]
        );
        assert_eq!(near(&fold(&facing(), &[1.0, 0.0])[&0]), [0.0, 1.0]);
        let no_ev_of_a_fold = facing().map(|x| Hand {
            worth: vec![None, Some(1.0)],
            ..x
        });
        assert_eq!(near(&fold(&no_ev_of_a_fold, &[1.0, 0.0])[&0]), [0.0, 1.0]);
        let raises = [
            nuts(known(0, 1.0, &[0.0, 9.0, 12.0])),
            known(1, 1.0, &[0.0, 5.0, -9.0]),
            known(2, 1.0, &[0.0, -4.0, -20.0]),
            known(3, 1.0, &[0.0, -5.0, -20.0]),
            known(4, 1.0, &[0.0, -6.0, -20.0]),
        ];
        let mixes = fold(&raises, &[0.8, 0.2, 0.0]);
        assert_eq!(near(&mixes[&0]), [0.0, 1.0, 0.0]);
        assert!(
            (1..5).all(|at| near(&mixes[&at]) == [1.0, 0.0, 0.0]),
            "{mixes:?}"
        );
    }

    /// A bet hardly ever made: the call's worth against a range says who folds, and a raise nobody makes keeps no hand from it. The rest go by the
    /// EVs of the solve.
    #[test]
    fn folds_to_a_bet_hardly_ever_made_go_by_the_call_alone() {
        let hands = [
            known(0, 1.0, &[0.0, -3.0, -40.0]),
            known(1, 1.0, &[0.0, 6.0, 90.0]),
            known(2, 1.0, &[0.0, 1.0, 5.0]),
        ];
        let call = CallValue::given(0, 1, 3, vec![20.0, -10.0, 15.0]);
        let mixes = all_actions(&hands, &[1.0 / 3.0; 3], Some(0), Some(&call));
        assert_eq!(
            [0, 1, 2].map(|at| near(&mixes[&at])),
            [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]
        );
    }

    /// Hands without an EV of the action come last, and the order never contradicts itself.
    #[test]
    fn a_hand_without_an_ev_comes_last() {
        assert_eq!(gain_of(&[Some(1.0), Some(3.0), None], 0), -2.0);
        assert_eq!(gain_of(&[Some(1.0), None], 0), f64::INFINITY);
        assert_eq!(gain_of(&[None, Some(1.0)], 0), f64::NEG_INFINITY);
        assert_eq!(gain_of(&[Some(f64::NAN), Some(1.0)], 0), f64::NEG_INFINITY);
        let hands = [
            hand(0, 1.0, &[None, Some(1.0)]),
            known(1, 1.0, &[0.0, 50.0]),
        ];
        assert_eq!(one_action(&hands, 0, 0.5), [(1, 1.0), (0, 0.0)]);
    }
}
