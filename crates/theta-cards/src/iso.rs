//! Suit isomorphism: canonical forms of card sets and the list of canonical
//! boards.
//!
//! Ported from HRC classes `og` (canonical forms), `lo` (canonical boards)
//! and `ls.a(int, int[])` (a combo under a suit permutation).
//!
//! A card set is split into four 13-rank patterns, one per suit:
//! `set >> suit & SUIT0`. Two sets are isomorphic when one is the other with
//! the suits renamed; every function here orders the suits by pattern.

mod board;
pub use board::*;

use crate::cards::CardSet;
use crate::hands::{combo_index, combos};
use std::sync::OnceLock;

/// Every card of suit 0.
pub const SUIT0: u64 = 0x1_1111_1111_1111;

/// The cards of each suit (HRC repeats this table in every rule class).
pub const SUIT_MASKS: [u64; 4] = [SUIT0, SUIT0 << 1, SUIT0 << 2, SUIT0 << 3];

#[inline]
fn pattern(set: CardSet, suit: usize) -> u64 {
    (set >> suit) & SUIT0
}

/// The set with its suit patterns sorted, smallest in suit 0 (`og.a(long)`).
pub fn canonical(set: CardSet) -> CardSet {
    let mut p = [pattern(set, 0), pattern(set, 1), pattern(set, 2), pattern(set, 3)];
    p.sort_unstable();
    p[0] | p[1] << 1 | p[2] << 2 | p[3] << 3
}

/// The set with its suits sorted by `order` first and by pattern second
/// (`og.a(int[], long)`). `order` is a suit order as returned by
/// [`suit_order`]: suits that are still interchangeable share a value.
pub fn canonical_with(order: &[i32; 4], set: CardSet) -> CardSet {
    let mut k = [0u64; 4];
    for (s, key) in k.iter_mut().enumerate() {
        *key = ((order[s] as u64) << 52) + pattern(set, s);
    }
    k.sort_unstable();
    (k[0] & SUIT0) | (k[1] & SUIT0) << 1 | (k[2] & SUIT0) << 2 | (k[3] & SUIT0) << 3
}

/// Position of each key in sorted order, equal keys sharing the lowest one.
fn rank_with_ties(keys: [u64; 4]) -> [i32; 4] {
    std::array::from_fn(|s| keys.iter().filter(|&&k| k < keys[s]).count() as i32)
}

/// Suit order of one set: the position of each suit when sorted by pattern,
/// equal patterns sharing a position (`og.a(long)` returning `int[]`).
pub fn suit_order(set: CardSet) -> [i32; 4] {
    rank_with_ties(std::array::from_fn(|s| pattern(set, s)))
}

/// Refines a suit order with one more set: suits are sorted by the pattern of
/// `set`, then by `prev` (`og.a(long, int[])`). An empty set changes nothing.
pub fn refine_order(set: CardSet, prev: &[i32; 4]) -> [i32; 4] {
    if set == 0 {
        return *prev;
    }
    rank_with_ties(std::array::from_fn(|s| (pattern(set, s) << 2) + prev[s] as u64))
}

/// Suit order after a sequence of cumulative boards (`og.a(long[])`).
pub fn boards_order(boards: &[CardSet]) -> [i32; 4] {
    boards.iter().fold([0; 4], |order, &b| refine_order(b, &order))
}

/// The suit permutation that sorts the patterns of `set`: `perm[suit]` is the
/// suit it becomes (`og.b(long)`). Equal patterns are told apart by HRC's
/// selection sort, reproduced here so that the same permutation comes out.
pub fn sorting_permutation(set: CardSet) -> [usize; 4] {
    let mut a = [0usize, 1, 2, 3];
    for i in 0..3 {
        let mut cur = pattern(set, a[i]);
        for j in i + 1..4 {
            let v = pattern(set, a[j]);
            if v < cur {
                a.swap(i, j);
                cur = v;
            }
        }
    }
    let mut perm = [0usize; 4];
    for (i, &suit) in a.iter().enumerate() {
        perm[suit] = i;
    }
    perm
}

