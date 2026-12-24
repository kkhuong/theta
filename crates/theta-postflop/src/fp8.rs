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
//! the entry's value (`KEY`), so a solve gives the same bits on any thread count and equal regrets of a row round
//! alike. Until 2026-12-24 they came from the entry's index: two suit twins with the same regrets could round apart, the
//! last iterate then played them differently for good, and a reduced tree, which takes twins to be played alike,
//! reported 0.06 % of the pot where its strategies were 2.8 % exploitable (results/reference_fuzz_2026-12-23, finding 12:
//! ranges of a few combos; on wide ranges the two agree to 0.0002 %). Encoding works on the f32's bits: adding a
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

/// Low bits of a value that its random number does not depend on: suit twins' regrets are sums of the same numbers in
/// another order, a few of the last bits apart.
const KEY: u32 = 10;

/// 32 uniform random bits for a value (in scale units) of a row: a 32-bit multiply-xorshift hash of the row's seed and
/// the value's upper bits (32-bit multiplies, so the encoding loop vectorises).
#[inline(always)]
fn bits(seed: u64, x: f32) -> u32 {
    let mut z = (seed as u32) ^ (x.to_bits() >> KEY).wrapping_mul(0x9E37_79B9);
    z = (z ^ (z >> 16)).wrapping_mul(0x85EB_CA6B);
    z = (z ^ (z >> 13)).wrapping_mul(0xC2B2_AE35);
    z ^ (z >> 16)
}

/// Encode one value `x` (in scale units, at least 0) with the random number `r`. Branch-free, so a row's loop
/// vectorises.
#[inline(always)]
pub fn encode_one(x: f32, r: u32) -> u8 {
    // NaN and negatives are 0.
    let x = x.max(0.0);
    // At or above the smallest code: stochastic truncation to 4 mantissa bits (a carry moves into the next binade: the
    // next code).
    let k = (x.to_bits() + (r & 0x7_FFFF)) >> 19;
    let normal = (k.saturating_sub(BASE) + 1).min(255);
    // Below it: 0 or the smallest code, with the right mean.
    let sub = u32::from(((r >> 8) as f32) * (1.0 / (1u32 << 24) as f32) < x * (1.0 / MIN));
    (if x >= MIN { normal } else { sub }) as u8
}

/// `encode_one` with the row's random bits for the value itself.
#[inline(always)]
fn encode_at(x: f32, seed: u64) -> u8 {
    encode_one(x, bits(seed, x))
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
    for (d, &x) in dst.iter_mut().zip(src) {
        *d = encode_at(x * inv, seed);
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

/// Words a row of `entries` codes takes in [`encode_words`]' layout: two codes per 16-bit word.
#[inline]
pub fn words(entries: usize) -> usize {
    entries.div_ceil(2)
}

/// [`encode`] into 16-bit words, two codes per word (code `2j` in the low byte of word `j`, code `2j + 1` in the
/// high byte; an odd row's last high byte is 0), so a row lives in the 16-bit storage's `i16` row and arena
/// (`tree::Packed`) and a decision's body keeps its size. Returns the scale.
///
/// The same codes and scale as [`encode_words_ref`] (and [`encode`]), bit for bit, in fewer passes (results/
/// cpu_speed_2026-12-20): the row's maximum on the f32's bits, the codes of each action's row into a byte scratch
/// with the per-hand guard's OR of the actions folded into the same loop, one vectorised check that no hand is all
/// zero (the fix-up runs only for those that are), then the bytes packed into words.
pub fn encode_words(src: &[f32], n: usize, dst: &mut [i16]) -> f32 {
    debug_assert_eq!(dst.len(), words(src.len()));
    let max = row_max(src);
    if !(max > 0.0) || !max.is_finite() {
        dst.fill(0);
        return 0.0;
    }
    let scale = max / TOP;
    let inv = 1.0 / scale;
    let seed = seed_of(scale, src);
    CODES.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() < src.len() {
            c.resize(src.len(), 0);
        }
        let codes = &mut c[..src.len()];
        let guarded = n > 0 && src.len() % n == 0;
        if guarded {
            // Per action row: its codes, and the OR of every action's code per hand (`any`; a hand list has at most
            // 1326 hands: on the stack, a heap vector for anything longer).
            let mut stack = [0u8; 1326];
            let mut heap = Vec::new();
            let any: &mut [u8] = if n <= stack.len() {
                &mut stack[..n]
            } else {
                heap.resize(n, 0u8);
                &mut heap
            };
            for (crow, srow) in codes.chunks_exact_mut(n).zip(src.chunks_exact(n)) {
                for ((d, &x), a) in crow.iter_mut().zip(srow).zip(any.iter_mut()) {
                    let v = encode_at(x * inv, seed);
                    *d = v;
                    *a |= v;
                }
            }
            // The guard (as `encode`): a hand whose codes are all 0 but that has a positive regret keeps its largest
            // regret at the smallest code. Rare: one vectorised test first.
            if any.iter().fold(255u8, |m, &a| m.min(a)) == 0 {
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
                        codes[arg * n + h] = 1;
                    }
                }
            }
        } else {
            for (d, &x) in codes.iter_mut().zip(src) {
                *d = encode_at(x * inv, seed);
            }
        }
        pack(codes, dst);
    });
    scale
}

