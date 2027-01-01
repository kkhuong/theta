//! Four players, a payoff that depends only on how the traverser's hand compares with each opponent's (chip EV, with side
//! pots, rake and odd chips): one sweep through the hands in strength order for each set of opponents who play for a pot.
//! Ties, by example: a pot of 1, and two opponents tie with the traverser. If a tied hand's weight counts 1/2, a deal with one
//! tie counts 1/2 (right) but a deal with two counts 1/4 (it should be 1/3). Two readings mend that: one with the tied hands at 1/3,
//! counted 3/4, and one with them in full, counted 1/4. No tie: 3/4 + 1/4 = 1. One: 1/4 + 1/4 = 1/2. Two: 1/12 + 1/4 = 1/3.
//! `Passes` finds such numbers for any way to split a pot, odd chips too.
//!
//! Derivation and costs: docs/reference/multiway.md ("Four players"). That a pot can be counted in one sweep of this kind,
//! a tie as a weight between 0 and 1, is GTOpen's method (github.com/MatthewPDingle/GTOpen, Apache-2.0,
//! crates/solver/src/multiway4); the weights from the payoff table and the masses (`deals.rs`) are ours.

use super::deals::Deals;
use super::few_hands::FewHands;
use super::hardly_dealt::FEW_STEPS;
use super::live::{AllHands, LiveHand};
use super::pairs::{Number, Pairs};
use super::{snap, Terminal};
use std::cell::{OnceCell, RefCell};

/// Opponents of the traverser.
pub(super) const OPPONENTS: usize = 3;
/// The traverser's payoff by the class of each opponent's hand (`Terminal::payoff_by_class`). In f32
/// as in the payoff table: a `Route` is copied for every terminal, and stays as small as three players need it.
pub type ByClass = [f32; 27];

/// Sets of opponents as bits.
type Set = usize;
const OPPONENT_SETS: usize = 1 << OPPONENTS;

fn has(set: Set, i: usize) -> bool {
    set >> i & 1 != 0
}

/// One pass over the traverser's hands of one strength: the opponents' hands tied with them count `tie[i]`, and the
/// masses so weighted count `weight`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Pass {
    weight: f64,
    tie: [f64; OPPONENTS],
}

/// Passes whose shares are this close to the right ones, in parts of the largest, are as good as f64 gives: a few roundings
/// of 1e-16 each. Others are replaced (`Passes::by_set`).
const EXACT: f64 = 1e-14;

/// The passes of one strength. A general rule for ties needs at most one for each set of tied opponents.
#[derive(Clone, Copy, Debug)]
struct Passes {
    all: [Pass; OPPONENT_SETS],
    n: usize,
}

impl Passes {
    fn of(passes: &[Pass]) -> Passes {
        let mut all = [Pass::default(); OPPONENT_SETS];
        all[..passes.len()].copy_from_slice(passes);
        Passes {
            all,
            n: passes.len(),
        }
    }

    fn iter(&self) -> impl Iterator<Item = &Pass> {
        self.all[..self.n].iter()
    }

    /// The fewest passes that give `share[S]` to every set S of `tied` opponents who tie (the others weaker):
    /// `share[S] = sum over the passes of weight x product over S of tie[i]`.
    fn new(share: &[f64; OPPONENT_SETS], tied: Set) -> Passes {
        let passes = match tied.count_ones() {
            0 => Some(Passes::of(&[Pass {
                weight: share[0],
                tie: [0.0; OPPONENTS],
            }])),
            1 => Passes::one_tie(share, tied),
            2 => Passes::two_ties(share, tied),
            _ => Passes::three_ties(share),
        };
        let size = share.iter().fold(0f64, |m, x| m.max(x.abs()));
        passes
            .filter(|p| p.give(share, tied, EXACT * size))
            .unwrap_or_else(|| Passes::by_set(share, tied))
    }

    /// Whether these passes give `share`, to `within` (never where a weight is not a number).
    fn give(&self, share: &[f64; OPPONENT_SETS], tied: Set, within: f64) -> bool {
        let of = |s: Set| {
            self.iter()
                .map(|p| {
                    (0..OPPONENTS)
                        .filter(|&i| has(s, i))
                        .fold(p.weight, |w, i| w * p.tie[i])
                })
                .sum::<f64>()
        };
        (0..OPPONENT_SETS)
            .filter(|s| s & !tied == 0)
            .all(|s| (of(s) - share[s]).abs() <= within)
    }

