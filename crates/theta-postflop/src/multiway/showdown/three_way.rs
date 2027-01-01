//! Three players, while learning: an end of the hand counted by how much the pairs of the two opponents' hands weigh that share no card. `pairs.rs`
//! keeps that while hands enter one by one, and reads it for the traverser's hand in a fixed number of steps. Formulas: docs/reference/multiway.md, "Three
//! players, many hands".
//!
//! Who uses what:
//!
//! - The other kernels for three players (`sweep_u`, `two_way`, `semi`, `folded_showdown`, `lanes.rs`) go through every opponent's hand that touches the traverser's, for four ends
//!   of a hand at once. `ends_by_pairs` says when this one is quicker. What is reported (EVs, gains) always comes from those, in f64.
//! - For prizes and bounties the order of the two opponents' hands counts too: `by_order.rs`.
//! - The walk through the strengths, side pots and ties are the four-player count's (`four.rs`).
//!
//! Made from GTOpen like the table (`pairs.rs`, whose header has the source, the licence and what was changed).

use super::by_order::{Counts, OrderedPairs, Walk, Worth};
use super::four::{count_prizes, prizes};
use super::live::AllHands;
use super::pairs::{F32Pairs, Pairs};
use super::{is_one_number, snap, Route, Terminal};
use std::cell::RefCell;

/// Values this small beside the product of both ranges and the largest payoff are rounding noise, and count as exactly 0: a
/// hand whose every deal is blocked must not learn from noise. (An f32 rounds by 6e-8, and a value is a sum of many.) A hand that blocks all but a millionth of
/// what the opponents hold learns nothing here either. It is dealt against them that seldom, so however it plays costs at most a millionth of the
/// largest payoff; what it is worth is measured by the kernels that count it exactly.
const NOISE: f64 = 1e-6;

/// From so many hands of the two opponents together, at most so many ends of a hand go by pairs.
type Limits = &'static [(usize, usize)];
/// Measured within solves (results/three_way_pairs_2027-01-01, "An end by kind"): a sweep of `lanes.rs` takes the same time however few of its four places are
/// filled, and goes through hands that are not there any more; one end by pairs takes, with 150 and with 400 hands each, this part of a full sweep: all three in
/// for chips 0.23 and 0.22, for prizes 0.19 and 0.11; one opponent folded 0.45 and 0.3, and where the payoff is one number 0.4 and 0.2; the traverser folded,
/// for prizes, 0.2 and 0.1.
const THREE_IN: Limits = &[(250, 4), (80, 3)];
const THREE_IN_FOR_PRIZES: Limits = &[(250, 4), (160, 2)];
const ONE_FOLDED: Limits = &[(700, 3), (250, 2), (150, 1)];
const ONE_NUMBER: Limits = &[(700, 4), (250, 2), (150, 1)];
const TRAVERSER_FOLDED: Limits = &[(160, 4), (80, 2)];

impl Terminal<'_> {
    /// How many ends of a hand with this kernel, that could share a sweep of `lanes.rs`, are quicker one by one with
    /// `eval_by_pairs`. `opponents_hands`: how many hands the two opponents hold together.
    pub(in crate::multiway) fn ends_by_pairs(route: &Route, opponents_hands: usize) -> usize {
        let limits = match *route {
            Route::Sweep { .. } => THREE_IN,
            Route::Semi { .. } => THREE_IN_FOR_PRIZES,
            Route::TwoWay { om, .. } if is_one_number(&om) => ONE_NUMBER,
            Route::TwoWay { .. } => ONE_FOLDED,
            Route::Folded { .. } => TRAVERSER_FOLDED,
            _ => &[],
        };
        let most = limits.iter().find(|(from, _)| opponents_hands >= *from);
        most.map_or(0, |&(_, ends)| ends)
    }

    /// What `eval_routed` gives for three players, to about 1e-7 of the largest payoff times what the opponents hold: for learning, as the
    /// regrets it ends up in are kept coarser still (16 bits).
    pub(in crate::multiway) fn eval_by_pairs(&self, route: &Route, out: &mut [f32]) {
        // The payoff by the classes of the two opponents' hands, the lower seat's first; none where only their order matters.
        let by_class = match *route {
            Route::Sweep { u, .. } => Some(u),
            // Only the live opponent's class matters.
            Route::TwoWay { l, d, om } if l < d => Some(om.map(|pay| [pay; 3])),
            Route::TwoWay { om, .. } => Some([om; 3]),
            Route::Semi { w, .. } => Some(w.by_class),
            Route::Folded { .. } => None,
            _ => unreachable!("`ends_by_pairs` is 0 for other kernels"),
        };
        BUFFERS.with_borrow_mut(|buffers| {
            buffers.start(self);
            if let Some(pays) = by_class {
                buffers.add_by_class(self, pays);
            }
            // (Worth by where the waiting hand stands. The first opponent's is called b elsewhere, the second's c.)
            let largest = match *route {
                Route::Semi { w, .. } => {
                    buffers.add_by_order(Walk::Up, Counts::Before, w.below, 0.0);
                    buffers.add_by_order(Walk::Down, Counts::Before, w.above, 0.0);
                    w.max()
                }
                Route::Folded {
                    u: [first_wins, tie, second_wins],
                    ..
                } => {
                    // Either's hands can wait; those that arrive cost the work.
                    let [first, second] = [0, 1].map(|i| buffers.hands.theirs[i].len());
                    let walk = if second < first { Walk::Down } else { Walk::Up };
                    buffers.add_by_order(walk, Counts::All, [first_wins, tie], second_wins);
                    first_wins.abs().max(tie.abs()).max(second_wins.abs())
                }
                _ => by_class.as_ref().map_or(0.0, |pays| {
                    pays.as_flattened()
                        .iter()
                        .fold(0.0, |most, pay| pay.abs().max(most))
                }),
            };
            buffers.finish(largest, out);
        });
    }
}

