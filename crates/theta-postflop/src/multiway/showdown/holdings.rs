//! One opponent's hands as far as they are in, by their cards: what every count that lets hands enter one by one keeps (`pairs.rs` for three and four
//! players, `by_order.rs` for three, `deals.rs` for four).

use super::live::CARDS;
use crate::cards::{cards_in, mask_of_two};
use std::ops::{Add, Mul};

/// What a table is kept in: f64, or f32 where the last digits do not matter. (A register holds twice as many.)
pub(super) trait Number: Copy + Add<Output = Self> + Mul<Output = Self> {
    const ZERO: Self;
    fn of(x: f64) -> Self;
    fn exact(self) -> f64;
}

impl Number for f64 {
    const ZERO: f64 = 0.0;
    #[inline(always)]
    fn of(x: f64) -> f64 {
        x
    }
    #[inline(always)]
    fn exact(self) -> f64 {
        self
    }
}

impl Number for f32 {
    const ZERO: f32 = 0.0;
    #[inline(always)]
    fn of(x: f64) -> f32 {
        x as f32
    }
    #[inline(always)]
    fn exact(self) -> f64 {
        self.into()
    }
}

/// So many f64 are added and multiplied in one step: a vector register on processors that have AVX.
pub(super) const LANES: usize = 4;

/// A number for each card, in `N` groups of `G`, a register each. (Aligned to a cache line: with rows across two lines a showdown took half as long again.)
#[derive(Clone, Copy)]
#[repr(align(64))]
pub(super) struct Row<T, const G: usize, const N: usize>(pub [[T; G]; N]);
pub(super) type F64Row = Row<f64, LANES, { CARDS / LANES }>;
/// (52 cards: four places at the end are never used.)
pub(super) type F32Row = Row<f32, 8, { CARDS.div_ceil(8) }>;
pub(super) type F32Holdings = Holdings<f32, 8, { CARDS.div_ceil(8) }>;
/// A number for each two cards.
pub(super) type Grid = Box<[F64Row; CARDS]>;

pub(super) const ZERO: F64Row = Row::ZERO;

pub(super) fn grid() -> Grid {
    Box::new([ZERO; CARDS])
}

impl<T: Number, const G: usize, const N: usize> Row<T, G, N> {
    pub(super) const ZERO: Row<T, G, N> = Row([[T::ZERO; G]; N]);
}

// (Whole groups in, whole groups out: written so, the compiler makes each of these one instruction.)
#[inline(always)]
pub(super) fn plus<T: Number, const G: usize>(x: [T; G], y: [T; G]) -> [T; G] {
    std::array::from_fn(|k| x[k] + y[k])
}

#[inline(always)]
pub(super) fn times<T: Number, const G: usize>(x: [T; G], by: T) -> [T; G] {
    x.map(|x| x * by)
}

#[inline(always)]
pub(super) fn at<T: Number, const G: usize, const N: usize>(row: &Row<T, G, N>, c: usize) -> f64 {
    row.0.as_flattened()[c].exact()
}

#[inline(always)]
pub(super) fn bump<T: Number, const G: usize, const N: usize>(
    row: &mut Row<T, G, N>,
    c: usize,
    by: f64,
) {
    let x = &mut row.0.as_flattened_mut()[c];
    *x = *x + T::of(by);
}

pub(super) struct Holdings<T, const G: usize, const N: usize> {
    /// At (c, d) and (d, c) the weight of the hand {c, d}.
    pub weight: [Row<T, G, N>; CARDS],
    /// The weight of the hands with this card.
    pub by_card: F64Row,
    /// The weight of all hands.
    pub all: f64,
    /// The cards of the hands that are in (bits).
    held: u64,
}

/// By card c: the cards d for which the hand {c, d} is in (bits). For who goes through them one by one.
pub(super) type Partners = [u64; CARDS];

impl<T: Number, const G: usize, const N: usize> Holdings<T, G, N> {
    pub(super) const EMPTY: Holdings<T, G, N> = Holdings {
        weight: [Row::ZERO; CARDS],
        by_card: ZERO,
        all: 0.0,
        held: 0,
    };

    /// The hand {p, q} gains the weight `w`.
    #[inline(always)]
    pub(super) fn add(&mut self, (p, q): (usize, usize), w: f64) {
        self.all += w;
        self.held |= mask_of_two(p, q);
        for (c, d) in [(p, q), (q, p)] {
            bump(&mut self.by_card, c, w);
            bump(&mut self.weight[c], d, w);
        }
    }

    /// Every hand out again. Gives the cards they held (bits).
    pub(super) fn clear(&mut self) -> u64 {
        let held = std::mem::take(&mut self.held);
        cards_in(held).for_each(|c| self.weight[c] = Row::ZERO);
        self.by_card = ZERO;
        self.all = 0.0;
        held
    }
}
