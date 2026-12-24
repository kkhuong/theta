//! Intel `vrcpps` / `vrsqrtps` for the lanes those instructions actually
//! execute. The 12-bit mantissa tables were measured by running `rcpss` and
//! `rsqrtss` on this machine. They are not bytes taken from PioSOLVER.
//!
//! A positive normal ignores the low 11 fraction bits. `rcp` of exponent
//! `E` has exponent `253 - E` and the tabulated fraction. `rsqrt` uses one
//! table when `E - 127` is even and the other when it is odd, then shifts
//! the exponent by `-floor((E - 127) / 2)` from the reference exponent 126.
//! A zero or a denormal returns a signed infinity. A finite negative
//! `rsqrt` returns the quiet NaN `0xffc00000`. An infinity returns a signed
//! zero from `rcp`, and a positive zero from `rsqrt`. A NaN is made quiet
//! and otherwise keeps its payload.

const RCP_MANT: &[u8] = include_bytes!("avx_rcp.bin");

fn word(off: usize) -> u32 {
    let i = off * 4;
    u32::from_le_bytes([
        RCP_MANT[i],
        RCP_MANT[i + 1],
        RCP_MANT[i + 2],
        RCP_MANT[i + 3],
    ])
}

fn floor_div2(ub: i32) -> i32 {
    if ub >= 0 {
        ub / 2
    } else {
        -(((-ub) + 1) / 2)
    }
}

fn quiet_nan(bits: u32) -> u32 {
    bits | 0x0040_0000
}

/// Bits of `vrcpps` / `vrcpss` on the low lane.
pub(crate) fn rcp_bits(bits: u32) -> u32 {
    let sign = bits & 0x8000_0000;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 255 {
        if mant == 0 {
            return sign;
        }
        return quiet_nan(bits);
    }
    if exp == 0 {
        return sign | 0x7f80_0000;
    }
    let out_e = 253 - exp;
    if out_e >= 255 {
        return sign | 0x7f80_0000;
    }
    if out_e <= 0 {
        return sign;
    }
    let idx = (mant >> 11) as usize;
    sign | ((out_e as u32) << 23) | word(idx)
}

/// Bits of `vrsqrtps` / `vrsqrtss` on the low lane.
pub(crate) fn rsqrt_bits(bits: u32) -> u32 {
    let sign = bits & 0x8000_0000;
    let exp = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;
    if exp == 255 {
        if mant == 0 {
            return if sign == 0 { 0 } else { 0xffc0_0000 };
        }
        return quiet_nan(bits);
    }
    if exp == 0 {
        return sign | 0x7f80_0000;
    }
    if sign != 0 {
        return 0xffc0_0000;
    }
    let ub = exp - 127;
    let idx = (mant >> 11) as usize;
    let table = if ub & 1 == 0 { 4096 } else { 8192 };
    let ref_mant = word(table + idx) & 0x007f_ffff;
    let out_e = 126 - floor_div2(ub);
    if out_e >= 255 {
        return 0x7f80_0000;
    }
    if out_e <= 0 {
        return 0;
    }
    ((out_e as u32) << 23) | ref_mant
}

pub(crate) fn rcp_raw(x: f32) -> f32 {
    f32::from_bits(rcp_bits(x.to_bits()))
}

pub(crate) fn rsqrt_raw(x: f32) -> f32 {
    f32::from_bits(rsqrt_bits(x.to_bits()))
}

/// One Newton step on `vrsqrtss`, in the order at `0x140315dd6`:
/// `t = x * y`, `t = y * t + (-3)`, `h = y * (-0.5)`, `h * t`.
pub(crate) fn rsqrt_newton(x: f32) -> f32 {
    let y = rsqrt_raw(x);
    let t = x * y;
    let t = y.mul_add(t, f32::from_bits(0xc040_0000));
    let h = y * f32::from_bits(0xbf00_0000);
    h * t
}

/// One Newton step on `vrcpps`, fused as at `0x14017859d`:
/// `diff = x * r - 1`, then `r - r * diff`. The `1` is `0x140360d00`.
pub(crate) fn rcp_newton(x: f32) -> f32 {
    let r = rcp_raw(x);
    let diff = x.mul_add(r, -1.0);
    r.mul_add(-diff, r)
}

