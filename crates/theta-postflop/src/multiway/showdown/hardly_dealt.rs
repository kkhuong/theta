//! Four players: one hand of the traverser counted with care, where the quick counts lose it.
//!
//! An example. The traverser has As Qs. Each opponent nearly always holds an ace with the As, which cannot be, and once in
//! ten thousand hands something else. The quick counts (`deals.rs`, `few_hands.rs`) start from all triples of hands and
//! take out what the As blocks: a million millions less nearly all of it. What should be left, about 1, is then mostly the
//! rounding of the large numbers.
//!
//! Here the blocked hands are left out first, and what is left is only added up: for each hand of one opponent and each of the
//! second, the weight of the third one's hands beside them, by where they stand in strength among the other three. The
//! order of all four hands is known then, so it takes any payoff.

use super::live::{AllHands, LiveHand, CARDS};
use super::{snap, Terminal};
use std::cell::RefCell;
use std::cmp::Ordering;

/// A hand is counted here when the deals left beside it weigh less than this part of all triples of hands. The quick counts are
/// right to about 1e-14 of all triples: to 1e-8 of what is left, then, finer than the f32 a value is kept in.
const HARDLY: f64 = 1e-6;

/// A value this small next to what is left beside the hand, times the largest payoff, is rounding: it becomes exactly 0. A hand that wins
/// nothing then gains nothing by any action, and no strategy is learned from noise.
const NOISE: f64 = 1e-8;

/// Weights by card, and of all hands at the end.
type ByCard = [f64; CARDS + 1];

/// Places in strength among three other hands: below, at, between and above them.
const PLACES: usize = 7;

struct Careful {
    /// The opponents, the one with the fewest hands first and the one with the most last: those are not gone through for each
    /// pair of the others.
    who: [usize; 3],
    /// The opponents' hands without the traverser's cards, from the weakest on.
    left: [Vec<LiveHand>; 3],
    /// The third opponent's hands beside the first one's: by strength, the weight of those that are weaker, and last of all.
    strengths: Vec<u16>,
    weaker: Vec<ByCard>,
    /// By the order of the three hands, then the place of the last: the payoff, once it was asked for.
    prices: Vec<[Option<f64>; PLACES]>,
}

impl Careful {
    fn new() -> Careful {
        Careful {
            who: [0, 1, 2],
            left: Default::default(),
            strengths: vec![],
            weaker: vec![],
            prices: vec![],
        }
    }

    /// For another terminal.
    fn start(&mut self, theirs: &[Vec<LiveHand>; 3]) {
        self.who.sort_by_key(|&i| (theirs[i].len(), i));
        self.prices.clear();
        self.prices.resize(27, [None; PLACES]);
    }

    /// The value of the hand `h`, every deal beside it times what it pays.
    fn value(&mut self, t: &Terminal, h: &LiveHand, theirs: &[Vec<LiveHand>; 3]) -> f64 {
        for (left, all) in self.left.iter_mut().zip(theirs) {
            left.clear();
            left.extend(all.iter().filter(|o| !o.shares_a_card(h)));
        }
        let who = self.who;
        let mut value = 0.0;
        for at in 0..self.left[who[0]].len() {
            let x = self.left[who[0]][at];
            self.sum_by_strength(who[2], &x);
            for at in 0..self.left[who[1]].len() {
                let y = self.left[who[1]][at];
                if !y.shares_a_card(&x) {
                    value += x.reach * y.reach * self.beside(t, [h, &x, &y]);
                }
            }
        }
        value
    }

    /// The hands of opponent `i` beside `x`, summed up by strength.
    fn sum_by_strength(&mut self, i: usize, x: &LiveHand) {
        self.strengths.clear();
        self.weaker.clear();
        let mut sum = [0.0; CARDS + 1];
        for h in self.left[i].iter().filter(|h| !h.shares_a_card(x)) {
            if self.strengths.last() != Some(&h.strength) {
                self.strengths.push(h.strength);
                self.weaker.push(sum);
            }
            for card in [h.low as usize, h.high as usize, CARDS] {
                sum[card] += h.reach;
            }
        }
        self.weaker.push(sum);
    }

