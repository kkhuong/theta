//! Hole-card combos (1326) and preflop hand classes (169).
//!
//! Ported from HRC classes `ls` (combo tables), `lN` (class names and index)
//! and `lp` (class weights).
//!
//! A hand class index is a cell of a 13x13 grid: pairs on the diagonal
//! (`rank * 14`), suited hands at `high * 13 + low`, offsuit hands at
//! `low * 13 + high`.

use crate::cards::{rank_index, CardSet, RANK_CHARS};
use std::sync::OnceLock;

pub const NUM_COMBOS: usize = 1326;
pub const NUM_CLASSES: usize = 169;

/// Index of the combo made of two distinct cards.
#[inline]
pub fn combo_index(card_a: u8, card_b: u8) -> usize {
    let (hi, lo) = if card_a > card_b { (card_a, card_b) } else { (card_b, card_a) };
    hi as usize * (hi as usize - 1) / 2 + lo as usize
}

/// Hand class of two distinct cards.
#[inline]
pub fn class_of_cards(card_a: u8, card_b: u8) -> usize {
    let (ra, rb) = ((card_a / 4) as usize, (card_b / 4) as usize);
    if ra == rb {
        ra * 14
    } else if card_a % 4 == card_b % 4 {
        ra.max(rb) * 13 + ra.min(rb)
    } else {
        ra.min(rb) * 13 + ra.max(rb)
    }
}

pub struct ComboTables {
    /// Two-bit card set of each combo.
    pub cards: [CardSet; NUM_COMBOS],
    /// Higher and lower card index of each combo.
    pub high: [u8; NUM_COMBOS],
    pub low: [u8; NUM_COMBOS],
    /// Hand class of each combo.
    pub class: [u8; NUM_COMBOS],
    /// Combos belonging to each hand class.
    pub class_combos: Vec<Vec<u16>>,
}

/// Bytes of [`combos`].
pub fn combos_bytes() -> usize {
    let t = combos();
    std::mem::size_of::<ComboTables>()
        + t.class_combos.capacity() * std::mem::size_of::<Vec<u16>>()
        + t.class_combos.iter().map(|c| c.capacity() * 2).sum::<usize>()
}

pub fn combos() -> &'static ComboTables {
    static T: OnceLock<ComboTables> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = ComboTables {
            cards: [0; NUM_COMBOS],
            high: [0; NUM_COMBOS],
            low: [0; NUM_COMBOS],
            class: [0; NUM_COMBOS],
            class_combos: vec![Vec::new(); NUM_CLASSES],
        };
        for hi in 0..52u8 {
            for lo in 0..hi {
                let i = combo_index(hi, lo);
                t.cards[i] = (1u64 << hi) | (1u64 << lo);
                t.high[i] = hi;
                t.low[i] = lo;
                let c = class_of_cards(hi, lo);
                t.class[i] = c as u8;
                t.class_combos[c].push(i as u16);
            }
        }
        t
    })
}

#[inline]
pub fn is_pair(class: usize) -> bool {
    class / 13 == class % 13
}

#[inline]
pub fn is_suited(class: usize) -> bool {
    class / 13 > class % 13
}

/// Number of combos in a hand class: 6, 4 or 12.
#[inline]
pub fn class_weight(class: usize) -> f32 {
    if is_pair(class) {
        6.0
    } else if is_suited(class) {
        4.0
    } else {
        12.0
    }
}

/// `"AKs"`, `"AKo"` or `"AA"`.
pub fn class_name(class: usize) -> String {
    let (row, col) = (class / 13, class % 13);
    let (hi, lo) = (row.max(col), row.min(col));
    let suffix = if row == col { "" } else if row > col { "s" } else { "o" };
    format!("{}{}{}", RANK_CHARS[hi], RANK_CHARS[lo], suffix)
}

/// Class index of `"AKs"`, `"AKo"` or `"AA"`. A non-pair needs the `s`/`o`
/// suffix (HRC throws on a bare `"AK"`; this returns `None`).
pub fn class_index(s: &str) -> Option<usize> {
    let c: Vec<char> = s.chars().collect();
    if c.len() < 2 {
        return None;
    }
    let (a, b) = (rank_index_strict(c[0])? as usize, rank_index_strict(c[1])? as usize);
    let (hi, lo) = (a.max(b), a.min(b));
    if hi == lo {
        Some(hi * 14)
    } else {
        match c.get(2)? {
            's' => Some(hi * 13 + lo),
            _ => Some(lo * 13 + hi),
        }
    }
}

/// Class notation is case-sensitive in HRC (upper-case ranks only).
fn rank_index_strict(c: char) -> Option<u8> {
    if c.is_ascii_lowercase() {
        None
    } else {
        rank_index(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn class_layout() {
        assert_eq!(class_name(0), "22");
        assert_eq!(class_name(1), "32o");
        assert_eq!(class_name(13), "32s");
        assert_eq!(class_name(168), "AA");
        for c in 0..NUM_CLASSES {
            assert_eq!(class_index(&class_name(c)), Some(c));
        }
        assert_eq!(class_index("AK"), None);
    }

    #[test]
    fn combo_tables() {
        let t = combos();
        assert_eq!(t.class_combos.iter().map(Vec::len).sum::<usize>(), NUM_COMBOS);
        for c in 0..NUM_CLASSES {
            assert_eq!(t.class_combos[c].len() as f32, class_weight(c));
        }
        // AsAh is the last combo.
        assert_eq!(combo_index(51, 50), 1325);
        assert_eq!(t.class[1325], 168);
    }
}
