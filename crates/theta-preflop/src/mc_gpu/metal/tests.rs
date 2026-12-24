//! The Metal kernel against the safe twin and the CPU engine: the same suite as the CubeCL kernel's. **Never run where it
//! was written** (no Mac): on a Mac, `THETA_GPU_TEST=1 cargo test -p theta-preflop --features gpu --lib mc_gpu::metal`
//! (results/preflop_mc_gpu_2026-12-23/README.md). A machine without a Metal device skips them unless `THETA_GPU_TEST=1`.

use super::*;
use crate::mc_gpu::tests::{
    device_dropped_launch_is_no_result, device_every_sampling_mode, device_full_log_is_a_fault,
    device_log_is_the_twins, device_runs_are_the_twins,
};

fn backend() -> Option<MetalBackend> {
    match MetalBackend::new() {
        Ok(b) => {
            eprintln!("preflop mc kernel on {}", b.name());
            Some(b)
        }
        Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => {
            panic!("THETA_GPU_TEST=1 and no Metal device: {e}")
        }
        Err(e) => {
            eprintln!("no Metal device ({e}); skipping");
            None
        }
    }
}

#[test]
fn metal_log_is_the_twins() {
    if let Some(mut m) = backend() {
        device_log_is_the_twins(&mut m);
    }
}

#[test]
fn metal_every_sampling_mode_matches_the_twin() {
    if let Some(mut m) = backend() {
        device_every_sampling_mode(&mut m);
    }
}

#[test]
fn metal_a_full_log_is_a_fault() {
    if let Some(mut m) = backend() {
        device_full_log_is_a_fault(&mut m);
    }
}

#[test]
fn metal_runs_are_the_twins_and_the_cpus_spread() {
    if let Some(mut m) = backend() {
        device_runs_are_the_twins(&mut m);
    }
}

#[test]
fn metal_a_dropped_launch_is_no_result() {
    if let Some(mut m) = backend() {
        device_dropped_launch_is_no_result(&mut m);
    }
}
