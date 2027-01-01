//! PioSOLVER's own solving walks, as theta-pio emulates them (refactor phase 3 moved them here from
//! theta-postflop's solver): `v4_small` (`auto`), `v4_large`, `pio_cfr` and `original_pio`, their
//! partial solves at a node (`*_run_at`, `*_partial_at`), the MES stop gap, and the per-node helpers
//! the UPI commands use (`set_strategy`, `set_equal_strats`, the line quotients, the lock copies).
//!
//! They read theta's tree through the engine's own node types: a decision's regret and strategy-sum
//! rows are action-major, which is Pio's per-node layout, so `pio_cfr` and `original_pio` store into
//! them directly (no copy at the boundary). The terminal values are the engine's f64 reference walk's
//! (`theta_postflop::solver::{fold_values, showdown_values}`).
//!
//! Every value vector is indexed by the traverser's hand list. Values are counterfactual: summed
//! over the opponent's reach-weighted hands that don't share a card with ours.
//!
//! `iterate_v4_small` is the checked packed update
//! from `re/NOTES.md` for two through sixteen actions. `go` calls it when the
//! built algorithm is `auto` or `v4_small`. Seventeen or more keep the even row.
//! Child payoffs are the engine's fold and showdown values. The unequal fold and
//! the equal-investment showdown match those values. Two, three, and four
//! actions use raw `vrcpps` / `vrsqrtps` on lanes below `width & !7`. The
//! two-action tail takes one Newton step on `vrsqrtss` and an exact divide.
//! Five through sixteen use that same raw pair on those lanes: the bit-log
//! input is `vrcpps(q) * (1/A)` and the sum is inverted with `vrcpps`.
//! The five-through-seven tail of `iterate_v4_small` keeps one Newton
//! step and an exact divide. Eight through fifteen bit-log the first
//! eight actions with one Newton step on `vrcpps` of `q * float(A)` and
//! the later actions with the exact divide. Sixteen bit-logs every
//! action that way, with the file float `16` at `0x140361020`, and still
//! divides the sum exactly.
//! `iterate_v4_large` is the f32 update for two or more actions. Two
//! through four write every lane with raw `vrsqrtps` and `vrcpps` when
//! the width is at least 8. Width below 8 is the scalar Newton body.
//! Five through sixteen still split the eight-wide raw lanes from the
//! Newton remainder. Seventeen or more take the inline body: one Newton
//! step on `vrsqrtps`, and fronts `0..11` plus a short tail near
//! `4 * ((A - 1) >> 2)`. `go` calls it when the built algorithm is
//! `v4_large`. `iterate_pio_cfr` is the `pio_cfr` walk.
//! `iterate_original_pio` is the flag-0 blend. theta's own `Game::iterate` is not involved.

use rayon::prelude::*;

use crate::avx_approx::{bitlog, rcp_newton, rcp_raw, rsqrt_newton, rsqrt_raw};
use crate::pio_mem::hand_width;

use crate::iso::{board_swaps, image_card, suit_iso, SuitIso};
use crate::river_order::{river_lock_scatter, river_published_order, river_removal_on, river_strength_pos};
use theta_postflop::cards::{combo_index, Card, NUM_COMBOS};
use theta_postflop::solver::{add, both_values, deal, fold_values, showdown_values, Rake, Tables};
use theta_postflop::tree::{ActionNode, Node};

pub use crate::game::{PioGame, PioNode, PioNodes, PioRef, PioSlot, FLAG_DEAD, FLAG_MARKED};

mod original_pio;
mod pio_cfr;
mod rows;
#[cfg(test)]
mod tests;
mod v4_large;
mod v4_small;

pub use original_pio::*;
pub use pio_cfr::*;
pub(crate) use rows::*;
pub use v4_large::*;
pub use v4_small::*;

/// The Pio walks on a `PioGame` (they were `Game` methods in theta-postflop before refactor phase 3).
impl PioGame {
    /// Whether the walks average the suit classes.
    pub(crate) fn averages_suits(&self) -> bool {
        self.suit_iso && !self.suits_differ
    }

    /// Before a solve goes on: the suit average is right only where the suits play alike, so a lock that breaks them
    /// (one suit of a hand, one of two twin cards) turns it off, as a range that breaks them does in `build_tree`.
    /// (Until 2026-12-26 it stayed on: with the spades of a hand held on a flop IP's gain stood still at 0.06 % of
    /// the pot.) Where such a lock is on the root's street, a twin card's subtree is no longer read through its twin.
    /// A game without a lock is not looked at further.
    pub fn look_at_suits(&mut self) {
        self.suits_differ = false;
        if !self.suit_iso || !theta_postflop::locks::has_locks(&self.game) {
            return;
        }
        let mut broken = [false; 2];
        locks_by_suit(&self.game.root, self.game.cfg.board.len(), &self.game.t.hands, &mut broken);
        self.suits_differ = broken[0] || broken[1];
        if broken[0] {
            self.suit_iso = false;
        }
    }

