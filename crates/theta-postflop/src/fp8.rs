//! 8-bit regrets for the compact storage's river decisions (`tree::build_compact`, speed pass 2026-12-17,
//! results/speed_pass_2026-12-17/README.md).
//!
//! A row (one decision's `actions x hands` regrets, all at or above 0: the compact storage solves with DCFR+, whose
//! regrets are clipped at 0) is stored as one f32 scale and one byte per entry. Code 0 is 0; code `c` in 1..=255 is
//! `scale x 2^(e - 15) x (1 + m / 16)` with `e = (c - 1) / 16` and `m = (c - 1) % 16`: 16 binades of 16 linear steps,
//! a floating-point number with 4 exponent and 4 mantissa bits. The scale maps the row's largest regret to the top
//! code (1.875), so each entry keeps 4 significant bits (a step of 3.1-6.3 % of its value) down to 2^-15 of the row's
//! largest, and the codes below that round to 0 or the smallest code.
//!
//! Rounding is stochastic and unbiased (the expected decoded value is the exact one, as in GTOpen's 16-bit arenas and
//! theta's `THETA_STOCHASTIC_ROUNDING`): round-to-nearest would drop the small late regret updates (measured for
//! 16-bit storage in results/stochastic_rounding_2026-12-14). The random bits are a hash of the row's own numbers and
//! the entry's index, so a solve gives the same bits on any thread count. Encoding works on the f32's bits: adding a
//! uniform 19-bit number below the 4 kept mantissa bits and truncating rounds up with probability equal to the
//! dropped fraction, and a carry moves into the next binade, which is the next code.
//!
//! Safe code only; the reference decoder (`decode_ref`, from the definition with `exp2`) checks the table in tests.

/// The top code's value in scale units (`scale = row max / TOP`).
pub const TOP: f32 = 1.875;
/// The smallest nonzero code's value in scale units (2^-15).
pub const MIN: f32 = 1.0 / 32768.0;
/// Biased f32 exponent field of `MIN` (127 - 15), times 16 (the 4 mantissa bits kept).
const BASE: u32 = (127 - 15) << 4;

/// Value of each code in scale units.
pub static TABLE: [f32; 256] = table();

const fn table() -> [f32; 256] {
    let mut t = [0.0f32; 256];
    let mut c = 1;
    while c < 256 {
        let e = ((c - 1) >> 4) as u32; // 0..=15
        let m = ((c - 1) & 15) as u32;
        // 2^(e - 15) x (1 + m / 16) as an f32 built from its bits: exponent field 112 + e, mantissa m << 19.
        t[c] = f32::from_bits(((112 + e) << 23) | (m << 19));
        c += 1;
    }
    t
}

/// The definition, for tests: `2^(e - 15) x (1 + m / 16)`.
pub fn decode_ref(c: u8) -> f32 {
    if c == 0 {
        return 0.0;
    }
    let e = ((c - 1) >> 4) as i32;
    let m = ((c - 1) & 15) as f32;
    ((e - 15) as f32).exp2() * (1.0 + m / 16.0)
}

/// A row's random seed: from its length, its scale and its first and last values (they change every iteration), so
/// the same row state always draws the same numbers.
#[inline]
fn seed_of(scale: f32, src: &[f32]) -> u64 {
    let a = src.first().map_or(0, |x| x.to_bits()) as u64;
    let b = src.last().map_or(0, |x| x.to_bits()) as u64;
    let mut z = (scale.to_bits() as u64) << 32 ^ a ^ b.rotate_left(17) ^ (src.len() as u64).rotate_left(41) ^ 0xA076_1D64_78BD_642F;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^ (z >> 27)
}

/// 32 uniform random bits for entry `i` of a row: a 32-bit multiply-xorshift hash of the row's seed and the index
/// (32-bit multiplies, so the encoding loop vectorises).
#[inline]
fn bits(seed: u64, i: usize) -> u32 {
    let mut z = (seed as u32) ^ (i as u32).wrapping_mul(0x9E37_79B9) ^ ((seed >> 32) as u32).rotate_left(i as u32 & 31);
    z = (z ^ (z >> 16)).wrapping_mul(0x85EB_CA6B);
    z = (z ^ (z >> 13)).wrapping_mul(0xC2B2_AE35);
    z ^ (z >> 16)
}

/// Encode one value `x` (in scale units, at least 0) with the random number `r`. Branch-free, so a row's loop
/// vectorises.
#[inline]
pub fn encode_one(x: f32, r: u32) -> u8 {
    // NaN and negatives are 0.
    let x = if x > 0.0 { x } else { 0.0 };
    // At or above the smallest code: stochastic truncation to 4 mantissa bits (a carry moves into the next binade: the
    // next code).
    let k = (x.to_bits() + (r & 0x7_FFFF)) >> 19;
    let normal = (k.saturating_sub(BASE) + 1).min(255);
    // Below it: 0 or the smallest code, with the right mean.
    let sub = u32::from(((r >> 8) as f32) * (1.0 / (1u32 << 24) as f32) < x * (1.0 / MIN));
    (if x >= MIN { normal } else { sub }) as u8
}

