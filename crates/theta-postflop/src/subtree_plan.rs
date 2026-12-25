//! The subtree-major GPU kernel's host side, shared by every backend (2026-12-19): which games it takes, the tree
//! flattened in pre-order, the cut into units and top nodes, the sweep layouts, the terminal coefficients and the rows
//! in and out of the game. Plain Rust, no GPU API: the Metal kernel (`gpu_subtree`, macOS) and the CubeCL kernel
//! (`gpu_cubecl`, CUDA / Vulkan / DX12 / Metal) consume the same [`Plan`], so a new support (compact rows, locks,
//! bunching, ...) is added here once and each kernel reads the new tables.
//!
//! The design is results/gpu_subtree_2026-12-18/README.md ("The design"): the tree is cut into **units**, subtrees of
//! about equal work (terminal count), found by splitting the unit with the most terminals at its root; the split nodes
//! are the **top** nodes. One pass (one traverser) walks every unit in its own workgroup, then the top tree in one
//! workgroup that reads each unit root's value row as a leaf.

use crate::tree::{Node, Showdown};
use crate::Game;

/// The proof that a plan's every index is in range (audit 2026-12-22, E1): CubeCL's unchecked launch, and any subtree
/// kernel without bounds checks of its own.
#[cfg_attr(not(feature = "gpu-cubecl"), allow(dead_code))]
pub(crate) mod bounds;
/// The cut for a GPU with many cores: small units and tiers of upper walks.
pub mod tiers;

pub const NONE: u16 = 0xFFFF;
pub const ACTION: u32 = 0;
pub const CHANCE: u32 = 1;
pub const FOLD: u32 = 2;
pub const SHOW: u32 = 3;
/// `GNode::kp` bit: the node is a unit root.
pub const UNIT_ROOT: u32 = 0x1000;
/// `GNode::kp` bit: the decision's regrets are an 8-bit row of the compact storage (`roff` its first 16-bit word,
/// `aux` its index in `Plan::sc8` / `Plan::lo8`; `PlanOptions::rows8`).
pub const R8: u32 = 0x2000;
/// `GNode::kp` bit: the decision has a lock (`Game::lock_strategy`, a frozen hand, a locked node): `aux` is its entry
/// in `Plan::lk` ([`lock_entry`]). Never with `R8` (the compact storage refuses locks on its 8-bit rows).
pub const LOCK: u32 = 0x4000;
/// kp bit of a chance node of an upper walk (`Plan::topt`) whose children are all leaves with consecutive value slots:
/// CubeCL's `card_leaves` sums them without a visit each. Only with `PlanOptions::parallel`.
pub const LEAVES: u32 = 0x8000;

/// Lock flag of a hand in a [`lock_entry`]: it learns (regrets and strategy sums updated).
pub const LK_LEARNS: f32 = 0.0;
/// Lock flag: the hand plays its regret match but does not learn (a frozen hand, a locked node: `fast::action_up`
/// skips its regret and strategy-sum updates).
pub const LK_FROZEN: f32 = 1.0;
/// Lock flag: the hand plays the locked row and does not learn (`Game::lock_strategy`'s mask).
pub const LK_ROW: f32 = 2.0;

/// A decision's lock as the GPU kernels read it (None: no lock, the hands all learn): `n` flags (one per hand of the
/// acting player: [`LK_LEARNS`], [`LK_FROZEN`], [`LK_ROW`]) then the locked rows, action-major (`actions x n`; 0 where
/// a hand is not locked). The CPU's rules (`fast::action_down` / `action_up`, `variants::walk_k`): a locked hand plays
/// its row; the hands of `tree::learn_mask` (the lock's mask, else the frozen hands) keep their regrets and sums; a
/// locked node (`ActionNode::locked`) updates nothing.
pub fn lock_entry(a: &crate::tree::ActionNode, n: usize) -> Option<Vec<f32>> {
    let lock = a.strategy_lock();
    let mask = crate::tree::learn_mask(&a.extra);
    if lock.is_none() && mask.is_none() && !a.locked {
        return None;
    }
    let na = a.actions.len();
    let mut e = vec![0f32; n * (1 + na)];
    for h in 0..n {
        let frozen = a.locked || mask.is_some_and(|m| m[h]);
        e[h] = if frozen { LK_FROZEN } else { LK_LEARNS };
    }
    if let Some(l) = lock {
        for h in (0..n).filter(|&h| l.mask[h]) {
            e[h] = LK_ROW;
            for i in 0..na {
                e[n + i * n + h] = l.strategy[i * n + h];
            }
        }
    }
    Some(e)
}

/// Whether some decision of `game` has a lock, frozen hands or is locked ([`lock_entry`] is Some).
pub fn has_locks(game: &Game) -> bool {
    fn walk(n: &Node) -> bool {
        match n {
            Node::Action(a) => a.locked || a.extra.as_deref().is_some_and(|e| e.lock.is_some() || e.frozen.is_some()) || a.children.iter().any(walk),
            Node::Chance(c) => c.built_children().iter().any(walk),
            _ => false,
        }
    }
    walk(&game.root)
}

/// Why the GPU kernels cannot run a decision's extras: per-action incentives (theta-pio's `set_incentives_node`) are
/// CPU-only. None: it runs (locks included, [`lock_entry`]).
pub fn decision_refusal(a: &crate::tree::ActionNode) -> Option<String> {
    if a.player > 1 {
        return Some("the GPU kernels: two players".into());
    }
    a.incentives().filter(|v| v.iter().any(|&x| x != 0.0)).map(|_| "incentives (set_incentives_node) run on the CPU".to_string())
}

/// One node of a pre-order table (the whole tree, or the top tree: top nodes and unit roots). `kp`: kind | player << 8
/// | unit root << 12 | children << 16; `parent`: index in the same table; `de`: depth | edge << 16 (edge: index among
/// the parent's children); `size`: nodes in the subtree (in this table), so the next sibling of v is v + size; `lc`:
/// sweep layout | dealt card << 24; `vslot`: value row (unit roots and top nodes); `aux`: a terminal's coefficient
/// index, a chance node's weight (f32 bits); in the top table a unit root's ordinal among the top tree's leaves.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct GNode {
    pub kp: u32,
    pub parent: u32,
    pub roff: u32,
    pub de: u32,
    pub size: u32,
    pub lc: u32,
    pub vslot: u32,
    pub aux: u32,
}

impl GNode {
    pub fn words(&self) -> [u32; 8] {
        [self.kp, self.parent, self.roff, self.de, self.size, self.lc, self.vslot, self.aux]
    }
}

/// A sweep layout's entry for an opponent hand: its place in the strength-sorted row and in its two cards' segments.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Oh {
    pub ps: u16,
    pub c0: u16,
    pub c1: u16,
    pub pad: u16,
}

/// For a traverser hand: the sorted-row positions of the first opponent at least as strong (`lo`) and stronger (`hi`),
/// the same per card segment (`lt*`, `le*`), each card segment's total slot (`en*`), and the identical combo's index.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Th {
    pub lo: u16,
    pub hi: u16,
    pub lta: u16,
    pub lea: u16,
    pub ena: u16,
    pub ltb: u16,
    pub leb: u16,
    pub enb: u16,
    pub same: i16,
    pub pad: u16,
}

/// How the tree was cut (for reports and tests).
#[derive(Clone, Debug, Default)]
pub struct Cut {
    /// Nodes of the tree, units, top nodes.
    pub nodes: usize,
    pub units: usize,
    pub top: usize,
    /// Terminals of the largest unit, and of the tree.
    pub largest: usize,
    pub terminals: usize,
    /// Node records a workgroup caches in its workgroup memory (0: none, read from device memory).
    pub cache: usize,
    /// The walks of each pass after the units' (`tiers`; `[1]`: the one top walk; none: the tree is one unit).
    pub walks: Vec<usize>,
}

/// A node in pre-order with its parent, its edge (index among the parent's children), the card dealt to reach it
/// (255: none) and its depth.
pub type Flat<'a> = (&'a Node, u32, u32, u32, u32);

/// Unit roots (largest first) and, per node, whether it is a top node.
pub type Units = (Vec<u32>, Vec<bool>);

/// The cut: units (subtree roots, largest first) and the top nodes. Splits the unit with the most terminals at its root
/// until there are `target` units (or the largest has under half a share of the terminals), then any unit with more
/// nodes than `cap` (its records must fit in workgroup memory).
pub fn cut(kids: &[Vec<u32>], terms: &[usize], size: &[u32], target: usize, cap: usize) -> Units {
    let nn = kids.len();
    let mut units: Vec<u32> = vec![0];
    let mut top = vec![false; nn];
    let split = |units: &mut Vec<u32>, top: &mut Vec<bool>, i: usize| {
        let u = units.swap_remove(i);
        top[u as usize] = true;
        units.extend(&kids[u as usize]);
    };
    while units.len() < target {
        let Some((i, &u)) = units.iter().enumerate().filter(|&(_, &u)| !kids[u as usize].is_empty()).max_by_key(|&(_, &u)| terms[u as usize]) else { break };
        if terms[u as usize] * 2 * target < terms[0] {
            break;
        }
        split(&mut units, &mut top, i);
    }
    while let Some(i) = units.iter().position(|&u| size[u as usize] as usize > cap && !kids[u as usize].is_empty()) {
        split(&mut units, &mut top, i);
    }
    units.sort_by_key(|&u| std::cmp::Reverse(terms[u as usize]));
    (units, top)
}

