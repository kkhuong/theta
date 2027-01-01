//! Tests of the breadth-first Metal kernel (`gpu.rs`), split out to keep that file under the size limit.

use super::*;
use crate::cards::parse_board;
use crate::range::Range;
use crate::tree::TreeConfig;

/// The GPU over the game's own arenas (no copies) gives the same bits as over copies, and the
/// game's rows are the GPU's without a write-back of the regrets.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn shared_arenas_match_copies_bit_for_bit() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let game = || {
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
        Game::with_options(cfg, [&r, &r], crate::solver::BuildOptions::default()).unwrap()
    };
    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }
    let (mut a, mut b) = (game(), game());
    let mut sa = GpuSolver::new(&mut a).unwrap();
    let mut sb = GpuSolver::new_with_copies(&mut b).unwrap();
    assert!(sa.is_shared() && !sb.is_shared());
    sa.iterate(30).unwrap();
    sb.iterate(30).unwrap();
    // Shared: the game already holds the GPU's numbers (only the iteration count is copied).
    let mut before = vec![];
    bits(&a.root, &mut before);
    sa.finish(&mut a).unwrap();
    let mut after = vec![];
    bits(&a.root, &mut after);
    assert_eq!(before, after);
    sb.finish(&mut b).unwrap();
    let mut copied = vec![];
    bits(&b.root, &mut copied);
    assert_eq!(after, copied);
    assert_eq!(a.exploitability_fast().0.to_bits(), b.exploitability_fast().0.to_bits());
    assert!(after.iter().any(|&x| x != 0));
}

/// Regret matching fused into the values pass (`set_fused_regret_matching`) gives the same bits as its own `rm` pass:
/// every regret and strategy sum after 30 iterations, on a river, a turn and a reduced (suit-isomorphic) two-tone
/// turn, the fusion switched on from the start and half-way.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn fused_regret_matching_gives_the_same_bits() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }
    for (board, iso) in [("Ks 7d 2c 5h 9s", false), ("Ks 7d 2c 5h", false), ("Kh 9h 5d 2d", true)] {
        let game = || {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,AhQh,9d8d").unwrap();
            Game::with_options(cfg, [&r, &r], crate::solver::BuildOptions { compressed: false, isomorphic: iso }).unwrap()
        };
        let run = |fuse_from: Option<u32>| {
            let mut g = game();
            let mut s = GpuSolver::new(&mut g).unwrap();
            match fuse_from {
                Some(k) => {
                    s.iterate(k).unwrap();
                    s.set_fused_regret_matching(true);
                    s.iterate(30 - k).unwrap();
                }
                None => s.iterate(30).unwrap(),
            }
            s.finish(&mut g).unwrap();
            let mut out = vec![];
            bits(&g.root, &mut out);
            out
        };
        let plain = run(None);
        assert!(plain.iter().any(|&x| x != 0));
        assert!(run(Some(0)) == plain, "{board}: fused from the start");
        assert!(run(Some(13)) == plain, "{board}: fused half-way");
    }
}

/// Profiling (a command buffer per phase) changes no bit and times every phase.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_profile_gives_the_same_bits() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }
    let run = |profile: bool| {
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,77,AK,KQ,QJ,T9s,A5s").unwrap();
        let mut g = Game::new(cfg, [&r, &r]).unwrap();
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        gpu.set_profile(profile);
        gpu.iterate(3).unwrap();
        gpu.write_back(&mut g);
        let mut b = vec![];
        bits(&g.root, &mut b);
        (b, gpu.profile())
    };
    let ((plain, none), (profiled, times)) = (run(false), run(true));
    assert!(none.is_none() && plain == profiled && !plain.is_empty());
    assert!(times.unwrap().iter().all(|t| t.is_finite() && *t > 0.0), "{times:?}");
}

/// The GPU loop tracks the CPU's fast DCFR: same exploitability and EV to float noise, on a
/// turn tree (chance node, all-in runouts) with rake.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_matches_the_cpu_kernel() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let game = || {
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
        let mut g = Game::new(cfg, [&r, &r]).unwrap();
        g.rake_fraction = 0.05;
        g.rake_cap = 3.0;
        g
    };
    for (ps, direct, tg) in [(true, false, true), (false, false, true), (false, false, false), (false, true, false)] {
        let (mut cpu, mut g) = (game(), game());
        for _ in 0..60 {
            cpu.iterate();
        }
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        gpu.set_prefix_terminals(ps);
        gpu.set_direct_terminals(direct);
        gpu.set_threadgroup_terminals(tg);
        gpu.iterate(25).unwrap();
        gpu.iterate(35).unwrap();
        gpu.write_back(&mut g);
        assert_eq!(g.iteration, 60);
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let tol = 2e-3 * cpu.cfg.pot;
        assert!((ec - eg).abs() < tol, "ps {ps} direct {direct} tg {tg}: exploitability {ec} vs {eg}");
        assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "ps {ps} direct {direct} tg {tg}: {vc:?} vs {vg:?}");
    }
}

