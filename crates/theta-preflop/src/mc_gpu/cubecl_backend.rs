//! The preflop Monte Carlo kernel in CubeCL (feature `gpu-cubecl`): CUDA on NVIDIA, wgpu (Vulkan) elsewhere, on the
//! device `theta_runtime::cubecl_device::device` chooses (the process's one device, `THETA_CUBECL_RUNTIME` and
//! `THETA_GPU_ADAPTER` as for the postflop kernel). One `#[cube]` kernel, [`walk`], one thread per deal: the safe twin's
//! operations (`reference.rs`) in the same order on the same arrays, with 32-bit words only (no u64: WGSL has none), so
//! its log is the twin's entry for entry; the tests compare them bit for bit.
//!
//! The backend only moves arrays: the plan's tables once ([`Backend::prepare`]), a batch's snapshot per launch, and reads
//! back the EVs, the entry count with its fault bits and the entries written. CubeCL checks no index on CUDA and SPIR-V: a launch
//! needs the proof of `bounds`, on the tables uploaded and the buffers made; guard words behind what the kernel writes are a second barrier.

// `#[cube]` code is written as the kernel's operations (`y = y * k`, `!(x > 0.0)`: NaN-aware), not as clippy would have them.
#![allow(
    clippy::assign_op_pattern,
    clippy::neg_cmp_op_on_partial_ord,
    unused_assignments
)]

use super::*;
use cubecl::prelude::*;
use theta_runtime::cubecl_device::{CubeBuf, DeviceInfo, device};
use theta_runtime::cubecl_memory::{self, once_more};

// The per-deal scratch (`me`), in words: the twin's `Walk` fields.
const HANDS: usize = 0; // MAX_SEATS combos
const BOARD: usize = 10; // 5 cards
const MAIN: usize = 15; // MAX_SEATS strengths on the dealt board
const EXTRA: usize = 25; // 5 cards of each of up to 15 extra boards
const EXSTR: usize = 100; // MAX_SEATS strengths on each extra board
const TAKEN: usize = 250; // 52-bit card set, two words
const RNG: usize = 252; // two streams of (key, counter)
const C7: usize = 256; // the seven cards being evaluated
const SCR: usize = 263; // evaluator scratch: suit masks 4, suit counts 4, rank counts 13
const FLAGS: usize = 284; // [0] extra boards drawn
const USED: usize = 290; // the cards in hands, two words
const T2: usize = 292; // working set of an extra board, two words
const ME: usize = 296;

// The stack's fields, each `dmax` words (`stk[field * dmax + frame]`).
const F_NODE: usize = 0;
const F_KIND: usize = 1;
const F_PLAYER: usize = 2;
const F_OWN: usize = 3;
const F_SAMPLED: usize = 4;
const F_A: usize = 5;
const F_STATE: usize = 6;
const F_REN: usize = 7;
const F_ROUT: usize = 8;
const F_CLASS: usize = 9;
const FIELDS: usize = 10;

/// The kernel's shape, fixed when it is compiled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape {
    pub dmax: usize,
    pub amax: usize,
}

#[cube]
fn mix(x: u32) -> u32 {
    let mut y = x;
    y = y ^ (y >> 16u32);
    y = y * 0x7feb_352du32;
    y = y ^ (y >> 15u32);
    y = y * 0x846c_a68bu32;
    y ^ (y >> 16u32)
}

/// The next word of the stream whose (key, counter) are `me[o]`, `me[o + 1]`.
#[cube]
fn next(me: &mut Array<u32>, o: usize) -> u32 {
    let c = me[o + 1] + 0x9E37_79B9u32;
    me[o + 1] = c;
    mix(me[o] ^ mix(c))
}

#[cube]
fn unit(me: &mut Array<u32>, o: usize) -> f32 {
    f32::cast_from(next(me, o) >> 8u32) * f32::new(1.0_f32 / 16777216.0)
}

