//! Street-0 kernels from `step_done_1`.
//!
//! `build_preflop_tree` stores the cloned tree and fills the decision rows.
//! `go` runs this walk when none of the checked iteration counts is a
//! positive multiple of 25. Lanes `169..1325` of each strategy slot are a
//! model: those lanes are not written by an instruction read here, and a
//! later pass does not replay stack bytes a child return left in them.
//! Lanes `0..167` of `fold_class_mean` are the unfused `vrcpps` step.
//! Lane 168 is `vdivss`.

use theta_postflop::cards::{combo_cards, NUM_COMBOS};

use crate::preflop::pio_class;

pub const CLASSES: usize = 169;

/// `0x1400038c0`. `2` is equal shorts. `0` is IP below OOP. `1` is OOP below IP.
pub fn compare_pot_shorts(oop: u16, ip: u16) -> u32 {
    if ip < oop {
        0
    } else if oop >= ip {
        2
    } else {
        1
    }
}

/// Type 0 or 1. True when the last child's acting ushort is strictly below the other.
pub fn last_child_below(ty: u8, last_oop: u16, last_ip: u16) -> bool {
    if ty > 1 {
        return false;
    }
    if ty == 0 {
        last_oop < last_ip
    } else {
        last_ip < last_oop
    }
}

/// Rows `0 .. actions-1`, each `width` lanes.
///
/// `split_hand0` is the `0x14013e563` fill: lane 0 is `1/(actions-1)` and
/// the other lanes are `1/actions`. The other fill is `1/actions` in every lane.
/// `actions <= 1` or a zero width stores nothing.
pub fn strategy_rows(actions: usize, width: usize, split_hand0: bool) -> Vec<f32> {
    if actions <= 1 || width == 0 {
        return Vec::new();
    }
    let rows = actions - 1;
    let share = 1.0 / actions as f32;
    let hand0 = if split_hand0 {
        1.0 / (actions - 1) as f32
    } else {
        share
    };
    let mut out = vec![share; rows * width];
    if split_hand0 {
        for row in 0..rows {
            out[row * width] = hand0;
        }
    }
    out
}

/// `dest[class[i]] += src[i]`, then divide by the class count.
///
/// Lanes `0..167` are `sum * (y + y - y * (count * y))` with
/// `y = vrcpps(count)` (`0x1400b7919`). Lane 168 is `vdivss` (`0x1400b7ad5`).
pub fn fold_class_mean(src: &[f32]) -> [f32; CLASSES] {
    let mut sums = [0f32; CLASSES];
    let mut counts = [0f32; CLASSES];
    for (i, &w) in src.iter().take(NUM_COMBOS).enumerate() {
        let class = pio_class(i);
        sums[class] += w;
        counts[class] += 1.0;
    }
    for i in 0..CLASSES - 1 {
        sums[i] = crate::avx_approx::rcp_unfused_scale(sums[i], counts[i]);
    }
    let last = CLASSES - 1;
    sums[last] /= counts[last];
    sums
}

/// `second[i] = total + first[i] - (stack[a] + stack[b])`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn card_removal(first: &[f32]) -> [f32; NUM_COMBOS] {
    let mut total = 0f32;
    let mut stack = [0f32; 52];
    for i in 0..NUM_COMBOS {
        let w = first[i];
        total += w;
        let (a, b) = combo_cards(i);
        stack[a as usize] += w;
        stack[b as usize] += w;
    }
    let mut second = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        let (a, b) = combo_cards(i);
        second[i] = total + first[i] - (stack[a as usize] + stack[b as usize]);
    }
    second
}

/// Expand a 169-vector by class, run street-0 removal, add each float into its class.
pub fn removal_class_sums(dotted: &[f32; CLASSES]) -> [f64; CLASSES] {
    let mut expanded = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        expanded[i] = dotted[pio_class(i)];
    }
    let removed = card_removal(&expanded);
    let mut sums = [0f64; CLASSES];
    for i in 0..NUM_COMBOS {
        sums[pio_class(i)] += f64::from(removed[i]);
    }
    sums
}

/// Null `0x1403b3c18` arm of `0x14014c650`.
///
/// `arg4` is `scale * removal`. `arg3` is `scale * (removal - dot(plane row, dotted))`.
pub fn matchup_products(
    scale: &[f32; CLASSES],
    dotted: &[f32; CLASSES],
    plane: &[[f64; CLASSES]],
) -> ([f32; CLASSES], [f32; CLASSES]) {
    let removal = removal_class_sums(dotted);
    let mut arg3 = [0f32; CLASSES];
    let mut arg4 = [0f32; CLASSES];
    for row in 0..CLASSES {
        let mut dot = 0f64;
        for col in 0..CLASSES {
            dot += plane[row][col] * f64::from(dotted[col]);
        }
        let diff = (removal[row] - dot) as f32;
        arg3[row] = scale[row] * diff;
        arg4[row] = scale[row] * (removal[row] as f32);
    }
    (arg3, arg4)
}

/// Null `0x1403b3c18` arm of `0x14014eac0`.
///
/// The hero class mean scales both outputs. The villain class mean is dotted
/// with the derived plane, and street 0 of `0x14000f250` is summed by class
/// into the matchup. The third value is the f32 sum of the first buffer
/// divided by the f32 sum of the second.
pub fn preflop_eq_rows(
    hero: &[f32],
    villain: &[f32],
    plane: &[[f64; CLASSES]],
) -> ([f32; CLASSES], [f32; CLASSES], f32) {
    let scale = fold_class_mean(hero);
    let dotted = fold_class_mean(villain);
    let removed = card_removal(villain);
    let mut removal = [0f64; CLASSES];
    for i in 0..NUM_COMBOS {
        removal[pio_class(i)] += f64::from(removed[i]);
    }
    let mut first = [0f32; CLASSES];
    let mut second = [0f32; CLASSES];
    for row in 0..CLASSES {
        let mut dot = 0f64;
        for col in 0..CLASSES {
            dot += plane[row][col] * f64::from(dotted[col]);
        }
        first[row] = (f64::from(scale[row]) * (removal[row] - dot)) as f32;
        second[row] = (f64::from(scale[row]) * removal[row]) as f32;
    }
    let mut num = 0f32;
    let mut den = 0f32;
    for i in 0..CLASSES {
        num += first[i];
        den += second[i];
    }
    (first, second, num / den)
}

/// Null `0x1403b3c18` arm of `0x14014d280`.
///
/// The two `fold_class_mean` buffers are not arguments. Lanes are combo
/// indexes `0..169`, and the gather reads `villain[class id]`. Both file
/// planes are scaled by `c` (`0x3ea398982817714c`) before the dots.
/// Returns `(S, T, source)`: `hero * (C - (A0+B))`, `hero * B`, `hero * C`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn preflop_icm_rows(
    hero: &[f32],
    villain: &[f32],
    raw: &[u8],
) -> Option<([f32; CLASSES], [f32; CLASSES], [f32; CLASSES])> {
    const N: usize = CLASSES * CLASSES;
    if raw.len() != N * 2 * 8 {
        return None;
    }
    let c = f64::from_bits(0x3ea398982817714c);
    let word = |i: usize| {
        let start = i * 8;
        f64::from_le_bytes(raw[start..start + 8].try_into().unwrap()) * c
    };
    let mut a0 = [0f64; CLASSES];
    let mut b = [0f64; CLASSES];
    for row in 0..CLASSES {
        let mut d0 = 0f64;
        let mut d1 = 0f64;
        for col in 0..CLASSES {
            let w = f64::from(villain[col]);
            d0 += w * word(row * CLASSES + col);
            d1 += w * word(N + row * CLASSES + col);
        }
        a0[row] = d0;
        b[row] = d1;
    }
    let mut gathered = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        gathered[i] = villain[pio_class(i)];
    }
    let removed = card_removal(&gathered);
    let mut big_c = [0f64; CLASSES];
    for i in 0..NUM_COMBOS {
        big_c[pio_class(i)] += f64::from(removed[i]);
    }
    let mut s = [0f32; CLASSES];
    let mut t = [0f32; CLASSES];
    let mut source = [0f32; CLASSES];
    for i in 0..CLASSES {
        let h = f64::from(hero[i]);
        let a = big_c[i] - (a0[i] + b[i]);
        s[i] = (h * a) as f32;
        t[i] = (h * b[i]) as f32;
        source[i] = (h * big_c[i]) as f32;
    }
    Some((s, t, source))
}

/// Three floats a null `+8` type-3 node stores: IP+packed, OOP+packed, OOP+packed.
pub fn terminal_sides(oop: u16, ip: u16, add32: u16, add38: u16) -> [f32; 3] {
    let packed = u32::from(add32) + (u32::from(add38) << 16);
    let oop_f = (u32::from(oop) + packed) as f32;
    let ip_f = (u32::from(ip) + packed) as f32;
    [ip_f, oop_f, oop_f]
}

/// Equal shorts. `dest` and `src` are the matchup products.
pub fn terminal_equal(
    oop: u16,
    add32: u16,
    add38: u16,
    dest: &[f32; CLASSES],
    src: &[f32; CLASSES],
) -> [f32; CLASSES] {
    let packed = u32::from(add32) + (u32::from(add38) << 16);
    let other = (u32::from(oop) + packed) as f32;
    let scale = f32::from(oop);
    let mut out = [0f32; CLASSES];
    for i in 0..CLASSES {
        out[i] = other * dest[i] + scale * (dest[i] - src[i]);
    }
    out
}

