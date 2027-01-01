//! The pairs of two opponents' hands: how much weight the pairs have that share no card, kept up to date while hands enter
//! one by one, and read for the traverser's hand in a fixed number of steps. `Terminal::sweep_pairs` counts three-player
//! showdowns with it, by the same walk through the strengths as four players' (`four.rs`).
//!
//! An example. The traverser holds As Ks. The first opponent has Qh Qd or As Qs, the second Qh Jh or 9c 9d, each with
//! weight 1. Of the 2 x 2 pairs one holds the Qh twice and two the As: one is left, Qh Qd with 9c 9d.
//!
//! The pairs are never listed: 400 hands each are 160,000. Beside the traverser's cards a and b their weight is
//!
//! - all of the first's hands without a and b times all of the second's without a and b,
//! - less, for each other card c, the first's hands with c times the second's with c (`a` and `b` taken out of both),
//! - plus the hands both can hold, which share two cards and were taken off twice.
//!
//! Multiplied out, nothing is left to add up over c but sums that hang on no card (`touching`), on one card of the traverser's
//! (`through`) or on both (`crossed`). A hand that enters changes these by three rows of 52 numbers; the traverser's hand
//! reads about ten. The older way (`sweep_u`) keeps less and goes, for each of the traverser's hands, through every
//! opponent's hand that touches it, but does so for four ends of a hand at once (`lanes.rs`). `ends_by_pairs` says which is quicker.
//!
//! Formulas: docs/reference/multiway.md, "Three players, many hands".
//!
//! Made from GTOpen, https://github.com/MatthewPDingle/GTOpen, by MatthewPDingle: crates/solver/src/multiway/pairs.rs at commit
//! 9d951ccdb831397b8b1d05d1f6d3a032381bd7d0 (version 1.133.1), licensed under the Apache License, Version 2.0
//! (third_party/GTOpen/LICENSE). Changed by Theta: every name; the tables' layout (rows of 52 numbers in groups, without padding to 64); the walk through the
//! strengths, which is the one of our other sweeps; what counts as rounding noise; when it is used (`ends_by_pairs`); and the tests. What GTOpen's file does
//! for tournament prizes is not here.

use super::four::{count_prizes, prizes, DealCounter};
use super::live::{AllHands, LiveHand, CARDS};
use super::{snap, Route, Terminal, SNAP};
use crate::multiway::river::Purpose;
use std::cell::RefCell;
use std::ops::{Add, Mul};

/// So many numbers are added and multiplied in one step: as many f32 as a vector register holds.
const GROUP: usize = 8;
/// Groups in a row of a number for each card. (52 cards: four places at the end are never used.)
const GROUPS: usize = CARDS.div_ceil(GROUP);

/// What the tables are kept in. f32 is a third quicker: twice as many numbers at once, and the three tables fit the processor's
/// first cache.
pub(super) trait Number: Copy + Add<Output = Self> + Mul<Output = Self> + 'static {
    const ZERO: Self;
    /// Values this small beside the product of both ranges and the largest payoff are rounding noise, and count as exactly 0: a
    /// hand whose every deal is blocked must not learn from noise.
    const NOISE: f64;
    fn of(x: f64) -> Self;
    fn wide(self) -> f64;
}

impl Number for f32 {
    const ZERO: f32 = 0.0;
    /// (Each sum rounds by 6e-8.)
    const NOISE: f64 = 1e-6;
    fn of(x: f64) -> f32 {
        x as f32
    }
    fn wide(self) -> f64 {
        self.into()
    }
}

impl Number for f64 {
    const ZERO: f64 = 0.0;
    const NOISE: f64 = SNAP;
    fn of(x: f64) -> f64 {
        x
    }
    fn wide(self) -> f64 {
        self
    }
}

/// A number for each card. Aligned to a cache line: with rows across two lines a showdown took half as long again.
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Row<T>([[T; GROUP]; GROUPS]);
/// A number for each two cards.
type Grid<T> = [Row<T>; CARDS];

// (Whole groups in, whole groups out: written so, the compiler makes each of these one instruction.)
#[inline(always)]
fn plus<T: Number>(x: [T; GROUP], y: [T; GROUP]) -> [T; GROUP] {
    std::array::from_fn(|i| x[i] + y[i])
}

