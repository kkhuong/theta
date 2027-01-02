//! What a decision of the walker learns from its children, by every rule (`kernel.rs: CfrVariant::step`) and for any number of players: its regrets, its
//! strategy sums and, for the rules that predict, what they remember between rounds. Where the two games differ, `Stored` says it: whose hands do not learn.

use super::{played_value, Buf, Decision, DownRows, PackedRows};
use crate::kernel::Step;
use crate::solver::fast::regret_match_into;
use crate::solver::Discount;

/// What a rule that predicts remembers of a decision between rounds.
pub(crate) struct Memory<'a> {
    /// The regrets of the last round, by action and hand: this round's prediction.
    pub prediction: &'a mut [f32],
    /// For the rules that weigh the prediction (APCFR+), by hand: the sum of the squares of how far a round was from its prediction, then that of how far the
    /// regrets moved. The first round counts, against a prediction of 0.
    pub misses_and_moves: Option<&'a mut [f32]>,
}

/// The strategy of a rule that predicts: the match of the regrets it expects after this round, its regrets (times `step.hat`) and, on top, the
/// prediction, as it weighs it. `misses_and_moves`: as in `Memory`, for the rules that weigh it by hand (none yet: as little as they ever do).
pub(crate) fn match_expected(
    regrets: &[f32],
    (prediction, misses_and_moves): (&[f32], Option<&[f32]>),
    step: &Step,
    hands: usize,
    strategy: &mut [f32],
) {
    let mut expected = Buf::new(regrets.len());
    match step.adaptive {
        None => {
            for ((expected, &regret), &predicted) in
                expected.iter_mut().zip(regrets).zip(prediction)
            {
                *expected = regret * step.hat + predicted * step.pred;
            }
        }
        Some(most) => {
            let mut weights = Buf::new(hands);
            match misses_and_moves.map(|sums| sums.split_at(hands)) {
                Some((misses, moves)) => {
                    for ((weight, &missed), &moved) in weights.iter_mut().zip(misses).zip(moves) {
                        let distrust = if moved > 0.0 {
                            (missed / moved).sqrt().min(most)
                        } else {
                            most
                        };
                        *weight = 1.0 / (1.0 + distrust);
                    }
                }
                None => weights.fill(1.0 / (1.0 + most)),
            }
            for ((expected, regrets), prediction) in expected
                .chunks_exact_mut(hands)
                .zip(regrets.chunks_exact(hands))
                .zip(prediction.chunks_exact(hands))
            {
                for (((expected, &regret), &predicted), &weight) in expected
                    .iter_mut()
                    .zip(regrets)
                    .zip(prediction)
                    .zip(&weights[..])
                {
                    *expected = regret * step.hat + predicted * weight;
                }
            }
        }
    }
    regret_match_into(&expected, hands, strategy);
}

/// The actions of a decision that a round leaves out, a bit each. (From the 65th on none ever is.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Skipped(u64);

impl Skipped {
    pub fn of(actions: impl Iterator<Item = bool>) -> Skipped {
        let bit = |(action, skipped): (usize, bool)| u64::from(skipped) << action;
        Skipped(
            actions
                .take(64)
                .enumerate()
                .map(bit)
                .fold(0, |all, bit| all | bit),
        )
    }
    #[inline(always)]
    pub fn has(self, action: usize) -> bool {
        action < 64 && self.0 >> action & 1 == 1
    }
    pub fn count(self) -> usize {
        self.0.count_ones() as usize
    }
}

/// What a pruning iteration does not learn from at a decision.
#[derive(Clone, Copy)]
pub(crate) struct Pruned<'a> {
    pub skipped_actions: Skipped,
    /// The hands of unknown value (NaN in the decision's values).
    pub unknown_hands: Option<&'a [bool]>,
    /// The entries (action x hands + hand, ascending) whose value from below is unknown.
    pub unknown_entries: &'a [usize],
}

/// What a pruning iteration does not know at a decision: the hands that play a skipped action (or one whose value from below is unknown), and the entries
/// (as in `Pruned`) of unknown value that their hands do not play. The unknown values, NaNs in `action_values`, become 0.
///
/// Pruning ignores hands of ours that do not reach the decision: such a hand would play a skipped action here, so its value is not known this iteration.
/// It goes up as a NaN and stops at the decision where the hand turns away (it plays that action with probability 0): the regret that would learn from it
/// stays as it is, like a skipped action's. Until 2026-12-23 the hand got the mean value of the walked actions instead, and nine iterations in ten the
/// decision above learned from that made-up number: solves with pruning stalled (results/reference_fuzz_2026-12-23: 0.8 % of the pot with dcfr).
pub(crate) fn unknown_values(
    strategy: &[f32],
    skipped: Skipped,
    action_values: &mut [f32],
    hands: usize,
) -> (Option<Vec<bool>>, Vec<usize>) {
    let (mut unknown_hands, mut unknown_entries) = (vec![false; hands], vec![]);
    for action in 0..action_values.len() / hands {
        let skipped = skipped.has(action);
        for (hand, unknown) in unknown_hands.iter_mut().enumerate() {
            let entry = action * hands + hand;
            if skipped {
                *unknown |= strategy[entry] > 0.0;
            } else if action_values[entry].is_nan() {
                action_values[entry] = 0.0;
                if strategy[entry] > 0.0 {
                    *unknown = true;
                } else {
                    unknown_entries.push(entry);
                }
            }
        }
    }
    let any = unknown_hands.contains(&true);
    (any.then_some(unknown_hands), unknown_entries)
}

