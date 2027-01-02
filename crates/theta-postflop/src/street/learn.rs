//! What a decision of the walker learns from its children, by every rule (`kernel.rs: CfrVariant::step`) and for any number of players: its regrets, its
//! strategy sums and, for the rules that predict, what they remember between rounds. Where the two games differ, `Stored` says it: whose hands do not learn.

use super::{played_value, Buf, Decision, DownRows, PackedRows};
use crate::kernel::Step;
use crate::solver::Discount;

/// What a rule that predicts remembers of a decision between rounds.
pub(crate) struct Memory<'a> {
    /// The regrets of the last round, by action and hand: this round's prediction.
    pub prediction: &'a mut [f32],
    /// For the rules that weigh the prediction (APCFR+), by hand: the sum of the squares of how far a round was from its prediction, then that of how far the
    /// regrets moved. The first round counts, against a prediction of 0.
    pub moved: Option<&'a mut [f32]>,
}

/// What a pruning iteration does not learn from at a decision: the skipped actions, the hands of unknown value (NaN in the
/// node's values), and the entries (action x hands + hand, ascending) whose value from below is unknown.
#[derive(Clone, Copy)]
pub(crate) struct Pruned<'a> {
    pub skip: &'a [bool],
    pub unknown: Option<&'a [bool]>,
    pub held: &'a [usize],
}

/// DCFR, which most solves run: a decision's value into `out` from its actions' values `cfv`, then its update. A decision that does not learn keeps the
/// regret match it had.
pub(crate) fn learn<D: Decision>(
    a: &mut D,
    d: Discount,
    (strat, unpacked, reach): DownRows<'_>,
    cfv: &[f32],
    out: &mut [f32],
) {
    played_value(cfv, strat, out);
    if !a.learns() {
        return;
    }
    let to = a.stored();
    let held = to.held;
    let regrets: &mut [f32] = match unpacked {
        Some(b) => b,
        None => to.regrets,
    };
    learn_regrets(regrets, held, d, cfv, out);
    if let Some(pk) = to.packed {
        pk.store_regrets(regrets, out.len());
        learn_packed_sums(pk, cfv.len(), held, d.strat, reach);
    } else {
        learn_sums(to.sums, held, d.strat, reach);
    }
}

/// The update of a decision by any rule, from its actions' values `cfv` and its own, `out`. `unpacked`: its regrets, if the walk has decoded packed ones.
/// `sums`: whether the solve keeps strategy sums.
pub(crate) fn update<D: Decision>(
    a: &mut D,
    (step, sums): (&Step, bool),
    (unpacked, reach): (Option<&mut [f32]>, &[f32]),
    cfv: &[f32],
    out: &[f32],
    memory: Option<Memory<'_>>,
    pruned: Option<Pruned<'_>>,
) {
    let n = out.len();
    let to = a.stored();
    let mut decoded = None;
    let regrets: &mut [f32] = match (unpacked, &to.packed) {
        (Some(regrets), _) => regrets,
        (None, Some(packed)) => {
            let regrets = decoded.insert(Buf::new(cfv.len()));
            packed.load_regrets(regrets);
            regrets
        }
        (None, None) => to.regrets,
    };
    // Hands that learn nothing here: locked or frozen ones, and those of unknown value.
    let both: Vec<bool>;
    let held = match (to.held, pruned.and_then(|p| p.unknown)) {
        (Some(x), Some(y)) => {
            both = x.iter().zip(y).map(|(&x, &y)| x || y).collect();
            Some(&both[..])
        }
        (x, y) => x.or(y),
    };
    let waiting = pruned.map_or(&[][..], |p| p.held);
    let kept: Vec<f32> = waiting.iter().map(|&i| regrets[i]).collect();
    // (A row's entries that a pruning iteration knows nothing about: what is remembered of them stays too.)
    let known = |act: usize, h: usize| {
        pruned.is_none() || !out[h].is_nan() && waiting.binary_search(&(act * n + h)).is_err()
    };
    let (mut prediction, mut moved) = match memory {
        Some(m) => (Some(m.prediction), m.moved),
        None => (None, None),
    };
    for (act, (regrets, values)) in regrets
        .chunks_exact_mut(n)
        .zip(cfv.chunks_exact(n))
        .enumerate()
    {
        if pruned.is_some_and(|p| p.skip[act]) {
            continue;
        }
        let before = moved.is_some().then(|| Buf::copy_of(regrets));
        learn_row(regrets, held, step, values, out);
        let Some(prediction) = prediction.as_deref_mut() else {
            continue;
        };
        let prediction = &mut prediction[act * n..(act + 1) * n];
        if let (Some(moved), Some(before)) = (moved.as_deref_mut(), before.as_deref()) {
            let (missed, went) = moved.split_at_mut(n);
            for h in (0..n).filter(|&h| known(act, h)) {
                let miss = (values[h] - out[h]) - prediction[h];
                let way = regrets[h] - before[h];
                missed[h] += miss * miss;
                went[h] += way * way;
            }
        }
        for (h, ((m, &c), &v)) in prediction.iter_mut().zip(values).zip(out).enumerate() {
            if known(act, h) {
                *m = c - v;
            }
        }
        for (m, _) in prediction
            .iter_mut()
            .zip(to.still.unwrap_or(&[]))
            .filter(|(_, &still)| still)
        {
            *m = 0.0;
        }
    }
    for (&i, &r) in waiting.iter().zip(&kept) {
        regrets[i] = r;
    }
    // A hand of unknown value does not reach the decision: it adds nothing to its sums, which are discounted as every hand's are.
    if let Some(pk) = to.packed {
        pk.store_regrets(regrets, n);
        if sums {
            learn_packed_sums(pk, cfv.len(), to.held, step.strat, reach);
        }
    } else if sums && !to.sums.is_empty() {
        learn_sums(to.sums, to.held, step.strat, reach);
    }
}

