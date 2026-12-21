//! Tests of the 3-player GPU kernels against the CPU engine (`multiway`), backend-agnostic: every check takes the
//! backend as a closure or a [`TermEval`], so the Metal kernel (`gpu_multiway`) and the CubeCL one run the same
//! checks. Spots are built here without theta-api (chip EV as a plain [`EndValue`]).
//!
//! - `check_terminals`: every terminal and traverser of a game, random reaches with zeros, against the CPU's
//!   `Terminal::eval` (f64 sums), within `1e-6` of the terminal's largest |value|.
//! - `check_solve`: the same iterations on the CPU and the GPU from a fresh game each; every player's best-response
//!   gain and EV (both measured by the CPU from the written-back state) within 0.2 % of the pot and the root decisions'
//!   frequencies within 2 points, or else principle 8's iterative-solver contract (a 10x reference solve and a band of
//!   last-bit-perturbed CPU runs); a second GPU run gives the same bits.

use crate::cards::parse_board;
use crate::gpu_multiway_plan::{self as plan, Plan3};
use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use crate::multiway::showdown::{Kind, Terminal};
use crate::multiway::solver::Game;
use crate::multiway::tree::{StreetMenu, TreeConfig, UNIT};
use std::sync::Arc;

/// Chip EV: each seat's final stack in chips.
struct ChipEv;

impl EndValue for ChipEv {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// Small deterministic generator.
pub(crate) struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A range of about `density` of the combos, weights in (0.2, 1]; `symmetric`: the weight depends only on the ranks and
/// whether the combo is suited (every suit swap keeps it, so suit isomorphism applies).
pub(crate) fn range(seed: u64, density: f32, symmetric: bool) -> Vec<f32> {
    let cc = crate::multiway::showdown::combo_cards_table();
    (0..1326)
        .map(|c| {
            let (a, b) = cc[c];
            let key = if symmetric {
                let (ra, rb) = ((a / 4) as u64, (b / 4) as u64);
                (ra.max(rb) * 13 + ra.min(rb)) * 2 + (a % 4 == b % 4) as u64
            } else {
                c as u64
            };
            let mut r = Rng(seed ^ key.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x2545f4914f6cdd1d);
            for _ in 0..3 {
                r.next();
            }
            if r.next() < density {
                0.2 + 0.8 * r.next()
            } else {
                0.0
            }
        })
        .collect()
}

/// A stress range: a few heavy combos (weight 1) and the rest of about `density` of the combos near zero (1e-4 to
/// 1e-3), so that hands blocking the heavy combos have values made of large cancelling sums (the heads-up kernels'
/// f32-sum finding, 2026-12-21).
pub(crate) fn range_stress(seed: u64, density: f32, heavy: usize) -> Vec<f32> {
    let mut r = range(seed, density, false);
    for x in r.iter_mut() {
        *x *= 1e-3;
    }
    let mut g = Rng(seed ^ 0x5bd1e995);
    for _ in 0..heavy {
        let c = (g.next() * 1326.0) as usize % 1326;
        r[c] = 1.0;
    }
    r
}

/// A 3-player spot: board, pot and stacks in chips, every player the same menu per street (flop, turn, river).
pub(crate) struct Spot {
    pub board: &'static str,
    pub pot: f64,
    pub stacks: [f64; 3],
    pub menus: [StreetMenu; 3],
    pub cap: u32,
    pub ranges: [Vec<f32>; 3],
    pub rake: bool,
}

pub(crate) fn menu(bet: &[f64], raise: &[f64], allin: bool) -> StreetMenu {
    StreetMenu { bet: bet.to_vec(), raise: raise.to_vec(), allin }
}

impl Spot {
    pub fn game(&self, compress: bool) -> Game {
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let stacks: Vec<i64> = self.stacks.iter().map(|&s| u(s)).collect();
        let cfg = TreeConfig {
            board: parse_board(self.board).unwrap(),
            pot: u(self.pot),
            stacks: stacks.clone(),
            menus: vec![self.menus.clone(); 3],
            cap: self.cap,
            allin_threshold: 0.0,
            caps: Default::default(),
            round_to: UNIT,
            sit_out: vec![false; 3],
            iso_swaps: [true; 6],
        };
        let payoff = PayoffModel {
            value: Arc::new(ChipEv),
            seat: vec![0, 1, 2],
            behind: stacks.clone(),
            pot: u(self.pot),
            rake: self.rake.then_some(crate::multiway::payoff::RakeRule { fraction: 0.05, cap: u(3.0) }),
            baseline: self.stacks.to_vec(),
        };
        Game::new_with(cfg, &self.ranges, &payoff, Kind::Fast, 8 << 30, Some(compress)).unwrap()
    }
}

/// A river with side pots (stacks 97.5 / 60 / 80), wide ranges, bets and raises.
pub(crate) fn river_wide() -> Spot {
    Spot {
        board: "Ks 8d 4c 7h 2s",
        pot: 9.0,
        stacks: [97.5, 60.0, 80.0],
        menus: [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)],
        cap: 2,
        ranges: [range(1, 0.35, false), range(2, 0.25, false), range(3, 0.2, false)],
        rake: true,
    }
}

