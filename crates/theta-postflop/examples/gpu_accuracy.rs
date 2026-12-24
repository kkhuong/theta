//! Long 2-way solves on the GPU (CubeCL) against the CPU's of the same game, everything measured on the CPU
//! (results/gpu_speed_2026-12-24, the review): exploitability at checkpoints, then the answer of a suit-reduced tree written
//! out on the full tree and measured there (its true gain), and how far twin hands (equal but for swapped suits) end apart.
//!
//! `cargo run --release -p theta-postflop --features gpu-cubecl[,gpu-cubecl-cuda] --example gpu_accuracy -- CASE...`
//! CASE: BOARD/STORAGE/PAYOFF/TREE, e.g. `Ah9h5h2h/f32/plain/iso`. STORAGE: f32 | li (low_memory) | compact | 16.
//! PAYOFF: plain | lock (the first two decisions) | rake (5 %, capped at 3 % of the pot) | icm (three left) | bunch (exact, two
//! folded players). TREE: iso | full. `ITERS` (200,500,1000): the checkpoints. `CPU=0`: the GPU alone. `MENU=small`: one bet a
//! street and no raise (flops). JSON lines, exploitability in % of the pot (ICM: in the payoffs' unit x 1000). No ante: dead
//! money of 1000 chips in the pot, `STACK` (2500) behind.

use theta_postflop::cards::parse_board;
use theta_postflop::gpu_cubecl::{device, CubeclSolver};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{live_pairs, Node};
use theta_postflop::{Game, StreetSizes, TreeConfig};

const OOP: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const IP: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn game(board: &str, storage: &str, payoff: &str, iso: bool) -> Game {
    let small = std::env::var("MENU").is_ok_and(|v| v == "small");
    let stack: f64 = std::env::var("STACK").map_or(2500.0, |v| v.parse().expect("STACK: chips"));
    let sizes = StreetSizes { bet: if small { vec![75.0] } else { vec![33.0, 75.0] }, raise: if small { vec![] } else { vec![60.0] }, reraise: vec![], donk: None, allin: !small };
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 1000.0, eff_stack: stack, cap: if small { 1 } else { 2 }, ..Default::default() };
    cfg.sizes.iter_mut().flatten().for_each(|s| *s = sizes.clone());
    let r = [Range::parse(OOP).unwrap(), Range::parse(IP).unwrap()];
    let build = || Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == "16", isomorphic: iso }).unwrap();
    let mut g = match storage {
        "li" => theta_postflop::tree::build_without_sums(build),
        "compact" => theta_postflop::tree::build_compact_with(theta_postflop::tree::CompactLevers::ON, build),
        _ => build(),
    };
    if storage == "li" || storage == "compact" {
        use theta_postflop::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
    }
    match payoff {
        "rake" => (g.rake_fraction, g.rake_cap) = (0.05, 30.0),
        "icm" => g.set_icm([stack + 1000.0; 2], &[2000.0], &[50.0, 30.0, 20.0]).unwrap(),
        "bunch" => {
            use theta_postflop::bunching::{Bunching, BunchingMethod};
            let folds = ["22+,A2s+,K8s+,Q9s+,J9s+,T9s,98s,87s,76s,65s,A8o+,KTo+,QJo", "22+,A2s+,K9s+,Q9s+,J9s+,T9s,98s,87s,A9o+,KJo+"].map(|r| Range::parse(r).unwrap());
            g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        }
        // OOP checks 60 % of the time with every hand; IP checks back every hand it holds.
        "lock" => {
            for (path, first) in [("r:0", 0.6f32), ("r:0:c", 1.0)] {
                let (p, st) = g.strategy_at(path).unwrap();
                let n = g.t.hands[p].len();
                let rest = (1.0 - first) / (st.len() / n - 1).max(1) as f32;
                let row: Vec<f32> = (0..st.len()).map(|e| if e / n == 0 { first } else { rest }).collect();
                g.lock_strategy(path, &row, None).unwrap();
            }
        }
        _ => {}
    }
    g
}

/// Exploitability as printed: % of the pot, or ICM payoff units x 1000.
fn gain(g: &Game) -> f64 {
    let e = g.exploitability_fast().0;
    if g.payoff.is_some() { 1000.0 * e } else { 100.0 * e / g.cfg.pot }
}

