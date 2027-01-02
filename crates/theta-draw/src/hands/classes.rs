//! Suit classes: hands that differ only by a relabelling of the suits. There are 16,432.

use crate::hands::{combo_index, combos};
use std::sync::OnceLock;
use theta_cards::cards::Card;

pub struct Classes {
    /// Class of each hand.
    pub of: Vec<u16>,
    /// One representative hand per class.
    pub rep: Vec<u32>,
    /// Hands in each class.
    pub size: Vec<u8>,
    /// `slot[i][k]`: the slot of hand `i` that matches slot `k` of its representative.
    slot: Vec<[u8; 4]>,
}

fn perms() -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for a in 0..4u8 {
        for b in (0..4).filter(|&b| b != a) {
            for c in (0..4).filter(|&c| c != a && c != b) {
                out.push([a, b, c, 6 - a - b - c]);
            }
        }
    }
    out
}

impl Classes {
    pub fn get() -> &'static Classes {
        static C: OnceLock<Classes> = OnceLock::new();
        C.get_or_init(|| {
            let all = combos();
            let perms = perms();
            let canon = crate::hands::draw_value::par_fill(all.len(), (0u32, [0u8; 4]), |i| {
                let mut best = ([u8::MAX; 4], [0u8; 4]);
                for p in &perms {
                    let mut m = all[i].cards.map(|c| (c & !3) | p[(c & 3) as usize]);
                    let mapped = m;
                    m.sort_unstable();
                    if m < best.0 {
                        best = (m, mapped);
                    }
                }
                let slot = best
                    .0
                    .map(|c| best.1.iter().position(|&x| x == c).unwrap() as u8);
                (combo_index(best.0) as u32, slot)
            });
            let mut c = Classes {
                of: vec![0; all.len()],
                rep: Vec::new(),
                size: Vec::new(),
                slot: Vec::with_capacity(all.len()),
            };
            for (i, &(r, slot)) in canon.iter().enumerate() {
                // The representative is the smallest hand of its class, so it comes first.
                if r as usize == i {
                    c.of[i] = c.rep.len() as u16;
                    c.rep.push(r);
                    c.size.push(0);
                }
                let k = c.of[r as usize];
                c.of[i] = k;
                c.size[k as usize] += 1;
                c.slot.push(slot);
            }
            c
        })
    }

    /// How many classes there are.
    pub fn count(&self) -> usize {
        self.rep.len()
    }

    pub fn rep_cards(&self, k: usize) -> [Card; 4] {
        combos()[self.rep[k] as usize].cards
    }

    /// Map a discard mask from the representative of hand `i` to hand `i`.
    pub fn map_mask(&self, i: usize, mask: u8) -> u8 {
        (0..4)
            .filter(|k| mask & (1 << k) != 0)
            .fold(0, |m, k| m | 1 << self.slot[i][k])
    }

    /// Average `v` over the hands of each class.
    pub fn mean(&self, v: &[f64]) -> Vec<f64> {
        let mut out = vec![0.0; self.count()];
        for (&k, &x) in self.of.iter().zip(v) {
            out[k as usize] += x;
        }
        for (x, &n) in out.iter_mut().zip(&self.size) {
            *x /= n as f64;
        }
        out
    }

    /// Copy each class value to its hands.
    pub fn spread<T: Copy>(&self, v: &[T]) -> Vec<T> {
        self.of.iter().map(|&k| v[k as usize]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::badugi::parse_hand;

    #[test]
    fn classes_match_the_counted_number_and_keep_rank() {
        let c = Classes::get();
        assert_eq!(c.count(), 16_432);
        assert_eq!(c.size.iter().filter(|&&n| n == 1).count(), 13);
        for (i, h) in combos().iter().enumerate() {
            let r = combos()[c.rep[c.of[i] as usize] as usize];
            assert_eq!(h.key, r.key);
            for k in 0..4 {
                let j = c.slot[i][k] as usize;
                assert_eq!(h.cards[j] >> 2, r.cards[k] >> 2);
                for l in 0..k {
                    let m = c.slot[i][l] as usize;
                    assert_eq!(
                        h.cards[j] & 3 == h.cards[m] & 3,
                        r.cards[k] & 3 == r.cards[l] & 3
                    );
                }
            }
        }
    }

    #[test]
    fn masks_follow_the_suits() {
        let c = Classes::get();
        for s in ["As2h2sKd", "3c3d3h9s", "5h5s8c8d"] {
            let i = combo_index(parse_hand(s).unwrap());
            let r = c.rep_cards(c.of[i] as usize);
            let h = combos()[i].cards;
            for k in 0..4 {
                let j = c.map_mask(i, 1 << k).trailing_zeros() as usize;
                assert_eq!(h[j] >> 2, r[k] >> 2);
            }
        }
    }
}