/// A river whose ranges are a few heavy combos over near-zero weights (`range_stress`).
pub(crate) fn river_stress() -> Spot {
    Spot {
        board: "Ah Td 6c 3s 2h",
        pot: 10.0,
        stacks: [30.0, 45.0, 60.0],
        menus: [menu(&[], &[], false), menu(&[], &[], false), menu(&[75.0], &[], true)],
        cap: 2,
        ranges: [range(21, 0.3, false), range_stress(22, 0.3, 4), range_stress(23, 0.3, 3)],
        rake: false,
    }
}

/// A turn (a river card dealt), bets and all-ins, narrower ranges.
pub(crate) fn turn_small() -> Spot {
    Spot {
        board: "Qh 9c 5d 2s",
        pot: 12.0,
        stacks: [40.0, 55.0, 30.0],
        menus: [menu(&[], &[], false), menu(&[66.0], &[], true), menu(&[75.0], &[], true)],
        cap: 1,
        ranges: [range(4, 0.08, false), range(5, 0.06, false), range(6, 0.07, false)],
        rake: false,
    }
}

/// The leaf-net label tree's shape (flop 33 %, turn and river check or all-in, all-in raises, cap 2) on a small flop
/// with narrow ranges.
pub(crate) fn flop_label_small() -> Spot {
    Spot {
        board: "Jc 7c 6d",
        pot: 10.0,
        stacks: [45.0, 50.0, 90.0],
        menus: [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)],
        cap: 2,
        ranges: [range(7, 0.025, false), range(8, 0.02, false), range(9, 0.02, false)],
        rake: false,
    }
}

/// A turn with suit-symmetric ranges on a board two suits are absent from (hearts and clubs swap): suit isomorphism.
pub(crate) fn turn_iso() -> Spot {
    Spot {
        board: "Ks 8s 4d 7d",
        pot: 10.0,
        stacks: [50.0, 50.0, 50.0],
        menus: [menu(&[], &[], false), menu(&[50.0], &[], true), menu(&[50.0], &[], true)],
        cap: 1,
        ranges: [range(10, 0.07, true), range(11, 0.06, true), range(12, 0.06, true)],
        rake: false,
    }
}

/// A backend's single-terminal evaluation (`GpuMultiway::eval_terminal`).
pub(crate) trait TermEval {
    fn plan(&self) -> &Plan3;
    fn eval(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Vec<f32>;
}

/// Every terminal and traverser of `game` on the backend against the CPU's `Terminal::eval`; returns the largest
/// error relative to the terminal's largest |value| and the terminals checked.
pub(crate) fn check_terminals(game: &Game, be: &mut dyn TermEval, seed: u64, tol: f64) -> (f64, usize) {
    let ctx = &game.ctx;
    let mut rng = Rng(seed);
    let mut worst = 0f64;
    let mut tested = 0;
    let entries: Vec<(u32, u32, u32)> = {
        let p = be.plan();
        p.term.iter().flat_map(|&(lo, hi)| (lo..hi).map(|at| (at, p.tpay[at as usize], p.tctx[at as usize]))).collect()
    };
    for (at, pay, cx) in entries {
        for trav in 0..3u32 {
            let reach: Vec<Vec<f32>> = ctx.hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.3 { 0.0 } else { rng.next() }).collect()).collect();
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let river = (cx as usize) < ctx.rivers.len();
            let t = Terminal {
                trav: trav as usize,
                hands: &ctx.hands,
                strength: if river { &ctx.rivers[cx as usize].strength } else { &ctx.zero_strength },
                n_strength: if river { ctx.rivers[cx as usize].n_strength } else { 1 },
                reach: &refs,
                table: &ctx.payoffs[pay as usize],
                folded: &ctx.folded[pay as usize],
                board: if river { ctx.rivers[cx as usize].board } else { ctx.board_mask },
                order: Some(if river { &ctx.rivers[cx as usize].order } else { &ctx.natural }),
            };
            let n = ctx.hands[trav as usize].len();
            let mut cpu = vec![0f32; n];
            t.eval(Kind::Fast, &mut cpu);
            let gpu = be.eval(at, trav, [&reach[0], &reach[1], &reach[2]]);
            let scale = cpu.iter().map(|x| x.abs() as f64).fold(1e-30, f64::max);
            for h in 0..n {
                let e = (gpu[h] as f64 - cpu[h] as f64).abs() / scale;
                assert!(e <= tol, "terminal {at} (payoff {pay}, context {cx}) trav {trav} hand {h}: gpu {} vs cpu {} (scale {scale})", gpu[h], cpu[h]);
                worst = worst.max(e);
            }
            tested += 1;
        }
    }
    (worst, tested)
}

