//! The CubeCL kernel against the safe twin and the CPU engine. A machine without a CubeCL device skips them, unless
//! `THETA_GPU_TEST=1` (the CI sets it, as the postflop kernel's tests do: a missing adapter then fails).

use super::*;
use crate::mc_gpu::accuracy::{self, gap, spread};
use crate::mc_gpu::reference::Reference;
use crate::mc_gpu::tests::{assert_same_launch, plan_of};
use crate::mc::McSolver;

fn backend() -> Option<CubeclBackend> {
    match CubeclBackend::new() {
        Ok(b) => {
            eprintln!("preflop mc kernel on {}", b.name());
            Some(b)
        }
        Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => panic!("THETA_GPU_TEST=1 and no CubeCL device: {e}"),
        Err(e) => {
            eprintln!("no CubeCL device ({e}); skipping");
            None
        }
    }
}

/// A launch of the kernel and one of the twin on the same snapshot give the same log, entry for entry, and the same EVs
/// to the bit: after some deals have made the regrets and the exploration probabilities real.
#[test]
fn the_log_is_the_twins() {
    let Some(mut cube) = backend() else { return };
    for spot in accuracy::spots(true) {
        for runouts in [1, 8] {
            let (mut s, plan) = plan_of(&spot, runouts);
            s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
            let snap = s.gpu_snapshot_for_tests(&plan);
            cube.prepare(&plan).unwrap();
            assert_same_launch(&plan, &snap, &Launch { key: [9, 21], deals: 1500, capacity: 200_000 }, &mut cube, &spot.name);
        }
    }
}

/// Every sampling mode, and a hand with a fold-despite-check or check-continues decision.
#[test]
fn every_sampling_mode_matches_the_twin() {
    let Some(mut cube) = backend() else { return };
    let spot = &accuracy::spots(true)[2];
    for mode in [PLAIN, EXPLORE, PRUNED] {
        let (mut s, mut plan) = plan_of(spot, 8);
        s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
        let mut snap = s.gpu_snapshot_for_tests(&plan);
        plan.sampling = mode;
        if mode == PLAIN {
            snap.pexp.fill(0.0);
        }
        cube.prepare(&plan).unwrap();
        assert_same_launch(&plan, &snap, &Launch { key: [1, 2], deals: 2000, capacity: 200_000 }, &mut cube, &format!("mode {mode}"));
    }
}

/// A log that does not fit is reported (not truncated silently), and the same launch with room is the twin's.
#[test]
fn a_full_log_is_a_fault() {
    let Some(mut cube) = backend() else { return };
    let (s, plan) = plan_of(&accuracy::spots(true)[0], 1);
    let snap = s.gpu_snapshot_for_tests(&plan);
    cube.prepare(&plan).unwrap();
    let out = cube.run(&plan, &snap, &Launch { key: [1, 1], deals: 500, capacity: 10 }).unwrap();
    assert!(out.fault & FAULT_LOG != 0 && out.count > 10 && out.entries.len() == 10 * plan.stride());
}

/// Whole runs: a hand run on the kernel is bit for bit the hand run on the twin, and (the point) within the CPU engine's
/// run-to-run spread.
#[test]
fn a_run_on_the_kernel_is_the_twins_and_the_cpus_spread() {
    let Some(mut cube) = backend() else { return };
    for spot in accuracy::spots(true) {
        let (mut a, plan) = plan_of(&spot, 8);
        let (mut b, _) = plan_of(&spot, 8);
        let mut checked = crate::mc_gpu::tests::Checked { device: &mut cube, what: spot.name.clone(), launches: 0 };
        let (ra, rb) = (a.run_gpu(&mut checked, &plan, spot.deals / 4, 31).unwrap(), b.run_gpu(&mut Reference, &plan, spot.deals / 4, 31).unwrap());
        assert_eq!((ra.entries, ra.batches), (rb.entries, rb.batches), "{}", spot.name);
        let g = gap(&a, &b);
        assert_eq!((g.ev, g.strategy), (0.0, 0.0), "{}: the kernel's hand is not the twin's", spot.name);
        let mut cpu: Vec<McSolver> = (0..4u64).map(|i| spot.solver(100 + i, 8)).collect();
        for (i, c) in cpu.iter_mut().enumerate() {
            c.run_parallel(spot.deals / 4, 2, 1000 + i as u64);
        }
        let (worst, _) = spread(&cpu);
        let gaps: Vec<_> = cpu.iter().map(|c| gap(&a, c)).collect();
        let (gev, gst) = (gaps.iter().map(|g| g.ev).sum::<f64>() / 4.0, gaps.iter().map(|g| g.strategy).sum::<f64>() / 4.0);
        eprintln!("{}: kernel vs cpu EV gap {gev:.2e} (cpu spread {:.2e}), strategy gap {gst:.3} (cpu spread {:.3})", spot.name, worst.ev, worst.strategy);
        // The kernel's hand is the twin's to the bit (above), and the twin is held to the CPU's spread with the full deals
        // (`mc_gpu::tests`); on a quarter of the deals and four CPU runs the spread is a noisy yardstick, so this is a
        // sanity bound only.
        assert!(gev <= 3.0 * worst.ev && gst <= 2.0 * worst.strategy, "{}", spot.name);
    }
}

#[test]
#[ignore]
fn debug_one_deal() {
    let Some(mut cube) = backend() else { return };
    let spot = &accuracy::spots(true)[1];
    let (s, plan) = plan_of(spot, 8);
    let snap = s.gpu_snapshot_for_tests(&plan);
    cube.prepare(&plan).unwrap();
    for key in 0..20u32 {
        let launch = Launch { key: [key, 77], deals: 1024, capacity: 100_000 };
        let a = crate::mc_gpu::reference::run(&plan, &snap, &launch);
        let b = cube.run(&plan, &snap, &launch).unwrap();
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let evs = bits(&a.ev) == bits(&b.ev);
        let (ca, cb) = (crate::mc_gpu::canonical(&plan, &a), crate::mc_gpu::canonical(&plan, &b));
        let st = plan.stride();
        let bad = ca.iter().zip(&cb).find(|(x, y)| a.entries[**x..**x + st][..3 + 2 * plan.amax].iter().zip(&b.entries[**y..**y + st]).take(3 + plan.amax).any(|(p, q)| p != q));
        eprintln!("key {key}: ev same {evs}, counts {} {}", a.count, b.count);
        if let Some((x, y)) = bad {
            eprintln!(" twin {:?}\n kern {:?}", &a.entries[*x..*x + st], &b.entries[*y..*y + st]);
            let d = a.entries[*x + 1] as usize;
            eprintln!(" ev twin {:?} kern {:?}", &a.ev[d * 3..d * 3 + 3], &b.ev[d * 3..d * 3 + 3]);
            break;
        }
    }
}