/// The cut with the least estimated time per pass: the units run side by side, so the largest unit's terminals, then
/// the top walk, one workgroup visiting every top node and unit root (half a terminal each; measured on the river
/// spots, results/gpu_subtree_2026-12-18). Targets 1 to 256 units.
pub fn best_cut(kids: &[Vec<u32>], terms: &[usize], size: &[u32], cap: usize) -> Units {
    let mut best: Option<(f64, Units)> = None;
    let mut last = 0;
    for target in 1..=256usize {
        let c = cut(kids, terms, size, target, cap);
        if c.0.len() == last {
            continue;
        }
        last = c.0.len();
        let largest = c.0.iter().map(|&u| terms[u as usize]).max().unwrap_or(0) as f64;
        let top = c.1.iter().filter(|&&x| x).count() as f64;
        let cost = largest + 0.5 * (top + c.0.len() as f64);
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, c));
        }
    }
    best.map(|b| b.1).unwrap_or_else(|| cut(kids, terms, size, 1, cap))
}

/// A terminal's coefficients for each traverser, as fast.rs's `Pay`: a fold `[u, 0, 0, 0]` (the traverser's value of
/// it), a showdown `[0, cw, cl, cm]` (value = cw * W + cl * L + cm * matched). Chip EV with rake, or the game's utility
/// table (ICM, bounties, ...). Other nodes: zeros.
pub fn terminal_coefs(game: &Game, node: &Node) -> [[f32; 4]; 2] {
    let rake = |pot: f64, inv: [f64; 2]| ((2.0 * inv[0].min(inv[1]) + pot) * game.rake_fraction).min(game.rake_cap);
    let mut coef = [[0f32; 4]; 2];
    for (trav, c) in coef.iter_mut().enumerate() {
        *c = match node {
            Node::Fold { folder, pot, invested } => {
                let u = if let Some(t) = &game.payoff {
                    t.fold(trav, *folder, *pot, *invested)
                } else if *folder == trav {
                    -invested[trav]
                } else {
                    let paid = if game.rake_folds { rake(*pot, *invested) } else { 0.0 };
                    pot + invested[1 - trav] - paid
                };
                [u as f32, 0.0, 0.0, 0.0]
            }
            Node::Showdown { pot, invested, .. } => match &game.payoff {
                Some(t) => {
                    let [w, l, tie] = t.showdown(trav, *pot, *invested);
                    [0.0, (w - tie) as f32, (l - tie) as f32, tie as f32]
                }
                None => {
                    let pot = pot - rake(*pot, *invested);
                    let a = pot / 2.0 + invested[trav];
                    [0.0, a as f32, -a as f32, (pot / 2.0) as f32]
                }
            },
            _ => [0.0; 4],
        };
    }
    coef
}

/// Whether `game` solves in the last-iterate mode on the GPU (DCFR+ without sums: low_memory, the compact storage), or
/// DCFR with sums (the default options); any other kernel option runs on the CPU only.
pub fn last_iterate_mode(game: &Game) -> Result<bool, String> {
    use crate::kernel::{CfrVariant, KernelOptions};
    let o = game.kernel_options();
    if game.regret_hold().is_some() {
        return Err("regrets kept whole from an iteration on (set_regret_hold) run on the CPU only".into());
    }
    // Storage compact_avg: no GPU kernel reads or writes the sums beside the 8-bit rows (the API runs it on the CPU).
    if game.has_compact_sums() {
        return Err("compact storage with strategy sums (compact_avg) runs on the CPU only".into());
    }
    let li = game.is_last_iterate() || o.last_iterate || (game.is_compact() && !game.has_compact_sums());
    if li {
        if o.variant != CfrVariant::DcfrPlus || o.prune.is_some() {
            return Err(format!(
                "the GPU runs the last iterate with dcfr+ and no pruning only (variant {}{} runs on the CPU)",
                o.variant.name(),
                if o.prune.is_some() { ", pruning" } else { "" }
            ));
        }
        return Ok(true);
    }
    // DCFR under any averaging weight: the kernels take the sums' factor as a number (`averaging.rs`).
    if o.variant.averaging().is_none() || o != (KernelOptions { variant: o.variant, ..Default::default() }) {
        return Err(format!("the GPU runs dcfr, dcfr-g3 and dcfr-g4 (or dcfr+ with low_memory) only (variant {} or pruning runs on the CPU)", o.variant.name()));
    }
    Ok(false)
}

/// Checks that the subtree kernel supports `game` and readies it (isomorphic tree expanded, a parked last-iterate game
/// unparked, a pending restart of the averages applied). Returns whether it runs the last-iterate mode (DCFR+ without
/// sums). The reason when it does not: compact or 16-bit storage, exact or separable bunching, the trust-the-read game, a CFR variant other than DCFR (DCFR+ for the last iterate), more than
/// 1326 hands.
pub fn prepare(game: &mut Game) -> Result<bool, String> {
    prepare_rows8(game, false)
}

/// The suit swaps a node on `board` keeps (`tree::live_pairs`, the tree builder's own rule) as a 6-bit mask: the
/// symmetries a reduced tree's values must keep there.
pub fn board_sym_mask(board: &[crate::cards::Card], g: &crate::solver::Tables) -> u32 {
    let live = crate::tree::live_pairs(&board[g.root_cards..], &g.sym);
    (0..6).filter(|&k| live[k]).map(|k| 1 << k).sum()
}

