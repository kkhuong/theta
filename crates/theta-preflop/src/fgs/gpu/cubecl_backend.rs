//! FGS's threshold searches in CubeCL (feature `gpu-cubecl`): one `#[cube]` source for f64 (CUDA; Vulkan devices with
//! `shaderFloat64`) and for double-float (a pair of f32: devices without f64). `f64`: one component, the CPU's operations
//! in the CPU's order, so the same bits; double-float: two components.
//!
//! One round of [`super::super::ThresholdSolver::iterate`] for a whole batch is three launches over its elements (one search
//! of one hand, `search * hands + hand`): [`choose`] lists the searches whose inputs moved, [`search`] does them (neighbours
//! run the same search of different hands), [`settle`] averages the answers into the thresholds. [`values`] is the hands'
//! final values.
//!
//! CubeCL checks no index on CUDA and SPIR-V: a batch needs the proof of `bounds`, on what is uploaded and on the buffers made; guard
//! words behind what the kernels write are a second barrier.

#![allow(
    clippy::assign_op_pattern,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::too_many_arguments,
    unused_assignments
)]

use super::{bounds, Batch, Precision, LANES, TAB_CUM, TAB_TRIPLE};
use cubecl::prelude::*;
use theta_runtime::cubecl_device::{device, device_error, CubeBuf, DeviceInfo};
use theta_runtime::cubecl_memory;

/// A number: `hi` alone (f64), or the unevaluated sum `hi + lo` (double-float).
#[derive(CubeType, Clone, Copy)]
#[expand(derive(Clone, Copy))]
struct V<F: Float> {
    hi: F,
    lo: F,
}

/// The rounded product, never contracted into a following sum (CubeCL lets CUDA's compiler contract `*`).
#[cube]
fn mul1<F: Float>(a: F, b: F) -> F {
    fma(a, b, F::new(0.0f32))
}

/// In mode 2, `x` through an integer the compiler cannot see through (`z` is 0, known only at run time). WGSL has no way to
/// ask for exact arithmetic, and drivers turn `(a + b) - a` into `b`, which would lose every low part.
#[cube]
fn fixed<F: Float>(x: F, z: u32, #[comptime] mode: u32) -> F {
    if mode == 2 {
        F::cast_from(f32::reinterpret(u32::reinterpret(f32::cast_from(x)) ^ z))
    } else {
        x
    }
}

/// `a + b` for |a| >= |b|, exactly.
#[cube]
fn quick<F: Float>(a: F, b: F, z: u32, #[comptime] mode: u32) -> V<F> {
    let s = fixed::<F>(a + b, z, mode);
    V::<F> {
        hi: s,
        lo: b - fixed::<F>(s - a, z, mode),
    }
}

#[cube]
fn add<F: Float>(a: V<F>, b: V<F>, z: u32, #[comptime] mode: u32) -> V<F> {
    if mode > 0 {
        let s = fixed::<F>(a.hi + b.hi, z, mode);
        let bb = fixed::<F>(s - a.hi, z, mode);
        let ea = fixed::<F>(a.hi - fixed::<F>(s - bb, z, mode), z, mode);
        let e = fixed::<F>(ea + fixed::<F>(b.hi - bb, z, mode), z, mode);
        quick::<F>(s, e + fixed::<F>(a.lo + b.lo, z, mode), z, mode)
    } else {
        V::<F> {
            hi: a.hi + b.hi,
            lo: F::new(0.0f32),
        }
    }
}

/// Veltkamp's split: the high 12 bits of `a`.
#[cube]
fn high<F: Float>(a: F, z: u32, #[comptime] mode: u32) -> F {
    let c = fixed::<F>(a * F::new(4097.0f32), z, mode);
    fixed::<F>(c - fixed::<F>(c - a, z, mode), z, mode)
}

/// The product; its error by a fused multiply-add (mode 1) or, where `fma` may not be fused, by Dekker's product (mode 2).
#[cube]
fn mul<F: Float>(a: V<F>, b: V<F>, z: u32, #[comptime] mode: u32) -> V<F> {
    if mode == 0 {
        V::<F> {
            hi: mul1::<F>(a.hi, b.hi),
            lo: F::new(0.0f32),
        }
    } else if mode == 1 {
        let p = mul1::<F>(a.hi, b.hi);
        let e = fma(a.hi, b.hi, -p) + (mul1::<F>(a.hi, b.lo) + mul1::<F>(a.lo, b.hi));
        quick::<F>(p, e, z, mode)
    } else {
        let p = fixed::<F>(a.hi * b.hi, z, mode);
        let ah = high::<F>(a.hi, z, mode);
        let al = fixed::<F>(a.hi - ah, z, mode);
        let bh = high::<F>(b.hi, z, mode);
        let bl = fixed::<F>(b.hi - bh, z, mode);
        let e0 = fixed::<F>(fixed::<F>(ah * bh, z, mode) - p, z, mode);
        let e1 = fixed::<F>(e0 + fixed::<F>(ah * bl, z, mode), z, mode);
        let e2 = fixed::<F>(e1 + fixed::<F>(al * bh, z, mode), z, mode);
        let e3 = fixed::<F>(e2 + fixed::<F>(al * bl, z, mode), z, mode);
        quick::<F>(
            p,
            e3 + fixed::<F>(a.hi * b.lo + a.lo * b.hi, z, mode),
            z,
            mode,
        )
    }
}

