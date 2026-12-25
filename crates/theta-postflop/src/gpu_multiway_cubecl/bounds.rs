//! The host-side proof that every index the 3-way kernels compute from a plan is in range (2026-12-24, the review of
//! results/gpu_speed_2026-12-24), as `subtree_plan::bounds` is for the 2-way kernel: the plan's tables in
//! `gpu_multiway_plan::bounds`, which native Metal shares, this backend's own here. CubeCL 0.11.4 inserts no bounds checks
//! on its CUDA runtime, nor in the SPIR-V it makes for Vulkan, so an index out of range there is an illegal address or
//! silent damage. On every runtime a plan that fails is refused with the reason and the CPU solves the game. Linear in the
//! tables, once a solve.
//!
//! What holds by the constants alone: workgroup arrays (`ab`: 159 totals of at most 2 floats in 320; `cs`: 3 x 32 or 2 x 32
//! chunks; `pairs`: 212 totals and 2 x 32 chunks), local arrays (classes 0 to 2, cards of 3), the lanes (156 + 96), a terminal table's slot (a launch has at most
//! `slots` cubes: `Dispatch::slots`, `down_and_up`), `down`'s clamp of a cube past the grid's end.

use super::plan::{self, Plan3};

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
    plan::bounds::check(p)?;
    let fail = |what: String| Err(format!("the 3-way kernel's bounds: {what}"));
    if own.row < p.maxn as usize {
        return fail(format!("rows of {}, a row buffer of {}", p.maxn, own.row));
    }
    if own.regrets < p.state_len as usize || (p.sums && own.ssum < p.state_len as usize) {
        return fail(format!("{} regrets and {} sums for {} entries", own.regrets, own.ssum, p.state_len));
    }
    if p.pair_terminals() > 0 && (own.pair_slots == 0 || own.tab < own.pair_slots * super::pairs::slot_values(p.tabg, p.maxn) * p.words()) {
        return fail(format!("{} floats of tables for the pairs of {} terminals", own.tab, own.pair_slots));
    }
    // The boards' tables: each player's strength groups and rank rows.
    let nctx = p.ctxs.len() / 3;
    if own.rank_base.len() < 3 * nctx || own.gstr.len() < p.gstr.len() {
        return fail(format!("{} rank bases, {} groups for {nctx} boards", own.rank_base.len(), own.gstr.len()));
    }
    let tabg = p.tabg as usize + 53;
    if own.tab < own.slots * tabg * 3 * p.words() {
        return fail(format!("{} floats of terminal tables for {} of {tabg} entries a kind", own.tab, own.slots));
    }
    for cx in 0..nctx {
        let mut rows = 0;
        for (q, c) in p.ctxs[cx * 3..cx * 3 + 3].iter().enumerate() {
            let Some(groups) = own.gstr.get(c.goff as usize..c.goff as usize + c.ng as usize) else {
                return fail(format!("board {cx} player {q}: {c:?}"));
            };
            rows = groups.iter().fold(rows, |m, g| m.max((g >> 16) as usize + 1));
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