#[cube]
fn below(me: &mut Array<u32>, o: usize, n: u32) -> u32 {
    let x = next(me, o);
    (((x >> 16u32) * n) + (((x & 0xFFFFu32) * n) >> 16u32)) >> 16u32
}

#[cube]
fn has(me: &mut Array<u32>, m: usize, c: u32) -> bool {
    ((me[m + (c >> 5u32) as usize] >> (c & 31u32)) & 1u32) != 0u32
}

#[cube]
fn add(me: &mut Array<u32>, m: usize, c: u32) {
    let i = m + (c >> 5u32) as usize;
    me[i] = me[i] | (1u32 << (c & 31u32));
}

/// A free card for the set at `m` from the stream at `o`; after [`DEAL_TRIES`] misses the first free one, with the fault
/// flag raised in `fault` (bit 2).
#[cube]
fn draw_card(me: &mut Array<u32>, o: usize, m: usize, fault: &mut Array<u32>) -> u32 {
    let mut card = 99u32;
    let mut tries = 0u32;
    while card == 99u32 && tries < 1024u32 {
        let c = below(me, o, 52u32);
        if !has(me, m, c) {
            card = c;
        }
        tries += 1u32;
    }
    if card == 99u32 {
        fault[0] = fault[0] | 2u32;
        let mut i = 0u32;
        while i < 52u32 && card == 99u32 {
            if !has(me, m, i) {
                card = i;
            }
            i += 1u32;
        }
    }
    if card == 99u32 {
        card = 0u32;
    }
    card
}

/// `theta_cards::eval::evaluate` on the seven cards at `me[C7..]`, 32-bit words (`reference::strength7`).
#[cube]
fn eval7(me: &mut Array<u32>, evtab: &[u32], hashoff: &[u32]) -> u32 {
    for i in 0..21usize {
        me[SCR + i] = 0u32;
    }
    for i in 0..7usize {
        let c = me[C7 + i];
        let s = (c & 3u32) as usize;
        me[SCR + s] = me[SCR + s] | (1u32 << (c >> 2u32));
        me[SCR + 4 + s] += 1u32;
        me[SCR + 8 + (c >> 2u32) as usize] += 1u32;
    }
    let mut res = 0u32;
    let mut done = false;
    for s in 0..4usize {
        if !done && me[SCR + 4 + s] >= 5u32 {
            let mut r = 0u32;
            for rank in 0..13u32 {
                if ((me[SCR + s] >> rank) & 1u32) != 0u32 {
                    r = r | (1u32 << ((4u32 * rank) % 13u32));
                }
            }
            let i = 111_541u32 ^ r;
            res = (evtab[(i >> 1u32) as usize] >> ((i & 1u32) * 16u32)) & 0xFFFFu32;
            done = true;
        }
    }
    if !done {
        let mut clo = 0u32;
        let mut chi = 0u32;
        let mut xlo = 0u32;
        let mut xhi = 0u32;
        let mut quads = false;
        for r in 0..13u32 {
            let v = me[SCR + 8 + r as usize];
            let mut bits = 0u32;
            if v == 4u32 {
                quads = true;
                bits = 2u32;
            } else if v > 0u32 {
                bits = 1u32;
            }
            if r < 8u32 {
                clo = clo | (v << (4u32 * r));
                xlo = xlo | (bits << (4u32 * r));
            } else {
                chi = chi | (v << (4u32 * (r - 8u32)));
                xhi = xhi | (bits << (4u32 * (r - 8u32)));
            }
        }
        let mut sig = (clo | (clo >> 26u32) | (chi << 6u32)) & 0xFF_FFFFu32;
        if quads {
            let y = xlo | (xlo >> 26u32) | (xhi << 6u32);
            sig = ((!y) & 0x1FF_FFFFu32) >> 1u32;
        }
        let i = sig ^ hashoff[((sig >> 18u32) & 63u32) as usize];
        res = (evtab[(i >> 1u32) as usize] >> ((i & 1u32) * 16u32)) & 0xFFFFu32;
    }
    res
}

