//! `visit` without recursion (results/gpu_speed_2026-12-24): one loop over the walk's nodes in the same order, with what
//! each level keeps (its reaches, denominators, children's values, position) in arrays indexed by the level.
//!
//! `visit` is inlined once per level of the tree, so every level has its own copy of the terminal sweep and keeps its
//! state in registers across all the levels below it: 128 registers a thread on an RTX 4090 (the most a workgroup of 448
//! threads may have), so one workgroup fills a multiprocessor. Here there is one copy of everything and only the current
//! node is in registers. The arithmetic is `visit`'s, operation by operation, so the bits are the same (tests:
//! `cut_and_flat_keep_the_bits`). Regret matching, locks, terminals and the update ([`close`]: discounts, averaging) are
//! functions both walks call; what each has its own copy of is the order of the walk and the sums over cards.

// `#[cube]` code in the kernel's own forms, as gpu_cubecl.rs's: every variable initialised before a branch assigns it, a
// comptime `if` apart from the run-time one inside it, `x = x + y` as `visit` writes it.
#![allow(unused_assignments, clippy::collapsible_if, clippy::assign_op_pattern)]

use super::*;

/// The values of the walk from `c.s0` for the traverser's hands into `out`, updating the traverser's decisions on the way.
#[cube]
#[allow(clippy::too_many_arguments)]
pub(super) fn visit_flat(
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
    ro0: &Array<f32>,
    rt0: &Array<f32>,
    out: &mut Array<f32>,
    #[comptime] s: Shape,
) {
    // Per level: the open node, its kp word, row offset, next child and that child's node; the reaches it was entered
    // with; a decision's denominators; the children's values summed, or one row per action of the traverser.
    let mut node = Array::<u32>::new(s.levels);
    let mut kps = Array::<u32>::new(s.levels);
    let mut roffs = Array::<u32>::new(s.levels);
    let mut turn = Array::<u32>::new(s.levels);
    let mut child = Array::<u32>::new(s.levels);
    let mut ros = Array::<f32>::new(s.levels * s.hpt);
    let mut rts = Array::<f32>::new(s.levels * s.hpt);
    let mut dens = Array::<f32>::new(s.levels * s.hpt);
    let mut accs = Array::<f32>::new(s.levels * s.hpt);
    let mut bufs = Array::<f32>::new(s.levels * s.amax * s.hpt);
    // The current node's reaches, a returned child's values, scratch rows.
    let mut ro = Array::<f32>::new(s.hpt);
    let mut rt = Array::<f32>::new(s.hpt);
    let mut cv = Array::<f32>::new(s.hpt);
    let mut den = Array::<f32>::new(s.hpt);
    let mut st = Array::<f32>::new(s.hpt);
    // This thread's hands (card | card << 8; 0xFFFF past the range), read once.
    let mut ht = Array::<u32>::new(s.hpt);
    let mut ho = Array::<u32>::new(s.hpt);
    copy_row(ro0, &mut ro, s);
    copy_row(rt0, &mut rt, s);
    zero_row(&mut cv, s);
    #[unroll]
    for q in 0..s.hpt {
        let h = c.lid + q * s.tg;
        ht[q] = hand_of(tab, c.off_hands, c.toff, c.nt, h);
        ho[q] = hand_of(tab, c.off_hands, c.ooff, c.no, h);
    }
    let mut v = c.s0;
    let mut d = 0usize;
    let mut going = true;
    while going {
        // Enter node v at level d: its value into `cv`, or open it.
        let kp = nd(tab, c, wg, v, 0usize);
        let kind = kp & 15;
        let travdec = kind == ACTION && ((kp >> 8) & 15) == c.ct;
        let leaf = c.top && v != c.s0 && (kp & 0x1000) != 0;
        let mut live = true;
        if !leaf && !travdec && kind < FOLD {
            live = any_reach(&ro, &rt, c, wg, s);
        }
        // Whether the walk goes down from level d next.
        let mut down = false;
        if !live {
            zero_row(&mut cv, s);
        } else if leaf {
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
                cv[q] = x;
            }
        } else if comptime!(s.cards) && c.top && (kp & LEAVES) != 0 {
            card_leaves(tab, vrow, c, wg, v, (kp >> 16) as usize, &mut cv, s);
        } else if kind >= FOLD {
            terminal(tab, bmat, c, wg, lays, v, kind, &ro, &mut cv, s);
        } else {
            let na = (kp >> 16) as usize;
            let roff = nd(tab, c, wg, v, 2usize);
            node[d] = v;
            kps[d] = kp;
            roffs[d] = roff;
            turn[d] = 0u32;
            child[d] = v + 1;
            zero_row(&mut den, s);
            if kind == ACTION {
                let mut np = c.no;
                if travdec {
                    np = c.nt;
                }
                let aux = nd(tab, c, wg, v, 7usize) as usize;
                let kk = keep_of(tab, fp8, sc8, c, kp, roff as usize, aux, na, np, s);
                den_of(regrets, &kk, c, roff as usize, na, np, &mut den, s);
            }
            #[unroll]
            for q in 0..s.hpt {
                ros[d * s.hpt + q] = ro[q];
                rts[d * s.hpt + q] = rt[q];
                dens[d * s.hpt + q] = den[q];
                accs[d * s.hpt + q] = 0.0;
            }
            down = true;
        }
        // Back up: `cv` to the open node above, closing every node whose last child it was.
        while !down && going {
            if d == 0 {
                going = false;
            } else {
                d -= 1;
                let u = node[d];
                let kp = kps[d];
                let chance = (kp & 15) == CHANCE;
                let travdec = !chance && ((kp >> 8) & 15) == c.ct;
                let na = (kp >> 16) as usize;
                let a = turn[d] as usize;
                let ch = child[d];
                if comptime!(s.mr) {
                    // `visit`'s orbit read (a reduced tree).
                    let sm = nd(tab, c, wg, u, 5usize) & 63;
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
                        bufs[(d * s.amax + a) * s.hpt + q] = cv[q];
                    }
                } else {
                    let mut card = 0u32;
                    if chance {
                        card = nd(tab, c, wg, ch, 5usize) >> 24;
                    }
                    #[unroll]
                    for q in 0..s.hpt {
                        let mut x = cv[q];
                        if chance && holds(ht[q], card) {
                            x = 0.0;
                        }
                        if a == 0 {
                            accs[d * s.hpt + q] = x;
                        } else {
                            accs[d * s.hpt + q] = accs[d * s.hpt + q] + x;
                        }
                    }
                }
                if comptime!(s.mr) {
                    // `visit`'s left-out cards (a reduced tree).
                    let ml = nd(tab, c, wg, u, 5usize) & 0xFF_FFFF;
                    if chance && ml != 0 {
                        let ms = c.off_mir + ml as usize - 1;
                        let mc = tab[ms] as usize;
                        for j in 0..mc {
                            let e = tab[ms + 1 + j];
                            if (e & 255) == a as u32 {
                                let pb = c.off_perm + ((c.ct as usize) * PERM_ROWS + ((e >> 8) & 255) as usize) * s.maxh;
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
                                    if h < c.nt && !holds(ht[q], mcard) {
                                        accs[d * s.hpt + q] = accs[d * s.hpt + q] + wg.mr[tab[pb + h] as usize];
                                    }
                                }
                            }
                        }
                    }
                }
                turn[d] = a as u32 + 1;
                if a + 1 < na {
                    child[d] = ch + nd(tab, c, wg, ch, 4usize);
                    down = true;
                } else if travdec {
                    #[unroll]
                    for q in 0..s.hpt {
                        den[q] = dens[d * s.hpt + q];
                        rt[q] = rts[d * s.hpt + q];
                    }
                    let roff = roffs[d] as usize;
                    let aux = nd(tab, c, wg, u, 7usize) as usize;
                    let nt = c.nt;
                    let kk = keep_of(tab, fp8, sc8, c, kp, roff, aux, na, nt, s);
                    close(tab, regrets, ssum, fp8, sc8, c, wg, kp, &kk, roff, aux, na, &den, &rt, &mut bufs, d * s.amax * s.hpt, u, &mut cv, s);
                } else {
                    let mut wgt = 1.0f32;
                    if chance {
                        wgt = f32::reinterpret(nd(tab, c, wg, u, 7usize));
                    }
                    #[unroll]
                    for q in 0..s.hpt {
                        let x = accs[d * s.hpt + q];
                        if chance {
                            cv[q] = x * wgt;
                        } else {
                            cv[q] = x;
                        }
                    }
                }
            }
        }
        if going {
            // Down to the next child of level d's node, with its reaches.
            let u = node[d];
            let kp = kps[d];
            let chance = (kp & 15) == CHANCE;
            let travdec = !chance && ((kp >> 8) & 15) == c.ct;
            let na = (kp >> 16) as usize;
            let a = turn[d] as usize;
            v = child[d];
            #[unroll]
            for q in 0..s.hpt {
                ro[q] = ros[d * s.hpt + q];
                rt[q] = rts[d * s.hpt + q];
                den[q] = dens[d * s.hpt + q];
            }
            if chance {
                let card = nd(tab, c, wg, v, 5usize) >> 24;
                #[unroll]
                for q in 0..s.hpt {
                    if holds(ht[q], card) {
                        rt[q] = 0.0;
                    }
                    if holds(ho[q], card) {
                        ro[q] = 0.0;
                    }
                }
            } else {
                let roff = roffs[d] as usize;
                let mut np = c.no;
                if travdec {
                    np = c.nt;
                }
                let aux = nd(tab, c, wg, u, 7usize) as usize;
                let kk = keep_of(tab, fp8, sc8, c, kp, roff, aux, na, np, s);
                strat_of(regrets, &kk, c, roff, na, np, a, &den, &mut st, s);
                if comptime!(s.locks) {
                    lock_rows(tab, c, kp, aux, np, a, &mut st, s);
                }
                #[unroll]
                for q in 0..s.hpt {
                    if travdec {
                        rt[q] = rt[q] * st[q];
                    } else {
                        ro[q] = ro[q] * st[q];
                    }
                }
            }
            d += 1;
        }
    }
    copy_row(&cv, out, s);
}