/// `a / b` (double-float: two corrections of the f32 quotient).
#[cube]
fn div<F: Float>(a: V<F>, b: V<F>, z: u32, #[comptime] mode: u32) -> V<F> {
    if mode > 0 {
        let q1 = a.hi / b.hi;
        let t = mul::<F>(
            b,
            V::<F> {
                hi: -q1,
                lo: F::new(0.0f32),
            },
            z,
            mode,
        );
        let r = add::<F>(a, t, z, mode);
        let q2 = r.hi / b.hi;
        let t2 = mul::<F>(
            b,
            V::<F> {
                hi: -q2,
                lo: F::new(0.0f32),
            },
            z,
            mode,
        );
        let r2 = add::<F>(r, t2, z, mode);
        let q3 = r2.hi / b.hi;
        let q = quick::<F>(q1, q2, z, mode);
        add::<F>(
            q,
            V::<F> {
                hi: q3,
                lo: F::new(0.0f32),
            },
            z,
            mode,
        )
    } else {
        V::<F> {
            hi: a.hi / b.hi,
            lo: F::new(0.0f32),
        }
    }
}

/// `x * q + rest * (1 - q)`.
#[cube]
fn mix<F: Float>(x: V<F>, q: V<F>, rest: V<F>, z: u32, #[comptime] mode: u32) -> V<F> {
    let one = V::<F> {
        hi: F::new(1.0f32),
        lo: F::new(0.0f32),
    };
    let not = add::<F>(
        one,
        V::<F> {
            hi: -q.hi,
            lo: -q.lo,
        },
        z,
        mode,
    );
    add::<F>(
        mul::<F>(x, q, z, mode),
        mul::<F>(rest, not, z, mode),
        z,
        mode,
    )
}

/// Number `i` of a buffer.
#[cube]
fn load<F: Float>(x: &[F], i: u32, #[comptime] mode: u32) -> V<F> {
    if mode > 0 {
        V::<F> {
            hi: x[(i * 2u32) as usize],
            lo: x[(i * 2u32 + 1u32) as usize],
        }
    } else {
        V::<F> {
            hi: x[i as usize],
            lo: F::new(0.0f32),
        }
    }
}

/// `a > b`.
#[cube]
fn greater<F: Float>(a: V<F>, b: V<F>, #[comptime] mode: u32) -> bool {
    if mode > 0 {
        a.hi > b.hi || (a.hi == b.hi && a.lo > b.lo)
    } else {
        a.hi > b.hi
    }
}

/// End equity number `o` of the hand (hands side by side in groups of [`LANES`]).
#[cube]
fn end<F: Float>(eq: &[F], hand: u32, size: u32, o: u32, #[comptime] mode: u32) -> V<F> {
    load::<F>(eq, (hand / LANES * size + o) * LANES + hand % LANES, mode)
}

/// First entry of the row of thresholds `(a, b)` in the pair table.
#[cube]
fn pair_row(a: u32, b: u32) -> u32 {
    let hi = max(a, b);
    let lo = min(a, b);
    4u32 * (hi * (hi + 1u32) / 2u32 + lo)
}

/// Where the hand's numbers are: its place in the batch and the sizes every hand of it shares.
#[derive(CubeType, Clone, Copy)]
#[expand(derive(Clone, Copy))]
struct At {
    hand: u32,
    hands: u32,
    n: u32,
    /// Calls (pairs of seats).
    pairs: u32,
    /// End equities of a hand.
    size: u32,
}

/// `after_call(player, i, i + jj + 1, skip)` at the thresholds `push`, `call`.
#[cube]
fn after_call<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    at: At,
    player: u32,
    i: u32,
    jj: u32,
    skip: u32,
    push: u32,
    call: u32,
    z: u32,
    #[comptime] mode: u32,
) -> V<F> {
    let n = at.n;
    let j = i + jj + 1u32;
    let row = pair_row(push, call);
    let pair = ix[(i * n + jj) as usize] - n;
    let e2 = (n + 3u32 * pair) * n + player * 3u32;
    // Tie, first wins, second wins; the last two change places when the first range is the narrower one.
    let mut k1 = 1u32;
    let mut k2 = 2u32;
    if push < call {
        k1 = 2u32;
        k2 = 1u32;
    }
    let s0 = mul::<F>(
        load::<F>(tab, row, mode),
        end::<F>(eq, at.hand, at.size, e2, mode),
        z,
        mode,
    );
    let s1 = add::<F>(
        s0,
        mul::<F>(
            load::<F>(tab, row + k1, mode),
            end::<F>(eq, at.hand, at.size, e2 + 1u32, mode),
            z,
            mode,
        ),
        z,
        mode,
    );
    let s2 = add::<F>(
        s1,
        mul::<F>(
            load::<F>(tab, row + k2, mode),
            end::<F>(eq, at.hand, at.size, e2 + 2u32, mode),
            z,
            mode,
        ),
        z,
        mode,
    );
    let both = load::<F>(tab, row + 3u32, mode);
    let start = div::<F>(s2, both, z, mode);
    let mut hi = start.hi;
    let mut lo = start.lo;
    let first = j + skip + 1u32;
    let mut k = n;
    while k > first {
        k -= 1u32;
        let over = ix[(n * n + i * n + jj) as usize] + (k - j - 1u32);
        let v = three_way::<F>(
            ix,
            tab,
            eq,
            at,
            player,
            over,
            push,
            call,
            thr[(over * at.hands + at.hand) as usize] & 255u32,
            both,
            V::<F> { hi, lo },
            z,
            mode,
        );
        hi = v.hi;
        lo = v.lo;
    }
    V::<F> { hi, lo }
}

