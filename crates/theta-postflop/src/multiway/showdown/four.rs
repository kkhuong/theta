//! Four players, a payoff that depends only on how the traverser's hand compares with each opponent's (chip EV, with side
//! pots, rake and odd chips): one sweep through the hands in strength order for each set of opponents who play for a pot.
//! Ties, by example: a pot of 1, and two opponents tie with the traverser. If a tied hand's weight counts 1/2, a deal with one
//! tie counts 1/2 (right) but a deal with two counts 1/4 (it should be 1/3). Two readings mend that: one with the tied hands at 1/3,
//! counted 3/4, and one with them in full, counted 1/4. No tie: 3/4 + 1/4 = 1. One: 1/4 + 1/4 = 1/2. Two: 1/12 + 1/4 = 1/3.
//! `Passes` finds such numbers for any way to split a pot, odd chips too.
//!
//! Derivation and costs: docs/reference/multiway.md ("Four players"). That a pot can be counted in one sweep of this kind, a tie as a weight between 0 and 1, is GTOpen's method
//! (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0, crates/solver/src/multiway4/eval.rs
//! at 9d951cc; written anew after it and changed by Theta; the licence: third_party/GTOpen-LICENSE-2.0.txt); the weights from the payoff table are Theta's.

use super::deals::Deals;
use super::exact::Payoff;
use super::few_hands::{FewHands, OneHand};
use super::live::{AllHands, LiveHand};
use super::Terminal;
use std::cell::{OnceCell, RefCell};

/// Opponents of the traverser.
pub(super) const OPPONENTS: usize = 3;
/// The traverser's payoff by the class of each opponent's hand (`Terminal::payoff_by_class`). In f32
/// as in the payoff table: a `Route` is copied for every terminal, and stays as small as three players need it.
pub type ByClass = [f32; 27];

/// Sets of opponents as bits.
pub(super) type Set = usize;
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
pub(super) struct Prize {
    against: Set,
    /// What he gets of it, by the set of opponents who tie with him.
    share: [f64; OPPONENT_SETS],
    /// How to count them, by that set: worked out when such a tie comes up.
    passes: [OnceCell<Passes>; OPPONENT_SETS],
}

/// The payoff as what the traverser has when every opponent is stronger, and the prizes on top of it: for any payoff by
/// class, a cell is `base` plus every prize whose opponents are all weaker or tied.
/// `in_hand`: the opponents who did not fold, the only ones a prize can be against.
pub(super) fn prizes(u: &ByClass, in_hand: Set) -> (f64, Vec<Prize>) {
    let cell = |class: [usize; OPPONENTS]| u[9 * class[0] + 3 * class[1] + class[2]] as f64;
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

/// What a thread keeps from one terminal to the next (buffers only).
struct Buffers {
    deals: Deals,
    few: FewHands,
    one: OneHand,
    all: AllHands,
    /// Everybody's hands that one hand leaves (`with_hand`).
    unblocked: AllHands,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers { deals: Deals::new(), few: FewHands::new(), one: OneHand::new(), all: AllHands::default(), unblocked: AllHands::default() });
}

/// How the deals of a showdown are counted. All ways give the same, but for rounding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Counting {
    /// All in one sweep. An opponent with at most `few_hands` is gone through within it (`FEW_HANDS`; the tests take others).
    AtOnce { few_hands: usize },
    /// Each opponent's likely hands one by one, a sweep for each, and the hands it blocks left out before; then all unlikely hands in one sweep.
    /// Slower; but where the likely hands block each other, they do not have to be taken out of large sums again.
    HandByHand,
}

impl Terminal<'_> {
    /// `u`'s value of every hand of the traverser (`emit(hand, value)`).
    pub(super) fn sweep_four(&self, u: &ByClass, mut emit: impl FnMut(usize, f64)) {
        if *u == [0.0; 27] {
            // He folded without a chip in the pot: nothing to win or lose.
            return (0..self.hands[self.trav].len()).for_each(|h| emit(h, 0.0));
        }
        let first = Counting::AtOnce {
            few_hands: FEW_HANDS,
        };
        self.count_exactly(u, first, Payoff::ByClass, emit);
    }

    /// The opponents who did not fold.
    pub(super) fn in_hand(&self) -> Set {
        let opponents = self.opponents();
        opponents
            .iter()
            .enumerate()
            .map(|(i, &p)| usize::from(!self.folded[p]) << i)
            .sum()
    }

    /// By hand of the traverser: the value, and the weight of the deals beside it. Gives the weight of the triples of hands that the count started from,
    /// those that cannot be dealt too: its rounding is a part of that.
    pub(super) fn count_by_class(
        &self,
        u: &ByClass,
        counting: Counting,
        values: &mut Vec<f64>,
        left: &mut Vec<f64>,
    ) -> f64 {
        BUFFERS.with_borrow_mut(|buffers| {
            buffers.all.read(self);
            for by_hand in [&mut *values, &mut *left] {
                by_hand.clear();
                by_hand.resize(buffers.all.mine.len(), 0.0);
            }
            let (base, prizes) = prizes(u, self.in_hand());
            let started_from = match counting {
                Counting::AtOnce { few_hands } => buffers.at_once(few_hands, &prizes, values, left),
                Counting::HandByHand => buffers.hand_by_hand(&prizes, values, left),
            };
            // What he has in every deal, whoever wins.
            values
                .iter_mut()
                .zip(left)
                .for_each(|(value, left)| *value += base * *left);
            started_from
        })
    }
}

/// The hands of a range after the likely ones weigh at most this part of it. (A choice, not tuned: with 50 hands at 1e-5
/// beside two kings only the kings are likely. Where it misses, later rounds and care mend the value.)
const UNLIKELY: f64 = 1e-3;

