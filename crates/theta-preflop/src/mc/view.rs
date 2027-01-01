//! What HRC's range view reads off a Monte Carlo decision besides its
//! strategy: the EV of each action (`NodeStrategyStore.m1982_b`, shown and
//! exported through `McActionRange`).

use super::{Decision, StoreKind};
use crate::betting::Compat;
use crate::hands::class_weight;

/// How often a hand takes an action where nobody knows: the hand learnt nothing at the decision that it has played ([`Decision::shown`]).
/// JSON has a null for it.
pub const NOT_SOLVED: f64 = f64::NAN;

/// `frequency` as a sum over hands takes it: a hand that is not solved ([`NOT_SOLVED`]) has no part in it.
pub fn or_nothing(frequency: f64) -> f64 {
    if frequency.is_nan() { 0.0 } else { frequency }
}

/// The mean of `frequencies` over the hands that are solved, each with its `weight`; [`NOT_SOLVED`] where none is.
pub fn mean_of_the_solved(frequencies: &[f64], weight: impl Fn(usize) -> f64) -> f64 {
    let solved = || frequencies.iter().enumerate().filter(|(_, f)| !f.is_nan());
    let all: f64 = solved().map(|(h, _)| weight(h)).sum();
    if all > 0.0 { solved().map(|(h, f)| f * weight(h)).sum::<f64>() / all } else { NOT_SOLVED }
}

/// 1 for each hand without a strategy among the rows [`Decision::shown`] gives, 0 for the others.
pub fn without_strategy(shown: &[Vec<f64>]) -> Vec<f64> {
    shown.iter().map(|row| f64::from(row[0].is_nan())).collect()
}

/// The share of `missing` (1 or 0 each) in a range with these weights; 0 where nothing of the range gets here.
pub fn share_of(missing: &[f64], weight: impl Fn(usize) -> f64) -> f64 {
    or_nothing(mean_of_the_solved(missing, weight))
}

/// [`share_of`] by hand class, in the range `range`.
pub fn share_of_classes(missing: &[f64], range: &[f64]) -> f64 {
    share_of(missing, |c| range[c] * class_weight(c) as f64)
}

/// Whether a bucket ever played what it learnt, from the numbers a store of this kind has for it (`at`, counted as in the store's
/// array). An update adds the strategy played to the bucket's sums. The first time that is every action equally often, and as long as
/// nothing else was played the sums are equal to the last bit: a hand dealt once would show as an exact even mix. (Where folding is never played
/// beside a check, that is the others equally often.) No count of a hand's deals is kept, so "a handful" cannot be asked.
///
/// A store without those sums (after the flop of a whole hand) answers from its regrets: all of them 0 is a bucket that never
/// learned which action is better.
fn has_played(kind: StoreKind, actions: usize, bucket: usize, at: impl Fn(usize) -> f64) -> bool {
    let regrets = kind.header(actions) + kind.row(actions) * bucket;
    let from = if kind.bucket_sums() { regrets + actions + usize::from(kind.weight()) } else { regrets };
    let numbers: Vec<f64> = (from..from + actions).map(at).collect();
    if !kind.bucket_sums() {
        return numbers.iter().any(|&regret| regret != 0.0);
    }
    let even = |sums: &[f64]| sums.windows(2).all(|pair| pair[0] == pair[1]);
    !even(&numbers) && !(actions > 2 && numbers[0] == 0.0 && even(&numbers[1..]))
}

/// [`has_played`] for the saved values of a node; a layout this port does not know counts as if it had.
pub fn saved_has_played(kind: u32, actions: usize, values: &[f64], bucket: usize) -> bool {
    StoreKind::from_code(kind).is_none_or(|k| has_played(k, actions, bucket, |i| values.get(k.prefix(actions) + i).copied().unwrap_or(0.0)))
}

impl Decision {
    /// Whether the decision has a strategy for the bucket: it has played what it learnt here, or nodelocks say all it does.
    pub fn solved(&self, bucket: usize) -> bool {
        self.decided_by_locks(bucket) || has_played(self.store.kind, self.store.actions, bucket, |i| self.store.data[i].get())
    }

