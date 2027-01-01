//! What a GPU run holds in memory, known before it is started and before the tree is built (2026-12-25).
//!
//! Until then a run in the last-iterate storages was counted with the breadth-first kernel's rows for the whole tree, whichever kernel ran: a
//! compact flop that takes 1.7 GB was refused at 10 GB. Here the count goes by the kernel. [`Lens`] is the lengths of the subtree kernels'
//! buffers: `Plan::lens` reads them off a plan (the solvers' own `bytes`), [`Lens::bound`] gives them from a `TreeCount`, never less. One pair of
//! functions turns either into bytes, native Metal's and CubeCL's.
//!
//! Native Metal only. CubeCL's kernel (NVIDIA, Vulkan) keeps the count it had: it makes several copies on the host, and its allocator takes pages as large as the
//! largest buffer, so its own count waits for a measurement on a card.
//!
//! All of it follows from the count but the value rows, which are as many as the cut has pieces. The cut keeps to [`most_slots`] of the least
//! any of its unit sizes needs (`TreeCount::slots`, counted by the cut's own rule), so a bound exists: see `subtree_plan::tiers`.

use theta_runtime::error::Error;
use theta_runtime::err;
use crate::tree::{CompactLevers, TreeCount};

/// Metal's threadgroup memory on every Apple GPU, bytes.
pub const THREADGROUP_MEMORY: usize = 32 << 10;
/// Bytes of a node's record (`subtree_plan::GNode`) and of a terminal's coefficients for one traverser.
const NODE: usize = 32;
const COEFS: usize = 16;

/// The most iterations a GPU run ([`crate::gpu_kernel::GpuRun`]) gives a kernel at once; a Metal kernel makes one command of them. macOS ends a
/// command that takes too long ("GPU Timeout"), and the solve then starts again on the CPU: 400 iterations of a small tree were too many for a
/// virtual Mac. A solve with the default pace never asks for more than this at once; a caller's own `check_every` can, and a file's pace.
pub const MOST_IN_A_COMMAND: u32 = crate::settle::MOST_BETWEEN_CHECKS as u32;

/// The commands of a step of `count` iterations, `most` in each: how many iterations each has.
pub fn commands(count: u32, most: u32) -> impl Iterator<Item = u32> {
    (0..count).step_by(most as usize).map(move |done| (count - done).min(most))
}

/// Runs `count` iterations of a kernel, [`MOST_IN_A_COMMAND`] at a time; the first error ends them.
pub fn in_commands(count: u32, iterate: impl FnMut(u32) -> Result<(), Error>) -> Result<(), Error> {
    commands(count, MOST_IN_A_COMMAND).try_for_each(iterate)
}

/// How the native subtree kernel shares out a threadgroup's memory for `maxh` hands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Threadgroup {
    /// The terminal sums are pairs.
    pub split: bool,
    /// Floats of a set of sweep rows, the sets, and the node records cached beside them: a unit has no more nodes.
    pub sweep: usize,
    pub sets: usize,
    pub nodes: usize,
}

/// [`Threadgroup`] with 8-bit rows, 16-bit rows, a reduced tree's mirror row; `split`: split sums are asked for.
pub fn threadgroup(maxh: usize, r8: bool, r16: bool, mirrors: bool, split: bool) -> Threadgroup {
    // One set of sweep rows: Rj (maxh), S (maxh + 1), C (2 maxh + 52), ST (32); two sets when 128+ node records still fit beside them.
    // With split sums (`XSUM`) S, C and ST are pairs, and each simdgroup's mass has a slot (32). An even number of floats, so every set
    // starts 8-byte aligned.
    let sweep_of = |split: bool| (if split { 7 * maxh + 2 * (53 + 32) + 32 } else { 4 * maxh + 53 + 32 }).next_multiple_of(2);
    // The reductions: 2 x 32 floats, 2 x 40 with 8-bit rows (`RH` in the shader).
    let fixed = if r8 { 80 } else if r16 { 144 } else { 64 } * 4 + 512 + if mirrors { maxh * 4 } else { 0 };
    // A range too wide for the pairs (over about 1100 hands, fewer with left-out cards) keeps the f32 sums.
    let split = split && THREADGROUP_MEMORY >= sweep_of(true) * 4 + fixed + 16 * (NODE + COEFS);
    let sweep = sweep_of(split);
    let sets = if THREADGROUP_MEMORY >= 2 * sweep * 4 + fixed + 128 * (NODE + COEFS) { 2 } else { 1 };
    Threadgroup { split, sweep, sets, nodes: THREADGROUP_MEMORY.saturating_sub(sets * sweep * 4 + fixed) / (NODE + COEFS) }
}

/// The fewest nodes a unit may be held to on any subtree kernel, for a tree of `maxh` hands: what `TreeCount::slots` is counted with.
pub fn least_unit_nodes(maxh: usize, mirrors: bool) -> u64 {
    [(false, false), (true, false), (false, true)].iter().flat_map(|&(r8, r16)| [true, false].map(|s| threadgroup(maxh, r8, r16, mirrors, s).nodes as u64)).min().expect("six shapes")
}

/// The most terminals a unit of the cut may have (`subtree_plan::tiers` tries no larger size).
pub const UNIT_TERMINALS: usize = 256;

/// The value rows a cut may take where one of `least` rows exists: twice that. Under 4,096 rows (at most 21 MB) it goes by speed alone.
pub fn most_slots(least: u64) -> u64 {
    (2 * least).max(4096)
}

