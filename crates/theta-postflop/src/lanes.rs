//! Several terminals of one river board in one sweep, one per SIMD lane ("lanes"): `K` showdowns
//! ([`showdowns`]) or `K` folds ([`folds`]) that share the board, the traverser and so the strength lists, and
//! differ in the opponent's reach and the payoff. Each lane does the f64 operations of `sweep::showdown_into` /
//! `fast::fold_into` in the same order, so each lane has the same bits as its own call; the lanes run side by side
//! in vector registers (four f64 in one of AVX2, two in one of SSE2 or NEON), which a single sweep cannot use: its sums
//! depend on each other. A zero reach is added instead of skipped (`x + 0.0` is `x` for the sums here, which are
//! never -0.0).
//!
//! Safe code only. The reaches come transposed (`[f32; K]` per hand, `simd::v::interleave`), so a hand's `K` reaches are
//! one load with one bounds check.

use super::{Buf64, Tables, FOLD_BANKS};
use crate::simd::v::{add, sub, wide, V};
use crate::tree::{ShowItem, Showdown};

/// Opponent reach in all (`cum`) and per card, from one sweep.
pub(super) struct Sums<const K: usize> {
    pub cum: V<K>,
    pub card: [V<K>; 64],
}

/// Item `it`'s reach into the sums. `cum` is a local of the sweep, not a field of [`Sums`]: behind the result's address
/// the compiler stores and reloads it for every item (seen in the arm64 code), in a register it does not.
#[inline(always)]
fn enter<const K: usize>(cum: &mut V<K>, card: &mut [V<K>; 64], reach: &[[f32; K]], it: &ShowItem) {
    let r = wide(&reach[it.index as usize]);
    *cum = add(*cum, r);
    let (a, b) = (it.cards[0] as usize & 63, it.cards[1] as usize & 63);
    card[a] = add(card[a], r);
    card[b] = add(card[b], r);
}

#[inline(always)]
fn minus_cards<const K: usize>(cum: V<K>, card: &[V<K>; 64], [a, b]: [u8; 2]) -> V<K> {
    sub(sub(cum, card[a as usize & 63]), card[b as usize & 63])
}

/// `sweep::showdown_into` for `K` reaches at once: `out[h][k]` is hand `h`'s value against `reach[..][k]` with the
/// payoff `coef[k]` = `(cw, cl, cm)`. Returns the sums, for the fold rows of [`fold_of_sums`].
#[inline(never)]
pub(super) fn showdowns<const K: usize>(
    g: &Tables,
    t: &Showdown,
    trav: usize,
    reach: &[[f32; K]],
    coef: [(f64, f64, f64); K],
    out: &mut [[f32; K]],
) -> Sums<K> {
    let opp = 1 - trav;
    let (mine, theirs) = (&t.items[trav], &t.items[opp]);
    let same = &g.same[trav][..];
    assert!(
        reach.len() == g.hands[opp].len()
            && out.len() == g.hands[trav].len()
            && same.len() == out.len()
    );
    assert!(mine.len() >= 2 && theirs.len() >= 2);
    let valid = &mine[1..mine.len() - 1];
    let theirs = &theirs[1..theirs.len() - 1];
    let mut buf = Buf64::new(2 * K * valid.len());
    let (wu, _) = buf.as_chunks_mut::<K>();
    let (w, upto) = wu.split_at_mut(valid.len());
    let mut s = Sums {
        cum: [0.0; K],
        card: [[0.0; K]; 64],
    };
    let mut cum = [0.0; K];
    let card = &mut s.card;
    let mut rest = theirs.iter();
    let mut i = 0;
    while i < valid.len() {
        let st = valid[i].strength;
        let len = valid[i..].iter().take_while(|v| v.strength == st).count();
        let group = &valid[i..i + len];
        // `rest` stays at the first item not yet added.
        while let Some(it) = rest.as_slice().first().filter(|it| it.strength < st) {
            enter(&mut cum, card, reach, it);
            rest.next();
        }
        for (w, it) in w[i..i + len].iter_mut().zip(group) {
            *w = minus_cards(cum, card, it.cards);
        }
        while let Some(it) = rest.as_slice().first().filter(|it| it.strength == st) {
            enter(&mut cum, card, reach, it);
            rest.next();
        }
        for (u, it) in upto[i..i + len].iter_mut().zip(group) {
            *u = minus_cards(cum, card, it.cards);
        }
        i += len;
    }
    for it in rest {
        enter(&mut cum, card, reach, it);
    }
    let cw: V<K> = std::array::from_fn(|k| coef[k].0);
    let cl: V<K> = std::array::from_fn(|k| coef[k].1);
    let cm: V<K> = std::array::from_fn(|k| coef[k].2);
    out.fill([0.0; K]);
    for ((it, w), upto) in valid.iter().zip(w.iter()).zip(upto.iter()) {
        let h = it.index as usize;
        let back = match reach.get(same[h] as usize) {
            Some(r) => wide(r),
            None => [0.0; K],
        };
        let matched = add(minus_cards(cum, card, it.cards), back);
        let upto = add(*upto, back);
        out[h] = std::array::from_fn(|k| {
            (cw[k] * w[k] + cl[k] * (matched[k] - upto[k]) + cm[k] * matched[k]) as f32
        });
    }
    // A lane without any reach is 0, never -0.0, as in `showdown_into`.
    for k in 0..K {
        if cum[k] == 0.0 {
            out.iter_mut().for_each(|o| o[k] = 0.0);
        }
    }
    s.cum = cum;
    s
}

