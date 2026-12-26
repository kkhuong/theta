use super::*;

/// Row for `iterate_v4_large`. Two through sixteen use the callees.
/// Seventeen or more use the same plane layout in the inline body.
///
/// `(3A - 2)` planes of `n` floats: front actions `0..A-2`, running `x` for
/// every action, then anchor actions `0..A-2`. The last action is
/// `max(1 - sum, 0)` and is not stored. A fresh row is front = anchor =
/// `1/A` and `x` = 0, the fill of `0x1401977f0`.
#[derive(Clone, Debug)]
pub struct V4Large {
    pub planes: Vec<f32>,
}

/// `set_equal_strats` on a built `v4_large` tree (`0x1401977f0`).
///
/// A decision with fewer than two actions is left alone. Otherwise `x`
/// is set to 0 on every lane below the width. A locked node stops there.
/// An unlocked node writes f32 `1/n` into the front and the anchor of
/// those lanes, and into every action of `strat_sum`. A combo mask writes
/// that pair only where the byte is 0; a nonzero byte keeps the front,
/// the anchor, and `strat_sum`, and `x` is still 0. On a river the lane
/// is the strength position, so a live combo whose index is past 1080 is
/// still written. A blocked combo is not a lane. A missing row for two
/// through sixteen actions is the fresh `1/n` fill. Seventeen or more
/// actions have no planes; only `strat_sum` changes.
pub fn v4l_set_equal_tree(node: &mut Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            v4l_equal_action(a, a_pio, &hands[a.player]);
            for child in &mut a.children {
                v4l_set_equal_tree(child, pio, hands);
            }
        }
        Node::Chance(c) => {
            for child in c.children_mut().iter_mut() {
                v4l_set_equal_tree(child, pio, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

pub(crate) fn v4l_zero_x(planes: &mut [f32], n_act: usize, n: usize, h: usize) {
    for k in 0..n_act {
        planes[(n_act - 1 + k) * n + h] = 0.0;
    }
}

pub(crate) fn v4l_write_ends(planes: &mut [f32], n_act: usize, n: usize, h: usize, share: f32) {
    for k in 0..n_act - 1 {
        planes[k * n + h] = share;
        planes[(2 * n_act - 1 + k) * n + h] = share;
    }
}

/// `0x1401960c0`, the bit-30 tail of `set_strategy`.
///
/// Source rows `0 .. n-2` are stored as f32 on the front and again on the
/// anchor. The running `x` planes stay. The last action is not a plane:
/// `strat_sum` gets the source fronts and `1 - sum` with no floor. A lane
/// at or past the width stores nothing and returns false. On a river the
/// lane is the strength position. A missing row stores nothing.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4l_set_strategy_pack(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
    h: usize,
    raw: &[f32],
) -> bool {
    let n_act = a.actions.len();
    if n_act < 2 || raw.len() != n_act || h >= hands.len() {
        return false;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return false;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return false;
    }
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let lane = if a.board.len() == 5 {
        river_strength_pos(&a.board)[combo] as usize
    } else {
        combo
    };
    if lane >= width {
        return false;
    }
    let expect = (3 * n_act - 2) * n;
    let n_front = n_act - 1;
    let mut sum = 0.0f32;
    {
        let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
            return false;
        };
        if row.planes.len() != expect {
            return false;
        }
        for k in 0..n_front {
            let v = raw[k];
            row.planes[k * n + h] = v;
            row.planes[(2 * n_act - 1 + k) * n + h] = v;
            sum += v;
        }
    }
    for k in 0..n_front {
        a.strat_sum[k * n + h] = raw[k];
    }
    a.strat_sum[n_front * n + h] = 1.0 - sum;
    true
}

/// Action-0 lanes `0..168` of the bit-30 expand.
///
/// `0x140198040` copies anchor row 0 into destination row 0. Lanes below
/// the width start at the `1/n` fill. Each acting hand then overwrites its
/// lane: the combo index, or the strength position on a river. Lanes at
/// or past the width stay 0. Seventeen or more actions, and a missing
/// plane, return `None`.
pub fn v4l_action0_class_lanes(
    a: &theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<[f32; 169]> {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if a.player > 1 {
        return None;
    }
    let row = a_pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    let n_planes = 3 * n_act - 2;
    if n == 0 || row.planes.len() != n_planes * n {
        return None;
    }
    let share = 1.0 / n_act as f32;
    let mut lanes = [0.0f32; 169];
    let filled = width.min(169);
    for lane in lanes.iter_mut().take(filled) {
        *lane = share;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let anchor = (2 * n_act - 1) * n;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width || at >= 169 {
            continue;
        }
        lanes[at] = row.planes[anchor + h];
    }
    Some(lanes)
}

/// Anchor rows `0x140198040` copies when the child count is above 1.
///
/// Those rows are `2 * count - 1` through `3 * count - 3`. Each stored
/// lane has to be finite: the reach multiply is `0 * lane`, and `0 * NaN`
/// is NaN. Seventeen or more actions are not this plane block.
pub fn v4l_anchors_finite(a: &theta_postflop::tree::ActionNode, a_pio: &PioSlot) -> bool {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return false;
    }
    let Some(row) = a_pio.as_ref().and_then(|p| p.v4_large.as_ref()) else {
        return false;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.is_empty() || row.planes.len() % n_planes != 0 {
        return false;
    }
    let n = row.planes.len() / n_planes;
    let start = (2 * n_act - 1) * n;
    row.planes[start..].iter().all(|v| v.is_finite())
}

/// `+0 / dot` of the bit-30 expand, the divisor `0x14003be60` returns.
///
/// Count above 1 jumps to `0x140198040`. Destination row 0 is anchor 0.
/// Two actions store `1 - anchor` on row 1, or 0 when that anchor is
/// ordered and greater than 1. Three or more actions store anchor 1 on
/// row 1. Lanes below the width start at the `1/n` fill. Streets 3 and
/// 4 mask by the deal record and streets of 5 gather. The reach product
/// is +0 only while every copied anchor is finite, so a non-finite
/// anchor returns `None`.
pub fn v4l_line_quotient(
    a: &theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 && n_board != 5 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if a.player > 1 || !v4l_anchors_finite(a, a_pio) {
        return None;
    }
    let row = a_pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    let n_planes = 3 * n_act - 2;
    if n == 0 || row.planes.len() != n_planes * n {
        return None;
    }
    let share = 1.0 / n_act as f32;
    // `vcmpnltss` imm 5 keeps `1 - sum` when the sum is at most 1 or NaN.
    let complement = |sum: f32| -> f32 {
        if sum > 1.0 {
            0.0
        } else {
            1.0 - sum
        }
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = share;
        plane1[i] = if n_act == 2 { complement(share) } else { share };
    }
    let strength = (n_board == 5).then(|| river_strength_pos(&a.board));
    let anchor0 = (2 * n_act - 1) * n;
    let anchor1 = 2 * n_act * n;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width {
            continue;
        }
        let a0 = row.planes[anchor0 + h];
        plane0[at] = a0;
        if n_act == 2 {
            plane1[at] = complement(a0);
        } else {
            plane1[at] = row.planes[anchor1 + h];
        }
    }
    if n_board == 5 {
        let mut live = [false; NUM_COMBOS];
        for side in hands {
            for &(c1, c2) in side {
                live[combo_index(c1, c2)] = true;
            }
        }
        let order = river_published_order(&a.board, &live);
        if order.is_empty() {
            // Pio divides 0 by 0 here: a NaN (`f32::NAN` is what the compiler folded `0.0f32 / 0.0f32` to; clippy's
            // eq_op denies the division, CI's lint job).
            return Some(f64::from(f32::NAN));
        }
        let mut sum = 0.0f32;
        let mut bins = [0.0f32; NUM_CARDS];
        let mut g0 = Vec::with_capacity(order.len());
        let mut g1 = Vec::with_capacity(order.len());
        for &combo in &order {
            let i = combo as usize;
            let w = plane1[i];
            g0.push(plane0[i]);
            g1.push(w);
            sum += w;
            let (hi, lo) = combo_cards(i);
            bins[hi as usize] += w;
            bins[lo as usize] += w;
        }
        let mut dot = 0.0f32;
        for (k, &combo) in order.iter().enumerate() {
            let (hi, lo) = combo_cards(combo as usize);
            let m = sum + g1[k] - bins[hi as usize] - bins[lo as usize];
            dot += g0[k] * m;
        }
        return Some(f64::from(0.0f32 / dot));
    }
    let mut selected = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            if a.board.contains(&c1) || a.board.contains(&c2) {
                continue;
            }
            selected[combo_index(c1, c2)] = true;
        }
    }
    let mut sum = 0.0f32;
    let mut bins = [0.0f32; NUM_CARDS];
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let w = plane1[i];
        sum += w;
        let (hi, lo) = combo_cards(i);
        bins[hi as usize] += w;
        bins[lo as usize] += w;
    }
    let mut dot = 0.0f32;
    for i in 0..NUM_COMBOS {
        if !selected[i] {
            continue;
        }
        let (hi, lo) = combo_cards(i);
        let m = sum + plane1[i] - bins[hi as usize] - bins[lo as usize];
        dot += plane0[i] * m;
    }
    Some(f64::from(0.0f32 / dot))
}