/// Strength of `seat` on the board whose five cards are at `me[bsrc..]`.
#[cube]
fn strength(
    ctab: &[u32],
    evtab: &[u32],
    hashoff: &[u32],
    me: &mut Array<u32>,
    seat: u32,
    bsrc: usize,
) -> u32 {
    let h = (me[HANDS + seat as usize] * 3u32) as usize;
    me[C7] = ctab[h];
    me[C7 + 1] = ctab[h + 1];
    for j in 0..5usize {
        me[C7 + 2 + j] = me[bsrc + j];
    }
    eval7(me, evtab, hashoff)
}

/// The showdown outcome of end `off`'s `k` players over the strengths at `me[so..]` (`Walk::outcome`).
#[cube]
fn outcome(ends: &[u32], off: usize, k: u32, me: &mut Array<u32>, so: usize) -> u32 {
    let mut index = 0u32;
    let mut best = 0u32;
    if k >= 2u32 {
        best = me[so + ends[off + ends[off + k as usize] as usize] as usize];
        for i in 1..k {
            let mine = me[so + ends[off + ends[off + (k + i) as usize] as usize] as usize];
            let mut rel = 0u32;
            if mine > best {
                rel = 2u32;
                best = mine;
            } else if mine == best {
                rel = 1u32;
            }
            index = index * 3u32 + rel;
        }
    }
    index
}

/// The outcome of end `node` on the dealt board, evaluating the players' strengths on first need.
#[cube]
fn main_outcome(
    nodes: &[u32],
    ends: &[u32],
    ctab: &[u32],
    evtab: &[u32],
    hashoff: &[u32],
    me: &mut Array<u32>,
    node: u32,
) -> u32 {
    let nb = (node * 4u32) as usize;
    let k = nodes[nb + 1];
    let off = nodes[nb + 2] as usize;
    let mut out = 0u32;
    if k >= 2u32 {
        for i in 0..k {
            let p = ends[off + i as usize];
            if me[MAIN + p as usize] == 0xFFFF_FFFFu32 {
                let st = strength(ctab, evtab, hashoff, me, p, BOARD);
                me[MAIN + p as usize] = st;
            }
        }
        out = outcome(ends, off, k, me, MAIN);
    }
    out
}

/// The extra boards of the deal: five cards each from the cards no hand holds, from the second stream.
#[cube]
fn draw_extra(ctab: &[u32], me: &mut Array<u32>, fault: &mut Array<u32>, seats: u32, runouts: u32) {
    me[USED] = 0u32;
    me[USED + 1] = 0u32;
    for seat in 0..seats {
        let h = (me[HANDS + seat as usize] * 3u32) as usize;
        add(me, USED, ctab[h]);
        add(me, USED, ctab[h + 1]);
    }
    for b in 0..(runouts - 1u32) {
        me[T2] = me[USED];
        me[T2 + 1] = me[USED + 1];
        for j in 0..5u32 {
            let card = draw_card(me, RNG + 2, T2, fault);
            add(me, T2, card);
            me[EXTRA + (5u32 * b + j) as usize] = card;
        }
        for seat in 0..seats {
            me[EXSTR + (b * seats + seat) as usize] = 0xFFFF_FFFFu32;
        }
    }
    me[FLAGS] = 1u32;
}

