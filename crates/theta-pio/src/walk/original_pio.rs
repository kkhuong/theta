use super::*;

/// Flop or turn divisor after `original_pio_strategy_load` (`0x140136040`).
///
/// Streets 3 and 4 use the same mask and the same `M` as
/// `v4_flop_turn_line_quotient`. Row 0 is the stored front. Two actions
/// rebuild row 1 as `max(0, 1 - front)` (`0x140137306`). A wider menu
/// copies source row 1. An empty lane's front is 0, so two actions store
/// `1` there. The walker sum is +0, so this returns `+0 / dot`. Street 5
/// gathers through the published int16 pack and is not this function.
pub fn original_pio_line_quotient(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<f64> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    let mut plane0 = [0.0f32; NUM_COMBOS];
    let mut plane1 = [0.0f32; NUM_COMBOS];
    if n_act == 2 {
        for lane in plane1.iter_mut().take(width) {
            *lane = 1.0;
        }
    }
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        let front = a.strat_sum[h];
        plane0[at] = front;
        if n_act == 2 {
            let rem = 1.0 - front;
            plane1[at] = if rem > 0.0 { rem } else { 0.0 };
        } else {
            plane1[at] = a.strat_sum[n + h];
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

/// Lane count from `0x1400b75c0` after `original_pio_strategy_load`.
///
/// The counter walks every lane of the two rows. A lane counts unless
/// both are `+0`. Two actions store `max(0, 1 - front)` on row 1, so a
/// zero front is `(0, 1)` and every lane below the width counts. Three
/// or more actions copy source row 1. An empty lane stays `(0, 0)` and
/// drops. Street 5 writes only `width` lanes into the `0x14b8` row and
/// the caller does not memset the rest, so a river is not this count.
pub fn original_pio_diff_lane_count(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<u32> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if n_act < 2 || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    let width = hand_width(&a.board);
    if width <= 0 {
        return None;
    }
    let width = width as usize;
    if n_act == 2 {
        return Some(width as u32);
    }
    let mut live = vec![false; width];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= width {
            continue;
        }
        let a0 = a.strat_sum[h];
        let a1 = a.strat_sum[n + h];
        live[at] = !(a0 == 0.0 && a1 == 0.0);
    }
    Some(live.iter().filter(|z| **z).count() as u32)
}

pub(crate) fn original_pio_loaded_rows(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<Vec<f32>> {
    let n_board = a.board.len();
    if n_board != 3 && n_board != 4 {
        return None;
    }
    let n_act = a.actions.len();
    if !(2..=7).contains(&n_act) || a.player > 1 {
        return None;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return None;
    }
    if hand_width(&a.board) as usize != NUM_COMBOS {
        return None;
    }
    let mut rows = vec![0.0f32; n_act * NUM_COMBOS];
    let last = n_act - 1;
    for lane in 0..NUM_COMBOS {
        rows[last * NUM_COMBOS + lane] = 1.0;
    }
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at >= NUM_COMBOS {
            continue;
        }
        let mut early = 0.0f32;
        for k in 0..last {
            let v = a.strat_sum[k * n + h];
            rows[k * NUM_COMBOS + at] = v;
            early += v;
        }
        let rem = 1.0 - early;
        rows[last * NUM_COMBOS + at] = if rem > 0.0 { rem } else { 0.0 };
    }
    Some(rows)
}

/// Root `show_strategy_pp` after `original_pio_strategy_load`.
///
/// Action 0 is the stored front. A build-zero front compares equal to 0
/// on every lane, so the reply is the newline. A front that is not 0 at
/// a lane at or above 245, with a positive loaded sum, calls the printer.
/// Street 5 is not this load's stored width.
pub fn original_pio_strategy_pp(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> Option<StrategyPpStop> {
    strategy_pp_stop(&original_pio_loaded_rows(a, hands)?, a.actions.len())
}

/// `set_equal_strats` on a built `original_pio` tree.
///
/// Streets 1 through 4, and a river that does not take the mask fill,
/// store `1/n` in the first `n - 1` payload rows. The last action is not
/// in that payload. `show_strategy` averages the stored row, and the walk
/// plays `1 - sum`, so the last slot is that residual. A lock copies the
/// pre-fill snapshot back (`0x140139180`), so the row stays. A combo
/// mask writes `1/n` where the byte is 0 and keeps the old lane where
/// the byte is nonzero (`0x14013d790`). Street 0 is left alone. A river
/// mask stores `1/(n-1)` on actions `0 .. n-2` when the counter is 0, and
/// `1/n` when it is not. The last action is the residual. Regrets stay.
/// The mask byte is read at the strength position, including a combo
/// index past 1080. `small` is bit `0x2000`: `0x14013e292` packs each
/// stored front through `0x140131370`. A uniform front is at most `0.5`,
/// so the pack is `x * 65536` then `vcvtps2ph`. The last action stays
/// `max(0, 1 - sum)` of those expanded fronts.
pub fn original_pio_set_equal_tree(
    node: &mut Node,
    pio: &PioNodes,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    match node {
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            original_pio_equal_action(a, a_pio, hands, small);
            for child in &mut a.children {
                original_pio_set_equal_tree(child, pio, hands, small);
            }
        }
        Node::Chance(c) => {
            for child in c.children_mut().iter_mut() {
                original_pio_set_equal_tree(child, pio, hands, small);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

pub(crate) fn original_pio_equal_action(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let n_act = a.actions.len();
    if n_act < 2 || a.locked {
        return;
    }
    let street = a.board.len();
    if street == 0 {
        return;
    }
    if street == 5 && river_equal_uses_mask(a.player, &a.children) {
        original_pio_river_mask(a, a_pio, hands, small);
        return;
    }
    let hands = &hands[a.player];
    let n = hands.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let width = hand_width(&a.board) as usize;
    // Held apart from the v4 rows written below (both are in `a_pio`).
    let mask_owned = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let share = 1.0 / n_act as f32;
    for (h, &(c1, c2)) in hands.iter().enumerate() {
        let idx = combo_index(c1, c2);
        if idx >= width {
            continue;
        }
        // Byte 0 keeps the reloaded `1/n`. A nonzero byte copies the
        // saved row (`cmpb` at `0x14013de60` in the narrow loop).
        if mask.is_some_and(|bytes| bytes.get(idx).copied().unwrap_or(1) != 0) {
            continue;
        }
        let mut acc = 0.0f32;
        for k in 0..n_act - 1 {
            a.strat_sum[k * n + h] = share;
            acc += share;
        }
        a.strat_sum[(n_act - 1) * n + h] = 1.0 - acc;
        if small {
            let mut sum = 0.0f32;
            for k in 0..n_act - 1 {
                let y = original_pio_f16(a.strat_sum[k * n + h]);
                a.strat_sum[k * n + h] = y;
                sum += y;
            }
            let rem = 1.0 - sum;
            a.strat_sum[(n_act - 1) * n + h] = if rem > 0.0 { rem } else { 0.0 };
        }
    }
}

/// Flag-0 street-5 mask fill. A zero counter stores `1/(n-1)` on actions
/// `0 .. n-2`. A nonzero counter stores `1/n`. The last action is the
/// residual. Regrets stay. A nonzero mask byte at the strength position
/// keeps the stored row. A combo index past 1080 is still written.
pub(crate) fn original_pio_river_mask(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let mine = &hands[a.player];
    let n_act = a.actions.len();
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    // Held apart from the v4 rows written below (both are in `a_pio`).
    let mask_owned = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let mask = mask_owned.as_deref();
    let (pos, counters) = river_mask_counters(a, hands);
    let share_n = 1.0 / n_act as f32;
    let share_nm1 = 1.0 / (n_act - 1) as f32;
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let combo = combo_index(c1, c2);
        let at = pos[combo] as usize;
        if mask.is_some_and(|bytes| bytes.get(at).copied().unwrap_or(1) != 0) {
            continue;
        }
        let front_share = if counters[combo] == 0 {
            share_nm1
        } else {
            share_n
        };
        if small {
            let mut sum = 0.0f32;
            for k in 0..n_act - 1 {
                let y = original_pio_f16(front_share);
                a.strat_sum[k * n + h] = y;
                sum += y;
            }
            let rem = 1.0 - sum;
            a.strat_sum[(n_act - 1) * n + h] = if rem > 0.0 { rem } else { 0.0 };
        } else {
            let mut acc = 0.0f32;
            for k in 0..n_act - 1 {
                a.strat_sum[k * n + h] = front_share;
                acc += front_share;
            }
            a.strat_sum[(n_act - 1) * n + h] = 1.0 - acc;
        }
    }
}

/// `0.07`, `1.07`, `1.8`, `1.44`, `0.7`, `2e-5` at `0x1403591a0`, `0x1403591f0`,
/// `0x140359194`, `0x140359198`, `0x1403592c0`, and `0x140359200`.
pub(crate) const ORIGINAL_PIO_WEIGHT: f32 = f32::from_bits(0x3d8f5c29);

pub(crate) const ORIGINAL_PIO_BOOST: f32 = f32::from_bits(0x3f88f5c3);

pub(crate) const ORIGINAL_PIO_STREET: f32 = f32::from_bits(0x3fe66666);

pub(crate) const ORIGINAL_PIO_RIVER: f32 = f32::from_bits(0x3fb851ec);

pub(crate) const ORIGINAL_PIO_CAP: f32 = f32::from_bits(0x3f333333);

pub(crate) const ORIGINAL_PIO_POS: f32 = f32::from_bits(0x37a7c5ac);

/// f64 `5e-5` at `0x1403591f8`.
pub(crate) const ORIGINAL_PIO_REACH: f64 = f64::from_bits(0x3f0a36e2eb1c432d);

pub(crate) fn original_pio_root_step(
    cards: usize,
    root: &Node,
    hands: &[Vec<(Card, Card)>; 2],
) -> f32 {
    match cards {
        5 => f32::from_bits(0x3f000000),
        4 => f32::from_bits(0x3f266666),
        3 => original_pio_flop_step(root, hands),
        // Street bytes other than 3, 4, and 5 do not take this product.
        // A hiros board is 3 to 5 cards.
        _ => f32::from_bits(0x3f800000),
    }
}

/// Flop half of the shared step setup. `0x140034550` is the max chip ratio.
/// `0x14003ee90` is the max lead-change count. `0x1400b75c0` counts the 1,326
/// lanes whose two rows are not both `+0.0`. The call is on the type-4 tree,
/// so those rows are the two starting ranges. A combo missing from both hand
/// lists is treated as `+0`. A combo that uses a board card is not in the list.
pub(crate) fn original_pio_flop_step(root: &Node, hands: &[Vec<(Card, Card)>; 2]) -> f32 {
    let ratio = original_pio_chip_ratio(root);
    let mult = if ratio < f32::from_bits(0x3f051eb8) {
        f32::from_bits(0x3fc00000)
    } else {
        f32::from_bits(0x3f800000)
    };
    mult * original_pio_flop_poly(original_pio_range_lanes(hands), original_pio_leads(root))
}

pub(crate) fn original_pio_flop_poly(lanes: i32, leads: i32) -> f32 {
    let x = lanes as f32;
    if leads > 1 {
        let capped = (x * f32::from_bits(0x3ada740e)).min(f32::from_bits(0x3f800000));
        let inner = f32::from_bits(0x3f4ccccd) + f32::from_bits(0x3e4ccccd) * capped;
        inner * f32::from_bits(0x3f59999a)
    } else {
        let capped = (x * f32::from_bits(0x3b23d70a)).min(1.0);
        let wide = f64::from_bits(0x3fc999999999999a) * f64::from(capped)
            + f64::from_bits(0x3fe99999a0000000);
        wide as f32
    }
}

/// Lanes of the two range rows that are not both `+0.0`.
pub(crate) fn original_pio_range_lanes(hands: &[Vec<(Card, Card)>; 2]) -> i32 {
    let mut seen = [false; 1326];
    let mut n = 0i32;
    for side in hands {
        for &(a, b) in side {
            let i = combo_index(a, b);
            if !seen[i] {
                seen[i] = true;
                n += 1;
            }
        }
    }
    n
}

pub(crate) fn original_pio_shorts(node: &Node) -> [u16; 2] {
    let invested = match node {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => *invested,
        // A chance node after a check or a call has equal shorts. The lead
        // predicate only cares whether the two shorts differ, so a tie here
        // matches that node.
        Node::Chance(_) => [0.0, 0.0],
    };
    [invested[0].round() as u16, invested[1].round() as u16]
}

/// True when the child's chip-short order is the reverse of the parent's,
/// or the parent is tied and the child is not.
pub(crate) fn original_pio_lead_flip(parent: [u16; 2], child: [u16; 2]) -> bool {
    let p = i32::from(parent[0]) - i32::from(parent[1]);
    let c = i32::from(child[0]) - i32::from(child[1]);
    if p == 0 {
        c != 0
    } else if p > 0 {
        c < 0
    } else {
        c > 0
    }
}

/// `0x14003ee90`: how many children reverse the chip-short lead, then the
/// max of that count over the tree. Chance and the type-4 root follow child 0.
pub(crate) fn original_pio_leads(node: &Node) -> i32 {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => 0,
        Node::Chance(c) => c.children().first().map(original_pio_leads).unwrap_or(0),
        Node::Action(a) => {
            let parent = original_pio_shorts(node);
            let mut n = 0i32;
            for child in &a.children {
                if original_pio_lead_flip(parent, original_pio_shorts(child)) {
                    n += 1;
                }
            }
            a.children.iter().map(original_pio_leads).fold(n, i32::max)
        }
    }
}

/// `0x140034550`. Terminals are 0. Chance follows child 0. A decision is the
/// max of its children and `(child0's acting short - the other parent's short)
/// / (pot + 2 * min(parent shorts))`. The shorts are this tree's invested chips.
pub(crate) fn original_pio_chip_ratio(node: &Node) -> f32 {
    match node {
        Node::Fold { .. } | Node::Showdown { .. } => 0.0,
        Node::Chance(c) => c
            .children()
            .first()
            .map(original_pio_chip_ratio)
            .unwrap_or(0.0),
        Node::Action(a) => {
            let nested = a
                .children
                .iter()
                .map(original_pio_chip_ratio)
                .fold(0.0f32, f32::max);
            let Some(child) = a.children.first() else {
                return nested;
            };
            let parent = original_pio_shorts(node);
            let child_s = original_pio_shorts(child);
            let actor = a.player;
            let diff = f32::from(child_s[actor]) - f32::from(parent[1 - actor]);
            let den = a.pot as f32 + 2.0 * f32::from(parent[0].min(parent[1]));
            nested.max(diff / den)
        }
    }
}

// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn original_pio_scale(step: f32, cards: usize, den: f32) -> f32 {
    if !(den > 0.0) {
        return 0.0;
    }
    let factor = if cards == 5 {
        ORIGINAL_PIO_RIVER
    } else {
        ORIGINAL_PIO_STREET
    };
    step * ORIGINAL_PIO_BOOST * factor / den
}

pub(crate) fn original_pio_den(pot: f64, child: &Node) -> f32 {
    let invested = match child {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } => *invested,
        Node::Showdown { invested, .. } => *invested,
        Node::Chance(_) => [0.0, 0.0],
    };
    (pot + invested[0].max(invested[1])) as f32
}

/// Round-to-nearest-even f32 → binary16. `vcvtps2ph` with immediate 0 uses
/// MXCSR, which a fresh image leaves at round-nearest-even.
pub(crate) fn f32_to_f16_bits(value: f32) -> u16 {
    let x = value.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let mant = x & 0x007f_ffff;
    let exp = (x >> 23) & 0xff;
    if exp == 0xff {
        if mant == 0 {
            return sign | 0x7c00;
        }
        return sign | 0x7e00 | ((mant >> 13) as u16 & 0x01ff);
    }
    let unbiased = exp as i32 - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -14 {
        if unbiased < -25 {
            return sign;
        }
        let shift = (-14 - unbiased) as u32;
        let full = mant | 0x0080_0000;
        let shifted = full >> (shift + 13);
        let round_bit = (full >> (shift + 12)) & 1;
        let sticky = full & ((1 << (shift + 12)) - 1);
        let mut keep = shifted;
        if round_bit == 1 && (sticky != 0 || (keep & 1) == 1) {
            keep += 1;
        }
        return sign | (keep as u16);
    }
    let mut half_exp = (unbiased + 15) as u32;
    let mut keep = mant >> 13;
    let remainder = mant & 0x1fff;
    if remainder > 0x1000 || (remainder == 0x1000 && (keep & 1) == 1) {
        keep += 1;
        if keep == 0x400 {
            keep = 0;
            half_exp += 1;
            if half_exp > 30 {
                return sign | 0x7c00;
            }
        }
    }
    sign | ((half_exp as u16) << 10) | (keep as u16)
}

pub(crate) fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h as u32) & 0x8000) << 16;
    let exp = ((h >> 10) & 0x1f) as u32;
    let mant = (h & 0x03ff) as u32;
    let bits = if exp == 0 {
        if mant == 0 {
            sign
        } else {
            let mut m = mant;
            let mut e = 127 - 14;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x3ff;
            sign | (e << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7f80_0000 | (mant << 13)
    } else {
        sign | ((exp + (127 - 15)) << 23) | (mant << 13)
    };
    f32::from_bits(bits)
}

/// `0x140359290` is 65536, `0x140359294` is 0.5, `0x140359298` is the bias,
/// `0x14035929c` is `2^-16`, and `0x1403592a0` is the inverse bias.
pub(crate) const ORIGINAL_PIO_F16_SCALE: f32 = f32::from_bits(0x4780_0000);

pub(crate) const ORIGINAL_PIO_F16_HALF: f32 = f32::from_bits(0x3f00_0000);

pub(crate) const ORIGINAL_PIO_F16_BIAS: f32 = f32::from_bits(0xc780_0001);

pub(crate) const ORIGINAL_PIO_F16_INV: f32 = f32::from_bits(0x3780_0000);

pub(crate) const ORIGINAL_PIO_F16_UNDO: f32 = f32::from_bits(0x3f80_0001);

/// One stored front probability under `small_strats on` for `original_pio`.
/// Values above 0.5 are biased negative before the float16 store so the
/// expand lands back near the same probability.
pub(crate) fn original_pio_f16(s: f32) -> f32 {
    if !s.is_finite() {
        return s;
    }
    let encoded = if s > ORIGINAL_PIO_F16_HALF {
        s * ORIGINAL_PIO_F16_SCALE + ORIGINAL_PIO_F16_BIAS
    } else {
        s * ORIGINAL_PIO_F16_SCALE
    };
    let h = f16_to_f32(f32_to_f16_bits(encoded));
    if h < 0.0 {
        h * ORIGINAL_PIO_F16_INV + ORIGINAL_PIO_F16_UNDO
    } else {
        h * ORIGINAL_PIO_F16_INV
    }
}

/// Flag-0 `set_strategy` (`0x140139180` with bits 15, 30, and 31 clear).
///
/// Rows `0 .. n-2` stay the source floats. The last action is `1 - sum`
/// with no floor. `small` is bit `0x2000`: those fronts take `0x140131370`
/// and the last action is `max(0, 1 - sum)`. Fewer than two actions stores
/// nothing.
pub fn original_pio_set_strategy_hand(row: &mut [f32], small: bool) {
    if row.len() < 2 {
        return;
    }
    if small {
        quantize_original_pio_small(row);
        return;
    }
    let front = row.len() - 1;
    let sum: f32 = row[..front].iter().sum();
    row[front] = 1.0 - sum;
}

/// Pack the first `n - 1` actions and rebuild the last as `max(0, 1 - sum)`.
pub(crate) fn quantize_original_pio_small(row: &mut [f32]) {
    let n = row.len();
    if n < 2 {
        return;
    }
    let front = n - 1;
    let mut sum = 0.0f32;
    for x in &mut row[..front] {
        let y = original_pio_f16(*x);
        *x = y;
        sum += y;
    }
    let rem = 1.0 - sum;
    row[front] = if rem > 0.0 { rem } else { 0.0 };
}

/// The starting strategy of a fresh decision: `1/n` on every action for every hand the player can hold,
/// on every street. A locked node and a hand under a combo lock keep their rows.
///
/// Not `original_pio_equal_action` (the `set_equal_strats` fill): on the river that fill leaves the combos
/// whose index is 1081 or more at zero (they play the last action only) and gives a masked two-action
/// node `1/(n-1)` = 1 on its first action. Both are pure strategies, and `original_pio_hand` weights each
/// action's move by its own probability, so a pure row never moves again: river solves stayed exploitable
/// for 23-47 % of the pot whatever the iteration count (audit 2026-12-22, `walks_converge_on_a_river`).
pub(crate) fn original_pio_start_action(
    a: &mut theta_postflop::tree::ActionNode,
    a_pio: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    let n_act = a.actions.len();
    if n_act < 2 || a.locked || a.board.is_empty() {
        return;
    }
    let mine = &hands[a.player];
    let n = mine.len();
    if n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let mask_owned = a_pio.as_ref().and_then(|p| p.combo_lock.clone());
    let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
    let share = 1.0 / n_act as f32;
    let mut row = vec![0.0f32; n_act];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let idx = combo_index(c1, c2);
        let byte_at = strength.as_ref().map_or(idx, |pos| pos[idx] as usize);
        if mask_owned
            .as_deref()
            .is_some_and(|bytes| bytes.get(byte_at).copied().unwrap_or(0) != 0)
        {
            continue;
        }
        let mut acc = 0.0f32;
        for x in &mut row[..n_act - 1] {
            *x = share;
            acc += share;
        }
        row[n_act - 1] = 1.0 - acc;
        if small {
            quantize_original_pio_small(&mut row);
        }
        for (k, x) in row.iter().enumerate() {
            a.strat_sum[k * n + h] = *x;
        }
    }
}