    /// One `v4_small` iteration. OOP is updated, then IP, at the same `t`.
    ///
    /// `t` is the iteration count as f32, matching `float(edx + 1)` in
    /// `0x14018c8b0`. A node with two through sixteen actions is updated.
    /// Seventeen or more keep the even row. A locked node is played and not updated.
    pub fn iterate_v4_small(&mut self) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        game.iteration += 1;
        let t = game.iteration as f32;
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for trav in 0..2 {
            v4_walk(
                &game.t,
                &mut game.root,
                pio,
                &dead,
                trav,
                &game.t.weights[trav],
                &game.t.weights[1 - trav],
                t,
                rake,
                suit_iso,
            );
        }
        if game.iteration >= V4_ANCHOR_FROM {
            v4_show_anchor(&game.t, &mut game.root, pio, &dead, false);
        }
    }

    /// `count` steps of the one-thread `v4_small` loop at `steps`.
    ///
    /// `t` is `start + 1`, then `start + 2`, through `start + count`, the
    /// `vcvtsi2ss` of `ebx` in `0x14018c8b0` after `addl $1, %ebx` with
    /// `ebx` loaded from `edx`. `solve_partial` passes the running pass
    /// index as `start`, and that index begins at 0 on every call.
    /// Each step also advances `iteration`, which `show_iters` prints.
    pub fn v4_small_run_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
    ) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        let iso = suit_iso;
        for k in 0..count {
            game.iteration = game.iteration.saturating_add(1);
            let t = start.saturating_add(k).saturating_add(1) as f32;
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut game.root, steps);
                v4_walk(&game.t, node, pio, &dead, trav, rt, ro, t, rake, iso);
            }
        }
        if start.saturating_add(count) >= V4_ANCHOR_FROM {
            v4_show_anchor(
                &game.t,
                node_steps_mut(&mut game.root, steps),
                pio,
                &dead,
                false,
            );
        }
    }

    /// `count` steps of `0x140198530` at `steps`.
    ///
    /// Bit 30 of `0x140108160` calls that function once per counter, with
    /// `xmm1` the `vcvtsi2ss` of `ebx` after `addl $1`. `t` is `start + 1`
    /// through `start + count`. Each call runs player 0, then player 1.
    /// `0x14002f200` stores nothing on a type other than 2 or 4.
    pub fn v4_large_run_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
    ) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        let iso = suit_iso;
        for k in 0..count {
            game.iteration = game.iteration.saturating_add(1);
            let t = start.saturating_add(k).saturating_add(1) as f32;
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut game.root, steps);
                v4l_walk(&game.t, node, pio, &dead, trav, rt, ro, t, rake, false, iso);
            }
        }
        if start.saturating_add(count) >= V4_ANCHOR_FROM {
            v4_show_anchor(
                &game.t,
                node_steps_mut(&mut game.root, steps),
                pio,
                &dead,
                true,
            );
        }
    }

    /// `count` steps of the `pio_cfr` walk at `steps`.
    ///
    /// `0x140108160`'s bit 15 calls `0x1400af0f0` for player 0, then
    /// player 1. Player 0's `t` is the counter. Player 1's `t` is `vcvttss2si` of
    /// the step divided by `0x14003e8b0`. That divisor is `1.0` while flag
    /// `0x1000` is clear, so `ip_t` is the truncated step. A non-type-4
    /// node stores 0 at `0x1403951c0`, and the suit average is skipped.
    /// `small` selects `0x1400976e0` (bit `0x2000`) over `0x14009f0c0`.
    // The arguments are separate inputs of one routine; a struct would only rename them.
    #[allow(clippy::too_many_arguments)]
    pub fn pio_cfr_partial_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        start: u32,
        count: u32,
        ip_t: u32,
        small: bool,
    ) {
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let game = &mut self.game;
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for k in 0..count {
            game.iteration = game.iteration.saturating_add(1);
            let t_oop = start.saturating_add(k).saturating_add(1);
            for (trav, t) in [(0usize, t_oop), (1, ip_t)] {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut game.root, steps);
                pio_cfr_walk(
                    &game.t, node, &dead, trav, rt, ro, t, rake, false, small, false,
                );
            }
        }
    }

    /// `count` steps of `0x14008f4e0` at `steps`.
    ///
    /// The neither-bit arm of `0x140108160` divides `xmm3` by the two
    /// floats from `0x14003e580` and `0x14003e8b0`. Both are `1.0` while
    /// flag `0x1000` is clear, so both players use `step`. `0x1403951c0`
    /// is 0 on a non-type-4 node. `small` is the `0x1400a70d0` tail.
    pub fn original_pio_partial_at(
        &mut self,
        steps: &[usize],
        reach_oop: &[f32],
        reach_ip: &[f32],
        count: u32,
        step: f32,
        small: bool,
    ) {
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let game = &mut self.game;
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for _ in 0..count {
            game.iteration = game.iteration.saturating_add(1);
            for trav in 0..2 {
                let (rt, ro): (&[f32], &[f32]) = if trav == 0 {
                    (reach_oop, reach_ip)
                } else {
                    (reach_ip, reach_oop)
                };
                let node = node_steps_mut(&mut game.root, steps);
                original_pio_walk(
                    &game.t, node, &dead, trav, rt, ro, step, rake, false, small, false,
                );
            }
        }
    }

    /// Half the MES gap at `steps`, the float `oop_mes` (`0x140030320`) returns.
    ///
    /// Reaches are this tree's hand lists. The divisor is the same pair
    /// weight `player_results` uses, taken on these reaches. A zero weight
    /// is `0`.
    pub fn mes_gap_at(&self, steps: &[usize], reach: &[Vec<f32>; 2]) -> f64 {
        let node = node_steps(&self.root, steps);
        let matched = fold_values(&self.t, 0, &reach[1], 1.0);
        let n: f64 = matched
            .iter()
            .zip(&reach[0])
            .map(|(x, &w)| x * w as f64)
            .sum();
        if n == 0.0 {
            return 0.0;
        }
        let rake = Rake {
            fraction: self.rake_fraction,
            cap: self.rake_cap,
        };
        let mut ev = [0.0; 2];
        let mut mes = [0.0; 2];
        for p in 0..2 {
            let (e, m) = both_values(&self.t, node, p, &reach[1 - p], rake, true);
            let dot = |v: &[f64]| {
                v.iter()
                    .zip(&reach[p])
                    .map(|(x, &w)| x * w as f64)
                    .sum::<f64>()
                    / n
            };
            ev[p] = dot(&e);
            mes[p] = dot(&m);
        }
        ((mes[0] + mes[1]) - (ev[0] + ev[1])) * 0.5
    }

    /// One iteration of the v4 large update.
    ///
    /// Two through sixteen actions use the callees. Seventeen or more use
    /// the inline body and store only part of the front row. Regrets stay
    /// zero. theta's own `Game::iterate` is not involved. `go` calls this when the built
    /// id is 3.
    pub fn iterate_v4_large(&mut self) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        game.iteration += 1;
        let t = game.iteration as f32;
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for trav in 0..2 {
            v4l_walk(
                &game.t,
                &mut game.root,
                pio,
                &dead,
                trav,
                &game.t.weights[trav],
                &game.t.weights[1 - trav],
                t,
                rake,
                false,
                suit_iso,
            );
        }
        if game.iteration >= V4_ANCHOR_FROM {
            v4_show_anchor(&game.t, &mut game.root, pio, &dead, true);
        }
    }

    /// One `pio_cfr` iteration. OOP is updated, then IP, at the same `t`.
    ///
    /// `t` starts at 1. An unlocked all-zero row is the build fill from
    /// `0x140141050` before the walk. A locked row is left alone, and the
    /// walk still puts the remainder on the last action, so that zero row
    /// plays the last action. A locked node is not updated.
    /// theta's own `Game::iterate` is not involved.
    pub fn iterate_pio_cfr(&mut self) {
        self.iterate_pio_cfr_mode(false);
    }

    /// One `pio_cfr` iteration. `small` is `small_strats on` at build time.
    /// The regret step is unchanged. The stored strategy then round-trips
    /// through the u16 pack, and the next hand plays that expansion.
    pub fn iterate_pio_cfr_mode(&mut self, small: bool) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        game.iteration += 1;
        pio_cfr_init(&mut game.root, pio, &game.t.hands, small);
        let t = game.iteration;
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for trav in 0..2 {
            pio_cfr_walk(
                &game.t,
                &mut game.root,
                &dead,
                trav,
                &game.t.weights[trav],
                &game.t.weights[1 - trav],
                t,
                rake,
                true,
                small,
                suit_iso,
            );
        }
    }

    /// One `original_pio` iteration. OOP is updated, then IP.
    ///
    /// A decision whose stored rows are all zero is filled before the walk.
    /// A street other than 5, and a river whose `0x1400295e0` return is 0,
    /// gets `1/n` on each combo below the node width. A combo index at or
    /// past that width is not a lane and stays 0. A masked river takes the
    /// same blend as `set_equal_strats`.
    /// The load rebuilds a zero front as last-action `1`, and type 0 gathers
    /// action 1, so a two-action OOP node marks every combo positive. A
    /// hand's counter is the stronger positive combos that miss its cards,
    /// so the nuts stay on `1/(n-1)` and a weaker unblocked hand stores
    /// `1/n`. Every other masked node gathers a zero row: every counter is
    /// 0, and the fill is `1/(n-1)` on the stored fronts.
    ///
    /// The root step is `0.5` on a river and `0.65` on a turn. A flop's step
    /// is `0x140034550`'s multiplier times `0x14003f530`. The multiplier is
    /// `1.5` when that ratio is ordered and below `0.52`, and `1.0` otherwise.
    /// Each node then multiplies by `1.07` and by `1.44` on a river or `1.8`
    /// on any other street, and divides by `pot + max(child 0's two invested
    /// amounts)`. theta's own `Game::iterate` is not involved.
    pub fn iterate_original_pio(&mut self) {
        self.iterate_original_pio_mode(false);
    }

    /// One `original_pio` iteration. `small` is `small_strats on` at build.
    /// A fresh uniform row is packed before the walk, and each acting store
    /// packs the first `n - 1` actions through the biased float16 map.
    pub fn iterate_original_pio_mode(&mut self, small: bool) {
        let suit_iso = self.averages_suits();
        self.game.expand_isomorphic();
        let dead = self.dead_actions();
        let (game, pio) = self.parts();
        game.iteration += 1;
        original_pio_init(&mut game.root, pio, &game.t.hands, small);
        let step = original_pio_root_step(game.cfg.board.len(), &game.root, &game.t.hands);
        let rake = Rake {
            fraction: game.rake_fraction,
            cap: game.rake_cap,
        };
        for trav in 0..2 {
            original_pio_walk(
                &game.t,
                &mut game.root,
                &dead,
                trav,
                &game.t.weights[trav],
                &game.t.weights[1 - trav],
                step,
                rake,
                true,
                small,
                suit_iso,
            );
        }
    }
}