/// The action frequencies of the first `k` decisions (breadth-first), weighted by the actor's starting range.
pub(crate) fn root_freqs(g: &Game, k: usize) -> Vec<f64> {
    let mut out = vec![];
    let mut seen = 0;
    plan::walk_decisions(&g.root, &mut |a| {
        if seen >= k {
            return;
        }
        seen += 1;
        let w = &g.ctx.init[a.player];
        let nh = w.len();
        let s = a.average_strategy(nh);
        let tot: f64 = w.iter().map(|&x| x as f64).sum();
        for i in 0..a.actions.len() {
            out.push((0..nh).map(|h| w[h] as f64 * s[i * nh + h] as f64).sum::<f64>() / tot);
        }
    });
    out
}

/// Every decision's regrets and sums as bits (determinism).
pub(crate) fn state_bits(g: &Game) -> Vec<u32> {
    let mut out = vec![];
    plan::walk_decisions(&g.root, &mut |a| {
        let (r, s) = a.state();
        out.extend(r.iter().map(|x| x.to_bits()));
        out.extend(s.iter().map(|x| x.to_bits()));
    });
    out
}

/// The gap of a GPU solve to the CPU's.
#[derive(Debug)]
pub(crate) struct Gap3 {
    /// Largest |EV| and |gain| differences, % of the pot; largest frequency difference, points.
    pub ev_pct: f64,
    pub gain_pct: f64,
    pub freq: f64,
}

