//! ns per entry of the compact storage's 8-bit codec (`theta_postflop::fp8`): encode and decode of a river-sized row
//! (3 actions x 700 hands, or `FP8_BENCH_N`), one thread. A guide for the codec's own speed, not a benchmark of record.
//!
//!   cargo run --release -p theta-postflop --example fp8_bench
use std::time::Instant;
use theta_postflop::fp8;

fn main() {
    // FP8_BENCH_N: hands per row (default 700; an odd count puts every other action row in the middle of a word).
    let n: usize = std::env::var("FP8_BENCH_N").ok().and_then(|v| v.parse().ok()).unwrap_or(700);
    let len = 3 * n;
    let rows: Vec<Vec<f32>> = (0..64).map(|r| (0..len).map(|i| (((i * 7919 + r * 104729) % 1009) as f32).powf(1.3) * if i % 5 == 0 { 0.0 } else { 1.0 }).collect()).collect();
    let mut words = vec![0i16; fp8::words(len)];
    let mut out = vec![0f32; len];
    let reps = 20_000;
    let t = Instant::now();
    let mut acc = 0f32;
    for k in 0..reps {
        acc += fp8::encode_words(&rows[k % 64], n, &mut words);
    }
    let enc = t.elapsed().as_secs_f64() / (reps * len) as f64 * 1e9;
    let mut codes = vec![0u8; len];
    let t = Instant::now();
    for k in 0..reps {
        acc += fp8::encode_unguarded(&rows[k % 64], &mut codes);
    }
    let unguarded = t.elapsed().as_secs_f64() / (reps * len) as f64 * 1e9;
    let t = Instant::now();
    for k in 0..reps {
        acc += fp8::encode(&rows[k % 64], n, &mut codes);
    }
    let guarded = t.elapsed().as_secs_f64() / (reps * len) as f64 * 1e9;
    let t = Instant::now();
    for k in 0..reps {
        fp8::pack(&codes, &mut words);
        acc += words[k % words.len()] as f32;
    }
    let pack = t.elapsed().as_secs_f64() / (reps * len) as f64 * 1e9;
    println!("unguarded {unguarded:.3} guarded {guarded:.3} pack {pack:.3}");
    let t = Instant::now();
    for k in 0..reps {
        fp8::decode_words(&words, 1.0 + k as f32, &mut out);
        acc += out[k % len];
    }
    let dec = t.elapsed().as_secs_f64() / (reps * len) as f64 * 1e9;
    println!("encode {enc:.3} ns/entry, decode {dec:.3} ns/entry ({acc})");
}
