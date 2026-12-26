//! The fast kernel's per-decision loops in scalar form (regret matching, the regret update, the strategy-sum
//! update) and the f16 storage rounding. Every version does the same IEEE operations in the same order per element
//! (no fused multiply-add, a true division), so all give the same bits; tests check it.
//!
//! Hand-written SIMD versions (NEON, AVX2 with runtime detection) were measured and rejected: LLVM already
//! vectorises these loops, and the explicit versions were within +-5 % or slower (`examples/simd_bench.rs`,
//! `results/kernel_2026-12-14.md`); the kernel never called them. They were removed with their 12 `unsafe` sites
//! by the unsafe gate's burn-down (results/unsafe_gate_2026-12-17); a later SIMD experiment starts from the safe
//! reference here and passes the gate (safety/unsafe_sites.toml), as the lanes of `v` do.

/// Scalar regret matching as `fast::regret_match_into` writes it (3 passes + a copy).
pub fn regret_match_ref(regrets: &[f32], n: usize, denom: &mut [f32], out: &mut [f32]) {
    let n_act = regrets.len() / n;
    for (o, &r) in out.iter_mut().zip(regrets) {
        *o = if r > 0.0 { r } else { 0.0 };
    }
    let denom = &mut denom[..n];
    denom.copy_from_slice(&out[..n]);
    for row in out[n..].chunks_exact(n) {
        for (d, &x) in denom.iter_mut().zip(row) {
            *d += x;
        }
    }
    let uniform = 1.0 / n_act as f32;
    for row in out.chunks_exact_mut(n) {
        for (x, &d) in row.iter_mut().zip(denom.iter()) {
            *x = if d > 0.0 { *x / d } else { uniform };
        }
    }
}

/// Scalar regret matching in two passes over `regrets` (denominators into `denom`, then the
/// rows): same sums in the same order, so the same bits as `regret_match_ref`.
pub fn regret_match_fused(regrets: &[f32], n: usize, denom: &mut [f32], out: &mut [f32]) {
    let n_act = regrets.len() / n;
    let denom = &mut denom[..n];
    for (d, &r) in denom.iter_mut().zip(&regrets[..n]) {
        *d = if r > 0.0 { r } else { 0.0 };
    }
    for row in regrets[n..].chunks_exact(n) {
        for (d, &r) in denom.iter_mut().zip(row) {
            *d += if r > 0.0 { r } else { 0.0 };
        }
    }
    let uniform = 1.0 / n_act as f32;
    for (orow, rrow) in out.chunks_exact_mut(n).zip(regrets.chunks_exact(n)) {
        for ((o, &r), &d) in orow.iter_mut().zip(rrow).zip(denom.iter()) {
            let x = if r > 0.0 { r } else { 0.0 };
            *o = if d > 0.0 { x / d } else { uniform };
        }
    }
}


/// The DCFR regret update `R = R * (R > 0 ? pos : neg) + (c - v)` of one action row (scalar).
pub fn regret_update_ref(r: &mut [f32], c: &[f32], v: &[f32], pos: f32, neg: f32) {
    for ((x, &c), &v) in r.iter_mut().zip(c).zip(v) {
        let coef = if *x > 0.0 { pos } else { neg };
        *x = *x * coef + (c - v);
    }
}

/// Strategy sum `S = S * gamma + reach` (scalar).
pub fn strat_update_ref(s: &mut [f32], reach: &[f32], gamma: f32) {
    for (x, &r) in s.iter_mut().zip(reach) {
        *x = *x * gamma + r;
    }
}
/// `K` f64 side by side (lanes), for the kernels that value several terminals in one sweep (`fast/lanes.rs`,
/// `multiway/lanes.rs`): plain arrays; each lane is its own scalar IEEE sum. LLVM puts most of the arithmetic in vector
/// registers by itself, but not reliably: around a choice between two values it fell back to one lane at a time (the ICM
/// kernels, results/cpu_micro_2026-12-23). So where the build has AVX, four lanes go through `avx`, the same operations
/// on one register: ICM iterations and checks 5-12 % faster, the same bits. `arrays` is the safe variant (feature `checked-kernels`)
/// and what every other target runs.
pub(crate) mod v {
    pub(crate) type V<const K: usize> = [f64; K];

    #[cfg(all(target_arch = "x86_64", target_feature = "avx", not(feature = "checked-kernels")))]
    use super::avx;

    /// The operations on the arrays.
    pub(super) mod arrays {
        use super::V;

