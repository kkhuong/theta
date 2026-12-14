//! Made-hand and draw categories for `show_categories`, `show_cats`, and `show_cats_pp`.
//!
//! The rank-mask tables, the 5/6/7-card evaluators, the board evaluators, the
//! classifier, and the draw counters follow the edge build. Hand order is
//! `all_combos` (2d2c through AsAh). A category nibble lives at bit 24.
//! This is not the hiros showdown evaluator.

use std::fmt::Write;
use std::sync::OnceLock;

use theta_postflop::cards::{all_combos, card_str, combo_str, Card, NUM_COMBOS};

const CAT_NAMES: [&str; 19] = [
    "nothing",
    "king_high",
    "ace_high",
    "low_pair",
    "3rd-pair",
    "2nd-pair",
    "underpair",
    "top_pair",
    "top_pair_tp",
    "overpair",
    "two_pair",
    "trips",
    "set",
    "straight",
    "flush",
    "fullhouse",
    "top_fullhouse",
    "quads",
    "straight_flush",
];

struct Tables {
    pop: Vec<u8>,
    top: Vec<u8>,
    pack: Vec<u32>,
    straight: Vec<u32>,
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(build_tables)
}

fn build_tables() -> Tables {
    let n = 8192;
    let mut pop = vec![0u8; n];
    let mut top = vec![0u8; n];
    let mut pack = vec![0u32; n];
    let mut straight = vec![0u32; n];
    for mask in 1..n {
        let mut count = 0u8;
        let mut packed = 0u32;
        for rank in (0..=12).rev() {
            if mask & (1 << rank) != 0 {
                count += 1;
                if count < 6 {
                    packed = packed * 16 + rank as u32;
                    if count == 1 {
                        top[mask] = rank as u8;
                    }
                }
            }
        }
        pop[mask] = count;
        pack[mask] = packed;
    }
    let mut s = 0x1f00u32;
    for _ in 0..9 {
        let value = (top[s as usize] as u32) << 16 | 0x400_0000;
        let mut e1 = 0x1000u32;
        for _ in 0..13 {
            let base = s | e1;
            let mut e2 = 0x1000u32;
            for _ in 0..13 {
                let idx = (base | e2) as usize;
                if straight[idx] == 0 {
                    straight[idx] = value;
                }
                e2 >>= 1;
            }
            e1 >>= 1;
        }
        s >>= 1;
    }
    let wheel = [
        0x100f, 0x180f, 0x140f, 0x120f, 0x110f, 0x108f, 0x104f, 0x102f, 0x101f,
    ];
    let mut extra = 0x1000u32;
    for _ in 0..13 {
        for m in wheel {
            let idx = (extra | m) as usize;
            if straight[idx] == 0 {
                straight[idx] = 0x403_0000;
            }
        }
        extra >>= 1;
    }
    Tables {
        pop,
        top,
        pack,
        straight,
    }
}

#[inline]
fn bit(c: Card) -> u64 {
    let rank = (c >> 2) as u32;
    let suit = (c & 3) as u32;
    1u64 << (suit * 16 + rank)
}

fn lanes_of(cards: &[Card]) -> u64 {
    let mut lanes = 0u64;
    for &c in cards {
        lanes |= bit(c);
    }
    lanes
}

struct Split {
    l0: u16,
    l1: u16,
    l2: u16,
    l3: u16,
    orr: u16,
}

fn split(lanes: u64) -> Split {
    let l0 = lanes as u16;
    let l1 = (lanes >> 16) as u16;
    let l2 = (lanes >> 32) as u16;
    let l3 = (lanes >> 48) as u16;
    Split {
        l0,
        l1,
        l2,
        l3,
        orr: l0 | l1 | l2 | l3,
    }
}

fn pop_of(mask: u16) -> u8 {
    tables().pop[mask as usize]
}

fn top_of(mask: u16) -> u32 {
    tables().top[mask as usize] as u32
}

fn pack_of(mask: u16) -> u32 {
    tables().pack[mask as usize]
}

fn straight_of(mask: u16) -> u32 {
    tables().straight[mask as usize]
}

/// Continue while the running suit-popcount stays at or under `sparse`.
/// The first suit whose own popcount is above 4 is the flush. A suit that
/// pushes the sum past `sparse` with popcount 1..=4 means there is no flush.
/// If the first three suits stay sparse, the flush is the fourth suit.
fn flush_suit(lanes: u64, sparse: i32) -> Option<u16> {
    let mut sum = 0i32;
    for shift in [0u32, 16, 32] {
        let suit = ((lanes >> shift) & 0xffff) as u16;
        let p = pop_of(suit) as i32;
        sum += p;
        if sum <= sparse {
            continue;
        }
        if p > 4 {
            return Some(suit);
        }
        return None;
    }
    Some(((lanes >> 48) & 0xffff) as u16)
}