    fn one_tie(share: &[f64; OPPONENT_SETS], tied: Set) -> Option<Passes> {
        let mut tie = [0.0; OPPONENTS];
        tie[tied.trailing_zeros() as usize] = share[tied] / share[0];
        Some(Passes::of(&[Pass {
            weight: share[0],
            tie,
        }]))
    }

    /// The 2 x 2 table of the shares less a constant table that leaves it rank one: that constant is a pass in which
    /// ties count in full, the rest one pass.
    fn two_ties(share: &[f64; OPPONENT_SETS], tied: Set) -> Option<Passes> {
        let i = tied.trailing_zeros() as usize;
        let (one, other) = (1 << i, tied & !(1 << i));
        let (none, a, b, both) = (share[0], share[one], share[other], share[tied]);
        let full = (none * both - a * b) / (none + both - a - b);
        let mut tie = [0.0; OPPONENTS];
        tie[i] = (a - full) / (none - full);
        tie[other.trailing_zeros() as usize] = (b - full) / (none - full);
        Some(Passes::of(&[
            Pass {
                weight: none - full,
                tie,
            },
            Pass {
                weight: full,
                tie: [1.0; OPPONENTS],
            },
        ]))
    }

    /// The 2 x 2 x 2 table of the shares as the sum of two of rank one: with `G0` and `G1` its halves (the third opponent
    /// weaker, tied), the third's two weights are the roots of `det(G1 - t G0) = 0`. For a pot split evenly these are the
    /// two points of Gauss's rule on [0, 1].
    fn three_ties(share: &[f64; OPPONENT_SETS]) -> Option<Passes> {
        let g = |t: f64| -> [f64; 4] { std::array::from_fn(|s| share[s | 4] - t * share[s]) };
        let det = |m: [f64; 4]| m[0] * m[3] - m[1] * m[2];
        let (g0, g1) = ([share[0], share[1], share[2], share[3]], g(0.0));
        let (a, c) = (det(g0), det(g1));
        let b = g0[0] * g1[3] + g0[3] * g1[0] - g0[1] * g1[2] - g0[2] * g1[1];
        let root = (b * b - 4.0 * a * c).sqrt();
        let t = [(b - root) / (2.0 * a), (b + root) / (2.0 * a)];
        let pass = |t: f64, other: f64| {
            let m = g(other);
            Pass {
                weight: m[0] / (t - other),
                tie: [m[1] / m[0], m[2] / m[0], t],
            }
        };
        let passes = [pass(t[0], t[1]), pass(t[1], t[0])];
        passes
            .iter()
            .all(|p| p.weight.is_finite())
            .then(|| Passes::of(&passes))
    }

    /// Any rule: a pass for each set C of tied opponents, whose ties count in full and the others' not at all, with the
    /// weight `sum over the sets S that hold C of (-1)^|S less C| share[S]`.
    fn by_set(share: &[f64; OPPONENT_SETS], tied: Set) -> Passes {
        let mut passes = Passes::of(&[]);
        for c in (0..OPPONENT_SETS).filter(|c| c & !tied == 0) {
            let sign = |s: Set| {
                if (s & !c).count_ones() % 2 == 0 {
                    1.0
                } else {
                    -1.0
                }
            };
            let weight = (0..OPPONENT_SETS)
                .filter(|s| s & !tied == 0 && s & c == c)
                .map(|s| sign(s) * share[s])
                .sum();
            passes.all[passes.n] = Pass {
                weight,
                tie: std::array::from_fn(|i| if has(c, i) { 1.0 } else { 0.0 }),
            };
            passes.n += 1;
        }
        passes
    }
}

/// What the traverser wins when nobody in `against` holds a stronger hand.
struct Prize {
    against: Set,
    /// What he gets of it, by the set of opponents who tie with him.
    share: [f64; OPPONENT_SETS],
    /// How to count them, by that set: worked out when such a tie comes up.
    passes: [OnceCell<Passes>; OPPONENT_SETS],
}

/// The payoff as what the traverser has when every opponent is stronger, and the prizes on top of it: for any payoff by
/// class, a cell is `base` plus every prize whose opponents are all weaker or tied.
/// `in_hand`: the opponents who did not fold, the only ones a prize can be against.
fn prizes(cell: impl Fn([usize; OPPONENTS]) -> f64, in_hand: Set) -> (f64, Vec<Prize>) {
    let mut out = vec![];
    for against in (1..OPPONENT_SETS).filter(|set| set & !in_hand == 0) {
        // By inclusion and exclusion over who of `against` is not stronger.
        let share: [f64; OPPONENT_SETS] = std::array::from_fn(|tie| {
            if tie & !against != 0 {
                return 0.0;
            }
            (0..OPPONENT_SETS)
                .filter(|s| s & !against == 0)
                .map(|s| {
                    let class =
                        std::array::from_fn(|i| if !has(s, i) { 2 } else { has(tie, i) as usize });
                    if (against & !s).count_ones() % 2 == 0 {
                        cell(class)
                    } else {
                        -cell(class)
                    }
                })
                .sum()
        });
        if share.iter().any(|&x| x != 0.0) {
            out.push(Prize {
                against,
                share,
                passes: Default::default(),
            });
        }
    }
    (cell([2; OPPONENTS]), out)
}

