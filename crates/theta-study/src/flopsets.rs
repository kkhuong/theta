//! Flop sets for aggregate reports: the 1,755 strategically different flops (suit isomorphism)
//! with how many of the 22,100 each stands for, and subsets of any size drawn from them.
//!
//! A subset of `n` flops is a systematic sample proportional to weight: the 1,755 flops are put in
//! texture order (high card, pairing, suits, connectedness, then the ranks) and one flop is taken
//! at each of the cumulative weights `(k + 1/2) / n` of the total. Every pick stands for the same
//! share of the 22,100 flops, so the textures come in their true proportions. These are theta's
//! own subsets (deterministic), not PioSOLVER's or GTO Wizard's published lists, which differ in the
//! exact flops chosen.

use std::sync::OnceLock;

const RANKS: &[u8] = b"23456789TJQKA";
const SUITS: &[u8] = b"cdhs";

fn name(c: u8) -> String {
    format!("{}{}", RANKS[(c / 4) as usize] as char, SUITS[(c % 4) as usize] as char)
}

/// The 1,755 flops (highest card first, suits relabelled c, d, h in order of first use) and the
/// number of the 22,100 flops each stands for.
pub fn all_flops() -> &'static [(String, u32)] {
    static ALL: OnceLock<Vec<(String, u32)>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut map: std::collections::BTreeMap<Vec<u8>, u32> = Default::default();
        for a in 0..52u8 {
            for b in a + 1..52 {
                for c in b + 1..52 {
                    *map.entry(canonical(&[a, b, c])).or_default() += 1;
                }
            }
        }
        let mut out: Vec<(Vec<u8>, u32)> = map.into_iter().collect();
        out.sort_by_key(|(cards, _)| order_key(cards));
        out.into_iter().map(|(cards, w)| (cards.iter().map(|&c| name(c)).collect(), w)).collect()
    })
}

/// The flop with suits relabelled by first appearance after sorting by rank (high first), the
/// smallest such form over the suit permutations: equal for suit-isomorphic flops.
fn canonical(cards: &[u8]) -> Vec<u8> {
    let mut best: Option<Vec<u8>> = None;
    for perm in PERMS {
        let mut v: Vec<u8> = cards.iter().map(|&c| (c / 4) * 4 + perm[(c % 4) as usize]).collect();
        v.sort_unstable_by(|x, y| y.cmp(x));
        if best.as_ref().is_none_or(|b| v < *b) {
            best = Some(v);
        }
    }
    best.unwrap()
}

const PERMS: [[u8; 4]; 24] = [
    [0, 1, 2, 3], [0, 1, 3, 2], [0, 2, 1, 3], [0, 2, 3, 1], [0, 3, 1, 2], [0, 3, 2, 1],
    [1, 0, 2, 3], [1, 0, 3, 2], [1, 2, 0, 3], [1, 2, 3, 0], [1, 3, 0, 2], [1, 3, 2, 0],
    [2, 0, 1, 3], [2, 0, 3, 1], [2, 1, 0, 3], [2, 1, 3, 0], [2, 3, 0, 1], [2, 3, 1, 0],
    [3, 0, 1, 2], [3, 0, 2, 1], [3, 1, 0, 2], [3, 1, 2, 0], [3, 2, 0, 1], [3, 2, 1, 0],
];

/// Whether two flops are the same one: the same cards, or the same but for the suits' names where `suits_alike` (no range tells suits apart).
pub(crate) fn same_flop(a: &[u8], b: &[u8], suits_alike: bool) -> bool {
    let sorted = |cards: &[u8]| {
        let mut v = cards.to_vec();
        v.sort_unstable();
        v
    };
    if suits_alike { canonical(a) == canonical(b) } else { sorted(a) == sorted(b) }
}

/// Texture order: high card (A first), pairing, suits, connected, then the ranks.
fn order_key(cards: &[u8]) -> (u8, u8, u8, u8, u8, u8) {
    let mut r: Vec<u8> = cards.iter().map(|c| c / 4).collect();
    r.sort_unstable_by(|a, b| b.cmp(a));
    let pairing = if r[0] == r[2] { 2 } else if r[0] == r[1] || r[1] == r[2] { 1 } else { 0 };
    let suits: std::collections::BTreeSet<u8> = cards.iter().map(|c| c % 4).collect();
    let spread = r[0] - r[2];
    let wheel = r[0] == 12 && r[1] <= 3;
    let connected = (pairing == 0 && (spread <= 4 || wheel)) as u8;
    (12 - r[0], pairing, 3 - suits.len() as u8, 1 - connected, 12 - r[1], 12 - r[2])
}

/// `n` flops standing for all 22,100, each with weight 22100 / n (see the module notes).
pub fn subset(n: usize) -> Vec<(String, f64)> {
    let all = all_flops();
    let total: f64 = all.iter().map(|x| x.1 as f64).sum();
    let n = n.clamp(1, all.len());
    let mut out = Vec::with_capacity(n);
    let mut cum = 0.0;
    let mut i = 0;
    for k in 0..n {
        let target = (k as f64 + 0.5) / n as f64 * total;
        while i < all.len() - 1 && cum + all[i].1 as f64 <= target {
            cum += all[i].1 as f64;
            i += 1;
        }
        // Two picks can land on one heavy flop: the next free one stands in.
        let mut j = i;
        while out.iter().any(|(f, _): &(String, f64)| f == &all[j].0) && j + 1 < all.len() {
            j += 1;
        }
        out.push((all[j].0.clone(), total / n as f64));
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts() {
        let all = super::all_flops();
        assert_eq!(all.len(), 1755);
        assert_eq!(all.iter().map(|x| x.1).sum::<u32>(), 22100);
        for n in [47, 95, 184] {
            let s = super::subset(n);
            assert_eq!(s.len(), n);
            let distinct: std::collections::HashSet<&String> = s.iter().map(|x| &x.0).collect();
            assert_eq!(distinct.len(), n);
        }
        // Monotone flops are 5.2 % of all: about that share of a subset.
        let mono = super::subset(184).iter().filter(|(f, _)| f.as_bytes()[1] == f.as_bytes()[3] && f.as_bytes()[3] == f.as_bytes()[5]).count();
        assert!((7..=12).contains(&mono), "{mono}");
    }
}
