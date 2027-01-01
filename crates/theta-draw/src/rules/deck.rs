//! Deck, deal, and WSOP draw reshuffle.
//!
//! Current-draw discards stay out unless nothing else is left. The last stub card is used if it can finish every remaining
//! draw of the round; otherwise it is shuffled with the muck and earlier discards.

use super::RuleError;
use theta_cards::cards::Card;

#[derive(Clone, Debug)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn gen_range(&mut self, n: usize) -> usize {
        (self.next() as usize) % n
    }
}

fn shuffle(cards: &mut [Card], rng: &mut Rng) {
    for i in (1..cards.len()).rev() {
        let j = rng.gen_range(i + 1);
        cards.swap(i, j);
    }
}

/// The live deck of one hand.
#[derive(Clone, Debug)]
pub struct Deck {
    stub: Vec<Card>,
    muck: Vec<Card>,
    earlier: Vec<Card>,
    current: Vec<Card>,
    burns: Vec<Card>,
    rng_seed: u64,
    rng: Rng,
}

impl Deck {
    /// A shuffled 52-card deck.
    pub fn shuffled(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let mut stub: Vec<Card> = (0..52).collect();
        shuffle(&mut stub, &mut rng);
        Self {
            stub,
            muck: Vec::new(),
            earlier: Vec::new(),
            current: Vec::new(),
            burns: Vec::new(),
            rng_seed: seed,
            rng,
        }
    }

    /// Cards left in the stub.
    pub fn stub_len(&self) -> usize {
        self.stub.len()
    }

    /// The card that `take` would deal next, if the stub is not empty.
    pub fn peek(&self) -> Option<Card> {
        self.stub.last().copied()
    }

    /// Burn one card. Burns stay out of the reshuffle. `still_needed` counts this burn and
    /// every replacement still to come this round.
    pub fn burn(&mut self, still_needed: usize) -> Result<Card, RuleError> {
        let c = self.take(still_needed)?;
        self.burns.push(c);
        Ok(c)
    }

    /// Deal one card. `still_needed` is how many cards this draw round still needs, including this one.
    pub fn take(&mut self, still_needed: usize) -> Result<Card, RuleError> {
        if self.stub.len() > 1 {
            return Ok(self.stub.pop().unwrap());
        }
        if self.stub.len() == 1 && still_needed <= 1 {
            return Ok(self.stub.pop().unwrap());
        }
        self.reshuffle()?;
        self.stub.pop().ok_or(RuleError::DeckEmpty)
    }

    /// Folded cards go to the muck.
    pub fn muck_hand(&mut self, cards: [Card; 4]) {
        self.muck.extend_from_slice(&cards);
    }

    /// Discards of the current draw. They stay out until the round ends.
    pub fn discard(&mut self, card: Card) {
        self.current.push(card);
    }

    /// End of a draw round: current discards become earlier discards.
    pub fn end_draw_round(&mut self) {
        self.earlier.append(&mut self.current);
    }

    fn reshuffle(&mut self) -> Result<(), RuleError> {
        let mut pile = Vec::new();
        pile.append(&mut self.stub);
        pile.append(&mut self.muck);
        pile.append(&mut self.earlier);
        if pile.is_empty() {
            // Seven or eight players can need more cards than are left. Only then do this
            // round's discards come back.
            pile.append(&mut self.current);
        }
        if pile.is_empty() {
            return Err(RuleError::DeckEmpty);
        }
        // Mix with a fresh stream so the same seed stays repeatable.
        self.rng_seed = self.rng.next();
        shuffle(&mut pile, &mut self.rng);
        self.stub = pile;
        Ok(())
    }

    /// True when `card` is among current-draw discards.
    pub fn is_current_discard(&self, card: Card) -> bool {
        self.current.contains(&card)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_stub_used_when_it_finishes_the_round() {
        let mut d = Deck::shuffled(1);
        while d.stub_len() > 1 {
            d.take(2).unwrap();
        }
        assert_eq!(d.stub_len(), 1);
        let last = d.stub[0];
        assert_eq!(d.take(1).unwrap(), last);
    }

    #[test]
    fn current_discards_stay_out_of_a_reshuffle() {
        let mut d = Deck::shuffled(2);
        let keep = d.take(10).unwrap();
        d.discard(keep);
        // Drain the stub so the next take must reshuffle.
        while d.stub_len() > 0 {
            let c = d.stub.pop().unwrap();
            d.muck.push(c);
        }
        let drawn = d.take(3).unwrap();
        assert_ne!(drawn, keep);
        assert!(!d.stub.contains(&keep));
        assert!(d.is_current_discard(keep));
    }
}
