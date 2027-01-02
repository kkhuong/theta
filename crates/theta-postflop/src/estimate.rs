//! Memory and time of a solve before it runs (`estimate`).
//!
//! Memory ([`memory`], by part, 2026-12-18): peak resident bytes = the storage's rows (exact: f32 8 bytes per regret
//! entry, regret and strategy sum; 4 without sums (`low_memory`) or in 16 bits; compact 4 per flop / turn entry and
//! 1 per river entry, no sums) + the node metadata (exact: `TreeCount::meta_bytes`, node bodies, child slots, chance
//! cards; plus a `Packed` body per 16-bit decision or compact river decision; the action lists, one per distinct menu,
//! are a few kilobytes and not counted)
//! + the showdown tables (one per river board the tree reaches: strengths, sweep order and sweep items of both
//! ranges) + `SCRATCH_PER_THREAD_HAND` x threads x hands of the larger range (the walk's rows; an eighth of it on a
//! river, which deals no cards) + the process (`BYTES_BASE`, `BYTES_CHANCE_BASE` more for a tree that deals cards,
//! `BYTES_PER_NODE` per node, and on Linux [`os_overhead`]: results/mem_xplat_2026-12-19). The last three are measured: `theta` (postflop_solve) on GTO Wizard's 40bb BTN vs BB
//! river, turn and flops in every storage, 1 to 11 threads (results/arena_storage_2026-12-18): within 2 % of the
//! peak RSS on every turn and flop (compact flop of 2.07 M nodes: 1.700 GB estimated, 1.706 GB measured), a river
//! 15 MB against 12-14. The model before (150 bytes per node for "scratch, showdown tables, hand tables", fitted on
//! one K72r flop) said 2.18 GB of the GTO Wizard-exact flop's 13.9 GB for what is about 70 MB, and too little for
//! small trees (a turn: 42 MB estimated, 168 MB measured, most of it the solve's thread pools started afresh for
//! every chunk of iterations and the scratch pools' growth, both since fixed). Before the node arena (W33) the
//! per-node terms were 320 and 370 with the metadata in them, and before the row arenas (2026-12-14) 730 and 510:
//! the per-vector allocator rounding was in them.
//!
//! Time per iteration (one thread) = `NS_PER_UNIT` x (regret entries + terminals x hands of
//! both players): 3.0 ns per unit, fitted on single-thread runs of the fast DCFR (flop tree
//! 3.0e8 units: 0.78-0.95 s; turn tree 5.8e6 units: 0.024 s, i.e. small trees run slower per
//! unit). Threads: speed-up `1 + (min(threads, 11) - 1) * 0.5 * size`, `size = units / (units
//! + 2e7)` (small trees split badly), which gives about 6x for a flop tree on 11 threads (5
//! performance + 6 efficiency cores). Iterations to a target exploitability: 80 (river), 120
//! (turn) or 240 (flop) at 0.3 % of the pot (theta-check spots), scaled by `0.3 / target`.
//! Expect +-50 % on time; the machine's load counts as much as the model.

use theta_runtime::error::Error;
use crate::cards::{all_combos, mask_of};
use crate::range::Range;
use crate::tree::{Builder, CompactLevers, TreeConfig, TreeCount};

/// Seconds per work unit, one thread (see the module comment).
pub const NS_PER_UNIT: f64 = 3.0;
/// The process before the tree (the program, its runtime, the API's state): `theta` solving a 45-node river.
pub const BYTES_BASE: u64 = 13 << 20;
/// More for a tree that deals cards (the chance and runout code and tables a river solve never touches; measured:
/// turns and flops 7-12 MB above `BYTES_BASE` at one thread).
pub const BYTES_CHANCE_BASE: u64 = 10 << 20;
/// Scratch per solving thread and per hand of the larger range (the walk's rows: strategy, reach and values of the
/// decisions on a thread's stack and a chance node's cards x hands, in size-classed pools; measured 1.8-2.2 KB per
/// thread and hand on a turn and two flops, 1 to 11 threads). A river tree (no chance node) uses an eighth.
pub const SCRATCH_PER_THREAD_HAND: u64 = 2_048;
/// Bytes per tree node not in the other parts (measured: 0-4 on flops of 0.5 and 2.1 M nodes).
pub const BYTES_PER_NODE: u64 = 2;

/// Linux's peak RSS above the model (results/mem_xplat_2026-12-19, GitHub's ubuntu-24.04 x86_64 and arm64 runners,
/// glibc 2.39; the model is calibrated on macOS, where Windows and Intel macOS also come in under it): the process
/// starts about 16 MB larger (`RssFile` 15-17.5 MB, the program's code and read-only data the kernel maps around
/// each fault, against 6-8 MB of the whole process on macOS) and, on a tree that deals cards, the anonymous memory
/// grows by about 5 MB more per solving thread than on macOS (glibc's malloc keeps freed scratch blocks: one-thread
/// runs 5-7 MB above the model, four threads 17-24 MB; `MALLOC_ARENA_MAX=1` changed it by under 4 MB, so it is not the
/// per-thread arenas). Measured peak - model on Linux: river 17-21 MB at 1 and 4 threads, turn 10-15 MB at one
/// thread and 24-33 MB at four, flop_small 22-24 and 34-39, flop_light 24-31 (four).
pub const LINUX_BYTES_BASE: u64 = 21 << 20;
/// Per solving thread on a tree that deals cards, Linux only ([`LINUX_BYTES_BASE`]).
pub const LINUX_BYTES_PER_THREAD: u64 = 5 << 20;

/// The operating system a memory estimate is for ([`os_overhead`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// macOS (arm64, x86_64), Windows, FreeBSD and the rest: the model as calibrated (results/arena_storage_2026-12-18
    /// on an M3 Pro; GitHub's macos-15, macos-15-intel and windows-2025 runners peak 1-14 MB under it).
    Model,
    /// Linux: the model + [`LINUX_BYTES_BASE`] + [`LINUX_BYTES_PER_THREAD`] per thread on trees that deal cards.
    Linux,
}