#[inline(always)]
fn times<T: Number>(x: [T; GROUP], by: T) -> [T; GROUP] {
    x.map(|x| x * by)
}

impl<T: Number> Row<T> {
    const ZERO: Row<T> = Row([[T::ZERO; GROUP]; GROUPS]);

    #[inline(always)]
    fn at(&self, card: usize) -> f64 {
        self.0.as_flattened()[card].wide()
    }

    #[inline(always)]
    fn gain(&mut self, card: usize, by: f64) {
        let number = &mut self.0.as_flattened_mut()[card];
        *number = *number + T::of(by);
    }
}

/// One opponent's hands as far as they are in. (`Holdings` of the four-player counts in a table without more, of f32 or f64, that lies beside the others.)
struct HeldHands<T> {
    /// At (a, b) and (b, a) the weight of the hand {a, b}.
    weight: Grid<T>,
    /// The weight of the hands with this card.
    by_card: [f64; CARDS],
    /// The weight of all hands.
    all: f64,
}

impl<T: Number> HeldHands<T> {
    const EMPTY: HeldHands<T> = HeldHands {
        weight: [Row::ZERO; CARDS],
        by_card: [0.0; CARDS],
        all: 0.0,
    };

    /// The hand of these two cards gains `weight`.
    #[inline(always)]
    fn add(&mut self, (first, second): (usize, usize), weight: f64) {
        self.weight[first].gain(second, weight);
        self.weight[second].gain(first, weight);
        self.by_card[first] += weight;
        self.by_card[second] += weight;
        self.all += weight;
    }

    /// The weight of his hands by which of the traverser's cards a and b they hold.
    #[inline(always)]
    fn split(&self, (a, b): (usize, usize)) -> Split {
        let both = self.weight[a].at(b);
        let (only_a, only_b) = (self.by_card[a] - both, self.by_card[b] - both);
        Split {
            neither: self.all - only_a - only_b - both,
            only_a,
            only_b,
            both,
        }
    }
}

struct Split {
    neither: f64,
    only_a: f64,
    only_b: f64,
    both: f64,
}

/// Two opponents' hands as far as they are in. (`DealCounter` has room for three: nobody is in the third seat.)
pub(super) struct PairSums<T> {
    range: [HeldHands<T>; 2],
    /// What hands that share a card take from the product of all hands, and the hands both can hold give back.
    touching: f64,
    /// By card a: what of `touching` goes through hands with a, and so must be left alone beside a.
    through: Row<T>,
    /// The same for the entering hands' own two cards. (Apart: a number that is written alone and then read in a whole register
    /// makes the processor wait.)
    through_own: [f64; CARDS],
    /// At (a, b): over the other cards c, the weight of one opponent's {b, c} times the other's {a, c}. Beside {a, b} both directions
    /// count; an entering hand writes the two rows it has anyway.
    crossed: Grid<T>,
}

impl<T: Number> PairSums<T> {
    /// (In one piece: the tables are read together.)
    pub(super) fn new() -> Box<PairSums<T>> {
        Box::new(PairSums {
            range: [const { HeldHands::EMPTY }; 2],
            touching: 0.0,
            through: Row::ZERO,
            through_own: [0.0; CARDS],
            crossed: [Row::ZERO; CARDS],
        })
    }

    /// The hand of these two cards of an opponent gains `weight`.
    #[inline(always)]
    fn add_weight(&mut self, opponent: usize, (first, second): (usize, usize), weight: f64) {
        let other = &self.range[1 - opponent];
        if other.all != 0.0 {
            // The other opponent's hands with the one card and with the other: these, and no more, make a pair with this hand that shares a card.
            let (with_first, with_second) = (&other.weight[first], &other.weight[second]);
            let Ok([crossed_first, crossed_second]) =
                self.crossed.get_disjoint_mut([first, second])
            else {
                unreachable!("a hand has two cards")
            };
            let narrow = T::of(weight);
            for group in 0..GROUPS {
                let by_first = times(with_first.0[group], narrow);
                let by_second = times(with_second.0[group], narrow);
                self.through.0[group] = plus(self.through.0[group], plus(by_first, by_second));
                crossed_first.0[group] = plus(crossed_first.0[group], by_second);
                crossed_second.0[group] = plus(crossed_second.0[group], by_first);
            }
            let same_hand = with_first.at(second);
            self.through_own[first] += weight * (other.by_card[second] - 2.0 * same_hand);
            self.through_own[second] += weight * (other.by_card[first] - 2.0 * same_hand);
            self.touching += weight * (same_hand - other.by_card[first] - other.by_card[second]);
        }
        self.range[opponent].add((first, second), weight);
    }