/// The rows of a game's storage, as the subtree kernels hold them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// f32 regrets and strategy sums.
    F32,
    /// f32 regrets, no sums (`low_memory`).
    NoSums,
    /// f32 before the river, 8 bits on it, no sums; `trim`: without the hands each river board blocks.
    Compact { trim: bool },
    /// i16 regrets and u16 sums, a scale each per decision.
    Sixteen,
}

/// The bunching a terminal is weighted with on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weights {
    None,
    Marginal,
    Exact,
}

/// A run: the tree that is built and what is in it.
#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub count: &'a TreeCount,
    pub hands: [usize; 2],
    pub board_cards: usize,
    pub rows: Rows,
    /// A suit-reduced tree (or one with merged dead-card rivers).
    pub reduced: bool,
    pub weights: Weights,
}

/// The subtree kernels' buffers, in elements.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lens {
    /// Node records, the upper walks' records, terminals (two coefficient sets each).
    pub nodes: u64,
    pub upper: u64,
    pub terminals: u64,
    /// Value rows and their length; units and upper walks.
    pub slots: u64,
    pub row: u64,
    pub units: u64,
    pub walks: u64,
    /// Both players' hands; the sweep layouts (the folds' and one per showdown board).
    pub hands: u64,
    pub layouts: u64,
    /// f32 rows (and as many sums); 8-bit rows' 16-bit words, rows, and live tables; 16-bit words and rows.
    pub entries: u64,
    pub sums: bool,
    pub words8: u64,
    pub rows8: u64,
    pub live: u64,
    pub words16: u64,
    pub rows16: u64,
    /// A reduced tree's tables, the locks, the bunching weights (marginal rows or exact matrices) and strengths.
    pub mir: u64,
    pub perm: u64,
    pub orb: u64,
    pub locks: u64,
    pub weights: u64,
    pub strengths: u64,
}

impl Lens {
    /// At least the lengths any plan of `run` has, on either subtree kernel. Nodelocks come on top (`estimate::decision_lock_bytes`).
    pub fn bound(run: &Run) -> Lens {
        let c = run.count;
        let (n0, n1) = (run.hands[0] as u64, run.hands[1] as u64);
        let maxh = n0.max(n1);
        let (nodes, terminals) = (c.nodes(), c.fold + c.showdown);
        let slots = most_slots(c.slots).min(nodes + 1);
        // River boards, and the boards a terminal can stand on.
        let (rivers, boards): (u64, u64) = match run.board_cards {
            5 => (1, 1),
            4 => (48, 1 + 48),
            _ => (49 * 48 / 2, 1 + 49 + 49 * 48 / 2),
        };
        let river = c.street_entries[2];
        let decisions: u64 = c.action.iter().sum();
        let mut l = Lens {
            nodes,
            // A walk's nodes and its leaves. Above a unit every node has two children or more, but for a card with one runout left.
            upper: 2 * slots + c.chance,
            terminals,
            slots,
            // CubeCL rounds a row up to its threads times their hands (at most 4 of 32).
            row: maxh + 128,
            units: slots,
            walks: slots,
            hands: n0 + n1,
            layouts: 1 + c.showdown.min(rivers),
            perm: 2 * 7 * (maxh + 128),
            ..Default::default()
        };
        match run.rows {
            Rows::F32 => (l.entries, l.sums) = (c.entries, true),
            Rows::NoSums => l.entries = c.entries,
            Rows::Sixteen => (l.words16, l.rows16) = (c.entries, decisions),
            Rows::Compact { trim } => {
                l.entries = c.entries - river;
                // A reduced tree's kept hands are an average over the runouts, not a bound: there every hand counts.
                l.words8 = c.compact_parts(run.hands, CompactLevers { trim: trim && !run.reduced, share: false }).0;
                l.rows8 = c.action[2];
                if trim && run.board_cards < 5 {
                    // Per river board and player: the kept count, every hand's place, the kept hands.
                    l.live = rivers * 2 * (2 + 2 * (n0 + n1));
                }
            }
        }
        if run.reduced {
            l.mir = 50 * c.chance;
            l.orb = 2 * 64 * (maxh + 128);
        }
        match run.weights {
            Weights::None => {}
            Weights::Marginal => l.weights = boards * (n0 + n1),
            Weights::Exact => (l.weights, l.strengths) = (boards * 2 * n0 * n1, l.layouts * (n0 + n1)),
        }
        l
    }

    /// Bytes of the tables both kernels read: all but the rows and the value rows.
    fn tables(&self) -> u64 {
        32 * (self.nodes + self.upper + self.terminals) + 8 * self.hands + 28 * self.layouts * self.hands + 4 * (2 * self.units + self.walks)
            + 4 * (2 * self.rows8 + self.live + self.mir + self.perm + self.orb + self.locks)
    }

    /// A copy of the game's f32 and 8-bit rows.
    fn rows_bytes(&self) -> u64 {
        self.entries * if self.sums { 8 } else { 4 } + 2 * self.words8
    }

    /// The native Metal kernel's bytes beyond the game's own rows. `lent`: the kernel works on the game's f32 rows, `lent8`: on its 8-bit
    /// ones, in place.
    pub fn metal_bytes(&self, lent: bool, lent8: bool) -> u64 {
        self.tables() + (16 + 216) * self.layouts + 4 * self.weights + 4 * self.slots * self.row
            + if lent { 0 } else { self.entries * if self.sums { 8 } else { 4 } }
            + if lent8 { 0 } else { 2 * self.words8 }
            + 4 * self.words16 + 8 * self.rows16
            // Metal makes no empty buffer: 16 bytes each.
            + 27 * 16
    }