fn flush_value(suit: u16) -> u32 {
    let s = straight_of(suit);
    if s == 0 {
        pack_of(suit) | 0x500_0000
    } else {
        s + 0x400_0000
    }
}

fn eval5(lanes: u64) -> u32 {
    let s = split(lanes);
    let pc = pop_of(s.orr);
    if pc == 4 {
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        return top_of(s.orr ^ xor) << 16 | pack_of(xor) << 4 | 0x100_0000;
    }
    if pc < 5 {
        if pc == 2 {
            let and01 = s.l0 & s.l1;
            if s.l3 & s.l2 & and01 == 0 {
                let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
                return top_of(s.orr ^ xor) << 12 | top_of(xor) << 16 | 0x600_0000;
            }
            return top_of(s.orr ^ and01) << 12 | top_of(and01) << 16 | 0x700_0000;
        }
        if pc != 3 {
            return 0;
        }
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        if xor != s.orr {
            return pack_of(s.orr ^ xor) << 12 | top_of(xor) << 8 | 0x200_0000;
        }
        let trip = first_nonzero([s.l0 & s.l1, s.l0 & s.l2, s.l1 & s.l2]);
        return pack_of(s.orr ^ trip) << 8 | top_of(trip) << 16 | 0x300_0000;
    }
    if pc != 5 {
        return 0;
    }
    if let Some(suit) = flush_suit(lanes, 0) {
        return flush_value(suit);
    }
    let st = straight_of(s.orr);
    if st == 0 {
        pack_of(s.orr)
    } else {
        st
    }
}

fn eval6(lanes: u64) -> u32 {
    let s = split(lanes);
    let pc = pop_of(s.orr);
    let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
    match pc {
        0 | 1 => 0,
        2 => {
            if pop_of(xor) == 0 {
                let quad = s.l0 & s.l1 & s.l2 & s.l3;
                0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
            } else {
                0x600_0000 | pack_of(xor) << 12
            }
        }
        3 => {
            if xor == 0 {
                0x200_0000 | pack_of(s.orr) << 8
            } else if s.l0 & s.l1 & s.l2 & s.l3 != 0 {
                let quad = s.l0 & s.l1 & s.l2 & s.l3;
                0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
            } else {
                let trips = first_nonzero([
                    s.l0 & s.l1 & s.l2,
                    s.l0 & s.l1 & s.l3,
                    if s.l0 & s.l2 & s.l3 != 0 {
                        s.l0 & s.l2 & s.l3
                    } else {
                        s.l1 & s.l2 & s.l3
                    },
                ]);
                let pair = xor ^ s.orr;
                0x600_0000 | top_of(trips) << 16 | top_of(pair) << 12
            }
        }
        4 => {
            if xor == s.orr {
                let trip = if s.l0 & s.l1 != 0 {
                    s.l0 & s.l1
                } else {
                    s.l2 & s.l3
                };
                let kickers = (pack_of(s.orr ^ trip) << 4) & !0xff;
                0x300_0000 | top_of(trip) << 16 | kickers
            } else {
                0x200_0000 | pack_of(s.orr ^ xor) << 12 | top_of(xor) << 8
            }
        }
        5 => {
            if let Some(suit) = flush_suit(lanes, 1) {
                return flush_value(suit);
            }
            let st = straight_of(s.orr);
            if st != 0 {
                return st;
            }
            let kickers = pack_of(xor) & !0xf;
            top_of(s.orr ^ xor) << 16 | kickers | 0x100_0000
        }
        6 => {
            if let Some(suit) = flush_suit(lanes, 1) {
                return flush_value(suit);
            }
            let st = straight_of(s.orr);
            if st != 0 {
                st
            } else {
                pack_of(s.orr)
            }
        }
        _ => 0,
    }
}