/// Lane count from `0x1400b75c0` after `0x140198040` expands `*(node)`.
///
/// The two planes are destination rows 0 and 1. A lane counts unless both
/// are `+0`. Two actions store `1 - anchor` on row 1, so every lane below
/// the width counts. Three or more actions store anchor 1 on row 1. Lanes
/// below the width start at the `1/n` fill, and a hand drops out only when
/// both of its anchors are `+0`. The expand zeros lanes from the width
/// through 1325, and those do not count.
pub fn v4l_diff_lane_count(
    a: &theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let n_act = a.actions.len();
    let width_i = hand_width(&a.board);
    if width_i <= 0 || !(2..=16).contains(&n_act) || a.player > 1 {
        return None;
    }
    let width = width_i as usize;
    let row = a_pio.as_ref().and_then(|p| p.v4_large.as_ref())?;
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || row.planes.len() != (3 * n_act - 2) * n {
        return None;
    }
    if n_act == 2 {
        return Some(width as u32);
    }
    let mut zero = vec![false; width];
    let anchor0 = (2 * n_act - 1) * n;
    let anchor1 = 2 * n_act * n;
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width {
            continue;
        }
        let a0 = row.planes[anchor0 + h];
        let a1 = row.planes[anchor1 + h];
        zero[at] = a0 == 0.0 && a1 == 0.0;
    }
    let dead = zero.iter().filter(|z| **z).count();
    Some((width - dead) as u32)
}