    /// The CubeCL kernel's bytes: one table of words, and copies of the rows.
    pub fn cubecl_bytes(&self) -> u64 {
        let words = 19 + self.strengths + 4 * self.layouts + 2 * 54 * self.layouts;
        // `tables` counts the 8-bit rows' scales, which stand in a buffer of their own here: the same bytes.
        self.tables() + 4 * words + 4 * self.entries.max(1) + if self.sums { 4 * self.entries.max(1) } else { 16 } + 4 * (self.slots * self.row).max(4)
            + 4 * self.words8.div_ceil(2).max(self.words16).max(1) + 4 * (2 * self.rows16).max(1) + 4 * self.weights.max(1)
    }
}

impl Lens {
    /// What setting the run up takes on the host beside the game, at most: the flattened tree and the cut (measured with a counting allocator:
    /// up to 190 bytes a node), and the tables. All of it is still there while the buffers are filled from it: the run's peak (an M3 Pro's compact flops
    /// of 1.4 to 5.5 GB, 2026-12-25), so the buffers come on top.
    fn building(&self) -> u64 {
        224 * self.nodes + self.tables()
    }

}

/// The kernel a run is counted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// Metal, subtree by subtree.
    Subtree,
    /// Metal, level by level.
    BreadthFirst,
}

impl Kernel {
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Subtree => "metal-subtree",
            Kernel::BreadthFirst => "metal-bf",
        }
    }
}

/// What a run needs at its peak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Need {
    pub kernel: Kernel,
    /// The game in its storage included: what a memory limit is held against.
    pub machine: u64,
}

/// Metal's driver: what a process has mapped before a tree is solved (54 to 62 MB, an M3 Pro, 2026-12-25), and the kernel it compiles (a river of 15 MB held 83).
const METAL_DRIVER: u64 = 70_000_000;

/// Whether a tree's f32 rows of `entries` can be one block, which is what a kernel can work on in place: a bigger tree's regrets, and its sums, are in several
/// (`arena_fast::MAX_BLOCK`; about 17 GB each), and are copied. `gpu::shareable` asks this of a built tree first, and then what only it can show.
pub fn lendable(entries: u64) -> bool {
    entries <= crate::arena_fast::MAX_BLOCK as u64
}

/// Whether a run is counted with the game's f32 rows lent to the kernel, which works on them in place: with sums and without. It shows only once the tree is built, so the
/// start looks again: rows that must be copied are held to the limit as copies ([`left`]). `compact` is counted with copies at once, 16 bits always copy.
fn lent(run: &Run) -> bool {
    matches!(run.rows, Rows::F32 | Rows::NoSums) && lendable(run.count.entries)
}

/// A tenth on top, but for `compact` and other rows counted twice though they are lent (a Mac's whole memory: 3.05 to 3.09 GB for 3.17 counted in 32 bits, 3.4 for 3.2 in
/// 16 bits, 2026-12-25).
fn with_margin(run: &Run, bytes: u64) -> u64 {
    if lent(run) || run.rows == Rows::Sixteen { bytes + bytes / 10 } else { bytes }
}

/// The native subtree kernel (`game`: the bytes of the game's rows and tree).
pub fn subtree(run: &Run, game: u64) -> Need {
    let l = Lens::bound(run);
    Need { kernel: Kernel::Subtree, machine: with_margin(run, game + METAL_DRIVER + l.metal_beside(lent(run), false)) }
}

/// The native breadth-first kernel; exact bunching's matrices as a list on the host and as its buffer, beside the game's own.
pub fn breadth_first(run: &Run, game: u64) -> Need {
    let l = Lens::bound(run);
    let weights = match run.weights {
        Weights::None => 0,
        Weights::Marginal => marginal_bytes(run.hands, run.board_cards),
        // (`Lens::weights`: two a board, f32.)
        Weights::Exact => 4 * l.weights,
    };
    let working = crate::estimate::gpu_working_bytes(run.count, run.hands, run.board_cards);
    Need { kernel: Kernel::BreadthFirst, machine: with_margin(run, game + METAL_DRIVER + l.building() + working + if lent(run) { 0 } else { l.rows_bytes() } + weights) }
}

/// Marginal bunching's weights: two rows of hands a board.
fn marginal_bytes(hands: [usize; 2], board_cards: usize) -> u64 {
    let boards = match board_cards {
        5 => 1,
        4 => 49,
        _ => 1 + 49 + 49 * 48 / 2,
    };
    boards * 4 * (hands[0] + hands[1]) as u64
}

/// Bytes the breadth-first kernel would hold beside the game's rows, with copies of them (12 bytes an entry): what it may take is held
/// against this, before and after the tree is built.
pub fn breadth_first_rows(nodes: u64, entries: u64, showdowns: u64, hands: [usize; 2], board_cards: usize, marginal: bool) -> u64 {
    let (maxh, both) = (hands[0].max(hands[1]) as u64, (hands[0] + hands[1]) as u64);
    let rivers: u64 = match board_cards {
        5 => 1,
        4 => 48,
        _ => 49 * 48 / 2,
    };
    let layouts = 1 + showdowns.min(rivers);
    (if marginal { marginal_bytes(hands, board_cards) } else { 0 }) + 12 * entries + nodes * (4 * maxh + 4 * both + 64) + layouts * (28 * both + 448)
}