/// The traverser folding instead (`fast::fold_call`) from [`showdowns`]' sums: `sweep::fold_from_sweep` per lane,
/// `u[k]` the fold's value in lane `k`.
#[inline(never)]
pub(super) fn fold_of_sums<const K: usize>(
    g: &Tables,
    trav: usize,
    reach: &[[f32; K]],
    s: &Sums<K>,
    u: V<K>,
    out: &mut [[f32; K]],
) {
    values(g, trav, reach, &s.cum, &s.card, u, out);
}

/// `fast::fold_into` for `K` reaches at once: hand `h`'s value `out[h][k]` is `u[k]` times the reach `reach[..][k]`
/// that shares no card with it. The same banks as there, so the same order of additions.
#[inline(never)]
pub(super) fn folds<const K: usize>(
    g: &Tables,
    trav: usize,
    reach: &[[f32; K]],
    u: V<K>,
    out: &mut [[f32; K]],
) {
    const B: usize = FOLD_BANKS;
    let hands = &g.hands[1 - trav][..];
    assert!(reach.len() == hands.len());
    let mut bank = [[[0.0f64; K]; 64]; B];
    let mut tot = [[0.0f64; K]; B];
    let mut put = |b: usize, (x, y): (u8, u8), r: &[f32; K]| {
        let r = wide(r);
        tot[b] = add(tot[b], r);
        let bank = &mut bank[b];
        bank[x as usize & 63] = add(bank[x as usize & 63], r);
        bank[y as usize & 63] = add(bank[y as usize & 63], r);
    };
    let (hs, hrest) = hands.as_chunks::<B>();
    let (rs, rrest) = reach.as_chunks::<B>();
    for (h, r) in hs.iter().zip(rs) {
        for b in 0..B {
            put(b, h[b], &r[b]);
        }
    }
    for (&h, r) in hrest.iter().zip(rrest) {
        put(0, h, r);
    }
    let mut card = bank[0];
    let mut cum = tot[0];
    for b in 1..B {
        cum = add(cum, tot[b]);
        for (c, x) in card.iter_mut().zip(&bank[b]) {
            *c = add(*c, *x);
        }
    }
    values(g, trav, reach, &cum, &card, u, out);
}

/// `u x (cum - the hand's two cards + the same combo)` per lane; a lane without any reach is 0.
#[inline(always)]
fn values<const K: usize>(
    g: &Tables,
    trav: usize,
    reach: &[[f32; K]],
    cum: &V<K>,
    card: &[V<K>; 64],
    u: V<K>,
    out: &mut [[f32; K]],
) {
    assert!(g.same[trav].len() == out.len() && g.hands[trav].len() == out.len());
    for ((o, &(a, b)), &s) in out.iter_mut().zip(&g.hands[trav]).zip(&g.same[trav]) {
        let back = match reach.get(s as usize) {
            Some(r) => wide(r),
            None => [0.0; K],
        };
        let m = add(
            sub(sub(*cum, card[a as usize & 63]), card[b as usize & 63]),
            back,
        );
        *o = std::array::from_fn(|k| (u[k] * m[k]) as f32);
    }
    for k in 0..K {
        if cum[k] == 0.0 {
            out.iter_mut().for_each(|o| o[k] = 0.0);
        }
    }
}