impl Platform {
    /// This build's OS, unless `THETA_MEMORY_OVERHEAD=none` (the tests and goldens set it, so recorded estimates are
    /// the same on every OS; `.cargo/config.toml`).
    pub fn current() -> Platform {
        if theta_runtime::environment::MEMORY_OVERHEAD.get().is_some() {
            return Platform::Model;
        }
        if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Model
        }
    }
}

/// Bytes the platform's process and allocator add to the model's peak (part of [`Memory::base`]).
pub fn os_overhead(platform: Platform, threads: usize, deals: bool) -> u64 {
    match platform {
        Platform::Model => 0,
        Platform::Linux => LINUX_BYTES_BASE + if deals { threads.max(1) as u64 * LINUX_BYTES_PER_THREAD } else { 0 },
    }
}

/// Where a solve's strategy storage keeps its numbers ([`memory`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    /// f32 regrets and strategy sums (DCFR's average strategy).
    F32,
    /// f32 regrets only: the last iterate (`low_memory`, `tree::build_without_sums`).
    F32NoSums,
    /// i16 regrets and u16 strategy sums with a scale per decision (`tree::build_16bit`).
    Sixteen,
    /// f32 regrets before the river, 8-bit ones on it, no sums (`tree::build_compact`), with these memory levers
    /// (`tree::CompactLevers`: river rows without blocked hands, shared river subtrees).
    Compact(CompactLevers),
    /// `Compact` without the levers, plus strategy sums (`Game::enable_compact_sums`, storage `compact_avg`): f32 before the
    /// river, u16 and a two-word scale per decision on it.
    CompactSums,
}

/// A solve's peak resident memory by part ([`memory`]), bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// The regret (and strategy-sum) rows: the tree's row arenas.
    pub rows: u64,
    /// Node metadata (`TreeCount::meta_bytes`: bodies, child slots, chance cards) and the
    /// 16-bit or 8-bit bodies of packed decisions.
    pub metadata: u64,
    /// Showdown tables, one per river board the tree reaches (strengths, sweep order, sweep items of both ranges).
    pub tables: u64,
    /// The solving threads' scratch.
    pub scratch: u64,
    /// The process before the tree, the per-node remainder (`BYTES_PER_NODE`) and the platform's overhead
    /// ([`os_overhead`]: Linux only).
    pub base: u64,
}

impl Memory {
    pub fn total(&self) -> u64 {
        self.rows + self.metadata + self.tables + self.scratch + self.base
    }
}

/// The peak resident memory of solving a tree with counts `c` (board of `board_len` cards, `hands` per player) on
/// `threads` threads in `storage` (module comment: how each part is counted and how it was checked), on this OS
/// ([`Platform::current`]).
pub fn memory(c: &TreeCount, hands: [usize; 2], board_len: usize, threads: usize, storage: Storage) -> Memory {
    memory_on(Platform::current(), c, hands, board_len, threads, storage)
}

/// [`memory`] for a given platform.
pub fn memory_on(platform: Platform, c: &TreeCount, hands: [usize; 2], board_len: usize, threads: usize, storage: Storage) -> Memory {
    let packed = std::mem::size_of::<crate::tree::Packed>() as u64;
    let decisions: u64 = c.action.iter().sum();
    let river = c.street_entries[2];
    let (rows, bodies) = match storage {
        Storage::F32 => (8 * c.entries, 0),
        Storage::F32NoSums => (4 * c.entries, 0),
        Storage::Sixteen => (4 * c.entries, decisions * packed),
        // Two 8-bit codes per 16-bit word, a row's odd last code alone, without the hands each river board blocks
        // (`TreeCount::river_words`: `tree::Builder::build`'s fp8 arena).
        Storage::Compact(l) => (4 * (c.entries - river) + 2 * c.compact_parts(hands, l).0, 0),
        Storage::CompactSums => (8 * (c.entries - river) + 2 * c.compact_parts(hands, CompactLevers::OFF).0 + 2 * river + 4 * c.action[2], 0),
    };
    let deals = board_len < 5;
    Memory {
        rows,
        // A compact build shares each river deal's subtrees (`crate::rivers`): its own layout's count.
        metadata: match storage {
            Storage::Compact(l) => c.compact_parts(hands, l).1,
            Storage::CompactSums => c.compact_parts(hands, CompactLevers::OFF).1,
            _ => c.meta_bytes + bodies,
        },
        tables: if c.showdown > 0 { river_boards(board_len) * showdown_bytes(hands) } else { 0 },
        scratch: scratch(hands, board_len, threads),
        base: BYTES_BASE + if deals { BYTES_CHANCE_BASE } else { 0 } + BYTES_PER_NODE * c.nodes() + os_overhead(platform, threads, deals),
    }
}

/// The threads a tree's size class is counted with ([`size_bytes`]): the M3 Pro's, whose tuning files keep their classes so.
const SIZE_THREADS: usize = 11;

/// The bytes that name a tree's size class (`theta_runtime::device::size_bucket`) from its `bytes` in the estimate of a solve on `threads` threads: the
/// same on every system and for any number of threads. The estimate itself is what the process takes: each thread's rows, and on Linux 5 MB a thread and
/// 21 MB more, which made `theta tune`'s small turns medium there, and a solve on other threads than the ones timed another class.
pub fn size_bytes(bytes: u64, hands: [usize; 2], board_len: usize, threads: usize) -> u64 {
    size_bytes_on(Platform::current(), bytes, hands, board_len, threads)
}

fn size_bytes_on(platform: Platform, bytes: u64, hands: [usize; 2], board_len: usize, threads: usize) -> u64 {
    let around = |platform, threads| scratch(hands, board_len, threads) + os_overhead(platform, threads, board_len < 5);
    (bytes + around(Platform::Model, SIZE_THREADS)).saturating_sub(around(platform, threads))
}