/// The suit-isomorphic (reduced) tree on the GPU (the owner 2026-12-20: "let gpu have these savings too"): solved as
/// it is, the left-out cards read through their twins as the CPU does, it agrees with the CPU's reduced solve, the
/// CPU's full solve and the GPU's expanded solve (exploitability and both players' EVs within the GPU tolerance,
/// 2e-3 of the pot), and holds less GPU memory than the expanded tree. Paired rainbow and trips flops (all-in
/// runouts and a river bet), a paired rainbow flop of other ranks and a two-tone turn; f32 with sums and the
/// last-iterate mode (low_memory).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn reduced_trees_match_the_cpu_and_the_full_tree() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    use crate::solver::BuildOptions;
    let cfg = |board: &str| {
        let flop = board.len() == 6;
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 80.0 } else { 150.0 }, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        cfg
    };
    let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
    let make = |board: &str, isomorphic: bool, li: bool| {
        let build = || Game::with_options(cfg(board), [&range, &range], BuildOptions { compressed: false, isomorphic }).unwrap();
        let mut g = if li { crate::tree::build_without_sums(build) } else { build() };
        if li {
            use crate::kernel::{CfrVariant, KernelOptions};
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        }
        g
    };
    for board in ["7c7dAh", "7c7d7h", "KsKd5h", "Kh9h5d2d"] {
        for li in [false, true] {
            let mut gpu_red = make(board, true, li);
            let mut s = GpuSolver::new(&mut gpu_red).unwrap();
            assert!(gpu_red.is_isomorphic(), "{board}: the GPU expanded the reduced tree");
            let red_bytes = s.bytes();
            // The path before: the full tree built as such (what postflop_solve built for the GPU).
            let mut gpu_full = make(board, false, li);
            let mut t = GpuSolver::new(&mut gpu_full).unwrap();
            let full_bytes = t.bytes();
            eprintln!("{board} li {li}: GPU bytes reduced {red_bytes} vs full {full_bytes}");
            assert!(red_bytes < full_bytes, "{board} li {li}: reduced {red_bytes} >= full {full_bytes}");
            let mut cpu_red = make(board, true, li);
            let mut cpu_full = make(board, false, li);
            assert!(cpu_red.is_isomorphic(), "{board}");
            if li {
                // The last iterate: the best of the checkpoints (`crate::li_best`).
                let cpu = |g: &mut Game, n: u32| (0..n).for_each(|_| g.iterate());
                let (cb, cl) = crate::li_best(&mut cpu_red, cpu);
                let (gb, gl) = crate::li_best(&mut gpu_red, |g, n| {
                    crate::gpu_commands::in_commands(n, |n| s.iterate(n)).unwrap();
                    s.sync_strategy_sums(g);
                    g.park_last_iterate();
                });
                let (fb, _) = crate::li_best(&mut gpu_full, |g, n| {
                    crate::gpu_commands::in_commands(n, |n| t.iterate(n)).unwrap();
                    t.sync_strategy_sums(g);
                    g.park_last_iterate();
                });
                s.finish(&mut gpu_red).unwrap();
                t.finish(&mut gpu_full).unwrap();
                eprintln!("  best exploitability: GPU reduced {gb:.5}, CPU reduced {cb:.5}, GPU full {fb:.5}");
                assert!(gb <= 1.5 * cb + 2e-4 * cpu_red.cfg.pot, "{board}: GPU reduced best {gb} vs CPU best {cb}");
                let (vg, vc) = (gpu_red.ev_fast(), cpu_red.ev_fast());
                assert!((0..2).all(|p| (vg[p] - vc[p]).abs() <= gl + cl), "{board}: EV {vg:?} vs {vc:?} (exploitability {gl} + {cl})");
                continue;
            }
            for _ in 0..40 {
                cpu_red.iterate();
                cpu_full.iterate();
            }
            s.iterate(40).unwrap();
            s.finish(&mut gpu_red).unwrap();
            t.iterate(40).unwrap();
            t.finish(&mut gpu_full).unwrap();
            // Against the CPU's reduced and full solves (the same numbers: the CPU's reduction is exact) and the
            // GPU's full solve.
            for (name, x) in [("CPU reduced", &cpu_red), ("CPU full", &cpu_full), ("GPU full", &gpu_full)] {
                match crate::gpu_answer_agrees(&gpu_red, x) {
                    Ok(w) => eprintln!("  vs {name}: {w}"),
                    Err(w) => panic!("{board}: GPU reduced vs {name}: {w}"),
                }
            }
        }
    }
}

#[test]
#[ignore = "experiment"]
fn li_reduced_first_difference() {
    use crate::solver::BuildOptions;
    let mut cfg = TreeConfig { board: parse_board("KsKd5h").unwrap(), pot: 100.0, eff_stack: 80.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if st < 2 { vec![] } else { vec![50.0] };
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
    for li in [false, true] {
        let make = || {
            let b = || Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: true }).unwrap();
            let mut g = if li { crate::tree::build_without_sums(b) } else { b() };
            if li {
                use crate::kernel::{CfrVariant, KernelOptions};
                g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            }
            g
        };
        for iters in [1u32, 2, 3, 5] {
            let (mut c, mut g) = (make(), make());
            for _ in 0..iters { c.iterate(); }
            let mut s = GpuSolver::new(&mut g).unwrap();
            crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
            s.finish(&mut g).unwrap();
            c.unpark_last_iterate();
            g.unpark_last_iterate();
            let rows = |g: &Game| {
                let mut v: Vec<(usize, Vec<f32>)> = vec![];
                fn walk(n: &Node, d: usize, v: &mut Vec<(usize, Vec<f32>)>) {
                    match n {
                        Node::Action(a) => { v.push((d, a.regrets.to_vec())); a.children.iter().for_each(|c| walk(c, d + 1, v)); }
                        Node::Chance(c) => c.children().iter().for_each(|c| walk(c, d + 1, v)),
                        _ => {}
                    }
                }
                walk(&g.root, 0, &mut v);
                v
            };
            let (x, y) = (rows(&c), rows(&g));
            let mut worst = (0f32, 0usize, 0usize);
            for (k, ((d, a), (_, b))) in x.iter().zip(&y).enumerate() {
                let sc = a.iter().fold(1e-3f32, |m, v| m.max(v.abs()));
                for (p, q) in a.iter().zip(b) {
                    let r = (p - q).abs() / sc;
                    if r > worst.0 { worst = (r, k, *d); }
                }
            }
            eprintln!("li {li} after {iters}: worst relative regret difference {:.3e} at decision {} (depth {}) of {}", worst.0, worst.1, worst.2, x.len());
        }
    }
}

#[test]
#[ignore = "experiment"]
fn li_reduced_symmetry() {
    use crate::solver::BuildOptions;
    let mut cfg = TreeConfig { board: parse_board("KsKd5h").unwrap(), pot: 100.0, eff_stack: 80.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if st < 2 { vec![] } else { vec![50.0] };
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
    let make = || {
        let mut g = crate::tree::build_without_sums(|| Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: true }).unwrap());
        use crate::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    };
    for iters in [10u32, 50, 200, 600] {
        let (mut c, mut g) = (make(), make());
        for _ in 0..iters { c.iterate(); }
        let mut s = GpuSolver::new(&mut g).unwrap();
        crate::gpu_commands::in_commands(iters, |n| s.iterate(n)).unwrap();
        s.finish(&mut g).unwrap();
        c.unpark_last_iterate();
        g.unpark_last_iterate();
        let sym = c.t.sym_pairs();
        let asym = |g: &Game| {
            let Node::Action(a) = &g.root else { panic!() };
            let n = g.t.hands[a.player].len();
            let sc = a.regrets.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
            let mut w = 0f32;
            for k in 0..6 {
                if !sym[k] { continue; }
                let pm = g.t.suit_perm[a.player][k].as_ref().unwrap();
                for act in 0..a.actions.len() {
                    for h in 0..n {
                        w = w.max((a.regrets[act * n + h] - a.regrets[act * n + pm[h] as usize]).abs() / sc);
                    }
                }
            }
            w
        };
        eprintln!("after {iters}: root regret asymmetry CPU {:.3e} GPU {:.3e}; exploitability CPU {:.5} GPU {:.5}", asym(&c), asym(&g), c.exploitability_fast().0, g.exploitability_fast().0);
    }
}

