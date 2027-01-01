//! Warm start from a coarse solve (`theta_postflop::warm`): the mapping on small trees, every storage, and the
//! differential check that a warm-started solve reaches the cold solve's answer within the exploitability target.

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::{average, BuildOptions};
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::warm::{coarse_config, transfer, Method, WarmOptions};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn cfg(board: &str, bets: &[f64], raises: &[f64]) -> TreeConfig {
    let s = StreetSizes { bet: bets.to_vec(), raise: raises.to_vec(), reraise: vec![], donk: None, allin: true };
    TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: 2000.0,
        sizes: [[s.clone(), s.clone(), s.clone()], [s.clone(), s.clone(), s]],
        cap: 3,
        ..Default::default()
    }
}

fn ranges() -> [Range; 2] {
    [Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap()]
}

#[derive(Clone, Copy, PartialEq)]
enum Storage {
    F32,
    Sixteen,
    LowMemory,
    Compact,
}

fn build(c: &TreeConfig, storage: Storage, isomorphic: bool) -> Game {
    let r = ranges();
    let make = || Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: storage == Storage::Sixteen, isomorphic }).unwrap();
    let li = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
    match storage {
        Storage::LowMemory => {
            let mut g = theta_postflop::tree::build_without_sums(make);
            g.set_kernel_options(li);
            g
        }
        Storage::Compact => {
            let mut g = theta_postflop::tree::build_compact(make);
            g.set_kernel_options(li);
            g
        }
        _ => make(),
    }
}

/// Iterate (checks every 10) until the exploitability is at most `pct` % of the pot; the iterations.
fn solve(g: &mut Game, pct: f64) -> u32 {
    let target = pct / 100.0 * g.cfg.pot;
    let mut it = 0;
    loop {
        for _ in 0..10 {
            g.iterate();
        }
        it += 10;
        if g.exploitability_fast().0 <= target || it >= 3000 {
            return it;
        }
    }
}

fn pct(g: &Game) -> f64 {
    g.exploitability_fast().0 / g.cfg.pot * 100.0
}

/// The root decision's rows: regrets and sums as f32 (any storage).
fn root_rows(g: &Game) -> (usize, Vec<f32>) {
    match &g.root {
        Node::Action(a) => (a.actions.len(), a.sums().into_owned()),
        _ => panic!("root is a decision"),
    }
}

/// The root's range-weighted action frequencies (average strategy, or the last iterate).
fn root_freqs(g: &Game) -> Vec<f64> {
    let Node::Action(a) = &g.root else { panic!("root is a decision") };
    let n = g.t.hands[a.player].len();
    let s = average(&a.sums(), a.actions.len(), n);
    let w = &g.t.weights[a.player];
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    (0..a.actions.len()).map(|k| (0..n).map(|h| s[k * n + h] as f64 * w[h] as f64).sum::<f64>() / tw).collect()
}

#[test]
fn identity_transfer_keeps_the_answer() {
    // The same tree on both sides: every decision maps to itself, every number is copied (weight 1).
    for storage in [Storage::F32, Storage::Sixteen, Storage::LowMemory, Storage::Compact] {
        let c = cfg("Kh7d2c5s9h", &[33.0, 75.0], &[60.0]);
        let mut coarse = build(&c, storage, true);
        solve(&mut coarse, 1.0);
        let before = pct(&coarse);
        let ev = coarse.ev_fast();
        let mut fine = build(&c, storage, true);
        let rep = transfer(&mut coarse, &mut fine, &WarmOptions { method: Method::Regrets, weight: 1.0, sums: true, split: true, ..Default::default() }).unwrap();
        assert_eq!(rep.mapped, rep.decisions);
        assert_eq!(rep.actions_near + rep.actions_cold, 0);
        assert_eq!(rep.iteration, coarse.iteration);
        let after = pct(&fine);
        let ev2 = fine.ev_fast();
        // f32 rows are copied bit for bit; 16-bit and 8-bit rows decode and encode again (the same codes for 16-bit,
        // unbiased rounding for 8-bit): the answer within rounding.
        let tol = match storage {
            Storage::F32 | Storage::LowMemory => 1e-9,
            Storage::Sixteen => 1e-6,
            Storage::Compact => 0.05,
        };
        assert!((after - before).abs() <= tol * before.max(1.0), "{before} -> {after}");
        for p in 0..2 {
            assert!((ev[p] - ev2[p]).abs() <= tol.max(1e-9) * 1000.0, "ev {:?} -> {:?}", ev, ev2);
        }
        if storage == Storage::F32 {
            assert_eq!(root_rows(&coarse), root_rows(&fine));
        }
    }
}

