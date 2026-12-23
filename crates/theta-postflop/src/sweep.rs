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
    values_into(valid, same, reach_o, &wu, cum, &card, cw, cl, cm, out);
}

/// Adds opponent item `it`'s reach to `cum` and to its two cards' sums. The caller's precondition (checked by the
/// `debug_assert!` here in every test run; asserted by the stub in the Kani harnesses `sweep_scans_stay_in_bounds_*`):
/// `it.index < reach_o.len()` and both cards below 64 (real cards are below 52). Under it, every access is in bounds
/// for any reach, sum and card sums (Kani: `sweep_add_stays_in_bounds`).
#[inline(always)]
#[cfg_attr(feature = "checked-kernels", allow(dead_code))]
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

/// `cum` minus the card sums of `it`'s two cards. Precondition: both cards below 64 (checked by the `debug_assert!`
/// in every test run and the Kani sweep harnesses); under it the reads are in bounds (Kani:
/// `sweep_minus_cards_stays_in_bounds`).
#[inline(always)]
#[cfg_attr(feature = "checked-kernels", allow(dead_code))]
fn minus_cards(cum: f64, card: &[f64; 64], it: &ShowItem) -> f64 {
    debug_assert!(it.cards[0] < 64 && it.cards[1] < 64);
    // SAFETY: cards are below 52 and `card` has 64 slots.
    let a = unsafe { *card.get_unchecked(it.cards[0] as usize) };
    // SAFETY: as above.
    let b = unsafe { *card.get_unchecked(it.cards[1] as usize) };
    cum - a - b
}