#[test]
#[ignore = "experiment"]
fn li_reduced_turn_over_time() {
    use crate::solver::BuildOptions;
    let mut cfg = TreeConfig { board: parse_board("Kh9h5d2d").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let range = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
    let make = |iso: bool| {
        let mut g = crate::tree::build_without_sums(|| Game::with_options(cfg.clone(), [&range, &range], BuildOptions { compressed: false, isomorphic: iso }).unwrap());
        use crate::kernel::{CfrVariant, KernelOptions};
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        g
    };
    let (mut cpu, mut red, mut full) = (make(true), make(true), make(false));
    let mut sr = GpuSolver::new(&mut red).unwrap();
    let mut sf = GpuSolver::new(&mut full).unwrap();
    let mut done = 0;
    for step in [1u32, 2, 5, 10, 25, 50, 100, 200, 300, 400, 600, 800] {
        let before = done;
        while done < step {
            cpu.iterate();
            done += 1;
        }
        crate::gpu_commands::in_commands(step - before, |n| sr.iterate(n)).unwrap();
        crate::gpu_commands::in_commands(step - before, |n| sf.iterate(n)).unwrap();
        sr.sync_strategy_sums(&mut red);
        sf.sync_strategy_sums(&mut full);
        red.park_last_iterate();
        full.park_last_iterate();
        let e = |g: &Game| g.exploitability_fast().0;
        eprintln!("{step}: CPU {:.5} GPU reduced {:.5} GPU full {:.5}", e(&cpu), e(&red), e(&full));
        red.unpark_last_iterate();
        full.unpark_last_iterate();
    }
}

/// The prefix-sum terminal kernel (`term_ps`, GTOpen 1.55.3's idea) against the binary-search one (`term_tg`)
/// from the same state: after one iteration every regret and strategy sum agrees to f32 noise (the two sum the same
/// numbers in other orders), on a 1081-hand river (the largest threadgroup rows), a turn (a
/// showdown table per river card, folds below chance nodes) and a flop with all-in runouts; after 40, the solves agree
/// (exploitability, EVs) as the CPU and the GPU do.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn prefix_terminals_match_the_threadgroup_kernel() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let game = |board: &str, range: &str, flop: bool| {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: if flop { 60.0 } else { 150.0 }, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = Range::parse(range).unwrap();
        Game::new(cfg, [&r, &r]).unwrap()
    };
    let rows = |g: &Game| {
        let mut v: Vec<f32> = vec![];
        fn walk(n: &Node, v: &mut Vec<f32>) {
            match n {
                Node::Action(a) => {
                    v.extend(a.regrets.iter());
                    v.extend(a.strat_sum.iter());
                    a.children.iter().for_each(|c| walk(c, v));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| walk(c, v)),
                _ => {}
            }
        }
        walk(&g.root, &mut v);
        v
    };
    let cases = [
        ("Ks 7d 2c 5h 9s", "22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32", false),
        ("Ks 7d 2c 5h", "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s", false),
        ("Ks 7d 2c", "AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s", true),
    ];
    for (board, range, flop) in cases {
        for iters in [1u32, 40] {
            let (mut a, mut b) = (game(board, range, flop), game(board, range, flop));
            let mut ga = GpuSolver::new(&mut a).unwrap();
            let mut gb = GpuSolver::new(&mut b).unwrap();
            gb.set_prefix_terminals(false);
            ga.iterate(iters).unwrap();
            gb.iterate(iters).unwrap();
            ga.finish(&mut a).unwrap();
            gb.finish(&mut b).unwrap();
            let (x, y) = (rows(&a), rows(&b));
            // The CPU's rows from the same start, for scale: both GPU kernels are as far from them as from each
            // other (after 40 iterations on the turn and flop all three have drifted apart alike; measured).
            let mut c = game(board, range, flop);
            for _ in 0..iters {
                c.iterate();
            }
            let z = rows(&c);
            let off = |u: &[f32]| u.iter().zip(&z).fold(0f32, |m, (p, q)| m.max((p - q).abs()));
            let (dps, dtg) = (off(&x), off(&y));
            eprintln!("  from the CPU: prefix {dps:e}, threadgroup {dtg:e}");
            assert_eq!(x.len(), y.len());
            let scale = y.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-6);
            let worst = x.iter().zip(&y).fold(0f32, |m, (p, q)| m.max((p - q).abs()));
            eprintln!("{board} ({} hands) after {iters}: worst {worst:e} of {scale:e}", a.t.hands[0].len());
            // One iteration: the same numbers summed in other orders. Later, an entry whose regrets sit near 0 can
            // tip either way and follow another (equally good) path, so the check is the solve's: exploitability and
            // the players' EVs.
            if iters == 1 {
                assert!(worst <= 2e-4 * scale, "{board} after {iters}: worst difference {worst} (largest entry {scale})");
                assert!(dps <= 2e-4 * scale, "{board} after {iters}: {dps} from the CPU (largest entry {scale})");
            }
            let (ea, eb) = (a.exploitability_fast().0, b.exploitability_fast().0);
            let (va, vb) = (a.ev_fast(), b.ev_fast());
            eprintln!("  exploitability {ea} vs {eb}, EV {va:?} vs {vb:?}");
            let tol = 2e-3 * a.cfg.pot;
            assert!((ea - eb).abs() < tol, "{board}: exploitability {ea} vs {eb}");
            assert!((va[0] - vb[0]).abs() < tol && (va[1] - vb[1]).abs() < tol, "{board}: EV {va:?} vs {vb:?}");
        }
    }
}

/// ICM (a utility table, general-sum) on the GPU: per-player gains, values and every hand's
/// EV at the root agree with the CPU kernel, on a river and a turn.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_matches_the_cpu_kernel_under_icm() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    const ITERS: u32 = 300;
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        let game = || {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            let mut g = Game::new(cfg, [&r, &r]).unwrap();
            g.set_icm([150.0, 220.0], &[300.0, 80.0], &[50.0, 30.0, 20.0]).unwrap();
            g
        };
        let (mut cpu, mut g) = (game(), game());
        for _ in 0..ITERS {
            cpu.iterate();
        }
        // As theta-api runs it: the strategy sums read between chunks, `finish` at the end.
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.sync_strategy_sums(&mut g);
        let mid = g.exploitability_per_player();
        assert!(mid[0].is_finite() && mid[1].is_finite());
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.finish(&mut g).unwrap();
        let (gc, gg) = (cpu.exploitability_per_player(), g.exploitability_per_player());
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        // A $ scale: what the pot moves is a few $ of the 100 in payouts.
        let tol = 0.01 + 0.1 * (gc[0] + gc[1]);
        for p in 0..2 {
            assert!((gc[p] - gg[p]).abs() < tol, "{board}: gains {gc:?} vs {gg:?}");
            assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
            let (ec, wc) = cpu.node_hand_evs("r:0", p).unwrap();
            let (eg, _) = g.node_hand_evs("r:0", p).unwrap();
            for h in 0..ec.len() {
                if wc[h] > 0.0 && ec[h].is_finite() {
                    assert!((ec[h] - eg[h]).abs() < 0.05 + 0.1 * (gc[0] + gc[1]), "{board} player {p} hand {h}: {} vs {} (gains {gc:?})", ec[h], eg[h]);
                }
            }
        }
    }
}

/// Exact bunching (a weight per hand pair and board) on the GPU: values, exploitability and
/// per-hand EVs at the root agree with the CPU kernel, on a river and a turn.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_matches_the_cpu_kernel_with_exact_bunching() {
    use crate::bunching::{Bunching, BunchingMethod};
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        let game = || {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            let mut g = Game::new(cfg, [&r, &r]).unwrap();
            let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
            g.set_bunching(&b).unwrap();
            g
        };
        let (mut cpu, mut g) = (game(), game());
        for _ in 0..80 {
            cpu.iterate();
        }
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        crate::gpu_commands::in_commands(80, |n| gpu.iterate(n)).unwrap();
        gpu.write_back(&mut g);
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let tol = 2e-3 * cpu.cfg.pot + 0.1 * ec;
        assert!((ec - eg).abs() < tol, "{board}: exploitability {ec} vs {eg}");
        for p in 0..2 {
            assert!((vc[p] - vg[p]).abs() < tol, "{board}: values {vc:?} vs {vg:?}");
            let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
            let (hg, _) = g.node_hand_evs("r:0", p).unwrap();
            for h in 0..hc.len() {
                if wc[h] > 0.0 && hc[h].is_finite() {
                    assert!((hc[h] - hg[h]).abs() < 0.5 + ec, "{board} player {p} hand {h}: {} vs {}", hc[h], hg[h]);
                }
            }
        }
    }
}

