//! Which hands take an action when it is set to a share of the range: the one rule of a nodelock to frequencies (`postflop_lock`), whether one
//! action's is set or several. The app shows what this gives (`preview`); it ranks nothing itself.
//!
//! 1. **Folds first**: the hands that lose least by a fold, against the best they could do instead; against a bet hardly ever made, against the
//!    call (`call_value`). A hand that never folds is left out, and the others make up for it.
//! 2. **Then the other actions**, among what is left: so that every action gets its share and the range gives up as little EV as it can.
//!
//! Until 2027-01-01 the app went through all actions at once, the largest gain over the next best one first. A strong hand whose call and raise are
//! worth about the same gains little by either, so it came last, and got the fold: AsAc folded and KdTh called (21 of 35 rivers, usual bets).

/// A hand of the decision.
pub(super) struct Hand {
    /// Its place among the 1326.
    pub at: usize,
    /// How much of it is in the range there.
    pub weight: f64,
    /// What each action is worth to it. None: no EV is known.
    pub worth: Vec<Option<f64>>,
    /// Against a bet hardly ever made: what its call is worth over its fold (`call_value`), which then says who folds.
    pub call_over_fold: Option<f64>,
    /// Nothing in the other player's range beats it (`lock::unbeaten_at`).
    pub never_folds: bool,
}

/// What a hand takes of the actions whose share is set; the rest of it is free for the others.
pub(super) struct Given {
    /// The hand's place among those asked about.
    pub hand: usize,
    /// Per action, a share of the time. None: not set.
    pub taken: Vec<Option<f64>>,
}

/// The worth of an action nobody has an EV for, where another one has: below any that there is.
const WORTH_UNKNOWN: f64 = -1e12;

/// Less than this share of the range is nothing.
const NOTHING: f64 = 1e-12;

/// The hands that take each action for the range to take it as often as `asked` (a share of the range per action; None: not set). `fold`: the
/// fold's place among the actions. `rare_bet`: the bet faced is hardly ever made, and the hands say `call_over_fold`.
pub(super) fn give_out(
    hands: &[Hand],
    asked: &[Option<f64>],
    fold: Option<usize>,
    rare_bet: bool,
) -> Vec<Given> {
    let all: f64 = hands.iter().map(|hand| hand.weight.max(0.0)).sum();
    let mut asked = asked.to_vec();
    // (All but the fold are set: so is the fold.)
    if let Some(fold) = fold.filter(|&fold| {
        asked
            .iter()
            .enumerate()
            .all(|(k, share)| share.is_some() != (k == fold))
    }) {
        asked[fold] = Some((1.0 - asked.iter().flatten().sum::<f64>()).max(0.0));
    }
    let mut left: Vec<f64> = hands.iter().map(|hand| hand.weight.max(0.0)).collect();
    let mut given: Vec<Vec<f64>> = vec![vec![0.0; asked.len()]; hands.len()];
    if let Some((fold, share)) = fold.and_then(|fold| Some((fold, asked[fold]?))) {
        let gain = |hand: &Hand| {
            if rare_bet {
                hand.call_over_fold.map_or(f64::NEG_INFINITY, |call| -call)
            } else {
                gain_of(&hand.worth, fold)
            }
        };
        let gains: Vec<f64> = hands.iter().map(gain).collect();
        let may: Vec<f64> = hands
            .iter()
            .zip(&left)
            .map(|(hand, &left)| if hand.never_folds { 0.0 } else { left })
            .collect();
        for (hand, amount) in most_gain_first(&gains, &may, share * all)
            .into_iter()
            .enumerate()
        {
            given[hand][fold] = amount;
            left[hand] -= amount;
        }
    }
    share_out(hands, &asked, fold, all, &mut left, &mut given);
    let part = |hand: usize, action: usize| {
        if hands[hand].weight > 0.0 {
            given[hand][action] / hands[hand].weight
        } else {
            0.0
        }
    };
    (0..hands.len())
        .map(|hand| Given {
            hand,
            taken: asked
                .iter()
                .enumerate()
                .map(|(action, share)| share.map(|_| part(hand, action)))
                .collect(),
        })
        .collect()
}

