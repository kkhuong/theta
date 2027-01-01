//! Four players, any payoff (ICM, bounties; side pots whose rounding hangs on the whole order): what a payoff by class
//! (`four.rs`) leaves. O(n^2) per terminal. Derivation: docs/reference/multiway.md ("Four players").
//!
//! Of the four hands of a deal, in the order of (strength, player), two are below and two above. The traverser is in one
//! of these pairs with one opponent, his partner; the other two opponents are the other pair. A sweep gathers the pairs
//! of their hands, and where it reaches the nearer hand of the traverser and the partner, these are the pairs that belong
//! with them: how the two hands of each pair compare, and whether the pairs touch, is then the whole order. Every deal
//! comes up once. Cutting deals in the middle is GTOpen's method (github.com/MatthewPDingle/GTOpen, Apache-2.0,
//! crates/solver/src/multiway4/ordered.rs).

use super::four::{ByClass, OPPONENTS};
use super::{combo_cards_table, Terminal};
use crate::simd::v::{add, mul, sub, V};
use std::cell::RefCell;

const CARDS: usize = 52;
const PLAYERS: usize = OPPONENTS + 1;
/// Of two hands: the first weaker, both the same, the first stronger.
const WEAKER: usize = 0;
const SAME: usize = 1;
const STRONGER: usize = 2;
/// A mass or a price for each of these (and nothing: four fill a vector register).
type Relation = V<4>;

const fn choose2(c: usize) -> usize {
    c * c.saturating_sub(1) / 2
}

const fn choose3(c: usize) -> usize {
    c * c.saturating_sub(1) * c.saturating_sub(2) / 6
}

/// Where the sets of one, two and three cards start in the table; the empty set is at 0.
const ONE: usize = 1;
const TWO: usize = ONE + CARDS;
const THREE: usize = TWO + choose2(CARDS);
const SETS: usize = THREE + choose3(CARDS);

static CHOOSE2: [usize; CARDS] = {
    let mut t = [0; CARDS];
    let mut c = 0;
    while c < CARDS {
        t[c] = choose2(c);
        c += 1;
    }
    t
};
static CHOOSE3: [usize; CARDS] = {
    let mut t = [0; CARDS];
    let mut c = 0;
    while c < CARDS {
        t[c] = choose3(c);
        c += 1;
    }
    t
};

/// The place of {c, d}, c < d.
#[inline(always)]
fn two(c: usize, d: usize) -> usize {
    TWO + CHOOSE2[d] + c
}

/// The place of {x, c, d}, c < d.
#[inline(always)]
fn three(x: usize, c: usize, d: usize) -> usize {
    let (low, high) = (x.min(c), x.max(d));
    THREE + CHOOSE3[high] + CHOOSE2[x + c + d - low - high] + low
}

/// A hand: its cards (`low` < `high`), its reach, its place in the player's list.
#[derive(Clone, Copy)]
struct Hand {
    low: u8,
    high: u8,
    at: u16,
    reach: f64,
}

impl Hand {
    #[inline(always)]
    fn cards(&self) -> (usize, usize) {
        (self.low as usize, self.high as usize)
    }

    #[inline(always)]
    fn meets(&self, other: &Hand) -> bool {
        self.low == other.low
            || self.low == other.high
            || self.high == other.low
            || self.high == other.high
    }
}

/// A player's hands from the weakest on, and by strength group of the table where his start and end.
#[derive(Default)]
struct HandsByGroup {
    hands: Vec<Hand>,
    ends: Vec<(usize, usize)>,
}

/// Which way a sweep goes: the pairs it gathers are the ones below, or the ones above.
#[derive(Clone, Copy, PartialEq)]
enum Way {
    Up,
    Down,
}

impl HandsByGroup {
    /// The hands a sweep has passed, those of the group it is at, those to come.
    fn split(&self, group: usize, way: Way) -> [&[Hand]; 3] {
        let (from, to) = self.ends[group];
        let (below, here, above) = (
            &self.hands[..from],
            &self.hands[from..to],
            &self.hands[to..],
        );
        match way {
            Way::Up => [below, here, above],
            Way::Down => [above, here, below],
        }
    }
}

/// The hand {c, d} of one player of the gathered pair: its reach once the sweep has passed it (0 before), its strength.
#[derive(Clone, Copy, Default)]
struct Passed {
    reach: f64,
    rank: u32,
}
type Dense = Box<[[Passed; CARDS]; CARDS]>;

fn dense() -> Dense {
    Box::new([[Passed::default(); CARDS]; CARDS])
}

/// The gathered pairs (one hand of each of two opponents, without a common card).
struct Pairs {
    /// By set of at most three cards: the mass of the pairs that hold all of them.
    holding: Vec<Relation>,
    passed: [Dense; 2],
}

