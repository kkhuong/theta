//! The deals of three opponents (as `deals.rs`) where one of them has few hands. Then it is quicker to go through those, one
//! by one, and to ask for the pairs of hands of the two others.
//!
//! An example. The traverser has As Ks. The opponent with the fewest hands has Qh Qd or Jc Jd. For each of the two: how much
//! do the pairs of hands of the other two opponents weigh that hold none of the four cards, and no card twice? That times
//! the weight of Qh Qd, and the same for Jc Jd, are all deals beside As Ks.
//!
//! The pairs are not listed. From the product of the two ranges' weights the pairs that share a card are taken out with
//! sums kept by card and by two cards, so a question costs the same few steps however many hands the two hold. Four of
//! the traverser's hands are asked at once, side by side in one register (`pairs.rs`).
//!
//! Going through a short range and asking for the pairs of the two others is GTOpen's method
//! (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0, crates/solver/src/multiway4/eval.rs and pairs.rs
//! at 9d951cc; written anew after it and changed by Theta; the licence: third_party/GTOpen-LICENSE-2.0.txt).

use super::four::{DealCounter, OPPONENTS};
use super::holdings::LANES;
use super::live::{cards_held, LiveHand, CARDS};
use super::pairs::{cards_of_four, F64Pairs, OfCard, Pairs};
use crate::simd::v::{add, mul};

/// Which of the two ranges of `Pairs` is this opponent's, when `fixed` is the one gone through.
fn side(opponent: usize, fixed: usize) -> usize {
    usize::from(opponent != (fixed + 1) % OPPONENTS)
}

/// See the head of the file.
pub(super) struct FewHands {
    pairs: Box<F64Pairs>,
    /// The opponent with the fewest hands.
    fewest: usize,
    /// His hands that are in, and the part of their reach.
    his: Vec<(LiveHand, f64)>,
    of_card: Box<[OfCard; CARDS]>,
}

impl FewHands {
    pub(super) fn new() -> FewHands {
        FewHands {
            pairs: Pairs::new(),
            fewest: 0,
            his: vec![],
            of_card: Box::new([OfCard::default(); CARDS]),
        }
    }

    pub(super) fn go_through(&mut self, fewest: usize) {
        self.fewest = fewest;
    }
}

impl DealCounter for FewHands {
    fn clear(&mut self) {
        self.pairs.clear();
        self.his.clear();
    }

    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        if opponent == self.fewest {
            // (More of a tied hand: it is among the last that came.)
            match self
                .his
                .iter_mut()
                .rev()
                .take_while(|(h, _)| h.strength == hand.strength)
                .find(|(h, _)| h.at == hand.at)
            {
                Some((_, weight)) => *weight += part * hand.reach,
                None => self.his.push((*hand, part * hand.reach)),
            }
        } else {
            self.pairs
                .add(side(opponent, self.fewest), hand.cards(), part * hand.reach);
        }
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if self.his.is_empty() || self.pairs.is_empty() {
            return;
        }
        let asked = cards_held(self.his.iter().map(|(h, _)| h));
        for hands in hands.chunks(LANES) {
            let beside = self.pairs.beside(hands, asked, &mut self.of_card);
            let mut sum = [0.0; LANES];
            for (his, weight) in &self.his {
                sum = add(sum, mul(beside.and(his.cards()), [*weight; LANES]));
            }
            for (h, sum) in hands.iter().zip(sum) {
                values[h.at as usize] += pay * sum;
            }
        }
    }
}

/// The deals in which one opponent has one certain hand, and the two others and the traverser none that it blocks: the pairs of the two others, times
/// its weight. (`four.rs`, `Counting::HandByHand`.)
pub(super) struct OneHand {
    pairs: Box<F64Pairs>,
    /// The opponent whose hand it is.
    whose: usize,
    /// The part of its reach that is in.
    weight: f64,
}

impl OneHand {
    pub(super) fn new() -> OneHand {
        OneHand {
            pairs: Pairs::new(),
            whose: 0,
            weight: 0.0,
        }
    }

    pub(super) fn of(&mut self, opponent: usize) {
        self.whose = opponent;
    }
}

impl DealCounter for OneHand {
    fn clear(&mut self) {
        self.pairs.clear();
        self.weight = 0.0;
    }

    fn add(&mut self, opponent: usize, hand: &LiveHand, part: f64) {
        let weight = part * hand.reach;
        if opponent == self.whose {
            self.weight += weight;
        } else {
            self.pairs
                .add(side(opponent, self.whose), hand.cards(), weight);
        }
    }

    fn add_deals(&mut self, hands: &[LiveHand], pay: f64, values: &mut [f64]) {
        if self.weight == 0.0 || self.pairs.is_empty() {
            return;
        }
        for hands in hands.chunks(LANES) {
            let pairs = self.pairs.left(cards_of_four(hands)).all();
            for (h, pairs) in hands.iter().zip(pairs) {
                values[h.at as usize] += pay * self.weight * pairs;
            }
        }
    }
}
