use super::*;

/// Packed row used by `iterate_v4_small` for two through sixteen actions.
///
/// `front_*` is the strategy the next iteration plays. `anchor_*` is the
/// second copy. For two actions each hand is one u16 and a byte, and an
/// even row is u16 `65535` with byte `0`. For three through sixteen actions
/// each hand stores `n_act - 1` u16s (action-major) and a byte: the byte
/// names the large action and the words are the other probabilities, in
/// action order. An even row stores the pack of `1/n_act` with byte `0`.
/// `bf` is one halfword per action per hand, action-major, and starts at 0.
/// `g` starts at 0.
#[derive(Clone, Debug)]
pub struct V4Small {
    pub front_word: Vec<u16>,
    pub front_byte: Vec<u8>,
    pub anchor_word: Vec<u16>,
    pub anchor_byte: Vec<u8>,
    pub bf: Vec<u16>,
    pub g: f32,
}

/// `0x140360d20`. The expand is `0.5 * (C * word)^2`, not `(word / 65535)^2`.
pub(crate) const V4_SET_C: f32 = f32::from_bits(0x3780_0080);

/// `0x140360d50`.
pub(crate) const V4_SET_SCALE: f32 = f32::from_bits(0x477f_ff00);

/// One action of `0x14017f350`. `p <= 0` or unordered stores 0. `p >= 0.5`
/// stores 65535. Otherwise `trunc(sqrt(2p) * 65535 + 0.5)`. Exact `sqrt`
/// stands in for `vrsqrtps` plus one Newton step.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn v4_set_word(p: f32) -> u16 {
    if !(p > 0.0) {
        return 0;
    }
    if p >= 0.5 {
        return 65535;
    }
    let x = (2.0 * p).sqrt();
    let packed = (V4_SET_SCALE * x + 0.5).trunc();
    (packed as i32) as u16
}

pub(crate) fn v4_set_expand(word: u16) -> f32 {
    let x = V4_SET_C * (word as f32);
    0.5 * x * x
}

/// One hand of `set_strategy` on a built `auto` node. `row` is one float per
/// action. Fewer than two actions stores nothing. The omitted action is the
/// strict running maximum; an equal or unordered value keeps the earlier
/// index. Each other action is the halfword round-trip. The omitted slot is
/// `max(0, 1 - sum)`, and a NaN remainder stores 0.
pub fn v4_set_strategy_hand(row: &mut [f32]) {
    let n = row.len();
    if n < 2 {
        return;
    }
    let mut omit = 0usize;
    let mut best = row[0];
    for (i, &p) in row.iter().enumerate().skip(1) {
        if p > best {
            best = p;
            omit = i;
        }
    }
    let mut sum = 0.0f32;
    let mut decoded = vec![0.0f32; n];
    for i in 0..n {
        if i == omit {
            continue;
        }
        let y = v4_set_expand(v4_set_word(row[i]));
        decoded[i] = y;
        sum += y;
    }
    let rem = 1.0 - sum;
    decoded[omit] = if rem >= 0.0 { rem } else { 0.0 };
    row.copy_from_slice(&decoded);
}

/// Bit 31 is stored on this node. `set_strategy` packs both copies and
/// writes the float round-trip into `strat_sum`.
pub fn v4_small_held(a_pio: &PioSlot) -> bool {
    a_pio.as_ref().is_some_and(|p| p.v4.is_some())
}