/// Twin hands' average strategies at every f32 decision whose board keeps the swap: the largest difference (often a hand that
/// hardly gets there), and the mean difference weighted by how much each hand gets there (its strategy sums; not for a
/// game without them).
fn twins(g: &Game) -> (f32, f64) {
    let mut worst = 0.0f32;
    let (mut sum, mut mass) = (0.0f64, 0.0f64);
    let mut st = vec![&g.root];
    while let Some(n) = st.pop() {
        match n {
            Node::Action(a) => {
                let (hands, na) = (g.t.hands[a.player].len(), a.actions.len());
                let row = if a.strat_sum.is_empty() { &a.regrets } else { &a.strat_sum };
                if row.len() == na * hands {
                    let p = |h: usize, x: usize| -> f32 {
                        let t: f32 = (0..na).map(|b| row[b * hands + h].max(0.0)).sum();
                        if t > 0.0 { row[x * hands + h].max(0.0) / t } else { 1.0 / na as f32 }
                    };
                    let live = live_pairs(&a.board[g.t.root_cards..], &g.t.sym);
                    for (k, _) in live.iter().enumerate().filter(|x| *x.1) {
                        let Some(pm) = g.t.suit_perm[a.player].get(k).and_then(|x| x.as_ref()) else { continue };
                        for (h, &tw) in pm.iter().enumerate() {
                            let d = (0..na).map(|x| (p(h, x) - p(tw as usize, x)).abs()).fold(0.0, f32::max);
                            worst = worst.max(d);
                            let w: f64 = (0..na).map(|b| row[b * hands + h].max(0.0) as f64).sum();
                            sum += w * d as f64;
                            mass += w;
                        }
                    }
                }
                st.extend(a.children.iter());
            }
            Node::Chance(c) => st.extend(c.built_children().iter()),
            _ => {}
        }
    }
    (worst, if mass > 0.0 { sum / mass } else { 0.0 })
}

fn main() {
    let at: Vec<u32> = std::env::var("ITERS").unwrap_or("200,500,1000".into()).split(',').map(|x| x.parse().unwrap()).collect();
    for case in std::env::args().skip(1) {
        let c: Vec<&str> = case.split('/').collect();
        let [board, storage, payoff, tree] = c[..] else { panic!("{case}: BOARD/STORAGE/PAYOFF/TREE") };
        for on_gpu in [true, false] {
            if !on_gpu && std::env::var("CPU").is_ok_and(|v| v == "0") {
                continue;
            }
            let t0 = std::time::Instant::now();
            let mut g = game(board, storage, payoff, tree == "iso");
            let mut s = match on_gpu.then(|| CubeclSolver::new(device().unwrap().0, &mut g)).transpose() {
                Ok(s) => s,
                // The next case runs all the same (a game too big for the card must not spoil a smaller one after it).
                Err(e) => {
                    println!("{{\"case\":\"{case}\",\"on\":\"gpu\",\"error\":{e:?}}}");
                    continue;
                }
            };
            let kernel = s.as_ref().map_or("cpu".into(), |s| format!("flat {} hpt {} walks {:?} {}", s.shape().flat, s.shape().hpt, s.cut().walks, s.checks()));
            let (mut e, mut done) = (vec![], 0);
            for &n in &at {
                match &mut s {
                    Some(s) => {
                        if let Err(e) = s.iterate(n - done) {
                            println!("{{\"case\":\"{case}\",\"on\":\"gpu\",\"error_at_iterate\":{e:?}}}");
                            break;
                        }
                        s.sync_strategy_sums(&mut g).unwrap();
                        g.park_last_iterate();
                    }
                    None => (done..n).for_each(|_| g.iterate()),
                }
                done = n;
                e.push(format!("{:.4}", gain(&g)));
            }
            if e.len() < at.len() {
                continue;
            }
            if let Some(s) = s {
                s.finish(&mut g).unwrap();
                g.park_last_iterate();
            }
            let reduced = g.is_isomorphic();
            g.expand_isomorphic();
            let full = gain(&g);
            let tw = twins(&g);
            println!(
                "{{\"case\":\"{case}\",\"stack\":{},\"on\":\"{}\",\"kernel\":\"{kernel}\",\"iters\":{at:?},\"pct\":[{}],\"reduced\":{reduced},\"true_pct\":{full:.4},\"twins\":{:.6},\"twins_mean\":{:.7},\"secs\":{:.1}}}",
                g.cfg.eff_stack,
                if on_gpu { "gpu" } else { "cpu" },
                e.join(","),
                tw.0,
                tw.1,
                t0.elapsed().as_secs_f64()
            );
        }
    }
}
