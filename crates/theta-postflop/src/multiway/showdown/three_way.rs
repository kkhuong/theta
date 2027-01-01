//! Three players and chips, while learning: an end of the hand counted by how much the pairs of the two opponents' hands weigh that share no card. `pairs.rs`
//! keeps that while hands enter one by one, and reads it for the traverser's hand in a fixed number of steps. Formulas: docs/reference/multiway.md, "Three
//! players, many hands".
//!
//! Who uses what:
//!
//! - The other kernels for three players (`sweep_u`, `two_way`, `lanes.rs`) go through every opponent's hand that touches the traverser's, for four ends
//!   of a hand at once. `ends_by_pairs` says when this one is quicker. What is reported (EVs, gains) always comes from those, in f64.
//! - The walk through the strengths, side pots and ties are the four-player count's (`four.rs`).
//!
//! Made from GTOpen like the table (`pairs.rs`, whose header has the source, the licence and what was changed).

use super::four::{count_prizes, prizes};
use super::live::AllHands;
use super::pairs::{F32Pairs, Pairs};
use super::{snap, Route, Terminal};
use std::cell::RefCell;

/// Values this small beside the product of both ranges and the largest payoff are rounding noise, and count as exactly 0: a
/// hand whose every deal is blocked must not learn from noise. (An f32 rounds by 6e-8, and a value is a sum of many.)
const NOISE: f64 = 1e-6;

/// From so many hands of the two opponents together, at most so many ends of a hand go by pairs.
type Limits = &'static [(usize, usize)];
/// All three in, and one folded. Measured (results/three_way_pairs_2027-01-01): a sweep of `lanes.rs` takes the same time however
/// few of its four places are filled, and one end by pairs takes, with 40, 150 and 400 hands each, 0.4, 0.3 and 0.2 of it with all three in, and 1.0, 0.6
/// and 0.4 with one folded.
const THREE_IN: Limits = &[(300, 4), (80, 3)];
const ONE_FOLDED: Limits = &[(350, 2), (150, 1)];

impl Terminal<'_> {
    /// How many ends of a hand with this kernel, that could share a sweep of `lanes.rs`, are quicker one by one with
    /// `eval_by_pairs`. `opponents_hands`: how many hands the two opponents hold together.
    pub(in crate::multiway) fn ends_by_pairs(route: &Route, opponents_hands: usize) -> usize {
        let limits = match route {
            Route::Sweep { .. } => THREE_IN,
            Route::TwoWay { .. } => ONE_FOLDED,
            _ => &[],
        };
        let most = limits.iter().find(|(from, _)| opponents_hands >= *from);
        most.map_or(0, |&(_, ends)| ends)
    }

    /// What `eval_routed` gives for three players and chips, to about 1e-7 of the pot times what the opponents hold: for learning, as the
    /// regrets it ends up in are kept coarser still (16 bits).
    pub(in crate::multiway) fn eval_by_pairs(&self, route: &Route, out: &mut [f32]) {
        // The payoff by the classes of the two opponents' hands, the lower seat's first.
        let pay = |one: usize, two: usize| match *route {
            Route::Sweep { u, .. } => u[one][two],
            // Only the live opponent's class matters.
            Route::TwoWay { l, d, om } => om[if l < d { one } else { two }],
            _ => unreachable!("`ends_by_pairs` is 0 for other kernels"),
        };
        // (The third opponent's class changes nothing. The payoffs come from f32.)
        let pays = std::array::from_fn(|i| pay(i / 9, i / 3 % 3) as f32);
        let (base, prizes) = prizes(&pays, self.in_hand());
        BUFFERS.with_borrow_mut(|buffers| {
            let Buffers {
                pairs,
                hands,
                values,
                left,
            } = buffers;
            hands.read(self);
            for by_hand in [&mut *values, &mut *left] {
                by_hand.clear();
                by_hand.resize(hands.mine.len(), 0.0);
            }
            count_prizes(&mut **pairs, &prizes, hands, values, left);
            let largest_pay = pays.iter().fold(0f32, |most, pay| most.max(pay.abs()));
            let noise = NOISE * f64::from(largest_pay) * pairs.range[0].all * pairs.range[1].all;
            for (out, (value, left)) in out.iter_mut().zip(values.iter().zip(left)) {
                *out = snap(value + base * *left, noise) as f32;
            }
        });
    }
}

/// What a thread keeps from one end to the next (buffers only).
struct Buffers {
    pairs: Box<F32Pairs>,
    hands: AllHands,
    values: Vec<f64>,
    left: Vec<f64>,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers {
        pairs: Pairs::new(),
        hands: AllHands::default(),
        values: vec![],
        left: vec![],
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the lists of touching hands (`sweep_u`, `two_way`: f64, themselves held against every deal): within 2e-7 of the largest
    /// payoff times what the opponents hold, and exactly 0 where that is 0. Any payoffs, ties, blocked hands, each player asked, each folded.
    #[test]
    fn the_same_as_by_touching_hands() {
        use crate::multiway::showdown::tests::{random_pays, RandomRiver};
        let mut seed = 0x2027_0102_u64;
        for case in 0..120 {
            let river = RandomRiver::new(&mut seed);
            let pays = random_pays(&mut seed);
            let traverser = case % 3;
            let [first, second] = [[1, 2], [0, 2], [0, 1]][traverser];
            let (j, k) = (first as u8, second as u8);
            let one_in = |live: u8, folded: u8, om: [f64; 3]| {
                (
                    Some(usize::from(folded)),
                    Route::TwoWay {
                        l: live,
                        d: folded,
                        om,
                    },
                )
            };
            let routes = [
                (None, Route::Sweep { j, k, u: pays }),
                one_in(j, k, pays[0]),
                one_in(k, j, pays[0]),
                one_in(k, j, [7.0; 3]),
            ];
            let weight = |p: usize| river.reach[p].iter().map(|&x| f64::from(x)).sum::<f64>();
            // (No payoff of these is larger than 120.)
            let within = 2e-7 * 120.0 * weight(first) * weight(second);
            for (folded, route) in routes {
                let folded: [bool; 3] = std::array::from_fn(|p| folded == Some(p));
                river.end(traverser, &folded, case % 2 == 0, |end| {
                    let hands = river.hands[traverser].len();
                    let (mut by_hands, mut by_pairs) =
                        (vec![f32::NAN; hands], vec![f32::NAN; hands]);
                    end.eval_routed(&route, &mut by_hands);
                    end.eval_by_pairs(&route, &mut by_pairs);
                    for (hand, (x, y)) in by_pairs.iter().zip(&by_hands).enumerate() {
                        // (The f32 result itself is rounded.)
                        let within = within + f64::from(y.abs()) * f64::from(f32::EPSILON);
                        let apart = (f64::from(*x) - f64::from(*y)).abs();
                        assert!(
                            apart <= within,
                            "case {case}, {route:?}, hand {hand}: {x} and {y}"
                        );
                        assert!(
                            *y != 0.0 || *x == 0.0,
                            "case {case}, hand {hand}: {x} is noise"
                        );
                    }
                });
            }
        }
    }
}