pub(crate) fn original_pio_init(
    node: &mut Node,
    pio: &PioNodes,
    hands: &[Vec<(Card, Card)>; 2],
    small: bool,
) {
    match node {
        Node::Action(a) => {
            let mut a_slot = pio.slot(a.id);
            let a_pio = &mut *a_slot;
            let n_act = a.actions.len();
            if n_act >= 2 && a.strat_sum.iter().all(|&s| s == 0.0) {
                original_pio_start_action(a, a_pio, hands, small);
            }
            for child in &mut a.children {
                original_pio_init(child, pio, hands, small);
            }
        }
        Node::Chance(ch) => {
            for child in ch.children_mut().iter_mut() {
                original_pio_init(child, pio, hands, small);
            }
        }
        _ => {}
    }
}

/// Played rows. The first `n_act - 1` entries are the stored planes. The last
/// action is `1 - sum`. The acting update floors that remainder at 0. The
/// non-acting split does not.
pub(crate) fn original_pio_probs(
    stored: &[f32],
    n_act: usize,
    n: usize,
    floor_last: bool,
) -> Vec<f32> {
    let mut s = vec![0.0f32; n_act * n];
    if n_act == 0 || n == 0 {
        return s;
    }
    let front = n_act - 1;
    s[..front * n].copy_from_slice(&stored[..front * n]);
    for h in 0..n {
        let mut sum = 0.0f32;
        for a in 0..front {
            sum += s[a * n + h];
        }
        let rem = 1.0 - sum;
        s[front * n + h] = if floor_last { rem.max(0.0) } else { rem };
    }
    s
}

