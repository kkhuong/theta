//! Three players where prizes or bounties are played for, while learning: what depends on which of the two opponents' hands is the better one.
//!
//! Who wins between the two matters to the traverser too: it decides who is out, and in which place. That part of the payoff is a number for each
//! pair of their hands, by which of the two is stronger. The pairs are weighed without being listed, in one walk through the strengths: one opponent's
//! hands wait, each worth what its order against the next arriving hand pays; the other's arrive one by one, and each meets all that wait.
//!
//! An example. The traverser folded As Ks, and it is worth 10 to him if the first opponent wins. The first has Kc Kd or Qc Qd, the second Ac Ad or
//! Qh Jh, each with weight 1. The second's hands wait, worth 0 while they are ahead. Qh Jh is passed: now worth 10. Qc Qd arrives: 10. Kc Kd arrives: 10. Ac Ad is
//! never passed. Together 20.
//!
//! An arriving hand {c, d} meets, beside the traverser's {a, b}, the waiting weight without any of the four cards: all of it, less what holds one
//! of them, plus what holds two (and was taken off twice). Sorted by a and b that is
//!
//! - one number (`met`), one for each card (`less`) and the waiting weight of {a, b} itself;
//! - the same of the arriving hands that hold a or b, which must be taken out: again a number by card and a row by card (`with_card`).
//!
//! So an arriving hand changes three rows of 52 numbers, a waiting one a few numbers, and the traverser's hand reads about ten. Formulas:
//! docs/reference/multiway.md, "Three players, many hands".
//!
//! Made from GTOpen, https://github.com/MatthewPDingle/GTOpen, by MatthewPDingle: crates/solver/src/multiway/pairs.rs (`weigh`, `pair_up`, `paired`) and eval.rs (`InOrder`, `side_in_order`)
//! at commit 9d951ccdb831397b8b1d05d1f6d3a032381bd7d0 (version 1.133.1), licensed under the Apache License, Version 2.0
//! (third_party/GTOpen-LICENSE-2.0.txt). Changed by Theta: every name; the tables' layout; the walk; the tests.

use super::holdings::{at, bump, plus, times, F32Holdings, F32Row};
use super::live::{LiveHand, CARDS};

/// The way a walk goes through the strengths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Walk {
    /// From the weakest hand on.
    Up,
    /// From the strongest hand on.
    Down,
}

/// What a pair is worth by where its waiting hand stands when the other arrives: still ahead on the walk, tied, or passed.
#[derive(Clone, Copy, Debug)]
pub(super) struct Worth {
    pub ahead: f64,
    pub tied: f64,
    pub passed: f64,
}

/// Which pairs count beside a hand of the traverser.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Counts {
    /// Every pair.
    All,
    /// Those the walk comes to before the traverser's hand: on the way up both weaker, on the way down both stronger.
    Before,
}

/// See the head of the file.
pub(super) struct OrderedPairs {
    /// The waiting hands, each with its weight times its worth now.
    waiting: F32Holdings,
    /// Their sums by card again, to be read in whole registers.
    by_card: F32Row,
    /// The weight of the hands that arrived.
    arrived: f64,
    /// What they met, were it only for their own cards.
    met: f64,
    /// By card: what they met less for it.
    less: F32Row,
    /// By card, of the arrived hands with it: `met`, and `less` with the waiting weight of the two cards added.
    met_with_card: [f64; CARDS],
    with_card: [F32Row; CARDS],
    /// At (a, b), a < b: what the arrived hand {a, b} adds to both of its cards, and would be taken out twice.
    same_hand: Box<[[f64; CARDS]; CARDS]>,
    /// At (a, b), a < b: what the waiting hand {a, b} missed: its weight times what arrived before it had it.
    missed: Box<[[f64; CARDS]; CARDS]>,
}

