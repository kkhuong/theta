//! Hand evaluator for 5 to 7 cards (copied from theta-postflop / hiros-rs `eval.rs`, same values).
//! Bigger value = better hand: `category << 20 | ranks`.

use crate::cards::{rank, suit, Card};

pub const HIGH: u32 = 0;
pub const PAIR: u32 = 1;
pub const TWO_PAIR: u32 = 2;
pub const TRIPS: u32 = 3;
pub const STRAIGHT: u32 = 4;
pub const FLUSH: u32 = 5;
pub const FULL_HOUSE: u32 = 6;
pub const QUADS: u32 = 7;
pub const STRAIGHT_FLUSH: u32 = 8;

#[inline]
pub fn category(v: u32) -> u32 {
    v >> 20
}

/// Highest rank of a straight inside a rank mask (ace may play low).
fn straight_high(m: u16) -> Option<u32> {
    for h in (4..13).rev() {
        if (m >> (h - 4)) & 0x1F == 0x1F {
            return Some(h as u32);
        }
    }
    if m & 0x100F == 0x100F {
        return Some(3);
    }
    None
}

/// Pack the `n` highest ranks of a mask, most significant first, into the low 20 bits.
fn top_ranks(m: u16, n: usize) -> u32 {
    let mut out = 0u32;
    let mut taken = 0;
    for r in (0..13).rev() {
        if taken == n {
            break;
        }
        if m & (1 << r) != 0 {
            out |= (r as u32) << (16 - 4 * taken);
            taken += 1;
        }
    }
    out
}

pub fn eval(cards: &[Card]) -> u32 {
    debug_assert!((5..=7).contains(&cards.len()));
    let mut by_suit = [0u16; 4];
    let mut counts = [0u8; 13];
    let mut all = 0u16;
    for &c in cards {
        let r = rank(c) as usize;
        by_suit[suit(c) as usize] |= 1 << r;
        counts[r] += 1;
        all |= 1 << r;
    }
    // With at most 7 cards a flush can't coexist with quads or a full house.
    for m in by_suit {
        if m.count_ones() >= 5 {
            if let Some(h) = straight_high(m) {
                return STRAIGHT_FLUSH << 20 | h << 16;
            }
            return FLUSH << 20 | top_ranks(m, 5);
        }
    }
    let (mut quad, mut trips, mut pairs) = (None, [0u32; 2], [0u32; 3]);
    let (mut nt, mut np) = (0, 0);
    for r in (0..13u32).rev() {
        match counts[r as usize] {
            4 => quad = Some(r),
            3 if nt < 2 => {
                trips[nt] = r;
                nt += 1;
            }
            2 if np < 3 => {
                pairs[np] = r;
                np += 1;
            }
            _ => {}
        }
    }
    if let Some(q) = quad {
        return QUADS << 20 | q << 16 | top_ranks(all & !(1 << q), 1) >> 4;
    }
    if nt >= 1 && (nt >= 2 || np >= 1) {
        let p = if nt >= 2 {
            trips[1].max(if np > 0 { pairs[0] } else { 0 })
        } else {
            pairs[0]
        };
        return FULL_HOUSE << 20 | trips[0] << 16 | p << 12;
    }
    if let Some(h) = straight_high(all) {
        return STRAIGHT << 20 | h << 16;
    }
    if nt == 1 {
        let t = trips[0];
        return TRIPS << 20 | t << 16 | top_ranks(all & !(1 << t), 2) >> 4;
    }
    if np >= 2 {
        let (a, b) = (pairs[0], pairs[1]);
        return TWO_PAIR << 20 | a << 16 | b << 12 | top_ranks(all & !(1 << a) & !(1 << b), 1) >> 8;
    }
    if np == 1 {
        let p = pairs[0];
        return PAIR << 20 | p << 16 | top_ranks(all & !(1 << p), 3) >> 4;
    }
    HIGH << 20 | top_ranks(all, 5)
}
