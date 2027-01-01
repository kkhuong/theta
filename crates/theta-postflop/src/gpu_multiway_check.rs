//! Tests of the 3-player GPU kernels against the CPU engine (`multiway`), backend-agnostic: every check takes the
//! backend as a closure or a [`TermEval`], so the Metal kernel (`gpu_multiway`) and the CubeCL one run the same
//! checks. Spots are built here without theta-api (chip EV and the tournament payoffs of `gpu_multiway_pays`).
//!
//! - `check_terminals`: every terminal and traverser of a game, random reaches with zeros, against the CPU's
//!   `Terminal::eval` (f64 sums), within `1e-6` of the terminal's largest |value|.
//! - `check_solve`: the same iterations on the CPU and the GPU from a fresh game each; every player's best-response
//!   gain and EV (both measured by the CPU from the written-back state) within 0.2 % of the pot and the root decisions'
//!   frequencies within 2 points, or else principle 8's iterative-solver contract (a 10x reference solve and a band of
//!   last-bit-perturbed CPU runs); a second GPU run gives the same bits.

use theta_runtime::error::Error;
use crate::cards::parse_board;
use crate::gpu_multiway_plan::{self as plan, Plan3};
use crate::gpu_multiway_pays::Pays;
use crate::multiway::payoff::PayoffModel;
use crate::multiway::showdown::{Kind, Terminal};
use crate::multiway::solver::Game;
use crate::multiway::tree::{TreeConfig, UNIT};
use crate::tree::StreetSizes;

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
/// 1e-3), so that hands blocking the heavy combos have values made of large cancelling sums (the 2-way kernels'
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
    /// Put in before the board (with a stack of 0: who can win which part of the pot).
    pub put_in: [f64; 3],
    pub menus: [StreetSizes; 3],
    pub cap: u32,
    pub ranges: [Vec<f32>; 3],
    pub rake: bool,
    pub pays: Pays,
}

pub(crate) fn menu(bet: &[f64], raise: &[f64], allin: bool) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: raise.to_vec(), allin, ..Default::default() }
}

impl Spot {
    pub fn game(&self, compress: bool) -> Game {
        self.game_with(compress, true)
    }

    /// The full tree: no suit isomorphism (every turn and river card its own subtree).
    pub fn game_full(&self) -> Game {
        self.game_with(false, false)
    }

    fn game_with(&self, compress: bool, iso: bool) -> Game {
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let stacks: Vec<i64> = self.stacks.iter().map(|&s| u(s)).collect();
        let (value, behind) = self.pays.model(&stacks);
        let cfg = TreeConfig {
            board: parse_board(self.board).unwrap(),
            pot: u(self.pot),
            stacks: stacks.clone(),
            menus: vec![self.menus.clone(); 3],
            cap: self.cap,
            allin_threshold: 0.0,
            allin_commit: [0.0; 3],
            caps: Default::default(),
            round_to: UNIT,
            chip: crate::multiway::tree::UNIT,
            sit_out: vec![false; 3],
            iso_swaps: [iso; 6],
        };
        let rake = self.rake.then_some(crate::multiway::payoff::RakeRule { fraction: 0.05, cap: u(3.0) });
        let before = crate::multiway::payoff::Before::of(&self.put_in.map(u), &[], &stacks, u(self.pot)).unwrap();
        let payoff = PayoffModel::new(value, vec![0, 1, 2], behind, u(self.pot), before, rake, crate::multiway::tree::UNIT).unwrap();
        Game::new_with(cfg, &self.ranges, &payoff, Kind::Fast, 8 << 30, Some(compress)).unwrap()
    }
}

/// A river with side pots (stacks 97.5 / 60 / 80), wide ranges, bets and raises.
pub(crate) fn river_wide() -> Spot {
    Spot {
        board: "Ks 8d 4c 7h 2s",
        pot: 9.0,
        stacks: [97.5, 60.0, 80.0],
        put_in: [0.0; 3],
        menus: [menu(&[], &[], false), menu(&[], &[], false), menu(&[50.0], &[100.0], true)],
        cap: 2,
        ranges: [range(1, 0.35, false), range(2, 0.25, false), range(3, 0.2, false)],
        rake: true,
        pays: Pays::Chips,
    }
}

/// `river_wide` with the ranges growing in seat order: every traverser's second opponent has the larger range. The
/// terminal kernel walks the smaller range of two opponents, which with three hands live would need the payoffs
/// transposed; a version that swapped without it (2026-12-21, never committed) passed every spot whose ranges shrink.
pub(crate) fn river_growing() -> Spot {
    Spot { ranges: [range(1, 0.2, false), range(2, 0.25, false), range(3, 0.35, false)], ..river_wide() }
}

/// A river with a side pot made before the board: the second player was all-in with half of what the others put in, and the third is all-in for less than the first bets.
pub(crate) fn river_side_pot() -> Spot {
    Spot { pot: 30.0, stacks: [97.5, 0.0, 40.0], put_in: [12.0, 6.0, 12.0], ..river_wide() }
}

/// A river whose ranges are a few heavy combos over near-zero weights (`range_stress`).
pub(crate) fn river_stress() -> Spot {
    Spot {
        board: "Ah Td 6c 3s 2h",
        pot: 10.0,
        stacks: [30.0, 45.0, 60.0],
        put_in: [0.0; 3],
        menus: [menu(&[], &[], false), menu(&[], &[], false), menu(&[75.0], &[], true)],
        cap: 2,
        ranges: [range(21, 0.3, false), range_stress(22, 0.3, 4), range_stress(23, 0.3, 3)],
        rake: false,
        pays: Pays::Chips,
    }
}

/// A turn (a river card dealt), bets and all-ins, narrower ranges.
pub(crate) fn turn_small() -> Spot {
    Spot {
        board: "Qh 9c 5d 2s",
        pot: 12.0,
        stacks: [40.0, 55.0, 30.0],
        put_in: [0.0; 3],
        menus: [menu(&[], &[], false), menu(&[66.0], &[], true), menu(&[75.0], &[], true)],
        cap: 1,
        ranges: [range(4, 0.08, false), range(5, 0.06, false), range(6, 0.07, false)],
        rake: false,
        pays: Pays::Chips,
    }
}

/// The leaf-net label tree's shape (flop 33 %, turn and river check or all-in, all-in raises, cap 2) on a small flop
/// with narrow ranges.
pub(crate) fn flop_label_small() -> Spot {
    Spot {
        board: "Jc 7c 6d",
        pot: 10.0,
        stacks: [45.0, 50.0, 90.0],
        put_in: [0.0; 3],
        menus: [menu(&[33.0], &[], true), menu(&[], &[], true), menu(&[], &[], true)],
        cap: 2,
        ranges: [range(7, 0.025, false), range(8, 0.02, false), range(9, 0.02, false)],
        rake: false,
        pays: Pays::Chips,
    }
}

/// A turn with suit-symmetric ranges on a board two suits are absent from (hearts and clubs swap): suit isomorphism.
pub(crate) fn turn_iso() -> Spot {
    Spot {
        board: "Ks 8s 4d 7d",
        pot: 10.0,
        stacks: [50.0, 50.0, 50.0],
        put_in: [0.0; 3],
        menus: [menu(&[], &[], false), menu(&[50.0], &[], true), menu(&[50.0], &[], true)],
        cap: 1,
        ranges: [range(10, 0.07, true), range(11, 0.06, true), range(12, 0.06, true)],
        rake: false,
        pays: Pays::Chips,
    }
}

/// `spot`'s game with `k` folded players' cards modelled (`Game::set_bunching`, the marginal weights).
pub(crate) fn bunched(spot: &Spot, k: usize) -> Game {
    bunched_in(spot, k, false)
}

/// The same, in 16-bit storage with `compress`.
pub(crate) fn bunched_in(spot: &Spot, k: usize, compress: bool) -> Game {
    let mut g = spot.game(compress);
    let b = crate::bunching_spots::weights(spot.board, k);
    g.set_bunching(k, &|dead| b.rho_mask(dead)).unwrap();
    g
}

