//! The averaging weight of the DCFR family: iteration `t` counts `t^2` in the average strategy (`CfrVariant::Dcfr`, the
//! default), or `t^3` / `t^4` (`DcfrG3`, `DcfrG4`; `t^4` is what `postflop_solve` picks for a start on the turn, or on a
//! flop with one pot or more behind: `CfrVariant::automatic`, results/averaging_weight_fast_2026-12-24 and
//! averaging_flop_check_2026-12-24). All three run
//! in the same loop (`fast::walk`); only the factor on the strategy sums differs.
//!
//! A decision's strategy sums are worth something only under the weight they were built with, so the game remembers it
//! (`Game::averaging`, written to a save when it is not 2). Whatever would continue the sums under another weight
//! (other options mid-solve, a file saved under another weight, the GPU) starts the averages again first, as a
//! nodelock change does: the regrets stay, the clock goes to 10. Two weights never share one average.

use super::Game;
use crate::kernel::{averages_factor, CfrVariant, Step};

/// The weight's exponent of the default DCFR.
pub(crate) const DEFAULT: u8 = 2;

impl Step {
    /// As a GPU of two players takes them, for averages weighted by `t^g`: DCFR, or DCFR+ where the answer is the last iterate (its negative regrets go, and
    /// there are no sums).
    // (Only a build with a GPU asks.)
    #[allow(dead_code)]
    pub(crate) fn on_gpu(t: u32, g: u8, last_iterate: bool) -> Step {
        let rule = if last_iterate { CfrVariant::DcfrPlus } else { CfrVariant::Dcfr };
        Step { strat: averages_factor(t, g), ..rule.step(t) }
    }
}

impl Game {
    /// The exponent the game's own options ask for (the variants outside the family: the default's, which the walks
    /// that ignore the variant use).
    pub(super) fn wanted_averaging(&self) -> u8 {
        self.kernel.opts.variant.averaging().unwrap_or(DEFAULT)
    }

    /// The rule of the DCFR family that the game's own options ask for (the plain one where they name a rule outside it), for the walks that know no other.
    pub(crate) fn averaged_rule(&self) -> CfrVariant {
        Some(self.kernel.opts.variant).filter(|rule| rule.averaging().is_some()).unwrap_or_default()
    }

    /// The next iteration by that rule: its number is counted, and the numbers of its update given.
    pub(super) fn next_step(&mut self) -> Step {
        self.iteration += 1;
        self.averaging = self.wanted_averaging();
        self.averaged_rule().step(self.iteration).held(self.kernel.hold_from, self.iteration)
    }

    /// Before an iteration, or a run of them, with `v`: sums built under another weight start again (module docs).
    pub(super) fn settle_averaging(&mut self, v: CfrVariant) {
        // A variant outside the family keeps what was there, as before.
        let Some(g) = v.averaging() else { return };
        // (A last iterate has no averages to start again: its file names none, and the clock alone went back to 10 when it went on.)
        if g != self.averaging && self.iteration > 0 && !self.last_iterate {
            self.restart_averaging(10);
            self.clear_trust_sums();
        }
        self.averaging = g;
    }

    /// Sums put in from elsewhere, built with `built`; `None`: no sums, so the weight the options ask for.
    pub(crate) fn set_averaging(&mut self, built: Option<u8>) {
        self.averaging = built.unwrap_or_else(|| self.wanted_averaging());
    }

    /// The averages start again at the next iteration: a nodelock changed and nothing was solved since.
    pub(crate) fn averages_restart(&self) -> bool {
        self.restart_pending
    }

    /// The same, from a file.
    pub(crate) fn set_averages_restart(&mut self, pending: bool) {
        self.restart_pending = pending;
    }