/// The weights of two opponents' pairs (`pairs::Purpose`).
pub(super) struct PairTables {
    pub learn: Box<Pairs<f32>>,
    pub measure: Box<Pairs<f64>>,
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Buffers {
    pairs: PairTables,
    values: Vec<f64>,
    left: Vec<f64>,
    deals: Deals,
    few: FewHands,
    all: AllHands,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers { pairs: PairTables { learn: Pairs::new(), measure: Pairs::new() }, values: vec![], left: vec![], deals: Deals::new(), few: FewHands::new(), all: AllHands::default() });
}

impl Terminal<'_> {
    /// `u`'s value of every hand of the traverser (`emit(hand, value)`).
    pub(super) fn sweep_four(&self, u: &ByClass, mut emit: impl FnMut(usize, f64)) {
        if *u == [0.0; 27] {
            // He folded without a chip in the pot: nothing to win or lose.
            return (0..self.hands[self.trav].len()).for_each(|h| emit(h, 0.0));
        }
        self.count_exactly(
            &|t, values, left| t.count_by_class(u, FEW_HANDS, values, left),
            FEW_STEPS,
            emit,
        );
    }

    /// Three players, `u[x][y]` the payoff by the classes of the two opponents' hands: what `sweep_u` and `two_way` count, by the
    /// weights of pairs (`pairs.rs`). `out`: the value of each of the traverser's hands.
    pub(super) fn sweep_pairs<T: Number>(
        &self,
        u: &[[f64; 3]; 3],
        table: impl FnOnce(&mut PairTables) -> &mut Pairs<T>,
        out: &mut [f32],
    ) {
        BUFFERS.with_borrow_mut(
            |Buffers {
                 pairs,
                 all,
                 values,
                 left,
                 ..
             }| {
                all.read(self);
                let AllHands { mine, theirs, .. } = all;
                let pairs = table(pairs);
                // (Nobody is in the third opponent's seat.)
                let (base, prizes) = prizes(|[x, y, _]| u[x][y], self.in_hand());
                count(pairs, &prizes, mine, theirs, values, left);
                let largest = u
                    .iter()
                    .flatten()
                    .fold(0f64, |most, pay| most.max(pay.abs()));
                let noise = pairs.noise(largest);
                for (out, (value, left)) in out.iter_mut().zip(values.iter().zip(left)) {
                    *out = snap(value + base * *left, noise) as f32;
                }
            },
        );
    }

    /// The opponents who did not fold.
    fn in_hand(&self) -> Set {
        self.opponents()
            .iter()
            .enumerate()
            .map(|(i, &p)| usize::from(!self.folded[p]) << i)
            .sum()
    }

    /// By hand of the traverser: the value, and the weight of the deals beside it. `few_hands`: an opponent with at most so many is gone
    /// through hand by hand (`FEW_HANDS`; the tests take each way for all).
    pub(super) fn count_by_class(
        &self,
        u: &ByClass,
        few_hands: usize,
        values: &mut Vec<f64>,
        left: &mut Vec<f64>,
    ) {
        BUFFERS.with_borrow_mut(
            |Buffers {
                 deals, few, all, ..
             }| {
                all.read(self);
                let AllHands { mine, theirs, .. } = all;
                let pay = |[x, y, z]: [usize; OPPONENTS]| f64::from(u[9 * x + 3 * y + z]);
                let (base, prizes) = prizes(pay, self.in_hand());
                let fewest = (0..OPPONENTS)
                    .min_by_key(|&i| theirs[i].len())
                    .expect("three opponents");
                if theirs[fewest].len() <= few_hands {
                    few.go_through(fewest);
                    count(few, &prizes, mine, theirs, values, left);
                } else {
                    count(deals, &prizes, mine, theirs, values, left);
                }
                // What he has in every deal, whoever wins.
                values
                    .iter_mut()
                    .zip(left)
                    .for_each(|(value, left)| *value += base * *left);
            },
        );
    }
}