/// The solving threads' rows.
fn scratch(hands: [usize; 2], board_len: usize, threads: usize) -> u64 {
    let per_thread = if board_len < 5 { SCRATCH_PER_THREAD_HAND } else { SCRATCH_PER_THREAD_HAND / 8 };
    threads.max(1) as u64 * per_thread * hands[0].max(hands[1]) as u64
}

/// River boards a tree on a board of `board_len` cards can reach (every turn and river card: an upper bound for an
/// isomorphic tree, which builds fewer).
fn river_boards(board_len: usize) -> u64 {
    match board_len {
        3 => 49 * 48 / 2,
        4 => 48,
        _ => 1,
    }
}

/// One river board's showdown table (`tree::Showdown`): per player a strength and an order entry per hand (u32) and a
/// sweep item per hand plus two sentinels (8 bytes), with the vectors' and the shared pointer's headers.
fn showdown_bytes(hands: [usize; 2]) -> u64 {
    let n = (hands[0] + hands[1]) as u64;
    4 * n + 4 * n + 8 * (n + 4) + 6 * 24 + 16
}

#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub count: TreeCount,
    /// Hands of OOP and IP that miss the board.
    pub hands: [usize; 2],
    /// Peak resident bytes with f32 storage (`Game::new`) and 16-bit storage
    /// (`BuildOptions::compressed`).
    pub bytes_uncompressed: u64,
    pub bytes_compressed: u64,
    /// The same for the suit-isomorphic build (`Game::with_options`, `BuildOptions::default()`;
    /// equal to the full tree on a rainbow board or with asymmetric ranges): its tree counts,
    /// peak bytes and time per iteration.
    pub count_isomorphic: TreeCount,
    /// `count_isomorphic` without the dead-card river merge (the compact storage's tree; the bound a later unmerge
    /// (bunching, a river nodelock) grows back to).
    pub count_isomorphic_unmerged: TreeCount,
    pub bytes_isomorphic: u64,
    pub bytes_isomorphic_compressed: u64,
    /// Peak bytes in the compact storage (`tree::build_compact`: 4 bytes per flop / turn entry, 1 per river entry, no
    /// sums) without its memory levers (`CompactLevers::OFF`, the fastest), full and isomorphic tree.
    pub bytes_compact: u64,
    pub bytes_isomorphic_compact: u64,
    /// The compact storage's peak bytes under each set of levers (`CompactLevers::ALL`, in that order: off, share,
    /// trim, on), full and isomorphic tree: `[0]` is `bytes_compact` / `bytes_isomorphic_compact`.
    pub bytes_compact_levers: [u64; 4],
    pub bytes_isomorphic_compact_levers: [u64; 4],
    /// Peak bytes with f32 regrets and no strategy sums (`low_memory`), full and isomorphic tree.
    pub bytes_low_memory: u64,
    pub bytes_isomorphic_low_memory: u64,
    pub seconds_per_iteration_isomorphic: f64,
    pub threads: usize,
    pub seconds_per_iteration: f64,
    pub iterations: u32,
    pub seconds: f64,
    /// Physical memory of this machine, when known, and whether each storage fits in 80 % of it.
    pub ram_bytes: Option<u64>,
    pub fits_uncompressed: Option<bool>,
    pub fits_compressed: Option<bool>,
}

/// Estimate a solve of `cfg` with `ranges` on `threads` threads (0 = all cores) down to
/// `target_pct` exploitability (% of the pot).
///
/// The suit-isomorphic figures count the tree `Game::with_options` builds: with the dead-card rivers merged
/// (`Builder::dead_rivers`, on unless `THETA_DEAD_RIVERS=0`: [`crate::dead_rivers::on_cpu`]), counted exactly
/// as the build walks it (a test checks the count against the built tree). Compact figures stay on the unmerged
/// tree (the compact storage does not merge). Never an underestimate of what a build holds; a feature that unmerges
/// afterwards (the bunching effect, a nodelock on a river, locks on every decision) grows the tree back: use
/// [`estimate_with`] with `dead = false` for those.
pub fn estimate(cfg: &TreeConfig, ranges: [&Range; 2], threads: usize, target_pct: f64) -> Result<Estimate, Error> {
    estimate_with(cfg, ranges, threads, target_pct, crate::dead_rivers::on_cpu())
}

