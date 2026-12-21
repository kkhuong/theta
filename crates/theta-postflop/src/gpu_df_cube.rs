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

use crate::gpu_df_check::{product_fault, sum_fault, Products, PRODUCT_INPUTS};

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

/// Double-float product: the exact product of the high parts by FMA, the cross terms added, renormalised. The rounded
/// product is `fma(a, b, 0)`, not `a * b`: CubeCL's CUDA backend lets the compiler contract `*` with a later `-`
/// (cubecl-llvm's `fma_contraction`), and the renormalisation's `s - p` would become `s - (exact a * b)`, counting the
/// product's error twice.
#[cube]
pub fn df_mul(a: Df, b: Df) -> Df {
    let p = fma(a.hi, b.hi, 0.0f32);
    let e = fma(a.hi, b.hi, -p) + (a.hi * b.lo + a.lo * b.hi);
    df_fast_two_sum(p, e)
}

/// Double-float times f32 (`df_mul` with an f32 factor, one product and one sum fewer; MSL `mulf`).
#[cube]
pub fn df_mulf(a: Df, b: f32) -> Df {
    let p = fma(a.hi, b, 0.0f32);
    let e = fma(a.hi, b, -p) + a.lo * b;
    df_fast_two_sum(p, e)
}

/// Canary kernel: `out[0..2]` = the double-float sum of `x[0..n]` in order; `out[2..4]` = `x[n]` squared by `df_mul`,
/// `out[4..6]` by `df_mulf`; `out[6..8]` = 1 + the f32 product `x[n] * x[n]` by `df_add`.
#[cube(launch)]
pub fn df_canary(x: &[f32], out: &mut [f32], n: u32) {
    if ABSOLUTE_POS == 0 {
        let mut acc = df_from(0.0f32);
        for i in 0..n {
            let s = df_add(Df { hi: acc.hi, lo: acc.lo }, df_from(x[i as usize]));
            acc.hi = s.hi;
            acc.lo = s.lo;
        }
        out[0] = acc.hi;
        out[1] = acc.lo;
        let y = x[n as usize];
        let p = df_mul(df_from(y), df_from(y));
        out[2] = p.hi;
        out[3] = p.lo;
        let q = df_mulf(df_from(y), y);
        out[4] = q.hi;
        out[5] = q.lo;
        let r = df_add(df_from(1.0f32), df_from(y * y));
        out[6] = r.hi;
        out[7] = r.lo;
    }
}

/// Run `df_canary` on `client`: (hi, lo) of the sum of `x`, of `y * y` by `df_mul` and by `df_mulf`,
/// and of `1 + y * y` with the product in f32.
pub(crate) fn run_canary(client: &Client, x: &[f32], y: f32) -> Result<((f32, f32), Products), String> {
    let bytes: Vec<u8> = x.iter().chain([&y]).flat_map(|v| v.to_le_bytes()).collect();
    let xin = client.create_from_slice(&bytes);
    let out = client.create_from_slice(&[0u8; 32]);
    // SAFETY: both handles were made just above from exactly `x.len() + 1` and 8 four-byte words; the launch is
    // CubeCL's checked one.
    let (ax, ao) = unsafe { (BufferArg::from_raw_parts(xin, x.len() + 1), BufferArg::from_raw_parts(out.clone(), 8)) };
    df_canary::launch(client, CubeCount::Static(1, 1, 1), CubeDim::new_1d(1), ax, ao, x.len() as u32);
    let b = client.read_one(out).map_err(|e| format!("CubeCL: {e:?}"))?;
    let f = |i: usize| f32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
    Ok(((f(0), f(1)), Products { mul: (f(2), f(3)), mulf: (f(4), f(5)), sum_of_product: (f(6), f(7)) }))
}

/// Why double-float arithmetic cannot be trusted on this device (`None`: it can): the shared sum and product cases of
/// `gpu_df_check`. A run-time probe, because it depends on the compiler behind the runtime, not on the runtime's name:
/// wgpu loses the low part on Metal, and on NVIDIA's Vulkan driver (RTX 3090, 580.95, 2026-12-21).
pub fn df_refusal(client: &Client) -> Option<String> {
    let mut x = vec![1.0f32];
    x.extend(std::iter::repeat_n(2f32.powi(-30), 1000));
    for y in PRODUCT_INPUTS {
        match run_canary(client, &x, y) {
            Err(e) => return Some(e),
            Ok((sum, products)) => {
                if let Some(why) = sum_fault(sum).or_else(|| product_fault(y, products)) {
                    return Some(why);
                }
            }
        }
    }
    None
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
            for y in PRODUCT_INPUTS {
                eprintln!("CubeCL {name}: df products of {y}: {:?}", run_canary(&c, &[1.0], y).unwrap().1);
            }
            let refused = df_refusal(&c);
            if name == "wgpu" && refused.is_some() {
                eprintln!("CubeCL wgpu: refused, {}", refused.unwrap());
                continue;
            }
            assert_eq!(refused, None, "CubeCL {name}");
            check_df_canary(|x| run_canary(&c, x, 1.0).map(|r| r.0));
            crate::gpu_df_check::check_df_products(|y| run_canary(&c, &[1.0], y).map(|r| r.1));
            eprintln!("CubeCL {name}: df canary exact");
        }
    }
}
