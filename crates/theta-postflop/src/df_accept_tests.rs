//! The split (double-float) terminal sums' acceptance test (2026-12-22): the gpu-metal audit's
//! `interior_tiny_compatible_mass` (theta-audit-gpu-metal d9ca8de), where a hand's compatible opponent mass turns tiny
//! inside the tree through the betting (the root guard `tiny_compatible_mass` cannot see it) and f32 terminal sums
//! leave that hand's regrets as noise. Measured after one iteration from the same state and over a whole solve.
//! Run once as is (split sums) and once with `THETA_GPU_SUMS=f32` to compare: `--ignored --nocapture
//! df_accept_tests --test-threads 1`.

use theta_runtime::error::Error;
use crate::cards::parse_board;
use crate::range::Range;
use crate::tree::{Node, TreeConfig};
use crate::Game;

fn cfg(board: &str, stack: f64) -> TreeConfig {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: stack, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    cfg
}

const WIDE: &str = "22+,A2+,K2+,Q2+,J2+,T2+,92+,82s+,72s+,62s+,52s+,42s+,32s";

/// A kernel: run `n` iterations on the game and write it back; Ok(whether its terminal sums were split).
type Run = (&'static str, fn(&mut Game, u32) -> Result<bool, Error>);

fn kernels() -> Vec<Run> {
    #[allow(unused_mut)]
    let mut v: Vec<Run> = vec![];
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    v.extend([
        ("breadth-first", (|g, n| {
            let mut s = crate::gpu::GpuSolver::new(g)?;
            crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
            let split = s.split_sums();
            s.finish(g)?;
            Ok(split)
        }) as fn(&mut Game, u32) -> Result<bool, Error>),
        ("subtree", |g, n| {
            let mut s = crate::gpu_subtree::SubtreeSolver::new(g)?;
            crate::gpu_commands::in_commands(n, |n| s.iterate(n))?;
            let split = s.split_sums();
            s.finish(g);
            Ok(split)
        }),
    ]);
    #[cfg(feature = "gpu-cubecl")]
    v.push(("cubecl", |g, n| {
        let (client, _) = crate::gpu_cubecl::device()?;
        let mut s = crate::gpu_cubecl::CubeclSolver::new(client, g)?;
        if n == 1 {
            eprintln!("DF-ACCEPT cubecl sums: {}", s.sums_note().unwrap_or("split"));
        }
        s.iterate(n)?;
        let split = s.split_sums();
        s.finish(g)?;
        Ok(split)
    }));
    v
}

/// OOP's river root locked: hands holding As bet, every other hand bets 1e-5. IP's hands holding As then face a bet
/// range whose compatible mass is about 2e-4 of its total.
fn make() -> (Game, crate::cards::Card) {
    let mut g = Game::new(cfg("Ks 7d 2c 5h 9s", 150.0), [&Range::parse(WIDE).unwrap(), &Range::parse(WIDE).unwrap()]).unwrap();
    let Ok(Node::Action(a)) = crate::tree::find(&g.root, "r:0") else { panic!() };
    let (na, n) = (a.actions.len(), g.t.hands[0].len());
    let as_card = parse_board("As").unwrap()[0];
    let mut st = vec![0f32; na * n];
    for (h, &(c1, c2)) in g.t.hands[0].iter().enumerate() {
        let bet = if c1 == as_card || c2 == as_card { 1.0 } else { 1e-5 };
        st[n + h] = bet;
        st[h] = 1.0 - bet;
    }
    g.lock_strategy("r:0", &st, None).unwrap();
    (g, as_card)
}

fn node(g: &Game) -> &'static str {
    crate::tree::find(&g.root, "r:0:b50").map(|_| "r:0:b50").unwrap_or("r:0:b")
}

/// (actions, regrets, average strategy per hand) at `path`.
fn at(g: &Game, path: &str) -> (usize, Vec<f32>, Vec<Vec<f32>>) {
    let Ok(Node::Action(a)) = crate::tree::find(&g.root, path) else { panic!("{path}") };
    let na = a.actions.len();
    let n = a.regrets.len() / na;
    let avg = (0..n)
        .map(|h| {
            let tot: f32 = (0..na).map(|i| a.strat_sum[i * n + h]).sum();
            (0..na).map(|i| if tot > 0.0 { a.strat_sum[i * n + h] / tot } else { 1.0 / na as f32 }).collect()
        })
        .collect();
    (na, a.regrets.to_vec(), avg)
}

