// The subtree-major DCFR walk in WGSL (gpu_wgpu.rs; the Metal original is gpu_subtree.rs). One workgroup walks one
// unit (or the top tree) depth-first; every thread owns HPT hands of each player, whose numbers never leave it. The host
// prepends the constants: TG (threads), HPT, MAXH, AMAX, DMAX (tree depth + 2), NB (sets of sweep rows), SWEEP (floats
// per set), PARTS (threads per card segment), NCT (52 * PARTS), NG (TG / 32 rounded up), LI (1: DCFR+ last iterate,
// no sums), POISON (1: a debug pass that fills each sweep's workgroup rows with NaN first) and the per-level `visit_D` functions (generated from VISIT, one per level of the tree). Nothing depends on
// the cut: the tables' offsets are the first words of `tab`, so every cut of a game runs the same compiled program.
// No subgroup operations: the prefix sums are serial per thread over fixed chunks, so the arithmetic (and the bits)
// depends only on TG and the layouts, the same on every adapter and every cut.

const ACTION: u32 = 0u;
const CHANCE: u32 = 1u;
const FOLD: u32 = 2u;
const SHOW: u32 = 3u;
const NONE: u32 = 0xFFFFu;

struct Params { trav: u32, n0: u32, n1: u32, pos: f32, neg: f32, gamma: f32, top: u32, pad: u32 }

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> tab: array<u32>;
@group(0) @binding(2) var<storage, read_write> regrets: array<f32>;
@group(0) @binding(3) var<storage, read_write> ssum: array<f32>;
@group(0) @binding(4) var<storage, read_write> vrow: array<f32>;

// The sweep rows (NB sets: Rj the raw row, S the strength-sorted row, C the card segments), the chunk totals of S (T1,
// then their group totals G), the card segment parts' totals (CT), the reach flags.
var<workgroup> W: array<f32, WSIZE>;
var<workgroup> T1: array<f32, TG>;
var<workgroup> G: array<f32, NG>;
var<workgroup> CT: array<f32, NCT>;
var<workgroup> flags: array<atomic<u32>, 3>;
// A reduced tree's twins' values pass through this row (MRSIZE: MAXH with left-out cards, else 1).
var<workgroup> MR: array<f32, MRSIZE>;

var<private> lid: u32;
var<private> ct: u32;
var<private> co: u32;
var<private> nt: u32;
var<private> no: u32;
var<private> toff: u32;
var<private> ooff: u32;
var<private> top: bool;
var<private> s0: u32;
var<private> tbase: u32;
var<private> tb: u32;
var<private> fk: u32;
// Where each table starts in `tab` (its header, words 0 to 9).
var<private> OFF_NODES: u32;
var<private> OFF_TOPT: u32;
var<private> OFF_HANDS: u32;
var<private> OFF_WEIGHTS: u32;
var<private> OFF_OH: u32;
var<private> OFF_TH: u32;
var<private> OFF_LOFF: u32;
var<private> OFF_SEG: u32;
var<private> OFF_UNITS: u32;
var<private> OFF_COEF: u32;
var<private> OFF_MIR: u32;
var<private> OFF_PERM: u32;
var<private> OFF_ORB: u32;

alias Row = array<f32, HPT>;

fn zero_row() -> Row {
    var r: Row;
    for (var q = 0u; q < HPT; q++) { r[q] = 0.0; }
    return r;
}

// Field f of node v of this workgroup's table.
fn nd(v: u32, f: u32) -> u32 { return tab[tbase + v * 8u + f]; }

// Whether some opponent hand has reach: a workgroup OR through three flags in rotation (call k reads flag k % 3 after
// its barrier, and thread 0 clears the flag call k + 2 will use: that flag was last read before this barrier and is
// next set after the next one).
fn any_reach(ro: Row) -> bool {
    var hit = false;
    for (var q = 0u; q < HPT; q++) { if (ro[q] > 0.0) { hit = true; } }
    let k = fk;
    fk = (fk + 1u) % 3u;
    if (hit) { atomicOr(&flags[k], 1u); }
    workgroupBarrier();
    let r = atomicLoad(&flags[k]);
    if (lid == 0u) { atomicStore(&flags[(k + 2u) % 3u], 0u); }
    return r != 0u;
}

// Whether hand `hc` (two cards, 8 bits each) holds card `card`.
fn holds(hc: u32, card: u32) -> bool { return (hc & 255u) == card || (hc >> 8u) == card; }

