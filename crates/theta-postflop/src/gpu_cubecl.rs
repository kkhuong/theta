//! The subtree-major DCFR walk written once in Rust with CubeCL (feature `gpu-cubecl`, off by default; an evaluation,
//! results/gpu_cubecl_2026-12-20). CubeCL (github.com/tracel-ai/cubecl, MIT OR Apache-2.0, the Burn project's GPU
//! language) turns the `#[cube]` functions below into MSL (its native Metal runtime, or wgpu's Metal backend), WGSL,
//! SPIR-V (Vulkan) or CUDA C++ at run time.
//!
//! The kernel is a line-for-line port of the hand-written WGSL kernel (`gpu_wgpu.wgsl`; the Metal original is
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
    /// The tree has a lock (`subtree_plan::Plan::lk`, the table's word 11): the lock path is compiled in; else the
    /// plain kernel.
    pub locks: bool,
    /// Tests: fill workgroup memory with garbage before anything else (what a device that does not zero it may hold
    /// from an earlier dispatch); the bits must not change.
    pub poison: bool,
}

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
            sweep(tab, c, wg, lays, v, lc, aux, kind, ro, out, s);
        } else {
            let na = (kp >> 16) as usize;
            let roff = nd(tab, c, wg, v, 2usize) as usize;
            let chance = kind == CHANCE;
            let mut np = c.no;
            if travdec {
                np = c.nt;
            }
            let mut den = Array::<f32>::new(s.hpt);
            zero_row(&mut den, s);
            if !chance {
                denominators(regrets, c, roff, na, np, &mut den, s);
            }
            let mut acc = Array::<f32>::new(s.hpt);
            zero_row(&mut acc, s);
            let mut buf = Array::<f32>::new(s.amax * s.hpt);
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
                    strategy(regrets, c, roff, na, np, a, &den, &mut st, s);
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
                visit(tab, regrets, ssum, vrow, c, wg, lays, ch, &ro2, &rt2, &mut cv, comptime!(d + 1), s);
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
                            let x = regrets[roff + k * np + h];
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
                            let x = regrets[e];
                            let mut f = c.neg;
                            if x > 0.0 {
                                f = c.pos;
                            }
                            if comptime!(s.li) {
                                regrets[e] = max(x * f + (buf[k * s.hpt + q] - vv), 0.0f32);
                            } else {
                                let mut sk = inv;
                                if den[q] > 0.0 {
                                    sk = max(x, 0.0f32) / den[q];
                                }
                                regrets[e] = x * f + (buf[k * s.hpt + q] - vv);
                                ssum[e] = ssum[e] * c.gamma + sk * rt[q];
                            }
                        }
                    }
                    out[q] = vv;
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
        off_lk: tab[11] as usize,
        pos,
        neg,
        gamma,
        cached: false,
        lh: 0u32,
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
                denominators(regrets, &mut c, roff, na, np, &mut den, s);
                strategy(regrets, &mut c, roff, na, np, e, &den, &mut st, s);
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
        visit(tab, regrets, ssum, vrow, &mut c, &mut wg, &lays, s0, &ro, &rt, &mut val, 0usize, s);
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
fn workgroup_bytes(maxh: usize, tg: usize, nb: usize, parts: usize) -> usize {
    [nb * (4 * maxh + 53), tg, tg.div_ceil(32), 52 * parts, 3].iter().map(|&n| (4 * n).div_ceil(16) * 16).sum()
}

/// The one table of u32 words the kernel reads (the WGSL kernel's layout: a header with each table's offset, words 0
/// to 11, then the tables; word 10, each unit's showdown layout, is the native Metal kernel's `ulay`; word 11 the locks).
fn table(plan: &Plan) -> Vec<u32> {
    let mut tab: Vec<u32> = vec![0; 12];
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
    put(plan.lk.iter().map(|v| v.to_bits()).collect(), &mut tab);
    tab.push(0);
    tab
}