/// Pio's qword at `node+0`. Bit 31 is the packed `v4` row and bit 30 is `v4_large`. Bit 31 stays null
/// until `auto` or `v4_small` build, or a visit, stores the pack. Bit 30 stays null until a visit stores
/// it. Any other flag uses the float block allocated with the node. (Was `Node::payload_qword_is_null`.)
pub fn payload_qword_is_null(node: &Node, pio: &PioNodes, flags: u64) -> bool {
    let Node::Action(a) = node else {
        return true;
    };
    if flags & 0x8000_0000 != 0 {
        !pio.has(a.id, |p| p.v4.is_some())
    } else if flags & 0x4000_0000 != 0 {
        !pio.has(a.id, |p| p.v4_large.is_some())
    } else {
        false
    }
}

/// Pio's combo lock of a decision (`combo_lock_node`): the 1326 bytes the UPI commands show and the v4 walks
/// read, and the same lock as the engine's frozen hands (`ActionNode::frozen`, what theta's kernels read).
/// `hands` is the acting player's hand list. `None` clears both.
pub fn set_combo_lock(
    a: &mut ActionNode,
    a_pio: &mut PioSlot,
    hands: &[(Card, Card)],
    bytes: Option<Vec<u8>>,
) {
    a.set_frozen(
        bytes
            .as_deref()
            .map(|b| combo_lock_mask(&a.board, hands, b)),
    );
    match bytes {
        Some(b) => a_pio.get_or_insert_with(Default::default).combo_lock = Some(b),
        None => {
            if let Some(p) = a_pio.as_mut() {
                p.combo_lock = None;
            }
        }
    }
}

