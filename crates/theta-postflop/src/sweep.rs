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
            unsafe {
                *card.get_unchecked_mut(it.cards[0] as usize) += r;
                *card.get_unchecked_mut(it.cards[1] as usize) += r;
            }
        }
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
        // SAFETY (this scan and the next): `theirs` ends with strength u32::MAX (asserted), above
        // every real strength `s`, so `j` stops at or before its last index.
        while unsafe { theirs.get_unchecked(j) }.strength < s {
            add(reach_o, unsafe { theirs.get_unchecked(j) }, &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            debug_assert!(2 * x + 1 < wu.len() && it.cards[0] < 64 && it.cards[1] < 64);
            // SAFETY: x < valid.len() and `wu` holds 2 * valid.len(); cards are below 64.
            unsafe {
                *wu.get_unchecked_mut(2 * x) = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize);
            }
        }
        while unsafe { theirs.get_unchecked(j) }.strength == s {
            add(reach_o, unsafe { theirs.get_unchecked(j) }, &mut cum, &mut card);
            j += 1;
        }
        for (x, it) in (i..k).zip(&valid[i..k]) {
            // SAFETY: as above.
            unsafe {
                *wu.get_unchecked_mut(2 * x + 1) = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize);
            }
        }
        i = k;
    }
    for it in &theirs[j..last] {
        add(reach_o, it, &mut cum, &mut card);
    }
    out.fill(0.0);
    if let Some((u, f)) = fold {
        // The traverser folding instead (`fold_call`): `fold_into`'s values from this sweep's
        // sums, for every hand as there.
        assert!(f.len() == out.len());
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
    if cum == 0.0 {
        return;
    }
    for (x, it) in valid.iter().enumerate() {
        let h = it.index as usize;
        debug_assert!(h < same.len() && h < out.len() && 2 * x + 1 < wu.len());
        debug_assert!(same[h] < 0 || (same[h] as usize) < reach_o.len());
        // SAFETY: `it` is one of our items, so `h` is below our hand count = out.len() = same.len()
        // (asserted); `same[h]` is -1 or an index into the opponent's hands = reach_o.len(); x <
        // valid.len() and `wu` holds 2 * valid.len(); cards are below 64.
        unsafe {
            let sm = *same.get_unchecked(h);
            let back = if sm >= 0 { *reach_o.get_unchecked(sm as usize) as f64 } else { 0.0 };
            let matched = cum - card.get_unchecked(it.cards[0] as usize) - card.get_unchecked(it.cards[1] as usize) + back;
            let w = *wu.get_unchecked(2 * x);
            let upto = *wu.get_unchecked(2 * x + 1) + back;
            *out.get_unchecked_mut(h) = (cw * w + cl * (matched - upto) + cm * matched) as f32;
        }
    }
}