/// Unequal shorts. `src` is the fourth-argument product.
pub fn terminal_unequal(
    player: u32,
    oop: u16,
    ip: u16,
    add32: u16,
    add38: u16,
    src: &[f32; CLASSES],
) -> [f32; CLASSES] {
    let cmp = compare_pot_shorts(oop, ip);
    let sides = terminal_sides(oop, ip, add32, add38);
    let factor = if cmp == player {
        sides[cmp as usize]
    } else {
        let word = if player == 0 { oop } else { ip };
        -(i32::from(word) as f32)
    };
    let mut out = [0f32; CLASSES];
    for i in 0..CLASSES {
        out[i] = src[i] * factor;
    }
    out
}

/// `(uint16(+0x38) << 16) | uint16(+0x32)`, plus the two pot shorts, as a signed f32.
pub fn acting_pot_term(oop: u16, ip: u16, add32: u16, add38: u16) -> f32 {
    let packed = (u32::from(add38) << 16) | u32::from(add32);
    let sum = packed
        .wrapping_add(u32::from(oop))
        .wrapping_add(u32::from(ip));
    (sum as i32) as f32
}

/// One lane of the acting writeback (`0x140130443` and `0x1401306d8`).
///
/// Each regret row is 169 floats. The lane becomes `value - baseline`, and
/// that difference is what the strategy test reads. `strategy` has one float
/// per child, already expanded to the child count. A `block2` that is not
/// above `0.01`, a nonzero gate byte, or no children leaves both buffers
/// alone. A positive-part sum of 0 leaves the strategy alone after the
/// regret store. The street-0 walk calls this through `stored_acting_rows`.
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub fn acting_lane(
    regrets: &mut [[f32; CLASSES]],
    strategy: &mut [f32],
    lane: usize,
    baseline: f32,
    block2: f32,
    gate: u8,
    pot_term: f32,
    step: f32,
    num: f32,
    den: f32,
) {
    if lane >= CLASSES || strategy.len() != regrets.len() {
        return;
    }
    if regrets.is_empty() || !(block2 > 0.01) || gate != 0 {
        return;
    }
    let mut pos = 0f32;
    for row in regrets.iter_mut() {
        let diff = row[lane] - baseline;
        row[lane] = diff;
        pos += diff.max(0.0);
    }
    if pos == 0.0 || pos.is_nan() {
        return;
    }
    let ratio = num / den;
    let factor = (ratio / (ratio + 0.02)) * 1.02 * 0.1;
    let keep = 1.0 - step;
    for (row, s) in regrets.iter().zip(strategy.iter_mut()) {
        let centered = row[lane];
        if centered > 0.001 {
            *s += step * (1.0 - *s);
        } else if centered < -0.001 {
            *s *= keep;
        }
    }
    let scale = 1.0 / (block2 * pot_term);
    let mut sum = 0f32;
    for (row, s) in regrets.iter().zip(strategy.iter_mut()) {
        let product = row[lane] * scale;
        if product < -0.005 {
            *s += (product * factor).max(-0.001);
        }
        if *s < 5e-5 {
            *s = 0.0;
        } else {
            sum += *s;
        }
    }
    let inv = 1.0 / sum;
    for s in strategy.iter_mut() {
        *s *= inv;
    }
}

/// Regret rows of one acting decision, from the child returns.
///
/// `strategy`, `group1`, and `group2` are `child_count` rows of 169 floats.
/// The regret row is `group1`. `baseline[lane]` sums
/// `strategy[child][lane] * group1[lane]`, and `block2[lane]` sums the same
/// product with `group2`. A length that is not a multiple of 169, or three
/// lengths that differ, returns `None`. The street-0 walk calls this.
// Destructured on the spot; an alias would name the shape without explaining it.
#[allow(clippy::type_complexity)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn acting_child_sums(
    strategy: &[f32],
    group1: &[f32],
    group2: &[f32],
) -> Option<(Vec<[f32; CLASSES]>, [f32; CLASSES], [f32; CLASSES])> {
    if strategy.len() != group1.len()
        || strategy.len() != group2.len()
        || !strategy.len().is_multiple_of(CLASSES)
    {
        return None;
    }
    let n = strategy.len() / CLASSES;
    let mut regrets = vec![[0f32; CLASSES]; n];
    let mut baseline = [0f32; CLASSES];
    let mut block2 = [0f32; CLASSES];
    for child in 0..n {
        let base = child * CLASSES;
        for lane in 0..CLASSES {
            let g1 = group1[base + lane];
            regrets[child][lane] = g1;
            baseline[lane] += strategy[base + lane] * g1;
            block2[lane] += strategy[base + lane] * group2[base + lane];
        }
    }
    Some((regrets, baseline, block2))
}

/// Updated strategy rows `0 .. child_count-2` after one acting pass.
///
/// `strategy` is already expanded, including the rebuilt last action.
/// The pass is `acting_child_sums` then `acting_lane` on every lane.
/// A count of at most 1 returns an empty buffer. The last expanded row
/// is not part of the result. The street-0 walk calls this on an acting
/// decision whose child count is above 1.
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub fn stored_acting_rows(
    strategy: &[f32],
    group1: &[f32],
    group2: &[f32],
    gates: &[u8; CLASSES],
    pot_term: f32,
    step: f32,
    num: f32,
    den: f32,
) -> Option<Vec<f32>> {
    let (mut regrets, baseline, block2) = acting_child_sums(strategy, group1, group2)?;
    let n = regrets.len();
    if n <= 1 {
        return Some(Vec::new());
    }
    let mut rows: Vec<[f32; CLASSES]> = strategy
        .chunks_exact(CLASSES)
        .map(|chunk| {
            let mut row = [0f32; CLASSES];
            row.copy_from_slice(chunk);
            row
        })
        .collect();
    for lane in 0..CLASSES {
        let mut column: Vec<f32> = rows.iter().map(|row| row[lane]).collect();
        acting_lane(
            &mut regrets,
            &mut column,
            lane,
            baseline[lane],
            block2[lane],
            gates[lane],
            pot_term,
            step,
            num,
            den,
        );
        for (row, value) in rows.iter_mut().zip(column.iter()) {
            row[lane] = *value;
        }
    }
    let mut stored = Vec::with_capacity((n - 1) * CLASSES);
    for row in rows.iter().take(n - 1) {
        stored.extend_from_slice(row);
    }
    Some(stored)
}

/// `c` at `0x1403600c8`. Derived row is `(plane1 * 0.5 + plane0) * c`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn derived_plane(raw: &[u8]) -> Option<Vec<[f64; CLASSES]>> {
    const N: usize = CLASSES * CLASSES;
    const BYTES: usize = N * 2 * 8;
    if raw.len() != BYTES {
        return None;
    }
    let c = f64::from_bits(0x3ea398982817714c);
    let mut words = [0f64; N * 2];
    for i in 0..N * 2 {
        let start = i * 8;
        words[i] = f64::from_le_bytes(raw[start..start + 8].try_into().unwrap());
    }
    let mut plane = vec![[0f64; CLASSES]; CLASSES];
    for row in 0..CLASSES {
        for col in 0..CLASSES {
            let k = row * CLASSES + col;
            let p0 = words[k];
            let p1 = words[N + k];
            plane[row][col] = (p1 * 0.5 + p0) * c;
        }
    }
    Some(plane)
}

/// Rebuilt last action: `max(0, 1 - sum of rows 0 .. count-2)` after every subtraction.
pub fn omitted_row(prefix: &[f32], width: usize) -> Vec<f32> {
    let mut last = vec![1.0f32; width];
    if width == 0 {
        return last;
    }
    for row in prefix.chunks_exact(width) {
        for (slot, value) in last.iter_mut().zip(row.iter()) {
            *slot -= *value;
        }
    }
    for lane in &mut last {
        *lane = (*lane).max(0.0);
    }
    last
}

/// Strategy rows the street-0 load hands to the product, including the rebuilt last action.
///
/// A child count of 0 is an empty list. A count of 1 is one row of ones when the width is 169.
/// A wider decision whose stored prefix is not `(n - 1) * 169` returns `None`.
pub fn loaded_rows(node: &crate::preflop::PfNode) -> Option<Vec<f32>> {
    if node.ty > 1 {
        return None;
    }
    let n = usize::from(node.nchild);
    if n == 0 {
        return Some(Vec::new());
    }
    if node.width != 0xa9 {
        return None;
    }
    if n <= 1 {
        return Some(vec![1.0; CLASSES]);
    }
    let prefix = (n - 1) * CLASSES;
    if node.strat.len() != prefix {
        return None;
    }
    let mut rows = node.strat.clone();
    rows.extend(omitted_row(&node.strat, CLASSES));
    Some(rows)
}

/// Built street-0 tree. The two range rows are the copies taken at `build_preflop_tree`.
/// `step` and `iter` are the float and the dword at `(tree+8)`.
#[derive(Clone, Debug)]
pub struct Street0Tree {
    pub root: crate::preflop::PfNode,
    pub oop: Vec<f32>,
    pub ip: Vec<f32>,
    pub iter: u32,
    pub step: f32,
}

/// `0x140054e50`, then `sort_tree_actions`, then the street-0 strategy fill.
///
/// Street-0 decisions get width 169. Bit `0x2000` is cleared on those decisions.
/// The type-4 root keeps width `0x52e`, ORs bit `0x2000` unless `small_strats` is off,
/// and then ORs bit `0x20`. Children are ordered by a stable descending sum of the
/// two pot shorts before the rows are filled.
pub fn finish_street0(root: &mut crate::preflop::PfNode, small_strats: i32) {
    let ss = if small_strats == 2 { 0 } else { 0x2000 };
    apply_build_flags(root, ss);
    sort_tree(root);
    init_strategy(root);
}