/// Marginal bunching on the breadth-first kernel against the CPU (`bunching_spots`; 16-bit storage is the subtree
/// kernel's).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_matches_the_cpu_kernel_with_marginal_bunching() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let list: Vec<_> = crate::bunching_spots::spots(true).into_iter().filter(|s| s.storage != "16bit").collect();
    crate::bunching_spots::agrees_with_the_cpu(&list, &mut |g, iters| {
        let mut s = GpuSolver::new(g)?;
        crate::gpu_commands::in_commands(iters, |n| s.iterate(n))?;
        s.finish(g)
    });
}

/// The same in the last-iterate mode (low_memory), as `gpu_cubecl::tests::solves::bunching_suite` does it since
/// theta-cuda-bunching-low-memory: single iterations from the CPU's own states, every regret within 1e-5 of the largest
/// (`gpu_step_check`), then whole solves, the turn where it has converged. Not the turn's last iterate at 10 iterations (0.01 on the
/// exploitability, as this test first had it): some actions there are worth exactly the same, and how the tie rounds decides the path. Native
/// Metal ended at 9.209 against the CPU's 9.260 with 144 of 77,600 rows on the other side of a tie and every other row equal (Mac checks 2026-12-24).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_low_memory_matches_the_cpu_kernel_with_exact_bunching() {
    use crate::bunching::{Bunching, BunchingMethod};
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let folds: Vec<Range> = [
        "22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+",
        "55+,A8s+,KTs+,QJs,AJo+,KQo",
    ]
    .iter()
    .map(|r| Range::parse(r).unwrap())
    .collect();
    for (board, late) in [("Ks 7d 2c 5h 9s", false), ("Ks 7d 2c 5h", true)] {
        let game = || {
            let mut cfg = TreeConfig {
                board: parse_board(board).unwrap(),
                pot: 100.0,
                eff_stack: 150.0,
                cap: 2,
                ..Default::default()
            };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                    cfg.sizes[p][st].allin = true;
                }
            }
            let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
            let mut g =
                crate::tree::build_without_sums(|| Game::new(cfg.clone(), [&r, &r]).unwrap());
            g.set_kernel_options(LI);
            g.set_bunching(
                &Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact)
                    .unwrap(),
            )
            .unwrap();
            g
        };
        let run = |g: &mut Game, n: u32| {
            let mut gpu = GpuSolver::new(g).unwrap();
            assert!(gpu.is_last_iterate(), "{board}");
            crate::gpu_commands::in_commands(n, |n| gpu.iterate(n)).unwrap();
            gpu.finish(g).unwrap();
        };
        let at = [0, 1, 2, 4, 9, 39];
        let name = format!("native Metal bunching low_memory {board}");
        let n = crate::gpu_step_check::steps_agree(&name, game, |g| run(g, 1), &at, 1e-5);
        assert!(
            n * 2 > at.len(),
            "{board}: the second player compared at {n} of {} states only",
            at.len()
        );
        crate::gpu_step_check::one_solver_is_single_steps(&name, game, run);
        // At 320 iterations the CPU alone ends anywhere from 0.04 to 0.07 when its input moves by f32 steps, at 80 from 0.24 to 0.88
        // (results/cuda_bunching_2026-12-24).
        let iters = if late { 320 } else { 80 };
        let (mut cpu, mut g) = (game(), game());
        for _ in 0..iters {
            cpu.iterate();
        }
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        assert!(gpu.is_last_iterate(), "{board}");
        crate::gpu_commands::in_commands(iters, |n| gpu.iterate(n)).unwrap();
        gpu.finish(&mut g).unwrap();
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        eprintln!(
            "bunching low_memory {board}: exploitability {ec:.5} vs {eg:.5}, OOP EV {:.5} vs {:.5}",
            vc[0], vg[0]
        );
        let tol = 2e-3 * cpu.cfg.pot + 0.1 * ec;
        assert!(
            !late || (ec < 0.12 && eg < 0.12),
            "{board}: not converged: {ec} and {eg}"
        );
        assert!(
            (ec - eg).abs() < tol,
            "{board}: exploitability {ec} vs {eg}"
        );
        for p in 0..2 {
            assert!(
                (vc[p] - vg[p]).abs() < tol,
                "{board}: values {vc:?} vs {vg:?}"
            );
            let (hc, wc) = cpu.node_hand_evs("r:0", p).unwrap();
            let (hg, _) = g.node_hand_evs("r:0", p).unwrap();
            let hand_tol = 0.5 + ec;
            for h in 0..hc.len() {
                if wc[h] > 0.0 && hc[h].is_finite() {
                    assert!(
                        (hc[h] - hg[h]).abs() < hand_tol,
                        "{board} player {p} hand {h}: {} vs {}",
                        hc[h],
                        hg[h]
                    );
                }
            }
        }
    }
}

// ------------------------------------------------------------ the last-iterate mode (low_memory, compact)

/// Rows encoded by the GPU's 8-bit encoder (`enc8_rows`: the `encode_row` of `up8`): (words, scale) per row.
fn gpu_encode(rows: &[(Vec<f32>, usize)]) -> Vec<(Vec<i16>, f32)> {
    let dev = MTLCreateSystemDefaultDevice().expect("Metal device");
    let opts = MTLCompileOptions::new();
    #[allow(deprecated)]
    opts.setFastMathEnabled(false);
    let lib = dev.newLibraryWithSource_options_error(&NSString::from_str(&shader_li(false)), Some(&opts)).expect("shader");
    let f = lib.newFunctionWithName(&NSString::from_str("enc8_rows")).expect("enc8_rows");
    let pipe = dev.newComputePipelineStateWithFunction_error(&f).expect("pipeline");
    let (mut src, mut desc, mut words) = (vec![], vec![], 0usize);
    for (r, n) in rows {
        desc.push([src.len() as u32, r.len() as u32, *n as u32, words as u32]);
        src.extend_from_slice(r);
        words += crate::fp8::words(r.len());
    }
    let sb = buffer(&dev, &src).unwrap();
    let db = buffer(&dev, &desc).unwrap();
    let mut wb = zeros(&dev, words * 2).unwrap();
    let mut scb = zeros(&dev, rows.len() * 4).unwrap();
    let queue = dev.newCommandQueue().unwrap();
    let cb = command_buffer(&queue).unwrap();
    let enc = cb.computeCommandEncoder().unwrap();
    enc.setComputePipelineState(&pipe);
    for (i, b) in [&sb, &db, &wb, &scb].into_iter().enumerate() {
        // SAFETY: binds a live buffer of ours at offset 0; the kernel reads within the rows `desc` describes.
        unsafe { enc.setBuffer_offset_atIndex(Some(b), 0, i) };
    }
    enc.dispatchThreadgroups_threadsPerThreadgroup(
        MTLSize { width: rows.len(), height: 1, depth: 1 },
        MTLSize { width: TG8, height: 1, depth: 1 },
    );
    enc.endEncoding();
    commit(cb).wait().unwrap();
    // SAFETY: our own buffers of `words` words and `rows.len()` floats; the command buffer has finished.
    let w: Vec<i16> = unsafe { slice::<i16>(&mut wb, words) }.to_vec();
    // SAFETY: as above.
    let sc: Vec<f32> = unsafe { slice::<f32>(&mut scb, rows.len()) }.to_vec();
    let mut at = 0;
    rows.iter()
        .zip(sc)
        .map(|((r, _), s)| {
            let k = crate::fp8::words(r.len());
            at += k;
            (w[at - k..at].to_vec(), s)
        })
        .collect()
}