/// The value once overcaller number `slot` decides with threshold `c`: the three-way showdown with its frequency,
/// else `rest`.
#[cube]
fn three_way<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    at: At,
    player: u32,
    slot: u32,
    a: u32,
    b: u32,
    c: u32,
    both: V<F>,
    rest: V<F>,
    z: u32,
    #[comptime] mode: u32,
) -> V<F> {
    let n = at.n;
    // `preflop3::sorted_id`.
    let x = max(max(a, b), c);
    let w = min(min(a, b), c);
    let y = a + b + c - x - w;
    let mut perm = 0u32;
    if a >= b {
        if b >= c {
            perm = 0u32;
        } else if a >= c {
            perm = 1u32;
        } else {
            perm = 4u32;
        }
    } else if b < c {
        perm = 5u32;
    } else if a < c {
        perm = 3u32;
    } else {
        perm = 2u32;
    }
    let row = TAB_TRIPLE + 14u32 * (x * (x + 1u32) * (x + 2u32) / 6u32 + y * (y + 1u32) / 2u32 + w);
    let total = load::<F>(tab, row + 13u32, mode);
    let q = div::<F>(total, both, z, mode);
    let mut hi = rest.hi;
    let mut lo = rest.lo;
    if q.hi > F::new(0.0f32) {
        let e = (n + 3u32 * at.pairs + 13u32 * (slot - n - at.pairs)) * n + player * 13u32;
        let map = 2u32 * n * n + perm * 13u32;
        let mut sh = F::new(0.0f32);
        let mut sl = F::new(0.0f32);
        for m in 0..13u32 {
            let t = mul::<F>(
                load::<F>(tab, row + ix[(map + m) as usize], mode),
                end::<F>(eq, at.hand, at.size, e + m, mode),
                z,
                mode,
            );
            let s = add::<F>(V::<F> { hi: sh, lo: sl }, t, z, mode);
            sh = s.hi;
            sl = s.lo;
        }
        let v = mix::<F>(
            div::<F>(V::<F> { hi: sh, lo: sl }, total, z, mode),
            q,
            rest,
            z,
            mode,
        );
        hi = v.hi;
        lo = v.lo;
    }
    V::<F> { hi, lo }
}

/// `after_push(player, i, skip)` at the push threshold `push`.
#[cube]
fn after_push<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    at: At,
    player: u32,
    i: u32,
    skip: u32,
    push: u32,
    z: u32,
    #[comptime] mode: u32,
) -> V<F> {
    let n = at.n;
    let start = end::<F>(eq, at.hand, at.size, i * n + player, mode);
    let mut hi = start.hi;
    let mut lo = start.lo;
    let pushed = load::<F>(tab, TAB_CUM + push, mode);
    let mut jj = n - i - 1u32;
    while jj > skip {
        // Never past `n`, which no thread at work reaches: Mesa's software Vulkan with SPIR-V also reads `ix` in the turn after the
        // last one, when no thread is left in the loop, and crashed at index -1 (results/preflop_kernel_bounds_2026-12-24).
        jj = min(jj - 1u32, n);
        let call = thr[(ix[(i * n + jj) as usize] * at.hands + at.hand) as usize] & 255u32;
        let q = div::<F>(
            load::<F>(tab, pair_row(push, call) + 3u32, mode),
            pushed,
            z,
            mode,
        );
        if q.hi > F::new(0.0f32) {
            let x = after_call::<F>(
                ix, tab, eq, thr, at, player, i, jj, 0u32, push, call, z, mode,
            );
            let v = mix::<F>(x, q, V::<F> { hi, lo }, z, mode);
            hi = v.hi;
            lo = v.lo;
        }
    }
    V::<F> { hi, lo }
}

/// `value(player, seat)`: everyone up to `seat` has folded.
#[cube]
fn value<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    at: At,
    player: u32,
    seat: u32,
    z: u32,
    #[comptime] mode: u32,
) -> V<F> {
    let n = at.n;
    let start = end::<F>(eq, at.hand, at.size, (n - 1u32) * n + player, mode);
    let mut hi = start.hi;
    let mut lo = start.lo;
    let mut s = n - 1u32;
    while s > seat {
        // As in `after_push`.
        s = min(s - 1u32, n);
        let push = thr[(s * at.hands + at.hand) as usize] & 255u32;
        let x = after_push::<F>(ix, tab, eq, thr, at, player, s, 0u32, push, z, mode);
        let v = mix::<F>(
            x,
            load::<F>(tab, TAB_CUM + push, mode),
            V::<F> { hi, lo },
            z,
            mode,
        );
        hi = v.hi;
        lo = v.lo;
    }
    V::<F> { hi, lo }
}