#[test]
fn new_sizes_share_the_nearest_coarse_size() {
    // Coarse river: bet 75 % and all-in; fine: 33 / 75 / 125 % and all-in. The three sized bets map to the coarse
    // 75 % and share its numbers; check and all-in map to themselves.
    let mut coarse = build(&cfg("Kh7d2c5s9h", &[75.0], &[]), Storage::F32, true);
    solve(&mut coarse, 1.0);
    let mut fine = build(&cfg("Kh7d2c5s9h", &[33.0, 75.0, 125.0], &[]), Storage::F32, true);
    let rep = transfer(&mut coarse, &mut fine, &WarmOptions { method: Method::Regrets, weight: 1.0, sums: true, split: true, ..Default::default() }).unwrap();
    assert!(rep.actions_near > 0);
    let (Node::Action(c), Node::Action(f)) = (&coarse.root, &fine.root) else { panic!() };
    let n = coarse.t.hands[0].len();
    assert_eq!((c.actions.len(), f.actions.len()), (3, 5)); // check, b75, allin / check, b33, b75, b125, allin
    let row = |r: &[f32], i: usize| r[i * n..(i + 1) * n].to_vec();
    assert_eq!(row(&f.regrets, 0), row(&c.regrets, 0));
    assert_eq!(row(&f.strat_sum, 4), row(&c.strat_sum, 2));
    // x times the share 1/3 (f32): within a rounding of x / 3.
    let close = |a: Vec<f32>, b: Vec<f32>| a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-6 * y.abs().max(1e-3));
    for i in 1..4 {
        assert!(close(row(&f.regrets, i), row(&c.regrets, 1).iter().map(|x| x / 3.0).collect()), "regrets of action {i}");
        assert!(close(row(&f.strat_sum, i), row(&c.strat_sum, 1).iter().map(|x| x / 3.0).collect()), "sums of action {i}");
    }
    // The root's starting average: check and all-in as the coarse answer, the bets split.
    let (cf, ff) = (root_freqs(&coarse), root_freqs(&fine));
    assert!((cf[0] - ff[0]).abs() < 1e-6 && (cf[2] - ff[4]).abs() < 1e-6);
    assert!((cf[1] - (ff[1] + ff[2] + ff[3])).abs() < 1e-6);
    // Without the split (the default), each mapped size takes the coarse size's whole regret.
    let want = row(&c.regrets, 1);
    let mut fine = build(&cfg("Kh7d2c5s9h", &[33.0, 75.0, 125.0], &[]), Storage::F32, true);
    let o = WarmOptions { method: Method::Regrets, weight: 1.0, sums: true, split: false, ..Default::default() };
    transfer(&mut coarse, &mut fine, &o).unwrap();
    let Node::Action(f) = &fine.root else { panic!() };
    for i in 1..4 {
        assert_eq!(row(&f.regrets, i), want);
    }
}

