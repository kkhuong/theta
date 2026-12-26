use super::{dither_seed, near_fill_i16, sr16_exact, sr_fill_i16, sr_fill_u16};

/// `dither` as first written (a u64 to f32 conversion).
fn dither(seed: u64, i: usize) -> f32 {
    let z = seed
        .wrapping_add((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        .wrapping_mul(0xD1B5_4A32_D192_ED03);
    (z >> 40) as f32 * (1.0 / (1u64 << 24) as f32)
}

/// The vector forms of the 16-bit rows (`whole`, `dithers`) give the codes of the plain expressions
/// they replaced: random rows with zeros, NaN, infinities, subnormals and rows whose scale overflows the factor.
#[test]
fn row_fills_give_the_plain_codes() {
    let mut s = 0x16b1_u64;
    let mut next = move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        s >> 32
    };
    for case in 0..if cfg!(miri) { 20 } else { 4000 } {
        let n = (next() % 70) as usize;
        let size = [1.0f32, 1e-3, 1e30, 1e-39, 3e-45][(next() % 5) as usize];
        let odd = case % 3 == 0;
        let src: Vec<f32> = (0..n)
            .map(|_| match next() % 40 {
                0 if odd => f32::NAN,
                1 if odd => f32::INFINITY,
                2 if odd => f32::NEG_INFINITY,
                3 if odd => -f32::NAN,
                4..=9 => 0.0,
                _ => (next() as f32 / (1u64 << 31) as f32 - 1.0) * size,
            })
            .collect();
        let abs = src.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let max = src.iter().fold(0.0f32, |m, &x| m.max(x));
        assert_eq!(crate::solver::fast_no_reach(&src), max == 0.0);
        let seed = dither_seed(abs, &src);
        for (scale, top) in [(abs, 32767.0f32), (max, 65535.0)] {
            let enc = if scale > 0.0 { top / scale } else { 0.0 };
            for i in 0..n {
                assert_eq!(super::dither(seed, i).to_bits(), dither(seed, i).to_bits());
            }
            let (mut i, mut u) = (vec![7i16; n], vec![7u16; n]);
            near_fill_i16(&mut i, &src, enc);
            let want: Vec<i16> = src.iter().map(|&x| (x * enc).round() as i16).collect();
            assert_eq!(i, want, "nearest, {src:?}");
            for exact in [false, true] {
                let y = |j: usize, x: f32| {
                    if exact {
                        sr16_exact(x, enc, dither(seed, j))
                    } else {
                        (x * enc + dither(seed, j)).floor()
                    }
                };
                sr_fill_i16(&mut i, &src, enc, seed, exact);
                let want: Vec<i16> = src
                    .iter()
                    .enumerate()
                    .map(|(j, &x)| y(j, x) as i16)
                    .collect();
                assert_eq!(i, want, "i16, exact {exact}, {src:?}");
                sr_fill_u16(&mut u, &src, enc, seed, exact);
                let want: Vec<u16> = src
                    .iter()
                    .enumerate()
                    .map(|(j, &x)| y(j, x) as u16)
                    .collect();
                assert_eq!(u, want, "u16, exact {exact}, {src:?}");
            }
        }
    }
}

/// `no_reach`: a lone reach at any place of a row counts, however small; NaN, zeros of both signs and an empty row do not.
#[test]
fn a_lone_reach_is_seen_anywhere_in_a_row() {
    let empty = crate::solver::fast_no_reach;
    for n in 0..100 {
        let mut row = vec![0.0f32; n];
        assert!(empty(&row));
        for i in 0..n {
            for x in [1.0, f32::from_bits(1)] {
                row[i] = x;
                assert!(!empty(&row), "{x} at {i} of {n}");
            }
            for x in [f32::NAN, -0.0] {
                row[i] = x;
                assert!(empty(&row), "{x} at {i} of {n}");
            }
        }
    }
}