/// [`estimate`] for an isomorphic build with the dead-card rivers merged (`dead`) or not.
pub fn estimate_with(
    cfg: &TreeConfig,
    ranges: [&Range; 2],
    threads: usize,
    target_pct: f64,
    dead: bool,
) -> Result<Estimate, Error> {
    if !(3..=5).contains(&cfg.board.len()) {
        return Err("board must have 3 to 5 cards".into());
    }
    cfg.runout.check(cfg.board.len())?;
    crate::tree::check_amounts(cfg)?;
    let board = mask_of(&cfg.board);
    let all = all_combos();
    let mut hands: [Vec<(u8, u8)>; 2] = [vec![], vec![]];
    let mut weights: [Vec<f32>; 2] = [vec![], vec![]];
    for p in 0..2 {
        for (i, &(a, b)) in all.iter().enumerate() {
            if ranges[p].0[i] > 0.0 && board & (1u64 << a | 1u64 << b) == 0 {
                hands[p].push((a, b));
                weights[p].push(ranges[p].0[i]);
            }
        }
        if hands[p].is_empty() {
            return Err(crate::deals::no_hand(&["OOP", "IP"], p, &ranges[p].0).into());
        }
    }
    let count = Builder::new(cfg, &hands).count();
    let sym = crate::solver::symmetric_pairs(&hands, &weights);
    // The unmerged suit-isomorphic count: the compact storage's figures and the upper bound.
    let count_isomorphic_unmerged = if cfg.board.len() < 5 {
        Builder::new(cfg, &hands).isomorphic(Some(sym)).count()
    } else {
        count
    };
    // The tree the isomorphic build holds: dead-card rivers merged (an isomorphic build merges even when no suit pair
    // is symmetric, `Game::build`), when that is on and there is a river to deal.
    let count_isomorphic = if dead && cfg.board.len() < 5 {
        let merged = Builder::new(cfg, &hands)
            .isomorphic(Some(sym))
            .dead_rivers(true)
            .count();
        // Never above the unmerged tree (the merge only removes subtrees).
        if merged.entries <= count_isomorphic_unmerged.entries {
            merged
        } else {
            count_isomorphic_unmerged
        }
    } else {
        count_isomorphic_unmerged
    };
    let n = [hands[0].len(), hands[1].len()];
    let threads = if threads == 0 { rayon::current_num_threads() } else { threads };
    let per_iteration = |c: &TreeCount| {
        let units = c.entries as f64 + (c.fold + c.showdown) as f64 * (n[0] + n[1]) as f64;
        let size = units / (units + 2e7);
        let speedup = 1.0 + (threads.min(11).max(1) - 1) as f64 * 0.5 * size;
        units * NS_PER_UNIT * 1e-9 / speedup
    };
    let seconds_per_iteration = per_iteration(&count);
    let base = match cfg.board.len() {
        3 => 240.0,
        4 => 120.0,
        _ => 80.0,
    };
    let iterations = (base * 0.3 / target_pct.max(1e-3)).ceil() as u32;
    let bytes = |c: &TreeCount, storage| memory(c, n, cfg.board.len(), threads, storage).total();
    let bytes_uncompressed = bytes(&count, Storage::F32);
    let bytes_compressed = bytes(&count, Storage::Sixteen);
    let bytes_isomorphic = bytes(&count_isomorphic, Storage::F32);
    let bytes_isomorphic_compressed = bytes(&count_isomorphic, Storage::Sixteen);
    let bytes_compact_levers = CompactLevers::ALL.map(|l| bytes(&count, Storage::Compact(l)));
    let bytes_isomorphic_compact_levers = CompactLevers::ALL.map(|l| bytes(&count_isomorphic_unmerged, Storage::Compact(l)));
    let (bytes_compact, bytes_isomorphic_compact) = (bytes_compact_levers[0], bytes_isomorphic_compact_levers[0]);
    let bytes_low_memory = bytes(&count, Storage::F32NoSums);
    let bytes_isomorphic_low_memory = bytes(&count_isomorphic, Storage::F32NoSums);
    let ram_bytes = physical_memory();
    let fits = |b: u64| ram_bytes.map(|r| (b as f64) < 0.8 * r as f64);
    Ok(Estimate {
        count,
        hands: n,
        bytes_uncompressed,
        bytes_compressed,
        count_isomorphic,
        count_isomorphic_unmerged,
        bytes_isomorphic,
        bytes_isomorphic_compressed,
        bytes_compact,
        bytes_isomorphic_compact,
        bytes_compact_levers,
        bytes_isomorphic_compact_levers,
        bytes_low_memory,
        bytes_isomorphic_low_memory,
        seconds_per_iteration_isomorphic: per_iteration(&count_isomorphic),
        threads,
        seconds_per_iteration,
        iterations,
        seconds: seconds_per_iteration * iterations as f64,
        ram_bytes,
        fits_uncompressed: fits(bytes_uncompressed),
        fits_compressed: fits(bytes_compressed),
    })
}


/// Bytes the GPU (`gpu::GpuSolver`, feature `gpu`) holds beyond the game's own storage for the full tree `c` with
/// `hands` per player: the current strategy (4 per entry), a value row per node (4 per hand of the larger range), a
/// reach row of both ranges per decision, chance node and showdown (an upper bound: only showdowns below a chance
/// node, the all-in runouts, get one), the node tables (64 per node) and the prefix-sum terminal kernel's sweep layouts
/// (`term_ps`: per layout, the folds' and one per showdown board, 28 bytes per hand of each player and 432 of card
/// segments; the showdown boards are at most the river boards a `board_cards`-card root deals to, and at most the
/// showdowns). The regrets (and strategy sums) are the game's own arenas, shared with the GPU, so they are counted by
/// the storage's own estimate. Checked against `GpuSolver::bytes` (`gpu::tests::gpu_working_bytes_bound_the_solver`).
pub fn gpu_working_bytes(c: &TreeCount, hands: [usize; 2], board_cards: usize) -> u64 {
    let maxh = hands[0].max(hands[1]) as u64;
    let rows = c.action.iter().sum::<u64>() + c.chance + c.showdown;
    let rivers: u64 = match board_cards {
        5 => 1,
        4 => 48,
        _ => 49 * 48 / 2,
    };
    let layouts = 1 + c.showdown.min(rivers);
    4 * c.entries + 4 * maxh * c.nodes() + 4 * (hands[0] + hands[1]) as u64 * rows + 64 * c.nodes() + layouts * (28 * (hands[0] + hands[1]) as u64 + 432 + 16)
}

/// Bytes that locking every decision of one player adds to the f32 tree `c` (`Game::lock_decisions`), an upper bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecisionLockBytes {
    /// In the game: each locked decision's rows (4 per entry), its mask (1 per hand) and the allocations around them.
    pub game: u64,
    /// One copy of the GPU's lock list (`subtree_plan::lock_entry`: a flag per hand and the rows, 4 each).
    pub gpu_list: u64,
}