/// Below this many hands (the larger range) the breadth-first kernel is faster: a 32-thread threadgroup of the
/// subtree kernel scans the 52 card segments one by one (river_polar, ~10 hands: 0.126 vs 0.055 ms per iteration).
/// River_srp (416 hands) is 2.07x the other way; nothing was measured in between, so the bound is the first
/// threadgroup size above one simdgroup's worth of hands (64), as the gate's README proposed.
pub const MIN_SUBTREE_HANDS: usize = 64;
/// River trees from this many nodes run on the breadth-first kernel, smaller ones on the subtree kernel (both measured,
/// results/gpu_speed_2026-12-20: 33-node trees 0.68-0.97x on the breadth-first kernel, 141-node ones 1.0-1.28x).
pub const MIN_BREADTH_FIRST_RIVER_NODES: u64 = 64;

/// Whether the breadth-first kernel measured faster for a tree the subtree kernel also takes, and why (`gpu_kernel::subtree_slower`).
/// `river_nodes`: a river tree's nodes.
pub fn breadth_first_faster(hands: usize, board_cards: usize, sixteen: bool, river_nodes: impl FnOnce() -> u64) -> Option<String> {
    if sixteen {
        // The 16-bit storage runs on the subtree kernel only (the breadth-first kernel refuses it).
        None
    } else if hands < MIN_SUBTREE_HANDS {
        Some(format!("{hands} hands: under {MIN_SUBTREE_HANDS} the breadth-first kernel is faster"))
    } else if board_cards < 4 {
        Some("a flop tree: the breadth-first kernel is faster (the subtree kernel walks its top tree in one threadgroup)".into())
    } else if board_cards == 4 {
        Some("a turn tree: the breadth-first kernel with prefix-sum showdowns is faster".into())
    } else {
        // Rivers: the breadth-first kernel's dispatch per level pays on a big tree only (results/gpu_speed_2026-12-20:
        // 141 nodes 1.0-1.28x faster, 33 nodes 0.68-0.97x).
        let nodes = river_nodes();
        (nodes >= MIN_BREADTH_FIRST_RIVER_NODES).then(|| format!("a river tree of {nodes} nodes: the breadth-first kernel with prefix-sum showdowns is faster"))
    }
}

/// The kernel native Metal runs `run` on, as `gpu_kernel::GpuRun::start_within` chooses it once the tree is built: the faster one, where that is
/// the breadth-first kernel only with its rows inside half of the memory `available` beside the game, and all it needs inside `limit`; and what it needs.
/// Where neither fits, the smaller need. `forced`: the kernel `THETA_GPU_KERNEL` names, or the only one that takes the run. This is the one choice: the run
/// starts on this kernel or steps down to the smaller one (`gpu_kernel::GpuRun::start_within`).
pub fn metal(run: &Run, game: u64, limit: Option<u64>, available: Option<u64>, forced: Option<Kernel>) -> Need {
    let (small, fast) = (subtree(run, game), breadth_first(run, game));
    match forced.or((run.weights == Weights::Exact).then_some(Kernel::BreadthFirst)) {
        Some(Kernel::BreadthFirst) => return fast,
        Some(_) => return small,
        None => {}
    }
    let c = run.count;
    let rows = breadth_first_rows(c.nodes(), c.entries, c.showdown, run.hands, run.board_cards, run.weights == Weights::Marginal);
    let room = [limit.map(|l| l.saturating_sub(game)), available.map(|a| a.saturating_sub(game) / 2)].into_iter().flatten().min();
    let faster = breadth_first_faster(run.hands[0].max(run.hands[1]), run.board_cards, run.rows == Rows::Sixteen, || c.nodes()).is_some();
    let over = |n: &Need| limit.is_some_and(|l| n.machine > l);
    if faster && room.is_none_or(|r| rows <= r) && !over(&fast) || run.rows != Rows::Sixteen && over(&small) && fast.machine < small.machine { fast } else { small }
}

/// Err: a run whose buffers and tables take `bytes` beside a built game is over the `room` the memory limit leaves it.
pub fn left(bytes: u64, room: Option<u64>) -> Result<(), Error> {
    match room.filter(|r| bytes > *r) {
        Some(r) => Err(err!("the GPU would need about {} MB beside the tree, over the {} MB the memory limit leaves", bytes / 1_000_000, r / 1_000_000)),
        None => Ok(()),
    }
}

impl Lens {
    /// What a built plan takes beside the game on the native kernel ([`left`]): its buffers and what they are filled from.
    pub fn metal_beside(&self, lent: bool, lent8: bool) -> u64 {
        self.building() + self.metal_bytes(lent, lent8)
    }
}

// (In every build: these need no card.)
#[cfg(test)]
mod command_tests {
    use super::{in_commands, MOST_IN_A_COMMAND};

    #[test]
    fn a_long_step_is_cut_into_commands() {
        let cut = |count| {
            let mut each = vec![];
            in_commands(count, |n| { each.push(n); Ok(()) }).unwrap();
            each
        };
        assert_eq!(cut(0), [] as [u32; 0]);
        assert_eq!((cut(1), cut(50)), (vec![1], vec![50]));
        assert_eq!((cut(51), cut(120)), (vec![50, 1], vec![50, 50, 20]));
        assert_eq!(cut(1000).iter().sum::<u32>(), 1000);
        // The default distance between two checks is one command (a solve's own pace: theta-study's `pace`).
        assert!((0..2000).all(|done| crate::settle::spacing(done) <= MOST_IN_A_COMMAND as u64));
    }

    #[test]
    fn an_error_ends_the_step() {
        let mut ran = 0;
        let done = in_commands(200, |_| { ran += 1; if ran == 2 { Err("the card".into()) } else { Ok(()) } });
        assert!(done.is_err() && ran == 2, "{ran}");
    }
}