        #[inline(always)]
        pub(crate) fn add<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
            std::array::from_fn(|k| a[k] + b[k])
        }
        #[inline(always)]
        pub(crate) fn sub<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
            std::array::from_fn(|k| a[k] - b[k])
        }
        #[inline(always)]
        pub(crate) fn mul<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
            std::array::from_fn(|k| a[k] * b[k])
        }
        #[inline(always)]
        pub(crate) fn wide<const K: usize>(r: &[f32; K]) -> V<K> {
            std::array::from_fn(|k| r[k] as f64)
        }
    }

    macro_rules! lanes {
        ($($(#[$doc:meta])* $name:ident($($x:ident: $t:ty),*);)*) => {$(
            $(#[$doc])*
            #[inline(always)]
            pub(crate) fn $name<const K: usize>($($x: $t),*) -> V<K> {
                #[cfg(all(target_arch = "x86_64", target_feature = "avx", not(feature = "checked-kernels")))]
                if K == 4 {
                    return avx::$name($($x),*);
                }
                arrays::$name($($x),*)
            }
        )*};
    }
    lanes! {
        add(a: V<K>, b: V<K>);
        sub(a: V<K>, b: V<K>);
        mul(a: V<K>, b: V<K>);
        /// f32 lanes as f64 (exact).
        wide(r: &[f32; K]);
    }

    /// `rows[k][h]` as `out[h][k]`.
    #[inline(always)]
    pub(crate) fn interleave<const K: usize>(rows: [&[f32]; K], out: &mut [[f32; K]]) {
        let n = out.len();
        let rows = rows.map(|r| &r[..n]);
        for (h, o) in out.iter_mut().enumerate() {
            *o = std::array::from_fn(|k| rows[k][h]);
        }
    }

    /// The most terminals the 2-way and the 3-way chip-EV kernels value in one sweep. Eight on arm64: NEON holds two f64
    /// per register, but its cores run four such operations at once, and a hand's bookkeeping (its cards, its place in the
    /// strength order) is shared by more lanes. On x86-64 eight gained nothing over one AVX2 register
    /// (results/cpu_speed_2026-12-23). The ICM kernels stay at four: with every kernel at eight, ICM turns were slower on x86-64
    /// and on Neoverse cores (results/cpu_speed_arm64_2026-12-24).
    pub(crate) const WIDEST: usize = if cfg!(target_arch = "aarch64") { 8 } else { 4 };

    #[cfg(test)]
    thread_local! {
        /// Another `WIDEST` for this thread's walks (tests).
        pub(crate) static WIDEST_NOW: std::cell::Cell<usize> = const { std::cell::Cell::new(WIDEST) };
    }

    #[inline(always)]
    pub(crate) fn widest() -> usize {
        #[cfg(test)]
        return WIDEST_NOW.get();
        #[cfg(not(test))]
        WIDEST
    }

    /// `jobs` in batches for sweeps of 1, 2, 4 or (`most` = 8) 8 lanes, in order. Eight only from six jobs on: spare lanes cost
    /// as much as used ones, so five are four and one (3-way flops, whose batches are small, took 1.26 times as long with
    /// every batch of five or more in eight lanes).
    pub(crate) fn batches<T>(mut jobs: &[T], most: usize) -> impl Iterator<Item = &[T]> {
        std::iter::from_fn(move || {
            let n = if most == 8 && jobs.len() < 6 { 4 } else { most };
            let (batch, rest) = jobs.split_at(n.min(jobs.len()));
            jobs = rest;
            (!batch.is_empty()).then_some(batch)
        })
    }

    /// The first lanes of `v` to the rows of `vals` that start at `at`, lane `k` to the `k`th (at most `K`, rows apart
    /// from each other).
    pub(crate) fn lanes_to<const K: usize>(v: &[[f32; K]], at: impl ExactSizeIterator<Item = usize> + Clone, vals: &mut [f32]) {
        let n = v.len();
        if K == 4 && at.len() == 4 {
            let mut a = at.clone().map(|a| a..a + n);
            let rows = std::array::from_fn(|_| a.next().expect("four rows"));
            let [a, b, c, d] = vals.get_disjoint_mut::<_, 4>(rows).expect("rows apart from each other");
            return split4(v.as_flattened().as_chunks::<4>().0, a, b, c, d);
        }
        for (k, a) in at.enumerate() {
            lane(v, k, &mut vals[a..a + n]);
        }
    }

    /// Four lanes in one pass. A function of its own: its rows are known to be apart, so it is a vector transpose
    /// (`ld4` on arm64) where lane by lane is one scalar load and store per value.
    #[inline(never)]
    fn split4(v: &[[f32; 4]], a: &mut [f32], b: &mut [f32], c: &mut [f32], d: &mut [f32]) {
        for ((((x, a), b), c), d) in v.iter().zip(a).zip(b).zip(c).zip(d) {
            [*a, *b, *c, *d] = *x;
        }
    }

    /// Lane `k` of `v` into `out`.
    #[inline(always)]
    pub(crate) fn lane<const K: usize>(v: &[[f32; K]], k: usize, out: &mut [f32]) {
        for (o, x) in out.iter_mut().zip(v) {
            *o = x[k];
        }
    }
}

/// `v`'s operations on four lanes in one AVX register. Compiled only into builds whose target has AVX for the whole
/// program (x86-64-v3, native), so the instructions need no check at run time. Every function asserts `K == 4`; the
/// caller's `if K == 4` makes that a constant.
#[cfg(all(target_arch = "x86_64", target_feature = "avx"))]
#[cfg_attr(feature = "checked-kernels", allow(dead_code))]
#[deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]
mod avx {
    use super::v::V;
    use std::arch::x86_64::{__m128, __m256d, _mm256_add_pd, _mm256_cvtps_pd, _mm256_mul_pd, _mm256_sub_pd};
    use std::mem::transmute_copy;

    #[inline(always)]
    fn reg<const K: usize>(a: V<K>) -> __m256d {
        assert!(K == 4);
        // SAFETY: K == 4 (asserted): `[f64; 4]` and `__m256d` are 32 bytes, and any bits are a value of either;
        // `transmute_copy` reads unaligned.
        unsafe { transmute_copy::<V<K>, __m256d>(&a) }
    }

    #[inline(always)]
    fn arr<const K: usize>(a: __m256d) -> V<K> {
        assert!(K == 4);
        // SAFETY: as in `reg`, the other way.
        unsafe { transmute_copy::<__m256d, V<K>>(&a) }
    }

    #[inline(always)]
    pub(super) fn add<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
        // SAFETY: the instruction needs AVX, which this module's `cfg` requires of the build (as for all below).
        arr(unsafe { _mm256_add_pd(reg(a), reg(b)) })
    }

    #[inline(always)]
    pub(super) fn sub<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
        // SAFETY: AVX, as in `add`.
        arr(unsafe { _mm256_sub_pd(reg(a), reg(b)) })
    }

    #[inline(always)]
    pub(super) fn mul<const K: usize>(a: V<K>, b: V<K>) -> V<K> {
        // SAFETY: AVX, as in `add`.
        arr(unsafe { _mm256_mul_pd(reg(a), reg(b)) })
    }

    #[inline(always)]
    pub(super) fn wide<const K: usize>(r: &[f32; K]) -> V<K> {
        assert!(K == 4);
        // SAFETY: K == 4 (asserted): `[f32; 4]` and `__m128` are 16 bytes, any bits valid, read unaligned.
        let r = unsafe { transmute_copy::<[f32; K], __m128>(r) };
        // SAFETY: AVX, as in `add`.
        arr(unsafe { _mm256_cvtps_pd(r) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `v`'s operations (AVX registers in an x86-64-v3 or native build) against the plain arrays, bit for bit, for every
    /// lane count the kernels could take: random bit patterns (whole mantissas, so sums and products round; subnormals,
    /// infinities and NaNs among them), numbers of like size (sums that cancel), zeros of both signs and the ends of the range.
    #[test]
    fn vector_lanes_match_the_arrays() {
        fn check<const K: usize>(next: &mut impl FnMut() -> u64) {
            let mut num = || match next() % 12 {
                0 => 0.0,
                1 => -0.0,
                2 => f64::INFINITY,
                3 => f64::NEG_INFINITY,
                4 => f64::from_bits(next() >> 12 | next() << 63),
                5 => [f64::MAX, f64::MIN_POSITIVE, f64::from_bits(1), -f64::MAX][next() as usize % 4],
                6 => f64::from_bits(next()),
                _ => f64::from_bits(next() >> 12 | (1003 + next() % 40) << 52 | next() << 63),
            };
            let (a, b): ([f64; K], [f64; K]) = (std::array::from_fn(|_| num()), std::array::from_fn(|_| num()));
            // Any NaN for a NaN (inf - inf, 0 x inf): its sign is the processor's choice.
            let bits = |x: [f64; K]| x.map(|x| if x.is_nan() { u64::MAX } else { x.to_bits() });
            assert_eq!(bits(v::add(a, b)), bits(v::arrays::add(a, b)), "{a:?} + {b:?}");
            assert_eq!(bits(v::sub(a, b)), bits(v::arrays::sub(a, b)), "{a:?} - {b:?}");
            assert_eq!(bits(v::mul(a, b)), bits(v::arrays::mul(a, b)), "{a:?} x {b:?}");
            let r: [f32; K] = std::array::from_fn(|_| match next() % 4 {
                0 => f32::from_bits(next() as u32 & 0x807f_ffff), // subnormals and zeros
                _ => f32::from_bits(next() as u32),
            });
            assert_eq!(bits(v::wide(&r)), bits(v::arrays::wide(&r)), "{r:?}");
        }
        // The high half of each state is the good half of this generator: two steps per number.
        let mut s = 0x51d_u64;
        let mut half = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s >> 32
        };
        let mut next = move || half() << 32 | half();
        for _ in 0..if cfg!(miri) { 50 } else { 20_000 } {
            check::<1>(&mut next);
            check::<2>(&mut next);
            check::<3>(&mut next);
            check::<4>(&mut next);
            check::<8>(&mut next);
        }
    }

    fn data(len: usize, seed: u64) -> Vec<f32> {
        let mut s = seed;
        (0..len)
            .map(|i| {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let x = ((s >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 1000.0;
                // Some exact zeros and all-negative hands.
                if i % 7 == 0 { 0.0 } else { x }
            })
            .collect()
    }

    #[test]
    fn batches_keep_every_job_in_order() {
        for (n, four, eight) in [(0, vec![], vec![]), (5, vec![4, 1], vec![4, 1]), (6, vec![4, 2], vec![6]), (13, vec![4, 4, 4, 1], vec![8, 4, 1]), (14, vec![4, 4, 4, 2], vec![8, 6])] {
            let jobs: Vec<usize> = (0..n).collect();
            for (most, want) in [(4, four), (8, eight), (1, vec![1; n])] {
                let got: Vec<&[usize]> = v::batches(&jobs, most).collect();
                assert_eq!(got.iter().map(|b| b.len()).collect::<Vec<_>>(), want, "{n} jobs, at most {most}");
                assert_eq!(got.concat(), jobs);
            }
        }
    }

    #[test]
    fn f16_rounding() {
        // Exact powers of two as literals: Miri perturbs `powi` (its float non-determinism), so two
        // `2f32.powi(-24)` need not be equal there.
        let u = 1.0f32 / 1024.0;
        assert_eq!(round_to_f16(1.0), 1.0);
        assert_eq!(round_to_f16(1.0 + u / 2.0), 1.0);
        assert_eq!(round_to_f16(1.0 + 1.5 * u), 1.0 + 2.0 * u);
        assert_eq!(round_to_f16(-2.0e-8), -0.0);
        let tiny = 1.0f32 / 16_777_216.0;
        assert_eq!(round_to_f16(tiny * 3.0), tiny * 3.0);
        assert_eq!(round_to_f16(1e6), 65504.0);
        assert_eq!(round_to_f16(1000.3), 1000.5);
        let mut v = vec![123456.0, -0.001, 3.0];
        quantize_f16_scaled(&mut v);
        assert!((v[0] - 123456.0).abs() / 123456.0 < 1e-3 && (v[2] - 3.0).abs() < 0.02);
    }

    #[test]
    fn fused_matches_reference_bits() {
        for &(n_act, n) in &[(1, 5), (2, 333), (3, 432), (4, 1001), (7, 9)] {
            let mut r = data(n_act * n, n as u64);
            // A hand with every regret negative plays uniformly.
            for a in 0..n_act {
                r[a * n] = -1.0;
            }
            let mut a = vec![0.0; r.len()];
            let mut b = vec![0.0; r.len()];
            let mut d = vec![0.0; n];
            regret_match_ref(&r, n, &mut d, &mut a);
            regret_match_fused(&r, n, &mut d, &mut b);
            let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&a), bits(&b));
        }
    }
}

/// `x` rounded to the nearest IEEE half-precision value (ties to even), as f32: what storing
/// `x` in f16 and reading it back gives (finite inputs below 65520; larger saturate to 65504).
pub fn round_to_f16(x: f32) -> f32 {
    let a = x.abs();
    if a >= 65504.0 {
        return 65504.0f32.copysign(x);
    }
    if a < 6.103_515_6e-5 {
        // Subnormal halves: multiples of 2^-24.
        let s = (a * 16_777_216.0).round_ties_even() / 16_777_216.0;
        return s.copysign(x);
    }
    let b = x.to_bits();
    let r = b + 0x0FFF + ((b >> 13) & 1);
    f32::from_bits(r & !0x1FFF)
}

/// Round every value of `v` to f16 with one power-of-two scale per slice (largest magnitude
/// mapped below 2^15): the f16 storage option, emulated on f32 vectors.
pub fn quantize_f16_scaled(v: &mut [f32]) {
    let m = v.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
    if m == 0.0 || !m.is_finite() {
        return;
    }
    let e = m.log2().ceil() as i32 - 15;
    let (s, inv) = (2f32.powi(e), 2f32.powi(-e));
    for x in v.iter_mut() {
        *x = round_to_f16(*x * inv) * s;
    }
}
