//! The CubeCL kernel against the safe twin and the CPU engine. A machine without a CubeCL device skips them, unless
//! `THETA_GPU_TEST=1` (the CI sets it, as the postflop kernel's tests do: a missing adapter then fails).

use super::*;
use crate::mc_gpu::tests::{
    device_dropped_launch_is_no_result, device_every_sampling_mode, device_full_log_is_a_fault,
    device_log_is_the_twins, device_runs_are_the_twins,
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
fn a_dropped_launch_is_no_result() {
    if let Some(mut cube) = backend() {
        device_dropped_launch_is_no_result(&mut cube);
    }
}
