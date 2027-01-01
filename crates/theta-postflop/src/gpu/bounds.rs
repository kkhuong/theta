//! The breadth-first Metal kernel's bounds layer (2026-12-22 audit). The Metal shaders have no bounds checks: every
//! index they compute must come from tables that keep it inside its buffer. `check` proves that on the host, once per
//! build and before any command runs, from the flattened tables and the lengths of the buffers they index. A table
//! that fails it is refused with the reason, so the kernel never reads or writes past a buffer.
//!
//! Each check below is for a shader index of the form (what the shader computes):
//! - the tree: `first[v] + i` for `i < nch[v]` (children), `parent[v]`, every level a contiguous range in order;
//! - rows: `soff[v] + i * n + h` (strategy, and regrets / sums without the last iterate),
//!   `roff[v] + i * n + h` (last-iterate f32 regrets), `roff[v] + word` (8-bit words), `loff[v] + ...` (left-out
//!   hands), `lkoff[v] + n * (1 + na)` (lock entries);
//! - reach `rslot[v] * (n0 + n1) + h` (or the parent's slot) and value rows `v * maxh + h` (also `index32`);
//! - terminals: `board[v]` (showdown tables), `boff[v] + n0 * n1` (exact bunching's matrices),
//!   `mqoff[v] + n0 + n1` (marginal bunching's weights);
//! - mirrors: `mir[moff[v]..moff[v + 1]]`, their representative node, suit pair (< `subtree_plan::PERM_ROWS`: six swaps,
//!   then a dead-card river's identity) and card, and the permutation `perm[(trav * PERM_ROWS + pair) * maxh + h]`.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::{ACTION, CHANCE, FOLD, SHOW};

/// The flattened tables and the lengths of the buffers they index (in elements of each buffer's type).
pub(crate) struct Tables<'a> {
    pub levels: &'a [(u32, u32)],
    pub kind: &'a [u32],
    pub player: &'a [u32],
    pub parent: &'a [u32],
    pub first: &'a [u32],
    pub nch: &'a [u32],
    /// Per decision: the strategy / sums row offset.
    pub soff: &'a [u32],
    /// Per decision (last iterate): the regret row offset (f32 or 8-bit words), and the row's length there.
    pub roff: &'a [u32],
    pub rlen: &'a [u32],
    /// Per decision (last iterate): an 8-bit row (its offset is in `fp8`), else an f32 row.
    pub packed: &'a [bool],
    pub loff: &'a [u32],
    pub lkoff: &'a [u32],
    pub rslot: &'a [u32],
    pub board: &'a [u32],
    pub boff: &'a [u64],
    pub moff: &'a [u32],
    pub mir: &'a [[u32; 4]],
    /// Each player's hand permutation per mirror pair (`subtree_plan::hand_perms`).
    pub perm: &'a [u32],
    pub n: [u32; 2],
    pub maxh: u32,
    pub slots: u32,
    pub li: bool,
    pub bunching: bool,
    /// Marginal bunching: each node's block of weights (empty without it) and the weights' length.
    pub mqoff: &'a [u32],
    pub mq: usize,
    /// Buffer lengths: the strategy, the regrets (f32), the sums, the 8-bit words, the left-out table, the lock
    /// entries, the showdown boards, the bunching matrices.
    pub strat: usize,
    pub regrets: usize,
    pub ssum: usize,
    pub fp8: usize,
    pub ltab: usize,
    pub lk: usize,
    pub boards: usize,
    pub bmat: usize,
}

const NONE: u32 = u32::MAX;