    /// The exponent of the averaging weight the strategy sums were built with (2: the default).
    pub fn averaging(&self) -> u8 {
        self.averaging
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::kernel::{Kernel, KernelOptions, Pruning};
    use crate::range::Range;
    use crate::solver::BuildOptions;
    use crate::tree::{Node, TreeConfig};

    fn game(board: &str, compressed: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![33.0, 75.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("99-55,A9s-A6s,KTs-K8s,QTs,JTs,T9s,98s,87s,A9o,K9o,QJo").unwrap();
        let ip = Range::parse("AA,KK,77,A7s+,K9s+,QTs+,JTs,T8s+,ATo+,KQo").unwrap();
        Game::with_options(cfg, [&oop, &ip], BuildOptions { compressed, isomorphic: true }).unwrap()
    }

    /// A small flop, pot 100: one bet size on each street and the all-in.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    fn flop(board: &str, stack: f64) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: stack, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![66.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let r = ["99-66,A9s-A7s,KTs,QTs,JTs,98s,KJo", "AA,KK,77,AKs,AQs,KQs,T9s,87s,AKo"].map(|t| Range::parse(t).unwrap());
        Game::with_options(cfg, [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap()
    }

    fn opts(variant: CfrVariant) -> KernelOptions {
        KernelOptions { variant, prune: None, last_iterate: false }
    }

    /// Every stored number of the tree: f32 rows, or 16- / 8-bit codes with their scales.
    fn state(g: &Game) -> Vec<u32> {
        fn go(n: &Node, v: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    v.extend(a.regrets.iter().chain(&a.strat_sum).map(|x| x.to_bits()));
                    if let Some(p) = a.packed.as_deref() {
                        let (mut r, mut s) = (vec![0f32; p.entries()], vec![0f32; p.entries()]);
                        p.load_regrets(&mut r);
                        p.load_strat(&mut s);
                        v.extend(r.iter().chain(&s).map(|x| x.to_bits()));
                    }
                    a.children.iter().for_each(|c| go(c, v));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| go(c, v)),
                _ => {}
            }
        }
        let mut v = vec![];
        go(&g.root, &mut v);
        v
    }

    /// A last iterate goes on from its file as it would have without it, whatever the variant's weight: there are no averages the file could name one of
    /// (`t^3` and `t^4` went on with the clock at 10; found by the random search, seed 2193).
    #[test]
    fn a_last_iterate_goes_on_from_its_file() {
        for v in [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4, CfrVariant::DcfrPlus] {
            let new = || {
                let mut g = game("Ks7d2c5h9s", false);
                g.set_kernel_options(KernelOptions { variant: v, prune: None, last_iterate: true });
                g
            };
            let mut g = new();
            (0..20).for_each(|_| g.iterate());
            let mut file = std::io::Cursor::new(vec![]);
            crate::save::save(&g, "{}", &mut file, Default::default()).unwrap();
            let mut open = new();
            file.set_position(0);
            crate::save::install(&mut open, &mut file).unwrap();
            for _ in 0..5 {
                g.iterate();
                open.iterate();
            }
            assert_eq!((open.iteration, state(&open) == state(&g)), (25, true), "{}", v.name());
        }
    }

    /// The factors: the default's bits untouched, and the general kernel's for the others.
    #[test]
    fn weights_are_the_general_kernels() {
        for v in [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
            let g = v.averaging().unwrap();
            for t in (1..5000).chain([10_000, 100_000, 1_000_000]) {
                let (d, s) = (Step::on_gpu(t, g, false), v.step(t));
                assert_eq!([d.pos, d.neg, d.strat].map(f32::to_bits), [s.pos, s.neg, s.strat].map(f32::to_bits), "{} {t}", v.name());
                // Still a discount: the factor has not rounded to 1.
                assert!((0.0..1.0).contains(&d.strat));
            }
        }
    }

    /// The rule of `CfrVariant::automatic`: turns t^4 at any stack, rivers t^2, flops t^4 from one pot behind.
    #[test]
    fn automatic_by_street_and_pots_behind() {
        use CfrVariant::{Dcfr, DcfrG4};
        for (pot, stack) in [(100.0, 1.0), (100.0, 100.0), (6.1, 37.7)] {
            assert_eq!((CfrVariant::automatic(4, pot, stack), CfrVariant::automatic(5, pot, stack)), (DcfrG4, Dcfr));
        }
        // The same spot in big blinds, chips and hundredths: the unit does not matter. One chip of 1,000 does.
        for unit in [0.01, 1.0, 100.0, 1e4] {
            let on = |pot: f64, stack: f64| CfrVariant::automatic(3, pot * unit, stack * unit);
            assert_eq!([on(1000.0, 999.0), on(1000.0, 1000.0), on(1000.0, 1001.0)], [Dcfr, DcfrG4, DcfrG4], "unit {unit}");
            assert_eq!([on(5.5, 5.49), on(5.5, 5.5), on(5.5, 0.0)], [Dcfr, DcfrG4, Dcfr], "unit {unit}");
        }
        // A sum that rounding leaves a hair short of the pot is the pot.
        let (pot, behind) = (1.1 + 2.2, 5.5 - 2.2);
        assert!(behind < pot && CfrVariant::automatic(3, pot, behind) == DcfrG4);
        assert_eq!([2, 3, 4, 5].map(CfrVariant::of_averaging), [Some(Dcfr), Some(CfrVariant::DcfrG3), Some(DcfrG4), None]);
    }

    /// The loop gives the general kernel's bits, in f32 and 16-bit storage, on a river and a turn. A pruning that never
    /// starts sends the same variant through the general kernel.
    #[test]
    fn fast_loop_is_the_general_kernel() {
        for board in ["Kh7d2c5s9h", "Kh7d2c5s"] {
            for compressed in [false, true] {
                let mut answers = vec![];
                for v in [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
                    let (mut fast, mut general) = (game(board, compressed), game(board, compressed));
                    fast.set_kernel_options(opts(v));
                    let mut k = Kernel::new(KernelOptions { prune: Some(Pruning { warmup: u32::MAX, ..Default::default() }), ..opts(v) });
                    for _ in 0..25 {
                        fast.iterate();
                        general.iterate_with(&mut k);
                    }
                    // The general kernel counts its terminals when pruning is configured: it did run.
                    assert!(k.take_stats().terminals > 0);
                    assert_eq!(fast.kernel_stats().terminals, 0);
                    assert!(state(&fast) == state(&general), "{} {board} 16-bit {compressed}", v.name());
                    answers.push(state(&fast));
                }
                assert!(answers[0] != answers[1] && answers[1] != answers[2], "the exponent changes the sums");
            }
        }
    }

    /// Against the independent f64 walk (`iterate_reference`), which knows nothing of the fast loop.
    #[test]
    fn agrees_with_the_f64_reference() {
        for v in [CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
            let (mut a, mut b) = (game("Kh7d2c5s9h", false), game("Kh7d2c5s9h", false));
            a.set_kernel_options(opts(v));
            b.set_kernel_options(opts(v));
            for _ in 0..200 {
                a.iterate();
                b.iterate_reference();
            }
            let (x, y) = (a.exploitability_fast().0, b.exploitability_fast().0);
            assert!((x - y).abs() < 1e-3, "{}: {x} vs {y} chips of 100", v.name());
            let (x, y) = (a.ev_fast(), b.ev_fast());
            assert!((x[0] - y[0]).abs() < 1e-2, "{}: {x:?} vs {y:?}", v.name());
        }
    }

    /// The sums are the average they claim to be: at the root (reach constant) they are `sum_u (u/T)^g reach s_u`, so a
    /// hand's row sums to its reach times `sum_u (u/T)^g`.
    #[test]
    fn sums_hold_the_weights_they_claim() {
        for (v, g) in [(CfrVariant::Dcfr, 2), (CfrVariant::DcfrG3, 3), (CfrVariant::DcfrG4, 4)] {
            let mut a = game("Kh7d2c5s9h", false);
            a.set_kernel_options(opts(v));
            for _ in 0..300 {
                a.iterate();
            }
            let want: f64 = (1..=300).map(|u| (u as f64 / 300.0).powi(g)).sum();
            let Node::Action(root) = &a.root else { panic!() };
            let n = a.t.hands[root.player].len();
            for h in 0..n {
                let s: f64 = (0..root.actions.len()).map(|i| root.strat_sum[i * n + h] as f64).sum();
                let want = want * a.t.weights[root.player][h] as f64;
                assert!((s / want - 1.0).abs() < 1e-4, "{} hand {h}: {s} vs {want}", v.name());
            }
        }
    }

    /// Other options mid-solve start the averages again: afterwards the sums hold the new weight only.
    #[test]
    fn a_change_mid_solve_restarts_the_averages() {
        for (from, to, g) in [(CfrVariant::Dcfr, CfrVariant::DcfrG4, 4), (CfrVariant::DcfrG4, CfrVariant::Dcfr, 2)] {
            let mut a = game("Kh7d2c5s9h", false);
            a.set_kernel_options(opts(from));
            for _ in 0..40 {
                a.iterate();
            }
            a.set_cfr_variant(to);
            for _ in 0..30 {
                a.iterate();
            }
            assert_eq!((a.iteration, a.averaging()), (40, g));
            let want: f64 = (11..=40).map(|u| (u as f64 / 40.0).powi(g as i32)).sum();
            let Node::Action(root) = &a.root else { panic!() };
            let n = a.t.hands[root.player].len();
            let s: f64 = (0..root.actions.len()).map(|i| root.strat_sum[i * n] as f64).sum();
            let want = want * a.t.weights[root.player][0] as f64;
            assert!((s / want - 1.0).abs() < 1e-4, "{s} vs {want}");
        }
        // The same by the solve loop, whose iteration count starts after the restart.
        let mut a = game("Kh7d2c5s9h", false);
        crate::two_way::solve(&mut a, opts(CfrVariant::Dcfr), 0.0, 40).unwrap();
        let r = crate::two_way::solve(&mut a, opts(CfrVariant::DcfrG4), 0.0, 30).unwrap();
        assert_eq!((r.iterations, a.iteration, a.averaging()), (30, 40, 4));
        // The same options go on without a restart.
        crate::two_way::solve(&mut a, opts(CfrVariant::DcfrG4), 0.0, 30).unwrap();
        assert_eq!(a.iteration, 70);
    }

    /// A save remembers the weight: resumed with it, the bits of a solve never stopped; opened into a game of another
    /// weight, the answer reads as saved and the averages start again when the solve goes on.
    #[test]
    fn a_save_never_mixes_weights() {
        for compressed in [false, true] {
            let new = |v| {
                let mut g = game("Kh7d2c5s9h", compressed);
                g.set_kernel_options(opts(v));
                g
            };
            let mut whole = new(CfrVariant::DcfrG4);
            (0..30).for_each(|_| whole.iterate());
            let mut file = std::io::Cursor::new(Vec::new());
            crate::save::save(&whole, "{}", &mut file, Default::default()).unwrap();
            let load = |v| {
                let mut g = new(v);
                crate::save::install(&mut g, &mut std::io::Cursor::new(file.get_ref())).unwrap();
                assert_eq!((g.iteration, g.averaging()), (30, 4));
                g
            };
            let (mut same, mut other) = (load(CfrVariant::DcfrG4), load(CfrVariant::Dcfr));
            assert_eq!(whole.exploitability_fast().0, other.exploitability_fast().0);
            (0..20).for_each(|_| whole.iterate());
            (0..20).for_each(|_| same.iterate());
            assert!(state(&whole) == state(&same) && same.iteration == 50, "16-bit {compressed}");
            (0..20).for_each(|_| other.iterate());
            assert_eq!((other.iteration, other.averaging()), (30, 2));
        }
        // The default's file names its weight too (everything in a file is named, 2026-12-25).
        let mut g = game("Kh7d2c5s9h", false);
        g.iterate();
        let mut file = std::io::Cursor::new(Vec::new());
        crate::save::save(&g, "{}", &mut file, Default::default()).unwrap();
        let index = crate::save::Index::read(&mut file).unwrap();
        assert_eq!(index.meta["averaging"], 2);
    }

    /// A nodelock mid-solve and a trusted read keep the game's own weight.
    #[test]
    fn locks_and_trust_keep_the_weight() {
        let mut g = game("Kh7d2c5s9h", false);
        g.set_kernel_options(opts(CfrVariant::DcfrG4));
        (0..30).for_each(|_| g.iterate());
        let (_, st) = g.strategy_at("r:0").unwrap();
        g.lock_strategy("r:0", &st, None).unwrap();
        g.set_trust(1, 0.5).unwrap();
        (0..30).for_each(|_| g.iterate());
        assert_eq!((g.iteration, g.averaging()), (40, 4));
        // IP's first decision after a check is the hero's: its sums hold t^4 since the restart, no more than t^2 would.
        let Node::Action(root) = &g.root else { panic!() };
        let Node::Action(ip) = &root.children[0] else { panic!() };
        let n = g.t.hands[1].len();
        let s: f64 = (0..ip.actions.len()).map(|i| ip.strat_sum[i * n] as f64).sum();
        let want: f64 = (11..=40).map(|u| (u as f64 / 40.0).powi(4)).sum::<f64>() * g.t.weights[1][0] as f64;
        assert!((s / want - 1.0).abs() < 1e-4, "{s} vs {want}");
    }

    /// A head start (`warm::carry`) has no sums to mix: its clock stays.
    #[test]
    fn a_head_start_keeps_its_clock() {
        let mut old = game("Kh7d2c5s9h", false);
        old.set_kernel_options(opts(CfrVariant::DcfrG4));
        (0..40).for_each(|_| old.iterate());
        let mut new = game("Kh7d2c5s9h", false);
        new.set_kernel_options(opts(CfrVariant::DcfrG4));
        crate::warm::carry(&mut old, &mut new, 20).unwrap();
        new.iterate();
        assert_eq!((new.iteration, new.averaging()), (21, 4));
    }

    /// Every GPU kernel here (Metal, CubeCL, the CPU+GPU split) under t^3 and t^4: after two iterations the rows are the CPU's to
    /// rounding (relative to a decision's largest number; later an exact tie falls either way), and after 60 the answer is as good.
    /// A kernel that kept t^2 fails the first: its sums differ by a factor.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    #[test]
    #[cfg_attr(miri, ignore = "a GPU driver, which Miri cannot run")]
    fn gpu_kernels_use_the_weight() {
        fn rows(n: &Node, out: &mut Vec<Vec<f32>>) {
            match n {
                Node::Action(a) => {
                    out.extend([a.regrets.to_vec(), a.strat_sum.to_vec()]);
                    a.children.iter().for_each(|c| rows(c, out));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| rows(c, out)),
                _ => {}
            }
        }
        let cases = [
            ("Kh7d2c5s9h", 200.0, CfrVariant::DcfrG3),
            ("Kh7d2c5s9h", 200.0, CfrVariant::DcfrG4),
            ("Kh7d2c5s", 200.0, CfrVariant::DcfrG4),
            // Flops as `automatic` picks them (pot 100): t^4 from one pot behind, t^2 below.
            ("Kh7d2c", 100.0, CfrVariant::DcfrG4),
            ("Kh7h2c", 50.0, CfrVariant::Dcfr),
        ];
        // `small`: no flop, as in the other suites.
        let small = theta_runtime::environment::GPU_TEST_SPOTS.get() == Some(theta_runtime::environment::TestSpots::Small);
        for (board, stack, v) in cases {
            if board.len() == 6 {
                assert_eq!(CfrVariant::automatic(3, 100.0, stack), v);
                if small {
                    eprintln!("skipped: THETA_GPU_TEST_SPOTS=small (the flop {board})");
                    continue;
                }
            }
            let mut cpu: Option<(Vec<Vec<f32>>, f64)> = None;
            crate::each_device::each_device(|d| {
                let solved = |iterations| {
                    let mut g = if board.len() == 6 { flop(board, stack) } else { game(board, false) };
                    g.set_kernel_options(opts(v));
                    crate::each_device::iterate_on(d, &mut g, iterations).unwrap();
                    g.expand_isomorphic();
                    assert_eq!((g.iteration, g.averaging()), (iterations, v.averaging().unwrap()));
                    g
                };
                let mut now = vec![];
                rows(&solved(2).root, &mut now);
                let e = solved(60).exploitability_fast().0;
                let Some((want, e_cpu)) = &cpu else {
                    cpu = Some((now, e));
                    return;
                };
                assert_eq!(want.len(), now.len());
                let mut worst = 0.0f32;
                for (x, y) in want.iter().zip(&now) {
                    let top = x.iter().fold(1e-6f32, |m, v| m.max(v.abs()));
                    worst = x.iter().zip(y).fold(worst, |m, (p, q)| m.max((p - q).abs() / top));
                }
                println!("{} {board} on {}: rows within {worst:.1e}, exploitability {e:.5} against {e_cpu:.5} chips", v.name(), d.name());
                assert!(worst < 2e-3, "{} on {}: {worst}", v.name(), d.name());
                assert!((e - e_cpu).abs() < 0.1 * e_cpu + 1e-3, "{} on {}: {e} against {e_cpu}", v.name(), d.name());
            });
        }
    }

    /// Thousands of iterations: the sums stay finite and no larger than the default's (`~ T/5` against `~ T/3`), and the
    /// answer keeps improving in f32 and 16 bits.
    #[test]
    fn thousands_of_iterations() {
        for compressed in [false, true] {
            let mut last = [0.0; 2];
            for (i, v) in [CfrVariant::Dcfr, CfrVariant::DcfrG4].into_iter().enumerate() {
                let mut g = game("Kh7d2c5s9h", compressed);
                g.set_kernel_options(opts(v));
                (0..500).for_each(|_| g.iterate());
                let early = g.exploitability_fast().0;
                (0..5500).for_each(|_| g.iterate());
                let late = g.exploitability_fast().0;
                println!("{} 16-bit {compressed}: {early:.5} chips at 500, {late:.5} at 6000 (pot 100)", v.name());
                assert!(state(&g).iter().all(|&b| f32::from_bits(b).is_finite()));
                assert!(late < early, "{}: {early} then {late}", v.name());
                last[i] = late;
            }
            assert!(last[1] <= 1.5 * last[0] + 1e-3, "t^4 {} against t^2 {}", last[1], last[0]);
        }
    }
}
