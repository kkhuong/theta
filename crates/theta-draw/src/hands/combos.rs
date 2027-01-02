//! The 270,725 four-card hands, their masks, and Badugi keys.

use std::sync::OnceLock;
use theta_cards::badugi::{evaluate, NUM_HANDS};
use theta_cards::cards::{mask_of, Card};

/// One four-card hand, cards ascending.
#[derive(Clone, Copy, Debug)]
pub struct Combo {
    pub cards: [Card; 4],
    pub mask: u64,
    /// Larger is better.
    pub key: u32,
}

impl Combo {
    pub fn new(mut cards: [Card; 4]) -> Self {
        cards.sort_unstable();
        Self {
            cards,
            mask: mask_of(&cards),
            key: evaluate(cards).key(),
        }
    }
}

const fn binom(n: usize, k: usize) -> usize {
    if k > n {
        return 0;
    }
    let mut r = 1usize;
    let mut i = 0;
    while i < k {
        r = r * (n - i) / (i + 1);
        i += 1;
    }
    r
}

/// `OFFSETS[k][x]`: hands skipped when the next card, with `k` cards after it, is `x` rather than 0.
const fn offsets() -> [[u32; 53]; 4] {
    let mut t = [[0u32; 53]; 4];
    let mut k = 1;
    while k < 4 {
        let mut x = 0;
        let mut acc = 0usize;
        while x < 52 {
            t[k][x] = acc as u32;
            acc += binom(51 - x, k);
            x += 1;
        }
        t[k][52] = acc as u32;
        k += 1;
    }
    t
}

static OFFSETS: [[u32; 53]; 4] = offsets();

/// Lex index of a 4-card hand, matching [`all_combos`] (a slowest, d fastest).
#[inline]
pub fn combo_index(mut cards: [Card; 4]) -> usize {
    // Sorting network for four cards.
    for (i, j) in [(0, 1), (2, 3), (0, 2), (1, 3), (1, 2)] {
        if cards[i] > cards[j] {
            cards.swap(i, j);
        }
    }
    let [a, b, c, d] = cards.map(|x| x as usize);
    let o = &OFFSETS;
    (o[3][a] + (o[2][b] - o[2][a + 1]) + (o[1][c] - o[1][b + 1])) as usize + (d - c - 1)
}

/// Every four-card hand, built once per process.
pub fn combos() -> &'static [Combo] {
    static ALL: OnceLock<Vec<Combo>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::with_capacity(NUM_HANDS);
        for a in 0..52u8 {
            for b in (a + 1)..52 {
                for c in (b + 1)..52 {
                    for d in (c + 1)..52 {
                        out.push(Combo::new([a, b, c, d]));
                    }
                }
            }
        }
        debug_assert_eq!(out.len(), NUM_HANDS);
        out
    })
}

/// Every four-card hand.
pub fn all_combos() -> Vec<Combo> {
    combos().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_index_matches_all_combos() {
        let all = combos();
        assert_eq!(all.len(), NUM_HANDS);
        for (i, h) in all.iter().enumerate() {
            let mut cards = h.cards;
            cards.swap(0, 3);
            assert_eq!(combo_index(cards), i);
        }
    }
}
