//! The host-side proof that every index a subtree kernel computes from a plan is in range (audit 2026-12-22, E1), in
//! the CubeCL kernel's encodings (`gpu_cubecl`; the native Metal kernel reads the same plan): the condition of CubeCL's
//! launches, checked and unchecked: 0.11.4 checks no index with either on SPIR-V and CUDA (measured,
//! results/no_wgsl_2026-12-24). So every plan passes [`check`] first, once per plan (host time is linear in the tables, a
//! few ms on a turn), and a plan that fails is refused.
//!
//! The WGSL kernel's `shader_bounds` (gpu_wgpu.rs, retired with that kernel) extended to what only CubeCL reads: the
//! compact storage's 8-bit rows (`lo8` / `lt8`, the byte offsets), the 16-bit rows (one word per entry, both scales),
//! exact bunching (the board matrices and strengths), node locks, the walk's levels (a subtree deeper than
//! `Shape::levels` would be worth 0 without any out-of-range index: checked too, as a wrong answer is the same harm),
//! and a reduced tree's twin tables (`orb`, `perm`, `mir`; [`mirrors`], the WGSL kernel's `mirror_bounds`, 2026-12-22).
//! The native Metal kernel (gpu_subtree) runs the same check (`Limits::metal_layout`) before it makes any buffer, for
//! every plan, reduced trees included since 2026-12-22 (it had skipped plans with `orb` / `mir` entries).
//!
//! What holds by the constants alone (`with_variant`): a thread's hands `lid + q * tg < tg * hpt`, workgroup arrays
//! (`w` of `nb * sweep`, `t1` of `tg`, `g` of `ng`, `ctot` of `nct`, `flags` of 3, `red` of 4, `tn` / `cf` read only
//! when the unit fits `ncap`, the prefetched rows `li < wrows`), private arrays (`codes`, `buf`, `sb` of `amax * hpt`
//! entries, read for `a < na <= amax`), the sweep's chunks (`i < ns`, chunk `< tg`, group `< ng`).

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use super::{
    BunchingTables, GNode, Plan, ACTION, CHANCE, FOLD, LEAVES, LOCK, NONE, PERM_ROWS, R8, SHOW, UNIT_ROOT,
};

/// The kernel's launch shape, as far as the check needs it (CubeCL: its `Shape`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// Threads per workgroup and hands per thread.
    pub tg: usize,
    pub hpt: usize,
    /// The hands' row length (`Plan::maxh`), the most actions, the path array's length, the levels a walk descends.
    pub maxh: usize,
    pub amax: usize,
    pub dmax: usize,
    pub levels: usize,
    /// Last-iterate mode, 8-bit rows, 16-bit rows, exact bunching, node locks: what the kernel was built for.
    pub li: bool,
    pub r8: bool,
    pub r16: bool,
    pub bx: bool,
    /// Marginal bunching (`Plan::mq`, bound where `Lens::bmat` counts).
    pub mq: bool,
    pub locks: bool,
    /// The native Metal kernel's buffers (gpu_subtree): 8-bit rows one i16 per element (`roff` in i16s, `Lens::fp8`
    /// their count), 16-bit rows in separate i16 / u16 arrays of `fp16_len` (`Lens::fp8`) with one regret and one sum
    /// scale per row (`Lens::sc8` the length of each). Else CubeCL's: u32 words (two i16s each; 16-bit rows one word
    /// per entry) and both 16-bit scales of a row side by side.
    pub metal_layout: bool,
}

/// The lengths of the buffers a launch binds, in their elements (u32 words, floats).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lens {
    pub regrets: usize,
    pub ssum: usize,
    pub vrow: usize,
    /// u32 words: 8-bit rows two 16-bit words (four codes) each, 16-bit rows one entry (regret and sum) each.
    pub fp8: usize,
    pub sc8: usize,
    pub bmat: usize,
}

