use super::{dither, dither_seed, exact_dither_from_env, sr16_exact, sr_fill_u16};

const N: u64 = 1 << 24;

/// Sum of `floor(v + k / 2^24)` over every k in [0, 2^24), with v = x f taken exactly (f64 holds the 48-bit
/// product): what an unbiased rounding with the dither's 24 bits must give, as i64.
fn want(x: f32, f: f32) -> i64 {
    let v = x as f64 * f as f64;
    let fl = v.floor();
    let c = (N as f64 * (1.0 - (v - fl))).ceil() as i64; // smallest k that steps up
    N as i64 * fl as i64 + (N as i64 - c).max(0)
}

/// BUGS.md row 7: over all 2^24 dither values, `sr16_exact` gives each code with exactly the probability the
/// true product calls for (to the dither's 24 bits); the default's f32 sum `(x f + u).floor()` keeps only 8-9 bits
/// of `u` near the top of a row and steps up too often (about 1/512 of a code on average up there).
#[test]
#[cfg_attr(miri, ignore = "2^24 roundings per case")]
fn exact_rounding_is_unbiased_over_every_dither_value() {
    // (value, row scale, signed row): u16 sums use 65535 / scale, i16 regrets 32767 / scale.
    let cases: [(f32, f32, bool); 10] = [
        (999.987_6, 1000.0, false),  // ~65534.2 codes
        (610.367_3, 1000.0, false),  // ~40000.6
        (0.123_456_7, 0.13, false),  // ~62236
        (17.351_2, 1000.0, false),   // ~1137.1
        (0.057_31, 1000.0, false),   // ~3.76
        (0.004_99, 1000.0, false),   // ~0.33
        (-376.811_1, 400.0, true),   // ~-30868.4
        (123.456_7, 130.0, true),    // ~31117.3
        (-0.012_3, 1000.0, true),    // ~-0.40
        (2.5e-3, 3.3e-3, false),     // ~49647.7
    ];
    let mut worst_old = 0.0f64;
    for (x, scale, signed) in cases {
        let f = if signed { 32767.0 / scale } else { 65535.0 / scale };
        let (mut new, mut old) = (0i64, 0i64);
        for k in 0..N {
            let u = k as f32 * (1.0 / N as f32);
            new += sr16_exact(x, f, u) as i64;
            old += (x * f + u).floor() as i64;
        }
        let w = want(x, f);
        let y = (x * f).abs();
        if y >= 1.0 {
            assert_eq!(new, w, "x {x} f {f}: exact rounding off by {} of 2^24", new - w);
        } else {
            assert!((new - w).abs() <= 2, "x {x} f {f}: exact rounding off by {} of 2^24", new - w);
        }
        worst_old = worst_old.max((old - w) as f64 / N as f64);
    }
    // The default's bias, as measured here: at least 1/1024 of a code on the cases near the row's top.
    assert!(worst_old > 1.0 / 1024.0, "the f32 sum's bias went away? worst {worst_old}");
}

/// The same through a whole row as `store_strat` rounds it (`sr_fill_u16`, the row's own seed): 2^22 entries of
/// one value at ~40000.6 codes, mean code against the exact product. Exact: within 5 standard errors (0.0012);
/// the default f32 sum: above by 0.003 (its 1/512 plus the product's rounding to 1/256).
#[test]
#[cfg_attr(miri, ignore = "4 million entries")]
fn a_row_mean_is_the_true_value_with_exact_rounding() {
    let scale = 1000.0f32;
    let x = 610.367_3f32;
    let mut src = vec![x; 1 << 22];
    src[0] = scale;
    let enc = u16::MAX as f32 / scale;
    let seed = dither_seed(scale, &src);
    let v = x as f64 * enc as f64;
    let mut dst = vec![0u16; src.len()];
    let mean = |d: &[u16]| d[1..].iter().map(|&c| c as f64).sum::<f64>() / (d.len() - 1) as f64;
    sr_fill_u16(&mut dst, &src, enc, seed, true);
    let exact = mean(&dst) - v;
    sr_fill_u16(&mut dst, &src, enc, seed, false);
    let old = mean(&dst) - v;
    assert!(exact.abs() < 0.0012, "exact rounding: mean off by {exact}");
    assert!(old > 0.002, "default rounding: mean off by {old} (expected about +0.003)");
    // Each exact code is the helper's.
    sr_fill_u16(&mut dst, &src, enc, seed, true);
    for i in [0usize, 1, 2, 1000, src.len() - 1] {
        assert_eq!(dst[i], sr16_exact(src[i], enc, dither(seed, i)).clamp(0.0, 65535.0) as u16);
    }
}

#[test]
fn the_setting_is_off_unless_asked_for() {
    for off in [None, Some(""), Some("0"), Some("off"), Some("bogus")] {
        assert!(!exact_dither_from_env(off), "{off:?}");
    }
    for on in ["1", "on", "true", "exact", " exact "] {
        assert!(exact_dither_from_env(Some(on)), "{on}");
    }
}