fn eval7(lanes: u64) -> u32 {
    let s = split(lanes);
    let pc = pop_of(s.orr);
    if pc > 7 {
        return 0;
    }
    let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
    match pc {
        2 => {
            let quad = s.l0 & s.l1 & s.l2 & s.l3;
            0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
        }
        3 => {
            if pop_of(xor) == 3 {
                let both = first_pop2([
                    s.l0 & s.l1,
                    s.l0 & s.l2,
                    s.l0 & s.l3,
                    s.l1 & s.l2,
                    s.l1 & s.l3,
                    s.l2 & s.l3,
                ]);
                0x600_0000 | pack_of(both) << 12
            } else if (s.l0 & s.l1) & (s.l2 & s.l3) != 0 {
                let quad = (s.l0 & s.l1) & (s.l2 & s.l3);
                0x700_0000 | top_of(quad) << 16 | top_of(s.orr ^ quad) << 12
            } else {
                0x600_0000 | top_of(xor) << 16 | top_of(s.orr ^ xor) << 12
            }
        }
        4 => {
            if pop_of(xor) == 1 {
                let pairs = s.orr ^ xor;
                let packed = pack_of(pairs);
                let low = packed & 0xf;
                let mixed = xor | (1u16 << low);
                let kicker = top_of(mixed);
                let high = (packed & !0xf) | kicker;
                0x200_0000 | high << 8
            } else if (s.l0 & s.l1) & (s.l2 & s.l3) != 0 {
                let quad = (s.l0 & s.l1) & (s.l2 & s.l3);
                0x700_0000 | top_of(quad) << 16 | top_of(xor) << 12
            } else {
                let pair_bits = xor ^ s.orr;
                let mut trips = (s.l0 & s.l1) & !pair_bits;
                if trips == 0 {
                    trips = (s.l2 & s.l3) & !pair_bits;
                }
                0x600_0000 | top_of(trips) << 16 | top_of(pair_bits) << 12
            }
        }
        5 => {
            if let Some(suit) = flush_suit(lanes, 2) {
                return flush_value(suit);
            }
            let st = straight_of(s.orr);
            if st != 0 {
                return st;
            }
            if pop_of(xor) == 5 {
                let mut trips = s.l0 & s.l1;
                if trips == 0 {
                    trips = s.l2 & s.l3;
                }
                let rest = xor ^ trips;
                0x300_0000 | top_of(trips) << 16 | (pack_of(rest) & !0xff)
            } else {
                0x200_0000 | top_of(xor) << 8 | pack_of(s.orr ^ xor) << 12
            }
        }
        6 => {
            if let Some(suit) = flush_suit(lanes, 2) {
                return flush_value(suit);
            }
            let st = straight_of(s.orr);
            if st != 0 {
                return st;
            }
            let kickers = ((pack_of(xor) as i32) >> 4) as u32 & !0xf;
            0x100_0000 | top_of(s.orr ^ xor) << 16 | kickers
        }
        7 => {
            if let Some(suit) = flush_suit(lanes, 2) {
                return flush_value(suit);
            }
            let st = straight_of(s.orr);
            if st != 0 {
                st
            } else {
                pack_of(s.orr)
            }
        }
        _ => 0,
    }
}

fn first_nonzero(masks: [u16; 3]) -> u16 {
    for m in masks {
        if m != 0 {
            return m;
        }
    }
    0
}

fn first_pop2(masks: [u16; 6]) -> u16 {
    for m in masks.iter().take(5) {
        if pop_of(*m) == 2 {
            return *m;
        }
    }
    masks[5]
}

fn flop_board(lanes: u64) -> u32 {
    let s = split(lanes);
    let pc = pop_of(s.orr);
    if pc == 2 {
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        return top_of(s.orr ^ xor) << 16 | pack_of(xor) << 12 | 0x100_0000;
    }
    if pc == 3 {
        return pack_of(s.orr) << 8;
    }
    if pc == 1 {
        let trip = first_nonzero([s.l0 & s.l1, s.l0 & s.l2, s.l1 & s.l2]);
        return top_of(trip) << 16 | 0x300_0000;
    }
    0
}

fn turn_board(lanes: u64) -> u32 {
    let s = split(lanes);
    let pc = pop_of(s.orr);
    if pc == 3 {
        let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
        return top_of(s.orr ^ xor) << 16 | pack_of(xor) << 8 | 0x100_0000;
    }
    if pc < 4 {
        if pc == 1 {
            return top_of(s.l0 & s.l1) << 16 | 0x700_0000;
        }
        if pc == 2 {
            let xor = s.l0 ^ s.l1 ^ s.l2 ^ s.l3;
            if xor != s.orr {
                return pack_of(xor ^ s.orr) << 12 | 0x200_0000;
            }
            let trip = first_nonzero([s.l0 & s.l1, s.l0 & s.l2, s.l1 & s.l2]);
            return top_of(trip) << 16 | pack_of(trip ^ s.orr) << 12 | 0x300_0000;
        }
    } else if pc == 4 {
        return pack_of(s.orr) << 4;
    }
    0
}

fn board_eval(board: &[Card]) -> u32 {
    let lanes = lanes_of(board);
    match board.len() {
        3 => flop_board(lanes),
        4 => turn_board(lanes),
        5 => eval5(lanes),
        _ => 0,
    }
}