/// A sweep over all deals at once rounds this many times as much as one with a hand fixed, for what it starts from: about 1e-14 against 1e-16.
const ROUGHER: f64 = 100.0;

impl Buffers {
    /// See `Counting::HandByHand`. The deals fall into parts: the first opponent has a likely hand, one part for each; he has none, but the second has,
    /// one part for each; and so on; nobody has a likely hand.
    fn hand_by_hand(&mut self, prizes: &[Prize], values: &mut [f64], left: &mut [f64]) -> f64 {
        let mut started_from = 0.0;
        for (opponent, likely) in likely_hands(&self.all.theirs) {
            for his in &likely {
                started_from += self.with_hand(opponent, his, prizes, values, left);
            }
            self.all.theirs[opponent].retain(|h| !likely.iter().any(|his| his.at == h.at));
            if self.all.theirs[opponent].is_empty() {
                return started_from;
            }
        }
        started_from + ROUGHER * self.at_once(FEW_HANDS, prizes, values, left)
    }

    /// The deals in which the opponent has this hand.
    fn with_hand(
        &mut self,
        opponent: usize,
        his: &LiveHand,
        prizes: &[Prize],
        values: &mut [f64],
        left: &mut [f64],
    ) -> f64 {
        let keep = |hands: &[LiveHand], into: &mut Vec<LiveHand>| {
            into.clear();
            into.extend(hands.iter().filter(|h| !h.shares_a_card(his)));
        };
        keep(&self.all.mine, &mut self.unblocked.mine);
        for (i, into) in self.unblocked.theirs.iter_mut().enumerate() {
            if i == opponent {
                into.clear();
                into.push(*his);
            } else {
                keep(&self.all.theirs[i], into);
            }
        }
        if self.unblocked.theirs.iter().any(Vec::is_empty) {
            return 0.0;
        }
        self.one.of(opponent);
        count_prizes(&mut self.one, prizes, &self.unblocked, values, left);
        triples(&self.unblocked.theirs)
    }

    /// All deals in one sweep.
    fn at_once(
        &mut self,
        few_hands: usize,
        prizes: &[Prize],
        values: &mut [f64],
        left: &mut [f64],
    ) -> f64 {
        let fewest = fewest(&self.all.theirs);
        if self.all.theirs[fewest].len() <= few_hands {
            self.few.go_through(fewest);
            count_prizes(&mut self.few, prizes, &self.all, values, left);
        } else {
            count_prizes(&mut self.deals, prizes, &self.all, values, left);
        }
        triples(&self.all.theirs)
    }
}

/// The opponent with the fewest hands.
fn fewest(theirs: &[Vec<LiveHand>; OPPONENTS]) -> usize {
    (0..OPPONENTS)
        .min_by_key(|&i| theirs[i].len())
        .expect("three opponents")
}

/// The weight of all triples of hands, those that cannot be dealt too.
fn triples(theirs: &[Vec<LiveHand>; OPPONENTS]) -> f64 {
    theirs
        .iter()
        .map(|hands| hands.iter().map(|h| h.reach).sum::<f64>())
        .product()
}

/// Each opponent's likely hands. Where they are more, all together, than the fewest hands of an opponent, then just all of his.
fn likely_hands(theirs: &[Vec<LiveHand>; OPPONENTS]) -> Vec<(usize, Vec<LiveHand>)> {
    let likely = |hands: &Vec<LiveHand>| {
        let mut hands = hands.clone();
        hands.sort_by(|x, y| y.reach.total_cmp(&x.reach));
        let mut rest: f64 = hands.iter().map(|h| h.reach).sum();
        let unlikely = UNLIKELY * rest;
        let n = hands
            .iter()
            .take_while(|h| {
                let more = rest > unlikely;
                rest -= h.reach;
                more
            })
            .count();
        hands.truncate(n);
        hands
    };
    let all: Vec<_> = theirs.iter().map(likely).enumerate().collect();
    let fewest = fewest(theirs);
    if all.iter().map(|(_, hands)| hands.len()).sum::<usize>() < theirs[fewest].len() {
        all
    } else {
        vec![(fewest, theirs[fewest].clone())]
    }
}

pub(super) fn count_prizes(
    deals: &mut impl DealCounter,
    prizes: &[Prize],
    AllHands { mine, theirs, .. }: &AllHands,
    values: &mut [f64],
    left: &mut [f64],
) {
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
    deals: &mut impl DealCounter,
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
            ties.take_part(deals, pass.tie);
            deals.add_deals(same_strength, pass.weight, values);
        }
        ties.take_part(deals, [1.0; OPPONENTS]);
    }
    for (i, stronger) in to_come.iter().enumerate() {
        stronger.iter().for_each(|h| deals.add(i, h, 1.0));
    }
}

/// Only these hands are in, by opponent.
fn start(deals: &mut impl DealCounter, hands: [&[LiveHand]; OPPONENTS]) {
    deals.clear();
    for (i, hands) in hands.into_iter().enumerate() {
        hands.iter().for_each(|h| deals.add(i, h, 1.0));
    }
}

/// The weight of the three opponents' deals, kept while hands enter. Two ways: `deals.rs`, and `few_hands.rs` where an
/// opponent has few.
pub(super) trait DealCounter {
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
    fn take_part(&mut self, deals: &mut impl DealCounter, part: [f64; OPPONENTS]) {
        for i in (0..OPPONENTS).filter(|&i| part[i] != self.part_in[i]) {
            self.hands[i]
                .iter()
                .for_each(|h| deals.add(i, h, part[i] - self.part_in[i]));
        }
        self.part_in = part;
    }
}