/// `iters` iterations of `make()` on the CPU and with `solve` (the backend), compared (see the module comment); `low`:
/// both in the low-memory last iterate. Also runs `solve` twice and requires the same bits.
pub(crate) fn check_solve(name: &str, make: &dyn Fn() -> Game, iters: u32, low: bool, solve: &dyn Fn(&mut Game, u32) -> Result<(), String>, bar_pct: f64) -> Gap3 {
    let prep = |g: &mut Game| {
        if low {
            g.set_last_iterate();
        }
    };
    let mut cpu = make();
    prep(&mut cpu);
    for _ in 0..iters {
        cpu.iterate();
    }
    let mut gpu = make();
    prep(&mut gpu);
    solve(&mut gpu, iters).unwrap();
    assert_eq!(gpu.iterations, iters);
    let mut again = make();
    prep(&mut again);
    solve(&mut again, iters).unwrap();
    assert!(state_bits(&gpu) == state_bits(&again), "{name}: two GPU runs differ");
    let pot = cpu.ctx.cfg.pot as f64 / UNIT as f64;
    let (ev_c, gain_c) = cpu.exploitability();
    let (ev_g, gain_g) = gpu.exploitability();
    let pct = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
    let fq = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs() * 100.0).fold(0.0, f64::max);
    let (fc, fg) = (root_freqs(&cpu, 6), root_freqs(&gpu, 6));
    let gap = Gap3 { ev_pct: pct(&ev_c, &ev_g), gain_pct: pct(&gain_c, &gain_g), freq: fq(&fc, &fg) };
    eprintln!("gpu3-vs-cpu {name}: {gap:?}");
    if gap.ev_pct <= bar_pct && gap.gain_pct <= bar_pct && gap.freq <= 2.0 {
        return gap;
    }
    // Apart by more than the plain bar: principle 8's iterative-solver contract (docs/ARCHITECTURE.md). 3-way CFR
    // amplifies last-bit differences (f32 sums) into another point of the same convergence band, so the GPU is judged
    // against a reference solve of 10x the iterations (CPU) and a band of CPU runs under last-bit perturbations (every
    // starting weight moved by a relative 1e-6, two seeds): its EVs no further from the reference than the band's
    // furthest run (+ 25 % + 0.01 % of the pot), its largest gain no worse than the band's worst (+ 25 % + 0.01 %),
    // its root frequencies within the band's spread around the CPU (+ 2 points).
    let mut band = vec![(ev_c.clone(), gain_c.clone(), fc.clone())];
    for seed in [0xa076_1d64_78bd_642fu64, 0xe703_7ed1_a0b4_28db] {
        let mut ctl = make();
        prep(&mut ctl);
        let mut rng = Rng(seed);
        for row in ctl.ctx.init.iter_mut() {
            for x in row.iter_mut() {
                *x *= 1.0 + 1e-6 * (rng.next() - 0.5);
            }
        }
        for _ in 0..iters {
            ctl.iterate();
        }
        let (e, g) = ctl.exploitability();
        band.push((e, g, root_freqs(&ctl, 6)));
    }
    let mut reference = make();
    prep(&mut reference);
    for _ in 0..10 * iters {
        reference.iterate();
    }
    let (ev_r, _) = reference.exploitability();
    let worst = |g: &[f64]| g.iter().cloned().fold(0.0, f64::max) * 100.0 / pot;
    let band_ev = band.iter().map(|b| pct(&b.0, &ev_r)).fold(0.0, f64::max);
    let band_gain = band.iter().map(|b| worst(&b.1)).fold(0.0, f64::max);
    let band_freq = band.iter().map(|b| fq(&b.2, &fc)).fold(0.0, f64::max);
    let (gpu_ev, gpu_gain) = (pct(&ev_g, &ev_r), worst(&gain_g));
    eprintln!(
        "gpu3 contract {name}: EV to the {}-iteration reference gpu {gpu_ev:.4} band {band_ev:.4} % pot; largest gain gpu {gpu_gain:.4} band {band_gain:.4} % pot; frequencies gpu {:.3} band {band_freq:.3} points",
        10 * iters,
        gap.freq
    );
    assert!(gpu_ev <= band_ev * 1.25 + 0.01, "{name}: EVs {gpu_ev:.4} % pot from the reference, the CPU band {band_ev:.4}");
    assert!(gpu_gain <= band_gain * 1.25 + 0.01, "{name}: largest gain {gpu_gain:.4} % pot, the CPU band {band_gain:.4}");
    assert!(gap.freq <= band_freq + 2.0, "{name}: frequencies {:.3} points from the CPU, the band {band_freq:.3}", gap.freq);
    gap
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
mod metal {
    use super::*;
    use crate::gpu_multiway::{solve_to, GpuMultiway};

    impl TermEval for GpuMultiway {
        fn plan(&self) -> &Plan3 {
            GpuMultiway::plan(self)
        }
        fn eval(&mut self, at: u32, trav: u32, reach: [&[f32]; 3]) -> Vec<f32> {
            self.eval_terminal(at, trav, reach)
        }
    }

    fn gpu() -> bool {
        let ok = GpuMultiway::available();
        if !ok {
            eprintln!("no Metal device: skipped");
        }
        ok
    }

