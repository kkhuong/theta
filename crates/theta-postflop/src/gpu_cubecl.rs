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
//! Since 2026-12-20 (the owner: native Metal stays on the Mac, CubeCL is the GPU kernel everywhere else) `gpu_kernel`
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
const LEAVES: u32 = subtree_plan::LEAVES;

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
    /// `THETA_STOCHASTIC_ROUNDING`'s mode for the 16-bit rows (`tree::stochastic_mode`: 0 nearest, 1 all, 2 the sums),
    /// plus 4 with `THETA_EXACT_DITHER` (`tree::sr16_exact`).
    pub stoch: u32,
    /// The split terminal sums (`sweep`): every mass a pair (hi, lo), the workgroup rows sized for both halves.
    pub split: bool,
    /// A suit-isomorphic (reduced) tree kept reduced (2026-12-22, the WGSL kernel's `MRSIZE > 1`, ported before its
    /// retirement): a traverser's decision reads its children's values through the hands' orbits under the swaps its
    /// board keeps (`Plan::orb`), and a chance node adds the left-out cards' values as its representatives' with the
    /// traverser's suits swapped (`Plan::mir`, `Plan::perm`), through one more row of workgroup memory (`Wg::mr`).
    pub mr: bool,
    /// The profile's ablations (`probe`; `examples/gpu_profile.rs`, results/gpu_speed_2026-12-24). 0, every solve's value:
    /// nothing of them is compiled in.
    pub probe: u32,
    /// The walk without recursion (`flat`); else `visit`. The bits are the same.
    pub flat: bool,
    /// Some upper walk has a card over leaves (`subtree_plan::LEAVES`): `card_leaves` is compiled in. A river has none, and
    /// `visit` would hold a copy a level.
    pub cards: bool,
}

/// The profile's ablations (`Variant::probe`, bits): each leaves one part of the walk out, so that part's time is a
/// difference of two runs. The answers of a probed run mean nothing.
pub mod probe {
    /// Regrets and sums are not written (every probed run then walks the same strategy, every pass).
    pub const NO_UPDATE: u32 = 1;
    /// A terminal is worth 0 without its sweep.
    pub const NO_SWEEP: u32 = 2;
    /// The walk returns at once: what the launches themselves cost.
    pub const EMPTY: u32 = 4;
    /// Uniform strategies, no regret read.
    pub const NO_REGRETS: u32 = 8;
    /// Only the units' launches, or only the top walk's.
    pub const UNITS_ONLY: u32 = 16;
    pub const TOP_ONLY: u32 = 32;
}

impl Shape {
    /// Floats from a sweep row's hi half (the sorted row, the card segments) to its lo half.
    fn lo_at(&self) -> usize {
        3 * self.maxh + 53
    }

    /// Halves of a mass: 2 with `split`.
    fn halves(&self) -> usize {
        1 + self.split as usize
    }
}

