//! The reference's own money and card models beyond chips: ICM by the definition (who finishes first, then the same
//! question among the rest), knockout and progressive bounties, and the bunching weights counted by listing every way
//! the folded players can hold their cards. No tables, no code of theta-payout or theta-cards.

use std::cell::RefCell;
use std::collections::HashMap;

/// Malmuth-Harville: the winner is player `i` with probability stack / total; then the same among the others for the
/// next place. Players without chips finish below everyone with chips and share those places' prizes equally.
pub fn icm(stacks: &[f64], payouts: &[f64]) -> Vec<f64> {
    fn rec(alive: &[(usize, f64)], payouts: &[f64], place: usize, p: f64, out: &mut [f64]) {
        if place >= payouts.len() || alive.is_empty() {
            return;
        }
        let total: f64 = alive.iter().map(|x| x.1).sum();
        for (k, &(i, s)) in alive.iter().enumerate() {
            let q = p * s / total;
            out[i] += q * payouts[place];
            let mut rest = alive.to_vec();
            rest.remove(k);
            rec(&rest, payouts, place + 1, q, out);
        }
    }
    let alive: Vec<(usize, f64)> = stacks
        .iter()
        .cloned()
        .enumerate()
        .filter(|x| x.1 > 0.0)
        .collect();
    let mut out = vec![0.0; stacks.len()];
    rec(&alive, payouts, 0, 1.0, &mut out);
    let busted = stacks.len() - alive.len();
    if busted > 0 {
        let left: f64 = (alive.len()..stacks.len())
            .map(|k| payouts.get(k).copied().unwrap_or(0.0))
            .sum();
        for (i, &s) in stacks.iter().enumerate() {
            if s <= 0.0 {
                out[i] = left / busted as f64;
            }
        }
    }
    out
}

/// One folded player's hands: `(card, card, weight)`, the flop's cards already out.
pub type FoldedRange = Vec<(u8, u8, f64)>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Method {
    Separable,
    Exact,
    Marginal,
}

/// The folded players' cards, listed: every group's deals (pairwise disjoint hands inside a group; groups do not see
/// each other), as (card mask, weight).
pub struct Folded {
    groups: Vec<(usize, Vec<(u64, f64)>)>,
    flop: u64,
    memo: RefCell<HashMap<u64, f64>>,
    /// Weights taken from the engine instead of counted: sampled deals have no listing to match to the last digit, so the
    /// search checks what the solve does with them.
    given: Option<Box<dyn Fn(u64) -> f64>>,
}

impl Folded {
    pub fn new(ranges: &[FoldedRange], flop: &[u8], group: usize) -> Folded {
        let flop = flop[..3].iter().fold(0u64, |m, &c| m | 1 << c);
        let sizes: Vec<usize> = {
            // As equal as possible, larger first.
            let n = ranges.len().div_ceil(group);
            (0..n)
                .map(|i| ranges.len() / n + usize::from(i < ranges.len() % n))
                .collect()
        };
        let mut at = 0;
        let groups = sizes
            .iter()
            .map(|&k| {
                let mut deals = vec![(0u64, 1.0f64)];
                for r in &ranges[at..at + k] {
                    let mut next = vec![];
                    for &(m, w) in &deals {
                        for &(a, b, x) in r {
                            let h = 1u64 << a | 1 << b;
                            if h & (m | flop) == 0 && x > 0.0 {
                                next.push((m | h, w * x));
                            }
                        }
                    }
                    deals = next;
                }
                at += k;
                (k, deals)
            })
            .collect();
        Folded {
            groups,
            flop,
            memo: Default::default(),
            given: None,
        }
    }

    pub fn given(flop: &[u8], rho: Box<dyn Fn(u64) -> f64>) -> Folded {
        let flop = flop[..3].iter().fold(0u64, |m, &c| m | 1 << c);
        Folded { groups: vec![], flop, memo: Default::default(), given: Some(rho) }
    }

    /// Chance that the folded players hold none of `dead`, relative to the same chance for random folded hands (1 when
    /// they fold random hands). Flop cards in `dead` do not count.
    pub fn rho(&self, dead: u64) -> f64 {
        let d = dead & !self.flop;
        if let Some(&x) = self.memo.borrow().get(&d) {
            return x;
        }
        if let Some(f) = &self.given {
            return f(d);
        }
        let j = d.count_ones() as usize;
        let pairs = |n: usize| (n * (n - 1) / 2) as f64;
        let mut out = 1.0;
        for (k, deals) in &self.groups {
            let all: f64 = deals.iter().map(|x| x.1).sum();
            let free: f64 = deals.iter().filter(|x| x.0 & d == 0).map(|x| x.1).sum();
            let random: f64 = (0..*k)
                .map(|i| pairs(49 - j - 2 * i) / pairs(49 - 2 * i))
                .product();
            out *= free / all / random;
        }
        self.memo.borrow_mut().insert(d, out);
        out
    }