/// The 3-way bunching spots: (name, spot, folded players). Six on the river: two move its EVs by only 0.05 % of the pot.
pub(crate) fn bunching_spots() -> [(&'static str, Spot, usize); 3] {
    [("river", river_wide(), 6), ("turn", turn_small(), 5), ("isomorphic turn", turn_iso(), 5)]
}

/// Bunching on the 3-way kernels: every terminal of a river, a turn and an isomorphic turn within `tol` of the CPU's
/// `bunching::eval`, then the solves; after two iterations each is at least a hundred times nearer to the CPU's than
/// the CPU's without bunching is (a kernel that ignored the weights would fail). `solver` puts a game on the GPU.
pub(crate) fn check_bunching(eval: &mut dyn FnMut(&Game) -> Box<dyn TermEval>, solve: &dyn Fn(&mut Game, u32) -> Result<(), Error>) {
    const EARLY: u32 = 2;
    for (name, spot, k) in bunching_spots() {
        let g = bunched(&spot, k);
        let mut be = eval(&g);
        assert!(!be.plan().mq.is_empty());
        let (worst, n) = check_terminals(&g, be.as_mut(), 77, 1e-6);
        eprintln!("{name}: {n} terminals, worst {worst:.1e}");
        check_solve(name, &|| bunched(&spot, k), 100, false, solve, 0.2);
        // Did the solve use the weights: after a few iterations the two agree to rounding. After 100 they no longer tell: a
        // 1e-6 change of the CPU's own starting weights moves its EVs by 0.04 % of the pot, bunching by 0.2 %
        // (results/bunching_default_2026-12-24, raw/3way_divergence.txt).
        let (mut on, mut off, mut gpu) = (bunched(&spot, k), spot.game(false), bunched(&spot, k));
        for _ in 0..EARLY {
            on.iterate();
            off.iterate();
        }
        solve(&mut gpu, EARLY).unwrap();
        let pot = on.ctx.cfg.pot as f64 / UNIT as f64;
        let evs = on.exploitability().0;
        let apart = |g: &Game| g.exploitability().0.iter().zip(&evs).map(|(x, y)| (x - y).abs() / pot * 100.0).fold(0.0, f64::max);
        let (near, far) = (apart(&gpu), apart(&off));
        eprintln!("{name}: after {EARLY} iterations the GPU is {near:.6} % of the pot away, no bunching {far:.3} %");
        assert!(near < 1e-3 && far > 100.0 * near, "{name}: {near} % of the pot from the CPU, no bunching {far}");
    }
}

/// The starting pot in the payoff's unit: chips, or what it is worth in $ (`plan::stakes`).
pub(crate) fn pot_worth(g: &Game) -> f64 {
    if plan::any_pairs(g) { plan::stakes(g).0 } else { g.ctx.cfg.pot as f64 / UNIT as f64 }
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
    // Every node's board: the root's and the cards dealt above it.
    let boards: Vec<u64> = {
        let p = be.plan();
        let mut b = vec![ctx.board_mask; p.nodes as usize];
        for v in 1..b.len() {
            let u = p.par[v] as usize;
            b[v] = b[u] | if p.kind[u] == plan::CHANCE { 1 << p.edge[v] } else { 0 };
        }
        b
    };
    for (at, pay, cx) in entries {
        for trav in 0..3u32 {
            let reach: Vec<Vec<f32>> = ctx.hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.3 { 0.0 } else { rng.next() }).collect()).collect();
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let river = (cx as usize) < ctx.rivers.len();
            // With bunching the terminal's own board picks the weights (a fold's too).
            let board = if ctx.bunching.is_some() { boards[be.plan().list[at as usize] as usize] } else if river { ctx.rivers[cx as usize].board } else { ctx.board_mask };
            let t = Terminal {
                trav: trav as usize,
                hands: &ctx.hands,
                strength: if river { &ctx.rivers[cx as usize].strength } else { &ctx.zero_strength },
                n_strength: if river { ctx.rivers[cx as usize].n_strength } else { 1 },
                reach: &refs,
                table: &ctx.payoffs[pay as usize],
                folded: &ctx.folded[pay as usize],
                board,
                order: Some(if river { &ctx.rivers[cx as usize].order } else { &ctx.natural }),
            };
            let n = ctx.hands[trav as usize].len();
            let mut cpu = vec![0f32; n];
            crate::multiway::bunching::eval(ctx.bunching.as_deref(), &t, Kind::Fast, &mut cpu);
            let gpu = be.eval(at, trav, [&reach[0], &reach[1], &reach[2]]);
            let scale = cpu.iter().map(|x| x.abs() as f64).fold(1e-30, f64::max);
            // What failed, by hand, with the payoffs: one kernel path covers each pattern of live hands.
            let bad: Vec<usize> = (0..n).filter(|&h| (gpu[h] as f64 - cpu[h] as f64).abs() / scale > tol).collect();
            if !bad.is_empty() {
                eprintln!("terminal {at} trav {trav}: folded {:?} payoffs {:?}; hands wrong {} of {n}", ctx.folded[pay as usize], be.plan().utab.iter().skip(pay as usize * 30).take(30).collect::<Vec<_>>(), bad.len());
                for &h in bad.iter().take(6) {
                    eprintln!("  hand {h} {:?} strength {}: gpu {} cpu {}", ctx.hands[trav as usize][h], t.strength[ctx.hands[trav as usize][h] as usize], gpu[h], cpu[h]);
                }
            }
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
pub(crate) fn check_solve(name: &str, make: &dyn Fn() -> Game, iters: u32, low: bool, solve: &dyn Fn(&mut Game, u32) -> Result<(), Error>, bar_pct: f64) -> Gap3 {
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
    let pot = pot_worth(&cpu);
    let (ev_c, gain_c) = cpu.exploitability();
    let (ev_g, gain_g) = gpu.exploitability();
    let pct = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
    let fq = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs() * 100.0).fold(0.0, f64::max);
    let (fc, fg) = (root_freqs(&cpu, 6), root_freqs(&gpu, 6));
    let gap = Gap3 { ev_pct: pct(&ev_c, &ev_g), gain_pct: pct(&gain_c, &gain_g), freq: fq(&fc, &fg) };
    eprintln!("gpu3-vs-cpu {name}: {gap:?}");
    // The 2-way comparison's line and `THETA_GPU_GAP_LOG` record (chips; the largest gain as the exploitability).
    let log = |ok: bool| {
        let top = |g: &[f64]| g.iter().cloned().fold(0.0, f64::max);
        let g = crate::gpu_check::Gap { exploit_cpu: top(&gain_c), exploit_gpu: top(&gain_g), ev: gap.ev_pct * pot / 100.0, freq: gap.freq, ref_freq: None };
        crate::gpu_check::report(&format!("3way-{name}"), if name.contains("cubecl") { "cubecl" } else { "metal" }, &g, ok);
    };
    if gap.ev_pct <= bar_pct && gap.gain_pct <= bar_pct && gap.freq <= 2.0 {
        log(true);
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
    log(gpu_ev <= band_ev * 1.25 + 0.01 && gpu_gain <= band_gain * 1.25 + 0.01 && gap.freq <= band_freq + 2.0);
    assert!(gpu_ev <= band_ev * 1.25 + 0.01, "{name}: EVs {gpu_ev:.4} % pot from the reference, the CPU band {band_ev:.4}");
    assert!(gpu_gain <= band_gain * 1.25 + 0.01, "{name}: largest gain {gpu_gain:.4} % pot, the CPU band {band_gain:.4}");
    assert!(gap.freq <= band_freq + 2.0, "{name}: frequencies {:.3} points from the CPU, the band {band_freq:.3}", gap.freq);
    gap
}

/// The zero-reach river of `multiway::solver::zero_reach_tests` (decisions of a traverser below lines some opponent
/// no longer reaches, results/multiway_zero_reach_2026-12-23) on the backend against the CPU: `check_solve` at 100
/// iterations, after making sure the CPU solve reaches such decisions.
pub(crate) fn check_zero_reach(name: &str, solve: &dyn Fn(&mut Game, u32) -> Result<(), Error>) -> Gap3 {
    use crate::multiway::solver::zero_reach_tests::{dead_own_decisions, river};
    let mut g = river();
    for _ in 0..100 {
        g.iterate();
    }
    let dead = dead_own_decisions(&g);
    eprintln!("{name}: {dead} decisions below lines an opponent left at iteration 100");
    assert!(dead > 0, "{name}: the spot reaches no such decision");
    check_solve(name, &river, 100, false, solve, 0.2)
}

/// One iteration from the same state, along a low-memory solve (`gpu` runs the game to an iteration count). On this
/// river a whole solve cannot be compared: its last iterate at 60 iterations ends 0.07 to 2.9 % of the pot from the
/// converged EVs on the CPU alone when the starting weights move by 1e-6 (`gpu3_low_memory_spread`), so it is compared
/// step by step.
pub(crate) fn check_low_memory_steps(bar: f64, gpu: &dyn Fn(&mut Game, u32)) {
    for at in [0u32, 1, 5, 20, 45, 59] {
        let state = |on_gpu: bool| {
            let mut g = river_wide().game(false);
            g.set_last_iterate();
            for _ in 0..at {
                g.iterate();
            }
            if on_gpu { gpu(&mut g, at + 1) } else { g.iterate() }
            let p = plan::build(&g).unwrap();
            let mut r = vec![0f32; p.state_len as usize];
            plan::gather_state(&g, &p, &mut r, &mut []);
            (r, p)
        };
        let ((c, p), (m, _)) = (state(false), state(true));
        let (mut worst, mut flips) = (0f64, 0usize);
        // A decision is measured by its own largest regret, but by no less than a thousandth of the largest of all: where
        // all but the odd units of a split pot cancels (52 against 550 000, e651fe93e), a gap of 6e-5 is no fault, 1000
        // times smaller than the rounding of the decisions beside it.
        let least = c.iter().fold(0f64, |a, &x| a.max(x.abs() as f64)) * 1e-3;
        for &v in &p.decisions {
            let (o, len) = (p.soff[v as usize] as usize, p.nch[v as usize] as usize * p.n[p.player[v as usize] as usize] as usize);
            let scale = c[o..o + len].iter().fold(least.max(1e-30), |a, &x| a.max(x.abs() as f64));
            flips += c[o..o + len].iter().zip(&m[o..o + len]).filter(|(a, b)| (**a > 0.0) != (**b > 0.0)).count();
            worst = c[o..o + len].iter().zip(&m[o..o + len]).fold(worst, |w, (&a, &b)| w.max((a as f64 - b as f64).abs() / scale));
        }
        eprintln!("low-memory step {at}: regrets within {worst:.2e} of the decision's largest (or a thousandth of the largest of all), {flips} of {} change sign", c.len());
        assert!(worst < bar && flips == 0, "step {at}: {worst:.2e}, {flips} signs");
    }
}

/// The suit swaps that keep `g`'s board and every range (its reduced tree's twins), with each player's hand
/// permutation under the swap.
pub(crate) fn twin_swaps(g: &Game) -> Vec<(usize, Vec<Vec<usize>>)> {
    use crate::multiway::tree::swap_card;
    let (cc, ct) = (crate::multiway::showdown::combo_cards_table(), crate::multiway::showdown::combo_table());
    let board = &g.ctx.cfg.board;
    (0..6)
        .filter(|&sw| g.ctx.cfg.iso_swaps[sw] && board.iter().all(|&c| board.contains(&swap_card(c, sw))))
        .map(|sw| {
            let perm = g.ctx.hands.iter().map(|hs| {
                let at: std::collections::HashMap<u16, usize> = hs.iter().enumerate().map(|(i, &c)| (c, i)).collect();
                hs.iter().map(|&c| {
                    let (a, b) = cc[c as usize];
                    at[&ct[swap_card(a, sw) as usize][swap_card(b, sw) as usize]]
                }).collect()
            }).collect();
            (sw, perm)
        })
        .collect()
}

/// Where a nodelock of [`check_locks`] goes.
#[derive(Clone, Copy, Debug)]
pub(crate) enum LockAt {
    /// The first decision; the deepest one (rarely reached); every decision before the next card; every one of a player.
    First,
    Deepest,
    Street,
    Player(usize),
}

/// Locks the decisions of `at` for the combos `mask` picks. `pure`: 0 % and 100 % (one action always); else each hand's
/// own mix of all actions, by its ranks (suit twins alike: a reduced tree takes no other). The rows go by the line too, so that a lock on another decision than its own shows. Every lock is made by
/// `Game::lock`, as a caller's.
pub(crate) fn lock_game(g: &mut Game, at: LockAt, mask: &dyn Fn(usize) -> bool, pure: bool) {
    use crate::multiway::tree::Node;
    let chip = g.ctx.cfg.chip;
    // (line, player, actions) of every decision.
    let mut found: Vec<(String, usize, usize)> = vec![];
    let mut stack = vec![(&g.root, String::new())];
    while let Some((n, line)) = stack.pop() {
        let join = |t: String| if line.is_empty() { t } else { format!("{line}-{t}") };
        match n {
            Node::Action(a) => {
                found.push((line.clone(), a.player, a.actions.len()));
                stack.extend(a.children.iter().zip(a.tokens(chip)).map(|(c, t)| (c, join(t))));
            }
            Node::Chance(c) => stack.extend(c.children.iter().zip(c.cards.iter()).map(|(n, &card)| (n, join(format!("/{}", crate::cards::card_str(card)))))),
            Node::Terminal(_) => {}
        }
    }
    let deepest = found.iter().map(|f| f.0.len()).max().unwrap();
    let last = found.iter().find(|f| f.0.len() == deepest).unwrap().0.clone();
    found.retain(|(line, player, _)| match at {
        LockAt::First => line.is_empty(),
        LockAt::Deepest => *line == last,
        LockAt::Street => !line.contains('/'),
        LockAt::Player(q) => *player == q,
    });
    let mask: Vec<bool> = (0..1326).map(mask).collect();
    let cc = crate::multiway::showdown::combo_cards_table();
    let ranks = |c: usize| (cc[c].0 / 4) as usize * 13 + (cc[c].1 / 4) as usize;
    for (line, player, na) in found {
        let k = line.bytes().fold(7usize, |k, b| (k * 31 + b as usize) % 10_007);
        let of = |a: usize, c: usize| if pure { f32::from(u8::from(a == k % na)) } else { 1.0 + ((a * 7 + ranks(c) + k) % 5) as f32 };
        let rows: Vec<Vec<f32>> = (0..na).map(|a| (0..1326).map(|c| of(a, c)).collect()).collect();
        g.lock(&line, player, &rows, &mask).unwrap();
    }
}

/// Every locked hand's average strategy is its lock's row, to the bit, and the locks that say so (hands).
fn locked_rows_hold(name: &str, g: &Game) -> usize {
    let mut hands = 0;
    plan::walk_decisions(&g.root, &mut |a| {
        let Some(l) = &a.lock else { return };
        let (nh, s) = (l.mask.len(), a.average_strategy(l.mask.len()));
        for h in (0..nh).filter(|&h| l.mask[h]) {
            hands += 1;
            for i in 0..a.actions.len() {
                assert_eq!(s[i * nh + h].to_bits(), l.strategy[i * nh + h].to_bits(), "{name}: hand {h}");
            }
        }
    });
    hands
}

/// Nodelocks on the 3-way kernels against the CPU: one decision for the whole range and for part of it, the first street, one
/// player everywhere, 0 % and 100 %, a rarely reached decision, a lock on a reduced tree on both suit twins and on one,
/// ICM, bounties, bunching, 16-bit storage, the low-memory last iterate, and a lock put on after a solve. After a few
/// iterations (before two right solves can part, results/bunching_default_2026-12-24) the GPU is within 0.002 % of the pot
/// of the CPU in every EV and gain (and three times what rounding of that size does to the CPU's own solve of the locked game), and at least a hundred times nearer than the CPU is without the lock.
pub(crate) fn check_locks(solve: &dyn Fn(&mut Game, u32) -> Result<(), Error>) {
    use crate::gpu_multiway_pays as pays;
    const EARLY: u32 = 3;
    let all = |_: usize| true;
    let half = |c: usize| c.is_multiple_of(2);
    // Suits of the pair that swaps on `turn_iso`: a hand and its twin have the same ranks, so ranks pick both.
    let cc = crate::multiway::showdown::combo_cards_table();
    let ranks = move |c: usize| (cc[c].0 / 4 + cc[c].1 / 4) % 2 == 0;
    let one_twin = move |c: usize| ranks(c) && cc[c].0 % 4 < cc[c].1 % 4;
    type Case<'a> = (&'a str, &'a dyn Fn() -> Game, LockAt, &'a dyn Fn(usize) -> bool, bool);
    let low = || {
        let mut g = river_growing().game(false);
        g.set_last_iterate();
        g
    };
    let warm = || {
        let mut g = river_growing().game(false);
        (0..20).for_each(|_| g.iterate());
        g
    };
    let cases: [Case; 16] = [
        ("river, first decision", &|| river_growing().game(false), LockAt::First, &all, false),
        ("river, first decision, half the hands", &|| river_growing().game(false), LockAt::First, &half, false),
        ("river, first decision, 0 % and 100 %", &|| river_growing().game(false), LockAt::First, &all, true),
        ("river, a player everywhere", &|| river_wide().game(false), LockAt::Player(1), &all, false),
        ("river, the last player everywhere, pure", &|| river_wide().game(false), LockAt::Player(2), &half, true),
        ("river, the deepest decision", &|| river_growing().game(false), LockAt::Deepest, &all, true),
        ("turn, the first street", &|| turn_small().game(false), LockAt::Street, &half, false),
        ("turn, a player everywhere", &|| turn_small().game(false), LockAt::Player(0), &all, false),
        ("reduced turn, both suit twins", &|| turn_iso().game(false), LockAt::Street, &ranks, false),
        ("turn with suit twins, one of two", &|| turn_iso().game_full(), LockAt::First, &one_twin, true),
        ("river ICM", &|| pays::river_icm().game(false), LockAt::First, &half, false),
        ("river, bounties", &|| pays::river_pko().game(false), LockAt::Player(1), &half, true),
        ("turn, bunching", &|| bunched(&turn_small(), 5), LockAt::First, &half, true),
        ("river, 16-bit", &|| river_growing().game(true), LockAt::First, &half, false),
        ("river, low memory", &low, LockAt::First, &half, false),
        ("river, a lock after 20 iterations", &warm, LockAt::Player(0), &half, false),
    ];
    for (name, make, at, mask, pure) in cases {
        let locked = || {
            let mut g = make();
            lock_game(&mut g, at, mask, pure);
            g
        };
        let (mut cpu, mut free, mut gpu) = (locked(), make(), locked());
        let to = cpu.iterations + EARLY;
        for _ in 0..EARLY {
            cpu.iterate();
            free.iterate();
        }
        solve(&mut gpu, to).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(gpu.iterations, to, "{name}");
        let hands = locked_rows_hold(name, &gpu);
        assert!(hands > 0, "{name}: nothing locked");
        let pot = pot_worth(&cpu);
        let apart = |a: &Game, b: &Game| {
            let ((e, g), (f, h)) = (a.exploitability(), b.exploitability());
            e.iter().chain(&g).zip(f.iter().chain(&h)).map(|(x, y)| (x - y).abs() / pot * 100.0).fold(0.0, f64::max)
        };
        // What rounding does to this very game: the CPU against itself, every regret moved after each iteration by up to 1e-6 of its
        // decision's largest (`check_lock_steps`: a device's own rounding). A tie of two actions, exact on the CPU, is then no tie.
        let noise = [0xa076_1d64_78bd_642fu64, 0xe703_7ed1_a0b4_28db, 0x2545_f491_4f6c_dd1d].map(|seed| {
            let (mut g, mut rng) = (locked(), Rng(seed));
            for _ in 0..EARLY {
                g.iterate();
                plan::walk_decisions_mut(&mut g.root, &mut |a| {
                    a.update(|r, _| {
                        let top = r.iter().fold(0f32, |m, x| m.max(x.abs()));
                        r.iter_mut().for_each(|x| *x += top * 2e-6 * (rng.next() - 0.5));
                    })
                });
            }
            apart(&cpu, &g)
        });
        let noise = noise.into_iter().fold(0.0, f64::max);
        let (near, far) = (apart(&cpu, &gpu), apart(&cpu, &free));
        eprintln!("locks {name}: {hands} locked hands; the GPU {near:.6} % of the pot from the CPU (the CPU nudged: {noise:.6}), no lock {far:.4} %");
        let bar = 2e-3 + 3.0 * noise;
        assert!(near < bar && far > 100.0 * near, "{name}: {near} % of the pot from the CPU (bar {bar}), no lock {far}");
        // It goes on on the CPU as the CPU's own does, locked and then unlocked: the hands learnt behind the lock.
        for g in [&mut cpu, &mut gpu] {
            plan::walk_decisions_mut(&mut g.root, &mut |a| a.lock = None);
            g.iterate();
        }
        let (e, _) = gpu.exploitability();
        let gap = cpu.exploitability().0.iter().zip(&e).map(|(x, y)| (x - y).abs() / pot * 100.0).fold(0.0, f64::max);
        assert!(gap < bar, "{name}: {gap} % of the pot from the CPU after an unlock (bar {bar})");
    }
}

/// One iteration from the CPU's own state of a locked game, at several points of the solve, half the locks lifted before the
/// last: every regret and strategy sum against the CPU's next one, the locked hands' too (an unlocked hand goes on from
/// them). `bar`: of the decision's largest number; 16-bit rows are rounded when they are written back.
pub(crate) fn check_lock_steps(bar: f64, start: &dyn Fn(&Game) -> Box<dyn plan::Solver3>) {
    let low = || {
        let mut g = river_wide().game(false);
        g.set_last_iterate();
        g
    };
    // (name, the game, the CPU's own if it is another one, the points, the bar)
    type Case<'a> = (&'a str, &'a dyn Fn() -> Game, Option<&'a dyn Fn() -> Game>, &'a [u32], f64);
    let wide = || river_wide().game(false);
    let packed = || river_wide().game(true);
    let cases: [Case; 6] = [
        ("river", &wide, None, &[0, 1, 7, 20], bar),
        ("river, low memory", &low, None, &[0, 7, 20], bar),
        ("river, 16-bit", &packed, None, &[7, 20], bar.max(3e-4)),
        // Within the first iteration the CPU rounds each player's rows before the next one plays: a hand whose regrets round to
        // nothing plays uniformly there. The device keeps f32 between them, so it is held to the CPU's f32 game.
        ("river, 16-bit, the first iteration", &packed, Some(&wide), &[0], bar.max(3e-4)),
        ("reduced turn", &|| turn_iso().game(false), None, &[1, 8], bar.max(2e-5)),
        ("turn", &|| turn_small().game(false), None, &[0, 1, 2, 8], bar.max(2e-5)),
    ];
    for (name, make, own, points, bar) in cases {
        let last = *points.last().unwrap();
        for &at in points {
            let step = |on_gpu: bool| {
                let mut g = own.filter(|_| !on_gpu).unwrap_or(make)();
                // (Ranks only, so that suit twins are locked alike.)
                let cc = crate::multiway::showdown::combo_cards_table();
                let two_in_three = |c: usize| (cc[c].0 / 4 + cc[c].1 / 4) % 3 != 0;
                lock_game(&mut g, LockAt::Player(0), &two_in_three, false);
                lock_game(&mut g, LockAt::Player(2), &two_in_three, true);
                (0..at).for_each(|_| g.iterate());
                let lift = |g: &mut Game| plan::walk_decisions_mut(&mut g.root, &mut |a| a.lock = a.lock.take().filter(|_| a.player != 2));
                if on_gpu {
                    let mut s = start(&g);
                    if at == last {
                        lift(&mut g);
                        s.relock(&g).unwrap();
                    }
                    s.iterate(1).unwrap();
                    s.write_back(&mut g).unwrap();
                } else {
                    if at == last {
                        lift(&mut g);
                    }
                    g.iterate();
                }
                let p = plan::build(&g).unwrap();
                let mut r = vec![0f32; p.state_len as usize];
                let mut q = if p.sums { r.clone() } else { vec![] };
                plan::gather_state(&g, &p, &mut r, &mut q);
                (r, q, p)
            };
            let ((cr, cs, p), (gr, gs, _)) = (step(false), step(true));
            // A gap goes by its decision's largest number, or by 1e-4 of the tree's where that is more: a decision hardly reached is all
            // rounding (a turn: 4e-5 off where the decision's largest is 0.17 and the tree's 43,000; without locks up to 1 % that way).
            let worst = |c: &[f32], m: &[f32]| {
                let floor = 1e-4 * c.iter().fold(1e-26f64, |a, &x| a.max(x.abs() as f64));
                p.decisions.iter().fold(0f64, |w, &v| {
                    let (o, len) = (p.soff[v as usize] as usize, (p.nch[v as usize] * p.n[p.player[v as usize] as usize]) as usize);
                    let scale = c[o..o + len].iter().fold(floor, |a, &x| a.max(x.abs() as f64));
                    c[o..o + len].iter().zip(&m[o..o + len]).fold(w, |w, (&a, &b)| w.max((a as f64 - b as f64).abs() / scale))
                })
            };
            let (r, q) = (worst(&cr, &gr), if cs.is_empty() { 0.0 } else { worst(&cs, &gs) });
            eprintln!("locked step, {name} at {at}: regrets within {r:.2e}, strategy sums {q:.2e} of the decision's largest");
            assert!(r < bar && q < bar, "{name} at {at}: regrets {r:.2e}, sums {q:.2e} (bar {bar:.0e})");
        }
    }
}

/// A nodelocked solve of a device saved and opened again (docs/reference/saves.md): every number and nodelock of the file is the solve's, and both go on
/// to the same bits, on the CPU and on the device; the locks come from the file, not from the game it is put into.
pub(crate) fn check_lock_saves(start: &dyn Fn(&Game) -> Box<dyn plan::Solver3>) {
    use crate::multiway::save;
    let low = || {
        let mut g = river_growing().game(false);
        g.set_last_iterate();
        g
    };
    let cases: [(&str, &dyn Fn() -> Game); 4] =
        [("river", &|| river_growing().game(false)), ("river, 16-bit", &|| river_growing().game(true)), ("river, low memory", &low), ("reduced turn", &|| turn_iso().game(false))];
    let locks = |g: &Game| {
        let mut all = vec![];
        plan::walk_decisions(&g.root, &mut |a| all.push(a.lock.as_ref().map(|l| (l.mask.clone(), l.strategy.iter().map(|x| x.to_bits()).collect::<Vec<_>>()))));
        all
    };
    for (name, make) in cases {
        let solved = || {
            let mut g = make();
            // (Ranks only: suit twins are locked alike.)
            let cc = crate::multiway::showdown::combo_cards_table();
            lock_game(&mut g, LockAt::Player(1), &|c| (cc[c].0 / 4 + cc[c].1 / 4) % 2 == 0, false);
            plan::solve_to(start(&g).as_mut(), &mut g, 6).unwrap();
            g
        };
        let mut file = std::io::Cursor::new(vec![]);
        let closed = solved();
        save::save(&closed, &serde_json::json!({}), &mut file, Default::default()).unwrap();
        let open = || {
            let mut g = make();
            save::install(&mut g, &mut std::io::Cursor::new(file.get_ref())).unwrap();
            g
        };
        let g = open();
        assert!(locks(&g).iter().any(Option::is_some), "{name}: nothing locked");
        assert!(g.iterations == 6 && locks(&g) == locks(&closed) && state_bits(&g) == state_bits(&closed), "{name}: the file is not the solve");
        for on_device in [false, true] {
            let on = |mut g: Game| {
                if on_device {
                    plan::solve_to(start(&g).as_mut(), &mut g, 9).unwrap();
                } else {
                    (0..3).for_each(|_| g.iterate());
                }
                assert!(locked_rows_hold(name, &g) > 0, "{name}");
                state_bits(&g)
            };
            assert!(on(open()) == on(solved()), "{name}: solved on (on the device: {on_device}) to other numbers than the solve never closed");
        }
    }
}

/// Timed unlocks through the shared solve loop on a backend (`start`): the same bits as a backend built again at every lift, the
/// CPU's own loop near it, and a target that waits for a lift still to come (the locked game reaches it on its own) but
/// not for one past the cap.
pub(crate) fn check_timed_unlocks(start: &dyn Fn(&Game) -> Box<dyn plan::Solver3>) {
    use crate::multiway::run::Plan;
    let half = |c: usize| c.is_multiple_of(2);
    let locked = || {
        let mut g = river_growing().game(false);
        lock_game(&mut g, LockAt::Street, &half, false);
        g
    };
    let mut lines: Vec<String> = vec![];
    let g = locked();
    let mut open = vec![(&g.root, String::new())];
    while let Some((n, line)) = open.pop() {
        if let crate::multiway::tree::Node::Action(a) = n {
            lines.push(line.clone());
            for (c, t) in a.children.iter().zip(a.tokens(g.ctx.cfg.chip)) {
                open.push((c, if line.is_empty() { t } else { format!("{line}-{t}") }));
            }
        }
    }
    let pot = pot_worth(&g);
    let guard = crate::convergence::GuardConfig::for_last_iterate(false);
    const ITERS: u32 = 12;
    let unlock_at: Vec<(u32, String)> = lines.iter().step_by(2).enumerate().map(|(i, l)| (4 + 3 * (i as u32 % 2), l.clone())).collect();
    let p = Plan { iterations: ITERS, every: ITERS, target_pct: 0.0, stop_at_target: false, pot, mccfr_samples: 0, unlock_at, guard };
    let (mut cpu, mut gpu, mut again) = (locked(), locked(), locked());
    let a = crate::multiway::run::run(&mut cpu, &p, &mut |_| {}).unwrap();
    let mut s = start(&gpu);
    let b = plan::run(s.as_mut(), &mut gpu, &p, true, &mut |_| {}).unwrap();
    for (from, to) in [(0, 4), (4, 7), (7, ITERS)] {
        for (_, l) in p.unlock_at.iter().filter(|(u, _)| *u == from) {
            again.unlock(l).unwrap();
        }
        plan::solve_to(start(&again).as_mut(), &mut again, to).unwrap();
    }
    assert!(state_bits(&gpu) == state_bits(&again), "lifting locks on a running backend is not a fresh one");
    let left = |g: &Game| {
        let mut n = 0;
        plan::walk_decisions(&g.root, &mut |a| n += a.lock.is_some() as usize);
        n
    };
    assert_eq!((left(&cpu), left(&gpu)), (lines.len() / 2, lines.len() / 2));
    for (x, y) in a.ev.iter().chain(&a.gain).zip(b.ev.iter().chain(&b.gain)) {
        assert!((x - y).abs() * 100.0 / pot < 0.05, "after timed unlocks: CPU {:?} {:?}, GPU {:?} {:?}", a.ev, a.gain, b.ev, b.gain);
    }
    for (unlock, end) in [(20u32, 25u32), (99, 5)] {
        let mut g = locked();
        let p = Plan { iterations: 30, every: 5, target_pct: 1e6, stop_at_target: true, unlock_at: vec![(unlock, lines[0].clone())], ..p.clone() };
        let mut s = start(&g);
        plan::run(s.as_mut(), &mut g, &p, false, &mut |_| {}).unwrap();
        assert_eq!((g.iterations, left(&g)), (end, lines.len() - usize::from(unlock < 30)), "unlock at {unlock}");
    }
    // A lock the backend was not built with has no place there.
    let mut g = river_growing().game(false);
    let mut s = start(&g);
    lock_game(&mut g, LockAt::First, &half, false);
    assert!(s.relock(&g).unwrap_err().to_string().contains("started again"));
}

/// A device that ignores the nodelocks, or holds them for all hands but one, or holds another number, is an error at the next
/// wait, in an iteration and in the values: `make` starts a backend on a plan with that fault in it.
pub(crate) fn check_ignored_locks(make: &dyn Fn(&Game, Plan3) -> Box<dyn plan::Solver3>) {
    let mut g = river_growing().game(false);
    lock_game(&mut g, LockAt::Player(1), &|c| c.is_multiple_of(2), false);
    let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
    type Fault = fn(&mut Plan3);
    let faults: [(&str, Fault); 7] = [
        ("best response without them", |p| p.hold_at.iter_mut().flatten().for_each(|r| *r = (0, 0))),
        ("best response without the last depth's", |p| *p.hold_at[1].iter_mut().rfind(|r| r.1 > r.0).unwrap() = (0, 0)),
        ("never put on", |p| p.hold_q = [(0, 0); 3]),
        ("one hand left out", |p| *p.locks.table.iter_mut().find(|f| **f == plan::locks::HELD).unwrap() = plan::locks::FREE),
        ("one hand more", |p| *p.locks.table.iter_mut().find(|f| **f == plan::locks::FREE).unwrap() = plan::locks::HELD),
        ("another number", |p| *p.locks.table.iter_mut().rev().find(|f| **f > 0.0).unwrap() *= 0.5),
        ("empty rows", |p| p.locks.table.fill(0.0)),
    ];
    let run = |fault: Option<Fault>| {
        let start = || {
            let mut p = plan::build(&g).unwrap();
            fault.into_iter().for_each(|f| f(&mut p));
            make(&g, p)
        };
        (start().iterate(2).err(), start().exploitability(&g, &norm).err())
    };
    assert_eq!(run(None), (None, None));
    for (what, fault) in faults {
        let (steps, values) = run(Some(fault));
        // (Iterations have no best response.)
        if what.starts_with("best response") {
            assert_eq!(steps, None, "{what}, iterations");
        } else {
            assert!(steps.as_ref().is_some_and(|e| e.to_string().contains("nodelocks")), "{what}, iterations: {steps:?}");
        }
        // (The values put every player's locks on at once, `hold_all`.)
        if what != "never put on" {
            assert!(values.as_ref().is_some_and(|e| e.to_string().contains("nodelocks")), "{what}, values: {values:?}");
        }
    }
}

/// The largest difference, in strategy probability, between hands that are suit twins on `g`'s board, over every
/// decision before the first card dealt (below a chance node a dealt card tells the twins apart), and the hand pairs
/// compared (those that are not themselves).
pub(crate) fn twin_asymmetry(g: &Game) -> (f64, usize) {
    let swaps = twin_swaps(g);
    let (mut worst, mut pairs) = (0f64, 0usize);
    let mut stack = vec![&g.root];
    while let Some(n) = stack.pop() {
        let crate::multiway::tree::Node::Action(a) = n else { continue };
        let nh = g.ctx.hands[a.player].len();
        let s = a.average_strategy(nh);
        for (_, perm) in &swaps {
            for h in (0..nh).filter(|&h| perm[a.player][h] != h) {
                pairs += 1;
                for act in 0..a.actions.len() {
                    worst = worst.max((s[act * nh + h] as f64 - s[act * nh + perm[a.player][h]] as f64).abs());
                }
            }
        }
        stack.extend(a.children.iter());
    }
    (worst, pairs)
}

/// The device's own strategy sums `ssum` (before `write_back`, which ties the rows it stores): suit twins must have the
/// same bits at every decision where a swap holds. A pass without its `tie` leaves them a rounding apart, and the gap
/// grows with the iterations (results/3way_icm_baseline_2026-12-24).
pub(crate) fn check_device_twins(name: &str, p: &Plan3, ssum: &[f32]) {
    let (lo, hi) = p.tie_all;
    assert!(hi > lo, "{name}: no decision with suit twins");
    let (mut pairs, mut apart, mut worst) = (0usize, 0usize, 0f32);
    for i in lo as usize..hi as usize {
        let v = p.list[i] as usize;
        let n = p.n[p.player[v] as usize] as usize;
        for h in 0..n {
            let from = p.perm[p.tpay[i] as usize + h] as usize;
            if from == h {
                continue;
            }
            for a in 0..p.nch[v] as usize {
                let row = p.soff[v] as usize + a * n;
                let (x, y) = (ssum[row + h], ssum[row + from]);
                pairs += 1;
                if x.to_bits() != y.to_bits() {
                    apart += 1;
                    worst = worst.max((x - y).abs());
                }
            }
        }
    }
    eprintln!("device twins {name}: {} decisions, {pairs} pairs of sums, {apart} apart (largest {worst:.1e})", hi - lo);
    assert!(pairs > 1000 && apart == 0, "{name}: {apart} of {pairs} strategy sums of suit twins differ on the device");
}

/// The twin check (the 2-player GPU's drift guard, for 3-way): `iters` iterations of `spot`'s reduced tree with
/// `solve` (the backend); `low`: the low-memory last iterate. Suit twins end with the same strategies (within
/// `twin_tol` in probability, and no further apart than the CPU's own reduced solve leaves them plus `twin_tol`), and
/// the reduced solve's EVs and gains agree with the backend's and the CPU's full-tree solves within `bar_pct` of the pot (in low memory:
/// both of the backend's solves with the CPU's full tree within the CPU's own band under last-bit moves).
pub(crate) fn check_twins(name: &str, spot: fn() -> Spot, iters: u32, low: bool, solve: &dyn Fn(&mut Game, u32) -> Result<(), Error>, twin_tol: f64, bar_pct: f64) {
    let run = |mut g: Game, on_backend: bool| {
        if low {
            g.set_last_iterate();
        }
        if on_backend { solve(&mut g, iters).unwrap() } else { (0..iters).for_each(|_| g.iterate()) }
        g
    };
    let red = run(spot().game(false), true);
    assert!(!twin_swaps(&red).is_empty(), "{name}: the spot should have suit twins");
    let cpu_red = run(spot().game(false), false);
    let (tg, pairs) = twin_asymmetry(&red);
    let (tc, _) = twin_asymmetry(&cpu_red);
    eprintln!("twins {name}: {pairs} twin pairs; largest strategy difference backend {tg:.3e}, CPU {tc:.3e}");
    assert!(pairs > 0, "{name}: no twin hands");
    assert!(tg <= twin_tol && tg <= tc + twin_tol, "{name}: suit twins drifted apart: {tg:.3e} (CPU {tc:.3e}, bar {twin_tol:.0e})");
    let full = run(spot().game_full(), true);
    let cpu_full = run(spot().game_full(), false);
    assert!(twin_swaps(&full).is_empty(), "{name}: the full tree kept a swap");
    let pot = pot_worth(&red);
    let (ev_r, gain_r) = red.exploitability();
    let pct = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
    let (ec, gc) = cpu_full.exploitability();
    let (ev_b, gain_b) = full.exploitability();
    // The low-memory last iterate is not converged at this length: a last-bit change moves it by more than the plain
    // bar (turn_iso, 40 iterations, the CPU's full tree with its starting weights moved by a relative 1e-6: EV 0.16 %,
    // gain 0.56 % of the pot; results/multiway_zero_reach_2026-12-23). A reduced tree keeps its suit twins equal and a
    // full one does not (`tree::Twins`, since 2026-12-24), so the two part in the last bits from the start: the CPU's own
    // are 0.41 % apart in gain there (results/3way_icm_baseline_2026-12-24). So in low memory both of the backend's
    // solves are held to the CPU's full tree by principle 8: no further apart than the CPU's own band (its reduced tree
    // and 32 seeds of such moves) + 25 % + 0.01 % of the pot. (Two seeds until 2026-12-30: too few. Of 60, after 40
    // iterations, the middle one moves the EVs by 0.05 % and the largest by 0.36 %. After 400 iterations Metal and the CPU are
    // 0.005 % apart. Step by step, where nothing grows, the bar is 1e-6: `check_low_memory_steps`.)
    let bars = if low {
        let (e, g) = cpu_red.exploitability();
        let mut band = (pct(&ec, &e), pct(&gc, &g));
        for seed in [0xa076_1d64_78bd_642fu64, 0xe703_7ed1_a0b4_28db].into_iter().chain(11..41) {
            let mut g = spot().game_full();
            let mut rng = Rng(seed);
            for x in g.ctx.init.iter_mut().flat_map(|r| r.iter_mut()) {
                *x *= 1.0 + 1e-6 * (rng.next() - 0.5);
            }
            let (e, gn) = run(g, false).exploitability();
            band = (band.0.max(pct(&ec, &e)), band.1.max(pct(&gc, &gn)));
        }
        (band.0 * 1.25 + 0.01, band.1 * 1.25 + 0.01)
    } else {
        (bar_pct, bar_pct)
    };
    let hold = |what: &str, (de, dg): (f64, f64)| {
        eprintln!("twins {name}: {what}: EV {de:.4} % gain {dg:.4} % of the pot (bars {:.4} / {:.4})", bars.0, bars.1);
        assert!(de <= bars.0 && dg <= bars.1, "{name}: {what}: EV {de:.4} %, gain {dg:.4} % (bars {:.4} / {:.4} %)", bars.0, bars.1);
    };
    hold("reduced vs CPU full tree", (pct(&ev_r, &ec), pct(&gain_r, &gc)));
    if low {
        hold("backend vs CPU full tree", (pct(&ec, &ev_b), pct(&gc, &gain_b)));
    } else {
        hold("reduced vs backend full tree", (pct(&ev_r, &ev_b), pct(&gain_r, &gain_b)));
    }
}

/// `check_twins` with the CPU as the backend: its bars hold for the reference itself (no GPU needed).
#[test]
#[cfg_attr(miri, ignore = "solves turns: too slow under Miri")]
fn cpu3_suit_twins_keep_one_strategy() {
    let cpu = |g: &mut Game, it: u32| {
        (0..it).for_each(|_| g.iterate());
        Ok(())
    };
    check_twins("turn_iso cpu", turn_iso, 40, false, &cpu, 0.0, 0.2);
    check_twins("turn_iso_low_memory cpu", turn_iso, 40, true, &cpu, 0.0, 0.2);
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
        terminals(river_side_pot(), 0x9e3779b97f4a7c17);
    }

    /// Two and three hands live, with the second opponent's range the larger one for every traverser.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_terminals_match_the_cpu_second_opponent_wider() {
        let g = river_growing().game(false);
        let n: Vec<usize> = g.ctx.hands.iter().map(|h| h.len()).collect();
        assert!(n[0] < n[1] && n[1] < n[2], "{n:?}");
        let p = plan::build(&g).unwrap();
        for live in [2, 3] {
            let has = p.term.iter().flat_map(|&(a, b)| a..b).any(|i| g.ctx.folded[p.tpay[i as usize] as usize].iter().filter(|f| !**f).count() == live);
            assert!(has, "no terminal with {live} hands live");
        }
        terminals(river_growing(), 0x6a09_e667_f3bc_c909);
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
    fn gpu3_matches_the_cpu_below_lines_an_opponent_left() {
        if gpu() {
            check_zero_reach("river_zero_reach", &solve_to);
        }
    }

    /// Bunching (the marginal weights of the players who folded preflop) against the CPU.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_with_bunching() {
        if gpu() {
            check_bunching(&mut |g| Box::new(GpuMultiway::new(g).unwrap()), &solve_to);
        }
    }

    /// Every kind of nodelock (`check_locks`).
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_nodelocks_match_the_cpu() {
        if gpu() {
            check_locks(&solve_to);
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_nodelock_steps_match_the_cpu() {
        if gpu() {
            check_lock_steps(2e-6, &|g| Box::new(GpuMultiway::new(g).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_nodelocked_solves_open_as_saved() {
        if gpu() {
            check_lock_saves(&|g| Box::new(GpuMultiway::new(g).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_timed_unlocks_match_the_cpu() {
        if gpu() {
            check_timed_unlocks(&|g| Box::new(GpuMultiway::new(g).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_an_ignored_nodelock_is_an_error() {
        if gpu() {
            check_ignored_locks(&|g, p| Box::new(GpuMultiway::from_plan(g, p).unwrap()));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_river() {
        if gpu() {
            check_solve("river_wide", &|| river_wide().game(false), 60, false, &solve_to, 0.2);
        }
    }

    /// The averages weighted by t^3 and t^4 (`Algorithm::DcfrG3`, `DcfrG4`).
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_matches_the_cpu_river_under_other_averaging_weights() {
        for a in [crate::multiway::solver::Algorithm::DcfrG3, crate::multiway::solver::Algorithm::DcfrG4] {
            let make = || {
                let mut g = river_wide().game(false);
                g.algorithm = a;
                g
            };
            if gpu() {
                check_solve(&format!("river_wide {a:?}"), &make, 60, false, &solve_to, 0.2);
            }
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

    /// Suit twins on the reduced tree keep one strategy, and the reduced solve matches the full tree (`check_twins`): the
    /// guard that caught the 2-player GPU's drift on reduced trees, for 3-way. Sums and the low-memory last iterate.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_suit_twins_keep_one_strategy() {
        if gpu() {
            check_twins("turn_iso", turn_iso, 40, false, &solve_to, 1e-4, 0.2);
            check_twins("turn_iso_low_memory", turn_iso, 40, true, &solve_to, 1e-4, 0.2);
        }
    }

    /// The twin check's full-tree comparison with the CPU as the backend (a measurement, bar 100 %): how far the
    /// CPU's own reduced and full trees end apart, sums and the low-memory last iterate (results/multiway_zero_reach_2026-12-23).
    #[test]
    #[ignore = "a measurement, not a check"]
    fn cpu3_reduced_against_full_tree() {
        let cpu = |g: &mut Game, it: u32| {
            (0..it).for_each(|_| g.iterate());
            Ok(())
        };
        check_twins("turn_iso cpu", turn_iso, 40, false, &cpu, 1.0, 100.0);
        check_twins("turn_iso_low_memory cpu", turn_iso, 40, true, &cpu, 1.0, 100.0);
        // The low-memory last iterate, per tree: Metal against the CPU, and the CPU's own spread (starting weights
        // moved by a relative 1e-6).
        let pct = |a: &[f64], b: &[f64], pot: f64| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max) * 100.0 / pot;
        for (tree, full) in [("reduced", false), ("full", true)] {
            let make = || {
                let mut g = if full { turn_iso().game_full() } else { turn_iso().game(false) };
                g.set_last_iterate();
                g
            };
            let mut c = make();
            cpu(&mut c, 40).unwrap();
            let mut m = make();
            solve_to(&mut m, 40).unwrap();
            let pot = c.ctx.cfg.pot as f64 / UNIT as f64;
            let ((ec, gc), (em, gm)) = (c.exploitability(), m.exploitability());
            eprintln!("low memory {tree}: Metal vs CPU EV {:.4} % gain {:.4} % of the pot", pct(&ec, &em, pot), pct(&gc, &gm, pot));
            for seed in [0xa076_1d64_78bd_642fu64, 0xe703_7ed1_a0b4_28db] {
                let mut p = make();
                let mut rng = Rng(seed);
                for x in p.ctx.init.iter_mut().flat_map(|r| r.iter_mut()) {
                    *x *= 1.0 + 1e-6 * (rng.next() - 0.5);
                }
                cpu(&mut p, 40).unwrap();
                let (ep, gp) = p.exploitability();
                eprintln!("low memory {tree}: CPU moved 1e-6 vs CPU EV {:.4} % gain {:.4} % of the pot", pct(&ec, &ep, pot), pct(&gc, &gp, pot));
            }
        }
    }

    /// Whether suit twins drift apart over a longer solve (an experiment: the twin check at 40, 150 and 400 iterations,
    /// sums and last iterate, on the turn and a flop with suit-symmetric ranges).
    #[test]
    #[ignore = "experiment"]
    fn gpu3_suit_twins_over_time() {
        let flop_iso = || Spot { board: "Ks 8s 4d", ranges: [range(13, 0.03, true), range(14, 0.025, true), range(15, 0.025, true)], ..flop_label_small() };
        for iters in [40u32, 150, 400] {
            for low in [false, true] {
                check_twins(&format!("turn_iso {iters} low {low}"), turn_iso, iters, low, &solve_to, 1.0, 100.0);
                check_twins(&format!("flop_iso {iters} low {low}"), flop_iso, iters, low, &solve_to, 1.0, 100.0);
            }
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
            check_solve("turn_small_low_memory", &|| turn_small().game(false), 60, true, &solve_to, 0.2);
        }
    }

    /// See `check_low_memory_steps`.
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu3_low_memory_steps_match_the_cpu() {
        if gpu() {
            check_low_memory_steps(1e-6, &|g, it| solve_to(g, it).unwrap());
        }
    }

    /// `river_wide`'s (EVs, gains) after `iters` iterations, the starting weights moved by a relative 1e-6 (`seed` 0:
    /// not moved); `low`: the last iterate.
    fn moved(on_gpu: bool, low: bool, seed: u64, iters: u32) -> (Vec<f64>, Vec<f64>) {
        let mut g = river_wide().game(false);
        if low {
            g.set_last_iterate();
        }
        let mut rng = Rng(seed);
        if seed != 0 {
            for x in g.ctx.init.iter_mut().flat_map(|r| r.iter_mut()) {
                *x *= 1.0 + 1e-6 * (rng.next() - 0.5);
            }
        }
        if on_gpu { solve_to(&mut g, iters).unwrap() } else { (0..iters).for_each(|_| g.iterate()) }
        g.exploitability()
    }

    fn quantiles(v: &mut [f64]) -> String {
        v.sort_by(f64::total_cmp);
        [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0].map(|f| format!("{:.2}", v[(f * (v.len() - 1) as f64).round() as usize])).join(" ")
    }

    const SEED: u64 = 0x9e37_79b9_7f4a_7c15;

    /// Why `gpu3_low_memory_matches_the_cpu` does not compare a whole solve of `river_wide`: 96 runs per engine,
    /// starting weights moved by 1e-6, 60 iterations. Measured 2026-12-21, % of the pot, min p10 p25 p50 p75 p90 max:
    ///   EV distance to a 600-iteration solve   CPU 0.07 0.16 0.25 0.49 0.97 1.46 2.86   GPU 0.06 0.16 0.21 0.33 0.63 1.15 3.42
    ///   largest gain                           CPU 1.37 2.75 4.76 7.94 11.9 14.8 21.2   GPU 1.36 2.42 4.05 6.81 10.2 13.1 25.7
    /// The contract's bar came from three CPU runs (EV 1.00, gain 13.4); 29 of these 96 CPU runs miss it and 16 of the
    /// GPU's, so a run passing or failing it says nothing about the kernel. An earlier set of 24 seeds leaned the other
    /// way (mean EV distance CPU 0.56, GPU 0.92): no consistent bias. The kernel is held to
    /// `gpu3_low_memory_steps_match_the_cpu` on this spot instead.
    #[test]
    #[ignore = "a measurement (5 minutes), not a check"]
    fn gpu3_low_memory_spread() {
        let (reference, _) = moved(false, true, 0, 600);
        for on_gpu in [false, true] {
            let runs: Vec<_> = (100..196u64).map(|s| moved(on_gpu, true, s * SEED, 60)).collect();
            let mut ev: Vec<f64> = runs.iter().map(|(e, _)| e.iter().zip(&reference).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max) * 100.0 / 9.0).collect();
            let mut gain: Vec<f64> = runs.iter().map(|(_, g)| g.iter().cloned().fold(0.0, f64::max) * 100.0 / 9.0).collect();
            eprintln!("spread gpu={on_gpu}, 60 iterations, % pot: EV distance {}; largest gain {}", quantiles(&mut ev), quantiles(&mut gain));
        }
    }

    /// The same at a usual length, CPU, the last iterate against the average strategy: what `low_memory` costs.
    #[test]
    #[ignore = "a measurement (minutes), not a check"]
    fn gpu3_low_memory_spread_long() {
        for iters in [200u32, 600] {
            for low in [true, false] {
                let mut gain: Vec<f64> = (1..=16u64).map(|s| moved(false, low, s * SEED, iters).1.iter().cloned().fold(0.0, f64::max) * 100.0 / 9.0).collect();
                eprintln!("spread long, {iters} iterations, {}: largest gain % pot {}", if low { "last iterate" } else { "average" }, quantiles(&mut gain));
            }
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
        s.iterate(30).unwrap();
        let norm: Vec<Vec<f64>> = (0..3).map(|p| g.norm(p)).collect();
        let (ev_g, gain_g) = s.exploitability(&g, &norm).unwrap();
        s.write_back(&mut g).unwrap();
        let (ev_c, gain_c) = g.exploitability();
        let pot = g.ctx.cfg.pot as f64 / UNIT as f64;
        for p in 0..3 {
            assert!((ev_g[p] - ev_c[p]).abs() * 100.0 / pot <= 0.01, "EV {p}: {} vs {}", ev_g[p], ev_c[p]);
            assert!((gain_g[p] - gain_c[p]).abs() * 100.0 / pot <= 0.01, "gain {p}: {} vs {}", gain_g[p], gain_c[p]);
        }
        // Iterating on after the measurement continues as if it had not happened.
        s.iterate(5).unwrap();
        let mut h = turn_small().game(false);
        solve_to(&mut h, 35).unwrap();
        s.write_back(&mut g).unwrap();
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
/// must be exact. Fails under fast math.
pub(crate) fn check_df_canary(sum: impl Fn(&[f32]) -> Result<(f32, f32), Error>) {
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

    /// Products keep their error term: a compiler that fuses `hi = p + e` into the product counts it twice (~6e-8).
    #[test]
    #[cfg_attr(miri, ignore = "Metal cannot run under Miri")]
    fn gpu_df_products_metal() {
        if !crate::gpu_multiway::GpuMultiway::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let mut rng = super::Rng(0x1234_5678_9abc_def1);
        let mut xs = vec![];
        for _ in 0..4000 {
            for _ in 0..2 {
                let hi = (rng.next() + 0.001) * (rng.next() * 40.0 - 20.0).exp2();
                xs.extend([hi, hi * (rng.next() - 0.5) * (-24f32).exp2()]);
            }
        }
        let r = crate::gpu_multiway::df_products(&xs).unwrap();
        let (mut full, mut single) = (0f64, 0f64);
        for (x, r) in xs.as_chunks::<4>().0.iter().zip(r.as_chunks::<4>().0) {
            let (a, b, bh) = (x[0] as f64 + x[1] as f64, x[2] as f64 + x[3] as f64, x[2] as f64);
            full = full.max(((r[0] as f64 + r[1] as f64) / (a * b) - 1.0).abs());
            single = single.max(((r[2] as f64 + r[3] as f64) / (a * bh) - 1.0).abs());
        }
        eprintln!("df products, worst relative error: R x R {full:.2e}, R x f32 {single:.2e}");
        assert!(full < 1e-13 && single < 1e-13, "R x R {full:.2e}, R x f32 {single:.2e}");
    }
}