#[test]
#[ignore = "measurement"]
fn df_interior_tiny_compatible_mass() {
    if kernels().is_empty() {
        return;
    }
    let sums = if crate::subtree_plan::split_sums() { "split" } else { "f32" };
    let (probe, as_card) = make();
    let path = node(&probe);
    let is_as = |&(c1, c2): &(crate::cards::Card, crate::cards::Card)| c1 == as_card || c2 == as_card;
    // One iteration from the same state: the gap relative to each hand's own largest regret.
    let (mut cpu, _) = make();
    cpu.iterate();
    let (na, rc, _) = at(&cpu, path);
    let n = cpu.t.hands[1].len();
    let mut bad: Vec<String> = vec![];
    for (k, run) in kernels() {
        let (mut g, _) = make();
        let split = match run(&mut g, 1) {
            Ok(split) => split,
            Err(e) => {
                eprintln!("DF-ACCEPT {sums} | {k}: refused ({e})");
                continue;
            }
        };
        let (_, rg, _) = at(&g, path);
        let (mut worst_as, mut worst_other) = (0f32, 0f32);
        for (h, hand) in cpu.t.hands[1].iter().enumerate() {
            let own = (0..na).map(|i| rc[i * n + h].abs()).fold(0f32, f32::max);
            if own == 0.0 {
                continue;
            }
            let gap = (0..na).map(|i| (rc[i * n + h] - rg[i * n + h]).abs()).fold(0f32, f32::max) / own;
            if is_as(hand) { worst_as = worst_as.max(gap) } else { worst_other = worst_other.max(gap) }
        }
        eprintln!("DF-ACCEPT {sums} | one iteration | {k} at {path}: IP hands holding As {worst_as:.2e} of the hand's own row; other hands {worst_other:.2e}");
        // Split sums: the tiny compatible mass costs no precision (measured 2.2e-7 / 2.9e-7 on Metal; f32 1.6e-3 / 2.9e-3).
        if split {
            bad.extend((worst_as > 1e-5).then(|| format!("{k}: one iteration, IP hands holding As {worst_as:.2e} of their row with split sums")));
            bad.extend((worst_other > 1e-5).then(|| format!("{k}: one iteration, other hands {worst_other:.2e} of their row with split sums")));
        }
    }
    // A whole solve: the average strategy at the node (probability points) and each IP hand's root EV (% of the pot)
    // against the CPU's own solve, and the exploitability.
    let iters = 300;
    let (mut cpu, _) = make();
    for _ in 0..iters {
        cpu.iterate();
    }
    let (_, _, sc) = at(&cpu, path);
    let (ec, hc) = (cpu.exploitability_fast().0, cpu.hand_evs_fast(1));
    let pot = cpu.cfg.pot;
    for (k, run) in kernels() {
        let (mut g, _) = make();
        let split = match run(&mut g, iters) {
            Ok(split) => split,
            Err(e) => {
                eprintln!("DF-ACCEPT {sums} | {k}: refused ({e})");
                continue;
            }
        };
        let (_, _, sg) = at(&g, path);
        let (eg, hg) = (g.exploitability_fast().0, g.hand_evs_fast(1));
        let (mut s_as, mut s_other, mut e_as, mut e_other) = (0f32, 0f32, 0f64, 0f64);
        for (h, hand) in cpu.t.hands[1].iter().enumerate() {
            let ds = sc[h].iter().zip(&sg[h]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max) * 100.0;
            let de = (hc[h] - hg[h]).abs() * 100.0 / pot;
            if is_as(hand) {
                (s_as, e_as) = (s_as.max(ds), e_as.max(de));
            } else {
                (s_other, e_other) = (s_other.max(ds), e_other.max(de));
            }
        }
        eprintln!(
            "DF-ACCEPT {sums} | {iters} iterations | {k}: at {path} strategy gap (points) As {s_as:.3} other {s_other:.3}; root EV gap (% pot) As {e_as:.4} other {e_other:.4}; exploitability {:.4} vs CPU {:.4} (% pot)",
            eg * 100.0 / pot,
            ec * 100.0 / pot
        );
        // Split sums: the CPU's strategy at the node within 0.05 points (measured 0.000; f32 breadth-first 0.164).
        if split && s_as.max(s_other) > 0.05 {
            bad.push(format!("{k}: {iters} iterations, strategy gap at {path} As {s_as:.3} other {s_other:.3} points with split sums"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// Split sums required (`THETA_GPU_SUMS=split`): the run reports its sums, and a kernel that would use f32 refuses (CubeCL on a 32 KB device
/// with the wide river); Metal keeps split by choosing the breadth-first kernel when the subtree one cannot.
#[test]
fn split_required_refuses_f32() {
    use crate::gpu_kernel::{Family, GpuRun};
    crate::subtree_plan::REQUIRE_SPLIT.with(|r| r.set(true));
    let families: Vec<Family> = vec![
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        Family::Metal,
        #[cfg(feature = "gpu-cubecl")]
        Family::Cubecl,
    ];
    for f in families {
        let mut g = make().0;
        match GpuRun::start_with(&mut g, f) {
            Ok(run) => {
                eprintln!("{f:?}: {:?} kernel, sums {}", run.kernel(), run.sums());
                assert_eq!(run.sums(), "split");
            }
            Err(e) => {
                eprintln!("{f:?}: refused: {e}");
                // No device, or a refusal for another reason: the same without the requirement.
                crate::subtree_plan::REQUIRE_SPLIT.with(|r| r.set(false));
                let free = GpuRun::start_with(&mut make().0, f).map(|r| r.sums());
                crate::subtree_plan::REQUIRE_SPLIT.with(|r| r.set(true));
                assert!(e.to_string().contains("split sums required") && free == Ok("f32") || free.is_err(), "{e} / {free:?}");
            }
        }
    }
    crate::subtree_plan::REQUIRE_SPLIT.with(|r| r.set(false));
}
