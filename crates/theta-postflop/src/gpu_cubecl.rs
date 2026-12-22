//! The subtree-major DCFR walk written once in Rust with CubeCL (feature `gpu-cubecl`, off by default; an evaluation,
//! results/gpu_cubecl_2026-12-20). CubeCL (github.com/tracel-ai/cubecl, MIT OR Apache-2.0, the Burn project's GPU
//! language) turns the `#[cube]` functions below into MSL (its native Metal runtime, or wgpu's Metal backend), WGSL,
//! SPIR-V (Vulkan) or CUDA C++ at run time.
//!
//! The kernel is a line-for-line port of the hand-written WGSL kernel (`gpu_wgpu.wgsl`, retired 2026-12-22; the Metal original is
//! `gpu_subtree.rs`) over the same host plan (`subtree_plan`) and the same table layout, so the arithmetic is the same
//! operations in the same order: on one adapter, without fast math, it gives the WGSL kernel's bits. What differs:
//! - WGSL's per-level `visit_D` functions (WGSL has no recursion) are one Rust function recursing on a comptime depth;
//!   CubeCL inlines every level into one kernel.
//! - Rows (each thread's `HPT` hands) are local arrays passed by reference with an output array, not by value.
//! - Module-level private variables are a `Ctx` struct.
//!
//! Since 2026-12-20 (Kevin: native Metal stays on the Mac, CubeCL is the GPU kernel everywhere else) `gpu_kernel`
//! routes `device: "gpu"` here off macOS (CUDA when built and its driver starts, else wgpu: Vulkan, DX12), and on the
//! Mac with `THETA_GPU_KERNEL=cubecl` (CubeCL's native Metal runtime: the proxy measurement). [`device`] is the
//! process's one device. The bench (`examples/cubecl_bench.rs`) and the tests compare it with the CPU kernel and the
//! hand-written kernels.

use cubecl::prelude::*;
use cubecl::server::Handle;
/// CubeCL 0.11 keeps its `Runtime` trait out of the prelude (launches take a type-erased `Client`); the runtimes'
/// `client` constructor is that trait's.
pub use cubecl::__private::Runtime;

use crate::subtree_plan::{self, Cut, Plan, PlanOptions};
use crate::Game;
use crate::subtree_plan::bounds;

/// The plan, the shape and `bounds::check` for a solver.
mod setup;
use setup::{check, lens_of, mirrored, plan_of, shape_of};

const ACTION: u32 = 0;
const CHANCE: u32 = 1;
const FOLD: u32 = 2;
const NONE: u32 = 0xFFFF;
const LOCK: u32 = subtree_plan::LOCK;

/// The kernel's shape, fixed when it is compiled (the WGSL kernel's prepended constants).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    pub tg: usize,
    pub hpt: usize,
    pub maxh: usize,
    pub amax: usize,
    pub dmax: usize,
    pub nb: usize,
    pub sweep: usize,
    pub parts: usize,
    pub nct: usize,
    pub ng: usize,
    pub li: bool,
    /// Levels of `visit` (the tree depth + 1); the level after them is worth 0.
    pub levels: usize,
    /// The sweep's prefix sums with plane (simdgroup / warp) operations, the native Metal kernel's design
    /// (`gpu_subtree.rs`): one chunk of the sorted row per plane of 32, the card segments one per plane at a time.
    /// Needs a plane size of exactly 32 (Apple, NVIDIA); `THETA_CUBECL_PLANE=1`.
    pub plane: bool,
    /// Planes per cube (tg / 32) and card segments per plane (52 / planes, rounded up).
    pub nsg: usize,
    pub ncb: usize,
    /// Node records a cube caches in workgroup memory (the native Metal kernel's NCAP; 0: none; `THETA_CUBECL_CACHE=1`):
    /// a unit (or the top tree) of at most this many nodes is read from workgroup memory, with its terminals'
    /// coefficients. The cut keeps units under it.
    pub ncap: usize,
    /// Rows of `maxh` floats in the sweep rows: the top walk prefetches the unit roots' value rows there.
    pub wrows: usize,
    /// The tree has a lock (`subtree_plan::Plan::lk`, the table's word 14): the lock path is compiled in; else the
    /// plain kernel.
    pub locks: bool,
    /// Tests: fill workgroup memory with garbage before anything else (what a device that does not zero it may hold
    /// from an earlier dispatch); the bits must not change.
    pub poison: bool,
    /// The tree has 8-bit rows (the compact storage's river decisions, `subtree_plan::R8`): the 8-bit decode in regret
    /// matching and the DCFR+ encoder on the way out (the native Metal kernel's `R8ROWS`). Off: the f32 code exactly.
    pub r8: bool,
    /// Exact bunching: every terminal is a direct loop over the opponent's hands weighted by its board's matrix
    /// (`subtree_plan::BunchingTables`) instead of the prefix-sum sweep.
    pub bx: bool,
    /// The 16-bit storage (2026-12-21; every decision): each entry's i16 regret and u16 strategy sum in one u32 word of
    /// the packed-row buffer (`fp8`: regret in the low half), the row's scales at `sc8[2 aux]` and `sc8[2 aux + 1]`;
    /// decoded as `Packed::load_regrets` / `load_strat`, encoded as `store_regrets` / `store_strat` (`encode16`).
    pub r16: bool,
    /// `THETA_STOCHASTIC_ROUNDING`'s mode for the 16-bit rows (`tree::stochastic_mode`: 0 nearest, 1 all, 2 the sums).
    pub stoch: u32,
    /// A suit-isomorphic (reduced) tree kept reduced (2026-12-22, the WGSL kernel's `MRSIZE > 1`, ported before its
    /// retirement): a traverser's decision reads its children's values through the hands' orbits under the swaps its
    /// board keeps (`Plan::orb`), and a chance node adds the left-out cards' values as its representatives' with the
    /// traverser's suits swapped (`Plan::mir`, `Plan::perm`), through one more row of workgroup memory (`Wg::mr`).
    pub mr: bool,
}

/// An 8-bit row's left-out hand (`Plan::lt8`) and a row that keeps every hand (`Plan::lo8`).
const NONE32: u32 = 0xFFFF_FFFF;
/// `GNode::kp` bit of an 8-bit row (`subtree_plan::R8`).
const R8: u32 = 0x2000;

/// The per-thread state the WGSL kernel keeps in private variables.
#[derive(CubeType)]
struct Ctx {
    lid: usize,
    ct: u32,
    co: u32,
    nt: usize,
    no: usize,
    toff: usize,
    ooff: usize,
    top: bool,
    s0: u32,
    tbase: usize,
    tb: usize,
    fk: usize,
    off_hands: usize,
    off_oh: usize,
    off_th: usize,
    off_loff: usize,
    off_seg: usize,
    off_coef: usize,
    /// The locked decisions' entries (`subtree_plan::lock_entry`, f32 bits) in `tab`.
    off_lk: usize,
    pos: f32,
    neg: f32,
    gamma: f32,
    /// This cube's node records are in `Wg::tn` / `Wg::cf` (its unit fits `Shape::ncap`).
    cached: bool,
    /// The unit's showdown layout (`Plan::ulay`, 0: none), held in registers as `Lays::lh`.
    lh: u32,
    /// The 8-bit rows' tables in `tab` (`Plan::lo8`, `Plan::lt8`) and exact bunching's strengths
    /// (`BunchingTables::strength`); the hands of each player.
    off_lo8: usize,
    off_lt8: usize,
    off_str: usize,
    n0: usize,
    n1: usize,
    /// A reduced tree's tables in `tab` (`Plan::mir`, `Plan::perm`, `Plan::orb`; words 15-17).
    off_mir: usize,
    off_perm: usize,
    off_orb: usize,
}

/// Where this thread's hands are in an 8-bit row (the native Metal kernel's `Keep`): `k` hands per action row and each
/// hand's index in it (`j`, NONE32: a left-out hand, whose regrets are 0), the row's scale, and the row's codes of this
/// thread's hands (`codes[a * hpt + q]`), read once per visit.
#[derive(CubeType)]
struct Keep {
    k: u32,
    j: Array<u32>,
    sc: f32,
    r8: bool,
    codes: Array<u32>,
    /// A 16-bit row (`Shape::r16`; `r8` is set too: a packed row): `sc` is its regrets' decode factor (scale / 32767),
    /// `sd` its sums' (scale / 65535), and `codes` hold the words (regret and sum) of this thread's hands.
    sd: f32,
}

/// One sweep layout as this thread needs it, in registers (the native Metal kernel's `Lay`): its hands' `th` entries
/// (5 words each), its opponent hands' `oh` entries (2 words each), its plane's card segment bounds, the sorted row's
/// length.
#[derive(CubeType)]
struct Lay {
    e: Array<u32>,
    w: Array<u32>,
    cb: Array<u32>,
    cbn: Array<u32>,
    ns: u32,
}

/// The fold layout (layout 0) and the unit's showdown layout, loaded once per cube.
#[derive(CubeType)]
struct Lays {
    l0: Lay,
    lh: Lay,
}

/// Workgroup memory: the sweep rows, the chunk totals and their group totals, the card parts' totals, the reach flags.
#[derive(CubeType)]
struct Wg {
    w: Shared<[f32]>,
    t1: Shared<[f32]>,
    g: Shared<[f32]>,
    ctot: Shared<[f32]>,
    flags: Shared<[Atomic<u32>]>,
    /// The cached node records (8 words each) and terminal coefficients (4 floats each).
    tn: Shared<[u32]>,
    cf: Shared<[f32]>,
    /// The encoders' first and last entries of the row (8-bit: 0 and 1; 16-bit: the regrets' 0 and 1, the sums' 2 and 3).
    red: Shared<[f32]>,
    /// A reduced tree's twins' values pass through this row (`Shape::mr`: `maxh` floats, else 1).
    mr: Shared<[f32]>,
}

/// crate::fp8's code `c` with the row's scale `s` (`decode_one`): 0 for code 0, else the f32 with bits
/// (1791 + c) << 19, times the scale.
#[cube]
fn dec8(c: u32, s: f32) -> f32 {
    let mut x = 0.0f32;
    if c != 0 {
        x = f32::reinterpret((1791u32 + c) << 19u32) * s;
    }
    x
}

/// The full 64-bit product of two u32 as (low, high) words, from 16-bit halves (WGSL has no 64-bit integers).
#[cube]
fn mul_wide(a: u32, b: u32) -> (u32, u32) {
    let a0 = a & 0xFFFFu32;
    let a1 = a >> 16u32;
    let b0 = b & 0xFFFFu32;
    let b1 = b >> 16u32;
    let p00 = a0 * b0;
    let p01 = a0 * b1;
    let p10 = a1 * b0;
    let p11 = a1 * b1;
    let mid = (p00 >> 16u32) + (p01 & 0xFFFFu32) + (p10 & 0xFFFFu32);
    let lo = (p00 & 0xFFFFu32) | (mid << 16u32);
    let hi = p11 + (p01 >> 16u32) + (p10 >> 16u32) + (mid >> 16u32);
    (lo, hi)
}

/// The low 32 bits of crate::fp8's row seed (`seed_of`: the only bits `bits8` reads) from the row's scale, first and
/// last values and length, with the 64-bit arithmetic in pairs of u32 words.
#[cube]
fn seed8(scale: f32, first: f32, last: f32, len: u32) -> u32 {
    let s = u32::reinterpret(scale);
    let f = u32::reinterpret(first);
    let l = u32::reinterpret(last);
    // z = (s << 32) ^ f ^ rotl(l, 17) ^ rotl(len, 41) ^ 0xA0761D64_78BD642F
    let mut lo = f ^ (l << 17u32) ^ (len >> 23u32) ^ 0x78BD_642Fu32;
    let mut hi = s ^ (l >> 15u32) ^ (len << 9u32) ^ 0xA076_1D64u32;
    // z ^= z >> 30
    lo ^= (lo >> 30u32) | (hi << 2u32);
    hi ^= hi >> 30u32;
    // z *= 0xBF58476D_1CE4E5B9 (mod 2^64)
    let (pl, ph) = mul_wide(lo, 0x1CE4_E5B9u32);
    let h2 = ph + lo * 0xBF58_476Du32 + hi * 0x1CE4_E5B9u32;
    // z ^ (z >> 27), low word
    pl ^ ((pl >> 27u32) | (h2 << 5u32))
}

/// crate::fp8's `bits`: 32 random bits of entry `e` from the row's seed.
#[cube]
fn bits8(seed: u32, e: u32) -> u32 {
    let mut z = seed ^ (e * 0x9E37_79B9u32);
    z = (z ^ (z >> 16u32)) * 0x85EB_CA6Bu32;
    z = (z ^ (z >> 13u32)) * 0xC2B2_AE35u32;
    z ^ (z >> 16u32)
}

/// crate::fp8's `encode_one`: `x` in scale units, unbiased stochastic rounding with the random bits `r`.
#[cube]
fn enc8(x0: f32, r: u32) -> u32 {
    let x = max(x0, 0.0f32);
    let k = (u32::reinterpret(x) + (r & 0x7_FFFFu32)) >> 19u32;
    let mut normal = 1u32;
    if k > 1792u32 {
        normal = k - 1791u32;
    }
    normal = min(normal, 255u32);
    let mut c = 0u32;
    if x >= f32::new(1.0_f32 / 32768.0) {
        c = normal;
    } else if f32::cast_from(r >> 8u32) * f32::new(1.0_f32 / 16777216.0) < x * f32::new(32768.0_f32) {
        c = 1u32;
    }
    c
}

/// A 16-bit row's regret from its word (`Shape::r16`: the i16 in the low half) and decode factor (scale / 32767), as
/// `Packed::load_regrets`: the code as f32 times the factor.
#[cube]
fn dec16(w: u32, f: f32) -> f32 {
    let v = w & 0xFFFFu32;
    let mut x = f32::cast_from(v);
    if v >= 32768u32 {
        x -= f32::new(65536.0_f32);
    }
    x * f
}

/// A 16-bit row's strategy sum from its word (the u16 in the high half) and decode factor (scale / 65535).
#[cube]
fn dec16s(w: u32, f: f32) -> f32 {
    f32::cast_from(w >> 16u32) * f
}

/// tree.rs's `dither_seed` (the 16-bit rows' rounding) from the row's scale and first and last values: the 64-bit seed
/// as (low, high) words.
#[cube]
fn seed16(scale: f32, first: f32, last: f32) -> (u32, u32) {
    let s = u32::reinterpret(scale);
    let f = u32::reinterpret(first);
    let l = u32::reinterpret(last);
    // z = (s << 32) ^ f ^ rotl(l, 17) ^ 0x9E3779B9_7F4A7C15
    let mut lo = f ^ (l << 17u32) ^ 0x7F4A_7C15u32;
    let mut hi = s ^ (l >> 15u32) ^ 0x9E37_79B9u32;
    // z = (z ^ (z >> 30)) * 0xBF58476D_1CE4E5B9
    lo ^= (lo >> 30u32) | (hi << 2u32);
    hi ^= hi >> 30u32;
    let (pl, ph) = mul_wide(lo, 0x1CE4_E5B9u32);
    let h2 = ph + lo * 0xBF58_476Du32 + hi * 0x1CE4_E5B9u32;
    // z ^ (z >> 27)
    (pl ^ ((pl >> 27u32) | (h2 << 5u32)), h2 ^ (h2 >> 27u32))
}

/// tree.rs's `dither`: a uniform number in [0, 1) for entry `i` of a row with seed (`lo`, `hi`): the top 24 bits of
/// (seed + i * 0x9E3779B9_7F4A7C15) * 0xD1B54A32_D192ED03 (mod 2^64).
#[cube]
fn dither16(lo: u32, hi: u32, i: u32) -> f32 {
    let (il, ih0) = mul_wide(i, 0x7F4A_7C15u32);
    let ih = ih0 + i * 0x9E37_79B9u32;
    let zl = lo + il;
    let mut zh = hi + ih;
    if zl < il {
        zh += 1u32;
    }
    let (_pl, ph) = mul_wide(zl, 0xD192_ED03u32);
    let top = ph + zl * 0xD1B5_4A32u32 + zh * 0xD192_ED03u32;
    f32::cast_from(top >> 8u32) * f32::new(1.0_f32 / 16777216.0)
}

/// Rust's `f32::round` (half away from zero), which WGSL's `round` (half to even) is not.
#[cube]
fn round_away(u: f32) -> f32 {
    let a = u.abs();
    let mut r = a.floor();
    if a - r >= f32::new(0.5_f32) {
        r += 1.0f32;
    }
    if u < 0.0f32 {
        r = -r;
    }
    r
}

/// One 16-bit code (`Packed::store_regrets` / `store_strat`): `x` times the row's encoding factor `f`, to nearest or
/// `floor(x f + dither)` (`stoch`), clamped to [lo, hi] as Rust's saturating cast; as the u16 bits.
#[cube]
#[allow(clippy::too_many_arguments)]
fn code16(x: f32, f: f32, lo: u32, hi: u32, e: u32, stoch: bool, min_c: f32, max_c: f32) -> u32 {
    let u = x * f;
    let mut c = 0.0f32;
    if stoch {
        c = (u + dither16(lo, hi, e)).floor();
    } else {
        c = round_away(u);
    }
    c = c.clamp(min_c, max_c);
    if c < 0.0f32 {
        c += f32::new(65536.0_f32);
    }
    u32::cast_from(c)
}