    /// The third opponent's hands beside the traverser's `h`, `x` and `y`, each times what the order of the four pays.
    fn beside(&mut self, t: &Terminal, [h, x, y]: [&LiveHand; 3]) -> f64 {
        let who = self.who;
        let mut others = [h.strength, x.strength, y.strength];
        others.sort_unstable();
        let all = self.weaker[self.strengths.len()];
        let (low, high) = y.cards();
        let without_y = |sum: &ByCard| sum[CARDS] - sum[low] - sum[high];
        // A hand with both cards of y was taken out twice.
        let same = self.left[who[2]]
            .iter()
            .find(|o| o.cards() == y.cards())
            .copied();
        let mut mass = [0.0; PLACES];
        let left = without_y(&all) + same.map_or(0.0, |o| o.reach);
        if left > HARDLY * all[CARDS] {
            let mut from = 0.0;
            let mut up_to = |place: usize, strengths: usize| {
                let to = without_y(&self.weaker[strengths]);
                mass[place] += to - from;
                from = to;
            };
            for (i, &s) in others
                .iter()
                .enumerate()
                .filter(|&(i, s)| i == 0 || others[i - 1] != *s)
            {
                up_to(2 * i, self.strengths.partition_point(|&z| z < s));
                up_to(2 * i + 1, self.strengths.partition_point(|&z| z <= s));
            }
            up_to(PLACES - 1, self.strengths.len());
            if let Some(o) = same {
                mass[place(o.strength, &others)] += o.reach;
            }
        } else {
            for o in self.left[who[2]]
                .iter()
                .filter(|o| !o.shares_a_card(x) && !o.shares_a_card(y))
            {
                mass[place(o.strength, &others)] += o.reach;
            }
        }
        let order = [(x, h), (y, h), (x, y)].iter().fold(0, |n, (a, b)| {
            3 * n + (a.strength.cmp(&b.strength) as i8 + 1) as usize
        });
        let prices = &mut self.prices[order];
        let mut value = 0.0;
        for (place, &mass) in mass.iter().enumerate().filter(|(_, m)| **m != 0.0) {
            let price = *prices[place].get_or_insert_with(|| {
                // Every hand at twice its strength, so that there is room between two.
                let rank = |z: u16| 2 * u32::from(z) + 2;
                let last = if place % 2 == 1 {
                    rank(others[place / 2])
                } else {
                    others
                        .get(place / 2)
                        .map_or(rank(others[2]) + 1, |&z| rank(z) - 1)
                };
                let mut ranks = [0; 3];
                [ranks[who[0]], ranks[who[1]], ranks[who[2]]] =
                    [rank(x.strength), rank(y.strength), last];
                t.pays(rank(h.strength), &ranks) as f64
            });
            value += mass * price;
        }
        value
    }
}

/// Where a strength stands among three sorted ones; with equal ones the first of them.
fn place(z: u16, others: &[u16; 3]) -> usize {
    for (i, other) in others.iter().enumerate() {
        match z.cmp(other) {
            Ordering::Less => return 2 * i,
            Ordering::Equal => return 2 * i + 1,
            Ordering::Greater => {}
        }
    }
    PLACES - 1
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Buffers {
    careful: Careful,
    all: AllHands,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers { careful: Careful::new(), all: AllHands::default() });
}

impl Terminal<'_> {
    /// The end of a quick count. `left`: by hand, the weight of the deals beside it. Where that is hardly anything next to all
    /// triples of hands, the value is counted again, with care.
    pub(super) fn finish(
        &self,
        values: &mut [f64],
        left: &[f64],
        mut emit: impl FnMut(usize, f64),
    ) {
        let triples: f64 = self
            .opponents()
            .iter()
            .map(|&p| self.reach[p].iter().map(|&x| x as f64).sum::<f64>())
            .product();
        let largest = self
            .table
            .iter()
            .skip(self.trav)
            .step_by(self.n())
            .fold(0f64, |m, x| m.max(x.abs() as f64));
        let hardly = |h: usize| left[h] < HARDLY * triples;
        if (0..values.len()).any(hardly) {
            self.count_with_care(hardly, values);
        }
        for (h, &value) in values.iter().enumerate() {
            emit(
                h,
                if hardly(h) {
                    value
                } else {
                    snap(value, NOISE * largest * left[h])
                },
            );
        }
    }

    /// Whether there are at most so many ways to give each player a hand of his.
    pub(super) fn deals_at_most(&self, most: usize) -> bool {
        let hands = |p: usize| {
            if p == self.trav {
                self.hands[p].len()
            } else {
                self.reach[p].iter().filter(|x| **x != 0.0).count()
            }
        };
        (0..self.n()).map(hands).product::<usize>() <= most
    }

    /// The values of the hands that `which` names.
    pub(super) fn count_with_care(&self, which: impl Fn(usize) -> bool, values: &mut [f64]) {
        BUFFERS.with_borrow_mut(|Buffers { careful, all }| {
            all.read(self);
            let AllHands { mine, theirs, .. } = all;
            careful.start(theirs);
            for h in mine.iter().filter(|h| which(h.at as usize)) {
                values[h.at as usize] = careful.value(self, h, theirs);
            }
        });
    }
}