/// Every index the kernel computes from `plan` (with `bun`, the shape `s`, the buffers `lens`) is in range: the
/// condition of the unchecked launch. The error names the first violation.
pub(crate) fn check(plan: &Plan, s: &Limits, bun: Option<&BunchingTables>, lens: Lens) -> Result<(), Error> {
    let fail = |what: String| Err(err!("the subtree kernel's bounds: {what}"));
    let maxh = plan.maxh;
    let n = [plan.n[0] as usize, plan.n[1] as usize];
    let cl = 2 * maxh + 52;
    // The shape against the plan.
    if n[0] > maxh || n[1] > maxh || maxh > s.tg * s.hpt || s.maxh != maxh || plan.hands.len() < n[0] + n[1] || plan.weights.len() < n[0] + n[1] {
        return fail(format!("hands {n:?}, maxh {maxh} (shape {}), {} x {} threads, {} hands, {} weights", s.maxh, s.tg, s.hpt, plan.hands.len(), plan.weights.len()));
    }
    if s.amax < plan.amax || s.dmax < plan.depth + 2 || s.li != plan.li {
        return fail(format!("shape {s:?} for amax {}, depth {}, li {}", plan.amax, plan.depth, plan.li));
    }
    if lens.vrow < plan.slots as usize * maxh || lens.ssum < if plan.li { 0 } else { plan.entries } || lens.regrets < plan.entries {
        return fail(format!("buffers {lens:?} for {} slots x {maxh}, {} entries", plan.slots, plan.entries));
    }
    // CubeCL's kernel computes its indices in u32, an 8-bit row's in bytes: a product past 2^32 would wrap into range.
    if !s.metal_layout {
        let rows = if s.r8 { 4 * lens.fp8 } else { lens.fp8 };
        for (what, end) in [("value rows", lens.vrow), ("packed rows", rows), ("bunching weights", lens.bmat)] {
            super::index32(what, end)?;
        }
    }
    // A reduced (suit-isomorphic) tree's tables: `mirrors` below.
    mirrors(plan)?;
    if s.r8 && s.r16 {
        return fail("8-bit and 16-bit rows in one tree".into());
    }
    // The last iterate's update writes f32 or 8-bit rows only (`close`): a 16-bit row's entries would be read as f32 places.
    if s.li && s.r16 {
        return fail("16-bit rows in the last-iterate mode".into());
    }
    // A 16-bit tree: the kernel reads every decision as a 16-bit row (`keep_of`), so every decision must be one.
    if s.r16 && plan.act_r8.iter().any(|&i| i == u32::MAX) {
        return fail("a 16-bit tree with a decision that is not a 16-bit row".into());
    }
    let pair = if s.metal_layout { 1 } else { 2 };
    if s.r16 && (lens.sc8 < pair * plan.sc16.len() || plan.ss16.len() != plan.sc16.len() || lens.fp8 < plan.fp16_len) {
        return fail(format!("16-bit scales {} / {} in {} floats, {} words in {}", plan.sc16.len(), plan.ss16.len(), lens.sc8, plan.fp16_len, lens.fp8));
    }
    if s.bx != bun.is_some() {
        return fail("exact bunching's tables and the shape disagree".into());
    }
    if s.mq != !plan.mq.is_empty() || (s.mq && s.bx) || (s.mq && lens.bmat < plan.mq.len()) {
        return fail(format!("marginal bunching's {} weights in a buffer of {}, shape {s:?}", plan.mq.len(), lens.bmat));
    }
    // Layouts (`load_lay`, `sweep`): as the WGSL kernel's.
    let nl = plan.loff.len() / 4;
    if nl == 0 || plan.seg.len() < nl * 2 * 54 {
        return fail(format!("{} segment words for {nl} layouts", plan.seg.len()));
    }
    if plan.ulay.len() != plan.units.len() || plan.ulay.iter().any(|&l| l as usize >= nl) {
        return fail(format!("{} unit layouts for {} units, or one >= {nl}", plan.ulay.len(), plan.units.len()));
    }
    let tables: [(&str, &[GNode]); 2] = [("nodes", &plan.nodes), ("top", if plan.single { &[] } else { &plan.topt })];
    let (mut by_fold, mut by_show) = (vec![false; nl], vec![false; nl]);
    for (name, t) in tables {
        for (v, g) in t.iter().enumerate() {
            let at = || format!("{name} node {v}");
            if name == "top" && v > 0 && g.kp & UNIT_ROOT != 0 {
                // A leaf of the top walk: its value row from the units' pass (`aux` its ordinal, `li < wrows` checked in
                // the kernel).
                if g.vslot >= plan.slots {
                    return fail(format!("{}: value slot {} of {}", at(), g.vslot, plan.slots));
                }
                // The node cache copies a terminal's coefficients, a leaf's too (its `aux` is the ordinal).
                if g.kp & 15 >= FOLD && 2 * g.aux as usize + 1 >= plan.coefs.len() {
                    return fail(format!("{}: coefficients {} of {}", at(), g.aux, plan.coefs.len()));
                }
                continue;
            }
            let kind = g.kp & 15;
            let na = (g.kp >> 16) as usize;
            if g.kp & LEAVES != 0 {
                // `card_leaves`: the children are the next `na` records, each a leaf, their value rows consecutive.
                let leaf = |i: usize| t.get(v + 1 + i).is_some_and(|c| c.kp & UNIT_ROOT != 0 && c.size == 1 && c.vslot == t[v + 1].vslot + i as u32);
                if name != "top" || kind != CHANCE || na == 0 || !(0..na).all(leaf) {
                    return fail(format!("{}: a node marked as cards over {na} leaves that is not", at()));
                }
            }
            match kind {
                ACTION | CHANCE => {
                    if kind == ACTION {
                        decision(plan, s, g, na, n, lens).context(format_args!("the subtree kernel's bounds: {}", at()))?;
                    }
                    // `keep_of` reads a row's scale for the bit, whatever the node.
                    if kind == CHANCE && g.kp & R8 != 0 {
                        return fail(format!("{}: a chance node with an 8-bit row", at()));
                    }
                    // `flat` opens a node before it asks for its children, and keeps each level's state in arrays indexed by
                    // the depth below the start: a node has children, and each is one level below it.
                    if na == 0 {
                        return fail(format!("{}: no children", at()));
                    }
                    let end = v + g.size as usize;
                    let mut ch = v + 1;
                    for _ in 0..na {
                        if ch >= end.min(t.len()) || t[ch].size == 0 {
                            return fail(format!("{}: a child at {ch} outside its subtree (end {end}, table {})", at(), t.len()));
                        }
                        if t[ch].de & 0xFFFF != (g.de & 0xFFFF) + 1 {
                            return fail(format!("{}: depth {}, its child at {ch} {}", at(), g.de & 0xFFFF, t[ch].de & 0xFFFF));
                        }
                        ch += t[ch].size as usize;
                    }
                    // The node cache holds a unit's own records only.
                    if ch > end {
                        return fail(format!("{}: its children end at {ch}, after it ({end})", at()));
                    }
                }
                FOLD | SHOW => {
                    let l = (g.lc & 0xFF_FFFF) as usize;
                    if l >= nl || 2 * g.aux as usize + 1 >= plan.coefs.len() {
                        return fail(format!("{}: layout {l} of {nl}, coefficients {} of {}", at(), g.aux, plan.coefs.len()));
                    }
                    if s.mq && g.roff as usize + n[0] + n[1] > plan.mq.len() {
                        return fail(format!("{}: bunching weights at {} of {}", at(), g.roff, plan.mq.len()));
                    }
                    if let Some(b) = bun {
                        // `sweep_bx`: the board's matrix (both orientations) and, at a showdown, the layout's strengths.
                        let nn = n[0] * n[1];
                        let mat = g.roff as usize;
                        if (mat + 1) * 2 * nn > lens.bmat || (kind == SHOW && (l + 1) * (n[0] + n[1]) > b.strength.len()) {
                            return fail(format!("{}: board matrix {mat} ({} floats), layout {l} strengths ({} words)", at(), lens.bmat, b.strength.len()));
                        }
                    }
                    if kind == FOLD { by_fold[l] = true } else { by_show[l] = true }
                }
                _ => return fail(format!("{}: kind {kind}", at())),
            }
        }
    }
    // The walks' starts: every unit and the top tree's root; their subtrees inside the table (the cache's copy), the
    // path from the root (`path[0..=du]`, DMAX = depth + 2), and the levels (`Shape::levels`).
    let rel_depth = |t: &[GNode], v: usize| -> usize {
        let d0 = t[v].de & 0xFFFF;
        t[v..(v + t[v].size as usize).min(t.len())].iter().map(|g| (g.de & 0xFFFF).saturating_sub(d0) as usize).max().unwrap_or(0)
    };
    let nodes = &plan.nodes;
    if !plan.single {
        let top = &plan.topt;
        // The passes run every upper walk once, in order; the last is the tree's root alone.
        let end = plan.passes.iter().try_fold(0, |at, &(a, b)| (a == at && b > a).then_some(b));
        if plan.tops.is_empty() || end != Some(plan.tops.len() as u32) || plan.passes.last().is_none_or(|p| p.1 - p.0 != 1) {
            return fail(format!("{} upper walks in passes {:?}", plan.tops.len(), plan.passes));
        }
        if plan.tops.last().is_none_or(|&t| top.get(t as usize).is_none_or(|g| g.de & 0xFFFF != 0)) {
            return fail("the last upper walk is not the tree's root".into());
        }
        for &t in &plan.tops {
            let t = t as usize;
            if t >= top.len() || top[t].vslot >= plan.slots || t + top[t].size as usize > top.len() {
                return fail(format!("the upper walk at {t} of {} nodes", top.len()));
            }
            if rel_depth(top, t) >= s.levels {
                return fail(format!("the upper walk at {t} is {} levels deep, the kernel walks {}", rel_depth(top, t) + 1, s.levels));
            }
            // The kernel opens the root whatever its leaf bit says, but the loop above skipped a leaf's children.
            if top[t].kp & UNIT_ROOT != 0 {
                return fail(format!("the upper walk at {t} starts at a leaf"));
            }
            // A walk below the root reads the reaches along its path, as a unit does (checked below): the path's length is
            // this record's depth, its nodes the whole tree's from the node named here.
            if top[t].de & 0xFFFF != 0 && nodes.get(top[t].parent as usize).is_none_or(|g| g.de & 0xFFFF != top[t].de & 0xFFFF) {
                return fail(format!("the upper walk at {t}, depth {}: node {} of {}", top[t].de & 0xFFFF, top[t].parent, nodes.len()));
            }
        }
    }
    if plan.units.is_empty() {
        return fail("no units".into());
    }
    let below_root = plan.tops.iter().map(|&t| &plan.topt[t as usize]).filter(|g| g.de & 0xFFFF != 0).map(|g| g.parent);
    let starts = plan.units.iter().map(|&u| (u, true)).chain(below_root.map(|v| (v, false)));
    for (u, unit) in starts {
        let u = u as usize;
        let Some(g) = nodes.get(u) else { return fail(format!("unit {u} of {} nodes", nodes.len())) };
        let du = (g.de & 0xFFFF) as usize;
        if g.vslot >= plan.slots || du >= s.dmax || u + g.size as usize > nodes.len() {
            return fail(format!("unit {u}: value slot {} of {}, depth {du} (path of {}), size {}", g.vslot, plan.slots, s.dmax, g.size));
        }
        if unit && rel_depth(nodes, u) >= s.levels {
            return fail(format!("unit {u} is {} levels deep, the kernel walks {}", rel_depth(nodes, u) + 1, s.levels));
        }
        let mut path = vec![0usize; du + 1];
        let mut x = u;
        for i in (1..=du).rev() {
            if x >= nodes.len() {
                return fail(format!("unit {u}: the path leaves the table at {x}"));
            }
            path[i] = x;
            x = nodes[x].parent as usize;
        }
        for i in 0..du {
            let (a, c) = (&nodes[path[i]], &nodes[path[i + 1]]);
            if a.kp & 15 == ACTION && (c.de >> 16) >= a.kp >> 16 {
                return fail(format!("unit {u}: edge {} of {} actions", c.de >> 16, a.kp >> 16));
            }
        }
    }
    for l in 0..nl {
        for c in 0..2 {
            let sg = &plan.seg[(l * 2 + c) * 54..(l * 2 + c) * 54 + 54];
            let ns = sg[53] as usize;
            if ns > maxh || (0..52).any(|k| sg[k] >= sg[k + 1]) || sg[52] as usize > cl {
                return fail(format!("layout {l} player {c}: segments {sg:?} (maxh {maxh})"));
            }
            let (o, t) = (plan.loff[(l * 2 + c) * 2] as usize, plan.loff[(l * 2 + c) * 2 + 1] as usize);
            if o + n[c] > plan.oh.len() || t + n[c] > plan.th.len() {
                return fail(format!("layout {l} player {c}: oh {o} + {} of {}, th {t} of {}", n[c], plan.oh.len(), plan.th.len()));
            }
            for (j, e) in plan.oh[o..o + n[c]].iter().enumerate() {
                if (e.ps != NONE && e.ps as usize >= ns) || (e.c0 != NONE && (e.c0 as usize >= cl || e.c1 as usize >= cl)) {
                    return fail(format!("layout {l} player {c} hand {j}: {e:?} (ns {ns})"));
                }
            }
            for (h, e) in plan.th[t..t + n[c]].iter().enumerate() {
                let show = by_show[l] && e.lo != NONE;
                if !(by_fold[l] || show) {
                    continue;
                }
                let mut places = vec![e.ena, e.enb];
                if show {
                    places.extend([e.lta, e.lea, e.ltb, e.leb]);
                }
                if places.iter().any(|&x| x as usize >= cl) || (e.same >= 0 && e.same as usize >= maxh) {
                    return fail(format!("layout {l} player {c} hand {h}: {e:?}"));
                }
            }
        }
    }
    Ok(())
}

