//! Four players, any payoff: what a payoff by class (`four.rs`) leaves. Under ICM and bounties it matters not only whether
//! the traverser's hand is beaten, but by whom, and who of the others wins the side pot. So the order of all four hands
//! counts. Time O(n^2) per terminal. Formulas: docs/reference/multiway.md, "Four players".
//!
//! An example. The traverser has a pair of nines, the first opponent a pair of fives, the second a flush, the third a full
//! house. In order: fives, nines | flush, full house. Cut in the middle, there are two weaker and two stronger hands. The
//! traverser is in the weaker pair; the first opponent is his partner. The two others are the other pair.
//!
//! - One sweep goes down from the strongest hand and gathers pairs of a hand of the second and one of the third opponent.
//! - When it comes to the nines, all gathered pairs are stronger than both, and the traverser's nines are read with
//!   every weaker hand of his partner: each time beside all gathered pairs, less those that hold one of the four cards.
//! - The gathered pairs are kept apart by who of the two is stronger. Here the third: he wins, and that is one price.
//!
//! So two comparisons, each inside a pair, tell the order of all four. Another deal may have the traverser in the
//! stronger pair (a sweep up), or another partner: two ways and three partners, and each deal comes up in just one of the
//! six. Where hands of both pairs tie at the cut, the order of the players decides which one.
//!
//! Cutting deals in the middle is GTOpen's method (github.com/MatthewPDingle/GTOpen, Apache-2.0,
//! crates/solver/src/multiway4/ordered.rs).

use super::four::{ByClass, FEW_HANDS, OPPONENTS};
use super::hardly_dealt::{with_sums, Extra, FEW_STEPS};
use super::live::{cards_held, cards_of, LiveHand, CARDS};
use super::{combo_table, compare, Terminal, SAME, STRONGER, WEAKER};
use crate::simd::v::{add, mul, sub, V};
use std::cell::RefCell;

const PLAYERS: usize = OPPONENTS + 1;
/// A mass or a price for each way two hands compare (and nothing: four fill a vector register).
type Relation = V<4>;

const fn choose3(c: usize) -> usize {
    c * c.saturating_sub(1) * c.saturating_sub(2) / 6
}

/// Where the sets of one, two and three cards start in the table; the empty set is at 0.
const ONE: usize = 1;
const TWO: usize = ONE + CARDS;
const THREE: usize = TWO + CARDS * (CARDS - 1) / 2;
const CARD_SETS: usize = THREE + choose3(CARDS);

static CHOOSE3: [usize; CARDS] = {
    let mut t = [0; CARDS];
    let mut c = 0;
    while c < CARDS {
        t[c] = choose3(c);
        c += 1;
    }
    t
};

/// Where each set of cards stands in the table.
#[derive(Clone, Copy)]
struct Places {
    combo: &'static [[u16; CARDS]; CARDS],
}

impl Places {
    /// The place of {c, d}.
    #[inline(always)]
    fn two(self, c: usize, d: usize) -> usize {
        TWO + self.combo[c][d] as usize
    }

    /// The place of {x, c, d}, c < d.
    #[inline(always)]
    fn three(self, x: usize, c: usize, d: usize) -> usize {
        let (low, high) = (x.min(c), x.max(d));
        THREE + CHOOSE3[high] + self.combo[low][x + c + d - low - high] as usize
    }
}

