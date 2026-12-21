//! Double-float arithmetic for CubeCL kernels (feature `gpu-cubecl`): a value as the unevaluated sum `hi + lo` of two
//! f32 (about 48 significant bits), for GPU sums where f32 loses what matters (terminal values whose inclusion-exclusion
//! cancels, opponents' mass in a few blocked combos). The Metal kernels' twin is `gpu_df.metal`; the names are the
//! same on both sides and stay stable (the 3-way terminal kernel `gpu_multiway_cubecl` uses them, the heads-up CubeCL
//! terminal will).
//!
//! The error-free transformations need IEEE f32 arithmetic in program order: no fast math (CubeCL kernels have none
//! unless they opt in; CubeCL's native Metal runtime compiles with `MTLMathMode::Safe`). wgpu on Metal compiles MSL
//! with Metal's default fast math, and wgpu on NVIDIA's Vulkan driver loses `lo` too (measured; where in the chain is not
//! isolated). Ask `df_refusal` before relying on these on a device.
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

/// Double-float times f32 (`df_mul` with an f32 factor, one product and one sum fewer; MSL `mulf`).
#[cube]
pub fn df_mulf(a: Df, b: f32) -> Df {
    let p = a.hi * b;
    let e = fma(a.hi, b, -p) + a.lo * b;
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

/// Sum `x` on `client` with `df_add` in one unit: (hi, lo).
pub(crate) fn sum_canary(client: &Client, x: &[f32]) -> Result<(f32, f32), String> {
    let bytes: Vec<u8> = x.iter().flat_map(|v| v.to_le_bytes()).collect();
    let xin = client.create_from_slice(&bytes);
    let out = client.create_from_slice(&[0u8; 8]);
    // SAFETY: both handles were made just above from exactly `x.len()` and 2 four-byte words; the launch is CubeCL's
    // checked one.
    let (ax, ao) = unsafe { (BufferArg::from_raw_parts(xin, x.len()), BufferArg::from_raw_parts(out.clone(), 2)) };
    df_sum_canary::launch(client, CubeCount::Static(1, 1, 1), CubeDim::new_1d(1), ax, ao, x.len() as u32);
    let b = client.read_one(out).map_err(|e| format!("CubeCL: {e:?}"))?;
    Ok((f32::from_le_bytes([b[0], b[1], b[2], b[3]]), f32::from_le_bytes([b[4], b[5], b[6], b[7]])))
}

/// Why double-float sums cannot be trusted on this device (`None`: they can): 1 + 1000 x 2^-30 must come back exact.
/// A run-time probe, because it depends on the driver's compiler, not on the runtime's name: wgpu loses the low part
/// on Metal, and on NVIDIA's Vulkan driver (RTX 3090, 580.95, 2026-12-21).
pub fn df_refusal(client: &Client) -> Option<String> {
    let tiny = 2f32.powi(-30);
    let mut x = vec![1.0f32];
    x.extend(std::iter::repeat_n(tiny, 1000));
    match sum_canary(client, &x) {
        Ok((hi, lo)) if hi as f64 + lo as f64 == 1.0 + 1000.0 * tiny as f64 => None,
        Ok((hi, lo)) => Some(format!("the device's compiler breaks double-float sums ({hi} + {lo:e})")),
        Err(e) => Some(e),
    }
}

/// The shared double-float canary (`gpu_multiway_check::check_df_canary`, the Metal header's too) on every CubeCL
/// runtime built that has a device. wgpu is reported, not asserted: the 3-way solver refuses it when the probe fails.
#[cfg(test)]
mod gpu_df_tests {
    use super::*;
    use crate::gpu_multiway_check::check_df_canary;

    #[test]
    fn gpu_df_cubecl_canary() {
        for (name, c) in crate::gpu_multiway_cubecl::test_clients() {
            let refused = df_refusal(&c);
            if name == "wgpu" && refused.is_some() {
                eprintln!("CubeCL wgpu: refused, {}", refused.unwrap());
                continue;
            }
            assert_eq!(refused, None, "CubeCL {name}");
            check_df_canary(|x| sum_canary(&c, x));
            eprintln!("CubeCL {name}: df canary exact");
        }
    }
}