/// Each player's orbit representative (the smallest hand index) of every hand under the group the swaps of each mask
/// generate: `orb[(q * 64 + mask) * maxh + h]` (`h` itself past the player's hands, and under swaps whose range is not
/// symmetric).
///
/// Why (2026-12-20): a reduced tree reads a left-out card's subtree through its twin with the hands' suits swapped,
/// which is exact only while the strategies stay symmetric under the swap. The CPU keeps them so (its f64 sums give
/// twin hands the same f32 values); the GPU's f32 sums in other orders did not: on KsKd5h's last iterate the root's
/// twin regrets drifted 50 % apart by iteration 600 and exploitability ended 5x the CPU's
/// (`gpu::tests::li_reduced_symmetry`, ignored). The GPU kernels therefore give every hand its orbit
/// representative's value where the strategy is formed (a decision's children's values for the traverser).
pub fn orbit_table(game: &Game, maxh: usize) -> Vec<u32> {
    let mut orb = vec![0u32; 2 * 64 * maxh];
    for q in 0..2 {
        let n = game.t.hands[q].len();
        for mask in 0..64usize {
            let row = &mut orb[(q * 64 + mask) * maxh..(q * 64 + mask + 1) * maxh];
            for (h, x) in row.iter_mut().enumerate() {
                *x = h as u32;
            }
            // The smallest index reachable by the swaps, to a fixed point (at most 6 elements per orbit).
            loop {
                let mut changed = false;
                for k in 0..6 {
                    if mask & 1 << k == 0 {
                        continue;
                    }
                    let Some(pm) = game.t.suit_perm[q].get(k).and_then(|x| x.as_ref()) else { continue };
                    for h in 0..n {
                        let (a, b) = (row[h], row[pm[h] as usize]);
                        let m = a.min(b);
                        if row[h] != m || row[pm[h] as usize] != m {
                            row[h] = m;
                            row[pm[h] as usize] = m;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }
    }
    orb
}

/// Rows per player in [`hand_perms`]: one per suit pair (`tree::SUIT_PAIRS`), then the identity
/// (`tree::IDENTITY_PAIR`, a dead-card river's mirror: the same hands, no suit swapped). The kernels' stride
/// (`gpu_subtree.rs`'s and `gpu.rs`'s shaders, `gpu_cubecl.rs`'s walk) and `bounds::mirrors` use it.
pub const PERM_ROWS: usize = crate::tree::IDENTITY_PAIR as usize + 1;

/// Each player's hand permutation per mirror pair (`PERM_ROWS` rows: the six suit swaps, then the identity), `maxh`
/// entries each (`Plan::perm[(q * PERM_ROWS + pair) * maxh + h]`). A swap the range is not symmetric under gets the
/// identity too (no mirror uses it).
pub fn hand_perms(game: &Game, maxh: usize) -> Vec<u32> {
    let mut perm = vec![0u32; 2 * PERM_ROWS * maxh];
    for q in 0..2 {
        for pair in 0..PERM_ROWS {
            let row = &mut perm[(q * PERM_ROWS + pair) * maxh..(q * PERM_ROWS + pair + 1) * maxh];
            match game.t.suit_perm[q].get(pair).and_then(|x| x.as_ref()) {
                Some(pm) => row[..pm.len()].copy_from_slice(pm),
                None => row.iter_mut().enumerate().for_each(|(h, x)| *x = h as u32),
            }
        }
    }
    perm
}

/// [`prepare`] for a backend that reads the compact storage's 8-bit rows (`rows8`: [`PlanOptions::rows8`]). Its shared
/// river subtrees (lever 2 of `THETA_COMPACT_LEVERS`) are built for good (`Game::unshare_rivers`: the cut needs every
/// river node of its own); its trimmed rows (lever 1, the river rows without the hands the board blocks) are read in
/// place through `Plan::lt8`.
pub fn prepare_rows8(game: &mut Game, rows8: bool) -> Result<bool, String> {
    prepare_with(game, rows8, false)
}

/// [`prepare_rows8`], keeping a suit-isomorphic (reduced) tree as it is when `keep_reduced` (a backend that reads the
/// chance nodes' left-out cards, `Plan::mir`).
pub fn prepare_with(game: &mut Game, rows8: bool, keep_reduced: bool) -> Result<bool, String> {
    prepare_full(game, rows8, false, keep_reduced, false)
}

/// Why a GPU kernel cannot take `game`'s bunching (None: it can, or there is none). Marginal weights run on every
/// kernel and storage (`Plan::mq`); exact ones on the kernels with a direct terminal loop (`exact`), not in 16-bit
/// storage; the separable model on the CPU only.
pub fn bunching_refusal(game: &Game, exact: bool) -> Option<String> {
    use crate::bunching::BunchingMethod as M;
    match game.bunching()?.method {
        M::Marginal => None,
        M::Separable => Some("separable bunching runs on the CPU (the GPU has the marginal and exact methods)".into()),
        M::Exact if !exact => Some("exact bunching is not on the subtree kernel".into()),
        // Untested together on any GPU kernel (theta-study refuses it too, `sixteen_refusal`).
        M::Exact if game.is_compressed() => Some("16-bit storage with exact bunching runs on the CPU".into()),
        M::Exact => None,
    }
}

/// Whether `game` has exact bunching: its terminals are a direct loop over the full tree's board matrices (no split
/// sums, no reduced tree).
pub fn exact_bunching(game: &Game) -> bool {
    game.bunching().is_some_and(|b| b.method == crate::bunching::BunchingMethod::Exact)
}

/// [`prepare_with`] for a backend that also reads exact bunching's weights (`bunching`: the CubeCL kernel's direct
/// terminal loop over [`bunching_tables`]); marginal weights need nothing of the backend's `prepare` (`Plan::mq`), the
/// separable model is refused ([`bunching_refusal`]). `rows16`: the backend reads the 16-bit storage's rows
/// ([`PlanOptions::rows16`]).
///
/// A 16-bit tree is written out in full whatever `keep_reduced` says, on every kernel (theta-study's `gpu_solves_reduced`
/// builds and counts it so). The kernels tie suit twins' values ([`orbit_table`]) and then round each hand's strategy sum at
/// random by its own place in the row, so twins' codes part, and a reduced tree reads left-out cards through twins. The CPU gives
/// the twins one code after each iteration (`Game::tie_suit_twins`).
///
/// **A stop-gap** (decided by the owner 2026-12-25): both kernels, Metal and CubeCL, are to tie the codes after rounding (each twin takes the
/// first twin's code, as the CPU's `tie_codes`; none on rivers) and then keep 16-bit trees reduced. What changes together:
/// - `encode16` in `gpu_subtree.rs` and in `gpu_cubecl.rs` (its flat walk calls the same one), and this function's condition;
/// - theta-study's `device::gpu_solves_reduced` and the bytes counted for 16 bits (`sixteen_gpu` in `spots.rs`: the reduced tree's rows and nodes);
/// - the bounds (`subtree_plan/bounds.rs::mirrors`): the encoder reads `orb` too;
/// - a reduced 16-bit `.theta` opened for the GPU: it opens as it was saved and is written out when a solve goes on (`spots/opening.rs`);
/// - the tests that say "in full": `a_16_bit_tree_is_written_out_for_every_kernel`, `a_16_bit_gpu_solve_is_built_and_counted_in_full`,
///   theta-study's `a_gpu_run_is_sized_on_the_tree_it_builds` (`spots/device.rs`), `marginal_suite` in `gpu_cubecl/tests/solves.rs`
///   (`reduced`), and the round trip of saves (`spots/round_trip_tests.rs`), which then meets reduced 16-bit files from a GPU.
///
/// (results/merge_2026-12-25-7, "Metal's 16-bit rows".)
pub fn prepare_full(game: &mut Game, rows8: bool, rows16: bool, keep_reduced: bool, bunching: bool) -> Result<bool, String> {
    // The f32 terminal sums' guard (results/gpu_parity_2026-12-21): such spots solve on the CPU.
    if let Some(why) = tiny_compatible_mass(game) {
        return Err(why);
    }
    // Node locks need f32 rows: the CPU refuses them on 16-bit storage (`lock_strategy`), and so does every GPU
    // kernel, whatever storage the kernel itself accepts (gpu_lock_tests::a_16_bit_lock_is_refused_as_on_the_cpu).
    if game.is_compressed() && has_locks(game) {
        return Err("node locks need f32 storage (16-bit storage refuses them, as on the CPU)".into());
    }
    // No sums beside such rows since 2026-12-24: the kernels read and write both. (theta-study never asks for it.)
    if game.is_compressed() && (game.is_last_iterate() || game.kernel_options().last_iterate) {
        return Err("the last iterate of 16-bit storage runs on the CPU (its rows hold no sums)".into());
    }
    if (game.is_compressed() && !rows16) || (game.is_compact() && !rows8) {
        return Err("the subtree kernel has f32 storage only (16-bit and compact storage run on the CPU)".into());
    }
    if let Some(why) = bunching_refusal(game, bunching) {
        return Err(why);
    }
    if game.trust().is_some() {
        return Err("the trust-the-read game runs on the CPU".into());
    }
    let li = last_iterate_mode(game)?;
    // A lock set or removed mid-solve restarts the averages before the GPU takes the sums, as the CPU's `iterate`:
    // unparked first (a parked last-iterate game keeps its regrets where the restart writes the sums).
    game.unpark_last_iterate();
    game.settle();
    if !keep_reduced || game.is_compressed() {
        game.expand_isomorphic();
    }
    game.unshare_rivers();
    game.unpark_last_iterate();
    let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
    if maxh > 1326 || maxh == 0 {
        return Err(format!("{maxh} hands: 1 to 1326"));
    }
    Ok(li)
}

#[cfg(test)]
thread_local! {
    /// Tests that measure the GPU on such spots (gpu_lock_tests' f32-sum measurement and readout check) switch the
    /// guard off on their own thread.
    pub(crate) static GUARD_OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the GPU kernels may use the split terminal sums: yes, unless `THETA_GPU_SUMS=f32` (the A/B's old sums).
pub(crate) fn split_sums() -> bool {
    std::env::var("THETA_GPU_SUMS").map_or(true, |v| v != "f32")
}

#[cfg(test)]
thread_local! {
    /// Tests: [`split_sums_required`] without the environment.
    pub(crate) static REQUIRE_SPLIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `THETA_GPU_SUMS=split`: a GPU kernel that would run with f32 terminal sums refuses the game instead (the CPU solves
/// it, or `gpu_only` errors). For training labels: the f32 sums cancel where a hand's compatible opponent mass turns
/// tiny inside the tree, which no root check sees (results/gpu_df_2026-12-21, "Acceptance").
pub fn split_sums_required() -> bool {
    #[cfg(test)]
    if REQUIRE_SPLIT.with(|r| r.get()) {
        return true;
    }
    std::env::var("THETA_GPU_SUMS").is_ok_and(|v| v == "split")
}

/// Below this share of the opponent's range left compatible with one of a player's hands at the root, the GPU's f32
/// terminal sums are refused ([`tiny_compatible_mass`]).
pub const MIN_COMPATIBLE_SHARE: f64 = 1e-3;

/// The guard for the GPU's f32 terminal sums (results/gpu_parity_2026-12-21, "f32 sums"): the CPU keeps showdown and
/// fold sums in f64; every GPU kernel keeps them in f32, which cancels where a hand's compatible opponent mass is a
/// tiny remainder of large blocked masses. On such spots a GPU solve measured per-hand EVs up to 5 % of the pot (and
/// root strategies up to 0.16) away from the CPU's, against 2e-5 % for the CPU against itself. The reason when some
/// hand in a player's range (weight > 0) keeps under [`MIN_COMPATIBLE_SHARE`] of the opponent's total weight at the
/// root: the solve then runs on the CPU. A heuristic: it looks at the root's ranges only (a tiny compatible mass can
/// also arise deeper in the tree, from the strategies), until the GPU sums are double-float.
///
/// It cannot catch the interior case: there the tiny mass is the opponent's range times its strategy on the way,
/// which exists only once the solve runs and moves every iteration (a nodelock or a near-pure line makes it). Checking
/// every node every iteration would cost what the GPU saves. Split sums fix the cause instead; where a kernel keeps f32
/// (CubeCL with a range too wide for its workgroup memory, exact bunching), `run.gpu_sums` says "f32" and
/// `THETA_GPU_SUMS=split` refuses the kernel ([`split_sums_required`]).
pub fn tiny_compatible_mass(game: &Game) -> Option<String> {
    #[cfg(test)]
    if GUARD_OFF.with(|g| g.get()) {
        return None;
    }
    for p in 0..2 {
        let (own, opp) = (&game.t.hands[p], &game.t.hands[1 - p]);
        let (wo, wp) = (&game.t.weights[p], &game.t.weights[1 - p]);
        let total: f64 = wp.iter().map(|&w| w as f64).sum();
        if total <= 0.0 {
            continue;
        }
        // Per card, the opponent's weight holding it; per combo, the identical combo's weight (added back).
        let mut card = [0f64; 52];
        let mut same = std::collections::HashMap::with_capacity(opp.len());
        for (&(a, b), &w) in opp.iter().zip(wp) {
            card[a as usize] += w as f64;
            card[b as usize] += w as f64;
            same.insert((a.min(b), a.max(b)), w as f64);
        }
        let mut worst = (f64::INFINITY, 0usize);
        for (h, (&(a, b), &w)) in own.iter().zip(wo).enumerate() {
            if w <= 0.0 {
                continue;
            }
            let compat = total - card[a as usize] - card[b as usize] + same.get(&(a.min(b), a.max(b))).copied().unwrap_or(0.0);
            let share = compat.max(0.0) / total;
            // Every opponent hand blocked: the hand never meets the range (its values are 0 either way), not a
            // cancellation.
            if share <= 1e-12 {
                continue;
            }
            if share < worst.0 {
                worst = (share, h);
            }
        }
        if worst.0 < MIN_COMPATIBLE_SHARE {
            let (a, b) = own[worst.1];
            return Some(format!(
                "a {} hand ({}{}) keeps {:.1e} of the opponent's range compatible (under {MIN_COMPATIBLE_SHARE:e}): the GPU's f32 sums are not exact enough there, the CPU's f64 sums are",
                ["OOP", "IP"][p],
                crate::cards::card_str(a),
                crate::cards::card_str(b),
                worst.0
            ));
        }
    }
    None
}

/// The Metal kernels index their buffers with 32-bit `uint`s: a row at `off` of `len` entries is read as
/// `off + i * n + h`, a node's value row as `v * maxh + h`, a reach slot's as `slot * (n0 + n1) + h`. Every such index
/// must stay under 2^32, or it wraps onto another row and the solve updates the wrong hands without any error (a
/// flop of 1081 hands against 1081 on a tree of 7 million nodes has 7.8e9 value-row entries: 2026-12-22 audit).
/// `index32(what, end)`: Ok when every index below `end` (one past the last) fits.
pub(crate) fn index32(what: &str, end: usize) -> Result<(), String> {
    let limit = limit32();
    if end as u64 > limit {
        return Err(format!("the tree is too big for the GPU's 32-bit indices ({what}: {end} entries, at most {limit})"));
    }
    Ok(())
}

/// A row's offset as the kernels' 32-bit index ([`index32`]): its last entry `off + len - 1` must fit too.
pub(crate) fn row32(what: &str, off: usize, len: usize) -> Result<u32, String> {
    index32(what, off.checked_add(len).ok_or_else(|| format!("{what}: offset overflow"))?)?;
    u32::try_from(off).map_err(|_| format!("the tree is too big for the GPU's 32-bit indices ({what} at {off})"))
}

/// The bound of [`index32`]: 2^32, or a smaller one a test sets on its thread (no test can build a tree past 2^32
/// entries in this machine's memory).
fn limit32() -> u64 {
    #[cfg(test)]
    if let Some(l) = LIMIT32.with(|c| c.get()) {
        return l;
    }
    1u64 << 32
}

#[cfg(test)]
thread_local! {
    /// A lower bound for [`index32`] on this thread (tests of the refusal).
    pub(crate) static LIMIT32: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// The tree in pre-order: node, parent, edge, card dealt, depth.
pub fn preorder(game: &Game) -> Vec<Flat<'_>> {
    let mut order: Vec<Flat> = vec![];
    let mut stack: Vec<Flat> = vec![(&game.root, u32::MAX, 0, 255, 0)];
    while let Some(x) = stack.pop() {
        let v = order.len() as u32;
        order.push(x);
        let (node, .., d) = x;
        match node {
            Node::Action(a) => {
                for (i, c) in a.children.iter().enumerate().rev() {
                    stack.push((c, v, i as u32, 255, d + 1));
                }
            }
            Node::Chance(ch) => {
                for (i, (c, &card)) in ch.built_children().iter().zip(ch.cards.iter()).enumerate().rev() {
                    stack.push((c, v, i as u32, card as u32, d + 1));
                }
            }
            _ => {}
        }
    }
    order
}

/// What a backend can hold, which shapes the plan.
#[derive(Clone, Copy, Debug)]
pub struct PlanOptions {
    /// The unit target (`None`: the best cut by the time estimate; `THETA_GPU_SUBTREE_UNITS` overrides it).
    pub units: Option<usize>,
    /// Most nodes a unit may have (its node records cached in workgroup memory); `usize::MAX`: no limit.
    pub cap: usize,
    /// Row offsets are the rows' places in the game's arenas (the backend wraps them in place), not packed copies.
    pub arena_offsets: bool,
    /// The last-iterate mode (from [`prepare`]).
    pub li: bool,
    /// The backend reads 8-bit rows (the compact storage: `R8` nodes, `Plan::sc8`, `lo8`, `lt8`); else such a game is
    /// refused.
    pub rows8: bool,
    /// 8-bit rows' offsets are their places in the game's 16-bit word arena (wrapped in place), not packed copies.
    pub fp8_arena_offsets: bool,
    /// The backend reads the 16-bit storage's rows (`Game::new_compressed`: every decision an i16 regret row and a u16 sum
    /// row with a scale each, `Plan::sc16` / `ss16`); else such a game is refused. Their offsets are in 16-bit words:
    /// the places in the game's arenas with `arena_offsets` (both rows of a decision at the same place), else packed
    /// copies (`gather_fp16`).
    pub rows16: bool,
    /// The workgroups this device runs side by side: the cut is then many small units and tiers of upper walks ([`tiers`]),
    /// unless `units` names a target. `None`: [`best_cut`] and one top walk (the native Metal kernel).
    pub parallel: Option<usize>,
    /// With `parallel`, the tiers' sizes instead of the best estimate: the most terminals of a unit, the most cost of an
    /// upper walk (`THETA_GPU_TIERS=T,F`; tuning).
    pub tier: Option<(usize, usize)>,
    /// At least this long a row of hands (`Plan::maxh`; 0: the hands): a backend that compiles its kernel for the length
    /// rounds it, so that spots with nearly as many hands share a kernel.
    pub row: usize,
}

/// The flattened game, the cut and every table a subtree kernel reads (see the module comment).
#[derive(Clone, Debug)]
pub struct Plan {
    /// A reduced tree's left-out cards (see the chance node's `lc`) and each player's hand permutation per suit pair
    /// (`perm[(q * PERM_ROWS + pair) * maxh + h]`, [`hand_perms`]: row 6 the identity of a dead-card river).
    pub mir: Vec<u32>,
    pub perm: Vec<u32>,
    /// A reduced tree's orbit representatives (`orbit_table`; empty for a full tree), read where a decision's `lc`
    /// names a mask.
    pub orb: Vec<u32>,
    /// Hands of each player; a row's length: the most of either, or more (`PlanOptions::row`).
    pub n: [u32; 2],
    pub maxh: usize,
    /// Tree depth (root 0).
    pub depth: usize,
    /// Most levels a walk goes below its start (a unit root or the top root), plus one.
    pub drel: usize,
    /// Most actions of a decision.
    pub amax: usize,
    pub li: bool,
    pub cut: Cut,
    /// The whole tree is one unit (no top walk).
    pub single: bool,
    /// The whole tree in pre-order.
    pub nodes: Vec<GNode>,
    /// The upper walks' trees, one after the other (empty when `single`): each a subtree in pre-order down to its leaves,
    /// the unit roots and the roots of earlier passes' walks. With one walk it is the top tree, from 0.
    pub topt: Vec<GNode>,
    /// The upper walks' starts in `topt`, in the order they run, and each pass's range of them (the last: the tree's root).
    /// With tiers a walk's root carries its node index in `parent`.
    pub tops: Vec<u32>,
    pub passes: Vec<(u32, u32)>,
    /// Unit roots, largest first.
    pub units: Vec<u32>,
    /// Each unit's showdown layout when all its showdowns share one (a river subtree: one board), else 0.
    pub ulay: Vec<u32>,
    /// Value rows (one per unit root and top node), `maxh` floats each.
    pub slots: u32,
    /// Two per terminal (one per traverser).
    pub coefs: Vec<[f32; 4]>,
    /// Sweep layouts: 0 = folds (every hand), then one per showdown table; per layout and player: `loff[(l * 2 + q) *
    /// 2]` the player's opponent entries in `oh`, `+ 1` its traverser entries in `th`; `seg[(l * 2 + q) * 54..]` the
    /// card segments' starts (52), their end and the count of valid hands.
    pub oh: Vec<Oh>,
    pub th: Vec<Th>,
    pub loff: Vec<u32>,
    pub seg: Vec<u16>,
    /// Both players' hands (card | card << 8), player 0 first, and their range weights.
    pub hands: Vec<u32>,
    pub weights: Vec<f32>,
    /// Each decision's row offset, in pre-order (the write-back's order).
    pub act_roff: Vec<u32>,
    /// Row entries (floats) of the regret buffer (and the sums').
    pub entries: usize,
    /// The compact storage's 8-bit rows (`PlanOptions::rows8`): each row's scale (the game's, read back after a run)
    /// and its left-out-hands offset in `lt8` (u32::MAX: a row of every hand); `lt8`: per `tree::Live`, the kept count,
    /// each hand's index among the kept hands (u32::MAX: left out), the kept hands; `act_r8`: per decision in
    /// pre-order, its 8-bit row index or u32::MAX; `fp8_len`: the 16-bit words of the packed copies.
    pub sc8: Vec<f32>,
    pub lo8: Vec<u32>,
    pub lt8: Vec<u32>,
    pub act_r8: Vec<u32>,
    pub fp8_len: usize,
    /// The 16-bit storage ([`PlanOptions::rows16`]): each decision's regret and strategy-sum scales (its index in them is
    /// `GNode::aux` and `act_r8`), and the words of the packed copies (one row each of regrets and sums at `roff`).
    pub sc16: Vec<f32>,
    pub ss16: Vec<f32>,
    pub fp16_len: usize,
    /// The locked decisions' entries ([`lock_entry`]), each at its node's `aux` (kp bit [`LOCK`]); empty: no lock.
    pub lk: Vec<f32>,
    /// Marginal bunching (empty: none): per distinct terminal board `n0 + n1` floats, each hand's weight
    /// `rho(B + h) / rho(B)` (0 for a hand touching the board), player 0 first. A terminal's block starts at its
    /// `GNode::roff`: a kernel multiplies the opponent's reach and its own values by the hands' weights; `rho(B)` is in
    /// the terminal's coefficients (`coefs`).
    pub mq: Vec<f32>,
}

/// Appends a `Live`'s table to `lt8` and returns its offset: the kept count, each hand's index among the kept hands
/// (u32::MAX: left out), the kept hands (the layout of `GpuSolver`'s `ltab`).
fn live_table(l: &crate::tree::Live, lt8: &mut Vec<u32>) -> u32 {
    let at = lt8.len() as u32;
    let mut idx = vec![0u32; l.n];
    let mut list = Vec::with_capacity(l.kept());
    let mut b = l.blocked.iter().peekable();
    for (h, x) in idx.iter_mut().enumerate() {
        if b.peek().is_some_and(|&&q| q as usize == h) {
            b.next();
            *x = u32::MAX;
        } else {
            *x = list.len() as u32;
            list.push(h as u32);
        }
    }
    lt8.push(l.kept() as u32);
    lt8.extend(idx);
    lt8.extend(list);
    at
}

/// Marginal bunching's weights by terminal, collected while a tree is flattened parents first (`Plan::mq`; the
/// breadth-first Metal kernel builds its own tables with it).
pub(crate) struct Marginals<'a> {
    bun: Option<&'a crate::bunching::GameBunching>,
    /// Each node's board, as a card mask.
    mask: Vec<u64>,
    root: u64,
    /// A board's block in `mq` and its `rho(B)`.
    at: std::collections::HashMap<u64, (u32, f64)>,
    pub(crate) mq: Vec<f32>,
}

impl<'a> Marginals<'a> {
    pub(crate) fn new(game: &'a Game) -> Self {
        let bun = game.bunching().filter(|b| b.method == crate::bunching::BunchingMethod::Marginal);
        let root = game.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
        Marginals { bun, mask: vec![], root, at: Default::default(), mq: vec![] }
    }

    /// Node `v` (every node in order, its parent before it), reached by dealing `card` (255: none).
    pub(crate) fn enter(&mut self, v: usize, parent: u32, card: u32) {
        if self.bun.is_some() {
            debug_assert_eq!(v, self.mask.len());
            let up = if v == 0 { self.root } else { self.mask[parent as usize] };
            self.mask.push(up | if card != 255 { 1 << card } else { 0 });
        }
    }

    /// Terminal `v`'s block in `mq` and its board's `rho(B)` ((0, 1) without marginal bunching).
    pub(crate) fn terminal(&mut self, v: usize) -> Result<(u32, f64), String> {
        let Some(bun) = self.bun else { return Ok((0, 1.0)) };
        let key = self.mask[v];
        if let Some(&x) = self.at.get(&key) {
            return Ok(x);
        }
        let (rb, q) = bun.at(key).marginal().ok_or("marginal bunching without marginal weights")?;
        let x = (row32("bunching weights", self.mq.len(), q[0].len() + q[1].len())?, rb);
        self.mq.extend(q.iter().flatten());
        self.at.insert(key, x);
        Ok(x)
    }
}

impl Plan {
    /// Flattens `game` (after [`prepare`]); `order` is [`preorder`] of it.
    pub fn build(game: &Game, order: &[Flat], opts: PlanOptions) -> Result<Plan, String> {
        let li = opts.li;
        let n = [game.t.hands[0].len() as u32, game.t.hands[1].len() as u32];
        let maxh = (n[0].max(n[1]) as usize).max(opts.row);
        let nn = order.len();
        let mut kids_of: Vec<Vec<u32>> = vec![vec![]; nn];
        for (v, x) in order.iter().enumerate().skip(1) {
            kids_of[x.1 as usize].push(v as u32);
        }
        let mut terms = vec![0usize; nn];
        let mut size = vec![1u32; nn];
        for v in (0..nn).rev() {
            if kids_of[v].is_empty() {
                terms[v] = 1;
            } else {
                terms[v] = kids_of[v].iter().map(|&c| terms[c as usize]).sum();
                size[v] = 1 + kids_of[v].iter().map(|&c| size[c as usize]).sum::<u32>();
            }
        }
        let depth = order.iter().map(|x| x.4).max().unwrap_or(0) as usize;
        let amax = order
            .iter()
            .map(|x| match x.0 {
                Node::Action(a) => a.children.len(),
                _ => 1,
            })
            .max()
            .unwrap_or(1);
        if amax > 4095 || nn > (1 << 30) {
            return Err("the tree is too big for the subtree kernel".into());
        }
        let target = opts.units.or_else(|| std::env::var("THETA_GPU_SUBTREE_UNITS").ok().and_then(|s| s.parse().ok()));
        let (units, walks) = match (target, opts.parallel) {
            (Some(t), _) => (cut(&kids_of, &terms, &size, t, opts.cap).0, vec![vec![0u32]]),
            (None, None) => (best_cut(&kids_of, &terms, &size, opts.cap).0, vec![vec![0]]),
            (None, Some(par)) => {
                let depth: Vec<u32> = order.iter().map(|x| x.4).collect();
                let chance: Vec<bool> = order.iter().map(|x| matches!(x.0, Node::Chance(_))).collect();
                let c = tiers::tiers(&tiers::Tree { kids: &kids_of, terms: &terms, size: &size, depth: &depth, chance: &chance }, opts.cap, par, opts.tier.or_else(tiers::forced));
                (c.units, c.walks)
            }
        };
        let single = units == [0];
        let walks = if single { vec![] } else { walks };
        // Levels a walk can go below its start: the deepest node under a unit root, or in the top tree.
        let mut below = vec![0u32; nn];
        for v in (1..nn).rev() {
            let p = order[v].1 as usize;
            below[p] = below[p].max(below[v] + 1);
        }
        let mut is_unit = vec![false; nn];
        for &u in &units {
            is_unit[u as usize] = true;
        }
        // The upper walks' nodes (node, its start's index in `tops`, leaf), the root's pass first so that a walk's root has
        // its value slot, as its parent walk's leaf, before its own walk is laid out: siblings' slots are consecutive.
        let mut is_leaf = is_unit.clone();
        walks.iter().flatten().for_each(|&r| is_leaf[r as usize] = true);
        let mut vslot = vec![0u32; nn];
        let mut slots = 1u32;
        let mut trees: Vec<Vec<Vec<u32>>> = vec![];
        let (mut top_nodes, mut top_depth) = (0usize, 0u32);
        for roots in walks.iter().rev() {
            let mut pass = vec![];
            for &r in roots {
                let (mut t, mut st) = (vec![], vec![r]);
                while let Some(v) = st.pop() {
                    t.push(v);
                    top_depth = top_depth.max(order[v as usize].4 - order[r as usize].4);
                    if v != r && is_leaf[v as usize] {
                        vslot[v as usize] = slots;
                        slots += 1;
                    } else {
                        top_nodes += 1;
                        st.extend(kids_of[v as usize].iter().rev());
                    }
                }
                pass.push(t);
            }
            trees.push(pass);
        }
        trees.reverse();
        let drel = units.iter().map(|&u| below[u as usize]).max().unwrap_or(0).max(top_depth) as usize + 1;
        let cut_info = Cut {
            nodes: nn,
            units: units.len(),
            top: top_nodes,
            largest: units.iter().map(|&u| terms[u as usize]).max().unwrap_or(0),
            terminals: terms[0],
            cache: if opts.cap == usize::MAX { 0 } else { opts.cap },
            walks: walks.iter().map(Vec::len).collect(),
        };
        let mut entries = 0usize;
        let mut act_roff = vec![];
        let (mut sc8, mut lo8, mut lt8, mut act_r8, mut fp8_len) = (vec![], vec![], vec![], vec![], 0usize);
        let (mut sc16, mut ss16, mut fp16_len) = (vec![], vec![], 0usize);
        let mut lseen: std::collections::HashMap<*const crate::tree::Live, u32> = std::collections::HashMap::new();
        let mut gn = vec![GNode::default(); nn];
        let mut mir: Vec<u32> = vec![];
        let mut coefs: Vec<[f32; 4]> = vec![];
        let mut tables: Vec<&Showdown> = vec![];
        let mut keys: Vec<u64> = vec![];
        let mut lk: Vec<f32> = vec![];
        let mut marg = Marginals::new(game);
        for (v, &(node, par, e, c, d)) in order.iter().enumerate() {
            marg.enter(v, par, c);
            let g = &mut gn[v];
            g.parent = par;
            g.de = d | e << 16;
            g.size = size[v];
            g.lc = c << 24;
            g.vslot = vslot[v];
            let nk = kids_of[v].len() as u32;
            match node {
                Node::Action(a) => {
                    if let Some(why) = decision_refusal(a) {
                        return Err(why);
                    }
                    g.kp = ACTION | (a.player as u32) << 8 | nk << 16;
                    // A reduced tree: the suit swaps this decision's board keeps (`lc`'s low bits; a decision has no
                    // sweep layout), whose orbits its children's values are read through (`Plan::orb`).
                    if game.is_isomorphic() {
                        g.lc |= board_sym_mask(&a.board, &game.t);
                    }
                    // A 16-bit row (`PlanOptions::rows16`): regrets and sums at the same offset of their word arrays.
                    if let Some(pk) = a.packed.as_deref().filter(|pk| !pk.is_fp8() && opts.rows16 && !li && pk.regrets.len() == pk.strat.len()) {
                        let off = if opts.arena_offsets {
                            let (r, s) = (pk.regrets.placement().map(|x| x.1), pk.strat.placement().map(|x| x.1));
                            if r != s || r.is_none() {
                                return Err("the 16-bit rows are not at the same places of their arenas".into());
                            }
                            r.unwrap_or(0)
                        } else {
                            fp16_len
                        };
                        fp16_len += pk.regrets.len();
                        g.aux = sc16.len() as u32;
                        g.roff = row32("16-bit rows", off, pk.regrets.len())?;
                        act_r8.push(g.aux);
                        act_roff.push(g.roff);
                        sc16.push(pk.regret_scale);
                        ss16.push(pk.strat_scale);
                    } else if let Some(pk) = a.packed.as_deref() {
                        if lock_entry(a, 0).is_some() {
                            return Err("a lock on an 8-bit row (the compact storage locks f32 rows only)".into());
                        }
                        if !opts.rows8 || !pk.is_fp8() || !li {
                            return Err("the subtree kernel has f32 rows only".into());
                        }
                        let lo = match pk.live.as_deref() {
                            None => u32::MAX,
                            Some(l) => *lseen.entry(l as *const _).or_insert_with(|| live_table(l, &mut lt8)),
                        };
                        let off = if opts.fp8_arena_offsets { pk.regrets.placement().map_or(0, |(_, o)| o) } else { fp8_len };
                        fp8_len += pk.regrets.len();
                        g.kp |= R8;
                        g.aux = sc8.len() as u32;
                        g.roff = row32("8-bit rows", off, pk.regrets.len())?;
                        act_r8.push(g.aux);
                        act_roff.push(g.roff);
                        sc8.push(pk.regret_scale);
                        lo8.push(lo);
                    } else {
                        act_r8.push(u32::MAX);
                        if let Some(e) = lock_entry(a, game.t.hands[a.player].len()) {
                            g.kp |= LOCK;
                            g.aux = u32::try_from(lk.len()).map_err(|_| "too many locked rows for the GPU".to_string())?;
                            lk.extend(e);
                        }
                        let row = if li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
                        let off = if opts.arena_offsets { row.placement().map_or(0, |(_, o)| o) } else { entries };
                        entries += row.len();
                        g.roff = row32("rows", off, row.len())?;
                        act_roff.push(g.roff);
                    }
                }
                Node::Chance(ch) => {
                    if ch.is_shared() {
                        return Err("the subtree kernel: shared river subtrees (compact storage) run on the CPU".into());
                    }
                    g.kp = CHANCE | nk << 16;
                    g.aux = (ch.weight as f32).to_bits();
                    // A reduced tree's left-out cards (`ChanceNode::mirrors`): `lc`'s low 24 bits (a chance node has
                    // no sweep layout) are 1 + the start of its list in `mir`: the count, then per card its
                    // representative's child index | suit pair << 8 | card << 16 (pair `IDENTITY_PAIR`: a dead-card
                    // river, the representative's row as it is).
                    if !ch.mirrors.is_empty() {
                        if mir.len() + 1 >= 1 << 24 {
                            return Err("too many left-out cards for the subtree kernel".into());
                        }
                        g.lc |= mir.len() as u32 + 1;
                        mir.push(ch.mirrors.len() as u32);
                        mir.extend(ch.mirrors.iter().map(|m| m.rep as u32 | (m.pair as u32) << 8 | (m.card as u32) << 16));
                    }
                }
                Node::Fold { .. } | Node::Showdown { .. } => {
                    g.aux = (coefs.len() / 2) as u32;
                    let (at, rb) = marg.terminal(v)?;
                    g.roff = at;
                    coefs.extend(terminal_coefs(game, node).map(|c| c.map(|x| (x as f64 * rb) as f32)));
                    if let Node::Showdown { table, .. } = node {
                        g.kp = SHOW;
                        let key = std::sync::Arc::as_ptr(table) as u64;
                        let l = 1 + match keys.iter().position(|&k| k == key) {
                            Some(b) => b,
                            None => {
                                keys.push(key);
                                tables.push(table);
                                keys.len() - 1
                            }
                        } as u32;
                        if l >= 1 << 24 {
                            return Err("too many showdown boards for the subtree kernel".into());
                        }
                        g.lc |= l;
                    } else {
                        g.kp = FOLD;
                    }
                }
            }
            if is_unit[v] {
                g.kp |= UNIT_ROOT;
            }
        }
        // The upper walks' trees, each with its own parents and sizes.
        let mut topt: Vec<GNode> = vec![];
        let (mut tops, mut passes) = (vec![], vec![]);
        let tiered = opts.parallel.is_some();
        let mut local = vec![u32::MAX; if single { 0 } else { nn }];
        for pass in &trees {
            passes.push((tops.len() as u32, (tops.len() + pass.len()) as u32));
            for t in pass {
                let (at, r) = (topt.len(), t[0] as usize);
                tops.push(at as u32);
                let mut leaves = 0u32;
                for &v in t {
                    let v = v as usize;
                    local[v] = topt.len() as u32;
                    let mut g = gn[v];
                    g.size = 1;
                    g.parent = if v == r { u32::MAX } else { local[order[v].1 as usize] };
                    if v != r && is_leaf[v] {
                        // A leaf of the walk (never expanded there): `aux` is its ordinal.
                        g.kp |= UNIT_ROOT;
                        g.aux = leaves;
                        leaves += 1;
                    } else if tiered && g.kp & 15 == CHANCE && g.lc & 0xFF_FFFF == 0 && kids_of[v].iter().all(|&k| is_leaf[k as usize]) {
                        g.kp |= LEAVES;
                    }
                    topt.push(g);
                }
                for i in (at + 1..topt.len()).rev() {
                    let p = topt[i].parent as usize;
                    topt[p].size += topt[i].size;
                }
                if tiered {
                    topt[at].parent = r as u32;
                }
            }
        }
        let (oh, th, loff, seg) = layouts(game, n, &tables)?;
        let ulay: Vec<u32> = units
            .iter()
            .map(|&u| {
                let (u, e) = (u as usize, u as usize + size[u as usize] as usize);
                let mut l = None;
                for g in &gn[u..e] {
                    if g.kp & 15 == SHOW {
                        let x = g.lc & 0xFF_FFFF;
                        match l {
                            None => l = Some(x),
                            Some(y) if y != x => return 0,
                            _ => {}
                        }
                    }
                }
                l.unwrap_or(0)
            })
            .collect();
        let hands: Vec<u32> = (0..2).flat_map(|p| game.t.hands[p].iter().map(|&(a, b)| a as u32 | (b as u32) << 8)).collect();
        let weights: Vec<f32> = (0..2).flat_map(|p| game.t.weights[p].iter().copied()).collect();
        Ok(Plan {
            n,
            maxh,
            depth,
            drel,
            amax,
            li,
            cut: cut_info,
            single,
            nodes: gn,
            topt,
            tops,
            passes,
            units,
            ulay,
            slots,
            coefs,
            oh,
            th,
            loff,
            seg,
            hands,
            weights,
            act_roff,
            entries,
            sc8,
            lo8,
            lt8,
            act_r8,
            fp8_len,
            sc16,
            ss16,
            fp16_len,
            perm: hand_perms(game, maxh),
            orb: if game.is_isomorphic() { orbit_table(game, maxh) } else { vec![] },
            mir,
            lk,
            mq: marg.mq,
        })
    }

    /// The game's rows packed in pre-order at `act_roff` (copies: a backend that cannot wrap the game's arenas).
    /// `sums` is empty in the last-iterate mode.
    pub fn gather_rows(&self, order: &[Flat]) -> (Vec<f32>, Vec<f32>) {
        let mut r = vec![0f32; self.entries];
        let mut s = vec![0f32; if self.li { 0 } else { self.entries }];
        let mut k = 0usize;
        for &(node, ..) in order {
            let Node::Action(a) = node else { continue };
            let off = self.act_roff[k] as usize;
            k += 1;
            // An 8-bit row's offset is in the 16-bit words (`gather_fp8`).
            if a.packed.is_some() {
                continue;
            }
            let row = if self.li && a.regrets.is_empty() { &a.strat_sum } else { &a.regrets };
            r[off..off + row.len()].copy_from_slice(row);
            if !self.li {
                s[off..off + a.strat_sum.len()].copy_from_slice(&a.strat_sum);
            }
        }
        (r, s)
    }

    /// Packed rows (as from [`gather_rows`]) back into `game` (the game this plan was built from).
    pub fn scatter_rows(&self, game: &mut Game, r: &[f32], s: &[f32]) {
        game.unpark_last_iterate();
        let mut stack: Vec<&mut Node> = vec![&mut game.root];
        let mut k = 0usize;
        while let Some(node) = stack.pop() {
            match node {
                Node::Action(a) => {
                    let off = self.act_roff[k] as usize;
                    k += 1;
                    if a.packed.is_some() {
                        // An 8-bit row (`scatter_fp8`).
                        stack.extend(a.children.iter_mut().rev());
                        continue;
                    }
                    let m = a.regrets.len();
                    a.regrets.copy_from_slice(&r[off..off + m]);
                    if !self.li {
                        let m = a.strat_sum.len();
                        a.strat_sum.copy_from_slice(&s[off..off + m]);
                    }
                    stack.extend(a.children.iter_mut().rev());
                }
                Node::Chance(c) => stack.extend(c.built_children_mut().iter_mut().rev()),
                _ => {}
            }
        }
        debug_assert_eq!(k, self.act_roff.len());
    }

    /// The compact storage's 8-bit rows copied in pre-order at their `roff` (16-bit words, a backend that cannot wrap
    /// the game's word arena; [`PlanOptions::rows8`] without `fp8_arena_offsets`): `fp8_len` words.
    pub fn gather_fp8(&self, order: &[Flat]) -> Vec<i16> {
        let mut w = vec![0i16; self.fp8_len];
        let mut k = 0usize;
        for &(node, ..) in order {
            let Node::Action(a) = node else { continue };
            let off = self.act_roff[k] as usize;
            k += 1;
            // 8-bit rows only (a 16-bit tree's rows are `gather_fp16`'s).
            if let Some(pk) = a.packed.as_deref().filter(|pk| pk.is_fp8()) {
                w[off..off + pk.regrets.len()].copy_from_slice(&pk.regrets);
            }
        }
        w
    }

    /// 8-bit rows (as from [`gather_fp8`](Plan::gather_fp8)) and their scales (`sc8`) back into `game`.
    pub fn scatter_fp8(&self, game: &mut Game, w: &[i16], sc8: &[f32]) {
        let mut stack: Vec<&mut Node> = vec![&mut game.root];
        let mut k = 0usize;
        while let Some(node) = stack.pop() {
            match node {
                Node::Action(a) => {
                    let (off, r8) = (self.act_roff[k] as usize, self.act_r8[k]);
                    k += 1;
                    if let Some(pk) = a.packed.as_deref_mut() {
                        let m = pk.regrets.len();
                        pk.regrets.copy_from_slice(&w[off..off + m]);
                        pk.regret_scale = sc8[r8 as usize];
                    }
                    stack.extend(a.children.iter_mut().rev());
                }
                Node::Chance(c) => stack.extend(c.built_children_mut().iter_mut().rev()),
                _ => {}
            }
        }
        debug_assert_eq!(k, self.act_roff.len());
    }
}

impl Plan {
    /// The 16-bit storage's rows copied in pre-order at their `roff` ([`PlanOptions::rows16`] without arena offsets):
    /// the regret words and the strategy-sum words, `fp16_len` each.
    pub fn gather_fp16(&self, order: &[Flat]) -> (Vec<i16>, Vec<u16>) {
        let (mut r, mut s) = (vec![0i16; self.fp16_len], vec![0u16; self.fp16_len]);
        let mut k = 0usize;
        for &(node, ..) in order {
            let Node::Action(a) = node else { continue };
            let off = self.act_roff[k] as usize;
            k += 1;
            if let Some(pk) = a.packed.as_deref().filter(|pk| !pk.is_fp8()) {
                r[off..off + pk.regrets.len()].copy_from_slice(&pk.regrets);
                s[off..off + pk.strat.len()].copy_from_slice(&pk.strat);
            }
        }
        (r, s)
    }

    /// 16-bit rows (as from [`gather_fp16`](Plan::gather_fp16); `None`: the game's arenas are the GPU's already) and
    /// their scales (`sc16`, `ss16`) back into `game`.
    pub fn scatter_fp16(&self, game: &mut Game, rows: Option<(&[i16], &[u16])>, sc16: &[f32], ss16: &[f32]) {
        let mut stack: Vec<&mut Node> = vec![&mut game.root];
        let mut k = 0usize;
        while let Some(node) = stack.pop() {
            match node {
                Node::Action(a) => {
                    let (off, i) = (self.act_roff[k] as usize, self.act_r8[k] as usize);
                    k += 1;
                    if let Some(pk) = a.packed.as_deref_mut().filter(|pk| !pk.is_fp8()) {
                        if let Some((r, s)) = rows {
                            let m = pk.regrets.len();
                            pk.regrets.copy_from_slice(&r[off..off + m]);
                            pk.strat.copy_from_slice(&s[off..off + m]);
                        }
                        pk.regret_scale = sc16[i];
                        pk.strat_scale = ss16[i];
                    }
                    stack.extend(a.children.iter_mut().rev());
                }
                Node::Chance(c) => stack.extend(c.built_children_mut().iter_mut().rev()),
                _ => {}
            }
        }
        debug_assert_eq!(k, self.act_roff.len());
    }
}

/// Exact bunching's tables for a backend that runs the terminals as a direct loop over the opponent's hands
/// ([`prepare_full`] with `bunching`; the CubeCL kernel, 2026-12-21). `None` for a game without bunching.
#[derive(Clone, Debug, Default)]
pub struct BunchingTables {
    /// Per terminal in the plan's pre-order (`order`'s index; u32::MAX elsewhere): its board's matrix index.
    pub term_mat: Vec<u32>,
    /// Per distinct board, two blocks: for traverser 0 the weights at `g * n0 + h` (OOP hand h, IP hand g), then for
    /// traverser 1 at `g * n1 + h` (IP hand h, OOP hand g): the matrix `rho(B + h + g)` and its transpose, so the
    /// threads of a traverser's hands read consecutive floats for each opponent hand. 0 for overlapping hands and
    /// hands touching the board (the CPU's `bunching::exact_terminal` skips those).
    pub mats: Vec<f32>,
    /// Per sweep layout (`Plan::loff`'s numbering: 0 the folds, then one per showdown table) both players' strengths
    /// (n0 then n1 words): the showdown's `ShowItem::strength` (strength + 1), 0 for a hand touching the board.
    pub strength: Vec<u32>,
}

/// [`BunchingTables`] for `game` (the plan built from `order`), or None without exact bunching (marginal weights are in
/// the plan, `Plan::mq`).
pub fn bunching_tables(game: &Game, order: &[Flat], plan: &Plan) -> Result<Option<BunchingTables>, String> {
    let Some(bun) = game.bunching().filter(|_| exact_bunching(game)) else { return Ok(None) };
    let (n0, n1) = (plan.n[0] as usize, plan.n[1] as usize);
    let root_mask = game.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
    let mut mask = vec![root_mask; order.len()];
    let mut at: std::collections::HashMap<u64, u32> = std::collections::HashMap::new();
    let mut t = BunchingTables { term_mat: vec![u32::MAX; order.len()], ..Default::default() };
    // The showdown tables by layout, as `Plan::build` numbered them (first seen in pre-order).
    let mut tables: Vec<&Showdown> = vec![];
    let mut keys: Vec<u64> = vec![];
    for (v, &(node, par, _, c, _)) in order.iter().enumerate() {
        if v > 0 {
            mask[v] = mask[par as usize] | if c != 255 { 1u64 << c } else { 0 };
        }
        if !matches!(node, Node::Fold { .. } | Node::Showdown { .. }) {
            continue;
        }
        if let Node::Showdown { table, .. } = node {
            let key = std::sync::Arc::as_ptr(table) as u64;
            if !keys.contains(&key) {
                keys.push(key);
                tables.push(table);
            }
        }
        let next = at.len() as u32;
        let m = *at.entry(mask[v]).or_insert(next);
        if m == next {
            let mut both = vec![0f32; 2 * n0 * n1];
            let mut put = |h: usize, g: usize, x: f32| {
                // OOP h, IP g: traverser 0 reads g * n0 + h, traverser 1 reads n0 * n1 + h * n1 + g.
                both[g * n0 + h] = x;
                both[n0 * n1 + h * n1 + g] = x;
            };
            match bun.at(mask[v]) {
                crate::bunching::BoardWeights::Exact { m } => {
                    for h in 0..n0 {
                        for g in 0..n1 {
                            put(h, g, m[h * n1 + g]);
                        }
                    }
                }
                crate::bunching::BoardWeights::ExactRiver { ord, m, .. } => {
                    let k1 = ord[1].len();
                    for (i, &h) in ord[0].iter().enumerate() {
                        for (j, &g) in ord[1].iter().enumerate() {
                            put(h as usize, g as usize, m[i * k1 + j]);
                        }
                    }
                }
                _ => return Err("exact bunching without its matrices".into()),
            }
            t.mats.extend(both);
        }
        t.term_mat[v] = m;
    }
    debug_assert_eq!(plan.loff.len(), (1 + tables.len()) * 4);
    t.strength = vec![0u32; (1 + tables.len()) * (n0 + n1)];
    for (l, tab) in tables.iter().enumerate() {
        for q in 0..2 {
            let base = (l + 1) * (n0 + n1) + if q == 0 { 0 } else { n0 };
            let it = &tab.items[q];
            for x in &it[1..it.len() - 1] {
                t.strength[base + x.index as usize] = x.strength;
            }
        }
    }
    Ok(Some(t))
}

/// The sweep layouts (see `Plan::oh`): 0 = folds, then one per showdown table.
#[allow(clippy::type_complexity)]
pub(crate) fn layouts(game: &Game, n: [u32; 2], tables: &[&Showdown]) -> Result<(Vec<Oh>, Vec<Th>, Vec<u32>, Vec<u16>), String> {
    let hands_of = |q: usize| &game.t.hands[q];
    let nl = 1 + tables.len();
    if nl * 2 * 54 > u32::MAX as usize {
        return Err("too many showdown boards for the subtree kernel".into());
    }
    let mut oh: Vec<Oh> = vec![];
    let mut th: Vec<Th> = vec![];
    let mut loff = vec![0u32; nl * 2 * 2];
    let mut seg = vec![0u16; nl * 2 * 54];
    // A layout's valid hands of player q (strength, index), weakest first (folds: every hand, strength 0).
    let valid_of = |l: usize, q: usize| -> Vec<(u32, usize)> {
        if l == 0 {
            (0..n[q] as usize).map(|j| (0, j)).collect()
        } else {
            let it = &tables[l - 1].items[q];
            it[1..it.len() - 1].iter().map(|x| (x.strength, x.index as usize)).collect()
        }
    };
    for l in 0..nl {
        for q in 0..2 {
            // q as the opponent: its place in the sorted row and the card segments.
            let valid = valid_of(l, q);
            let mut e = vec![Oh { ps: NONE, c0: NONE, c1: NONE, pad: 0 }; n[q] as usize];
            for (i, &(_, j)) in valid.iter().enumerate() {
                e[j].ps = i as u16;
            }
            let mut s = vec![0u16; 54];
            let mut at = 0usize;
            let mut held: Vec<Vec<usize>> = vec![vec![]; 52];
            for &(_, j) in &valid {
                let (a, b) = hands_of(q)[j];
                held[a as usize].push(j);
                held[b as usize].push(j);
            }
            for c in 0..52 {
                s[c] = at as u16;
                for (k, &j) in held[c].iter().enumerate() {
                    if hands_of(q)[j].0 as usize == c {
                        e[j].c0 = (at + k) as u16;
                    } else {
                        e[j].c1 = (at + k) as u16;
                    }
                }
                at += held[c].len() + 1;
            }
            s[52] = at as u16;
            s[53] = valid.len() as u16;
            seg[(l * 2 + q) * 54..(l * 2 + q + 1) * 54].copy_from_slice(&s);
            loff[(l * 2 + q) * 2] = oh.len() as u32;
            oh.extend(e);
            // q as the traverser against o = 1 - q: its positions in o's sorted row and card segments.
            let o = 1 - q;
            let ovalid = valid_of(l, o);
            let mut ocard: Vec<Vec<u32>> = vec![vec![]; 52];
            for &(st, j) in &ovalid {
                let (a, b) = hands_of(o)[j];
                ocard[a as usize].push(st);
                ocard[b as usize].push(st);
            }
            let mut oseg = vec![0usize; 53];
            let mut at = 0usize;
            for c in 0..52 {
                oseg[c] = at;
                at += ocard[c].len() + 1;
            }
            oseg[52] = at;
            let ostr: Vec<u32> = ovalid.iter().map(|x| x.0).collect();
            let mut mystr: Vec<Option<u32>> = vec![if l == 0 { Some(0) } else { None }; n[q] as usize];
            if l > 0 {
                for &(st, h) in &valid {
                    mystr[h] = Some(st);
                }
            }
            let mut t = vec![Th { lo: NONE, ..Default::default() }; n[q] as usize];
            for (h, x) in t.iter_mut().enumerate() {
                let (a, b) = (hands_of(q)[h].0 as usize, hands_of(q)[h].1 as usize);
                x.same = game.t.same[q][h] as i16;
                x.ena = (oseg[a + 1] - 1) as u16;
                x.enb = (oseg[b + 1] - 1) as u16;
                if l == 0 {
                    x.lo = 0;
                    continue;
                }
                let Some(sh) = mystr[h] else { continue };
                let lt = |v: &[u32]| v.partition_point(|&y| y < sh);
                let le = |v: &[u32]| v.partition_point(|&y| y <= sh);
                x.lo = lt(&ostr) as u16;
                x.hi = le(&ostr) as u16;
                x.lta = (oseg[a] + lt(&ocard[a])) as u16;
                x.lea = (oseg[a] + le(&ocard[a])) as u16;
                x.ltb = (oseg[b] + lt(&ocard[b])) as u16;
                x.leb = (oseg[b] + le(&ocard[b])) as u16;
            }
            loff[(l * 2 + q) * 2 + 1] = th.len() as u32;
            th.extend(t);
        }
    }
    Ok((oh, th, loff, seg))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cut never loses a node: every node is a top node or below exactly one unit root, and the top nodes are the
    /// ancestors of the unit roots.
    #[test]
    fn cut_partitions_the_tree() {
        // A small tree: 0 -> {1 -> {2, 3}, 4 -> {5 -> {6, 7}, 8}}.
        let kids: Vec<Vec<u32>> = vec![vec![1, 4], vec![2, 3], vec![], vec![], vec![5, 8], vec![6, 7], vec![], vec![], vec![]];
        let parent = [u32::MAX, 0, 1, 1, 0, 4, 5, 5, 4];
        let terms = vec![5, 2, 1, 1, 3, 2, 1, 1, 1];
        let size = vec![9, 3, 1, 1, 5, 3, 1, 1, 1];
        for target in [1, 2, 3, 4, 8] {
            for cap in [usize::MAX, 3] {
                let (units, top) = cut(&kids, &terms, &size, target, cap);
                for v in 0..9u32 {
                    let mut x = v;
                    let mut hits = 0;
                    loop {
                        if units.contains(&x) {
                            hits += 1;
                        }
                        if x == 0 {
                            break;
                        }
                        x = parent[x as usize];
                    }
                    assert!(top[v as usize] || hits == 1, "target {target} cap {cap}: node {v}");
                    assert!(!(top[v as usize] && hits > 0), "target {target} cap {cap}: top node {v} under a unit");
                }
                assert!(units.iter().all(|&u| size[u as usize] as usize <= cap || kids[u as usize].is_empty()));
            }
        }
    }
}