fn apply_build_flags(node: &mut crate::preflop::PfNode, ss: u64) {
    if node.ty == 4 {
        node.flags |= ss;
        if let Some(child) = node.kids.as_mut().and_then(|kids| kids.first_mut()) {
            apply_build_flags(child, ss);
        }
        node.flags |= 0x20;
        return;
    }
    if node.ty == 2 {
        return;
    }
    if node.ty > 2 {
        return;
    }
    node.flags |= ss;
    if node.street == 0 {
        node.flags &= !0x2000;
        node.width = 0xa9;
    }
    let n = usize::from(node.nchild);
    if let Some(kids) = node.kids.as_mut() {
        for child in kids.iter_mut().take(n) {
            apply_build_flags(child, ss);
        }
    }
}

fn sort_tree(node: &mut crate::preflop::PfNode) {
    match node.ty {
        0 | 1 => {
            sort_children(node);
            let n = usize::from(node.nchild);
            if let Some(kids) = node.kids.as_mut() {
                for child in kids.iter_mut().take(n) {
                    sort_tree(child);
                }
            }
        }
        2 | 4 => {
            let n = if node.ty == 4 {
                1
            } else {
                usize::from(node.nchild)
            };
            if let Some(kids) = node.kids.as_mut() {
                for child in kids.iter_mut().take(n) {
                    sort_tree(child);
                }
            }
        }
        _ => {}
    }
}

fn sort_children(node: &mut crate::preflop::PfNode) {
    let Some(kids) = node.kids.as_mut() else {
        return;
    };
    let n = usize::from(node.nchild).min(kids.len());
    kids[..n].sort_by(|a, b| {
        let sa = u32::from(a.pot[0]) + u32::from(a.pot[1]);
        let sb = u32::from(b.pot[0]) + u32::from(b.pot[1]);
        sb.cmp(&sa)
    });
}

/// `0x1400311f0`. Clears `mask` on this node, then on each child.
///
/// Bits `0x2000004` after that clear stop the descent. A type-2 node whose
/// street byte is 3 calls `0x1402ca500`; the worker `0x140031880` clears the
/// same bits, so this walk does those stores in order.
pub fn clear_lock_mask(node: &mut crate::preflop::PfNode, mask: u64) {
    node.flags &= !mask;
    if node.flags & 0x200_0004 != 0 {
        return;
    }
    let n = usize::from(node.nchild);
    if let Some(kids) = node.kids.as_mut() {
        for child in kids.iter_mut().take(n) {
            clear_lock_mask(child, mask);
        }
    }
}

/// `0x1400319c0`. A street byte above `limit` returns with no store and no
/// children. A type of 0 or 1 clears bit 7 and sets bit 0, then calls
/// `0x14013ed30`. A built street-0 node has neither bit 30 nor bit 31, so
/// that call stores nothing. The walk then visits `nchild` children. The
/// success `ret` does not clear `eax`. `0x1400c1a80` only prints the
/// isomorphic-hands log and is not this store.
pub fn lock_to_street(node: &mut crate::preflop::PfNode, limit: u8) {
    if node.street > limit {
        return;
    }
    if node.ty <= 1 {
        node.flags = (node.flags & !0x80) | 1;
    }
    let n = usize::from(node.nchild);
    if let Some(kids) = node.kids.as_mut() {
        for child in kids.iter_mut().take(n) {
            lock_to_street(child, limit);
        }
    }
}

/// `0x140041bd0` / `0x140041190` on a street-0 tree. `steps` are the tokens
/// after `r:0`. An empty list locks this node. A type of 0 or 1 follows the
/// child token. A type above 1 with steps left does not store. Lock clears
/// bit 7 and sets bit 0, then calls `0x14013ed30`, which stores nothing when
/// bits 30 and 31 are clear. Unlock is `andb $0x7e`.
pub fn lock_line_steps(node: &mut crate::preflop::PfNode, steps: &[&str], lock: bool) -> bool {
    if steps.is_empty() {
        if lock {
            node.flags = (node.flags & !0x80) | 1;
        } else {
            node.flags &= !0x81;
        }
        return true;
    }
    if node.ty > 1 {
        return false;
    }
    let i = {
        let Some(kids) = node.kids.as_ref() else {
            return false;
        };
        let n = usize::from(node.nchild).min(kids.len());
        let Some(i) = (0..n).find(|&i| child_token(node, &kids[i]) == steps[0]) else {
            return false;
        };
        i
    };
    let child = &mut node.kids.as_mut().unwrap()[i];
    lock_line_steps(child, &steps[1..], lock)
}

/// Street 0 of `set_equal_strats` (`0x14013e4dd` through `0x140029d90`).
///
/// A type 0 or 1 node with more than one child and a nonzero width stores
/// `strategy_rows`. Type 1, or a last child `last_child_below` accepts, uses
/// the lane-0 split. Bit 0 restores the row already stored (`0x140139180`).
/// Bit 7 is the mask blend at `0x14013d790` and is not this store. A type-4
/// node is not refilled; after its children it clears bit 3. A type-2 node
/// with bit 2 set does not walk its children.
pub fn refill_equal(node: &mut crate::preflop::PfNode) {
    match node.ty {
        0 | 1 => {
            let n = usize::from(node.nchild);
            let kids_ok = node.kids.as_ref().is_some_and(|kids| kids.len() >= n);
            if n > 1 && node.width > 0 && kids_ok && node.flags & (1 | 0x80) == 0 {
                let split = node.ty == 1
                    || node
                        .kids
                        .as_ref()
                        .and_then(|kids| kids.get(n - 1))
                        .is_some_and(|child| last_child_below(node.ty, child.pot[0], child.pot[1]));
                node.strat = strategy_rows(n, usize::from(node.width), split);
            }
            if let Some(kids) = node.kids.as_mut() {
                for child in kids.iter_mut().take(n) {
                    refill_equal(child);
                }
            }
        }
        2 => {
            if node.flags & 4 != 0 {
                return;
            }
            let n = usize::from(node.nchild);
            if let Some(kids) = node.kids.as_mut() {
                for child in kids.iter_mut().take(n) {
                    refill_equal(child);
                }
            }
        }
        4 => {
            let n = usize::from(node.nchild);
            if let Some(kids) = node.kids.as_mut() {
                for child in kids.iter_mut().take(n) {
                    refill_equal(child);
                }
            }
            node.flags &= !8;
        }
        _ => {}
    }
}

fn init_strategy(node: &mut crate::preflop::PfNode) {
    if node.ty == 4 {
        node.flags &= !8;
        let n = usize::from(node.nchild);
        if let Some(kids) = node.kids.as_mut() {
            for child in kids.iter_mut().take(n) {
                init_strategy(child);
            }
        }
        return;
    }
    if node.ty > 1 {
        return;
    }
    let n = usize::from(node.nchild);
    let kids_ok = node.kids.as_ref().is_some_and(|kids| kids.len() >= n);
    if n > 1 && node.width > 0 && kids_ok {
        let last = node.kids.as_ref().and_then(|kids| kids.get(n - 1));
        let split = node.ty == 1
            || last.is_some_and(|child| last_child_below(node.ty, child.pot[0], child.pot[1]));
        node.strat = strategy_rows(n, usize::from(node.width), split);
    }
    if let Some(kids) = node.kids.as_mut() {
        for child in kids.iter_mut().take(n) {
            init_strategy(child);
        }
    }
}

/// Sum stored at `(tree+8)+4`, or `0x7fffffff` when that sum is above `0x7ffffffe`.
pub fn step_limit(start: u32, steps: u32) -> u32 {
    match start.checked_add(steps) {
        Some(sum) if sum <= 0x7fff_fffe => sum,
        _ => 0x7fff_ffff,
    }
}

/// True when a checked count in this `go` is a positive multiple of 25.
///
/// The first pass of a `go` does not test the count it starts from. Later
/// passes test the count after each increment, before the step-limit compare.
pub fn reaches_accuracy(start: u32, limit: u32) -> bool {
    let end = if limit <= start {
        start.saturating_add(1)
    } else {
        limit
    };
    let first = start.saturating_add(1);
    if first > end || end == 0 {
        return false;
    }
    let mut multiple = first.div_ceil(25) * 25;
    if multiple == 0 {
        multiple = 25;
    }
    multiple <= end
}

/// Mode 1 reads the stored tree float. Any other mode reads `step_size`.
/// A 0 or a NaN becomes 0.2. `n` is the iteration dword after it increments.
pub fn schedule_step(stored: f32, mode: i32, step_size: f32, n: u32) -> f32 {
    let mut xmm = if mode == 1 { stored } else { step_size };
    if xmm == 0.0 || xmm.is_nan() {
        xmm = f32::from_bits(0x3e4c_cccd);
    }
    if n > 20 {
        xmm = xmm.min(f32::from_bits(0x3dcc_cccd));
    }
    if n > 40 {
        xmm = xmm.min(f32::from_bits(0x3d4c_cccd));
    }
    if n > 60 {
        xmm = xmm.min(f32::from_bits(0x3cf5_c28f));
    }
    if n > 80 {
        xmm = xmm.min(f32::from_bits(0x3ca3_d70a));
    }
    if n > 100 {
        xmm = xmm.min(f32::from_bits(0x3c23_d70a));
    }
    if n > 150 && n < 201 {
        xmm = xmm.min(f32::from_bits(0x3bf5_c28f));
    } else if n >= 201 {
        xmm = 1.0 / (n as f32);
    }
    xmm.max(f32::from_bits(0x3a83_126f))
}

