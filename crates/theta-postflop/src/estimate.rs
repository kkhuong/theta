//! Memory and time of a solve before it runs (`estimate`).
//!
//! Memory is exact for the strategy storage and the node metadata (the tree is counted, not
//! built) plus a per-node overhead measured on the M3 Pro: peak resident bytes = 8 per regret
//! entry (f32 regret + f32 strategy sum, in the tree's arenas: no allocator rounding) + the node
//! metadata (`TreeCount::meta_bytes`: node bodies, child slots, action lists, in the node arena)
//! + 150 per node (the solver's scratch, showdown tables, hand tables), or 4 per entry + the
//! metadata + 190 per node with 16-bit storage (`Game::new_compressed`), + 8 MB for the process.
//! Checked against peak RSS (results/memory2_2026-12-15, `examples/bench_iso`, 20 iterations):
//! K72r flop with bets 75 %/all-in (373 k nodes, 40.4 MiB of metadata) 1015 MiB estimated vs
//! 1014 MiB measured (573 vs 572 MiB compressed). Before the node arena (W33) the terms were 320 and
//! 370 per node with the metadata in them, and before the row arenas (2026-12-14) 730 and 510: the
//! per-vector allocator rounding was in them.
//!
//! Time per iteration (one thread) = `NS_PER_UNIT` x (regret entries + terminals x hands of
//! both players): 3.0 ns per unit, fitted on single-thread runs of the fast DCFR (flop tree
//! 3.0e8 units: 0.78-0.95 s; turn tree 5.8e6 units: 0.024 s, i.e. small trees run slower per
//! unit). Threads: speed-up `1 + (min(threads, 11) - 1) * 0.5 * size`, `size = units / (units
//! + 2e7)` (small trees split badly), which gives about 6x for a flop tree on 11 threads (5
//! performance + 6 efficiency cores). Iterations to a target exploitability: 80 (river), 120
//! (turn) or 240 (flop) at 0.3 % of the pot (theta-check spots), scaled by `0.3 / target`.
//! Expect +-50 % on time; the machine's load counts as much as the model.

use crate::cards::{all_combos, mask_of};
use crate::range::Range;
use crate::tree::{Builder, TreeConfig, TreeCount};