/// What the traverser gets by how his hand compares with his partner's, then the gathered hands with each other.
type Prices = [Relation; 3];

impl Pairs {
    fn new() -> Pairs {
        Pairs {
            holding: vec![[0.0; 4]; SETS],
            passed: [dense(), dense()],
        }
    }

    /// Hand `x` of one player with each of `others` of the other.
    fn gather(&mut self, x: &Hand, others: &[Hand], relation: usize) {
        let (a, b) = x.cards();
        let mut all = 0.0;
        let mut by_card = [0.0; CARDS];
        for y in others.iter().filter(|y| !x.meets(y)) {
            let (c, d) = y.cards();
            let mass = x.reach * y.reach;
            all += mass;
            by_card[c] += mass;
            by_card[d] += mass;
            for at in [two(c, d), three(a, c, d), three(b, c, d)] {
                self.holding[at][relation] += mass;
            }
        }
        for at in [0, ONE + a, ONE + b, two(a, b)] {
            self.holding[at][relation] += all;
        }
        for (c, &mass) in by_card.iter().enumerate().filter(|(_, m)| **m != 0.0) {
            for at in [
                ONE + c,
                two(a.min(c), a.max(c)),
                two(b.min(c), b.max(c)),
                three(c, a, b),
            ] {
                self.holding[at][relation] += mass;
            }
        }
    }

    fn pass(&mut self, side: usize, hands: &[Hand], rank: u32) {
        for h in hands {
            let (c, d) = h.cards();
            let passed = Passed {
                reach: h.reach,
                rank,
            };
            self.passed[side][c][d] = passed;
            self.passed[side][d][c] = passed;
        }
    }

    fn is_empty(&self) -> bool {
        self.holding[0] == [0.0; 4]
    }

    /// For `x` and each of `others` (one of the two the traverser's, the other his partner's): `found(y, value)`, the
    /// masses of the gathered pairs without their four cards at `price`. By inclusion and exclusion over the four cards.
    fn value(
        &self,
        x: &Hand,
        others: &[Hand],
        price: &Relation,
        mut found: impl FnMut(&Hand, f64),
    ) {
        if others.is_empty() || *price == [0.0; 4] {
            return;
        }
        let (a, b) = x.cards();
        let worth = |m: Relation| {
            let m = mul(m, *price);
            (m[0] + m[1]) + m[2]
        };
        let of = |at: usize| self.holding[at];
        // The sets without a card of y, and by card those with one.
        let none = worth(add(
            sub(sub(of(0), of(ONE + a)), of(ONE + b)),
            of(two(a, b)),
        ));
        let one: [f64; CARDS] = std::array::from_fn(|c| {
            if c == a || c == b {
                return 0.0;
            }
            worth(sub(
                sub(
                    add(of(two(a.min(c), a.max(c))), of(two(b.min(c), b.max(c)))),
                    of(ONE + c),
                ),
                of(three(c, a, b)),
            ))
        });
        // All four cards: each player holds two of them.
        let [first, second] = &self.passed;
        let both = |r: &Passed, s: &Passed| {
            let relation = (r.rank >= s.rank) as usize + (r.rank > s.rank) as usize;
            r.reach * s.reach * price[relation]
        };
        let (ra, rb, sa, sb) = (&first[a], &first[b], &second[a], &second[b]);
        for y in others.iter().filter(|y| !x.meets(y)) {
            let (c, d) = y.cards();
            let sets = worth(sub(
                sub(of(two(c, d)), of(three(a, c, d))),
                of(three(b, c, d)),
            ));
            let four = (both(&ra[c], &sb[d]) + both(&rb[d], &sa[c]))
                + (both(&ra[d], &sb[c]) + both(&rb[c], &sa[d]))
                + (both(&ra[b], &second[c][d]) + both(&first[c][d], &sa[b]));
            found(y, none + one[c] + one[d] + sets + four);
        }
    }

    /// Everything out again that came from these hands.
    fn clear(&mut self, r: &[Hand], s: &[Hand]) {
        for (passed, hands) in self.passed.iter_mut().zip([r, s]) {
            for (c, d) in hands.iter().map(Hand::cards) {
                passed[c][d] = Passed::default();
                passed[d][c] = Passed::default();
            }
        }
        // Few pairs touch few sets.
        if r.len() * s.len() * 4 > SETS {
            return self.holding.fill([0.0; 4]);
        }
        for x in r {
            let (a, b) = x.cards();
            for y in s {
                let (c, d) = y.cards();
                if x.meets(y) {
                    continue;
                }
                let pair = |p: usize, q: usize| two(p.min(q), p.max(q));
                for at in [
                    ONE + c,
                    ONE + d,
                    two(c, d),
                    pair(a, c),
                    pair(a, d),
                    pair(b, c),
                    pair(b, d),
                    three(a, c, d),
                    three(b, c, d),
                    three(c, a, b),
                    three(d, a, b),
                ] {
                    self.holding[at] = [0.0; 4];
                }
            }
            for at in [ONE + a, ONE + b, two(a, b)] {
                self.holding[at] = [0.0; 4];
            }
        }
        self.holding[0] = [0.0; 4];
    }
}