pub(crate) fn v4l_equal_action(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
) {
    let n_act = a.actions.len();
    if n_act < 2 {
        return;
    }
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let share = 1.0 / n_act as f32;
    // Held apart from the v4 rows written below (both are in `a_pio`).
    let mask_owned = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    // Lane 0..width-1. A river lane is the strength position, not the
    // combo index, so a live king past 1080 is still inside the width.
    let lane = |idx: usize| -> Option<usize> {
        let at = strength
            .as_ref()
            .map(|pos| pos[idx] as usize)
            .unwrap_or(idx);
        (at < width).then_some(at)
    };
    let open_lane = |at: usize| -> bool {
        match mask {
            None => true,
            Some(bytes) => bytes.get(at).copied().unwrap_or(1) == 0,
        }
    };
    if a.locked {
        if (2..=16).contains(&n_act) {
            if let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) {
                if row.planes.len() == (3 * n_act - 2) * n {
                    for (h, &(c1, c2)) in hands.iter().enumerate() {
                        if lane(combo_index(c1, c2)).is_some() {
                            v4l_zero_x(&mut row.planes, n_act, n, h);
                        }
                    }
                }
            }
        }
        return;
    }
    if (2..=16).contains(&n_act) && a_pio.as_ref().is_none_or(|p| p.v4_large.is_none()) {
        a_pio.get_or_insert_with(Default::default).v4_large = Some(Box::new(v4l_fresh(n, n_act)));
    }
    if (2..=16).contains(&n_act) {
        if let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) {
            if row.planes.len() == (3 * n_act - 2) * n {
                for (h, &(c1, c2)) in hands.iter().enumerate() {
                    let Some(at) = lane(combo_index(c1, c2)) else {
                        continue;
                    };
                    v4l_zero_x(&mut row.planes, n_act, n, h);
                    if open_lane(at) {
                        v4l_write_ends(&mut row.planes, n_act, n, h, share);
                    }
                }
            }
        }
    }
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let Some(at) = lane(combo_index(c1, c2)) else {
            continue;
        };
        if !open_lane(at) {
            continue;
        }
        for k in 0..n_act {
            a.strat_sum[k * n + h] = share;
        }
    }
}

/// Scale, mix, and whether the anchor stays at its fill.
///
/// `t < 30` uses scale `0.24`, mix 0, and the frozen callees. Ordered
/// `t == 30` uses scale `0.24` and mix `1`, so each stored anchor becomes
/// the front `p`. `30 < t < 30.5` uses scale `0.12` and the same mix `1`.
/// `t >= 30.5` uses scale `0.12` and mix `6/t`. Two, three, and four
/// actions add the constant `0.01/A` only while the anchor is frozen.
/// At `t == 30` that addend is `0.01` times the anchor still holding the
/// fill, and the store then replaces the anchor. Five through sixteen
/// add `0.01 * anchor` on every visit.
pub(crate) fn v4l_slots(t: f32) -> (f32, f32, bool) {
    let scale_24 = f32::from_bits(0x3e75c28f);
    let scale_12 = f32::from_bits(0x3df5c28f);
    if t > 30.0 {
        if t >= 30.5 {
            (scale_12, f32::from_bits(0x40c00000) / t, false)
        } else {
            (scale_12, 1.0, false)
        }
    } else if t == 30.0 {
        (scale_24, 1.0, false)
    } else {
        (scale_24, 0.0, true)
    }
}

pub(crate) fn v4l_fresh(n: usize, n_act: usize) -> V4Large {
    let n_planes = 3 * n_act - 2;
    let mut planes = vec![0.0; n_planes * n];
    let share = 1.0 / n_act as f32;
    for a in 0..n_act - 1 {
        for h in 0..n {
            planes[a * n + h] = share;
            planes[(2 * n_act - 1 + a) * n + h] = share;
        }
    }
    V4Large { planes }
}