/// `0x14017f350`, the bit-31 tail of `set_strategy`.
///
/// The omitted action is the strict running maximum. Each other action is
/// `v4_set_word`, stored in increasing action order at planes `0 .. n-2`.
/// The selector byte is that index. The same words and the same byte are
/// written at the anchor (`payload + 4*(Q+H)` and `payload + 4*(Q+2*H)`).
/// A lane at or past the width stores nothing. On a river the lane is the
/// strength position. `bf` and `g` stay. One child, a missing row, or a
/// count outside 2..=16 stores nothing.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4_set_strategy_pack(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
    h: usize,
    raw: &[f32],
) {
    let n_act = a.actions.len();
    if !(2..=16).contains(&n_act) || raw.len() != n_act || h >= hands.len() {
        return;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let lane = if a.board.len() == 5 {
        river_strength_pos(&a.board)[combo] as usize
    } else {
        combo
    };
    if lane >= width {
        return;
    }
    let n_word = n_act - 1;
    let Some(v4) = a_pio.as_mut().and_then(|p| p.v4.as_mut()) else {
        return;
    };
    let pair = n_act == 2
        && v4.front_word.len() == n
        && v4.front_byte.len() == n
        && v4.anchor_word.len() == n
        && v4.anchor_byte.len() == n;
    let wide = (3..=16).contains(&n_act)
        && v4.front_word.len() == n_word * n
        && v4.front_byte.len() == n
        && v4.anchor_word.len() == n_word * n
        && v4.anchor_byte.len() == n;
    if !pair && !wide {
        return;
    }
    let mut words = [0u16; 15];
    let byte = encode_wide(raw, &mut words[..n_word]);
    for k in 0..n_word {
        let at = if pair { h } else { k * n + h };
        v4.front_word[at] = words[k];
        v4.anchor_word[at] = words[k];
    }
    v4.front_byte[h] = byte;
    v4.anchor_byte[h] = byte;
}

/// Build for `auto` and `v4_small`. `0x140054e50` calls
/// `alloc_node_payload` while `0x140395124` is 0. Worker `0x140172670`
/// reaches the acting arm `0x140172220`, which packs `1/n` into `*(node)`
/// on an unlocked decision whose `node+8` is null. Selector byte 0 is
/// written at both byte bases. One child stays a null pointer. Seventeen
/// or more actions stay `None`.
pub fn v4_install_build_payload(node: &mut Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            let n_act = a.actions.len();
            let n = hands[a.player].len();
            if (2..=16).contains(&n_act)
                && !a.locked
                && a_pio.as_ref().is_none_or(|p| p.v4.is_none())
                && n > 0
                && a.strat_sum.len() == n_act * n
            {
                a_pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
                // (What Theta's nodelock shows is in the strategy row already: until 2026-12-26 a first command wrote over it.)
                if a.strategy_lock().is_none() {
                    v4_equal_action(a, a_pio, &hands[a.player]);
                }
            }
            for child in &mut a.children {
                v4_install_build_payload(child, pio, hands);
            }
        }
        Node::Chance(c) => {
            for child in c.children_mut().iter_mut() {
                v4_install_build_payload(child, pio, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// Lane count from `0x1400b75c0` after `0x1401881a0` expands `*(node)`.
///
/// The two planes are the first two decoded actions. A lane counts unless
/// both are `+0`. The build pack writes every lane below the width, and
/// `0x1401881a0` zeros the lanes from the width through 1325. A two-action
/// row is `(s, max(0, 1-s))`, so every lane below the width counts. A
/// wider row starts from that same full-width pack. A later update rewrites
/// range hands only, and a hand drops out of the count when both of its
/// first two actions are `+0`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4_diff_lane_count(a: &theta_postflop::tree::ActionNode, a_pio: &PioSlot) -> Option<u32> {
    let n_act = a.actions.len();
    let width = hand_width(&a.board);
    if width <= 0 || !(2..=16).contains(&n_act) {
        return None;
    }
    let width = width as u32;
    let v4 = a_pio.as_ref().and_then(|p| p.v4.as_ref())?;
    let n = v4.front_byte.len();
    if n == 0 || n > width as usize {
        return None;
    }
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
        return Some(width);
    }
    let n_word = n_act - 1;
    if v4.front_word.len() != n_word * n {
        return None;
    }
    let mut dead = 0u32;
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for h in 0..n {
        for k in 0..n_word {
            words[k] = v4.front_word[k * n + h];
        }
        decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
        if out[0] == 0.0 && out[1] == 0.0 {
            dead += 1;
        }
    }
    Some(width - dead)
}

/// River divisor of `calc_line_freq` (`0x14003be60` into `0x1400128d0`).
///
/// The walker sum is +0. This returns `+0 / dot`, where the dot is plane 0
/// of the decoded strategy against `M[k] = sum(plane1) + plane1[k] -
/// bin[c0] - bin[c1]`. Lanes below the width start as the equal pack.
/// Each acting hand then overwrites its strength position. The gather
/// reads those lanes by combo index, and a combo at or past the width
/// contributes 0. An empty live order is `+0 / +0`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4_river_line_quotient(
    a: &theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    if a.board.len() != 5 {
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
    let v4 = a_pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let (pack0, pack1) = if n_act == 2 {
        decode_pair(65535, 0)
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut out = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut out[..n_act]);
        (out[0], out[1])
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = pack0;
        plane1[i] = pack1;
    }
    let strength = river_strength_pos(&a.board);
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = strength[combo_index(c1, c2)] as usize;
        if at >= width {
            continue;
        }
        if n_act == 2 {
            let (a0, a1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
            plane0[at] = a0;
            plane1[at] = a1;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
            plane0[at] = out[0];
            plane1[at] = out[1];
        }
    }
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
    Some(f64::from(0.0f32 / dot))
}

/// Flop or turn divisor of `calc_line_freq` (`0x14003be60` into `0x1400128d0`).
///
/// Streets 3 and 4 do not gather. `0x1400128d0` builds a mask byte from the
/// deal record's uint16 at `+2` and `0x140003920` dots plane 0 with
/// `M[k] = sum(masked plane1) + plane1[k] - bin[c0] - bin[c1]`. The flop
/// table (`0x140008d40`, overlap `0x1400095e4`) stores `+2 = 1` when neither
/// card is board byte 0, 1, or 2 and the range-mask dword is nonzero. A
/// per-card table adds its own card (`vmovd` of `r14d` at `0x1400087db`,
/// scalar tail `0x140008cb9`). Street 4 loads that table for `board[3]`.
/// The walker sum is +0, so this returns `+0 / dot`. An empty mask is
/// `+0 / +0`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4_flop_turn_line_quotient(
    a: &theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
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
    let v4 = a_pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let (pack0, pack1) = if n_act == 2 {
        decode_pair(65535, 0)
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut out = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut out[..n_act]);
        (out[0], out[1])
    };
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    for i in 0..width {
        plane0[i] = pack0;
        plane1[i] = pack1;
    }
    let mut words = [0u16; 15];
    let mut out = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        if n_act == 2 {
            let (a0, a1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
            plane0[at] = a0;
            plane1[at] = a1;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut out[..n_act]);
            plane0[at] = out[0];
            plane1[at] = out[1];
        }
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

/// Action-0 lanes `0..168` that `0x1401ef47c` prints.
///
/// `0x1401881a0` stores action `m` at `dest + m * 0x14b8 + 4 * L`. The
/// class line reads plane 0. A river lane is the strength position. Any
/// other street uses the combo index. Lanes below the width start at the
/// equal-pack decode, then each acting hand overwrites its lane. Lanes at
/// or past the width stay 0, which is the memset from the width through
/// 1325. Seventeen or more actions, and a missing pack, return `None`.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub fn v4_action0_class_lanes(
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
    let v4 = a_pio.as_ref().and_then(|p| p.v4.as_ref())?;
    if a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || v4.front_byte.len() != n {
        return None;
    }
    let n_word = n_act - 1;
    if n_act == 2 {
        if v4.front_word.len() != n {
            return None;
        }
    } else if v4.front_word.len() != n_word * n {
        return None;
    }
    let pack0 = if n_act == 2 {
        decode_pair(65535, 0).0
    } else {
        let w = pack_prob(1.0 / n_act as f32);
        let words = [w; 15];
        let mut decoded = [0.0f32; 16];
        decode_wide(&words[..n_word], 0, &mut decoded[..n_act]);
        decoded[0]
    };
    let mut lanes = [0.0f32; 169];
    let filled = width.min(169);
    for lane in lanes.iter_mut().take(filled) {
        *lane = pack0;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut words = [0u16; 15];
    let mut decoded = [0.0f32; 16];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = match &strength {
            Some(pos) => pos[combo] as usize,
            None => combo,
        };
        if at >= width || at >= 169 {
            continue;
        }
        if n_act == 2 {
            lanes[at] = decode_pair(v4.front_word[h], v4.front_byte[h]).0;
        } else {
            for k in 0..n_word {
                words[k] = v4.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], v4.front_byte[h], &mut decoded[..n_act]);
            lanes[at] = decoded[0];
        }
    }
    Some(lanes)
}

