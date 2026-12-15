//! Single-thread timings of the per-decision loops: scalar (auto-vectorised) vs restructured
//! scalar vs explicit SIMD (`theta_postflop::simd`). Minimum of 41 interleaved repeats, ns per call.
//!
//!   cargo run --release -p theta-postflop --example simd_bench

use std::hint::black_box;
use std::time::Instant;

use theta_postflop::simd::*;

fn data(len: usize, seed: u64) -> Vec<f32> {
    let mut s = seed;
    (0..len)
        .map(|_| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 1000.0
        })
        .collect()
}

fn time(f: &mut dyn FnMut(), calls: usize) -> f64 {
    let t = Instant::now();
    for _ in 0..calls {
        f();
    }
    t.elapsed().as_nanos() as f64 / calls as f64
}

fn main() {
    let reps = 41;
    println!("case\tscalar_ns\tfused_ns\tsimd_ns\tsimd/scalar");
    for &(n_act, n) in &[(2usize, 333usize), (3, 432), (4, 432), (3, 1081)] {
        let r = data(n_act * n, 1);
        let (cv, v) = (data(n, 2), data(n, 3));
        let mut out = vec![0.0f32; r.len()];
        let mut den = vec![0.0f32; n];
        let calls = 2_000_000 / (n_act * n);
        let mut m = [vec![], vec![], vec![]];
        let mut u = [vec![], vec![]];
        let mut s = [vec![], vec![]];
        let mut x = r.clone();
        for _ in 0..reps {
            m[0].push(time(&mut || regret_match_ref(black_box(&r), n, &mut den, black_box(&mut out)), calls));
            m[1].push(time(&mut || regret_match_fused(black_box(&r), n, &mut den, black_box(&mut out)), calls));
            m[2].push(time(&mut || regret_match_simd(black_box(&r), n, &mut den, black_box(&mut out)), calls));
            // The update keeps values bounded: pos/neg < 1 and a bounded increment.
            u[0].push(time(&mut || for row in x.chunks_exact_mut(n) { regret_update_ref(black_box(row), &cv, &v, 0.9, 0.5) }, calls));
            u[1].push(time(&mut || for row in x.chunks_exact_mut(n) { regret_update_simd(black_box(row), &cv, &v, 0.9, 0.5) }, calls));
            s[0].push(time(&mut || strat_update_ref(black_box(&mut x), &r, 0.9), calls));
            s[1].push(time(&mut || strat_update_simd(black_box(&mut x), &r, 0.9), calls));
        }
        // Minimum over interleaved repeats: the least disturbed run on a shared machine.
        let med = |v: &mut Vec<f64>| v.iter().cloned().fold(f64::MAX, f64::min);
        let (a, b, c) = (med(&mut m[0]), med(&mut m[1]), med(&mut m[2]));
        println!("regret_match {n_act}x{n}\t{a:.0}\t{b:.0}\t{c:.0}\t{:.2}", c / a);
        let (a, c) = (med(&mut u[0]), med(&mut u[1]));
        println!("regret_update {n_act}x{n}\t{a:.0}\t-\t{c:.0}\t{:.2}", c / a);
        let (a, c) = (med(&mut s[0]), med(&mut s[1]));
        println!("strat_update {n_act}x{n}\t{a:.0}\t-\t{c:.0}\t{:.2}", c / a);
    }
}
