//! The fast kernel's showdown sweep with unchecked reads: a sanctioned exception to "no `unsafe`
//! outside the allowed modules" (refactor phase 6; docs/ARCHITECTURE.md, "Guardrails").
//! postflop-solver's evaluation reads the same way. The bounds-checked version of the same function
//! (the same operations in the same order, the same bits) was measured slower: K72r +2.9 % CPU time
//! and +6.7 % wall, the turn case equal (results/refactor_phase6_unsafe_2026-12-17).
//!
//! Every index is in range by the asserts at the top of the function and by how `Showdown::items`
//! is built: an item's `index` is below its player's hand count, its cards below 52, `theirs` starts
//! with strength 0 and ends with u32::MAX, and no real hand has strength u32::MAX. `debug_assert!`s
//! check every read in every test run (the `fast-test` profile turns `debug-assertions` on; debug and Miri
//! builds have it too; release does not); fast.rs's showdown tests and the arena's
//! `a_small_river_tree_is_one_arena` run it under Miri.
//!
//! Unsafe gate (safety/unsafe_sites.toml): one unchecked operation per `unsafe` block, each with its `SAFETY` note
//! (clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`, denied below). The safe variant,
//! [`showdown_into_checked`], is the same function with checked indexing (the same operations in the same order,
//! the same bits): the `checked-kernels` feature makes the kernel use it, and
//! `fast::tests::sweep_matches_checked_on_random_inputs` compares the two on random boards, ranges and reaches.
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use super::{Buf64, Tables};
use crate::tree::{ShowItem, Showdown};