/// A 16-bit decision of the traverser on the way out (the native Metal kernel's `encode16`): the new regrets `y` (in
/// `buf`) and sums `z` (in `sb`) of this thread's hands, every action, encoded as `Packed::store_regrets` /
/// `store_strat` do: each row's scale (the largest |regret|, the largest sum, from 0), regrets to nearest (`stoch` 1:
/// stochastically), sums stochastically (`stoch` 0: to nearest), the seeds from each row's scale and first and last
/// entries. Each entry's regret and sum are one u32 word only this thread writes. Five barriers: before (the sweep
/// that may have just read `t1` / `g`), and two per maximum. Every thread read the old scales in `keep_of`; lane 0
/// writes the new ones at the end.
#[cube]
#[allow(clippy::too_many_arguments)]
fn encode16(fp8: &mut [Atomic<u32>], sc8: &mut [f32], c: &mut Ctx, wg: &mut Wg, kk: &Keep, roff: usize, aux: usize, na: usize, buf: &Array<f32>, sb: &Array<f32>, #[comptime] s: Shape) {
    sync_cube();
    let mut mr = 0.0f32;
    let mut ms = 0.0f32;
    #[unroll]
    for q in 0..s.hpt {
        let j = kk.j[q];
        if j != NONE32 {
            for a in 0..na {
                mr = max(mr, buf[a * s.hpt + q].abs());
                ms = max(ms, sb[a * s.hpt + q]);
            }
            if j == 0 {
                wg.red[0] = buf[q];
                wg.red[2] = sb[q];
            }
            if j == kk.k - 1 {
                wg.red[1] = buf[(na - 1) * s.hpt + q];
                wg.red[3] = sb[(na - 1) * s.hpt + q];
            }
        }
    }
    wg.t1[c.lid] = mr;
    sync_cube();
    if c.lid < s.ng {
        let i0 = c.lid * 32;
        let i1 = min(i0 + 32, s.tg);
        let mut mm = 0.0f32;
        for i in i0..i1 {
            mm = max(mm, wg.t1[i]);
        }
        wg.g[c.lid] = mm;
    }
    sync_cube();
    let mut sr = 0.0f32;
    for i in 0..s.ng {
        sr = max(sr, wg.g[i]);
    }
    wg.t1[c.lid] = ms;
    sync_cube();
    if c.lid < s.ng {
        let i0 = c.lid * 32;
        let i1 = min(i0 + 32, s.tg);
        let mut mm = 0.0f32;
        for i in i0..i1 {
            mm = max(mm, wg.t1[i]);
        }
        wg.g[c.lid] = mm;
    }
    sync_cube();
    let mut ss = 0.0f32;
    for i in 0..s.ng {
        ss = max(ss, wg.g[i]);
    }
    let mut er = 0.0f32;
    if sr > 0.0f32 {
        er = f32::new(32767.0_f32) / sr;
    }
    let mut es = 0.0f32;
    if ss > 0.0f32 {
        es = f32::new(65535.0_f32) / ss;
    }
    let (rl, rh) = seed16(sr, wg.red[0], wg.red[1]);
    let (sl, sh) = seed16(ss, wg.red[2], wg.red[3]);
    let k = kk.k as usize;
    #[unroll]
    for q in 0..s.hpt {
        let j = kk.j[q];
        if j != NONE32 {
            for a in 0..na {
                let e = a * k + j as usize;
                let cr = code16(buf[a * s.hpt + q], er, rl, rh, e as u32, comptime!(s.stoch == 1), f32::new(-32768.0_f32), f32::new(32767.0_f32));
                let cs = code16(sb[a * s.hpt + q], es, sl, sh, e as u32, comptime!(s.stoch != 0), 0.0f32, f32::new(65535.0_f32));
                fp8[roff + e].store(cr | (cs << 16u32));
            }
        }
    }
    if c.lid == 0 {
        sc8[2 * aux] = sr;
        sc8[2 * aux + 1] = ss;
    }
}

#[cube]
fn zero_row(r: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        r[q] = 0.0;
    }
}

#[cube]
fn copy_row(src: &Array<f32>, dst: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        dst[q] = src[q];
    }
}

/// Field f of node v of this workgroup's table: from the workgroup's cache when its range fits, else device memory.
#[cube]
fn nd(tab: &[u32], c: &mut Ctx, wg: &mut Wg, v: u32, #[comptime] f: usize) -> u32 {
    let mut x = 0u32;
    if c.cached {
        x = wg.tn[(v - c.s0) as usize * 8 + f];
    } else {
        x = tab[c.tbase + v as usize * 8 + f];
    }
    x
}

/// Layout `l` for this thread (`load_lay` of the native kernel).
#[cube]
fn load_lay(tab: &[u32], c: &Ctx, l: usize, #[comptime] s: Shape) -> Lay {
    let co = c.co as usize;
    let ct = c.ct as usize;
    let ohb = c.off_oh + tab[c.off_loff + (l * 2 + co) * 2] as usize * 2;
    let thb = c.off_th + tab[c.off_loff + (l * 2 + ct) * 2 + 1] as usize * 5;
    let sgb = c.off_seg + (l * 2 + co) * 54;
    let mut e = Array::<u32>::new(s.hpt * 5);
    let mut w = Array::<u32>::new(s.hpt * 2);
    let mut cb = Array::<u32>::new(s.ncb);
    let mut cbn = Array::<u32>::new(s.ncb);
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        #[unroll]
        for k in 0..5 {
            let mut x = 0u32;
            if h < c.nt {
                x = tab[thb + h * 5 + k];
            }
            e[q * 5 + k] = x;
        }
        #[unroll]
        for k in 0..2 {
            let mut x = 0xFFFF_FFFFu32;
            if h < c.no {
                x = tab[ohb + h * 2 + k];
            }
            w[q * 2 + k] = x;
        }
    }
    let sg = c.lid / 32;
    #[unroll]
    for k in 0..s.ncb {
        let y = sg + k * s.nsg;
        let mut a = 0u32;
        let mut b = 0u32;
        if y <= 52 {
            a = tab[sgb + y];
        }
        if y < 52 {
            b = tab[sgb + y + 1];
        }
        cb[k] = a;
        cbn[k] = b;
    }
    Lay { e, w, cb, cbn, ns: tab[sgb + 53] }
}

/// Whether some opponent hand has reach (three flags in rotation, as the WGSL kernel).
#[cube]
fn any_reach(ro: &Array<f32>, c: &mut Ctx, wg: &mut Wg, #[comptime] s: Shape) -> bool {
    let mut hit = false;
    #[unroll]
    for q in 0..s.hpt {
        if ro[q] > 0.0 {
            hit = true;
        }
    }
    let k = c.fk;
    c.fk = (c.fk + 1) % 3;
    if hit {
        wg.flags[k].fetch_or(1u32);
    }
    sync_cube();
    let r = wg.flags[k].load();
    if c.lid == 0 {
        wg.flags[(k + 2) % 3].store(0u32);
    }
    r != 0
}

#[cube]
fn holds(hc: u32, card: u32) -> bool {
    (hc & 255) == card || (hc >> 8) == card
}

#[cube]
fn prefix_s(wg: &mut Wg, sb: usize, i: usize, k1: usize) -> f32 {
    let ch = i / k1;
    let gi = ch / 32;
    let mut acc = 0.0f32;
    for g in 0..gi {
        acc += wg.g[g];
    }
    wg.w[sb + i] + wg.t1[ch] + acc
}

/// Word k of this thread's hand q's `oh` entry: from the registers (`which` 0: the fold layout, 1: the unit's showdown
/// layout), else device memory.
#[cube]
fn ow(tab: &[u32], lays: &Lays, which: u32, ohb: usize, j: usize, q: usize, #[comptime] k: usize) -> u32 {
    let mut x = 0u32;
    if which == 0 {
        x = lays.l0.w[q * 2 + k];
    } else if which == 1 {
        x = lays.lh.w[q * 2 + k];
    } else {
        x = tab[ohb + j * 2 + k];
    }
    x
}

/// Word k of this thread's hand q's `th` entry (as `ow`).
#[cube]
fn tw(tab: &[u32], lays: &Lays, which: u32, thb: usize, h: usize, q: usize, #[comptime] k: usize) -> u32 {
    let mut x = 0u32;
    if which == 0 {
        x = lays.l0.e[q * 5 + k];
    } else if which == 1 {
        x = lays.lh.e[q * 5 + k];
    } else {
        x = tab[thb + h * 5 + k];
    }
    x
}

/// The bounds of this plane's k-th card segment (start, end + 1), as `ow`.
#[cube]
fn segb(tab: &[u32], lays: &Lays, which: u32, sgb: usize, seg: usize, #[comptime] k: usize) -> (usize, usize) {
    let mut a = 0u32;
    let mut b = 0u32;
    if which == 0 {
        a = lays.l0.cb[k];
        b = lays.l0.cbn[k];
    } else if which == 1 {
        a = lays.lh.cb[k];
        b = lays.lh.cbn[k];
    } else {
        a = tab[sgb + seg];
        b = tab[sgb + seg + 1];
    }
    (a as usize, b as usize)
}

/// A terminal's values for the traverser's hands (the WGSL kernel's `sweep`). The fold layout and the unit's showdown
/// layout come from registers and the coefficients from the cube's cache (the native Metal kernel's design).
#[cube]
#[allow(clippy::too_many_arguments)]
fn sweep(tab: &[u32], c: &mut Ctx, wg: &mut Wg, lays: &Lays, v: u32, lc: u32, aux: u32, kind: u32, ro: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    let rb = c.tb * s.sweep;
    let sb = rb + s.maxh;
    let cb = sb + s.maxh + 1;
    let l = (lc & 0xFFFFFF) as usize;
    let co = c.co as usize;
    let ct = c.ct as usize;
    let sgb = c.off_seg + (l * 2 + co) * 54;
    let mut which = 2u32;
    let mut ohb = 0usize;
    let mut thb = 0usize;
    let mut ns = 0usize;
    if l == 0 {
        which = 0u32;
        ns = lays.l0.ns as usize;
    } else if l as u32 == c.lh {
        which = 1u32;
        ns = lays.lh.ns as usize;
    } else {
        ohb = c.off_oh + tab[c.off_loff + (l * 2 + co) * 2] as usize * 2;
        thb = c.off_th + tab[c.off_loff + (l * 2 + ct) * 2 + 1] as usize * 5;
        ns = tab[sgb + 53] as usize;
    }
    let mut cf0 = 0.0f32;
    let mut cf1 = 0.0f32;
    let mut cf2 = 0.0f32;
    let mut cf3 = 0.0f32;
    if c.cached {
        let ci = (v - c.s0) as usize * 4;
        cf0 = wg.cf[ci];
        cf1 = wg.cf[ci + 1];
        cf2 = wg.cf[ci + 2];
        cf3 = wg.cf[ci + 3];
    } else {
        let ci = c.off_coef + (aux as usize * 2 + ct) * 4;
        cf0 = f32::reinterpret(tab[ci]);
        cf1 = f32::reinterpret(tab[ci + 1]);
        cf2 = f32::reinterpret(tab[ci + 2]);
        cf3 = f32::reinterpret(tab[ci + 3]);
    }
    if comptime!(s.nb == 1) {
        sync_cube();
    }
    #[unroll]
    for q in 0..s.hpt {
        let j = c.lid + q * s.tg;
        if j < c.no {
            let x = ro[q];
            wg.w[rb + j] = x;
            let w0 = ow(tab, lays, which, ohb, j, q, 0usize);
            let ps = w0 & 0xFFFF;
            let c0 = w0 >> 16;
            if ps != NONE {
                wg.w[sb + ps as usize] = x;
            }
            if c0 != NONE {
                wg.w[cb + c0 as usize] = x;
                wg.w[cb + (ow(tab, lays, which, ohb, j, q, 1usize) & 0xFFFF) as usize] = x;
            }
        }
    }
    sync_cube();
    let mut total = 0.0f32;
    let mut k1 = 1usize;
    let mut pre = 0.0f32;
    if comptime!(s.plane) {
        // The native Metal kernel's sweep: one chunk of the sorted row per plane, exclusive prefix by plane scans,
        // the chunk's total in t1; card segments one per plane at a time, each segment's total in the slot after it.
        let sg = c.lid / 32;
        let ln = c.lid % 32;
        k1 = (ns + s.nsg - 1) / s.nsg;
        {
            let a0 = sg * k1;
            let a1 = min(ns, a0 + k1);
            let mut carry = 0.0f32;
            let mut b = a0;
            while b < a1 {
                let i = b + ln;
                let mut x = 0.0f32;
                if i < a1 {
                    x = wg.w[sb + i];
                }
                let ex = plane_exclusive_sum(x);
                if i < a1 {
                    wg.w[sb + i] = carry + ex;
                }
                carry += plane_sum(x);
                b += 32;
            }
            if ln == 0 {
                wg.t1[sg] = carry;
            }
        }
        #[unroll]
        for k in 0..s.ncb {
            let seg = sg + k * s.nsg;
            if seg < 52 {
                let (c0, c1n) = segb(tab, lays, which, sgb, seg, k);
                let c1 = c1n - 1;
                let mut carry = 0.0f32;
                let mut b = c0;
                while b < c1 {
                    let i = b + ln;
                    let mut y = 0.0f32;
                    if i < c1 {
                        y = wg.w[cb + i];
                    }
                    let ex = plane_exclusive_sum(y);
                    if i < c1 {
                        wg.w[cb + i] = carry + ex;
                    }
                    carry += plane_sum(y);
                    b += 32;
                }
                if ln == 0 {
                    wg.w[cb + c1] = carry;
                }
            }
        }
        sync_cube();
        let mut stv = 0.0f32;
        if ln < s.nsg {
            stv = wg.t1[ln];
        }
        pre = plane_exclusive_sum(stv);
        total = plane_sum(stv);
    } else {
        k1 = max((ns + s.tg - 1) / s.tg, 1usize);
        {
            let a0 = min(c.lid * k1, ns);
            let a1 = min(a0 + k1, ns);
            let mut carry = 0.0f32;
            for i in a0..a1 {
                let x = wg.w[sb + i];
                wg.w[sb + i] = carry;
                carry += x;
            }
            wg.t1[c.lid] = carry;
        }
        let mut j = c.lid;
        while j < s.nct {
            let sg = j / s.parts;
            let part = j % s.parts;
            let c0 = tab[sgb + sg] as usize;
            let c1 = tab[sgb + sg + 1] as usize - 1;
            let pl = (c1 - c0 + s.parts - 1) / s.parts;
            let a0 = min(c0 + part * pl, c1);
            let a1 = min(a0 + pl, c1);
            let mut carry = 0.0f32;
            for i in a0..a1 {
                let x = wg.w[cb + i];
                wg.w[cb + i] = carry;
                carry += x;
            }
            wg.ctot[j] = carry;
            j += s.tg;
        }
        sync_cube();
        if c.lid < s.ng {
            let a0 = c.lid * 32;
            let a1 = min(a0 + 32, s.tg);
            let mut carry = 0.0f32;
            for i in a0..a1 {
                let x = wg.t1[i];
                wg.t1[i] = carry;
                carry += x;
            }
            wg.g[c.lid] = carry;
        }
        let mut j = c.lid;
        while j < s.nct {
            let sg = j / s.parts;
            let part = j % s.parts;
            let c0 = tab[sgb + sg] as usize;
            let c1 = tab[sgb + sg + 1] as usize - 1;
            let pl = (c1 - c0 + s.parts - 1) / s.parts;
            let a0 = min(c0 + part * pl, c1);
            let a1 = min(a0 + pl, c1);
            let mut off = 0.0f32;
            for k in sg * s.parts..j {
                off += wg.ctot[k];
            }
            if part > 0 {
                for i in a0..a1 {
                    wg.w[cb + i] += off;
                }
            }
            if part == s.parts - 1 {
                wg.w[cb + c1] = off + wg.ctot[j];
            }
            j += s.tg;
        }
        sync_cube();
        for g in 0..s.ng {
            total += wg.g[g];
        }

    }
    let mut plo = Array::<f32>::new(s.hpt);
    let mut phi = Array::<f32>::new(s.hpt);
    if comptime!(s.plane) {
        #[unroll]
        for q in 0..s.hpt {
            let h = c.lid + q * s.tg;
            let mut klo = 0u32;
            let mut khi = 0u32;
            if h < c.nt && kind != FOLD {
                let t0 = tw(tab, lays, which, thb, h, q, 0usize);
                let lo = (t0 & 0xFFFF) as usize;
                let hi = (t0 >> 16) as usize;
                if lo < ns {
                    klo = (lo / k1) as u32;
                }
                if hi < ns {
                    khi = (hi / k1) as u32;
                }
            }
            plo[q] = plane_shuffle(pre, klo);
            phi[q] = plane_shuffle(pre, khi);
        }
    }
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut v = 0.0f32;
        if h < c.nt && total != 0.0 {
            let t0 = tw(tab, lays, which, thb, h, q, 0usize);
            let t1 = tw(tab, lays, which, thb, h, q, 1usize);
            let t2 = tw(tab, lays, which, thb, h, q, 2usize);
            let t3 = tw(tab, lays, which, thb, h, q, 3usize);
            let t4 = tw(tab, lays, which, thb, h, q, 4usize);
            let lo = t0 & 0xFFFF;
            let hi = t0 >> 16;
            let ena = (t2 & 0xFFFF) as usize;
            let enb = (t3 >> 16) as usize;
            let same = i32::reinterpret(t4 << 16) >> 16;
            if kind == FOLD || lo != NONE {
                let mut back = 0.0f32;
                if same >= 0 {
                    back = wg.w[rb + same as usize];
                }
                let matched = total - wg.w[cb + ena] - wg.w[cb + enb] + back;
                if kind == FOLD {
                    v = cf0 * matched;
                } else {
                    let lta = (t1 & 0xFFFF) as usize;
                    let lea = (t1 >> 16) as usize;
                    let ltb = (t2 >> 16) as usize;
                    let leb = (t3 & 0xFFFF) as usize;
                    let mut wlo = total;
                    let mut whi = total;
                    if comptime!(s.plane) {
                        // (the shuffles run below, outside the hand's branch, in uniform control flow)
                        if (lo as usize) < ns {
                            wlo = wg.w[sb + lo as usize] + plo[q];
                        }
                        if (hi as usize) < ns {
                            whi = wg.w[sb + hi as usize] + phi[q];
                        }
                    } else {
                        if (lo as usize) < ns {
                            wlo = prefix_s(wg, sb, lo as usize, k1);
                        }
                        if (hi as usize) < ns {
                            whi = prefix_s(wg, sb, hi as usize, k1);
                        }
                    }
                    let wv = wlo - wg.w[cb + lta] - wg.w[cb + ltb];
                    let upto = whi - wg.w[cb + lea] - wg.w[cb + leb] + back;
                    v = cf1 * wv + cf2 * (matched - upto) + cf3 * matched;
                }
            }
        }
        out[q] = v;
    }
    if comptime!(s.nb == 2) {
        c.tb ^= 1;
    }
}