/// What a thread keeps from one end to the next (buffers only).
struct Buffers {
    pairs: Box<F32Pairs>,
    ordered: Box<OrderedPairs>,
    hands: AllHands,
    values: Vec<f64>,
    left: Vec<f64>,
}

impl Buffers {
    fn start(&mut self, end: &Terminal) {
        self.hands.read(end);
        for by_hand in [&mut self.values, &mut self.left] {
            by_hand.clear();
            by_hand.resize(self.hands.mine.len(), 0.0);
        }
    }

    fn add_by_class(&mut self, end: &Terminal, pays: [[f64; 3]; 3]) {
        // (The third opponent's class changes nothing. The payoffs come from f32.)
        let pays = std::array::from_fn(|i| pays[i / 9][i / 3 % 3] as f32);
        let (base, prizes) = prizes(&pays, end.in_hand());
        count_prizes(
            &mut *self.pairs,
            &prizes,
            &self.hands,
            &mut self.values,
            &mut self.left,
        );
        for (value, left) in self.values.iter_mut().zip(&self.left) {
            *value += base * left;
        }
    }

    /// Adds, for each pair, `stronger` where the first opponent's hand is the stronger one, `tied`, or `weaker`.
    fn add_by_order(
        &mut self,
        walk: Walk,
        counts: Counts,
        [stronger, tied]: [f64; 2],
        weaker: f64,
    ) {
        if [stronger, tied, weaker] == [0.0; 3] {
            return;
        }
        let worth = Worth {
            ahead: weaker,
            tied,
            passed: stronger,
        };
        let [first, second, _] = &self.hands.theirs;
        // On the way up the second's hands wait and the first's pass them; on the way down the first's wait.
        let waiting_and_arriving = match walk {
            Walk::Up => [&second[..], &first[..]],
            Walk::Down => [&first[..], &second[..]],
        };
        self.ordered.add(
            walk,
            counts,
            worth,
            waiting_and_arriving,
            &self.hands.mine,
            &mut self.values,
        );
    }

    /// The values, 0 where they are rounding noise of payoffs up to `largest`.
    fn finish(&self, largest: f64, out: &mut [f32]) {
        let held = |i: usize| self.hands.theirs[i].iter().map(|h| h.reach).sum::<f64>();
        let noise = NOISE * largest * held(0) * held(1);
        for (out, value) in out.iter_mut().zip(&self.values) {
            *out = snap(*value, noise) as f32;
        }
    }
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers {
        pairs: Pairs::new(),
        ordered: OrderedPairs::new(),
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
        use crate::multiway::showdown::SemiWeights;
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
            let [below, above] = [pays[1], pays[2]].map(|pay| [pay[0], pay[1]]);
            let w = SemiWeights {
                by_class: pays,
                below,
                above,
            };
            let routes = [
                (None, Route::Sweep { j, k, u: pays }),
                (None, Route::Semi { j, k, w }),
                (Some(traverser), Route::Folded { j, k, u: pays[1] }),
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
