use std::hint::black_box;
use std::time::Instant;
fn main() {
    let xs: Vec<f64> = (0..4096).map(|i| -(i as f64) * 0.003 - 1e-3).collect();
    for round in 0..3 {
        let t = Instant::now(); let mut s = 0.0;
        for _ in 0..2000 { for &x in &xs { s += black_box(x).exp() + (black_box(x)).exp_m1(); } }
        let a = t.elapsed();
        let t = Instant::now(); let mut s2 = 0.0;
        for _ in 0..2000 { for &x in &xs { s2 += libm::exp(black_box(x)) + libm::expm1(black_box(x)); } }
        let b = t.elapsed();
        let mut diff = 0; let mut diff1 = 0;
        for &x in &xs { if x.exp().to_bits() != libm::exp(x).to_bits() { diff += 1 } if x.exp_m1().to_bits() != libm::expm1(x).to_bits() { diff1 += 1 } }
        println!("round {round}: std {:?} libm {:?} ratio {:.2}; bits differ exp {diff}/4096 expm1 {diff1}/4096 ({s} {s2})", a, b, b.as_secs_f64()/a.as_secs_f64());
    }
}