/// Regret-matching denominators of the decision at `roff` (`na` actions, `np` hands) for this thread's hands.
#[cube]
fn denominators(regrets: &mut [f32], c: &mut Ctx, roff: usize, na: usize, np: usize, den: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut x = 0.0f32;
        if h < np {
            for i in 0..na {
                x += max(regrets[roff + i * np + h], 0.0f32);
            }
        }
        den[q] = x;
    }
}

/// The strategy of action `a` for this thread's hands, from its regrets and the denominators.
#[cube]
#[allow(clippy::too_many_arguments)]
fn strategy(regrets: &mut [f32], c: &mut Ctx, roff: usize, na: usize, np: usize, a: usize, den: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut x = 0.0f32;
        if h < np {
            let y = max(regrets[roff + a * np + h], 0.0f32);
            if den[q] > 0.0 {
                x = y / den[q];
            } else {
                x = 1.0f32 / f32::cast_from(na as u32);
            }
        }
        out[q] = x;
    }
}

/// Where this thread's hands are in the decision's row (`Keep`), and for an 8-bit row its scale and this thread's codes
/// (`na` actions, `np` hands of the acting player). An 8-bit row without the hands its board blocks (`lt8`: kept count,
/// each hand's kept index, the kept hands) is a row of that many hands, as the CPU's `Packed::store_regrets` stores it.
/// Entry `e` of an 8-bit row starting at 16-bit word `roff` is byte `2 roff + e` of the word array (little-endian:
/// code 2j in the low byte of 16-bit word j).
#[cube]
#[allow(clippy::too_many_arguments)]
fn keep_of(tab: &[u32], fp8: &mut [Atomic<u32>], sc8: &mut [f32], c: &mut Ctx, kp: u32, roff: usize, aux: usize, na: usize, np: usize, #[comptime] s: Shape) -> Keep {
    let mut r8 = false;
    if comptime!(s.r8) {
        r8 = (kp & R8) != 0;
    }
    let mut k = np as u32;
    let mut sc = 0.0f32;
    let mut lo = 0xFFFF_FFFFu32;
    let mut sd = 0.0f32;
    if comptime!(s.r16) {
        // Every decision of a 16-bit tree is a 16-bit row (`Packed::load_regrets` / `load_strat`'s factors); a chance
        // node (also visited here) has no row: its `aux` and `roff` index nothing of the 16-bit arrays.
        r8 = (kp & 15) == ACTION;
        if r8 {
            sc = sc8[2 * aux] / f32::new(32767.0_f32);
            sd = sc8[2 * aux + 1] / f32::new(65535.0_f32);
        }
    }
    if comptime!(s.r8) {
        if r8 {
            sc = sc8[aux];
            lo = tab[c.off_lo8 + aux];
            if lo != NONE32 {
                k = tab[c.off_lt8 + lo as usize];
            }
        }
    }
    let mut j = Array::<u32>::new(s.hpt);
    let mut codes = Array::<u32>::new(comptime!(if s.r8 || s.r16 { s.amax * s.hpt } else { 1 }));
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut x = 0xFFFF_FFFFu32;
        if h < np {
            if lo != NONE32 {
                x = tab[c.off_lt8 + lo as usize + 1 + h];
            } else {
                x = h as u32;
            }
        }
        j[q] = x;
        // Only a packed decision's codes: `na` of any other node (a chance node's card count) is not bounded by
        // `amax`, the size of `codes` (a local array: an index past it overwrites the thread's other locals).
        if comptime!(s.r8) {
            if r8 {
                for a in 0..na {
                    let mut code = 0u32;
                    if x != NONE32 {
                        let b = 2 * roff + a * k as usize + x as usize;
                        code = (fp8[b / 4].load() >> (((b % 4) * 8) as u32)) & 255u32;
                    }
                    codes[a * s.hpt + q] = code;
                }
            }
        }
        if comptime!(s.r16) {
            if r8 {
                for a in 0..na {
                    let mut w = 0u32;
                    if x != NONE32 {
                        w = fp8[roff + a * np + x as usize].load();
                    }
                    codes[a * s.hpt + q] = w;
                }
            }
        }
    }
    Keep { k, j, sc, r8, codes, sd }
}

/// `denominators` of the decision's row, f32 or 8-bit (`kk`; a tree without 8-bit rows compiles the f32 code only).
#[cube]
#[allow(clippy::too_many_arguments)]
fn den_of(regrets: &mut [f32], kk: &Keep, c: &mut Ctx, roff: usize, na: usize, np: usize, den: &mut Array<f32>, #[comptime] s: Shape) {
    if comptime!(s.r8 || s.r16) {
        if kk.r8 {
            denominators8(kk, na, den, s);
        } else {
            denominators(regrets, c, roff, na, np, den, s);
        }
    } else {
        denominators(regrets, c, roff, na, np, den, s);
    }
}

/// `strategy` of the decision's row, f32 or 8-bit (as `den_of`).
#[cube]
#[allow(clippy::too_many_arguments)]
fn strat_of(regrets: &mut [f32], kk: &Keep, c: &mut Ctx, roff: usize, na: usize, np: usize, a: usize, den: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    if comptime!(s.r8 || s.r16) {
        if kk.r8 {
            strategy8(kk, c, na, np, a, den, out, s);
        } else {
            strategy(regrets, c, roff, na, np, a, den, out, s);
        }
    } else {
        strategy(regrets, c, roff, na, np, a, den, out, s);
    }
}

/// Regret `k` of this thread's hand `q` (`h`) of the decision's row, f32 or 8-bit (as `den_of`).
#[cube]
#[allow(clippy::too_many_arguments)]
fn reg_of(regrets: &mut [f32], kk: &Keep, roff: usize, k: usize, np: usize, h: usize, q: usize, #[comptime] s: Shape) -> f32 {
    let mut x = 0.0f32;
    if comptime!(s.r8 || s.r16) {
        if kk.r8 {
            x = reg8(kk, k, q, s);
        } else {
            x = regrets[roff + k * np + h];
        }
    } else {
        x = regrets[roff + k * np + h];
    }
    x
}

/// Regret `a` of this thread's hand `q` in a packed row: 8-bit (0 for a left-out hand) or 16-bit.
#[cube]
fn reg8(kk: &Keep, a: usize, q: usize, #[comptime] s: Shape) -> f32 {
    let mut x = 0.0f32;
    if kk.j[q] != NONE32 {
        if comptime!(s.r16) {
            x = dec16(kk.codes[a * s.hpt + q], kk.sc);
        } else {
            x = dec8(kk.codes[a * s.hpt + q], kk.sc);
        }
    }
    x
}

/// `denominators` of an 8-bit row.
#[cube]
fn denominators8(kk: &Keep, na: usize, den: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        let mut x = 0.0f32;
        for i in 0..na {
            x += max(reg8(kk, i, q, s), 0.0f32);
        }
        den[q] = x;
    }
}

/// `strategy` of an 8-bit row.
#[cube]
#[allow(clippy::too_many_arguments)]
fn strategy8(kk: &Keep, c: &mut Ctx, na: usize, np: usize, a: usize, den: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut x = 0.0f32;
        if h < np {
            let y = max(reg8(kk, a, q, s), 0.0f32);
            if den[q] > 0.0 {
                x = y / den[q];
            } else {
                x = 1.0f32 / f32::cast_from(na as u32);
            }
        }
        out[q] = x;
    }
}

/// An 8-bit decision of the traverser on the way out (the native Metal kernel's `encode8`): the new regrets `y`
/// (DCFR+, this thread's hands, every action, in `buf`) encoded as `crate::fp8::encode_words` does: the row's maximum
/// over the kept hands, the scale, the seed from the row's first and last entries, the codes with the per-hand guard
/// (a hand whose codes all round to 0 but has a positive regret keeps the smallest code at its largest one; a thread
/// holds all of a hand's actions, so the guard is its own). Each code is written into its byte of the u32 word array
/// by an atomic xor with (old ^ new): the other bytes of the word are other threads' (or another row's), and only this
/// thread changes this byte, whose old code it read in `keep_of`. Three barriers: before (the sweep that may have
/// just read `t1` / `g`), the maximum's two levels. Every thread read the old scale in `keep_of`; lane 0 writes the
/// new one at the end.
#[cube]
#[allow(clippy::too_many_arguments)]
fn encode8(fp8: &mut [Atomic<u32>], sc8: &mut [f32], c: &mut Ctx, wg: &mut Wg, kk: &Keep, roff: usize, aux: usize, na: usize, buf: &Array<f32>, #[comptime] s: Shape) {
    sync_cube();
    let mut m = 0.0f32;
    #[unroll]
    for q in 0..s.hpt {
        let j = kk.j[q];
        if j != NONE32 {
            for a in 0..na {
                m = max(m, buf[a * s.hpt + q]);
            }
            if j == 0 {
                wg.red[0] = buf[q];
            }
            if j == kk.k - 1 {
                wg.red[1] = buf[(na - 1) * s.hpt + q];
            }
        }
    }
    wg.t1[c.lid] = m;
    sync_cube();
    if c.lid < s.ng {
        let i0 = c.lid * 32;
        let i1 = min(i0 + 32, s.tg);
        let mut mm = 0.0f32;
        for i in i0..i1 {
            mm = max(mm, wg.t1[i]);
        }
        wg.g[c.lid] = mm;
    }
    sync_cube();
    let mut mx = 0.0f32;
    for i in 0..s.ng {
        mx = max(mx, wg.g[i]);
    }
    let first = wg.red[0];
    let last = wg.red[1];
    let base = 2 * roff;
    let ok = mx > 0.0 && mx <= f32::new(3.402_823_5e38_f32);
    let mut sc = 0.0f32;
    let mut inv = 0.0f32;
    let mut seed = 0u32;
    if ok {
        sc = mx / f32::new(1.875_f32);
        inv = 1.0f32 / sc;
        seed = seed8(sc, first, last, na as u32 * kk.k);
    }
    #[unroll]
    for q in 0..s.hpt {
        let j = kk.j[q];
        if j != NONE32 {
            let mut any = 0u32;
            let mut arg = 255u32;
            let mut best = 0.0f32;
            let mut code = Array::<u32>::new(s.amax);
            for a in 0..na {
                let y = buf[a * s.hpt + q];
                let mut x = 0u32;
                if ok {
                    x = enc8(y * inv, bits8(seed, a as u32 * kk.k + j));
                }
                code[a] = x;
                any |= x;
                if y > best {
                    best = y;
                    arg = a as u32;
                }
            }
            for a in 0..na {
                let mut x = code[a];
                if ok && any == 0 && arg == a as u32 {
                    x |= 1u32;
                }
                let old = kk.codes[a * s.hpt + q];
                if x != old {
                    let b = base + a * kk.k as usize + j as usize;
                    fp8[b / 4].fetch_xor((old ^ x) << (((b % 4) * 8) as u32));
                }
            }
        }
    }
    if c.lid == 0 {
        sc8[aux] = sc;
    }
}

/// A terminal under exact bunching (the breadth-first Metal kernel's `term_bx`, the CPU's `bunching::exact_terminal`):
/// a direct loop over the opponent's hands weighted by the terminal board's matrix (`BunchingTables::mats`, block
/// `mat`, the traverser's orientation so that consecutive threads read consecutive floats): fold `cf0 * sum m r`,
/// showdown `cf1 * W + cf2 * L + cf3 * matched` (W the weaker hands, L the stronger). The opponent's reach row goes
/// through workgroup memory.
#[cube]
#[allow(clippy::too_many_arguments)]
fn sweep_bx(tab: &[u32], bmat: &[f32], c: &mut Ctx, wg: &mut Wg, v: u32, lc: u32, aux: u32, mat: u32, kind: u32, ro: &Array<f32>, out: &mut Array<f32>, #[comptime] s: Shape) {
    let rb = c.tb * s.sweep;
    let l = (lc & 0xFFFFFF) as usize;
    let ct = c.ct as usize;
    let mut cf0 = 0.0f32;
    let mut cf1 = 0.0f32;
    let mut cf2 = 0.0f32;
    let mut cf3 = 0.0f32;
    if c.cached {
        let ci = (v - c.s0) as usize * 4;
        cf0 = wg.cf[ci];
        cf1 = wg.cf[ci + 1];
        cf2 = wg.cf[ci + 2];
        cf3 = wg.cf[ci + 3];
    } else {
        let ci = c.off_coef + (aux as usize * 2 + ct) * 4;
        cf0 = f32::reinterpret(tab[ci]);
        cf1 = f32::reinterpret(tab[ci + 1]);
        cf2 = f32::reinterpret(tab[ci + 2]);
        cf3 = f32::reinterpret(tab[ci + 3]);
    }
    if comptime!(s.nb == 1) {
        sync_cube();
    }
    #[unroll]
    for q in 0..s.hpt {
        let j = c.lid + q * s.tg;
        if j < c.no {
            wg.w[rb + j] = ro[q];
        }
    }
    sync_cube();
    let nn = c.n0 * c.n1;
    let mbase = mat as usize * 2 * nn + ct * nn;
    let sb = c.off_str + l * (c.n0 + c.n1);
    let mut st = sb;
    let mut so = sb;
    if ct == 0 {
        so = sb + c.n0;
    } else {
        st = sb + c.n0;
    }
    let show = kind != FOLD;
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut val = 0.0f32;
        if h < c.nt {
            let mut me = 0u32;
            if show {
                me = tab[st + h];
            }
            if !show || me != 0 {
                let mut m = 0.0f32;
                let mut w = 0.0f32;
                let mut lo = 0.0f32;
                for g in 0..c.no {
                    let mut x = bmat[mbase + g * c.nt + h];
                    if x != 0.0 {
                        x *= wg.w[rb + g];
                        m += x;
                        if show {
                            let sg = tab[so + g];
                            if sg < me {
                                w += x;
                            }
                            if sg > me {
                                lo += x;
                            }
                        }
                    }
                }
                if show {
                    val = cf1 * w + cf2 * lo + cf3 * m;
                } else {
                    val = cf0 * m;
                }
            }
        }
        out[q] = val;
    }
    if comptime!(s.nb == 2) {
        c.tb ^= 1;
    }
}

/// A locked decision (kp bit `subtree_plan::LOCK`): this thread's locked hands play their locked rows (`out`, action
/// `a`; flag 2 of the entry at `aux`).
#[cube]
#[allow(clippy::too_many_arguments)]
fn lock_rows(tab: &[u32], c: &mut Ctx, kp: u32, aux: usize, np: usize, a: usize, out: &mut Array<f32>, #[comptime] s: Shape) {
    if (kp & LOCK) != 0 {
        let o = c.off_lk + aux;
        #[unroll]
        for q in 0..s.hpt {
            let h = c.lid + q * s.tg;
            if h < np {
                if f32::reinterpret(tab[o + h]) == 2.0 {
                    out[q] = f32::reinterpret(tab[o + np + a * np + h]);
                }
            }
        }
    }
}