/// Second return is the arg2 plane a zero sixth dword stores.
///
/// The acting arm passes one buffer to every child and only the first
/// child has a zero sixth, so the strategy gate is that child's plane.
/// A terminal or a chance node stores the card-removal matchup of the
/// reach it was given. A non-acting decision stores the sum of its
/// children's planes (`0x14032ec10`, `0x14032f443`). A nonzero sixth
/// leaves the caller's buffer alone, which is `want_matchup == false`.
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn v4l_walk(
    g: &Tables,
    node: &mut Node,
    pio: &PioNodes,
    dead: &DeadActions,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: f32,
    rake: Rake,
    want_matchup: bool,
    iso: bool,
) -> (Vec<f64>, Vec<f64>) {
    let n_trav = g.hands[trav].len();
    if !matches!(node, Node::Action(a) if a.player == trav) && reach_o.iter().all(|&r| r == 0.0) {
        let m = if want_matchup {
            vec![0.0; n_trav]
        } else {
            Vec::new()
        };
        return (vec![0.0; n_trav], m);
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
            let m = fold_values(g, trav, reach_o, 1.0);
            let v = m.iter().map(|x| x * u).collect();
            let m = if want_matchup { m } else { Vec::new() };
            (v, m)
        }
        Node::Showdown {
            pot,
            invested,
            table,
            ..
        } => {
            let v = showdown_values(
                g,
                table,
                trav,
                reach_o,
                *pot - rake.taken(*pot, *invested),
                invested[trav],
            );
            let m = if want_matchup {
                fold_values(g, trav, reach_o, 1.0)
            } else {
                Vec::new()
            };
            (v, m)
        }
        Node::Chance(ch) => {
            let w = ch.weight;
            let cards = ch.cards.clone();
            // Runouts on all cores, summed in card order (same bits as one thread).
            let parts: Vec<Vec<f64>> = ch
                .children_mut()
                .par_iter_mut()
                .zip(cards.par_iter())
                .map(|(child, &c)| {
                    let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                    let (mut v, _) =
                        v4l_walk(g, child, pio, dead, trav, &rt, &ro, t, rake, false, iso);
                    for &h in &g.card_hands[trav][c as usize] {
                        v[h as usize] = 0.0;
                    }
                    v
                })
                .collect();
            let sum = parts.into_iter().fold(vec![0.0; n_trav], add);
            let v = sum.into_iter().map(|x| x * w).collect();
            let m = if want_matchup {
                fold_values(g, trav, reach_o, 1.0)
            } else {
                Vec::new()
            };
            (v, m)
        }
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            // `t < 6` with a per-action incentive vector is the inline body.
            // `t >= 6` keeps the callees, which do not read `+0x530`.
            let incentive = if t < 6.0 {
                a.incentives()
                    .map(|v| v.to_vec())
                    .filter(|v| v.len() == n_act)
            } else {
                None
            };
            if n_act >= 2 && a_pio.as_ref().is_none_or(|p| p.v4_large.is_none()) {
                a_pio.get_or_insert_with(Default::default).v4_large =
                    Some(Box::new(v4l_fresh(n, n_act)));
                v4_play_held_rows(a, a_pio, &g.hands[p]);
            }
            // The acting callee's vector body uses `1 - sum` with no floor.
            // The non-acting reach split stores 0 once that sum passes 1.
            let dmask = dead_mask(dead, a.id, n_act);
            let mut strat = v4l_strategy(a_pio, n_act, n, p != trav);
            if p == trav {
                // The inline body rebuilds the last weight as `max(1 - sum, 0)`
                // (`0x14032fe6a`). The callees' vector body does not.
                if incentive.is_some() {
                    for h in 0..n {
                        let mut acc = 0.0f32;
                        for k in 0..n_act - 1 {
                            acc += strat[k * n + h];
                        }
                        strat[(n_act - 1) * n + h] = (1.0 - acc).max(0.0);
                    }
                }
                let fetch0 = want_matchup || incentive.is_some() || (!a.locked && n_act >= 2);
                // Children before the river on all cores, combined in child order afterwards:
                // the same bits as the one-thread walk.
                let par = a.board.len() < 5 && a.children.len() > 1;
                let one = |(i, child): (usize, &mut Node)| {
                    v4l_walk(
                        g,
                        child,
                        pio,
                        dead,
                        trav,
                        reach_t,
                        reach_o,
                        t,
                        rake,
                        i == 0 && fetch0,
                        iso,
                    )
                };
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                let mut gate = Vec::new();
                let mut vals: Vec<Vec<f64>> = Vec::with_capacity(parts.len());
                for (i, (v, m)) in parts.into_iter().enumerate() {
                    if i == 0 {
                        gate = m;
                    }
                    vals.push(v);
                }
                // `A > 1`, a nonzero `0x1404d9430`, and street 3 or 4 average
                // the child slab and the matchup before the incentive test.
                if n_act > 1 && gate.len() == n {
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut gate);
                } else if n_act > 1 {
                    let mut unused = vec![0.0; n];
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut unused);
                }
                if let Some(inc) = incentive.as_ref() {
                    if gate.len() == n {
                        for (i, va) in vals.iter_mut().enumerate() {
                            let bonus = inc[i];
                            for h in 0..n {
                                va[h] += f64::from((gate[h] as f32) * bonus);
                            }
                        }
                    }
                }
                if let Some(m) = dmask {
                    mask_dead_rows(&mut strat, m, n);
                }
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                if let Some(m) = dmask {
                    penalise_dead(&mut vals, m);
                }
                // A locked node stores this dot and skips the strategy
                // continuation. With the incentive bit clear, `-0x9298` is
                // zero and `je` at `0x1403300a8` is that skip. With the bit
                // set and `t < 6`, the shifted dot is stored at `0x140330230`
                // and the lock test at `0x140330236` skips only the store.
                if !a.locked && n_act >= 2 {
                    // A non-null combo mask enters the inline body for every
                    // action count (`jne` at `0x140331e80`). Seventeen or
                    // more reach that body with no mask (`jg` at
                    // `0x140331ed5`). The incentive bit with ordered `t < 6`
                    // falls into the same body: `jbe` at `0x14032f86c`
                    // compares `6/t` with `1.0` and is not taken. `t >= 6`
                    // never sets `incentive`.
                    if a_pio.as_ref().is_some_and(|p| p.combo_lock.is_some())
                        || n_act > 16
                        || incentive.is_some()
                    {
                        v4l_update_over(a, a_pio, &vals, g, reach_o, t, &gate);
                    } else if n_act <= 4 {
                        v4l_update(a, a_pio, &vals, g, reach_o, t, &gate);
                    } else {
                        v4l_update_wide(a, a_pio, &vals, g, reach_o, t, &gate);
                    }
                    if let Some(m) = dmask {
                        mask_dead_strategy(a, m, n);
                    }
                }
                let m = if want_matchup {
                    if gate.is_empty() {
                        vec![0.0; n_trav]
                    } else {
                        gate
                    }
                } else {
                    Vec::new()
                };
                (v, m)
            } else {
                let mut acc_m = if want_matchup {
                    vec![0.0; n_trav]
                } else {
                    Vec::new()
                };
                if let Some(m) = dmask {
                    mask_dead_rows(&mut strat, m, n);
                }
                let par = a.board.len() < 5 && a.children.len() > 1;
                let one = |(i, child): (usize, &mut Node)| {
                    let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                    v4l_walk(
                        g,
                        child,
                        pio,
                        dead,
                        trav,
                        reach_t,
                        &r,
                        t,
                        rake,
                        want_matchup,
                        iso,
                    )
                };
                let parts: Vec<(Vec<f64>, Vec<f64>)> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                let mut v = vec![0.0; n_trav];
                for (cv, m) in parts {
                    if want_matchup {
                        acc_m = add(std::mem::take(&mut acc_m), m);
                    }
                    v = add(v, cv);
                }
                (v, acc_m)
            }
        }
    }
}