/// Clear a decision's combo lock (`set_combo_lock` with `None`; no hand list needed).
pub fn clear_combo_lock(a: &mut ActionNode, a_pio: &mut PioSlot) {
    a.set_frozen(None);
    if let Some(p) = a_pio.as_mut() {
        p.combo_lock = None;
    }
}

/// The combo-lock bytes of every decision whose hands are held without them: a `.theta` file keeps the held hands
/// (`ActionNode::frozen`), while the v4 walks and the UPI commands read the bytes. And the rows of every held hand,
/// a locked decision's too, as the v4 walks play them (`v4_play_held_rows`).
pub fn combo_locks_of_frozen(node: &mut Node, pio: &PioNodes, hands: &[Vec<(Card, Card)>; 2]) {
    match node {
        Node::Action(a) => {
            let a = &mut **a;
            if let Some(held) = a.frozen() {
                let mut bytes = [0u8; NUM_COMBOS];
                for (&(c1, c2), &f) in hands[a.player].iter().zip(held) {
                    bytes[combo_index(c1, c2)] = u8::from(f);
                }
                if a.board.len() == 5 {
                    bytes = river_lock_scatter(&a.board, &bytes);
                }
                pio.slot(a.id)
                    .get_or_insert_with(Default::default)
                    .combo_lock = Some(bytes.to_vec());
            }
            v4_play_held_rows(a, &mut pio.slot(a.id), &hands[a.player]);
            for c in &mut a.children {
                combo_locks_of_frozen(c, pio, hands);
            }
        }
        Node::Chance(c) => {
            for ch in c.children_mut().iter_mut() {
                combo_locks_of_frozen(ch, pio, hands);
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// The v4 walks play their own rows (`PioNode::v4`, `v4_large`), which start at `1/n`. Where they are new, a held hand's
/// are set to the strategy it was locked at (`strat_sum`, what is shown). (Until 2026-12-26 the opponent learned against
/// `1/n`: v4_large locked before its first iteration, and every v4 algorithm after a `.theta` file.) A row of zeros,
/// a lock before any strategy, stays `1/n`.
pub(crate) fn v4_play_held_rows(a: &mut ActionNode, a_pio: &mut PioSlot, hands: &[(Card, Card)]) {
    if !a.locked && a.frozen().is_none() {
        return;
    }
    let (n, n_act) = (hands.len(), a.actions.len());
    if a.strat_sum.len() != n_act * n {
        return;
    }
    for h in 0..n {
        if !a.locked && !a.frozen().is_some_and(|f| f[h]) {
            continue;
        }
        let mut row: Vec<f32> = (0..n_act).map(|k| a.strat_sum[k * n + h]).collect();
        // (A spot Theta's kernel solved holds sums over its iterations there.)
        let sum: f32 = row.iter().sum();
        if (sum - 1.0).abs() > 1e-3 && sum > 0.0 {
            row.iter_mut().for_each(|x| *x /= sum);
        }
        if row.iter().any(|&x| x > 0.0) {
            v4_set_strategy_pack(a, a_pio, hands, h, &row);
            v4l_set_strategy_pack(a, a_pio, hands, h, &row);
        }
    }
}

/// The hands a combo lock freezes: a nonzero byte (1326 bytes in combo order; on the river in strength
/// order, as `eval::river_lock_scatter` stores them). Was theta-postflop's `fast::combo_lock_mask`.
pub fn combo_lock_mask(board: &[Card], hands: &[(Card, Card)], bytes: &[u8]) -> Vec<bool> {
    let pos = (board.len() == 5).then(|| river_strength_pos(board));
    hands
        .iter()
        .map(|&(a, b)| {
            let i = combo_index(a, b);
            let k = match &pos {
                Some(pos) => pos[i] as usize,
                None => i,
            };
            bytes.get(k).is_some_and(|&x| x != 0)
        })
        .collect()
}

/// Stop after `show_strategy_pp`'s fill on a flop or turn root.
///
/// `Newline` is `putchar('\n')` at `0x1401ebc33`. `Printf` is `ja`
/// `0x1401ebc11` into `0x1402f7390`. The `%f` line is not either stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrategyPpStop {
    Newline,
    Printf,
}

/// `0x1401eb65b` through `0x1401ebc11` on a copied flop or turn block.
///
/// `rows` is action-major, `n_act * 1326` lanes, the bytes `0x140120f70`
/// copies when the selector dwords are 0. Record `+8` is cleared where
/// action 0 compares equal to 0. Lanes `0..=244` of the second plane stay
/// the memset 0, so only a lane at or above 245 can take `ja`, and only
/// when that lane's action sum is ordered and above 0. Every other record
/// takes `je` `0x1401ebc0b`. When none take `ja`, the reply is one newline.
/// Eight or more actions stay in the vector sum and are not this function.
pub fn strategy_pp_stop(rows: &[f32], n_act: usize) -> Option<StrategyPpStop> {
    if !(2..=7).contains(&n_act) || rows.len() != n_act * NUM_COMBOS {
        return None;
    }
    let mut all_zero = true;
    let mut printf = false;
    for lane in 0..NUM_COMBOS {
        let front = rows[lane];
        if front != 0.0 {
            all_zero = false;
        }
        if lane < 245 || front == 0.0 {
            continue;
        }
        let mut sum = 0.0f32;
        for action in 0..n_act {
            sum += rows[action * NUM_COMBOS + lane];
        }
        if sum > 0.0 {
            printf = true;
        }
    }
    if printf {
        Some(StrategyPpStop::Printf)
    } else if all_zero {
        Some(StrategyPpStop::Newline)
    } else {
        None
    }
}

/// Street 5 of `0x140141050` and `0x14013df40` calls `0x1400295e0`.
///
/// Type 1, and a type-0 node whose last child's OOP short is strictly
/// below its IP short, take the mask fill. A finished `build_tree` has
/// published `0x140389708`, so the blend runs. A zero counter stores
/// `1/(n-1)` on the fronts. A nonzero counter stores `1/n`. Any other
/// river joins the same `1/n` store as a flop.
pub(crate) fn river_equal_uses_mask(player: usize, children: &[Node]) -> bool {
    if player == 1 {
        return true;
    }
    if player != 0 {
        return false;
    }
    let Some(last) = children.last() else {
        return false;
    };
    let [oop, ip] = invested_shorts(last);
    oop < ip
}

pub(crate) fn invested_shorts(n: &Node) -> [u16; 2] {
    let inv = match n {
        Node::Action(a) => a.invested,
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => *invested,
        // A decision's last child is an action or a terminal. A chance
        // node's `+0x2e` is not the first runout.
        Node::Chance(_) => return [0, 0],
    };
    [
        inv[0].round().clamp(0.0, 65535.0) as u16,
        inv[1].round().clamp(0.0, 65535.0) as u16,
    ]
}

/// `vmaxss` against a running max. A lone NaN is dropped. Two zeros keep
/// the second operand's sign.
pub(crate) fn sse_maxss(cur: f32, src: f32) -> f32 {
    if cur.is_nan() {
        return src;
    }
    if src.is_nan() {
        return cur;
    }
    if cur == 0.0 && src == 0.0 {
        return src;
    }
    if src > cur {
        src
    } else {
        cur
    }
}

/// Gathered bits for the river mask, then `0x14001f9c0`.
///
/// `0x14013b4f0` rebuilds the omitted last action as `max(0, 1 - sum)`
/// before the gather. Player 0 reads action 1 of that row. Every other
/// player reads action 0. The bit is 1 when that float is greater than
/// +0.0 or is a NaN. A zero front therefore gathers last-action `1` when
/// the node has two actions, and a stored `0` when action 1 is a front.
/// The mask index is the record's place in `river_published_order`.
// Negated on purpose: a NaN takes this branch too, which the turned-around comparison would not do.
#[allow(clippy::neg_cmp_op_on_partial_ord)]
pub(crate) fn river_mask_counters(
    a: &theta_postflop::tree::ActionNode,
    hands: &[Vec<(Card, Card)>; 2],
) -> ([u16; NUM_COMBOS], [i32; NUM_COMBOS]) {
    let mine = &hands[a.player];
    let n_act = a.actions.len();
    let n = mine.len();
    let mut positive = [false; NUM_COMBOS];
    let src_action = if a.player == 0 { 1 } else { 0 };
    if n > 0 && src_action < n_act && a.strat_sum.len() == n_act * n {
        for (h, &(c1, c2)) in mine.iter().enumerate() {
            let combo = combo_index(c1, c2);
            let f = if src_action + 1 == n_act {
                let mut sum = 0.0f32;
                for k in 0..src_action {
                    sum += a.strat_sum[k * n + h];
                }
                let rem = 1.0 - sum;
                if rem > 0.0 {
                    rem
                } else if rem < 0.0 {
                    0.0
                } else {
                    rem
                }
            } else {
                a.strat_sum[src_action * n + h]
            };
            positive[combo] = !(f <= 0.0);
        }
    }
    let mut live = [false; NUM_COMBOS];
    for side in hands {
        for &(c1, c2) in side {
            live[combo_index(c1, c2)] = true;
        }
    }
    let order = river_published_order(&a.board, &live);
    let mut pos = [u16::MAX; NUM_COMBOS];
    for (k, &combo) in order.iter().enumerate() {
        pos[combo as usize] = k as u16;
    }
    let counters = river_removal_on(&order, &a.board, &positive);
    (pos, counters)
}

/// `0x140123630` on one 1,326-lane plane. `canon[i] == i` assigns
/// `acc[canon] = row[i]`; any other lane adds. Then
/// `row[i] = acc[canon[i]] * scale[i]`, in f32. A combo missing from
/// `hands` is a zero lane, and `scale` divides by the full class size.
// Indexed on purpose: Pio's kernel as read, whose index addresses several rows (often `k * n + h`) at once.
#[allow(clippy::needless_range_loop)]
pub(crate) fn average_suit_class(row: &mut [f64], hands: &[(Card, Card)], iso: &SuitIso) {
    let mut lane = [0f32; NUM_COMBOS];
    for (h, &(a, b)) in hands.iter().enumerate() {
        lane[combo_index(a, b)] = row[h] as f32;
    }
    let mut acc = [0f32; NUM_COMBOS];
    for i in 0..NUM_COMBOS {
        let c = iso.canon[i] as usize;
        if c == i {
            acc[c] = lane[i];
        } else {
            acc[c] += lane[i];
        }
    }
    for (h, &(a, b)) in hands.iter().enumerate() {
        let i = combo_index(a, b);
        row[h] = f64::from(acc[iso.canon[i] as usize] * iso.scale[i]);
    }
}

/// Street 3 or 4 of the acting update. The global at `0x1403951c0` is the
/// build-time bit, passed in as `iso_on`. A null suit table leaves the rows.
pub(crate) fn average_suit_class_rows(
    iso_on: bool,
    board: &[Card],
    hands: &[(Card, Card)],
    vals: &mut [Vec<f64>],
    mass: &mut [f64],
) {
    if !iso_on || !matches!(board.len(), 3 | 4) {
        return;
    }
    let Some(map) = suit_iso(board) else {
        return;
    };
    for va in vals.iter_mut() {
        average_suit_class(va, hands, &map);
    }
    average_suit_class(mass, hands, &map);
}

pub(crate) fn node_steps<'a>(node: &'a Node, steps: &[usize]) -> &'a Node {
    let mut n = node;
    for &i in steps {
        n = match n {
            Node::Action(a) => &a.children[i],
            Node::Chance(c) => &c.children()[i],
            Node::Fold { .. } | Node::Showdown { .. } => {
                panic!("partial solve stepped through a terminal")
            }
        };
    }
    n
}

pub(crate) fn node_steps_mut<'a>(node: &'a mut Node, steps: &[usize]) -> &'a mut Node {
    let mut n = node;
    for &i in steps {
        n = match n {
            Node::Action(a) => &mut a.children[i],
            Node::Chance(c) => &mut c.children_mut()[i],
            Node::Fold { .. } | Node::Showdown { .. } => {
                panic!("partial solve stepped through a terminal")
            }
        };
    }
    n
}

