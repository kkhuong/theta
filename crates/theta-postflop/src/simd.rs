//! Hand-written SIMD candidates for the fast kernel's per-decision loops (regret matching, the
//! regret update, the strategy-sum update), with the scalar loops they replace: NEON on aarch64,
//! AVX2 on x86_64 (runtime detection, `is_x86_feature_detected!`), scalar elsewhere. Every
//! version does the same IEEE operations in the same order per element (no fused multiply-add,
//! a true division), so all give the same bits; tests check it. Whether the kernel uses them is
//! decided by measurement (`examples/simd_bench.rs`, `results/kernel_2026-12-14.md`).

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

/// Regret matching with explicit vectors where the target has them (NEON; AVX2 when the CPU
/// has it), else `regret_match_fused`. `denom` is scratch of at least `n`.
pub fn regret_match_simd(regrets: &[f32], n: usize, denom: &mut [f32], out: &mut [f32]) {
    assert!(regrets.len() == out.len() && regrets.len() % n == 0 && denom.len() >= n);
    #[cfg(target_arch = "aarch64")]
    unsafe {
        return neon::regret_match(regrets, n, out);
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        unsafe {
            return avx2::regret_match(regrets, n, out);
        }
    }
    #[allow(unreachable_code)]
    regret_match_fused(regrets, n, denom, out)
}

/// The DCFR regret update `R = R * (R > 0 ? pos : neg) + (c - v)` of one action row (scalar).
pub fn regret_update_ref(r: &mut [f32], c: &[f32], v: &[f32], pos: f32, neg: f32) {
    for ((x, &c), &v) in r.iter_mut().zip(c).zip(v) {
        let coef = if *x > 0.0 { pos } else { neg };
        *x = *x * coef + (c - v);
    }
}

/// `regret_update_ref` with explicit vectors where available.
pub fn regret_update_simd(r: &mut [f32], c: &[f32], v: &[f32], pos: f32, neg: f32) {
    assert!(r.len() == c.len() && r.len() == v.len());
    #[cfg(target_arch = "aarch64")]
    unsafe {
        return neon::regret_update(r, c, v, pos, neg);
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        unsafe {
            return avx2::regret_update(r, c, v, pos, neg);
        }
    }
    #[allow(unreachable_code)]
    regret_update_ref(r, c, v, pos, neg)
}

/// Strategy sum `S = S * gamma + reach` (scalar).
pub fn strat_update_ref(s: &mut [f32], reach: &[f32], gamma: f32) {
    for (x, &r) in s.iter_mut().zip(reach) {
        *x = *x * gamma + r;
    }
}

/// `strat_update_ref` with explicit vectors where available.
pub fn strat_update_simd(s: &mut [f32], reach: &[f32], gamma: f32) {
    assert!(s.len() == reach.len());
    #[cfg(target_arch = "aarch64")]
    unsafe {
        return neon::strat_update(s, reach, gamma);
    }
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("avx2") {
        unsafe {
            return avx2::strat_update(s, reach, gamma);
        }
    }
    #[allow(unreachable_code)]
    strat_update_ref(s, reach, gamma)
}

#[cfg(target_arch = "aarch64")]
mod neon {
    use std::arch::aarch64::*;