// The exclusive prefix of the sorted row at position i (< ns): the element after the chunk scans, its chunk's offset
// within its group of 32 chunks, and the groups before it.
fn prefix_s(sb: u32, i: u32, k1: u32) -> f32 {
    let ch = i / k1;
    let gi = ch / 32u;
    var acc = 0.0;
    for (var g = 0u; g < gi; g++) { acc += G[g]; }
    return W[sb + i] + T1[ch] + acc;
}

// A terminal's values for the traverser's hands (fast.rs's sweep in f32): the opponent's reach row into workgroup
// memory, prefix sums of the strength-sorted row and of each card's segment, then per hand W, L and matched.
fn sweep(lc: u32, aux: u32, kind: u32, ro: Row) -> Row {
    let rb = tb * SWEEP;
    let sb = rb + MAXH;
    let cb = sb + MAXH + 1u;
    let l = lc & 0xFFFFFFu;
    let ohb = OFF_OH + tab[OFF_LOFF + (l * 2u + co) * 2u] * 2u;
    let thb = OFF_TH + tab[OFF_LOFF + (l * 2u + ct) * 2u + 1u] * 5u;
    let sgb = OFF_SEG + (l * 2u + co) * 54u;
    let ns = tab[sgb + 53u];
    let ci = OFF_COEF + (aux * 2u + ct) * 4u;
    let cf = vec4<f32>(bitcast<f32>(tab[ci]), bitcast<f32>(tab[ci + 1u]), bitcast<f32>(tab[ci + 2u]), bitcast<f32>(tab[ci + 3u]));
    if (NB == 1u) { workgroupBarrier(); }
    if (POISON == 1u) {
        // Debug (the tests): this sweep's workgroup rows start as NaN, so a read of anything this sweep did not
        // write (uninitialised or left from an earlier sweep) turns the answer into NaN.
        workgroupBarrier();
        let nan = bitcast<f32>(0x7fc00000u);
        for (var i = lid; i < SWEEP; i += TG) { W[rb + i] = nan; }
        T1[lid] = nan;
        if (lid < NG) { G[lid] = nan; }
        for (var i = lid; i < NCT; i += TG) { CT[i] = nan; }
        workgroupBarrier();
    }
    for (var q = 0u; q < HPT; q++) {
        let j = lid + q * TG;
        if (j < no) {
            let x = ro[q];
            W[rb + j] = x;
            let w0 = tab[ohb + j * 2u];
            let ps = w0 & 0xFFFFu;
            let c0 = w0 >> 16u;
            if (ps != NONE) { W[sb + ps] = x; }
            if (c0 != NONE) {
                W[cb + c0] = x;
                W[cb + (tab[ohb + j * 2u + 1u] & 0xFFFFu)] = x;
            }
        }
    }
    workgroupBarrier();
    // Chunks of the sorted row (k1 per thread) and parts of the card segments (PARTS per card): exclusive prefix within
    // each, serially, its total in T1 / CT.
    let k1 = max((ns + TG - 1u) / TG, 1u);
    {
        let a0 = min(lid * k1, ns);
        let a1 = min(a0 + k1, ns);
        var carry = 0.0;
        for (var i = a0; i < a1; i++) {
            let x = W[sb + i];
            W[sb + i] = carry;
            carry += x;
        }
        T1[lid] = carry;
    }
    for (var j = lid; j < NCT; j += TG) {
        let s = j / PARTS;
        let part = j % PARTS;
        let c0 = tab[sgb + s];
        let c1 = tab[sgb + s + 1u] - 1u;
        let pl = (c1 - c0 + PARTS - 1u) / PARTS;
        let a0 = min(c0 + part * pl, c1);
        let a1 = min(a0 + pl, c1);
        var carry = 0.0;
        for (var i = a0; i < a1; i++) {
            let x = W[cb + i];
            W[cb + i] = carry;
            carry += x;
        }
        CT[j] = carry;
    }
    workgroupBarrier();
    // The chunk totals in groups of 32 (exclusive, in place; each group's total in G); each card segment part gets the
    // parts before it, and the last part writes the segment's total into the slot after it.
    if (lid < NG) {
        let a0 = lid * 32u;
        let a1 = min(a0 + 32u, TG);
        var carry = 0.0;
        for (var i = a0; i < a1; i++) {
            let x = T1[i];
            T1[i] = carry;
            carry += x;
        }
        G[lid] = carry;
    }
    for (var j = lid; j < NCT; j += TG) {
        let s = j / PARTS;
        let part = j % PARTS;
        let c0 = tab[sgb + s];
        let c1 = tab[sgb + s + 1u] - 1u;
        let pl = (c1 - c0 + PARTS - 1u) / PARTS;
        let a0 = min(c0 + part * pl, c1);
        let a1 = min(a0 + pl, c1);
        var off = 0.0;
        for (var k = s * PARTS; k < j; k++) { off += CT[k]; }
        if (part > 0u) {
            for (var i = a0; i < a1; i++) { W[cb + i] += off; }
        }
        if (part == PARTS - 1u) { W[cb + c1] = off + CT[j]; }
    }
    workgroupBarrier();
    var total = 0.0;
    for (var g = 0u; g < NG; g++) { total += G[g]; }
    var out: Row;
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        var v = 0.0;
        if (h < nt && total != 0.0) {
            let t0 = tab[thb + h * 5u];
            let t1 = tab[thb + h * 5u + 1u];
            let t2 = tab[thb + h * 5u + 2u];
            let t3 = tab[thb + h * 5u + 3u];
            let t4 = tab[thb + h * 5u + 4u];
            let lo = t0 & 0xFFFFu;
            let hi = t0 >> 16u;
            let ena = t2 & 0xFFFFu;
            let enb = t3 >> 16u;
            let same = i32(t4 << 16u) >> 16u;
            if (kind == FOLD || lo != NONE) {
                var back = 0.0;
                if (same >= 0) { back = W[rb + u32(same)]; }
                let matched = total - W[cb + ena] - W[cb + enb] + back;
                if (kind == FOLD) {
                    v = cf.x * matched;
                } else {
                    let lta = t1 & 0xFFFFu;
                    let lea = t1 >> 16u;
                    let ltb = t2 >> 16u;
                    let leb = t3 & 0xFFFFu;
                    var wlo = total;
                    if (lo < ns) { wlo = prefix_s(sb, lo, k1); }
                    var whi = total;
                    if (hi < ns) { whi = prefix_s(sb, hi, k1); }
                    let wv = wlo - W[cb + lta] - W[cb + ltb];
                    let upto = whi - W[cb + lea] - W[cb + leb] + back;
                    v = cf.y * wv + cf.z * (matched - upto) + cf.w * matched;
                }
            }
        }
        out[q] = v;
    }
    if (NB == 2u) { tb ^= 1u; }
    return out;
}

