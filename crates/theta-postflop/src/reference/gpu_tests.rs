//! The GPU kernels' strategies judged by the reference (results/reference_solver_2026-12-23): the same checks as the CPU
//! walks, on every GPU kernel this build has and this machine runs (Metal on a Mac, CubeCL on lavapipe or an NVIDIA
//! GPU). Skipped with a note where there is no device; with `THETA_GPU_TEST=1` a missing CubeCL device fails.
//!
//!   cargo test -p theta-postflop --profile fast-test --features "gpu reference" --lib reference::gpu_tests -- --nocapture   (Mac)
//!   THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features "gpu-cubecl reference" --lib reference::gpu_tests -- --nocapture

use theta_runtime::error::Error;
use super::checks::*;
use super::checks3::*;
use crate::gpu_check;

/// f32 bar of a GPU answer against the reference (share of the pot): the GPU's strategies are f32 and its sums are
/// accumulated in different orders, but the engine's own f64 readers and the reference see the same strategy, so the
/// agreement bars are the CPU's; the accuracy targets below are what 300 f32 iterations reach.
fn spots() -> Vec<(String, Spot, f64)> {
    vec![
        (
            "river 1".into(),
            Spot::random(1, Street::River, Lock::None),
            0.004,
        ),
        (
            "river 2".into(),
            Spot::random(2, Street::River, Lock::None),
            0.004,
        ),
        (
            "river 3 (rake)".into(),
            Spot::random(3, Street::River, Lock::None),
            0.004,
        ),
        (
            "river fold-lock".into(),
            Spot::random(21, Street::River, Lock::FoldAtStart),
            0.004,
        ),
        (
            "turn 1".into(),
            Spot::random(41, Street::Turn, Lock::None),
            0.01,
        ),
        (
            "nodelock repro (zero reach)".into(),
            Spot::repro(Lock::ReproRow),
            0.001,
        ),
        (
            "narrow low-SPR turn 8 (zero reach)".into(),
            Spot::random_narrow(8, Lock::ReproRow),
            0.002,
        ),
    ]
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn every_gpu_kernel_against_the_reference() {
    let kernels = gpu_check::kernels();
    #[cfg(feature = "gpu-cubecl")]
    if let Ok((_, info)) = crate::gpu_cubecl::device() {
        eprintln!(
            "CubeCL device: {} / {} (software: {})",
            info.runtime, info.name, info.software
        );
    }
    let strict = theta_runtime::environment::GPU_TEST.on();
    let mut failures = vec![];
    for (label, spot, target) in spots() {
        for (name, run) in &kernels {
            let mut g = spot.game(true);
            g.unpark_last_iterate();
            g.settle();
            assert!(
                spot.apply_lock(&mut g) || spot.lock == Lock::None,
                "{label}: the lock was not applied"
            );
            let t = std::time::Instant::now();
            if let Err(e) = run(&mut g, 300) {
                eprintln!("{label}: {name} refused: {e}");
                if strict {
                    failures.push(format!("{label}: {name} refused: {e}"));
                }
                continue;
            }
            let secs = t.elapsed().as_secs_f64();
            let o = judge(&g, Walk::Gpu(name), 300);
            eprintln!(
                "{label:<36} {name:<20} ref {:.5} engine {:.5} f32 {:.5} ({:.4} % of the pot, {secs:.1}s)",
                o.reference, o.engine, o.engine_fast, o.reference / o.pot * 100.0
            );
            if let Err(e) = o.verdict(target) {
                failures.push(format!("{label}: {e}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

type Solve3 = Box<dyn Fn(&mut crate::multiway::solver::Game, u32) -> Result<(), Error>>;

fn solvers3() -> Vec<(String, Solve3)> {
    #[allow(unused_mut)]
    let mut v: Vec<(String, Solve3)> = vec![];
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    if crate::gpu::GpuSolver::available() {
        v.push((
            "metal 3-way".into(),
            Box::new(crate::gpu_multiway::solve_to),
        ));
    }
    #[cfg(feature = "gpu-cubecl")]
    for (rt, c) in crate::gpu_multiway_cubecl::test_clients() {
        // (`THETA_GPU3_DF=0`: compensated f32, which needs no probe.)
        if let Some(why) = crate::gpu_df_cube::df_refusal(&c).filter(|_| !crate::gpu_multiway_cubecl::df_off()) {
            eprintln!("CubeCL {rt}: refused by the 3-way solver, skipped: {why}");
            continue;
        }
        v.push((
            format!("cubecl 3-way ({rt})"),
            Box::new(move |g, it| crate::gpu_multiway_cubecl::solve_to(c.clone(), g, it)),
        ));
    }
    if v.is_empty() {
        eprintln!("no 3-way GPU: skipped");
    }
    v
}

#[test]
#[cfg_attr(miri, ignore = "GPU driver")]
fn every_3way_gpu_kernel_against_the_reference() {
    use crate::multiway::showdown::Kind;
    let spots = vec![
        (
            "river 1".to_string(),
            Spot3::random(1, Street3::River, Lock3::None),
            0.01,
        ),
        (
            "river 3".to_string(),
            Spot3::random(3, Street3::River, Lock3::None),
            0.01,
        ),
        (
            "zero-reach river".to_string(),
            Spot3::river_repro(Lock3::None),
            0.006,
        ),
        (
            "zero-reach river, lock".to_string(),
            Spot3::river_repro(Lock3::CheckAfterOne),
            0.006,
        ),
    ];
    let mut failures = vec![];
    for (name, solve) in solvers3() {
        for (label, spot, target) in &spots {
            let mut g = spot.game(Kind::Fast).unwrap();
            spot.apply_lock(&mut g);
            if spot.lock == Lock3::CheckAfterOne {
                // The lock comes after one free iteration (as on the CPU): the GPU solve continues from there.
                g.iterate();
                assert!(spot.apply_lock(&mut g), "{label}: the lock was not applied");
            }
            if let Err(e) = solve(&mut g, 400) {
                eprintln!("{label}: {name} refused: {e}");
                // Only the locked spot may be refused (a kernel without nodelocks).
                if spot.lock == Lock3::None {
                    failures.push(format!("{label}: {name} refused: {e}"));
                }
                continue;
            }
            match judge3(
                spot,
                &g,
                Path3 {
                    algorithm: crate::multiway::solver::Algorithm::Dcfr,
                    kind: Kind::Fast,
                },
                400,
            ) {
                Ok(o) => {
                    eprintln!(
                        "{label:<26} {name:<22} reference gains {:.3?} engine {:.3?} (pot {})",
                        o.gain_reference, o.gain_engine, o.pot
                    );
                    if let Err(e) = o.verdict(*target) {
                        failures.push(format!("{label} on {name}: {e}"));
                    }
                }
                Err(e) => failures.push(format!("{label} on {name}: {e}")),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