/// `player`'s share at end `node` whose dealt-board outcome is `out` (`Walk::equity`).
#[cube]
#[allow(clippy::too_many_arguments)]
fn equity(
    nodes: &[u32],
    ends: &[u32],
    eq: &[f32],
    ctab: &[u32],
    evtab: &[u32],
    hashoff: &[u32],
    me: &mut Array<u32>,
    fault: &mut Array<u32>,
    node: u32,
    out: u32,
    player: u32,
    seats: u32,
    runouts: u32,
    inv: f32,
) -> f32 {
    let nb = (node * 4u32) as usize;
    let k = nodes[nb + 1];
    let off = nodes[nb + 2] as usize;
    let eqo = nodes[nb + 3];
    let first = eq[(eqo + out * seats + player) as usize];
    let mut res = first;
    if runouts >= 2u32 && k >= 2u32 {
        if me[FLAGS] == 0u32 {
            draw_extra(ctab, me, fault, seats, runouts);
        }
        let mut sum = first;
        for b in 0..(runouts - 1u32) {
            for i in 0..k {
                let p = ends[off + i as usize];
                let at = EXSTR + (b * seats + p) as usize;
                if me[at] == 0xFFFF_FFFFu32 {
                    let st = strength(ctab, evtab, hashoff, me, p, EXTRA + (5u32 * b) as usize);
                    me[at] = st;
                }
            }
            let o = outcome(ends, off, k, me, EXSTR + (b * seats) as usize);
            sum += eq[(eqo + o * seats + player) as usize];
        }
        res = sum * inv;
    }
    res
}

/// Regret matching's weights of a decision and their total (`reference::weights`).
#[cube]
fn weights(
    reg: &[f32],
    base: usize,
    n: u32,
    never_first: bool,
    wv: &mut Array<f32>,
    wo: usize,
) -> f32 {
    let mut first = 0u32;
    if never_first {
        first = 1u32;
    }
    let mut total = 0.0f32;
    for a in 0..n {
        let mut x = max(reg[base + a as usize], 0.0f32);
        if a < first {
            x = 0.0f32;
        }
        wv[wo + a as usize] = x;
        total += x;
    }
    if !(total > 0.0f32) {
        if !never_first {
            for a in 0..n {
                wv[wo + a as usize] = 1.0f32;
            }
            total = f32::cast_from(n);
        } else {
            for a in 0..n {
                wv[wo + a as usize] = 0.0f32;
            }
            if n == 2u32 {
                wv[wo + 1] = 1.0f32;
                total = 1.0f32;
            } else if n == 3u32 && reg[base + 1] == reg[base + 2] {
                wv[wo + 1] = 1.0f32;
                wv[wo + 2] = 1.0f32;
                total = 2.0f32;
            } else {
                let mut best = 1u32;
                for a in 2..n {
                    if reg[base + a as usize] > reg[base + best as usize] {
                        best = a;
                    }
                }
                wv[wo + best as usize] = 1.0f32;
                total = 1.0f32;
            }
        }
    }
    total
}

/// `McSolver::sample` (`reference::sample`).
#[cube]
fn sample(
    me: &mut Array<u32>,
    wv: &Array<f32>,
    wo: usize,
    n: u32,
    total: f32,
    pexp: f32,
    sampling: u32,
) -> u32 {
    let mut res = 0xFFFF_FFFFu32;
    if sampling != 0u32 {
        let u = unit(me, RNG);
        if u < pexp {
            res = below(me, RNG, n);
        }
    }
    if res == 0xFFFF_FFFFu32 {
        let mut positive = 0u32;
        let mut last = 0u32;
        for a in 0..n {
            if wv[wo + a as usize] > 0.0f32 {
                positive += 1u32;
                last = a;
            }
        }
        if positive == 1u32 {
            res = last;
        } else {
            let t = unit(me, RNG) * total;
            let mut cum = 0.0f32;
            for a in 0..n {
                let x = wv[wo + a as usize];
                cum += x;
                if res == 0xFFFF_FFFFu32 && x > 0.0f32 && t < cum {
                    res = a;
                }
            }
            if res == 0xFFFF_FFFFu32 {
                res = last;
            }
        }
    }
    res
}