// Regret-matching denominators of the decision at `roff` (`na` actions, `np` hands) for this thread's hands.
fn denominators(roff: u32, na: u32, np: u32) -> Row {
    var den: Row;
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        var s = 0.0;
        if (h < np) {
            for (var i = 0u; i < na; i++) { s += max(regrets[roff + i * np + h], 0.0); }
        }
        den[q] = s;
    }
    return den;
}

// The strategy of action `a` for this thread's hands, from its regrets and the denominators.
fn strategy(roff: u32, na: u32, np: u32, a: u32, den: Row) -> Row {
    var s: Row;
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        var x = 0.0;
        if (h < np) {
            let y = max(regrets[roff + a * np + h], 0.0);
            if (den[q] > 0.0) { x = y / den[q]; } else { x = 1.0 / f32(na); }
        }
        s[q] = x;
    }
    return s;
}

fn hand_of(off: u32, n: u32, h: u32) -> u32 {
    if (h < n) { return tab[OFF_HANDS + off + h]; }
    return 0xFFFFu;
}

//VISIT_BEGIN
// The walk below node v, D levels under the walk's start: the node's values for the traverser's hands (the CPU's
// `fast::walk`), updating the traverser's decisions on the way out. One function per level (WGSL has no recursion).
fn visit_D(v: u32, ro: Row, rt: Row) -> Row {
    let kp = nd(v, 0u);
    let kind = kp & 15u;
    let travdec = kind == ACTION && ((kp >> 8u) & 15u) == ct;
    // Not the traverser's decision and no opponent hand reaches it: worth 0, not walked.
    if (!travdec && kind < FOLD) {
        if (!any_reach(ro)) { return zero_row(); }
    }
    if (top && v != s0 && (kp & 0x1000u) != 0u) {
        // A unit root in the top walk: its value row from the units' pass.
        let slot = nd(v, 6u);
        var r: Row;
        for (var q = 0u; q < HPT; q++) {
            let h = lid + q * TG;
            r[q] = 0.0;
            if (h < nt) { r[q] = vrow[slot * MAXH + h]; }
        }
        return r;
    }
    if (kind >= FOLD) { return sweep(nd(v, 5u), nd(v, 7u), kind, ro); }
    let na = kp >> 16u;
    let roff = nd(v, 2u);
    let chance = kind == CHANCE;
    var np = no;
    if (travdec) { np = nt; }
    var den = zero_row();
    if (!chance) { den = denominators(roff, na, np); }
    var acc = zero_row();
    // The children's values, flat (child a's hand q at a * HPT + q). Not `array<Row, AMAX>`: NVIDIA's driver
    // 595.112.07 miscompiled the bounds-checked form of that nested private array on a river with tiny ranges
    // (river_polar: AMAX 2, HPT 1; exploitability 78.6 % of the pot against the CPU's 0.005 %; driver 580 and every
    // other adapter were right; results/gpu_wgpu_fixes_2026-12-20).
    var buf: array<f32, AMAX * HPT>;
    var ch = v + 1u;
    for (var a = 0u; a < na; a++) {
        let card = nd(ch, 5u) >> 24u;
        var ro2 = ro;
        var rt2 = rt;
        if (chance) {
            for (var q = 0u; q < HPT; q++) {
                let h = lid + q * TG;
                if (holds(hand_of(toff, nt, h), card)) { rt2[q] = 0.0; }
                if (holds(hand_of(ooff, no, h), card)) { ro2[q] = 0.0; }
            }
        } else {
            let s = strategy(roff, na, np, a, den);
            for (var q = 0u; q < HPT; q++) {
                if (travdec) { rt2[q] = rt[q] * s[q]; } else { ro2[q] = ro[q] * s[q]; }
            }
        }
        var cv = visit_D1(ch, ro2, rt2);
        // A reduced tree: each hand takes its orbit representative's value under the swaps this board keeps, so the
        // strategy stays symmetric (`subtree_plan::orbit_table`). Uniform: the mask is the node's.
        let sm = nd(v, 5u) & 63u;
        if (MRSIZE > 1u && travdec && sm != 0u) {
            workgroupBarrier();
            for (var q = 0u; q < HPT; q++) {
                let h = lid + q * TG;
                if (h < nt) { MR[h] = cv[q]; }
            }
            workgroupBarrier();
            let ob = OFF_ORB + (ct * 64u + sm) * MAXH;
            for (var q = 0u; q < HPT; q++) {
                let h = lid + q * TG;
                if (h < nt) { cv[q] = MR[tab[ob + h]]; }
            }
        }
        if (travdec) {
            for (var q = 0u; q < HPT; q++) { buf[a * HPT + q] = cv[q]; }
        } else {
            for (var q = 0u; q < HPT; q++) {
                var x = cv[q];
                // A chance node: the CPU zeroes the rows of our hands that hold the card dealt, then sums.
                if (chance && holds(hand_of(toff, nt, lid + q * TG), card)) { x = 0.0; }
                if (a == 0u) { acc[q] = x; } else { acc[q] = acc[q] + x; }
            }
        }
        // The cards a reduced tree left out whose representative is this child: its values with the traverser's
        // hands' suits swapped (the CPU's `chance_sum` mirrors), through workgroup memory. Uniform: every thread reads
        // the same list.
        let ml = nd(v, 5u) & 0xFFFFFFu;
        if (MRSIZE > 1u && chance && ml != 0u) {
            let ms = OFF_MIR + ml - 1u;
            let mc = tab[ms];
            for (var j = 0u; j < mc; j++) {
                let e = tab[ms + 1u + j];
                if ((e & 255u) != a) { continue; }
                let pb = OFF_PERM + (ct * 6u + ((e >> 8u) & 255u)) * MAXH;
                let mcard = e >> 16u;
                workgroupBarrier();
                for (var q = 0u; q < HPT; q++) {
                    let h = lid + q * TG;
                    if (h < nt) { MR[h] = cv[q]; }
                }
                workgroupBarrier();
                for (var q = 0u; q < HPT; q++) {
                    let h = lid + q * TG;
                    if (h < nt && !holds(hand_of(toff, nt, h), mcard)) { acc[q] = acc[q] + MR[tab[pb + h]]; }
                }
            }
        }
        ch += nd(ch, 4u);
    }
    if (chance) {
        let wgt = bitcast<f32>(nd(v, 7u));
        for (var q = 0u; q < HPT; q++) { acc[q] *= wgt; }
        return acc;
    }
    if (!travdec) { return acc; }
    // The traverser's decision: the node's value from the children's values, then the update.
    var val: Row;
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        val[q] = 0.0;
        if (h >= np) { continue; }
        var vv = 0.0;
        for (var k = 0u; k < na; k++) {
            let x = regrets[roff + k * np + h];
            var s = 1.0 / f32(na);
            if (den[q] > 0.0) { s = max(x, 0.0) / den[q]; }
            if (k == 0u) { vv = buf[k * HPT + q] * s; } else { vv = vv + buf[k * HPT + q] * s; }
        }
        for (var k = 0u; k < na; k++) {
            let e = roff + k * np + h;
            let x = regrets[e];
            var f = p.neg;
            if (x > 0.0) { f = p.pos; }
            if (LI == 1u) {
                regrets[e] = max(x * f + (buf[k * HPT + q] - vv), 0.0);
            } else {
                var s = 1.0 / f32(na);
                if (den[q] > 0.0) { s = max(x, 0.0) / den[q]; }
                regrets[e] = x * f + (buf[k * HPT + q] - vv);
                ssum[e] = ssum[e] * p.gamma + s * rt[q];
            }
        }
        val[q] = vv;
    }
    return val;
}
//VISIT_END