/// DCFR's update of a decision's regrets from its actions' values `cfv` and its own `out`; the hands `held` learn nothing.
pub(crate) fn learn_regrets(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    d: Discount,
    cfv: &[f32],
    out: &[f32],
) {
    let n = out.len();
    for (regrets, values) in regrets.chunks_exact_mut(n).zip(cfv.chunks_exact(n)) {
        each_hand(regrets, held, values, out, |r, c, v| {
            r * if r > 0.0 { d.pos } else { d.neg } + (c - v)
        });
    }
}

/// An action's regrets by any rule.
fn learn_row(regrets: &mut [f32], held: Option<&[bool]>, step: &Step, values: &[f32], out: &[f32]) {
    let &Step {
        pos,
        neg,
        clip,
        inst,
        ..
    } = step;
    let kept = |r: f32| r * if r > 0.0 { pos } else { neg };
    // (Not `max`: it would make a 0 of a NaN, and a broken payoff would hide.)
    let floor = |r: f32| if r < 0.0 { 0.0 } else { r };
    match (clip, inst == 1.0) {
        (true, true) => each_hand(regrets, held, values, out, |r, c, v| {
            floor(kept(r) + (c - v))
        }),
        (false, true) => each_hand(regrets, held, values, out, |r, c, v| kept(r) + (c - v)),
        (true, false) => each_hand(regrets, held, values, out, |r, c, v| {
            floor(kept(r) + inst * (c - v))
        }),
        (false, false) => each_hand(regrets, held, values, out, |r, c, v| {
            kept(r) + inst * (c - v)
        }),
    }
}

/// `learned(regret, the action's value, the decision's)` of every hand that is not `held`.
#[inline(always)]
fn each_hand(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    values: &[f32],
    out: &[f32],
    learned: impl Fn(f32, f32, f32) -> f32,
) {
    let hands = regrets.iter_mut().zip(values).zip(out);
    match held {
        None => hands.for_each(|((r, &c), &v)| *r = learned(*r, c, v)),
        Some(held) => {
            for (((r, &c), &v), &held) in hands.zip(held) {
                if !held {
                    *r = learned(*r, c, v);
                }
            }
        }
    }
}

/// The update of a decision's strategy sums: what is there times `factor`, and the player's own reach after each action.
pub(crate) fn learn_sums(sums: &mut [f32], held: Option<&[bool]>, factor: f32, reach: &[f32]) {
    let add = |sums: &mut [f32]| {
        for (s, &r) in sums.iter_mut().zip(reach) {
            *s = *s * factor + r;
        }
    };
    let Some(held) = held else { return add(sums) };
    let old = Buf::copy_of(sums);
    add(sums);
    for (sums, old) in sums
        .chunks_exact_mut(held.len())
        .zip(old.chunks_exact(held.len()))
    {
        for ((s, &o), _) in sums.iter_mut().zip(old).zip(held).filter(|(_, &h)| h) {
            *s = o;
        }
    }
}

fn learn_packed_sums<P: PackedRows>(
    packed: &mut P,
    len: usize,
    held: Option<&[bool]>,
    factor: f32,
    reach: &[f32],
) {
    let mut sums = Buf::new(len);
    packed.load_sums(&mut sums);
    learn_sums(&mut sums, held, factor, reach);
    packed.store_sums(&sums);
}