    /// Per 4 hands: the denominators in a register, then every action's row.
    #[target_feature(enable = "neon")]
    pub unsafe fn regret_match(regrets: &[f32], n: usize, out: &mut [f32]) {
        let n_act = regrets.len() / n;
        let uniform = 1.0 / n_act as f32;
        let (rp, op) = (regrets.as_ptr(), out.as_mut_ptr());
        let zero = vdupq_n_f32(0.0);
        let uni = vdupq_n_f32(uniform);
        // `r > 0 ? r : 0` (a select, as the scalar code: -0.0 and NaN give +0.0).
        let relu = |x: float32x4_t| vbslq_f32(vcgtq_f32(x, zero), x, zero);
        let mut h = 0;
        while h + 4 <= n {
            let mut d = relu(vld1q_f32(rp.add(h)));
            for a in 1..n_act {
                d = vaddq_f32(d, relu(vld1q_f32(rp.add(a * n + h))));
            }
            let pos = vcgtq_f32(d, zero);
            for a in 0..n_act {
                let x = relu(vld1q_f32(rp.add(a * n + h)));
                vst1q_f32(op.add(a * n + h), vbslq_f32(pos, vdivq_f32(x, d), uni));
            }
            h += 4;
        }
        for h in h..n {
            let mut d = 0.0f32;
            for a in 0..n_act {
                let r = *rp.add(a * n + h);
                let x = if r > 0.0 { r } else { 0.0 };
                d = if a == 0 { x } else { d + x };
            }
            for a in 0..n_act {
                let r = *rp.add(a * n + h);
                let x = if r > 0.0 { r } else { 0.0 };
                *op.add(a * n + h) = if d > 0.0 { x / d } else { uniform };
            }
        }
    }

    #[target_feature(enable = "neon")]
    pub unsafe fn regret_update(r: &mut [f32], c: &[f32], v: &[f32], pos: f32, neg: f32) {
        let n = r.len();
        let (rp, cp, vp) = (r.as_mut_ptr(), c.as_ptr(), v.as_ptr());
        let (p, q, zero) = (vdupq_n_f32(pos), vdupq_n_f32(neg), vdupq_n_f32(0.0));
        let mut h = 0;
        while h + 8 <= n {
            for o in [0, 4] {
                let x = vld1q_f32(rp.add(h + o));
                let coef = vbslq_f32(vcgtq_f32(x, zero), p, q);
                let d = vsubq_f32(vld1q_f32(cp.add(h + o)), vld1q_f32(vp.add(h + o)));
                vst1q_f32(rp.add(h + o), vaddq_f32(vmulq_f32(x, coef), d));
            }
            h += 8;
        }
        for h in h..n {
            let x = *rp.add(h);
            let coef = if x > 0.0 { pos } else { neg };
            *rp.add(h) = x * coef + (*cp.add(h) - *vp.add(h));
        }
    }

