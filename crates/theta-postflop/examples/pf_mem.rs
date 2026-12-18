//! Where a built tree's memory goes (stream W29, results/pf_perf_2026-12-15): node counts, the
//! solver storage, and the bytes the allocator actually gives each part (`malloc_size` on macOS,
//! the requested size elsewhere). Regrets and strategy sums are rows of the tree's arenas
//! (stream W31, `theta_postflop::arena`): their held bytes are the arenas' blocks (whole pages),
//! each counted once. Node bodies, child lists, action lists and chance cards are in the tree's
//! node arena (stream W33, `NodeArena`): each part shows its requested bytes, and the arena's
//! chunks are held once ("node arena"); a node's board is inline in its body. A decision's action list is shared by
//! every decision with the same menu (2026-12-18): counted once per distinct list.
//!
//!   cargo run --release -p theta-postflop --example pf_mem -- [flop_srp20|turn_srp|flop_small]

use std::collections::HashMap;

use theta_postflop::arena::{NodeBox, Row, Seq, SharedSeq};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{ActionNode, ChanceNode, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

/// Bytes the allocator holds for a heap block of `want` bytes at `ptr` (`malloc_size` on macOS, `want` elsewhere).
fn held(ptr: *const u8, want: usize) -> usize {
    if want == 0 {
        return 0;
    }
    theta_runtime::os::malloc_size(ptr).unwrap_or(want)
}

#[derive(Default, Debug)]
struct Tally {
    action: usize,
    chance: usize,
    terminal: usize,
    /// Requested / held bytes per part.
    node_box: [usize; 2],
    children: [usize; 2],
    actions: [usize; 2],
    board: [usize; 2],
    regrets: [usize; 2],
    strat_sum: [usize; 2],
    /// Arena blocks seen (base address -> allocated bytes), per part.
    blocks: [HashMap<usize, usize>; 2],
    /// Node-arena chunks seen (base address -> allocated bytes).
    chunks: HashMap<usize, usize>,
    /// Shared action lists seen (chunk, offset): each distinct menu's list is counted once.
    lists: std::collections::HashSet<(usize, usize)>,
}

/// A list's requested bytes; held: its chunk once (in the node arena) or its own heap block.
fn seq_part<T>(v: &Seq<T>, part: &mut [usize; 2], chunks: &mut HashMap<usize, usize>) {
    let want = v.len() * std::mem::size_of::<T>();
    part[0] += want;
    match (v.placement(), v.chunk_bytes()) {
        (Some((base, _)), Some(bytes)) => {
            chunks.insert(base, bytes);
        }
        _ => part[1] += held(v.as_ptr() as *const u8, want),
    }
}

/// A shared list (a decision's actions): requested bytes once per distinct list.
fn shared_part<T: Copy>(v: &SharedSeq<T>, part: &mut [usize; 2], chunks: &mut HashMap<usize, usize>, lists: &mut std::collections::HashSet<(usize, usize)>) {
    match (v.placement(), v.chunk_bytes()) {
        (Some(place), Some(bytes)) => {
            if lists.insert(place) {
                part[0] += v.len() * std::mem::size_of::<T>();
            }
            chunks.insert(place.0, bytes);
        }
        _ => {
            part[0] += v.len() * std::mem::size_of::<T>();
            part[1] += v.len() * std::mem::size_of::<T>();
        }
    }
}

fn box_part<T>(b: &NodeBox<T>, part: &mut [usize; 2], chunks: &mut HashMap<usize, usize>) {
    part[0] += std::mem::size_of::<T>();
    match (b.placement(), b.chunk_bytes()) {
        (Some((base, _)), Some(bytes)) => {
            chunks.insert(base, bytes);
        }
        _ => part[1] += held(&**b as *const T as *const u8, std::mem::size_of::<T>()),
    }
}

fn row_part(r: &Row<f32>, part: &mut [usize; 2], blocks: &mut HashMap<usize, usize>) {
    part[0] += r.len() * 4;
    if let Some((ptr, bytes)) = r.block_raw() {
        // An arena block is mapped from the OS (whole pages) or, when small, from the allocator.
        if blocks.insert(ptr as usize, bytes).is_none() {
            part[1] += bytes;
        }
    }
}

fn walk(n: &Node, t: &mut Tally) {
    match n {
        Node::Action(a) => {
            t.action += 1;
            box_part::<ActionNode>(a, &mut t.node_box, &mut t.chunks);
            seq_part(&a.children, &mut t.children, &mut t.chunks);
            shared_part(&a.actions, &mut t.actions, &mut t.chunks, &mut t.lists);
            let [b0, b1] = &mut t.blocks;
            row_part(&a.regrets, &mut t.regrets, b0);
            row_part(&a.strat_sum, &mut t.strat_sum, b1);
            a.children.iter().for_each(|c| walk(c, t));
        }
        Node::Chance(c) => {
            t.chance += 1;
            box_part::<ChanceNode>(c, &mut t.node_box, &mut t.chunks);
            seq_part(&c.children, &mut t.children, &mut t.chunks);
            seq_part(&c.cards, &mut t.board, &mut t.chunks);
            seq_part(&c.mirrors, &mut t.board, &mut t.chunks);
            c.children.iter().for_each(|x| walk(x, t));
        }
        _ => t.terminal += 1,
    }
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or_else(|| "flop_srp20".into());
    let (board, bets): (&str, &[f64]) = match name.as_str() {
        "flop_srp20" => ("Kh7d2c", &[33.0, 75.0]),
        "flop_small" => ("Kh7d2c", &[75.0]),
        "turn_srp" => ("Kh7d2c5s", &[33.0, 75.0]),
        _ => panic!("spot"),
    };
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: if name == "turn_srp" { 2000.0 } else { 3500.0 },
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
    };
    let o = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
    let i = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
    let g = Game::with_options(cfg, [&o, &i], BuildOptions::default()).unwrap();
    let mut t = Tally::default();
    walk(&g.root, &mut t);
    let mb = |x: usize| x as f64 / (1 << 20) as f64;
    println!("{name}: {} decisions, {} chance, {} terminals; size_of ActionNode {} B, ChanceNode {} B, Node {} B", t.action, t.chance, t.terminal, std::mem::size_of::<ActionNode>(), std::mem::size_of::<ChanceNode>(), std::mem::size_of::<Node>());
    for (part, [want, got]) in [("node bodies", t.node_box), ("children", t.children), ("actions", t.actions), ("chance cards", t.board), ("regrets", t.regrets), ("strat_sum", t.strat_sum)] {
        println!("  {part:12} requested {:8.1} MB, held outside the node arena {:8.1} MB", mb(want), mb(got));
    }
    let arena: usize = t.chunks.values().sum();
    let meta_want = t.node_box[0] + t.children[0] + t.actions[0] + t.board[0];
    println!("  node arena: {} chunk(s), {:.1} MB held for {:.1} MB of node metadata (+{:.1} %)", t.chunks.len(), mb(arena), mb(meta_want), 100.0 * (arena as f64 / meta_want.max(1) as f64 - 1.0));
    println!("  arena blocks: regrets {}, strategy sums {}", t.blocks[0].len(), t.blocks[1].len());
    let total: usize = arena + [t.node_box, t.children, t.actions, t.board, t.regrets, t.strat_sum].iter().map(|x| x[1]).sum::<usize>();
    println!("  total held {:.1} MB, of which regrets + strategy sums {:.1} MB, node metadata {:.1} MB", mb(total), mb(t.regrets[1] + t.strat_sum[1]), mb(total - t.regrets[1] - t.strat_sum[1]));
}