pub(crate) fn v4l_strategy(a_pio: &PioSlot, n_act: usize, n: usize, clamp_last: bool) -> Vec<f32> {
    let mut s = vec![1.0 / n_act as f32; n_act * n];
    if n_act < 2 {
        return s;
    }
    let Some(row) = a_pio.as_ref().and_then(|p| p.v4_large.as_ref()) else {
        return s;
    };
    if row.planes.len() != (3 * n_act - 2) * n {
        return s;
    }
    for h in 0..n {
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            let w = row.planes[k * n + h];
            s[k * n + h] = w;
            acc += w;
        }
        let last = 1.0 - acc;
        s[(n_act - 1) * n + h] = if clamp_last { last.max(0.0) } else { last };
    }
    s
}

/// Store for two, three, and four actions.
///
/// Running `x` is `0.8 * old + 0.2 * d * d`. The square root sees `x + 0.01`.
/// While `t < 30` the anchor term is the constant `0.01/A` and the anchor
/// stays at `1/A`. At `t == 30`, and while `30 < t < 30.5`, the anchor
/// term is `0.01 * anchor` and each stored anchor becomes `p`. From
/// `t >= 30.5` each stored anchor becomes `mix * p + (1 - mix) * anchor`
/// with mix `6/t`. The last action and the last anchor are `1 - sum`,
/// the vector subtract at `0x14032a50c` and `0x14032aca1`. The scalar
/// tail's `max(1 - sum, 0)` runs only when the width word is below 8.
/// Width at least 8 writes every lane with raw `vrsqrtps` and `vrcpps`.
/// The main loop covers `0 .. width & !7`. The pass at `width - 8` is that
/// same body, masked to the lanes the main loop missed (`0x14032a45e`).
/// Width below 8 is the scalar Newton body. A river lane is the strength
/// position. A hand with no lane is not stored. A negative `q` is still
/// bit-logged: the vector body has no `q > 0` test. The front is stored
/// whenever the sum is finite and nonzero. Five through sixteen actions
/// use `v4l_update_wide`.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4l_update(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a_pio`).
    let frozen_mask = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if !(2..=4).contains(&n_act)
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, frozen) = v4l_slots(t);
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let frozen_add = match n_act {
        2 => f32::from_bits(0x3ba3d70a),
        3 => f32::from_bits(0x3b5a740e),
        _ => f32::from_bits(0x3b23d70a),
    };
    let div = match n_act {
        3 => f32::from_bits(0x3eaaaaab),
        4 => 0.25,
        _ => 0.5,
    };
    for h in 0..n {
        if !(gate[h] > 0.0)
            || v4_hand_frozen(
                frozen_mask.as_deref(),
                &g.hands[a.player],
                h,
                strength.as_ref(),
            )
        {
            continue;
        }
        let (c1, c2) = g.hands[a.player][h];
        let at = strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2));
        if at >= width {
            continue;
        }
        // `0x14032a43e`: width >= 8 keeps the raw body for every lane.
        let vector = width >= 8;
        let mut w = [0.0f32; 4];
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = 1.0 - acc;
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        let mut d = [0.0f32; 4];
        let mut x = [0.0f32; 4];
        for k in 0..n_act {
            d[k] = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            x[k] = c08 * row.planes[xi] + c02 * d[k] * d[k];
            row.planes[xi] = x[k];
        }
        let mut anchor = [0.0f32; 4];
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = 1.0 - asum;
        let mut adj = [0.0f32; 4];
        let mut sum = 0.0;
        for k in 0..n_act {
            let add = if frozen { frozen_add } else { c01 * anchor[k] };
            let y = if vector {
                rsqrt_raw(x[k] + c01)
            } else {
                rsqrt_approx(x[k] + c01)
            };
            let inner = 1.0 + scale * d[k] * y;
            let q = c099 * w[k] * inner + add;
            adj[k] = if vector {
                bitlog(q, div * rcp_raw(q))
            } else if n_act == 2 {
                q_adjust(q)
            } else {
                q_adjust_div(q, div)
            };
            sum += adj[k];
        }
        if !sum.is_finite() || sum == 0.0 {
            continue;
        }
        let inv = if vector { rcp_raw(sum) } else { 0.0 };
        let mut psum = 0.0;
        for k in 0..n_act - 1 {
            let p = if vector { adj[k] * inv } else { adj[k] / sum };
            row.planes[k * n + h] = p;
            if !frozen {
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            a.strat_sum[k * n + h] = p;
            psum += p;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - psum;
    }
}