/// `go` calls this (`0x140030a00`) on a postflop tree before the solver
/// thread, when flag bit 21 is clear. A chance whose street is above 2
/// clears bit 0 on each child (`andq $-3` at `0x140030d21`). Street 3 then
/// recurses (`je` `0x1400311d0`). A later street does not (`movl $8, %ebx`
/// at `0x140030d2f`). Street 2 and below recurse and do not clear (`jbe`
/// `0x1400311cc`). An action recurses. A fold and a showdown return. Bit 1
/// has no field. `combo_lock` is left alone. `(flags & 0x2000004) != 0`
/// never matches a chance this tree builds. `0x140002030` is not called.
pub fn clear_chance_locks(node: &mut Node) {
    match node {
        Node::Action(a) => {
            for child in &mut a.children {
                clear_chance_locks(child);
            }
        }
        Node::Chance(c) => {
            let street = c.board.len();
            for child in c.children_mut().iter_mut() {
                if street > 2 {
                    if let Node::Action(a) = child {
                        a.locked = false;
                    }
                }
                if street <= 3 {
                    clear_chance_locks(child);
                }
            }
        }
        Node::Fold { .. } | Node::Showdown { .. } => {}
    }
}

/// Dead actions per decision id (`PioGame::dead_actions`, from `kill_branch`).
pub type DeadActions = std::collections::HashMap<u32, Vec<bool>>;