/// Encode `src` (regrets, at least 0; anything below 0 is stored as 0; action-major rows of `n` hands) into `dst` and
/// return the row's scale. A hand with a positive regret never comes back all zero: its largest regret keeps at least
/// the smallest code, so it never turns into the uniform strategy that regret matching gives an all-zero hand (the
/// only rounding that is not unbiased; measured: without it the last iterate spiked to 5 % of the pot when hands far
/// below the row's largest regret rounded to zero).
pub fn encode(src: &[f32], n: usize, dst: &mut [u8]) -> f32 {
    let scale = encode_unguarded(src, dst);
    if scale > 0.0 && n > 0 && src.len() % n == 0 {
        // Hands whose codes are all 0 (an OR across the actions' rows; vectorises), then the rare fix-up.
        // A hand list has at most 1326 hands: on the stack (a heap vector for anything longer).
        let mut stack = [0u8; 1326];
        let mut heap = Vec::new();
        let any: &mut [u8] = if n <= stack.len() {
            &mut stack[..n]
        } else {
            heap.resize(n, 0u8);
            &mut heap
        };
        for row in dst.chunks_exact(n) {
            for (a, &c) in any.iter_mut().zip(row) {
                *a |= c;
            }
        }
        let acts = src.len() / n;
        for (h, _) in any.iter().enumerate().filter(|(_, &a)| a == 0) {
            let (mut best, mut arg) = (0.0f32, usize::MAX);
            for k in 0..acts {
                if src[k * n + h] > best {
                    best = src[k * n + h];
                    arg = k;
                }
            }
            if arg != usize::MAX {
                dst[arg * n + h] = 1;
            }
        }
    }
    scale
}

/// `encode` without the per-hand guard (every entry rounded independently, unbiased).
pub fn encode_unguarded(src: &[f32], dst: &mut [u8]) -> f32 {
    debug_assert_eq!(src.len(), dst.len());
    let max = src.iter().fold(0.0f32, |m, &x| m.max(x));
    if !(max > 0.0) || !max.is_finite() {
        dst.fill(0);
        return 0.0;
    }
    let scale = max / TOP;
    let inv = 1.0 / scale;
    let seed = seed_of(scale, src);
    for (i, (d, &x)) in dst.iter_mut().zip(src).enumerate() {
        *d = encode_one(x * inv, bits(seed, i));
    }
    scale
}

/// Value of code `c` in scale units, from its bits: code `c > 0` is the f32 with exponent field `112 + (c - 1) / 16`
/// and top mantissa bits `(c - 1) % 16`, i.e. the bits `(1791 + c) << 19` (`TABLE`, without a table lookup, so the
/// row's loop vectorises).
#[inline]
pub fn decode_one(c: u8) -> f32 {
    let v = f32::from_bits((1791 + c as u32) << 19);
    if c == 0 { 0.0 } else { v }
}

/// Decode a row stored with `scale` into `dst`.
pub fn decode(src: &[u8], scale: f32, dst: &mut [f32]) {
    debug_assert_eq!(src.len(), dst.len());
    for (d, &c) in dst.iter_mut().zip(src) {
        *d = decode_one(c) * scale;
    }
}

thread_local! {
    /// Per-thread scratch codes for [`encode_words`] (no allocation per row).
    static CODES: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Words a row of `entries` codes takes in [`encode_words`]' layout: two codes per 16-bit word.
#[inline]
pub fn words(entries: usize) -> usize {
    entries.div_ceil(2)
}

/// [`encode`] into 16-bit words, two codes per word (code `2j` in the low byte of word `j`, code `2j + 1` in the
/// high byte; an odd row's last high byte is 0), so a row lives in the 16-bit storage's `i16` row and arena
/// (`tree::Packed`) and a decision's body keeps its size. Returns the scale.
pub fn encode_words(src: &[f32], n: usize, dst: &mut [i16]) -> f32 {
    debug_assert_eq!(dst.len(), words(src.len()));
    CODES.with(|b| {
        let mut b = b.borrow_mut();
        b.clear();
        b.resize(src.len(), 0);
        let scale = encode(src, n, &mut b);
        pack(&b, dst);
        scale
    })
}

/// Decode a row of `entries` codes stored by [`encode_words`] with `scale` into `dst` (`entries` long).
pub fn decode_words(src: &[i16], scale: f32, dst: &mut [f32]) {
    debug_assert_eq!(src.len(), words(dst.len()));
    let (pairs, last) = dst.split_at_mut(dst.len() & !1);
    for (d, &w) in pairs.chunks_exact_mut(2).zip(src) {
        let w = w as u16;
        d[0] = decode_one(w as u8) * scale;
        d[1] = decode_one((w >> 8) as u8) * scale;
    }
    if let (Some(d), Some(&w)) = (last.first_mut(), src.last()) {
        *d = decode_one(w as u16 as u8) * scale;
    }
}

/// The codes of a row stored by [`encode_words`] (`entries` of them).
pub fn unpack(src: &[i16], entries: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries + 1);
    for &w in src {
        out.extend((w as u16).to_le_bytes());
    }
    out.truncate(entries);
    out
}

