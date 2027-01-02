//! The spike guard (`theta_postflop::convergence`) on real solves: the small isomorphic turn toy whose last iterate
//! spikes (results/speed_pass_2026-12-17: 6.3 % of the pot at iteration 180 in f32, 10.6 % at 120 compact), solved
//! with low iteration caps. Without the guard some caps end mid-spike; with it none do unless the grace runs out,
//! and then the answer is flagged. The guard changes nothing for a solve that meets no spike at its cap.

use theta_postflop::cards::parse_board;
use theta_postflop::convergence::{Ending, GuardConfig, State};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::{Game, TreeConfig};

#[path = "common/two_way.rs"]
mod two_way;
use two_way::{solve_guarded, Solved};

/// The toy of `fast.rs`'s `compact_storage_on_an_isomorphic_tree`: Kh7h2h5d, pot 100, 150 behind, 75 % and all-in
/// on the turn and river, cap 2, one small range for both. No ante (the pot is dead money at the root).
fn toy(compact: bool) -> Game {
    let mut cfg = TreeConfig { board: parse_board("Kh 7h 2h 5d").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s").unwrap();
    let build = || Game::with_options(cfg.clone(), [&r, &r], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    if compact {
        theta_postflop::tree::build_compact(build)
    } else {
        build()
    }
}

const LI: KernelOptions = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
/// A target the caps below never reach, so every solve runs to its cap.
const TARGET: f64 = 0.01;

/// Mid-spike by a rule independent of the detector's internals: the final check is at least 3x the best check
/// before it and at least 0.5 % of the pot above it.
fn mid_spike(r: &Solved) -> bool {
    let (last, before) = r.guard.checks.split_last().unwrap();
    let best = before.iter().map(|c| c.pct).fold(f64::INFINITY, f64::min);
    last.pct >= 3.0 * best && last.pct - best >= 0.5
}

fn solve(compact: bool, cap: u32, guard: bool) -> Solved {
    let mut g = toy(compact);
    g.set_kernel_options(LI);
    solve_guarded(&mut g, TARGET, cap, GuardConfig { on: guard, ..GuardConfig::for_last_iterate(true) }).unwrap()
}

#[test]
fn the_guard_never_ends_a_solve_mid_spike_unflagged() {
    for compact in [false, true] {
        let mut unguarded_mid = vec![];
        let mut extended = 0;
        for cap in (60..=300).step_by(10) {
            let off = solve(compact, cap, false);
            assert_eq!(off.iterations, cap);
            assert!(off.guard.extension.is_none() && off.guard.warning.is_none());
            if mid_spike(&off) {
                unguarded_mid.push(cap);
            }
            let on = solve(compact, cap, true);
            let r = &on.guard;
            // The guard never stops early, and stops at the cap unless the cap's check was a spike.
            assert!(on.iterations >= cap);
            // Up to the cap the iterations and checks are the unguarded run's.
            assert_eq!(&r.checks[..off.guard.checks.len()], &off.guard.checks[..], "cap {cap}");
            match r.extension {
                None => {
                    assert_eq!(on.iterations, cap);
                    assert_ne!(r.last_state, Some(State::Spike), "cap {cap}");
                }
                Some(e) => {
                    extended += 1;
                    assert_eq!(e.at_iteration, cap as u64);
                    assert!(on.iterations as u64 <= e.max_iterations);
                    assert!(r.ending.is_some());
                }
            }
            assert!(!mid_spike(&on) || r.warning.is_some(), "compact {compact} cap {cap}: ended mid-spike unflagged {:?}", r.checks);
            if let Some(w) = r.warning {
                assert_eq!(r.ending, Some(Ending::GraceExhausted));
                assert_eq!(w.final_pct, r.checks.last().unwrap().pct);
            }
            println!(
                "compact {compact} cap {cap}: off {:.3}% {}; on {} it {:.3}% {:?}",
                off.exploitability_pct,
                if mid_spike(&off) { "MID-SPIKE" } else { "" },
                on.iterations,
                on.exploitability_pct,
                r.ending
            );
        }
        println!("compact {compact}: unguarded mid-spike at caps {unguarded_mid:?}; guard extended {extended} runs");
        assert!(!unguarded_mid.is_empty(), "compact {compact}: no cap ended mid-spike without the guard");
        assert!(extended >= unguarded_mid.len());
    }
}

/// A solve that reaches its target is the same with the guard on or off, bit for bit.
#[test]
fn a_solve_that_reaches_its_target_is_unchanged() {
    let run = |guard: bool| {
        let mut g = toy(false);
        g.set_kernel_options(LI);
        let r = solve_guarded(&mut g, 1.0, 2000, GuardConfig { on: guard, ..GuardConfig::for_last_iterate(true) }).unwrap();
        (r.iterations, r.exploitability_pct.to_bits(), r.guard.checks, g.ev_fast().map(f64::to_bits))
    };
    let (a, b) = (run(false), run(true));
    assert!(f64::from_bits(a.1) <= 1.0);
    assert_eq!(a, b);
}

/// A solve saved half way and gone on with judges a spike by all its checks: it ends where one long solve does, with the same answer, also where the guard gives
/// either of them more iterations.
#[test]
fn a_solve_gone_on_with_from_its_file_ends_where_a_long_one_does() {
    use theta_postflop::save;
    let guard = GuardConfig::for_last_iterate(true);
    let mut extended = 0;
    for compact in [false, true] {
        for half in (30..=150).step_by(10) {
            let new = || {
                let mut g = toy(compact);
                g.set_kernel_options(LI);
                g
            };
            let mut long = new();
            let whole = solve_guarded(&mut long, TARGET, 2 * half, guard).unwrap();
            let mut first = new();
            if solve_guarded(&mut first, TARGET, half, guard).unwrap().iterations != half {
                // (Its own limit came in a spike, and the guard went past it.)
                continue;
            }
            let mut file = std::io::Cursor::new(vec![]);
            save::save(&first, "{}", &mut file, Default::default()).unwrap();
            file.set_position(0);
            let mut again = new();
            save::install(&mut again, &mut file).unwrap();
            assert_eq!(again.checks, first.checks);
            let rest = solve_guarded(&mut again, TARGET, half, guard).unwrap();
            assert_eq!(half + rest.iterations, whole.iterations, "compact {compact}, {half} and {half}");
            assert_eq!(rest.exploitability_pct, whole.exploitability_pct, "compact {compact}, {half} and {half}");
            extended += usize::from(whole.guard.extension.is_some());
        }
    }
    assert!(extended > 2, "{extended}: no spike was met");
}