/// The searching player's value with its threshold at `t` (`folded`: its value when it folds).
#[cube]
fn candidate<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    at: At,
    kind: u32,
    i: u32,
    jj: u32,
    kk: u32,
    t: u32,
    folded: V<F>,
    z: u32,
    #[comptime] mode: u32,
) -> V<F> {
    let n = at.n;
    let mut hi = folded.hi;
    let mut lo = folded.lo;
    if kind == 0u32 {
        let x = after_push::<F>(ix, tab, eq, thr, at, i, i, 0u32, t, z, mode);
        let v = mix::<F>(x, load::<F>(tab, TAB_CUM + t, mode), folded, z, mode);
        hi = v.hi;
        lo = v.lo;
    } else {
        let push = thr[(i * at.hands + at.hand) as usize] & 255u32;
        if kind == 1u32 {
            let q = div::<F>(
                load::<F>(tab, pair_row(push, t) + 3u32, mode),
                load::<F>(tab, TAB_CUM + push, mode),
                z,
                mode,
            );
            if q.hi > F::new(0.0f32) {
                let x = after_call::<F>(
                    ix,
                    tab,
                    eq,
                    thr,
                    at,
                    i + jj + 1u32,
                    i,
                    jj,
                    0u32,
                    push,
                    t,
                    z,
                    mode,
                );
                let v = mix::<F>(x, q, folded, z, mode);
                hi = v.hi;
                lo = v.lo;
            }
        } else {
            let call = thr[(ix[(i * n + jj) as usize] * at.hands + at.hand) as usize] & 255u32;
            let both = load::<F>(tab, pair_row(push, call) + 3u32, mode);
            let slot = ix[(n * n + i * n + jj) as usize] + kk;
            let v = three_way::<F>(
                ix,
                tab,
                eq,
                at,
                i + jj + kk + 2u32,
                slot,
                push,
                call,
                t,
                both,
                folded,
                z,
                mode,
            );
            hi = v.hi;
            lo = v.lo;
        }
    }
    V::<F> { hi, lo }
}

/// Whether a threshold the search `(kind, i, jj, kk)` reads moved in the last round: for a push those of every row from
/// `i` on, for a call the push and what follows from it on, for an overcall the push, the call and the overcalls from it on.
#[cube]
fn moved(ix: &[u32], thr: &[u32], at: At, kind: u32, i: u32, jj: u32, kk: u32) -> bool {
    let n = at.n;
    let mut any = thr[(i * at.hands + at.hand) as usize];
    if kind == 2u32 {
        any = any | thr[(ix[(i * n + jj) as usize] * at.hands + at.hand) as usize];
        let first = ix[(n * n + i * n + jj) as usize];
        for k in kk..(n - i - jj - 2u32) {
            any = any | thr[((first + k) * at.hands + at.hand) as usize];
        }
    } else {
        let mut last = i + 1u32;
        if kind == 0u32 {
            last = n - 1u32;
        }
        for r in i..last {
            any = any | thr[(r * at.hands + at.hand) as usize];
            let mut c = 0u32;
            if kind == 1u32 {
                c = jj;
            }
            while c < n - r - 1u32 && (any & 512u32) == 0u32 {
                any = any | thr[(ix[(r * n + c) as usize] * at.hands + at.hand) as usize];
                let first = ix[(n * n + r * n + c) as usize];
                for k in 0..(n - r - c - 2u32) {
                    any = any | thr[((first + k) * at.hands + at.hand) as usize];
                }
                c += 1u32;
            }
        }
    }
    (any & 512u32) != 0u32
}

/// First pass of a round: the last round's answers go into the running averages and the thresholds.
#[cube(launch)]
fn settle(
    thr: &mut [u32],
    avg: &mut [f32],
    answer: &[u32],
    elements: u32,
    step: f32,
    keep: f32,
    z: u32,
) {
    let pos = ABSOLUTE_POS;
    if (pos as u32) < elements {
        let was = thr[pos];
        // Each product rounded on its own, in every mode: a driver that fuses one into the sum moves the average by a last
        // bit, and an average at a half then rounds to another threshold (NVIDIA's Vulkan driver, 2026-12-24).
        let new = fixed::<f32>(fma(f32::cast_from(answer[pos]), step, 0.0f32), z, 2u32);
        let old = fixed::<f32>(fma(avg[pos], keep, 0.0f32), z, 2u32);
        let a = fixed::<f32>(new + old, z, 2u32);
        avg[pos] = a;
        let floor = f32::floor(a);
        let mut next = u32::cast_from(floor);
        if a - floor >= 0.5f32 {
            next += 1u32;
        }
        // The next round indexes the tables with it (`bounds`): inside, whatever the device's f32 made of the average.
        next = min(next, 168u32);
        let mut word = next | (was & 256u32);
        if next != (was & 255u32) {
            word = word | 512u32;
        }
        thr[pos] = word;
    }
}

/// Second pass: the hands each search has to be done for, `list[search * hands ..]`, counted in `count[first + search]`. A
/// search whose window and thresholds are the last round's gives the last round's answer, so it is left out.
#[cube(launch)]
fn choose(
    ix: &[u32],
    thr: &[u32],
    list: &mut [u32],
    count: &mut [Atomic<u32>],
    n: u32,
    hands: u32,
    searches: u32,
    windows: u32,
    first: u32,
) {
    let pos = ABSOLUTE_POS as u32;
    if pos < hands * searches && (thr[pos as usize] & 256u32) == 0u32 {
        let s = pos / hands;
        let at = At {
            hand: pos % hands,
            hands,
            n,
            pairs: 0u32,
            size: 0u32,
        };
        let def = ix[(2u32 * n * n + 78u32 + s) as usize];
        let kind = def & 3u32;
        let mut need = ((windows >> (24u32 + kind)) & 1u32) == 0u32;
        if !need {
            need = moved(
                ix,
                thr,
                at,
                kind,
                (def >> 2u32) & 15u32,
                (def >> 6u32) & 15u32,
                (def >> 10u32) & 15u32,
            );
        }
        if need {
            let k = count[(first + s) as usize].fetch_add(1u32);
            list[(s * hands + k) as usize] = at.hand;
        }
    }
}

