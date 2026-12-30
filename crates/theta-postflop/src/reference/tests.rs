use super::*;
use crate::cards::parse_board;
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::TreeConfig;
use crate::Game;

fn river_spot(board: &str, r0: &str, r1: &str) -> Game {
    let mut cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 100.0,
        eff_stack: 150.0,
        cap: 3,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0, 100.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let (a, b) = (Range::parse(r0).unwrap(), Range::parse(r1).unwrap());
    Game::with_options(
        cfg,
        [&a, &b],
        BuildOptions {
            compressed: false,
            isomorphic: false,
        },
    )
    .unwrap()
}

#[test]
fn zero_sum_and_uniform_baseline() {
    let g = river_spot(
        "Kh 7d 2c 4s 9h",
        "AA,KQs,QJs,JTs,87s,A5s",
        "KK,QQ,AKs,T9s,66",
    );
    let rg = RefGame::from_game(&g).unwrap();
    let u = Profile::uniform(&rg);
    let e = ev(&rg, &u);
    assert!((e[0] + e[1] - 100.0).abs() < 1e-9, "{e:?}");
    let (x, _) = exploitability(&rg, &u);
    assert!(x > 1.0, "uniform play is very exploitable: {x}");
}

#[test]
fn the_reference_converges_and_the_engine_agrees_on_its_strategy() {
    let g = river_spot(
        "Kh 7d 2c 4s 9h",
        "AA,KQs,QJs,JTs,87s,A5s",
        "KK,QQ,AKs,T9s,66",
    );
    let rg = RefGame::from_game(&g).unwrap();
    let mut s = Solver::new(&rg, Variant::PlusLinear);
    s.run(600);
    let x = s.exploitability();
    eprintln!("reference river exploitability {x}");
    assert!(x < 0.5, "{x}");
    // The engine's own exploitability of the profile the reference solved: write it into a copy via locks is
    // not needed; compare on the engine's solve instead.
    let mut g2 = river_spot(
        "Kh 7d 2c 4s 9h",
        "AA,KQs,QJs,JTs,87s,A5s",
        "KK,QQ,AKs,T9s,66",
    );
    for _ in 0..600 {
        g2.iterate();
    }
    let rg2 = RefGame::from_game(&g2).unwrap();
    let prof = Profile::from_game(&rg2, &g2).unwrap();
    let (mine, _) = exploitability(&rg2, &prof);
    let (theirs, _) = g2.exploitability();
    eprintln!("engine solve: reference BR {mine}, engine {theirs}");
    assert!((mine - theirs).abs() < 1e-3 * 100.0, "{mine} vs {theirs}");
}

use super::checks::*;

#[test]
fn random_river_spots_agree_on_the_fast_walk() {
    for seed in 1..=6u64 {
        let spot = Spot::random(seed, Street::River, Lock::None);
        let o = run_walk(&spot, Walk::FastDcfr, 0.0005, 1200);
        eprintln!(
            "seed {seed}: ref {:.6} eng {:.6} fast {:.6} iters {} pot {}",
            o.reference, o.engine, o.engine_fast, o.iterations, o.pot
        );
        o.verdict(0.0005).unwrap();
    }
}

fn all_walks() -> Vec<Walk> {
    vec![
        Walk::FastDcfr,
        Walk::F64Reference,
        Walk::Isomorphic,
        Walk::Variant(CfrVariant::Linear),
        Walk::Variant(CfrVariant::DcfrPlus),
        Walk::Variant(CfrVariant::PcfrPlus),
    ]
}
use crate::kernel::CfrVariant;

