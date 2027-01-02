//! Which hands take an action when it is set to a share of the range: the one rule of a nodelock to frequencies (`postflop_lock`), whether one
//! action's is set or several. The app shows what this gives (`preview`); it ranks nothing itself.
//!
//! **The range gives up as little EV as it can for every action to have its share.** The fold is one action like the others; the actions that are
//! not set are taken by whoever likes them best; a hand that never folds does not. Suit twins take the same. EV is a hand's own, as it stands on
//! the screen: one that meets fewer of the other player's hands (blockers) counts as much as any other.
//!
//! Against a bet hardly ever made the folds are given out before the rest, by what the call is worth (`call_value`): the EVs of the solve say
//! little there.
//!
//! Why all at once: one action after the other goes wrong. By the largest gain over the next best, a hand whose call and raise are worth the same
//! comes last and folds (AsAc). Folds first, a hand is held against a raise that is set to 0 %, and the one that could only call well folds.

/// A hand of the decision.
pub(crate) struct Hand {
    /// Its place among the 1326.
    pub at: usize,
    /// The place of the first of its suit twins (its own: it has none before it).
    pub first_twin: usize,
    /// How much of it is in the range there.
    pub weight: f64,
    /// What each action is worth to it, as the app shows it: against a hand it meets (not times how many it meets). None: no EV is known.
    pub worth: Vec<Option<f64>>,
    /// Against a bet hardly ever made: what its call is worth over its fold (`call_value`), which then says who folds.
    pub call_over_fold: Option<f64>,
    /// Nothing in the other player's range beats it (`lock::unbeaten_at`).
    pub never_folds: bool,
}

/// What a hand takes of the actions whose share is set; the rest of it is free for the others.
pub(crate) struct Given {
    /// The hand's place among those asked about.
    pub hand: usize,
    /// Per action, a share of the time. None: not set.
    pub taken: Vec<Option<f64>>,
}

/// Typed shares may add up to this much more or less than 1 (rounded percentages); they are made to fit.
const SUM_MAY_BE_OFF: f64 = 0.01;

/// The shares typed for a decision with this many `actions` (None: left to the others), made to add up. None: they are not shares of one range.
pub(crate) fn fitted(asked: &[Option<f64>], actions: usize) -> Option<Vec<Option<f64>>> {
    let sum: f64 = asked.iter().flatten().sum();
    let all_set = asked.iter().all(Option::is_some);
    let shares = asked
        .iter()
        .flatten()
        .all(|share| (0.0..=1.0).contains(share));
    let adds_up = sum <= 1.0 + SUM_MAY_BE_OFF && !(all_set && sum < 1.0 - SUM_MAY_BE_OFF);
    let scale = if all_set || sum > 1.0 { sum } else { 1.0 };
    let fits = asked.len() == actions && shares && adds_up;
    fits.then(|| {
        asked
            .iter()
            .map(|share| share.map(|share| share / scale))
            .collect()
    })
}

/// The worth of an action nobody has an EV for, where another one has: below any that there is.
const WORTH_UNKNOWN: f64 = -1e12;

/// The worth of a fold to a hand that never folds: below all others.
const WORTH_NEVER: f64 = -1e13;

/// Less than this share of the range is nothing.
const NOTHING: f64 = 1e-12;

