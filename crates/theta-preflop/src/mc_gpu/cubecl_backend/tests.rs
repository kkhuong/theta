//! The CubeCL kernel against the safe twin and the CPU engine. A machine without a CubeCL device skips them, unless
//! `THETA_GPU_TEST=1` (the CI sets it, as the postflop kernel's tests do: a missing adapter then fails).

use super::*;
use crate::mc_gpu::accuracy;
use crate::mc_gpu::tests::{
    device_every_sampling_mode, device_full_log_is_a_fault, device_log_is_the_twins,
    device_runs_are_the_twins, plan_of,
};

fn backend() -> Option<CubeclBackend> {
    match CubeclBackend::new() {
        Ok(b) => {
            eprintln!("preflop mc kernel on {}", b.name());
            Some(b)
        }
        Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => {
            panic!("THETA_GPU_TEST=1 and no CubeCL device: {e}")
        }
        Err(e) => {
            eprintln!("no CubeCL device ({e}); skipping");
            None
        }
    }
}

#[test]
fn the_log_is_the_twins() {
    if let Some(mut cube) = backend() {
        device_log_is_the_twins(&mut cube);
    }
}

#[test]
fn every_sampling_mode_matches_the_twin() {
    if let Some(mut cube) = backend() {
        device_every_sampling_mode(&mut cube);
    }
}

#[test]
fn a_full_log_is_a_fault() {
    if let Some(mut cube) = backend() {
        device_full_log_is_a_fault(&mut cube);
    }
}

#[test]
fn a_run_on_the_kernel_is_the_twins_and_the_cpus_spread() {
    if let Some(mut cube) = backend() {
        device_runs_are_the_twins(&mut cube);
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
        let launch = Launch {
            key: [key, 77],
            deals: 1024,
            capacity: 100_000,
        };
        let a = crate::mc_gpu::reference::run(&plan, &snap, &launch);
        let b = cube.run(&plan, &snap, &launch).unwrap();
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        let evs = bits(&a.ev) == bits(&b.ev);
        let (ca, cb) = (
            crate::mc_gpu::canonical(&plan, &a),
            crate::mc_gpu::canonical(&plan, &b),
        );
        let st = plan.stride();
        let bad = ca.iter().zip(&cb).find(|(x, y)| {
            a.entries[**x..**x + st][..3 + 2 * plan.amax]
                .iter()
                .zip(&b.entries[**y..**y + st])
                .take(3 + plan.amax)
                .any(|(p, q)| p != q)
        });
        eprintln!("key {key}: ev same {evs}, counts {} {}", a.count, b.count);
        if let Some((x, y)) = bad {
            eprintln!(
                " twin {:?}\n kern {:?}",
                &a.entries[*x..*x + st],
                &b.entries[*y..*y + st]
            );
            let d = a.entries[*x + 1] as usize;
            eprintln!(
                " ev twin {:?} kern {:?}",
                &a.ev[d * 3..d * 3 + 3],
                &b.ev[d * 3..d * 3 + 3]
            );
            break;
        }
    }
}
