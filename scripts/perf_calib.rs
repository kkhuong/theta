// The calibration workload of the CI speed check (scripts/perf-ci.sh, .github/workflows/perf.yml, docs/PLATFORMS.md
// "Speed regressions in CI"). A fixed piece of CPU and memory work that does not depend on theta's code: the CI job
// divides each solve's time by this program's time measured in the same job, so a slower or busier runner moves both
// and the ratio stays put, while a slower theta moves only the solve.
//
//   rustc --edition 2021 -C opt-level=3 -C codegen-units=1 scripts/perf_calib.rs -o perf_calib
//   ./perf_calib            -> "SINGLE_S<TAB>MULTI_S" (best of 3 each)
//
// The mix: a dependent integer + floating-point chain (latency), a vectorisable regret-matching-like pass over 4 MB
// (cache, SIMD) and a streaming pass over 64 MB (memory bandwidth). SINGLE runs it on one thread; MULTI runs one copy
// per logical CPU at once (std::thread::available_parallelism), the way theta's solves use every core.
// Kept to the standard library and compiled with plain rustc, so it builds on every CI runner in a second.
use std::hint::black_box;
use std::time::Instant;

const CHAIN: u64 = 60_000_000;
const SMALL: usize = 1 << 20; // f32s: 4 MB
const SMALL_PASSES: usize = 120;
const BIG: usize = 1 << 24; // f32s: 64 MB
const BIG_PASSES: usize = 4;

fn chain(seed: u64) -> f64 {
    let mut x = seed | 1;
    let mut f = 1.0f64;
    let mut acc = 0.0f64;
    for _ in 0..CHAIN {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        f = f * 0.999_999 + (x >> 40) as f64 * 1e-9;
        acc += f;
    }
    acc + (x & 0xff) as f64
}

// r += v - s * total; s = max(r, 0) / sum(max(r, 0)) (the shape of a CFR regret update and regret matching).
fn regret_pass(r: &mut [f32], s: &mut [f32], v: &[f32]) -> f32 {
    let mut total = 0.0f32;
    for _ in 0..SMALL_PASSES {
        let t = black_box(total) * 1e-7;
        let mut sum = 0.0f32;
        for ((ri, si), vi) in r.iter_mut().zip(s.iter_mut()).zip(v) {
            *ri += *vi - *si * t;
            *si = ri.max(0.0);
            sum += *si;
        }
        let inv = if sum > 0.0 { 1.0 / sum } else { 0.0 };
        for si in s.iter_mut() {
            *si *= inv;
        }
        total = sum;
    }
    total
}

fn stream(a: &mut [f32]) -> f32 {
    let mut acc = 0.0f32;
    for p in 0..BIG_PASSES {
        let k = 1.0 + p as f32 * 1e-6;
        for x in a.iter_mut() {
            *x = *x * k + 1e-7;
        }
        acc += a[black_box(p * 4099) % a.len()];
    }
    acc
}

fn work(seed: u64) -> f64 {
    let v: Vec<f32> = (0..SMALL).map(|i| ((i * 2654435761 + seed as usize) % 1000) as f32 * 1e-3 - 0.5).collect();
    let mut r = vec![0.0f32; SMALL];
    let mut s = vec![1.0 / SMALL as f32; SMALL];
    let mut big = vec![1.0f32; BIG];
    let a = chain(black_box(seed));
    let b = regret_pass(black_box(&mut r), black_box(&mut s), black_box(&v));
    let c = stream(black_box(&mut big));
    a + b as f64 + c as f64
}

fn time<F: Fn() -> f64>(f: F) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        black_box(f());
        best = best.min(t.elapsed().as_secs_f64());
    }
    best
}

fn main() {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let single = time(|| work(7));
    let multi = time(|| {
        let hs: Vec<_> = (0..threads).map(|i| std::thread::spawn(move || work(7 + i as u64))).collect();
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    println!("{single:.4}\t{multi:.4}");
}