    #[target_feature(enable = "neon")]
    pub unsafe fn strat_update(s: &mut [f32], reach: &[f32], gamma: f32) {
        let n = s.len();
        let (sp, rp) = (s.as_mut_ptr(), reach.as_ptr());
        let g = vdupq_n_f32(gamma);
        let mut h = 0;
        while h + 8 <= n {
            for o in [0, 4] {
                vst1q_f32(sp.add(h + o), vaddq_f32(vmulq_f32(vld1q_f32(sp.add(h + o)), g), vld1q_f32(rp.add(h + o))));
            }
            h += 8;
        }
        for h in h..n {
            *sp.add(h) = *sp.add(h) * gamma + *rp.add(h);
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "avx2")]
    pub unsafe fn regret_match(regrets: &[f32], n: usize, out: &mut [f32]) {
        let n_act = regrets.len() / n;
        let uniform = 1.0 / n_act as f32;
        let (rp, op) = (regrets.as_ptr(), out.as_mut_ptr());
        let zero = _mm256_setzero_ps();
        let uni = _mm256_set1_ps(uniform);
        let mut h = 0;
        // max(r, 0) as `r > 0 ? r : 0` (a blend), so NaN and -0.0 behave as the scalar code.
        let relu = |x: __m256| _mm256_and_ps(x, _mm256_cmp_ps::<_CMP_GT_OQ>(x, zero));
        while h + 8 <= n {
            let mut d = relu(_mm256_loadu_ps(rp.add(h)));
            for a in 1..n_act {
                d = _mm256_add_ps(d, relu(_mm256_loadu_ps(rp.add(a * n + h))));
            }
            let pos = _mm256_cmp_ps::<_CMP_GT_OQ>(d, zero);
            for a in 0..n_act {
                let x = relu(_mm256_loadu_ps(rp.add(a * n + h)));
                _mm256_storeu_ps(op.add(a * n + h), _mm256_blendv_ps(uni, _mm256_div_ps(x, d), pos));
            }
            h += 8;
        }
        for h in h..n {
            let mut d = 0.0f32;
            for a in 0..n_act {
                let r = *rp.add(a * n + h);
                let x = if r > 0.0 { r } else { 0.0 };
                d = if a == 0 { x } else { d + x };
            }
            for a in 0..n_act {
                let r = *rp.add(a * n + h);
                let x = if r > 0.0 { r } else { 0.0 };
                *op.add(a * n + h) = if d > 0.0 { x / d } else { uniform };
            }
        }
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn regret_update(r: &mut [f32], c: &[f32], v: &[f32], pos: f32, neg: f32) {
        let n = r.len();
        let (rp, cp, vp) = (r.as_mut_ptr(), c.as_ptr(), v.as_ptr());
        let (p, q, zero) = (_mm256_set1_ps(pos), _mm256_set1_ps(neg), _mm256_setzero_ps());
        let mut h = 0;
        while h + 8 <= n {
            let x = _mm256_loadu_ps(rp.add(h));
            let coef = _mm256_blendv_ps(q, p, _mm256_cmp_ps::<_CMP_GT_OQ>(x, zero));
            let d = _mm256_sub_ps(_mm256_loadu_ps(cp.add(h)), _mm256_loadu_ps(vp.add(h)));
            _mm256_storeu_ps(rp.add(h), _mm256_add_ps(_mm256_mul_ps(x, coef), d));
            h += 8;
        }
        for h in h..n {
            let x = *rp.add(h);
            let coef = if x > 0.0 { pos } else { neg };
            *rp.add(h) = x * coef + (*cp.add(h) - *vp.add(h));
        }
    }

    #[target_feature(enable = "avx2")]
    pub unsafe fn strat_update(s: &mut [f32], reach: &[f32], gamma: f32) {
        let n = s.len();
        let (sp, rp) = (s.as_mut_ptr(), reach.as_ptr());
        let g = _mm256_set1_ps(gamma);
        let mut h = 0;
        while h + 8 <= n {
            _mm256_storeu_ps(sp.add(h), _mm256_add_ps(_mm256_mul_ps(_mm256_loadu_ps(sp.add(h)), g), _mm256_loadu_ps(rp.add(h))));
            h += 8;
        }
        for h in h..n {
            *sp.add(h) = *sp.add(h) * gamma + *rp.add(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn simd_matches_scalar_bits() {
        for &(n_act, n) in &[(1, 5), (2, 333), (3, 432), (4, 1001), (7, 9)] {
            let mut r = data(n_act * n, n as u64);
            // A hand with every regret negative plays uniformly.
            for a in 0..n_act {
                r[a * n] = -1.0;
            }
            let mut a = vec![0.0; r.len()];
            let mut b = vec![0.0; r.len()];
            let mut c = vec![0.0; r.len()];
            let mut d = vec![0.0; n];
            regret_match_ref(&r, n, &mut d, &mut a);
            regret_match_fused(&r, n, &mut d, &mut b);
            regret_match_simd(&r, n, &mut d, &mut c);
            let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&a), bits(&b));
            assert_eq!(bits(&a), bits(&c));
            let (cv, v) = (data(n, 3), data(n, 4));
            let (mut x, mut y) = (r[..n].to_vec(), r[..n].to_vec());
            regret_update_ref(&mut x, &cv, &v, 0.7, 0.5);
            regret_update_simd(&mut y, &cv, &v, 0.7, 0.5);
            assert_eq!(bits(&x), bits(&y));
            strat_update_ref(&mut x, &cv, 0.9);
            strat_update_simd(&mut y, &cv, 0.9);
            assert_eq!(bits(&x), bits(&y));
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
