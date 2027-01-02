//! Pio's showdown order on a river: the live combos sorted by evaluator key with Pio's own partition (ties in
//! its order), strength positions, card-removal counters and lock scatter. Pio-specific (moved here from
//! theta-postflop in refactor phase 3); the evaluator underneath is theta-cards' (`eval`, the packed value).

use theta_postflop::cards::Card;
use theta_postflop::eval::eval;

/// `0x1400057a0` on 1326 records of `(key, combo)`.
///
/// The pivot is the unsigned key at `(low + high) / 2` toward zero.
/// A side whose index span is at most 15 is not partitioned again.
/// The larger span is pushed when the two spans differ. Then the minimum
/// of the first 16 keys, first index on a tie, is swapped to record 0, and
/// insertion moves a record only while its key is strictly smaller.
fn partition_1326(a: &mut [(u32, u16); theta_postflop::cards::NUM_COMBOS]) {
    let mut stack_lo = [0i32; 32];
    let mut stack_hi = [0i32; 32];
    let mut sp = 0i32;
    let mut low = 0i32;
    let mut high = 0x52di32;
    let mut ecx = 1i32;
    loop {
        let saved_low = low;
        let saved_high = high;
        let sum = low.wrapping_add(high);
        let pivot_at = (sum.wrapping_add((sum as u32 >> 31) as i32) >> 1) as usize;
        let pivot = a[pivot_at].0;
        let mut left = low;
        let mut r11 = ecx;
        let mut right = high;
        let edi;
        loop {
            let at_left = left;
            if a[left as usize].0 < pivot {
                left += 1;
                r11 += 1;
                continue;
            }
            while pivot < a[right as usize].0 {
                right -= 1;
            }
            if left > right {
                edi = at_left;
                break;
            }
            if left == right {
                right = left - 1;
                if r11 > right {
                    edi = r11;
                    break;
                }
                left += 1;
                r11 += 1;
                continue;
            }
            a.swap(left as usize, right as usize);
            right -= 1;
            if r11 > right {
                edi = r11;
                break;
            }
            left += 1;
            r11 += 1;
        }
        let left_span = right - saved_low;
        let right_span = saved_high - edi;
        if left_span > 15 {
            if right_span > 15 {
                if left_span > right_span {
                    stack_lo[sp as usize] = saved_low;
                    stack_hi[sp as usize] = right;
                    sp += 1;
                    low = edi;
                    high = saved_high;
                    ecx = edi + 1;
                } else {
                    stack_lo[sp as usize] = edi;
                    stack_hi[sp as usize] = saved_high;
                    sp += 1;
                    low = saved_low;
                    high = right;
                }
                continue;
            }
            low = saved_low;
            high = right;
            continue;
        }
        if right_span > 15 {
            low = edi;
            high = saved_high;
            ecx = edi + 1;
            continue;
        }
        if sp == 0 {
            break;
        }
        sp -= 1;
        low = stack_lo[sp as usize];
        high = stack_hi[sp as usize];
        ecx = low + 1;
    }
    let mut min_at = 0usize;
    for i in 1..16 {
        if a[i].0 < a[min_at].0 {
            min_at = i;
        }
    }
    a.swap(0, min_at);
    for i in 1..theta_postflop::cards::NUM_COMBOS {
        if a[i].0 >= a[i - 1].0 {
            continue;
        }
        let rec = a[i];
        let mut j = i;
        while j > 0 && rec.0 < a[j - 1].0 {
            a[j] = a[j - 1];
            j -= 1;
        }
        a[j] = rec;
    }
}

fn river_keyed_order(board: &[Card], live: &[bool; theta_postflop::cards::NUM_COMBOS]) -> Vec<u16> {
    use theta_postflop::cards::{combo_cards, mask_of, NUM_COMBOS};
    if board.len() != 5 {
        return Vec::new();
    }
    let blocked = mask_of(board);
    let mut recs = [(0u32, 0u16); NUM_COMBOS];
    for combo in 0..NUM_COMBOS {
        let (hi, lo) = combo_cards(combo);
        let key = if !live[combo] || blocked & (1u64 << hi | 1u64 << lo) != 0 {
            0
        } else {
            let mut cards = [0u8; 7];
            cards[..5].copy_from_slice(board);
            cards[5] = hi;
            cards[6] = lo;
            eval(&cards)
        };
        recs[combo] = (key, combo as u16);
    }
    partition_1326(&mut recs);
    recs.into_iter()
        .filter(|(key, _)| *key != 0)
        .map(|(_, combo)| combo)
        .collect()
}