/// The traverser's decision once its last child is valued, for both walks (`visit` and `visit_flat`): its value into `out`
/// and its regrets and sums updated. The one place of the update rule in this kernel (discounts, averaging, locks, the
/// last iterate, the packed rows). `bufs[at + a * hpt + q]` are the children's values; `kk` is the row's `keep_of`; `v` the node.
#[cube]
#[allow(clippy::too_many_arguments)]
pub(super) fn close(
    tab: &[u32],
    regrets: &mut [f32],
    ssum: &mut [f32],
    fp8: &mut [Atomic<u32>],
    sc8: &mut [f32],
    c: &mut Ctx,
    wg: &mut Wg,
    kp: u32,
    kk: &Keep,
    roff: usize,
    aux: usize,
    na: usize,
    den: &Array<f32>,
    rt: &Array<f32>,
    bufs: &mut Array<f32>,
    at: usize,
    v: u32,
    out: &mut Array<f32>,
    #[comptime] s: Shape,
) {
    let np = c.nt;
    let inv = 1.0f32 / f32::cast_from(na as u32);
    // A packed row's new regrets and (16-bit) sums, for its encoder.
    let mut buf = Array::<f32>::new(comptime!(if s.r8 || s.r16 { s.amax * s.hpt } else { 1 }));
    let mut sb = Array::<f32>::new(comptime!(if s.r16 { s.amax * s.hpt } else { 1 }));
    // A locked decision: each hand's flag (0 learns, 1 frozen, 2 the locked row) at `lk`.
    let mut lk = 0usize;
    if comptime!(s.locks) {
        if (kp & LOCK) != 0 {
            lk = c.off_lk + aux;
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
                let x = reg_of(regrets, kk, roff, k, np, h, q, s);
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
                    vv = bufs[at + k * s.hpt + q] * sk;
                } else {
                    vv = vv + bufs[at + k * s.hpt + q] * sk;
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
                let x = reg_of(regrets, kk, roff, k, np, h, q, s);
                let cv = bufs[at + k * s.hpt + q];
                let mut f = c.neg;
                if x > 0.0 {
                    f = c.pos;
                }
                if comptime!(s.li) {
                    let y = max(x * f + (cv - vv), 0.0f32);
                    if comptime!(s.r8) {
                        if kk.r8 {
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
                        // Some compilers fuse one of the products into the addition (`fma`), the CPU rounds them first. Both are right, a unit in the last place apart, but the
                        // row's rounding is seeded by its sums (`seed16`), so the codes part from the CPU's (up to a quarter of a tree's, each by one). As `visit` in
                        // gpu_subtree.rs, where Metal fuses the decay. Change it in both or not at all: `bunching_spots::Sum` holds the codes to one of the three ways.
                        sb[k * s.hpt + q] = dec16s(kk.codes[k * s.hpt + q], kk.sd) * c.gamma + sk * rt[q];
                        buf[k * s.hpt + q] = x * f + (cv - vv);
                    } else {
                        regrets[e] = x * f + (cv - vv);
                        ssum[e] = ssum[e] * c.gamma + sk * rt[q];
                    }
                }
            }
        }
        out[q] = vv;
    }
    if comptime!(s.r8) {
        if kk.r8 {
            encode8(fp8, sc8, c, wg, kk, roff, aux, na, &buf, s);
        }
    }
    if comptime!(s.r16) {
        let mut swaps = 0usize;
        if comptime!(s.mr) {
            swaps = (nd(tab, c, wg, v, 5usize) & 63) as usize;
        }
        encode16(tab, fp8, sc8, c, wg, swaps, kk, roff, aux, na, &buf, &sb, s);
    }
}