/// Gives the actions beside the fold, which has its own, what they are to have of the hands' `left`.
fn share_out(
    hands: &[Hand],
    asked: &[Option<f64>],
    fold: Option<usize>,
    all: f64,
    left: &mut [f64],
    given: &mut [Vec<f64>],
) {
    let set = |action: usize| asked[action].filter(|_| Some(action) != fold);
    let known = |action: usize| hands.iter().any(|hand| hand.worth[action].is_some());
    // An action nobody has an EV for says nothing of who would take it first: every hand takes it as often.
    for (action, share) in (0..asked.len())
        .filter(|&action| !known(action))
        .filter_map(|action| Some((action, set(action)?)))
    {
        let part = (share * all / left.iter().sum::<f64>().max(NOTHING)).min(1.0);
        for (hand, left) in left.iter_mut().enumerate() {
            given[hand][action] = part * *left;
            *left -= part * *left;
        }
    }
    let places: Vec<(usize, f64)> = (0..asked.len())
        .filter(|&action| known(action))
        .filter_map(|action| Some((action, set(action)? * all)))
        .collect();
    // The actions that are not set are one place more, worth the best of them. Without one it holds what the hands that never fold leave over,
    // which goes to the best action there is.
    let open: Vec<usize> = (0..asked.len())
        .filter(|&action| asked[action].is_none())
        .collect();
    let more: &[usize] = if open.is_empty() {
        &places.iter().map(|place| place.0).collect::<Vec<_>>()
    } else {
        &open
    };
    let best = |hand: &Hand| {
        let may = more
            .iter()
            .filter(|&&action| !(hand.never_folds && Some(action) == fold));
        may.filter_map(|&action| Some((action, hand.worth[action]?)))
            .reduce(|x, y| if y.1 > x.1 { y } else { x })
    };
    let worth: Vec<Vec<f64>> = hands
        .iter()
        .map(|hand| {
            // (A hand without any EV stays where it was.)
            let other = best(hand).map_or(
                if hand.worth.iter().any(Option::is_some) {
                    WORTH_UNKNOWN
                } else {
                    0.0
                },
                |best| best.1,
            );
            places
                .iter()
                .map(|&(action, _)| hand.worth[action].unwrap_or(WORTH_UNKNOWN))
                .chain([other])
                .collect()
        })
        .collect();
    let needed: Vec<f64> = places.iter().map(|place| place.1).collect();
    for (hand, held) in least_loss(&worth, left, &needed).into_iter().enumerate() {
        for (&(action, _), amount) in places.iter().zip(&held) {
            given[hand][action] += amount;
            left[hand] -= amount;
        }
        if open.is_empty() {
            if let Some((action, _)) = best(&hands[hand]).or(places.first().copied()) {
                given[hand][action] += std::mem::take(&mut left[hand]);
            }
        }
    }
}

/// How much of each hand takes an action that needs `needed` in all, the largest gain first, the last hand in part. `left`: how much there is of each.
fn most_gain_first(gains: &[f64], left: &[f64], mut needed: f64) -> Vec<f64> {
    let mut order: Vec<usize> = (0..gains.len()).collect();
    order.sort_by(|&x, &y| gains[y].total_cmp(&gains[x]));
    let mut taken = vec![0.0; gains.len()];
    for hand in order {
        taken[hand] = left[hand].min(needed).max(0.0);
        needed -= taken[hand];
    }
    taken
}

/// Hands over places, so that each place holds what it needs and as little as possible is lost: per hand, how much of it is in each place.
/// `worth`: per hand, of each place; the last place takes what the others leave. `needed`: of every place but the last.
///
/// Every hand starts in its best place. Then, as long as a place holds too much, the cheapest way (over other places too) is taken to one that holds
/// too little: what is lost is the least there is for the places as they are after every step, and so at the end.
fn least_loss(worth: &[Vec<f64>], left: &[f64], needed: &[f64]) -> Vec<Vec<f64>> {
    let (places, all) = (needed.len() + 1, left.iter().sum::<f64>());
    if let &[needed] = needed {
        let gains: Vec<f64> = worth.iter().map(|worth| worth[0] - worth[1]).collect();
        return most_gain_first(&gains, left, needed)
            .iter()
            .zip(left)
            .map(|(&taken, left)| vec![taken, left - taken])
            .collect();
    }
    let mut over: Vec<f64> = needed
        .iter()
        .map(|needed| -needed)
        .chain([needed.iter().sum::<f64>() - all])
        .collect();
    let mut held = vec![vec![0.0; places]; worth.len()];
    for (hand, worth) in worth.iter().enumerate() {
        let best = (0..places)
            .reduce(|x, y| if worth[y] > worth[x] { y } else { x })
            .unwrap_or(0);
        held[hand][best] = left[hand];
        over[best] += left[hand];
    }
    let nothing = NOTHING * all.max(1.0);
    while let Some(way) = cheapest_way(worth, &held, &over, nothing) {
        let from = way[0].from;
        let to = way[way.len() - 1].to;
        let amount = way
            .iter()
            .map(|step| held[step.hand][step.from])
            .fold(over[from].min(-over[to]), f64::min);
        for step in &way {
            held[step.hand][step.from] -= amount;
            held[step.hand][step.to] += amount;
        }
        over[from] -= amount;
        over[to] += amount;
    }
    held
}