    /// The largest value that is only rounding noise, where no payoff is larger than `largest_pay`.
    pub(super) fn noise(&self, largest_pay: f64) -> f64 {
        T::NOISE * largest_pay * self.range[0].all * self.range[1].all
    }

    /// The weight of the pairs without the cards a and b.
    #[inline(always)]
    fn beside(&self, (a, b): (usize, usize)) -> f64 {
        let [one, two] = [&self.range[0], &self.range[1]].map(|range| range.split((a, b)));
        // (All of the one times all of the other, less what shares only a card of the traverser's, which the sums below take off again.)
        let product = (one.neither * two.neither + one.only_a * two.only_a)
            + (one.only_b * two.only_b + one.both * two.both);
        let crossed = self.crossed[a].at(b) + self.crossed[b].at(a);
        let through = |c: usize| self.through.at(c) + self.through_own[c];
        product + self.touching + (through(a) + through(b) - crossed)
    }
}

impl<T: Number> DealCounter for PairSums<T> {
    fn clear(&mut self) {
        for range in &mut self.range {
            range.weight.fill(Row::ZERO);
            range.by_card = [0.0; CARDS];
            range.all = 0.0;
        }
        self.touching = 0.0;
        self.through = Row::ZERO;
        self.through_own = [0.0; CARDS];
        self.crossed.fill(Row::ZERO);
    }

    #[inline(always)]
    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        self.add_weight(opponent, hand.cards(), part * hand.reach);
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if self.range.iter().all(|range| range.all != 0.0) {
            for hand in hands {
                values[hand.at as usize] += pay * self.beside(hand.cards());
            }
        }
    }
}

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
    pub fn ends_by_pairs(route: &Route, opponents_hands: usize) -> usize {
        let limits = match route {
            Route::Sweep { .. } => THREE_IN,
            Route::TwoWay { .. } => ONE_FOLDED,
            _ => &[],
        };
        let most = limits.iter().find(|(from, _)| opponents_hands >= *from);
        most.map_or(0, |&(_, ends)| ends)
    }

    /// What `eval_routed` gives for three players and chips: to `Measure` up to the last digit of an f32, to `Learn` to about 1e-7 of the
    /// pot times what the opponents hold (in f32, as the regrets it ends up in are kept coarser still, in 16 bits).
    pub(in crate::multiway) fn eval_by_pairs(&self, route: &Route, purpose: Purpose, out: &mut [f32]) {
        let pays = match *route {
            Route::Sweep { u, .. } => u,
            // Only the live opponent's class matters; the lower seat's comes first.
            Route::TwoWay { l, d, om } if l < d => om.map(|pay| [pay; 3]),
            Route::TwoWay { om, .. } => [om; 3],
            _ => unreachable!("`ends_by_pairs` is 0 for other kernels"),
        };
        BUFFERS.with_borrow_mut(|Buffers { learn, measure, hands, values, left }| {
            hands.read(self);
            match purpose {
                Purpose::Learn => self.sweep_by_pairs(&pays, &mut **learn, hands, [values, left], out),
                Purpose::Measure => self.sweep_by_pairs(&pays, &mut **measure, hands, [values, left], out),
            }
        });
    }

    /// The sweep of four players (`four.rs`) over two opponents. `pays`: by the classes of their hands.
    fn sweep_by_pairs<T: Number>(&self, pays: &[[f64; 3]; 3], pairs: &mut PairSums<T>, hands: &AllHands, [values, left]: [&mut Vec<f64>; 2], out: &mut [f32]) {
        for by_hand in [&mut *values, &mut *left] {
            by_hand.clear();
            by_hand.resize(hands.mine.len(), 0.0);
        }
        // (The third opponent's class changes nothing. The payoffs come from f32.)
        let by_class = std::array::from_fn(|i| pays[i / 9][i / 3 % 3] as f32);
        let (base, prizes) = prizes(&by_class, self.in_hand());
        count_prizes(pairs, &prizes, hands, values, left);
        let largest = pays.as_flattened().iter().fold(0f64, |most, pay| most.max(pay.abs()));
        let noise = pairs.noise(largest);
        for (out, (value, left)) in out.iter_mut().zip(values.iter().zip(left)) {
            *out = snap(value + base * *left, noise) as f32;
        }
    }
}

