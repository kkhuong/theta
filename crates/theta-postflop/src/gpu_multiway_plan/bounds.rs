//! The host-side proof that every index the 3-way kernels compute from a plan is in range: the part of the plan's own tables,
//! which native Metal and CubeCL upload alike ([`check`]), and the tables only Metal has ([`metal`]; CubeCL's:
//! `gpu_multiway_cubecl::bounds`). Metal checks no index either. A plan that fails is refused with the reason and the CPU solves.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::{Plan3, ACTION, CHANCE, NO16, NONE, TERM};

/// Every index `rm`, `avg`, `tie`, the nodelocks' `hold`, `hold_best` and `held`, `down`, the terminals' kernels, `pairs` and `up` compute into the plan's tables, the reach rows, the
/// value rows and the `state_len` regrets is in range. The error names the first violation. Linear in the tables, once a solve.
pub(crate) fn check(p: &Plan3) -> Result<(), Error> {
    let fail = |what: String| Err(err!("the 3-way kernel's bounds: {what}"));
    let nodes = p.nodes as usize;
    let n = p.n.map(|x| x as usize);
    let maxn = p.maxn as usize;
    let hands: usize = n.iter().sum();
    let per_node = [p.kind.len(), p.player.len(), p.par.len(), p.edge.len(), p.fc.len(), p.nch.len(), p.soff.len(), p.vs.len(), p.cf.len()];
    if nodes == 0 || per_node.iter().any(|&l| l < nodes) || p.rr.len() < 3 * nodes || p.nzi.len() < 3 * nodes || p.ioff.len() < nodes + 1 {
        return fail(format!("{nodes} nodes, tables of {per_node:?}, rows {}, flags {}, twins {}", p.rr.len(), p.nzi.len(), p.ioff.len()));
    }
    if n.iter().any(|&x| x == 0 || x > maxn) || maxn > 1326 {
        return fail(format!("hands {n:?}, rows of {maxn}"));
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
        _ => Err(err!("the 3-way kernel's bounds: the {what} list {a}..{b} of {}", p.list.len())),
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
    // `hold`, `hold_best` and `held`: decisions (`hold_best`'s are the traverser's own), each with an entry of flags and rows for its
    // player's hands. (Its children's value rows are `up`'s, above.)
    if p.hold_at.iter().any(|l| l.len() != p.levels.len()) || p.hold_at.iter().enumerate().any(|(q, l)| l.iter().any(|&(a, b)| p.list.get(a as usize..b as usize).is_none_or(|l| l.iter().any(|&v| p.player.get(v as usize) != Some(&(q as u32)))))) {
        return fail("a player's nodelocks by depth".into());
    }
    // Each decision has its own entry: another's would lock it to the wrong strategy, and where `hold` and `held` agree on the mistake the
    // proof does not see it.
    let own: std::collections::HashSet<(u32, u32)> = p.locks.at.iter().copied().collect();
    for &(a, b) in p.hold_q.iter().chain(p.hold_at.iter().flatten()).chain([&p.hold_all]) {
        of("nodelock", (a, b), &|v| p.kind[v] == ACTION)?;
        for i in a as usize..b as usize {
            let v = p.list[i] as usize;
            let (n, na) = (n[p.player[v] as usize], p.nch[v] as usize);
            if !own.contains(&(p.list[i], p.tpay[i])) {
                return fail(format!("decision {v}: the nodelock at {} is not its own", p.tpay[i]));
            }
            if !super::locks::entry_fits(&p.locks.table, p.tpay[i] as usize, n, na) {
                return fail(format!("decision {v}: a nodelock of {na} actions of {n} hands at {} of {}, or a flag that is none", p.tpay[i], p.locks.table.len()));
            }
        }
    }
    // `pairs`: terminals, their payoffs' weights, their boards; four prefix tables and four values a hand in each slot. What it reads of a
    // board is what the terminals read (below): a hand's rank row in either opponent's table, card segments, strengths of combos.
    for &(a, b) in p.pair.iter().flatten() {
        of("pair", (a, b), &|v| p.kind[v] == TERM)?;
        for i in a as usize..b as usize {
            if (p.tpay[i] as usize * 3 + 3) * super::PAIR_WORDS > p.ptab.len() || p.tctx[i] as usize >= nctx {
                return fail(format!("pair terminal {}: payoff {} of {}, board {} of {nctx}", p.list[i], p.tpay[i], p.ptab.len() / (3 * super::PAIR_WORDS), p.tctx[i]));
            }
        }
    }
    // Bunching: a block of weights per board, every player's hands and the board's own; each terminal's block, whichever kernel values it.
    if !p.mq.is_empty() || !p.tbd.is_empty() {
        let block = p.mq_block();
        if p.mq.is_empty() || !p.mq.len().is_multiple_of(block) || p.tbd.len() < p.list.len() {
            return fail(format!("{} bunching weights in blocks of {block}, {} blocks' numbers for a list of {}", p.mq.len(), p.tbd.len(), p.list.len()));
        }
        for &(a, b) in p.term.iter().chain(p.fused.iter().flatten()).chain(p.pair.iter().flatten()) {
            if let Some(i) = (a as usize..b as usize).find(|&i| p.tbd[i] as usize >= p.mq.len() / block) {
                return fail(format!("terminal {}: bunching block {} of {}", p.list[i], p.tbd[i], p.mq.len() / block));
            }
        }
    }
    // The boards' tables: strengths of every combo; each player's hands' groups and card segments.
    if p.cstr.len() < nctx * 1326 {
        return fail(format!("{} strengths for {nctx} boards", p.cstr.len()));
    }
    for cx in 0..nctx {
        for (q, c) in p.ctxs[cx * 3..cx * 3 + 3].iter().enumerate() {
            let at = || format!("board {cx} player {q}");
            let of_hand = p.hg.get(c.hgoff as usize..c.hgoff as usize + n[q]);
            let (Some(of_hand), Some(sego)) = (of_hand, p.sego.get(c.segoff as usize..c.segoff as usize + 54)) else {
                return fail(format!("{}: {c:?}", at()));
            };
            if of_hand.iter().any(|&g| g as u32 >= c.ng) {
                return fail(format!("{}: a hand of group {} or more", at(), c.ng));
            }
            if sego.windows(2).any(|w| w[0] > w[1]) || (sego[53] - sego[0]) as usize > p.tabg as usize {
                return fail(format!("{}: card segments {} to {} (at most {})", at(), sego[0], sego[53], p.tabg));
            }
            if p.seg.get(sego[0] as usize..sego[53] as usize).is_none_or(|s| s.iter().any(|&h| (h & 0xFFFF) as usize >= n[q])) {
                return fail(format!("{}: a segment's hand of {} or more, or past {}", at(), n[q], p.seg.len()));
            }
        }
    }
    Ok(())
}

/// [`check`], then what only `gpu_multiway.metal` reads: the terminals' tables of `slots` and `pair_slots` launches side by side in a buffer
/// of `tab` floats, the rank rows (52 cards for each strength group of the traverser) behind `rofs`, and the hands in order. The places a rank row holds are
/// compared with the segment's end before they are used, so none of them is an index out of range.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn metal(p: &Plan3, slots: u32, pair_slots: u32, tab: usize) -> Result<(), Error> {
    check(p)?;
    let fail = |what: String| Err(err!("the 3-way Metal kernel's bounds: {what}"));
    let pairs = p.pair_terminals() > 0;
    if slots == 0 || tab < slots as usize * p.term_table_floats() || (pairs && (pair_slots == 0 || tab < pair_slots as usize * p.pair_table_floats())) {
        return fail(format!("{tab} floats of tables for {slots} terminals and the pairs of {pair_slots}"));
    }
    for (at, &first) in p.rofs.iter().enumerate() {
        let (cx, i, o) = (at / 9, at / 3 % 3, at % 3);
        let rows = p.ctxs.get(cx * 3 + i).map_or(0, |c| c.ng as usize);
        if i != o && first as usize + rows * 52 > p.rank.len() {
            return fail(format!("board {cx}, players {i} and {o}: rank rows {first} + {rows} x 52 of {}", p.rank.len()));
        }
    }
    // The terminals walk the traverser's hands in the order of its segment 52, by their count.
    for (at, c) in p.ctxs.iter().enumerate() {
        let hands = p.sego[c.segoff as usize + 53] - p.sego[c.segoff as usize + 52];
        if hands < p.n[at % 3] {
            return fail(format!("board {}, player {}: {hands} hands in order of {}", at / 3, at % 3, p.n[at % 3]));
        }
    }
    if p.rofs.len() < 3 * p.ctxs.len() {
        return fail(format!("{} rank rows' places for {} boards", p.rofs.len(), p.ctxs.len() / 3));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::build_with;
    use super::*;
    use crate::{gpu_multiway_check as check3, gpu_multiway_pays as pays};

    /// Nodelocks: a sound plan passes, and each index of `hold`, `hold_best` and `held`, broken in one entry, is refused.
    #[test]
    fn a_nodelock_out_of_range_is_refused() {
        let mut g = check3::river_growing().game(false);
        check3::lock_game(&mut g, check3::LockAt::Player(1), &|c| c % 2 == 0, false);
        let sound = || build_with(&g, true).unwrap();
        check(&sound()).unwrap();
        type Break = fn(&mut Plan3);
        // Two locked decisions with each other's entries, in every range given that has both.
        fn swap(p: &mut Plan3, ranges: &[(u32, u32)]) {
            let (x, y) = (p.list[ranges[0].0 as usize], p.list[ranges[0].0 as usize + 1]);
            let entry = |p: &Plan3, v: u32| p.locks.at.iter().find(|e| e.0 == v).unwrap().1;
            let (ex, ey) = (entry(p, x), entry(p, y));
            for i in ranges.iter().flat_map(|r| r.0 as usize..r.1 as usize) {
                p.tpay[i] = if p.list[i] == x { ey } else if p.list[i] == y { ex } else { p.tpay[i] };
            }
        }
        let breaks: [(&str, Break); 11] = [
            ("a best response with two decisions of one depth swapped", |p| {
                let r = *p.hold_at[1].iter().find(|r| r.1 - r.0 > 1).unwrap();
                swap(p, &[r]);
            }),
            ("two decisions swapped in every range of the strategies", |p| {
                let r = [p.hold_q[1], p.hold_all];
                swap(p, &r);
            }),
            ("a node past the end", |p| p.list[p.hold_all.0 as usize] = p.nodes),
            ("no decision", |p| p.list[p.hold_q[1].0 as usize] = p.kind.iter().position(|&k| k == TERM).unwrap() as u32),
            ("a list past the end", |p| p.hold_all.1 = p.list.len() as u32 + 1),
            ("an entry past the end", |p| p.tpay[p.hold_q[1].0 as usize] = p.locks.table.len() as u32 - 1),
            ("an entry of another place", |p| p.tpay[p.hold_all.0 as usize] += 1),
            ("a table too short", |p| p.locks.table.truncate(p.locks.table.len() - 1)),
            ("a flag that is none", |p| p.locks.table[0] = 0.5),
            ("another player's decision", |p| p.hold_at.swap(0, 1)),
            ("a depth missing", |p| p.hold_at[2].truncate(1)),
        ];
        for (what, f) in breaks {
            let mut p = sound();
            f(&mut p);
            assert!(check(&p).is_err(), "{what}: not refused");
        }
    }

    /// What Metal's launches need, with the shader's sizes written out by hand (`gpu_multiway.metal`, `term_t` and `pairs`): the sizes
    /// `Plan3::room` gives the buffers pass, one float less does not; each table only Metal reads, broken in one entry, is refused, and so
    /// is one of the plan's own.
    #[test]
    fn a_metal_launch_out_of_range_is_refused() {
        for (spot, tournament) in [(check3::river_growing as fn() -> check3::Spot, false), (check3::turn_iso, false), (pays::turn_mtt, true)] {
            let g = spot().game(false);
            for (fuse, df) in [(true, true), (false, true), (true, false)] {
                let plan = || {
                    let mut p = build_with(&g, fuse).unwrap();
                    p.df = df;
                    p
                };
                let p = plan();
                for scratch in [1, 1 << 20, 256 << 20] {
                    let r = p.room(scratch);
                    assert_eq!(r.pair_slots > 0, tournament);
                    metal(&p, r.slots, r.pair_slots, r.tab_floats).unwrap();
                }
                let (w, tabg, maxn) = (if df { 2 } else { 1 }, p.tabg as usize, p.maxn as usize);
                let (term, pair) = (3 * tabg * w, (4 * tabg + 212 + 4 * maxn) * w);
                metal(&p, 5, 0, 5 * term).map_or_else(|e| assert!(tournament, "{e}"), |()| assert!(!tournament));
                assert!(metal(&p, 5, 1, 5 * term - 1).is_err() && metal(&p, 0, 1, 5 * term).is_err());
                if tournament {
                    metal(&p, 1, 3, 3 * pair).unwrap();
                    assert!(metal(&p, 1, 3, 3 * pair - 1).is_err());
                }
                type Break = fn(&mut Plan3);
                let breaks: [(&str, Break); 5] = [
                    ("a rank row", |p| p.rofs[1] = p.rank.len() as u32 - 1),
                    ("a shorter rank table", |p| p.rank.truncate(p.rank.len() - 1)),
                    ("a board without rank rows", |p| p.rofs.truncate(p.rofs.len() - 9)),
                    ("a hand missing from the order", |p| p.sego[53] -= 1),
                    ("a child past the nodes", |p| p.nch[*p.decisions.last().unwrap() as usize] = p.nodes),
                ];
                for (what, f) in breaks {
                    let mut p = plan();
                    let r = p.room(1 << 20);
                    f(&mut p);
                    let e = metal(&p, r.slots, r.pair_slots, r.tab_floats);
                    assert!(e.is_err(), "{what}: not refused");
                }
            }
        }
    }
}
