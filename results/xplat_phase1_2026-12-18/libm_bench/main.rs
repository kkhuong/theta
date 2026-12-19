// Speed of the C library's tanhf / log / exp / expm1 against the pinned libm crate's, on arguments like the leaf
// net's (|x| < 4) and DE-ICM's. Medians of 7 runs of N calls each; prints ns per call.
use std::hint::black_box;
use std::time::Instant;
fn med<F: FnMut() -> f64>(mut f: F) -> f64 { let mut v: Vec<f64> = (0..7).map(|_| f()).collect(); v.sort_by(f64::total_cmp); v[3] }
#[inline]
fn exp_det(y: f32) -> f32 {
    // e^y for 0 <= y <= 18 with + - * / and floor only (the same bits on every IEEE machine).
    let k = (y * std::f32::consts::LOG2_E + 0.5).floor();
    let r = (y - k * 0.693_145_751_953_125) - k * 1.428_606_765_330_187e-6;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (1.0 / 6.0 + r * (1.0 / 24.0 + r * (1.0 / 120.0 + r * (1.0 / 720.0))))));
    p * f32::from_bits(((k as i32 + 127) as u32) << 23)
}
#[inline]
fn tanh_det(x: f32) -> f32 {
    let a = x.abs().min(9.0);
    let e = exp_det(2.0 * a);
    let t = 1.0 - 2.0 / (e + 1.0);
    t.copysign(x)
}
fn main() {
    const N: usize = 4_000_000;
    let xs32: Vec<f32> = (0..N).map(|i| ((i as f32 * 0.6180339) % 8.0) - 4.0).collect();
    let xs64: Vec<f64> = (0..N).map(|i| ((i as f64 * 0.6180339887) % 30.0) - 25.0).collect();
    let pos64: Vec<f64> = (0..N).map(|i| 0.05 + (i as f64 * 0.6180339887) % 20.0).collect();
    macro_rules! t { ($name:expr, $xs:expr, $f:expr) => {{
        let ns = med(|| { let t = Instant::now(); let mut s = 0.0f64; for &x in $xs.iter() { s += $f(black_box(x)) as f64; } black_box(s); t.elapsed().as_secs_f64() * 1e9 / N as f64 });
        println!("{:24} {:6.2} ns/call", $name, ns); ns }}; }
    let a = t!("std tanhf", xs32, f32::tanh); let b = t!("libm tanhf", xs32, libm::tanhf); println!("  ratio {:.2}", b / a);
    let c = t!("libm tanh f64 as f32", xs32, |x: f32| libm::tanh(x as f64) as f32); println!("  ratio {:.2}", c / a);
    let e = t!("1-2/(libm expf(2x)+1)", xs32, |x: f32| { let e = libm::expf(2.0 * x); 1.0 - 2.0 / (e + 1.0) }); println!("  ratio {:.2}", e / a);
    let f = t!("expm1f form", xs32, |x: f32| { let e = libm::expm1f(2.0 * x); e / (e + 2.0) }); println!("  ratio {:.2}", f / a);
    let g = t!("tanh_det", xs32, tanh_det); println!("  ratio {:.2}", g / a);
    let mut worst = 0.0f64; for i in 0..2_000_000 { let x = -10.0 + i as f32 * 1e-5; let d = (tanh_det(x) as f64 - (x as f64).tanh()).abs(); if d > worst { worst = d; } } println!("tanh_det max abs error {worst:.2e}");
    // Throughput over arrays of 16 (forward_rows' shape): out[i] = f(in[i]).
    let thr = |name: &str, f: &dyn Fn(&[f32; 16]) -> [f32; 16]| { let ns = med(|| { let t = Instant::now(); let mut acc = 0.0f32; for c in xs32.chunks_exact(16) { let a: [f32; 16] = c.try_into().unwrap(); let o = f(black_box(&a)); acc += o[3]; } black_box(acc); t.elapsed().as_secs_f64() * 1e9 / N as f64 }); println!("{:24} {:6.2} ns/value (rows of 16)", name, ns); ns };
    let a16 = thr("std tanhf map", &|a| a.map(f32::tanh));
    let b16 = thr("libm tanhf map", &|a| a.map(libm::tanhf)); println!("  ratio {:.2}", b16 / a16);
    let c16 = thr("tanh_det map", &|a| a.map(tanh_det)); println!("  ratio {:.2}", c16 / a16);
    let a = t!("std ln (f64)", pos64, f64::ln); let b = t!("libm log", pos64, libm::log); println!("  ratio {:.2}", b / a);
    let a = t!("std exp (f64)", xs64, f64::exp); let b = t!("libm exp", xs64, libm::exp); println!("  ratio {:.2}", b / a);
    let a = t!("std exp_m1 (f64)", xs64, f64::exp_m1); let b = t!("libm expm1", xs64, libm::expm1); println!("  ratio {:.2}", b / a);
    let mut diff = 0; for &x in &xs32 { if x.tanh().to_bits() != libm::tanhf(x).to_bits() { diff += 1; } } println!("tanhf last-bit differences: {diff} of {N}");
    let mut diff = 0; for &x in &pos64 { if x.ln().to_bits() != libm::log(x).to_bits() { diff += 1; } } println!("log last-bit differences: {diff} of {N}");
}