#[cube]
fn hand_of(tab: &[u32], off_hands: usize, off: usize, n: usize, h: usize) -> u32 {
    let mut r = 0xFFFFu32;
    if h < n {
        r = tab[off_hands + off + h];
    }
    r
}

/// The walk below node v, `d` levels under the walk's start: the node's values for the traverser's hands into `out`
/// (the WGSL kernel's `visit_D`), updating the traverser's decisions on the way out.
#[cube]
#[allow(clippy::too_many_arguments)]
fn visit(
    tab: &[u32],
    regrets: &mut [f32],
    ssum: &mut [f32],
    vrow: &mut [f32],
    fp8: &mut [Atomic<u32>],
    sc8: &mut [f32],
    bmat: &[f32],
    c: &mut Ctx,
    wg: &mut Wg,
    lays: &Lays,
    v: u32,
    ro: &Array<f32>,
    rt: &Array<f32>,
    out: &mut Array<f32>,
    #[comptime] d: usize,
    #[comptime] s: Shape,
) {
    if comptime!(d >= s.levels) {
        zero_row(out, s);
    } else {
        let kp = nd(tab, c, wg, v, 0usize);
        let kind = kp & 15;
        let travdec = kind == ACTION && ((kp >> 8) & 15) == c.ct;
        let mut live = true;
        if !travdec && kind < FOLD {
            live = any_reach(ro, c, wg, s);
        }
        if !live {
            zero_row(out, s);
        } else if c.top && v != c.s0 && (kp & 0x1000) != 0 {
            // A unit root in the top walk: its value row from the units' pass, prefetched into the sweep rows (`walk`)
            // when it fits.
            let slot = nd(tab, c, wg, v, 6usize) as usize;
            let li = nd(tab, c, wg, v, 7usize) as usize;
            #[unroll]
            for q in 0..s.hpt {
                let h = c.lid + q * s.tg;
                let mut x = 0.0f32;
                if h < c.nt {
                    if li < s.wrows {
                        x = wg.w[li * s.maxh + h];
                    } else {
                        x = vrow[slot * s.maxh + h];
                    }
                }
                out[q] = x;
            }
        } else if kind >= FOLD {
            let lc = nd(tab, c, wg, v, 5usize);
            let aux = nd(tab, c, wg, v, 7usize);
            if comptime!(s.bx) {
                let mat = nd(tab, c, wg, v, 2usize);
                sweep_bx(tab, bmat, c, wg, v, lc, aux, mat, kind, ro, out, s);
            } else {
                sweep(tab, c, wg, lays, v, lc, aux, kind, ro, out, s);
            }
        } else {
            let na = (kp >> 16) as usize;
            let roff = nd(tab, c, wg, v, 2usize) as usize;
            let chance = kind == CHANCE;
            let mut np = c.no;
            if travdec {
                np = c.nt;
            }
            let aux8 = nd(tab, c, wg, v, 7usize) as usize;
            let kk = keep_of(tab, fp8, sc8, c, kp, roff, aux8, na, np, s);
            let mut den = Array::<f32>::new(s.hpt);
            zero_row(&mut den, s);
            if !chance {
                den_of(regrets, &kk, c, roff, na, np, &mut den, s);
            }
            let mut acc = Array::<f32>::new(s.hpt);
            zero_row(&mut acc, s);
            let mut buf = Array::<f32>::new(s.amax * s.hpt);
            // A 16-bit row's new strategy sums (`encode16`).
            let mut sb = Array::<f32>::new(comptime!(if s.r16 { s.amax * s.hpt } else { 1 }));
            let mut ro2 = Array::<f32>::new(s.hpt);
            let mut rt2 = Array::<f32>::new(s.hpt);
            let mut st = Array::<f32>::new(s.hpt);
            let mut cv = Array::<f32>::new(s.hpt);
            let mut ch = v + 1;
            for a in 0..na {
                let card = nd(tab, c, wg, ch, 5usize) >> 24;
                copy_row(ro, &mut ro2, s);
                copy_row(rt, &mut rt2, s);
                if chance {
                    #[unroll]
                    for q in 0..s.hpt {
                        let h = c.lid + q * s.tg;
                        if holds(hand_of(tab, c.off_hands, c.toff, c.nt, h), card) {
                            rt2[q] = 0.0;
                        }
                        if holds(hand_of(tab, c.off_hands, c.ooff, c.no, h), card) {
                            ro2[q] = 0.0;
                        }
                    }
                } else {
                    strat_of(regrets, &kk, c, roff, na, np, a, &den, &mut st, s);
                    if comptime!(s.locks) {
                        let aux = nd(tab, c, wg, v, 7usize) as usize;
                        lock_rows(tab, c, kp, aux, np, a, &mut st, s);
                    }
                    #[unroll]
                    for q in 0..s.hpt {
                        if travdec {
                            rt2[q] = rt[q] * st[q];
                        } else {
                            ro2[q] = ro[q] * st[q];
                        }
                    }
                }
                visit(tab, regrets, ssum, vrow, fp8, sc8, bmat, c, wg, lays, ch, &ro2, &rt2, &mut cv, comptime!(d + 1), s);
                if comptime!(s.mr) {
                    // A reduced tree: each hand takes its orbit representative's value under the swaps this board
                    // keeps, so the strategy stays symmetric (`subtree_plan::orbit_table`). Uniform: the node's mask.
                    let sm = nd(tab, c, wg, v, 5usize) & 63;
                    if travdec && sm != 0 {
                        sync_cube();
                        #[unroll]
                        for q in 0..s.hpt {
                            let h = c.lid + q * s.tg;
                            if h < c.nt {
                                wg.mr[h] = cv[q];
                            }
                        }
                        sync_cube();
                        let ob = c.off_orb + ((c.ct as usize) * 64 + sm as usize) * s.maxh;
                        #[unroll]
                        for q in 0..s.hpt {
                            let h = c.lid + q * s.tg;
                            if h < c.nt {
                                cv[q] = wg.mr[tab[ob + h] as usize];
                            }
                        }
                    }
                }
                if travdec {
                    #[unroll]
                    for q in 0..s.hpt {
                        buf[a * s.hpt + q] = cv[q];
                    }
                } else {
                    #[unroll]
                    for q in 0..s.hpt {
                        let mut x = cv[q];
                        // A chance node: the CPU zeroes the rows of our hands that hold the card dealt, then sums.
                        if chance && holds(hand_of(tab, c.off_hands, c.toff, c.nt, c.lid + q * s.tg), card) {
                            x = 0.0;
                        }
                        if a == 0 {
                            acc[q] = x;
                        } else {
                            acc[q] = acc[q] + x;
                        }
                    }
                }
                if comptime!(s.mr) {
                    // The cards a reduced tree left out whose representative is this child: its values with the
                    // traverser's hands' suits swapped (the CPU's `chance_sum` mirrors), through workgroup memory.
                    // Uniform: every thread reads the same list.
                    let ml = nd(tab, c, wg, v, 5usize) & 0xFF_FFFF;
                    if chance && ml != 0 {
                        let ms = c.off_mir + ml as usize - 1;
                        let mc = tab[ms] as usize;
                        for j in 0..mc {
                            let e = tab[ms + 1 + j];
                            if (e & 255) == a as u32 {
                                let pb = c.off_perm + ((c.ct as usize) * 6 + ((e >> 8) & 255) as usize) * s.maxh;
                                let mcard = e >> 16;
                                sync_cube();
                                #[unroll]
                                for q in 0..s.hpt {
                                    let h = c.lid + q * s.tg;
                                    if h < c.nt {
                                        wg.mr[h] = cv[q];
                                    }
                                }
                                sync_cube();
                                #[unroll]
                                for q in 0..s.hpt {
                                    let h = c.lid + q * s.tg;
                                    if h < c.nt && !holds(hand_of(tab, c.off_hands, c.toff, c.nt, h), mcard) {
                                        acc[q] = acc[q] + wg.mr[tab[pb + h] as usize];
                                    }
                                }
                            }
                        }
                    }
                }
                ch += nd(tab, c, wg, ch, 4usize);
            }
            if chance {
                let wgt = f32::reinterpret(nd(tab, c, wg, v, 7usize));
                #[unroll]
                for q in 0..s.hpt {
                    out[q] = acc[q] * wgt;
                }
            } else if !travdec {
                copy_row(&acc, out, s);
            } else {
                // The traverser's decision: the node's value from the children's values, then the update.
                let inv = 1.0f32 / f32::cast_from(na as u32);
                // A locked decision: each hand's flag (0 learns, 1 frozen, 2 the locked row) at `lk`.
                let mut lk = 0usize;
                if comptime!(s.locks) {
                    if (kp & LOCK) != 0 {
                        lk = c.off_lk + nd(tab, c, wg, v, 7usize) as usize;
                    }
                }
                #[unroll]
                for q in 0..s.hpt {
                    let h = c.lid + q * s.tg;
                    let mut vv = 0.0f32;
                    if h < np {
                        let mut flag = 0.0f32;
                        if comptime!(s.locks) {
                            if lk != 0 {
                                flag = f32::reinterpret(tab[lk + h]);
                            }
                        }
                        for k in 0..na {
                            let x = reg_of(regrets, &kk, roff, k, np, h, q, s);
                            let mut sk = inv;
                            if den[q] > 0.0 {
                                sk = max(x, 0.0f32) / den[q];
                            }
                            if comptime!(s.locks) {
                                if flag == 2.0 {
                                    sk = f32::reinterpret(tab[lk + np + k * np + h]);
                                }
                            }
                            if k == 0 {
                                vv = buf[k * s.hpt + q] * sk;
                            } else {
                                vv = vv + buf[k * s.hpt + q] * sk;
                            }
                        }
                        // A hand that does not learn (frozen, locked): regrets and sums stay (the CPU's mask).
                        let mut learns = true;
                        if comptime!(s.locks) {
                            learns = flag == 0.0;
                        }
                        for k in 0..na {
                            if !learns {
                                break;
                            }
                            let e = roff + k * np + h;
                            let x = reg_of(regrets, &kk, roff, k, np, h, q, s);
                            let mut f = c.neg;
                            if x > 0.0 {
                                f = c.pos;
                            }
                            if comptime!(s.li) {
                                let y = max(x * f + (buf[k * s.hpt + q] - vv), 0.0f32);
                                if comptime!(s.r8) {
                                    if kk.r8 {
                                        // An 8-bit row: the new regret in place of the child's value (encoded below).
                                        buf[k * s.hpt + q] = y;
                                    } else {
                                        regrets[e] = y;
                                    }
                                } else {
                                    regrets[e] = y;
                                }
                            } else {
                                let mut sk = inv;
                                if den[q] > 0.0 {
                                    sk = max(x, 0.0f32) / den[q];
                                }
                                if comptime!(s.r16) {
                                    // A 16-bit row: the new regret in place of the child's value, the new sum beside it
                                    // (encoded below).
                                    let y = x * f + (buf[k * s.hpt + q] - vv);
                                    sb[k * s.hpt + q] = dec16s(kk.codes[k * s.hpt + q], kk.sd) * c.gamma + sk * rt[q];
                                    buf[k * s.hpt + q] = y;
                                } else {
                                    regrets[e] = x * f + (buf[k * s.hpt + q] - vv);
                                    ssum[e] = ssum[e] * c.gamma + sk * rt[q];
                                }
                            }
                        }
                    }
                    out[q] = vv;
                }
                if comptime!(s.r8) {
                    if kk.r8 {
                        encode8(fp8, sc8, c, wg, &kk, roff, aux8, na, &buf, s);
                    }
                }
                if comptime!(s.r16) {
                    encode16(fp8, sc8, c, wg, &kk, roff, aux8, na, &buf, &sb, s);
                }
            }
        }
    }
}

/// One pass: one workgroup per unit (or the top tree when `top`), the traverser `trav`.
#[cube(launch, launch_unchecked)]
#[allow(clippy::too_many_arguments)]
fn walk(
    tab: &[u32],
    regrets: &mut [f32],
    ssum: &mut [f32],
    vrow: &mut [f32],
    fp8: &mut [Atomic<u32>],
    sc8: &mut [f32],
    bmat: &[f32],
    trav: u32,
    n0: u32,
    n1: u32,
    pos: f32,
    neg: f32,
    gamma: f32,
    top: u32,
    #[comptime] s: Shape,
) {
    let lid = UNIT_POS as usize;
    let mut wg = Wg {
        w: Shared::<[f32]>::new_slice(s.nb * s.sweep),
        t1: Shared::<[f32]>::new_slice(s.tg),
        g: Shared::<[f32]>::new_slice(s.ng),
        ctot: Shared::<[f32]>::new_slice(s.nct),
        flags: Shared::<[Atomic<u32>]>::new_slice(3usize),
        tn: Shared::<[u32]>::new_slice(comptime!(max(s.ncap * 8, 1))),
        cf: Shared::<[f32]>::new_slice(comptime!(max(s.ncap * 4, 1))),
        red: Shared::<[f32]>::new_slice(4usize),
        mr: Shared::<[f32]>::new_slice(comptime!(if s.mr { s.maxh } else { 1 })),
    };
    let ct = trav;
    let mut nt = n0 as usize;
    let mut no = n1 as usize;
    let mut toff = 0usize;
    let mut ooff = n0 as usize;
    if ct != 0 {
        nt = n1 as usize;
        no = n0 as usize;
        toff = n0 as usize;
        ooff = 0usize;
    }
    let is_top = top != 0;
    let mut tbase = tab[0] as usize;
    let mut s0 = 0u32;
    if is_top {
        tbase = tab[1] as usize;
    } else {
        s0 = tab[tab[8] as usize + CUBE_POS_X as usize];
    }
    let mut c = Ctx {
        lid,
        ct,
        co: 1 - ct,
        nt,
        no,
        toff,
        ooff,
        top: is_top,
        s0,
        tbase,
        tb: 0usize,
        fk: 0usize,
        off_hands: tab[2] as usize,
        off_oh: tab[4] as usize,
        off_th: tab[5] as usize,
        off_loff: tab[6] as usize,
        off_seg: tab[7] as usize,
        off_coef: tab[9] as usize,
        off_lk: tab[14] as usize,
        pos,
        neg,
        gamma,
        cached: false,
        lh: 0u32,
        off_lo8: tab[11] as usize,
        off_lt8: tab[12] as usize,
        off_str: tab[13] as usize,
        n0: n0 as usize,
        n1: n1 as usize,
        off_mir: tab[15] as usize,
        off_perm: tab[16] as usize,
        off_orb: tab[17] as usize,
    };
    if comptime!(s.poison) {
        // Tests: garbage in all of workgroup memory first (`Shape::poison`).
        let mut i = lid;
        while i < s.nb * s.sweep {
            wg.w[i] = f32::new(1.0e30);
            i += s.tg;
        }
        i = lid;
        while i < comptime!(max(s.ncap * 8, 1)) {
            wg.tn[i] = 0x7FFF_FFFFu32;
            i += s.tg;
        }
        i = lid;
        while i < comptime!(max(s.ncap * 4, 1)) {
            wg.cf[i] = f32::new(1.0e30);
            i += s.tg;
        }
        i = lid;
        while i < s.nct {
            wg.ctot[i] = f32::new(1.0e30);
            i += s.tg;
        }
        wg.t1[lid] = f32::new(1.0e30);
        if lid < s.ng {
            wg.g[lid] = f32::new(1.0e30);
        }
        sync_cube();
    }
    let off_nodes = tab[0] as usize;
    let off_weights = tab[3] as usize;
    if lid == 0 {
        wg.flags[0].store(0u32);
        wg.flags[1].store(0u32);
        wg.flags[2].store(0u32);
    }
    // This cube's range of its table, [s0, s0 + size): its node records and terminal coefficients into workgroup memory
    // when they fit (the native kernel's TN / CF).
    let un_size = tab[tbase + s0 as usize * 8 + 4] as usize;
    if comptime!(s.ncap > 0) {
        if un_size <= s.ncap {
            c.cached = true;
            let mut i = lid;
            while i < un_size {
                let at = tbase + (s0 as usize + i) * 8;
                #[unroll]
                for f in 0..8 {
                    wg.tn[i * 8 + f] = tab[at + f];
                }
                if (tab[at] & 15) >= FOLD {
                    let ci = c.off_coef + (tab[at + 7] as usize * 2 + ct as usize) * 4;
                    #[unroll]
                    for k in 0..4 {
                        wg.cf[i * 4 + k] = f32::reinterpret(tab[ci + k]);
                    }
                }
                i += s.tg;
            }
        }
    }
    if !is_top {
        c.lh = tab[tab[10] as usize + CUBE_POS_X as usize];
    }
    // No showdown layout of its own (lh 0): the slot holds the fold layout again, never read (`sweep` checks l == 0
    // first).
    let l0 = load_lay(tab, &c, 0usize, s);
    let lays = Lays { l0, lh: load_lay(tab, &c, c.lh as usize, s) };
    sync_cube();
    if is_top {
        // The top walk reads every unit root's value row once: all of them into the sweep rows now (the top tree has
        // no terminals to sweep), each thread its own hands' entries, so W needs no barrier of its own.
        for i in 0..un_size {
            let at = tbase + i * 8;
            let li = tab[at + 7] as usize;
            if (tab[at] & 0x1000) != 0 && li < s.wrows {
                let vs = tab[at + 6] as usize;
                #[unroll]
                for q in 0..s.hpt {
                    let h = lid + q * s.tg;
                    if h < nt {
                        wg.w[li * s.maxh + h] = vrow[vs * s.maxh + h];
                    }
                }
            }
        }
    }
    let du = (tab[tbase + s0 as usize * 8 + 3] & 0xFFFF) as usize;
    let slot = tab[tbase + s0 as usize * 8 + 6] as usize;
    let mut ro = Array::<f32>::new(s.hpt);
    let mut rt = Array::<f32>::new(s.hpt);
    #[unroll]
    for q in 0..s.hpt {
        let h = lid + q * s.tg;
        rt[q] = 0.0;
        ro[q] = 0.0;
        if h < nt {
            rt[q] = f32::reinterpret(tab[off_weights + toff + h]);
        }
        if h < no {
            ro[q] = f32::reinterpret(tab[off_weights + ooff + h]);
        }
    }
    // A unit: the reaches along the path from the root (a node above that is not the traverser's decision and that no
    // opponent hand reaches stops the walk, and the unit is worth 0).
    let mut cut = false;
    if !is_top && du > 0 {
        let mut path = Array::<u32>::new(s.dmax);
        let mut x = s0;
        let mut i = du;
        while i > 0 {
            path[i] = x;
            x = tab[off_nodes + x as usize * 8 + 1];
            i -= 1;
        }
        path[0] = 0u32;
        let mut den = Array::<f32>::new(s.hpt);
        let mut st = Array::<f32>::new(s.hpt);
        for i in 0..du {
            let an = off_nodes + path[i] as usize * 8;
            let akp = tab[an];
            let ak = akp & 15;
            let atrav = ak == ACTION && ((akp >> 8) & 15) == ct;
            let mut go = true;
            if !atrav {
                go = any_reach(&ro, &mut c, &mut wg, s);
            }
            if !go {
                cut = true;
                break;
            }
            let cn = off_nodes + path[i + 1] as usize * 8;
            let e = (tab[cn + 3] >> 16) as usize;
            if ak == ACTION {
                let na = (akp >> 16) as usize;
                let roff = tab[an + 2] as usize;
                let mut np = no;
                if atrav {
                    np = nt;
                }
                let kk = keep_of(tab, fp8, sc8, &mut c, akp, roff, tab[an + 7] as usize, na, np, s);
                den_of(regrets, &kk, &mut c, roff, na, np, &mut den, s);
                strat_of(regrets, &kk, &mut c, roff, na, np, e, &den, &mut st, s);
                if comptime!(s.locks) {
                    lock_rows(tab, &mut c, akp, tab[an + 7] as usize, np, e, &mut st, s);
                }
                #[unroll]
                for q in 0..s.hpt {
                    if atrav {
                        rt[q] *= st[q];
                    } else {
                        ro[q] *= st[q];
                    }
                }
            } else {
                let card = tab[cn + 5] >> 24;
                #[unroll]
                for q in 0..s.hpt {
                    let h = lid + q * s.tg;
                    if holds(hand_of(tab, c.off_hands, toff, nt, h), card) {
                        rt[q] = 0.0;
                    }
                    if holds(hand_of(tab, c.off_hands, ooff, no, h), card) {
                        ro[q] = 0.0;
                    }
                }
            }
        }
    }
    let mut val = Array::<f32>::new(s.hpt);
    zero_row(&mut val, s);
    if !cut {
        visit(tab, regrets, ssum, vrow, fp8, sc8, bmat, &mut c, &mut wg, &lays, s0, &ro, &rt, &mut val, 0usize, s);
    }
    #[unroll]
    for q in 0..s.hpt {
        let h = lid + q * s.tg;
        if h < nt {
            vrow[slot * s.maxh + h] = val[q];
        }
    }
}

