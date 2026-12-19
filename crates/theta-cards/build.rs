//! Generates the hand evaluator's tables from first principles, so theta needs no file from another program.
//!
//! A strength is the standard rank of the best five-card hand, 1 (7-5-4-3-2 offsuit) to 7462 (a royal flush).
//!
//! - `lookup7card.dat`: seven cards (moved unchanged from theta-preflop; byte-identical to HRC's). Indexed by the
//!   perfect hash `src/eval.rs` computes: a flush by its 13-bit rank mask (xor 111,541), anything else by a
//!   24-bit rank-count signature xor a per-bucket offset. This file walks every rank multiset of 7 cards (the hash
//!   is perfect only for seven) and every flush rank mask, scores each with a plain evaluator, and stores the rank
//!   at its hash slot. Flushes of five and six cards use the same flush slots.
//! - `eval_tables.rs`: five and six cards without a flush, indexed directly by the colex rank of the sorted card
//!   ranks (a combination with repetition: `sum over i of C(r_i + i, i + 1)`), and the two views of a strength:
//!   its category (0 high card .. 8 straight flush) and its packed value `category << 20 | ranks` (theta-postflop's
//!   former evaluator's value, 4 bits per deciding rank, most significant first).

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write;

const SUIT_MASK: u64 = 0x1_1111_1111_1111;
const HASH_OFFSETS: [u32; 64] = [
    248844, 344509, 578436, 1006297, 1049810, 1537951, 1627467, 2077693, 2185318, 2557799, 2785929,
    2922336, 3334005, 3411511, 3690340, 4129348, 4333610, 4593825, 4863681, 5008913, 5489331,
    5728048, 5791243, 6279771, 6503942, 6765490, 6822030, 7296176, 7361105, 7762452, 7999853,
    8324112, 8546647, 8844882, 9137396, 9228405, 9648941, 9747526, 10147779, 10344751, 10662433,
    10823273, 11151028, 11441832, 11638513, 11998481, 12240373, 12517381, 12589624, 13082003,
    13144746, 13502680, 13824205, 13924060, 14405355, 14620367, 14845254, 15120896, 15307881,
    15601796, 15922340, 16193284, 16422142, 16715797,
];
const TABLE_LEN: usize = 262_144;

/// Highest card of a five-rank straight in `mask` (bit r = rank r, 0 = deuce), ace may play low.
fn straight_high(mask: u16) -> Option<u32> {
    (4..13).rev().find(|&h| (mask >> (h - 4)) & 0x1F == 0x1F).map(|h| h as u32).or(
        if mask & 0x100F == 0x100F { Some(3) } else { None },
    )
}

/// `n` highest ranks of `mask`, packed most significant first into 4-bit fields.
fn top(mask: u16, n: usize) -> u32 {
    let mut out = 0;
    let mut taken = 0;
    for r in (0..13).rev() {
        if taken < n && mask & (1 << r) != 0 {
            out = out << 4 | r;
            taken += 1;
        }
    }
    out << (4 * (5 - n))
}

/// Comparable value (category << 20 | kickers) of the best five of `counts` (no flush possible).
fn value_counts(counts: &[u8; 13]) -> u32 {
    let all: u16 = (0..13).filter(|&r| counts[r] > 0).fold(0, |m, r| m | 1 << r);
    let of = |k: u8| -> Vec<u32> { (0..13u32).rev().filter(|&r| counts[r as usize] >= k).collect() };
    let exact = |k: u8| -> Vec<u32> { (0..13u32).rev().filter(|&r| counts[r as usize] == k).collect() };
    let quads = exact(4);
    if let Some(&q) = quads.first() {
        return 7 << 20 | q << 16 | top(all & !(1 << q), 1) >> 4;
    }
    let trips = of(3);
    if let Some(&t) = trips.first() {
        if let Some(&p) = of(2).iter().find(|&&p| p != t) {
            return 6 << 20 | t << 16 | p << 12;
        }
    }
    if let Some(h) = straight_high(all) {
        return 4 << 20 | h << 16;
    }
    if let Some(&t) = trips.first() {
        return 3 << 20 | t << 16 | top(all & !(1 << t), 2) >> 4;
    }
    let pairs = exact(2);
    if pairs.len() >= 2 {
        let (a, b) = (pairs[0], pairs[1]);
        return 2 << 20 | a << 16 | b << 12 | top(all & !(1 << a) & !(1 << b), 1) >> 8;
    }
    if let Some(&p) = pairs.first() {
        return 1 << 20 | p << 16 | top(all & !(1 << p), 3) >> 4;
    }
    top(all, 5)
}

/// Value of the best five-card flush in a suited rank mask of 5 to 7 ranks.
fn value_flush(mask: u16) -> u32 {
    match straight_high(mask) {
        Some(h) => 8 << 20 | h << 16,
        None => 5 << 20 | top(mask, 5),
    }
}