/// The GPU's 8-bit encoder gives the CPU's codes and scale bit for bit (`crate::fp8::encode_words`): stochastic
/// rounding from the same hash, the per-hand guard, two codes per word, an odd row's last word, all-zero and
/// infinite rows, rows of 1 to 1326 hands and 1 to 6 actions with values spread over 40 binades.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_encoder_matches_the_cpu_bit_for_bit() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut rows: Vec<(Vec<f32>, usize)> = vec![];
    for &n in &[1usize, 2, 7, 64, 255, 300, 1081, 1326] {
        for &na in &[1usize, 2, 3, 6] {
            for kind in 0..5 {
                let r: Vec<f32> = (0..n * na)
                    .map(|_| {
                        let u = rnd();
                        match kind {
                            // Uniform.
                            0 => (u * 100.0) as f32,
                            // Mostly zero (clipped regrets).
                            1 => if u < 0.7 { 0.0 } else { (rnd() * 3.0) as f32 },
                            // 40 binades: many below the smallest code (2^-15 of the max): the guard's case.
                            2 => (2f64.powf(-40.0 * u) * 1e3) as f32,
                            // One huge entry, the rest tiny.
                            3 => if u < 0.01 { 1e6 } else { (rnd() * 1e-3) as f32 },
                            // Small integers (exact ties of the argmax).
                            _ => (u * 4.0).floor() as f32,
                        }
                    })
                    .collect();
                rows.push((r, n));
            }
        }
    }
    rows.push((vec![0.0; 3 * 50], 50));
    rows.push((vec![1.0, f32::INFINITY, 2.0, 0.0], 2));
    rows.push((vec![0.0, 1e-30, 0.0, 2e-30, 0.0, 0.0], 3));
    let gpu = gpu_encode(&rows);
    let mut codes = 0usize;
    for (i, ((r, n), (gw, gs))) in rows.iter().zip(&gpu).enumerate() {
        let mut cw = vec![0i16; crate::fp8::words(r.len())];
        let cs = crate::fp8::encode_words(r, *n, &mut cw);
        assert_eq!(gs.to_bits(), cs.to_bits(), "row {i} ({} hands, {} entries): scale {gs} vs {cs}", n, r.len());
        assert_eq!(gw, &cw, "row {i} ({} hands, {} entries): codes", n, r.len());
        codes += r.len();
    }
    assert!(codes > 100_000);
}

const LI: crate::kernel::KernelOptions =
    crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };

const LI_OOP: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo";
const LI_IP: &str = "99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo";

/// A turn (chance node, all-in runouts, river decisions) or river spot with ranges of a few hundred hands, in
/// the f32 low-memory storage or the compact one, solving DCFR+ for the last iterate.
pub(crate) fn li_game(board: &str, compact: bool) -> Game {
    li_game_with(board, compact, crate::tree::CompactLevers::ON)
}

/// `li_game` with the compact storage's levers given (trim: rows without the board's blocked hands; share: one
/// river subtree shape per river deal).
pub(crate) fn li_game_with(board: &str, compact: bool, levers: crate::tree::CompactLevers) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let oop = Range::parse(LI_OOP).unwrap();
    let ip = Range::parse(LI_IP).unwrap();
    let build = || Game::new(cfg.clone(), [&oop, &ip]).unwrap();
    // Both memory levers (the river rows without blocked hands: the GPU's hand tables).
    let mut g = if compact { crate::tree::build_compact_with(levers, build) } else { crate::tree::build_without_sums(build) };
    g.set_kernel_options(LI);
    assert_eq!(g.is_compact(), compact);
    g
}

/// Every regret of the game: f32 rows, and the 8-bit rows decoded (their codes and scale checked).
pub(crate) fn regrets_of(g: &Game) -> (Vec<f32>, usize) {
    fn go(n: &Node, out: &mut Vec<f32>, rows8: &mut usize) {
        match n {
            Node::Action(a) => {
                match a.packed.as_deref() {
                    Some(pk) => {
                        assert!(pk.is_fp8() && pk.regret_scale >= 0.0 && pk.regret_scale.is_finite(), "scale {}", pk.regret_scale);
                        let mut d = vec![0f32; pk.entries()];
                        pk.load_regrets(&mut d);
                        out.extend(d);
                        *rows8 += 1;
                    }
                    None => out.extend(a.regrets.iter().copied()),
                }
                a.children.iter().for_each(|c| go(c, out, rows8));
            }
            // Shared river subtrees (a CPU compact game) as instances.
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| go(x, out, rows8))),
            _ => {}
        }
    }
    let (mut out, mut rows8) = (vec![], 0);
    go(&g.root, &mut out, &mut rows8);
    (out, rows8)
}

/// Largest difference of two games' action frequencies at the root and the decisions one action below it, in
/// points: each action's frequency over the actor's range at the node, weighted by the first game's reach times
/// matchups (`node_hand_evs`), as results/compact_accuracy_2026-12-18 measures it. Nodes reached by under 2 % of
/// the root's weight are left out.
pub(crate) fn strategy_gap(a: &Game, b: &Game) -> f64 {
    let mut worst = 0.0f64;
    let mut paths = vec!["r:0".to_string()];
    for k in ["c", "b50", "b150"] {
        paths.push(format!("r:0:{k}"));
    }
    let root_w: f64 = a.node_hand_evs("r:0", 0).map(|(_, w)| w.iter().sum()).unwrap_or(0.0);
    for path in paths {
        let (Ok((p, x)), Ok((_, y))) = (a.strategy_at(&path), b.strategy_at(&path)) else { continue };
        let Ok((_, w)) = a.node_hand_evs(&path, p) else { continue };
        let total: f64 = w.iter().sum();
        if total.is_nan() || total <= 0.02 * root_w {
            continue;
        }
        let n = w.len();
        for act in 0..x.len() / n {
            let f = |s: &[f32]| (0..n).map(|h| w[h] * s[act * n + h] as f64).sum::<f64>() / total;
            worst = worst.max(100.0 * (f(&x) - f(&y)).abs());
        }
    }
    worst
}