/// Live combos on a five-card board, weakest evaluator key first.
///
/// `0x1400057a0` sorts all 1326 records. A blocked combo's key is 0 and
/// stays out of the result. Equal keys follow that partition. A unique
/// key's index is the count of live combos with a strictly smaller key.
pub fn river_live_order(board: &[Card]) -> Vec<u16> {
    river_cached(board).order.clone()
}

/// `river_live_order` and `river_strength_pos` of one river board, computed once per board
/// (the Pio walks ask for them at every river visit) and shared by every thread.
pub(crate) struct RiverEntry {
    order: Vec<u16>,
    /// Each combo's place by strength; a blocked one's is `u16::MAX`.
    pub pos: Box<[u16; theta_postflop::cards::NUM_COMBOS]>,
}

pub(crate) fn river_cached(board: &[Card]) -> std::sync::Arc<RiverEntry> {
    use std::collections::HashMap;
    use std::sync::{Arc, OnceLock, RwLock};
    static CACHE: OnceLock<RwLock<HashMap<Vec<Card>, Arc<RiverEntry>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Some(e) = cache.read().unwrap_or_else(|e| e.into_inner()).get(board) {
        return e.clone();
    }
    let order = river_keyed_order(board, &[true; theta_postflop::cards::NUM_COMBOS]);
    let mut pos = Box::new([u16::MAX; theta_postflop::cards::NUM_COMBOS]);
    for (k, &combo) in order.iter().enumerate() {
        pos[combo as usize] = k as u16;
    }
    let e = Arc::new(RiverEntry { order, pos });
    let mut w = cache.write().unwrap_or_else(|e| e.into_inner());
    // A long-lived process (server) solving many spots: bound the cache (~2.7 KB a board).
    if w.len() > 50_000 {
        w.clear();
    }
    w.insert(board.to_vec(), e.clone());
    e
}

/// Records published at `0x140389708`.
///
/// `0x140001857` stores 1 when either range plane compares unequal to 0
/// (`vcmpneqps` / `vorps` / `vandps`) and 0 otherwise. A blocked combo stays
/// key 0. `0x1400053e0` writes `eval` only on a nonzero key, then
/// `0x1400057a0` sorts. `live[combo]` is that stored 1.
pub fn river_published_order(
    board: &[Card],
    live: &[bool; theta_postflop::cards::NUM_COMBOS],
) -> Vec<u16> {
    river_keyed_order(board, live)
}

/// Strength position of every combo. A blocked combo is `u16::MAX`.
pub fn river_strength_pos(board: &[Card]) -> [u16; theta_postflop::cards::NUM_COMBOS] {
    *river_cached(board).pos
}

/// `0x14001f9c0` on a river. `positive[combo]` is the gathered bit.
///
/// Groups walk strongest to weakest. At each group the pending card counts
/// flush into the running totals, then each member stores
/// `flushed_count - card0 - card1`. A set bit adds one to both cards and to
/// the pending count. Ties do not count each other. A combo that is not
/// live stays 0.
pub fn river_removal_counters(
    board: &[Card],
    positive: &[bool; theta_postflop::cards::NUM_COMBOS],
) -> [i32; theta_postflop::cards::NUM_COMBOS] {
    river_removal_on(&river_cached(board).order, board, positive)
}