    /// The weight of a terminal on `board` with these hands under each of the engine's documented models:
    /// `Exact` = rho(B + h + g); `Marginal` = rho(B) q(h) q(g) with q(h) = rho(B + h) / rho(B); `Separable` = the same
    /// times 1 + the sum over x in h, y in g of K_xy, K_xy = rho(B + x + y) rho(B) / (rho(B + x) rho(B + y)) - 1.
    pub fn weight(&self, method: Method, board: &[u8], hands: &[(u8, u8)]) -> f64 {
        let b = board.iter().fold(0u64, |m, &c| m | 1 << c);
        let hm = |h: (u8, u8)| 1u64 << h.0 | 1 << h.1;
        if method == Method::Exact {
            return self.rho(hands.iter().fold(b, |m, &h| m | hm(h)));
        }
        let rb = self.rho(b);
        // A board or a hand the folded players rule out never comes.
        if rb <= 0.0 || hands.iter().any(|&h| self.rho(b | hm(h)) <= 0.0) {
            return 0.0;
        }
        let mut w = rb;
        for &h in hands {
            w *= self.rho(b | hm(h)) / rb;
        }
        if method == Method::Separable {
            let (h, g) = (hands[0], hands[1]);
            let mut k = 1.0;
            for x in [h.0, h.1] {
                for y in [g.0, g.1] {
                    let (x, y) = (1u64 << x, 1u64 << y);
                    let alone = self.rho(b | x) * self.rho(b | y);
                    // A card ruled out (sampled weights can leave 1e-8 of a hand that holds it).
                    k += if alone > 0.0 { self.rho(b | x | y) * rb / alone } else { 0.0 } - 1.0;
                }
            }
            w *= k;
        }
        w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icm_definition_on_a_known_case() {
        // 50/30/20 chips, 50/30/20 prizes, by hand: first 0.5; second for the big stack = .3*.5/.7 + .2*.5/.8.
        let e = icm(&[50.0, 30.0, 20.0], &[50.0, 30.0, 20.0]);
        let second = 0.3 * 50.0 / 70.0 + 0.2 * 50.0 / 80.0;
        let want = 50.0 * 0.5 + 30.0 * second + 20.0 * (1.0 - 0.5 - second);
        assert!((e[0] - want).abs() < 1e-12);
        assert_eq!(
            icm(&[0.0, 0.0, 5.0], &[50.0, 30.0, 20.0]),
            [25.0, 25.0, 50.0]
        );
    }

    #[test]
    fn random_folded_hands_weigh_one() {
        let all: FoldedRange = (0..52u8)
            .flat_map(|a| (0..a).map(move |b| (a, b, 1.0)))
            .collect();
        let f = Folded::new(&[all], &[0, 5, 10], 1);
        for m in [0u64, 1 << 20, 1 << 20 | 1 << 33 | 1 << 40] {
            assert!((f.rho(m) - 1.0).abs() < 1e-12);
        }
    }

    /// Four folded players' cards sampled by the engine against every way to deal them, listed: each weight within five
    /// standard errors of a count of 200,000 deals.
    #[test]
    fn sampled_folded_hands_match_the_listing() {
        use crate::bunching::{Bunching, BunchingMethod, Counting};
        const N: u64 = 200_000;
        let mut r = crate::reference::fuzz::gen::rng(9, 50);
        let mut checked = 0;
        for round in 0..4 {
            let board = crate::reference::fuzz::gen::board(&mut r, 3).0;
            let ranges: Vec<FoldedRange> = (0..4).map(|_| crate::reference::fuzz::gen::folded_of(&mut r, &board, 2)).collect();
            let all = Folded::new(&ranges, &board, 4);
            let engine = crate::reference::fuzz::spot2::engine_ranges(&ranges);
            let Ok(b) = Bunching::build(&engine, &board, BunchingMethod::Marginal, Counting::Sampled(N)) else { continue };
            checked += 1;
            for _ in 0..200 {
                let mut dead = 0u64;
                for _ in 0..1 + r.below(4) {
                    dead |= 1 << r.below(52);
                }
                dead &= !all.flop;
                let random: f64 = {
                    let j = dead.count_ones() as usize;
                    let pairs = |n: usize| (n * (n - 1) / 2) as f64;
                    (0..4).map(|i| pairs(49 - j - 2 * i) / pairs(49 - 2 * i)).product()
                };
                // The chance that none of the four holds a dead card, and its error over N deals.
                let (want, got) = (all.rho(dead) * random, b.rho_mask(dead) * random);
                let err = (want * (1.0 - want) / N as f64).sqrt();
                assert!((want - got).abs() <= 5.0 * err + 1e-6, "round {round}, dead {dead:x}: listed {want}, sampled {got}, error {err}");
            }
        }
        assert!(checked >= 3, "{checked}");
    }
}