/// Store for five through sixteen actions.
///
/// Same running `x` as `v4l_update`. Hands below `width & !7` take the
/// eight-wide body: raw `vrsqrtps` and the bits of `(1/A) * vrcpps(q)`
/// (`0x14018dbb4`, `0x1401915d7`), with no Newton step and no floor.
/// The remaining hands are the remainder (`0x14018f137` when `t < 30`,
/// `0x140192e68` when `t >= 30`). Each of those hands takes one Newton
/// step on `vrsqrtps` of `x + 0.01`. `q` is
/// `0.99 * max(w * inner, ~1e-6) + 0.01 * anchor`. `~1e-6` is `0x140361300`. Groups of eight actions,
/// and the next four when `A & 7 > 3`, bit-log `vrcpps(q * A)` after one
/// Newton step. The scalar actions bit-log the exact `1 / (q * A)` when
/// `q` is ordered above `0x140361320`, and keep `q` otherwise. Either
/// result is then `max` with that constant. `A <= 7` skips the eight-lane
/// group (`jbe` at `0x14018f155` and `0x140192e7e`). The last weight is
/// `max(1 - sum, 0)` on that tail. A tail sum that is not ordered above
/// 0 stores nothing (`jbe` at `0x14018f995`). The addend is `0.01 *
/// anchor`, which equals `0.01 / A` while the anchor is still the fill.
/// While `t < 30` the anchor stays at its fill. At `t == 30`, and while
/// `30 < t < 30.5`, each stored anchor becomes `p`. From `t >= 30.5`
/// each stored anchor becomes `mix * p + (1 - mix) * anchor`. The last
/// action of an eight-wide hand is the vector `1 - sum`. An eight-wide
/// sum is `vrcpps` whenever it is finite and not zero (`0x14018dc7f`).
/// A negative `q` on those hands is still bit-logged. The lane is the
/// strength position on a river and the combo index otherwise. Lanes
/// below `width & !7` take the eight-wide body. Lanes from there up to
/// the width take the remainder. A lane at or past the width is not stored.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4l_update_wide(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a_pio`).
    let frozen_mask = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if !(5..=16).contains(&n_act)
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, frozen) = v4l_slots(t);
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let inv_a = 1.0 / n_act as f32;
    let a_f = n_act as f32;
    // `0x140361300`, the floor on `w * inner`. `0x140361320` is the `q` test.
    let floor_w = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let width = hand_width(&a.board) as usize;
    let mut w = [0.0f32; 16];
    let mut d = [0.0f32; 16];
    let mut x = [0.0f32; 16];
    let mut anchor = [0.0f32; 16];
    let mut adj = [0.0f32; 16];
    for h in 0..n {
        if !(gate[h] > 0.0)
            || v4_hand_frozen(
                frozen_mask.as_deref(),
                &g.hands[a.player],
                h,
                strength.as_ref(),
            )
        {
            continue;
        }
        let (c1, c2) = g.hands[a.player][h];
        let at = strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2));
        if at >= width {
            continue;
        }
        // `0x14018d0d0` runs the raw body while `width & !7` is above the
        // lane. `0x14018e41f` sends the lanes from there to the remainder.
        let vector = at < (width & !7);
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = if vector {
            1.0 - acc
        } else {
            (1.0 - acc).max(0.0)
        };
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        for k in 0..n_act {
            d[k] = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            x[k] = c08 * row.planes[xi] + c02 * d[k] * d[k];
            row.planes[xi] = x[k];
        }
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = if vector {
            1.0 - asum
        } else {
            (1.0 - asum).max(0.0)
        };
        let mut sum = 0.0;
        for k in 0..n_act {
            let add = c01 * anchor[k];
            let y = if vector {
                rsqrt_raw(x[k] + c01)
            } else {
                rsqrt_newton(x[k] + c01)
            };
            // Eight-wide hands use `scale * (d * y)`. A tail group of eight
            // or four uses `(d * scale) * y` (`0x14018f5e0`). The scalar
            // tail uses `d * (scale * y)` (`0x14018f716`).
            let inner = if vector {
                scale.mul_add(d[k] * y, 1.0)
            } else if v4l_wide_tail_vector_rcp(k, n_act) {
                (d[k] * scale).mul_add(y, 1.0)
            } else {
                d[k].mul_add(scale * y, 1.0)
            };
            let weighed = w[k] * inner;
            let q = if vector {
                weighed.mul_add(c099, add)
            } else {
                weighed.max(floor_w).mul_add(c099, add)
            };
            adj[k] = if vector {
                bitlog(q, inv_a * rcp_raw(q))
            } else if !(q > tiny) {
                q.max(tiny)
            } else if v4l_wide_tail_vector_rcp(k, n_act) {
                bitlog(q, rcp_newton(q * a_f)).max(tiny)
            } else {
                bitlog(q, 1.0 / (q * a_f)).max(tiny)
            };
            sum += adj[k];
        }
        if vector {
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
        } else if !(sum > 0.0) {
            continue;
        }
        let inv = if vector { rcp_raw(sum) } else { 0.0 };
        let mut psum = 0.0;
        for k in 0..n_act - 1 {
            let p = if vector { adj[k] * inv } else { adj[k] / sum };
            row.planes[k * n + h] = p;
            if !frozen {
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            a.strat_sum[k * n + h] = p;
            psum += p;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - psum;
    }
}