/// The hands that take each action for the range to take it as often as `asked` (a share of the range per action; None: not set). `fold`: the
/// fold's place among the actions. `rare_bet`: the bet faced is hardly ever made, and the hands say `call_over_fold`.
pub(crate) fn give_out(
    hands: &[Hand],
    asked: &[Option<f64>],
    fold: Option<usize>,
    rare_bet: bool,
) -> Vec<Given> {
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
    // Suit twins are given out as one hand.
    let mut firsts: Vec<usize> = hands.iter().map(|hand| hand.first_twin).collect();
    firsts.sort_unstable();
    firsts.dedup();
    let of_twins = |hand: &Hand| firsts.partition_point(|&first| first < hand.first_twin);
    let mut twins = Twins {
        hand: vec![None; firsts.len()],
        weight: vec![0.0; firsts.len()],
    };
    for hand in hands {
        twins.hand[of_twins(hand)].get_or_insert(hand);
        twins.weight[of_twins(hand)] += hand.weight.max(0.0);
    }
    let of_each: Vec<&Hand> = twins.hand.into_iter().flatten().collect();
    let weight = twins.weight;
    let all: f64 = weight.iter().sum();
    let mut left = weight.clone();
    let mut given = vec![vec![0.0; asked.len()]; of_each.len()];
    let folds_first = fold
        .filter(|&fold| folds_go_by_the_call(&asked, fold, rare_bet))
        .and_then(|fold| Some((fold, asked[fold]?)));
    if let Some((fold, share)) = folds_first {
        let gains: Vec<f64> = of_each
            .iter()
            .map(|hand| hand.call_over_fold.map_or(f64::NEG_INFINITY, |call| -call))
            .collect();
        let may: Vec<f64> = of_each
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
    let to_give: Vec<Option<f64>> = asked
        .iter()
        .enumerate()
        .map(|(k, share)| {
            share
                .filter(|_| folds_first.is_none_or(|(fold, _)| fold != k))
                .map(|share| share * all)
        })
        .collect();
    let open: Vec<usize> = (0..asked.len())
        .filter(|&action| asked[action].is_none())
        .collect();
    share_out(&of_each, &to_give, &open, fold, &mut left, &mut given);
    let part = |hand: &Hand, action: usize| {
        let twins = of_twins(hand);
        if weight[twins] > 0.0 {
            given[twins][action] / weight[twins]
        } else {
            0.0
        }
    };
    let taken = |hand: &Hand| {
        asked
            .iter()
            .enumerate()
            .map(|(action, share)| share.map(|_| part(hand, action)))
            .collect()
    };
    hands
        .iter()
        .enumerate()
        .map(|(at, hand)| Given {
            hand: at,
            taken: taken(hand),
        })
        .collect()
}

/// Whether the folds are given out first and by the call alone: where they are set, against a bet hardly ever made. The EVs of the solve, by which all
/// the rest goes, are against the few hands its first iterations left behind that bet.
pub(crate) fn folds_go_by_the_call(asked: &[Option<f64>], fold: usize, rare_bet: bool) -> bool {
    rare_bet && asked[fold].is_some()
}

/// The hands of a range by their suit twins: the first of each, and how much there is of them together.
struct Twins<'a> {
    hand: Vec<Option<&'a Hand>>,
    weight: Vec<f64>,
}

