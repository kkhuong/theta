//! The host-side proof that every index the 3-way kernels compute from a plan is in range (2026-12-24, the review of
//! results/gpu_speed_2026-12-24), as `subtree_plan::bounds` is for the 2-way kernel. CubeCL 0.11.4 inserts no bounds checks
//! on its CUDA runtime, nor in the SPIR-V it makes for Vulkan, so an index out of range there is an illegal address or
//! silent damage. On every runtime a plan that fails is refused with the reason and the CPU solves the game. Linear in the
//! tables, once a solve.
//!
//! What holds by the constants alone: workgroup arrays (`ab`: 159 totals of at most 2 floats in 320; `cs`: 3 x 32 or 2 x 32
//! chunks; `pairs`: 212 totals and 2 x 32 chunks), local arrays (classes 0 to 2, cards of 3), the lanes (156 + 96), a terminal table's slot (a launch has at most
//! `slots` cubes: `Dispatch::slots`, `down_and_up`), `down`'s clamp of a cube past the grid's end.

use super::plan::{Plan3, ACTION, CHANCE, NO16, NONE, TERM};

/// The buffers only this backend has, and the lengths it gives the ones it sizes itself.
pub(super) struct Own<'a> {
    /// [`super::rank_table`]'s table, bases and strengths.
    pub rank: &'a [u32],
    pub rank_base: &'a [u32],
    pub gstr: &'a [u32],
    pub slots: usize,
    /// Floats of the terminal tables; of one value row (`row`, `marks`).
    pub tab: usize,
    pub row: usize,
    /// Terminals of one `pairs` launch at most.
    pub pair_slots: usize,
    /// Floats of the regrets, of the sums.
    pub regrets: usize,
    pub ssum: usize,
}