/// [`DecisionLockBytes`] of `player` (0 OOP, 1 IP). The river's decisions are counted for that player exactly
/// (`TreeCount::river_acts`); before the river, where the count does not split the players, every decision is taken as
/// his. A decision has two actions or more, so its hands are at most half its entries.
pub fn decision_lock_bytes(c: &TreeCount, hands: [usize; 2], player: usize) -> DecisionLockBytes {
    let entries = c.street_entries[0] + c.street_entries[1] + c.river_acts[player] * hands[player] as u64;
    let decisions: u64 = c.action.iter().sum();
    // The node's extra (`tree::NodeExtra`) and three heap blocks (it, the rows, the mask), 32 bytes of slack each; while the
    // walk runs, the decision's path and the caller's note in lists that grow by doubling: about 320 bytes for each of the
    // player's decisions, half of them all. On narrow ranges this is a tenth of a compact report's memory.
    let around = (std::mem::size_of::<crate::tree::NodeExtra>() + 3 * 32 + 160) as u64;
    DecisionLockBytes { game: 4 * entries + entries.div_ceil(2) + around * decisions, gpu_list: 4 * (entries + entries.div_ceil(2)) }
}

/// Bytes a partly trusted read of `villain` adds (`Game::set_trust`): the free villain's own f32 regrets and sums beside the
/// game's (8 per entry of his) and his place at every decision. An upper bound, as [`decision_lock_bytes`].
pub fn trusted_read_bytes(c: &TreeCount, hands: [usize; 2], villain: usize) -> u64 {
    let entries = c.street_entries[0] + c.street_entries[1] + c.river_acts[villain] * hands[villain] as u64;
    8 * entries + crate::solver::rnr::DECISION_BYTES * c.action.iter().sum::<u64>()
}