/// Gives each action what it is `to_give` of the hands' `left` (None: not set, or given out before). `open`: the actions that are not set.
fn share_out(
    hands: &[&Hand],
    to_give: &[Option<f64>],
    open: &[usize],
    fold: Option<usize>,
    left: &mut [f64],
    given: &mut [Vec<f64>],
) {
    let never = |hand: &Hand, action: usize| hand.never_folds && Some(action) == fold;
    let known = |action: usize| hands.iter().any(|hand| hand.worth[action].is_some());
    let may_take = |action: usize, left: &[f64]| {
        hands
            .iter()
            .zip(left)
            .filter(|(hand, _)| !never(hand, action))
            .map(|(_, left)| left)
            .sum::<f64>()
    };
    // An action nobody has an EV for says nothing of who would take it first: every hand takes it as often.
    for (action, amount) in (0..to_give.len())
        .filter(|&action| !known(action))
        .filter_map(|action| Some((action, to_give[action]?)))
    {
        let part = (amount / may_take(action, left).max(NOTHING)).min(1.0);
        for (hand, left) in left
            .iter_mut()
            .enumerate()
            .filter(|(hand, _)| !never(hands[*hand], action))
        {
            given[hand][action] = part * *left;
            *left -= part * *left;
        }
    }
    // (No more folds than there are hands that may.)
    let places: Vec<(usize, f64)> = (0..to_give.len())
        .filter(|&action| known(action))
        .filter_map(|action| Some((action, to_give[action]?.min(may_take(action, left)))))
        .collect();
    // The actions that are not set are one place more, worth the best of them. Without one it holds what the hands that never fold leave over,
    // which goes to the best action there is.
    let more: Vec<usize> = if open.is_empty() {
        places.iter().map(|place| place.0).collect()
    } else {
        open.to_vec()
    };
    let best = |hand: &Hand| {
        let may = more.iter().filter(|&&action| !never(hand, action));
        may.filter_map(|&action| Some((action, hand.worth[action]?)))
            .reduce(|x, y| if y.1 > x.1 { y } else { x })
    };
    let worth_of = |hand: &Hand, action: usize| {
        if never(hand, action) {
            WORTH_NEVER
        } else {
            hand.worth[action].unwrap_or(WORTH_UNKNOWN)
        }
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
                .map(|&(action, _)| worth_of(hand, action))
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
            let any = places
                .iter()
                .find(|place| !never(hands[hand], place.0))
                .copied();
            if let Some((action, _)) = best(hands[hand]).or(any) {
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
    let nothing = NOTHING * all;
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
            first_twin: at,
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

    /// Calls too much and never raises: a hand is not held against the raise it is not to make. The first would raise and loses 20 by a call, the
    /// second loses 1 by it: the second calls.
    #[test]
    fn a_hand_is_not_held_against_an_action_that_is_set_to_nothing() {
        let hands = [
            known(0, 1.0, &[0.0, -20.0, 0.5]),
            known(1, 1.0, &[0.0, -1.0, -40.0]),
        ];
        assert_eq!(
            mixes(&hands, &[0.5, 0.5, 0.0], Some(0)),
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
        );
    }

    /// One number with the rest left to the hands, and the numbers that come of it all set: as little is given up.
    #[test]
    fn one_number_and_what_comes_of_it_all_set_lose_the_same() {
        let mut rng = Rng(7);
        for round in 0..60 {
            let hands = random(&mut rng, 40, 3);
            let set = round % 3;
            let asked: Vec<Option<f64>> = (0..3).map(|k| (k == set).then_some(0.45)).collect();
            let one: Vec<Vec<f64>> = give_out(&hands, &asked, Some(0), false)
                .iter()
                .map(|given| {
                    let worth = |k: usize| hands[given.hand].worth[k].unwrap();
                    let best = (0..3)
                        .filter(|&k| k != set)
                        .reduce(|x, y| if worth(y) > worth(x) { y } else { x })
                        .unwrap();
                    let taken = given.taken[set].unwrap();
                    (0..3)
                        .map(|k| {
                            if k == set {
                                taken
                            } else if k == best {
                                1.0 - taken
                            } else {
                                0.0
                            }
                        })
                        .collect()
                })
                .collect();
            let all: f64 = hands.iter().map(|hand| hand.weight).sum();
            let shares: Vec<Option<f64>> = (0..3)
                .map(|k| {
                    Some(
                        hands
                            .iter()
                            .zip(&one)
                            .map(|(hand, mix)| hand.weight * mix[k])
                            .sum::<f64>()
                            / all,
                    )
                })
                .collect();
            let several: Vec<Vec<f64>> = give_out(&hands, &shares, Some(0), false)
                .into_iter()
                .map(|given| given.taken.into_iter().map(Option::unwrap).collect())
                .collect();
            assert!(
                (lost(&hands, &one) - lost(&hands, &several)).abs() < 1e-6,
                "{} and {}",
                lost(&hands, &one),
                lost(&hands, &several)
            );
        }
    }

    /// Suit twins take the same, also the one on whom the number runs out.
    #[test]
    fn suit_twins_take_the_same() {
        let mut hands = vec![
            known(0, 1.0, &[0.0, 1.0, 0.0]),
            known(1, 1.0, &[0.0, 5.0, 3.0]),
            known(2, 1.0, &[0.0, 1.0, 0.0]),
            known(3, 1.0, &[0.0, 9.0, 8.0]),
        ];
        hands[2].first_twin = 0;
        for shares in [[0.25, 0.75, 0.0], [0.1, 0.5, 0.4]] {
            let mixes = mixes(&hands, &shares, Some(0));
            assert_eq!(mixes[0], mixes[2]);
            assert_eq!(shares_taken(&hands, &mixes), shares);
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
                    first_twin: at,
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

    /// After "always check" nobody has an EV of the bets.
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

    /// A hand without an EV of the action comes last.
    #[test]
    fn a_hand_without_an_ev_comes_last() {
        for worth in [[None, None, None], [Some(0.0), Some(1.0), None]] {
            let hands = [hand(0, 1.0, &worth), known(1, 1.0, &[0.0, 50.0, 1.0])];
            let bets = give_out(&hands, &[None, None, Some(0.5)], None, false);
            assert_eq!([bets[0].taken[2], bets[1].taken[2]], [Some(0.0), Some(1.0)]);
        }
    }
}
