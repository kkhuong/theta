//! Four players: every count right, also for a hand that can hardly be dealt.
//!
//! The quick counts start from all triples of the opponents' hands and take the blocked ones out again. They round in parts of what they start
//! from. Three ways to start from less, each tried only for the hands that need it:
//!
//! 1. All in one sweep (`Counting::AtOnce`). Nearly always enough.
//! 2. One opponent's hands one after the other, and everybody's hands that each blocks left out before (`Counting::HandByHand`). Say each opponent nearly
//!    always has an ace and the board has two: with one ace fixed, most of what cannot be dealt is never counted. If a card in the traverser's
//!    own hand blocks nearly all, once more for his hands with this card, without the opponents' hands that hold it; if both his cards do, without
//!    the hands with either.
//! 3. With care, one hand of the traverser at a time, adding only (`hardly_dealt.rs`), for every hand still hardly dealt.
//!
//! No hand is left with a value that may be wrong, neither where numbers are shown nor while a solve learns: with a bound on the time of 3. some hands of
//! ranges that block each other never learnt their best play (results/four_way_2027-01-01, "Likely hands that block each other"). In ordinary spots 1. does
//! nearly everything. What it may cost: in ranges made up for it, where all but the likely hands weigh one in a hundred thousand millions, up to 30 times as
//! long as Theta before the four-player counts, whose values were wrong there.

use super::four::{ByClass, Counting};
use super::hardly_dealt::RangeSizes;
use super::live::LiveHand;
use super::{combo_cards_table, snap, Terminal};
use crate::cards::{cards_in, mask_of_two};
use std::cell::RefCell;

/// A hand is hardly dealt when the deals beside it weigh less than this part of what the count started from. All in one sweep is right to about 1e-14 of
/// that: to 1e-8 of what is left, then, finer than the f32 a value is kept in.
const HARDLY: f64 = 1e-6;

/// The same for one hand after the other, which is right to about 1e-16.
const HARDLY_BY_HAND: f64 = 1e-9;

/// So many steps with care (`RangeSizes::with_care`) are always allowed: about the time of one quick count with 50 hands a player.
pub(super) const FEW_STEPS: usize = 1_000;

/// The hands are gone through at most so often: once for all, and five times for cards of the worst hands. Care takes the rest.
pub(super) const MOST_ROUNDS: usize = 6;

/// A value this small next to what is left beside the hand, times the largest payoff, is rounding: it becomes exactly 0. A hand that wins
/// nothing then gains nothing by any action, and no strategy is learned from noise.
const NOISE: f64 = 1e-8;

/// What a payoff hangs on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Payoff {
    /// Only on whether each opponent's hand is weaker, equal or stronger.
    ByClass,
    /// On the order of all four hands (`ordered.rs` adds what is beyond the classes).
    AnyOrder,
}

/// What a count took beyond the first quick one. (Only the tests read it.)
#[derive(Clone, Debug, Default)]
pub(super) struct Extra {
    /// How often an opponent's hands were gone through.
    pub hand_by_hand: usize,
    /// Steps taken with care.
    pub steps: usize,
}

/// Two lists of a number for each of the traverser's hands: the values, and the weight of the deals beside it (buffers of the thread).
pub(super) fn with_sums(count: impl FnOnce(&mut Vec<f64>, &mut Vec<f64>)) {
    thread_local! {
        static SUMS: RefCell<[Vec<f64>; 2]> = RefCell::default();
    }
    SUMS.with_borrow_mut(|[values, left]| count(values, left));
}

/// What the deals pay, as the counts take it.
#[derive(Clone, Copy)]
struct Pricing<'a> {
    by_class: &'a ByClass,
    payoff: Payoff,
}

