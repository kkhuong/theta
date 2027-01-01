//! What the two four-player counts (`four.rs`, `ordered.rs`) read and write alike: the live hands, and the values.

use super::{combo_cards_table, snap, Terminal, SNAP};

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

impl LiveHand {
    /// Its cards, the lower one first.
    #[inline(always)]
    pub fn cards(&self) -> (usize, usize) {
        (self.low as usize, self.high as usize)
    }

    #[inline(always)]
    pub fn shares_a_card(&self, other: &LiveHand) -> bool {
        self.low == other.low
            || self.low == other.high
            || self.high == other.low
            || self.high == other.high
    }
}

impl Terminal<'_> {
    /// Player `p`'s live hands from the weakest to the strongest (`order` is a buffer).
    pub(super) fn live_hands(&self, p: usize, order: &mut Vec<u32>, into: &mut Vec<LiveHand>) {
        let cards = combo_cards_table();
        self.by_strength(p, order);
        into.clear();
        into.extend(order.iter().map(|&h| {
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
        }));
    }

    /// The values by hand, those that are noise next to the terminal's scale as exactly 0 (`SNAP`).
    pub(super) fn emit_snapped(&self, values: &[f64], mut emit: impl FnMut(usize, f64)) {
        let noise = self.noise();
        for (h, &v) in values.iter().enumerate() {
            emit(h, snap(v, noise));
        }
    }

    /// Below this a value is 0 but for the rounding of the sums it is the difference of.
    pub(super) fn noise(&self) -> f64 {
        let largest = self
            .table
            .iter()
            .skip(self.trav)
            .step_by(self.n())
            .fold(0f64, |m, x| m.max(x.abs() as f64));
        let reach = |p: &usize| self.reach[*p].iter().map(|&x| x as f64).sum::<f64>();
        SNAP * largest * self.opponents().iter().map(reach).product::<f64>()
    }
}