/// Tail hand of `0x14018ccc0` / `0x140190340`: `vrcpps` Newton of `q * A`.
///
/// Actions below `A & !7` are the eight-lane groups. `A <= 7` has none.
/// The next four actions take `vrcpps` when `A & 7 > 3` (`jbe` at
/// `0x14018f504` skips them). Every later action is the scalar `vdivss`.
pub(crate) fn v4l_wide_tail_vector_rcp(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    let base = n_act & !7;
    if k < base {
        return true;
    }
    if (n_act & 7) <= 3 {
        return false;
    }
    k < base + 4
}

/// True when `0x14032f87e` computes action `k`.
///
/// The straight-line body covers actions `0..16`. A multiple of eight stops
/// there (`je` at `0x140330d6e`). Any other count continues at `A & !7`.
pub(crate) fn v4l_over_computed(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    if k < 16 {
        return true;
    }
    if n_act.is_multiple_of(8) {
        return false;
    }
    k >= (n_act & !7)
}

/// Vector `vrcpps` Newton, not the scalar `vdivss`.
///
/// Eight or more actions bit-log the first eight that way. Sixteen or
/// more do the same for actions `8..16` (`je` at `0x140330add` when
/// `A >> 3 == 1`). A remainder whose low three bits exceed 3 takes four
/// xmm lanes at `A & !7` (`0x140330d96`). Two and three actions, and any
/// other tail, use the exact `vdivss` (`0x140331016`, `0x140331a31`).
pub(crate) fn v4l_over_vector_rcp(k: usize, n_act: usize) -> bool {
    if k >= n_act {
        return false;
    }
    if n_act >= 8 && k < 8 {
        return true;
    }
    if n_act >= 16 && k < 16 {
        return true;
    }
    if (n_act & 7) <= 3 {
        return false;
    }
    let base = n_act & !7;
    k >= base && k < base + 4
}

/// Fronts the unrolled store writes. Three groups cover `0..12`. The
/// remainder starts at `4 * ((A - 1) >> 2)` and writes at most three
/// actions there. The last action is never a front.
pub(crate) fn v4l_over_stores(k: usize, n_act: usize) -> bool {
    if k + 1 >= n_act || !v4l_over_computed(k, n_act) {
        return false;
    }
    let groups = (n_act - 1) >> 2;
    let n_groups = if groups <= 1 {
        1
    } else if groups == 2 {
        2
    } else {
        3
    };
    if k < n_groups * 4 {
        return true;
    }
    let base = groups << 2;
    if base == n_act - 1 || k < base {
        return false;
    }
    let span = n_act - base;
    if span == 2 {
        return k == base;
    }
    let extra = span - 1;
    if k < base + 2 {
        return true;
    }
    (extra & 1) != 0 && k == base + (extra & !1)
}

/// `2*r - (q*A)*r*r` from `0x140330a8a`. Not the fused step in `rcp_newton`.
pub(crate) fn rcp_newton_sub(x: f32) -> f32 {
    let r = rcp_raw(x);
    (r + r) - (x * r) * r
}

/// One Newton step on `vrsqrtps`, separate multiply then add.
///
/// `0x1403309dc` through `0x140330a3c`. `rsqrt_newton` fuses the `-3` add.
pub(crate) fn rsqrt_newton_sep(x: f32) -> f32 {
    let y = rsqrt_raw(x);
    let t = x * y;
    let t = y * t + f32::from_bits(0xc040_0000);
    let h = y * f32::from_bits(0xbf00_0000);
    h * t
}

/// Separate `vmul` / `vadd` bit product. The inline body does not use `vfmadd`.
pub(crate) fn bitlog_sep(q: f32, ratio: f32) -> f32 {
    let mag =
        (ratio.to_bits() as i32 as f32) * f32::from_bits(0x3400_0000) + f32::from_bits(0xc2fe_0000);
    q * (mag * f32::from_bits(0x3b63_2166) + 1.0)
}