/// Store codes as [`encode_words`] does.
pub fn pack(codes: &[u8], dst: &mut [i16]) {
    debug_assert_eq!(dst.len(), words(codes.len()));
    for (d, c) in dst.iter_mut().zip(codes.chunks(2)) {
        *d = u16::from_le_bytes([c[0], c.get(1).copied().unwrap_or(0)]) as i16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_hold_the_same_codes() {
        for len in [0usize, 1, 2, 7, 64, 1001] {
            let src: Vec<f32> = (0..len).map(|i| ((i * 7919 % 113) as f32).powf(1.7)).collect();
            let mut codes = vec![0u8; len];
            let scale = encode(&src, 1, &mut codes);
            let mut w = vec![0i16; words(len)];
            assert_eq!(encode_words(&src, 1, &mut w), scale);
            assert_eq!(unpack(&w, len), codes);
            let (mut a, mut b) = (vec![0f32; len], vec![0f32; len]);
            decode(&codes, scale, &mut a);
            decode_words(&w, scale, &mut b);
            assert_eq!(a, b);
            let mut again = vec![0i16; words(len)];
            pack(&codes, &mut again);
            assert_eq!(again, w);
        }
    }

    #[test]
    fn table_matches_the_definition_and_increases() {
        for c in 0..=255u8 {
            assert_eq!(TABLE[c as usize], decode_ref(c), "code {c}");
            assert_eq!(decode_one(c), TABLE[c as usize], "code {c}");
        }
        assert!(TABLE.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(TABLE[1], MIN);
        assert_eq!(TABLE[255], TOP);
    }

    #[test]
    fn codes_round_trip_exactly() {
        // A value that is a code stays that code whatever the random bits.
        for c in 0..=255u8 {
            for r in [0u32, 1, 0x7_FFFF, 0xFFFF_FFFF, 0x1234_5678] {
                assert_eq!(encode_one(TABLE[c as usize], r), c, "code {c} r {r:#x}");
            }
        }
    }

    #[test]
    fn rounding_stays_between_the_two_neighbours() {
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        for _ in 0..200_000 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let x = f32::from_bits(((s >> 32) as u32) & 0x7FFF_FFFF);
            if !x.is_finite() || x > TOP {
                continue;
            }
            let c = encode_one(x, s as u32);
            let lo = TABLE.iter().rposition(|&t| t <= x).unwrap();
            let hi = TABLE.iter().position(|&t| t >= x).unwrap();
            assert!(c as usize == lo || c as usize == hi, "x {x} code {c} lo {lo} hi {hi}");
        }
    }

    #[test]
    fn rounding_is_unbiased() {
        // Mean of many encodings of one value with independent random bits: the value (within 4 standard errors).
        for &x in &[1.0e-6f32, 3.0e-5, 0.0123, 0.3, 0.77, 1.0, 1.6, 1.87] {
            let n = 200_000u32;
            let mut sum = 0f64;
            let mut sq = 0f64;
            for i in 0..n {
                let v = TABLE[encode_one(x, bits(0xDEAD_BEEF, i as usize)) as usize] as f64;
                sum += v;
                sq += v * v;
            }
            let mean = sum / n as f64;
            let sd = ((sq / n as f64 - mean * mean).max(0.0) / n as f64).sqrt();
            assert!((mean - x as f64).abs() <= 4.0 * sd + 1e-12, "x {x}: mean {mean} sd {sd}");
        }
    }

    #[test]
    fn rows_encode_with_their_maximum_on_the_top_code() {
        let src: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.37).sin().abs() * 50.0).collect();
        let mut dst = vec![0u8; src.len()];
        let scale = encode(&src, 10, &mut dst);
        let mut back = vec![0f32; src.len()];
        decode(&dst, scale, &mut back);
        let max = src.iter().fold(0f32, |m, &x| m.max(x));
        for (&x, &y) in src.iter().zip(&back) {
            // Within one step: 1/16 of the binade (6.25 % of the value), or the smallest code below it.
            assert!((x - y).abs() <= (x / 16.0).max(MIN * scale) * 1.0001, "{x} -> {y}");
        }
        assert!((back.iter().fold(0f32, |m, &x| m.max(x)) - max).abs() <= max * 1e-6);
        // Deterministic: the same row gives the same bytes.
        let mut again = vec![0u8; src.len()];
        assert_eq!(encode(&src, 10, &mut again), scale);
        assert_eq!(again, dst);
        // An all-zero (or negative) row is zero.
        let mut z = vec![7u8; 4];
        assert_eq!(encode(&[0.0, -1.0, 0.0, -0.0], 2, &mut z), 0.0);
        assert_eq!(z, vec![0; 4]);
    }
}