impl OrderedPairs {
    pub(super) fn new() -> Box<OrderedPairs> {
        Box::new(OrderedPairs {
            waiting: F32Holdings::EMPTY,
            by_card: F32Row::ZERO,
            arrived: 0.0,
            met: 0.0,
            less: F32Row::ZERO,
            met_with_card: [0.0; CARDS],
            with_card: [F32Row::ZERO; CARDS],
            same_hand: Box::new([[0.0; CARDS]; CARDS]),
            missed: Box::new([[0.0; CARDS]; CARDS]),
        })
    }

    fn clear(&mut self) {
        self.waiting.clear();
        self.by_card = F32Row::ZERO;
        self.arrived = 0.0;
        self.met = 0.0;
        self.less = F32Row::ZERO;
        self.met_with_card = [0.0; CARDS];
        self.with_card.fill(F32Row::ZERO);
        self.same_hand.as_flattened_mut().fill(0.0);
        self.missed.as_flattened_mut().fill(0.0);
    }

    /// A waiting hand gains this weight (times its worth).
    #[inline(always)]
    fn wait(&mut self, hand: &LiveHand, more: f64) {
        let (a, b) = hand.cards();
        self.waiting.add((a, b), more);
        bump(&mut self.by_card, a, more);
        bump(&mut self.by_card, b, more);
        self.missed[a][b] += more * self.arrived;
    }

    #[inline(always)]
    fn arrive(&mut self, hand: &LiveHand) {
        let (c, d) = hand.cards();
        let weight = hand.reach;
        let (with_c, with_d) = (&self.waiting.weight[c], &self.waiting.weight[d]);
        let both = at(with_c, d);
        let met =
            self.waiting.all - at(&self.waiting.by_card, c) - at(&self.waiting.by_card, d) + both;
        let Ok([row_c, row_d]) = self.with_card.get_disjoint_mut([c, d]) else {
            unreachable!("a hand has two cards")
        };
        for group in 0..with_c.0.len() {
            let (from_c, from_d) = (with_c.0[group], with_d.0[group]);
            let all = times(self.by_card.0[group], -1.0);
            let less = plus(plus(from_c, from_d), all);
            self.less.0[group] = plus(self.less.0[group], times(less, weight as f32));
            row_c.0[group] = plus(row_c.0[group], times(plus(less, from_c), weight as f32));
            row_d.0[group] = plus(row_d.0[group], times(plus(less, from_d), weight as f32));
        }
        self.met += weight * met;
        self.met_with_card[c] += weight * met;
        self.met_with_card[d] += weight * met;
        let own = met + 3.0 * both - at(&self.waiting.by_card, c) - at(&self.waiting.by_card, d);
        self.same_hand[c][d] += weight * own;
        self.arrived += weight;
    }

    /// The worth of all pairs so far that share no card with each other nor with this hand.
    #[inline(always)]
    fn beside(&self, hand: &LiveHand) -> f64 {
        let (a, b) = hand.cards();
        let less = at(&self.less, a) + at(&self.less, b);
        let itself = at(&self.waiting.weight[a], b) * self.arrived - self.missed[a][b];
        let holding = |card: usize, other: usize| {
            self.met_with_card[card]
                + at(&self.with_card[card], card)
                + at(&self.with_card[card], other)
        };
        (self.met - holding(a, b) - holding(b, a)) + (less + itself + self.same_hand[a][b])
    }