/// DCFR, which most solves run: a decision's value by hand, `hand_values`, from its actions' (`action_values`, a row of hands each), then its update. A
/// decision that does not learn keeps the regret match it had.
pub(crate) fn learn<D: Decision>(
    decision: &mut D,
    discount: Discount,
    (strategy, unpacked, reach): DownRows<'_>,
    action_values: &[f32],
    hand_values: &mut [f32],
) {
    played_value(action_values, strategy, hand_values);
    if !decision.learns() {
        return;
    }
    let stored = decision.stored();
    let held = stored.not_learning;
    let regrets: &mut [f32] = match unpacked {
        Some(regrets) => regrets,
        None => stored.regrets,
    };
    learn_regrets(regrets, held, discount, action_values, hand_values);
    if let Some(packed) = stored.packed {
        packed.store_regrets(regrets, hand_values.len());
        learn_packed_sums(packed, action_values.len(), held, discount.strat, reach);
    } else {
        learn_sums(stored.sums, held, discount.strat, reach);
    }
}

/// The update of a decision by any rule, from its actions' values and its own. `unpacked`: its regrets, if the walk has decoded packed ones.
/// `keeps_sums`: whether the solve keeps strategy sums.
pub(crate) fn update<D: Decision>(
    decision: &mut D,
    (step, keeps_sums): (&Step, bool),
    (unpacked, reach): (Option<&mut [f32]>, &[f32]),
    action_values: &[f32],
    hand_values: &[f32],
    memory: Option<Memory<'_>>,
    pruned: Option<Pruned<'_>>,
) {
    let hands = hand_values.len();
    let stored = decision.stored();
    let mut decoded = None;
    let regrets: &mut [f32] = match (unpacked, &stored.packed) {
        (Some(regrets), _) => regrets,
        (None, Some(packed)) => {
            let regrets = decoded.insert(Buf::new(action_values.len()));
            packed.load_regrets(regrets);
            regrets
        }
        (None, None) => stored.regrets,
    };
    // Hands that learn nothing here: locked or frozen ones, and those of unknown value.
    let both: Vec<bool>;
    let held = match (
        stored.not_learning,
        pruned.and_then(|pruned| pruned.unknown_hands),
    ) {
        (Some(fixed), Some(unknown)) => {
            both = fixed
                .iter()
                .zip(unknown)
                .map(|(&fixed, &unknown)| fixed || unknown)
                .collect();
            Some(&both[..])
        }
        (fixed, unknown) => fixed.or(unknown),
    };
    let unknown_entries = pruned.map_or(&[][..], |pruned| pruned.unknown_entries);
    let kept: Vec<f32> = unknown_entries
        .iter()
        .map(|&entry| regrets[entry])
        .collect();
    // (A row's entries that a pruning iteration knows nothing about: what is remembered of them stays too.)
    let known = |action: usize, hand: usize| {
        pruned.is_none()
            || !hand_values[hand].is_nan()
                && unknown_entries
                    .binary_search(&(action * hands + hand))
                    .is_err()
    };
    let (mut predictions, mut misses_and_moves) = match memory {
        Some(memory) => (Some(memory.prediction), memory.misses_and_moves),
        None => (None, None),
    };
    for (action, (regrets, values)) in regrets
        .chunks_exact_mut(hands)
        .zip(action_values.chunks_exact(hands))
        .enumerate()
    {
        if pruned.is_some_and(|pruned| pruned.skipped_actions.has(action)) {
            continue;
        }
        let before = misses_and_moves.is_some().then(|| Buf::copy_of(regrets));
        learn_row(regrets, held, step, values, hand_values);
        let Some(predictions) = predictions.as_deref_mut() else {
            continue;
        };
        let predictions = &mut predictions[action * hands..(action + 1) * hands];
        if let (Some(sums), Some(before)) = (misses_and_moves.as_deref_mut(), before.as_deref()) {
            let (misses, moves) = sums.split_at_mut(hands);
            for hand in (0..hands).filter(|&hand| known(action, hand)) {
                let miss = (values[hand] - hand_values[hand]) - predictions[hand];
                let moved = regrets[hand] - before[hand];
                misses[hand] += miss * miss;
                moves[hand] += moved * moved;
            }
        }
        for (hand, ((prediction, &after), &value)) in predictions
            .iter_mut()
            .zip(values)
            .zip(hand_values)
            .enumerate()
        {
            if known(action, hand) {
                *prediction = after - value;
            }
        }
        for (prediction, _) in predictions
            .iter_mut()
            .zip(stored.frozen.unwrap_or(&[]))
            .filter(|(_, &frozen)| frozen)
        {
            *prediction = 0.0;
        }
    }
    for (&entry, &regret) in unknown_entries.iter().zip(&kept) {
        regrets[entry] = regret;
    }
    // A hand of unknown value does not reach the decision: it adds nothing to its sums, which are discounted as every hand's are.
    if let Some(packed) = stored.packed {
        packed.store_regrets(regrets, hands);
        if keeps_sums {
            learn_packed_sums(
                packed,
                action_values.len(),
                stored.not_learning,
                step.strat,
                reach,
            );
        }
    } else if keeps_sums && !stored.sums.is_empty() {
        learn_sums(stored.sums, stored.not_learning, step.strat, reach);
    }
}