thread_local! {
    /// [`encode_words`]' byte scratch: one row's codes before they are packed into words.
    static CODES: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The largest of `src` and 0, as `src.iter().fold(0.0, f32::max)` gives it (NaN left out), from the f32's bits: a
/// value at or above +0 orders as its bits do, a negative one (sign bit set) is below 0 as an `i32`, and a positive
/// NaN (bits above infinity's) counts as 0. The same bits as the float fold for every input: the fold's -0.0 / +0.0
/// choice reads as "no positive regret" either way (`!(max > 0.0)`).
#[inline]
pub fn row_max(src: &[f32]) -> f32 {
    let m = src.iter().fold(0i32, |m, &x| {
        let b = x.to_bits() as i32;
        m.max(if b > 0x7F80_0000 { 0 } else { b })
    });
    f32::from_bits(m as u32)
}

/// The reference of [`encode_words`] (the codec as first built, 2026-12-17; tests and benchmarks): [`encode`] into 16-bit words, two codes per word (code `2j` in the low byte of word `j`, code `2j + 1` in the
/// high byte; an odd row's last high byte is 0), so a row lives in the 16-bit storage's `i16` row and arena
/// (`tree::Packed`) and a decision's body keeps its size. Returns the scale.
pub fn encode_words_ref(src: &[f32], n: usize, dst: &mut [i16]) -> f32 {
    debug_assert_eq!(dst.len(), words(src.len()));
    let max = src.iter().fold(0.0f32, |m, &x| m.max(x));
    if !(max > 0.0) || !max.is_finite() {
        dst.fill(0);
        return 0.0;
    }
    let scale = max / TOP;
    let inv = 1.0 / scale;
    let seed = seed_of(scale, src);
    // Two codes per word, written directly (the same codes as `encode`: the same random bits per value).
    let (pairs, tail) = src.split_at(src.len() & !1);
    for (d, x) in dst.iter_mut().zip(pairs.chunks_exact(2)) {
        let lo = encode_at(x[0] * inv, seed) as u16;
        let hi = encode_at(x[1] * inv, seed) as u16;
        *d = (lo | hi << 8) as i16;
    }
    if let (Some(&x), Some(d)) = (tail.first(), dst.last_mut()) {
        *d = encode_at(x * inv, seed) as i16;
    }
    if n > 0 && src.len() % n == 0 {
        guard_words(src, n, dst);
    }
    scale
}

/// `encode`'s per-hand guard on codes stored two per word.
fn guard_words(src: &[f32], n: usize, dst: &mut [i16]) {
    let acts = src.len() / n;
    // Hands whose codes are all 0: an OR of the actions' rows into words of two hands, word by word (vectorised). A
    // row starts on a word, or for odd `n` every other row in the middle of one: then each of its words is the high
    // byte of one stored word and the low byte of the next. For odd `n` the last word holds one hand; its high byte
    // (the next row's first code, in a row that starts on a word) is cleared.
    let mut stack = [0u16; 663];
    let mut heap = Vec::new();
    let hw = n.div_ceil(2);
    let any: &mut [u16] = if hw <= stack.len() {
        &mut stack[..hw]
    } else {
        heap.resize(hw, 0u16);
        &mut heap
    };
    for k in 0..acts {
        let s = k * n;
        let w = &dst[s / 2..];
        if s % 2 == 0 {
            for (a, &x) in any.iter_mut().zip(w) {
                *a |= x as u16;
            }
        } else {
            // Hands 2j and 2j + 1 are bytes s + 2j (high byte of word s / 2 + j) and s + 2j + 1 (low byte of the next
            // word). The last word (n odd here) holds hand n - 1 only: the high byte of word s / 2 + hw - 1.
            for (a, x) in any[..hw - 1].iter_mut().zip(w.windows(2)) {
                *a |= (x[0] as u16 >> 8) | ((x[1] as u16) << 8);
            }
            any[hw - 1] |= w[hw - 1] as u16 >> 8;
        }
    }
    if n % 2 == 1 {
        any[hw - 1] &= 0x00FF;
    }
    // The fix-up, for each all-zero hand.
    for h in 0..n {
        if (any[h >> 1] >> (8 * (h & 1))) & 0xFF != 0 {
            continue;
        }
        let (mut best, mut arg) = (0.0f32, usize::MAX);
        for k in 0..acts {
            if src[k * n + h] > best {
                best = src[k * n + h];
                arg = k;
            }
        }
        if arg != usize::MAX {
            let i = arg * n + h;
            dst[i >> 1] = (dst[i >> 1] as u16 | 1 << (8 * (i & 1))) as i16;
        }
    }
}

/// The codes and scale of a row of decoded values (`decode` of some codes with some scale), found exactly: the scale
/// candidates around `max / TOP` are tried and one is taken only if every value is exactly its code's value times it.
/// `None` when the values are not such a row. A `.theta` save holds a compact game's regrets decoded (f32), and
/// installing them must give back the same codes, not a stochastic re-encoding.
pub fn recover(values: &[f32]) -> Option<(Vec<u8>, f32)> {
    let max = values.iter().fold(0.0f32, |m, &x| m.max(x));
    if max == 0.0 {
        return values.iter().all(|&x| x == 0.0).then(|| (vec![0u8; values.len()], 0.0));
    }
    if !(max > 0.0) || !max.is_finite() {
        return None;
    }
    let s0 = max / TOP;
    for d in [0i32, -1, 1, -2, 2, -3, 3] {
        let s = f32::from_bits((s0.to_bits() as i32 + d) as u32);
        if TABLE[255] * s != max {
            continue;
        }
        let mut codes = Vec::with_capacity(values.len());
        let ok = values.iter().all(|&v| {
            // The nearest code (exact when `v` is one); 0 only for 0.
            let c = if v == 0.0 { 0 } else { TABLE.partition_point(|&t| t * s < v).min(255) };
            let c = if c > 1 && (TABLE[c] * s - v).abs() > (v - TABLE[c - 1] * s).abs() { c - 1 } else { c };
            codes.push(c as u8);
            TABLE[c] * s == v
        });
        if ok {
            return Some((codes, s));
        }
    }
    None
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

/// The codes of a row stored by [`encode_words`] into `dst` (`2 x src.len()` bytes; for an odd row the last byte is
/// the last word's high byte, 0): a byte copy on any byte order.
pub fn unpack_into(src: &[i16], dst: &mut [u8]) {
    debug_assert!(dst.len() == 2 * src.len());
    for (d, &w) in dst.chunks_exact_mut(2).zip(src) {
        d.copy_from_slice(&(w as u16).to_le_bytes());
    }
}

/// Store codes as [`encode_words`] does.
pub fn pack(codes: &[u8], dst: &mut [i16]) {
    debug_assert_eq!(dst.len(), words(codes.len()));
    let (pairs, tail) = codes.split_at(codes.len() & !1);
    for (d, c) in dst.iter_mut().zip(pairs.chunks_exact(2)) {
        *d = u16::from_le_bytes([c[0], c[1]]) as i16;
    }
    if let (Some(&c), Some(d)) = (tail.first(), dst.last_mut()) {
        *d = c as i16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Equal regrets of a row get the same code wherever they stand (suit twins: results/reference_fuzz_2026-12-23).
    #[test]
    fn equal_values_round_alike() {
        for row in 0..200u32 {
            let mut src: Vec<f32> = (0..64u32).map(|i| ((i * 37 + row * 101) % 997) as f32 * 0.731 + 0.013).collect();
            for i in 0..32 {
                src[63 - i] = src[i];
            }
            let mut w = vec![0i16; words(64)];
            encode_words(&src, 32, &mut w);
            let c = unpack(&w, 64);
            assert!((0..32).all(|i| c[i] == c[63 - i]), "row {row}: {c:?}");
        }
    }

    #[test]
    fn decoded_rows_are_recovered_exactly() {
        for len in [1usize, 5, 300] {
            let src: Vec<f32> = (0..len).map(|i| ((i * 131 % 97) as f32 * 0.37).powf(2.3) * if i % 4 == 0 { 0.0 } else { 1.0 }).collect();
            let mut codes = vec![0u8; len];
            let scale = encode(&src, 1, &mut codes);
            let mut back = vec![0f32; len];
            decode(&codes, scale, &mut back);
            let (c, s) = recover(&back).expect("a decoded row");
            assert_eq!((c, s), (codes, scale));
        }
        assert_eq!(recover(&[0.0, 0.0]), Some((vec![0, 0], 0.0)));
    }

    #[test]
    fn words_hold_the_same_codes() {
        for len in [0usize, 1, 2, 7, 64, 255, 256, 257, 511, 513, 1001, 2101, 3978] {
            let src: Vec<f32> = (0..len).map(|i| ((i * 7919 % 113) as f32).powf(1.7)).collect();
            let mut codes = vec![0u8; len];
            let scale = encode(&src, 1, &mut codes);
            let mut w = vec![0i16; words(len)];
            assert_eq!(encode_words(&src, 1, &mut w), scale);
            // Rows of several actions with hands far below the row's largest regret (the guard fires), even and odd n.
            for n in [1usize, 2, 7, 10, 1081, 1326] {
                let m = (len / n) * n;
                let rows: Vec<f32> = (0..m).map(|i| if i % 3 == 0 { 1e6 } else { (i % 11) as f32 * 1e-4 }).collect();
                let mut c = vec![0u8; m];
                let sc = encode(&rows, n, &mut c);
                let mut ww = vec![0i16; words(m)];
                assert_eq!(encode_words(&rows, n, &mut ww), sc);
                assert_eq!(unpack(&ww, m), c, "len {m} n {n}");
            }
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
    fn the_word_guard_matches_the_byte_guard() {
        // Many hands far below the row's largest regret (all their codes round to 0 or the smallest code), so the guard
        // fires often, in rows of odd and even widths (odd: every other row starts in the middle of a word).
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        for n in [1usize, 3, 8, 9, 15, 16, 17, 63, 64, 65, 1081, 1326, 1400] {
            for acts in 1..=5 {
                let src: Vec<f32> = (0..n * acts)
                    .map(|_| {
                        s ^= s << 13;
                        s ^= s >> 7;
                        s ^= s << 17;
                        match s % 16 {
                            0 => 1e6,
                            1..=3 => 0.0,
                            _ => (s >> 40) as f32 * 1e-9,
                        }
                    })
                    .collect();
                let mut c = vec![0u8; src.len()];
                let sc = encode(&src, n, &mut c);
                let mut w = vec![0i16; words(src.len())];
                assert_eq!(encode_words(&src, n, &mut w), sc);
                assert_eq!(unpack(&w, src.len()), c, "n {n} acts {acts}");
            }
        }
    }

    /// The fast encoder against the reference, bit for bit: random rows of every shape (one action or several, even
    /// and odd widths, rows that are not whole actions, n 0), with zeros, negatives, -0.0, NaN, infinities, values far
    /// below the row's largest (the guard fires), and all-zero hands. `row_max` against the float fold.
    #[test]
    fn the_fast_encoder_gives_the_reference_codes() {
        let mut s = 0xD1B5_4A32_D192_ED03u64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        for case in 0..3000 {
            let n = [0usize, 1, 2, 3, 7, 16, 17, 64, 65, 663, 700, 1081, 1326, 1400][case % 14];
            let acts = 1 + (next() % 5) as usize;
            let len = if n == 0 || case % 11 == 0 { (next() % 3000) as usize } else { n * acts };
            let special = case % 5 == 0;
            let src: Vec<f32> = (0..len)
                .map(|_| {
                    let r = next();
                    match r % 32 {
                        0..=3 => 0.0,
                        4 => -((r >> 40) as f32),
                        5 => -0.0,
                        6 if special => f32::NAN,
                        7 if special => f32::INFINITY,
                        8 if special => -f32::NAN,
                        9 if special => f32::NEG_INFINITY,
                        10 => 1e7,
                        11..=15 => (r >> 40) as f32 * 1e-12,
                        _ => (r >> 40) as f32 * 1e-3,
                    }
                })
                .collect();
            let fold = src.iter().fold(0.0f32, |m, &x| m.max(x));
            let fast = row_max(&src);
            assert!(fast.to_bits() == fold.to_bits() || (fast == 0.0 && fold == 0.0), "case {case}: {fast} vs {fold}");
            let mut a = vec![0x5A5Ai16; words(len)];
            let mut b = vec![-1i16; words(len)];
            let sa = encode_words_ref(&src, n, &mut a);
            let sb = encode_words(&src, n, &mut b);
            assert_eq!(sa.to_bits(), sb.to_bits(), "case {case}");
            assert_eq!(a, b, "case {case} n {n} len {len}");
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
                let v = TABLE[encode_one(x, bits((i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 16, x)) as usize] as f64;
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