/// Workgroup memory bytes of the kernel (as the WGSL kernel counts them).
fn workgroup_bytes(maxh: usize, tg: usize, nb: usize, parts: usize, mirrors: bool) -> usize {
    [nb * (4 * maxh + 53), tg, tg.div_ceil(32), 52 * parts, 3, 4, if mirrors { maxh } else { 1 }].iter().map(|&n| (4 * n).div_ceil(16) * 16).sum()
}

/// The one table of u32 words the kernel reads (the WGSL kernel's layout: a header with each table's offset, words 0
/// to 14, then the tables; word 10, each unit's showdown layout, is the native Metal kernel's `ulay`; 11-13 the 8-bit
/// rows' `lo8` / `lt8` and exact bunching's strengths; 14 the locks (`Plan::lk`)).
fn table(plan: &Plan, strength: &[u32]) -> Vec<u32> {
    let mut tab: Vec<u32> = vec![0; 18];
    let mut slot = 0usize;
    let mut put = |words: Vec<u32>, tab: &mut Vec<u32>| {
        tab[slot] = tab.len() as u32;
        slot += 1;
        tab.extend(words);
    };
    put(plan.nodes.iter().flat_map(|g| g.words()).collect(), &mut tab);
    put(plan.topt.iter().flat_map(|g| g.words()).collect(), &mut tab);
    put(plan.hands.clone(), &mut tab);
    put(plan.weights.iter().map(|v| v.to_bits()).collect(), &mut tab);
    put(plan.oh.iter().flat_map(|o| [o.ps as u32 | (o.c0 as u32) << 16, o.c1 as u32]).collect(), &mut tab);
    put(
        plan.th
            .iter()
            .flat_map(|t| {
                [
                    t.lo as u32 | (t.hi as u32) << 16,
                    t.lta as u32 | (t.lea as u32) << 16,
                    t.ena as u32 | (t.ltb as u32) << 16,
                    t.leb as u32 | (t.enb as u32) << 16,
                    t.same as u16 as u32,
                ]
            })
            .collect(),
        &mut tab,
    );
    put(plan.loff.clone(), &mut tab);
    put(plan.seg.iter().map(|&s| s as u32).collect(), &mut tab);
    put(plan.units.clone(), &mut tab);
    put(plan.coefs.iter().flat_map(|c| c.map(f32::to_bits)).collect(), &mut tab);
    put(plan.ulay.clone(), &mut tab);
    // Words 11-13: the 8-bit rows' tables and exact bunching's strengths (empty without them).
    put(plan.lo8.clone(), &mut tab);
    put(plan.lt8.clone(), &mut tab);
    put(strength.to_vec(), &mut tab);
    // Word 14: the locks.
    put(plan.lk.iter().map(|v| v.to_bits()).collect(), &mut tab);
    // Words 15-17: a reduced tree's left-out cards, the suit swaps' hand permutations and the orbits (`Shape::mr`;
    // empty for a full tree).
    let mirrors = mirrored(plan);
    put(plan.mir.clone(), &mut tab);
    put(if mirrors { plan.perm.clone() } else { vec![] }, &mut tab);
    put(if mirrors { plan.orb.clone() } else { vec![] }, &mut tab);
    tab.push(0);
    tab
}

// Host <-> device bytes without a copy (audit 2026-12-22, E3): every GPU CubeCL targets is little-endian, as the host
// (`cast_slice` reinterprets in place); a read whose bytes are not 4-aligned falls back to a copy.
#[cfg(target_endian = "big")]
compile_error!("the CubeCL kernel's buffers are little-endian host memory");

fn bytes_u32(x: &[u32]) -> &[u8] {
    bytemuck::cast_slice(x)
}

fn bytes_f32(x: &[f32]) -> &[u8] {
    bytemuck::cast_slice(x)
}

/// `b` read as floats: in place when aligned, else copied.
fn floats(b: &[u8]) -> std::borrow::Cow<'_, [f32]> {
    bytemuck::try_cast_slice(b).map_or_else(|_| std::borrow::Cow::Owned(f32_of(b)), std::borrow::Cow::Borrowed)
}

/// `b` read as words: in place when aligned, else copied.
fn words(b: &[u8]) -> std::borrow::Cow<'_, [u32]> {
    bytemuck::try_cast_slice(b).map_or_else(|_| std::borrow::Cow::Owned(u32_of(b)), std::borrow::Cow::Borrowed)
}

fn f32_of(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn u32_of(b: &[u8]) -> Vec<u32> {
    b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// Kernel variants (None: the environment's choice, `THETA_CUBECL_PLANE=1`, `THETA_CUBECL_CACHE=1`; both off by default).
#[derive(Clone, Copy, Debug, Default)]
pub struct Variant {
    /// The plane-op sweep (the native Metal kernel's prefix sums); needs planes of exactly 32.
    pub plane: Option<bool>,
    /// Node records, coefficients and layouts cached in workgroup memory and registers.
    pub cache: Option<bool>,
    /// Workgroup memory to plan for, at most the device's (tests: a smaller device's shape, mixed cached and
    /// uncached units).
    pub wg_limit: Option<usize>,
    /// `Shape::poison` (tests).
    pub poison: bool,
    /// CubeCL's unchecked launch (None: `THETA_CUBECL_UNCHECKED=1`); only for a plan that passes `bounds::check`.
    pub unchecked: Option<bool>,
    /// Bytes of one upload or readback chunk of the f32 rows (tests; None: [`CHUNK`]).
    pub chunk: Option<usize>,
}

/// Most bytes of one upload or readback chunk of the f32 rows (2026-12-22, the retired WGSL kernel's rule): the rows go
/// between the game and the device chunk by chunk, each chunk waited for, so a copy never holds a second whole set of
/// rows on the host (a big flop's peak footprint).
pub const CHUNK: usize = 32 << 20;

/// The game's f32 rows (8-bit and 16-bit rows are elsewhere) sorted by their packed offset (`Plan::act_roff`, floats):
/// (offset, the regret row, the sum row). The last-iterate mode: the row that holds the regrets (`strat_sum` while
/// parked) and no sums. The same pre-order walk as `Plan::scatter_rows`.
type Rows<'g> = Vec<(usize, &'g mut [f32], &'g mut [f32])>;
fn rows_of<'g>(plan: &Plan, game: &'g mut Game) -> Rows<'g> {
    let mut out: Rows<'g> = Vec::with_capacity(plan.act_roff.len());
    let mut stack: Vec<&'g mut crate::tree::Node> = vec![&mut game.root];
    let mut k = 0usize;
    while let Some(node) = stack.pop() {
        match node {
            crate::tree::Node::Action(a) => {
                let off = plan.act_roff[k] as usize;
                k += 1;
                let crate::tree::ActionNode { regrets, strat_sum, children, packed, .. } = &mut **a;
                if packed.is_none() {
                    if plan.li {
                        let row = if regrets.is_empty() { &mut strat_sum[..] } else { &mut regrets[..] };
                        out.push((off, row, &mut []));
                    } else {
                        out.push((off, &mut regrets[..], &mut strat_sum[..]));
                    }
                }
                stack.extend(children.iter_mut().rev());
            }
            crate::tree::Node::Chance(c) => stack.extend(c.built_children_mut().iter_mut().rev()),
            _ => {}
        }
    }
    debug_assert_eq!(k, plan.act_roff.len());
    out.sort_unstable_by_key(|r| r.0);
    out
}

/// The rows (of `rows`, sorted) that meet the floats `[lo, lo + n)`, as an index range.
fn rows_in(rows: &Rows, lo: usize, n: usize) -> std::ops::Range<usize> {
    let a = rows.partition_point(|r| r.0 + r.1.len().max(r.2.len()) <= lo);
    let b = rows.partition_point(|r| r.0 < lo + n);
    a..b.max(a)
}

/// The part of a row at `off` inside the floats `[lo, lo + n)`: (start in the row, start in the chunk, floats).
fn overlap(off: usize, len: usize, lo: usize, n: usize) -> Option<(usize, usize, usize)> {
    let a = off.max(lo);
    let b = (off + len).min(lo + n);
    (a < b).then(|| (a - off, a - lo, b - a))
}

/// The floats `[lo, lo + n)` of a buffer of `total` floats (its logical length: never `Handle::size()`, which can be
/// the padded allocation and gave short reads, audit 2026-12-22).
fn span(h: &Handle, lo: usize, n: usize, total: usize) -> Handle {
    h.clone().offset_start(4 * lo as u64).offset_end(4 * (total - lo - n) as u64)
}

/// The subtree-major solver on a CubeCL runtime `R` (same interface as the wgpu and Metal subtree solvers).
pub struct CubeclSolver {
    client: Client,
    tab: Handle,
    tab_len: usize,
    regrets: Handle,
    ssum: Handle,
    ssum_len: usize,
    vrow: Handle,
    vrow_len: usize,
    /// The value rows `iterate` checks for proof of work (every unit root's, the top root's: player 1's rows, the last
    /// pass), as float ranges of the value-row buffer.
    proof: Vec<(usize, usize)>,
    /// `UNWRITTEN` marks for the value rows, made once (`iterate` uploads them before every step).
    marks: Vec<f32>,
    /// The compact storage's 8-bit rows (u32 words, four codes each) and their scales; exact bunching's matrices. One
    /// word or float when the tree has none.
    fp8: Handle,
    fp8_len: usize,
    sc8: Handle,
    sc8_len: usize,
    bmat: Handle,
    bmat_len: usize,
    plan: Plan,
    shape: Shape,
    iteration: u32,
    /// `THETA_CUBECL_UNCHECKED=1` (or `Variant::unchecked`) and a plan that passed `bounds::check`: CubeCL's unchecked
    /// launch (no bounds checks in the kernel). Off by default (the owner's call, results/gpu_cubecl_unchecked_2026-12-22).
    unchecked: bool,
    /// Bytes of one readback chunk of the f32 rows (`CHUNK`; `Variant::chunk` in tests).
    chunk: usize,
}

/// The game's f32 rows into `bufs` (regrets, sums; `entries` floats each, the sums only with sums), one chunk of at
/// most `chunk` bytes at a time, each written and waited for before the next is built.
fn upload_rows(client: &Client, plan: &Plan, game: &mut Game, bufs: [&Handle; 2], entries: usize, chunk: usize) -> Result<(), String> {
    let per = (chunk / 4).max(1);
    let rows = rows_of(plan, game);
    let sets: &[(bool, &Handle)] = if plan.li { &[(false, bufs[0])] } else { &[(false, bufs[0]), (true, bufs[1])] };
    for &(sums, h) in sets {
        let mut lo = 0usize;
        while lo < entries {
            let n = per.min(entries - lo);
            let mut v = vec![0f32; n];
            for (off, r, s) in &rows[rows_in(&rows, lo, n)] {
                let row: &[f32] = if sums { s } else { r };
                if let Some((a, b, m)) = overlap(*off, row.len(), lo, n) {
                    v[b..b + m].copy_from_slice(&row[a..a + m]);
                }
            }
            client.write(&span(h, lo, n, entries), cubecl::bytes::Bytes::from_elems(v));
            block_on(client.sync()).map_err(|e| format!("CubeCL: {e:?}"))?;
            lo += n;
        }
    }
    Ok(())
}

/// The client of runtime `R`'s default device.
pub fn client<R: Runtime>() -> Client
where
    R::Device: Default,
{
    R::client(&Default::default())
}

/// A client of CubeCL's wgpu runtime on a device Theta requests itself, with no optional features and the adapter's
/// limits (the adapter [`pick_adapter`] chooses). CubeCL's own device request asks for every feature the adapter
/// lists, which Runpod's partly mounted NVIDIA driver refuses ("Initialization of an object has failed") while
/// Theta's minimal request works.
pub fn wgpu_client_minimal() -> Result<Client, String> {
    wgpu_client_minimal_backend().map(|(c, _)| c)
}

/// What [`pick_adapter`] knows of a wgpu adapter: its name, its kind and its backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterKind {
    Discrete,
    Integrated,
    Virtual,
    /// A software adapter (Mesa lavapipe / llvmpipe, WARP).
    Cpu,
    Other,
}

