//! Hand evaluator for 5 to 7 cards. Bigger value = better hand.
//!
//! Value = `category << 20 | ranks`, where `ranks` packs up to five ranks (4 bits each, most
//! significant first). Categories: 0 high card .. 8 straight flush.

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

/// Live combos on a five-card board, weakest evaluator key first.
///
/// Combos are pushed in increasing combo index and sorted by `eval` only.
/// Equal keys stay in that increasing combo index. That order is not the
/// partition of `0x1400057a0`. A blocked combo is absent. A unique key's
/// index is the count of live combos with a strictly smaller key.
pub fn river_live_order(board: &[Card]) -> Vec<u16> {
    use crate::cards::{combo_cards, mask_of, NUM_COMBOS};
    let blocked = mask_of(board);
    if board.len() != 5 {
        return Vec::new();
    }
    let mut live = Vec::new();
    for combo in 0..NUM_COMBOS {
        let (hi, lo) = combo_cards(combo);
        if blocked & (1u64 << hi | 1u64 << lo) != 0 {
            continue;
        }
        let mut cards = [0u8; 7];
        cards[..5].copy_from_slice(board);
        cards[5] = hi;
        cards[6] = lo;
        live.push((eval(&cards), combo as u16));
    }
    live.sort_by_key(|(key, _)| *key);
    live.into_iter().map(|(_, combo)| combo).collect()
}

/// Strength position of every combo. A blocked combo is `u16::MAX`.
pub fn river_strength_pos(board: &[Card]) -> [u16; crate::cards::NUM_COMBOS] {
    let mut pos = [u16::MAX; crate::cards::NUM_COMBOS];
    for (k, &combo) in river_live_order(board).iter().enumerate() {
        pos[combo as usize] = k as u16;
    }
    pos
}

/// `0x14001f9c0` on a river. `positive[combo]` is the gathered bit.
///
/// Groups walk strongest to weakest. At each group the pending card counts
/// flush into the running totals, then each member stores
/// `flushed_count - card0 - card1`. A set bit adds one to both cards and to
/// the pending count. Ties do not count each other. A combo that is not
/// live stays 0.
pub fn river_removal_counters(board: &[Card], positive: &[bool; crate::cards::NUM_COMBOS]) -> [i32; crate::cards::NUM_COMBOS] {
    use crate::cards::{combo_cards, NUM_COMBOS};
    let mut dest = [0i32; NUM_COMBOS];
    let order = river_live_order(board);
    if order.is_empty() {
        return dest;
    }
    let key_of = |combo: u16| -> u32 {
        let (hi, lo) = combo_cards(combo as usize);
        let mut cards = [0u8; 7];
        cards[..5].copy_from_slice(&board[..5]);
        cards[5] = hi;
        cards[6] = lo;
        eval(&cards)
    };
    let mut s = 0i32;
    let mut pending = 0i32;
    let mut h0 = [0i32; 52];
    let mut h1 = [0i32; 52];
    let mut i = order.len();
    while i > 0 {
        let key = key_of(order[i - 1]);
        let end = i;
        let mut start = i - 1;
        while start > 0 && key_of(order[start - 1]) == key {
            start -= 1;
        }
        s += pending;
        for c in 0..52 {
            h0[c] += h1[c];
            h1[c] = 0;
        }
        pending = 0;
        for &combo in &order[start..end] {
            let (hi, lo) = combo_cards(combo as usize);
            dest[combo as usize] = s - h0[hi as usize] - h0[lo as usize];
            if positive[combo as usize] {
                h1[hi as usize] += 1;
                h1[lo as usize] += 1;
                pending += 1;
            }
        }
        i = start;
    }
    dest
}

