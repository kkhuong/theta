//! What Pio's algorithms do alike with the rows of a decision: a row is one number per hand, a decision has one row per action (`k * n + h`: action
//! `k`, hand `h` of `n`). A hand's **lane** is its place in Pio's own rows of `hand_width` numbers.

use super::*;

/// The lane of each hand on a board: the combo's index, on the river its place by strength. A river hand whose index is past the width has a lane
/// all the same.
pub(crate) struct Lanes {
    pub width: usize,
    by_strength: Option<[u16; NUM_COMBOS]>,
}

impl Lanes {
    pub fn on(board: &[Card]) -> Lanes {
        Lanes { width: hand_width(board).max(0) as usize, by_strength: (board.len() == 5).then(|| river_strength_pos(board)) }
    }

    /// None: a hand without a lane (blocked by the board).
    pub fn of(&self, hand: (Card, Card)) -> Option<usize> {
        let combo = combo_index(hand.0, hand.1);
        let at = self.by_strength.as_ref().map_or(combo, |place| usize::from(place[combo]));
        (at < self.width).then_some(at)
    }
}

/// The first 169 lanes of an action's row: `fill` where no hand of `mine` has the lane, nothing from the width on.
pub(crate) fn class_lanes(lanes: &Lanes, mine: &[(Card, Card)], fill: f32, of: impl Fn(usize) -> f32) -> [f32; 169] {
    let mut out = [0.0f32; 169];
    out[..lanes.width.min(169)].fill(fill);
    for (h, &hand) in mine.iter().enumerate() {
        if let Some(lane) = lanes.of(hand).filter(|&lane| lane < 169) {
            out[lane] = of(h);
        }
    }
    out
}

/// The lanes of a combo lock at a decision, if it has one.
pub(crate) struct HeldLanes(Option<Vec<u8>>);

impl HeldLanes {
    /// Held apart from the v4 rows that are written meanwhile (both are in the slot).
    pub fn of(slot: &PioSlot) -> HeldLanes {
        HeldLanes(slot.as_ref().and_then(|p| p.combo_lock.clone()))
    }

    /// Whether the hand on the lane keeps its strategy: its byte is not 0, or there is none.
    pub fn holds(&self, lane: usize) -> bool {
        self.0.as_deref().is_some_and(|bytes| bytes.get(lane).copied().unwrap_or(1) != 0)
    }
}