    fn terminals(spot: Spot, seed: u64) {
        if !gpu() {
            return;
        }
        let g = spot.game(false);
        let mut be = GpuMultiway::new(&g).unwrap();
        let (worst, n) = check_terminals(&g, &mut be, seed, 1e-6);
        eprintln!("terminals {} checked, worst {worst:.2e} of the largest value", n);
        assert!(n > 10);
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_terminals_match_the_cpu_river() {
        terminals(river_wide(), 0x9e3779b97f4a7c15);
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_terminals_match_the_cpu_turn() {
        terminals(turn_small(), 0x2545f4914f6cdd1d);
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_terminals_match_the_cpu_stress() {
        terminals(river_stress(), 0x51_7cc1_b727_220a);
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_stress() {
        if gpu() {
            check_solve("river_stress", &|| river_stress().game(false), 60, false, &solve_to, 0.2);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_river() {
        if gpu() {
            check_solve("river_wide", &|| river_wide().game(false), 60, false, &solve_to, 0.2);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_turn() {
        if gpu() {
            check_solve("turn_small", &|| turn_small().game(false), 40, false, &solve_to, 0.2);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_turn_isomorphic() {
        if gpu() {
            let g = turn_iso().game(false);
            assert!(!GpuMultiway::new(&g).unwrap().plan().iso.is_empty(), "the spot should have isomorphic cards");
            check_solve("turn_iso", &|| turn_iso().game(false), 40, false, &solve_to, 0.2);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_flop_label_tree() {
        if gpu() {
            check_solve("flop_label_small", &|| flop_label_small().game(false), 12, false, &solve_to, 0.2);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_low_memory_matches_the_cpu() {
        if gpu() {
            check_solve("river_wide_low_memory", &|| river_wide().game(false), 60, true, &solve_to, 0.5);
        }
    }

    /// 16-bit games: the GPU keeps f32 (decoded in, encoded on write-back), the CPU rounds every update, so the GPU
    /// is compared with the CPU's 16-bit solve within the gap the CPU's own f32 solve has to it plus the f32 bar.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_16bit_game_matches_the_cpu() {
        if !gpu() {
            return;
        }
        let iters = 40;
        let mut c32 = turn_small().game(false);
        let mut c16 = turn_small().game(true);
        for _ in 0..iters {
            c32.iterate();
            c16.iterate();
        }
        let pot = c32.ctx.cfg.pot as f64 / UNIT as f64;
        let (e32, g32) = c32.exploitability();
        let (e16, g16) = c16.exploitability();
        let gap = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
        let reference = gap(&e32, &e16).max(gap(&g32, &g16));
        let mut gg = turn_small().game(true);
        solve_to(&mut gg, iters).unwrap();
        let (eg, ggain) = gg.exploitability();
        let d = gap(&eg, &e16).max(gap(&ggain, &g16));
        eprintln!("gpu3 16-bit: GPU vs CPU 16-bit {d:.4} % pot, CPU f32 vs 16-bit {reference:.4} % pot");
        assert!(d <= 2.0 * reference + 0.2, "16-bit: {d} vs reference {reference}");
    }

    /// The GPU's own exploitability (f32 terminal sums) against the CPU's on the same written-back state.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_exploitability_matches_the_cpus() {
        if !gpu() {
            return;
        }
        let mut g = turn_small().game(false);
        let mut s = GpuMultiway::new(&g).unwrap();
        s.iterate(30);
        let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
        let (ev_g, gain_g) = s.exploitability(&g, &norm);
        s.write_back(&mut g);
        let (ev_c, gain_c) = g.exploitability();
        let pot = g.ctx.cfg.pot as f64 / UNIT as f64;
        for p in 0..3 {
            assert!((ev_g[p] - ev_c[p]).abs() * 100.0 / pot <= 0.01, "EV {p}: {} vs {}", ev_g[p], ev_c[p]);
            assert!((gain_g[p] - gain_c[p]).abs() * 100.0 / pot <= 0.01, "gain {p}: {} vs {}", gain_g[p], gain_c[p]);
        }
        // Iterating on after the measurement continues as if it had not happened.
        s.iterate(5);
        let mut h = turn_small().game(false);
        solve_to(&mut h, 35).unwrap();
        s.write_back(&mut g);
        assert!(state_bits(&g) == state_bits(&h), "a measurement changed the solve");
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_refuses_with_the_reason() {
        let mut g = turn_small().game(false);
        g.algorithm = crate::multiway::solver::Algorithm::PcfrPlus;
        assert!(plan::unsupported(&g).unwrap().contains("algorithm"));
        let g = turn_small().game(false);
        assert!(plan::unsupported(&g).is_none());
    }
}


/// The double-float canary (any backend: `sum` adds the slice in one GPU thread with the shared double-float header
/// and returns (hi, lo)): 1 + 1000 x 2^-30 needs more than f32's 24 bits; the low word must carry it and the pair
/// must be exact. Fails under fast math (wgpu on Metal: expected to fail, not run).
pub(crate) fn check_df_canary(sum: impl Fn(&[f32]) -> Result<(f32, f32), String>) {
    let tiny = (-30f32).exp2();
    let mut xs = vec![1.0f32];
    xs.extend(std::iter::repeat_n(tiny, 1000));
    let (hi, lo) = sum(&xs).unwrap();
    assert!(lo != 0.0, "the low word is 0: the double-float sum lost its error term (fast math?)");
    assert_eq!(hi as f64 + lo as f64, 1.0 + 1000.0 * (tiny as f64), "double-float sum not exact: {hi} + {lo}");
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
mod gpu_df_tests {
    #[test]
    fn gpu_df_canary_metal() {
        if !crate::gpu_multiway::GpuMultiway::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        super::check_df_canary(crate::gpu_multiway::df_canary);
    }
}