/// The adapter to use among `adapters` (name, kind, backend name as wgpu prints it: "Vulkan", "Metal", "Dx12", "Gl"):
/// the one whose name contains `want` (`THETA_GPU_ADAPTER`, case ignored; none: an error listing what was found),
/// else the best kind, discrete, integrated, virtual, then software (`fallback`, `THETA_GPU_FALLBACK=1`: software
/// first), and for the same kind Vulkan, then Metal, then DX12 (DX12 needs DXC). GL adapters are never chosen
/// unless named. The rule of the retired WGSL kernel's adapter choice, kept for CubeCL (2026-12-22).
pub fn pick_adapter(adapters: &[(String, AdapterKind, String)], want: Option<&str>, fallback: bool) -> Result<usize, String> {
    let found = || adapters.iter().map(|(n, _, b)| format!("{n} ({b})")).collect::<Vec<_>>().join(", ");
    if adapters.is_empty() {
        return Err("CubeCL wgpu: no adapter (no Vulkan, Metal or DX12 driver found)".into());
    }
    if let Some(w) = want.map(str::to_ascii_lowercase).filter(|w| !w.is_empty()) {
        return adapters
            .iter()
            .position(|(n, _, _)| n.to_ascii_lowercase().contains(&w))
            .ok_or_else(|| format!("CubeCL wgpu: no adapter named like {w:?} (THETA_GPU_ADAPTER; found: {})", found()));
    }
    let rank = |(_, kind, backend): &(String, AdapterKind, String)| {
        let k = match kind {
            AdapterKind::Cpu if fallback => -1,
            AdapterKind::Discrete => 0,
            AdapterKind::Integrated => 1,
            AdapterKind::Virtual => 2,
            AdapterKind::Cpu => 3,
            AdapterKind::Other => 4,
        };
        let b = match backend.to_ascii_lowercase().as_str() {
            "vulkan" => 0,
            "metal" => 1,
            "dx12" => 2,
            _ => 3,
        };
        (k, b)
    };
    adapters
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.2.to_ascii_lowercase().as_str(), "vulkan" | "metal" | "dx12"))
        .min_by_key(|(_, a)| rank(a))
        .map(|(i, _)| i)
        .ok_or_else(|| format!("CubeCL wgpu: no Vulkan, Metal or DX12 adapter (found: {})", found()))
}

/// Whether the adapter [`wgpu_client_minimal`] last chose is a CPU (software) adapter by its own kind.
static WGPU_SOFTWARE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [`wgpu_client_minimal`] and the backend's name ("vulkan", "dx12", "metal", "gl").
fn wgpu_client_minimal_backend() -> Result<(Client, String), String> {
    use cubecl::wgpu::wgpu;
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all());
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let mut all = block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let described: Vec<(String, AdapterKind, String)> = all
        .iter()
        .map(|a| {
            let i = a.get_info();
            let kind = match i.device_type {
                wgpu::DeviceType::DiscreteGpu => AdapterKind::Discrete,
                wgpu::DeviceType::IntegratedGpu => AdapterKind::Integrated,
                wgpu::DeviceType::VirtualGpu => AdapterKind::Virtual,
                wgpu::DeviceType::Cpu => AdapterKind::Cpu,
                wgpu::DeviceType::Other => AdapterKind::Other,
            };
            (i.name.clone(), kind, format!("{:?}", i.backend))
        })
        .collect();
    let want = std::env::var("THETA_GPU_ADAPTER").ok();
    let fallback = std::env::var("THETA_GPU_FALLBACK").is_ok_and(|v| v == "1");
    let pick = pick_adapter(&described, want.as_deref(), fallback)?;
    WGPU_SOFTWARE.store(described[pick].1 == AdapterKind::Cpu, std::sync::atomic::Ordering::Relaxed);
    let adapter = all.swap_remove(pick);
    let backend = adapter.get_info().backend;
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("theta cubecl"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .map_err(|e| format!("CubeCL wgpu: no device ({e})"))?;
    let name = format!("{backend:?}").to_ascii_lowercase();
    let setup = cubecl::wgpu::WgpuSetup { instance, adapter, device, queue, backend };
    let dev = cubecl::wgpu::init_device(setup, Default::default());
    Ok((<cubecl::wgpu::WgpuRuntime as Runtime>::client(&dev), name))
}

/// The device a solver run uses (`gpu_kernel`'s CubeCL kernel): which runtime, the device's name, whether it is a
/// software GPU, and why a preferred runtime was not used.
#[derive(Clone, Debug)]
pub struct DeviceInfo {
    /// "cuda", "metal" (CubeCL's native Metal runtime) or "wgpu-vulkan" / "wgpu-dx12" / "wgpu-metal" / "wgpu-gl".
    pub runtime: String,
    /// The device as it names itself ("NVIDIA GeForce RTX 4090", "Apple M3 Pro", "llvmpipe (LLVM 19.1.1, 256 bits)").
    pub name: String,
    /// A software GPU (Mesa lavapipe / llvmpipe, Microsoft WARP): never faster than the CPU it runs on.
    pub software: bool,
    /// Why the preferred runtime was not used (CUDA built but its driver did not start): a loud note, never silent.
    pub fallback: Option<String>,
}

impl DeviceInfo {
    /// One line: "CubeCL cuda: NVIDIA GeForce RTX 4090" (and the fallback's reason).
    pub fn text(&self) -> String {
        match &self.fallback {
            Some(f) => format!("CubeCL {}: {} ({f})", self.runtime, self.name),
            None => format!("CubeCL {}: {}", self.runtime, self.name),
        }
    }
}

/// The runtimes `THETA_CUBECL_RUNTIME` may name, in the order tried without it: on macOS CubeCL's native Metal runtime
/// (feature `gpu-cubecl-metal`), else its wgpu runtime; elsewhere CUDA (feature `gpu-cubecl-cuda`) when its driver
/// starts, else wgpu (Vulkan, DX12) on a device Theta requests with no optional features (`wgpu_client_minimal`).
pub fn runtimes() -> Vec<&'static str> {
    let mut v = vec![];
    if cfg!(target_os = "macos") {
        if cfg!(feature = "gpu-cubecl-metal") {
            v.push("metal");
        }
    } else if cfg!(feature = "gpu-cubecl-cuda") {
        v.push("cuda");
    }
    v.push("wgpu");
    v
}

/// A client of `runtime` ("cuda", "metal", "wgpu"), or why not. CubeCL panics when a runtime finds no device (CUDA's
/// `cuInit` failing, no Metal device): caught here and returned as the error.
fn client_of(runtime: &str) -> Result<(Client, String), String> {
    #[cfg_attr(not(any(feature = "gpu-cubecl-cuda", feature = "gpu-cubecl-metal")), allow(unused_variables))]
    let caught = |f: &dyn Fn() -> Client| {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|p| {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            format!("CubeCL {runtime}: no device ({})", msg.lines().next().unwrap_or("the runtime panicked"))
        })
    };
    match runtime {
        #[cfg(feature = "gpu-cubecl-cuda")]
        "cuda" => caught(&|| client::<cubecl::cuda::CudaRuntime>()).map(|c| (c, "cuda".to_string())),
        #[cfg(feature = "gpu-cubecl-metal")]
        "metal" => caught(&|| client::<cubecl::metal::MetalRuntime>()).map(|c| (c, "metal".to_string())),
        "wgpu" => std::panic::catch_unwind(wgpu_client_minimal_backend)
            .unwrap_or_else(|_| Err("CubeCL wgpu: the runtime panicked".into()))
            .map(|(c, b)| (c, format!("wgpu-{b}"))),
        other => Err(format!("THETA_CUBECL_RUNTIME={other}: this theta has the CubeCL runtimes {}", runtimes().join(", "))),
    }
}

/// The process's CubeCL device (made on first use and kept, so its compiled kernels are reused by every later solve of
/// the same shape): `THETA_CUBECL_RUNTIME` when set, else the first runtime of [`runtimes`] that starts. Every runtime
/// that failed before the one used is named in [`DeviceInfo::fallback`] (and printed on stderr once).
pub fn device() -> Result<(Client, DeviceInfo), String> {
    static DEV: std::sync::OnceLock<Result<(Client, DeviceInfo), String>> = std::sync::OnceLock::new();
    DEV.get_or_init(|| {
        let asked = std::env::var("THETA_CUBECL_RUNTIME").ok().filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase());
        let order: Vec<String> = match &asked {
            Some(r) => vec![r.clone()],
            None => runtimes().into_iter().map(str::to_string).collect(),
        };
        let mut failed: Vec<String> = vec![];
        for r in &order {
            match client_of(r) {
                Ok((c, label)) => {
                    let id = &c.properties().identity;
                    let name = if id.name.is_empty() { c.name().to_string() } else { id.name.clone() };
                    let lower = name.to_ascii_lowercase();
                    // By name, and (wgpu) by the adapter's own kind: a CPU adapter is software whatever its name.
                    let software = ["llvmpipe", "lavapipe", "warp", "swiftshader", "basic render"].iter().any(|s| lower.contains(s))
                        || (r == "wgpu" && WGPU_SOFTWARE.load(std::sync::atomic::Ordering::Relaxed));
                    let fallback = (!failed.is_empty()).then(|| failed.join("; "));
                    if let Some(f) = &fallback {
                        eprintln!("theta: GPU kernel: {f}; using CubeCL {r} instead");
                    }
                    let info = DeviceInfo { runtime: label, name, software, fallback };
                    return Ok((c, info));
                }
                Err(e) => failed.push(e),
            }
        }
        Err(failed.join("; "))
    })
    .clone()
}

/// `f`, a panic of the CubeCL runtime (some report a lost device or a failed allocation so) returned as an error. The
/// solver is not used again after one (`gpu_kernel::GpuRun::failed`).
fn no_panic<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        Err(format!("CubeCL: the runtime panicked ({})", msg.lines().next().unwrap_or("no message")))
    })
}

/// Polls a future that the runtimes resolve without an executor.
fn block_on<F: std::future::Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(x) = f.as_mut().poll(&mut cx) {
            return x;
        }
        std::thread::yield_now();
    }
}

/// Whether `client` is WARP, Windows' software D3D12 adapter ("Microsoft Basic Render Driver").
fn is_warp(client: &Client) -> bool {
    client.properties().identity.name.contains("Microsoft Basic Render Driver")
}

impl CubeclSolver {
    /// Flatten `game` onto the client's device: chip EV or a utility table, node locks, exact bunching, in f32 storage
    /// with or without strategy sums, compact storage (last iterate) or 16-bit storage (without bunching or locks).
    /// Everything else is refused with the reason (`subtree_plan::prepare_full`).
    pub fn new(client: Client, game: &mut Game) -> Result<Self, String> {
        Self::with_options(client, game, None)
    }

    /// `new` with an explicit unit target.
    pub fn with_options(client: Client, game: &mut Game, units: Option<usize>) -> Result<Self, String> {
        Self::with_variant(client, game, units, Variant::default())
    }

    /// `with_options` with the kernel's variant chosen (tests, A/Bs); `Variant::default()` reads the environment.
    pub fn with_variant(client: Client, game: &mut Game, units: Option<usize>, variant: Variant) -> Result<Self, String> {
        // The compact storage's 8-bit rows, exact bunching and the 16-bit storage too (2026-12-21); locks run elsewhere.
        // A suit-isomorphic tree stays reduced (`Shape::mr`, 2026-12-22), as on the Metal kernels, except with exact
        // bunching (its terminals' matrices are the full tree's) and in the 16-bit storage (theta-study's
        // `gpu_solves_reduced` counts both as the full tree).
        let keep_reduced = game.bunching().is_none() && !game.is_compressed();
        let li = subtree_plan::prepare_full(game, true, true, keep_reduced, true)?;
        let mirrors = game.is_isomorphic();
        let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
        let props = client.properties();
        let max_tg = (props.hardware.max_units_per_cube as usize).min(1024) / 32 * 32;
        if max_tg < 32 {
            return Err(format!("CubeCL: {max_tg} threads per cube, the kernel needs 32 or more"));
        }
        let hpt = maxh.div_ceil(max_tg);
        if hpt > 4 {
            return Err(format!("CubeCL: {max_tg} threads per cube is too few for {maxh} hands"));
        }
        let tg = maxh.div_ceil(hpt).div_ceil(32) * 32;
        let parts = (tg / 52).max(1);
        let hw = &props.hardware;
        let plane = variant.plane.unwrap_or_else(|| std::env::var("THETA_CUBECL_PLANE").is_ok_and(|v| v == "1")) && hw.plane_size_min == 32 && hw.plane_size_max == 32;
        let wg_limit = variant.wg_limit.map_or(props.hardware.max_shared_memory_size, |w| w.min(props.hardware.max_shared_memory_size));
        // Workgroup memory: the sweep rows (two sets when 128 cached node records still fit beside them, as the native
        // kernel), then as many cached node records (8 words) and terminal coefficients (4 floats) as fit.
        // Opt-in (`THETA_CUBECL_CACHE=1`) until its Mac A/B runs on a quiet machine (Kevin's rule: GPU changes ship on by
        // default only when measured better); the bits are the same either way (tests). Never on WARP (Windows' software
        // D3D12 adapter): there the cached kernel gave wrong values on a turn (exploitability 51.5 for 4.89, depending on
        // which kernels ran before it in the process) and one variant of it hung, while Metal, wgpu on Metal and lavapipe
        // give the uncached bits on every shape, with workgroup memory poisoned too (results/gpu_cubecl_2026-12-20).
        let cache = variant.cache.unwrap_or_else(|| std::env::var("THETA_CUBECL_CACHE").is_ok_and(|v| v == "1")) && !is_warp(&client);
        let per_node = if cache { 48 } else { 0 };
        let nb = if workgroup_bytes(maxh, tg, 2, parts, mirrors) + 128 * per_node <= wg_limit && std::env::var("THETA_GPU_SUBTREE_NB").map_or(true, |v| v != "1") { 2 } else { 1 };
        let need = workgroup_bytes(maxh, tg, nb, parts, mirrors);
        if need > wg_limit {
            return Err(format!("CubeCL: the kernel needs {need} bytes of workgroup memory for {maxh} hands, the device has {wg_limit}"));
        }
        // 16 bytes of slack per cached array (the allocator's alignment).
        let ncap = if cache { wg_limit.saturating_sub(need + 32) / 48 } else { 0 };
        let order = subtree_plan::preorder(game);
        let cap = if ncap > 0 { ncap } else { usize::MAX };
        let (plan, bun) = plan_of(game, &order, units, cap, li)?;
        debug_assert_eq!(plan.maxh, maxh);
        let shape = shape_of(&plan, bun.is_some(), tg, hpt, nb, plane, ncap, variant.poison);
        let tab = table(&plan, bun.as_ref().map_or(&[][..], |b| &b.strength));
        // The 8-bit rows: their 16-bit words two to a u32 word (little-endian, so byte e of a row is the same byte).
        let w16 = if shape.r16 { vec![] } else { plan.gather_fp8(&order) };
        let (r16, s16) = if shape.r16 { plan.gather_fp16(&order) } else { (vec![], vec![]) };
        drop(order);
        let mut fp8: Vec<u32> = w16.chunks(2).map(|p| p[0] as u16 as u32 | (p.get(1).map_or(0, |&x| x as u16 as u32) << 16)).collect();
        let mut sc8 = plan.sc8.clone();
        if shape.r16 {
            // The 16-bit rows: each entry's regret and sum in one word, both scales of a row side by side.
            fp8 = r16.iter().zip(&s16).map(|(&r, &s)| r as u16 as u32 | (s as u32) << 16).collect();
            sc8 = plan.sc16.iter().zip(&plan.ss16).flat_map(|(&r, &s)| [r, s]).collect();
        }
        fp8.resize(fp8.len().max(1), 0);
        sc8.resize(sc8.len().max(1), 0.0);
        // The matrices move into their buffer; the rest of the tables stay for `bounds::check` (which reads the
        // matrices' length from `lens.bmat`).
        let (mats, bun) = match bun {
            Some(mut b) => (std::mem::take(&mut b.mats), Some(b)),
            None => (vec![0.0], None),
        };
        // The unchecked launch only for a plan whose every index is in range (`bounds::check`); any other plan runs
        // checked, saying why (a debug build stops: a plan that fails is a planner bug).
        let want_unchecked = variant.unchecked.unwrap_or_else(|| std::env::var("THETA_CUBECL_UNCHECKED").is_ok_and(|v| v == "1"));
        let unchecked = want_unchecked && {
            match check(&plan, &shape, bun.as_ref(), lens_of(&plan, fp8.len(), sc8.len(), mats.len())) {
                Ok(()) => true,
                Err(e) => {
                    debug_assert!(false, "{e}");
                    eprintln!("theta: {e}: the CubeCL kernel runs bounds-checked");
                    false
                }
            }
        };
        let page = client.properties().memory.max_page_size;
        if 4 * mats.len() as u64 > page {
            return Err(format!("CubeCL: exact bunching's weights take {} MB, over the {} MB one buffer of this device may hold", 4 * mats.len() as u64 / 1_000_000, page / 1_000_000));
        }
        let entries = plan.entries.max(1);
        let ssum_len = if li { 4 } else { entries };
        let vrow_len = (plan.slots as usize * maxh).max(4);
        let top = (!plan.single).then_some(0u32);
        let proof: Vec<(usize, usize)> = plan.units.iter().copied().chain(top).map(|v| {
            let at = plan.nodes[v as usize].vslot as usize * maxh;
            (at, at + plan.n[1] as usize)
        }).collect();
        let marks = vec![crate::gpu_fault::UNWRITTEN; vrow_len];
        let tab_h = client.create_from_slice(&bytes_u32(&tab));
        // The f32 rows chunk by chunk (`CHUNK`); the last-iterate mode's sums are a 4-float stub.
        let regrets = client.empty(4 * entries);
        let ssum = if li { client.create_from_slice(&bytes_f32(&[0.0; 4])) } else { client.empty(4 * entries) };
        upload_rows(&client, &plan, game, [&regrets, &ssum], entries, variant.chunk.unwrap_or(CHUNK))?;
        let vrow = client.create_from_slice(&bytes_f32(&vec![0f32; vrow_len]));
        let (fp8_len, sc8_len, bmat_len) = (fp8.len(), sc8.len(), mats.len());
        let fp8 = client.create_from_slice(&bytes_u32(&fp8));
        let sc8 = client.create_from_slice(&bytes_f32(&sc8));
        let bmat = client.create_from_slice(&bytes_f32(&mats));
        drop(mats);
        Ok(CubeclSolver { client, tab_len: tab.len(), tab: tab_h, regrets, ssum, ssum_len, vrow, vrow_len, proof, marks, fp8, fp8_len, sc8, sc8_len, bmat, bmat_len, plan, shape, iteration: game.iteration, unchecked, chunk: variant.chunk.unwrap_or(CHUNK) })
    }