/// One deal per thread: dealt, walked and logged exactly as `reference::walk_deal`.
#[cube(launch)]
#[allow(clippy::too_many_arguments)]
pub fn walk(
    nodes: &[u32],
    kids: &[u32],
    ends: &[u32],
    eq: &[f32],
    ctab: &[u32],
    evtab: &[u32],
    hashoff: &[u32],
    regrets: &[f32],
    pexp: &[f32],
    out_ev: &mut [f32],
    log: &mut [u32],
    ctl: &mut [Atomic<u32>],
    key0: u32,
    key1: u32,
    deals: u32,
    capacity: u32,
    seats: u32,
    runouts: u32,
    sampling: u32,
    stride: u32,
    inv: f32,
    #[comptime] s: Shape,
) {
    let deal = ABSOLUTE_POS_X;
    if deal < deals {
        let d = comptime!(s.dmax);
        let amax = comptime!(s.amax);
        let mut me = Array::<u32>::new(ME);
        // One word: the fault bits of this deal.
        let mut fault = Array::<u32>::new(1usize);
        fault[0] = 0u32;
        for i in 0..ME {
            me[i] = 0u32;
        }
        let key = mix(key0 ^ mix(deal ^ key1));
        let ctr = mix(key1 ^ mix(deal ^ key0 ^ 0xA511_E9B3u32));
        me[RNG] = key;
        me[RNG + 1] = ctr;
        me[RNG + 2] = mix(key ^ 0xC2B2_AE35u32);
        me[RNG + 3] = mix(ctr ^ 0x27D4_EB2Fu32);
        for i in 0..10usize {
            me[MAIN + i] = 0xFFFF_FFFFu32;
        }
        // Deal: hole cards, then the board.
        for seat in 0..seats {
            let mut chosen = 0xFFFF_FFFFu32;
            let mut tries = 0u32;
            while chosen == 0xFFFF_FFFFu32 && tries < 1024u32 {
                let c = below(&mut me, RNG, 1326u32);
                let a = ctab[(3u32 * c) as usize];
                let b = ctab[(3u32 * c + 1u32) as usize];
                if !has(&mut me, TAKEN, a) && !has(&mut me, TAKEN, b) {
                    chosen = c;
                }
                tries += 1u32;
            }
            if chosen == 0xFFFF_FFFFu32 {
                fault[0] = fault[0] | 2u32;
                let mut c = 0u32;
                while c < 1326u32 && chosen == 0xFFFF_FFFFu32 {
                    if !has(&mut me, TAKEN, ctab[(3u32 * c) as usize])
                        && !has(&mut me, TAKEN, ctab[(3u32 * c + 1u32) as usize])
                    {
                        chosen = c;
                    }
                    c += 1u32;
                }
                if chosen == 0xFFFF_FFFFu32 {
                    chosen = 0u32;
                }
            }
            me[HANDS + seat as usize] = chosen;
            add(&mut me, TAKEN, ctab[(3u32 * chosen) as usize]);
            add(&mut me, TAKEN, ctab[(3u32 * chosen + 1u32) as usize]);
        }
        for j in 0..5usize {
            let card = draw_card(&mut me, RNG, TAKEN, &mut fault);
            add(&mut me, TAKEN, card);
            me[BOARD + j] = card;
        }

        let mut stk = Array::<u32>::new(FIELDS * d);
        let mut wv = Array::<f32>::new(2 * d * amax);
        let vo = d * amax;
        stk[F_NODE * d] = 0u32;
        stk[F_KIND * d] = 0u32;
        stk[F_STATE * d] = 0u32;
        stk[F_PLAYER * d] = 0u32;
        stk[F_OWN * d] = 0u32;
        let mut sp = 1u32;
        let mut ret_val = 0.0f32;
        let mut ret_kind = 0u32;
        let mut r_end = 0u32;
        let mut r_out = 0u32;
        let mut stack_fault = false;
        while sp > 0u32 && !stack_fault {
            let t = (sp - 1u32) as usize;
            let node = stk[F_NODE * d + t];
            let nb = (node * 4u32) as usize;
            let w0 = nodes[nb];
            let w1 = nodes[nb + 1];
            let state = stk[F_STATE * d + t];
            let kind = stk[F_KIND * d + t];
            let mut returned = false;
            if state == 0u32 && (w0 & 0xFFu32) == 1u32 {
                // An end: the outcome on the dealt board.
                let out = main_outcome(nodes, ends, ctab, evtab, hashoff, &mut me, node);
                if kind == 0u32 {
                    r_end = node;
                    r_out = out;
                    ret_kind = 0u32;
                } else {
                    ret_val = equity(
                        nodes,
                        ends,
                        eq,
                        ctab,
                        evtab,
                        hashoff,
                        &mut me,
                        &mut fault,
                        node,
                        out,
                        stk[F_PLAYER * d + t],
                        seats,
                        runouts,
                        inv,
                    );
                    ret_kind = 1u32;
                }
                returned = true;
            } else {
                let n = w1 & 0xFFu32;
                let actor = w1 >> 8u32;
                let kb = nodes[nb + 2];
                if state == 0u32 {
                    // A decision entered: the strategy's weights and the sampled action.
                    let class = ctab[(3u32 * me[HANDS + actor as usize] + 2u32) as usize];
                    // A nodelocked decision's rows are its strategy, then how often the class is explored (`FLAG_GIVEN`).
                    let mut width = n;
                    if (w0 & 1024u32) != 0u32 {
                        width = n + 1u32;
                    }
                    let base = (nodes[nb + 3] + class * width) as usize;
                    let mut explore = pexp[node as usize];
                    if (w0 & 1024u32) != 0u32 {
                        explore = regrets[base + n as usize];
                    }
                    let never_first = (w0 & 512u32) != 0u32;
                    let total = weights(regrets, base, n, never_first, &mut wv, t * amax);
                    let sampled = sample(&mut me, &wv, t * amax, n, total, explore, sampling);
                    stk[F_CLASS * d + t] = class;
                    stk[F_SAMPLED * d + t] = sampled;
                    stk[F_A * d + t] = 0u32;
                    if kind == 0u32 {
                        stk[F_STATE * d + t] = 1u32;
                    } else if actor == stk[F_PLAYER * d + t] {
                        let own = stk[F_OWN * d + t];
                        let mut prune = false;
                        if sampling == 2u32 {
                            prune = below(&mut me, RNG, 2u32 + own) == 0u32;
                        }
                        if prune {
                            stk[F_OWN * d + t] = own + 1u32;
                            stk[F_NODE * d + t] = kids[(kb + sampled) as usize];
                        } else {
                            stk[F_STATE * d + t] = 1u32;
                        }
                    } else {
                        stk[F_NODE * d + t] = kids[(kb + sampled) as usize];
                    }
                } else if stk[F_A * d + t] == n {
                    // Every action valued: the update, and the return.
                    let slot = ctl[0].fetch_add(1u32);
                    if slot < capacity {
                        let at = (slot * stride) as usize;
                        log[at] = node;
                        log[at + 1] = deal;
                        log[at + 2] = stk[F_CLASS * d + t] | (kind << 16u32);
                        for a in 0..n {
                            log[at + 3 + a as usize] = u32::reinterpret(wv[t * amax + a as usize]);
                            log[at + 3 + amax + a as usize] =
                                u32::reinterpret(wv[vo + t * amax + a as usize]);
                        }
                    }
                    if kind == 0u32 {
                        r_end = stk[F_REN * d + t];
                        r_out = stk[F_ROUT * d + t];
                        ret_kind = 0u32;
                    } else {
                        ret_val = wv[vo + t * amax + stk[F_SAMPLED * d + t] as usize];
                        ret_kind = 1u32;
                    }
                    returned = true;
                } else {
                    // The next action's value: a child frame.
                    let a = stk[F_A * d + t];
                    let mut ckind = 1u32;
                    let mut cplayer = stk[F_PLAYER * d + t];
                    let mut cown = stk[F_OWN * d + t];
                    if kind == 0u32 {
                        cplayer = actor;
                        cown = 0u32;
                        let mut all = a == stk[F_SAMPLED * d + t];
                        if !all && a == 0u32 && (w0 & 256u32) != 0u32 {
                            all = unit(&mut me, RNG) < 0.01f32;
                        }
                        if all {
                            ckind = 0u32;
                            cplayer = 0u32;
                        }
                    }
                    if sp >= d as u32 {
                        stack_fault = true;
                    } else {
                        let c = sp as usize;
                        stk[F_NODE * d + c] = kids[(kb + a) as usize];
                        stk[F_KIND * d + c] = ckind;
                        stk[F_PLAYER * d + c] = cplayer;
                        stk[F_OWN * d + c] = cown;
                        stk[F_STATE * d + c] = 0u32;
                        sp += 1u32;
                    }
                }
            }
            if returned {
                sp -= 1u32;
                if sp > 0u32 {
                    // Deliver the value to the parent's pending action.
                    let p = (sp - 1u32) as usize;
                    let pn = stk[F_NODE * d + p];
                    let a = stk[F_A * d + p];
                    let mut value = ret_val;
                    if ret_kind == 0u32 {
                        if a == stk[F_SAMPLED * d + p] {
                            stk[F_REN * d + p] = r_end;
                            stk[F_ROUT * d + p] = r_out;
                        }
                        let actor = nodes[(pn * 4u32 + 1u32) as usize] >> 8u32;
                        value = equity(
                            nodes, ends, eq, ctab, evtab, hashoff, &mut me, &mut fault, r_end,
                            r_out, actor, seats, runouts, inv,
                        );
                    }
                    wv[vo + p * amax + a as usize] = value;
                    stk[F_A * d + p] = a + 1u32;
                }
            }
        }
        if stack_fault {
            fault[0] = fault[0] | 1u32;
        }
        for seat in 0..seats {
            let mut e = 0.0f32;
            if !stack_fault {
                e = equity(
                    nodes, ends, eq, ctab, evtab, hashoff, &mut me, &mut fault, r_end, r_out, seat,
                    seats, runouts, inv,
                );
            }
            out_ev[(deal * seats + seat) as usize] = e;
        }
        if fault[0] != 0u32 {
            ctl[1].fetch_or(fault[0]);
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

/// The plan's tables on the device.
struct Tables {
    nodes: CubeBuf,
    kids: CubeBuf,
    ends: CubeBuf,
    eq: CubeBuf,
    combos: CubeBuf,
    evtab: CubeBuf,
    hashoff: CubeBuf,
    proven: bounds::Proven,
}

/// The CubeCL device as a [`Backend`].
pub struct CubeclBackend {
    client: Client,
    info: DeviceInfo,
    tables: Option<Tables>,
}

fn words(client: &Client, x: &[u32]) -> CubeBuf {
    CubeBuf::from_words(client, x.len(), |i| x[i])
}

impl CubeclBackend {
    /// The process's CubeCL device.
    pub fn new() -> Result<Self, String> {
        let (client, info) = device()?;
        Ok(CubeclBackend {
            client,
            info,
            tables: None,
        })
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }
}

impl Backend for CubeclBackend {
    fn name(&self) -> String {
        self.info.text()
    }

    fn give_back(&mut self, failed: bool) {
        if failed {
            self.tables = None;
        }
        cubecl_memory::give_back(&self.client, cubecl_memory::keeps(&self.client));
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        let c = &self.client;
        // An upload can panic too (out of memory, a lost device); the tables of the plan before are dropped first.
        self.tables = None;
        // A solve starts here, and its batches are not known yet: whatever lies free.
        cubecl_memory::make_room(c, u64::MAX);
        self.tables = Some(once_more(c, || no_panic(|| {
            let proven = bounds::Proven::of(plan)?;
            Ok(Tables {
                nodes: words(c, &plan.nodes),
                kids: words(c, &plan.kids),
                ends: words(c, &plan.ends),
                eq: CubeBuf::from_words(c, plan.eq.len(), |i| plan.eq[i].to_bits()),
                combos: words(c, &plan.combos),
                evtab: words(c, &plan.evtab),
                hashoff: words(c, &plan.hashoff),
                proven,
            })
        }))?);
        Ok(())
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        if self.tables.as_ref().is_none_or(|t| !t.proven.is_of(plan)) {
            self.prepare(plan)?;
        }
        let t = self.tables.as_ref().expect("prepared");
        let c = &self.client;
        let fault = gpu_fault::next();
        once_more(c, || no_panic(|| {
            let admitted = t.proven.admit(plan, snap, launch)?;
            let need = admitted.need;
            let regrets = CubeBuf::from_words(c, snap.regrets.len(), |i| snap.regrets[i].to_bits());
            let pexp = CubeBuf::from_words(c, snap.pexp.len(), |i| snap.pexp[i].to_bits());
            // The mark shows a deal that never ran (`check_out`).
            let ev = CubeBuf::guarded(c, need.ev, |_| gpu_fault::UNWRITTEN.to_bits());
            let log = CubeBuf::empty_guarded(c, need.log);
            let ctl = CubeBuf::guarded(c, need.ctl, |_| 0);
            let go = admitted.fits(&bounds::Buffers {
                nodes: t.nodes.len(),
                kids: t.kids.len(),
                ends: t.ends.len(),
                eq: t.eq.len(),
                combos: t.combos.len(),
                evtab: t.evtab.len(),
                hashoff: t.hashoff.len(),
                regrets: regrets.len(),
                pexp: pexp.len(),
                ev: ev.len(),
                log: log.len(),
                ctl: ctl.len(),
            })?;
            if fault == Some(gpu_fault::Fault::Error) {
                return Err(gpu_fault::INJECTED.into());
            }
            // Silent: a launch the runtime dropped without a word.
            let run = fault != Some(gpu_fault::Fault::Silent);
            walk::launch(
                c,
                CubeCount::Static(go.deals.div_ceil(64), 1, 1),
                CubeDim::new_1d(64),
                t.nodes.arg(),
                t.kids.arg(),
                t.ends.arg(),
                t.eq.arg(),
                t.combos.arg(),
                t.evtab.arg(),
                t.hashoff.arg(),
                regrets.arg(),
                pexp.arg(),
                ev.arg(),
                log.arg(),
                ctl.arg(),
                go.key[0],
                go.key[1],
                if run { go.deals } else { 0 },
                go.capacity,
                go.sizes.seats as u32,
                go.sizes.runouts,
                go.sizes.sampling,
                go.stride,
                f32::from_bits(go.sizes.inv),
                Shape {
                    dmax: go.sizes.dmax,
                    amax: go.sizes.amax,
                },
            );
            if fault == Some(gpu_fault::Fault::LateError) {
                return Err(gpu_fault::INJECTED.into());
            }
            // The log's guard here, its entries once their number is known.
            let mut read = CubeBuf::read_guarded(
                c,
                &[("ctl", &ctl, 2), ("ev", &ev, need.ev), ("log", &log, 0)],
            )?
            .into_iter();
            let (head, ev) = (read.next().expect("three"), read.next().expect("three"));
            let (count, fault) = (
                head[0],
                head[1]
                    | if head[0] > launch.capacity {
                        FAULT_LOG
                    } else {
                        0
                    },
            );
            let ev = ev.into_iter().map(f32::from_bits).collect();
            let kept = count.min(launch.capacity) as usize * go.stride as usize;
            let entries = if kept == 0 {
                Vec::new()
            } else {
                log.read_u32(c, kept)?
            };
            Ok(BatchOut {
                ev,
                count,
                entries,
                fault,
            })
        }))
    }
}

#[cfg(test)]
mod tests;
