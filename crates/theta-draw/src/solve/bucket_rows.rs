//! Rows of numbers, one for every hand bucket, and what every solver with whole ranges does with them: a strategy from
//! what is known, a decision's worth, its regrets, and a choice drawn by weight. A decision's choices follow each other in
//! one list, a row each.
//!
//! `throws`, at a draw alone: the cards each bucket's draw throws (`BadugiHandBuckets::count`). A bucket with nothing to
//! throw has one choice, standing pat.

use super::pairs::pick;
use crate::hands::draw_value::Rng;

pub(super) fn times(r: &[f32], x: f32) -> Vec<f32> {
    r.iter().map(|r| r * x).collect()
}

#[inline]
pub(super) fn mul(a: &mut [f32], b: &[f32]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a *= b);
}

#[inline]
pub(super) fn add_to(a: &mut [f32], b: &[f32]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
}

/// Every choice of `chances` times the range: the part of it that takes the choice.
#[inline]
pub(super) fn mul_each(chances: &mut [f32], range: &[f32]) {
    chances.chunks_mut(range.len()).for_each(|x| mul(x, range));
}

/// A row for each of `n` choices, one after another.
#[inline]
pub(super) fn of_each(n: usize, k: usize, mut row: impl FnMut(usize) -> Vec<f32>) -> Vec<f32> {
    let mut all = vec![0f32; n * k];
    for (a, to) in all.chunks_mut(k).enumerate() {
        to.copy_from_slice(&row(a));
    }
    all
}

/// Scale each bucket's weights to a strategy of `n` choices; where there are none, every choice alike.
#[inline]
pub(super) fn normalise(out: &mut [f32], n: usize, k: usize, throws: Option<&[u8]>) {
    let mut sum = vec![0f32; k];
    for a in 0..n {
        add_to(&mut sum, &out[a * k..]);
    }
    for i in 0..k {
        let choices = if throws.is_some_and(|c| c[i] == 0) {
            1
        } else {
            n
        };
        for a in 0..n {
            let x = &mut out[a * k + i];
            *x = if sum[i] > 0.0 {
                *x / sum[i]
            } else if a < choices {
                1.0 / choices as f32
            } else {
                0.0
            };
        }
    }
}

/// What a decision is worth when it is played by `chances`, from the worth of its choices.
#[inline]
pub(super) fn played(chances: &[f32], worth: &[f32], k: usize) -> Vec<f32> {
    let mut all = vec![0f32; k];
    for (chances, worth) in chances.chunks(k).zip(worth.chunks(k)) {
        for ((e, s), v) in all.iter_mut().zip(chances).zip(worth) {
            *e += s * v;
        }
    }
    all
}

/// What a decision is worth at best.
pub(super) fn best(worth: &[f32], k: usize, throws: Option<&[u8]>) -> Vec<f32> {
    let mut all = worth[..k].to_vec();
    for worth in worth[k..].chunks(k) {
        for (i, (all, &v)) in all.iter_mut().zip(worth).enumerate() {
            if throws.is_none_or(|c| c[i] > 0) {
                *all = all.max(v);
            }
        }
    }
    all
}

/// From the worth of each choice to how much better it is than the decision, which is worth `all`.
#[inline]
pub(super) fn regrets(worth: &mut [f32], all: &[f32], throws: Option<&[u8]>) {
    let k = all.len();
    for worth in worth.chunks_mut(k) {
        worth.iter_mut().zip(all).for_each(|(v, e)| *v -= e);
    }
    if let Some(throws) = throws {
        let nothing = throws.iter().zip(&mut worth[k..]).filter(|x| *x.0 == 0);
        nothing.for_each(|(_, v)| *v = 0.0);
    }
}

/// What a decision is worth when it is played by `chances`. Of the worth of its choices it leaves their regrets.
#[inline]
pub(super) fn learned(
    chances: &[f32],
    worth: &mut [f32],
    k: usize,
    throws: Option<&[u8]>,
) -> Vec<f32> {
    let all = played(chances, worth, k);
    regrets(worth, &all, throws);
    all
}

/// Pick an entry by weight, every non-empty one at least `floor / count` of the time, with its chance.
pub(super) fn sample(rng: &mut Rng, mass: &[f32], floor: f32) -> (usize, f32) {
    let total: f32 = mass.iter().sum();
    let live = if floor > 0.0 { mass.len() } else { 0 };
    let mut q = [0f32; 16];
    for (q, &m) in q.iter_mut().zip(mass) {
        let share = if total > 0.0 {
            m / total
        } else {
            1.0 / mass.len() as f32
        };
        *q = (1.0 - floor) * share + if live > 0 { floor / live as f32 } else { 0.0 };
    }
    let c = pick(rng, &q[..mass.len()]);
    (c, q[c])
}