/// `sum * (y + y - y * (denom * y))` with `y = vrcpps(denom)`.
///
/// The order is `vrcpps`, `vaddps`, `vmulps`, `vmulps`, `vsubps`, `vmulps`
/// at `0x1400b7919`. Lane 168 of that function is a separate `vdivss`.
pub fn rcp_unfused_scale(sum: f32, denom: f32) -> f32 {
    let y = rcp_raw(denom);
    let two_y = y + y;
    let cy = denom * y;
    let ycy = y * cy;
    let newton = two_y - ycy;
    sum * newton
}

/// `q * (1 + ((bits of ratio, as i32) * 2^-23 - 127) * (ln2/200))`.
/// Both the vector `vfmsub` / `vfmadd` chain and the scalar `vfmadd132ss`
/// chain round this way. `2^-23` is `0x34000000`, `-127` is `0xc2fe0000`,
/// and `ln2/200` is `0x3b632166`.
pub(crate) fn bitlog(q: f32, ratio: f32) -> f32 {
    let mag = (ratio.to_bits() as i32 as f32)
        .mul_add(f32::from_bits(0x3400_0000), f32::from_bits(0xc2fe_0000));
    let factor = mag.mul_add(f32::from_bits(0x3b63_2166), 1.0);
    q * factor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measured_rcp_and_rsqrt_samples() {
        let samples = [
            (1.0f32, 0x3f7f_f000u32, 0x3f7f_f000u32),
            (0.5, 0x3fff_f000, 0x3fb4_f800),
            (2.0, 0x3eff_f000, 0x3f34_f800),
            (0.01, 0x42c8_0000, 0x4120_0000),
            (100.0, 0x3c23_d000, 0x3dcc_c800),
            (1.5, 0x3f2a_a000, 0x3f51_0000),
        ];
        for (x, rcp, rsqrt) in samples {
            assert_eq!(rcp_raw(x).to_bits(), rcp, "rcp {x}");
            assert_eq!(rsqrt_raw(x).to_bits(), rsqrt, "rsqrt {x}");
        }
        assert_eq!(rcp_raw(-1.0).to_bits(), 0xbf7f_f000);
        assert_eq!(rsqrt_raw(-1.0).to_bits(), 0xffc0_0000);
        assert_eq!(rcp_raw(0.0).to_bits(), 0x7f80_0000);
        assert_eq!(rcp_raw(-0.0).to_bits(), 0xff80_0000);
        assert_eq!(rsqrt_raw(0.0).to_bits(), 0x7f80_0000);
        assert_eq!(rcp_bits(0x7f80_0001), 0x7fc0_0001);
        assert_eq!(rcp_raw(f32::from_bits(0x3fc1_2345)).to_bits(), 0x3f29_a800);
    }

    #[test]
    fn newton_step_matches_the_scalar_order() {
        let x = 1.0f32;
        let y = rsqrt_raw(x);
        let t = x * y;
        let t = y.mul_add(t, f32::from_bits(0xc040_0000));
        let h = y * f32::from_bits(0xbf00_0000);
        assert_eq!(rsqrt_newton(x).to_bits(), (h * t).to_bits());
        assert_ne!(rsqrt_newton(x).to_bits(), rsqrt_raw(x).to_bits());
        assert_ne!(rsqrt_newton(x).to_bits(), (1.0 / x.sqrt()).to_bits());
    }

    #[test]
    fn rcp_newton_matches_the_fused_step() {
        let mut differed = false;
        for x in [0.2f32, 0.3, 1.1, 7.0] {
            let r = rcp_raw(x);
            let diff = x.mul_add(r, -1.0);
            let fused = r.mul_add(-diff, r);
            assert_eq!(rcp_newton(x).to_bits(), fused.to_bits(), "{x}");
            if fused.to_bits() != r.to_bits() && fused.to_bits() != (1.0 / x).to_bits() {
                differed = true;
            }
        }
        assert!(differed);
    }

    #[test]
    fn unfused_scale_follows_the_class_mean_order() {
        let sum = 1.0f32;
        let denom = 6.0f32;
        let y = rcp_raw(denom);
        let newton = (y + y) - (y * (denom * y));
        let scaled = sum * newton;
        assert_eq!(rcp_unfused_scale(sum, denom).to_bits(), scaled.to_bits());
        assert_ne!(scaled.to_bits(), (sum / denom).to_bits());
        assert_ne!(scaled.to_bits(), (sum * y).to_bits());
    }
}