/// Third pass: the searches listed. Neighbours run the same search of different hands.
#[cube(launch)]
fn search<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    list: &[u32],
    count: &[u32],
    answer: &mut [u32],
    n: u32,
    pairs: u32,
    size: u32,
    hands: u32,
    searches: u32,
    windows: u32,
    first: u32,
    z: u32,
    #[comptime] mode: u32,
) {
    let pos = ABSOLUTE_POS as u32;
    let s = pos / hands;
    if s < searches && pos % hands < count[(first + s) as usize] {
        let at = At {
            hand: list[pos as usize],
            hands,
            n,
            pairs,
            size,
        };
        let element = (s * hands + at.hand) as usize;
        let original = thr[element] & 255u32;
        let mut best = original;
        let def = ix[(2u32 * n * n + 78u32 + s) as usize];
        let kind = def & 3u32;
        let i = (def >> 2u32) & 15u32;
        let jj = (def >> 6u32) & 15u32;
        let kk = (def >> 10u32) & 15u32;
        let window = (windows >> (8u32 * kind)) & 255u32;
        let follow = kind < 2u32;
        let mut fh = F::new(0.0f32);
        let mut fl = F::new(0.0f32);
        if kind == 0u32 {
            let f = value::<F>(ix, tab, eq, thr, at, i, i + 1u32, z, mode);
            fh = f.hi;
            fl = f.lo;
        } else {
            let push = thr[(i * hands + at.hand) as usize] & 255u32;
            if kind == 1u32 {
                let f = after_push::<F>(
                    ix,
                    tab,
                    eq,
                    thr,
                    at,
                    i + jj + 1u32,
                    i,
                    jj + 1u32,
                    push,
                    z,
                    mode,
                );
                fh = f.hi;
                fl = f.lo;
            } else {
                let call = thr[(ix[(i * n + jj) as usize] * hands + at.hand) as usize] & 255u32;
                let f = after_call::<F>(
                    ix,
                    tab,
                    eq,
                    thr,
                    at,
                    i + jj + kk + 2u32,
                    i,
                    jj,
                    kk + 1u32,
                    push,
                    call,
                    z,
                    mode,
                );
                fh = f.hi;
                fl = f.lo;
            }
        }
        // The CPU starts from Float.MIN_VALUE, the least positive f32: 0 here (no value lies between).
        let mut bh = F::new(0.0f32);
        let mut bl = F::new(0.0f32);
        // Down from the current threshold, then up; the window follows the best one found (`follow`).
        let mut t = original;
        let mut down = true;
        let mut going = true;
        while going {
            let v = candidate::<F>(
                ix,
                tab,
                eq,
                thr,
                at,
                kind,
                i,
                jj,
                kk,
                t,
                V::<F> { hi: fh, lo: fl },
                z,
                mode,
            );
            if greater::<F>(v, V::<F> { hi: bh, lo: bl }, mode) {
                bh = v.hi;
                bl = v.lo;
                best = t;
            }
            let mut anchor = original;
            if follow {
                anchor = best;
            }
            if down {
                if t == 0u32 || t + window <= anchor {
                    down = false;
                    t = original + 1u32;
                } else {
                    t -= 1u32;
                }
            } else {
                t += 1u32;
            }
            if !down && (t >= anchor + window || t >= 169u32) {
                going = false;
            }
        }
        if kind == 0u32 && best == 0u32 {
            best = 1u32;
        }
        answer[element] = best;
    }
}

/// The value of every player of every hand before anyone acted: `out[hand * n + player]`.
#[cube(launch)]
fn values<F: Float>(
    ix: &[u32],
    tab: &[F],
    eq: &[F],
    thr: &[u32],
    out: &mut [F],
    n: u32,
    pairs: u32,
    size: u32,
    hands: u32,
    z: u32,
    #[comptime] mode: u32,
) {
    let pos = ABSOLUTE_POS as u32;
    if pos < hands * n {
        let at = At {
            hand: pos % hands,
            hands,
            n,
            pairs,
            size,
        };
        let player = pos / hands;
        let v = value::<F>(ix, tab, eq, thr, at, player, 0u32, z, mode);
        let o = at.hand * n + player;
        if mode > 0 {
            out[(o * 2u32) as usize] = v.hi;
            out[(o * 2u32 + 1u32) as usize] = v.lo;
        } else {
            out[o as usize] = v.hi;
        }
    }
}

/// Runs a closure, a panic of the runtime (a launch or compile failure: CubeCL's `launch` returns nothing) as an error.
fn no_panic<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let msg = p
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default();
        Err(format!(
            "CubeCL: the runtime panicked ({})",
            msg.lines().next().unwrap_or("no message")
        ))
    })
}