#[cfg(all(test, any(feature = "gpu-cubecl", all(feature = "gpu", target_os = "macos"))))]
mod tests {
    use super::*;
    use crate::range::Range;
    use crate::subtree_plan::{self as sp, Plan, PlanOptions};
    use crate::support::{refusal, Ask, Solver};
    use crate::tree::{StreetSizes, TreeConfig};
    use crate::Game;

    fn cfg(board: &str, stack: f64, bet: &[f64], raise: &[f64], cap: u32) -> TreeConfig {
        let mut c = TreeConfig { board: crate::cards::parse_board(board).unwrap(), pot: 100.0, eff_stack: stack, cap, ..Default::default() };
        for s in c.sizes.iter_mut().flatten() {
            *s = StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), reraise: vec![], donk: None, allin: true };
        }
        c
    }

    const FEW: &str = "AA,KQs,98s,A5s";
    const SOME: &str = "22+,A2s+,KTs+,QJs,JTs,T9s,98s,AJo+,KQo";
    const WIDE: &str = "22+,A2s+,K2s+,Q2s+,J5s+,T6s+,96s+,86s+,75s+,A2o+,K5o+,Q8o+,J8o+,T8o+,98o";

    /// The boards, sizes and ranges: rivers, turns and flops, trees with one size and with raises, all-ins with cards to come, narrow
    /// ranges and ones so wide that Metal's units hold few nodes; two-tone, monotone, paired.
    fn spots() -> Vec<(TreeConfig, &'static str)> {
        vec![
            (cfg("Kh 7d 2c 5s 9h", 300.0, &[33.0, 75.0], &[60.0], 3), SOME),
            (cfg("Kh 7d 2c 5s 9h", 900.0, &[25.0, 50.0, 75.0, 125.0], &[50.0, 100.0], 4), WIDE),
            (cfg("Kh 7d 2c 5s", 200.0, &[75.0], &[], 1), WIDE),
            (cfg("Kh 7h 2c 5h", 500.0, &[33.0, 125.0], &[60.0], 3), SOME),
            (cfg("Kh Kd 2c 5h", 50.0, &[50.0], &[], 1), SOME),
            (cfg("Kh 7h 2h", 100.0, &[75.0], &[], 1), FEW),
            (cfg("Kh Th 4c", 300.0, &[75.0], &[], 1), FEW),
            (cfg("9h 9d 4c", 30.0, &[50.0], &[], 1), SOME),
        ]
    }

    fn game(c: &TreeConfig, range: &str, rows: Rows, reduced: bool) -> Game {
        let r = Range::parse(range).unwrap();
        let make = || if reduced { Game::with_options(c.clone(), [&r, &r], Default::default()) } else { Game::new(c.clone(), [&r, &r]) }.unwrap();
        let mut g = match rows {
            Rows::F32 => make(),
            Rows::NoSums => crate::tree::build_without_sums(make),
            Rows::Sixteen => crate::tree::build_16bit(make),
            Rows::Compact { trim } => crate::tree::build_compact_with(CompactLevers { trim, share: false }, make),
        };
        if matches!(rows, Rows::NoSums | Rows::Compact { .. }) {
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        }
        g
    }

    /// The count a run is judged by: of the tree the kernel solves.
    fn run_of<'a>(est: &'a crate::estimate::Estimate, c: &TreeConfig, rows: Rows, reduced: bool, weights: Weights) -> Run<'a> {
        let count = match (reduced, rows) {
            (false, _) => &est.count,
            (true, Rows::Compact { .. }) => &est.count_isomorphic_unmerged,
            (true, _) => &est.count_isomorphic,
        };
        Run { count, hands: est.hands, board_cards: c.board.len(), rows, reduced, weights }
    }

    const ROWS: [Rows; 5] = [Rows::F32, Rows::NoSums, Rows::Compact { trim: false }, Rows::Compact { trim: true }, Rows::Sixteen];

    fn check(what: &str, bound: &Lens, plan: &Lens, wrong: &mut Vec<String>) {
        let f = |l: &Lens| [l.nodes, l.upper, l.terminals, l.slots, l.row, l.units, l.walks, l.hands, l.layouts, l.entries, l.sums as u64, l.words8, l.rows8, l.live, l.words16, l.rows16, l.mir, l.perm, l.orb, l.weights, l.strengths];
        for (i, (b, p)) in f(bound).into_iter().zip(f(plan)).enumerate() {
            if p > b {
                wrong.push(format!("{what}: length {i} is {p}, counted {b}"));
            }
        }
    }

    /// The count bounds the plan, length by length, for every storage, full and reduced, on the native kernel's cut (its units held to a
    /// threadgroup's memory, by GPU cores) and on CubeCL's (by the workgroups side by side), and is not far above it.
    #[test]
    fn a_plan_is_never_larger_than_counted() {
        let mut wrong = vec![];
        let mut worst = 0.0f64;
        for (c, range) in spots() {
            let r = Range::parse(range).unwrap();
            let est = crate::estimate::estimate(&c, [&r, &r], 1, 0.3).unwrap();
            for rows in ROWS {
                for reduced in [false, true] {
                    let mut g = game(&c, range, rows, reduced);
                    let li = sp::prepare(&mut g, Solver::Cubecl, true).unwrap();
                    let order = sp::preorder(&g);
                    let bound = Lens::bound(&run_of(&est, &c, rows, reduced, Weights::None));
                    let maxh = est.hands[0].max(est.hands[1]);
                    let t = threadgroup(maxh, g.is_compact(), g.is_compressed(), g.is_isomorphic(), true);
                    for (par, cap) in [(8, t.nodes), (14, t.nodes), (40, t.nodes), (80, t.nodes), (8, usize::MAX), (48, usize::MAX), (128, usize::MAX), (400, usize::MAX)] {
                        let o = PlanOptions { units: None, cap, arena_offsets: false, li, rows8: true, fp8_arena_offsets: false, rows16: true, parallel: Some(par), tier: None, row: 0 };
                        let plan = Plan::build(&g, &order, o).unwrap().lens(None);
                        check(&format!("{:?} {rows:?} reduced {reduced} par {par} cap {cap}", c.board), &bound, &plan, &mut wrong);
                        // The value rows' floor (`most_slots`: 21 MB at the most) apart, the count is near what the plan takes.
                        let over = bound.metal_beside(true, true).saturating_sub(21 << 20) as f64 / plan.metal_beside(true, true) as f64;
                        if over > worst {
                            println!("{over:.2}: {:?} {rows:?} reduced {reduced} par {par} cap {cap}: {} counted, {} by the plan", c.board, bound.metal_beside(true, true), plan.metal_beside(true, true));
                            worst = over;
                        }
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong, first {:#?}", wrong.len(), &wrong[..wrong.len().min(12)]);
        assert!(worst > 0.0 && worst < 2.0, "{worst}");
    }

    /// A bonus on an action is refused, with the reason, by the plan of the subtree kernels in every storage, low memory and compact among them, and
    /// by what the breadth-first kernel asks (`support::refusal`): a GPU chosen by name does not run it without a word. Needs no GPU.
    #[test]
    fn a_bonus_is_refused_in_every_storage() {
        for rows in ROWS {
            for reduced in [false, true] {
                let mut g = game(&cfg("Kh 7d 2c 5s", 200.0, &[75.0], &[], 1), SOME, rows, reduced);
                let plan = |g: &mut Game| {
                    let li = sp::prepare(g, Solver::Cubecl, true)?;
                    let o = PlanOptions { units: None, cap: usize::MAX, arena_offsets: false, li, rows8: true, fp8_arena_offsets: false, rows16: true, parallel: Some(8), tier: None, row: 0 };
                    Plan::build(g, &sp::preorder(g), o).map(|_| ())
                };
                assert_eq!(plan(&mut g), Ok(()), "{rows:?} {reduced}");
                g.set_incentives("r:0:c", Some(vec![0.0, 1.0, 0.0])).unwrap();
                let why = plan(&mut g).unwrap_err();
                assert!(why.to_string().contains("incentives") && why.to_string().contains("CPU"), "{rows:?} {reduced}: {why}");
                assert!(refusal(&Ask::of(&g), Solver::MetalBreadth).is_some(), "{rows:?} {reduced}");
                g.set_incentives("r:0:c", None).unwrap();
                assert_eq!(plan(&mut g), Ok(()), "{rows:?} {reduced}, without it again");
            }
        }
    }

    /// The kernel and its need go together: the faster one while its rows fit, the small one after that, and where the limit is under both the
    /// smaller need is what the refusal names. A flop of gigabytes is not refused for rows that only the other kernel has.
    #[test]
    fn the_need_is_that_of_the_kernel_that_runs() {
        let r = Range::parse(WIDE).unwrap();
        let c = cfg("Kh 7d 2c", 900.0, &[33.0, 75.0], &[60.0], 2);
        let est = crate::estimate::estimate(&c, [&r, &r], 1, 0.3).unwrap();
        let game = est.bytes_isomorphic_compact;
        let run = run_of(&est, &c, Rows::Compact { trim: false }, true, Weights::None);
        let (small, fast) = (subtree(&run, game), breadth_first(&run, game));
        println!("compact flop: the tree {} MB, with the subtree kernel {} MB, with the breadth-first one {} MB", game / 1_000_000, small.machine / 1_000_000, fast.machine / 1_000_000);
        assert!(game > 1_000_000_000 && small.machine < 3 * game && fast.machine > 4 * game, "{game} {small:?} {fast:?}");
        let big = 1 << 40;
        assert_eq!(metal(&run, game, Some(big), Some(big), None), fast);
        assert_eq!(metal(&run, game, None, None, None), fast);
        // Half of what is available is not enough for its rows, or the limit is not: the subtree kernel.
        assert_eq!(metal(&run, game, Some(big), Some(fast.machine), None), small);
        assert_eq!(metal(&run, game, Some(fast.machine - 1), Some(big), None), small);
        assert_eq!(metal(&run, game, Some(small.machine - 1), Some(big), None), small, "refused, by the smaller need");
        assert_eq!(metal(&run, game, Some(big), Some(big), Some(Kernel::Subtree)), small);
        assert_eq!(metal(&run, game, Some(0), Some(0), Some(Kernel::BreadthFirst)), fast);
        // 16 bits: the subtree kernel's alone. A small river: faster there.
        let sixteen = run_of(&est, &c, Rows::Sixteen, false, Weights::None);
        assert_eq!(metal(&sixteen, est.bytes_compressed, None, None, None).kernel, Kernel::Subtree);
        let c = cfg("Kh 7d 2c 5s 9h", 300.0, &[75.0], &[], 1);
        let est = crate::estimate::estimate(&c, [&r, &r], 1, 0.3).unwrap();
        assert_eq!(metal(&run_of(&est, &c, Rows::F32, false, Weights::None), est.bytes_uncompressed, None, None, None).kernel, Kernel::Subtree);
    }

    /// Over 2^32 entries a tree's rows are in several blocks and are copied: the count says so, on both kernels. (A made-up count: such a tree takes 34 GB.)
    #[test]
    fn rows_of_several_blocks_are_counted_as_copied() {
        let r = Range::parse(FEW).unwrap();
        let est = crate::estimate::estimate(&cfg("Kh 7d 2c", 100.0, &[75.0], &[], 1), [&r, &r], 1, 0.3).unwrap();
        let most = crate::arena_fast::MAX_BLOCK as u64;
        let need = |entries: u64| {
            let count = crate::tree::TreeCount { entries, ..est.count };
            let run = Run { count: &count, hands: est.hands, board_cards: 3, rows: Rows::F32, reduced: false, weights: Weights::None };
            [subtree(&run, 8 * entries).machine, breadth_first(&run, 8 * entries).machine]
        };
        // One entry more: the rows a second time (8 bytes an entry), and no tenth on top.
        for (lent, copied) in need(most).into_iter().zip(need(most + 1)) {
            assert!(lent < 8 * most * 17 / 10 && copied > 8 * most * 2, "{lent} {copied}");
            assert!(copied.abs_diff(lent * 10 / 11 + 8 * most) < 1000, "{lent} {copied}");
        }
    }

    /// Exact bunching, whose turns the GPU wins by most: the tree with its rows lent, the kernel's own rows, the matrices twice, a tenth on top, and no copy of the tree's
    /// rows. (More than the tree and a half of until 2026-12-25: that left out the matrices, the driver and most of the value rows of a wide range.)
    #[test]
    fn exact_bunching_is_counted_without_a_copy_of_the_rows() {
        let r = Range::parse(WIDE).unwrap();
        for (board, stack, cap) in [("Kh 7d 2c 5s 9h", 9670.0, 3), ("Kh 7d 2c 5s", 9670.0, 2), ("Kh 7d 2c 5s", 9670.0, 3), ("Kh 7h 2c 5s", 3670.0, 3)] {
            let c = cfg(board, stack, &[33.0, 75.0], &[60.0], cap);
            let est = crate::estimate::estimate(&c, [&r, &r], 1, 0.3).unwrap();
            let run = run_of(&est, &c, Rows::F32, false, Weights::Exact);
            let game = est.bytes_uncompressed;
            let (need, matrices) = (metal(&run, game, None, None, None), 4 * Lens::bound(&run).weights);
            println!("{board} cap {cap}: the tree {} MB, matrices twice {} MB, counted {} MB, until now {} MB", game / 1_000_000, matrices / 1_000_000, need.machine / 1_000_000, game * 3 / 2 / 1_000_000);
            let parts = game + METAL_DRIVER + Lens::bound(&run).building() + crate::estimate::gpu_working_bytes(run.count, run.hands, run.board_cards) + matrices;
            assert_eq!(need, Need { kernel: Kernel::BreadthFirst, machine: parts + parts / 10 });
        }
    }

    /// What a Mac's process held at its peak (M3 Pro, MB, the highest of the runs in results/device_choice_2026-12-25/raw/device_times/m3pro_big.jsonl, read as MiB, and
    /// results/gpu_memory_count_2026-12-25), solving on the subtree kernel: never over the count. (A footprint leaves out most of the rows the GPU alone writes
    /// in place, so those in 32 bits say nothing of how high the count must be; in 16 bits, whose rows are copied, it is the machine's whole memory where that was read.)
    /// And none is counted higher than until then: what ran inside a memory limit still does.
    #[test]
    fn the_count_covers_what_a_mac_held() {
        const OOP: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
        const IP: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
        const ALL: &str = "22+,A2s+,A2o+,K2s+,K2o+,Q2s+,Q2o+,J2s+,J2o+,T2s+,T2o+,92s+,92o+,82s+,82o+,72s+,72o+,62s+,62o+,52s+,52o+,42s+,42o+,32s,32o";
        let (one, two): (&[f64], &[f64]) = (&[50.0], &[33.0, 75.0]);
        // The board, both ranges, the chips behind, bet sizes, cap; the peaks: f32, 16 bits, no sums, compact (0: not run).
        type Tree<'a> = (&'a str, [&'a str; 2], f64, &'a [f64], u32, [u64; 4]);
        let trees: [Tree; 7] = [
            ("Kh 7d 2c", [OOP, IP], 9670.0, one, 2, [2017, 3422, 1698, 1303]),
            ("Kh 7d 2c", [OOP, IP], 9670.0, one, 3, [2983, 5184, 2684, 1433]),
            ("Kh 7d 2c", [OOP, IP], 9670.0, two, 2, [0, 0, 0, 4125]),
            ("Kh 7d 2c", [OOP, IP], 9670.0, two, 3, [0, 0, 0, 5827]),
            ("Kh 7d 2c", [OOP, IP], 3670.0, two, 2, [0, 0, 5129, 2809]),
            ("Kh Th 4c", [OOP, IP], 3670.0, two, 2, [3160, 0, 3347, 1766]),
            // (The machine's memory went up by as much as 2,697 in one run in 16 bits; the process held this.)
            ("Kh 7d 2c", [ALL, ALL], 1170.0, one, 1, [0, 2235, 0, 995]),
        ];
        let mut wrong = vec![];
        for (board, [oop, ip], stack, bet, cap, peaks) in trees {
            let mut c = cfg(board, stack, bet, &[60.0], cap);
            c.pot = 610.0;
            c.sizes.iter_mut().flatten().for_each(|s| s.allin = false);
            let est = crate::estimate::estimate(&c, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()], 11, 0.5).unwrap();
            let storages = [(Rows::F32, est.bytes_isomorphic as u64), (Rows::Sixteen, est.bytes_isomorphic_compressed), (Rows::NoSums, est.bytes_isomorphic_low_memory), (Rows::Compact { trim: false }, est.bytes_isomorphic_compact)];
            for ((rows, game), peak) in storages.into_iter().zip(peaks) {
                let run = run_of(&est, &c, rows, true, Weights::None);
                let need = subtree(&run, game).machine;
                let before = if rows == Rows::F32 { game + game / 2 } else { game + crate::estimate::gpu_working_bytes(run.count, run.hands, run.board_cards) };
                // (As `gpu_kernel::need` asks, with that much for a limit and in the machine.)
                let within = metal(&run, game, Some(before), Some(before), None).machine;
                let mb = |x: u64| x / 1_000_000;
                let what = format!("{board} {stack} {bet:?} cap {cap} {rows:?}: the tree {} MB, counted {} MB (until 2026-12-25 {}, inside that {}), held {peak}", mb(game), mb(need), mb(before), mb(within));
                println!("{what}");
                if need < peak * 1_000_000 || need > before || within > before {
                    wrong.push(what);
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The count against the buffers both native kernels really make, for every storage, full and reduced. The buffers only: what else a process holds
    /// (the game, the tables they are filled from, the driver) is measured by results/gpu_memory_count_2026-12-25/measure.mjs.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    #[test]
    fn the_metal_kernels_hold_no_more_than_counted() {
        if !crate::gpu_subtree::SubtreeSolver::available() {
            return;
        }
        let (mut wrong, mut compared) = (vec![], [0; 2]);
        for (c, range) in spots() {
            let r = Range::parse(range).unwrap();
            let est = crate::estimate::estimate(&c, [&r, &r], 1, 0.3).unwrap();
            for rows in ROWS {
                for reduced in [false, true] {
                    let run = run_of(&est, &c, rows, reduced, Weights::None);
                    let what = format!("{:?} {rows:?} reduced {reduced}", c.board);
                    let bound = Lens::bound(&run);
                    match crate::gpu_subtree::SubtreeSolver::new(&mut game(&c, range, rows, reduced)) {
                        Ok(s) => {
                            let (held, counted) = (s.bytes() as u64, bound.metal_bytes(s.is_shared(), s.is_shared()));
                            compared[0] += 1;
                            if !s.is_shared() {
                                println!("subtree {what}: the rows are copied");
                            }
                            if held > counted {
                                wrong.push(format!("subtree {what}: holds {held}, counted {counted}, the game's rows lent: {}", s.is_shared()));
                            }
                        }
                        Err(e) => println!("subtree {what}: {e}"),
                    }
                    if rows == Rows::Sixteen {
                        continue;
                    }
                    match crate::gpu::GpuSolver::new(&mut game(&c, range, rows, reduced)) {
                        Ok(s) => {
                            let (held, counted) = (s.bytes() as u64, crate::estimate::gpu_working_bytes(run.count, run.hands, run.board_cards) + if s.is_shared() { 0 } else { bound.rows_bytes() });
                            compared[1] += 1;
                            if held > counted {
                                wrong.push(format!("breadth-first {what}: holds {held}, counted {counted}, the game's rows lent: {}", s.is_shared()));
                            }
                        }
                        Err(e) => println!("breadth-first {what}: {e}"),
                    }
                }
            }
        }
        println!("{compared:?} kernels compared");
        assert!(wrong.is_empty() && compared[0] > 40 && compared[1] > 30, "{compared:?} {wrong:#?}");
    }

    /// The plan's own lengths give the bytes the CubeCL solver says it holds, bunching weights and all. (Its run is not counted by them yet.)
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    fn the_cubecl_solver_holds_what_its_plan_says() {
        let Ok((client, _)) = crate::gpu_cubecl::device() else { return };
        for (c, range) in spots() {
            for rows in ROWS {
                let mut g = game(&c, range, rows, true);
                let s = crate::gpu_cubecl::CubeclSolver::new(client.clone(), &mut g).unwrap();
                let (own, held) = (s.lens().cubecl_bytes(), s.bytes() as u64);
                assert!(held <= own && own <= held + 64, "{:?} {rows:?}: {own} by the plan, {held} held", c.board);
            }
        }
        // Bunching: marginal rows by board, exact matrices (the full tree).
        for method in [crate::bunching::BunchingMethod::Marginal, crate::bunching::BunchingMethod::Exact] {
            for board in ["Kh 7h 2c 5h 9s", "Kh 7h 2c 5h", "Kh 7h 2h"] {
                if method == crate::bunching::BunchingMethod::Exact && board.len() < 10 {
                    continue; // gigabytes
                }
                let c = cfg(board, 100.0, &[75.0], &[], 1);
                let mut g = game(&c, FEW, Rows::F32, true);
                g.set_bunching(&crate::bunching::Bunching::build(&crate::bunching_spots::folds(2), &c.board, method, crate::bunching::Counting::Auto).unwrap()).unwrap();
                let s = crate::gpu_cubecl::CubeclSolver::new(client.clone(), &mut g).unwrap();
                let (own, held) = (s.lens().cubecl_bytes(), s.bytes() as u64);
                assert!(held <= own && own <= held + 64, "{board} {method:?}: {own} by the plan, {held} held");
            }
        }
    }
}
