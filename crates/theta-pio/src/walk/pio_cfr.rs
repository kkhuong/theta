use super::*;

/// `0.075` at `0x140359220`, `0.35` at `0x140359240`, `0.15` at `0x140359244`.
pub(crate) const PIO_CFR_ALT: f32 = f32::from_bits(0x3d99999a);

pub(crate) const PIO_CFR_CAP_HI: f32 = f32::from_bits(0x3eb33333);

pub(crate) const PIO_CFR_CAP_LO: f32 = f32::from_bits(0x3e19999a);

/// `0x140360014` is `65520`. `0x14014a630` stores `trunc(x * 65520)` in a
/// u16. `0x14014a640` expands it with `0x140360018`.
pub(crate) const PIO_CFR_PACK: f32 = f32::from_bits(0x477f_f000);

pub(crate) const PIO_CFR_UNPACK: f32 = f32::from_bits(0x3780_0801);

/// One stored `pio_cfr` hand after `small_strats on`. The first `n - 1`
/// actions round through the u16 pack. The last action is `max(0, 1 - sum)`
/// of those expanded values, the same residual `0x140134080` writes.
pub(crate) fn quantize_pio_cfr_small(row: &mut [f32]) {
    pack_hand(row, pio_cfr_u16);
}

/// A probability through the u16 pack and back.
fn pio_cfr_u16(x: f32) -> f32 {
    let bits = if x.is_finite() { ((x * PIO_CFR_PACK).trunc() as i32) as u16 } else { 0 };
    f32::from(bits) * PIO_CFR_UNPACK
}

/// Every row of `pio_cfr_regret_share` (`0x140134660`). `rows` is `count`
/// packed regret rows of `width` floats. `vdivss` at `0x140134d8b` stores
/// `source[row * width + lane] / sum[lane]` when `vcomiss` at `0x140134da6`
/// finds the sum ordered and unequal to 0. A sum of +0, −0, or NaN stores
/// `1/count` (`vdivss` at `0x140134d61`) on every row.
pub fn pio_cfr_regret_matrix(rows: &[f32], count: usize, width: usize) -> Vec<f32> {
    let uniform = 1.0 / count as f32;
    let mut sum = vec![0.0f32; width];
    for action in 0..count {
        let row = &rows[action * width..(action + 1) * width];
        for (lane, &x) in row.iter().enumerate() {
            sum[lane] += x;
        }
    }
    let mut out = vec![0.0f32; count * width];
    for action in 0..count {
        for lane in 0..width {
            let s = sum[lane];
            out[action * width + lane] = if s != 0.0 && !s.is_nan() {
                rows[action * width + lane] / s
            } else {
                uniform
            };
        }
    }
    out
}

/// Action 0 of `pio_cfr_regret_matrix`.
pub fn pio_cfr_regret_share(rows: &[f32], count: usize, width: usize) -> Vec<f32> {
    pio_cfr_regret_matrix(rows, count, width)[..width].to_vec()
}

/// Lane count from `0x1400b75c0` after `pio_cfr_regret_matrix`.
///
/// Rows 0 and 1 are the share. An empty lane's regrets are 0, so a zero
/// block stores `1/count` and every lane below the width counts. A lane
/// drops only when both shares are `+0`. Street 5 is not this count: the
/// row past the width is not a stored lane.
pub fn pio_cfr_diff_lane_count(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let (regrets, width) = rows_by_lane(a, hands, &a.regrets)?;
    Some(lanes_in_play(&pio_cfr_regret_matrix(&regrets, a.actions.len(), width), width))
}

