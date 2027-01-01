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
use super::{compare, doubled, places, snap, Terminal};
use std::cell::RefCell;

/// A hand is counted here when the deals left beside it weigh less than this part of all triples of hands. The quick counts are
/// right to about 1e-14 of all triples: to 1e-8 of what is left, then, finer than the f32 a value is kept in.
const HARDLY: f64 = 1e-6;

/// A value this small next to what is left beside the hand, times the largest payoff, is rounding: it becomes exactly 0. A hand that wins
/// nothing then gains nothing by any action, and no strategy is learned from noise.
const NOISE: f64 = 1e-8;

/// The third opponent's hands beside two others are added up one by one where less than this part of his weight is left: what the two
/// block is then nearly all of it, and the rest of the difference is rounding (as `HARDLY`, for one range).
const HARDLY_A_HAND: f64 = 1e-6;

/// Weights by card, and of all hands at the end.
type ByCard = [f64; CARDS + 1];

struct Careful {
    /// The opponents, the one with the fewest hands first and the one with the most last: those are not gone through for each
    /// pair of the others.
    who: [usize; 3],
    /// The opponents' hands without the traverser's cards, from the weakest on.
    left: [Vec<LiveHand>; 3],
    /// The third opponent's hands beside the first one's: by strength, the weight of those that are weaker, and last of all.
    strengths: Vec<u16>,
    weaker: Vec<ByCard>,
    /// The payoffs that were asked for, by the order of three hands, then by where the last one stands among them (0 below to 6 above).
    prices: [[Option<f64>; 7]; 27],
}

impl Careful {
    fn new() -> Careful {
        Careful {
            who: [0, 1, 2],
            left: Default::default(),
            strengths: vec![],
            weaker: vec![],
            prices: [[None; 7]; 27],
        }
    }

    /// For another terminal.
    fn start(&mut self, theirs: &[Vec<LiveHand>; 3]) {
        self.who.sort_by_key(|&i| (theirs[i].len(), i));
        self.prices = [[None; 7]; 27];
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
                    value += x.reach * y.reach * self.third_beside(t, h, &x, &y);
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
    fn third_beside(&mut self, t: &Terminal, h: &LiveHand, x: &LiveHand, y: &LiveHand) -> f64 {
        let [first, second, third] = self.who;
        let known = [h.strength, x.strength, y.strength];
        let order = 9 * compare(known[0], known[1])
            + 3 * compare(known[0], known[2])
            + compare(known[1], known[2]);
        let prices = &mut self.prices[order];
        // With his hand at `last` (strengths doubled: `places`).
        let mut pays = |last: u32| {
            let place: usize = known.iter().map(|&k| compare(last, doubled(k))).sum();
            *prices[place].get_or_insert_with(|| {
                let opponents = t.opponents();
                let mut strengths = [0; 4];
                strengths[t.trav] = doubled(h.strength);
                strengths[opponents[first]] = doubled(x.strength);
                strengths[opponents[second]] = doubled(y.strength);
                strengths[opponents[third]] = last;
                t.pays(&strengths)
            })
        };
        let (low, high) = y.cards();
        let without_y = |sum: &ByCard| sum[CARDS] - sum[low] - sum[high];
        // A hand with both cards of y was taken out twice.
        let same = self.left[third].iter().find(|o| o.cards() == y.cards());
        let back = same.map_or(0.0, |o| o.reach);
        let all = &self.weaker[self.strengths.len()];
        if without_y(all) + back <= HARDLY_A_HAND * all[CARDS] {
            return self.left[third]
                .iter()
                .filter(|o| !o.shares_a_card(x) && !o.shares_a_card(y))
                .map(|o| o.reach * pays(doubled(o.strength)))
                .sum();
        }
        let mut value = same.map_or(0.0, |o| back * pays(doubled(o.strength)));
        let mut sorted = known;
        sorted.sort_unstable();
        let mut weaker = 0.0;
        for (strengths, last) in places(sorted, u16::MAX) {
            let to = self.strengths.partition_point(|&z| z < strengths.end);
            let up_to = without_y(&self.weaker[to]);
            if up_to != weaker {
                value += (up_to - weaker) * pays(last);
            }
            weaker = up_to;
        }
        value
    }
}

/// What a thread keeps from one terminal to the next (buffers only).
struct Buffers {
    careful: Careful,
    all: AllHands,
}

thread_local! {
    static BUFFERS: RefCell<Buffers> = RefCell::new(Buffers { careful: Careful::new(), all: AllHands::default() });
}

/// Two lists of a number for each of the traverser's hands: the values, and the weight of the deals beside it (buffers of the thread).
pub(super) fn with_sums(count: impl FnOnce(&mut Vec<f64>, &mut Vec<f64>)) {
    thread_local! {
        static SUMS: RefCell<[Vec<f64>; 2]> = RefCell::default();
    }
    SUMS.with_borrow_mut(|[values, left]| count(values, left));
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