#[test]
fn every_storage_pair_maps() {
    // Coarse and fine in different storages, and a reduced (isomorphic) coarse into a full fine tree.
    let fine_cfg = cfg("Qh9h4h2d", &[33.0, 75.0], &[60.0]);
    let coarse_cfg = coarse_config(&fine_cfg, 1);
    assert_ne!(coarse_cfg, fine_cfg);
    for (cs, fs, iso) in [
        (Storage::F32, Storage::Sixteen, true),
        (Storage::Sixteen, Storage::F32, true),
        (Storage::LowMemory, Storage::Compact, true),
        (Storage::F32, Storage::F32, false),
        (Storage::Compact, Storage::LowMemory, true),
    ] {
        let mut coarse = build(&coarse_cfg, cs, true);
        solve(&mut coarse, 2.0);
        let mut fine = build(&fine_cfg, fs, iso);
        let rep = transfer(&mut coarse, &mut fine, &WarmOptions::default()).unwrap();
        assert!(rep.mapped > 0 && rep.entries > 0, "{rep:?}");
        assert!(pct(&fine).is_finite());
        let it = solve(&mut fine, 0.5);
        assert!(it < 3000 && pct(&fine) <= 0.5, "storage pair did not converge");
    }
}

#[test]
fn strategy_method_starts_from_the_coarse_answer() {
    // Brown & Sandholm's strategy-based form: one iteration from the mapped answer, weighted as `equivalent`
    // iterations; the clock there. f32 and compact (DCFR+, no sums).
    for storage in [Storage::F32, Storage::Compact] {
        let fine_cfg = cfg("Kh7d2c5s9h", &[33.0, 75.0, 125.0], &[60.0]);
        let mut coarse = build(&coarse_config(&fine_cfg, 1), storage, true);
        solve(&mut coarse, 1.0);
        let mut fine = build(&fine_cfg, storage, true);
        let o = WarmOptions { method: Method::Strategy, equivalent: 3, ..Default::default() };
        let rep = transfer(&mut coarse, &mut fine, &o).unwrap();
        assert_eq!((rep.iteration, fine.iteration), (3, 3));
        assert!(pct(&fine).is_finite());
        assert!(solve(&mut fine, 0.3) < 3000 && pct(&fine) <= 0.3);
    }
    let mut coarse = build(&coarse_config(&cfg("Kh7d2c5s9h", &[33.0, 75.0], &[]), 1), Storage::F32, true);
    solve(&mut coarse, 1.0);
    let mut fine = build(&cfg("Kh7d2c5s9h", &[33.0, 75.0], &[]), Storage::F32, true);
    assert!(transfer(&mut coarse, &mut fine, &WarmOptions { method: Method::Strategy, equivalent: 0, ..Default::default() }).is_err());
}

#[test]
fn refuses_other_spots_and_used_games() {
    let c = cfg("Kh7d2c5s9h", &[75.0], &[]);
    let mut coarse = build(&c, Storage::F32, true);
    let mut fine = build(&cfg("Kh7d2c5s9h", &[33.0, 75.0], &[]), Storage::F32, true);
    assert!(transfer(&mut coarse, &mut fine, &WarmOptions::default()).is_err(), "an unsolved coarse game");
    solve(&mut coarse, 2.0);
    let mut other = build(&cfg("Kh7d2c5s8h", &[33.0, 75.0], &[]), Storage::F32, true);
    assert!(transfer(&mut coarse, &mut other, &WarmOptions::default()).is_err(), "another board");
    fine.iterate();
    assert!(transfer(&mut coarse, &mut fine, &WarmOptions::default()).is_err(), "a fine game that iterated");
    let mut fresh = build(&cfg("Kh7d2c5s9h", &[33.0, 75.0], &[]), Storage::F32, true);
    assert!(transfer(&mut coarse, &mut fresh, &WarmOptions { method: Method::Regrets, weight: 0.0, sums: true, ..Default::default() }).is_err(), "weight 0");
}