fn hand_eval(board: &[Card], hi: Card, lo: Card) -> u32 {
    if board.iter().any(|&c| c == hi || c == lo) {
        return 0;
    }
    let mut lanes = lanes_of(board);
    lanes |= bit(hi) | bit(lo);
    match board.len() {
        3 => eval5(lanes),
        4 => eval6(lanes),
        5 => eval7(lanes),
        _ => 0,
    }
}

fn board_ranks(board: &[Card]) -> u16 {
    let mut m = 0u16;
    for &c in board {
        m |= 1 << (c >> 2);
    }
    m
}

fn pair_score(ranks: u16, hi: Card, lo: Card) -> i32 {
    let hi_rank = hi >> 2;
    let use_rank = if ranks & (1 << hi_rank) != 0 {
        hi_rank
    } else {
        lo >> 2
    };
    let above = (ranks as u32 & !((1u32 << (use_rank + 1)) - 1)).count_ones();
    let on = u32::from(ranks & (1 << use_rank) != 0);
    match 2 * above + on {
        0 => 900,
        1 => 700,
        2 => 600,
        3 => 500,
        4 | 5 => 400,
        _ => 300,
    }
}

fn nibble_code(n: u32) -> i32 {
    if n == 12 {
        200
    } else if n == 11 {
        100
    } else {
        0
    }
}

fn nibble_walk_from(hand: u32, board: u32, start: u32) -> i32 {
    let mut shift = start;
    loop {
        let hn = (hand >> shift) & 0xf;
        let bn = (board >> shift) & 0xf;
        if hn > bn {
            return nibble_code(hn);
        }
        if shift == 0 {
            break;
        }
        shift -= 4;
    }
    0
}

fn classify(hand: u32, board: u32, ranks: u16, hi: Card, lo: Card) -> i32 {
    if hand == 0 {
        return -1;
    }
    let hand_cat = (hand >> 24) & 0xf;
    let board_cat = (board >> 24) & 0xf;
    let board_n16 = (board >> 16) & 0xf;
    match hand_cat {
        0 => nibble_walk_from(hand, board, 16),
        1 => {
            if board_cat != 1 {
                pair_score(ranks, hi, lo)
            } else {
                nibble_walk_from(hand, board, 16)
            }
        }
        2 => {
            if board_cat == 0 {
                return 1000;
            }
            if board_cat == 1 {
                return pair_score(ranks, hi, lo);
            }
            let hn16 = (hand >> 16) & 0xf;
            let hn12 = (hand >> 12) & 0xf;
            let bn12 = (board >> 12) & 0xf;
            if hn16 > board_n16 || hn12 > bn12 {
                pair_score(ranks, hi, lo)
            } else {
                nibble_walk_from(hand, board, 8)
            }
        }
        3 => {
            if board_cat == 0 {
                1200
            } else if board_cat == 1 {
                1100
            } else if board_cat == 2 {
                panic!("bug in hand classifier, please report");
            } else {
                nibble_walk_from(hand, board, 16)
            }
        }
        4 => {
            if board_cat < 4 || hand > board {
                1300
            } else {
                nibble_walk_from(hand, board, 16)
            }
        }
        5 => {
            if board_cat < 5 {
                1400
            } else {
                0
            }
        }
        6 => {
            if board_cat > 5 {
                let hn16 = (hand >> 16) & 0xf;
                let hn12 = (hand >> 12) & 0xf;
                let bn12 = (board >> 12) & 0xf;
                if hn16 > board_n16 {
                    1600
                } else if hn12 <= bn12 {
                    0
                } else {
                    1500
                }
            } else {
                1500
            }
        }
        7 => {
            if board_cat < 7 {
                1700
            } else {
                nibble_walk_from(hand, board, 16)
            }
        }
        8 => {
            if board_cat < 8 || hand > board {
                1800
            } else {
                0
            }
        }
        _ => 0,
    }
}

fn cat_of(word: u32) -> u32 {
    (word >> 24) & 0xf
}