/// What a round keeps of a regret.
#[inline(always)]
fn discounted(regret: f32, positive: f32, negative: f32) -> f32 {
    regret * if regret > 0.0 { positive } else { negative }
}

/// DCFR's update of a decision's regrets from its actions' values and its own; the hands `held` learn nothing.
pub(crate) fn learn_regrets(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    discount: Discount,
    action_values: &[f32],
    hand_values: &[f32],
) {
    let hands = hand_values.len();
    let Discount { pos, neg, .. } = discount;
    for (regrets, values) in regrets
        .chunks_exact_mut(hands)
        .zip(action_values.chunks_exact(hands))
    {
        each_hand(
            regrets,
            held,
            values,
            hand_values,
            |regret, after, value| discounted(regret, pos, neg) + (after - value),
        );
    }
}

/// An action's regrets by any rule.
fn learn_row(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    step: &Step,
    values: &[f32],
    hand_values: &[f32],
) {
    let &Step {
        pos,
        neg,
        clip,
        inst,
        ..
    } = step;
    let kept = |regret: f32| discounted(regret, pos, neg);
    // (Not `max`: it would make a 0 of a NaN, and a broken payoff would hide.)
    let floor = |regret: f32| if regret < 0.0 { 0.0 } else { regret };
    match (clip, inst == 1.0) {
        (true, true) => each_hand(
            regrets,
            held,
            values,
            hand_values,
            |regret, after, value| floor(kept(regret) + (after - value)),
        ),
        (false, true) => each_hand(
            regrets,
            held,
            values,
            hand_values,
            |regret, after, value| kept(regret) + (after - value),
        ),
        (true, false) => each_hand(
            regrets,
            held,
            values,
            hand_values,
            |regret, after, value| floor(kept(regret) + inst * (after - value)),
        ),
        (false, false) => each_hand(
            regrets,
            held,
            values,
            hand_values,
            |regret, after, value| kept(regret) + inst * (after - value),
        ),
    }
}

/// An action's regrets of every hand that is not `held`: `learned(regret, after, value)`, with `after` the action's value and `value` the decision's.
#[inline(always)]
fn each_hand(
    regrets: &mut [f32],
    held: Option<&[bool]>,
    values: &[f32],
    hand_values: &[f32],
    learned: impl Fn(f32, f32, f32) -> f32,
) {
    let hands = regrets.iter_mut().zip(values).zip(hand_values);
    match held {
        None => {
            hands.for_each(|((regret, &after), &value)| *regret = learned(*regret, after, value))
        }
        Some(held) => {
            for (((regret, &after), &value), &held) in hands.zip(held) {
                if !held {
                    *regret = learned(*regret, after, value);
                }
            }
        }
    }
}

/// The update of a decision's strategy sums: what is there times `factor`, and the player's own reach after each action.
pub(crate) fn learn_sums(sums: &mut [f32], held: Option<&[bool]>, factor: f32, reach: &[f32]) {
    let add = |sums: &mut [f32]| {
        for (sum, &reach) in sums.iter_mut().zip(reach) {
            *sum = *sum * factor + reach;
        }
    };
    let Some(held) = held else { return add(sums) };
    let before = Buf::copy_of(sums);
    add(sums);
    for (sums, before) in sums
        .chunks_exact_mut(held.len())
        .zip(before.chunks_exact(held.len()))
    {
        for ((sum, &before), _) in sums
            .iter_mut()
            .zip(before)
            .zip(held)
            .filter(|(_, &held)| held)
        {
            *sum = before;
        }
    }
}

fn learn_packed_sums<P: PackedRows>(
    packed: &mut P,
    entries: usize,
    held: Option<&[bool]>,
    factor: f32,
    reach: &[f32],
) {
    let mut sums = Buf::new(entries);
    packed.load_sums(&mut sums);
    learn_sums(&mut sums, held, factor, reach);
    packed.store_sums(&sums);
}