/// A player's hands from the weakest on, and by strength group of the table where his start and end.
#[derive(Default)]
struct HandsByGroup {
    hands: Vec<LiveHand>,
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
    fn split(&self, group: usize, way: Way) -> [&[LiveHand]; 3] {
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
struct GatheredPairs {
    places: Places,
    /// By set of at most three cards: the mass of the pairs that hold all of them.
    holding: Vec<Relation>,
    passed: [Dense; 2],
}

/// What the traverser gets by how his hand compares with his partner's, then the gathered hands with each other.
type Prices = [Relation; 3];

impl GatheredPairs {
    fn new() -> GatheredPairs {
        GatheredPairs {
            places: Places {
                combo: combo_table(),
            },
            holding: vec![[0.0; 4]; CARD_SETS],
            passed: [dense(), dense()],
        }
    }

    /// The hand `x` of one player with each of `others` of the other.
    fn gather(&mut self, x: &LiveHand, others: &[LiveHand], relation: usize) {
        let places = self.places;
        let (a, b) = x.cards();
        let mut all = 0.0;
        let mut by_card = [0.0; CARDS];
        let mut met = 0u64;
        for y in others.iter().filter(|y| !x.shares_a_card(y)) {
            let (c, d) = y.cards();
            let mass = x.reach * y.reach;
            all += mass;
            by_card[c] += mass;
            by_card[d] += mass;
            met |= 1 << c | 1 << d;
            for at in [
                places.two(c, d),
                places.three(a, c, d),
                places.three(b, c, d),
            ] {
                self.holding[at][relation] += mass;
            }
        }
        for at in [0, ONE + a, ONE + b, places.two(a, b)] {
            self.holding[at][relation] += all;
        }
        for c in cards_of(met) {
            for at in [
                ONE + c,
                places.two(a, c),
                places.two(b, c),
                places.three(c, a, b),
            ] {
                self.holding[at][relation] += by_card[c];
            }
        }
    }

    fn pass(&mut self, side: usize, hands: &[LiveHand], rank: u32) {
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
        x: &LiveHand,
        others: &[LiveHand],
        price: &Relation,
        mut found: impl FnMut(&LiveHand, f64),
    ) {
        let places = self.places;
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
            of(places.two(a, b)),
        ));
        // Only the cards that the others hold are needed: near the cut they are few.
        let held = cards_held(others);
        let mut one = [0.0; CARDS];
        for c in cards_of(held & !x.mask()) {
            one[c] = worth(sub(
                sub(add(of(places.two(a, c)), of(places.two(b, c))), of(ONE + c)),
                of(places.three(c, a, b)),
            ));
        }
        // All four cards: each player holds two of them.
        let [first, second] = &self.passed;
        let both = |r: &Passed, s: &Passed| r.reach * s.reach * price[compare(r.rank, s.rank)];
        let (ra, rb, sa, sb) = (&first[a], &first[b], &second[a], &second[b]);
        for y in others.iter().filter(|y| !x.shares_a_card(y)) {
            let (c, d) = y.cards();
            let sets = worth(sub(
                sub(of(places.two(c, d)), of(places.three(a, c, d))),
                of(places.three(b, c, d)),
            ));
            let four = (both(&ra[c], &sb[d]) + both(&rb[d], &sa[c]))
                + (both(&ra[d], &sb[c]) + both(&rb[c], &sa[d]))
                + (both(&ra[b], &second[c][d]) + both(&first[c][d], &sa[b]));
            found(y, none + one[c] + one[d] + sets + four);
        }
    }

    /// Everything out again that came from these hands.
    fn clear(&mut self, r: &[LiveHand], s: &[LiveHand]) {
        let places = self.places;
        for (passed, hands) in self.passed.iter_mut().zip([r, s]) {
            for (c, d) in hands.iter().map(LiveHand::cards) {
                passed[c][d] = Passed::default();
                passed[d][c] = Passed::default();
            }
        }
        // Few pairs touch few sets.
        if r.len() * s.len() * 4 > CARD_SETS {
            return self.holding.fill([0.0; 4]);
        }
        for x in r {
            let (a, b) = x.cards();
            for y in s {
                let (c, d) = y.cards();
                if x.shares_a_card(y) {
                    continue;
                }
                for at in [
                    ONE + c,
                    ONE + d,
                    places.two(c, d),
                    places.two(a, c),
                    places.two(a, d),
                    places.two(b, c),
                    places.two(b, d),
                    places.three(a, c, d),
                    places.three(b, c, d),
                    places.three(c, a, b),
                    places.three(d, a, b),
                ] {
                    self.holding[at] = [0.0; 4];
                }
            }
            for at in [ONE + a, ONE + b, places.two(a, b)] {
                self.holding[at] = [0.0; 4];
            }
        }
        self.holding[0] = [0.0; 4];
    }
}

