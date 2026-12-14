//! Per-iteration timing of hiros (theta-postflop `Game::iterate`) vs postflop-solver on the theta-check spots.
//! Same spot construction as crates/theta-check/src/main.rs.
//!   perfbench <hiros|pf|pfc> <spot> <iters> [expl]
use std::time::Instant;

use postflop_solver as pf;
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn spot(name: &str) -> (&'static str, i32, i32, &'static [f64]) {
    match name {
        "flop_srp20" => ("Kh7d2c", 1000, 3500, &[33.0, 75.0]),
        // smaller flop tree for profiling under memory pressure: one bet size + all-in
        "flop_small" => ("Kh7d2c", 1000, 3500, &[75.0]),
        "turn_srp" => ("Kh7d2c5s", 1000, 2000, &[33.0, 75.0]),
        "river_srp" => ("Kh7d2c5s9h", 1000, 2000, &[33.0, 75.0]),
        _ => panic!("spot"),
    }
}

#[derive(Default, Debug)]
struct Stats {
    action: [usize; 3],
    chance: [usize; 3],
    fold: [usize; 3],
    showdown: usize,
    entries: [usize; 3],
    act_hist: [usize; 8],
}

fn walk(n: &Node, s: &mut Stats, flop_len: usize) {
    match n {
        Node::Action(a) => {
            let st = a.board.len() - 3;
            s.action[st] += 1;
            s.entries[st] += a.regrets.len();
            s.act_hist[a.actions.len().min(7)] += 1;
            for c in &a.children {
                walk(c, s, flop_len);
            }
        }
        Node::Chance(c) => {
            s.chance[c.board.len() - 3] += 1;
            for ch in &c.children {
                walk(ch, s, flop_len);
            }
        }
        Node::Fold { .. } => s.fold[0] += 1,
        Node::Showdown { .. } => s.showdown += 1,
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mode = a[1].as_str();
    let (board, pot, stack, BETS) = spot(&a[2]);
    #[allow(non_snake_case)] let _ = BETS;
    let iters: u32 = a[3].parse().unwrap();
    let do_expl = a.get(4).map(|s| s == "expl").unwrap_or(false);
    let threads = rayon::current_num_threads();
    let t_build = Instant::now();
    match mode {
        "hiros" | "href" | "hirosc" | "v4" => {
            let sizes = StreetSizes { bet: BETS.to_vec(), raise: vec![], donk: None, allin: true };
            let cfg = TreeConfig {
                board: parse_board(board).unwrap(),
                pot: pot as f64,
                eff_stack: stack as f64,
                sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
                cap: 2,
                allin_threshold: 0.0,
                caps: Default::default(),
                chip_unit: 1.0,
            };
            let (ro, ri) = (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap());
            let mut g = if mode == "hirosc" { Game::new_compressed(cfg, [&ro, &ri]).unwrap() } else { Game::new(cfg, [&ro, &ri]).unwrap() };

            println!("build {:.2}s threads {threads}", t_build.elapsed().as_secs_f64());
            let mut s = Stats::default();
            walk(&g.root, &mut s, 3);
            println!("hands oop {} ip {}  size_of Node {} ActionNode {} ChanceNode {}", g.t.hands[0].len(), g.t.hands[1].len(), std::mem::size_of::<Node>(), std::mem::size_of::<theta_postflop::tree::ActionNode>(), std::mem::size_of::<theta_postflop::tree::ChanceNode>());
            println!("{s:?}");
            println!("strategy f32 entries {} -> regrets+strat_sum {:.1} MB", s.entries.iter().sum::<usize>(), g.memory_bytes() as f64 / 1e6);
            let mut times = vec![];
            let c0 = cpu_secs();
            for _ in 0..iters {
                let t = Instant::now();
                if mode == "href" { g.iterate_reference() } else if mode == "v4" { g.iterate_v4_small() } else { g.iterate() }
                times.push(t.elapsed().as_secs_f64());
            }
            report(&times);
            println!("cpu {:.3}s per iter", (cpu_secs() - c0) / iters.max(1) as f64);
            if do_expl {
                let t = Instant::now();
                let e = g.exploitability().0;
                let t2 = Instant::now();
                let e2 = g.exploitability_fast().0;
                println!("exploitability_fast {:.4}% pot in {:.3}s", 100.0 * e2 / pot as f64, t2.elapsed().as_secs_f64());
                println!("exploitability {:.4}% pot in {:.3}s", 100.0 * e / pot as f64, t.elapsed().as_secs_f64());
            }
        }
        "pf" | "pfc" => {
            let sizes = pf::BetSizeOptions::try_from((BETS.iter().map(|b| format!("{b}%")).chain(["a".to_string()]).collect::<Vec<_>>().join(",").as_str(), "a")).unwrap();
            let b: Vec<&str> = (0..board.len() / 2).map(|i| &board[2 * i..2 * i + 2]).collect();
            let (state, turn, river) = match b.len() {
                3 => (pf::BoardState::Flop, pf::NOT_DEALT, pf::NOT_DEALT),
                4 => (pf::BoardState::Turn, pf::card_from_str(b[3]).unwrap(), pf::NOT_DEALT),
                _ => (pf::BoardState::River, pf::card_from_str(b[3]).unwrap(), pf::card_from_str(b[4]).unwrap()),
            };
            let card_config = pf::CardConfig {
                range: [BB_DEF.parse().unwrap(), BTN_OPEN.parse().unwrap()],
                flop: pf::flop_from_str(&b[..3].concat()).unwrap(),
                turn,
                river,
            };
            let tree_config = pf::TreeConfig {
                initial_state: state,
                starting_pot: pot,
                effective_stack: stack,
                rake_rate: 0.0,
                rake_cap: 0.0,
                flop_bet_sizes: [sizes.clone(), sizes.clone()],
                turn_bet_sizes: [sizes.clone(), sizes.clone()],
                river_bet_sizes: [sizes.clone(), sizes],
                turn_donk_sizes: None,
                river_donk_sizes: None,
                add_allin_threshold: 0.0,
                force_allin_threshold: 0.0,
                merging_threshold: 0.0,
            };
            let tree = pf::ActionTree::new(tree_config).unwrap();
            let mut g = pf::PostFlopGame::with_config(card_config, tree).unwrap();
            let (m, mc) = g.memory_usage();
            g.allocate_memory(mode == "pfc");
            println!("build {:.2}s threads {threads}", t_build.elapsed().as_secs_f64());
            println!("hands oop {} ip {}", g.private_cards(0).len(), g.private_cards(1).len());
            println!("pf memory_usage: uncompressed {:.1} MB, compressed {:.1} MB", m as f64 / 1e6, mc as f64 / 1e6);
            let mut times = vec![];
            let c0 = cpu_secs();
            for it in 0..iters {
                let t = Instant::now();
                pf::solve_step(&g, it);
                times.push(t.elapsed().as_secs_f64());
            }
            report(&times);
            println!("cpu {:.3}s per iter", (cpu_secs() - c0) / iters.max(1) as f64);
            if do_expl {
                let t = Instant::now();
                let e = pf::compute_exploitability(&g);
                println!("exploitability {:.4}% pot in {:.3}s", 100.0 * e as f64 / pot as f64, t.elapsed().as_secs_f64());
            }
        }
        _ => panic!("mode"),
    }
}

fn cpu_secs() -> f64 {
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut r) };
    let tv = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 * 1e-6;
    tv(r.ru_utime) + tv(r.ru_stime)
}

fn report(t: &[f64]) {
    let n = t.len();
    let mut s = t.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let tail = if n > 2 { &t[2..] } else { t };
    println!(
        "iters {n}  first {:.3}s  median {:.3}s  min {:.3}s  mean(after 2) {:.3}s  total {:.2}s",
        t[0], s[n / 2], s[0], tail.iter().sum::<f64>() / tail.len() as f64, t.iter().sum::<f64>()
    );
    println!("per-iter: {}", t.iter().map(|x| format!("{x:.3}")).collect::<Vec<_>>().join(" "));
}