/// The CubeCL device with one mode's tables on it.
pub struct CubeclBackend {
    client: Client,
    info: DeviceInfo,
    precision: Precision,
    /// On the stream every batch uses, whichever thread it comes from: each has a new one, and a stream's free pages serve only itself.
    home: CubeBuf,
    tab: Option<(crate::betting::Compat, CubeBuf)>,
    started: std::collections::VecDeque<Started>,
}

/// A batch on the device.
struct Started {
    /// Its values will be here, this many numbers.
    out: CubeBuf,
    numbers: usize,
    /// The other buffers its kernels write, for their guard words.
    written: [(&'static str, CubeBuf); 5],
}

/// Why the device cannot run a precision (None: it can).
pub(super) fn refusal(info: &DeviceInfo, precision: Precision) -> Option<String> {
    (precision == Precision::F64 && !info.f64).then(|| "the device has no f64".to_string())
}

impl CubeclBackend {
    pub fn new(precision: Precision) -> Result<Self, String> {
        let (client, info) = device()?;
        if let Some(why) = refusal(&info, precision) {
            return Err(why);
        }
        Ok(CubeclBackend {
            home: CubeBuf::empty(&client, 1),
            client,
            info,
            precision,
            tab: None,
            started: Default::default(),
        })
    }

    /// Whether the device's f64 operations round as IEEE says, divisions included: the CPU's bits. CUDA does; Vulkan allows a
    /// division 2.5 units in the last place (Mesa's software driver divides exactly).
    pub fn ieee(&self) -> bool {
        self.info.runtime == "cuda" || self.info.software
    }

    /// The device and the number format.
    pub fn label(&self) -> String {
        format!("{} ({:?})", self.info.text(), self.precision)
    }

    /// f64 where the device has it, else double-float (`THETA_FGS_PRECISION=f64|df` for measurements).
    pub fn best() -> Result<Self, String> {
        match theta_runtime::environment::FGS_PRECISION.get() {
            Some(theta_runtime::environment::FgsPrecision::F64) => Self::new(Precision::F64),
            Some(theta_runtime::environment::FgsPrecision::Df) => Self::new(Precision::DoubleFloat),
            None => Self::new(Precision::F64).or_else(|_| Self::new(Precision::DoubleFloat)),
        }
    }

    fn numbers(&self, n: usize, f: impl Fn(usize) -> f64 + Sync) -> CubeBuf {
        let p = self.precision;
        CubeBuf::from_words(&self.client, n * 2, |i| super::words(f(i / 2), p)[i % 2])
    }
}

impl super::Backend for CubeclBackend {
    fn name(&self) -> String {
        self.label()
    }

    fn start(
        &mut self,
        tables: &super::Tables,
        batch: &Batch,
        rounds: &[super::Round],
    ) -> Result<(), String> {
        let started = self.home.clone().on_its_stream(|| no_panic(|| {
            if self.tab.as_ref().is_none_or(|t| t.0 != tables.compat) {
                self.tab = Some((
                    tables.compat,
                    self.numbers(super::TABLE_LEN, |i| super::table_number(tables, i)),
                ));
            }
            match self.precision {
                Precision::F64 => self.launch::<f64>(tables, batch, rounds),
                Precision::DoubleFloat => self.launch::<f32>(tables, batch, rounds),
            }
        }))?;
        self.started.push_back(started);
        Ok(())
    }

    fn finish(&mut self) -> Result<Vec<f64>, String> {
        let s = self.started.pop_front().ok_or("no FGS batch was started")?;
        let words = self.home.on_its_stream(|| no_panic(|| {
            let mut buffers = vec![("out", &s.out, s.numbers * 2)];
            buffers.extend(s.written.iter().map(|(what, b)| (*what, b, 0)));
            CubeBuf::read_guarded(&self.client, &buffers)
        }))?
        .swap_remove(0);
        Ok(words
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&w| super::unwords(w, self.precision))
            .collect())
    }

    fn clear(&mut self) {
        self.started.clear();
        // A kernel that wrote past its buffer may have changed the tables: they are uploaded again.
        self.tab = None;
    }

    fn give_back(&mut self, all: bool) {
        cubecl_memory::give_back(&self.client, if all { 0 } else { cubecl_memory::keeps(&self.client) });
    }

    /// WebGPU's default is 128 MB, half of [`super::BATCH_BYTES`].
    fn largest(&self) -> usize {
        usize::try_from(self.client.properties().memory.max_page_size).unwrap_or(usize::MAX)
    }
}

impl CubeclBackend {
    /// Uploads the batch and queues its rounds.
    fn launch<F: Float + CubeElement>(
        &self,
        tables: &super::Tables,
        batch: &Batch,
        rounds: &[super::Round],
    ) -> Result<Started, String> {
        let admitted = bounds::admit(tables, batch, rounds)?;
        let need = admitted.need;
        let c = &self.client;
        let mode = self.mode();
        // Buffers of f64 count in eight-byte elements.
        let num = |b: &CubeBuf| if mode > 0 { b.arg() } else { b.arg_wide() };
        let (shape, hands) = (batch.shape, batch.hands());
        let tab = &self.tab.as_ref().expect("uploaded").1;
        let ix = CubeBuf::from_words(c, shape.ix.len(), |i| shape.ix[i]);
        let group = shape.size * LANES as usize;
        let eq = self.numbers(batch.groups.len() * group, |i| {
            batch.groups[i / group].eq[i % group]
        });
        let elements = need.thr;
        let thr = CubeBuf::guarded(c, elements, |i| batch.threshold(i / hands, i % hands));
        let avg = CubeBuf::guarded(c, elements, |i| {
            ((batch.threshold(i / hands, i % hands) & 255) as f32).to_bits()
        });
        // A forced threshold is its own answer in every round.
        let answer = CubeBuf::guarded(c, elements, |i| batch.threshold(i / hands, i % hands) & 255);
        let list = CubeBuf::empty_guarded(c, elements);
        let counts = CubeBuf::guarded(c, need.count, |_| 0);
        let out = CubeBuf::guarded(c, need.out, |_| f32::NAN.to_bits());
        let go = admitted.fits(&bounds::Buffers {
            ix: ix.len(),
            tab: tab.len(),
            eq: eq.len(),
            thr: thr.len(),
            avg: avg.len(),
            answer: answer.len(),
            list: list.len(),
            count: counts.len(),
            out: out.len(),
        })?;
        let grid = |elements: usize| {
            let groups = elements.div_ceil(64) as u32;
            let y = groups.div_ceil(65_535);
            CubeCount::Static(groups.div_ceil(y), y, 1)
        };
        let bounds::Fits {
            n,
            pairs,
            size,
            searches,
            hands: lanes,
            ..
        } = go;
        let cube = CubeDim::new_1d(64);
        for (k, r) in rounds.iter().enumerate() {
            let first = (k * shape.searches) as u32;
            choose::launch(
                c,
                grid(elements),
                cube,
                ix.arg(),
                thr.arg(),
                list.arg(),
                counts.arg(),
                n,
                lanes,
                searches,
                r.windows,
                first,
            );
            search::launch::<F>(
                c,
                grid(elements),
                cube,
                ix.arg(),
                num(tab),
                num(&eq),
                thr.arg(),
                list.arg(),
                counts.arg(),
                answer.arg(),
                n,
                pairs,
                size,
                lanes,
                searches,
                r.windows,
                first,
                0u32,
                mode,
            );
            settle::launch(
                c,
                grid(elements),
                cube,
                thr.arg(),
                avg.arg(),
                answer.arg(),
                elements as u32,
                r.step,
                r.keep,
                0u32,
            );
        }
        values::launch::<F>(
            c,
            grid(hands * shape.n),
            CubeDim::new_1d(64),
            ix.arg(),
            num(tab),
            num(&eq),
            thr.arg(),
            num(&out),
            n,
            pairs,
            size,
            lanes,
            0u32,
            mode,
        );
        // Off to the device now, not when the results are read.
        c.flush().map_err(|e| device_error(&e))?;
        Ok(Started {
            out,
            numbers: hands * shape.n,
            written: [
                ("thr", thr),
                ("avg", avg),
                ("answer", answer),
                ("list", list),
                ("count", counts),
            ],
        })
    }
}

/// E20b's microbenchmark: ICM equities of many states of `n` stacks (`theta_payout::equity::icm`'s subset recursion, one
/// state per thread), `x[state * n + player]` in, the same layout out.
#[cube(launch)]
fn icm_probe<F: Float>(
    x: &[F],
    pay: &[F],
    out: &mut [F],
    states: u32,
    z: u32,
    #[comptime] n: usize,
    #[comptime] sets: usize,
    #[comptime] mode: u32,
) {
    let pos = ABSOLUTE_POS as u32;
    if pos < states {
        let np = n as u32;
        let mut rh = Array::<F>::new(sets);
        let mut rl = Array::<F>::new(sets);
        let mut th = Array::<F>::new(sets);
        let mut tl = Array::<F>::new(sets);
        let mut eh = Array::<F>::new(n);
        let mut el = Array::<F>::new(n);
        rh[0] = F::new(0.0f32);
        rl[0] = F::new(0.0f32);
        for i in 0..n {
            eh[i] = F::new(0.0f32);
            el[i] = F::new(0.0f32);
            let s = load::<F>(x, pos * np + i as u32, mode);
            let half = 1usize << i;
            for m in 0..half {
                let r = add::<F>(
                    V::<F> {
                        hi: rh[m],
                        lo: rl[m],
                    },
                    s,
                    z,
                    mode,
                );
                rh[half + m] = r.hi;
                rl[half + m] = r.lo;
            }
        }
        th[0] = F::new(1.0f32);
        tl[0] = F::new(0.0f32);
        for m in 1..sets {
            let mask = m as u32;
            let place = u32::count_ones(mask);
            let rest = V::<F> {
                hi: rh[sets - 1 - m],
                lo: rl[sets - 1 - m],
            };
            let prize = load::<F>(pay, place - 1u32, mode);
            let mut sh = F::new(0.0f32);
            let mut sl = F::new(0.0f32);
            for i in 0..n {
                let bit = 1u32 << i as u32;
                if mask & bit != 0u32 {
                    let s = load::<F>(x, pos * np + i as u32, mode);
                    let from = (mask ^ bit) as usize;
                    let share = div::<F>(s, add::<F>(s, rest, z, mode), z, mode);
                    let p = mul::<F>(
                        share,
                        V::<F> {
                            hi: th[from],
                            lo: tl[from],
                        },
                        z,
                        mode,
                    );
                    let t = add::<F>(V::<F> { hi: sh, lo: sl }, p, z, mode);
                    sh = t.hi;
                    sl = t.lo;
                    let e = add::<F>(
                        V::<F> {
                            hi: eh[i],
                            lo: el[i],
                        },
                        mul::<F>(p, prize, z, mode),
                        z,
                        mode,
                    );
                    eh[i] = e.hi;
                    el[i] = e.lo;
                }
            }
            th[m] = sh;
            tl[m] = sl;
        }
        for i in 0..n {
            let o = (pos * np + i as u32) as usize;
            if mode > 0 {
                out[o * 2] = eh[i];
                out[o * 2 + 1] = el[i];
            } else {
                out[o] = eh[i];
            }
        }
    }
}

impl CubeclBackend {
    /// [`icm_probe`] on `states` (each `n` stacks): the equities, and the seconds with and without the transfers.
    pub fn icm_states(
        &self,
        n: usize,
        states: &[f64],
        payouts: &[f64],
    ) -> Result<(Vec<f64>, f64, f64), String> {
        // Its indices: positions below `count` of `n` stacks each (doubled), subsets of `n` players, places below `n`.
        let count = states.len() / n.max(1);
        let words = states.len() as u64 * 2;
        if !(1..=12).contains(&n)
            || states.len() != count * n
            || payouts.len() < n
            || !(1..=65_535 * 64).contains(&count)
            || words > u64::from(u32::MAX)
        {
            return Err(format!(
                "{} stacks of {n} players, {} prizes: outside the ICM kernel",
                states.len(),
                payouts.len()
            ));
        }
        no_panic(|| {
            let start = std::time::Instant::now();
            let c = &self.client;
            let (x, pay) = (
                self.numbers(states.len(), |i| states[i]),
                self.numbers(n, |i| payouts[i]),
            );
            let out = CubeBuf::empty(c, states.len() * 2);
            let mode = self.mode();
            let num = |b: &CubeBuf| if mode > 0 { b.arg() } else { b.arg_wide() };
            // The uploads and the kernel's compilation are over once a small launch has been read back.
            let go = |states: u32| {
                let groups = CubeCount::Static(states.div_ceil(64), 1, 1);
                let dim = CubeDim::new_1d(64);
                match self.precision {
                    Precision::F64 => icm_probe::launch::<f64>(
                        c,
                        groups,
                        dim,
                        num(&x),
                        num(&pay),
                        num(&out),
                        states,
                        0u32,
                        n,
                        1 << n,
                        mode,
                    ),
                    Precision::DoubleFloat => icm_probe::launch::<f32>(
                        c,
                        groups,
                        dim,
                        num(&x),
                        num(&pay),
                        num(&out),
                        states,
                        0u32,
                        n,
                        1 << n,
                        mode,
                    ),
                }
            };
            go(1);
            out.read_u32(c, 2)?;
            let t = std::time::Instant::now();
            go(count as u32);
            out.read_u32(c, 2)?;
            let kernel = t.elapsed().as_secs_f64();
            let words = out.read_u32(c, states.len() * 2)?;
            let all = start.elapsed().as_secs_f64();
            Ok((
                words
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&w| super::unwords(w, self.precision))
                    .collect(),
                kernel,
                all,
            ))
        })
    }