/// The set with its suits renamed by `perm` (`og.a(long, int[])`).
pub fn permute(set: CardSet, perm: &[usize; 4]) -> CardSet {
    (0..4).fold(0, |out, s| out | pattern(set, s) << perm[s])
}

/// The combo index after renaming its suits by `perm` (`ls.a(int, int[])`).
#[inline]
pub fn permute_combo(combo: usize, perm: &[usize; 4]) -> usize {
    let t = combos();
    let (hi, lo) = (t.high[combo], t.low[combo]);
    let a = hi - hi % 4 + perm[(hi % 4) as usize] as u8;
    let b = lo - lo % 4 + perm[(lo % 4) as usize] as u8;
    combo_index(a, b)
}

/// Number of board cards on a street (0 preflop, 3, 4, 5).
pub const fn board_cards(street: usize) -> usize {
    if street == 0 {
        0
    } else {
        street + 2
    }
}

static BOARD_LISTS: [OnceLock<Vec<CardSet>>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];

/// Bytes of the lists of [`canonical_boards`] made so far.
pub fn loaded_bytes() -> usize {
    BOARD_LISTS.iter().filter_map(OnceLock::get).map(|list| list.capacity() * std::mem::size_of::<CardSet>()).sum()
}

/// Every canonical board of a street, sorted: 1 preflop (the empty board),
/// 1755 flops, 16432 turns, 134459 rivers (`lo.a`). The position in this list
/// is the board's index in a precomputed abstraction.
pub fn canonical_boards(street: usize) -> &'static [CardSet] {
    BOARD_LISTS[street.min(3)].get_or_init(|| {
        let n = board_cards(street.min(3));
        if n == 0 {
            return vec![0];
        }
        // Every board is isomorphic to one whose lowest card is of suit 0.
        let mut out = Vec::new();
        for first in (0..52).step_by(4) {
            extend(1u64 << first, first + 1, n - 1, &mut out);
        }
        out.sort_unstable();
        out.dedup();
        // The list lives as long as the process: no room for the duplicates that were dropped.
        out.shrink_to_fit();
        out
    })
}

fn extend(set: CardSet, from: usize, left: usize, out: &mut Vec<CardSet>) {
    if left == 0 {
        out.push(canonical(set));
        return;
    }
    for card in from..52 {
        extend(set | 1u64 << card, card + 1, left - 1, out);
    }
}

/// Index of a canonical board in [`canonical_boards`].
pub fn canonical_board_index(street: usize, canonical_board: CardSet) -> Option<usize> {
    canonical_boards(street).binary_search(&canonical_board).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_cards;

    #[test]
    fn canonical_board_counts() {
        assert_eq!(canonical_boards(0), &[0]);
        assert_eq!(canonical_boards(1).len(), 1755);
        assert_eq!(canonical_boards(2).len(), 16432);
        assert_eq!(canonical_boards(3).len(), 134459);
    }

    #[test]
    fn permutation_gives_the_canonical_form() {
        for s in ["AsKsQd", "2c2d2h", "7h8h9hTc", "AdKdQdJdTd", "2s3h4d5cAc"] {
            let set = parse_cards(s).unwrap();
            let perm = sorting_permutation(set);
            assert_eq!(permute(set, &perm), canonical(set), "{s}");
            assert!(canonical_board_index(set.count_ones() as usize - 2, canonical(set)).is_some(), "{s}");
        }
    }

    #[test]
    fn orders_share_ties() {
        // Two flop suits hold one card each of different ranks, one is empty.
        let flop = parse_cards("AsKd2d").unwrap();
        // Clubs and hearts are empty and stay interchangeable.
        assert_eq!(suit_order(flop), [0, 2, 0, 3]);
        let turn = flop | parse_cards("7h").unwrap();
        assert_eq!(refine_order(turn, &suit_order(flop)), [0, 2, 1, 3]);
        assert_eq!(boards_order(&[0, flop, turn]), [0, 2, 1, 3]);
    }
}