/// `li_game` whose inputs differ by rounding only (OOP's range weights times 1 + 2^-20: the same game, scaled):
/// a CPU run with other rounding. For the compact storage this draws other random bits for every 8-bit row, an
/// independent stream of its stochastic rounding.
pub(crate) fn li_game_rounded(board: &str, compact: bool) -> Game {
    let mut g = li_game(board, compact);
    for w in g.t.weights[0].iter_mut() {
        *w *= 1.0 + 1.0 / (1u32 << 20) as f32;
    }
    g
}

/// Exploitability (sum of both players' gains, chips) and EVs.
pub(crate) fn answer(g: &Game) -> (f64, [f64; 2]) {
    let e = g.exploitability_per_player();
    (e[0] + e[1], g.ev_fast())
}

/// low_memory (f32 regrets, no sums, DCFR+ last iterate) on the GPU tracks the CPU kernel on a turn and a river:
/// regrets stay at or above 0 and finite (the invariant of DCFR+), exploitability and EVs agree, and the
/// strategies near the root agree as closely as two CPU storages do.
///
/// Tolerances. The two differ only in float rounding (the GPU sums the showdown in f32, the CPU in f64 and in
/// another order), but regret matching is discontinuous at zero regret: an exact tie the CPU's f64 sums keep (on
/// the turn spot at iteration 1, A9s facing a river bet values fold and call the same) is broken by an ulp on
/// the GPU, that hand plays a pure action instead of a mix, and from there the last iterates take different paths
/// (a CPU run whose inputs differ by rounding only, one range's weights times 1 + 2^-20, stays within 0.01 points:
/// the CPU keeps the tie). So: (1) each answer is an epsilon-equilibrium of a zero-sum game, so each player's EV
/// is within the answer's exploitability (both gains summed) of the game's value: |EV_gpu - EV_cpu| <= E_gpu +
/// E_cpu, whatever the rounding. (2) Exploitability within 25 % of the CPU's plus 0.02 % of the pot. (3)
/// Strategies within twice the CPU's own compact-vs-low_memory difference on the same spot plus 1 point: the
/// 8-bit storage is a perturbation the product already treats as the same answer (results/compact_accuracy_
/// 2026-12-18); measured: river 0.0007 points, turn 3.7 (CPU compact vs low_memory on that turn: 3.3).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_low_memory_matches_the_cpu_kernel() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    const ITERS: u32 = 200;
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        let (mut cpu, mut g, mut compact) = (li_game(board, false), li_game(board, false), li_game(board, true));
        for _ in 0..ITERS {
            cpu.iterate();
            compact.iterate();
        }
        let ref_gap = strategy_gap(&cpu, &compact);
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        assert!(gpu.is_last_iterate() && gpu.is_shared(), "{board}: the f32 regret arena is shared");
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.sync_strategy_sums(&mut g);
        assert!(g.exploitability_fast().0.is_finite());
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.finish(&mut g).unwrap();
        assert_eq!(g.iteration, ITERS);
        let (rg, _) = regrets_of(&g);
        assert!(rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: a regret below 0 or not finite");
        let ((ec, vc), (eg, vg)) = (answer(&cpu), answer(&g));
        let gap = strategy_gap(&cpu, &g);
        println!(
            "{board}: low_memory exploitability CPU {ec:.5} GPU {eg:.5} (pot 100); EV OOP {:.5} vs {:.5}; action frequencies {gap:.4} \
             points (CPU compact vs low_memory {ref_gap:.4})",
            vc[0], vg[0]
        );
        assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg}");
        for p in 0..2 {
            assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
        }
        assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (CPU compact vs low_memory {ref_gap})");
    }
}

/// The compact storage (f32 turn rows, 8-bit river rows) on the GPU tracks the CPU's compact solve as closely as
/// two CPU compact solves with independent rounding do (same tree, same iterations).
///
/// Tolerances: the 8-bit rows round stochastically from a hash of the row's numbers, so any difference in an
/// input (the GPU's f32 showdown sums) draws other random bits and the two runs take different, equally unbiased
/// roundings from then on; the encoder itself is the CPU's bit for bit (`gpu_encoder_matches_the_cpu_bit_for_bit`).
/// The reference is the CPU against itself with other random bits (`li_game_rounded`): the GPU must differ from
/// the CPU by no more than twice that, plus a floor (25 % of the exploitability and 0.02 % of the pot; 1 point of
/// action frequency), and EVs stay inside the epsilon-equilibrium bound E_gpu + E_cpu.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_compact_matches_the_cpu_kernel() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    const ITERS: u32 = 200;
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        let (mut other, mut cpu, mut g) = (li_game_rounded(board, true), li_game(board, true), li_game(board, true));
        for _ in 0..ITERS {
            other.iterate();
            cpu.iterate();
        }
        let mut gpu = GpuSolver::new(&mut g).unwrap();
        // The river's 8-bit arena is under a page (16 KB): copied; the turn's are shared.
        assert!(gpu.is_last_iterate() && (gpu.is_shared() || board.len() > 11), "{board}: the arenas are shared");
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.sync_strategy_sums(&mut g);
        assert!(g.exploitability_fast().0.is_finite());
        crate::gpu_commands::in_commands(ITERS / 2, |n| gpu.iterate(n)).unwrap();
        gpu.finish(&mut g).unwrap();
        assert_eq!(g.iteration, ITERS);
        let (rg, rows8) = regrets_of(&g);
        assert!(rows8 > 0 && rg.iter().all(|&x| x >= 0.0 && x.is_finite()), "{board}: 8-bit rows {rows8}");
        let ((eo, vo), (ec, vc), (eg, vg)) = (answer(&other), answer(&cpu), answer(&g));
        let (ref_gap, gap) = (strategy_gap(&cpu, &other), strategy_gap(&cpu, &g));
        println!(
            "{board}: compact exploitability CPU {ec:.5}, CPU other rounding {eo:.5}, GPU {eg:.5} (pot 100); EV OOP {:.5} / {:.5} / {:.5}; \
             action frequencies CPU-vs-other {ref_gap:.3} points, GPU-vs-CPU {gap:.3}",
            vc[0], vo[0], vg[0]
        );
        assert!((ec - eg).abs() <= 2.0 * (ec - eo).abs() + 0.25 * ec + 0.02, "{board}: exploitability {ec} vs {eg} (other rounding {eo})");
        for p in 0..2 {
            assert!((vc[p] - vg[p]).abs() <= ec + eg, "{board}: EV {vc:?} vs {vg:?} (exploitability {ec} + {eg})");
        }
        assert!(gap <= 2.0 * ref_gap + 1.0, "{board}: action frequencies differ by {gap} points (other rounding {ref_gap})");
    }
}