/// `set_equal_strats` on a built `auto` or `v4_small` tree.
///
/// Every unlocked decision with two or more actions stores the halfword
/// round-trip of `1/n` on each compact hand whose lane is below the node
/// width. `0x140186610` counts lanes `0 .. width - 1`. On a river that lane
/// is the strength position, so a live combo whose index is past 1080 is
/// still written. The omitted action is 0, because no later `1/n` is strictly
/// greater. A locked node and a one-action node are left alone. A combo
/// mask writes a lane only when its byte is 0 (`je` at `0x14018633f`).
/// The ushort at `mask+0x52e` stays 0 on the zeroed `0x574` block, so
/// this is not the action-bit tail at `0x1401707b0`. When the packed
/// `v4` row is already allocated, those same hands get selector byte 0
/// and the pack of `1/n` in both copies. `bf` is not cleared.
pub fn v4_set_equal_tree(node: &mut Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            if a.actions.len() >= 2 && !a.locked {
                v4_equal_action(a, a_pio, &hands[a.player]);
            }
            for child in &mut a.children {
                v4_set_equal_tree(child, pio, hands);
            }
        }
        Node::Chance(c) => {
            for child in c.children_mut().iter_mut() {
                v4_set_equal_tree(child, pio, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4_equal_action(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
) {
    let n_act = a.actions.len();
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    // Held apart from the v4 rows written below (both are in `a_pio`).
    let mask_owned = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut row = vec![1.0 / n_act as f32; n_act];
    v4_set_strategy_hand(&mut row);
    let word = if n_act == 2 {
        65535
    } else {
        pack_prob(1.0 / n_act as f32)
    };
    let n_word = n_act - 1;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let idx = combo_index(c1, c2);
        // Lane 0..width-1. A river lane is the strength position, so a
        // live king past 1080 is inside the width (`cmpl` at `0x140186610`).
        let at = strength
            .as_ref()
            .map(|pos| pos[idx] as usize)
            .unwrap_or(idx);
        if at >= width {
            continue;
        }
        if mask.is_some_and(|bytes| bytes.get(at).copied().unwrap_or(1) != 0) {
            continue;
        }
        for k in 0..n_act {
            a.strat_sum[k * n + h] = row[k];
        }
        let Some(v4) = a_pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            continue;
        };
        if n_act == 2
            && v4.front_word.len() == n
            && v4.front_byte.len() == n
            && v4.anchor_word.len() == n
            && v4.anchor_byte.len() == n
        {
            v4.front_word[h] = word;
            v4.front_byte[h] = 0;
            v4.anchor_word[h] = word;
            v4.anchor_byte[h] = 0;
        } else if (3..=16).contains(&n_act)
            && v4.front_word.len() == n_word * n
            && v4.front_byte.len() == n
            && v4.anchor_word.len() == n_word * n
            && v4.anchor_byte.len() == n
        {
            for k in 0..n_word {
                v4.front_word[k * n + h] = word;
                v4.anchor_word[k * n + h] = word;
            }
            v4.front_byte[h] = 0;
            v4.anchor_byte[h] = 0;
        }
    }
}

/// `v4_small` walk. Sequential. The acting player passes reach through unchanged
/// and mixes children with the strategy from before the update. The other player
/// scales the opponent reach by the current strategy. A chance node sums the
/// runouts and multiplies by `1 / (48 - board_len)`. That is the type-2 scale
/// at `0x14032364c` when the street byte is the number of cards already dealt
/// (a flop chance node is street 3).
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
pub(crate) fn v4_walk(
    g: &Tables,
    node: &mut Node,
    pio: &PioNodes,
    dead: &DeadActions,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    t: f32,
    rake: Rake,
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
            // Runouts on all cores; summed afterwards in card order, so the result is the
            // same bits as the one-thread walk.
            let parts: Vec<Vec<f64>> = ch
                .children_mut()
                .par_iter_mut()
                .zip(cards.par_iter())
                .map(|(child, &c)| {
                    let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                    let mut v = v4_walk(g, child, pio, dead, trav, &rt, &ro, t, rake, iso);
                    for &h in &g.card_hands[trav][c as usize] {
                        v[h as usize] = 0.0;
                    }
                    v
                })
                .collect();
            let sum = parts.into_iter().fold(vec![0.0; n], add);
            sum.into_iter().map(|x| x * w).collect()
        }
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            if a_pio.as_ref().is_none_or(|p| p.v4.is_none()) && (2..=16).contains(&n_act) {
                a_pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
                v4_play_held_rows(a, a_pio, &g.hands[p]);
            }
            let dmask = dead_mask(dead, a.id, n_act);
            let mut strat = v4_strategy(a_pio, n_act, n);
            if let Some(m) = dmask {
                mask_dead_rows(&mut strat, m, n);
            }
            // Children before the river on all cores; every result is combined in child order
            // afterwards, so the bits are those of the one-thread walk.
            let par = a.board.len() < 5 && n_act > 1;
            if p == trav {
                let one = |child: &mut Node| {
                    v4_walk(g, child, pio, dead, trav, reach_t, reach_o, t, rake, iso)
                };
                let mut vals: Vec<Vec<f64>> = if par {
                    a.children.par_iter_mut().map(one).collect()
                } else {
                    a.children.iter_mut().map(one).collect()
                };
                // Kind 4 averages the child planes and the matchup when the
                // type-4 root stored flag bit `0x20` and the street is 3 or
                // 4. `A <= 1` skips that block. The average is before the
                // strategy store.
                let mass = if n_act > 1 {
                    let mut mass = fold_values(g, p, reach_o, 1.0);
                    // Suit class average runs before `0x14031b5a0`. The incentive
                    // add is inside that body: f32 `child + matchup * incentive`.
                    average_suit_class_rows(iso, &a.board, &g.hands[p], &mut vals, &mut mass);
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
                    mass
                } else {
                    Vec::new()
                };
                let mut v = vec![0.0f64; n];
                for (i, va) in vals.iter().enumerate() {
                    for h in 0..n {
                        v[h] += f64::from(strat[i * n + h]) * va[h];
                    }
                }
                if let Some(m) = dmask {
                    penalise_dead(&mut vals, m);
                }
                if !a.locked && n_act == 2 {
                    v4_update(a, a_pio, &vals, g, &mass, t);
                } else if !a.locked && (3..=16).contains(&n_act) {
                    v4_update_wide(a, a_pio, &vals, g, &mass, t, n_act);
                }
                if let Some(m) = dmask {
                    mask_dead_strategy(a, m, n);
                }
                v
            } else {
                let nt = g.hands[trav].len();
                let one = |(i, child): (usize, &mut Node)| {
                    let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                    v4_walk(g, child, pio, dead, trav, reach_t, &r, t, rake, iso)
                };
                let parts: Vec<Vec<f64>> = if par {
                    a.children.par_iter_mut().enumerate().map(one).collect()
                } else {
                    a.children.iter_mut().enumerate().map(one).collect()
                };
                parts.into_iter().fold(vec![0.0; nt], add)
            }
        }
    }
}

// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4_strategy(a_pio: &PioSlot, n_act: usize, n: usize) -> Vec<f32> {
    let mut s = vec![1.0 / n_act as f32; n_act * n];
    let Some(row) = a_pio.as_ref().and_then(|p| p.v4.as_ref()) else {
        return s;
    };
    if n_act == 2 && row.front_word.len() == n && row.front_byte.len() == n {
        for h in 0..n {
            let (w0, w1) = decode_pair(row.front_word[h], row.front_byte[h]);
            s[h] = w0;
            s[n + h] = w1;
        }
    } else if (3..=16).contains(&n_act)
        && row.front_word.len() == (n_act - 1) * n
        && row.front_byte.len() == n
    {
        let n_word = n_act - 1;
        let mut words = [0u16; 15];
        let mut w = [0.0f32; 16];
        for h in 0..n {
            for k in 0..n_word {
                words[k] = row.front_word[k * n + h];
            }
            decode_wide(&words[..n_word], row.front_byte[h], &mut w[..n_act]);
            for k in 0..n_act {
                s[k * n + h] = w[k];
            }
        }
    }
    s
}

pub(crate) fn v4_fresh(n: usize, n_act: usize) -> V4Small {
    if (3..=16).contains(&n_act) {
        // `1/A` as f32. For three and four actions this is `0x3eaaaaab` and `0x3e800000`.
        let w = pack_prob(1.0 / n_act as f32);
        let n_word = n_act - 1;
        return V4Small {
            front_word: vec![w; n * n_word],
            front_byte: vec![0; n],
            anchor_word: vec![w; n * n_word],
            anchor_byte: vec![0; n],
            bf: vec![0; n * n_act],
            g: 0.0,
        };
    }
    V4Small {
        front_word: vec![65535; n],
        front_byte: vec![0; n],
        anchor_word: vec![65535; n],
        anchor_byte: vec![0; n],
        bf: vec![0; n * 2],
        g: 0.0,
    }
}

/// Slots from the compares at `0x14031b7b5`, `0x14031d739`, `0x14031d770`,
/// and `0x14031c486`. `(mix, scale)`.
pub(crate) fn v4_slots(t: f32) -> (f32, f32) {
    let scale_24 = f32::from_bits(0x3e75c28f);
    let scale_12 = f32::from_bits(0x3df5c28f);
    if t > 30.0 {
        if t >= 30.5 {
            let mix = (f32::from_bits(0x40c00000) / t)
                .max(f32::from_bits(0x3a83126f))
                .min(1.0);
            (mix, scale_12)
        } else {
            (1.0, scale_12)
        }
    } else if t == 30.0 {
        (1.0, scale_24)
    } else {
        (0.0, scale_24)
    }
}

/// A nonzero combo-lock byte skips that hand. `cmpb` at `0x14032fbfc`
/// and `0x14031d6b8` go to the next hand and store no front. No mask is
/// the null pointer, which does not skip. The byte is addressed by the
/// combo on a flop or a turn, and by the strength position on a river.
/// The mask is passed in so the caller can keep a mutable borrow of the
/// strategy row.
pub(crate) fn v4_hand_frozen(
    mask: Option<&[u8]>,
    hands: &[(u8, u8)],
    h: usize,
    strength: Option<&[u16; NUM_COMBOS]>,
) -> bool {
    let Some(mask) = mask else {
        return false;
    };
    let (c1, c2) = hands[h];
    let combo = combo_index(c1, c2);
    let i = strength.map(|pos| pos[combo] as usize).unwrap_or(combo);
    mask.get(i).is_some_and(|b| *b != 0)
}

// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn v4_update(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    vals: &[Vec<f64>],
    g: &Tables,
    gate: &[f64],
    t: f32,
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a_pio`).
    let frozen_mask = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n = g.hands[a.player].len();
    if vals.len() != 2
        || vals[0].len() != n
        || vals[1].len() != n
        || gate.len() != n
        || a.strat_sum.len() != 2 * n
    {
        return;
    }
    if a_pio.as_ref().is_none_or(|p| p.v4.is_none()) {
        a_pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, 2)));
    }
    let (mix, scale) = v4_slots(t);
    // Street byte 5 stores ~1e-6 into the rsqrt addend. Every other street stores 0.01.
    let c_street = if a.board.len() == 5 {
        f32::from_bits(0x358637bd)
    } else {
        f32::from_bits(0x3c23d70a)
    };
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c099 = f32::from_bits(0x3f7d70a4);
    let c001 = f32::from_bits(0x3c23d70a);
    let eps = f32::from_bits(0x358637bd);
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let lane_of = |h: usize| -> usize {
        let (c1, c2) = g.hands[a.player][h];
        strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2))
    };

    let shown = {
        let row = a_pio.as_mut().and_then(|p| p.v4.as_mut()).unwrap();
        let mut sum_sq = 0.0f64;
        let mut count = 0u32;
        let mut saved: Vec<(f32, f32, f32, f32)> = vec![(0.0, 0.0, 0.0, 0.0); n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(
                    frozen_mask.as_deref(),
                    &g.hands[a.player],
                    h,
                    strength.as_ref(),
                )
                || lane_of(h) >= width
            {
                continue;
            }
            let (fw0, fw1) = decode_pair(row.front_word[h], row.front_byte[h]);
            let p0 = vals[0][h] as f32;
            let p1 = vals[1][h] as f32;
            let dot = fw0 * p0 + fw1 * p1;
            let d0 = p0 - dot;
            let d1 = p1 - dot;
            saved[h] = (d0, d1, fw0, fw1);
            sum_sq += f64::from(d0 * d0) + f64::from(d1 * d1);
            count = count.wrapping_add(2);
        }
        let recip = v4_recip(row, t, sum_sq, count);
        let use_front_for_anchor = t <= 1.0;
        let mut shown = vec![None; n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(
                    frozen_mask.as_deref(),
                    &g.hands[a.player],
                    h,
                    strength.as_ref(),
                )
                || lane_of(h) >= width
            {
                continue;
            }
            let at = lane_of(h);
            let (d0, d1, fw0, fw1) = saved[h];
            let (aw0, aw1) = decode_pair(row.anchor_word[h], row.anchor_byte[h]);
            let (qw0, qw1) = if use_front_for_anchor {
                (fw0, fw1)
            } else {
                (aw0, aw1)
            };
            let bf0 = unpack_half(row.bf[h]);
            let bf1 = unpack_half(row.bf[n + h]);
            let x0 = bf0 * row.g * c08 + c02 * d0 * d0;
            let x1 = bf1 * row.g * c08 + c02 * d1 * d1;
            row.bf[h] = pack_half(x0 * recip);
            row.bf[n + h] = pack_half(x1 * recip);
            // Lanes below `width & !7` are the 8-wide body: raw `vrsqrtps`,
            // then `0.5 * vrcpps(q)`, then `vrcpps` of the sum. The tail is
            // the scalar loop: one Newton step on `vrsqrtss`, exact `0.5 / q`,
            // and one exact `1 / sum`. A river lane is the strength position.
            let vector = at < (width & !7);
            let (y0, y1) = if vector {
                (rsqrt_raw(x0 + c_street), rsqrt_raw(x1 + c_street))
            } else {
                (rsqrt_newton(x0 + c_street), rsqrt_newton(x1 + c_street))
            };
            let mut q0 = c099 * fw0 * (1.0 + scale * d0 * y0) + c001 * qw0;
            let mut q1 = c099 * fw1 * (1.0 + scale * d1 * y1) + c001 * qw1;
            let floor = if vector {
                eps
            } else {
                f32::from_bits(0x358f0343)
            };
            if q0 == 0.0 && d0 > 0.0 {
                q0 = floor;
            }
            if q1 == 0.0 && d1 > 0.0 {
                q1 = floor;
            }
            let (a0, a1) = if vector {
                (bitlog(q0, 0.5 * rcp_raw(q0)), bitlog(q1, 0.5 * rcp_raw(q1)))
            } else {
                (bitlog(q0, 0.5 / q0), bitlog(q1, 0.5 / q1))
            };
            let sum = a0 + a1;
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
            let inv = if vector { rcp_raw(sum) } else { 1.0 / sum };
            let p0 = a0 * inv;
            let p1 = a1 * inv;
            let (word, byte) = encode_pair(p0, p1);
            row.front_word[h] = word;
            row.front_byte[h] = byte;
            let b0 = (1.0 - mix) * aw0 + mix * p0;
            let b1 = (1.0 - mix) * aw1 + mix * p1;
            let (aword, abyte) = encode_pair(b0, b1);
            row.anchor_word[h] = aword;
            row.anchor_byte[h] = abyte;
            shown[h] = Some(decode_pair(word, byte));
        }
        shown
    };
    for (h, pair) in shown.into_iter().enumerate() {
        if let Some((w0, w1)) = pair {
            a.strat_sum[h] = w0;
            a.strat_sum[n + h] = w1;
        }
    }
}

/// Three-action pack from `0x140316540`, four-action pack from
/// `0x140318620`, and `0x1401728e0` for five through sixteen actions.
/// Same `g`, mix, and scale as the two-action update. The byte is the
/// lowest-index argmax. The stored u16s are the other probabilities, in
/// action order. Three and four actions, on lanes below `width & !7`,
/// take raw `vrsqrtps` and the bit-log of `(1/3) * vrcpps(q)` or
/// `(1/4) * vrcpps(q)`, then multiply by `vrcpps` of the sum. Five
/// through sixteen do the same on those lanes, with the bit-log input
/// `vrcpps(q) * (1/A)` (`vrsqrtps` at `0x140173e53`, `vrcpps` at
/// `0x140173e98`, sum `vrcpps` at `0x140173fd5`). The width tail takes
/// one Newton step on `vrsqrtss` or `vrsqrtps`:
/// `y * -0.5 * ((x + c) * y * y - 3)`, with `-3` at `0x140360d30` and
/// `-0.5` at `0x140360d40`, then an exact divide. On that tail, eight
/// through fifteen actions bit-log the first eight actions with one
/// Newton step on `vrcpps` of `q * float(A)` (`0x14017859d`). Later
/// actions in that tail use the fused bits of `1 / (q * A)`. Sixteen
/// actions bit-log both groups the same way: `vrcpps` of `q` times the
/// file float `16` at `0x140361020` (`vbroadcastss` at `0x14017698c`,
/// `vrcpps` at `0x1401769ba` and `0x1401769dd`). The sum is still one
/// exact divide. Seventeen or more never enter `0x1401728e0`.
///
/// The `0.01` term uses the front weight when `t <= 1` and the anchor
/// otherwise, matching the three-action vector path and the four-action
/// scalar tail. On a fresh row the two copies match, so the first iteration
/// is the same either way.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn v4_update_wide(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    vals: &[Vec<f64>],
    g: &Tables,
    gate: &[f64],
    t: f32,
    n_act: usize,
) {
    // The combo lock, held apart from the v4 row this walk writes (both are in `a_pio`).
    let frozen_mask = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let n = g.hands[a.player].len();
    if !(3..=16).contains(&n_act)
        || vals.len() != n_act
        || vals.iter().any(|v| v.len() != n)
        || gate.len() != n
        || a.strat_sum.len() != n_act * n
    {
        return;
    }
    if a_pio.as_ref().is_none_or(|p| p.v4.is_none()) {
        a_pio.get_or_insert_with(Default::default).v4 = Some(Box::new(v4_fresh(n, n_act)));
    }
    let (mix, scale) = v4_slots(t);
    let c_street = if a.board.len() == 5 {
        f32::from_bits(0x358637bd)
    } else {
        f32::from_bits(0x3c23d70a)
    };
    let c08 = f32::from_bits(0x3f4ccccd);
    let c02 = f32::from_bits(0x3e4ccccc);
    let c099 = f32::from_bits(0x3f7d70a4);
    let c001 = f32::from_bits(0x3c23d70a);
    let eps = f32::from_bits(0x358637bd);
    let div = f32::from_bits(if n_act == 3 { 0x3eaaaaab } else { 0x3e800000 });
    // `vdivss` of `0x140360d00` by `float(A)` at `0x140172968`, then
    // `vmulps` of that broadcast by `vrcpps(q)` at `0x140173e9c`.
    let div_a = 1.0 / n_act as f32;
    let a_f = n_act as f32;
    let n_word = n_act - 1;
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let width = hand_width(&a.board) as usize;
    let lane_of = |h: usize| -> usize {
        let (c1, c2) = g.hands[a.player][h];
        strength
            .as_ref()
            .map(|pos| pos[combo_index(c1, c2)] as usize)
            .unwrap_or_else(|| combo_index(c1, c2))
    };

    let shown = {
        let Some(row) = a_pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            return;
        };
        if row.front_word.len() != n_word * n
            || row.front_byte.len() != n
            || row.anchor_word.len() != n_word * n
            || row.anchor_byte.len() != n
            || row.bf.len() != n_act * n
        {
            return;
        }
        let mut sum_sq = 0.0f64;
        let mut count = 0u32;
        let mut saved: Vec<Option<([f32; 16], [f32; 16])>> = vec![None; n];
        for h in 0..n {
            if !(gate[h] > 0.0)
                || v4_hand_frozen(
                    frozen_mask.as_deref(),
                    &g.hands[a.player],
                    h,
                    strength.as_ref(),
                )
                || lane_of(h) >= width
            {
                continue;
            }
            let mut words = [0u16; 15];
            for k in 0..n_word {
                words[k] = row.front_word[k * n + h];
            }
            let mut w = [0.0f32; 16];
            decode_wide(&words[..n_word], row.front_byte[h], &mut w[..n_act]);
            let mut p = [0.0f32; 16];
            let mut dot = 0.0f32;
            for k in 0..n_act {
                p[k] = vals[k][h] as f32;
                dot += w[k] * p[k];
            }
            let mut d = [0.0f32; 16];
            for k in 0..n_act {
                d[k] = p[k] - dot;
                sum_sq += f64::from(d[k] * d[k]);
            }
            count = count.wrapping_add(n_act as u32);
            saved[h] = Some((d, w));
        }
        let recip = v4_recip(row, t, sum_sq, count);
        let use_front = t <= 1.0;
        let mut shown: Vec<Option<[f32; 16]>> = vec![None; n];
        for h in 0..n {
            let Some((d, w)) = saved[h] else {
                continue;
            };
            let mut awords = [0u16; 15];
            for k in 0..n_word {
                awords[k] = row.anchor_word[k * n + h];
            }
            let mut anchor = [0.0f32; 16];
            decode_wide(&awords[..n_word], row.anchor_byte[h], &mut anchor[..n_act]);
            let slot = if use_front { w } else { anchor };
            let at = lane_of(h);
            if at >= width {
                continue;
            }
            let aligned = at < (width & !7);
            let vector = n_act <= 4 && aligned;
            // Aligned lanes of `0x1401728e0`. The tail
            // (`at >= width & !7`) stays on the Newton step below.
            // A river lane is the strength position.
            let bulk = n_act > 4 && aligned;
            let mut q = [0.0f32; 16];
            for k in 0..n_act {
                let bf = unpack_half(row.bf[k * n + h]);
                let x = bf * row.g * c08 + c02 * d[k] * d[k];
                row.bf[k * n + h] = pack_half(x * recip);
                let y = if vector || bulk {
                    rsqrt_raw(x + c_street)
                } else {
                    // Four-action scalar tail (`0x140319acb`) and the
                    // five-through-sixteen remainder (`0x140178a6c`,
                    // `0x14017677c`, `0x1401783fe`).
                    rsqrt_newton(x + c_street)
                };
                q[k] = c099 * w[k] * (1.0 + scale * d[k] * y) + c001 * slot[k];
                if q[k] == 0.0 && d[k] > 0.0 {
                    q[k] = if !vector && n_act == 3 {
                        f32::from_bits(0x358eb78d)
                    } else {
                        eps
                    };
                }
            }
            let mut adj = [0.0f32; 16];
            let mut sum = 0.0f32;
            for k in 0..n_act {
                adj[k] = if bulk {
                    bitlog(q[k], rcp_raw(q[k]) * div_a)
                } else if n_act == 16 || ((8..16).contains(&n_act) && k < 8) {
                    // `A == 16` remainder (`0x1401769ba`, `0x1401769dd`):
                    // both groups use `vrcpps` Newton of `q * 16`. The `16`
                    // is the file float at `0x140361020`. Eight through
                    // fifteen do that only for the first eight actions
                    // (`0x140178560`), with `float(A)` from `[rsp+0x25c]`.
                    bitlog(q[k], rcp_newton(q[k] * a_f))
                } else if (8..16).contains(&n_act) {
                    // Scalar tail `0x14017873a`: exact `1 / (q * A)`, fused.
                    bitlog(q[k], 1.0 / (q[k] * a_f))
                } else if n_act > 4 {
                    q_adjust_over_a(q[k], n_act)
                } else if vector {
                    bitlog(q[k], div * rcp_raw(q[k]))
                } else if n_act == 3 {
                    bitlog(q[k], div / q[k])
                } else {
                    q_adjust_div(q[k], div)
                };
                sum += adj[k];
            }
            if !sum.is_finite() || sum == 0.0 {
                continue;
            }
            let mut p = [0.0f32; 16];
            if vector || bulk || n_act == 3 {
                let inv = if vector || bulk {
                    rcp_raw(sum)
                } else {
                    1.0 / sum
                };
                for k in 0..n_act {
                    p[k] = adj[k] * inv;
                }
            } else {
                for k in 0..n_act {
                    p[k] = adj[k] / sum;
                }
            }
            let mut fwords = [0u16; 15];
            let byte = encode_wide(&p[..n_act], &mut fwords[..n_word]);
            for k in 0..n_word {
                row.front_word[k * n + h] = fwords[k];
            }
            row.front_byte[h] = byte;
            let mut blended = [0.0f32; 16];
            for k in 0..n_act {
                blended[k] = (1.0 - mix) * anchor[k] + mix * p[k];
            }
            let mut mwords = [0u16; 15];
            let mbyte = encode_wide(&blended[..n_act], &mut mwords[..n_word]);
            for k in 0..n_word {
                row.anchor_word[k * n + h] = mwords[k];
            }
            row.anchor_byte[h] = mbyte;
            let mut played = [0.0f32; 16];
            decode_wide(&fwords[..n_word], byte, &mut played[..n_act]);
            shown[h] = Some(played);
        }
        shown
    };
    for (h, wide) in shown.into_iter().enumerate() {
        if let Some(w) = wide {
            for k in 0..n_act {
                a.strat_sum[k * n + h] = w[k];
            }
        }
    }
}

/// `true` when `|t - 31| < 0.5`, `|t - 80| < 0.5`, or `|t - 130| < 0.5`.
/// `0.5` is `0x140360ce0`. The centers are `0x1403610b0`, `0x1403610d0`,
/// and `0x1403610d4`. An unordered difference does not enter.
pub(crate) fn v4_in_neighborhood(t: f32) -> bool {
    let half = 0.5f32;
    let d31 = (t - f32::from_bits(0x41f80000)).abs();
    let d80 = (t - f32::from_bits(0x42a00000)).abs();
    let d130 = (t - f32::from_bits(0x43020000)).abs();
    half > d31 || half > d80 || half > d130
}

/// Reciprocal used by the packed update on this visit.
///
/// A positive `g` outside iterations 31, 80, and 130 is `1/g`. On those
/// three iterations `0x14031c4c5` rebuilds `g` from the positive halfword
/// products and rescales the halfwords, then the ordinary update runs at
/// the same scale. A zero `g` still takes `v4_bootstrap`.
pub(crate) fn v4_recip(row: &mut V4Small, t: f32, sum_sq: f64, count: u32) -> f32 {
    if row.g > 0.0 && v4_in_neighborhood(t) {
        return v4_refresh(row);
    }
    if row.g > 0.0 {
        return 1.0 / row.g;
    }
    let (g_new, recip) = v4_bootstrap(sum_sq, count);
    row.g = g_new;
    recip
}

/// Large arm `0x140322493` and the tiny join at `0x14031c9d6`.
/// `0.001` is `xmm11` from `0x14031c47e`. The reciprocal slot is
/// `999.99994 / avg` (`0x1403610dc`) or `~1e30`. Null extras then take
/// the ordinary action dispatch at scale `0.12`.
pub(crate) fn v4_refresh(row: &mut V4Small) -> f32 {
    let g = row.g;
    let mut sum = 0.0f64;
    let mut count = 0u32;
    for &w in &row.bf {
        let p = unpack_half(w) * g;
        if p > 0.0 {
            sum += f64::from(p);
            count = count.wrapping_add(1);
        }
    }
    let tiny_g = f32::from_bits(0x0da24260);
    let tiny_r = f32::from_bits(0x7149f2ca);
    let (new_g, recip) = if count == 0 {
        (tiny_g, tiny_r)
    } else {
        let avg = (sum / f64::from(count)) as f32;
        let thresh = f32::from_bits(0x129e74d1);
        if thresh > avg {
            (tiny_g, tiny_r)
        } else {
            (
                avg * f32::from_bits(0x3a83126f),
                f32::from_bits(0x4479ffff) / avg,
            )
        }
    };
    if count != 0 {
        let scale = g * recip;
        for w in &mut row.bf {
            let p = unpack_half(*w) * scale;
            *w = if p > 0.0 { pack_half(p) } else { 0 };
        }
    }
    row.g = new_g;
    recip
}

pub(crate) fn v4_bootstrap(sum_sq: f64, count: u32) -> (f32, f32) {
    let tiny_g = f32::from_bits(0x0da24260);
    let tiny_r = f32::from_bits(0x7149f2ca);
    if count == 0 {
        return (tiny_g, tiny_r);
    }
    let avg = (sum_sq / f64::from(count)) as f32;
    let thresh = f32::from_bits(0x129e74d1);
    if avg < thresh {
        (tiny_g, tiny_r)
    } else {
        let g = avg * f32::from_bits(0x3a83126f);
        let recip = f32::from_bits(0x4479ffff) / avg;
        (g, recip)
    }
}

pub(crate) fn rsqrt_approx(x: f32) -> f32 {
    1.0 / x.sqrt()
}

/// `q * (1 + ((bits of 0.5/q, as i32) * 2^-23 - 127) * (ln2/200))`.
/// The divide is exact. Pio's `vrcpps` is an approximation of that divide.
pub(crate) fn q_adjust(q: f32) -> f32 {
    let bits = (0.5 / q).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) - 127.0;
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

/// Same product as `q_adjust`. `div / q` is the bit-log input.
/// Three and four actions pass `1/3` or `1/4`. Five through sixteen on
/// the large step pass `1/A`, the vector order at `0x14018dbb4` and
/// `0x1401915d7`.
pub(crate) fn q_adjust_div(q: f32, div: f32) -> f32 {
    let bits = (div / q).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) - 127.0;
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

/// Bit-log of `1/(q * float(A))` from the scalar loop at `0x140178aea`.
/// `-127` is `0x140361070`. The multiply order is `1 / (q * A)`, not
/// `(1/A) / q`.
pub(crate) fn q_adjust_over_a(q: f32, n_act: usize) -> f32 {
    let bits = (1.0 / (q * n_act as f32)).to_bits() as i32;
    let mag = (bits as f32) * f32::from_bits(0x34000000) + f32::from_bits(0xc2fe0000);
    q * (mag * f32::from_bits(0x3b632166) + 1.0)
}

pub(crate) fn pack_half(v: f32) -> u16 {
    if v <= 0.0 {
        return 0;
    }
    let bits = v.to_bits();
    let rounded = (u64::from(bits) + 0x7fff + u64::from((bits >> 16) & 1)) >> 16;
    if rounded > 65535 {
        65535
    } else {
        rounded as u16
    }
}

pub(crate) fn unpack_half(w: u16) -> f32 {
    f32::from_bits(u32::from(w) << 16)
}

// Pio's compare as read, in the same form as `pack_prob`.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn encode_pair(p0: f32, p1: f32) -> (u16, u8) {
    let byte = u8::from(p1 > p0);
    let m = p0.min(p1).max(0.0);
    let x = (m + m).sqrt() * 65535.0 + 0.5;
    if !(x > 0.0) {
        return (0, byte);
    }
    let x = x.min(65535.0);
    (x as u16, byte)
}

pub(crate) fn decode_pair(word: u16, byte: u8) -> (f32, f32) {
    let s = stored_prob(word);
    let w0 = if byte == 0 {
        (1.0 - s).max(0.0)
    } else {
        s.max(0.0)
    };
    let w1 = (1.0 - w0).max(0.0);
    (w0, w1)
}

pub(crate) fn stored_prob(word: u16) -> f32 {
    let c = f32::from_bits(0x37800080);
    let u = f32::from(word);
    0.5 * (c * u) * (c * u)
}

/// Sqrt-pack of one probability. `x <= 0` stores 0. `x >= 0.5` stores 65535.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn pack_prob(x: f32) -> u16 {
    if !(x > 0.0) {
        return 0;
    }
    if x >= 0.5 {
        return 65535;
    }
    let y = (x + x).sqrt() * 65535.0 + 0.5;
    if !(y > 0.0) {
        return 0;
    }
    y.min(65535.0) as u16
}

/// Lowest-index argmax is the omitted action. `words` receives the sqrt-pack
/// of the other probabilities, in increasing action order.
pub(crate) fn encode_wide(p: &[f32], words: &mut [u16]) -> u8 {
    let mut byte = 0usize;
    let mut best = p[0];
    for (i, &v) in p.iter().enumerate().skip(1) {
        if v > best {
            best = v;
            byte = i;
        }
    }
    let mut k = 0;
    for (i, &v) in p.iter().enumerate() {
        if i != byte {
            words[k] = pack_prob(v);
            k += 1;
        }
    }
    byte as u8
}

/// Byte `0..n_act-1` names the large action. Any other byte is action 0.
/// `comp = max(1 - sum(stored), 0)` fills that action. The words fill the rest.
// Indexed on purpose: two counters walk `words` and `out` side by side, one of them skipping an action.
#[allow(clippy::needless_range_loop)]
pub(crate) fn decode_wide(words: &[u16], byte: u8, out: &mut [f32]) {
    let n_act = out.len();
    let large = if (byte as usize) < n_act {
        byte as usize
    } else {
        0
    };
    let n_word = n_act - 1;
    let mut sum = 0.0f32;
    for k in 0..n_word {
        sum += stored_prob(words[k]);
    }
    let comp = (1.0 - sum).max(0.0);
    let mut k = 0;
    for i in 0..n_act {
        if i == large {
            out[i] = comp;
        } else {
            out[i] = stored_prob(words[k]);
            k += 1;
        }
    }
}

/// `0x14013ed30`. Bits 0 and 7 both clear, or a null payload, store nothing.
/// Bit 30 calls `0x140196810` and wins over bit 31. Bit 31 calls
/// `0x140185e90`. One child or a zero width stores nothing. Bit 0 copies
/// every lane below the width. Bit 7, with bit 0 clear, copies a lane whose
/// mask byte is nonzero. The front becomes the anchor. `strat_sum` is that
/// front: the halfword decode, or `1 - sum` with no floor on `v4_large`.
/// `x`, `bf`, and `g` stay. A river lane is the strength position.
pub fn v4_lock_copy(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
    flags: u64,
) {
    let n_act = a.actions.len();
    if n_act <= 1 || (!a.locked && a_pio.as_ref().is_none_or(|p| p.combo_lock.is_none())) {
        return;
    }
    let width = hand_width(&a.board) as usize;
    if width == 0 {
        return;
    }
    let n = hands.len();
    if a.strat_sum.len() != n_act * n {
        return;
    }
    let large = flags & 0x4000_0000 != 0;
    if !large && flags & 0x8000_0000 == 0 {
        return;
    }
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let mut take = vec![false; n];
    for h in 0..n {
        let (c1, c2) = hands[h];
        let combo = combo_index(c1, c2);
        let lane = strength
            .as_ref()
            .map(|pos| pos[combo] as usize)
            .unwrap_or(combo);
        if lane >= width {
            continue;
        }
        take[h] = a.locked
            || a_pio
                .as_ref()
                .and_then(|p| p.combo_lock.as_ref())
                .is_some_and(|mask| mask.get(lane).is_some_and(|b| *b != 0));
    }
    if large {
        snap_v4_large(a, a_pio, n_act, n, &take);
    } else {
        snap_v4_small(a, a_pio, n_act, n, &take);
    }
}

// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn snap_v4_small(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &mut PioSlot,
    n_act: usize,
    n: usize,
    take: &[bool],
) {
    let n_word = n_act - 1;
    let pair = n_act == 2;
    let wide = (3..=16).contains(&n_act);
    if !pair && !wide {
        return;
    }
    let mut decoded = vec![None; n];
    {
        let Some(v4) = a_pio.as_mut().and_then(|p| p.v4.as_mut()) else {
            return;
        };
        let ok = if pair {
            v4.front_word.len() == n
                && v4.front_byte.len() == n
                && v4.anchor_word.len() == n
                && v4.anchor_byte.len() == n
        } else {
            v4.front_word.len() == n_word * n
                && v4.front_byte.len() == n
                && v4.anchor_word.len() == n_word * n
                && v4.anchor_byte.len() == n
        };
        if !ok {
            return;
        }
        for h in 0..n {
            if !take[h] {
                continue;
            }
            if pair {
                v4.front_word[h] = v4.anchor_word[h];
                v4.front_byte[h] = v4.anchor_byte[h];
                let (w0, w1) = decode_pair(v4.front_word[h], v4.front_byte[h]);
                decoded[h] = Some(vec![w0, w1]);
            } else {
                for k in 0..n_word {
                    v4.front_word[k * n + h] = v4.anchor_word[k * n + h];
                }
                v4.front_byte[h] = v4.anchor_byte[h];
                let mut words = [0u16; 15];
                for k in 0..n_word {
                    words[k] = v4.front_word[k * n + h];
                }
                let mut w = [0.0f32; 16];
                decode_wide(&words[..n_word], v4.front_byte[h], &mut w[..n_act]);
                decoded[h] = Some(w[..n_act].to_vec());
            }
        }
    }
    for (h, row) in decoded.into_iter().enumerate() {
        let Some(row) = row else {
            continue;
        };
        for (k, v) in row.into_iter().enumerate() {
            a.strat_sum[k * n + h] = v;
        }
    }
}
