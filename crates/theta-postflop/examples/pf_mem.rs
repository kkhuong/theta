//! Where a built tree's memory goes (stream W29, results/pf_perf_2026-12-15): node counts, the
//! solver storage, and the bytes the allocator actually gives each part (`malloc_size` on macOS,
//! the requested size elsewhere). Regrets and strategy sums are rows of the tree's arenas
//! (stream W31, `theta_postflop::arena`): their held bytes are the arenas' blocks (whole pages),
//! each counted once.
//!
//!   cargo run --release -p theta-postflop --example pf_mem -- [flop_srp20|turn_srp|flop_small]

use std::collections::HashMap;

use theta_postflop::arena::Row;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{ActionNode, ChanceNode, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

#[cfg(target_os = "macos")]
extern "C" {
    fn malloc_size(ptr: *const std::ffi::c_void) -> usize;
}

/// Bytes the allocator holds for a heap block of `want` bytes at `ptr`.
fn held(ptr: *const u8, want: usize) -> usize {
    if want == 0 {
        return 0;
    }
    #[cfg(target_os = "macos")]
    unsafe {
        malloc_size(ptr as *const std::ffi::c_void)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ptr;
        want
    }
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
}

fn vec_part<T>(v: &Vec<T>, part: &mut [usize; 2]) {
    let want = v.capacity() * std::mem::size_of::<T>();
    part[0] += want;
    part[1] += held(v.as_ptr() as *const u8, want);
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
            let b: &ActionNode = a;
            t.node_box[0] += std::mem::size_of::<ActionNode>();
            t.node_box[1] += held(b as *const ActionNode as *const u8, std::mem::size_of::<ActionNode>());
            vec_part(&a.children, &mut t.children);
            vec_part(&a.actions, &mut t.actions);
            vec_part(&a.board, &mut t.board);
            let [b0, b1] = &mut t.blocks;
            row_part(&a.regrets, &mut t.regrets, b0);
            row_part(&a.strat_sum, &mut t.strat_sum, b1);
            a.children.iter().for_each(|c| walk(c, t));
        }
        Node::Chance(c) => {
            t.chance += 1;
            let b: &ChanceNode = c;
            t.node_box[0] += std::mem::size_of::<ChanceNode>();
            t.node_box[1] += held(b as *const ChanceNode as *const u8, std::mem::size_of::<ChanceNode>());
            vec_part(&c.children, &mut t.children);
            vec_part(&c.board, &mut t.board);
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
    let sizes = StreetSizes { bet: bets.to_vec(), raise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: if name == "turn_srp" { 2000.0 } else { 3500.0 },
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
    };
    let o = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
    let i = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
    let g = Game::with_options(cfg, [&o, &i], BuildOptions::default()).unwrap();
    let mut t = Tally::default();
    walk(&g.root, &mut t);
    let mb = |x: usize| x as f64 / (1 << 20) as f64;
    println!("{name}: {} decisions, {} chance, {} terminals; size_of ActionNode {} B, ChanceNode {} B, Node {} B", t.action, t.chance, t.terminal, std::mem::size_of::<ActionNode>(), std::mem::size_of::<ChanceNode>(), std::mem::size_of::<Node>());
    for (part, [want, got]) in [("node boxes", t.node_box), ("children", t.children), ("actions", t.actions), ("board", t.board), ("regrets", t.regrets), ("strat_sum", t.strat_sum)] {
        println!("  {part:10} requested {:8.1} MB, held {:8.1} MB (+{:.1} %)", mb(want), mb(got), 100.0 * (got as f64 / want.max(1) as f64 - 1.0));
    }
    println!("  arena blocks: regrets {}, strategy sums {}", t.blocks[0].len(), t.blocks[1].len());
    let total: usize = [t.node_box, t.children, t.actions, t.board, t.regrets, t.strat_sum].iter().map(|x| x[1]).sum();
    println!("  total held {:.1} MB, of which regrets + strategy sums {:.1} MB", mb(total), mb(t.regrets[1] + t.strat_sum[1]));
}