/// The last-iterate mode over the game's own arenas (no copies) gives the same bits as over copies, for both
/// storages, and a game parked between chunks (as theta-study leaves it) iterates on.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_last_iterate_shared_matches_copies_bit_for_bit() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    for compact in [false, true] {
        let (mut a, mut b) = (li_game("Ks 7d 2c 5h", compact), li_game("Ks 7d 2c 5h", compact));
        let mut sa = GpuSolver::new(&mut a).unwrap();
        let mut sb = GpuSolver::new_with_copies(&mut b).unwrap();
        assert!(sa.is_shared() && !sb.is_shared());
        sa.iterate(20).unwrap();
        sa.sync_strategy_sums(&mut a);
        a.park_last_iterate();
        sa.iterate(20).unwrap();
        sb.iterate(40).unwrap();
        sa.finish(&mut a).unwrap();
        sb.finish(&mut b).unwrap();
        let (ra, _) = regrets_of(&a);
        let (rb, _) = regrets_of(&b);
        assert_eq!(ra.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), rb.iter().map(|x| x.to_bits()).collect::<Vec<_>>(), "compact {compact}");
        assert!(ra.iter().any(|&x| x > 0.0));
        assert_eq!(a.exploitability_fast().0.to_bits(), b.exploitability_fast().0.to_bits());
    }
}

/// Kernel options the GPU does not run are refused with the reason (the caller solves on the CPU).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_refuses_other_kernel_options() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    use crate::kernel::{CfrVariant, KernelOptions, Pruning};
    let mut g = li_game("Ks 7d 2c 5h 9s", false);
    g.set_kernel_options(KernelOptions { variant: CfrVariant::PcfrPlus, prune: None, last_iterate: true });
    assert!(GpuSolver::new(&mut g).err().unwrap().to_string().contains("pcfr+"));
    g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: Some(Pruning::default()), last_iterate: true });
    assert!(GpuSolver::new(&mut g).err().unwrap().to_string().contains("pruning"));
    g.set_kernel_options(KernelOptions { variant: CfrVariant::Linear, prune: None, last_iterate: false });
    assert!(GpuSolver::new(&mut g).is_err());
}

/// `estimate::gpu_working_bytes` bounds what the GPU holds (`GpuSolver::bytes`) in the last-iterate mode, within
/// 1.6x (the reach rows of the showdowns are an upper bound), on a river and a turn.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn gpu_working_bytes_bound_the_solver() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        for compact in [false, true] {
            let mut g = li_game(board, compact);
            let r = [Range::parse(LI_OOP).unwrap(), Range::parse(LI_IP).unwrap()];
            let est = crate::estimate::estimate(&g.cfg, [&r[0], &r[1]], 1, 0.3).unwrap();
            let want = crate::estimate::gpu_working_bytes(&est.count, est.hands, g.cfg.board.len());
            let gpu = GpuSolver::new(&mut g).unwrap();
            let got = gpu.bytes() as u64;
            println!("{board} compact {compact}: estimate {want} bytes, solver {got}");
            assert!(want >= got && want < got * 16 / 10, "{board}: estimate {want}, solver {got}");
        }
    }
}

// ------------------------------------------------------------ the split terminal sums (gpu_split_sums.metal)

/// One threadgroup of 32 lanes per case: the masses `x` summed as `term_ps` does (the split, then the hardware's
/// exclusive prefix sum), and `SPAY` on `pay` (cf, w, l, m). Out per lane: the prefix (hi, lo) and the payoff.
const SPLIT_PROBE: &str = r#"
kernel void split_probe(constant uint &n [[buffer(0)]], device const float *x [[buffer(1)]], device const float *pay [[buffer(2)]], device float *out [[buffer(3)]],
                        uint tg [[threadgroup_position_in_grid]], uint sg [[simdgroup_index_in_threadgroup]],
                        uint ln [[thread_index_in_simdgroup]]) {
    threadgroup float MS[1];
    uint i = tg * 32 + ln;
    float mine = x[i];
    SPLIT_MASS(MS, sg, ln, mine);
    threadgroup_barrier(mem_flags::mem_threadgroup);
    float sigma = SPLIT_SIGMA(MS, 1);
    SF pre = simd_prefix_exclusive_sum(SPLIT(SF(mine), sigma));
    device const float *q = pay + 10 * i;
    out[3 * i] = pre.x;
    out[3 * i + 1] = pre.y;
    out[3 * i + 2] = SPAY(float4(q[0], q[1], q[2], q[3]), SF(q[4], q[5]), SF(q[6], q[7]), SF(q[8], q[9]));
}
// gpu_df.metal's products of x[0] with itself: operator*, mulf, and 1 + the f32 product, each (hi, lo).
kernel void df_products(constant uint &n [[buffer(0)]], device const float *x [[buffer(1)]], device float *out [[buffer(3)]], uint i [[thread_position_in_grid]]) {
    if (i != 0) return;
    float y = x[0];
    R a = rv(y) * rv(y), b = mulf(rv(y), y), c = rv(1.0f) + rv(y * y);
    out[0] = a.hi; out[1] = a.lo; out[2] = b.hi; out[3] = b.lo; out[4] = c.hi; out[5] = c.lo;
}
"#;

/// `kernel` of the probe source over `x.len() / 32` groups of 32 threads; three floats out per mass.
fn split_probe(kernel: &str, x: &[f32], pay: &[[f32; 10]]) -> Vec<f32> {
    let dev = MTLCreateSystemDefaultDevice().expect("Metal device");
    let opts = MTLCompileOptions::new();
    #[allow(deprecated)]
    opts.setFastMathEnabled(false);
    let src = format!("#define XSUM 1\n{SPLIT_METAL}\n{SPLIT_PROBE}");
    let lib = dev.newLibraryWithSource_options_error(&NSString::from_str(&src), Some(&opts)).expect("shader");
    let f = lib.newFunctionWithName(&NSString::from_str(kernel)).expect("probe kernel");
    let pipe = dev.newComputePipelineStateWithFunction_error(&f).expect("pipeline");
    let flat: Vec<f32> = pay.iter().flatten().copied().collect();
    let (xb, pb) = (Shared::new(&dev, x).unwrap(), Shared::new(&dev, &flat).unwrap());
    let mut ob = Shared::<f32>::zeros(&dev, x.len() * 3).unwrap();
    let queue = dev.newCommandQueue().unwrap();
    // The safe layer (gpu_submit reads the command's status); the kernels read at most one mass and ten payoff floats
    // and write at most three floats per lane of `x.len() / 32` groups of 32, the buffers' lengths.
    let mut pass = Pass::new(&queue).unwrap();
    pass.bind(&pipe, &[x.len() as u32], &[&xb, &pb, &ob]);
    pass.groups(x.len() / 32, 32);
    pass.finish().unwrap();
    ob.view().to_vec()
}

