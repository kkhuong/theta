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
use super::{combo_cards_table, snap, Terminal, SNAP};
use std::cell::RefCell;

/// Opponents of the traverser.
pub(super) const OPPONENTS: usize = 3;
/// The traverser's payoff by each opponent's class: its hand weaker than, tied with, stronger than the traverser's. In f32
/// as in the payoff table: a `Route` is copied for every terminal, and stays as small as three players need it.
pub type ByClass = [[[f32; 3]; 3]; 3];

/// Sets of opponents as bits.
type Set = usize;
const SETS: usize = 1 << OPPONENTS;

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

/// The passes of one strength. A general rule for ties needs at most one for each set of tied opponents.
#[derive(Clone, Copy, Debug)]
struct Passes {
    all: [Pass; SETS],
    n: usize,
}

impl Passes {
    fn of(passes: &[Pass]) -> Passes {
        let mut all = [Pass::default(); SETS];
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
    fn new(share: &[f64; SETS], tied: Set) -> Passes {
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
            .filter(|p| p.give(share, tied, 1e-14 * size))
            .unwrap_or_else(|| Passes::by_set(share, tied))
    }

    /// Whether these passes give `share`, to `within` (never where a weight is not a number).
    fn give(&self, share: &[f64; SETS], tied: Set, within: f64) -> bool {
        let of = |s: Set| {
            self.iter()
                .map(|p| {
                    (0..OPPONENTS)
                        .filter(|&i| has(s, i))
                        .fold(p.weight, |w, i| w * p.tie[i])
                })
                .sum::<f64>()
        };
        (0..SETS)
            .filter(|s| s & !tied == 0)
            .all(|s| (of(s) - share[s]).abs() <= within)
    }

    fn one_tie(share: &[f64; SETS], tied: Set) -> Option<Passes> {
        let mut tie = [0.0; OPPONENTS];
        tie[tied.trailing_zeros() as usize] = share[tied] / share[0];
        Some(Passes::of(&[Pass {
            weight: share[0],
            tie,
        }]))
    }

    /// The 2 x 2 table of the shares less a constant table that leaves it rank one: that constant is a pass in which
    /// ties count in full, the rest one pass.
    fn two_ties(share: &[f64; SETS], tied: Set) -> Option<Passes> {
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
    fn three_ties(share: &[f64; SETS]) -> Option<Passes> {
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
    fn by_set(share: &[f64; SETS], tied: Set) -> Passes {
        let mut passes = Passes::of(&[]);
        for c in (0..SETS).filter(|c| c & !tied == 0) {
            let sign = |s: Set| {
                if (s & !c).count_ones() % 2 == 0 {
                    1.0
                } else {
                    -1.0
                }
            };
            let weight = (0..SETS)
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
    /// By the set of opponents who tie with the traverser.
    passes: [Passes; SETS],
}

/// The payoff as what the traverser has when every opponent is stronger, and the prizes on top of it: for any payoff by
/// class, `u[a][b][c]` is `base` plus every prize whose opponents are all weaker or tied.
fn prizes(u: &ByClass) -> (f64, Vec<Prize>) {
    let cell = |class: [usize; OPPONENTS]| u[class[0]][class[1]][class[2]] as f64;
    let mut out = vec![];
    for against in 1..SETS {
        // By inclusion and exclusion over who of `against` is not stronger.
        let share: [f64; SETS] = std::array::from_fn(|tie| {
            if tie & !against != 0 {
                return 0.0;
            }
            (0..SETS)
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
                passes: std::array::from_fn(|tied| Passes::new(&share, tied & against)),
            });
        }
    }
    (cell([2; OPPONENTS]), out)
}

/// A live hand: its cards, its strength, its reach.
#[derive(Clone, Copy)]
struct Held {
    cards: (u8, u8),
    strength: u16,
    reach: f64,
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Sweep {
    deals: Deals,
    held: [Vec<Held>; OPPONENTS],
    /// The traverser's hands in strength order.
    mine: Vec<u32>,
    total: Vec<f64>,
}

thread_local! {
    static SWEEP: RefCell<Sweep> = RefCell::new(Sweep { deals: Deals::new(), held: Default::default(), mine: vec![], total: vec![] });
}

impl Terminal<'_> {
    /// `u`'s value of every hand of the traverser (`emit(hand, value)`), `u` by the classes of the opponents in order.
    pub(super) fn sweep_four(&self, u: &ByClass, emit: impl FnMut(usize, f64)) {
        SWEEP.with_borrow_mut(|buffers| self.sweep_four_in(buffers, u, emit));
    }

    fn sweep_four_in(
        &self,
        Sweep {
            deals,
            held,
            mine,
            total,
        }: &mut Sweep,
        u: &ByClass,
        emit: impl FnMut(usize, f64),
    ) {
        let cards = combo_cards_table();
        let hands = &self.hands[self.trav];
        let strength = |h: u32| self.strength[hands[h as usize] as usize];
        for (held, &p) in held.iter_mut().zip(self.opponents().iter()) {
            held.clear();
            self.each_by_strength(p, |h| {
                let (c, reach) = (
                    self.hands[p][h as usize] as usize,
                    self.reach[p][h as usize] as f64,
                );
                if reach != 0.0 {
                    held.push(Held {
                        cards: cards[c],
                        strength: self.strength[c],
                        reach,
                    });
                }
            });
        }
        mine.clear();
        self.each_by_strength(self.trav, |h| mine.push(h));
        total.clear();
        total.resize(hands.len(), 0.0);

        let (base, prizes) = prizes(u);
        // `base` is for every deal: the last sweep ends with all of them in.
        let last = Prize {
            against: 0,
            passes: [Passes::of(&[]); SETS],
        };
        let sweeps = if prizes.is_empty() {
            std::slice::from_ref(&last)
        } else {
            &prizes[..]
        };
        for (at, prize) in sweeps.iter().enumerate() {
            deals.start(std::array::from_fn(|i| {
                (!has(prize.against, i)).then(|| held[i].iter().map(|h| (h.cards, h.reach)))
            }));
            // By opponent: the hands still to come.
            let mut rest: [&[Held]; OPPONENTS] = std::array::from_fn(|i| {
                if has(prize.against, i) {
                    &held[i][..]
                } else {
                    &[]
                }
            });
            for group in mine.chunk_by(|&a, &b| strength(a) == strength(b)) {
                let s = strength(group[0]);
                let mut ties: [&[Held]; OPPONENTS] = [&[]; OPPONENTS];
                let mut tied = 0;
                for i in 0..OPPONENTS {
                    let (weaker, from) =
                        rest[i].split_at(rest[i].iter().take_while(|h| h.strength < s).count());
                    weaker.iter().for_each(|h| deals.add(i, h.cards, h.reach));
                    (ties[i], rest[i]) =
                        from.split_at(from.iter().take_while(|h| h.strength == s).count());
                    tied |= Set::from(!ties[i].is_empty()) << i;
                }
                // The part of the tied hands' reach that is in.
                let mut part = [0.0; OPPONENTS];
                let mut count_ties = |deals: &mut Deals, to: [f64; OPPONENTS]| {
                    for (i, (part, to)) in part.iter_mut().zip(to).enumerate() {
                        if *part != to {
                            ties[i]
                                .iter()
                                .for_each(|h| deals.add(i, h.cards, (to - *part) * h.reach));
                            *part = to;
                        }
                    }
                };
                for pass in prize.passes[tied].iter().filter(|p| p.weight != 0.0) {
                    count_ties(deals, pass.tie);
                    if deals.is_empty() {
                        continue;
                    }
                    for &h in group {
                        total[h as usize] +=
                            pass.weight * deals.beside(cards[hands[h as usize] as usize]);
                    }
                }
                count_ties(deals, [1.0; OPPONENTS]);
            }
            if at + 1 == sweeps.len() && base != 0.0 {
                for (i, rest) in rest.iter().enumerate() {
                    rest.iter().for_each(|h| deals.add(i, h.cards, h.reach));
                }
                for (v, &c) in total.iter_mut().zip(hands) {
                    *v += base * deals.beside(cards[c as usize]);
                }
            }
        }
        self.emit_snapped(total, emit);
    }

    /// The values, with what is noise next to the terminal's scale as exactly 0 (`SNAP`).
    pub(super) fn emit_snapped(&self, total: &[f64], mut emit: impl FnMut(usize, f64)) {
        let size = self
            .table
            .iter()
            .skip(self.trav)
            .step_by(self.n())
            .fold(0f64, |m, x| m.max(x.abs() as f64));
        let mass = |p: &usize| self.reach[*p].iter().map(|&x| x as f64).sum::<f64>();
        let within = SNAP * size * self.opponents().iter().map(mass).product::<f64>();
        for (h, &v) in total.iter().enumerate() {
            emit(h, snap(v, within));
        }
    }

    /// Player `p`'s hands from the weakest to the strongest.
    pub(super) fn each_by_strength(&self, p: usize, mut f: impl FnMut(u32)) {
        if let Some(order) = self.order {
            return order[p].iter().for_each(|&h| f(h));
        }
        let mut order: Vec<u32> = (0..self.hands[p].len() as u32).collect();
        order.sort_unstable_by_key(|&h| self.strength[self.hands[p][h as usize] as usize]);
        order.into_iter().for_each(f);
    }
}
