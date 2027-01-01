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
//!
//! To add up what survives where nearly all cancels is also what GTOpen does
//! (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0, crates/solver/src/multiway4/pairs.rs, `remaining`,
//! at 9d951cc; written anew after it and changed by Theta; the licence: third_party/GTOpen-LICENSE-2.0.txt).

use super::live::{AllHands, LiveHand, CARDS};
use super::{compare, doubled, standings, Terminal};
use crate::cards::cards_in;
use std::cell::RefCell;

/// Going through one opponent's hands (`Counting::HandByHand`): so many of the two others' hands, each beside each of his, take as long as one step with care.
/// (A step takes about 0.1 us; a sweep with one hand fixed about 4 us for 190 hands of the two others. Measured with `FEW_STEPS`, exact.rs: results/four_way_2027-01-01, "Likely hands that block each other".)
const HANDS_A_STEP: usize = 5;

/// The third opponent's hands beside two others are added up one by one where less than this part of his weight is left: what the two
/// block is then nearly all of it, and the rest of the difference is rounding (as `exact.rs`, `HARDLY`, for one range).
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
        // With his hand at `last` (strengths doubled: `standings`).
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
        for (strengths, last) in standings(sorted, u16::MAX) {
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

/// How many hands each opponent has here, in all and by card.
pub(super) struct RangeSizes([(usize, [u8; CARDS]); 3]);

impl RangeSizes {
    pub(super) fn of(t: &Terminal) -> RangeSizes {
        let cards = super::combo_cards_table();
        let opponents = t.opponents();
        let mut sizes = [(0, [0; CARDS]); 3];
        for (&p, (all, by_card)) in opponents.iter().zip(&mut sizes) {
            for (&hand, _) in t.hands[p]
                .iter()
                .zip(t.reach[p])
                .filter(|(_, w)| **w != 0.0)
            {
                let (low, high) = cards[hand as usize];
                *all += 1;
                by_card[low as usize] += 1;
                by_card[high as usize] += 1;
            }
        }
        RangeSizes(sizes)
    }

    /// The steps it takes to count the traverser's hand with these two cards (bits) with care: the pairs of hands of the two opponents that are gone through. (At
    /// most: an opponent's hand with both of its cards is taken for one more.)
    pub(super) fn with_care(&self, cards: u64) -> usize {
        let mut beside = [0, 1, 2].map(|i| {
            let (all, by_card) = &self.0[i];
            let blocked: usize = cards_in(cards).map(|card| usize::from(by_card[card])).sum();
            (all + 1).saturating_sub(blocked)
        });
        beside.sort_unstable();
        beside[0] * beside[1]
    }

    /// What going through one opponent's hands takes, in steps with care.
    pub(super) fn hand_by_hand(&self) -> usize {
        let mut all = [0, 1, 2].map(|i| self.0[i].0);
        all.sort_unstable();
        all[0] * (all[1] + all[2]) / HANDS_A_STEP
    }
}

impl Terminal<'_> {
    /// The values of these hands of the traverser.
    pub(super) fn count_with_care(&self, hands: &[usize], values: &mut [f64]) {
        if hands.is_empty() {
            return;
        }
        BUFFERS.with_borrow_mut(|Buffers { careful, all }| {
            all.read(self);
            let AllHands { mine, theirs, .. } = all;
            careful.start(theirs);
            for h in mine.iter().filter(|h| hands.contains(&(h.at as usize))) {
                values[h.at as usize] = careful.value(self, h, theirs);
            }
        });
    }
}