/// A decision's rows as `keep_of`, `den_of` / `strat_of`, the update and the encoders read and write them.
fn decision(plan: &Plan, s: &Limits, g: &GNode, na: usize, n: [usize; 2], lens: Lens) -> Result<(), Error> {
    let p = ((g.kp >> 8) & 15) as usize;
    if p > 1 || na == 0 || na > plan.amax {
        return Err(err!("player {p}, {na} actions (amax {})", plan.amax));
    }
    let np = n[p];
    let (roff, aux) = (g.roff as usize, g.aux as usize);
    if g.kp & R8 != 0 {
        // An 8-bit row: byte `2 roff + a k + j` (j < k kept hands) of the word array, its scale and kept-hands table.
        if !s.r8 || aux >= plan.sc8.len() || aux >= plan.lo8.len() || aux >= lens.sc8 {
            return Err(err!("8-bit row {aux} of {} scales (shape r8 {})", plan.sc8.len(), s.r8));
        }
        let lo = plan.lo8[aux];
        let k = if lo == u32::MAX {
            np
        } else {
            let lo = lo as usize;
            let Some(&k) = plan.lt8.get(lo) else { return Err(err!("kept-hands table {lo} of {}", plan.lt8.len())) };
            let idx = plan.lt8.get(lo + 1..lo + 1 + np).ok_or_else(|| err!("kept-hands table {lo} + {np} of {}", plan.lt8.len()))?;
            if k as usize > np || idx.iter().any(|&j| j != u32::MAX && j >= k) {
                return Err(err!("kept-hands table {lo}: {k} kept of {np}, or an index >= {k}"));
            }
            k as usize
        };
        let words16 = if s.metal_layout { lens.fp8 } else { 2 * lens.fp8 };
        if roff + (na * k).div_ceil(2) > words16 {
            return Err(err!("8-bit row at word {roff}: {na} x {k} codes past {} words", lens.fp8));
        }
        if g.kp & LOCK != 0 {
            return Err("a lock on an 8-bit row".into());
        }
        return Ok(());
    }
    if s.r16 {
        // A 16-bit row: one word per entry, both scales at `2 aux`, `2 aux + 1`.
        if aux >= plan.sc16.len() || roff + na * np > lens.fp8.min(plan.fp16_len) {
            return Err(err!("16-bit row {aux} of {} at {roff} + {na} x {np} of {} words", plan.sc16.len(), plan.fp16_len));
        }
        if g.kp & LOCK != 0 {
            return Err("a lock on a 16-bit row".into());
        }
        return Ok(());
    }
    if roff + na * np > lens.regrets || (!plan.li && roff + na * np > lens.ssum) {
        return Err(err!("row {roff} + {na} x {np} of {} entries ({} sums)", lens.regrets, lens.ssum));
    }
    if g.kp & LOCK != 0 && (!s.locks || aux + np * (1 + na) > plan.lk.len()) {
        return Err(err!("lock entry {aux} + {np} x {} of {} (shape locks {})", 1 + na, plan.lk.len(), s.locks));
    }
    Ok(())
}