@compute @workgroup_size(TG)
fn walk(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    lid = li;
    OFF_NODES = tab[0];
    OFF_TOPT = tab[1];
    OFF_HANDS = tab[2];
    OFF_WEIGHTS = tab[3];
    OFF_OH = tab[4];
    OFF_TH = tab[5];
    OFF_LOFF = tab[6];
    OFF_SEG = tab[7];
    OFF_UNITS = tab[8];
    OFF_COEF = tab[9];
    OFF_MIR = tab[10];
    OFF_PERM = tab[11];
    OFF_ORB = tab[12];
    ct = p.trav;
    co = 1u - ct;
    if (ct == 0u) { nt = p.n0; no = p.n1; toff = 0u; ooff = p.n0; } else { nt = p.n1; no = p.n0; toff = p.n0; ooff = 0u; }
    top = p.top != 0u;
    tb = 0u;
    fk = 0u;
    // Workgroup memory is not zero-initialised (the pipeline skips it): the reach flags start cleared, published by a
    // barrier before the first `any_reach`. Every other workgroup array is written before it is read.
    if (lid == 0u) {
        atomicStore(&flags[0], 0u);
        atomicStore(&flags[1], 0u);
        atomicStore(&flags[2], 0u);
    }
    workgroupBarrier();
    if (top) { tbase = OFF_TOPT; s0 = 0u; } else { tbase = OFF_NODES; s0 = tab[OFF_UNITS + wg.x]; }
    let du = nd(s0, 3u) & 0xFFFFu;
    let slot = nd(s0, 6u);
    // The root's reaches: the ranges.
    var ro: Row;
    var rt: Row;
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        rt[q] = 0.0;
        ro[q] = 0.0;
        if (h < nt) { rt[q] = bitcast<f32>(tab[OFF_WEIGHTS + toff + h]); }
        if (h < no) { ro[q] = bitcast<f32>(tab[OFF_WEIGHTS + ooff + h]); }
    }
    // A unit: the reaches along the path from the root (the CPU's rule: a node above that is not the traverser's
    // decision and that no opponent hand reaches stops the walk, and the unit is worth 0).
    var cut = false;
    if (!top && du > 0u) {
        var path: array<u32, DMAX>;
        var x = s0;
        for (var i = du; i > 0u; i--) {
            path[i] = x;
            x = tab[OFF_NODES + x * 8u + 1u];
        }
        path[0] = 0u;
        for (var i = 0u; i < du; i++) {
            let an = OFF_NODES + path[i] * 8u;
            let akp = tab[an];
            let ak = akp & 15u;
            let atrav = ak == ACTION && ((akp >> 8u) & 15u) == ct;
            if (!atrav) {
                if (!any_reach(ro)) { cut = true; break; }
            }
            let cn = OFF_NODES + path[i + 1u] * 8u;
            let e = tab[cn + 3u] >> 16u;
            if (ak == ACTION) {
                let na = akp >> 16u;
                let roff = tab[an + 2u];
                var np = no;
                if (atrav) { np = nt; }
                let s = strategy(roff, na, np, e, denominators(roff, na, np));
                for (var q = 0u; q < HPT; q++) {
                    if (atrav) { rt[q] *= s[q]; } else { ro[q] *= s[q]; }
                }
            } else {
                let card = tab[cn + 5u] >> 24u;
                for (var q = 0u; q < HPT; q++) {
                    let h = lid + q * TG;
                    if (holds(hand_of(toff, nt, h), card)) { rt[q] = 0.0; }
                    if (holds(hand_of(ooff, no, h), card)) { ro[q] = 0.0; }
                }
            }
        }
    }
    var val = zero_row();
    if (!cut) { val = visit_0(s0, ro, rt); }
    for (var q = 0u; q < HPT; q++) {
        let h = lid + q * TG;
        if (h < nt) { vrow[slot * MAXH + h] = val[q]; }
    }
}