fn draw_id(board: &[Card], hi: Card, lo: Card, base: u32) -> i32 {
    if board.len() == 5 {
        return 0;
    }
    if base == 0 {
        return -1;
    }
    let base_cat = cat_of(base);
    let mut present = [false; 52];
    for &c in board {
        present[c as usize] = true;
    }
    present[hi as usize] = true;
    present[lo as usize] = true;
    let mut straight_outs = 0i32;
    let mut flush_outs = 0i32;
    for card in 0..52u8 {
        if present[card as usize] {
            continue;
        }
        let mut ext = [0u8; 5];
        ext[..board.len()].copy_from_slice(board);
        ext[board.len()] = card;
        let n = board.len() + 1;
        let ev = hand_eval(&ext[..n], hi, lo);
        let cat = cat_of(ev);
        let threshold = if n == 5 { board_eval(&ext[..n]) } else { 0 };
        if cat == 4 && ev > threshold && base_cat < 4 {
            straight_outs += 1;
        }
        if (cat == 5 || cat == 8) && ev > threshold && base_cat < 5 {
            flush_outs += 1;
        }
    }
    let mut backdoor = 0i32;
    if board.len() == 3 && base_cat < 5 {
        for i in 0..52u8 {
            if present[i as usize] {
                continue;
            }
            for j in (i + 1)..52u8 {
                if present[j as usize] {
                    continue;
                }
                let river = [board[0], board[1], board[2], i, j];
                let ev = hand_eval(&river, hi, lo);
                let cat = cat_of(ev);
                if (cat == 5 || cat == 8) && ev > board_eval(&river) {
                    backdoor += 1;
                }
            }
        }
    }
    if straight_outs == 0 && flush_outs == 0 {
        if backdoor <= 0 {
            return 0;
        }
        return if (hi & 3) == (lo & 3) { 2 } else { 1 };
    }
    if straight_outs == 0 {
        return 5;
    }
    if flush_outs > 0 {
        return 6;
    }
    straight_outs / 3 + 2
}

fn draw_info(board: &[Card], evals: &[u32]) -> Vec<u32> {
    let mut out = vec![0u32; NUM_COMBOS];
    if board.len() >= 5 {
        return out;
    }
    let combos = all_combos();
    let mut straight = vec![0u64; NUM_COMBOS];
    let mut flush = vec![0u64; NUM_COMBOS];
    let mut full = vec![0u64; NUM_COMBOS];
    let mut quads = vec![0u64; NUM_COMBOS];
    let mut sf = vec![0u64; NUM_COMBOS];
    let mut on_board = [false; 52];
    for &c in board {
        on_board[c as usize] = true;
    }
    for card in 0..52u8 {
        if on_board[card as usize] {
            continue;
        }
        let mut ext = [0u8; 5];
        ext[..board.len()].copy_from_slice(board);
        ext[board.len()] = card;
        let n = board.len() + 1;
        let slice = &ext[..n];
        let bit = 1u64 << card;
        for (i, &(hi, lo)) in combos.iter().enumerate() {
            let ev = hand_eval(slice, hi, lo);
            let cat = cat_of(ev);
            let base = cat_of(evals[i]);
            if cat == 4 && base <= 3 {
                straight[i] |= bit;
            }
            if cat == 5 && base <= 4 {
                flush[i] |= bit;
            }
            if cat == 6 && base <= 5 {
                full[i] |= bit;
            }
            if cat == 7 && base <= 6 {
                quads[i] |= bit;
            }
            if cat == 8 && base < 8 {
                sf[i] |= bit;
            }
        }
    }
    for i in 0..NUM_COMBOS {
        let (s, f, h, q, t) = (straight[i], flush[i], full[i], quads[i], sf[i]);
        let b3 = (!(f | h | q | t) & s).count_ones();
        let b1 = ((!t) & (q | h)).count_ones();
        let b2 = ((!(q | h) & f) | t).count_ones();
        let b0 = (s | f | h | q | t).count_ones();
        out[i] = (b3 << 24) | (b2 << 16) | (b1 << 8) | b0;
    }
    out
}

fn evals_and_made(board: &[Card]) -> (Vec<u32>, Vec<i32>) {
    let combos = all_combos();
    let be = board_eval(board);
    let ranks = board_ranks(board);
    let mut evals = Vec::with_capacity(NUM_COMBOS);
    let mut made = Vec::with_capacity(NUM_COMBOS);
    for &(hi, lo) in &combos {
        let ev = hand_eval(board, hi, lo);
        evals.push(ev);
        made.push(classify(ev, be, ranks, hi, lo));
    }
    (evals, made)
}

fn join_nums<T: std::fmt::Display>(vals: &[T]) -> String {
    let mut s = String::with_capacity(vals.len() * 6 + 1);
    for v in vals {
        let _ = write!(s, "{v} ");
    }
    s.push('\n');
    s
}