#[test]
fn warm_solve_reaches_the_cold_answer() {
    // The differential check: on a turn and a river, the warm-started solve and the cold solve both reach the target
    // (measured exactly on the fine tree), their game values agree within the two exploitabilities, and the root's
    // frequencies agree within a few points (both are approximate equilibria of the same game).
    for (board, target) in [("Kh7d2c5s", 0.3), ("Kh7d2c5s9h", 0.1)] {
        let fine_cfg = cfg(board, &[25.0, 50.0, 75.0, 125.0], &[50.0, 100.0]);
        let mut cold = build(&fine_cfg, Storage::F32, true);
        solve(&mut cold, target);
        let mut coarse = build(&coarse_config(&fine_cfg, 1), Storage::F32, true);
        solve(&mut coarse, 2.0 * target);
        let mut warm = build(&fine_cfg, Storage::F32, true);
        transfer(&mut coarse, &mut warm, &WarmOptions::default()).unwrap();
        solve(&mut warm, target);
        let (ec, ew) = (pct(&cold), pct(&warm));
        assert!(ec <= target && ew <= target, "{board}: cold {ec} warm {ew}");
        let (vc, vw) = (cold.ev_fast(), warm.ev_fast());
        let bound = (ec + ew) / 100.0 * 1000.0;
        for p in 0..2 {
            assert!((vc[p] - vw[p]).abs() <= bound, "{board}: player {p} value {} vs {} (bound {bound})", vc[p], vw[p]);
        }
        let (fc, fw) = (root_freqs(&cold), root_freqs(&warm));
        for (a, b) in fc.iter().zip(&fw) {
            assert!((a - b).abs() < 0.05, "{board}: root {fc:?} vs {fw:?}");
        }
    }
}

/// The GPU (feature `gpu`, macOS) continues a warm-started game as the CPU does: the coarse game reduced
/// (isomorphic) and solved on the CPU, the full tree (as the GPU builds it) warm-started from it, then the same
/// iterations on each device. f32 (DCFR): exploitability and values agree to float noise after 10 and 60 iterations.
/// The low-memory last iterate (DCFR+) amplifies float noise as it goes (a cold start's CPU and GPU differ by 1.3 chips
/// of a 1,000 pot after 60 iterations on this tree): the same after 10, within 0.5 % of the pot after 60.
#[cfg(all(feature = "gpu", target_os = "macos"))]
#[test]
fn gpu_continues_a_warm_start() {
    use theta_postflop::gpu::GpuSolver;
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    for storage in [Storage::F32, Storage::LowMemory] {
        let fine_cfg = cfg("Qh9h4h2d", &[33.0, 75.0], &[60.0]);
        let mut coarse = build(&coarse_config(&fine_cfg, 1), storage, true);
        solve(&mut coarse, 2.0);
        for (n, tol) in [(10u32, 2e-3), (60, if storage == Storage::F32 { 2e-3 } else { 5e-3 })] {
            let (mut cpu, mut gpu_game) = (build(&fine_cfg, storage, false), build(&fine_cfg, storage, false));
            transfer(&mut coarse, &mut cpu, &WarmOptions::default()).unwrap();
            transfer(&mut coarse, &mut gpu_game, &WarmOptions::default()).unwrap();
            let start = cpu.iteration;
            for _ in 0..n {
                cpu.iterate();
            }
            let mut gpu = GpuSolver::new(&mut gpu_game).unwrap();
            theta_postflop::gpu_commands::in_commands(n, |n| gpu.iterate(n)).unwrap();
            gpu.finish(&mut gpu_game).unwrap();
            assert_eq!(gpu_game.iteration, start + n);
            let (ec, eg) = (cpu.exploitability_fast().0, gpu_game.exploitability_fast().0);
            let (vc, vg) = (cpu.ev_fast(), gpu_game.ev_fast());
            let tol = tol * cpu.cfg.pot;
            assert!((ec - eg).abs() < tol, "{n} iterations: exploitability {ec} vs {eg}");
            assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "{n} iterations: {vc:?} vs {vg:?}");
        }
    }
}