/// The terminal sweep.
mod sweep;
/// `visit` as one loop.
mod flat;
use sweep::sweep as terminal_sweep;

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
fn code16(x: f32, f: f32, lo: u32, hi: u32, e: u32, stoch: bool, exact: bool, min_c: f32, max_c: f32) -> u32 {
    let u = x * f;
    let mut c = 0.0f32;
    if stoch {
        if exact {
            // tree.rs's `sr16_exact`: the product's remainder from a fused multiply-add, the step in exact f32.
            let r = fma(x, f, -u);
            let fl = u.floor();
            let fr = u - fl;
            let d = dither16(lo, hi, e);
            c = fl;
            if fr - (1.0f32 - d) >= -r {
                c += 1.0f32;
            }
            if fr == 0.0f32 && d < -r {
                c -= 1.0f32;
            }
        } else {
            c = (u + dither16(lo, hi, e)).floor();
        }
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
                let cr = code16(buf[a * s.hpt + q], er, rl, rh, e as u32, comptime!((s.stoch & 3) == 1), comptime!((s.stoch & 4) != 0), f32::new(-32768.0_f32), f32::new(32767.0_f32));
                let cs = code16(sb[a * s.hpt + q], es, sl, sh, e as u32, comptime!((s.stoch & 3) != 0), comptime!((s.stoch & 4) != 0), 0.0f32, f32::new(65535.0_f32));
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

/// Whether some hand of either player has reach (three flags in rotation, as the WGSL kernel): one flag and one barrier
/// for both players.
#[cube]
fn any_reach(ro: &Array<f32>, rt: &Array<f32>, c: &mut Ctx, wg: &mut Wg, #[comptime] s: Shape) -> bool {
    let mut hit = false;
    #[unroll]
    for q in 0..s.hpt {
        if ro[q] > 0.0 || rt[q] > 0.0 {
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

/// Regret-matching denominators of the decision at `roff` (`na` actions, `np` hands) for this thread's hands.
#[cube]
fn denominators(regrets: &mut [f32], c: &mut Ctx, roff: usize, na: usize, np: usize, den: &mut Array<f32>, #[comptime] s: Shape) {
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut x = 0.0f32;
        if h < np && comptime!((s.probe & probe::NO_REGRETS) == 0) {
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

/// A chance node over leaves of an upper walk (`subtree_plan::LEAVES`): its children's rows, the hands that hold each
/// card at 0, summed in the children's order as `visit` sums them (the same bits), the reads eight at a time so that a
/// thread does not wait for each in turn.
#[cube]
#[allow(clippy::too_many_arguments)]
fn card_leaves(tab: &[u32], vrow: &mut [f32], c: &mut Ctx, wg: &mut Wg, v: u32, na: usize, out: &mut Array<f32>, #[comptime] s: Shape) {
    let wgt = f32::reinterpret(nd(tab, c, wg, v, 7usize));
    let first = c.tbase + (v as usize + 1) * 8;
    let slot = tab[first + 6] as usize;
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        let mut acc = 0.0f32;
        if h < c.nt {
            let cards = tab[c.off_hands + c.toff + h];
            let mut a = 0usize;
            while a < na {
                let mut x = Array::<f32>::new(8usize);
                let mut card = Array::<u32>::new(8usize);
                #[unroll]
                for k in 0..8usize {
                    // Past the last child: the last one again, not added.
                    let i = min(a + k, na - 1);
                    x[k] = vrow[(slot + i) * s.maxh + h];
                    card[k] = tab[first + i * 8 + 5] >> 24;
                }
                #[unroll]
                for k in 0..8usize {
                    let mut y = x[k];
                    if holds(cards, card[k]) {
                        y = 0.0;
                    }
                    if a + k == 0 {
                        acc = y;
                    } else if a + k < na {
                        acc += y;
                    }
                }
                a += 8;
            }
        }
        out[q] = acc * wgt;
    }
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
        // A leaf of an upper walk: a row an earlier pass wrote (0 where no hand reaches it, so its reach is not asked).
        let leaf = c.top && v != c.s0 && (kp & 0x1000) != 0;
        let mut live = true;
        if !leaf && !travdec && kind < FOLD {
            // Worth 0 without opponent reach, but walked on while the traverser reaches it: its decisions below learn
            // (the CPU's `fast::zero_opponent`, results/b200_stall_2026-12-23). `live` is the same in every thread.
            live = any_reach(ro, rt, c, wg, s);
        }
        if !live {
            zero_row(out, s);
        } else if leaf {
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
        } else if comptime!(s.cards) && c.top && (kp & LEAVES) != 0 {
            card_leaves(tab, vrow, c, wg, v, (kp >> 16) as usize, out, s);
        } else if kind >= FOLD {
            let lc = nd(tab, c, wg, v, 5usize);
            let aux = nd(tab, c, wg, v, 7usize);
            if comptime!((s.probe & probe::NO_SWEEP) != 0) {
                zero_row(out, s);
            } else if comptime!(s.bx) {
                let mat = nd(tab, c, wg, v, 2usize);
                sweep_bx(tab, bmat, c, wg, v, lc, aux, mat, kind, ro, out, s);
            } else {
                terminal_sweep(tab, c, wg, lays, v, lc, aux, kind, ro, out, s);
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
                        if comptime!((s.probe & probe::NO_UPDATE) != 0) {
                            learns = false;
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

/// One pass: one workgroup per unit (or per upper walk when `top`) from the `first`-th start on, the traverser `trav`.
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
    first: u32,
    #[comptime] s: Shape,
) {
    let lid = UNIT_POS as usize;
    if comptime!((s.probe & probe::EMPTY) != 0) {
        // `top` is 0 or 1: always taken, but only known at run time, so the walk after it is compiled as usual.
        if top < 2 {
            terminate!();
        }
    }
    let mut wg = Wg {
        w: Shared::<[f32]>::new_slice(s.nb * s.sweep),
        t1: Shared::<[f32]>::new_slice(comptime!(s.tg * s.halves())),
        g: Shared::<[f32]>::new_slice(comptime!(s.ng * s.halves())),
        ctot: Shared::<[f32]>::new_slice(comptime!(s.nct * s.halves())),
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
    if is_top {
        tbase = tab[1] as usize;
    }
    // Word 8: the units, then the upper walks' starts in the top table.
    let me = (first + CUBE_POS_X) as usize;
    let s0 = tab[tab[8] as usize + me];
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
            wg.w[i] = f32::new(1.0e30_f32);
            i += s.tg;
        }
        i = lid;
        while i < comptime!(max(s.ncap * 8, 1)) {
            wg.tn[i] = 0x7FFF_FFFFu32;
            i += s.tg;
        }
        i = lid;
        while i < comptime!(max(s.ncap * 4, 1)) {
            wg.cf[i] = f32::new(1.0e30_f32);
            i += s.tg;
        }
        i = lid;
        // Both halves of the split sums' rows (`Shape::halves`).
        while i < comptime!(s.nct * s.halves()) {
            wg.ctot[i] = f32::new(1.0e30_f32);
            i += s.tg;
        }
        i = lid;
        while i < comptime!(s.tg * s.halves()) {
            wg.t1[i] = f32::new(1.0e30_f32);
            i += s.tg;
        }
        i = lid;
        while i < comptime!(s.ng * s.halves()) {
            wg.g[i] = f32::new(1.0e30_f32);
            i += s.tg;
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
        c.lh = tab[tab[10] as usize + me];
    }
    // No showdown layout of its own (lh 0): the slot holds the fold layout again, never read (`sweep` checks l == 0
    // first).
    let l0 = load_lay(tab, &c, 0usize, s);
    let lays = Lays { l0, lh: load_lay(tab, &c, c.lh as usize, s) };
    sync_cube();
    if is_top {
        // An upper walk reads every leaf's value row once: all that fit into the sweep rows now (it has no
        // terminals to sweep), each thread its own hands' entries, so W needs no barrier of its own.
        for i in 0..un_size {
            let at = tbase + (s0 as usize + i) * 8;
            let li = tab[at + 7] as usize;
            if i > 0 && (tab[at] & 0x1000) != 0 && li < s.wrows {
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
    // The reaches along the path from the root (a node above that is not the traverser's decision and that
    // neither player's hands reach stops the walk, and the unit is worth 0).
    let mut cut = false;
    if du > 0 {
        let mut path = Array::<u32>::new(s.dmax);
        // An upper walk's root names its node in the whole tree.
        let mut x = s0;
        if is_top {
            x = tab[tbase + s0 as usize * 8 + 1];
        }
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
                go = any_reach(&ro, &rt, &mut c, &mut wg, s);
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
    if comptime!(s.flat) {
        if !cut {
            flat::visit_flat(tab, regrets, ssum, vrow, fp8, sc8, bmat, &mut c, &mut wg, &lays, &ro, &rt, &mut val, s);
        }
    } else if !cut {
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

/// The `n` floats of `dst` from `at`: `src`'s `m`, repeated (the marks of a step's proof of work, a new game's zeros).
#[cube(launch)]
fn tile(src: &[f32], dst: &mut [f32], at: u32, n: u32, m: u32) {
    let mut i = ABSOLUTE_POS;
    let step = CUBE_COUNT * CUBE_DIM as usize;
    while i < n as usize {
        dst[at as usize + i] = src[i % m as usize];
        i += step;
    }
}

/// Floats of one set of sweep rows: the opponent's reach row, the sorted row, the card segments (both halves if split).
fn sweep_floats(maxh: usize, split: bool) -> usize {
    maxh + (1 + split as usize) * (3 * maxh + 53)
}

/// Workgroup memory bytes of the kernel (as the WGSL kernel counts them).
fn workgroup_bytes(maxh: usize, tg: usize, nb: usize, parts: usize, split: bool, mirrors: bool) -> usize {
    let k = 1 + split as usize;
    [nb * sweep_floats(maxh, split), k * tg, k * tg.div_ceil(32), k * 52 * parts, 3, 4, if mirrors { maxh } else { 1 }].iter().map(|&n| (4 * n).div_ceil(16) * 16).sum()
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
    put(plan.units.iter().chain(&plan.tops).copied().collect(), &mut tab);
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
    /// The f32 terminal sums even where the split ones could run (tests, A/Bs).
    pub f32_sums: bool,
    /// `Shape::poison` (tests).
    pub poison: bool,
    /// CubeCL's unchecked launch (None: `THETA_CUBECL_UNCHECKED=1`); only for a plan that passes `bounds::check`, on f32 sums.
    pub unchecked: Option<bool>,
    /// Bytes of one upload or readback chunk of the f32 rows (tests; None: [`CHUNK`]).
    pub chunk: Option<usize>,
    /// [`probe`]'s bits (the profile; 0: a solve).
    pub probe: u32,
    /// `PlanOptions::tier` (tuning).
    pub tier: Option<(usize, usize)>,
    /// Most threads of a workgroup (tuning; None: `THETA_CUBECL_TG`, else by the tree's size, `BUSY`): fewer threads take more hands each.
    pub threads: Option<usize>,
    /// The walk without recursion (`Shape::flat`; None: `THETA_CUBECL_FLAT` 0 or 1, else by the tree's size, `BUSY`).
    pub flat: Option<bool>,
}

/// Most workgroups of one launch (WebGPU's limit in a dimension).
const MAX_CUBES: u32 = 65_535;

/// The workgroups the device runs side by side at full speed (`subtree_plan::tiers`): its multiprocessors (CUDA and HIP
/// say), else 64.
fn parallel(client: &Client) -> usize {
    client.properties().hardware.num_streaming_multiprocessors.map_or(64, |n| n as usize)
}

/// Terminals per multiprocessor from which a tree keeps the device busy (`with_variant`; on an RTX 4090, 128 of them, a
/// river of 409 terminals is faster on `visit`, a turn of 722 on `flat`,
/// results/gpu_speed_2026-12-24).
const BUSY: usize = 5;

/// The terminals below `n`.
fn terminals_of(n: &crate::tree::Node) -> usize {
    match n {
        crate::tree::Node::Action(a) => a.children.iter().map(terminals_of).sum(),
        crate::tree::Node::Chance(c) => c.built_children().iter().map(terminals_of).sum(),
        _ => 1,
    }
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
    /// One row of `UNWRITTEN` marks: `iterate` puts it on every value row before a step.
    marks: Handle,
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
    /// Why the terminal sums are plain f32 on this device (`None`: they are split).
    sums_note: Option<String>,
    /// `THETA_CUBECL_UNCHECKED=1` (or `Variant::unchecked`) and a plan that passed `bounds::check`: CubeCL's unchecked
    /// launch (no bounds checks in the kernel). Off by default (the owner's call, results/gpu_cubecl_unchecked_2026-12-22).
    unchecked: bool,
    /// Bytes of one readback chunk of the f32 rows (`CHUNK`; `Variant::chunk` in tests).
    chunk: usize,
}

/// Floats from which the device writes the marks and the zeros itself (`put_tiles`); fewer are copied from the host, which
/// spares a small tree the compile of one more kernel.
const TILES: usize = 1 << 18;

/// Puts `src` (`m` floats), repeated, on the `n` floats of `dst` (`len` in all) from `at`.
fn put_tiles(client: &Client, src: &Handle, m: usize, dst: &Handle, len: usize, at: usize, n: usize) {
    assert!(at + n <= len && len <= u32::MAX as usize && m > 0, "tiles {at} + {n} of {len}, {m} floats each");
    let cubes = n.div_ceil(256).clamp(1, 1024) as u32;
    let units = client.properties().hardware.max_units_per_cube.min(256);
    // SAFETY: the callers' handles have `m` and `len` floats; `tile` writes `at + i` for `i < n` and reads below `m`.
    unsafe {
        tile::launch(client, CubeCount::Static(cubes, 1, 1), CubeDim::new_1d(units), BufferArg::from_raw_parts(src.clone(), m), BufferArg::from_raw_parts(dst.clone(), len), at as u32, n as u32, m as u32);
    }
}

/// The game's f32 rows into `bufs` (regrets, sums; `entries` floats each, the sums only with sums), one chunk of at
/// most `chunk` bytes at a time, each written and waited for before the next is built. A chunk of zeros (a new game's
/// every one: gigabytes on a real flop) is written by the device itself. The rows are read and copied on every core.
fn upload_rows(client: &Client, plan: &Plan, game: &mut Game, bufs: [&Handle; 2], entries: usize, chunk: usize) -> Result<(), String> {
    use rayon::prelude::*;
    let per = (chunk / 4).max(1);
    let rows = rows_of(plan, game);
    let zero = client.create_from_slice(bytes_f32(&[0.0; 4]));
    let sets: &[(bool, &Handle)] = if plan.li { &[(false, bufs[0])] } else { &[(false, bufs[0]), (true, bufs[1])] };
    for &(sums, h) in sets {
        let mut lo = 0usize;
        while lo < entries {
            let n = per.min(entries - lo);
            // The chunk's parts: (place in it, floats), in order and apart (the rows are).
            let parts: Vec<(usize, &[f32])> = rows[rows_in(&rows, lo, n)]
                .iter()
                .filter_map(|(off, r, s)| {
                    let row: &[f32] = if sums { s } else { r };
                    overlap(*off, row.len(), lo, n).map(|(a, b, m)| (b, &row[a..a + m]))
                })
                .collect();
            if n >= TILES && parts.par_iter().all(|(_, x)| x.iter().all(|x| x.to_bits() == 0)) {
                put_tiles(client, &zero, 4, h, entries, lo, n);
            } else {
                let mut v = vec![0f32; n];
                let (mut rest, mut at) = (&mut v[..], 0usize);
                let mut to: Vec<(&mut [f32], &[f32])> = Vec::with_capacity(parts.len());
                for (b, x) in parts {
                    let (dst, tail) = std::mem::take(&mut rest).split_at_mut(b - at).1.split_at_mut(x.len());
                    to.push((dst, x));
                    (rest, at) = (tail, b + x.len());
                }
                to.into_par_iter().for_each(|(dst, x)| dst.copy_from_slice(x));
                client.write(&span(h, lo, n, entries), cubecl::bytes::Bytes::from_elems(v));
                block_on(client.sync()).map_err(|e| format!("CubeCL: {e:?}"))?;
            }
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

/// A device buffer of four-byte elements with its length, for the CubeCL kernels. The fields are private and the only
/// constructor uploads exactly `len` elements, so the length [`CubeBuf::arg`] states is always the buffer's own.
pub(crate) struct CubeBuf {
    h: cubecl::server::Handle,
    len: usize,
}

impl CubeBuf {
    /// Uploads the words `f(0) .. f(n - 1)` (one zero word for `n` = 0), written straight into the upload's bytes.
    pub(crate) fn from_words(client: &Client, n: usize, f: impl Fn(usize) -> u32 + Sync) -> CubeBuf {
        use rayon::prelude::*;
        let len = n.max(1);
        let mut bytes = vec![0u8; len * 4];
        bytes[..n * 4].par_chunks_mut(1 << 20).enumerate().for_each(|(c, out)| {
            for (i, w) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                *w = f((c << 18) + i).to_le_bytes();
            }
        });
        CubeBuf { h: client.create(cubecl::bytes::Bytes::from_bytes_vec(bytes)), len }
    }

    /// Elements (at least 1).
    pub(crate) fn len(&self) -> usize {
        self.len
    }

    /// The whole buffer, as f32.
    pub(crate) fn read_f32(&self, client: &Client) -> Result<Vec<f32>, String> {
        let bytes = client.read_one(self.h.clone()).map_err(|e| format!("CubeCL: {e:?}"))?;
        Ok(bytes.as_chunks::<4>().0.iter().map(|&c| f32::from_le_bytes(c)).collect())
    }

    /// The buffer as a launch argument.
    pub(crate) fn arg(&self) -> BufferArg {
        // SAFETY: `from_words` made the handle from exactly `len` four-byte elements, nothing resizes it, and the
        // fields are private.
        unsafe { BufferArg::from_raw_parts(self.h.clone(), self.len) }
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
    /// Why this solve's terminal sums are plain f32 (`None`: the split sums run).
    /// Whether the terminal sums are split (double-float) rather than f32 (`sums_note` says why not).
    pub fn split_sums(&self) -> bool {
        self.sums_note.is_none()
    }

    pub fn sums_note(&self) -> Option<&str> {
        self.sums_note.as_deref()
    }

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
        // An open bug: on WARP (Windows' software D3D12 adapter), 16-bit storage solves 47 points of frequency away from
        // the CPU since the split sums' kernel changes (GPU CI 51074117589 and 51176964601), with or without the probe;
        // f32 storage there, and 16-bit on Metal, lavapipe and wgpu on Metal, match. Refused until it is found.
        if game.is_compressed() && is_warp(&client) {
            return Err("CubeCL on WARP: 16-bit storage gives wrong values there (an open bug), the CPU solves it".to_string());
        }
        let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
        let props = client.properties();
        let max_tg = (props.hardware.max_units_per_cube as usize).min(1024) / 32 * 32;
        if max_tg < 32 {
            return Err(format!("CubeCL: {max_tg} threads per cube, the kernel needs 32 or more"));
        }
        let asked = variant.threads.or_else(|| std::env::var("THETA_CUBECL_TG").ok().and_then(|v| v.parse().ok()));
        // Few units wait on one another's memory reads: a thread a hand and `visit`. Many keep every multiprocessor busy:
        // `flat` with two hands a thread, half the threads and so twice the workgroups side by side ([`BUSY`]).
        let par = parallel(&client);
        let busy = terminals_of(&game.root) >= BUSY * par;
        let max_tg = match asked {
            Some(t) => max_tg.min(t / 32 * 32).max(32),
            None if busy && maxh > 64 => max_tg.min(maxh.div_ceil(2).div_ceil(32) * 32),
            None => max_tg,
        };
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
        // Opt-in (`THETA_CUBECL_CACHE=1`) until its Mac A/B runs on a quiet machine (the owner's rule: GPU changes ship on by
        // default only when measured better); the bits are the same either way (tests). Never on WARP (Windows' software
        // D3D12 adapter): there the cached kernel gave wrong values on a turn (exploitability 51.5 for 4.89, depending on
        // which kernels ran before it in the process) and one variant of it hung, while Metal, wgpu on Metal and lavapipe
        // give the uncached bits on every shape, with workgroup memory poisoned too (results/gpu_cubecl_2026-12-20).
        let cache = variant.cache.unwrap_or_else(|| std::env::var("THETA_CUBECL_CACHE").is_ok_and(|v| v == "1")) && !is_warp(&client);
        let per_node = if cache { 48 } else { 0 };
        // Rows as long as the workgroup is wide: one kernel for every range of that size (`PlanOptions::row`). Not where only
        // the exact length leaves room for the split sums.
        let maxh = if workgroup_bytes(tg * hpt, tg, 1, parts, true, mirrors) <= wg_limit { tg * hpt } else { maxh };
        // The split sums where both halves fit and the device's arithmetic passes the probe; else the f32 sums, and why.
        let wide = workgroup_bytes(maxh, tg, 1, parts, true, mirrors);
        let sums_note = if !subtree_plan::split_sums() || variant.f32_sums {
            Some("f32 terminal sums asked for".to_string())
        } else if game.bunching().is_some() {
            // Exact bunching's terminals (`sweep_bx`) do not use the split rows: they would only cost memory.
            Some("f32 terminal sums: exact bunching's terminals have no split sums".to_string())
        } else if wide > wg_limit {
            Some(format!("f32 terminal sums: the split ones need {wide} bytes of workgroup memory for {maxh} hands, the device has {wg_limit}"))
        } else if is_warp(&client) {
            // WARP's compiler breaks the double-float products (its probe fails there): not offered, and the probe's
            // kernel not run on a software adapter with a history of miscompiles (the cache below).
            Some("f32 terminal sums: WARP (Windows' software D3D12 adapter) breaks double-float products".to_string())
        } else {
            crate::gpu_df_cube::df_refusal(&client).map(|why| format!("f32 terminal sums: {why}"))
        };
        let split = sums_note.is_none();
        let nb = if workgroup_bytes(maxh, tg, 2, parts, split, mirrors) + 128 * per_node <= wg_limit && std::env::var("THETA_GPU_SUBTREE_NB").map_or(true, |v| v != "1") { 2 } else { 1 };
        let need = workgroup_bytes(maxh, tg, nb, parts, split, mirrors);
        if need > wg_limit {
            return Err(format!("CubeCL: the kernel needs {need} bytes of workgroup memory for {maxh} hands, the device has {wg_limit}"));
        }
        // 16 bytes of slack per cached array (the allocator's alignment).
        let ncap = if cache { wg_limit.saturating_sub(need + 32) / 48 } else { 0 };
        let order = subtree_plan::preorder(game);
        let cap = if ncap > 0 { ncap } else { usize::MAX };
        let (plan, bun) = plan_of(game, &order, units, cap, li, Some(par), variant.tier, maxh)?;
        debug_assert_eq!(plan.maxh, maxh);
        let flat = variant.flat.unwrap_or_else(|| std::env::var("THETA_CUBECL_FLAT").map_or(busy, |v| v == "1"));
        let shape = shape_of(&plan, bun.is_some(), tg, hpt, nb, plane, ncap, variant.poison, split, variant.probe, flat);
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
        // `bounds::check` proves the f32 sweep's workgroup indices only: the split sums' lo halves are not covered, so
        // they always run checked.
        if want_unchecked && shape.split {
            eprintln!("theta: the CubeCL kernel runs bounds-checked: the unchecked launch is not proven for the split sums");
        }
        // CubeCL's CUDA runtime (LLVM) has no bounds checks in either launch (0.11.4: only its WGSL, SPIR-V and C++ compilers
        // insert them), so there a plan that fails is refused, as on native Metal. The split sums' lo halves lie a fixed
        // distance after the hi ones inside the sweep rows (`Shape::lo_at`, `sweep_floats`), so the proof holds for them too.
        if client.name().starts_with("cuda") {
            check(&plan, &shape, bun.as_ref(), lens_of(&plan, fp8.len(), sc8.len(), mats.len()))?;
        }
        let unchecked = want_unchecked && !shape.split && {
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
        let marks = client.create_from_slice(bytes_f32(&vec![crate::gpu_fault::UNWRITTEN; maxh.max(1)]));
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
        Ok(CubeclSolver { client, tab_len: tab.len(), tab: tab_h, regrets, ssum, ssum_len, vrow, vrow_len, marks, fp8, fp8_len, sc8, sc8_len, bmat, bmat_len, plan, shape, iteration: game.iteration, sums_note, unchecked, chunk: variant.chunk.unwrap_or(CHUNK) })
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

    /// What keeps the kernel inside its buffers, for a run's note: CubeCL's checks in the kernel, or the plan's proof before
    /// the first launch (`bounds::check`: on CUDA always, where CubeCL inserts none; with the unchecked launch elsewhere).
    pub fn checks(&self) -> &'static str {
        if self.client.name().starts_with("cuda") {
            "plan-checked"
        } else if self.unchecked {
            "unchecked"
        } else {
            "bounds-checked"
        }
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

    /// `count` iterations (each, for both traversers: the units, then the upper walks tier by tier), then waits for them. An
    /// error (the device's, a panic of the runtime, or no trace of the work: `crate::gpu_fault`) leaves the rows
    /// unusable.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        use crate::gpu_fault::{next, written, Fault, INJECTED};
        if count == 0 {
            return Ok(());
        }
        let fault = next();
        no_panic(|| {
            // The value rows are rewritten by every pass: marked before the step, checked after it.
            if self.vrow_len >= TILES {
                put_tiles(&self.client, &self.marks, self.shape.maxh.max(1), &self.vrow, self.vrow_len, 0, self.vrow_len);
            } else {
                self.client.write(&self.vrow, cubecl::bytes::Bytes::from_elems(vec![crate::gpu_fault::UNWRITTEN; self.vrow_len]));
            }
            if !matches!(fault, Some(Fault::Error | Fault::Silent)) {
                self.launch(count);
            }
            block_on(self.client.sync()).map_err(|e| format!("CubeCL: {e:?}"))?;
            if matches!(fault, Some(Fault::Error | Fault::LateError)) {
                return Err(format!("CubeCL: {INJECTED}"));
            }
            if self.shape.probe != 0 {
                return Ok(());
            }
            // The last pass is player 1's: the tree root's row. The marks are NaN, so a walk below that did not run or
            // broke is in it too (a sum or product with NaN is NaN), but for lines no hand reaches, where no walk is read.
            let at = self.plan.nodes[0].vslot as usize * self.shape.maxh;
            let b = self.read(&span(&self.vrow, at, self.plan.n[1] as usize, self.vrow_len))?;
            written(&floats(&b), "the root's values")
        })
    }

    fn launch(&mut self, count: u32) {
        let s = self.shape;
        // Each pass's launches (upper walks or units, the first start, workgroups): the units, then the upper walks tier
        // by tier.
        let units = self.plan.units.len() as u32;
        let mut runs: Vec<(u32, u32, u32)> = vec![];
        let mut run = |top: u32, a: u32, b: u32| {
            runs.extend((a..b).step_by(MAX_CUBES as usize).map(|f| (top, f, MAX_CUBES.min(b - f))));
        };
        run(0, 0, units);
        self.plan.passes.iter().for_each(|&(a, b)| run(1, units + a, units + b));
        runs.retain(|r| s.probe & [probe::TOP_ONLY, probe::UNITS_ONLY][r.0 as usize] == 0);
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
                for &(top, first, count) in &runs {
                    // SAFETY: `from_raw_parts` states each buffer's element count: the handles are this solver's
                    // own, made in `with_options` from vectors of exactly those lengths (tab_len words, entries, the
                    // sums' and value rows' lengths), never resized (the value rows at `vrow_len`).
                    // The default launch is CubeCL's checked one (bounds checks in the kernel, but none on CUDA, where
                    // `with_variant` refuses a plan that fails `bounds::check`); `launch_unchecked`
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
                            first,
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
                            first,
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
        use rayon::prelude::*;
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
                rows[range].par_iter_mut().for_each(|(off, r, s)| {
                    let row: &mut [f32] = if is_sums { s } else { r };
                    if let Some((a, b, m)) = overlap(*off, row.len(), lo, n) {
                        row[a..a + m].copy_from_slice(&got[b..b + m]);
                    }
                });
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
mod tests;