/// Every decision below `node`, parents first, with what Pio keeps of it.
pub(crate) fn each_decision(node: &mut Node, pio: &PioNodes, f: &mut impl FnMut(&mut ActionNode, &mut PioSlot)) {
    match node {
        Node::Action(a) => {
            let mut slot = pio.slot(a.id);
            f(a, &mut slot);
            drop(slot);
            a.children.iter_mut().for_each(|child| each_decision(child, pio, f));
        }
        Node::Chance(c) => c.children_mut().iter_mut().for_each(|child| each_decision(child, pio, f)),
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// The strategy that is played where the rows of all actions but the last are stored: the last one's is `1 - sum`, with `floor` not below 0.
pub(crate) fn played_rows(stored: &[f32], n_act: usize, n: usize, floor: bool) -> Vec<f32> {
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
        s[front * n + h] = if floor { rem.max(0.0) } else { rem };
    }
    s
}

/// A hand's strategy as `small_strats on` keeps it: every action but the last through `pack` (to 16 bits and back), the last `max(0, 1 - sum)`.
pub(crate) fn pack_hand(row: &mut [f32], pack: impl Fn(f32) -> f32) {
    let Some((last, fronts)) = row.split_last_mut().filter(|(_, fronts)| !fronts.is_empty()) else { return };
    let mut sum = 0.0f32;
    for x in fronts {
        *x = pack(*x);
        sum += *x;
    }
    let rem = 1.0 - sum;
    *last = if rem > 0.0 { rem } else { 0.0 };
}

/// `share` on every action but the last, which has the rest; `packed`: as `small_strats on` keeps it.
fn share_out(share: f32, n_act: usize, packed: Option<fn(f32) -> f32>) -> Vec<f32> {
    let mut row = vec![share; n_act];
    match packed {
        Some(pack) => pack_hand(&mut row, pack),
        None => row[n_act - 1] = 1.0 - row[1..].iter().fold(0.0f32, |sum, x| sum + x),
    }
    row
}

/// `set_equal_strats` at a decision of `original_pio` or `pio_cfr`: `1/n` on each action of every hand that no lock holds. On a river that takes the
/// mask fill ([`river_equal_uses_mask`]) a hand whose counter is 0 has `1/(n-1)` on all but the last action, and a combo index past 1080 is
/// written too. `also(a, h, last)`: what else the algorithm writes for hand `h`; `last`: whether its last action is played.
pub(crate) fn play_equally(
    a: &mut ActionNode,
    slot: &PioSlot,
    hands: &[Vec<(Card, Card)>; 2],
    packed: Option<fn(f32) -> f32>,
    mut also: impl FnMut(&mut ActionNode, usize, bool),
) {
    let (n_act, n) = (a.actions.len(), hands[a.player].len());
    if n_act < 2 || a.locked || a.board.is_empty() || n == 0 || a.strat_sum.len() != n_act * n {
        return;
    }
    let held = HeldLanes::of(slot);
    let by_counter = (a.board.len() == 5 && river_equal_uses_mask(a.player, &a.children)).then(|| river_mask_counters(a, hands));
    let width = hand_width(&a.board) as usize;
    let (all, all_but_last) = (share_out(1.0 / n_act as f32, n_act, packed), share_out(1.0 / (n_act - 1) as f32, n_act, packed));
    for (h, &(c1, c2)) in hands[a.player].iter().enumerate() {
        let combo = combo_index(c1, c2);
        let (lane, last) = match &by_counter {
            Some((place, counters)) => (usize::from(place[combo]), counters[combo] != 0),
            None if combo < width => (combo, true),
            None => continue,
        };
        if held.holds(lane) {
            continue;
        }
        for (k, &x) in if last { &all } else { &all_but_last }.iter().enumerate() {
            a.strat_sum[k * n + h] = x;
        }
        also(a, h, last);
    }
}

/// The rows of a flop or turn decision by lane, from `stored` (a row per action, a number per hand); None on another street, or without them.
pub(crate) fn rows_by_lane(a: &ActionNode, hands: &[Vec<(Card, Card)>; 2], stored: &[f32]) -> Option<(Vec<f32>, usize)> {
    let (n_act, width) = (a.actions.len(), hand_width(&a.board));
    if !matches!(a.board.len(), 3 | 4) || n_act < 2 || a.player > 1 || width <= 0 {
        return None;
    }
    let (mine, width) = (&hands[a.player], width as usize);
    let n = mine.len();
    if n == 0 || stored.len() != n_act * n {
        return None;
    }
    let mut rows = vec![0.0f32; n_act * width];
    for (h, &(c1, c2)) in mine.iter().enumerate() {
        let at = combo_index(c1, c2);
        if at < width {
            (0..n_act).for_each(|k| rows[k * width + at] = stored[k * n + h]);
        }
    }
    Some((rows, width))
}

/// [`rows_by_lane`] of a decision that `show_strategy_pp` prints: seven actions at the most, and a lane for every combo.
pub(crate) fn rows_to_print(a: &ActionNode, hands: &[Vec<(Card, Card)>; 2], stored: &[f32]) -> Option<Vec<f32>> {
    rows_by_lane(a, hands, stored).filter(|(_, width)| a.actions.len() <= 7 && *width == NUM_COMBOS).map(|(rows, _)| rows)
}

/// How many lanes have a number that is not 0 in the first two rows.
pub(crate) fn lanes_in_play(rows: &[f32], width: usize) -> u32 {
    (0..width).filter(|&lane| !(rows[lane] == 0.0 && rows[width + lane] == 0.0)).count() as u32
}