/// A reduced tree's twin reads (CubeCL's `Shape::mr`, the retired WGSL kernel's `MRSIZE > 1`; 2026-12-22): a decision
/// whose orbit mask `lc & 63` != 0 reads `orb[(ct * 64 + mask) * maxh + h]` (ct < 2, h < maxh), each entry a workgroup
/// row index < maxh, and a hand's first twin one of the player's hands (the 16-bit encoders round at its place); a chance node's list `lc & 0xFF_FFFF` != 0 reads `mir[ml - 1]` = count and `mir[ml .. ml + count]`,
/// each entry's suit pair `(e >> 8) & 255` < `PERM_ROWS` (7: the six swaps and a dead-card river's identity) picks
/// `perm[(ct * PERM_ROWS + pair) * maxh + h]`, each entry < maxh, and its card
/// `e >> 16` < 52. A full tree (no `orb`, no `mir`) reads none of them.
fn mirrors(plan: &Plan) -> Result<(), Error> {
    if plan.orb.is_empty() && plan.mir.is_empty() {
        return Ok(());
    }
    let maxh = plan.maxh;
    let fail = |what: String| Err(err!("the subtree kernel's bounds: {what}"));
    let perm_ok =
        plan.perm.len() >= 2 * PERM_ROWS * maxh && plan.perm.iter().all(|&x| (x as usize) < maxh);
    let twins = |(i, &x): (usize, &u32)| {
        let (n, h) = (plan.n[i / (64 * maxh)] as usize, i % maxh);
        (x as usize) < if h < n { n } else { maxh }
    };
    let orb_ok = plan.orb.len() >= 2 * 64 * maxh && plan.orb[..2 * 64 * maxh].iter().enumerate().all(twins);
    let tables: [(&str, &[GNode]); 2] = [("nodes", &plan.nodes), ("top", if plan.single { &[] } else { &plan.topt })];
    for (name, t) in tables {
        for (v, g) in t.iter().enumerate() {
            if name == "top" && v > 0 && g.kp & UNIT_ROOT != 0 {
                continue;
            }
            match g.kp & 15 {
                ACTION if g.lc & 63 != 0 && !orb_ok => {
                    return fail(format!("{name} node {v}: orbit mask {} with orb of {} entries for maxh {maxh}, or an entry that is no hand", g.lc & 63, plan.orb.len()));
                }
                CHANCE if g.lc & 0xFF_FFFF != 0 => {
                    let ms = (g.lc & 0xFF_FFFF) as usize - 1;
                    let Some(&mc) = plan.mir.get(ms) else { return fail(format!("{name} node {v}: mirror list {ms} of {}", plan.mir.len())) };
                    let Some(list) = plan.mir.get(ms + 1..ms + 1 + mc as usize) else {
                        return fail(format!("{name} node {v}: mirror list {ms} (+{mc}) of {}", plan.mir.len()));
                    };
                    if let Some(e) = list
                        .iter()
                        .find(|&&e| (e >> 8) & 255 >= PERM_ROWS as u32 || e >> 16 >= 52)
                    {
                        return fail(format!("{name} node {v}: mirror entry {e:#x} (suit pair >= {PERM_ROWS} or card >= 52)"));
                    }
                    if !list.is_empty() && !perm_ok {
                        return fail(format!("{name} node {v}: perm of {} entries for maxh {maxh}, or an entry >= maxh", plan.perm.len()));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