/// Kind 5. `dest[k]` is `src` at the live combo of strength `k`.
/// The bytes past the live count stay 0.
pub fn river_lock_scatter(board: &[Card], src: &[u8]) -> [u8; crate::cards::NUM_COMBOS] {
    let mut dest = [0u8; crate::cards::NUM_COMBOS];
    for (k, &combo) in river_live_order(board).iter().enumerate() {
        let i = combo as usize;
        if i < src.len() {
            dest[k] = src[i];
        }
    }
    dest
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;

    fn v(s: &str) -> u32 {
        eval(&parse_board(s).unwrap())
    }

    #[test]
    fn ordering() {
        assert!(v("AsKsQsJsTs") > v("9h9d9c9s2d"));
        assert!(v("Ah2d3c4s5h") < v("2h3d4c5s6h"));
        assert_eq!(category(v("Ah2d3c4s5h")), STRAIGHT);
        assert!(v("KhKdKc2s2h3c4d") > v("QhQdQcAsAhKcKd"));
        assert!(v("AhAd7c7s5h5c2d") < v("AhAd7c7s8h5c2d")); // kicker counts
                                                            // AA77 with a third pair: the kicker is the 5 (rank index 3).
        assert_eq!(
            v("AhAd7c7s5h5c2d"),
            TWO_PAIR << 20 | 12 << 16 | 5 << 12 | 3 << 8
        );
    }

    /// Category counts over all 2,598,960 five-card hands.
    #[test]
    fn five_card_census() {
        let mut n = [0u32; 9];
        let mut h = [0u8; 5];
        for a in 0..52u8 {
            h[0] = a;
            for b in 0..a {
                h[1] = b;
                for c in 0..b {
                    h[2] = c;
                    for d in 0..c {
                        h[3] = d;
                        for e in 0..d {
                            h[4] = e;
                            n[category(eval(&h)) as usize] += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(
            n,
            [1302540, 1098240, 123552, 54912, 10200, 5108, 3744, 624, 40]
        );
    }

    /// KdKh and KdKs tie. KdQc shares Kd with both, so its counter is 0.
    /// KsQc shares Ks with KdKs only, so its counter is 1.
    #[test]
    fn river_removal_counts_the_shared_king() {
        use crate::cards::{combo_cards, combo_index, parse_card};
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let idx = |name: &str| {
            let a = parse_card(&name[..2]).unwrap();
            let b = parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        let mut positive = [false; crate::cards::NUM_COMBOS];
        for name in ["KdKh", "KdKs", "KdQc", "KsQc"] {
            positive[idx(name)] = true;
        }
        let counters = river_removal_counters(&board, &positive);
        assert_eq!(counters[idx("KdKh")], 0);
        assert_eq!(counters[idx("KdKs")], 0);
        assert_eq!(counters[idx("KdQc")], 0);
        assert_eq!(counters[idx("KsQc")], 1);

        let order = river_live_order(&board);
        assert_eq!(order.len(), 1081);
        // JsTs is the only jack-high straight flush on this board.
        let sf = parse_board("9s 8s 7s 2c 3d").unwrap();
        let js_ts = idx("JsTs");
        let sf_order = river_live_order(&sf);
        let k = sf_order.iter().position(|&c| c == js_ts as u16).unwrap();
        let key = {
            let (hi, lo) = combo_cards(js_ts);
            let mut cards = sf.clone();
            cards.push(hi);
            cards.push(lo);
            eval(&cards)
        };
        let prev = if k == 0 {
            None
        } else {
            let (hi, lo) = combo_cards(sf_order[k - 1] as usize);
            let mut c = sf.clone();
            c.push(hi);
            c.push(lo);
            Some(eval(&c))
        };
        let next = if k + 1 == sf_order.len() {
            None
        } else {
            let (hi, lo) = combo_cards(sf_order[k + 1] as usize);
            let mut c = sf.clone();
            c.push(hi);
            c.push(lo);
            Some(eval(&c))
        };
        assert_ne!(prev, Some(key));
        assert_ne!(next, Some(key));
        let weaker = sf_order
            .iter()
            .filter(|&&c| {
                let (hi, lo) = combo_cards(c as usize);
                let mut cards = sf.clone();
                cards.push(hi);
                cards.push(lo);
                eval(&cards) < key
            })
            .count();
        assert_eq!(k, weaker);
        let pos = river_strength_pos(&sf);
        assert_eq!(pos[js_ts] as usize, k);
        let mut src = [0u8; crate::cards::NUM_COMBOS];
        src[js_ts] = 1;
        let scattered = river_lock_scatter(&sf, &src);
        assert_eq!(scattered[k], 1);
        assert_eq!(scattered.iter().filter(|&&b| b == 1).count(), 1);
    }
}