/// The dead mask of decision `id` with `n_act` actions, when it has one and at least one action stays live.
pub(crate) fn dead_mask(dead: &DeadActions, id: u32, n_act: usize) -> Option<&[bool]> {
    dead.get(&id)
        .map(Vec::as_slice)
        .filter(|m| m.len() == n_act && m.iter().any(|d| !d))
}

/// Every board of three or four cards below `node`: whether the locks under it are the same after each swap of suits
/// that leaves it. `broken`: by a lock on the street of the root (`root` cards), by one below a dealt card.
fn locks_by_suit(node: &Node, root: usize, hands: &[Vec<(Card, Card)>; 2], broken: &mut [bool; 2]) {
    fn entries(n: &Node, f: &mut dyn FnMut(&Node, &[Card])) {
        match n {
            Node::Action(a) => a.children.iter().for_each(|c| entries(c, f)),
            Node::Chance(c) if c.board.len() == 3 => {
                for (ch, &card) in c.built_children().iter().zip(&c.cards) {
                    let board: Vec<Card> = c.board.iter().copied().chain([card]).collect();
                    f(ch, &board);
                }
                c.built_children().iter().for_each(|ch| entries(ch, f));
            }
            _ => {}
        }
    }
    let mut look = |n: &Node, board: &[Card]| {
        for swap in board_swaps(board) {
            let twin = [0, 1].map(|p: usize| {
                let mut at = vec![usize::MAX; NUM_COMBOS];
                for (h, &(a, b)) in hands[p].iter().enumerate() {
                    at[combo_index(a, b)] = h;
                }
                let image = |&(a, b): &(Card, Card)| at[combo_index(image_card(swap, a), image_card(swap, b))];
                hands[p].iter().map(image).collect::<Vec<_>>()
            });
            twins_locked_alike(n, n, swap, &twin, root, broken);
        }
    };
    match node {
        Node::Action(a) => look(node, &a.board),
        Node::Chance(c) => look(node, &c.board),
        _ => return,
    }
    entries(node, &mut look);
}

