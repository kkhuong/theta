//! One opponent's hands as far as they are in, by their cards: what the counts of pairs and deals (`pairs.rs`, `deals.rs`, `few_hands.rs`) keep.

use super::live::{cards_of, CARDS};
use crate::simd::v::V;

/// A number for each card stands in groups of four (one vector register on processors that have AVX).
pub(super) const LANES: usize = 4;

/// (Aligned: no vector lies across two cache lines.)
#[derive(Clone, Copy)]
#[repr(align(32))]
pub(super) struct Row(pub [V<LANES>; CARDS / LANES]);
/// A number for each two cards.
pub(super) type Grid = Box<[Row; CARDS]>;

pub(super) const ZERO: Row = Row([[0.0; LANES]; CARDS / LANES]);

/// The same number for four cards.
#[inline(always)]
pub(super) fn splat(x: f64) -> V<LANES> {
    [x; LANES]
}

pub(super) fn grid() -> Grid {
    Box::new([ZERO; CARDS])
}

#[inline(always)]
pub(super) fn at(row: &Row, c: usize) -> f64 {
    row.0.as_flattened()[c]
}

#[inline(always)]
pub(super) fn bump(row: &mut Row, c: usize, by: f64) {
    row.0.as_flattened_mut()[c] += by;
}

pub(super) struct Holdings {
    /// At (c, d) and (d, c) the weight of the hand {c, d}.
    pub weight: Grid,
    /// By card c: the cards d for which the hand {c, d} is in (bits).
    pub partners: [u64; CARDS],
    /// The weight of the hands with this card.
    pub by_card: Row,
    /// The weight of all hands.
    pub all: f64,
}

impl Holdings {
    pub(super) fn new() -> Holdings {
        Holdings {
            weight: grid(),
            partners: [0; CARDS],
            by_card: ZERO,
            all: 0.0,
        }
    }

    /// The hand {p, q} gains the weight `w`.
    #[inline(always)]
    pub(super) fn add(&mut self, (p, q): (usize, usize), w: f64) {
        self.all += w;
        for (c, d) in [(p, q), (q, p)] {
            bump(&mut self.by_card, c, w);
            bump(&mut self.weight[c], d, w);
            self.partners[c] |= 1 << d;
        }
    }

    /// Every hand out again. Gives the cards they held (bits).
    pub(super) fn clear(&mut self) -> u64 {
        let mut held = 0;
        for (c, partners) in self.partners.iter_mut().enumerate() {
            held |= u64::from(*partners != 0) << c;
            // (Only what was filled: whole rows take longer.)
            for d in cards_of(std::mem::take(partners)) {
                self.weight[c].0.as_flattened_mut()[d] = 0.0;
            }
        }
        self.by_card = ZERO;
        self.all = 0.0;
        held
    }
}