/// Every rank multiset of `n` cards with at most four of a rank.
fn multisets(n: u8, rank: usize, counts: &mut [u8; 13], out: &mut Vec<[u8; 13]>) {
    if rank == 13 {
        if n == 0 {
            out.push(*counts);
        }
        return;
    }
    for c in 0..=n.min(4) {
        counts[rank] = c;
        multisets(n - c, rank + 1, counts, out);
    }
    counts[rank] = 0;
}

/// Hash slot part of a flush, as `src/eval.rs` folds the suit's spread rank bits into 13 bits.
fn slot_flush(mask: u16) -> usize {
    let spread: u64 = (0..13).filter(|&r| mask & (1 << r) != 0).map(|r| 1u64 << (4 * r)).sum();
    let r = spread | (spread >> 26);
    let r = r | (r >> 13);
    (r & 8191) as usize
}

/// Hash slot of a non-flush card set, as `src/eval.rs` computes it.
fn slot_counts(counts: &[u8; 13]) -> usize {
    // Per-rank 4-bit counts at bit 4 * rank, the sum `evaluate` builds from the suit masks.
    let counts: u64 = (0..13).map(|r| (counts[r] as u64) << (4 * r)).sum();
    let quads = counts & (SUIT_MASK << 2);
    let sig: u32 = if quads != 0 {
        let x = (quads >> 1) | ((counts | (counts >> 1)) & SUIT_MASK);
        let x = x | (x >> 26);
        ((!x & 0x1FF_FFFF) as u32) >> 1
    } else {
        ((counts | (counts >> 26)) & 0xFF_FFFF) as u32
    };
    (sig ^ HASH_OFFSETS[((sig >> 18) & 63) as usize]) as usize
}

fn binom(n: usize, k: usize) -> usize {
    if k > n {
        return 0;
    }
    (0..k).fold(1, |c, i| c * (n - i) / (i + 1))
}

/// Colex rank of a rank multiset (as `src/eval.rs` computes it from the sorted cards).
fn colex(counts: &[u8; 13]) -> usize {
    let mut i = 0;
    let mut index = 0;
    for (r, &c) in counts.iter().enumerate() {
        for _ in 0..c {
            index += binom(r + i, i + 1);
            i += 1;
        }
    }
    index
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    // Standard ranks: every distinct five-card value, weakest first, numbered from 1.
    let mut five = BTreeSet::new();
    let mut ms = Vec::new();
    multisets(5, 0, &mut [0; 13], &mut ms);
    for c in &ms {
        five.insert(value_counts(c));
    }
    for mask in 0u16..8192 {
        if mask.count_ones() == 5 {
            five.insert(value_flush(mask));
        }
    }
    assert_eq!(five.len(), 7462, "distinct five-card hands");
    let five: Vec<u32> = five.into_iter().collect();
    let rank_of = |v: u32| five.binary_search(&v).expect("a five-card value") as i16 + 1;

    let mut table = vec![0i16; TABLE_LEN];
    let mut put = |slot: usize, r: i16| {
        assert!(table[slot] == 0 || table[slot] == r, "hash collision at {slot}");
        table[slot] = r;
    };
    for n in 7..=7u8 {
        let mut ms = Vec::new();
        multisets(n, 0, &mut [0; 13], &mut ms);
        for c in &ms {
            put(slot_counts(c), rank_of(value_counts(c)));
        }
    }
    for mask in 0u16..8192 {
        if (5..=7).contains(&mask.count_ones()) {
            put(111_541 ^ slot_flush(mask), rank_of(value_flush(mask)));
        }
    }

    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let mut f = std::fs::File::create(out_dir.join("lookup7card.dat")).unwrap();
    for v in table {
        f.write_all(&v.to_le_bytes()).unwrap();
    }

    // Five and six cards without a flush: one entry per rank multiset, by colex rank.
    let mut src = String::from("// Generated by build.rs.\n");
    for n in [5u8, 6] {
        let len = binom(12 + n as usize, n as usize);
        let mut t = vec![0i16; len];
        let mut ms = Vec::new();
        multisets(n, 0, &mut [0; 13], &mut ms);
        for c in &ms {
            let i = colex(c);
            assert!(t[i] == 0, "colex collision");
            t[i] = rank_of(value_counts(c));
        }
        let _ = write!(src, "static NONFLUSH{n}: [i16; {len}] = [");
        for v in &t {
            let _ = write!(src, "{v},");
        }
        src += "];\n";
    }
    let _ = write!(src, "static PACKED: [u32; 7463] = [0,");
    for v in &five {
        let _ = write!(src, "{v},");
    }
    src += "];\n";
    std::fs::write(out_dir.join("eval_tables.rs"), src).unwrap();
}