/// One hand goes from a place to another.
#[derive(Clone, Copy)]
struct Step {
    hand: usize,
    from: usize,
    to: usize,
    loss: f64,
}

/// The steps that lose least from a place that holds too much (`over` more than `nothing`) to one that holds too little. None: there is no such pair.
fn cheapest_way(
    worth: &[Vec<f64>],
    held: &[Vec<f64>],
    over: &[f64],
    nothing: f64,
) -> Option<Vec<Step>> {
    let places = over.len();
    let mut steps: Vec<Option<Step>> = vec![None; places * places];
    for (hand, (worth, held)) in worth.iter().zip(held).enumerate() {
        for from in (0..places).filter(|&from| held[from] > nothing) {
            for to in (0..places).filter(|&to| to != from) {
                let step = Step {
                    hand,
                    from,
                    to,
                    loss: worth[from] - worth[to],
                };
                let best = &mut steps[from * places + to];
                if best.is_none_or(|best| step.loss < best.loss) {
                    *best = Some(step);
                }
            }
        }
    }
    // The cheapest way to each place. None goes to a place twice: with rounding, a circle can look as if it gained something, and have no end.
    let mut ways: Vec<Option<(f64, Vec<Step>)>> = over
        .iter()
        .map(|&over| (over > nothing).then(|| (0.0, vec![])))
        .collect();
    for _ in 1..places {
        for step in steps
            .iter()
            .flatten()
            .filter(|step| over[step.to] <= nothing)
        {
            let Some((lost, way)) = &ways[step.from] else {
                continue;
            };
            let lost = lost + step.loss;
            if way.iter().all(|before| before.from != step.to)
                && ways[step.to].as_ref().is_none_or(|best| lost < best.0)
            {
                ways[step.to] = Some((lost, way.iter().copied().chain([*step]).collect()));
            }
        }
    }
    let ends = ways
        .into_iter()
        .zip(over)
        .filter(|(_, &over)| over < -nothing)
        .filter_map(|(way, _)| way);
    ends.min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, way)| way)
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

    /// Numbers that look random, the same on every run (xorshift).
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, most: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % most as u64) as usize
        }
    }

    fn hand(at: usize, weight: f64, worth: &[Option<f64>]) -> Hand {
        Hand {
            at,
            weight,
            worth: worth.to_vec(),
            call_over_fold: None,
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

    /// Per hand, how often it takes each action, all of them set; to a ten-thousandth.
    fn mixes(hands: &[Hand], shares: &[f64], fold: Option<usize>) -> Vec<Vec<f64>> {
        let asked: Vec<Option<f64>> = shares.iter().copied().map(Some).collect();
        let to = |x: Option<f64>| (x.unwrap() * 1e4).round() / 1e4;
        give_out(hands, &asked, fold, false)
            .into_iter()
            .map(|given| given.taken.into_iter().map(to).collect())
            .collect()
    }

    /// The share of the range that takes each action.
    fn shares_taken(hands: &[Hand], mixes: &[Vec<f64>]) -> Vec<f64> {
        let all: f64 = hands.iter().map(|hand| hand.weight).sum();
        let share = |k: usize| {
            hands
                .iter()
                .zip(mixes)
                .map(|(hand, mix)| hand.weight * mix[k])
                .sum::<f64>()
                / all
        };
        (0..mixes[0].len())
            .map(|k| (share(k) * 1e3).round() / 1e3)
            .collect()
    }

    fn lost(hands: &[Hand], mixes: &[Vec<f64>]) -> f64 {
        let of = |(hand, mix): (&Hand, &Vec<f64>)| {
            -hand.weight
                * hand
                    .worth
                    .iter()
                    .zip(mix)
                    .map(|(worth, x)| worth.unwrap() * x)
                    .sum::<f64>()
        };
        hands.iter().zip(mixes).map(of).sum()
    }

    /// Three hands at a check, a bet and an all-in.
    fn three() -> Vec<Hand> {
        vec![
            known(0, 1.0, &[1.0, 3.0, 2.0]),
            known(1, 0.5, &[2.0, 1.0, 0.0]),
            known(2, 1.0, &[0.0, 0.5, 1.0]),
        ]
    }

    #[test]
    fn every_action_gets_its_share_and_the_best_hand_bets_first() {
        assert_eq!(
            shares_taken(&three(), &mixes(&three(), &[0.4, 0.5, 0.1], None)),
            [0.4, 0.5, 0.1]
        );
        assert_eq!(mixes(&three(), &[0.6, 0.4, 0.0], None)[0], [0.0, 1.0, 0.0]);
    }

    /// A strong hand whose call and raise are worth the same gains nothing by either over the other, and folds last all the same.
    #[test]
    fn a_hand_that_calls_and_raises_alike_does_not_fold() {
        let hands = [
            known(0, 1.0, &[0.0, 90.0, 90.0]),
            known(1, 1.0, &[0.0, 5.0, -30.0]),
            known(2, 1.0, &[0.0, -8.0, -9.0]),
            known(3, 1.0, &[0.0, -1.0, -20.0]),
        ];
        assert_eq!(
            mixes(&hands, &[0.5, 0.25, 0.25], Some(0)),
            [
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 0.0]
            ]
        );
    }

    /// One number, and the same number among several that say the same: the same hands.
    #[test]
    fn one_number_and_the_same_among_several_give_the_same_hands() {
        let hands = [
            known(0, 1.0, &[0.0, 8.0, 9.0]),
            known(1, 1.0, &[0.0, 4.0, 6.0]),
        ];
        let one = |action: usize, share: f64, hands: &[Hand], rare: bool| {
            let asked: Vec<Option<f64>> = (0..3).map(|k| (k == action).then_some(share)).collect();
            give_out(hands, &asked, Some(0), rare)
                .iter()
                .map(|given| given.taken[action].unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(one(1, 0.5, &hands, false), [1.0, 0.0]);
        assert_eq!(
            mixes(&hands, &[0.0, 0.5, 0.5], Some(0)),
            [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        );
        let mut rng = Rng(7);
        for _ in 0..50 {
            let hands = random(&mut rng, 40, 3);
            for rare in [false, true] {
                let several: Vec<f64> =
                    give_out(&hands, &[Some(0.45), Some(0.35), Some(0.2)], Some(0), rare)
                        .iter()
                        .map(|given| given.taken[0].unwrap())
                        .collect();
                assert_eq!(one(0, 0.45, &hands, rare), several);
            }
        }
    }

    /// Hands with EVs of their own, and what the call is worth against a bet hardly ever made.
    fn random(rng: &mut Rng, count: usize, actions: usize) -> Vec<Hand> {
        let mut number = |most: usize| rng.below(most) as f64;
        (0..count)
            .map(|at| {
                let worth: Vec<Option<f64>> =
                    (0..actions).map(|_| Some(number(1000) / 10.0)).collect();
                Hand {
                    at,
                    weight: 0.1 + number(10) / 10.0,
                    worth,
                    call_over_fold: Some(number(1000)),
                    never_folds: false,
                }
            })
            .collect()
    }

    /// Every action has its share and no exchange between hands, of two or of three actions, would lose less: nothing better is left.
    #[test]
    fn the_range_gives_up_as_little_as_it_can() {
        let mut rng = Rng(11);
        for round in 0..60 {
            let hands = random(&mut rng, 30, 4);
            let shares = [
                [0.4, 0.3, 0.2, 0.1],
                [0.05, 0.05, 0.45, 0.45],
                [0.7, 0.0, 0.0, 0.3],
            ][round % 3];
            let mixes = mixes(&hands, &shares, None);
            assert_eq!(shares_taken(&hands, &mixes), shares);
            let cheapest = |from: usize, to: usize| {
                let who = hands.iter().zip(&mixes).filter(|(_, mix)| mix[from] > 1e-3);
                who.map(|(hand, _)| hand.worth[from].unwrap() - hand.worth[to].unwrap())
                    .fold(f64::INFINITY, f64::min)
            };
            for (x, y, z) in (0..64)
                .map(|i| (i % 4, i / 4 % 4, i / 16))
                .filter(|(x, y, z)| x != y && y != z && x != z)
            {
                assert!(
                    cheapest(x, y) + cheapest(y, x) > -1e-9
                        && cheapest(x, y) + cheapest(y, z) + cheapest(z, x) > -1e-9,
                    "{:.3} lost",
                    lost(&hands, &mixes)
                );
            }
        }
    }

    /// After "always check" nobody has an EV of the bets: a bet of 50 % was 0 %.
    #[test]
    fn an_action_nobody_has_an_ev_for_is_taken_by_every_hand_as_often() {
        let only_checks: Vec<Hand> = three()
            .iter()
            .map(|x| hand(x.at, x.weight, &[x.worth[0], None, None]))
            .collect();
        assert_eq!(
            mixes(&only_checks, &[0.5, 0.5, 0.0], None)[1],
            [0.5, 0.5, 0.0]
        );
        let mut one_without = three();
        one_without[0].worth[1] = None;
        assert_eq!(
            shares_taken(&one_without, &mixes(&one_without, &[0.3, 0.6, 0.1], None)),
            [0.3, 0.6, 0.1]
        );
    }

    /// The others make up for the nuts, as far as they can; where they cannot, what is left over goes where it is worth most.
    #[test]
    fn the_nuts_never_fold_and_the_others_make_up_for_them() {
        let facing = |fold: Option<f64>| {
            let hands = [[fold, Some(9.0)], [fold, Some(5.0)], [fold, Some(-4.0)]];
            let mut hands: Vec<Hand> = hands
                .iter()
                .enumerate()
                .map(|(at, worth)| hand(at, 1.0, worth))
                .collect();
            hands[0].never_folds = true;
            hands
        };
        assert_eq!(
            mixes(&facing(Some(0.0)), &[2.0 / 3.0, 1.0 / 3.0], Some(0)),
            [[0.0, 1.0], [1.0, 0.0], [1.0, 0.0]]
        );
        assert_eq!(
            mixes(&facing(Some(0.0)), &[1.0, 0.0], Some(0)),
            [[0.0, 1.0], [1.0, 0.0], [1.0, 0.0]]
        );
        assert_eq!(mixes(&facing(None), &[1.0, 0.0], Some(0))[0], [0.0, 1.0]);
        let mut raises: Vec<Hand> = [
            [0.0, 9.0, 12.0],
            [0.0, 5.0, -9.0],
            [0.0, -4.0, -20.0],
            [0.0, -5.0, -20.0],
            [0.0, -6.0, -20.0],
        ]
        .iter()
        .enumerate()
        .map(|(at, worth)| known(at, 1.0, worth))
        .collect();
        raises[0].never_folds = true;
        let mixes = mixes(&raises, &[0.8, 0.2, 0.0], Some(0));
        assert_eq!(mixes[0], [0.0, 1.0, 0.0]);
        assert!(
            mixes[1..].iter().all(|mix| *mix == [1.0, 0.0, 0.0]),
            "{mixes:?}"
        );
    }

    /// A bet hardly ever made: the call's worth against a range says who folds, and a raise nobody makes keeps no hand from it. The rest go by the
    /// EVs of the solve.
    #[test]
    fn folds_to_a_bet_hardly_ever_made_go_by_the_call_alone() {
        let hands: Vec<Hand> = [
            ([0.0, -3.0, -40.0], 20.0),
            ([0.0, 6.0, 90.0], -10.0),
            ([0.0, 1.0, 5.0], 15.0),
        ]
        .iter()
        .enumerate()
        .map(|(at, (worth, call))| Hand {
            call_over_fold: Some(*call),
            ..known(at, 1.0, worth)
        })
        .collect();
        let given = give_out(&hands, &[Some(1.0 / 3.0); 3], Some(0), true);
        let mixes: Vec<Vec<f64>> = given
            .into_iter()
            .map(|given| {
                given
                    .taken
                    .into_iter()
                    .map(|x| x.unwrap().round())
                    .collect()
            })
            .collect();
        assert_eq!(mixes, [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
    }

    /// Hands without an EV of the action come last, and the order never contradicts itself.
    #[test]
    fn a_hand_without_an_ev_comes_last() {
        assert_eq!(gain_of(&[Some(1.0), Some(3.0), None], 0), -2.0);
        assert_eq!(gain_of(&[Some(1.0), None], 0), f64::INFINITY);
        assert_eq!(gain_of(&[None, Some(1.0)], 0), f64::NEG_INFINITY);
        assert_eq!(gain_of(&[Some(f64::NAN), Some(1.0)], 0), f64::NEG_INFINITY);
        let hands = [
            hand(0, 1.0, &[None, None, None]),
            known(1, 1.0, &[0.0, 50.0, 1.0]),
        ];
        let bets = give_out(&hands, &[None, None, Some(0.5)], None, false);
        assert_eq!([bets[0].taken[2], bets[1].taken[2]], [Some(0.0), Some(1.0)]);
    }
}