/// Ok when every index the breadth-first shaders compute from `t` stays inside its buffer.
pub(crate) fn check(t: &Tables) -> Result<(), Error> {
    let fail = |what: String| Err(err!("the breadth-first kernel's bounds: {what}"));
    let nn = t.kind.len();
    let per_node = [t.player.len(), t.parent.len(), t.first.len(), t.nch.len(), t.soff.len(), t.roff.len(), t.rlen.len(), t.packed.len(), t.loff.len(), t.lkoff.len(), t.rslot.len(), t.board.len(), t.boff.len()];
    if nn == 0 || per_node.iter().any(|&l| l != nn) || t.moff.len() != nn + 1 || !(t.mqoff.is_empty() || t.mqoff.len() == nn) {
        return fail(format!("{nn} nodes, per-node tables {per_node:?}, moff {}", t.moff.len()));
    }
    let n = [t.n[0] as usize, t.n[1] as usize];
    if n[0] > t.maxh as usize || n[1] > t.maxh as usize {
        return fail(format!("hands {n:?} over maxh {}", t.maxh));
    }
    // Levels: 0..nn in order, each contiguous.
    let mut at = 0u32;
    for &(lo, hi) in t.levels {
        if lo != at || hi < lo {
            return fail(format!("level {lo}..{hi} after {at}"));
        }
        at = hi;
    }
    if at as usize != nn {
        return fail(format!("levels end at {at} of {nn} nodes"));
    }
    if t.parent[0] != NONE {
        return fail("the root has a parent".into());
    }
    let slot_end = t.slots as usize;
    for v in 0..nn {
        let kind = t.kind[v];
        let at = || format!("node {v} (kind {kind})");
        if v > 0 && t.parent[v] as usize >= v {
            return fail(format!("{}: parent {} not before it", at(), t.parent[v]));
        }
        // Reach: its own slot, else its parent's (a terminal below a decision).
        let slot = if t.rslot[v] != NONE { t.rslot[v] } else if v > 0 { t.rslot[t.parent[v] as usize] } else { NONE };
        if slot as usize >= slot_end {
            return fail(format!("{}: reach slot {slot} of {slot_end}", at()));
        }
        match kind {
            ACTION | CHANCE => {
                let (f, k) = (t.first[v] as usize, t.nch[v] as usize);
                if k == 0 || f + k > nn || (f..f + k).any(|c| t.parent[c] as usize != v) {
                    return fail(format!("{}: children {f}..{} of {nn}", at(), f + k));
                }
                if kind == ACTION {
                    let p = t.player[v] as usize;
                    if p > 1 {
                        return fail(format!("{}: player {p}", at()));
                    }
                    let row = k * n[p];
                    let s = t.soff[v] as usize;
                    if s + row > t.strat || (!t.li && (s + row > t.regrets || s + row > t.ssum)) {
                        return fail(format!("{}: row {s} + {row} past the strategy {}, regrets {}, sums {}", at(), t.strat, t.regrets, t.ssum));
                    }
                    if t.li {
                        let (r, len) = (t.roff[v] as usize, t.rlen[v] as usize);
                        let (end, of) = if t.packed[v] { (t.fp8, "8-bit words") } else { (t.regrets, "regrets") };
                        if r + len > end || (!t.packed[v] && len < row) {
                            return fail(format!("{}: regret row {r} + {len} (of {row}) past the {of} {end}", at()));
                        }
                        // The left-out table: its kept count, n indices, then the kept hands.
                        if t.packed[v] && t.loff[v] != NONE && t.loff[v] as usize + 1 + n[p] > t.ltab {
                            return fail(format!("{}: left-out table at {} past {}", at(), t.loff[v], t.ltab));
                        }
                    }
                    if t.lkoff[v] != NONE && t.lkoff[v] as usize + n[p] * (1 + k) > t.lk {
                        return fail(format!("{}: lock entry {} + {} past {}", at(), t.lkoff[v], n[p] * (1 + k), t.lk));
                    }
                } else {
                    for m in &t.mir[t.moff[v] as usize..t.moff[v + 1].max(t.moff[v]) as usize] {
                        let rep = m[0] as usize;
                        if rep < t.first[v] as usize || rep >= t.first[v] as usize + k || m[1] as usize >= crate::subtree_plan::PERM_ROWS || m[2] >= 52 {
                            return fail(format!("{}: mirror {m:?} (children {}..{})", at(), t.first[v], t.first[v] as usize + k));
                        }
                    }
                }
            }
            FOLD | SHOW => {
                if t.nch[v] != 0 {
                    return fail(format!("{}: a terminal with {} children", at(), t.nch[v]));
                }
                if kind == SHOW && t.board[v] as usize >= t.boards {
                    return fail(format!("{}: board {} of {}", at(), t.board[v], t.boards));
                }
                if !t.mqoff.is_empty() && t.mqoff[v] as usize + n[0] + n[1] > t.mq {
                    return fail(format!("{}: bunching weights at {} past {}", at(), t.mqoff[v], t.mq));
                }
                if t.bunching && t.boff[v] + (n[0] * n[1]) as u64 > t.bmat as u64 {
                    return fail(format!("{}: bunching matrix at {} past {}", at(), t.boff[v], t.bmat));
                }
            }
            _ => return fail(format!("{}: unknown kind", at())),
        }
    }
    // Mirror offsets: increasing, inside the table.
    if t.moff.windows(2).any(|w| w[1] < w[0]) || t.moff[nn] as usize != t.mir.len() {
        return fail(format!("mirror offsets (end {} of {})", t.moff[nn], t.mir.len()));
    }
    // The permutation rows a mirror reads: every pair's row for both players, each entry a hand < maxh.
    let rows = 2 * crate::subtree_plan::PERM_ROWS * t.maxh as usize;
    if !t.mir.is_empty() && (t.perm.len() < rows || t.perm.iter().any(|&x| x >= t.maxh)) {
        return fail(format!(
            "perm of {} entries (needs {rows}), or an entry >= maxh {}",
            t.perm.len(),
            t.maxh
        ));
    }
    // The value rows and reach rows in 32-bit indices (the shader's `v * maxh + h`, `slot * (n0 + n1) + h`).
    crate::subtree_plan::index32("value rows", nn * t.maxh as usize)?;
    crate::subtree_plan::index32("reach rows", slot_end * (n[0] + n[1]))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A river with one decision (2 actions) over a fold and a showdown, as the build flattens it.
    struct T {
        levels: Vec<(u32, u32)>,
        kind: Vec<u32>,
        player: Vec<u32>,
        parent: Vec<u32>,
        first: Vec<u32>,
        nch: Vec<u32>,
        soff: Vec<u32>,
        roff: Vec<u32>,
        rlen: Vec<u32>,
        packed: Vec<bool>,
        loff: Vec<u32>,
        lkoff: Vec<u32>,
        rslot: Vec<u32>,
        board: Vec<u32>,
        boff: Vec<u64>,
        moff: Vec<u32>,
        mir: Vec<[u32; 4]>,
        perm: Vec<u32>,
        li: bool,
        strat: usize,
        regrets: usize,
        lk: usize,
        mqoff: Vec<u32>,
        mq: usize,
    }

    fn small() -> T {
        T {
            levels: vec![(0, 1), (1, 3)],
            kind: vec![ACTION, FOLD, SHOW],
            player: vec![0, 0, 0],
            parent: vec![NONE, 0, 0],
            first: vec![1, 3, 3],
            nch: vec![2, 0, 0],
            soff: vec![0, 0, 0],
            roff: vec![0, 0, 0],
            rlen: vec![20, 0, 0],
            packed: vec![false; 3],
            loff: vec![NONE; 3],
            lkoff: vec![NONE; 3],
            rslot: vec![0, NONE, NONE],
            board: vec![0, 0, 0],
            boff: vec![0; 3],
            moff: vec![0; 4],
            mir: vec![],
            perm: vec![],
            li: false,
            strat: 20,
            regrets: 20,
            lk: 0,
            mqoff: vec![],
            mq: 0,
        }
    }

    fn run(t: &T) -> Result<(), Error> {
        check(&Tables {
            levels: &t.levels,
            kind: &t.kind,
            player: &t.player,
            parent: &t.parent,
            first: &t.first,
            nch: &t.nch,
            soff: &t.soff,
            roff: &t.roff,
            rlen: &t.rlen,
            packed: &t.packed,
            loff: &t.loff,
            lkoff: &t.lkoff,
            rslot: &t.rslot,
            board: &t.board,
            boff: &t.boff,
            moff: &t.moff,
            mir: &t.mir,
            perm: &t.perm,
            n: [10, 10],
            maxh: 10,
            slots: 1,
            li: t.li,
            bunching: false,
            mqoff: &t.mqoff,
            mq: t.mq,
            strat: t.strat,
            regrets: t.regrets,
            ssum: t.regrets,
            fp8: 0,
            ltab: 0,
            lk: t.lk,
            boards: 1,
            bmat: 0,
        })
    }

    /// A good table passes; each way a table can send an index past its buffer is refused with what it was.
    #[test]
    fn breadth_first_bounds_catch_bad_tables() {
        assert_eq!(run(&small()), Ok(()));
        type Bad = (&'static str, fn(&mut T), &'static str);
        let bad: [Bad; 10] = [
            ("a row past the strategy", |t| t.soff[0] = 1, "past the strategy"),
            ("a row past the regrets", |t| t.regrets = 19, "past the strategy"),
            ("a child past the table", |t| t.first[0] = 2, "children"),
            ("a child of another node", |t| t.parent[2] = 1, "children"),
            ("a level gap", |t| t.levels[1] = (2, 3), "level"),
            ("a reach slot past the slots", |t| t.rslot[0] = 1, "reach slot"),
            ("a showdown board past the tables", |t| t.board[2] = 1, "board"),
            ("a lock entry past its buffer", |t| { t.lkoff[0] = 0; t.lk = 29 }, "lock entry"),
            ("a last-iterate row past the regrets", |t| { t.li = true; t.roff[0] = 1 }, "regret row"),
            ("a mirror's offsets past its table", |t| t.moff[3] = 1, "mirror offsets"),
        ];
        for (what, f, want) in bad {
            let mut t = small();
            f(&mut t);
            let e = run(&t).expect_err(what);
            assert!(e.to_string().contains(want), "{what}: {e}");
        }
        // Marginal bunching: a block of 10 + 10 weights a board. The second terminal's block one weight past the end, or a node without one.
        let weighed = |second: u32, nodes: usize| T { mqoff: vec![0, 0, second][..nodes].to_vec(), mq: 40, ..small() };
        assert_eq!(run(&weighed(20, 3)), Ok(()));
        assert!(run(&weighed(21, 3)).expect_err("a block past the weights").to_string().contains("bunching weights"));
        assert!(run(&weighed(20, 2)).is_err());
        // A lock entry that fits: 10 flags and 2 x 10 rows.
        let mut t = small();
        t.lkoff[0] = 0;
        t.lk = 30;
        assert_eq!(run(&t), Ok(()));
    }

    /// A river deal with two showdowns built and one card left out, read through child 1 with `pair`: the identity
    /// (pair 6, a dead-card river) passes like a suit swap; a pair past the table's 7 rows, a table of the six swaps
    /// only (the layout before the identity row) and a permutation entry past the hands are refused.
    #[test]
    fn breadth_first_bounds_check_mirror_pairs_and_perm() {
        let chance = |pair: u32| T {
            levels: vec![(0, 1), (1, 3)],
            kind: vec![CHANCE, SHOW, SHOW],
            nch: vec![2, 0, 0],
            rlen: vec![0; 3],
            moff: vec![0, 1, 1, 1],
            mir: vec![[1, pair, 40, 0]],
            perm: (0..2 * crate::subtree_plan::PERM_ROWS as u32)
                .flat_map(|_| 0..10)
                .collect(),
            strat: 0,
            regrets: 0,
            ..small()
        };
        assert_eq!(run(&chance(0)), Ok(()));
        assert_eq!(run(&chance(crate::tree::IDENTITY_PAIR as u32)), Ok(()));
        let e = run(&chance(7)).expect_err("pair 7");
        assert!(e.to_string().contains("mirror"), "{e}");
        let mut t = chance(6);
        t.perm.truncate(2 * 6 * 10);
        assert!(run(&t).expect_err("six rows").to_string().contains("perm"));
        let mut t = chance(6);
        t.perm[2 * 7 * 10 - 1] = 10;
        assert!(run(&t).expect_err("entry").to_string().contains("perm"));
    }
}