pub fn plane_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../re/bin/pf_tables.dat")
}

/// Pio's preflop count tables, compiled into the program (`re/bin/pf_tables.dat`, 457 KB).
static PF_TABLES: &[u8] = include_bytes!("../../../re/bin/pf_tables.dat");

/// `$THETA_DATA_DIR/pf_tables.dat` when that file exists, else the copy built into the program.
pub fn load_plane() -> Option<Vec<[f64; CLASSES]>> {
    let from_dir = std::env::var_os("THETA_DATA_DIR")
        .and_then(|d| std::fs::read(std::path::Path::new(&d).join("pf_tables.dat")).ok());
    match from_dir {
        Some(raw) => derived_plane(&raw),
        None => derived_plane(PF_TABLES),
    }
}

/// One forced pass, then further passes while `iter < limit`.
///
/// Returns false without a partial-commit signal: the caller keeps the
/// clone only when this returns true. Bit 39 is set when the root already
/// has bit `0x20`.
pub fn run_passes(
    tree: &mut Street0Tree,
    limit: u32,
    mode: i32,
    step_size: f32,
    plane: &[[f64; CLASSES]],
) -> bool {
    if tree.root.flags & 0x20 != 0 {
        tree.root.flags |= 1 << 39;
    }
    let mut first = true;
    loop {
        if !first && tree.iter >= limit {
            break;
        }
        first = false;
        let n = tree.iter.saturating_add(1);
        tree.step = schedule_step(tree.step, mode, step_size, n);
        tree.iter = n;
        let step = tree.step;
        if walk(
            &mut tree.root,
            &[0.0; CLASSES],
            &tree.oop,
            &tree.ip,
            0,
            step,
            plane,
        )
        .is_none()
        {
            return false;
        }
        if walk(
            &mut tree.root,
            &[0.0; CLASSES],
            &tree.oop,
            &tree.ip,
            1,
            step,
            plane,
        )
        .is_none()
        {
            return false;
        }
    }
    true
}

struct Groups {
    g1: [f32; CLASSES],
    g2: [f32; CLASSES],
}

/// Type-4 return at `0x14012f0dd`. Lanes `0..167` store
/// `rcp_unfused_scale(g1, g2)` and `g2 * player_mean`. Lane 168 stores
/// `g1 / g2` and the same product (`vdivss` at `0x14012f2fe`).
fn scale_type4_return(
    g1: &mut [f32; CLASSES],
    g2: &mut [f32; CLASSES],
    player_mean: &[f32; CLASSES],
) {
    let orig = *g2;
    for i in 0..CLASSES - 1 {
        g1[i] = crate::avx_approx::rcp_unfused_scale(g1[i], orig[i]);
        g2[i] = orig[i] * player_mean[i];
    }
    let last = CLASSES - 1;
    g1[last] /= orig[last];
    g2[last] = orig[last] * player_mean[last];
}

fn zero_tail_mean(prefix: &[f32]) -> [f32; CLASSES] {
    let mut src = [0f32; NUM_COMBOS];
    let n = prefix.len().min(CLASSES);
    src[..n].copy_from_slice(&prefix[..n]);
    fold_class_mean(&src)
}

fn arg4_sum(scale: &[f32; CLASSES], dotted: &[f32; CLASSES]) -> f32 {
    let removal = removal_class_sums(dotted);
    let mut sum = 0f32;
    for i in 0..CLASSES {
        sum += scale[i] * (removal[i] as f32);
    }
    sum
}

/// Child token from the same short compare as `child_id`: `b%d`, `c`, or `f`.
pub fn child_token(parent: &crate::preflop::PfNode, child: &crate::preflop::PfNode) -> String {
    let parent_chips = [u32::from(parent.pot[0]), u32::from(parent.pot[1])];
    let chips = [u32::from(child.pot[0]), u32::from(child.pot[1])];
    let bet = if parent_chips[0] <= parent_chips[1] {
        if chips[1] < chips[0] {
            true
        } else if parent_chips[0] != parent_chips[1] {
            false
        } else {
            chips[1] > chips[0]
        }
    } else {
        chips[1] > chips[0]
    };
    let fold = child.ty == 3 && chips[0] != chips[1];
    if bet && !fold {
        format!("b{}", chips[0].max(chips[1]))
    } else if chips[0] == chips[1] {
        "c".into()
    } else if fold {
        "f".into()
    } else {
        String::new()
    }
}

/// `r:0` is child 0 of the type-4 root. Later tokens use `child_token`.
pub fn node_at<'a>(
    root: &'a crate::preflop::PfNode,
    steps: &[&str],
) -> Option<&'a crate::preflop::PfNode> {
    let mut node = root.kids.as_ref()?.first()?;
    for step in steps {
        let kids = node.kids.as_ref()?;
        let n = usize::from(node.nchild).min(kids.len());
        let i = (0..n).find(|&i| child_token(node, &kids[i]) == *step)?;
        node = &kids[i];
    }
    Some(node)
}

/// Mutable twin of `node_at`.
pub fn node_at_mut<'a>(
    root: &'a mut crate::preflop::PfNode,
    steps: &[&str],
) -> Option<&'a mut crate::preflop::PfNode> {
    let mut node = root.kids.as_mut()?.first_mut()?;
    for step in steps {
        let token = *step;
        let i = {
            let kids = node.kids.as_ref()?;
            let n = usize::from(node.nchild).min(kids.len());
            (0..n).find(|&i| child_token(node, &kids[i]) == token)?
        };
        node = node.kids.as_mut()?.get_mut(i)?;
    }
    Some(node)
}