/// With at most this many ways to give each player a hand, the deals are gone through (`count_with_care`): quicker than to prepare
/// sweeps (measured: results/four_way_2027-01-01, "Few deals").
pub const FEW_DEALS: usize = 1_000;

/// How the traverser's hand and his partner's compare, for a hand at the sweep's group and one still to come.
fn nearer(way: Way) -> usize {
    match way {
        Way::Up => WEAKER,
        Way::Down => STRONGER,
    }
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Buffers {
    pairs: GatheredPairs,
    order: Vec<u32>,
    ranges: [HandsByGroup; PLAYERS],
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers { pairs: GatheredPairs::new(), order: vec![], ranges: Default::default() });
}

/// One way to cut the deals in the middle: the traverser and `partner` on one side, `others` gathered by the sweep.
struct Cut<'a> {
    ranges: &'a [HandsByGroup; PLAYERS],
    traverser: usize,
    partner: usize,
    others: [usize; 2],
    way: Way,
}

impl Terminal<'_> {
    /// Any payoff: by pairs, or deal by deal where there are few.
    pub(super) fn any_four(&self, u: &ByClass, mut emit: impl FnMut(usize, f64)) {
        if !self.deals_at_most(FEW_DEALS) {
            self.any_four_by_pairs(u, FEW_STEPS, emit);
            return;
        }
        with_sums(|values, _| {
            values.clear();
            values.resize(self.hands[self.trav].len(), 0.0);
            self.count_with_care(|_| true, values);
            values.iter().enumerate().for_each(|(h, &v)| emit(h, v));
        });
    }

    /// Whether there are at most so many ways to give each player a hand of his.
    fn deals_at_most(&self, most: usize) -> bool {
        let hands = |p: usize| {
            if p == self.trav {
                self.hands[p].len()
            } else {
                self.reach[p].iter().filter(|x| **x != 0.0).count()
            }
        };
        (0..self.n()).map(hands).product::<usize>() <= most
    }

    /// The payoff's part by class `u` in one sweep a prize (`four.rs`), and what the payoff is more or less than that by pairs.
    pub(super) fn any_four_by_pairs(
        &self,
        u: &ByClass,
        few_steps: usize,
        emit: impl FnMut(usize, f64),
    ) -> Extra {
        self.count_exactly(
            &|t, values, left| {
                t.count_by_class(u, FEW_HANDS, values, left);
                t.add_beyond_class(u, values);
            },
            few_steps,
            emit,
        )
    }

    /// Adds what the payoff is more or less than `u`, by pairs.
    fn add_beyond_class(&self, u: &ByClass, values: &mut [f64]) {
        BUFFERS.with_borrow_mut(|buffers| {
            let Buffers {
                pairs,
                order,
                ranges,
            } = buffers;
            let ranks = self.ranges_by_group(order, ranges);
            let opponents = self.opponents();
            for at in 0..OPPONENTS {
                let others = [
                    opponents[(at + 1) % OPPONENTS],
                    opponents[(at + 2) % OPPONENTS],
                ];
                for way in [Way::Up, Way::Down] {
                    let prices = self.prices(u, opponents[at], others, way);
                    if prices.iter().flatten().any(|p| *p != [0.0; 4]) {
                        Cut {
                            ranges,
                            traverser: self.trav,
                            partner: opponents[at],
                            others,
                            way,
                        }
                        .sweep(pairs, &ranks, &prices, values);
                    }
                }
            }
        });
    }
}