fn bytes_u32(x: &[u32]) -> Vec<u8> {
    x.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn bytes_f32(x: &[f32]) -> Vec<u8> {
    x.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn f32_of(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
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
    plan: Plan,
    shape: Shape,
    iteration: u32,
    /// `THETA_CUBECL_UNCHECKED=1`: CubeCL's unchecked launch (no bounds checks in the kernel; an A/B only).
    unchecked: bool,
}

/// The client of runtime `R`'s default device.
pub fn client<R: Runtime>() -> Client
where
    R::Device: Default,
{
    R::client(&Default::default())
}

/// A client of CubeCL's wgpu runtime on a device Theta requests itself, with no optional features and the adapter's
/// limits (the adapter named like `THETA_GPU_ADAPTER`, else the first discrete, then integrated GPU). CubeCL's own
/// device request asks for every feature the adapter lists, which Runpod's partly mounted NVIDIA driver refuses
/// ("Initialization of an object has failed") while Theta's minimal request works.
pub fn wgpu_client_minimal() -> Result<Client, String> {
    wgpu_client_minimal_backend().map(|(c, _)| c)
}

/// [`wgpu_client_minimal`] and the backend's name ("vulkan", "dx12", "metal", "gl").
fn wgpu_client_minimal_backend() -> Result<(Client, String), String> {
    use cubecl::wgpu::wgpu;
    let backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::all());
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    let all = block_on(instance.enumerate_adapters(wgpu::Backends::all()));
    let want = std::env::var("THETA_GPU_ADAPTER").ok().filter(|s| !s.is_empty()).map(|s| s.to_ascii_lowercase());
    let rank = |a: &wgpu::Adapter| match a.get_info().device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        _ => 2,
    };
    let adapter = match &want {
        Some(w) => all.into_iter().find(|a| a.get_info().name.to_ascii_lowercase().contains(w.as_str())),
        None => all.into_iter().min_by_key(rank),
    }
    .ok_or("CubeCL wgpu: no adapter")?;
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
                    let software = ["llvmpipe", "lavapipe", "warp", "swiftshader", "basic render"].iter().any(|s| lower.contains(s));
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
    /// Flatten `game` onto the client's device (what the wgpu kernel supports: chip EV or a utility table, no
    /// bunching, no locks, f32 storage with or without strategy sums).
    pub fn new(client: Client, game: &mut Game) -> Result<Self, String> {
        Self::with_options(client, game, None)
    }

    /// `new` with an explicit unit target.
    pub fn with_options(client: Client, game: &mut Game, units: Option<usize>) -> Result<Self, String> {
        Self::with_variant(client, game, units, Variant::default())
    }

    /// `with_options` with the kernel's variant chosen (tests, A/Bs); `Variant::default()` reads the environment.
    pub fn with_variant(client: Client, game: &mut Game, units: Option<usize>, variant: Variant) -> Result<Self, String> {
        let li = subtree_plan::prepare(game)?;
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
        let nb = if workgroup_bytes(maxh, tg, 2, parts) + 128 * per_node <= wg_limit && std::env::var("THETA_GPU_SUBTREE_NB").map_or(true, |v| v != "1") { 2 } else { 1 };
        let need = workgroup_bytes(maxh, tg, nb, parts);
        if need > wg_limit {
            return Err(format!("CubeCL: the kernel needs {need} bytes of workgroup memory for {maxh} hands, the device has {wg_limit}"));
        }
        // 16 bytes of slack per cached array (the allocator's alignment).
        let ncap = if cache { wg_limit.saturating_sub(need + 32) / 48 } else { 0 };
        let order = subtree_plan::preorder(game);
        let cap = if ncap > 0 { ncap } else { usize::MAX };
        let plan = Plan::build(game, &order, PlanOptions { units, cap, arena_offsets: false, li, rows8: false, fp8_arena_offsets: false })?;
        debug_assert_eq!(plan.maxh, maxh);
        let sweep = 4 * maxh + 53;
        let shape = Shape {
            tg,
            hpt,
            maxh,
            amax: plan.amax,
            dmax: plan.depth + 2,
            nb,
            sweep,
            parts,
            nct: 52 * parts,
            ng: tg.div_ceil(32),
            li,
            // Levels below a walk's start (a unit root, or the top tree's root), as the native kernel's DREL.
            levels: plan.drel,
            plane,
            nsg: tg / 32,
            ncb: 52usize.div_ceil((tg / 32).max(1)),
            ncap,
            wrows: nb * sweep / maxh.max(1),
            locks: !plan.lk.is_empty(),
            poison: variant.poison,
        };
        let tab = table(&plan);
        let (r, sums) = plan.gather_rows(&order);
        drop(order);
        let entries = plan.entries.max(1);
        let mut r = r;
        r.resize(entries, 0.0);
        let ssum_len = if li { 4 } else { entries };
        let mut sums = sums;
        sums.resize(ssum_len, 0.0);
        let vrow_len = (plan.slots as usize * maxh).max(4);
        let tab_h = client.create_from_slice(&bytes_u32(&tab));
        let regrets = client.create_from_slice(&bytes_f32(&r));
        let ssum = client.create_from_slice(&bytes_f32(&sums));
        let vrow = client.create_from_slice(&bytes_f32(&vec![0f32; vrow_len]));
        Ok(CubeclSolver { client, tab_len: tab.len(), tab: tab_h, regrets, ssum, ssum_len, vrow, vrow_len, plan, shape, iteration: game.iteration, unchecked: std::env::var("THETA_CUBECL_UNCHECKED").is_ok_and(|v| v == "1") })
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
        4 * (self.tab_len + self.plan.entries.max(1) + self.ssum_len + self.vrow_len)
    }

    /// `count` iterations: four launches each (both traversers, the units then the top tree), then waits for them.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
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
                    // sums' and value rows' lengths), never resized. The default launch is CubeCL's checked one
                    // (bounds checks in the kernel); `launch_unchecked` (THETA_CUBECL_UNCHECKED=1, an A/B only) relies
                    // on the tables' indices being in range, which the differential tests exercise.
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
        block_on(self.client.sync()).map_err(|e| format!("CubeCL: {e:?}"))
    }

    /// The regrets, sums and iteration count back into `game`.
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        let mut r = f32_of(&self.client.read_one(self.regrets.clone()).map_err(|e| format!("CubeCL: {e:?}"))?);
        r.truncate(self.plan.entries);
        let s = if self.plan.li {
            vec![]
        } else {
            let mut s = f32_of(&self.client.read_one(self.ssum.clone()).map_err(|e| format!("CubeCL: {e:?}"))?);
            s.truncate(self.plan.entries);
            s
        };
        self.plan.scatter_rows(game, &r, &s);
        game.iteration = self.iteration;
        Ok(())
    }

    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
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

    /// The CPU kernel's bars of the wgpu kernel's test (`gpu_wgpu::tests::compare`): exploitability and EVs within 0.2 %
    /// of the pot, every average strategy entry within 0.01 on rivers (`strict`), else the reach-weighted mean gap under
    /// 6e-3; and, with gpu-wgpu on, the hand-written WGSL kernel's bits on the same adapter where both compile the
    /// same way.
    fn compare<R: Runtime<Device: Default>>(make: &dyn Fn() -> Game, units: Option<usize>, strict: bool, what: &str) {
        let mut cpu = make();
        for _ in 0..60 {
            cpu.iterate();
        }
        let g = run::<R>(make, units, 60).unwrap();
        let (ec, eg) = (cpu.exploitability_fast().0, g.exploitability_fast().0);
        let (vc, vg) = (cpu.ev_fast(), g.ev_fast());
        let tol = 2e-3 * cpu.cfg.pot;
        let (mut x, mut y) = (vec![], vec![]);
        averages(&cpu.root, &mut x);
        averages(&g.root, &mut y);
        let worst = x.iter().zip(&y).map(|(p, q)| (p.0 - q.0).abs()).fold(0.0f32, f32::max);
        let w: f64 = x.iter().map(|p| p.1 as f64).sum();
        let mean = x.iter().zip(&y).map(|(p, q)| ((p.0 - q.0).abs() * p.1) as f64).sum::<f64>() / w;
        eprintln!("{what}: exploitability {ec:.6} vs {eg:.6}, OOP EV {:.6} vs {:.6}, strategy gap largest {worst:.2e} mean {mean:.2e}", vc[0], vg[0]);
        assert!((ec - eg).abs() < tol, "{what}: exploitability {ec} vs {eg}");
        assert!((vc[0] - vg[0]).abs() < tol && (vc[1] - vg[1]).abs() < tol, "{what}: {vc:?} vs {vg:?}");
        if strict {
            assert!(worst < 1e-2, "{what}: strategy gap {worst}");
        } else {
            assert!(mean < 6e-3, "{what}: mean strategy gap {mean}");
        }
        #[cfg(feature = "gpu-wgpu")]
        {
            let mut h = make();
            let mut s = crate::gpu_wgpu::WgpuSolver::with_options(&mut h, units).unwrap();
            s.iterate(30).unwrap();
            s.iterate(30).unwrap();
            s.finish(&mut h).unwrap();
            let (mut a, mut b) = (vec![], vec![]);
            bits(&g.root, &mut a);
            bits(&h.root, &mut b);
            let same = a.iter().zip(&b).filter(|(p, q)| p == q).count();
            let rel = a.iter().zip(&b).map(|(p, q)| (f32::from_bits(*p) - f32::from_bits(*q)).abs() / (1.0 + f32::from_bits(*q).abs())).fold(0.0f32, f32::max);
            eprintln!("{what}: bits vs the hand-written WGSL kernel: {same} of {} entries identical, largest relative difference {rel:.2e}", a.len());
            if std::env::var("THETA_CUBECL_BITS").is_ok_and(|v| v == "1") {
                assert_eq!(same, a.len(), "{what}: not bit-identical to the WGSL kernel");
            }
        }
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

    fn suite<R: Runtime<Device: Default>>() {
        if !gpu_or_skip::<R>() {
            return;
        }
        // THETA_GPU_TEST_SPOTS=small (CI's WARP: a deep tree's kernel compiles for many minutes): the smallest river only.
        if std::env::var("THETA_GPU_TEST_SPOTS").is_ok_and(|v| v == "small") {
            compare::<R>(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, false), Some(1), true, "small river units 1");
            return;
        }
        for (board, bets, cap) in [("Ks 7d 2c 5h 9s", vec![50.0], 2u32), ("Qh Jd 4c 4s 9h", vec![33.0, 75.0, 150.0], 3)] {
            let make = || game(board, &bets, cap, false);
            for units in [1, 4, 48] {
                compare::<R>(&make, Some(units), true, &format!("{board} units {units}"));
            }
        }
        compare::<R>(&|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true), None, true, "wide river");
        for units in [1, 6, 48] {
            compare::<R>(&|| game("Ks 7d 2c 5h", &[50.0], 2, false), Some(units), false, &format!("turn units {units}"));
        }
        // The race detector: every cut and every repeat gives the same bits.
        let mut first: Option<Vec<u32>> = None;
        for units in [1, 4, 48] {
            for _ in 0..2 {
                let g = run::<R>(&|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false), Some(units), 40).unwrap();
                let mut b = vec![];
                bits(&g.root, &mut b);
                match &first {
                    None => first = Some(b),
                    Some(f) => assert!(f == &b, "units {units} gave other bits"),
                }
            }
        }
        // low_memory (DCFR+ last iterate, no sums): regrets stay >= 0 and finite, the answers near the CPU's.
        use crate::kernel::{CfrVariant, KernelOptions};
        let make = || {
            let mut g = crate::tree::build_without_sums(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, false));
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        let mut cpu = make();
        for _ in 0..200 {
            cpu.iterate();
        }
        let g = run::<R>(&make, None, 200).unwrap();
        let (ec, eg) = (cpu.exploitability_per_player().iter().sum::<f64>(), g.exploitability_per_player().iter().sum::<f64>());
        eprintln!("low_memory river: exploitability {ec:.5} vs {eg:.5}");
        assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "low_memory: exploitability {ec} vs {eg}");
    }

    /// The caching (node records, coefficients, layouts) changes no bit, with and without the plane sweep, at the
    /// device's workgroup memory and at smaller devices' (mixed cached and uncached units, one set of sweep rows), and
    /// garbage in workgroup memory changes nothing either; WARP refuses the cache. On a Mac with the native kernel
    /// built, the plane sweep with the cache gives the native Metal kernel's bits (river, wide river, turn; f32 and
    /// low_memory).
    fn cache_bits<R: Runtime<Device: Default>>(native: bool) {
        if !gpu_or_skip::<R>() {
            return;
        }
        use crate::kernel::{CfrVariant, KernelOptions};
        let li = |g: Game| {
            let mut g = crate::tree::build_without_sums(|| g);
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        };
        let makes: Vec<(&str, Box<dyn Fn() -> Game>)> = vec![
            ("river", Box::new(|| game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false))),
            ("wide river", Box::new(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true))),
            ("turn", Box::new(|| game("Ks 7d 2c 5h", &[50.0], 2, false))),
            ("river li", Box::new(move || li(game("Qh Jd 4c 4s 9h", &[33.0, 75.0, 150.0], 3, false)))),
        ];
        let run = |make: &dyn Fn() -> Game, v: Variant| -> Option<(Shape, Vec<u32>, f64)> {
            let mut g = make();
            let mut s = CubeclSolver::with_variant(client::<R>(), &mut g, None, v).ok()?;
            let shape = s.shape();
            s.iterate(20).unwrap();
            s.finish(&mut g).unwrap();
            let mut b = vec![];
            bits(&g.root, &mut b);
            Some((shape, b, g.exploitability_per_player().iter().sum::<f64>()))
        };
        // How two runs differ: a few ulps (the compiler fused differently) or wrong values.
        let diff = |x: &[u32], y: &[u32]| {
            let n = x.iter().zip(y).filter(|(p, q)| p != q).count();
            let rel = x.iter().zip(y).map(|(p, q)| {
                let (p, q) = (f32::from_bits(*p) as f64, f32::from_bits(*q) as f64);
                (p - q).abs() / p.abs().max(q.abs()).max(1e-30)
            }).fold(0.0f64, f64::max);
            format!("{n} of {} words differ, relative {rel:.2e}", x.len())
        };
        let props = client::<R>().properties().hardware.clone();
        eprintln!("device: {} bytes of workgroup memory, {} threads per cube, planes {}-{}", props.max_shared_memory_size, props.max_units_per_cube, props.plane_size_min, props.plane_size_max);
        let warp = is_warp(&client::<R>());
        let mut bad: Vec<String> = vec![];
        for (what, make) in &makes {
            let mut out: Vec<Vec<u32>> = vec![];
            // The device's own limit, then smaller devices' shapes (fewer cached records, units that do not fit beside
            // units that do, one set of sweep rows).
            for limit in [None, Some(24576usize), Some(20480), Some(16384), Some(12288)] {
                for plane in [false, true] {
                    let Some((s0, b0, e0)) = run(&**make, Variant { plane: Some(plane), cache: Some(false), wg_limit: limit, ..Default::default() }) else { continue };
                    let Some((s1, b1, e1)) = run(&**make, Variant { plane: Some(plane), cache: Some(true), wg_limit: limit, ..Default::default() }) else { continue };
                    // WARP refuses the cache (`with_variant`): the "cached" run is the uncached kernel there.
                    assert!(s0.ncap == 0 && (s1.ncap > 0) != warp, "{what}");
                    eprintln!("{what} limit {limit:?} plane {plane}: nb {}/{} ncap {} wrows {}/{} exploitability {e0:.6}/{e1:.6}", s0.nb, s1.nb, s1.ncap, s0.wrows, s1.wrows);
                    if limit.is_none() {
                        // The kernel reads no workgroup memory it did not write first.
                        for (cache, b) in [(false, &b0), (true, &b1)] {
                            let p = run(&**make, Variant { plane: Some(plane), cache: Some(cache), wg_limit: None, poison: true }).unwrap().1;
                            if &p != b {
                                bad.push(format!("{what}: garbage in workgroup memory changed the bits (plane {plane}, cache {cache}): {}", diff(b, &p)));
                            }
                        }
                        out.push(b0.clone());
                        out.push(b1.clone());
                    } else if b0 != out[if plane { 2 } else { 0 }] {
                        bad.push(format!("{what}: {limit:?} bytes of workgroup memory changed the bits (plane {plane}): {}", diff(&out[if plane { 2 } else { 0 }], &b0)));
                    }
                    if b0 != b1 {
                        let again = run(&**make, Variant { plane: Some(plane), cache: Some(true), wg_limit: limit, ..Default::default() }).unwrap().1;
                        bad.push(format!("{what}: the cache changed the bits (limit {limit:?}, plane {plane}): {}; cached again: {}", diff(&b0, &b1), diff(&b1, &again)));
                    }
                }
            }
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            if native {
                let mut g = make();
                let mut m = crate::gpu_subtree::SubtreeSolver::with_options(&mut g, false, None).unwrap();
                m.iterate(20);
                m.finish(&mut g);
                let mut b = vec![];
                bits(&g.root, &mut b);
                let same = b.iter().zip(&out[3]).filter(|(p, q)| p == q).count();
                eprintln!("{what}: CubeCL plane+cache vs native Metal: {same} of {} identical", b.len());
                assert!(b == out[3], "{what}: not the native Metal kernel's bits");
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[cfg(feature = "gpu-cubecl-metal")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_metal_cache_keeps_the_bits() {
        cache_bits::<cubecl::metal::MetalRuntime>(true);
    }

    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_wgsl_cache_keeps_the_bits() {
        cache_bits::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>(false);
    }

    /// The CubeCL kernel on CubeCL's wgpu runtime with its WGSL compiler (every platform with a wgpu adapter).
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_wgsl_matches_the_cpu_kernel() {
        suite::<cubecl::wgpu::WgpuRuntime<cubecl::wgpu::WgslCompiler>>();
    }

    /// The same on the wgpu runtime's native compiler (MSL on Metal with gpu-cubecl-msl, SPIR-V on Vulkan with
    /// gpu-cubecl-spirv; else WGSL again).
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_auto_matches_the_cpu_kernel() {
        suite::<cubecl::wgpu::WgpuRuntime>();
    }

    /// The same on CubeCL's native Metal runtime.
    #[cfg(feature = "gpu-cubecl-metal")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_metal_matches_the_cpu_kernel() {
        suite::<cubecl::metal::MetalRuntime>();
    }

    /// The same on CubeCL's CUDA runtime.
    #[cfg(feature = "gpu-cubecl-cuda")]
    #[test]
    #[cfg_attr(miri, ignore = "GPU driver")]
    fn gpu_cubecl_cuda_matches_the_cpu_kernel() {
        suite::<cubecl::cuda::CudaRuntime>();
    }
}