    pub fn cut(&self) -> &Cut {
        &self.plan.cut
    }

    pub fn units(&self) -> usize {
        self.plan.cut.units
    }

    pub fn threads(&self) -> usize {
        self.shape.tg
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn is_last_iterate(&self) -> bool {
        self.plan.li
    }

    /// Whether the launches skip CubeCL's bounds checks.
    pub fn is_unchecked(&self) -> bool {
        self.unchecked
    }

    /// The game's rows are never wrapped in place (CubeCL has no API to import host memory: they are copied).
    pub fn is_shared(&self) -> bool {
        false
    }

    /// Bytes held on the GPU: the table, the copies of the regrets and sums, the value rows.
    pub fn bytes(&self) -> usize {
        4 * (self.tab_len + self.plan.entries.max(1) + self.ssum_len + self.vrow_len + self.fp8_len + self.sc8_len + self.bmat_len)
    }

    /// `count` iterations: four launches each (both traversers, the units then the top tree), then waits for them. An
    /// error (the device's, a panic of the runtime, or no trace of the work: `crate::gpu_fault`) leaves the rows
    /// unusable.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        use crate::gpu_fault::{next, written, Fault, INJECTED};
        if count == 0 {
            return Ok(());
        }
        let fault = next();
        no_panic(|| {
            // The value rows are rewritten by every pass: a fresh buffer of marks, checked after the step.
            self.vrow = self.client.create_from_slice(bytes_f32(&self.marks));
            if !matches!(fault, Some(Fault::Error | Fault::Silent)) {
                self.launch(count);
            }
            block_on(self.client.sync()).map_err(|e| format!("CubeCL: {e:?}"))?;
            if matches!(fault, Some(Fault::Error | Fault::LateError)) {
                return Err(format!("CubeCL: {INJECTED}"));
            }
            // The last pass is player 1's: every unit root's row, and the tree root's (read in place).
            let b = self.read(&self.vrow)?;
            let rows = floats(&b);
            self.proof.iter().try_for_each(|&(a, z)| written(&rows[a..z], "the subtrees' values"))
        })
    }

    fn launch(&mut self, count: u32) {
        let units = self.plan.units.len() as u32;
        let s = self.shape;
        for _ in 0..count {
            self.iteration += 1;
            let t = self.iteration as f64;
            let prev = t - 1.0;
            let pos = if prev > 0.0 {
                let q = prev * prev.sqrt();
                (q / (q + 1.0)) as f32
            } else {
                0.0
            };
            let neg = if prev > 0.0 && !self.plan.li { 0.5f32 } else { 0.0 };
            let gamma = {
                let r = prev / t;
                (r * r) as f32
            };
            for trav in 0..2u32 {
                for top in 0..2u32 {
                    if top == 1 && self.plan.single {
                        continue;
                    }
                    let count = if top == 1 { 1 } else { units };
                    // SAFETY: `from_raw_parts` states each buffer's element count: the handles are this solver's
                    // own, made in `with_options` from vectors of exactly those lengths (tab_len words, entries, the
                    // sums' and value rows' lengths), never resized (`iterate` remakes the value rows at `vrow_len`).
                    // The default launch is CubeCL's checked one (bounds checks in the kernel); `launch_unchecked`
                    // (THETA_CUBECL_UNCHECKED=1) runs only when `bounds::check` proved every index the kernel computes
                    // from this plan in range against these lengths (`with_variant`), with the checked = unchecked
                    // differential tests (tests::solves) as the second net.
                    unsafe {
                        if self.unchecked {
                            walk::launch_unchecked(
                            &self.client,
                            CubeCount::Static(count, 1, 1),
                            CubeDim::new_1d(s.tg as u32),
                            BufferArg::from_raw_parts(self.tab.clone(), self.tab_len),
                            BufferArg::from_raw_parts(self.regrets.clone(), self.plan.entries.max(1)),
                            BufferArg::from_raw_parts(self.ssum.clone(), self.ssum_len),
                            BufferArg::from_raw_parts(self.vrow.clone(), self.vrow_len),
                            BufferArg::from_raw_parts(self.fp8.clone(), self.fp8_len),
                            BufferArg::from_raw_parts(self.sc8.clone(), self.sc8_len),
                            BufferArg::from_raw_parts(self.bmat.clone(), self.bmat_len),
                            trav,
                            self.plan.n[0],
                            self.plan.n[1],
                            pos,
                            neg,
                            gamma,
                            top,
                            s,
                            );
                        } else {
                            walk::launch(
                            &self.client,
                            CubeCount::Static(count, 1, 1),
                            CubeDim::new_1d(s.tg as u32),
                            BufferArg::from_raw_parts(self.tab.clone(), self.tab_len),
                            BufferArg::from_raw_parts(self.regrets.clone(), self.plan.entries.max(1)),
                            BufferArg::from_raw_parts(self.ssum.clone(), self.ssum_len),
                            BufferArg::from_raw_parts(self.vrow.clone(), self.vrow_len),
                            BufferArg::from_raw_parts(self.fp8.clone(), self.fp8_len),
                            BufferArg::from_raw_parts(self.sc8.clone(), self.sc8_len),
                            BufferArg::from_raw_parts(self.bmat.clone(), self.bmat_len),
                            trav,
                            self.plan.n[0],
                            self.plan.n[1],
                            pos,
                            neg,
                            gamma,
                            top,
                            s,
                            );
                        }
                    }
                }
            }
        }
    }