fn sweep(
    street: Street,
    lock: Lock,
    seeds: std::ops::RangeInclusive<u64>,
    target: f64,
    max_iters: u32,
) {
    let mut failures = vec![];
    for seed in seeds {
        let spot = Spot::random(seed, street, lock);
        for w in all_walks() {
            let t = std::time::Instant::now();
            let o = run_walk(&spot, w, target, max_iters);
            eprintln!(
                "{street:?} {lock:?} seed {seed} {:<28} iters {:>4} ref {:.6} eng {:.6} f32 {:.6} ({:.2}s)",
                w.name(), o.iterations, o.reference, o.engine, o.engine_fast, t.elapsed().as_secs_f64()
            );
            if let Err(e) = o.verdict(target) {
                failures.push(format!("seed {seed}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_walk_on_random_river_spots() {
    sweep(Street::River, Lock::None, 11..=14, 0.002, 1200);
}

#[test]
fn every_walk_on_river_spots_with_a_range_that_empties_on_a_line() {
    sweep(Street::River, Lock::FoldAtStart, 21..=24, 0.002, 1200);
    sweep(Street::River, Lock::FoldMidSolve, 31..=33, 0.002, 1200);
}

#[test]
fn every_walk_on_turn_spots_including_emptied_lines() {
    sweep(Street::Turn, Lock::None, 41..=41, 0.005, 600);
    sweep(Street::Turn, Lock::FoldAtStart, 51..=52, 0.005, 600);
    sweep(Street::Turn, Lock::FoldMidSolve, 61..=61, 0.005, 600);
}

#[test]
fn game_values_agree_within_the_exploitabilities() {
    for seed in [71u64, 72, 73] {
        let spot = Spot::random(seed, Street::River, Lock::None);
        let s = value_agreement(&spot, 0.001).unwrap();
        eprintln!("seed {seed}: {s}");
    }
}

#[test]
fn every_walk_with_a_locked_big_bet_nobody_calls() {
    sweep(Street::Turn, Lock::BigBetAtStart, 81..=84, 0.005, 800);
    sweep(Street::Turn, Lock::BigBetMidSolve, 91..=94, 0.005, 800);
    sweep(Street::River, Lock::BigBetMidSolve, 101..=104, 0.002, 1200);
}

#[test]
fn the_nodelock_repro_reaches_its_target_on_every_walk_that_honours_locks() {
    let spot = Spot::repro(Lock::ReproRow);
    for w in all_walks().into_iter().filter(|w| *w != Walk::F64Reference) {
        let o = run_walk(&spot, w, 0.001, 800);
        eprintln!(
            "repro {:<28} iters {:>4} ref {:.4} eng {:.4} ({:.4} % of the pot)",
            w.name(),
            o.iterations,
            o.reference,
            o.engine,
            o.reference / o.pot * 100.0
        );
        o.verdict(0.001).unwrap();
    }
}

#[test]
fn narrow_low_spr_turns_with_a_locked_first_decision() {
    let mut failures = vec![];
    for seed in [8u64, 11] {
        let spot = Spot::random_narrow(seed, Lock::ReproRow);
        for w in all_walks().into_iter().filter(|w| *w != Walk::F64Reference) {
            let o = run_walk(&spot, w, 0.002, 600);
            eprintln!(
                "narrow {seed} {:<28} iters {:>4} ref {:.4} eng {:.4} ({:.4} % of the pot)",
                w.name(),
                o.iterations,
                o.reference,
                o.engine,
                o.reference / o.pot * 100.0
            );
            if let Err(e) = o.verdict(0.002) {
                failures.push(e);
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Step agreement (check c): the engine DCFR walks (`fast::walk`, the f64 walk) against the reference DCFR, every iteration from the
/// engine state (see `step_agreement`); 30 iterations on six rivers.
#[test]
fn step_agreement_with_the_engines_dcfr_walks() {
    let mut failures = vec![];
    for seed in 1..=6u64 {
        let spot = Spot::random(seed, Street::River, Lock::None);
        for f64_walk in [false, true] {
            let (dr, ds) = step_agreement(&spot, 30, f64_walk);
            eprintln!("seed {seed} f64 walk {f64_walk}: worst step regret diff {dr:.2e}, sum diff {ds:.2e}");
            if dr > 3e-4 || ds > 1e-5 {
                failures.push(format!("seed {seed} f64 walk {f64_walk}: regret diff {dr:.2e}, sum diff {ds:.2e} (bars 3e-4, 1e-5)"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
mod three {
    use super::super::checks3::*;
    use super::super::solve::Variant;
    use crate::multiway::showdown::Kind;
    use crate::multiway::solver::Algorithm;

    fn paths() -> Vec<Path3> {
        let mut v = vec![];
        for kind in [Kind::Fast, Kind::General] {
            for algorithm in [
                Algorithm::Dcfr,
                Algorithm::CfrPlus,
                Algorithm::Linear,
                Algorithm::Vanilla,
            ] {
                v.push(Path3 { algorithm, kind });
            }
        }
        v.push(Path3 {
            algorithm: Algorithm::DcfrPlus,
            kind: Kind::Fast,
        });
        v.push(Path3 {
            algorithm: Algorithm::PcfrPlus,
            kind: Kind::Fast,
        });
        v
    }

    fn sweep(
        street: Street3,
        lock: Lock3,
        seeds: std::ops::RangeInclusive<u64>,
        target: f64,
        max_iters: u32,
    ) {
        let mut failures = vec![];
        for seed in seeds {
            let spot = Spot3::random(seed, street, lock);
            for p in paths() {
                match run3(&spot, p, target, max_iters) {
                    Ok(o) => {
                        eprintln!(
                            "{street:?} {lock:?} seed {seed} {:<28} iters {:>4} gains ref {:.3?} engine {:.3?}",
                            p.name(), o.iterations, o.gain_reference, o.gain_engine
                        );
                        if let Err(e) = o.verdict(target) {
                            failures.push(format!("seed {seed}: {e}"));
                        }
                    }
                    Err(e) => failures.push(format!("seed {seed} {}: did not run: {e}", p.name())),
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }

    #[test]
    fn every_3way_algorithm_on_random_rivers() {
        sweep(Street3::River, Lock3::None, 1..=5, 0.01, 600);
    }

    #[test]
    fn every_3way_algorithm_on_rivers_with_a_locked_big_bet() {
        sweep(Street3::River, Lock3::BigBetAtStart, 11..=12, 0.02, 200);
        sweep(Street3::River, Lock3::BigBetMidSolve, 21..=22, 0.02, 200);
    }

    #[test]
    fn every_3way_algorithm_on_turns() {
        sweep(Street3::Turn, Lock3::None, 31..=32, 0.02, 400);
    }

    /// results/multiway_zero_reach_2026-12-23: the free river and the check-lock river, solved by the 3-way solver, must be
    /// within 0.15 % of the pot for every player after 400 iterations (the old walk stalled at 0.66 % summed).
    #[test]
    fn the_multiway_zero_reach_river_converges() {
        for lock in [Lock3::None, Lock3::CheckAfterOne] {
            let spot = Spot3::river_repro(lock);
            let o = run3(
                &spot,
                Path3 {
                    algorithm: Algorithm::Dcfr,
                    kind: Kind::Fast,
                },
                0.0015,
                400,
            )
            .unwrap();
            eprintln!(
                "river repro {lock:?}: iters {} reference gains {:.3?} (units, pot {})",
                o.iterations, o.gain_reference, o.pot
            );
            o.verdict(0.0015).unwrap();
        }
    }

    /// Plain CFR and DCFR, iteration by iteration against the reference (check c; the engine's 3-way solver offers both).
    #[test]
    fn step_agreement_with_the_3way_solver() {
        let mut failures = vec![];
        for seed in 1..=4u64 {
            let spot = Spot3::random(seed, Street3::River, Lock3::None);
            for variant in [Variant::Vanilla, Variant::Dcfr] {
                let (dr, ds) = step_agreement3(&spot, 25, variant).unwrap();
                eprintln!("3-way seed {seed} {variant:?}: worst step regret diff {dr:.2e}, sum diff {ds:.2e}");
                if dr > 3e-4 || ds > 1e-5 {
                    failures.push(format!(
                        "seed {seed} {variant:?}: regret {dr:.2e}, sum {ds:.2e} (bars 3e-4, 1e-5)"
                    ));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
    /// Finding F1 (results/reference_solver_2026-12-23/README.md), fixed on 2026-12-25: the 3-way solver's best response let a
    /// nodelocked hand leave its row, so the locked player's gain counted what the lock costs him and never fell under it. On
    /// the zero-reach river with player 0 locked to check at its first decision the engine read a gain of 240 units (24 % of
    /// the pot) for player 0 where the reference, which lets locked hands keep their row, reads 0.005.
    #[test]
    fn the_3way_best_response_honours_nodelocks() {
        let spot = Spot3::river_repro(Lock3::CheckAfterOne);
        let o = run3(
            &spot,
            Path3 {
                algorithm: Algorithm::Dcfr,
                kind: Kind::Fast,
            },
            0.0015,
            400,
        )
        .unwrap();
        eprintln!(
            "locked player's gain: engine {:.3}, reference (locks honoured) {:.3}, pot {}",
            o.gain_engine[0], o.gain_reference[0], o.pot
        );
        assert!(
            o.gain_engine[0] < 0.0015 * o.pot,
            "the engine counts the deviation from the lock: {:.3} units",
            o.gain_engine[0]
        );
    }
}

/// The randomised search (`fuzz`; results/reference_fuzz_2026-12-23): fixed seeds in the suite, more with
/// `THETA_FUZZ_SEEDS` (and `THETA_FUZZ_FROM`) in the ignored long run.
mod fuzzed {
    use super::super::fuzz::{small2, small3, spot2, spot3, sweep, Report};

    fn env(k: &str, d: u64) -> u64 {
        std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
    }

    /// `run` without the seeds `slow`.
    fn but(slow: &[u64], run: fn(u64) -> Report) -> impl Fn(u64) -> Report + Sync + '_ {
        move |s| if slow.contains(&s) { Report::new(s) } else { run(s) }
    }

    fn done(name: &str, at_least: u64, (t, bad): (super::super::fuzz::Tally, Vec<Report>), small: fn(&Report) -> String) {
        for (k, v) in &t.counts {
            eprintln!("  {k}: {v}");
        }
        for (k, v) in &t.worst {
            eprintln!("  worst {k}: {:.3} of its bar (seed {})", v.0, v.1);
        }
        let spots = t.counts.get("spots").copied().unwrap_or(0);
        assert!(
            bad.is_empty(),
            "{name}: {} of {spots} spots with mismatches: seeds {:?}\nthe first: {}",
            bad.len(),
            bad.iter().map(|r| r.seed).collect::<Vec<_>>(),
            small(&bad[0])
        );
        assert!(spots >= at_least, "{name}: only {spots} spots ran");
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes of solving")]
    fn random_heads_up_spots() {
        // Eleven spots that take three quarters of the time: the long search has them (`--slow 400`).
        const SLOW: [u64; 11] = [0, 18, 36, 60, 97, 130, 165, 167, 328, 346, 360];
        done("2-way", 389, sweep(0..400, but(&SLOW, spot2::check), f64::MAX), small2);
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes of solving")]
    fn random_multiway_spots() {
        const SLOW: [u64; 8] = [61, 79, 102, 110, 130, 169, 265, 388];
        done("multiway", 392, sweep(0..400, but(&SLOW, spot3::check), f64::MAX), small3);
    }

    /// The edge cases of `fuzz::gen::EDGE_NAMES`, a few of each kind.
    #[test]
    #[cfg_attr(miri, ignore = "minutes of solving")]
    fn random_edge_cases() {
        use super::super::fuzz::gen::EDGE;
        done("2-way edge cases", 14, sweep(EDGE..EDGE + 14, spot2::check, f64::MAX), small2);
        done("multiway edge cases", 14, sweep(EDGE..EDGE + 14, spot3::check, f64::MAX), small3);
    }

    /// A nodelock on a river that treats suit twins alike builds the dead-card rivers one by one and leaves the tree reduced: such a solve saved, opened and
    /// gone on with. Until 2026-12-30 the referee rebuilt it with merged rivers, which the file refuses (seed 910942), and compared nothing.
    #[test]
    #[cfg_attr(miri, ignore = "minutes of solving")]
    fn saves_with_rivers_a_nodelock_built_one_by_one() {
        use super::super::fuzz::spot2::{Extra, LockKind, LockSpec, Spec2};
        let one = |seed: u64| {
            let mut s = Spec2::random(seed);
            if s.cfg.board.len() != 4 || s.folded.is_some() {
                return Report::new(seed);
            }
            (s.iso, s.fast_iso, s.extra) = (true, false, Extra::Save);
            s.iterations = s.iterations.min(12);
            s.steps = vec![s.iterations - 1];
            // (Most decisions of a turn tree are on a river; the first action for every hand is the same for twins.)
            s.locks = vec![LockSpec { at: 0, until: None, node: seed as usize * 7919, kind: LockKind::First, partial: false, seed }];
            spot2::run(&s)
        };
        let (tally, bad) = sweep(0..env("THETA_FUZZ_SEEDS", 1_500), one, f64::MAX);
        let met = tally.counts.get("saves with dead-card rivers built one by one").copied().unwrap_or(0);
        println!("{met} such saves, {} opened in all", tally.counts.get("saves reloaded").unwrap_or(&0));
        assert!(bad.is_empty(), "{:?}", bad.iter().map(|r| (r.seed, &r.bad)).collect::<Vec<_>>());
        assert!(met >= 3, "only {met} such saves");
    }

    /// THETA_FUZZ_SEEDS=20000 cargo test -p theta-postflop --profile fast-test --lib reference::tests::fuzzed -- --ignored --nocapture
    #[test]
    #[ignore = "the long search (THETA_FUZZ_SEEDS, default 20,000 of each kind: about an hour on 4 cores)"]
    fn random_spots_at_length() {
        let from = env("THETA_FUZZ_FROM", 0);
        let to = from + env("THETA_FUZZ_SEEDS", 20_000);
        done("2-way", 1, sweep(from..to, spot2::check, f64::MAX), small2);
        done("multiway", 1, sweep(from..to, spot3::check, f64::MAX), small3);
        let (from, to) = (from + super::super::fuzz::gen::EDGE, from + (to - from) / 10 + super::super::fuzz::gen::EDGE);
        done("2-way edge cases", 1, sweep(from..to, spot2::check, f64::MAX), small2);
        done("multiway edge cases", 1, sweep(from..to, spot3::check, f64::MAX), small3);
    }

    /// The 8-bit rows of the compact storage rounded suit twins apart, the last iterate then played them differently for
    /// good, and a reduced tree reported an exploitability its strategies did not have (seed 101597: said 0.09 % of the pot
    /// after 200 iterations, 2.8 % on the full tree; seed 60457: 0 and 0.37 %).
    #[test]
    fn a_reduced_compact_solve_reports_its_true_exploitability() {
        use super::super::fuzz::spot2::{Extra, Spec2, Storage};
        use crate::kernel::{CfrVariant, KernelOptions};
        for seed in [60457u64, 101597] {
            let mut s = Spec2::random(seed);
            (s.folded, s.locks, s.iso) = (None, vec![], true);
            (s.storage, s.variant, s.prune, s.fast_iso, s.extra) = (Storage::Compact(true), CfrVariant::DcfrPlus, false, false, Extra::None);
            let mut g = s.game(true).unwrap();
            assert!(g.is_isomorphic());
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            for _ in 0..200 {
                g.iterate();
            }
            let stake = g.ev_fast().iter().sum::<f64>();
            let said = 100.0 * g.exploitability_fast().0 / stake;
            g.expand_isomorphic();
            let is = 100.0 * g.exploitability_fast().0 / stake;
            assert!((said - is).abs() < 0.01, "seed {seed}: said {said:.4} %, is {is:.4} %");
        }
    }

    /// Regret-based pruning (off by default) fed the decision above a made-up value for the hands that would play a skipped
    /// action, and DCFR stood still: 0.77 % of the pot on seed 167 after 3000 iterations, without pruning under 0.01 %.
    #[test]
    fn pruning_does_not_stall_dcfr() {
        use super::super::fuzz::spot2::{Extra, Money, Spec2, Storage};
        use crate::kernel::{CfrVariant, KernelOptions, Pruning};
        let mut over = vec![];
        for seed in [6u64, 16, 112, 167] {
            let mut s = Spec2::random(seed);
            (s.rake, s.money, s.folded, s.locks) = (None, Money::Chips, None, vec![]);
            (s.storage, s.fast_iso, s.extra) = (Storage::F32, false, Extra::None);
            let mut g = s.game(true).unwrap();
            g.set_kernel_options(KernelOptions { variant: CfrVariant::Dcfr, prune: Some(Pruning::default()), last_iterate: false });
            for _ in 0..3000 {
                g.iterate();
            }
            let x = 100.0 * g.exploitability_fast().0 / s.cfg.pot;
            eprintln!("seed {seed}: {x:.4} % of the pot");
            if x > 0.2 {
                over.push((seed, x));
            }
        }
        assert!(over.is_empty(), "stalled above 0.2 % of the pot: {over:?}");
    }
}