impl Cut<'_> {
    /// Adds to the traverser's hands what the deals of this cut pay, strength by strength. `prices`: where the two pairs stand
    /// apart, and where their nearest hands tie.
    fn sweep(
        &self,
        pairs: &mut GatheredPairs,
        ranks: &[u32],
        [apart, touching]: &[Prices; 2],
        values: &mut [f64],
    ) {
        // At a strength the pairs are read twice: before its hands are gathered (all stand apart), and after (those that
        // tie are in with them). `before` is what makes the sum of both right.
        let before: Prices = std::array::from_fn(|i| sub(apart[i], touching[i]));
        for step in 0..ranks.len() {
            let group = if self.way == Way::Up {
                step
            } else {
                ranks.len() - 1 - step
            };
            let [r, s] = self.others.map(|p| self.ranges[p].split(group, self.way));
            if r[1].is_empty() && s[1].is_empty() {
                self.read(pairs, group, apart, values);
                continue;
            }
            self.read(pairs, group, &before, values);
            self.gather(pairs, ranks[group], r, s);
            self.read(pairs, group, touching, values);
        }
        let [r, s] = self.others;
        pairs.clear(&self.ranges[r].hands, &self.ranges[s].hands);
    }

    /// The pairs of r's and s's hands whose later one is of this strength.
    fn gather(
        &self,
        pairs: &mut GatheredPairs,
        rank: u32,
        [r_passed, r_here, _]: [&[LiveHand]; 3],
        [s_passed, s_here, _]: [&[LiveHand]; 3],
    ) {
        // How r's hand compares with s's, where s's has just been reached and r's was passed before.
        let r_passed_before = nearer(self.way);
        for x in r_here {
            pairs.gather(x, s_here, SAME);
            pairs.gather(x, s_passed, STRONGER - r_passed_before);
        }
        for x in s_here {
            pairs.gather(x, r_passed, r_passed_before);
        }
        pairs.pass(0, r_here, rank);
        pairs.pass(1, s_here, rank);
    }

    /// The traverser's hands with the partner's, the nearer of the two of this strength, beside all gathered pairs.
    fn read(&self, pairs: &GatheredPairs, group: usize, prices: &Prices, values: &mut [f64]) {
        if pairs.is_empty() {
            return;
        }
        let [_, mine, mine_to_come] = self.ranges[self.traverser].split(group, self.way);
        let [_, his, his_to_come] = self.ranges[self.partner].split(group, self.way);
        let mine_nearer = nearer(self.way);
        for x in mine {
            let mut sum = 0.0;
            pairs.value(x, his, &prices[SAME], |y, v| sum += y.reach * v);
            pairs.value(x, his_to_come, &prices[mine_nearer], |y, v| {
                sum += y.reach * v
            });
            values[x.at as usize] += sum;
        }
        for x in his {
            pairs.value(x, mine_to_come, &prices[STRONGER - mine_nearer], |y, v| {
                values[y.at as usize] += x.reach * v
            });
        }
    }
}

impl Terminal<'_> {
    /// The strength a hand counts with here: a player who folded is below everybody, whatever he holds.
    fn rank(&self, p: usize, hand: &LiveHand) -> u32 {
        if self.folded[p] {
            0
        } else {
            hand.strength as u32 + 1
        }
    }

    /// Each player's live hands, by the strengths there are at the table.
    fn ranges_by_group(
        &self,
        order: &mut Vec<u32>,
        ranges: &mut [HandsByGroup; PLAYERS],
    ) -> Vec<u32> {
        for (p, range) in ranges.iter_mut().enumerate() {
            range.ends.clear();
            self.live_hands(p, order, &mut range.hands);
        }
        let mut ranks = vec![];
        let mut from = [0; PLAYERS];
        while let Some(rank) = (0..PLAYERS)
            .filter_map(|p| ranges[p].hands.get(from[p]).map(|h| self.rank(p, h)))
            .min()
        {
            for (p, range) in ranges.iter_mut().enumerate() {
                let here = range.hands[from[p]..]
                    .iter()
                    .take_while(|h| self.rank(p, h) == rank)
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
        // Any strength with room for two steps on both sides: only the order of the four counts.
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
        let opp = self.opponents();
        let class = [0, 1, 2].map(|i| compare(ranks[opp[i]], ranks[self.trav]));
        self.pays(ranks) - u[9 * class[0] + 3 * class[1] + class[2]] as f64
    }
}