/// Physical memory in bytes, or `None` where the OS does not say: `theta_runtime::sysinfo::total_memory` (Linux
/// `MemTotal` capped by the container's cgroup limit, macOS `hw.memsize`, FreeBSD `hw.physmem`, Windows
/// `GlobalMemoryStatusEx`). Until 2026-12-18 this had its own copy: Linux without the cgroup limit, macOS through a
/// `sysctl` subprocess, `None` on Windows and FreeBSD (so `fits` was unknown there).
pub fn physical_memory() -> Option<u64> {
    theta_runtime::sysinfo::total_memory()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::tree::{Node, StreetSizes};

    /// `decision_lock_bytes` bounds what locks on every decision of a player really hold, and by less than 1.5x on a
    /// flop (its river decisions, nearly all of the tree, are counted exactly).
    #[test]
    fn decision_lock_bytes_bound_the_locks() {
        fn held(n: &Node, hands: [usize; 2]) -> (u64, u64) {
            let add = |a: (u64, u64), b: (u64, u64)| (a.0 + b.0, a.1 + b.1);
            match n {
                Node::Action(a) => {
                    let own = a.strategy_lock().map_or((0, 0), |l| {
                        // `subtree_plan::lock_entry` (GPU builds only): a flag per hand, then the rows.
                        let list = hands[a.player] + l.strategy.len();
                        #[cfg(any(feature = "gpu", feature = "gpu-cubecl"))]
                        assert_eq!(crate::subtree_plan::lock_entry(a, hands[a.player]).unwrap().len(), list);
                        ((4 * l.strategy.len() + l.mask.len() + std::mem::size_of::<crate::tree::NodeExtra>()) as u64, 4 * list as u64)
                    });
                    a.children.iter().fold(own, |s, c| add(s, held(c, hands)))
                }
                Node::Chance(c) => c.children().iter().fold((0, 0), |s, c| add(s, held(c, hands))),
                _ => (0, 0),
            }
        }
        for board in ["Kh7d2c", "Kh7d2c5s"] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
            cfg.sizes.iter_mut().flatten().for_each(|s| *s = StreetSizes { bet: vec![75.0], raise: vec![100.0], ..Default::default() });
            // Uneven ranges: each player's own hands count.
            let (o, i) = (Range::parse("AA,KK,AK,QJs").unwrap(), Range::parse("TT+,AQ+,KQ,JTs,T9s").unwrap());
            let est = estimate(&cfg, [&o, &i], 1, 1.0).unwrap();
            for player in 0..2 {
                let mut g = crate::Game::new(cfg.clone(), [&o, &i]).unwrap();
                let locks = g.lock_decisions(player, &|_| false, &|d| (Some(d.strategy.to_vec()), ())).unwrap();
                assert!(!locks.locked.is_empty());
                let (game, list) = held(&g.root, est.hands);
                let b = decision_lock_bytes(&est.count, est.hands, player);
                assert!(b.game >= game && b.gpu_list >= list, "{board} {player}: {b:?} for {game} and {list}");
                if board.len() == 6 {
                    assert!(2 * b.gpu_list <= 3 * list, "{board} {player}: {b:?} for {list}");
                }
            }
        }
    }

    /// The built tree's counts, its node metadata as laid out in the node arena (so the count's
    /// `meta_bytes`, which sizes the arena, is checked exact too; the shared action lists are outside it).
    fn walk(n: &Node, c: &mut TreeCount) {
        use crate::tree::{ActionNode, ChanceNode, Mirror};
        use std::mem::size_of;
        match n {
            Node::Action(a) => {
                c.action[a.board.len() - 3] += 1;
                c.entries += a.regrets.len() as u64;
                c.street_entries[a.board.len() - 3] += a.regrets.len() as u64;
                if a.board.len() == 5 {
                    c.river_acts[a.player] += a.actions.len() as u64;
                    c.river_odd[a.player] += (a.actions.len() % 2) as u64;
                }
                c.meta_bytes += (size_of::<ActionNode>() + a.children.len() * size_of::<Node>()) as u64;
                a.children.iter().for_each(|x| walk(x, c));
            }
            Node::Chance(ch) => {
                c.chance += 1;
                c.meta_bytes += (size_of::<ChanceNode>() + ch.cards.len().next_multiple_of(8) + ch.mirrors.len() * size_of::<Mirror>() + ch.children().len() * size_of::<Node>()) as u64;
                ch.children().iter().for_each(|x| walk(x, c));
            }
            Node::Fold { .. } => c.fold += 1,
            Node::Showdown { .. } => c.showdown += 1,
        }
    }

    /// The river entries and words a compact build of `cfg` keeps (its 8-bit bodies' stored codes and words).
    fn compact_river(cfg: &TreeConfig, r: &Range, levers: CompactLevers) -> (u64, u64) {
        fn go(n: &Node, kept: &mut u64, words: &mut u64) {
            match n {
                Node::Action(a) => {
                    if let Some(pk) = a.packed.as_deref() {
                        *kept += pk.stored() as u64;
                        *words += pk.regrets.len() as u64;
                    }
                    a.children.iter().for_each(|x| go(x, kept, words));
                }
                // Shared river subtrees as instances (their rows are the instance's).
                Node::Chance(ch) if ch.is_shared() => ch.children_iter().for_each(|(_, x)| x.with(|x| go(x, kept, words))),
                Node::Chance(ch) => ch.children().iter().for_each(|x| go(x, kept, words)),
                _ => {}
            }
        }
        let g = crate::tree::build_compact_with(levers, || crate::Game::new(cfg.clone(), [r, r]).unwrap());
        let (mut kept, mut words) = (0, 0);
        go(&g.root, &mut kept, &mut words);
        (kept, words)
    }

    /// The compact storage's river rows leave out the hands each river board blocks: the count's `river_kept` and
    /// `river_words` are the built rows', on flop, turn and river roots.
    /// A tree's size class goes by the tree: whatever the system and the threads, the size is the same, and on the M3 Pro it is the estimate itself.
    #[test]
    fn a_size_class_is_the_trees_own() {
        for board in ["Kh7d2c5s9h", "Kh7d2c5s", "Kh7d2c"] {
            let cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 1, ..Default::default() };
            let r = Range::parse("22+,A2s+,KTs+,QJs,AJo+").unwrap();
            let est = estimate(&cfg, [&r, &r], 1, 1.0).unwrap();
            let bytes = |platform, threads| memory_on(platform, &est.count, est.hands, cfg.board.len(), threads, Storage::F32).total();
            for platform in [Platform::Model, Platform::Linux] {
                for threads in [1, 4, 11, 64] {
                    let size = size_bytes_on(platform, bytes(platform, threads), est.hands, cfg.board.len(), threads);
                    assert_eq!(size, bytes(Platform::Model, 11), "{board}, {platform:?}, {threads} threads");
                }
            }
        }
    }

    /// The Linux overhead (results/mem_xplat_2026-12-19): only in `base`, a fixed part plus a part per thread on a
    /// tree that deals cards, and nothing elsewhere; with it every Linux run of that study is under its estimate.
    #[test]
    fn linux_overhead_is_calibrated() {
        assert_eq!(os_overhead(Platform::Model, 11, true), 0);
        assert_eq!(os_overhead(Platform::Linux, 4, false), 21 << 20);
        assert_eq!(os_overhead(Platform::Linux, 4, true), (21 + 20) << 20);
        assert_eq!(os_overhead(Platform::Linux, 0, true), (21 + 5) << 20);
        let c = TreeCount { action: [10, 10, 10], chance: 2, showdown: 5, entries: 1_000, street_entries: [200, 300, 500], ..Default::default() };
        let (m, l) = (memory_on(Platform::Model, &c, [1000, 1000], 4, 4, Storage::F32), memory_on(Platform::Linux, &c, [1000, 1000], 4, 4, Storage::F32));
        assert_eq!(l.total() - m.total(), (21 + 20) << 20);
        assert_eq!(Memory { base: m.base, ..l }, m, "only the base moves");
        // The study's worst runs (peak - model, MB): river 20.5 (one thread), turn 33.0 and flop_small 38.9 (four
        // threads), flop_small 23.9 (one thread). The overhead covers each.
        for (deals, threads, worst) in [(false, 1, 20.5), (false, 4, 20.0), (true, 4, 38.9), (true, 1, 23.9)] {
            assert!(os_overhead(Platform::Linux, threads, deals) as f64 / (1 << 20) as f64 >= worst / 1.048576);
        }
        // Tests and goldens pin the model (.cargo/config.toml), so recorded estimates match on every OS.
        if theta_runtime::environment::MEMORY_OVERHEAD.get().is_some() {
            assert_eq!(Platform::current(), Platform::Model);
        }
    }

    #[test]
    fn compact_river_count_matches_the_built_tree() {
        for board in ["Kh 7d 2c", "Kh 7d 2c 5s", "Kh 7d 2c 5s 9h"] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 300.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st] = StreetSizes { bet: vec![50.0], raise: vec![], reraise: vec![], donk: None, allin: true };
                }
            }
            let r = Range::parse("22+,AK,AQ,KQ,JT,98s,T9o").unwrap();
            let e = estimate(&cfg, [&r, &r], 4, 0.3).unwrap();
            let (kept, words) = compact_river(&cfg, &r, CompactLevers::ON);
            assert_eq!((e.count.river_kept, e.count.river_words), (kept, words), "{board}");
            let full = e.count.street_entries[2];
            // Without the trim lever every hand is kept: the full rows' words.
            let off = compact_river(&cfg, &r, CompactLevers::OFF);
            assert_eq!(off, (full, e.count.river_words_full(e.hands)), "{board}: levers off");
            println!("{board}: river entries {full}, kept {kept} ({:.2} %)", 100.0 * kept as f64 / full as f64);
            if board.len() > 11 {
                assert_eq!(kept, full, "a river root blocks no hand");
            } else {
                assert!(kept < full);
            }
        }
    }

    #[test]
    fn count_matches_the_built_tree() {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 3, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![50.0, 100.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = Range::parse("22+,AK,AQ,KQ,JT,98s").unwrap();
        let e = estimate(&cfg, [&r, &r], 4, 0.3).unwrap();
        let g = crate::Game::new(cfg.clone(), [&r, &r]).unwrap();
        let mut c = TreeCount::default();
        walk(&g.root, &mut c);
        (c.river_kept, c.river_words) = compact_river(&cfg, &r, CompactLevers::ON);
        // The compact layout's metadata: `Builder::build` checks it against the built arena (compact_river builds one).
        c.meta_compact = e.count.meta_compact;
        // The GPU cut's pieces: `gpu_need`'s tests hold them to the plans.
        (c.slots, c.deals) = (e.count.slots, e.count.deals);
        assert_eq!(e.count, c);
        assert!(e.bytes_compressed < e.bytes_uncompressed && e.seconds > 0.0 && e.iterations == 120);
    }

    /// A compressed (16-bit) build puts each decision's `Packed` body in the node arena right after
    /// the decision's own body: the count's `meta_bytes` covers it and the metadata is one chunk.
    #[test]
    #[cfg_attr(feature = "checked-kernels", ignore = "checks the node arena's one chunk; checked-kernels has no arena")]
    fn compressed_count_matches_the_built_tree() {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 3, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![50.0, 100.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = Range::parse("22+,AK,AQ,KQ,JT,98s").unwrap();
        let g = crate::Game::new_compressed(cfg.clone(), [&r, &r]).unwrap();
        let count = Builder::new(&cfg, &g.t.hands).compressed(true).count();
        let mut c = TreeCount::default();
        walk(&g.root, &mut c);
        (c.river_kept, c.river_words) = compact_river(&cfg, &r, CompactLevers::ON);
        c.meta_compact = count.meta_compact;
        // The GPU cut's pieces: `gpu_need`'s tests hold them to the plans.
        (c.slots, c.deals) = (count.slots, count.deals);
        let mut packed = 0u64;
        fn bodies(n: &Node, packed: &mut u64, entries: &mut u64, street: &mut [u64; 3], chunk: usize) {
            match n {
                Node::Action(a) => {
                    let pk = a.packed.as_ref().expect("a compressed build");
                    assert_eq!(pk.placement().map(|p| p.0), Some(chunk), "the body is in the tree's one chunk");
                    *packed += std::mem::size_of::<crate::tree::Packed>() as u64;
                    *entries += pk.regrets.len() as u64;
                    street[a.board.len() - 3] += pk.regrets.len() as u64;
                    a.children.iter().for_each(|x| bodies(x, packed, entries, street, chunk));
                }
                Node::Chance(ch) => ch.children().iter().for_each(|x| bodies(x, packed, entries, street, chunk)),
                _ => {}
            }
        }
        let Node::Action(root) = &g.root else { panic!("root") };
        let chunk = root.packed.as_ref().unwrap().placement().unwrap().0;
        // A packed decision's regrets are its 16-bit row (`regrets` is empty).
        let mut entries = 0u64;
        let mut street = [0u64; 3];
        bodies(&g.root, &mut packed, &mut entries, &mut street, chunk);
        c.meta_bytes += packed;
        c.entries += entries;
        for (s, x) in c.street_entries.iter_mut().zip(street) {
            *s += x;
        }
        assert_eq!(count, c);
    }

    /// The memory model's exact parts against a built tree in each storage: the rows the arenas hand out (an 8-bit
    /// river row is its 16-bit words) and the node metadata with the packed bodies.
    #[test]
    fn memory_rows_and_metadata_match_the_built_tree() {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 100.0, eff_stack: 300.0, cap: 3, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = StreetSizes { bet: vec![50.0, 100.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
            }
        }
        let r = Range::parse("22+,AK,AQ,KQ,JT,98s").unwrap();
        fn rows(n: &Node, bytes: &mut u64, bodies: &mut u64) {
            match n {
                Node::Action(a) => {
                    *bytes += 4 * (a.regrets.len() + a.strat_sum.len()) as u64;
                    if let Some(pk) = a.packed.as_deref() {
                        *bytes += 2 * (pk.regrets.len() + pk.strat.len()) as u64;
                        *bodies += std::mem::size_of::<crate::tree::Packed>() as u64;
                    }
                    a.children.iter().for_each(|x| rows(x, bytes, bodies));
                }
                // Shared river subtrees (compact) as instances: their rows (the bodies are not the tree's).
                Node::Chance(ch) if ch.is_shared() => ch.children_iter().for_each(|(_, x)| x.with(|x| rows(x, bytes, &mut 0))),
                Node::Chance(ch) => ch.children().iter().for_each(|x| rows(x, bytes, bodies)),
                _ => {}
            }
        }
        let mut builds: Vec<Storage> = vec![Storage::F32, Storage::F32NoSums, Storage::Sixteen, Storage::CompactSums];
        builds.extend(CompactLevers::ALL.map(Storage::Compact));
        for storage in builds {
            let g = match storage {
                Storage::F32 => crate::Game::new(cfg.clone(), [&r, &r]).unwrap(),
                Storage::F32NoSums => crate::tree::build_without_sums(|| crate::Game::new(cfg.clone(), [&r, &r]).unwrap()),
                Storage::Sixteen => crate::Game::new_compressed(cfg.clone(), [&r, &r]).unwrap(),
                Storage::Compact(l) => crate::tree::build_compact_with(l, || crate::Game::new(cfg.clone(), [&r, &r]).unwrap()),
                Storage::CompactSums => {
                    let mut g = crate::tree::build_compact_with(CompactLevers::OFF, || crate::Game::new(cfg.clone(), [&r, &r]).unwrap());
                    g.enable_compact_sums().unwrap();
                    g
                }
            };
            if let Storage::Compact(l) = storage {
                assert_eq!(g.compact_levers(), l, "the built tree's levers");
            }
            let count = Builder::new(&cfg, &g.t.hands).count();
            let m = memory(&count, [g.t.hands[0].len(), g.t.hands[1].len()], 4, 4, storage);
            let (mut bytes, mut bodies) = (0, 0);
            rows(&g.root, &mut bytes, &mut bodies);
            if let Storage::Compact(l) = storage {
                // The compact layout's metadata under its levers, which `Builder::build` checks against its arena.
                assert_eq!(m.metadata, Builder::new(&cfg, &g.t.hands).compact(true).levers(l).count().meta_bytes, "{storage:?}");
                if l.share {
                    assert_eq!(m.metadata, count.meta_compact);
                    assert!(count.meta_compact < count.meta_bytes, "shared rivers take less metadata");
                } else {
                    assert_eq!(m.metadata, count.meta_bytes + bodies, "{storage:?}");
                }
            } else {
                assert_eq!(m.metadata, count.meta_bytes + bodies, "{storage:?}");
            }
            assert_eq!(m.rows, bytes, "{storage:?}");
            assert!(m.tables > 0 && m.scratch == 4 * SCRATCH_PER_THREAD_HAND * g.t.hands[0].len().max(g.t.hands[1].len()) as u64);
        }
    }

    #[test]
    fn isomorphic_count_matches_the_built_tree() {
        for board in ["Ks 7s 2s", "Ks 7s 2h", "Kh 7d 2c", "Ks 7s 2h 5d"] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st] = StreetSizes { bet: vec![75.0], raise: vec![], reraise: vec![], donk: None, allin: true };
                }
            }
            let r = Range::parse("22+,AK,AQ,KQ,JT,98s").unwrap();
            let e = estimate(&cfg, [&r, &r], 4, 0.3).unwrap();
            let g = crate::Game::with_options(cfg, [&r, &r], Default::default()).unwrap();
            let mut c = TreeCount::default();
            walk(&g.root, &mut c);
            // The compact river figures of an isomorphic count are averages over every runout.
            (c.river_kept, c.river_words) = (e.count_isomorphic.river_kept, e.count_isomorphic.river_words);
            c.meta_compact = e.count_isomorphic.meta_compact;
            // The GPU cut's pieces: `gpu_need`'s tests hold them to the plans.
            (c.slots, c.deals) = (e.count_isomorphic.slots, e.count_isomorphic.deals);
            assert_eq!(e.count_isomorphic, c, "{board}");
            println!("{board}: {} of {} entries", c.entries, e.count.entries);
            assert!(c.entries <= e.count.entries);
        }
    }

    /// The estimate counts the tree the default build holds, dead-card rivers merged, and never less than it: exact
    /// against the built tree (nodes, entries, metadata), every storage's bytes at least the built tree's, a narrow
    /// 4-bet pot (merges a lot) and a wide single-raised pot (merges nothing); off, the unmerged tree.
    #[test]
    fn estimate_counts_the_merged_rivers_and_never_underestimates() {
        let wide = "22+,A2s+,K9s+,QTs+,J9s+,T9s,98s,87s,A5o+,KTo+,QJo";
        for (name, range, board) in [
            ("narrow 4-bet pot", "QQ+,AK", "Ks 7d 2c 4h"),
            ("wide SRP", wide, "Ks 7d 2c 4h"),
        ] {
            let mut cfg = TreeConfig {
                board: parse_board(board).unwrap(),
                pot: 100.0,
                eff_stack: 300.0,
                cap: 2,
                ..Default::default()
            };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st] = StreetSizes {
                        bet: vec![75.0],
                        raise: vec![],
                        reraise: vec![],
                        donk: None,
                        allin: true,
                    };
                }
            }
            let r = Range::parse(range).unwrap();
            let opts = crate::solver::BuildOptions {
                compressed: false,
                isomorphic: true,
            };
            let off = estimate_with(&cfg, [&r, &r], 4, 0.3, false).unwrap();
            for dead in [false, true] {
                let e = estimate_with(&cfg, [&r, &r], 4, 0.3, dead).unwrap();
                let g = crate::Game::with_dead_rivers(cfg.clone(), [&r, &r], opts, dead).unwrap();
                let mut c = TreeCount::default();
                walk(&g.root, &mut c);
                (c.river_kept, c.river_words) = (
                    e.count_isomorphic.river_kept,
                    e.count_isomorphic.river_words,
                );
                c.meta_compact = e.count_isomorphic.meta_compact;
                // The GPU cut's pieces: `gpu_need`'s tests hold them to the plans.
                (c.slots, c.deals) = (e.count_isomorphic.slots, e.count_isomorphic.deals);
                assert_eq!(
                    e.count_isomorphic, c,
                    "{name} dead {dead}: the count is the built tree's"
                );
                let n = [g.t.hands[0].len(), g.t.hands[1].len()];
                for storage in [Storage::F32, Storage::F32NoSums, Storage::Sixteen] {
                    let actual = memory(&c, n, 4, 4, storage).total();
                    let built = match storage {
                        Storage::Sixteen => e.bytes_isomorphic_compressed,
                        Storage::F32NoSums => e.bytes_isomorphic_low_memory,
                        _ => e.bytes_isomorphic,
                    };
                    assert!(
                        built >= actual,
                        "{name} dead {dead} {storage:?}: estimate {built} < actual {actual}"
                    );
                }
                if dead {
                    assert!(e.bytes_isomorphic <= off.bytes_isomorphic);
                    println!(
                        "{name}: entries {} merged vs {} unmerged, bytes {} vs {}",
                        e.count_isomorphic.entries,
                        off.count_isomorphic.entries,
                        e.bytes_isomorphic,
                        off.bytes_isomorphic
                    );
                    if name.starts_with("narrow") {
                        assert!(
                            e.count_isomorphic.entries < off.count_isomorphic.entries,
                            "a narrow 4-bet pot merges"
                        );
                    } else {
                        assert_eq!(
                            e.count_isomorphic, off.count_isomorphic,
                            "a wide pot merges nothing"
                        );
                    }
                }
            }
        }
    }
}
