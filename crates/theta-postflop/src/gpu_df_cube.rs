//! Double-float arithmetic for CubeCL kernels (feature `gpu-cubecl`): a value as the unevaluated sum `hi + lo` of two
//! f32 (about 48 significant bits), for GPU sums where f32 loses what matters (terminal values whose inclusion-exclusion
//! cancels, opponents' mass in a few blocked combos). The Metal kernels' twin is `gpu_df.metal`; the names are the
//! same on both sides and stay stable (the 3-way terminal kernel `gpu_multiway_cubecl` uses them, the heads-up CubeCL
//! terminal will).
//!
//! The error-free transformations need IEEE f32 arithmetic in program order: no fast math (CubeCL kernels have none
//! unless they opt in; CubeCL's native Metal runtime compiles with `MTLMathMode::Safe`). wgpu on Metal compiles MSL
//! with Metal's default fast math and may fold `lo` away: never rely on these there (`gpu_df_tests` is the canary).
//! References: Dekker (1971), Knuth TAOCP vol. 2 (TwoSum), Shewchuk (1997), Joldes, Muller and Popescu (2017).

use cubecl::prelude::*;

/// A double-float: `hi + lo` with |lo| <= ulp(hi) / 2 after every operation here.
#[derive(CubeType, Clone, Copy)]
#[expand(derive(Clone))]
pub struct Df {
    pub hi: f32,
    pub lo: f32,
}

/// `x` as a double-float (exact).
#[cube]
pub fn df_from(x: f32) -> Df {
    Df { hi: x, lo: 0.0f32 }
}

/// The nearest f32 to the value.
#[cube]
pub fn df_value(a: Df) -> f32 {
    a.hi + a.lo
}

/// Knuth's TwoSum: `a + b` exactly as `hi + lo` (6 flops, no branch, any magnitudes).
#[cube]
pub fn df_two_sum(a: f32, b: f32) -> Df {
    let s = a + b;
    let bb = s - a;
    Df { hi: s, lo: (a - (s - bb)) + (b - bb) }
}

/// Dekker's FastTwoSum: `a + b` exactly as `hi + lo`, only when |a| >= |b| (or a is 0) is guaranteed.
#[cube]
pub fn df_fast_two_sum(a: f32, b: f32) -> Df {
    let s = a + b;
    Df { hi: s, lo: b - (s - a) }
}

/// Double-float sum (the "sloppy" add: TwoSum of the high parts, the low parts added, renormalised; relative error
/// about 2^-44 unless the operands cancel to below their low parts).
#[cube]
pub fn df_add(a: Df, b: Df) -> Df {
    let s = df_two_sum(a.hi, b.hi);
    let lo = s.lo + (a.lo + b.lo);
    df_fast_two_sum(s.hi, lo)
}

/// `a - b`.
#[cube]
pub fn df_sub(a: Df, b: Df) -> Df {
    df_add(a, Df { hi: -b.hi, lo: -b.lo })
}

/// Double-float product: the exact product of the high parts by FMA, the cross terms added, renormalised.
#[cube]
pub fn df_mul(a: Df, b: Df) -> Df {
    let p = a.hi * b.hi;
    let e = fma(a.hi, b.hi, -p) + (a.hi * b.lo + a.lo * b.hi);
    df_fast_two_sum(p, e)
}

/// Canary kernel: `out[0..2]` = the double-float sum of `x[0..n]` in order.
#[cube(launch)]
pub fn df_sum_canary(x: &[f32], out: &mut [f32], n: u32) {
    if ABSOLUTE_POS == 0 {
        let mut acc = df_from(0.0f32);
        for i in 0..n {
            let s = df_add(Df { hi: acc.hi, lo: acc.lo }, df_from(x[i as usize]));
            acc.hi = s.hi;
            acc.lo = s.lo;
        }
        out[0] = acc.hi;
        out[1] = acc.lo;
    }
}

/// The canary on every CubeCL runtime built that has a device: 1 + 1000 x 2^-30 summed in double-float must keep its
/// low part (f32 alone returns 1) and be exact. Fails where the compiler reassociates or contracts the error-free
/// transformations (fast math).
#[cfg(test)]
mod gpu_df_tests {
    use super::*;
    #[cfg(any(feature = "gpu-cubecl-metal", feature = "gpu-cubecl-cuda"))]
    use crate::gpu_cubecl::Runtime;

    fn canary(name: &str, client: &Client) {
        let mut x = vec![1.0f32];
        x.extend(std::iter::repeat_n(2f32.powi(-30), 1000));
        let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
        let xin = client.create_from_slice(&bytes);
        let out = client.create_from_slice(&[0u8; 8]);
        // SAFETY: both handles were made just above from exactly `x.len()` and 2 four-byte words; the launch is
        // CubeCL's checked one.
        let (ax, ao) = unsafe { (BufferArg::from_raw_parts(xin, x.len()), BufferArg::from_raw_parts(out.clone(), 2)) };
        df_sum_canary::launch(client, CubeCount::Static(1, 1, 1), CubeDim::new_1d(1), ax, ao, x.len() as u32);
        let b = client.read_one(out).unwrap();
        let hi = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let lo = f32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let want = 1.0f64 + 1000.0 * 2f64.powi(-30);
        eprintln!("CubeCL {name}: df canary hi {hi:e} lo {lo:e}");
        assert!(lo != 0.0, "CubeCL {name}: the double-float lost its low part (fast math?)");
        assert_eq!(hi as f64 + lo as f64, want, "CubeCL {name}: the double-float sum is not exact");
    }

    #[test]
    fn gpu_df_cubecl_canary() {
        match crate::gpu_cubecl::wgpu_client_minimal() {
            // wgpu on Metal compiles with fast math: reported, not asserted (see the module comment).
            Ok(c) if cfg!(target_os = "macos") => {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| canary("wgpu-metal", &c)));
                eprintln!("CubeCL wgpu-metal: df canary {}", if r.is_ok() { "kept the low part" } else { "FAILED (fast math), not used" });
            }
            Ok(c) => canary("wgpu", &c),
            Err(e) => eprintln!("{e}: skipped"),
        }
        #[cfg(feature = "gpu-cubecl-metal")]
        match std::panic::catch_unwind(|| <cubecl::metal::MetalRuntime as Runtime>::client(&Default::default())) {
            Ok(c) => canary("metal", &c),
            Err(_) => eprintln!("CubeCL metal: no device, skipped"),
        }
        #[cfg(feature = "gpu-cubecl-cuda")]
        match std::panic::catch_unwind(|| <cubecl::cuda::CudaRuntime as Runtime>::client(&Default::default())) {
            Ok(c) => canary("cuda", &c),
            Err(_) => eprintln!("CubeCL cuda: no device, skipped"),
        }
    }
}