/// How the traverser's hand and his partner's compare, for a hand at the sweep's group and one still to come.
fn nearer(way: Way) -> usize {
    match way {
        Way::Up => WEAKER,
        Way::Down => STRONGER,
    }
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Cut {
    pairs: Pairs,
    ranges: [HandsByGroup; PLAYERS],
    total: Vec<f64>,
}

thread_local! {
    static CUT: RefCell<Cut> = RefCell::new(Cut { pairs: Pairs::new(), ranges: Default::default(), total: vec![] });
}

impl Terminal<'_> {
    /// Any payoff: its part by class `u` in one sweep a prize (`four.rs`), and what the payoff is more or less than that
    /// by pairs.
    pub(super) fn any_four(&self, u: &ByClass, emit: impl FnMut(usize, f64)) {
        CUT.with_borrow_mut(|buffers| self.any_four_in(buffers, u, emit));
    }

    fn any_four_in(
        &self,
        Cut {
            pairs,
            ranges,
            total,
        }: &mut Cut,
        u: &ByClass,
        emit: impl FnMut(usize, f64),
    ) {
        total.clear();
        total.resize(self.hands[self.trav].len(), 0.0);
        self.sweep_four(u, |h, v| total[h] = v);

        let ranks = self.ranges_by_group(ranges);
        let opponents = self.opponents();
        for at in 0..OPPONENTS {
            let partner = opponents[at];
            let (r, s) = (
                opponents[(at + 1) % OPPONENTS],
                opponents[(at + 2) % OPPONENTS],
            );
            for way in [Way::Up, Way::Down] {
                let [apart, touching] = self.prices(u, partner, [r, s], way);
                if apart.iter().chain(&touching).all(|p| *p == [0.0; 4]) {
                    continue;
                }
                // Before the group's hands are gathered, the pairs stand apart from its hands; after, those that touch
                // are in with them: `before` is what makes the sum of both right.
                let before: Prices = std::array::from_fn(|i| sub(apart[i], touching[i]));
                let mut query = |pairs: &Pairs, group: usize, prices: &Prices| {
                    if pairs.is_empty() {
                        return;
                    }
                    let [_, mine, mine_to_come] = ranges[self.trav].split(group, way);
                    let [_, his, his_to_come] = ranges[partner].split(group, way);
                    let near = nearer(way);
                    for x in mine {
                        let mut sum = 0.0;
                        pairs.value(x, his, &prices[SAME], |y, v| sum += y.reach * v);
                        pairs.value(x, his_to_come, &prices[near], |y, v| sum += y.reach * v);
                        total[x.at as usize] += sum;
                    }
                    for x in his {
                        pairs.value(x, mine_to_come, &prices[STRONGER - near], |y, v| {
                            total[y.at as usize] += x.reach * v
                        });
                    }
                };
                for step in 0..ranks.len() {
                    let group = if way == Way::Up {
                        step
                    } else {
                        ranks.len() - 1 - step
                    };
                    let [r_passed, r_here, _] = ranges[r].split(group, way);
                    let [s_passed, s_here, _] = ranges[s].split(group, way);
                    if r_here.is_empty() && s_here.is_empty() {
                        query(pairs, group, &apart);
                        continue;
                    }
                    query(pairs, group, &before);
                    // r's hand is the nearer one where it has just been reached and s's was before.
                    let near = nearer(way);
                    r_here.iter().for_each(|x| {
                        pairs.gather(x, s_here, SAME);
                        pairs.gather(x, s_passed, STRONGER - near);
                    });
                    s_here.iter().for_each(|x| pairs.gather(x, r_passed, near));
                    pairs.pass(0, r_here, ranks[group]);
                    pairs.pass(1, s_here, ranks[group]);
                    query(pairs, group, &touching);
                }
                pairs.clear(&ranges[r].hands, &ranges[s].hands);
            }
        }
        self.emit_snapped(total, emit);
    }

    /// The strength a hand counts with here: a player who folded is below everybody, whatever he holds.
    fn rank(&self, p: usize, combo: usize) -> u32 {
        if self.folded[p] {
            0
        } else {
            self.strength[combo] as u32 + 1
        }
    }

    /// Each player's hands that can be there (all of the traverser's), by the strengths there are at the table.
    fn ranges_by_group(&self, ranges: &mut [HandsByGroup; PLAYERS]) -> Vec<u32> {
        let cards = combo_cards_table();
        let combo = |p: usize, h: &Hand| self.hands[p][h.at as usize] as usize;
        for (p, range) in ranges.iter_mut().enumerate() {
            range.hands.clear();
            range.ends.clear();
            self.each_by_strength(p, |h| {
                let reach = if p == self.trav {
                    1.0
                } else {
                    self.reach[p][h as usize] as f64
                };
                if reach != 0.0 {
                    let (c, d) = cards[self.hands[p][h as usize] as usize];
                    range.hands.push(Hand {
                        low: c.min(d),
                        high: c.max(d),
                        at: h as u16,
                        reach,
                    });
                }
            });
        }
        let mut ranks = vec![];
        let mut from = [0; PLAYERS];
        while let Some(rank) = (0..PLAYERS)
            .filter_map(|p| {
                ranges[p]
                    .hands
                    .get(from[p])
                    .map(|h| self.rank(p, combo(p, h)))
            })
            .min()
        {
            for (p, range) in ranges.iter_mut().enumerate() {
                let here = range.hands[from[p]..]
                    .iter()
                    .take_while(|h| self.rank(p, combo(p, h)) == rank)
                    .count();
                range.ends.push((from[p], from[p] + here));
                from[p] += here;
            }
            ranks.push(rank);
        }
        ranks
    }

    /// What the payoff is more than `u` where the traverser and `partner` are one pair of the cut and `others` the pair
    /// that a sweep this way gathers: with the two pairs apart, and with the nearest hands of both tied. 0 where such a
    /// tie belongs to another partner (by the order of the players), and where it cannot be.
    fn prices(&self, u: &ByClass, partner: usize, others: [usize; 2], way: Way) -> [Prices; 2] {
        // Two hands by relation, the nearer one to the other pair at `near`, the other one a step `off`.
        let two = |relation: usize, near: u32, off: i32, weaker_is_near: bool| {
            let far = near.wrapping_add_signed(off);
            match relation {
                SAME => [near, near],
                _ if (relation == WEAKER) == weaker_is_near => [near, far],
                _ => [far, near],
            }
        };
        const CUT: u32 = 10;
        [false, true].map(|touching| {
            std::array::from_fn(|mine| {
                std::array::from_fn(|theirs| {
                    if theirs > STRONGER {
                        return 0.0;
                    }
                    let gathered = if touching {
                        CUT
                    } else if way == Way::Up {
                        CUT - 1
                    } else {
                        CUT + 1
                    };
                    let (pair, gathered) = match way {
                        Way::Up => (two(mine, CUT, 1, true), two(theirs, gathered, -1, false)),
                        Way::Down => (two(mine, CUT, -1, false), two(theirs, gathered, 1, true)),
                    };
                    let mut ranks = [0; PLAYERS];
                    [ranks[self.trav], ranks[partner]] = pair;
                    [ranks[others[0]], ranks[others[1]]] = gathered;
                    let place = |p: usize| (ranks[p], p);
                    let (low, high) = match way {
                        Way::Up => (others, [self.trav, partner]),
                        Way::Down => ([self.trav, partner], others),
                    };
                    let cut_here = low
                        .iter()
                        .all(|&l| high.iter().all(|&h| place(l) < place(h)));
                    if cut_here && self.can_be(&ranks) {
                        self.beyond_class(u, &ranks)
                    } else {
                        0.0
                    }
                })
            })
        })
    }

    /// Whether players who folded stand below the others, level with each other (`rank`).
    fn can_be(&self, ranks: &[u32; PLAYERS]) -> bool {
        let pairs = (0..PLAYERS).flat_map(|p| (0..PLAYERS).map(move |q| (p, q)));
        pairs.filter(|&(p, _)| self.folded[p]).all(|(p, q)| {
            if self.folded[q] {
                ranks[p] == ranks[q]
            } else {
                ranks[p] < ranks[q]
            }
        })
    }

    /// The payoff for this order less `u`'s for its classes.
    fn beyond_class(&self, u: &ByClass, ranks: &[u32; PLAYERS]) -> f64 {
        let order: [Option<u32>; PLAYERS] =
            std::array::from_fn(|p| (!self.folded[p]).then_some(ranks[p]));
        let opp = self.opponents();
        let class = |i: usize| {
            let (x, me) = (ranks[opp[i]], ranks[self.trav]);
            (x >= me) as usize + (x > me) as usize
        };
        self.u(&order) - u[class(0)][class(1)][class(2)] as f64
    }
}