impl Pricing<'_> {
    /// Fills the values and the weight of the deals beside each hand. Gives the weight the count started from.
    fn of(
        self,
        t: &Terminal,
        counting: Counting,
        values: &mut Vec<f64>,
        left: &mut Vec<f64>,
    ) -> f64 {
        let started_from = t.count_by_class(self.by_class, counting, values, left);
        if self.payoff == Payoff::ByClass {
            return started_from;
        }
        t.add_beyond_class(self.by_class, values);
        // This part starts from any hand of one opponent and the pairs of the others that can be dealt: never more than all triples, but perhaps more
        // than where one hand after the other is fixed.
        match counting {
            Counting::AtOnce { .. } => started_from,
            Counting::HandByHand => started_from.max(t.pairs_with_third()),
        }
    }
}

/// A hand of the traverser that is hardly dealt, by its place in his list, and the least that a count of it started from.
struct HardlyDealt {
    hand: usize,
    started_from: f64,
}

/// The values of a showdown while those that are hardly dealt are counted again.
struct Mending<'a> {
    terminal: &'a Terminal<'a>,
    pricing: Pricing<'a>,
    sizes: RangeSizes,
    hardly: Vec<HardlyDealt>,
    values: &'a mut [f64],
    left: &'a mut [f64],
}

impl Mending<'_> {
    fn mend(&mut self) -> Extra {
        let mut extra = Extra::default();
        let allowed = FEW_STEPS.max(self.sizes.hand_by_hand());
        let mut blocked = 0;
        let mut done = vec![];
        while extra.hand_by_hand < MOST_ROUNDS && self.steps() > allowed {
            self.go_through(blocked);
            extra.hand_by_hand += 1;
            done.push(blocked);
            match self.cards_to_leave_out(&done) {
                Some(cards) => blocked = cards,
                None => break,
            }
        }
        extra.steps = self.steps();
        self.count_with_care();
        extra
    }

    /// The steps it would take to count all of them with care.
    fn steps(&self) -> usize {
        self.hardly.iter().map(|h| self.steps_of(h)).sum()
    }

    fn steps_of(&self, h: &HardlyDealt) -> usize {
        self.sizes.with_care(self.terminal.cards_of_hand(h.hand))
    }

    /// Whether the hand holds all of these cards (bits).
    fn holds(&self, h: &HardlyDealt, cards: u64) -> bool {
        self.terminal.cards_of_hand(h.hand) & cards == cards
    }

    /// How much is left beside a hand, for what its count started from.
    fn part_left(&self, h: &HardlyDealt) -> f64 {
        self.left[h.hand] / h.started_from
    }

    /// For the worst hand for which there is something not `done`: the card of his that more of the opponents' weight holds, or else both his cards (bits).
    fn cards_to_leave_out(&self, done: &[u64]) -> Option<u64> {
        let mut hands: Vec<&HardlyDealt> = self.hardly.iter().collect();
        hands.sort_by(|x, y| self.part_left(x).total_cmp(&self.part_left(y)));
        hands.iter().find_map(|h| {
            let both = self.terminal.cards_of_hand(h.hand);
            let held = |card: &u64| self.terminal.weight_with(*card);
            let one = cards_in(both)
                .map(|card| 1 << card)
                .max_by(|x, y| held(x).total_cmp(&held(y)))?;
            [one, both].into_iter().find(|cards| !done.contains(cards))
        })
    }

    /// Goes through one opponent's hands, for those of the traverser that hold all of the cards `blocked` (bits; 0: for all), without the opponents'
    /// hands with any of them.
    fn go_through(&mut self, blocked: u64) {
        let reach = self.terminal.reach_without(blocked);
        let reach: Vec<&[f32]> = reach.iter().map(|r| &r[..]).collect();
        let ranges = Terminal {
            reach: &reach,
            ..*self.terminal
        };
        let (mut values, mut left) = (vec![], vec![]);
        let started_from = self
            .pricing
            .of(&ranges, Counting::HandByHand, &mut values, &mut left);
        let mut hardly = std::mem::take(&mut self.hardly);
        hardly.retain_mut(|h| {
            let counted = self.holds(h, blocked);
            if counted && started_from <= h.started_from {
                (self.values[h.hand], self.left[h.hand]) = (values[h.hand], left[h.hand]);
                h.started_from = started_from;
                left[h.hand] < HARDLY_BY_HAND * started_from
            } else {
                true
            }
        });
        self.hardly = hardly;
    }

    fn count_with_care(&mut self) {
        let hands: Vec<usize> = self.hardly.iter().map(|h| h.hand).collect();
        self.terminal.count_with_care(&hands, self.values);
        // These values have no rounding to cut off, and what was left beside the hand was rounding itself: nothing of it may be used any more.
        for hand in hands {
            self.left[hand] = 0.0;
        }
    }
}