/// `vrcpps` lanes of `weight = p / (p + 0.07)` in `0x14008f4e0`.
///
/// Width above 7 takes `vrcpps` on lanes `0 .. width & !7` (`0x140092c4d`).
/// A remainder above 3 takes exact `vdivps` on action 0 (`0x140092ddc`) and
/// the same `vrcpps` step on every later action (`0x140093233`, `0x140093660`).
/// The scalar tail is `vdivss`. Width 1326 leaves 1324 and 1325 on `vdivss`,
/// and leaves 1320..1323 exact only for action 0. Width 1081 leaves 1080.
pub(crate) fn original_pio_weight_newton(width: usize, lane: usize, action: usize) -> bool {
    if width <= 7 || lane >= width {
        return false;
    }
    let ymm = width & !7;
    if lane < ymm {
        return true;
    }
    let rem = width - ymm;
    rem > 3 && lane < ymm + 4 && action != 0
}

/// `vrcpps` lanes of `alpha`'s reach reciprocal. Groups of 4 (`0x1400942f7`)
/// cover lanes `0 .. width & !3` when the width is above 3. The tail is
/// `vdivss` (`0x140096878`).
pub(crate) fn original_pio_alpha_newton(width: usize, lane: usize) -> bool {
    if width <= 3 || lane >= width {
        return false;
    }
    lane < (width & !3)
}