pub fn river_removal_on(
    order: &[u16],
    board: &[Card],
    positive: &[bool; theta_postflop::cards::NUM_COMBOS],
) -> [i32; theta_postflop::cards::NUM_COMBOS] {
    use theta_postflop::cards::{combo_cards, NUM_COMBOS};
    let mut dest = [0i32; NUM_COMBOS];
    if order.is_empty() || board.len() < 5 {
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
pub fn river_lock_scatter(board: &[Card], src: &[u8]) -> [u8; theta_postflop::cards::NUM_COMBOS] {
    let mut dest = [0u8; theta_postflop::cards::NUM_COMBOS];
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
    use theta_postflop::cards::parse_board;

    /// KdKh and KdKs tie. KdQc shares Kd with both, so its counter is 0.
    /// KsQc shares Ks with KdKs only, so its counter is 1.
    #[test]
    fn river_removal_counts_the_shared_king() {
        use theta_postflop::cards::{combo_cards, combo_index, parse_card};
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let idx = |name: &str| {
            let a = parse_card(&name[..2]).unwrap();
            let b = parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        let mut positive = [false; theta_postflop::cards::NUM_COMBOS];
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
        let mut src = [0u8; theta_postflop::cards::NUM_COMBOS];
        src[js_ts] = 1;
        let scattered = river_lock_scatter(&sf, &src);
        assert_eq!(scattered[k], 1);
        assert_eq!(scattered.iter().filter(|&&b| b == 1).count(), 1);
    }

    /// Equal keys take the `0x1400057a0` partition. The first split of an
    /// all-equal table is edi 663, edx 662, and insertion does not move.
    #[test]
    fn river_partition_orders_equal_keys() {
        use theta_postflop::cards::NUM_COMBOS;
        let mut recs = [(1u32, 0u16); NUM_COMBOS];
        for (i, rec) in recs.iter_mut().enumerate() {
            rec.1 = i as u16;
        }
        partition_1326(&mut recs);
        assert!(recs.iter().all(|rec| rec.0 == 1));
        let idx: Vec<u16> = recs.iter().map(|rec| rec.1).collect();
        assert_eq!(&idx[..8], &[889, 888, 887, 886, 885, 884, 883, 882]);
        assert_eq!(
            &idx[idx.len() - 8..],
            &[443, 442, 441, 440, 439, 438, 437, 436]
        );
        let mut sum = 0u32;
        let mut seen = [false; NUM_COMBOS];
        for &combo in &idx {
            sum = sum.wrapping_mul(16777619) ^ u32::from(combo);
            seen[combo as usize] = true;
        }
        assert_eq!(sum, 3_299_083_743);
        assert!(seen.iter().all(|&present| present));

        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let order = river_live_order(&board);
        assert_eq!(order.len(), 1081);
        let key_of = |combo: u16| {
            let (hi, lo) = theta_postflop::cards::combo_cards(combo as usize);
            let mut cards = board.clone();
            cards.push(hi);
            cards.push(lo);
            eval(&cards)
        };
        assert!(order.windows(2).all(|w| key_of(w[0]) <= key_of(w[1])));
        assert!(order
            .windows(2)
            .any(|w| key_of(w[0]) == key_of(w[1]) && w[0] > w[1]));
    }

    /// Either plane unequal to 0 stays in the published order. A zero on
    /// both planes is key 0 and drops out. KdKh is then the seventh record.
    #[test]
    fn river_published_order_drops_a_zero_weight() {
        use theta_postflop::cards::{combo_index, parse_card, NUM_COMBOS};
        let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
        let idx = |name: &str| {
            let a = parse_card(&name[..2]).unwrap();
            let b = parse_card(&name[2..]).unwrap();
            combo_index(a, b)
        };
        let mut live = [false; NUM_COMBOS];
        for name in ["AcAd", "AcAh", "AcAs", "AdAh", "AdAs", "AhAs", "KdKh"] {
            live[idx(name)] = true;
        }
        let order = river_published_order(&board, &live);
        assert_eq!(order.len(), 7);
        let kd_kh = idx("KdKh") as u16;
        assert_eq!(order[6], kd_kh);
        let aces: Vec<u16> = order[..6].to_vec();
        for name in ["AcAd", "AcAh", "AcAs", "AdAh", "AdAs", "AhAs"] {
            assert!(aces.contains(&(idx(name) as u16)));
        }
        assert!(!order.contains(&(idx("KdKs") as u16)));
        let board_pos = river_strength_pos(&board);
        assert!(board_pos[kd_kh as usize] > 6);
    }
}