fn walk(
    node: &mut crate::preflop::PfNode,
    fifth: &[f32; CLASSES],
    oop: &[f32],
    ip: &[f32],
    player: u32,
    step: f32,
    plane: &[[f64; CLASSES]],
) -> Option<Groups> {
    if node.ty == 4 {
        if oop.len() != NUM_COMBOS || ip.len() != NUM_COMBOS {
            return None;
        }
        let child = node.kids.as_mut()?.first_mut()?;
        if child.ty == 4 {
            return None;
        }
        let (player_mean, fifth) = if player == 0 {
            (fold_class_mean(oop), fold_class_mean(ip))
        } else {
            (fold_class_mean(ip), fold_class_mean(oop))
        };
        let mut ret = walk(child, &fifth, oop, ip, player, step, plane)?;
        // `0x14012f0dd`: group 1 takes the unfused `vrcpps` step on group 2
        // for lanes `0..167`, and `vdivss` on lane 168. Group 2 is multiplied
        // by the player class mean (`0x14012f107`, `0x14012f2f6`).
        scale_type4_return(&mut ret.g1, &mut ret.g2, &player_mean);
        return Some(ret);
    }
    if node.ty == 3 {
        if node.street != 0 || node.flags & 0x1000 != 0 {
            return None;
        }
        let ones = [1.0f32; CLASSES];
        let (arg3, arg4) = matchup_products(&ones, fifth, plane);
        let g1 = if compare_pot_shorts(node.pot[0], node.pot[1]) == 2 {
            terminal_equal(node.pot[0], node.pot[2], node.pot[5], &arg3, &arg4)
        } else {
            terminal_unequal(
                player,
                node.pot[0],
                node.pot[1],
                node.pot[2],
                node.pot[5],
                &arg4,
            )
        };
        return Some(Groups { g1, g2: arg4 });
    }
    if node.ty > 1 || node.street != 0 {
        return None;
    }
    // Bit 0 is tested after the children (`andl $1` at `0x14012fe7f`).
    // Clear jumps to the smoother. Set takes `0x14013d6c0`, `0x140139180`,
    // and `0x14013d6e0`, which put the entry rows back.
    // A positive child count at `rbp-0xbbd0` takes `jne` `0x140128a09`
    // into the sum at `0x140129d06` and does not read bit 7.
    const BLOCKED: u64 = 0x1000 | 0x2000 | 0x8000 | 0x4000_0000 | 0x8000_0000;
    if node.flags & BLOCKED != 0 {
        return None;
    }
    let n = usize::from(node.nchild);
    if n == 0 {
        return None;
    }
    let strat = loaded_rows(node)?;
    if strat.len() != n * CLASSES {
        return None;
    }
    if node.kids.as_ref().is_none_or(|kids| kids.len() < n) {
        return None;
    }
    let acting = u32::from(node.ty) == player;
    let mut child_g1 = Vec::with_capacity(n * CLASSES);
    let mut child_g2 = Vec::with_capacity(n * CLASSES);
    let mut sum_g1 = [0f32; CLASSES];
    let mut sum_g2 = [0f32; CLASSES];
    for i in 0..n {
        let row_start = i * CLASSES;
        let child_fifth = if acting {
            *fifth
        } else {
            let mut scaled = [0f32; CLASSES];
            for lane in 0..CLASSES {
                scaled[lane] = fifth[lane] * strat[row_start + lane];
            }
            scaled
        };
        let child = &mut node.kids.as_mut().unwrap()[i];
        let ret = walk(child, &child_fifth, oop, ip, player, step, plane)?;
        for lane in 0..CLASSES {
            let weight = if acting { strat[row_start + lane] } else { 1.0 };
            sum_g1[lane] += weight * ret.g1[lane];
            sum_g2[lane] += weight * ret.g2[lane];
        }
        child_g1.extend_from_slice(&ret.g1);
        child_g2.extend_from_slice(&ret.g2);
    }
    if acting && n > 1 && node.flags & 1 == 0 {
        if strat.len() < 2 * CLASSES {
            return None;
        }
        let (player_slot, other_slot) = if player == 0 { (0, 1) } else { (1, 0) };
        let player_mean =
            zero_tail_mean(&strat[player_slot * CLASSES..(player_slot + 1) * CLASSES]);
        let other_mean = zero_tail_mean(&strat[other_slot * CLASSES..(other_slot + 1) * CLASSES]);
        let den = arg4_sum(&player_mean, &other_mean);
        let num = arg4_sum(&player_mean, fifth);
        let pot = acting_pot_term(node.pot[0], node.pot[1], node.pot[2], node.pot[5]);
        let gates = [0u8; CLASSES];
        node.strat = stored_acting_rows(&strat, &child_g1, &child_g2, &gates, pot, step, num, den)?;
    }
    Some(Groups {
        g1: sum_g1,
        g2: sum_g2,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_postflop::cards::{combo_index, parse_card, NUM_COMBOS};

    fn hand(s: &str) -> usize {
        combo_index(parse_card(&s[..2]).unwrap(), parse_card(&s[2..]).unwrap())
    }

    #[test]
    fn pot_short_compare_matches_the_three_returns() {
        assert_eq!(compare_pot_shorts(100, 50), 0);
        assert_eq!(compare_pot_shorts(50, 100), 1);
        assert_eq!(compare_pot_shorts(100, 100), 2);
    }

    #[test]
    fn last_child_test_is_the_acting_ushort() {
        assert!(last_child_below(0, 10, 20));
        assert!(!last_child_below(0, 20, 10));
        assert!(last_child_below(1, 20, 10));
        assert!(!last_child_below(1, 10, 20));
        assert!(!last_child_below(3, 0, 1));
    }

    #[test]
    fn strategy_rows_split_hand_zero() {
        assert!(strategy_rows(1, 169, true).is_empty());
        assert!(strategy_rows(3, 0, true).is_empty());
        let rows = strategy_rows(3, 4, true);
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0], 0.5);
        assert_eq!(rows[1], 1.0 / 3.0);
        assert_eq!(rows[4], 0.5);
        assert_eq!(rows[5], 1.0 / 3.0);
        let flat = strategy_rows(3, 4, false);
        assert!(flat.iter().all(|&v| v == 1.0 / 3.0));
    }

    #[test]
    fn class_mean_of_one_combo_is_one_over_the_count() {
        let mut src = vec![0f32; NUM_COMBOS];
        src[hand("AsAh")] = 1.0;
        let mean = fold_class_mean(&src);
        let scaled = crate::avx_approx::rcp_unfused_scale(1.0, 6.0);
        assert_eq!(mean[0].to_bits(), scaled.to_bits());
        assert_ne!(mean[0].to_bits(), (1.0f32 / 6.0).to_bits());
        assert!(mean[1..].iter().all(|&v| v == 0.0));
        let mut deuces = vec![0f32; NUM_COMBOS];
        deuces[hand("2s2h")] = 1.0;
        let pair = fold_class_mean(&deuces);
        assert_eq!(pio_class(hand("2s2h")), 168);
        assert_eq!(pair[168].to_bits(), (1.0f32 / 6.0).to_bits());
        assert!(pair[..168].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn type4_return_scales_the_child_groups() {
        let mut g1 = [0f32; CLASSES];
        let mut g2 = [0f32; CLASSES];
        let mut mean = [0f32; CLASSES];
        g1[0] = 3.0;
        g2[0] = 6.0;
        mean[0] = 0.5;
        g1[168] = 3.0;
        g2[168] = 6.0;
        mean[168] = 0.5;
        scale_type4_return(&mut g1, &mut g2, &mean);
        assert_eq!(
            g1[0].to_bits(),
            crate::avx_approx::rcp_unfused_scale(3.0, 6.0).to_bits()
        );
        assert_ne!(g1[0].to_bits(), (3.0f32 / 6.0).to_bits());
        assert_eq!(g2[0], 3.0);
        assert_eq!(g1[168].to_bits(), (3.0f32 / 6.0).to_bits());
        assert_eq!(g2[168], 3.0);

        let mut root = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        let mut child = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        child.ty = 3;
        child.nchild = 0;
        child.width = 0;
        root.kids = Some(vec![child]);
        let ones_range = vec![1f32; NUM_COMBOS];
        let plane = vec![[0f64; CLASSES]; CLASSES];
        let player_mean = fold_class_mean(&ones_range);
        let fifth = fold_class_mean(&ones_range);
        let ones = [1f32; CLASSES];
        let (_arg3, arg4) = matchup_products(&ones, &fifth, &plane);
        assert_ne!(arg4[0], 0.0);
        assert_ne!(arg4[168], 0.0);
        let g1_before = terminal_unequal(0, 50, 100, 0, 0, &arg4);
        let ret = walk(
            &mut root,
            &[0.0; CLASSES],
            &ones_range,
            &ones_range,
            0,
            0.2,
            &plane,
        )
        .unwrap();
        assert_ne!(player_mean[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(ret.g2[0].to_bits(), (arg4[0] * player_mean[0]).to_bits());
        assert_eq!(
            ret.g1[0].to_bits(),
            crate::avx_approx::rcp_unfused_scale(g1_before[0], arg4[0]).to_bits()
        );
        assert_eq!(
            ret.g1[168].to_bits(),
            (g1_before[168] / arg4[168]).to_bits()
        );
        assert_eq!(
            ret.g2[168].to_bits(),
            (arg4[168] * player_mean[168]).to_bits()
        );
    }

    #[test]
    fn card_removal_of_six_aces_counts_the_kings() {
        let mut dotted = [0f32; CLASSES];
        dotted[0] = 1.0;
        let sums = removal_class_sums(&dotted);
        assert_eq!(sums[3], 36.0);
        assert_eq!(sums[0], 6.0);
    }

    #[test]
    fn a_zero_dotted_vector_writes_zero_products_and_zero_terminals() {
        let scale = [1f32; CLASSES];
        let dotted = [0f32; CLASSES];
        let plane = vec![[0f64; CLASSES]; CLASSES];
        let (arg3, arg4) = matchup_products(&scale, &dotted, &plane);
        assert!(arg3.iter().all(|&v| v == 0.0));
        assert!(arg4.iter().all(|&v| v == 0.0));
        let equal = terminal_equal(100, 0, 0, &arg3, &arg4);
        let fold = terminal_unequal(0, 100, 50, 0, 0, &arg4);
        assert!(equal.iter().all(|&v| v == 0.0));
        assert!(fold.iter().all(|&v| v == 0.0));
    }

    #[test]
    fn unequal_fold_scales_the_source_by_the_negated_ushort() {
        let mut src = [0f32; CLASSES];
        src[0] = 2.0;
        let matched = terminal_unequal(0, 100, 50, 0, 0, &src);
        assert_eq!(matched[0], 100.0);
        let negated = terminal_unequal(0, 50, 100, 0, 0, &src);
        assert_eq!(negated[0], -100.0);
        let ip_fold = terminal_unequal(1, 100, 50, 0, 0, &src);
        assert_eq!(ip_fold[0], -100.0);
        assert_eq!(terminal_sides(100, 50, 0, 0), [50.0, 100.0, 100.0]);
    }

    #[test]
    fn equal_shorts_use_the_oop_float_at_plus_eight() {
        let mut dest = [0f32; CLASSES];
        let mut src = [0f32; CLASSES];
        dest[0] = 3.0;
        src[0] = 1.0;
        let out = terminal_equal(10, 0, 0, &dest, &src);
        assert_eq!(out[0], 10.0 * 3.0 + 10.0 * (3.0 - 1.0));
    }

    #[test]
    fn hold_em_file_matches_the_aa_kk_counts() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../re/bin/pf_tables.dat");
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        const N: usize = CLASSES * CLASSES;
        assert_eq!(raw.len(), N * 2 * 8);
        let word = |i: usize| {
            let s = i * 8;
            f64::from_le_bytes(raw[s..s + 8].try_into().unwrap())
        };
        // Row-major (first class, second class): AA is class 0, KK class 3.
        let at = |first: usize, second: usize| first * CLASSES + second;
        let (aa_kk, kk_aa) = (at(0, 3), at(3, 0));
        assert_eq!(word(aa_kk), 10_986_372.0);
        assert_eq!(word(kk_aa), 50_371_344.0);
        assert_eq!(word(N + aa_kk), 285_228.0);
        assert_eq!(word(N + kk_aa), 285_228.0);
        let plane = derived_plane(&raw).unwrap();
        let c = f64::from_bits(0x3ea398982817714c);
        let expect = (285_228.0 * 0.5 + 10_986_372.0) * c;
        assert_eq!(plane[0][3], expect);
    }

    #[test]
    fn acting_pot_term_is_the_signed_sum() {
        assert_eq!(acting_pot_term(3, 4, 2, 1), 65545.0);
        assert_eq!(acting_pot_term(0, 0, 0, 0x8000), -2147483648.0);
    }

    #[test]
    fn acting_lane_skips_a_small_block_a_gate_and_a_zero_sum() {
        let mut regrets = [[0f32; CLASSES]; 1];
        regrets[0][0] = 4.0;
        let mut strategy = [0.5f32];
        acting_lane(
            &mut regrets,
            &mut strategy,
            0,
            0.0,
            0.01,
            0,
            1.0,
            0.25,
            1.0,
            1.0,
        );
        assert_eq!(regrets[0][0], 4.0);
        assert_eq!(strategy[0], 0.5);
        acting_lane(
            &mut regrets,
            &mut strategy,
            0,
            0.0,
            1.0,
            1,
            1.0,
            0.25,
            1.0,
            1.0,
        );
        assert_eq!(regrets[0][0], 4.0);
        regrets[0][168] = 1.0;
        acting_lane(
            &mut regrets,
            &mut strategy,
            168,
            2.0,
            1.0,
            0,
            1.0,
            0.25,
            1.0,
            1.0,
        );
        assert_eq!(regrets[0][168], -1.0);
        assert_eq!(strategy[0], 0.5);
    }

    #[test]
    fn acting_lane_updates_both_sides_and_renormalizes() {
        let mut regrets = [[0f32; CLASSES]; 2];
        regrets[0][0] = 2.0;
        regrets[1][0] = -1.0;
        let mut strategy = [0.5f32, 0.5];
        let pot = acting_pot_term(0, 0, 0x4240, 0x000f);
        acting_lane(
            &mut regrets,
            &mut strategy,
            0,
            0.0,
            1.0,
            0,
            pot,
            0.25,
            0.0,
            1.0,
        );
        assert_eq!(regrets[0][0], 2.0);
        assert_eq!(regrets[1][0], -1.0);
        assert_eq!(strategy, [0.625, 0.375]);
    }

    #[test]
    fn acting_lane_drops_a_tiny_strategy_from_the_sum() {
        let mut regrets = [[0f32; CLASSES]; 2];
        regrets[0][4] = 1.0;
        regrets[1][4] = 1.0;
        let mut strategy = [1e-6f32, 0.5];
        acting_lane(
            &mut regrets,
            &mut strategy,
            4,
            0.0,
            1.0,
            0,
            1.0e6,
            0.0,
            1.0,
            1.0,
        );
        assert_eq!(strategy, [0.0, 1.0]);
    }

    fn two_children(row0: f32, row1: f32) -> Vec<f32> {
        let mut rows = vec![row0; CLASSES];
        rows.extend(std::iter::repeat_n(row1, CLASSES));
        rows
    }

    #[test]
    fn acting_child_sums_weight_each_return_by_the_expanded_row() {
        let strategy = two_children(0.25, 0.75);
        let mut group1 = vec![4.0f32; CLASSES];
        group1.extend(std::iter::repeat_n(0.0, CLASSES));
        let group2 = vec![1.0f32; CLASSES * 2];
        let (regrets, baseline, block2) = acting_child_sums(&strategy, &group1, &group2).unwrap();
        assert_eq!(regrets[0][3], 4.0);
        assert_eq!(regrets[1][3], 0.0);
        assert_eq!(baseline[3], 1.0);
        assert_eq!(block2[3], 1.0);
        assert!(acting_child_sums(&strategy, &group1, &[]).is_none());
    }

    #[test]
    fn stored_acting_rows_keep_the_prefix_and_drop_the_rebuilt_action() {
        let strategy = two_children(0.25, 0.75);
        let mut group1 = vec![4.0f32; CLASSES];
        group1.extend(std::iter::repeat_n(0.0, CLASSES));
        let group2 = vec![1.0f32; CLASSES * 2];
        let gates = [0u8; CLASSES];
        let stored =
            stored_acting_rows(&strategy, &group1, &group2, &gates, 1.0e6, 0.25, 0.0, 1.0).unwrap();
        assert_eq!(stored.len(), CLASSES);
        assert_eq!(stored[0], 0.4375);
        assert_eq!(stored[168], 0.4375);
        let one = vec![0.5f32; CLASSES];
        let empty = stored_acting_rows(&one, &one, &one, &gates, 1.0, 0.25, 1.0, 1.0).unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn stored_acting_rows_leave_the_prefix_when_the_block_is_small() {
        let strategy = two_children(0.5, 0.5);
        let group1 = two_children(2.0, 0.0);
        let group2 = vec![0.0f32; CLASSES * 2];
        let gates = [0u8; CLASSES];
        let stored =
            stored_acting_rows(&strategy, &group1, &group2, &gates, 1.0, 0.25, 1.0, 1.0).unwrap();
        assert_eq!(stored[7], 0.5);
    }

    #[test]
    fn stored_acting_rows_renormalize_after_the_negative_product() {
        let strategy = two_children(0.5, 0.5);
        let group1 = two_children(1.0, -1.0);
        let group2 = vec![1.0f32; CLASSES * 2];
        let gates = [0u8; CLASSES];
        let flat =
            stored_acting_rows(&strategy, &group1, &group2, &gates, 1.0, 0.25, 0.0, 1.0).unwrap();
        assert_eq!(flat[0], 0.625);
        let shifted =
            stored_acting_rows(&strategy, &group1, &group2, &gates, 1.0, 0.25, 1.0, 1.0).unwrap();
        let ratio = 1.0f32;
        let factor = (ratio / (ratio + 0.02)) * 1.02 * 0.1;
        let add = (-factor).max(-0.001);
        let second = 0.375f32 + add;
        let expect = 0.625f32 / (0.625f32 + second);
        assert_eq!(shifted[0], expect);
        assert_ne!(shifted[0], flat[0]);
    }

    /// Chip 100 on shorts 50/100. Player 0 stores the call row.
    /// The build init puts 1 in lane 0 and 1/2 in the other lanes, and
    /// the omitted fold row is `max(0, 1 - call)` before the update.
    /// The test passes one sum as both the numerator and the denominator,
    /// so this quotient is 1 and the first step is 0.2. The decision
    /// entry does not. `0x14012d3e6` dots the other strategy row's class
    /// mean, and `0x14012d52d` dots the incoming fifth argument. The
    /// type-4 root passes a range class mean there. Lanes 0..167 of
    /// Pio's range mean are one `vrcpps` Newton step. The decision's
    /// first class mean also reads lanes 169..1325 of a buffer the
    /// strategy load does not write, and no earlier store in that
    /// frame writes them either. This prefix is not established as
    /// the stored row.
    /// This test still passes one sum as both quotient arguments.
    /// `go` uses the zero-tail pair instead.
    #[test]
    fn facing_call_row_after_one_player_zero_pass() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../re/bin/pf_tables.dat");
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        let plane = derived_plane(&raw).unwrap();
        let ones_range = vec![1f32; NUM_COMBOS];
        let mean = fold_class_mean(&ones_range);
        assert_eq!(
            mean[0].to_bits(),
            crate::avx_approx::rcp_unfused_scale(6.0, 6.0).to_bits()
        );
        assert_ne!(mean[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(mean[168], 1.0);
        let ones = [1f32; CLASSES];
        let (arg3, arg4) = matchup_products(&ones, &ones, &plane);
        assert_eq!(arg4[0], 7350.0);
        assert_eq!(arg4[1], 4900.0);
        let call_g1 = terminal_equal(100, 0, 0, &arg3, &arg4);
        let fold_g1 = terminal_unequal(0, 50, 100, 0, 0, &arg4);
        assert_eq!(call_g1[3], 100.0 * arg3[3] + 100.0 * (arg3[3] - arg4[3]));
        assert_eq!(fold_g1[3], arg4[3] * -50.0);
        assert_ne!(call_g1[3], fold_g1[3]);

        let init = strategy_rows(2, CLASSES, true);
        assert_eq!(init[0], 1.0);
        assert_eq!(init[1], 0.5);
        let mut strategy = vec![0f32; CLASSES * 2];
        strategy[..CLASSES].copy_from_slice(&init);
        for lane in 0..CLASSES {
            strategy[CLASSES + lane] = (1.0 - init[lane]).max(0.0);
        }
        let mut group1 = Vec::with_capacity(CLASSES * 2);
        group1.extend_from_slice(&call_g1);
        group1.extend_from_slice(&fold_g1);
        let mut group2 = Vec::with_capacity(CLASSES * 2);
        group2.extend_from_slice(&arg4);
        group2.extend_from_slice(&arg4);
        let gates = [0u8; CLASSES];
        let pot = acting_pot_term(50, 100, 0, 0);
        assert_eq!(pot, 150.0);
        let den: f32 = arg4.iter().sum();
        assert!(den > 0.0);
        let stored =
            stored_acting_rows(&strategy, &group1, &group2, &gates, pot, 0.2, den, den).unwrap();
        assert_eq!(stored.len(), CLASSES);

        let ratio = den / den;
        let factor = (ratio / (ratio + 0.02)) * 1.02 * 0.1;
        for lane in 0..CLASSES {
            let s0 = init[lane];
            let fold0 = (1.0 - s0).max(0.0);
            let baseline = s0 * call_g1[lane] + fold0 * fold_g1[lane];
            let diff = call_g1[lane] - baseline;
            let other = fold_g1[lane] - baseline;
            let pos = diff.max(0.0) + other.max(0.0);
            let mut call_s = s0;
            let mut fold_s = fold0;
            if pos != 0.0 && !pos.is_nan() {
                if diff > 0.001 {
                    call_s += 0.2 * (1.0 - call_s);
                } else if diff < -0.001 {
                    call_s *= 0.8;
                }
                if other > 0.001 {
                    fold_s += 0.2 * (1.0 - fold_s);
                } else if other < -0.001 {
                    fold_s *= 0.8;
                }
                let block2 = s0 * arg4[lane] + fold0 * arg4[lane];
                let scale = 1.0 / (block2 * pot);
                for (s, centered) in [(&mut call_s, diff), (&mut fold_s, other)] {
                    let product = centered * scale;
                    if product < -0.005 {
                        *s += (product * factor).max(-0.001);
                    }
                }
                let mut sum = 0f32;
                for s in [&mut call_s, &mut fold_s] {
                    if *s < 5e-5 {
                        *s = 0.0;
                    } else {
                        sum += *s;
                    }
                }
                call_s *= 1.0 / sum;
            }
            assert!(call_s.is_finite());
            assert_eq!(stored[lane], call_s);
        }
        assert_ne!(stored[7], 0.5);
        assert_eq!(init[0], 1.0);
        assert_eq!((1.0 - init[0]).max(0.0), 0.0);
    }

    /// The next pass reads the stored call row and rebuilds the fold as
    /// `max(0, 1 - call)`. Regrets are the new `value - baseline`, not an
    /// add into the previous pass. The step is still 0.2. This test still
    /// passes one sum as both quotient arguments.
    #[test]
    fn facing_call_row_after_two_passes_rebuilds_the_omitted_row() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../re/bin/pf_tables.dat");
        let Ok(raw) = std::fs::read(&path) else {
            return;
        };
        let plane = derived_plane(&raw).unwrap();
        let ones_range = vec![1f32; NUM_COMBOS];
        let mean = fold_class_mean(&ones_range);
        assert_eq!(
            mean[0].to_bits(),
            crate::avx_approx::rcp_unfused_scale(6.0, 6.0).to_bits()
        );
        assert_ne!(mean[0].to_bits(), 1.0f32.to_bits());
        assert_eq!(mean[168], 1.0);
        let ones = [1f32; CLASSES];
        let (arg3, arg4) = matchup_products(&ones, &ones, &plane);
        let call_g1 = terminal_equal(100, 0, 0, &arg3, &arg4);
        let fold_g1 = terminal_unequal(0, 50, 100, 0, 0, &arg4);
        let init = strategy_rows(2, CLASSES, true);
        let mut strategy = vec![0f32; CLASSES * 2];
        strategy[..CLASSES].copy_from_slice(&init);
        for lane in 0..CLASSES {
            strategy[CLASSES + lane] = (1.0 - init[lane]).max(0.0);
        }
        let mut group1 = Vec::with_capacity(CLASSES * 2);
        group1.extend_from_slice(&call_g1);
        group1.extend_from_slice(&fold_g1);
        let mut group2 = Vec::with_capacity(CLASSES * 2);
        group2.extend_from_slice(&arg4);
        group2.extend_from_slice(&arg4);
        let gates = [0u8; CLASSES];
        let pot = acting_pot_term(50, 100, 0, 0);
        let den: f32 = arg4.iter().sum();
        let stored =
            stored_acting_rows(&strategy, &group1, &group2, &gates, pot, 0.2, den, den).unwrap();
        let mut second = vec![0f32; CLASSES * 2];
        second[..CLASSES].copy_from_slice(&stored);
        for lane in 0..CLASSES {
            second[CLASSES + lane] = (1.0 - stored[lane]).max(0.0);
        }
        let stored2 =
            stored_acting_rows(&second, &group1, &group2, &gates, pot, 0.2, den, den).unwrap();
        assert_eq!(stored2.len(), CLASSES);
        assert_ne!(stored2[7], stored[7]);
        let ratio = den / den;
        let factor = (ratio / (ratio + 0.02)) * 1.02 * 0.1;
        for lane in 0..CLASSES {
            let s0 = stored[lane];
            let fold0 = (1.0 - s0).max(0.0);
            let baseline = s0 * call_g1[lane] + fold0 * fold_g1[lane];
            let diff = call_g1[lane] - baseline;
            let other = fold_g1[lane] - baseline;
            let pos = diff.max(0.0) + other.max(0.0);
            let mut call_s = s0;
            let mut fold_s = fold0;
            if pos != 0.0 && !pos.is_nan() {
                if diff > 0.001 {
                    call_s += 0.2 * (1.0 - call_s);
                } else if diff < -0.001 {
                    call_s *= 0.8;
                }
                if other > 0.001 {
                    fold_s += 0.2 * (1.0 - fold_s);
                } else if other < -0.001 {
                    fold_s *= 0.8;
                }
                let block2 = s0 * arg4[lane] + fold0 * arg4[lane];
                let scale = 1.0 / (block2 * pot);
                for (s, centered) in [(&mut call_s, diff), (&mut fold_s, other)] {
                    let product = centered * scale;
                    if product < -0.005 {
                        *s += (product * factor).max(-0.001);
                    }
                }
                let mut sum = 0f32;
                for s in [&mut call_s, &mut fold_s] {
                    if *s < 5e-5 {
                        *s = 0.0;
                    } else {
                        sum += *s;
                    }
                }
                call_s *= 1.0 / sum;
            }
            assert!(call_s.is_finite());
            assert_eq!(stored2[lane], call_s);
        }
    }

    /// A street-0 decision print repeats `row[class[combo]]` across the
    /// 1326 combos. The last line is the rebuilt omitted row. The payload
    /// does not keep that row. `show_strategy` on a street-0 decision prints
    /// that scatter.
    #[test]
    fn street0_print_repeats_the_loaded_row_by_class() {
        let init = strategy_rows(2, CLASSES, true);
        let mut call_line = [0f32; NUM_COMBOS];
        let mut fold_line = [0f32; NUM_COMBOS];
        let mut class_count = [0u16; CLASSES];
        for combo in 0..NUM_COMBOS {
            let class = pio_class(combo);
            class_count[class] += 1;
            call_line[combo] = init[class];
            fold_line[combo] = (1.0 - init[class]).max(0.0);
        }
        assert_eq!(class_count.iter().sum::<u16>(), NUM_COMBOS as u16);
        assert_eq!(class_count[0], 6);
        assert_eq!(class_count[1], 4);
        assert_eq!(class_count[2], 12);
        let aa: Vec<usize> = (0..NUM_COMBOS).filter(|&i| pio_class(i) == 0).collect();
        let suited: Vec<usize> = (0..NUM_COMBOS).filter(|&i| pio_class(i) == 1).collect();
        assert!(aa
            .iter()
            .all(|&i| call_line[i] == 1.0 && fold_line[i] == 0.0));
        assert!(suited
            .iter()
            .all(|&i| call_line[i] == 0.5 && fold_line[i] == 0.5));
        assert_ne!(call_line[aa[0]], call_line[suited[0]]);
        assert_eq!(class_count[168], 6);

        let mut stored = vec![0.5f32; CLASSES];
        stored[7] = 0.3;
        let mut printed = [0f32; NUM_COMBOS];
        let mut omitted = [0f32; NUM_COMBOS];
        for combo in 0..NUM_COMBOS {
            let class = pio_class(combo);
            printed[combo] = stored[class];
            omitted[combo] = (1.0 - stored[class]).max(0.0);
        }
        assert_eq!(stored.len(), CLASSES);
        assert_eq!(printed.len(), NUM_COMBOS);
        let hand7: Vec<usize> = (0..NUM_COMBOS).filter(|&i| pio_class(i) == 7).collect();
        assert!(hand7.len() > 1);
        assert!(hand7
            .iter()
            .all(|&i| printed[i] == 0.3 && omitted[i] == 0.7));
        assert_ne!(printed[hand7[0]], omitted[hand7[0]]);
    }

    /// Type 0 or 1, bit `0x2000` clear, in the scratch filled before the
    /// product. Source rows are packed at `width`. The last scratch row is
    /// `max(0, 1 - sum)` after every subtraction, not inside it.
    fn omitted_flag0_row(prefix: &[f32], width: usize) -> Vec<f32> {
        assert!(width > 0 && prefix.len().is_multiple_of(width));
        omitted_row(prefix, width)
    }

    #[test]
    fn omitted_flag0_row_clamps_after_the_whole_prefix() {
        let two = strategy_rows(2, CLASSES, true);
        let omitted = omitted_flag0_row(&two, CLASSES);
        assert_eq!(omitted[0], 0.0);
        assert_eq!(omitted[1], 0.5);
        let four = strategy_rows(4, CLASSES, true);
        assert_eq!(four.len(), 3 * CLASSES);
        let omitted = omitted_flag0_row(&four, CLASSES);
        assert_eq!(omitted[1], 0.25);
        assert_eq!(omitted[0], (1.0 - 3.0 * (1.0 / 3.0f32)).max(0.0));
        assert_eq!(omitted_flag0_row(&[1.5], 1), vec![0.0]);
        assert_eq!(omitted_flag0_row(&[0.25, 0.25], 1), vec![0.5]);

        let mut strategy = four.clone();
        strategy.extend_from_slice(&omitted);
        let zeros = vec![0f32; CLASSES * 4];
        let gates = [0u8; CLASSES];
        let stored =
            stored_acting_rows(&strategy, &zeros, &zeros, &gates, 150.0, 0.2, 1.0, 1.0).unwrap();
        assert_eq!(stored, four);
    }

    #[test]
    fn step_schedule_matches_the_fresh_mode_one_blend() {
        assert_eq!(schedule_step(0.0, 1, 1.0, 1), 0.2);
        assert_eq!(schedule_step(-0.0, 1, 1.0, 1), 0.2);
        assert_eq!(schedule_step(f32::NAN, 1, 1.0, 1), 0.2);
        assert_eq!(schedule_step(0.2, 1, 1.0, 20), 0.2);
        assert_eq!(schedule_step(0.2, 1, 1.0, 21), 0.1);
        assert_eq!(schedule_step(0.2, 1, 1.0, 41), 0.05);
        assert_eq!(schedule_step(0.2, 1, 1.0, 150), f32::from_bits(0x3c23_d70a));
        assert_eq!(schedule_step(0.2, 1, 1.0, 151), f32::from_bits(0x3bf5_c28f));
        assert_eq!(schedule_step(0.2, 1, 1.0, 201), 1.0 / 201.0);
        assert_eq!(schedule_step(0.0, 0, 1.0, 1), 1.0);
        assert!(!reaches_accuracy(0, 0));
        assert!(!reaches_accuracy(0, 24));
        assert!(reaches_accuracy(0, 25));
        assert!(reaches_accuracy(24, 0));
        assert!(reaches_accuracy(24, 25));
        assert!(!reaches_accuracy(25, 26));
        assert_eq!(step_limit(0, 0), 0);
        assert_eq!(step_limit(0, 24), 24);
        assert_eq!(step_limit(0x7fff_fffe, 0), 0x7fff_fffe);
        assert_eq!(step_limit(0x7fff_fffe, 1), 0x7fff_ffff);
    }

    /// Uniform ranges. The zero-tail quotient of rows 0 and 1 is not `den/den`.
    /// `acting_lane` reads that quotient only when a centered product is below
    /// `-0.005`. On this facing-call tree every such product saturates the
    /// `-0.001` add for both quotients, so the stored prefix matches the
    /// forced-ratio row. Player 1 does not write the type-0 row. A 169-prefix
    /// of ones has class mean 0 on classes 0..79.
    #[test]
    // Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
    #[allow(clippy::neg_cmp_op_on_partial_ord)]
    fn zero_tail_quotient_leaves_the_uniform_row_unchanged() {
        let mut prefix = vec![0f32; NUM_COMBOS];
        prefix[..CLASSES].fill(1.0);
        let mean = fold_class_mean(&prefix);
        assert!(mean[..80].iter().all(|&v| v == 0.0));
        assert!(mean[168] > 0.0);

        let Some(plane) = load_plane() else {
            return;
        };
        let mut schematic = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(crate::preflop::insert(&mut schematic, &[100], 400), 0);
        let mut root = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        crate::preflop::clone_schematic(&mut root, &schematic);
        finish_street0(&mut root, 0);
        assert_eq!(root.flags & 0x2020, 0x2020);
        let decision = &root.kids.as_ref().unwrap()[0];
        assert_eq!(decision.ty, 0);
        assert_eq!(decision.width, 0xa9);
        assert_eq!(decision.flags & 0x2000, 0);
        assert_eq!(decision.strat[0], 1.0);
        assert_eq!(decision.strat[1], 0.5);
        let init = loaded_rows(decision).unwrap();
        let ones_range = vec![1f32; NUM_COMBOS];
        let ip_mean = fold_class_mean(&ones_range);
        let ones = [1f32; CLASSES];
        let (arg3, arg4) = matchup_products(&ones, &ip_mean, &plane);
        let call_g1 = terminal_equal(100, 0, 0, &arg3, &arg4);
        let fold_g1 = terminal_unequal(0, 50, 100, 0, 0, &arg4);
        let mut group1 = Vec::with_capacity(CLASSES * 2);
        group1.extend_from_slice(&call_g1);
        group1.extend_from_slice(&fold_g1);
        let mut group2 = Vec::with_capacity(CLASSES * 2);
        group2.extend_from_slice(&arg4);
        group2.extend_from_slice(&arg4);
        let player_mean = zero_tail_mean(&init[..CLASSES]);
        let other_mean = zero_tail_mean(&init[CLASSES..2 * CLASSES]);
        let den = arg4_sum(&player_mean, &other_mean);
        let num = arg4_sum(&player_mean, &ip_mean);
        assert_ne!(num, den);
        let gates = [0u8; CLASSES];
        let pot = acting_pot_term(50, 100, 0, 0);
        let expected =
            stored_acting_rows(&init, &group1, &group2, &gates, pot, 0.2, num, den).unwrap();
        let forced =
            stored_acting_rows(&init, &group1, &group2, &gates, pot, 0.2, den, den).unwrap();
        let (regrets, baseline, block2) = acting_child_sums(&init, &group1, &group2).unwrap();
        assert_eq!(regrets.len(), 2);
        let factor_num = (num / den / (num / den + 0.02)) * 1.02 * 0.1;
        let factor_den = (1.0f32 / 1.02) * 1.02 * 0.1;
        let mut fired = false;
        for lane in 0..CLASSES {
            if !(block2[lane] > 0.01) {
                continue;
            }
            let mut pos = 0f32;
            let mut centered = [0f32; 2];
            for (child, row) in regrets.iter().enumerate() {
                let diff = row[lane] - baseline[lane];
                centered[child] = diff;
                pos += diff.max(0.0);
            }
            if pos == 0.0 || pos.is_nan() {
                continue;
            }
            let scale = 1.0 / (block2[lane] * pot);
            for value in centered {
                let product = value * scale;
                if product < -0.005 {
                    fired = true;
                    let add_num = (product * factor_num).max(-0.001);
                    let add_den = (product * factor_den).max(-0.001);
                    assert_eq!(
                        add_num, add_den,
                        "lane {lane} product {product} factors {factor_num} {factor_den}"
                    );
                }
            }
        }
        assert!(fired);
        assert_eq!(expected, forced);

        let ones = ones_range;
        let mut tree = Street0Tree {
            root,
            oop: ones.clone(),
            ip: ones,
            iter: 0,
            step: 0.0,
        };
        assert!(super::walk(
            &mut tree.root,
            &[0.0; CLASSES],
            &tree.oop,
            &tree.ip,
            0,
            0.2,
            &plane
        )
        .is_some());
        let stored = tree.root.kids.as_ref().unwrap()[0].strat.clone();
        assert_eq!(stored, expected);
        assert!(super::walk(
            &mut tree.root,
            &[0.0; CLASSES],
            &tree.oop,
            &tree.ip,
            1,
            0.2,
            &plane
        )
        .is_some());
        assert_eq!(tree.root.kids.as_ref().unwrap()[0].strat, stored);

        let mut once = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        crate::preflop::clone_schematic(&mut once, &schematic);
        finish_street0(&mut once, 0);
        let mut once = Street0Tree {
            root: once,
            oop: tree.oop.clone(),
            ip: tree.ip.clone(),
            iter: 0,
            step: 0.0,
        };
        assert!(run_passes(&mut once, 0, 1, 1.0, &plane));
        assert_eq!(once.iter, 1);
        assert_eq!(once.step, 0.2);
        assert_eq!(once.root.kids.as_ref().unwrap()[0].strat, expected);
        assert_eq!(once.root.flags & (1 << 39), 1 << 39);

        let mut off = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        crate::preflop::clone_schematic(&mut off, &schematic);
        finish_street0(&mut off, 2);
        assert_eq!(off.flags & 0x2000, 0);
        assert_eq!(off.flags & 0x20, 0x20);
    }

    /// Bit 0 is tested after the children. The set edge does not run the
    /// smoother, and the three copies leave the entry rows. A positive
    /// child count does not read bit 7, so that node matches the open walk.
    #[test]
    fn locked_decision_keeps_the_entry_rows() {
        let Some(plane) = load_plane() else {
            return;
        };
        let mut schematic = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(crate::preflop::insert(&mut schematic, &[100], 400), 0);
        let build = |schematic: &crate::preflop::PfNode| {
            let mut root = crate::preflop::alloc_type4([50, 100, 0, 0, 0, 0, 0, 0, 0]);
            crate::preflop::clone_schematic(&mut root, schematic);
            finish_street0(&mut root, 0);
            root
        };
        let ones = vec![1f32; NUM_COMBOS];
        let mut locked = Street0Tree {
            root: build(&schematic),
            oop: ones.clone(),
            ip: ones.clone(),
            iter: 0,
            step: 0.0,
        };
        let init = locked.root.kids.as_ref().unwrap()[0].strat.clone();
        locked.root.kids.as_mut().unwrap()[0].flags |= 0x80;
        assert!(super::walk(
            &mut locked.root,
            &[0.0; CLASSES],
            &locked.oop,
            &locked.ip,
            0,
            0.2,
            &plane
        )
        .is_some());

        let mut open = Street0Tree {
            root: build(&schematic),
            oop: ones.clone(),
            ip: ones.clone(),
            iter: 0,
            step: 0.0,
        };
        assert!(super::walk(
            &mut open.root,
            &[0.0; CLASSES],
            &open.oop,
            &open.ip,
            0,
            0.2,
            &plane
        )
        .is_some());
        let moved = open.root.kids.as_ref().unwrap()[0].strat.clone();
        assert_ne!(moved, init);
        assert_eq!(locked.root.kids.as_ref().unwrap()[0].strat, moved);

        let mut held = Street0Tree {
            root: build(&schematic),
            oop: ones.clone(),
            ip: ones,
            iter: 0,
            step: 0.0,
        };
        held.root.kids.as_mut().unwrap()[0].flags = 1;
        assert!(super::walk(
            &mut held.root,
            &[0.0; CLASSES],
            &held.oop,
            &held.ip,
            0,
            0.2,
            &plane
        )
        .is_some());
        assert_eq!(held.root.kids.as_ref().unwrap()[0].strat, init);
        assert!(super::walk(
            &mut held.root,
            &[0.0; CLASSES],
            &held.oop,
            &held.ip,
            1,
            0.2,
            &plane
        )
        .is_some());
        assert_eq!(held.root.kids.as_ref().unwrap()[0].strat, init);
        held.root.kids.as_mut().unwrap()[0].flags &= !1;
        assert!(super::walk(
            &mut held.root,
            &[0.0; CLASSES],
            &held.oop,
            &held.ip,
            0,
            0.2,
            &plane
        )
        .is_some());
        assert_eq!(held.root.kids.as_ref().unwrap()[0].strat, moved);
    }
}