/// `vrcpps` lanes of `pos / sum_pos`. Same split as the last action's weight:
/// ymm below `width & !7` (`0x1400945c3`), then four `vrcpps` lanes when the
/// remainder is above 3 (`0x1400946d5`). The scalar tail is `vdivss`.
pub(crate) fn original_pio_target_newton(width: usize, lane: usize) -> bool {
    if width <= 7 || lane >= width {
        return false;
    }
    let ymm = width & !7;
    if lane < ymm {
        return true;
    }
    let rem = width - ymm;
    rem > 3 && lane < ymm + 4
}

/// Unfused `vrcpps` step `r + r - r * (x * r)`, or exact `1/x` on a `vdivss` lane.
pub(crate) fn original_pio_recip(x: f32, newton: bool) -> f32 {
    if !newton {
        return 1.0 / x;
    }
    let r = rcp_raw(x);
    (r + r) - r * (x * r)
}

/// One hand of the `original_pio` blend. `old` is the stored rows, and only
/// the first `n - 1` of them are read. The last action played this hand is
/// `max(1 - sum, 0)`. `weight = p / (p + 0.07)`. A vector lane multiplies `p`
/// by one Newton step on `p + 0.07`. `alpha` is 0 when `reach` is not greater
/// than f64 `5e-5`, and otherwise `min(0.7, (scale * acc) / reach)`, with that
/// reciprocal a Newton step on the 4-wide body. The stored fronts become
/// `old * (1 - alpha) + alpha * target`, with `target = pos / sum_pos` when
/// `sum_pos > 2e-5` and 0 otherwise. The last slot is the residual
/// `max(1 - sum of those fronts, 0)`. `width` and `lane` are the strategy
/// stride and the combo index.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn original_pio_hand(
    old: &[f32],
    action_values: &[f32],
    reach: f32,
    scale: f32,
    width: usize,
    lane: usize,
    strat: &mut [f32],
) {
    let n = old.len();
    if n == 0 {
        return;
    }
    let front = n - 1;
    let mut sum_front = 0.0f32;
    for i in 0..front {
        sum_front += old[i];
    }
    let mut p = vec![0.0f32; n];
    p[..front].copy_from_slice(&old[..front]);
    p[front] = (1.0 - sum_front).max(0.0);
    let mut ev = 0.0f32;
    let mut weight = vec![0.0f32; n];
    for i in 0..n {
        let x = p[i] + ORIGINAL_PIO_WEIGHT;
        weight[i] = if original_pio_weight_newton(width, lane, i) {
            p[i] * original_pio_recip(x, true)
        } else {
            p[i] / x
        };
        ev += p[i] * action_values[i];
    }
    let mut sum_pos = 0.0f32;
    let mut acc = 0.0f32;
    let mut pos = vec![0.0f32; n];
    for i in 0..n {
        let d = action_values[i] - ev;
        pos[i] = d.max(0.0);
        sum_pos += pos[i];
        acc += d.abs() * weight[i];
    }
    let alpha_newton = original_pio_alpha_newton(width, lane);
    let alpha = if f64::from(reach) > ORIGINAL_PIO_REACH {
        let prod = scale * acc;
        let raw = if alpha_newton {
            prod * original_pio_recip(reach, true)
        } else {
            prod / reach
        };
        if raw < ORIGINAL_PIO_CAP {
            raw
        } else {
            ORIGINAL_PIO_CAP
        }
    } else {
        0.0
    };
    if sum_pos > ORIGINAL_PIO_POS {
        let target_newton = original_pio_target_newton(width, lane);
        let inv = if target_newton {
            original_pio_recip(sum_pos, true)
        } else {
            0.0
        };
        let keep = 1.0 - alpha;
        for i in 0..front {
            let target = if target_newton {
                pos[i] * inv
            } else {
                pos[i] / sum_pos
            };
            strat[i] = old[i] * keep + alpha * target;
        }
    } else {
        let keep = 1.0 - alpha;
        for i in 0..front {
            strat[i] = old[i] * keep;
        }
    }
    let mut stored = 0.0f32;
    for i in 0..front {
        stored += strat[i];
    }
    strat[front] = (1.0 - stored).max(0.0);
}