/// `a` against `b`, its place after the swap (`twin`: each player's hands after it).
fn twins_locked_alike(a: &Node, b: &Node, swap: i32, twin: &[Vec<usize>; 2], root: usize, broken: &mut [bool; 2]) {
    match (a, b) {
        (Node::Action(x), Node::Action(y)) => {
            let held = |n: &ActionNode, h: usize| n.locked || n.frozen().is_some_and(|f| f[h]);
            let (n, n_act) = (twin[x.player].len(), x.children.len());
            if (x.locked || x.frozen().is_some() || y.locked || y.frozen().is_some())
                && x.strat_sum.len() == n_act * n
                && y.strat_sum.len() == n_act * n
            {
                let differs = (0..n).any(|h| {
                    let t = twin[x.player][h];
                    // (A hand whose twin is not in the range: such a range has no average. A row of no hand is 0.)
                    t != usize::MAX
                        && (held(x, h) != held(y, t)
                            || held(x, h) && (0..n_act).any(|k| (x.strat_sum[k * n + h] - y.strat_sum[k * n + t]).abs() > 1e-4))
                });
                broken[usize::from(x.board.len() > root)] |= differs;
            }
            for (c, d) in x.children.iter().zip(&y.children) {
                twins_locked_alike(c, d, swap, twin, root, broken);
            }
        }
        (Node::Chance(x), Node::Chance(y)) => {
            for (c, &card) in x.built_children().iter().zip(&x.cards) {
                let to = image_card(swap, card);
                if let Some(j) = y.cards.iter().position(|&k| k == to) {
                    twins_locked_alike(c, &y.built_children()[j], swap, twin, root, broken);
                }
            }
        }
        _ => {}
    }
}

/// `mask_dead_rows` on a decision's own rows: held hands keep theirs, as a locked decision does.
pub(crate) fn mask_dead_strategy(a: &mut ActionNode, dead: &[bool], n: usize) {
    let kept = a.frozen().map(|f| (f.to_vec(), a.strat_sum.to_vec()));
    mask_dead_rows(&mut a.strat_sum, dead, n);
    if let Some((held, old)) = kept.filter(|k| k.1.len() == dead.len() * n) {
        for h in (0..n).filter(|&h| held[h]) {
            for k in 0..dead.len() {
                a.strat_sum[k * n + h] = old[k * n + h];
            }
        }
    }
}

/// Strategy rows (`n_act` rows of `n` hands): a dead action plays 0 and each hand's live actions are
/// renormalised (equal over the live actions when they sum to 0).
pub(crate) fn mask_dead_rows(rows: &mut [f32], dead: &[bool], n: usize) {
    let n_act = dead.len();
    if rows.len() != n_act * n {
        return;
    }
    let live = dead.iter().filter(|d| !**d).count();
    if live == 0 {
        return;
    }
    for h in 0..n {
        let mut sum = 0.0f32;
        for i in 0..n_act {
            if dead[i] {
                rows[i * n + h] = 0.0;
            } else {
                let x = rows[i * n + h];
                sum += if x.is_finite() { x.max(0.0) } else { 0.0 };
            }
        }
        for i in 0..n_act {
            if !dead[i] {
                let x = rows[i * n + h];
                let x = if x.is_finite() { x.max(0.0) } else { 0.0 };
                rows[i * n + h] = if sum > 0.0 && sum.is_finite() {
                    x / sum
                } else {
                    1.0 / live as f32
                };
            }
        }
    }
}