/// Inline body `0x14032f87e`.
///
/// Seventeen or more actions always take it. A partial combo lock takes
/// it for every action count: `t < 6` jumps from `0x140331e8c`, and
/// `t >= 6` jumps from `0x1403320eb`, `0x140331df1`, or `0x140332119`.
/// An incentive vector with ordered `t < 6` falls in at `0x14032f872`.
/// The scale and mix are `v4l_slots`. `x` is `0.8 * old + 0.2 * d * d`.
/// The square root is one Newton step on `vrsqrtps` of `x + 0.01`. `q`
/// floors `w * inner` by `~1e-6`, multiplies by `0.99`, and adds `0.01`
/// times the front when `t <= 1` and times the anchor otherwise. Actions
/// in an ymm or xmm group bit-log `rcp(q * A)` after the subtract Newton.
/// The scalar tail bit-logs the exact `1 / (q * A)` when `q` is above
/// `~1e-12`. Both then take `max` with that constant. The sum of the
/// computed actions divides the stored fronts. Two actions store front 0
/// (`0x1403325ce`). Three actions store fronts 0 and 1 through the
/// remainder at `0x1403314d5`. Seventeen actions store `0..11` and leave
/// `12..15`.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4l_update_over(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    vals: &[Vec<f64>],
    g: &Tables,
    reach_o: &[f32],
    t: f32,
    gate: &[f64],
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a_pio`).
    let frozen_mask = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n_act = vals.len();
    let n = g.hands[a.player].len();
    if n_act < 2
        || vals.iter().any(|v| v.len() != n)
        || reach_o.len() != g.hands[1 - a.player].len()
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
        return;
    };
    let n_planes = 3 * n_act - 2;
    if row.planes.len() != n_planes * n {
        return;
    }
    let (scale, mix, _) = v4l_slots(t);
    let a_f = n_act as f32;
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c01 = f32::from_bits(0x3c23d70a);
    let c099 = f32::from_bits(0x3f7d70a4);
    let eps = f32::from_bits(0x358637bd);
    let tiny = f32::from_bits(0x2b8cbccc);
    let use_front = t <= 1.0;
    let mut w = vec![0.0f32; n_act];
    let mut anchor = vec![0.0f32; n_act];
    let mut adj = vec![0.0f32; n_act];
    for h in 0..n {
        if !(gate[h] > 0.0)
            || v4_hand_frozen(
                frozen_mask.as_deref(),
                &g.hands[a.player],
                h,
                strength.as_ref(),
            )
        {
            continue;
        }
        let mut acc = 0.0;
        for k in 0..n_act - 1 {
            w[k] = row.planes[k * n + h];
            acc += w[k];
        }
        w[n_act - 1] = (1.0 - acc).max(0.0);
        let mut dot = 0.0;
        for k in 0..n_act {
            dot += w[k] * vals[k][h] as f32;
        }
        let mut asum = 0.0;
        for k in 0..n_act - 1 {
            anchor[k] = row.planes[(2 * n_act - 1 + k) * n + h];
            asum += anchor[k];
        }
        anchor[n_act - 1] = (1.0 - asum).max(0.0);
        let mut sum = 0.0;
        for k in 0..n_act {
            if !v4l_over_computed(k, n_act) {
                continue;
            }
            let d = vals[k][h] as f32 - dot;
            let xi = (n_act - 1 + k) * n + h;
            let x = c08 * row.planes[xi] + c02 * d * d;
            row.planes[xi] = x;
            let y = rsqrt_newton_sep(x + c01);
            // Ymm and xmm do `(scale * d) * y`. The scalar tail does
            // `(scale * y) * d` (`0x140330fd6`).
            let inner = if v4l_over_vector_rcp(k, n_act) {
                (scale * d) * y + 1.0
            } else {
                (scale * y) * d + 1.0
            };
            let selected = if use_front { w[k] } else { anchor[k] };
            let q = c099 * (w[k] * inner).max(eps) + c01 * selected;
            let ratio = q * a_f;
            let adj_k = if q > tiny {
                if v4l_over_vector_rcp(k, n_act) {
                    bitlog_sep(q, rcp_newton_sub(ratio))
                } else {
                    bitlog_sep(q, 1.0 / ratio)
                }
            } else {
                q
            };
            let adj_k = adj_k.max(tiny);
            adj[k] = adj_k;
            sum += adj_k;
        }
        if !(sum > 0.0) {
            continue;
        }
        let inv = 1.0 / sum;
        let mut front = 0.0;
        for k in 0..n_act - 1 {
            if v4l_over_stores(k, n_act) {
                let p = adj[k] * inv;
                row.planes[k * n + h] = p;
                let ai = (2 * n_act - 1 + k) * n + h;
                row.planes[ai] = mix * p + (1.0 - mix) * anchor[k];
            }
            front += row.planes[k * n + h];
            a.strat_sum[k * n + h] = row.planes[k * n + h];
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - front;
    }
}

pub(crate) fn snap_v4_large(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    n_act: usize,
    n: usize,
    take: &[bool],
) {
    let n_front = n_act - 1;
    let expect = (3 * n_act - 2) * n;
    let mut copied = vec![0.0f32; n * n_front];
    let mut sums = vec![0.0f32; n];
    let mut did = vec![false; n];
    {
        let Some(row) = a_pio.as_mut().and_then(|p| p.v4_large.as_mut()) else {
            return;
        };
        if row.planes.len() != expect {
            return;
        }
        for h in 0..n {
            if !take[h] {
                continue;
            }
            let mut sum = 0.0f32;
            for k in 0..n_front {
                let v = row.planes[(2 * n_act - 1 + k) * n + h];
                row.planes[k * n + h] = v;
                copied[k * n + h] = v;
                sum += v;
            }
            sums[h] = sum;
            did[h] = true;
        }
    }
    for h in 0..n {
        if !did[h] {
            continue;
        }
        for k in 0..n_front {
            a.strat_sum[k * n + h] = copied[k * n + h];
        }
        a.strat_sum[n_front * n + h] = 1.0 - sums[h];
    }
}
