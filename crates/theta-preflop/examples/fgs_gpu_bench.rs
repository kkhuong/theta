//! E20b's microbenchmarks (results/fgs_gpu_2026-12-24): ICM states and FGS's threshold step on the CubeCL device against
//! one CPU core. `cargo run --release --features gpu-cubecl[-cuda] --example fgs_gpu_bench`; `THETA_CUBECL_RUNTIME`
//! picks the runtime. `small`: a smoke run; `thresholds`: without ICM. Hands: blinds 1000/2000, BB ante 1bb posted first, from the stack; stacks 6-25bb.

use std::time::Instant;
use theta_preflop::fgs::gpu::{cubecl_backend::CubeclBackend, threshold_probe, Precision};

fn main() {
    let small = std::env::args().any(|a| a == "small");
    let thresholds = std::env::args().any(|a| a == "thresholds");
    for precision in [Precision::F64, Precision::DoubleFloat] {
        let device = match CubeclBackend::new(precision) {
            Ok(d) => d,
            Err(e) => {
                println!("{precision:?}: refused ({e})");
                continue;
            }
        };
        println!("device {}", device.label());
        println!("ICM: precision players states cpu_core_us device_us_with_transfers device_us_kernel largest_gap");
        let payouts = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0];
        for n in if thresholds { vec![] } else { vec![6usize, 9] } {
            for count in if small {
                vec![1000]
            } else {
                vec![1_000, 30_000, 300_000]
            } {
                let states: Vec<Vec<f64>> = (0..count)
                    .map(|k| {
                        (0..n)
                            .map(|i| {
                                12_000.0 + ((k * 37 + i * 1009) % 40_000) as f64 + k as f64 / 1024.0
                            })
                            .collect()
                    })
                    .collect();
                let flat: Vec<f64> = states.iter().flatten().copied().collect();
                let t = Instant::now();
                let cpu = theta_preflop::equity::icm_many(&states, &payouts[..n]);
                let core = t.elapsed().as_secs_f64();
                let (got, kernel, all) = device.icm_states(n, &flat, &payouts[..n]).unwrap();
                let gap = cpu
                    .iter()
                    .flatten()
                    .zip(&got)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f64::max);
                let us = 1e6 / count as f64;
                println!(
                    "ICM {precision:?} {n} {count} {:.3} {:.4} {:.4} {gap:.1e}",
                    core * us,
                    all * us,
                    kernel * us
                );
            }
        }
        println!("thresholds (50 rounds): precision players hands cpu_core_ms_per_hand device_ms_per_hand of_it_transfers cores_equal largest_gap");
        for n in [3usize, 6, 9] {
            for hands in if small {
                vec![64]
            } else {
                vec![128, 512, 2048, 8192]
            } {
                if n == 9 && hands > 4096 {
                    continue;
                }
                let (cpu, gpu, transfers, gap) = threshold_probe(n, hands, precision).unwrap();
                println!(
                    "THR {precision:?} {n} {hands} {:.4} {:.4} {:.4} {:.1} {gap:.1e}",
                    1e3 * cpu / hands as f64,
                    1e3 * gpu / hands as f64,
                    1e3 * transfers / hands as f64,
                    cpu / gpu
                );
            }
        }
    }
}