/// The value of each of the traverser's hands, and the weight of the deals beside it.
fn count(
    deals: &mut impl Count,
    prizes: &[Prize],
    mine: &[LiveHand],
    theirs: &[Vec<LiveHand>; OPPONENTS],
    values: &mut Vec<f64>,
    left: &mut Vec<f64>,
) {
    for by_hand in [&mut *values, &mut *left] {
        by_hand.clear();
        by_hand.resize(mine.len(), 0.0);
    }
    for prize in prizes {
        add_prize(deals, mine, theirs, prize, values);
    }
    // After a prize all hands are in already.
    if prizes.is_empty() {
        start(deals, std::array::from_fn(|i| &theirs[i][..]));
    }
    deals.add_deals(mine, 1.0, left);
}

/// Adds to each of the traverser's hands what it wins of a prize: the hands are met in order of strength, and the
/// opponents' enter once they are weaker. Ends with every hand in.
fn add_prize(
    deals: &mut impl Count,
    mine: &[LiveHand],
    theirs: &[Vec<LiveHand>; OPPONENTS],
    prize: &Prize,
    values: &mut [f64],
) {
    // Who does not play for the prize still has cards: all his hands are in from the start.
    start(
        deals,
        std::array::from_fn(|i| {
            if has(prize.against, i) {
                &[]
            } else {
                &theirs[i][..]
            }
        }),
    );
    let mut to_come: [&[LiveHand]; OPPONENTS] = std::array::from_fn(|i| {
        if has(prize.against, i) {
            &theirs[i][..]
        } else {
            &[]
        }
    });
    for same_strength in mine.chunk_by(|a, b| a.strength == b.strength) {
        let strength = same_strength[0].strength;
        let mut ties = Ties {
            hands: [&[]; OPPONENTS],
            part_in: [0.0; OPPONENTS],
        };
        for (i, to_come) in to_come.iter_mut().enumerate() {
            let (weaker, rest) =
                to_come.split_at(to_come.iter().take_while(|h| h.strength < strength).count());
            weaker.iter().for_each(|h| deals.add(i, h, 1.0));
            (ties.hands[i], *to_come) =
                rest.split_at(rest.iter().take_while(|h| h.strength == strength).count());
        }
        let tied = ties.who();
        let passes = prize.passes[tied].get_or_init(|| Passes::new(&prize.share, tied));
        for pass in passes.iter().filter(|p| p.weight != 0.0) {
            ties.count(deals, pass.tie);
            deals.add_deals(same_strength, pass.weight, values);
        }
        ties.count(deals, [1.0; OPPONENTS]);
    }
    for (i, stronger) in to_come.iter().enumerate() {
        stronger.iter().for_each(|h| deals.add(i, h, 1.0));
    }
}

/// Only these hands are in, by opponent.
fn start(deals: &mut impl Count, hands: [&[LiveHand]; OPPONENTS]) {
    deals.clear();
    for (i, hands) in hands.into_iter().enumerate() {
        hands.iter().for_each(|h| deals.add(i, h, 1.0));
    }
}

/// The weight of the three opponents' deals, kept while hands enter. Two ways: `deals.rs`, and `few_hands.rs` where an
/// opponent has few.
pub(super) trait Count {
    fn clear(&mut self);
    /// An opponent's hand enters, with a part of its reach (tied hands come in parts).
    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64);
    /// Adds `pay` for each deal beside each of the traverser's hands.
    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]);
}

/// An opponent with at most this many hands is gone through hand by hand. (From about
/// 50 to 100, by what the others hold, the two ways take the same time: results/four_way_2027-01-01.)
pub const FEW_HANDS: usize = 50;

/// The opponents' hands that tie with the traverser's, and which part of their reach is in.
struct Ties<'a> {
    hands: [&'a [LiveHand]; OPPONENTS],
    part_in: [f64; OPPONENTS],
}

impl Ties<'_> {
    fn who(&self) -> Set {
        (0..OPPONENTS)
            .filter(|&i| !self.hands[i].is_empty())
            .map(|i| 1 << i)
            .sum()
    }

    /// Has the tied hands count this much.
    fn count(&mut self, deals: &mut impl Count, part: [f64; OPPONENTS]) {
        for i in (0..OPPONENTS).filter(|&i| part[i] != self.part_in[i]) {
            self.hands[i]
                .iter()
                .for_each(|h| deals.add(i, h, part[i] - self.part_in[i]));
        }
        self.part_in = part;
    }
}