/// `original_pio` walk. A locked node and a hand under a combo lock (`ActionNode::frozen`) are played and
/// not updated, as in `pio_cfr_walk`. (Until 2026-12-26 this walk updated both: a nodelock drifted to the
/// unlocked answer.)
// The arguments are separate inputs of one routine; a struct would only rename them.
#[allow(clippy::too_many_arguments)]
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn original_pio_walk(
    g: &Tables,
    node: &mut Node,
    dead: &DeadActions,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    step: f32,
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
                let mut v = original_pio_walk(
                    g, child, dead, trav, &rt, &ro, step, rake, child_par, small, iso,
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
                return original_pio_walk(
                    g,
                    &mut a.children[0],
                    dead,
                    trav,
                    reach_t,
                    reach_o,
                    step,
                    rake,
                    par,
                    small,
                    iso,
                );
            }
            let p = a.player;
            let n = g.hands[p].len();
            if p == trav {
                let dmask = dead_mask(dead, a.id, n_act);
                let mut strat = original_pio_probs(&a.strat_sum, n_act, n, true);
                if let Some(m) = dmask {
                    mask_dead_rows(&mut strat, m, n);
                }
                let mut vals: Vec<Vec<f64>> = a
                    .children
                    .iter_mut()
                    .map(|child| {
                        original_pio_walk(
                            g, child, dead, trav, reach_t, reach_o, step, rake, par, small, iso,
                        )
                    })
                    .collect();
                let mut mass = fold_values(g, trav, reach_o, 1.0);
                // Same buffer as `pio_cfr`: a check child leaves the sum of
                // the line matchups, and the played weights sum to 1, so
                // that sum is matchup(arg4). The add runs before the blend.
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
                let den = original_pio_den(a.pot, &a.children[0]);
                let scale = original_pio_scale(step, a.board.len(), den);
                let width = hand_width(&a.board) as usize;
                let mut old = vec![0.0f32; n_act];
                let mut av = vec![0.0f32; n_act];
                let mut ss = vec![0.0f32; n_act];
                let held = a.frozen().map(<[bool]>::to_vec);
                for h in 0..n {
                    if held.as_ref().is_some_and(|f| f[h]) {
                        continue;
                    }
                    for i in 0..n_act {
                        old[i] = a.strat_sum[i * n + h];
                        av[i] = vals[i][h] as f32;
                    }
                    let (c1, c2) = g.hands[p][h];
                    original_pio_hand(
                        &old,
                        &av,
                        mass[h] as f32,
                        scale,
                        width,
                        combo_index(c1, c2),
                        &mut ss,
                    );
                    if small {
                        quantize_original_pio_small(&mut ss);
                    }
                    for i in 0..n_act {
                        a.strat_sum[i * n + h] = ss[i];
                    }
                }
                if let Some(m) = dmask {
                    mask_dead_rows(&mut a.strat_sum, m, n);
                }
                v
            } else {
                let mut strat = original_pio_probs(&a.strat_sum, n_act, n, false);
                if let Some(m) = dead_mask(dead, a.id, n_act) {
                    mask_dead_rows(&mut strat, m, n);
                }
                let nt = g.hands[trav].len();
                a.children
                    .iter_mut()
                    .enumerate()
                    .map(|(i, child)| {
                        let r: Vec<f32> = (0..n).map(|h| reach_o[h] * strat[i * n + h]).collect();
                        original_pio_walk(
                            g, child, dead, trav, reach_t, &r, step, rake, par, small, iso,
                        )
                    })
                    .fold(vec![0.0; nt], add)
            }
        }
    }
}