    /// The regrets, sums and iteration count back into `game`.
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        no_panic(|| self.read_back(game))
    }

    /// One buffer's bytes (CubeCL's read; the device's error, if any, as a string).
    fn read(&self, h: &Handle) -> Result<impl std::ops::Deref<Target = [u8]>, String> {
        self.client.read_one(h.clone()).map_err(|e| format!("CubeCL: {e:?}"))
    }

    /// The f32 rows (the regrets and / or the sums) chunk by chunk (`CHUNK`), straight from the device into the game's
    /// rows: no whole-tree host copy.
    fn read_rows(&self, game: &mut Game, regrets: bool, sums: bool) -> Result<(), String> {
        game.unpark_last_iterate();
        let total = self.plan.entries.max(1);
        let per = (self.chunk / 4).max(1);
        let mut rows = rows_of(&self.plan, game);
        let sets = [(false, &self.regrets, regrets), (true, &self.ssum, sums)];
        for (is_sums, h, want) in sets {
            if !want {
                continue;
            }
            let mut lo = 0usize;
            while lo < self.plan.entries {
                let n = per.min(self.plan.entries - lo);
                let b = self.read(&span(h, lo, n, total))?;
                let got = floats(&b);
                if got.len() != n {
                    return Err(format!("CubeCL: read {} floats of a chunk of {n}", got.len()));
                }
                let range = rows_in(&rows, lo, n);
                for (off, r, s) in &mut rows[range] {
                    let row: &mut [f32] = if is_sums { s } else { r };
                    if let Some((a, b, m)) = overlap(*off, row.len(), lo, n) {
                        row[a..a + m].copy_from_slice(&got[b..b + m]);
                    }
                }
                lo += n;
            }
        }
        Ok(())
    }

    fn read_back(&self, game: &mut Game) -> Result<(), String> {
        self.read_rows(game, true, !self.plan.li)?;
        if !self.plan.sc8.is_empty() {
            let wb = self.read(&self.fp8)?;
            let words = words(&wb);
            let mut w16: Vec<i16> = words.iter().flat_map(|&w| [w as u16 as i16, (w >> 16) as u16 as i16]).collect();
            w16.truncate(self.plan.fp8_len);
            let cb = self.read(&self.sc8)?;
            self.plan.scatter_fp8(game, &w16, &floats(&cb));
        }
        if self.shape.r16 {
            let wb = self.read(&self.fp8)?;
            let words = &words(&wb)[..self.plan.fp16_len];
            let r16: Vec<i16> = words.iter().map(|&w| w as u16 as i16).collect();
            let s16: Vec<u16> = words.iter().map(|&w| (w >> 16) as u16).collect();
            let cb = self.read(&self.sc8)?;
            let sc = floats(&cb);
            let (rs, ss): (Vec<f32>, Vec<f32>) = sc.chunks_exact(2).map(|p| (p[0], p[1])).unzip();
            self.plan.scatter_fp16(game, Some((&r16, &s16)), &rs, &ss);
        }
        game.iteration = self.iteration;
        Ok(())
    }

    /// The strategy sums (what a run's strategy reads between chunks) and the iteration count into `game`. The sums
    /// mode reads only the sums (half the bytes of `write_back`; the game's regrets stay as they were until
    /// `write_back` / `finish`); the last-iterate mode (its strategy is the regrets) and 16-bit rows (regret and sum
    /// in one word) read everything.
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        if self.plan.li || self.shape.r16 {
            return self.write_back(game);
        }
        no_panic(|| {
            self.read_rows(game, false, true)?;
            game.iteration = self.iteration;
            Ok(())
        })
    }

    pub fn finish(self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::{Node, TreeConfig};

    /// Whole solves against the CPU and native Metal kernels (this file keeps the encoder tests and the shared helpers).
    mod solves;
    /// `bounds::check` on real plans and on plans broken one index at a time (host only, no GPU).
    mod plan_bounds;
    /// Readbacks (sums only vs everything) and the unchecked launch against the checked one.
    mod readback;

    /// The adapter choice (the retired WGSL kernel's rule, 2026-12-22): a name match or an error listing the adapters,
    /// discrete before integrated before software, Vulkan before Metal before DX12 for the same kind, never GL unless
    /// named, software first with THETA_GPU_FALLBACK=1. No GPU needed.
    #[test]
    fn the_adapter_choice_follows_the_rule() {
        use AdapterKind::*;
        let a = |n: &str, k, b: &str| (n.to_string(), k, b.to_string());
        let list = vec![
            a("llvmpipe (LLVM 19)", Cpu, "Vulkan"),
            a("Intel UHD 770", Integrated, "Dx12"),
            a("Intel UHD 770", Integrated, "Vulkan"),
            a("NVIDIA GeForce RTX 4090", Discrete, "Dx12"),
            a("NVIDIA GeForce RTX 4090", Discrete, "Vulkan"),
            a("NVIDIA GeForce RTX 4090/PCIe/SSE2", Discrete, "Gl"),
        ];
        assert_eq!(pick_adapter(&list, None, false), Ok(4));
        assert_eq!(pick_adapter(&list[..4], None, false), Ok(3));
        assert_eq!(pick_adapter(&list[..3], None, false), Ok(2));
        assert_eq!(pick_adapter(&list, None, true), Ok(0));
        assert_eq!(pick_adapter(&list, Some("LLVMPIPE"), false), Ok(0));
        assert_eq!(pick_adapter(&list, Some("intel"), false), Ok(1));
        assert_eq!(pick_adapter(&list, Some(""), false), Ok(4));
        let e = pick_adapter(&list, Some("radeon"), false).unwrap_err();
        assert!(e.contains("radeon") && e.contains("llvmpipe (LLVM 19) (Vulkan)") && e.contains("(Gl)"), "{e}");
        let e = pick_adapter(&list[5..], None, false).unwrap_err();
        assert!(e.contains("no Vulkan, Metal or DX12 adapter"), "{e}");
        assert!(pick_adapter(&[], None, false).unwrap_err().contains("no adapter"));
        assert_eq!(pick_adapter(&[a("Apple M3 Pro", Integrated, "Metal")], None, false), Ok(0));
    }

    fn game(board: &str, bets: &[f64], cap: u32, wide: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = bets.to_vec();
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let (a, b) = if wide {
            let all = "22+,A2s+,K2s+,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o+,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";
            (all, all)
        } else {
            ("AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s", "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s")
        };
        let mut g = Game::new(cfg, [&Range::parse(a).unwrap(), &Range::parse(b).unwrap()]).unwrap();
        g.rake_fraction = 0.05;
        g.rake_cap = 3.0;
        g
    }

    fn averages(n: &Node, out: &mut Vec<(f32, f32)>) {
        match n {
            Node::Action(a) => {
                let nh = a.strat_sum.len() / a.children.len();
                for h in 0..nh {
                    let tot: f32 = (0..a.children.len()).map(|i| a.strat_sum[i * nh + h]).sum();
                    out.extend((0..a.children.len()).map(|i| (if tot > 0.0 { a.strat_sum[i * nh + h] / tot } else { 0.0 }, tot)));
                }
                a.children.iter().for_each(|c| averages(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| averages(c, out)),
            _ => {}
        }
    }

    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children().iter().for_each(|c| bits(c, out)),
            _ => {}
        }
    }

    /// `iters` iterations of the CubeCL kernel on runtime `R` (in two calls), the game after.
    fn run<R: Runtime<Device: Default>>(make: &dyn Fn() -> Game, units: Option<usize>, iters: u32) -> Result<Game, String> {
        let mut g = make();
        let mut s = CubeclSolver::with_options(client::<R>(), &mut g, units)?;
        s.iterate(iters / 2)?;
        s.iterate(iters - iters / 2)?;
        s.finish(&mut g)?;
        assert_eq!(g.iteration, iters);
        Ok(g)
    }

    fn gpu_or_skip<R: Runtime<Device: Default>>() -> bool {
        // CubeCL panics when no device is there; a test machine without a GPU skips unless THETA_GPU_TEST=1.
        let ok = std::panic::catch_unwind(|| {
            let c = client::<R>();
            eprintln!("CubeCL runtime {}: {:?}", c.name(), c.properties().hardware.max_units_per_cube);
        })
        .is_ok();
        assert!(ok || std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"), "THETA_GPU_TEST=1 and no CubeCL device");
        ok
    }

    // ---------------------------------------------------------------- the compact storage and exact bunching (2026-12-21)

    /// The 8-bit encoder's pieces (`seed8`, `bits8`, `enc8`, the guard, the byte writes through u32 words) on rows given
    /// by the host: one cube per row (`desc`: start in `src`, length, hands per action row, first byte in `out`), every
    /// thread computing the row's maximum itself (the solver's `encode8` reduces it across the cube).
    #[cube(launch)]
    fn enc_rows(src: &[f32], desc: &[u32], out: &mut [Atomic<u32>], scale: &mut [f32]) {
        let r = CUBE_POS_X as usize;
        let lid = UNIT_POS as usize;
        let tg = CUBE_DIM_X as usize;
        let st = desc[r * 4] as usize;
        let len = desc[r * 4 + 1] as usize;
        let n = desc[r * 4 + 2] as usize;
        let base = desc[r * 4 + 3] as usize;
        let mut mx = 0.0f32;
        for e in 0..len {
            mx = max(mx, src[st + e]);
        }
        let ok = mx > 0.0 && mx <= f32::new(3.402_823_5e38_f32);
        let mut sc = 0.0f32;
        let mut inv = 0.0f32;
        let mut seed = 0u32;
        if ok {
            sc = mx / f32::new(1.875_f32);
            inv = 1.0f32 / sc;
            seed = seed8(sc, src[st], src[st + len - 1], len as u32);
        }
        let na = len / n;
        let mut h = lid;
        while h < n {
            let mut any = 0u32;
            let mut arg = 255u32;
            let mut best = 0.0f32;
            for a in 0..na {
                let y = src[st + a * n + h];
                if ok {
                    any |= enc8(y * inv, bits8(seed, (a * n + h) as u32));
                }
                if y > best {
                    best = y;
                    arg = a as u32;
                }
            }
            for a in 0..na {
                let y = src[st + a * n + h];
                let mut x = 0u32;
                if ok {
                    x = enc8(y * inv, bits8(seed, (a * n + h) as u32));
                    if any == 0 && arg == a as u32 {
                        x |= 1u32;
                    }
                }
                let b = base + a * n + h;
                if x != 0 {
                    out[b / 4].fetch_xor(x << (((b % 4) * 8) as u32));
                }
            }
            h += tg;
        }
        if lid == 0 {
            scale[r] = sc;
        }
    }

    /// Rows encoded by [`enc_rows`] on runtime `R`: (16-bit words, scale) per row.
    fn cubecl_encode<R: Runtime<Device: Default>>(rows: &[(Vec<f32>, usize)]) -> Vec<(Vec<i16>, f32)> {
        let client = client::<R>();
        let (mut src, mut desc, mut words) = (vec![], vec![], 0usize);
        for (r, n) in rows {
            desc.extend([src.len() as u32, r.len() as u32, *n as u32, 2 * words as u32]);
            src.extend_from_slice(r);
            words += crate::fp8::words(r.len());
        }
        let nw = words.div_ceil(2).max(1);
        let (sh, dh) = (client.create_from_slice(&bytes_f32(&src)), client.create_from_slice(&bytes_u32(&desc)));
        let oh = client.create_from_slice(&bytes_u32(&vec![0u32; nw]));
        let ch = client.create_from_slice(&bytes_f32(&vec![0f32; rows.len()]));
        // SAFETY: each buffer's element count is the length of the vector it was made from.
        unsafe {
            enc_rows::launch(
                &client,
                CubeCount::Static(rows.len() as u32, 1, 1),
                CubeDim::new_1d(64),
                BufferArg::from_raw_parts(sh, src.len()),
                BufferArg::from_raw_parts(dh, desc.len()),
                BufferArg::from_raw_parts(oh.clone(), nw),
                BufferArg::from_raw_parts(ch.clone(), rows.len()),
            );
        }
        let w32 = u32_of(&client.read_one(oh).unwrap());
        let w16: Vec<i16> = w32.iter().flat_map(|&w| [w as u16 as i16, (w >> 16) as u16 as i16]).collect();
        let sc = f32_of(&client.read_one(ch).unwrap());
        let mut at = 0usize;
        rows.iter()
            .enumerate()
            .map(|(i, (r, _))| {
                let k = crate::fp8::words(r.len());
                let w = w16[at..at + k].to_vec();
                at += k;
                (w, sc[i])
            })
            .collect()
    }

    /// The CubeCL 8-bit encoder gives the CPU's codes and scale bit for bit (`crate::fp8::encode_words`; the native
    /// Metal kernel's `gpu_encoder_matches_the_cpu_bit_for_bit` rows): the 64-bit seed in u32 pairs, stochastic rounding
    /// from the same hash, the per-hand guard, an odd row's last word, all-zero and infinite rows. A runtime whose
    /// division is not IEEE's (WGSL allows 2.5 ulp) may differ in the scale's last bit: reported, asserted only with
    /// `THETA_CUBECL_BITS=1` there; asserted always on CUDA and CubeCL's native Metal runtime.
    fn encoder_bits<R: Runtime<Device: Default>>(strict: bool) {
        if !gpu_or_skip::<R>() {
            return;
        }
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut rows: Vec<(Vec<f32>, usize)> = vec![];
        for &n in &[1usize, 2, 7, 64, 255, 300, 1081, 1326] {
            for &na in &[1usize, 2, 3, 6] {
                for kind in 0..5 {
                    let r: Vec<f32> = (0..n * na)
                        .map(|_| {
                            let u = rnd();
                            match kind {
                                0 => (u * 100.0) as f32,
                                1 => if u < 0.7 { 0.0 } else { (rnd() * 3.0) as f32 },
                                2 => (2f64.powf(-40.0 * u) * 1e3) as f32,
                                3 => if u < 0.01 { 1e6 } else { (rnd() * 1e-3) as f32 },
                                _ => (u * 4.0).floor() as f32,
                            }
                        })
                        .collect();
                    rows.push((r, n));
                }
            }
        }
        rows.push((vec![0.0; 3 * 50], 50));
        rows.push((vec![1.0, f32::INFINITY, 2.0, 0.0], 2));
        rows.push((vec![0.0, 1e-30, 0.0, 2e-30, 0.0, 0.0], 3));
        let gpu = cubecl_encode::<R>(&rows);
        let (mut bad, mut codes) = (vec![], 0usize);
        for (i, ((r, n), (gw, gs))) in rows.iter().zip(&gpu).enumerate() {
            let mut cw = vec![0i16; crate::fp8::words(r.len())];
            let cs = crate::fp8::encode_words(r, *n, &mut cw);
            if gs.to_bits() != cs.to_bits() || gw != &cw {
                let diff = gw.iter().zip(&cw).filter(|(a, b)| a != b).count();
                bad.push(format!("row {i} ({n} hands, {} entries): scale {gs} vs {cs}, {diff} words differ", r.len()));
            }
            codes += r.len();
        }
        eprintln!("CubeCL 8-bit encoder: {} of {} rows differ from the CPU ({codes} codes)", bad.len(), rows.len());
        if strict || std::env::var("THETA_CUBECL_BITS").is_ok_and(|v| v == "1") {
            assert!(bad.is_empty(), "{}", bad.join("\n"));
        }
    }

    const LI: crate::kernel::KernelOptions =
        crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };

    /// The native Metal tests' compact spot (`gpu::tests::li_game_with`; that module is Mac-only): a turn or river with
    /// ranges of a few hundred hands, compact (with these levers) or low_memory, DCFR+ for the last iterate. `scale`
    /// multiplies OOP's range weights (1 + 2^-20: the same game with other rounding, an independent stream of the
    /// stochastic rounding).
    fn li_game_with(board: &str, compact: bool, levers: crate::tree::CompactLevers, scale: f32) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo").unwrap();
        let ip = Range::parse("99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap();
        let build = || Game::new(cfg.clone(), [&oop, &ip]).unwrap();
        let mut g = if compact { crate::tree::build_compact_with(levers, build) } else { crate::tree::build_without_sums(build) };
        g.set_kernel_options(LI);
        for w in g.t.weights[0].iter_mut() {
            *w *= scale;
        }
        g
    }

    /// Every regret, the 8-bit rows decoded (scales checked), and the number of 8-bit rows.
    fn regrets_of(g: &Game) -> (Vec<f32>, usize) {
        fn go(n: &Node, out: &mut Vec<f32>, rows8: &mut usize) {
            match n {
                Node::Action(a) => {
                    match a.packed.as_deref() {
                        Some(pk) => {
                            assert!(pk.is_fp8() && pk.regret_scale >= 0.0 && pk.regret_scale.is_finite(), "scale {}", pk.regret_scale);
                            let mut d = vec![0f32; pk.entries()];
                            pk.load_regrets(&mut d);
                            out.extend(d);
                            *rows8 += 1;
                        }
                        None => out.extend(a.regrets.iter().copied()),
                    }
                    a.children.iter().for_each(|c| go(c, out, rows8));
                }
                Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| go(x, out, rows8))),
                _ => {}
            }
        }
        let (mut out, mut rows8) = (vec![], 0);
        go(&g.root, &mut out, &mut rows8);
        (out, rows8)
    }

    /// The bits of a compact game: f32 rows, and each 8-bit row's words and scale.
    fn bits_c(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                match a.packed.as_deref() {
                    Some(pk) => {
                        out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                        out.push(pk.regret_scale.to_bits());
                        // A 16-bit row's sums (an 8-bit row has none) and the sums' scale (the 8-bit marker).
                        out.extend(pk.strat.iter().map(|&w| w as u32));
                        out.push(pk.strat_scale.to_bits());
                    }
                    None => out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits())),
                }
                a.children.iter().for_each(|c| bits_c(c, out));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| bits_c(x, out))),
            _ => {}
        }
    }

    /// Largest difference of two games' action frequencies at the root and one action below it, in points (the native
    /// Metal tests' `strategy_gap`).
    fn strategy_gap(a: &Game, b: &Game) -> f64 {
        let mut worst = 0.0f64;
        let mut paths = vec!["r:0".to_string()];
        for k in ["c", "b50", "b150"] {
            paths.push(format!("r:0:{k}"));
        }
        let root_w: f64 = a.node_hand_evs("r:0", 0).map(|(_, w)| w.iter().sum()).unwrap_or(0.0);
        for path in paths {
            let (Ok((p, x)), Ok((_, y))) = (a.strategy_at(&path), b.strategy_at(&path)) else { continue };
            let Ok((_, w)) = a.node_hand_evs(&path, p) else { continue };
            let total: f64 = w.iter().sum();
            if total.is_nan() || total <= 0.02 * root_w {
                continue;
            }
            let n = w.len();
            for act in 0..x.len() / n {
                let f = |s: &[f32]| (0..n).map(|h| w[h] * s[act * n + h] as f64).sum::<f64>() / total;
                worst = worst.max(100.0 * (f(&x) - f(&y)).abs());
            }
        }
        worst
    }

    fn answer(g: &Game) -> (f64, [f64; 2]) {
        let e = g.exploitability_per_player();
        (e[0] + e[1], g.ev_fast())
    }

    /// One cube per row, lane 0 alone: the row's scales (the largest |entry|, the largest entry), then every entry's
    /// regret and sum code through `code16` with `encode16`'s seeds; (regret, sum) in one word as the kernel stores
    /// them. `desc`: (first entry, entries) per row; `flags` bit 0: regrets stochastic, bit 1: sums stochastic.
    #[cube(launch)]
    fn enc16_rows(src: &[f32], desc: &[u32], out: &mut [u32], scale: &mut [f32], flags: u32) {
        let r = CUBE_POS_X as usize;
        if UNIT_POS == 0 {
            let st = desc[r * 2] as usize;
            let len = desc[r * 2 + 1] as usize;
            let mut sr = 0.0f32;
            let mut ss = 0.0f32;
            for e in 0..len {
                sr = max(sr, src[st + e].abs());
                ss = max(ss, src[st + e]);
            }
            let mut er = 0.0f32;
            if sr > 0.0f32 {
                er = f32::new(32767.0_f32) / sr;
            }
            let mut es = 0.0f32;
            if ss > 0.0f32 {
                es = f32::new(65535.0_f32) / ss;
            }
            let (rl, rh) = seed16(sr, src[st], src[st + len - 1]);
            let (sl, sh) = seed16(ss, src[st], src[st + len - 1]);
            for e in 0..len {
                let x = src[st + e];
                let cr = code16(x, er, rl, rh, e as u32, (flags & 1u32) != 0, f32::new(-32768.0_f32), f32::new(32767.0_f32));
                let cs = code16(x, es, sl, sh, e as u32, (flags & 2u32) != 0, 0.0f32, f32::new(65535.0_f32));
                out[st + e] = cr | (cs << 16u32);
            }
            scale[2 * r] = sr;
            scale[2 * r + 1] = ss;
        }
    }

    /// The CubeCL 16-bit rounding (`code16`, `seed16`, `dither16`: the 64-bit seed and Weyl step in u32 pairs) gives the
    /// CPU's codes and scales bit for bit (`Packed::store_regrets` / `store_strat` in the default mode, the other modes
    /// against tree.rs's `dither_seed` / `dither`): rows of 1 to 6630 entries, signed and positive, ties at half a code
    /// (Rust's half away from zero, which WGSL's `round` is not), 40 binades. A runtime whose division or
    /// multiply-add is not IEEE's (WGSL allows 2.5 ulp division; CUDA may fuse `x f + dither`) may differ in a code's
    /// last bit: reported, asserted with `strict` (native Metal) or `THETA_CUBECL_BITS=1`.
    fn encoder16_bits<R: Runtime<Device: Default>>(strict: bool) {
        if !gpu_or_skip::<R>() {
            return;
        }
        let strict = strict || std::env::var("THETA_CUBECL_BITS").is_ok_and(|v| v == "1");
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut rnd = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut rows: Vec<Vec<f32>> = vec![];
        for &n in &[1usize, 2, 7, 64, 300, 1081, 6630] {
            for kind in 0..5 {
                let mut r: Vec<f32> = (0..n)
                    .map(|_| {
                        let u = rnd();
                        let sign = if rnd() < 0.5 { -1.0 } else { 1.0 };
                        match kind {
                            0 => ((u - 0.5) * 200.0) as f32,
                            1 => (u * 1e4) as f32,
                            2 => (2f64.powf(-40.0 * u) * 1e3 * sign) as f32,
                            3 => (((u * 32766.0).floor() + 0.5) * sign) as f32,
                            _ => (u * 4.0).floor() as f32,
                        }
                    })
                    .collect();
                if kind == 3 && n > 1 {
                    // Scale 32767: the regrets' codes are the values, so x.5 is a tie.
                    r[0] = 32767.0;
                }
                rows.push(r);
            }
        }
        rows.push(vec![0.0; 50]);
        let client = client::<R>();
        let (mut src, mut desc) = (vec![], vec![]);
        for r in &rows {
            desc.extend([src.len() as u32, r.len() as u32]);
            src.extend_from_slice(r);
        }
        let (mut differ, mut total) = (0usize, 0usize);
        for flags in 0..4u32 {
            let (sh, dh) = (client.create_from_slice(&bytes_f32(&src)), client.create_from_slice(&bytes_u32(&desc)));
            let oh = client.create_from_slice(&bytes_u32(&vec![0u32; src.len()]));
            let ch = client.create_from_slice(&bytes_f32(&vec![0f32; 2 * rows.len()]));
            // SAFETY: each buffer's element count is the length of the vector it was made from.
            unsafe {
                enc16_rows::launch(
                    &client,
                    CubeCount::Static(rows.len() as u32, 1, 1),
                    CubeDim::new_1d(32),
                    BufferArg::from_raw_parts(sh, src.len()),
                    BufferArg::from_raw_parts(dh, desc.len()),
                    BufferArg::from_raw_parts(oh.clone(), src.len()),
                    BufferArg::from_raw_parts(ch.clone(), 2 * rows.len()),
                    flags,
                );
            }
            let words = u32_of(&client.read_one(oh).unwrap());
            let sc = f32_of(&client.read_one(ch).unwrap());
            let mut at = 0usize;
            for (i, r) in rows.iter().enumerate() {
                let n = r.len();
                let w = &words[at..at + n];
                at += n;
                let mut pk = crate::tree::Packed::new16(vec![0i16; n].into(), vec![0u16; n].into());
                pk.store_regrets(r, 0);
                pk.store_strat(r);
                let (sr, ss) = (pk.regret_scale, pk.strat_scale);
                let er = if sr > 0.0 { 32767.0 / sr } else { 0.0 };
                let es = if ss > 0.0 { 65535.0 / ss } else { 0.0 };
                let code = |scale: f32, f: f32, stoch: bool, lo: f32, hi: f32| -> Vec<f32> {
                    let seed = crate::tree::dither_seed(scale, r);
                    r.iter().enumerate().map(|(k, &v)| if stoch { (v * f + crate::tree::dither(seed, k)).floor() } else { (v * f).round() }.clamp(lo, hi)).collect()
                };
                let want_r: Vec<i16> = code(sr, er, flags & 1 != 0, -32768.0, 32767.0).iter().map(|&v| v as i16).collect();
                let want_s: Vec<u16> = code(ss, es, flags & 2 != 0, 0.0, 65535.0).iter().map(|&v| v as u16).collect();
                if flags == 2 {
                    assert_eq!((&pk.regrets[..], &pk.strat[..]), (&want_r[..], &want_s[..]), "row {i}: the reference is the CPU's store");
                }
                let bad_scale = (sc[2 * i].to_bits(), sc[2 * i + 1].to_bits()) != (sr.to_bits(), ss.to_bits());
                let bad = (0..n).filter(|&k| (w[k] as u16 as i16, (w[k] >> 16) as u16) != (want_r[k], want_s[k])).count();
                differ += bad + bad_scale as usize;
                total += n;
                if strict {
                    assert!(!bad_scale, "row {i} flags {flags}: scales {:?} vs {:?}", (sc[2 * i], sc[2 * i + 1]), (sr, ss));
                    assert_eq!(bad, 0, "row {i} ({n} entries, flags {flags}): {bad} codes differ");
                }
            }
        }
        eprintln!("CubeCL 16-bit rounding: {differ} of {total} codes and scales differ from the CPU");
        assert!(total > 100_000);
    }

    /// A DCFR game in the 16-bit storage: `li_game_with`'s spot with strategy sums, OOP's weights times `scale`.
    fn game16(board: &str, scale: f32) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A8o+,KTo+,QTo+,JTo").unwrap();
        let ip = Range::parse("99-22,A9s-A2s,K9s-K5s,QTs+,JTs,T9s,98s,87s,76s,ATo+,KJo+,QJo").unwrap();
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        for w in g.t.weights[0].iter_mut() {
            *w *= scale;
        }
        g.set_compression(true);
        g
    }

    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_wgsl_16bit_rounding_matches_the_cpu() {
        encoder16_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>(false);
    }

    #[cfg(feature = "gpu-cubecl-metal")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_metal_16bit_rounding_matches_the_cpu() {
        encoder16_bits::<cubecl::metal::MetalRuntime>(true);
    }

    #[cfg(feature = "gpu-cubecl-cuda")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_cuda_16bit_rounding_matches_the_cpu() {
        encoder16_bits::<cubecl::cuda::CudaRuntime>(false);
    }

    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_wgsl_encoder_matches_the_cpu() {
        encoder_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>(false);
    }

    #[cfg(feature = "gpu-cubecl-metal")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_metal_encoder_matches_the_cpu() {
        encoder_bits::<cubecl::metal::MetalRuntime>(true);
    }

    #[cfg(feature = "gpu-cubecl-cuda")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_cuda_encoder_matches_the_cpu() {
        encoder_bits::<cubecl::cuda::CudaRuntime>(true);
    }
}