/// `AKQJT98765432` + `shdc`, length 6, 8, or 10, no repeats. Case-sensitive.
pub fn parse_board(token: &str) -> Option<Vec<Card>> {
    let b = token.as_bytes();
    if b.len() != 6 && b.len() != 8 && b.len() != 10 {
        return None;
    }
    const RANKS: &[u8] = b"AKQJT98765432";
    const SUITS: &[u8] = b"shdc";
    let mut seen = [false; 52];
    let mut out = Vec::with_capacity(b.len() / 2);
    for i in (0..b.len()).step_by(2) {
        let pr = RANKS.iter().position(|&c| c == b[i])?;
        let ps = SUITS.iter().position(|&c| c == b[i + 1])?;
        let card = ((12 - pr as u8) << 2) | (3 - ps as u8);
        if seen[card as usize] {
            return None;
        }
        seen[card as usize] = true;
        out.push(card);
    }
    Some(out)
}

pub fn show_categories(board: &[Card]) -> String {
    let (evals, made) = evals_and_made(board);
    let combos = all_combos();
    let divided: Vec<i32> = made.iter().map(|id| id / 100).collect();
    let mut draws = Vec::with_capacity(NUM_COMBOS);
    for (i, &(hi, lo)) in combos.iter().enumerate() {
        draws.push(draw_id(board, hi, lo, evals[i]));
    }
    let mut out = join_nums(&divided);
    out.push_str(&join_nums(&draws));
    out
}

pub fn show_cats(board: &[Card]) -> String {
    let (evals, made) = evals_and_made(board);
    let mut out = join_nums(&evals);
    if board.len() <= 4 {
        out.push_str(&join_nums(&made));
        let info = draw_info(board, &evals);
        let b0: Vec<i32> = info.iter().map(|w| (w & 0xff) as i32).collect();
        let b3: Vec<i32> = info.iter().map(|w| ((w >> 24) & 0xff) as i32).collect();
        let b2: Vec<i32> = info.iter().map(|w| ((w >> 16) & 0xff) as i32).collect();
        let b1: Vec<i32> = info.iter().map(|w| ((w >> 8) & 0xff) as i32).collect();
        out.push_str(&join_nums(&b0));
        out.push_str(&join_nums(&b3));
        out.push_str(&join_nums(&b2));
        out.push_str(&join_nums(&b1));
    } else {
        let divided: Vec<i32> = made.iter().map(|id| id / 100).collect();
        out.push_str(&join_nums(&divided));
    }
    out
}