    /// Adds to each of the traverser's hands the worth of the pairs of a `waiting` and an `arriving` hand. All lists from the weakest hand on.
    pub(super) fn add(
        &mut self,
        walk: Walk,
        counts: Counts,
        worth: Worth,
        [waiting, arriving]: [&[LiveHand]; 2],
        mine: &[LiveHand],
        values: &mut [f64],
    ) {
        self.clear();
        if worth.ahead != 0.0 {
            waiting
                .iter()
                .for_each(|h| self.wait(h, worth.ahead * h.reach));
        }
        let (mut ahead, mut to_arrive, mut to_read) = (waiting, arriving, mine);
        while let Some(next) = end(to_arrive, walk) {
            let strength = next.strength;
            if counts == Counts::Before {
                // (His hands that tie with the arriving ones are not behind them.)
                for hand in take(&mut to_read, walk, |h| {
                    !is_before(walk, strength, h.strength)
                }) {
                    values[hand.at as usize] += self.beside(hand);
                }
            }
            for hand in take(&mut ahead, walk, |h| is_before(walk, h.strength, strength)) {
                self.wait(hand, (worth.passed - worth.ahead) * hand.reach);
            }
            let tied = take(&mut ahead, walk, |h| h.strength == strength);
            tied.iter()
                .for_each(|h| self.wait(h, (worth.tied - worth.ahead) * h.reach));
            take(&mut to_arrive, walk, |h| h.strength == strength)
                .iter()
                .for_each(|h| self.arrive(h));
            tied.iter()
                .for_each(|h| self.wait(h, (worth.passed - worth.tied) * h.reach));
        }
        for hand in to_read {
            values[hand.at as usize] += self.beside(hand);
        }
    }
}

/// Whether the walk comes to strength `one` before it comes to `other`.
#[inline(always)]
fn is_before(walk: Walk, one: u16, other: u16) -> bool {
    match walk {
        Walk::Up => one < other,
        Walk::Down => one > other,
    }
}

/// The hand the walk comes to next.
#[inline(always)]
fn end(hands: &[LiveHand], walk: Walk) -> Option<&LiveHand> {
    match walk {
        Walk::Up => hands.first(),
        Walk::Down => hands.last(),
    }
}

/// Takes the next hands of the walk off `hands`, as long as they are `wanted`.
#[inline(always)]
fn take<'a>(
    hands: &mut &'a [LiveHand],
    walk: Walk,
    wanted: impl Fn(&LiveHand) -> bool,
) -> &'a [LiveHand] {
    let (taken, rest) = match walk {
        Walk::Up => hands.split_at(hands.iter().take_while(|h| wanted(h)).count()),
        Walk::Down => {
            let (rest, taken) =
                hands.split_at(hands.len() - hands.iter().rev().take_while(|h| wanted(h)).count());
            (taken, rest)
        }
    };
    *hands = rest;
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The example at the head of the file, and the traverser not folded: with a hand between the others', and with a card of one of them.
    #[test]
    fn two_hands_each() {
        let hand = |text: &str, strength: u16| {
            let cards = crate::cards::parse_board(text).unwrap();
            LiveHand {
                low: cards[0].min(cards[1]),
                high: cards[0].max(cards[1]),
                at: 0,
                strength,
                reach: 1.0,
            }
        };
        let (first, second) = (
            [hand("QcQd", 2), hand("KcKd", 3)],
            [hand("QhJh", 1), hand("AcAd", 4)],
        );
        let worth = Worth {
            ahead: 0.0,
            tied: 5.0,
            passed: 10.0,
        };
        let mut pairs = OrderedPairs::new();
        let mut ask = |walk, counts, mine: LiveHand| {
            let mut value = [0.0];
            let lists = match walk {
                Walk::Up => [&second[..], &first[..]],
                Walk::Down => [&first[..], &second[..]],
            };
            pairs.add(walk, counts, worth, lists, &[mine], &mut value);
            value[0]
        };
        for walk in [Walk::Up, Walk::Down] {
            assert_eq!(ask(walk, Counts::All, hand("AsKs", 0)), 20.0);
            // The first has only Qc Qd beside him.
            assert_eq!(ask(walk, Counts::All, hand("AsKc", 0)), 10.0);
        }
        // Both weaker than he: Qc Qd over Qh Jh. Both stronger: Kc Kd over Qh Jh is not.
        assert_eq!(ask(Walk::Up, Counts::Before, hand("7s7c", 3)), 10.0);
        assert_eq!(ask(Walk::Down, Counts::Before, hand("7s7c", 3)), 0.0);
        assert_eq!(ask(Walk::Down, Counts::Before, hand("7s7c", 0)), 20.0);
    }
}