    /// Whether a rare decision counts as solved: enough updates came by, or nodelocks say all it does ([`crate::rare::LineReach::mark`]).
    pub fn visited_enough(&self) -> bool {
        self.visits() >= crate::rare::SOLVED_VISITS || self.is_locked() && (0..self.buckets()).all(|b| self.decided_by_locks(b))
    }

    /// Whether nodelocks leave a bucket nothing to choose.
    fn decided_by_locks(&self, bucket: usize) -> bool {
        // (All actions but one locked: the last takes what they leave.)
        let (locked, _, _) = self.locked_at(bucket);
        locked.iter().filter(|&&l| l).count() + 1 >= self.children.len() || self.holds(bucket)
    }

    /// The strategy of a bucket as every answer, grid and export has it: [`Self::average`], and [`NOT_SOLVED`] for every
    /// action where the bucket has none ([`Self::solved`]). HRC mode shows what HRC does: every action equally often.
    pub fn shown(&self, bucket: usize, compat: Compat) -> Vec<f64> {
        if compat.is_hrc() || self.solved(bucket) { self.average(bucket) } else { vec![NOT_SOLVED; self.children.len()] }
    }

    /// [`Self::node_average`] as it is shown: [`NOT_SOLVED`] at a decision no deal has reached.
    pub fn node_shown(&self, compat: Compat) -> Option<Vec<f64>> {
        let average = self.node_average()?;
        let reached = (1..=self.store.actions).any(|i| self.store.data[i].get() != 0.0);
        Some(if compat.is_hrc() || reached { average } else { vec![NOT_SOLVED; self.children.len()] })
    }

    /// What the player could still gain here with the hands of `range` by taking each one's best action, per hand that gets here, in the
    /// engine's unit: by the EVs the decision learnt ([`Self::action_values`]) against the strategy it shows. None where it keeps no EVs,
    /// no hand has one, or nodelocks choose.
    pub fn gain(&self, range: &[f64]) -> Option<f64> {
        if self.is_locked() || !self.store.kind.weight() {
            return None;
        }
        let gains: Vec<f64> = (0..self.buckets()).map(|bucket| {
            let values = self.action_values(bucket).unwrap_or_default();
            let played: f64 = self.average(bucket).iter().zip(&values).map(|(share, value)| share * value).sum();
            values.iter().cloned().fold(f64::NAN, f64::max) - played
        }).collect();
        Some(mean_of_the_solved(&gains, |c| range[c] * class_weight(c) as f64)).filter(|gain| gain.is_finite())
    }

    /// The EV of each action for a bucket, relative to the first action
    /// (`NodeStrategyStoreBase.m1982_b`, `ChunkedStoreBase.m1982_b`): the
    /// bucket's regret for the action minus its regret for the first one,
    /// over the sum of the weights the bucket was updated with. All NaN for
    /// a bucket without a strategy ([`Self::solved`]): what one deal brought is no EV.
    ///
    /// `None` for a node whose store keeps no weights (types 25 and 27);
    /// HRC's range view fails on those.
    pub fn action_values(&self, bucket: usize) -> Option<Vec<f64>> {
        let store = &self.store;
        if !store.kind.weight() {
            return None;
        }
        let n = store.actions;
        let base = store.regrets(bucket);
        // What the warm-up rounds added was at other flop values.
        let warm = self.warm_values.get(bucket * (n + 1)..(bucket + 1) * (n + 1));
        let at = |a: usize| store.data[base + a].get() - warm.map_or(0.0, |w| w[a]);
        let weight = at(n);
        // Not `weight > 0`: HRC tests `<= 0`, so a NaN weight gives NaNs by division.
        if weight <= 0.0 || !self.solved(bucket) {
            return Some(vec![f64::NAN; n]);
        }
        let first = at(0);
        Some((0..n).map(|a| (at(a) - first) / weight).collect())
    }
}