    /// The kernels' arithmetic: 0 f64, 1 double-float with a fused multiply-add, 2 double-float without.
    fn mode(&self) -> u32 {
        match self.precision {
            Precision::F64 => 0,
            // WGSL's `fma` need not be fused, and WGSL's compilers rearrange sums (`fixed`).
            Precision::DoubleFloat if self.info.runtime.starts_with("wgpu") => 2,
            Precision::DoubleFloat => 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tables, Backend, Compat, Group, Shape};
    use super::*;

    /// Every buffer the kernels write has its own guard, compared at the end of the batch: each one changed in turn ends the batch with an
    /// error that names it, and the batch without a change has values.
    #[test]
    fn every_written_buffer_has_its_guard_compared() {
        let mut b = match CubeclBackend::best() {
            Ok(b) => b,
            Err(e) if theta_runtime::environment::GPU_TEST.on() => {
                panic!("THETA_GPU_TEST=1: {e}")
            }
            Err(e) => return eprintln!("no CubeCL device ({e}); skipping"),
        };
        let shape = Shape::new(3);
        // One hand of forced thresholds and no prizes.
        let mut group = Group::new(&shape);
        group.lanes = 1;
        let groups = [group];
        let batch = Batch {
            shape: &shape,
            groups: &groups,
        };
        let (table, rounds) = (tables(Compat::Fixed).unwrap(), super::super::rounds(2));
        let mut run = |spoil: Option<&str>| {
            b.start(table, &batch, &rounds).unwrap();
            let s = b.started.back().expect("started");
            let mut all = vec![("out", &s.out)];
            all.extend(s.written.iter().map(|(what, x)| (*what, x)));
            assert_eq!(all.len(), 6);
            for (_, x) in all.iter().filter(|(what, _)| Some(*what) == spoil) {
                x.spoil_guard(&b.client);
            }
            b.finish()
        };
        assert_eq!(run(None).unwrap().len(), 3);
        for what in ["out", "thr", "avg", "answer", "list", "count"] {
            let e = run(Some(what)).unwrap_err();
            assert!(
                theta_runtime::gpu_fault::is_past_end(&e) && e.contains(&format!("`{what}`")),
                "{what}: {e}"
            );
        }
    }
}