/// Child values the update sees: a dead action is worth less than every live one for each hand, so no
/// walk moves weight onto it (the node's own value is taken before this, on the masked strategy).
pub(crate) fn penalise_dead(vals: &mut [Vec<f64>], dead: &[bool]) {
    if vals.len() != dead.len() {
        return;
    }
    let n = vals.first().map_or(0, Vec::len);
    for h in 0..n {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for (i, v) in vals.iter().enumerate() {
            if !dead[i] && v[h].is_finite() {
                lo = lo.min(v[h]);
                hi = hi.max(v[h]);
            }
        }
        if !lo.is_finite() {
            continue;
        }
        let gap = (hi - lo).max(lo.abs()).max(hi.abs()).max(1e-3);
        for (i, v) in vals.iter_mut().enumerate() {
            if dead[i] {
                v[h] = lo - gap;
            }
        }
    }
}

/// From this iteration on the v4 walks' anchor is their average (`v4_slots` / `v4l_slots`: it starts at the front at
/// t = 30, then takes `6 / t` of each new front).
pub(crate) const V4_ANCHOR_FROM: u32 = 30;

/// What the v4 walks (`auto` / `v4_small`, `v4_large`) show as a decision's strategy (`strat_sum`, read by
/// `calc_results`, `show_strategy`, `calc_ev`, the .cfr saves): the anchor, their running average, once it is live
/// (iteration 30 on). Showing the front (the last iterate, which the walk plays) left the answer 0.7-2.5 % of the pot
/// from the equilibrium however long it ran (audit-pio bug 3; tests/audit_pio.rs `walks_converge_on_a_river`).
/// Locked decisions and combo-locked hands keep the rows their lock wrote; a dead action shows 0.
pub(crate) fn v4_show_anchor(
    g: &Tables,
    node: &mut Node,
    pio: &PioNodes,
    dead: &DeadActions,
    large: bool,
) {
    match node {
        Node::Action(a) => {
            let n_act = a.actions.len();
            let n = g.hands[a.player].len();
            if !a.locked
                && a.strat_sum.len() == n_act * n
                && ((2..=16).contains(&n_act) || (large && n_act > 16))
            {
                let slot = pio.slot(a.id);
                let mask = slot.as_ref().and_then(|p| p.combo_lock.as_deref());
                let strength = (a.board.len() == 5).then(|| river_strength_pos(&a.board));
                let width = hand_width(&a.board) as usize;
                let hands = &g.hands[a.player];
                let lane_ok = |h: usize| {
                    let combo = combo_index(hands[h].0, hands[h].1);
                    let lane = strength
                        .as_ref()
                        .map(|pos| pos[combo] as usize)
                        .unwrap_or(combo);
                    lane < width && !v4_hand_frozen(mask, hands, h, strength.as_ref())
                };
                let mut shown = false;
                if large {
                    if let Some(row) = slot
                        .as_ref()
                        .and_then(|p| p.v4_large.as_ref())
                        .filter(|r| r.planes.len() == (3 * n_act - 2) * n)
                    {
                        let at = (2 * n_act - 1) * n;
                        for h in (0..n).filter(|&h| lane_ok(h)) {
                            let mut sum = 0.0f32;
                            for k in 0..n_act - 1 {
                                let v = row.planes[at + k * n + h];
                                a.strat_sum[k * n + h] = v;
                                sum += v;
                            }
                            a.strat_sum[(n_act - 1) * n + h] = (1.0 - sum).max(0.0);
                        }
                        shown = true;
                    }
                } else if let Some(row) = slot.as_ref().and_then(|p| p.v4.as_ref()) {
                    let n_word = n_act - 1;
                    if row.anchor_word.len() == n_word * n && row.anchor_byte.len() == n {
                        let mut out = [0.0f32; 16];
                        for h in (0..n).filter(|&h| lane_ok(h)) {
                            if n_act == 2 {
                                let (w0, w1) = decode_pair(row.anchor_word[h], row.anchor_byte[h]);
                                out[0] = w0;
                                out[1] = w1;
                            } else {
                                let mut words = [0u16; 15];
                                for (k, w) in words.iter_mut().enumerate().take(n_word) {
                                    *w = row.anchor_word[k * n + h];
                                }
                                decode_wide(
                                    &words[..n_word],
                                    row.anchor_byte[h],
                                    &mut out[..n_act],
                                );
                            }
                            for (k, &o) in out.iter().enumerate().take(n_act) {
                                a.strat_sum[k * n + h] = o;
                            }
                        }
                        shown = true;
                    }
                }
                drop(slot);
                if shown {
                    if let Some(m) = dead_mask(dead, a.id, n_act) {
                        mask_dead_strategy(a, m, n);
                    }
                }
            }
            for c in a.children.iter_mut() {
                v4_show_anchor(g, c, pio, dead, large);
            }
        }
        Node::Chance(c) => {
            for ch in c.children_mut().iter_mut() {
                v4_show_anchor(g, ch, pio, dead, large);
            }
        }
        _ => {}
    }
}