/// The last pass of [`showdown_into`]: each of our hands' value from the sweep's sums (`wu`, `cum`, `card`). Its own
/// function (inlined) so Kani can prove it apart from the scans (`sweep_values_stay_in_bounds_*`). Preconditions,
/// all established by `showdown_into` (its asserts, and `Showdown::items` / `Tables::same` as built): `wu.len() ==
/// 2 * valid.len()`, `same.len() == out.len()`, each item's `index` below `out.len()` and its cards below 64, each
/// `same` entry -1 or below `reach_o.len()`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(feature = "checked-kernels", allow(dead_code))]
fn values_into(valid: &[ShowItem], same: &[i32], reach_o: &[f32], wu: &[f64], cum: f64, card: &[f64; 64], cw: f64, cl: f64, cm: f64, out: &mut [f32]) {
    for (x, it) in valid.iter().enumerate() {
        let h = it.index as usize;
        debug_assert!(h < same.len() && h < out.len() && 2 * x + 1 < wu.len());
        // SAFETY: `it` is one of our items, so `h` is below our hand count = out.len() = same.len() (asserted).
        let sm = unsafe { *same.get_unchecked(h) };
        debug_assert!(sm < 0 || (sm as usize) < reach_o.len());
        // SAFETY: `same[h]` is -1 or an index into the opponent's hands, whose count is reach_o.len().
        let back = if sm >= 0 { f64::from(unsafe { *reach_o.get_unchecked(sm as usize) }) } else { 0.0 };
        let matched = minus_cards(cum, card, it) + back;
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
/// results/unsafe_gate_2026-12-17, split 2026-12-22): for every showdown table that satisfies `Showdown::items`'
/// invariants (sentinel strengths 0 and u32::MAX around ascending real strengths, indices below the hand count, cards
/// below 52, `same` -1 or an opponent index), no read or write of `showdown_into` leaves its slice. Kani checks every
/// pointer access (an index one past the end fails the proof) and every `debug_assert!` (Kani builds have debug
/// assertions on).
///
/// The proof is split by function so each part stays small for CBMC (the end-to-end harnesses of 2026-12-17, with
/// symbolic hand counts, vectors and floats, ran past 60 minutes on CI's runner). Together:
/// - `sweep_add_stays_in_bounds`, `sweep_minus_cards_stays_in_bounds`: [`add`] and [`minus_cards`] stay in bounds for
///   any finite reach, sums and card sums (Kani's NaN checks need finite inputs), given their precondition (index below `reach_o.len()`, cards below 64), for any
///   opponent hand count up to 4 (the index bound is what matters; the count only sizes the slice).
/// - `sweep_scans_stay_in_bounds_MvT`: [`showdown_into`] itself (the two scans over the opponent's items, `wu`'s
///   writes, the tail loop) for exactly M of our hands and T of theirs (M, T in 1..=3), both seats, symbolic
///   opponent strengths against every tie pattern of ours (see `scans`), symbolic indices and cards, with `add`,
///   `minus_cards` and `values_into` stubbed (`#[kani::stub]`) by
///   functions that assert the precondition each is proved under and do no float work: so every call's precondition
///   holds, on every path (the stub of `add` leaves `cum` 0 or not, so both the early return and `values_into` are
///   reached). Kani runs these with `-Z stubbing`.
/// - `sweep_values_stay_in_bounds_MvT`: [`values_into`] for exactly M of our items and T opponent hands, symbolic
///   indices, cards and `same` entries, with the preconditions `showdown_into` establishes (`wu` of 2 M entries,
///   `same` and `out` of M). Its values do not affect any index, so the sums are fixed numbers.
#[cfg(kani)]
mod proofs {
    use super::*;
    use crate::solver::Tables;

    /// One player's `Showdown::items`: the sentinels around one real item per entry of `strengths` (`None`: a
    /// symbolic strength in 1..=7, ascending after the previous one, ties allowed), indices below the item count,
    /// cards below 52, both symbolic.
    fn side(strengths: &[Option<u32>]) -> Vec<ShowItem> {
        let n = strengths.len();
        let mut v = Vec::with_capacity(n + 2);
        v.push(ShowItem { strength: 0, index: 0, cards: [0, 0] });
        let mut prev = 1u32;
        for &fixed in strengths {
            let s = match fixed {
                Some(s) => s,
                None => {
                    let s: u32 = kani::any();
                    kani::assume(s >= prev && s <= 7);
                    s
                }
            };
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

    fn tables(n: [usize; 2]) -> Tables {
        Tables {
            hands: [vec![(0, 1); n[0]], vec![(2, 3); n[1]]],
            weights: [vec![1.0; n[0]], vec![1.0; n[1]]],
            same: [vec![-1; n[0]], vec![-1; n[1]]],
            card_hands: [vec![], vec![]],
            suit_perm: [vec![], vec![]],
            sym: [false; 6],
            root_cards: 5,
            fast_iso: false,
            bunching: None,
        }
    }

    /// `showdown_into` with our hands at the fixed strengths `mine` and `theirs` opponent hands at symbolic strengths,
    /// traverser `trav`. Our strengths are fixed (even numbers 2, 4, 6, one tie pattern per call) and the opponent's
    /// range over 1..=7: the sweep only compares strengths, so every order of the opponent's hands relative to ours
    /// (below, tied, between, above) is covered, while our groups of equal strength, and so the sweep's indices into
    /// our list, are concrete for CBMC (with symbolic strengths on both sides 2v1 ran past 15 minutes).
    fn scans(mine: &[u32], theirs: usize, trav: usize) {
        let m = mine.len();
        let mut n = [0; 2];
        n[trav] = m;
        n[1 - trav] = theirs;
        let g = tables(n);
        let ours: Vec<Option<u32>> = mine.iter().map(|&s| Some(s)).collect();
        let opp = vec![None; theirs];
        let items = if trav == 0 { [side(&ours), side(&opp)] } else { [side(&opp), side(&ours)] };
        let t = Showdown { strength: [vec![], vec![]], order: [vec![], vec![]], items };
        // Reaches are never read for their value here (the stubs): zeros.
        let zeros = [0.0f32; 3];
        let reach_o = &zeros[..theirs];
        let mut out = vec![0.0f32; m];
        showdown_into(&g, &t, trav, reach_o, 1.0, -1.0, 0.5, &mut out, None);
    }

    /// Every tie pattern of `m` of our hands (1-3), both seats.
    fn scans_both(m: usize, theirs: usize) {
        let patterns: &[&[u32]] = match m {
            1 => &[&[2]],
            2 => &[&[2, 4], &[2, 2]],
            _ => &[&[2, 4, 6], &[2, 2, 4], &[2, 4, 4], &[2, 2, 2]],
        };
        for mine in patterns {
            scans(mine, theirs, 0);
            scans(mine, theirs, 1);
        }
    }

    // Stubs for the scan harnesses (`#[kani::stub]`, `-Z stubbing`): each checks the precondition the real function
    // is proved under (its own harness) and does no float work, which kept CBMC past 15 minutes with 2 or more of our
    // hands (1.2 M variables for 1v1). `add` leaves `cum` either 0 or not, so both ends of `showdown_into` are taken.
    fn add_stub(reach_o: &[f32], it: &ShowItem, cum: &mut f64, _card: &mut [f64; 64]) {
        assert!((it.index as usize) < reach_o.len() && it.cards[0] < 64 && it.cards[1] < 64);
        *cum = if kani::any() { 0.0 } else { 1.0 };
    }

    fn minus_cards_stub(_cum: f64, _card: &[f64; 64], it: &ShowItem) -> f64 {
        assert!(it.cards[0] < 64 && it.cards[1] < 64);
        0.0
    }

    #[allow(clippy::too_many_arguments)]
    fn values_into_stub(valid: &[ShowItem], same: &[i32], reach_o: &[f32], wu: &[f64], _cum: f64, _card: &[f64; 64], _cw: f64, _cl: f64, _cm: f64, out: &mut [f32]) {
        assert!(wu.len() == 2 * valid.len() && same.len() == out.len());
        for it in valid {
            assert!((it.index as usize) < out.len() && it.cards[0] < 64 && it.cards[1] < 64);
        }
        for &sm in same {
            assert!(sm >= -1 && (sm as i64) < reach_o.len() as i64);
        }
    }

    /// `values_into` for exactly `mine` of our items and `theirs` opponent hands.
    fn values(mine: usize, theirs: usize) {
        let valid: Vec<ShowItem> = (0..mine)
            .map(|_| {
                let it = ShowItem { strength: kani::any(), index: kani::any(), cards: kani::any() };
                kani::assume((it.index as usize) < mine && it.cards[0] < 52 && it.cards[1] < 52);
                it
            })
            .collect();
        let same: Vec<i32> = (0..mine)
            .map(|_| {
                let s: i32 = kani::any();
                kani::assume(s >= -1 && (s as i64) < theirs as i64);
                s
            })
            .collect();
        let reach_o = vec![1.0f32; theirs];
        let wu = vec![0.0f64; 2 * mine];
        let card = [0.0f64; 64];
        let mut out = vec![0.0f32; mine];
        values_into(&valid, &same, &reach_o, &wu, 1.0, &card, 1.0, -1.0, 0.5, &mut out);
    }

    #[kani::proof]
    fn sweep_add_stays_in_bounds() {
        let reach: [f32; 4] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= 4);
        let it = ShowItem { strength: kani::any(), index: kani::any(), cards: kani::any() };
        kani::assume((it.index as usize) < len && it.cards[0] < 64 && it.cards[1] < 64);
        let mut cum: f64 = kani::any();
        let mut card: [f64; 64] = kani::any();
        // Finite numbers (real reaches and their sums are): Kani also checks that no NaN comes out (inf - inf).
        kani::assume(reach.iter().all(|r| r.is_finite()) && cum.is_finite() && card.iter().all(|c| c.is_finite()));
        add(&reach[..len], &it, &mut cum, &mut card);
    }

    #[kani::proof]
    fn sweep_minus_cards_stays_in_bounds() {
        let it = ShowItem { strength: kani::any(), index: kani::any(), cards: kani::any() };
        kani::assume(it.cards[0] < 64 && it.cards[1] < 64);
        let card: [f64; 64] = kani::any();
        let cum: f64 = kani::any();
        kani::assume(cum.is_finite() && card.iter().all(|c| c.is_finite()));
        let _ = minus_cards(cum, &card, &it);
    }

    // The scans, M of our hands vs T of theirs (unwind max(M, T) + 2: no loop runs more than max(M, T) + 1 times, and
    // Kani fails the proof if one would).
    #[kani::proof]
    #[kani::unwind(3)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_1v1() {
        scans_both(1, 1);
    }
    #[kani::proof]
    #[kani::unwind(4)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_1v2() {
        scans_both(1, 2);
    }
    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_1v3() {
        scans_both(1, 3);
    }
    #[kani::proof]
    #[kani::unwind(4)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_2v1() {
        scans_both(2, 1);
    }
    #[kani::proof]
    #[kani::unwind(4)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_2v2() {
        scans_both(2, 2);
    }
    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_2v3() {
        scans_both(2, 3);
    }
    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_3v1() {
        scans_both(3, 1);
    }
    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_3v2() {
        scans_both(3, 2);
    }
    #[kani::proof]
    #[kani::unwind(5)]
    #[kani::stub(super::add, add_stub)]
    #[kani::stub(super::minus_cards, minus_cards_stub)]
    #[kani::stub(super::values_into, values_into_stub)]
    fn sweep_scans_stay_in_bounds_3v3() {
        scans_both(3, 3);
    }

    // The values pass, M of our items vs T opponent hands.
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_1v1() {
        values(1, 1);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_1v2() {
        values(1, 2);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_1v3() {
        values(1, 3);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_2v1() {
        values(2, 1);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_2v2() {
        values(2, 2);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_2v3() {
        values(2, 3);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_3v1() {
        values(3, 1);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_3v2() {
        values(3, 2);
    }
    #[kani::proof]
    #[kani::unwind(8)]
    fn sweep_values_stay_in_bounds_3v3() {
        values(3, 3);
    }
}
