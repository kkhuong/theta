//! What the counts by prize (`four.rs`) read alike: the live hands.

use super::four::OPPONENTS;
use super::{combo_cards_table, Terminal};

pub(super) const CARDS: usize = 52;

/// A hand that can be there.
#[derive(Clone, Copy)]
pub(super) struct LiveHand {
    pub low: u8,
    pub high: u8,
    /// Its place in the player's list.
    pub at: u16,
    pub strength: u16,
    /// 1 for the traverser's.
    pub reach: f64,
}

const NO_HAND: LiveHand = LiveHand {
    low: 0,
    high: 0,
    at: 0,
    strength: 0,
    reach: 0.0,
};

impl LiveHand {
    /// Its cards, the lower one first.
    #[inline(always)]
    pub fn cards(&self) -> (usize, usize) {
        (self.low as usize, self.high as usize)
    }

    /// Its cards as bits.
    #[inline(always)]
    pub fn mask(&self) -> u64 {
        1 << self.low | 1 << self.high
    }

    #[inline(always)]
    pub fn shares_a_card(&self, other: &LiveHand) -> bool {
        self.low == other.low
            || self.low == other.high
            || self.high == other.low
            || self.high == other.high
    }
}

/// The cards of a set (bits), lowest first.
#[inline(always)]
pub(super) fn cards_of(mut set: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        let card = set.trailing_zeros() as usize;
        (set != 0).then(|| {
            set &= set - 1;
            card
        })
    })
}

/// Every card that one of these hands holds (bits).
#[inline(always)]
pub(super) fn cards_held<'a>(hands: impl IntoIterator<Item = &'a LiveHand>) -> u64 {
    hands.into_iter().fold(0, |cards, h| cards | h.mask())
}

/// Everybody's live hands (kept by a thread as buffers from one terminal to the next).
#[derive(Default)]
pub(super) struct AllHands {
    order: Vec<u32>,
    pub mine: Vec<LiveHand>,
    pub theirs: [Vec<LiveHand>; OPPONENTS],
}

impl AllHands {
    pub(super) fn read(&mut self, t: &Terminal) {
        t.live_hands(t.trav, &mut self.order, &mut self.mine);
        let opponents = t.opponents();
        for (i, hands) in self.theirs.iter_mut().enumerate() {
            match opponents.get(i) {
                Some(&p) => t.live_hands(p, &mut self.order, hands),
                None => hands.clear(),
            }
        }
    }
}

impl Terminal<'_> {
    /// Player `p`'s live hands from the weakest to the strongest (`order` is a buffer).
    pub(super) fn live_hands(&self, p: usize, order: &mut Vec<u32>, into: &mut Vec<LiveHand>) {
        let cards = combo_cards_table();
        let by_strength = match self.order {
            Some(known) => &known[p],
            None => {
                self.by_strength(p, order);
                &*order
            }
        };
        let hand = |h: u32| {
            let combo = self.hands[p][h as usize] as usize;
            let (c, d) = cards[combo];
            let reach = if p == self.trav {
                1.0
            } else {
                self.reach[p][h as usize] as f64
            };
            LiveHand {
                low: c.min(d),
                high: c.max(d),
                at: h as u16,
                strength: self.strength[combo],
                reach,
            }
        };
        // Every hand is written and only a live one kept: which are live is hard to guess, and a wrong guess costs the
        // processor more than the write (the list took a sixth of a showdown's time).
        into.clear();
        into.resize(by_strength.len(), NO_HAND);
        let mut live = 0;
        for &h in by_strength {
            into[live] = hand(h);
            live += usize::from(into[live].reach != 0.0);
        }
        into.truncate(live);
    }
}