/// The split sums keep what they promise on this GPU and compiler: the prefix sums right to 2^-36 of the total mass
/// and a near-balanced payoff right to 2^-42 of its largest product, both far below plain f32 (which must fail the
/// same bounds here, so the test can see a compiler that cancels sigma or fuses a product into a sum).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn split_sums_keep_their_precision() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd = move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    };
    let cases = 512;
    let (mut x, mut pay) = (vec![], vec![]);
    for c in 0..cases {
        let scale = 2f64.powi(c % 60 - 40);
        for _ in 0..32 {
            // Weights of one size, or spread over 26 binades.
            let spread = if c % 2 == 0 { 0 } else { (rnd() * 26.0) as i32 };
            x.push((scale * rnd() * 2f64.powi(-spread)) as f32);
            // Win and loss masses whose products nearly cancel, and a small matched term.
            let mut pair = |v: f64| [v as f32, (v * (rnd() - 0.5) * 2f64.powi(-24)) as f32];
            let (w, l, m) = (pair(scale * 0.7), pair(scale * 0.9), pair(scale * 0.8));
            let (w, l) = ([w[0] * (0.5 + rnd() as f32), w[1]], [l[0] * (0.5 + rnd() as f32), l[1]]);
            let win = (100.0 * (0.5 + rnd())) as f32;
            pay.push([0.0, win, -win * w[0] / l[0], (1e-6 * rnd()) as f32, w[0], w[1], l[0], l[1], m[0], m[1]]);
        }
    }
    let out = split_probe("split_probe", &x, &pay);
    let (mut worst, mut worst_f32) = ([0f64; 2], [0f64; 2]);
    for c in 0..cases as usize {
        let row = &x[32 * c..32 * (c + 1)];
        let total: f64 = row.iter().map(|&v| v as f64).sum();
        let (mut exact, mut plain) = (0f64, 0f32);
        for (k, &v) in row.iter().enumerate() {
            let i = 32 * c + k;
            let got = out[3 * i] as f64 + out[3 * i + 1] as f64;
            worst[0] = worst[0].max((got - exact).abs() / total);
            worst_f32[0] = worst_f32[0].max((plain as f64 - exact).abs() / total);
            exact += v as f64;
            plain += v;
            let q = pay[i];
            let term = |a: usize, hi: usize| q[a] as f64 * (q[hi] as f64 + q[hi + 1] as f64);
            let (a, b, m) = (term(1, 4), term(2, 6), term(3, 8));
            let (want, big) = (a + b + m, a.abs().max(b.abs()));
            // The f32 result's own rounding is allowed for: 2^-23 of the value.
            let off = |v: f32| ((v as f64 - want).abs() - want.abs() * 2f64.powi(-23)).max(0.0) / big;
            worst[1] = worst[1].max(off(out[3 * i + 2]));
            worst_f32[1] = worst_f32[1].max(off(q[1] * q[4] + q[2] * q[6] + q[3] * q[8]));
        }
    }
    eprintln!("split sums: prefix 2^{:.1} (f32 2^{:.1}), payoff 2^{:.1} (f32 2^{:.1})", worst[0].log2(), worst_f32[0].log2(), worst[1].log2(), worst_f32[1].log2());
    let bound = [2f64.powi(-36), 2f64.powi(-42)];
    for k in 0..2 {
        assert!(worst[k] <= bound[k], "{}: {:e} over {:e}", ["prefix", "payoff"][k], worst[k], bound[k]);
        assert!(worst_f32[k] > 100.0 * bound[k], "the test cannot tell f32 from the split: {:e}", worst_f32[k]);
    }
}

/// gpu_df.metal's double-float products against the canary every GPU backend shares (`gpu_df_check`).
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn metal_df_products_are_exact() {
    if !GpuSolver::available() {
        eprintln!("no Metal device: skipped");
        return;
    }
    crate::gpu_df_check::check_df_products(|y| {
        let o = split_probe("df_products", &[y; 32], &[[0.0; 10]; 32]);
        Ok(crate::gpu_df_check::Products { mul: (o[0], o[1]), mulf: (o[2], o[3]), sum_of_product: (o[4], o[5]) })
    });
}

/// The safe layer's guards: a pass dropped by a panic while encoding neither aborts the process nor runs anything,
/// and a dispatch without a pipeline, too many buffers or empty parameters panic before they reach Metal.
#[test]
#[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
fn pass_guards() {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let Some(dev) = MTLCreateSystemDefaultDevice() else {
        eprintln!("no Metal device: skipped");
        return;
    };
    let src = "kernel void one(constant uint &n [[buffer(0)]], device float *out [[buffer(1)]], uint i [[thread_position_in_grid]]) { out[i] = float(n); }";
    let lib = dev.newLibraryWithSource_options_error(&NSString::from_str(&format!("#include <metal_stdlib>\nusing namespace metal;\n{src}")), None).unwrap();
    let pipe = dev.newComputePipelineStateWithFunction_error(&lib.newFunctionWithName(&NSString::from_str("one")).unwrap()).unwrap();
    let queue = dev.newCommandQueue().unwrap();
    let mut out = Shared::<f32>::zeros(&dev, 8).unwrap();
    let fails = |f: &dyn Fn(&mut Pass)| catch_unwind(AssertUnwindSafe(|| f(&mut Pass::new(&queue).unwrap()))).is_err();
    assert!(fails(&|p| p.threads(8, 1, 8)), "no pipeline");
    assert!(fails(&|p| p.bind(&pipe, &[], &[])), "no parameters");
    assert!(fails(&|p| p.bind(&pipe, &[0; 1025], &[])), "over 4096 bytes of parameters");
    {
        let many: Vec<&dyn Bind> = (0..31).map(|_| &out as &dyn Bind).collect();
        let r = catch_unwind(AssertUnwindSafe(|| Pass::new(&queue).unwrap().bind(&pipe, &[7], &many)));
        assert!(r.is_err(), "31 buffers");
        // Encoded, then a panic: nothing runs.
        let r = catch_unwind(AssertUnwindSafe(|| {
            let mut p = Pass::new(&queue).unwrap();
            p.bind(&pipe, &[7], &[&out]);
            p.threads(8, 1, 8);
            panic!("while encoding");
        }));
        assert!(r.is_err());
    }
    assert_eq!(out.view(), [0.0; 8]);
    // A command the device fails is an error (gpu_submit reads its status), from `finish` and from `cut`.
    use crate::gpu_fault::{inject, Fault};
    for fault in [Fault::Error, Fault::LateError] {
        inject(Some((0, fault)));
        let mut p = Pass::new(&queue).unwrap();
        p.bind(&pipe, &[5], &[&out]);
        p.threads(8, 1, 8);
        assert!(p.finish().unwrap_err().to_string().contains("injected"), "{fault:?}");
        inject(Some((0, fault)));
        let mut p = Pass::new(&queue).unwrap();
        p.bind(&pipe, &[5], &[&out]);
        p.threads(8, 1, 8);
        assert!(p.cut().unwrap_err().to_string().contains("injected"), "{fault:?}");
        assert!(catch_unwind(AssertUnwindSafe(|| p.threads(8, 1, 8))).is_err(), "a pass whose cut failed takes no commands");
    }
    assert_eq!(inject(None), None);
    out.view().fill(0.0);
    let mut p = Pass::new(&queue).unwrap();
    p.bind(&pipe, &[7], &[&out]);
    p.threads(8, 1, 1 << 20);
    p.threads(0, 1, 8);
    assert!(p.cut().unwrap() >= 0.0);
    p.bind(&pipe, &[7], &[&out]);
    p.threads(8, 1, 8);
    p.finish().unwrap();
    assert_eq!(out.view(), [7.0; 8]);
}