/// Showdown values `cw * W + cl * L + cm * matched` (see `Pay::showdown`; chips with equal
/// investments: win = pot + invested, lose = -invested, tie = pot / 2, so `cw = -cl = pot / 2 +
/// invested`, `cm = pot / 2`), from one ascending sweep over the opponent's hands (strength
/// lists with sentinels, `Showdown::items`). Hands touching the board are not in `items` and
/// get 0. For each group of our hands with equal strength, W (opponent reach strictly weaker)
/// is read before the equal opponents are added and `upto` (weaker or equal) after; card
/// removal through per-card sums; our exact combo in the opponent's list ties and is subtracted
/// twice, so it is added back. Every sum and the payoff arithmetic are f64 until the final
/// value: rounding W or `upto` to f32 first loses the difference of nearly equal masses
/// (GTOpen PR #219; test `showdown_keeps_tiny_and_balanced_masses`), and keeping them in f64 was
/// also 12 % faster (results/pf_perf_2026-12-15).
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(feature = "checked-kernels", allow(dead_code))]
pub(super) fn showdown_into(g: &Tables, t: &Showdown, trav: usize, reach_o: &[f32], cw: f64, cl: f64, cm: f64, out: &mut [f32], fold: Option<(f64, &mut [f32])>) {
    let opp = 1 - trav;
    let (mine, theirs) = (&t.items[trav], &t.items[opp]);
    let same = &g.same[trav];
    assert!(reach_o.len() == g.hands[opp].len() && out.len() == g.hands[trav].len());
    assert!(same.len() == out.len() && mine.len() >= 2 && theirs.len() >= 2);
    assert!(theirs[0].strength == 0 && theirs[theirs.len() - 1].strength == u32::MAX);
    let valid = &mine[1..mine.len() - 1];
    let last = theirs.len() - 1;
    #[inline(always)]
    fn add(reach_o: &[f32], it: &ShowItem, cum: &mut f64, card: &mut [f64; 64]) {
        debug_assert!((it.index as usize) < reach_o.len() && it.cards[0] < 64 && it.cards[1] < 64);
        // SAFETY: `it` is an opponent item: its index is below the opponent's hand count, which is
        // `reach_o.len()` (asserted by the caller).
        let r = unsafe { *reach_o.get_unchecked(it.index as usize) };
        if r != 0.0 {
            let r = r as f64;
            *cum += r;
            // SAFETY: cards are below 52 and `card` has 64 slots.
            *unsafe { card.get_unchecked_mut(it.cards[0] as usize) } += r;
            // SAFETY: as above.
            *unsafe { card.get_unchecked_mut(it.cards[1] as usize) } += r;
        }
    }
    /// `cum` minus the card sums of `it`'s two cards.
    #[inline(always)]
    fn minus_cards(cum: f64, card: &[f64; 64], it: &ShowItem) -> f64 {
        debug_assert!(it.cards[0] < 64 && it.cards[1] < 64);
        // SAFETY: cards are below 52 and `card` has 64 slots.
        let a = unsafe { *card.get_unchecked(it.cards[0] as usize) };
        // SAFETY: as above.
        let b = unsafe { *card.get_unchecked(it.cards[1] as usize) };
        cum - a - b
    }
    // W and `upto` (without the same-combo term) of each of our items, in `valid` order.
    let mut wu = Buf64::new(2 * valid.len());
    let mut cum = 0.0f64;
    // 64 slots so that `& 63` indexing needs no bounds check (cards are below 52).
    let mut card = [0.0f64; 64];
    let mut j = 1;
    let mut i = 0;
    while i < valid.len() {
        let s = valid[i].strength;
        let mut k = i + 1;
        while k < valid.len() && valid[k].strength == s {
            k += 1;
        }
        debug_assert!(s < u32::MAX, "a real hand has the sentinel's strength");
        loop {
            debug_assert!(j < theirs.len());
            // SAFETY: (this scan and the next) `theirs` ends with strength u32::MAX (asserted), above
            // every real strength `s`, so `j` stops at or before its last index.
            let it = unsafe { theirs.get_unchecked(j) };
            if it.strength >= s {
                break;
            }
            add(reach_o, it, &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            debug_assert!(2 * x + 1 < wu.len());
            let v = minus_cards(cum, &card, it);
            // SAFETY: x < valid.len() and `wu` holds 2 * valid.len().
            *unsafe { wu.get_unchecked_mut(2 * x) } = v;
        }
        loop {
            debug_assert!(j < theirs.len());
            // SAFETY: as in the scan above.
            let it = unsafe { theirs.get_unchecked(j) };
            if it.strength != s {
                break;
            }
            add(reach_o, it, &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            let v = minus_cards(cum, &card, it);
            // SAFETY: x < valid.len() and `wu` holds 2 * valid.len().
            *unsafe { wu.get_unchecked_mut(2 * x + 1) } = v;
        }
        i = k;
    }
    for it in &theirs[j..last] {
        add(reach_o, it, &mut cum, &mut card);
    }
    out.fill(0.0);
    if let Some((u, f)) = fold {
        fold_from_sweep(g, trav, reach_o, same, cum, &card, u, f, out.len());
    }
    if cum == 0.0 {
        return;
    }
    for (x, it) in valid.iter().enumerate() {
        let h = it.index as usize;
        debug_assert!(h < same.len() && h < out.len() && 2 * x + 1 < wu.len());
        // SAFETY: `it` is one of our items, so `h` is below our hand count = out.len() = same.len() (asserted).
        let sm = unsafe { *same.get_unchecked(h) };
        debug_assert!(sm < 0 || (sm as usize) < reach_o.len());
        // SAFETY: `same[h]` is -1 or an index into the opponent's hands, whose count is reach_o.len().
        let back = if sm >= 0 { f64::from(unsafe { *reach_o.get_unchecked(sm as usize) }) } else { 0.0 };
        let matched = minus_cards(cum, &card, it) + back;
        // SAFETY: x < valid.len() and `wu` holds 2 * valid.len().
        let w = unsafe { *wu.get_unchecked(2 * x) };
        // SAFETY: as above.
        let upto = unsafe { *wu.get_unchecked(2 * x + 1) } + back;
        // SAFETY: `h` is below out.len(), as above.
        *unsafe { out.get_unchecked_mut(h) } = (cw * w + cl * (matched - upto) + cm * matched) as f32;
    }
}

/// The traverser folding instead (`fold_call`): `fold_into`'s values from the sweep's sums, for every hand as
/// there (shared by both variants).
#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn fold_from_sweep(g: &Tables, trav: usize, reach_o: &[f32], same: &[i32], cum: f64, card: &[f64; 64], u: f64, f: &mut [f32], n: usize) {
    assert!(f.len() == n);
    if cum == 0.0 {
        f.fill(0.0);
    } else {
        for ((o, &(a, b)), &s) in f.iter_mut().zip(&g.hands[trav]).zip(same) {
            let back = match reach_o.get(s as usize) {
                Some(&r) if s >= 0 => r as f64,
                _ => 0.0,
            };
            *o = (u * (cum - card[a as usize & 63] - card[b as usize & 63] + back)) as f32;
        }
    }
}

/// [`showdown_into`] with checked indexing: the safe variant (the `checked-kernels` feature), the same operations
/// in the same order, so the same bits. Measured slower in release (results/refactor_phase6_unsafe_2026-12-17:
/// K72r +2.9 % CPU), so the default build uses the unchecked one.
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(feature = "checked-kernels"), allow(dead_code))]
pub(super) fn showdown_into_checked(g: &Tables, t: &Showdown, trav: usize, reach_o: &[f32], cw: f64, cl: f64, cm: f64, out: &mut [f32], fold: Option<(f64, &mut [f32])>) {
    let opp = 1 - trav;
    let (mine, theirs) = (&t.items[trav], &t.items[opp]);
    let same = &g.same[trav];
    assert!(reach_o.len() == g.hands[opp].len() && out.len() == g.hands[trav].len());
    assert!(same.len() == out.len() && mine.len() >= 2 && theirs.len() >= 2);
    assert!(theirs[0].strength == 0 && theirs[theirs.len() - 1].strength == u32::MAX);
    let valid = &mine[1..mine.len() - 1];
    let last = theirs.len() - 1;
    fn add(reach_o: &[f32], it: &ShowItem, cum: &mut f64, card: &mut [f64; 64]) {
        let r = reach_o[it.index as usize];
        if r != 0.0 {
            let r = r as f64;
            *cum += r;
            card[it.cards[0] as usize] += r;
            card[it.cards[1] as usize] += r;
        }
    }
    let mut wu = Buf64::new(2 * valid.len());
    let mut cum = 0.0f64;
    let mut card = [0.0f64; 64];
    let mut j = 1;
    let mut i = 0;
    while i < valid.len() {
        let s = valid[i].strength;
        let mut k = i + 1;
        while k < valid.len() && valid[k].strength == s {
            k += 1;
        }
        while theirs[j].strength < s {
            add(reach_o, &theirs[j], &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            wu[2 * x] = cum - card[it.cards[0] as usize] - card[it.cards[1] as usize];
        }
        while theirs[j].strength == s {
            add(reach_o, &theirs[j], &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            wu[2 * x + 1] = cum - card[it.cards[0] as usize] - card[it.cards[1] as usize];
        }
        i = k;
    }
    for it in &theirs[j..last] {
        add(reach_o, it, &mut cum, &mut card);
    }
    out.fill(0.0);
    if let Some((u, f)) = fold {
        fold_from_sweep(g, trav, reach_o, same, cum, &card, u, f, out.len());
    }
    if cum == 0.0 {
        return;
    }
    for (x, it) in valid.iter().enumerate() {
        let h = it.index as usize;
        let sm = same[h];
        let back = if sm >= 0 { reach_o[sm as usize] as f64 } else { 0.0 };
        let matched = cum - card[it.cards[0] as usize] - card[it.cards[1] as usize] + back;
        let w = wu[2 * x];
        let upto = wu[2 * x + 1] + back;
        out[h] = (cw * w + cl * (matched - upto) + cm * matched) as f32;
    }
}

/// Kani proofs of the unchecked reads (safety/unsafe_sites.toml; `cargo kani -p theta-postflop --harness NAME`,
/// results/unsafe_gate_2026-12-17): for every showdown table that satisfies `Showdown::items`' invariants
/// (sentinel strengths 0 and u32::MAX around ascending real strengths, indices below the hand count, cards below 52,
/// `same` -1 or an opponent index), no read or write of `showdown_into` leaves its slice; Kani checks every pointer
/// access, so an index one past the end fails the proof. Two harnesses keep the floating-point work small enough
/// for the solver (one with every symbolic float took over 35 minutes without an answer): `sweep_scans_stay_in_bounds`
/// takes symbolic strengths, indices, cards and `same` for up to 3 hands a side with every opponent reach 0 (the
/// scans, `wu`, `same`, `out` and the card-sum reads), `sweep_card_sums_stay_in_bounds` takes symbolic cards and
/// indices with a reach of 1 for 1-2 hands a side (the card-sum writes in `add`).
#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::solver::Tables;

    fn side(n: usize) -> Vec<ShowItem> {
        let mut v = vec![ShowItem { strength: 0, index: 0, cards: [0, 0] }];
        let mut prev = 1u32;
        for _ in 0..n {
            let s: u32 = kani::any();
            kani::assume(s >= prev && s < u32::MAX);
            prev = s;
            let index: u16 = kani::any();
            kani::assume((index as usize) < n);
            let cards: [u8; 2] = kani::any();
            kani::assume(cards[0] < 52 && cards[1] < 52);
            v.push(ShowItem { strength: s, index, cards });
        }
        v.push(ShowItem { strength: u32::MAX, index: u16::MAX, cards: [0, 0] });
        v
    }

    fn run(max: usize, reach: f32) {
        let (n0, n1): (usize, usize) = (kani::any(), kani::any());
        kani::assume(n0 >= 1 && n0 <= max && n1 >= 1 && n1 <= max);
        let trav: usize = if kani::any() { 0 } else { 1 };
        let n = [n0, n1];
        let items = [side(n0), side(n1)];
        let same_of = |mine: usize, theirs: usize| -> Vec<i32> {
            (0..mine)
                .map(|_| {
                    let s: i32 = kani::any();
                    kani::assume(s >= -1 && (s as i64) < theirs as i64);
                    s
                })
                .collect()
        };
        let g = Tables {
            hands: [vec![(0, 1); n0], vec![(2, 3); n1]],
            weights: [vec![1.0; n0], vec![1.0; n1]],
            same: [same_of(n0, n1), same_of(n1, n0)],
            card_hands: [vec![], vec![]],
            suit_perm: [vec![], vec![]],
            sym: [false; 6],
            root_cards: 5,
            fast_iso: false,
            bunching: None,
        };
        let t = Showdown { strength: [vec![], vec![]], order: [vec![], vec![]], items };
        let reach_o = vec![reach; n[1 - trav]];
        let mut out = vec![0.0f32; n[trav]];
        showdown_into(&g, &t, trav, &reach_o, 1.0, -1.0, 0.5, &mut out, None);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sweep_scans_stay_in_bounds() {
        run(3, 0.0);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn sweep_card_sums_stay_in_bounds() {
        run(2, 1.0);
    }
}