/// Every index `rm`, `avg`, `down`, `term`, `term2` and `up` compute from `p` is in range, `tie` and `pairs`. The error names the first
/// violation.
pub(super) fn check(p: &Plan3, own: &Own) -> Result<(), String> {
    let fail = |what: String| Err(format!("the 3-way kernel's bounds: {what}"));
    let nodes = p.nodes as usize;
    let n = p.n.map(|x| x as usize);
    let maxn = p.maxn as usize;
    let hands: usize = n.iter().sum();
    let per_node = [p.kind.len(), p.player.len(), p.par.len(), p.edge.len(), p.fc.len(), p.nch.len(), p.soff.len(), p.vs.len(), p.cf.len()];
    if nodes == 0 || per_node.iter().any(|&l| l < nodes) || p.rr.len() < 3 * nodes || p.nzi.len() < 3 * nodes || p.ioff.len() < nodes + 1 {
        return fail(format!("{nodes} nodes, tables of {per_node:?}, rows {}, flags {}, twins {}", p.rr.len(), p.nzi.len(), p.ioff.len()));
    }
    if n.iter().any(|&x| x == 0 || x > maxn) || maxn > 1326 || own.row < maxn {
        return fail(format!("hands {n:?}, rows of {maxn}, a row buffer of {}", own.row));
    }
    if own.regrets < p.state_len as usize || (p.sums && own.ssum < p.state_len as usize) {
        return fail(format!("{} regrets and {} sums for {} entries", own.regrets, own.ssum, p.state_len));
    }
    // The hands: combos, their cards, each player's index of a combo; the suit swaps.
    if p.hcombo.len() < hands || p.hcombo.iter().any(|&c| c as usize >= 1326) || p.cc.len() < 1326 || p.cidx.len() < 3 * 1326 {
        return fail(format!("{} hands' combos for {hands}, or one of 1326 or more", p.hcombo.len()));
    }
    if p.cc.iter().any(|&c| c & 0xFF >= 52 || c >> 8 >= 52 || c & 0xFF >= c >> 8) {
        return fail("a combo with a card of 52 or more, or out of order".into());
    }
    for (q, &nq) in n.iter().enumerate() {
        if p.cidx[q * 1326..(q + 1) * 1326].iter().any(|&h| h != NO16 && h as usize >= nq) {
            return fail(format!("player {q}: a combo's hand of {} or more", nq));
        }
        let perm = p.perm.get(q * 6 * maxn..(q + 1) * 6 * maxn);
        if perm.is_none_or(|t| t.iter().any(|&h| h != NONE && h as usize >= nq)) {
            return fail(format!("player {q}: a suit swap's hand of {} or more, or {} entries", nq, p.perm.len()));
        }
    }
    // The nodes. `up` reads the traverser's row of any node's children, every player in turn: rows of `maxn`.
    for v in 0..nodes {
        let kind = p.kind[v];
        let row = |q: usize, u: usize| p.rr[u * 3 + q] as u64 + n[q] as u64 <= p.reach_len && (p.nzi[u * 3 + q] as usize) < 3 * nodes;
        if !(0..3).all(|q| row(q, v)) || p.vs[v] as u64 + maxn as u64 > p.value_len {
            return fail(format!("node {v}: a reach row of {:?} past {}, or the value row {} past {}", &p.rr[v * 3..v * 3 + 3], p.reach_len, p.vs[v], p.value_len));
        }
        if v > 0 {
            let u = p.par[v] as usize;
            // `down`: the parent's strategy row of this edge, or the card dealt.
            let ok = u < v && match p.kind[u] {
                ACTION => p.edge[v] < p.nch[u],
                CHANCE => p.edge[v] < 52,
                _ => false,
            };
            if !ok {
                return fail(format!("node {v}: parent {u}, edge {}", p.edge[v]));
            }
        }
        let (f0, na) = (p.fc[v] as u64, p.nch[v] as u64);
        match kind {
            ACTION | CHANCE => {
                if na == 0 || f0 <= v as u64 || f0 + na > nodes as u64 {
                    return fail(format!("node {v}: children {f0} + {na} of {nodes}"));
                }
                if kind == ACTION {
                    let q = p.player[v] as usize;
                    if q > 2 || p.soff[v] as u64 + na * n[q] as u64 > p.state_len {
                        return fail(format!("node {v}: player {q}, row {} + {na} actions past {}", p.soff[v], p.state_len));
                    }
                } else {
                    let Some(twins) = p.iso.get(p.ioff[v] as usize..p.ioff[v + 1] as usize) else {
                        return fail(format!("node {v}: twins {}..{} of {}", p.ioff[v], p.ioff[v + 1], p.iso.len()));
                    };
                    if twins.iter().any(|&e| (e & 0xFFFF) as u64 >= na || e >> 16 >= 6) {
                        return fail(format!("node {v}: a twin of child {na} or more, or of a swap past 5"));
                    }
                }
            }
            TERM => {}
            k => return fail(format!("node {v}: kind {k}")),
        }
    }
    // The work lists: every launch's range, and what its kernel takes each entry for.
    let of = |what: &str, (a, b): (u32, u32), ok: &dyn Fn(usize) -> bool| match p.list.get(a as usize..b as usize) {
        Some(l) if l.iter().all(|&v| (v as usize) < nodes && ok(v as usize)) => Ok(()),
        _ => Err(format!("the 3-way kernel's bounds: the {what} list {a}..{b} of {}", p.list.len())),
    };
    for &r in p.down_all.iter().chain(p.down_q.iter().flatten()) {
        of("reach", r, &|v| v > 0)?;
    }
    for &r in &p.up {
        of("decision", r, &|v| p.kind[v] != TERM)?;
    }
    for &r in p.act_q.iter().chain([&p.act_all]) {
        of("strategy", r, &|v| p.kind[v] == ACTION)?;
    }
    let nctx = p.ctxs.len() / 3;
    if p.tpay.len() < p.list.len() || p.tctx.len() < p.list.len() {
        return fail(format!("{} payoffs and {} boards for a list of {}", p.tpay.len(), p.tctx.len(), p.list.len()));
    }
    for (&(a, b), &mid) in p.term.iter().zip(&p.term3) {
        if !(a..=b).contains(&mid) {
            return fail(format!("terminals {a}..{b} cut at {mid}"));
        }
    }
    for &(a, b) in p.term.iter().chain(p.fused.iter().flatten()) {
        of("terminal", (a, b), &|v| p.kind[v] == TERM)?;
        for i in a as usize..b as usize {
            if (p.tpay[i] as usize * 3 + 3) * 10 > p.utab.len() || p.tctx[i] as usize >= nctx {
                return fail(format!("terminal {}: payoff {} of {}, board {} of {nctx}", p.list[i], p.tpay[i], p.utab.len() / 30, p.tctx[i]));
            }
        }
    }
    // `tie`: decisions, each with a row of the twins' table; a hand copies from a hand of the same player. Many decisions share a row.
    let mut rows = std::collections::HashSet::new();
    for &(a, b) in p.tie_q.iter().chain([&p.tie_all]) {
        of("twins", (a, b), &|v| p.kind[v] == ACTION)?;
        for i in a as usize..b as usize {
            let (q, at) = (p.player[p.list[i] as usize] as usize, p.tpay[i] as usize);
            if rows.insert((q, at)) && p.perm.get(at..at + n[q]).is_none_or(|t| t.iter().any(|&h| h as usize >= n[q])) {
                return fail(format!("decision {}: twins of player {q} at {at} of {}, or a hand of {} or more", p.list[i], p.perm.len(), n[q]));
            }
        }
    }
    // `pairs`: terminals, their payoffs' weights, their boards; four prefix tables and four values a hand in each slot. What it reads of a
    // board is what the terminals read (below): a hand's rank row in either opponent's table, card segments, strengths of combos.
    for &(a, b) in p.pair.iter().flatten() {
        of("pair", (a, b), &|v| p.kind[v] == TERM)?;
        for i in a as usize..b as usize {
            if (p.tpay[i] as usize * 3 + 3) * super::plan::PAIR_WORDS > p.ptab.len() || p.tctx[i] as usize >= nctx {
                return fail(format!("pair terminal {}: payoff {} of {}, board {} of {nctx}", p.list[i], p.tpay[i], p.ptab.len() / (3 * super::plan::PAIR_WORDS), p.tctx[i]));
            }
        }
    }
    if p.pair_terminals() > 0 && (own.pair_slots == 0 || own.tab < own.pair_slots * super::pairs::slot_values(p.tabg, p.maxn) * p.words()) {
        return fail(format!("{} floats of tables for the pairs of {} terminals", own.tab, own.pair_slots));
    }
    // The boards' tables: strengths of every combo; each player's strength groups, card segments and rank rows.
    if p.cstr.len() < nctx * 1326 || own.rank_base.len() < 3 * nctx || own.gstr.len() < p.gstr.len() {
        return fail(format!("{} strengths, {} rank bases, {} groups for {nctx} boards", p.cstr.len(), own.rank_base.len(), own.gstr.len()));
    }
    let tabg = p.tabg as usize + 53;
    if own.tab < own.slots * tabg * 3 * p.words() {
        return fail(format!("{} floats of terminal tables for {} of {tabg} entries a kind", own.tab, own.slots));
    }
    for cx in 0..nctx {
        let mut rows = 0;
        for (q, c) in p.ctxs[cx * 3..cx * 3 + 3].iter().enumerate() {
            let at = || format!("board {cx} player {q}");
            let groups = own.gstr.get(c.goff as usize..c.goff as usize + c.ng as usize);
            let of_hand = p.hg.get(c.hgoff as usize..c.hgoff as usize + n[q]);
            let (Some(groups), Some(of_hand), Some(sego)) = (groups, of_hand, p.sego.get(c.segoff as usize..c.segoff as usize + 54)) else {
                return fail(format!("{}: {c:?}", at()));
            };
            if of_hand.iter().any(|&g| g as u32 >= c.ng) {
                return fail(format!("{}: a hand of group {} or more", at(), c.ng));
            }
            rows = groups.iter().fold(rows, |m, g| m.max((g >> 16) as usize + 1));
            if sego.windows(2).any(|w| w[0] > w[1]) || (sego[53] - sego[0]) as usize > p.tabg as usize {
                return fail(format!("{}: card segments {} to {} (at most {})", at(), sego[0], sego[53], p.tabg));
            }
            if p.seg.get(sego[0] as usize..sego[53] as usize).is_none_or(|s| s.iter().any(|&h| (h & 0xFFFF) as usize >= n[q])) {
                return fail(format!("{}: a segment's hand of {} or more, or past {}", at(), n[q], p.seg.len()));
            }
        }
        // A rank row is read by the traverser's group (any player's) in either opponent's table.
        for q in 0..3 {
            let b = own.rank_base[cx * 3 + q] as usize;
            let ok = own.rank.get(b..b + rows * 53).is_some_and(|t| t.iter().all(|&r| ((r & 0xFFFF) as usize) < tabg && ((r >> 16) as usize) < tabg));
            if !ok {
                return fail(format!("board {cx} player {q}: rank rows {b} + {rows} x 53 of {}, or a place of {tabg} or more", own.rank.len()));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;
    use crate::gpu_multiway_check as check3;

    fn own_check(p: &Plan3, slots: usize) -> Result<(), String> {
        let (rank, rank_base, gstr) = rank_table(p)?;
        let tab = slots * ((p.tabg + 53) as usize * 3).max(super::super::pairs::slot_values(p.tabg, p.maxn)) * p.words();
        let len = p.state_len as usize;
        check(p, &Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, slots, tab, pair_slots: slots, row: p.maxn as usize, regrets: len, ssum: len })
    }

    /// The pairs' tables under tournament payoffs: sound ones pass, each broken in one entry is refused.
    #[test]
    fn a_3way_pair_out_of_range_is_refused() {
        let g = crate::gpu_multiway_pays::turn_mtt().game(false);
        let sound = || plan::build_with(&g, true).unwrap();
        let p = sound();
        assert!(p.pair_terminals() > 0, "no pairs in this game");
        own_check(&p, 7).unwrap();
        type Break = fn(&mut Plan3, usize);
        let breaks: [(&str, Break); 5] = [
            ("a decision among the pairs", |p, i| p.list[i] = 0),
            ("a node", |p, i| p.list[i] = p.nodes),
            ("a payoff", |p, i| p.tpay[i] = (p.ptab.len() / 15) as u32),
            ("a board", |p, i| p.tctx[i] = (p.ctxs.len() / 3) as u32),
            ("a list's end", |p, _| p.pair[2].last_mut().unwrap().1 = p.list.len() as u32 + 1),
        ];
        for (what, f) in breaks {
            let mut p = sound();
            let i = p.pair.iter().flatten().find(|r| r.1 > r.0).unwrap().0 as usize;
            f(&mut p, i);
            let e = own_check(&p, 7);
            assert!(e.is_err(), "{what}: not refused");
            eprintln!("{what}: {}", e.unwrap_err());
        }
        // A table one float short, and no slot at all.
        let (rank, rank_base, gstr) = rank_table(&p).unwrap();
        let (tab, len) = (7 * super::super::pairs::slot_values(p.tabg, p.maxn) * p.words(), p.state_len as usize);
        let run = |tab: usize, pair_slots: usize| check(&p, &Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, slots: 1, tab, pair_slots, row: p.maxn as usize, regrets: len, ssum: len });
        run(tab, 7).unwrap();
        assert!(run(tab - 1, 7).is_err() && run(tab, 0).is_err());
    }

    /// Suit twins' tables (`tie`): sound ones pass, each broken in one entry is refused.
    #[test]
    fn a_3way_twin_out_of_range_is_refused() {
        let g = check3::turn_iso().game(false);
        let sound = || plan::build_with(&g, true).unwrap();
        let p = sound();
        assert!(p.tie_all.1 > p.tie_all.0, "no twins in this game");
        own_check(&p, 7).unwrap();
        type Break = fn(&mut Plan3, usize);
        let breaks: [(&str, Break); 4] = [
            ("a twin's hand", |p, i| { let at = p.tpay[i] as usize; p.perm[at] = p.n[p.player[p.list[i] as usize] as usize] }),
            ("a hand of no range", |p, i| { let at = p.tpay[i] as usize; p.perm[at] = plan::NONE }),
            ("a row past the table", |p, i| p.tpay[i] = p.perm.len() as u32 - 1),
            ("a terminal among the decisions", |p, i| p.list[i] = p.list[p.fused.unwrap()[1].0 as usize]),
        ];
        for (what, f) in breaks {
            let mut p = sound();
            let i = p.tie_all.0 as usize;
            f(&mut p, i);
            let e = own_check(&p, 7);
            assert!(e.is_err(), "{what}: not refused");
            eprintln!("{what}: {}", e.unwrap_err());
        }
    }

    /// Real plans pass, by depth and fused; each table broken in one entry is refused.
    #[test]
    fn a_3way_plan_with_an_index_out_of_range_is_refused() {
        let games = [check3::river_growing().game(false), check3::turn_small().game(false)];
        for g in &games {
            for fuse in [false, true] {
                own_check(&plan::build_with(g, fuse).unwrap(), 7).unwrap();
            }
        }
        type Break = fn(&mut Plan3);
        let breaks: [(&str, Break); 22] = [
            ("a value row", |p| *p.vs.last_mut().unwrap() = p.value_len as u32 - p.maxn + 1),
            ("a shorter value buffer", |p| p.value_len -= 1),
            ("a reach row", |p| p.rr[4] = p.reach_len as u32),
            ("a flag", |p| p.nzi[5] = 3 * p.nodes),
            ("a decision's row", |p| p.soff[*p.decisions.last().unwrap() as usize] += 1),
            ("a player", |p| p.player[0] = 3),
            ("children", |p| p.nch[*p.decisions.last().unwrap() as usize] = p.nodes),
            ("no children", |p| p.nch[0] = 0),
            ("an edge", |p| p.edge[1] = p.nch[0]),
            ("a parent", |p| p.par[1] = 1),
            ("a list entry", |p| { let i = p.fused.unwrap()[1].0 as usize; p.list[i] = p.nodes }),
            ("a list's end", |p| p.act_all.1 = p.list.len() as u32 + 1),
            ("a decision among the terminals", |p| { let i = p.fused.unwrap()[1].0 as usize; p.list[i] = 0 }),
            ("a payoff", |p| { let i = p.fused.unwrap()[1].0 as usize; p.tpay[i] = (p.utab.len() / 30) as u32 }),
            ("a board", |p| { let i = p.fused.unwrap()[1].0 as usize; p.tctx[i] = (p.ctxs.len() / 3) as u32 }),
            ("a hand's combo", |p| p.hcombo[0] = 1326),
            ("a combo's hand", |p| { let c = p.hcombo[0] as usize; p.cidx[c] = p.n[0] as u16 }),
            ("a card", |p| p.cc[7] = 52 << 8),
            ("a hand's group", |p| p.hg[0] = p.ctxs[0].ng as u16),
            ("a segment's hand", |p| p.seg[0] = (p.seg[0] & 0xFFFF_0000) | p.n[0]),
            ("a table too small", |p| p.tabg -= 1),
            ("a suit swap", |p| p.perm[0] = p.n[0]),
        ];
        for (what, f) in breaks {
            let mut p = plan::build_with(&games[1], true).unwrap();
            let (rank, rank_base, gstr) = rank_table(&p).unwrap();
            let (tab, len) = (7 * (p.tabg + 53) as usize * 3 * p.words(), p.state_len as usize);
            f(&mut p);
            let e = check(&p, &Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, slots: 7, tab, pair_slots: 7, row: p.maxn as usize, regrets: len, ssum: len });
            assert!(e.is_err(), "{what}: not refused");
            eprintln!("{what}: {}", e.unwrap_err());
        }
        // This backend's own tables.
        let p = plan::build_with(&games[1], true).unwrap();
        let (rank, rank_base, gstr) = rank_table(&p).unwrap();
        let (tab, len) = (7 * (p.tabg + 53) as usize * 3 * p.words(), p.state_len as usize);
        let run = |rank: &[u32], rank_base: &[u32], gstr: &[u32], tab: usize, row: usize, regrets: usize| check(&p, &Own { rank, rank_base, gstr, slots: 7, tab, pair_slots: 7, row, regrets, ssum: len });
        let row = p.maxn as usize;
        run(&rank, &rank_base, &gstr, tab, row, len).unwrap();
        assert!(run(&rank[..rank.len() - 1], &rank_base, &gstr, tab, row, len).is_err());
        assert!(run(&rank, &rank_base, &gstr, tab - 1, row, len).is_err());
        assert!(run(&rank, &rank_base, &gstr, tab, row - 1, len).is_err());
        assert!(run(&rank, &rank_base, &gstr, tab, row, len - 1).is_err());
        let mut bad = gstr.clone();
        bad[0] |= 0x7FFF << 16;
        assert!(run(&rank, &rank_base, &bad, tab, row, len).is_err());
        let mut bad = rank.clone();
        bad[0] = p.tabg + 53;
        assert!(run(&bad, &rank_base, &gstr, tab, row, len).is_err());
    }

    /// Diagnostic: what the check costs beside the set-up it is part of (`--release -- --ignored --nocapture`).
    #[test]
    #[ignore = "a timing"]
    fn bounds_cost() {
        let ms = |t: std::time::Instant| 1e3 * t.elapsed().as_secs_f64();
        for (what, spot) in [("river", check3::river_growing as fn() -> check3::Spot), ("wide river", check3::river_wide), ("turn", check3::turn_small), ("flop", check3::flop_label_small)] {
            let g = spot().game(false);
            let t = std::time::Instant::now();
            let p = plan::build(&g).unwrap();
            let plan_ms = ms(t);
            let (rank, rank_base, gstr) = rank_table(&p).unwrap();
            let (tab, len) = (7 * (p.tabg + 53) as usize * 3 * p.words(), p.state_len as usize);
            let own = Own { rank: &rank, rank_base: &rank_base, gstr: &gstr, slots: 7, tab, pair_slots: 7, row: p.maxn as usize, regrets: len, ssum: len };
            let mut v: Vec<f64> = (0..21)
                .map(|_| {
                    let t = std::time::Instant::now();
                    check(&p, &own).unwrap();
                    ms(t)
                })
                .collect();
            v.sort_by(f64::total_cmp);
            eprintln!("{what}: {} nodes, hands {:?}: check {:.3} ms (median of 21), plan {plan_ms:.2} ms", p.nodes, p.n, v[10]);
        }
    }
}