/// Seconds per work unit, one thread (see the module comment).
pub const NS_PER_UNIT: f64 = 3.0;
/// Resident bytes per tree node on top of the strategy storage and the node metadata (f32 /
/// 16-bit storage).
pub const BYTES_PER_NODE: u64 = 150;
pub const BYTES_PER_NODE_COMPRESSED: u64 = 190;
/// Process baseline.
pub const BYTES_BASE: u64 = 8 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Estimate {
    pub count: TreeCount,
    /// Hands of OOP and IP that miss the board.
    pub hands: [usize; 2],
    /// Peak resident bytes with f32 storage (`Game::new`) and 16-bit storage
    /// (`Game::new_compressed`).
    pub bytes_uncompressed: u64,
    pub bytes_compressed: u64,
    /// The same for the suit-isomorphic build (`Game::with_options`, `BuildOptions::default()`;
    /// equal to the full tree on a rainbow board or with asymmetric ranges): its tree counts,
    /// peak bytes and time per iteration.
    pub count_isomorphic: TreeCount,
    pub bytes_isomorphic: u64,
    pub bytes_isomorphic_compressed: u64,
    /// Peak bytes in the compact storage (`tree::build_compact`: 4 bytes per flop / turn entry, 1 per river entry, no
    /// sums), full and isomorphic tree.
    pub bytes_compact: u64,
    pub bytes_isomorphic_compact: u64,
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
pub fn estimate(cfg: &TreeConfig, ranges: [&Range; 2], threads: usize, target_pct: f64) -> Result<Estimate, String> {
    if !(3..=5).contains(&cfg.board.len()) {
        return Err("board must have 3 to 5 cards".into());
    }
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
            return Err(format!("{}'s range is empty", if p == 0 { "OOP" } else { "IP" }));
        }
    }
    let count = Builder::new(cfg, &hands).count();
    let sym = crate::solver::symmetric_pairs(&hands, &weights);
    let count_isomorphic = if cfg.board.len() < 5 {
        Builder::new(cfg, &hands).isomorphic(Some(sym)).count()
    } else {
        count
    };
    let n = [hands[0].len(), hands[1].len()];
    let nodes = count.nodes();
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
    let bytes_uncompressed = 8 * count.entries + count.meta_bytes + BYTES_PER_NODE * nodes + BYTES_BASE;
    let bytes_compressed = 4 * count.entries + count.meta_bytes + BYTES_PER_NODE_COMPRESSED * nodes + BYTES_BASE;
    let iso_nodes = count_isomorphic.nodes();
    let iso_meta = count_isomorphic.meta_bytes;
    let bytes_isomorphic = 8 * count_isomorphic.entries + iso_meta + BYTES_PER_NODE * iso_nodes + BYTES_BASE;
    let bytes_isomorphic_compressed = 4 * count_isomorphic.entries + iso_meta + BYTES_PER_NODE_COMPRESSED * iso_nodes + BYTES_BASE;
    let bytes_compact = compact_bytes(&count);
    let bytes_isomorphic_compact = compact_bytes(&count_isomorphic);
    let ram_bytes = physical_memory();
    let fits = |b: u64| ram_bytes.map(|r| (b as f64) < 0.8 * r as f64);
    Ok(Estimate {
        count,
        hands: n,
        bytes_uncompressed,
        bytes_compressed,
        count_isomorphic,
        bytes_isomorphic,
        bytes_isomorphic_compressed,
        bytes_compact,
        bytes_isomorphic_compact,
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

/// Peak bytes of the compact storage (`tree::build_compact`): f32 regrets before the river, 8-bit on it, no sums;
/// each river decision's `Packed` body (the 16-bit body's size) in the node arena; the per-node term of f32 storage.
pub fn compact_bytes(c: &TreeCount) -> u64 {
    let river = c.street_entries[2];
    // Two codes per 16-bit word (a row's odd last code alone: at most one byte more per river decision).
    4 * (c.entries - river) + river + c.action[2] + c.meta_bytes + c.action[2] * std::mem::size_of::<crate::tree::Packed>() as u64 + BYTES_PER_NODE * c.nodes() + BYTES_BASE
}

/// Bytes the GPU (`gpu::GpuSolver`, feature `gpu`) holds beyond the game's own storage for the full tree `c` with
/// `hands` per player: the current strategy (4 per entry), a value row per node (4 per hand of the larger range), a
/// reach row of both ranges per decision, chance node and showdown (an upper bound: only showdowns below a chance
/// node, the all-in runouts, get one) and the node tables (64 per node). The regrets (and strategy sums) are the
/// game's own arenas, shared with the GPU, so they are counted by the storage's own estimate. Checked against
/// `GpuSolver::bytes` (`gpu::tests::gpu_working_bytes_bound_the_solver`).
pub fn gpu_working_bytes(c: &TreeCount, hands: [usize; 2]) -> u64 {
    let maxh = hands[0].max(hands[1]) as u64;
    let rows = c.action.iter().sum::<u64>() + c.chance + c.showdown;
    4 * c.entries + 4 * maxh * c.nodes() + 4 * (hands[0] + hands[1]) as u64 * rows + 64 * c.nodes()
}

/// Physical memory in bytes (macOS `hw.memsize`, Linux `/proc/meminfo`), or `None`.
pub fn physical_memory() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb * 1024)
    }
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
        String::from_utf8(out.stdout).ok()?.trim().parse().ok()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::tree::{Node, StreetSizes};

    /// The built tree's counts, its node metadata as laid out in the node arena (so the count's
    /// `meta_bytes`, which sizes the arena, is checked exact too).
    fn walk(n: &Node, c: &mut TreeCount) {
        use crate::tree::{Action, ActionNode, ChanceNode, Mirror};
        use std::mem::size_of;
        match n {
            Node::Action(a) => {
                c.action[a.board.len() - 3] += 1;
                c.entries += a.regrets.len() as u64;
                c.street_entries[a.board.len() - 3] += a.regrets.len() as u64;
                c.meta_bytes += (size_of::<ActionNode>() + a.actions.len() * (size_of::<Action>() + size_of::<Node>())) as u64;
                a.children.iter().for_each(|x| walk(x, c));
            }
            Node::Chance(ch) => {
                c.chance += 1;
                c.meta_bytes += (size_of::<ChanceNode>() + ch.cards.len().next_multiple_of(8) + ch.mirrors.len() * size_of::<Mirror>() + ch.children.len() * size_of::<Node>()) as u64;
                ch.children.iter().for_each(|x| walk(x, c));
            }
            Node::Fold { .. } => c.fold += 1,
            Node::Showdown { .. } => c.showdown += 1,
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
        let g = crate::Game::new(cfg, [&r, &r]).unwrap();
        let mut c = TreeCount::default();
        walk(&g.root, &mut c);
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
                Node::Chance(ch) => ch.children.iter().for_each(|x| bodies(x, packed, entries, street, chunk)),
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
            assert_eq!(e.count_isomorphic, c, "{board}");
            println!("{board}: {} of {} entries", c.entries, e.count.entries);
            assert!(c.entries <= e.count.entries);
        }
    }
}