impl Terminal<'_> {
    /// Every value, however hardly its hand is dealt (see the head of the file). `first`: how all hands are counted to begin with.
    pub(super) fn count_exactly(
        &self,
        by_class: &ByClass,
        first: Counting,
        payoff: Payoff,
        mut emit: impl FnMut(usize, f64),
    ) -> Extra {
        let mut extra = Extra::default();
        with_sums(|values, left| {
            let pricing = Pricing { by_class, payoff };
            let started_from = pricing.of(self, first, values, left);
            let hardly: Vec<HardlyDealt> = (0..values.len())
                .filter(|&hand| left[hand] < HARDLY * started_from)
                .map(|hand| HardlyDealt { hand, started_from })
                .collect();
            if !hardly.is_empty() {
                extra = Mending {
                    terminal: self,
                    pricing,
                    sizes: RangeSizes::of(self),
                    hardly,
                    values,
                    left,
                }
                .mend();
            }
            let largest = self
                .table
                .iter()
                .skip(self.trav)
                .step_by(self.n())
                .fold(0f64, |m, x| m.max(x.abs() as f64));
            for (h, (&value, &left)) in values.iter().zip(&*left).enumerate() {
                emit(h, snap(value, NOISE * largest * left));
            }
        });
        extra
    }

    /// The most that two opponents' pairs of hands without a common card weigh, times the weight of the third one's range.
    fn pairs_with_third(&self) -> f64 {
        let (mut order, mut ranges) = (vec![], [(); 3].map(|_| vec![]));
        for (range, &p) in ranges.iter_mut().zip(self.opponents().iter()) {
            self.live_hands(p, &mut order, range);
        }
        let weight = |hands: &[LiveHand]| hands.iter().map(|h| h.reach).sum::<f64>();
        let with_third = |third: usize| {
            let [x, y] = [1, 2].map(|k| &ranges[(third + k) % 3]);
            let beside = |h: &LiveHand| {
                let others = y.iter().filter(|o| !o.shares_a_card(h));
                others.map(|o| o.reach).sum::<f64>()
            };
            weight(&ranges[third]) * x.iter().map(|h| h.reach * beside(h)).sum::<f64>()
        };
        (0..3).map(with_third).fold(0.0, f64::max)
    }

    /// The cards of the traverser's hand at this place in his list (bits).
    fn cards_of_hand(&self, hand: usize) -> u64 {
        cards_of_combo(self.hands[self.trav][hand])
    }

    /// How often an opponent holds one of these cards (bits), all three added up.
    fn weight_with(&self, cards: u64) -> f64 {
        let share = |p: usize| {
            let (mut with, mut all) = (0.0, 0.0);
            for (&combo, &weight) in self.hands[p].iter().zip(self.reach[p]) {
                all += f64::from(weight);
                if cards_of_combo(combo) & cards != 0 {
                    with += f64::from(weight);
                }
            }
            with / all
        };
        self.opponents().iter().map(|&p| share(p)).sum()
    }

    /// Everybody's reach, 0 for the hands with one of these cards (bits).
    fn reach_without(&self, cards: u64) -> Vec<Vec<f32>> {
        let keep = |(&combo, &weight): (&u16, &f32)| {
            if cards_of_combo(combo) & cards == 0 {
                weight
            } else {
                0.0
            }
        };
        let players = self.hands.iter().zip(self.reach);
        players
            .map(|(hands, reach)| hands.iter().zip(*reach).map(keep).collect())
            .collect()
    }
}

fn cards_of_combo(combo: u16) -> u64 {
    let (low, high) = combo_cards_table()[combo as usize];
    mask_of_two(low.into(), high.into())
}