pub fn show_cats_pp(board: &[Card]) -> String {
    let (evals, made) = evals_and_made(board);
    let info = draw_info(board, &evals);
    let combos = all_combos();
    let mut out = String::new();
    for &c in board {
        out.push_str(&card_str(c));
        out.push(' ');
    }
    out.push('\n');
    for i in 0..NUM_COMBOS {
        let name = CAT_NAMES[(made[i] / 100) as usize];
        let b0 = info[i] & 0xff;
        let b3 = (info[i] >> 24) & 0xff;
        let b2 = (info[i] >> 16) & 0xff;
        let b1 = (info[i] >> 8) & 0xff;
        let _ = writeln!(
            out,
            "{} - {:<9} - {:<2} {:<2} {:<2} {:<2}",
            combo_str(combos[i]),
            name,
            b0,
            b3,
            b2,
            b1
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::combo_index;

    fn board(s: &str) -> Vec<Card> {
        parse_board(s).unwrap()
    }

    fn card(s: &str) -> Card {
        let b = s.as_bytes();
        const RANKS: &[u8] = b"AKQJT98765432";
        const SUITS: &[u8] = b"shdc";
        let pr = RANKS.iter().position(|&c| c == b[0]).unwrap();
        let ps = SUITS.iter().position(|&c| c == b[1]).unwrap();
        ((12 - pr as u8) << 2) | (3 - ps as u8)
    }

    fn cards(s: &str) -> Vec<Card> {
        s.as_bytes()
            .chunks(2)
            .map(|p| card(std::str::from_utf8(p).unwrap()))
            .collect()
    }

    fn hole(s: &str) -> (Card, Card) {
        let v = cards(s);
        let (hi, lo) = if v[0] > v[1] {
            (v[0], v[1])
        } else {
            (v[1], v[0])
        };
        (hi, lo)
    }

    fn made_of(board_s: &str, hand: &str) -> i32 {
        let b = board(board_s);
        let (hi, lo) = hole(hand);
        classify(
            hand_eval(&b, hi, lo),
            board_eval(&b),
            board_ranks(&b),
            hi,
            lo,
        )
    }

    fn draw_of(board_s: &str, hand: &str) -> i32 {
        let b = board(board_s);
        let (hi, lo) = hole(hand);
        draw_id(&b, hi, lo, hand_eval(&b, hi, lo))
    }

    fn cat(word: u32) -> u32 {
        word >> 24 & 0xf
    }

    fn n16(word: u32) -> u32 {
        word >> 16 & 0xf
    }

    #[test]
    fn straight_flush_wheel_and_broadway() {
        let royal = lanes_of(&cards("AhKhQhJhTh"));
        assert_eq!(eval5(royal), 0x080C_0000);
        assert_eq!(cat(eval5(royal)), 8);
        assert_eq!(n16(eval5(royal)), 12);

        let wheel_sf = lanes_of(&cards("As2s3s4s5s"));
        assert_eq!(eval5(wheel_sf), 0x0803_0000);
        assert_eq!(cat(eval5(wheel_sf)), 8);
        assert_eq!(n16(eval5(wheel_sf)), 3);

        let wheel = lanes_of(&cards("As2d3c4h5s"));
        assert_eq!(eval5(wheel), 0x0403_0000);
        assert_eq!(cat(eval5(wheel)), 4);

        let six_high = lanes_of(&cards("2c3d4h5s6c"));
        assert_eq!(eval5(six_high), 0x0404_0000);

        let wheel_with_six = lanes_of(&cards("As2c3d4h5s6c"));
        assert_eq!(eval6(wheel_with_six), 0x0404_0000);

        let broadway_over_wheel = lanes_of(&cards("AsKdQcJhTh3c2d"));
        assert_eq!(cat(eval7(broadway_over_wheel)), 4);
        assert_eq!(n16(eval7(broadway_over_wheel)), 12);
    }

    #[test]
    fn pairs_full_house_quads_and_three_pair() {
        let aa = lanes_of(&cards("AhAdKcQd7h"));
        assert_eq!(cat(eval5(aa)), 1);
        assert_eq!(n16(eval5(aa)), 12);

        let two = lanes_of(&cards("AhAdKcKd7h"));
        assert_eq!(cat(eval5(two)), 2);
        assert_eq!(n16(eval5(two)), 12);
        assert_eq!((eval5(two) >> 12) & 0xf, 11);

        let boat = lanes_of(&cards("AhAdAcKhKd"));
        assert_eq!(cat(eval5(boat)), 6);
        assert_eq!(n16(eval5(boat)), 12);
        assert_eq!((eval5(boat) >> 12) & 0xf, 11);

        let quads = lanes_of(&cards("AhAdAcAsKh"));
        assert_eq!(cat(eval5(quads)), 7);
        assert_eq!(n16(eval5(quads)), 12);

        let trips6 = lanes_of(&cards("AhAdAcKdQh2c"));
        assert_eq!(cat(eval6(trips6)), 3);
        assert_eq!(n16(eval6(trips6)), 12);
        assert_eq!((eval6(trips6) >> 12) & 0xf, 11);
        assert_eq!((eval6(trips6) >> 8) & 0xf, 10);

        let three_pair = eval6(lanes_of(&cards("AhAdKhKdQhQd")));
        assert_eq!(three_pair, 0x020C_BA00);
        assert_eq!(n16(three_pair), 12);

        let two_trips = lanes_of(&cards("AhAdAcKhKdKc"));
        assert_eq!(cat(eval6(two_trips)), 6);
        assert_eq!(n16(eval6(two_trips)), 12);
        assert_eq!((eval6(two_trips) >> 12) & 0xf, 11);

        let seven_pairs = lanes_of(&cards("AhAdKhKdQhQd2c"));
        assert_eq!(cat(eval7(seven_pairs)), 2);
        assert_eq!(n16(eval7(seven_pairs)), 12);
        assert_eq!((eval7(seven_pairs) >> 12) & 0xf, 11);
        assert_eq!((eval7(seven_pairs) >> 8) & 0xf, 10);

        let kicker_ace = lanes_of(&cards("9h9d8h8d7h7dAs"));
        assert_eq!(cat(eval7(kicker_ace)), 2);
        assert_eq!(n16(eval7(kicker_ace)), 7);
        assert_eq!((eval7(kicker_ace) >> 8) & 0xf, 12);

        let one_pair7 = lanes_of(&cards("AhAdKcQdJc9s7h"));
        assert_eq!(cat(eval7(one_pair7)), 1);
        assert_eq!(n16(eval7(one_pair7)), 12);
        assert_eq!((eval7(one_pair7) >> 12) & 0xf, 11);
        assert_eq!((eval7(one_pair7) >> 8) & 0xf, 10);
        assert_eq!((eval7(one_pair7) >> 4) & 0xf, 9);
    }

    #[test]
    fn classifier_examples() {
        assert_eq!(made_of("KcQd7h", "AcAd"), 900);
        assert_eq!(made_of("KcQd7h", "Ks2c"), 700);
        assert_eq!(made_of("KcQd7h", "Qs2c"), 500);
        assert_eq!(made_of("KcQd7h", "7s2c"), 400);
        assert_eq!(made_of("KcQd7h", "8s8c"), 400);
        assert_eq!(made_of("KcQd7h", "6s6c"), 300);
        assert_eq!(made_of("KcQd7h", "QsQh"), 1200);
        assert_eq!(made_of("KcQd7h", "KsQs"), 1000);
        assert_eq!(made_of("KcKdQh", "AcAd"), 900);
        assert_eq!(made_of("KcQd7h", "Ah2c"), 200);
        assert_eq!(made_of("KcQd7h", "JsTc"), 0);
        assert_eq!(made_of("KcQd7h", "7s7c"), 1200);
        assert_eq!(made_of("KcKd7h", "KsQh"), 1100);
        assert_eq!(made_of("QcQd7h2c", "AsKd"), 200);
        assert_eq!(made_of("KcQd7h", "Kc2d"), -1);
        assert_eq!(made_of("QhJhTh", "AhKh"), 1800);
        assert_eq!(made_of("2h7hQh", "AhKh"), 1400);
        assert_eq!(made_of("9h8d7c", "JsTc"), 1300);
    }

    #[test]
    fn draw_examples() {
        assert_eq!(draw_of("Kc7h2h", "AhKh"), 5);
        assert_eq!(draw_of("Kc7d2h", "AhKh"), 2);
        assert_eq!(draw_of("Kc7h2h", "AhQd"), 1);
        assert_eq!(draw_of("9h8d2c", "JsTc"), 4);
        assert_eq!(draw_of("9h7d2c", "JsTc"), 3);
        assert_eq!(draw_of("QhJh2c", "AhKh"), 6);
        assert_eq!(draw_of("KcQd7h2s3c", "AhKh"), 0);
        assert_eq!(draw_of("KcQd7h", "Kc2d"), -1);
    }

    #[test]
    fn printers_match_the_edge_formats() {
        let flop = board("KcQd7h");
        let (evals, made) = evals_and_made(&flop);
        let idx = |hand: &str| {
            let (hi, lo) = hole(hand);
            combo_index(hi, lo)
        };
        assert_eq!(made[idx("AcAd")], 900);
        assert_eq!(evals[idx("Kc2d")], 0);
        assert_eq!(made[idx("Kc2d")], -1);

        let cats = show_categories(&flop);
        let mut lines = cats.lines();
        let made_line = lines.next().unwrap();
        let draw_line = lines.next().unwrap();
        assert!(lines.next().is_none());
        assert!(made_line.ends_with(' '));
        assert!(draw_line.ends_with(' '));
        let made_toks: Vec<&str> = made_line.split_whitespace().collect();
        let draw_toks: Vec<&str> = draw_line.split_whitespace().collect();
        assert_eq!(made_toks.len(), 1326);
        assert_eq!(draw_toks.len(), 1326);
        assert_eq!(made_toks[idx("AcAd")], "9");
        assert_eq!(made_toks[idx("QsQh")], "12");
        assert_eq!(made_toks[idx("Kc2d")], "0");
        assert_eq!(draw_toks[idx("Kc2d")], "-1");
        assert_eq!(draw_toks[idx("AhKh")], "2");

        let pp = show_cats_pp(&flop);
        assert!(pp.starts_with("Kc Qd 7h \n"));
        assert!(pp.contains("AdAc - overpair  - "));
        assert!(pp.contains("QsQh - set       - "));
        assert!(!pp.contains("ok!"));

        let suited = board("Kc7d2h");
        let pp_bdfd = show_cats_pp(&suited);
        assert!(pp_bdfd.contains("AhKh - top_pair  - "));
        let line = pp_bdfd.lines().find(|l| l.starts_with("AhKh ")).unwrap();
        assert!(line.contains("top_pair"));

        let river = board("KcQd7h2s3c");
        let river_cats = show_categories(&river);
        let draw = river_cats.lines().nth(1).unwrap();
        assert!(draw.split_whitespace().all(|t| t == "0"));
        let river_show = show_cats(&river);
        let mut rlines = river_show.lines();
        let eval_line = rlines.next().unwrap();
        let id_line = rlines.next().unwrap();
        assert!(rlines.next().is_none());
        assert_eq!(eval_line.split_whitespace().count(), 1326);
        assert_eq!(id_line.split_whitespace().nth(idx("Kc2d")).unwrap(), "0");

        let turn_show = show_cats(&board("KcQd7h2s"));
        assert_eq!(turn_show.lines().count(), 6);
        let raw = turn_show.lines().nth(1).unwrap();
        assert_eq!(raw.split_whitespace().nth(idx("Kc2d")).unwrap(), "-1");
    }
}