pub(crate) fn pio_cfr_loaded_rows(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<Vec<f32>> {
    Some(pio_cfr_regret_matrix(&rows_to_print(a, hands, &a.regrets)?, a.actions.len(), NUM_COMBOS))
}

/// Root `show_strategy_pp` after `pio_cfr_regret_share`.
///
/// A zero regret block stores `1/count` on action 0 of every lane, so a
/// lane at or above 245 takes `ja`. Street 5 is not this share.
pub fn pio_cfr_strategy_pp(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<StrategyPpStop> {
    strategy_pp_stop(&pio_cfr_loaded_rows(a, hands)?, a.actions.len())
}

/// `0x140131f70`, the bit-15 tail of `set_strategy`.
///
/// The winner is the strict running maximum. Its index stays 0 when later
/// rows are equal, smaller, or unordered. The numerator is regret
/// `winner` at this hand, replaced by `1` when that lane is `<= 0`. A max
/// of 0 or a NaN is the scale. Otherwise the scale is the numerator
/// divided by the winning source. Every regret row becomes `source * scale`.
/// Strategy rows `0 .. n-2` stay the unscaled source. The last action is
/// `1 - sum` with no floor. `small` packs those fronts through
/// `0x14014a630` and floors the remainder at 0. Fewer than two actions
/// stores nothing.
pub fn pio_cfr_set_strategy_hand(
    regrets: &mut [f32],
    strat: &mut [f32],
    n: usize,
    h: usize,
    source: &[f32],
    small: bool,
) {
    let n_act = source.len();
    if n_act < 2 || n == 0 || h >= n {
        return;
    }
    if regrets.len() != n_act * n || strat.len() != n_act * n {
        return;
    }
    let mut winner = 0usize;
    let mut max = sse_maxss(0.0, source[0]);
    for (i, &p) in source.iter().enumerate().skip(1) {
        if p > max {
            winner = i;
        }
        max = sse_maxss(max, p);
    }
    let old = regrets[winner * n + h];
    let num = if old <= 0.0 { 1.0 } else { old };
    let scale = if max == 0.0 || max.is_nan() {
        max
    } else {
        num / source[winner]
    };
    for k in 0..n_act {
        regrets[k * n + h] = source[k] * scale;
    }
    if small {
        let mut row = source.to_vec();
        quantize_pio_cfr_small(&mut row);
        for k in 0..n_act {
            strat[k * n + h] = row[k];
        }
        return;
    }
    let front = n_act - 1;
    let mut sum = 0.0f32;
    for k in 0..front {
        strat[k * n + h] = source[k];
        sum += source[k];
    }
    strat[front * n + h] = 1.0 - sum;
}

/// `set_equal_strats` on a built `pio_cfr` tree.
///
/// `0x140133fa0` returns `payload + n * width`, so the stored strategy is
/// rows `n .. 2n - 2` and the regret rows are `0 .. n - 1`. The fill at
/// `0x140141370` writes `1/n` into `count` rows of that source. Each regret
/// row becomes action 0's old lane when that lane is `> 0`, and `1`
/// otherwise. A lock copies the snapshot from `0x14013ed70` back in
/// `0x14013f8a0` (bit 0 is tested before bit 7), so regrets and strategy
/// stay, including when a mask is also set. A combo mask with bit 0 clear
/// keeps that rewrite where the byte is 0 and restores the snapshot where
/// the byte is nonzero (`cmpb $0` at `0x140140b40`, and the same blend on
/// the strategy rows). A river writes the same rows when
/// `river_equal_uses_mask` is false. Street 0 is not this store. A river
/// mask writes the `0x140014aa0` blend: a zero counter puts `1/(n-1)` on
/// source rows `0 .. n-2` and `+0` on the last, and a nonzero counter puts
/// `1/n` on every source row. The winner stays 0. A zero counter writes
/// the numerator into regret rows `0 .. n-2` and `0` into the last. A
/// nonzero counter writes the numerator into every regret row. The mask
/// byte is read at the strength position, including a combo index past
/// 1080. `small` is bit `0x2000`: the set arm packs rows `0 .. n-2` of
/// that unscaled source through `0x14014a630`. The played row is the
/// expansion, and the last action is `max(0, 1 - sum)`.
pub fn pio_cfr_set_equal_tree(
    node: &mut Node,
    pio: &PioNodes,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    each_decision(node, pio, &mut |a, slot| pio_cfr_equal_action(a, slot, hands, small));
}

/// The regrets go with the strategy: each action that is played has the hand's first regret, or 1 where that is not above 0, and a last action that
/// is not played has 0.
pub(crate) fn pio_cfr_equal_action(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let (n_act, n) = (a.actions.len(), hands[a.player].len());
    if a.regrets.len() != n_act * n {
        return;
    }
    play_equally(a, a_pio, hands, small.then_some(pio_cfr_u16), |a, h, last| {
        let first = a.regrets[h];
        let regret = if first > 0.0 { first } else { 1.0 };
        for k in 0..n_act {
            a.regrets[k * n + h] = if last || k + 1 < n_act { regret } else { 0.0 };
        }
    });
}

/// Build fill for an unlocked all-zero `pio_cfr` row. `0x140029d90` loads
/// the row, then `0x140141050` stores it. A locked row stays zero.
pub(crate) fn pio_cfr_init(
    node: &mut Node,
    pio: &PioNodes,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    each_decision(node, pio, &mut |a, slot| {
        if a.strat_sum.iter().all(|&s| s == 0.0) {
            pio_cfr_equal_action(a, slot, hands, small);
        }
    });
}

/// Width lanes that take `vrcpps` at `0x1400a3afb` and `0x1400a3d47`.
///
/// `shrl $3` covers lanes `0 .. width & !7`. A remainder above 3 takes
/// the same step on the next multiple of 4 (`0x1400a3d47`). Width 1326
/// leaves 1324 and 1325 on `vdivss`. Width 1081 leaves 1080.
pub(crate) fn pio_cfr_newton_lane(width: usize, lane: usize) -> bool {
    let aligned8 = width & !7;
    if lane < aligned8 {
        return true;
    }
    let rem = width.saturating_sub(aligned8);
    if rem <= 3 {
        return false;
    }
    lane < aligned8 + (rem & !3)
}

/// One hand of the `pio_cfr` regret step. `action_values` and `node_value`
/// are f32. For `t < 75` the delta is clamped to `factor * pot * mass`,
/// with `factor` 0.35 when `t >= 25` and 0.15 otherwise. Regret is
/// `max(old + delta, 0)`. The side weight is `max(regret + 0.075 * delta, 0)`.
/// A zero sum stores `1/n` on the first `n - 1` actions. `newton` is the
/// vector lane: `r = vrcpps(sum)`, then `weight * (r + r - r * (sum * r))`.
/// The scalar tail divides each of those weights with `vdivss`. A NaN sum
/// takes `1/n` only on that tail (`vcomiss` / `je`). The last action is
/// `1 - sum` of the fronts on both tails.
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
// Pio's compare as read, in the same form as `pack_prob`.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn pio_cfr_hand(
    old: &[f32],
    action_values: &[f32],
    node_value: f32,
    t: u32,
    pot: f32,
    mass: f32,
    newton: bool,
    regrets: &mut [f32],
    strat: &mut [f32],
) {
    let n = old.len();
    let tf = t as f32;
    let cap = if tf < 75.0 {
        let factor = if tf >= 25.0 {
            PIO_CFR_CAP_HI
        } else {
            PIO_CFR_CAP_LO
        };
        Some(factor * pot * mass)
    } else {
        None
    };
    let mut sum = 0.0f32;
    for i in 0..n {
        let raw = action_values[i] - node_value;
        let delta = match cap {
            Some(c) => raw.min(c).max(-c),
            None => raw,
        };
        let regret = (old[i] + delta).max(0.0);
        let alt = (regret + PIO_CFR_ALT * delta).max(0.0);
        regrets[i] = regret;
        strat[i] = alt;
        sum += alt;
    }
    if n == 0 {
        return;
    }
    let uniform = 1.0 / n as f32;
    // Both tails write the first `n - 1` planes. The last action is the
    // residual `played_rows` reads back.
    let front = n - 1;
    if newton {
        if sum == 0.0 {
            for s in strat.iter_mut().take(front) {
                *s = uniform;
            }
        } else {
            let r = rcp_raw(sum);
            let inv = (r + r) - r * (sum * r);
            for s in strat.iter_mut().take(front) {
                *s *= inv;
            }
        }
    } else if !(sum > 0.0) {
        for s in strat.iter_mut().take(front) {
            *s = uniform;
        }
    } else {
        let inv = 1.0 / sum;
        for s in strat.iter_mut().take(front) {
            *s *= inv;
        }
    }
    let acc: f32 = strat.iter().take(front).sum();
    strat[front] = 1.0 - acc;
}

/// `pio_cfr` walk. Acting children share both reaches. A non-acting node
/// multiplies the opponent reach by the played strategy and sums the child
/// values. One action is a pass-through. A locked node is played and not updated (the reading of Pio
/// this was ported from updated it, so a nodelock drifted to the unlocked answer: audit 2026-12-22), and so
/// is a hand under a combo lock (`ActionNode::frozen`), beside hands that learn.
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pio_cfr_walk(
    g: &Tables,
    node: &mut Node,
    dead: &DeadActions,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: u32,
    rake: Rake,
    par: bool,
    small: bool,
    iso: bool,
) -> Vec<f64> {
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        return vec![0.0; g.hands[trav].len()];
    }
    match node {
        Node::Fold {
            folder,
            pot,
            invested,
            ..
        } => {
            let paid = rake.taken(*pot, *invested);
            let u = if *folder == trav {
                -invested[trav]
            } else {
                *pot + invested[1 - trav] - paid
            };
            fold_values(g, trav, reach_o, u)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => showdown_values(
            g,
            table,
            trav,
            reach_o,
            *pot - rake.taken(*pot, *invested),
            invested[trav],
        ),
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            let n = g.hands[trav].len();
            let child_par = par && ch.board.len() == 3;
            let one = |(child, &c): (&mut Node, &Card)| {
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                let mut v = pio_cfr_walk(
                    g, child, dead, trav, &rt, &ro, t, rake, child_par, small, iso,
                );
                for &h in &g.card_hands[trav][c as usize] {
                    v[h as usize] = 0.0;
                }
                v
            };
            let sum = if par {
                ch.children_mut()
                    .par_iter_mut()
                    .zip(cards.par_iter())
                    .map(one)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .fold(vec![0.0; n], add)
            } else {
                ch.children_mut()
                    .iter_mut()
                    .zip(cards.iter())
                    .map(one)
                    .fold(vec![0.0; n], add)
            };
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let n_act = a.actions.len();
            if n_act <= 1 {
                if n_act == 0 {
                    return vec![0.0; g.hands[trav].len()];
                }
                return pio_cfr_walk(
                    g,
                    &mut a.children[0],
                    dead,
                    trav,
                    reach_t,
                    reach_o,
                    t,
                    rake,
                    par,
                    small,
                    iso,
                );
            }
            let p = a.player;
            let n = g.hands[p].len();
            let dmask = dead_mask(dead, a.id, n_act);
            let mut strat = played_rows(&a.strat_sum, n_act, n, small);
            if let Some(m) = dmask {
                mask_dead_rows(&mut strat, m, n);
            }
            if p == trav {
                let mut vals: Vec<Vec<f64>> = a
                    .children
                    .iter_mut()
                    .map(|child| {
                        pio_cfr_walk(
                            g, child, dead, trav, reach_t, reach_o, t, rake, par, small, iso,
                        )
                    })
                    .collect();
                let mut mass = fold_values(g, trav, reach_o, 1.0);
                // Every child is called with the same arg2. A fold writes
                // matchup(arg4) there. An opponent decision adds each visited
                // line's matchup back, and the played weights sum to 1, so
                // the buffer is that same matchup on a check node too. The
                // add is incentive[a] * matchup, in f32, before the regret
                // update.
                if let Some(inc) = a.incentives().filter(|v| v.len() == n_act) {
                    for (i, va) in vals.iter_mut().enumerate() {
                        let b = inc[i];
                        if b == 0.0 {
                            continue;
                        }
                        for h in 0..n {
                            let lane = (va[h] as f32) + b * (mass[h] as f32);
                            va[h] = f64::from(lane);
                        }
                    }
                }
                // Street 3 or 4, after the incentive add and before the regret
                // update. Each child-value row and the matchup become the
                // suit-class mean. A rainbow board has no table.
                average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut mass);
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                if a.locked {
                    return v;
                }
                if let Some(m) = dmask {
                    penalise_dead(&mut vals, m);
                }
                let pot = a.pot as f32;
                let width = hand_width(&a.board) as usize;
                let mut old = vec![0.0f32; n_act];
                let mut av = vec![0.0f32; n_act];
                let mut rr = vec![0.0f32; n_act];
                let mut ss = vec![0.0f32; n_act];
                let held = a.frozen().map(<[bool]>::to_vec);
                for h in 0..n {
                    if held.as_ref().is_some_and(|f| f[h]) {
                        continue;
                    }
                    for i in 0..n_act {
                        old[i] = a.regrets[i * n + h];
                        av[i] = vals[i][h] as f32;
                    }
                    let (c1, c2) = g.hands[p][h];
                    let newton = pio_cfr_newton_lane(width, combo_index(c1, c2));
                    pio_cfr_hand(
                        &old,
                        &av,
                        v[h] as f32,
                        t,
                        pot,
                        mass[h] as f32,
                        newton,
                        &mut rr,
                        &mut ss,
                    );
                    if small {
                        quantize_pio_cfr_small(&mut ss);
                    }
                    for i in 0..n_act {
                        a.regrets[i * n + h] = rr[i];
                        a.strat_sum[i * n + h] = ss[i];
                    }
                }
                if let Some(m) = dmask {
                    mask_dead_strategy(a, m, n);
                }
                v
            } else {
                let nt = g.hands[trav].len();
                a.children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                        pio_cfr_walk(g, child, dead, trav, reach_t, &r, t, rake, par, small, iso)
                    })
                    .fold(vec![0.0; nt], add)
            }
        }
    }
}