/// What a thread keeps from one end to the next (buffers only).
struct Buffers {
    learn: Box<PairSums<f32>>,
    measure: Box<PairSums<f64>>,
    hands: AllHands,
    values: Vec<f64>,
    left: Vec<f64>,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers {
        learn: PairSums::new(),
        measure: PairSums::new(),
        hands: AllHands::default(),
        values: vec![],
        left: vec![],
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example at the head of the file.
    #[test]
    fn four_hands() {
        let card = |text: &str| crate::cards::parse_board(text).unwrap()[0] as usize;
        let hand = |a: &str, b: &str| (card(a), card(b));
        let mut pairs = PairSums::<f32>::new();
        for (opponent, cards) in [
            (0, hand("Qh", "Qd")),
            (0, hand("As", "Qs")),
            (1, hand("Qh", "Jh")),
            (1, hand("9c", "9d")),
        ] {
            pairs.add_weight(opponent, cards, 1.0);
        }
        assert_eq!(pairs.beside(hand("As", "Ks")), 1.0);
        assert_eq!(pairs.beside(hand("2c", "3c")), 3.0);
        assert_eq!(pairs.beside(hand("9c", "3c")), 1.0);
        pairs.clear();
        assert_eq!(pairs.beside(hand("2c", "3c")), 0.0);
    }

    /// Against the lists of touching hands (`sweep_u`, `two_way`: f64, themselves held against every deal): to measure the same but for
    /// the last digit, to learn within 2e-7 of the largest payoff times what the opponents hold; exactly 0 where that is 0. Any payoffs, ties, blocked hands, each player asked, each folded.
    #[test]
    fn the_same_as_by_touching_hands() {
        use crate::multiway::showdown::tests::{random_pays, RandomRiver};
        let mut seed = 0x2027_0102_u64;
        for case in 0..120 {
            let river = RandomRiver::new(&mut seed);
            let pays = random_pays(&mut seed);
            let traverser = case % 3;
            let [first, second] = [[1, 2], [0, 2], [0, 1]][traverser];
            let by_class = pays[0];
            let (j, k) = (first as u8, second as u8);
            let routes = [
                (None, Route::Sweep { j, k, u: pays }),
                (
                    Some(second),
                    Route::TwoWay {
                        l: j,
                        d: k,
                        om: by_class,
                    },
                ),
                (
                    Some(first),
                    Route::TwoWay {
                        l: k,
                        d: j,
                        om: by_class,
                    },
                ),
                (
                    Some(first),
                    Route::TwoWay {
                        l: k,
                        d: j,
                        om: [7.0; 3],
                    },
                ),
            ];
            let weight = |p: usize| river.reach[p].iter().map(|&x| f64::from(x)).sum::<f64>();
            for (folded, route) in routes {
                let folded: [bool; 3] = std::array::from_fn(|p| folded == Some(p));
                river.end(traverser, &folded, case % 2 == 0, |end| {
                    let hands = river.hands[traverser].len();
                    let mut by_hands = vec![f32::NAN; hands];
                    end.eval_routed(&route, &mut by_hands);
                    let scale = 50.0f64.max(120.0) * weight(first) * weight(second);
                    for (purpose, within) in [
                        (Purpose::Learn, 2e-7 * scale),
                        (Purpose::Measure, 1e-13 * scale),
                    ] {
                        let mut by_pairs = vec![f32::NAN; hands];
                        end.eval_by_pairs(&route, purpose, &mut by_pairs);
                        for (hand, (x, y)) in by_pairs.iter().zip(&by_hands).enumerate() {
                            // (The f32 result itself is rounded.)
                            let within = within + f64::from(y.abs()) * f64::from(f32::EPSILON);
                            let apart = (f64::from(*x) - f64::from(*y)).abs();
                            assert!(
                                apart <= within,
                                "case {case}, {purpose:?}, {route:?}, hand {hand}: {x} and {y}"
                            );
                            assert!(
                                *y != 0.0 || *x == 0.0,
                                "case {case}, hand {hand}: {x} is noise"
                            );
                        }
                    }
                });
            }
        }
    }
}
