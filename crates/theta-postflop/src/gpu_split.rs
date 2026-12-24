//! `device: "both"`: the CPU and the GPU on the same solve (feature `gpu`, macOS; 2026-12-19, the owner: "CPU and GPU
//! work on the same solve together").
//!
//! The subtree kernel (`crate::gpu_subtree`) cuts the tree into units (river subtrees under the turn, turn and river
//! subtrees under the flop) below a small top tree. Each pass (one iteration, one traverser) here splits the units:
//! the GPU walks its share (one dispatch over the first units of the dispatch order), and at the same time the CPU walks
//! the others with its own kernel (`solver::UnitWalker`: `fast::walk`, or the last-iterate walk), in place over the
//! same rows, the game's arenas, which the GPU's buffers wrap (unified memory, no copies). Each CPU unit's value row
//! stays on the CPU, and once the GPU's pass is done its units' value rows are read from its value slots; then the CPU
//! walks the top tree (`top_walk`: the top nodes are few, and the GPU's top walk is a single serial threadgroup, 0.5-1
//! ms a pass on a turn) with the unit roots as leaves. Units are disjoint, so the two sides never write the same row;
//! the top nodes, which both read for the reaches along the path, are written only by the top walk, after both sides
//! are done. One GPU round trip per pass.
//!
//! **Split.** `share` is the GPU's fraction of the units' terminal work. Units are dealt largest first to the side
//! whose load per unit of share is lower (deterministic). A fixed share gives the same bits on every run
//! (`tests::split_is_bit_identical_across_runs`); the answer differs from the GPU-only and CPU-only runs by float
//! rounding only (the CPU sums terminals in f64, the GPU in f32). Without a share (`None`), iteration 1 runs half
//! and half (warm-up), then iterations 2-8 bisect the share: when the CPU has walked its units, is the GPU's pass of
//! the same iteration done (the wait for it at most 0.1 ms or 5 % of the CPU's time, both passes)? Then the GPU has
//! room and the share goes up, else down; from
//! iteration 9 on the share is fixed where the two sides finish together. The signal compares the two sides within
//! each pass, so it holds while the work per iteration changes (the cut rule skips more or fewer subtrees early in a
//! solve). (Timing whole iterations at different shares picked too low a share for that reason, and a throughput
//! model with each side timed alone under-rated the GPU: measured 2026-12-19, results/gpu_both_2026-12-19.)
//!
//! Supported: what the subtree kernel runs, with its rows wrapping the game's own arenas (f32 with sums, low_memory,
//! the compact storage's 8-bit rows since 2026-12-19) and at least two units. With 8-bit rows, a row the CPU updates
//! keeps its scale in its node and a GPU row in the GPU's scale buffer; a re-split moves them across
//! (`SubtreeSolver::write_back_keeping`, `load_scales`). Refused with the reason (`split_refusal`, `SplitRun::new`): no Metal device, a tree the
//! subtree kernel refuses (exact bunching), node locks and 16-bit storage (device gpu runs both), one unit only. Where the GPU copied
//! rows (an arena under one 16 KB page), the top tree's rows go into its copies after each top walk, and every row at a
//! re-split.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Instant;

use rayon::prelude::*;

use crate::cards::Card;
use crate::gpu_subtree::SubtreeSolver;
use crate::solver::UnitWalker;
use crate::tree::Node;
use crate::Game;

/// The calibration's bisection: the share's range and the iterations it takes (2 to 1 + `STEPS`).
const RANGE: (f32, f32) = (0.05, 0.95);
const STEPS: u32 = 7;

/// Why `game` cannot be split between the CPU and the GPU, checked without building anything (`SplitRun::new` may
/// still refuse: one unit only, copied rows).
pub fn split_refusal(game: &Game) -> Option<String> {
    if !SubtreeSolver::available() {
        return Some("no Metal device".into());
    }
    if crate::subtree_plan::has_locks(game) {
        return Some("node locks are not on the CPU+GPU split (device gpu runs them)".into());
    }
    // What this module's own CPU half can hold, whatever the subtree kernel takes: the top walk and the CPU's units
    // update f32 rows (with sums or last iterate) and the compact storage's 8-bit river rows (last iterate). A 16-bit
    // decision keeps its sums packed, which the top walk would never add to.
    if game.is_compressed() {
        return Some("storage 16bit is not on the CPU+GPU split (device gpu runs it)".into());
    }
    if game.has_compact_sums() {
        return Some("compact storage with strategy sums (compact_avg) is not on the CPU+GPU split (it runs on the CPU)".into());
    }
    crate::gpu_kernel::subtree_unsupported(game).map(|w| format!("the CPU+GPU split needs the subtree kernel: {w}"))
}

/// A solve whose units are split between the GPU and the CPU each pass (module comment).
pub struct SplitRun {
    gpu: SubtreeSolver,
    walker: UnitWalker,
    /// The GPU's share of the units' terminal work, and whether it is still being calibrated.
    share: f32,
    calibrating: bool,
    note: Option<String>,
    /// The first `gpu_units` of the dispatch order are the GPU's; the rest the CPU's.
    gpu_units: usize,
    pool: Option<rayon::ThreadPool>,
    iteration: u32,
    /// The calibration's range of shares (bisected), and whether the GPU finished first in every pass of this iteration.
    range: (f32, f32),
    gpu_first: bool,
    /// Seconds spent per phase since the start: the CPU's units, waiting for the GPU, the top walk (with the GPU's rows
    /// read back), and passes.
    phases: [f64; 3],
    passes: u64,
    /// Unit root (pre-order index) -> its place in the dispatch order.
    place: HashMap<u32, usize>,
    /// The nodes whose rows the CPU updates (pre-order): the top tree and the CPU's units. Their 8-bit rows' scales
    /// live in the nodes; the GPU's scale buffer has the others' (`SubtreeSolver::write_back_keeping`).
    cpu_owned: Vec<bool>,
    /// Why a step failed (`crate::gpu_fault`): the rows are half updated and nothing may use them.
    failed: Option<String>,
}

impl SplitRun {
    /// Whether this machine has a Metal device.
    pub fn available() -> bool {
        SubtreeSolver::available()
    }

    /// Puts `game` on the GPU's subtree kernel and splits its units: `gpu_share` the GPU's fraction of the work (in
    /// (0, 1); `None`: calibrated in the first iterations), `cpu_threads` the CPU's threads (0: rayon's pool as it is).
    pub fn new(game: &mut Game, gpu_share: Option<f32>, cpu_threads: usize) -> Result<SplitRun, String> {
        if let Some(why) = split_refusal(game) {
            return Err(why);
        }
        if let Some(s) = gpu_share {
            if !(s > 0.0 && s < 1.0) {
                return Err(format!("gpu_share {s}: between 0 and 1 (exclusive)"));
            }
        }
        // The full tree: the CPU's top walk here sums a chance node's children itself, without a reduced tree's
        // left-out cards.
        if crate::subtree_plan::has_locks(game) {
            return Err("node locks are not on the CPU+GPU split (device gpu runs them)".into());
        }
        let gpu = SubtreeSolver::with_isomorphism(game, false)?;
        if gpu.units() < 2 {
            return Err("the tree is one unit for the subtree kernel: nothing to split (use the GPU or the CPU)".into());
        }
        let li = gpu.is_last_iterate();
        let pool = match cpu_threads {
            0 => None,
            n => Some(rayon::ThreadPoolBuilder::new().num_threads(n).build().map_err(|e| format!("CPU threads: {e}"))?),
        };
        let mut s = SplitRun {
            walker: UnitWalker::new(game, li),
            iteration: game.iteration,
            gpu,
            share: gpu_share.unwrap_or(0.5),
            calibrating: gpu_share.is_none(),
            note: None,
            gpu_units: 0,
            pool,
            range: RANGE,
            gpu_first: true,
            phases: [0.0; 3],
            passes: 0,
            place: HashMap::new(),
            cpu_owned: vec![],
            failed: None,
        };
        s.resplit()?;
        Ok(s)
    }

    /// Deals the units to the two sides for `share` (largest first, to the side with the lower load per share) and
    /// puts the GPU's first in the dispatch order.
    fn resplit(&mut self) -> Result<(), String> {
        let (_, terms) = self.gpu.split_units();
        let mut idx: Vec<usize> = (0..terms.len()).collect();
        idx.sort_by_key(|&i| (std::cmp::Reverse(terms[i]), i));
        let (sg, sc) = (self.share as f64, 1.0 - self.share as f64);
        let (mut lg, mut lc) = (0.0f64, 0.0f64);
        let (mut g, mut c) = (vec![], vec![]);
        for i in idx {
            let w = terms[i] as f64;
            if (lg + w) / sg <= (lc + w) / sc {
                lg += w;
                g.push(i);
            } else {
                lc += w;
                c.push(i);
            }
        }
        let gpu_units = g.len();
        g.extend(c);
        // The new split only once the GPU has its order.
        self.gpu.set_unit_order(&g)?;
        self.gpu_units = gpu_units;
        self.place = self.gpu.split_units().0.iter().enumerate().map(|(k, &v)| (v, k)).collect();
        let (roots, _) = self.gpu.split_units();
        let (size, top, _) = self.gpu.split_tree();
        let mut owned = top.to_vec();
        for &u in &roots[self.gpu_units..] {
            let u = u as usize;
            owned[u..u + size[u] as usize].fill(true);
        }
        self.cpu_owned = owned;
        Ok(())
    }

    /// The GPU's share of the units' work in use.
    pub fn share(&self) -> f32 {
        self.share
    }

    /// How the share was set (calibrated: bisected in iterations 2-8), when it was.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Milliseconds per pass so far: the CPU's units (the GPU's run meanwhile), waiting for the GPU after them, the top
    /// walk on the CPU. Two passes per iteration.
    pub fn phase_ms(&self) -> [f64; 3] {
        let n = self.passes.max(1) as f64;
        self.phases.map(|x| x * 1e3 / n)
    }

    /// The GPU's units and all units.
    pub fn units(&self) -> (usize, usize) {
        (self.gpu_units, self.gpu.units())
    }

    /// Bytes held on the GPU beyond the game's own storage.
    pub fn bytes(&self) -> usize {
        self.gpu.bytes()
    }

    /// Whether the run is DCFR+ last iterate without strategy sums.
    pub fn is_last_iterate(&self) -> bool {
        self.gpu.is_last_iterate()
    }

    /// `count` iterations: each pass, the GPU's units and the CPU's side by side, then the top walk on the CPU. An error
    /// (the GPU's pass failed: `crate::gpu_fault`) comes before the top walk reads the GPU's values; the rows are then
    /// half updated, and every later call returns the error.
    pub fn iterate(&mut self, game: &mut Game, count: u32) -> Result<(), String> {
        self.usable()?;
        let done = self.run_passes(game, count);
        self.failed = done.as_ref().err().cloned();
        done
    }

    /// The error of the step that failed, if one did.
    fn usable(&self) -> Result<(), String> {
        self.failed.clone().map_or(Ok(()), Err)
    }

    fn run_passes(&mut self, game: &mut Game, count: u32) -> Result<(), String> {
        // A parked last-iterate game (the solve loop parks it between chunks) has its regrets where the CPU's walk
        // expects them again (parking moves rows, not numbers; the GPU's buffers wrap the same arena).
        game.unpark_last_iterate();
        for _ in 0..count {
            self.iteration += 1;
            let t = self.iteration;
            if self.calibrating {
                self.calibrate(game, t)?;
            }
            self.gpu_first = true;
            for trav in 0..2u32 {
                let pass = self.gpu.split_units_start(t, trav, self.gpu_units)?;
                let c0 = Instant::now();
                let cpu_rows = self.cpu_pass(game, trav as usize, t);
                let c1 = Instant::now();
                self.gpu.split_wait(pass, trav, self.gpu_units)?;
                let c2 = Instant::now();
                // The GPU had room when the wait after the CPU's units is only the completion's own latency (the
                // command buffer's status lags its end by up to a few hundred microseconds, so it is not the signal).
                self.gpu_first &= (c2 - c1).as_secs_f64() <= (0.05 * (c1 - c0).as_secs_f64()).max(1e-4);
                self.top_pass(game, trav as usize, t, cpu_rows);
                self.phases[0] += (c1 - c0).as_secs_f64();
                self.phases[1] += (c2 - c1).as_secs_f64();
                self.phases[2] += c2.elapsed().as_secs_f64();
                self.passes += 1;
            }
            self.gpu.set_iteration(t);
            if self.calibrating && t >= 2 {
                if self.gpu_first {
                    self.range.0 = self.share;
                } else {
                    self.range.1 = self.share;
                }
            }
        }
        game.iteration = self.iteration;
        Ok(())
    }

    /// Before iteration `t` of a calibrated run: iterations 2 to 1 + `STEPS` take the middle of the share's range
    /// (narrowed after each by which side finished first); then the middle of what is left is kept.
    fn calibrate(&mut self, game: &mut Game, t: u32) -> Result<(), String> {
        if t < 2 {
            return Ok(());
        }
        self.share = (self.range.0 + self.range.1) / 2.0;
        if t > 1 + STEPS {
            self.calibrating = false;
            self.note = Some(format!(
                "share {:.2} of the work on the GPU, where the GPU's units and the CPU's finish together (bisected in iterations 2-{})",
                self.share,
                1 + STEPS
            ));
        }
        // Units change sides: the GPU's 8-bit scales into their nodes first (the CPU's stay), then every node's scale
        // into the GPU's buffer for the new split. A failed re-split (no memory for two small buffers) ends the run.
        self.gpu.write_back_keeping(game, Some(&self.cpu_owned));
        self.resplit()?;
        self.gpu.load_from_game(game, None);
        Ok(())
    }

    /// The CPU's units of one pass (`walk_cpu_units`, in the CPU's thread pool): their value rows, by place in the
    /// dispatch order less the GPU's units (unset: cut above, worth 0).
    fn cpu_pass(&mut self, game: &mut Game, trav: usize, t: u32) -> Vec<OnceLock<Vec<f32>>> {
        let nunits = self.gpu.units();
        let rows: Vec<OnceLock<Vec<f32>>> = (0..nunits - self.gpu_units).map(|_| OnceLock::new()).collect();
        if rows.is_empty() {
            return rows;
        }
        let (nt, maxh) = self.gpu.hands(trav);
        let (size, top, _) = self.gpu.split_tree();
        let (pos, neg, gamma) = crate::solver::dcfr_discounts(t, game.averaging());
        let li = self.gpu.is_last_iterate();
        let (root, tables) = (&mut game.root, &game.t);
        let board: Vec<Card> = game.cfg.board.clone();
        let c = Top {
            trav,
            li,
            pos,
            neg: if li { 0.0 } else { neg },
            gamma,
            hands: &tables.hands,
            size,
            top,
            place: &self.place,
            gpu_units: self.gpu_units,
            nt,
            maxh,
            vslot: &[],
            slots: &[],
            cpu: &rows,
        };
        let walker = &self.walker;
        let (c, board) = (&c, &board);
        let job = move || {
            let root = root;
            walk_cpu_units(root, 0, c, &tables.weights[trav], &tables.weights[1 - trav], board, walker, tables, t)
        };
        match &self.pool {
            Some(pool) => pool.install(job),
            None => job(),
        }
        rows
    }

    /// The top walk of one pass on the CPU (`top_walk`, in the CPU's thread pool), every unit root a leaf: the GPU's
    /// rows read from its value slots, the CPU's given.
    fn top_pass(&mut self, game: &mut Game, trav: usize, t: u32, cpu_rows: Vec<OnceLock<Vec<f32>>>) {
        let (nt, maxh) = self.gpu.hands(trav);
        let (size, top, vslot) = self.gpu.split_tree();
        let (pos, neg, gamma) = crate::solver::dcfr_discounts(t, game.averaging());
        let li = self.gpu.is_last_iterate();
        let (root, tables) = (&mut game.root, &game.t);
        let c = Top {
            trav,
            li,
            pos,
            neg: if li { 0.0 } else { neg },
            gamma,
            hands: &tables.hands,
            size,
            top,
            place: &self.place,
            gpu_units: self.gpu_units,
            nt,
            maxh,
            vslot,
            slots: self.gpu.value_slots(),
            cpu: &cpu_rows,
        };
        let mut out = vec![0.0f32; nt];
        let copies = !self.gpu.wraps_the_game();
        let (c, out) = (&c, &mut out);
        let job = move || {
            let root = root;
            top_walk(root, 0, c, &tables.weights[trav], &tables.weights[1 - trav], out)
        };
        match &self.pool {
            Some(pool) => pool.install(job),
            None => job(),
        }
        if copies {
            // The GPU reads the top rows for its units' reaches next pass: where its rows are copies (an arena under
            // one 16 KB page), the top tree's new rows go in.
            let top = self.gpu.split_tree().1.to_vec();
            self.gpu.load_from_game(game, Some(&top));
        }
    }

    /// The regrets, sums and iteration count into `game` (shared rows are the game's already).
    pub fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
        self.usable()?;
        crate::gpu_fault::copy_back()?;
        self.gpu.write_back_keeping(game, Some(&self.cpu_owned));
        game.iteration = self.iteration;
        Ok(())
    }

    /// During a run: the same as `write_back`.
    pub fn sync_strategy_sums(&mut self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
    }

    /// The end of a run.
    pub fn finish(mut self, game: &mut Game) -> Result<(), String> {
        self.write_back(game)
    }
}

/// What the CPU's walks over the top tree read: the traverser, the update's parameters (the CPU kernel's: DCFR
/// `R * (R > 0 ? pos : neg) + (c - v)` and `S * gamma + reach * s`; the last-iterate mode DCFR+ `max(R * pos + (c - v),
/// 0)`, no sums), the hands, the cut (subtree sizes, top flags, each unit root's place in the dispatch order), and the
/// unit roots' value rows: the GPU's first `gpu_units` in its value slots (`slots`, row `vslot[v]` of `maxh`), the CPU's
/// in `cpu` (unset: cut above, worth 0).
struct Top<'a> {
    trav: usize,
    li: bool,
    pos: f32,
    neg: f32,
    gamma: f32,
    hands: &'a [Vec<(Card, Card)>; 2],
    size: &'a [u32],
    top: &'a [bool],
    place: &'a HashMap<u32, usize>,
    gpu_units: usize,
    nt: usize,
    maxh: usize,
    vslot: &'a [u32],
    slots: &'a [f32],
    cpu: &'a [OnceLock<Vec<f32>>],
}

impl Top<'_> {
    /// The pre-order index of each child of node `v` (`k` children).
    fn children(&self, v: usize, k: usize) -> Vec<usize> {
        let mut out = Vec::with_capacity(k);
        let mut ch = v + 1;
        for _ in 0..k {
            out.push(ch);
            ch += self.size[ch] as usize;
        }
        out
    }

    /// The current strategy (regret matching, `max(R, 0) / sum`, uniform if none) of a decision, action-major.
    fn strategy(&self, a: &crate::tree::ActionNode) -> Vec<f32> {
        let na = a.children.len();
        let decoded = regrets_of(a, self.li);
        let r: &[f32] = &decoded;
        let n = r.len() / na;
        let mut den = vec![0.0f32; n];
        for i in 0..na {
            for (d, &y) in den.iter_mut().zip(&r[i * n..(i + 1) * n]) {
                *d += if y > 0.0 { y } else { 0.0 };
            }
        }
        (0..na * n)
            .map(|e| {
                let (y, h) = (r[e], e % n);
                if den[h] > 0.0 { (if y > 0.0 { y } else { 0.0 }) / den[h] } else { 1.0 / na as f32 }
            })
            .collect()
    }

    /// Reaches below a dealt card: the hands holding it at 0.
    fn deal(&self, rt: &[f32], ro: &[f32], card: Card) -> (Vec<f32>, Vec<f32>) {
        let z = |r: &[f32], q: usize| -> Vec<f32> { r.iter().zip(&self.hands[q]).map(|(&x, &(a, b))| if a == card || b == card { 0.0 } else { x }).collect() };
        (z(rt, self.trav), z(ro, 1 - self.trav))
    }

    /// Whether node `v` (not a unit root) stops the walk: not the traverser's decision and neither player reaches it
    /// (the CPU's rule, `fast::walk`: without opponent reach it is worth 0, but the traverser's decisions below still
    /// learn while it reaches them; results/b200_stall_2026-12-23).
    fn pruned(&self, node: &Node, rt: &[f32], ro: &[f32]) -> bool {
        let none = |r: &[f32]| r.iter().fold(0.0f32, |m, &x| m.max(x)) == 0.0;
        !matches!(node, Node::Action(a) if a.player == self.trav) && none(ro) && none(rt)
    }
}

/// A decision's regrets as f32: the row itself, the strategy sums of a parked last-iterate row, or an 8-bit row decoded.
fn regrets_of(a: &crate::tree::ActionNode, li: bool) -> std::borrow::Cow<'_, [f32]> {
    match a.packed.as_deref() {
        Some(pk) => {
            let mut r = vec![0.0f32; pk.entries()];
            pk.load_regrets(&mut r);
            std::borrow::Cow::Owned(r)
        }
        None if li && a.regrets.is_empty() => std::borrow::Cow::Borrowed(&a.strat_sum),
        None => std::borrow::Cow::Borrowed(&a.regrets),
    }
}

/// The CPU's units of a pass: the top tree from node `v` (pre-order index) with the reaches along the way (the top
/// decisions' current strategies, the dealt cards' hands zeroed, the CPU's cut rule), each CPU unit walked by the CPU
/// kernel where it is reached (children in parallel). GPU units are skipped (the GPU walks them meanwhile).
#[allow(clippy::too_many_arguments)]
fn walk_cpu_units(node: &mut Node, v: usize, c: &Top<'_>, rt: &[f32], ro: &[f32], board: &[Card], walker: &UnitWalker, tables: &crate::solver::Tables, t: u32) {
    if !c.top[v] {
        let k = c.place[&(v as u32)];
        if k >= c.gpu_units {
            let mut out = vec![0.0f32; c.nt];
            walker.walk(tables, node, board, c.trav, rt, ro, t, &mut out);
            let _ = c.cpu[k - c.gpu_units].set(out);
        }
        return;
    }
    if c.pruned(node, rt, ro) {
        return;
    }
    match node {
        Node::Chance(cn) => {
            let cards: Vec<Card> = cn.cards.to_vec();
            let kids = c.children(v, cards.len());
            cn.children_mut().par_iter_mut().zip(cards.par_iter()).zip(kids.par_iter()).for_each(|((child, &card), &ch)| {
                let (rt2, ro2) = c.deal(rt, ro, card);
                let b2 = [board, &[card]].concat();
                walk_cpu_units(child, ch, c, &rt2, &ro2, &b2, walker, tables, t);
            });
        }
        Node::Action(a) => {
            let strat = c.strategy(a);
            let n = c.hands[a.player].len();
            let p = a.player;
            let kids = c.children(v, a.children.len());
            a.children.par_iter_mut().zip(kids.par_iter()).enumerate().for_each(|(i, (child, &ch))| {
                let s = &strat[i * n..(i + 1) * n];
                if p == c.trav {
                    let r2: Vec<f32> = rt.iter().zip(s).map(|(&x, &y)| y * x).collect();
                    walk_cpu_units(child, ch, c, &r2, ro, board, walker, tables, t);
                } else {
                    let r2: Vec<f32> = ro.iter().zip(s).map(|(&x, &y)| y * x).collect();
                    walk_cpu_units(child, ch, c, rt, &r2, board, walker, tables, t);
                }
            });
        }
        _ => {}
    }
}

/// The CPU kernel's walk over the top tree from node `v`, the unit roots read as leaves: values of the traverser's
/// hands into `out`, the traverser's top decisions updated on the way out (children in parallel, combined in order).
/// The rules of `fast::walk`: the cut rule (`Top::pruned`); regret matching; a chance node zeroes the rows of the
/// traverser's hands that hold the card, sums in f64 and scales by its weight.
fn top_walk(node: &mut Node, v: usize, c: &Top<'_>, rt: &[f32], ro: &[f32], out: &mut [f32]) {
    let (trav, nt) = (c.trav, c.nt);
    if !c.top[v] {
        let k = c.place[&(v as u32)];
        if k < c.gpu_units {
            let at = c.vslot[v] as usize * c.maxh;
            out.copy_from_slice(&c.slots[at..at + nt]);
        } else {
            match c.cpu[k - c.gpu_units].get() {
                Some(r) => out.copy_from_slice(r),
                None => out.fill(0.0),
            }
        }
        return;
    }
    if c.pruned(node, rt, ro) {
        out.fill(0.0);
        return;
    }
    match node {
        Node::Chance(cn) => {
            let w = cn.weight;
            let cards: Vec<Card> = cn.cards.to_vec();
            let kids = c.children(v, cards.len());
            let rows: Vec<Vec<f32>> = cn
                .children_mut()
                .par_iter_mut()
                .zip(cards.par_iter())
                .zip(kids.par_iter())
                .map(|((child, &card), &ch)| {
                    let (rt2, ro2) = c.deal(rt, ro, card);
                    let mut row = vec![0.0f32; nt];
                    top_walk(child, ch, c, &rt2, &ro2, &mut row);
                    for (x, &(a, b)) in row.iter_mut().zip(&c.hands[trav]) {
                        if a == card || b == card {
                            *x = 0.0;
                        }
                    }
                    row
                })
                .collect();
            let mut acc = vec![0.0f64; nt];
            for row in &rows {
                for (s, &x) in acc.iter_mut().zip(row) {
                    *s += x as f64;
                }
            }
            for (o, s) in out.iter_mut().zip(&acc) {
                *o = (s * w) as f32;
            }
        }
        Node::Action(a) => {
            let na = a.children.len();
            let p = a.player;
            let n = c.hands[p].len();
            let strat = c.strategy(a);
            let kids = c.children(v, na);
            let cv: Vec<Vec<f32>> = a
                .children
                .par_iter_mut()
                .zip(kids.par_iter())
                .enumerate()
                .map(|(i, (child, &ch))| {
                    let s = &strat[i * n..(i + 1) * n];
                    let mut row = vec![0.0f32; nt];
                    if p == trav {
                        let r2: Vec<f32> = rt.iter().zip(s).map(|(&x, &y)| y * x).collect();
                        top_walk(child, ch, c, &r2, ro, &mut row);
                    } else {
                        let r2: Vec<f32> = ro.iter().zip(s).map(|(&x, &y)| y * x).collect();
                        top_walk(child, ch, c, rt, &r2, &mut row);
                    }
                    row
                })
                .collect();
            if p != trav {
                out.copy_from_slice(&cv[0]);
                for row in &cv[1..] {
                    for (o, &x) in out.iter_mut().zip(row) {
                        *o += x;
                    }
                }
                return;
            }
            for (h, o) in out.iter_mut().enumerate() {
                *o = cv[0][h] * strat[h];
            }
            for (i, row) in cv.iter().enumerate().skip(1) {
                for (h, o) in out.iter_mut().enumerate() {
                    *o += row[h] * strat[i * n + h];
                }
            }
            let update = |regrets: &mut [f32]| {
                for (i, row) in cv.iter().enumerate() {
                    for h in 0..n {
                        let r = &mut regrets[i * n + h];
                        let coef = if *r > 0.0 { c.pos } else { c.neg };
                        let y = *r * coef + (row[h] - out[h]);
                        *r = if c.li { y.max(0.0) } else { y };
                    }
                }
            };
            if let Some(pk) = a.packed.as_deref_mut() {
                // An 8-bit row (the compact storage, a river decision above the units): decoded, updated and encoded
                // again as the CPU kernel does (`Packed::store_regrets`).
                let mut r = vec![0.0f32; pk.entries()];
                pk.load_regrets(&mut r);
                update(&mut r);
                pk.store_regrets(&r, n);
            } else {
                let use_sums = c.li && a.regrets.is_empty();
                update(if use_sums { &mut a.strat_sum } else { &mut a.regrets });
            }
            if !c.li {
                for (e, x) in a.strat_sum.iter_mut().enumerate() {
                    *x = *x * c.gamma + strat[e] * rt[e % n];
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::kernel::{CfrVariant, KernelOptions};
    use crate::range::Range;
    use crate::tree::TreeConfig;

    const OOP: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
    const IP: &str = "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";

    /// A turn spot (50 % bets, 100 % raises, all-in, cap 2) in f32 storage, or low_memory (DCFR+ last iterate).
    fn turn(li: bool) -> Game {
        turn_in(if li { "li" } else { "f32" })
    }

    /// The turn spot in a storage: "f32", "li" (low_memory), "compact" (8-bit river rows, both levers: trimmed rows,
    /// shared rivers), "16bit" or "compact_avg" (compact without the levers, with sums; the default options).
    fn turn_in(storage: &str) -> Game {
        let li = storage != "f32";
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let make = || {
            let mut g = Game::new(cfg.clone(), [&Range::parse(OOP).unwrap(), &Range::parse(IP).unwrap()]).unwrap();
            g.rake_fraction = 0.05;
            g.rake_cap = 3.0;
            g
        };
        if storage == "16bit" {
            crate::tree::build_16bit(make)
        } else if storage == "compact_avg" {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::OFF, make);
            g.enable_compact_sums().unwrap();
            g
        } else if storage == "compact" {
            let mut g = crate::tree::build_compact_with(crate::tree::CompactLevers::ON, make);
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        } else if li {
            let mut g = crate::tree::build_without_sums(make);
            g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            g
        } else {
            make()
        }
    }

    fn answer(g: &Game) -> (f64, [f64; 2]) {
        let e = g.exploitability_per_player();
        (e[0] + e[1], g.ev_fast())
    }

    fn bits(n: &Node, out: &mut Vec<u32>) {
        match n {
            Node::Action(a) => {
                out.extend(a.regrets.iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                if let Some(pk) = a.packed.as_deref() {
                    out.extend(pk.regrets.iter().map(|&w| w as u16 as u32));
                    out.push(pk.regret_scale.to_bits());
                }
                a.children.iter().for_each(|c| bits(c, out));
            }
            Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| bits(x, out))),
            _ => {}
        }
    }

    /// Every row after the same few iterations, node by node, entry by entry (relative to the row's largest): the
    /// split agrees with the CPU kernel as closely as the subtree kernel alone does (f32 with sums and low_memory, a
    /// turn, shares 0.25 / 0.5 / 0.75, iterations 1 and 2: both traversers, the discounts, the CPU's units under the
    /// GPU's top walk). This is where a wrong reach, discount, value slot or update would show. From iteration 3 on an
    /// exact tie in one kernel's sums is broken by an ulp in the other's (one entry of this turn differs by 0.26 between
    /// the subtree kernel alone and the CPU) and the solves take different rounding paths, so the long run is checked
    /// by `split_converges_like_the_cpu_kernel`.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn split_matches_the_cpu_kernel_row_by_row() {
        if !SplitRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        fn rows(n: &Node, out: &mut Vec<Vec<f32>>) {
            match n {
                Node::Action(a) => {
                    out.push(regrets_of(a, true).to_vec());
                    if !a.regrets.is_empty() && !a.strat_sum.is_empty() {
                        out.push(a.strat_sum.to_vec());
                    }
                    a.children.iter().for_each(|c| rows(c, out));
                }
                Node::Chance(c) => c.children_iter().for_each(|(_, ch)| ch.with(|x| rows(x, out))),
                _ => {}
            }
        }
        let worst = |a: &[Vec<f32>], b: &[Vec<f32>]| {
            let mut w = 0.0f32;
            for (x, y) in a.iter().zip(b) {
                let m = x.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-3);
                for (u, v) in x.iter().zip(y) {
                    w = w.max((u - v).abs() / m);
                }
            }
            w
        };
        for storage in ["f32", "li", "compact"] {
            let li = storage != "f32";
            for iters in [1u32, 2] {
                let mut cpu = turn_in(storage);
                for _ in 0..iters {
                    cpu.iterate();
                }
                let mut g = turn_in(storage);
                let mut s = SubtreeSolver::new(&mut g).unwrap();
                s.iterate(iters).unwrap();
                s.finish(&mut g);
                let (mut rc, mut rg) = (vec![], vec![]);
                rows(&cpu.root, &mut rc);
                rows(&g.root, &mut rg);
                let alone = worst(&rc, &rg);
                for share in [0.25f32, 0.5, 0.75] {
                    let mut g = turn_in(storage);
                    let mut s = SplitRun::new(&mut g, Some(share), 4).unwrap();
                    s.iterate(&mut g, iters).unwrap();
                    s.finish(&mut g).unwrap();
                    let mut rs = vec![];
                    rows(&g.root, &mut rs);
                    assert_eq!(rs.len(), rc.len());
                    let split = worst(&rc, &rs);
                    eprintln!("{storage}, {iters} iterations, share {share}: largest gap to the CPU {split:.2e} (subtree kernel alone {alone:.2e}, low_memory {li})");
                    assert!(split <= 2.0 * alone + 1e-5, "{storage}, {iters} iterations, share {share}: gap {split} vs the subtree kernel's {alone}");
                }
            }
        }
    }

    /// The split converges as the CPU kernel does. The yardstick is the CPU's own rounding noise: the same CPU solve
    /// with one range's weights times 1 + 2^-20 (measured on this turn, f32: 0.0256 vs 0.0108 % of the pot at 500
    /// iterations). f32 with sums after 120 iterations (fixed shares and the calibrated one): exploitability within
    /// twice that noise plus a quarter of the CPU's plus 0.02 % of the pot (the GPU paths' bar). The last iterate
    /// (low_memory, compact) spikes now and then on every kernel (the CPU's compact solve of this turn: 0.75 % at
    /// iteration 1200 between 0.18 and 0.21; the reason for the spike guard), so there the best of the checks at
    /// 800, 900 and 1000 iterations is compared, as the guard reads several checks: at most 1.5x the CPU's best plus
    /// twice the noise plus 0.01 % (measured: low_memory CPU 0.037, shares 0.25 / 0.75 0.033 / 0.047). Each player's
    /// EV at the end within the two exploitabilities there (each answer is an epsilon-equilibrium). Strategy sums read
    /// between chunks, as the solve loop does; the calibrated compact run moves units across sides, 8-bit scales with
    /// them.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn split_converges_like_the_cpu_kernel() {
        if !SplitRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let runs = [
            ("f32", 120u32, vec![Some(0.25f32), Some(0.75), None]),
            ("li", 1000, vec![Some(0.25), Some(0.75)]),
            ("compact", 1000, vec![Some(0.25), Some(0.75), None]),
        ];
        for (storage, iters, shares) in runs {
            let li = storage != "f32";
            // Checks: the end (f32), or 800 / 900 / 1000 (the last iterate).
            let checks: Vec<u32> = if li { vec![iters - 200, iters - 100, iters] } else { vec![iters] };
            let best = |g: &mut dyn FnMut(u32) -> (f64, [f64; 2])| {
                let (mut b, mut last) = (f64::MAX, (0.0, [0.0; 2]));
                for &c in &checks {
                    last = g(c);
                    b = b.min(last.0);
                }
                (b, last)
            };
            let cpu_run = |w: Option<f32>| {
                let mut g = turn_in(storage);
                if let Some(x) = w {
                    for v in g.t.weights[0].iter_mut() {
                        *v *= x;
                    }
                }
                let mut done = 0;
                best(&mut |c| {
                    while done < c {
                        g.iterate();
                        done += 1;
                    }
                    answer(&g)
                })
            };
            let (ec, (ecl, vc)) = cpu_run(None);
            let (eo, _) = cpu_run(Some(1.0 + 1.0 / (1u32 << 20) as f32));
            let noise = (eo - ec).abs();
            for share in shares {
                let mut g = turn_in(storage);
                let mut s = SplitRun::new(&mut g, share, 4).unwrap();
                assert!(s.units().0 > 0 && s.units().0 < s.units().1, "both sides have units: {:?}", s.units());
                let mut done = 0;
                let (eg, (egl, vg)) = best(&mut |c| {
                    s.iterate(&mut g, c - done).unwrap();
                    done = c;
                    s.sync_strategy_sums(&mut g).unwrap();
                    answer(&g)
                });
                let used = s.share();
                s.finish(&mut g).unwrap();
                assert_eq!(g.iteration, iters);
                eprintln!("{storage}, share {share:?} (used {used:.2}): exploitability CPU {ec:.5} (rounding noise {noise:.5}) split {eg:.5}; EV {vc:?} vs {vg:?}");
                let ok = if li { eg <= 1.5 * ec + 2.0 * noise + 0.01 } else { (ec - eg).abs() <= 2.0 * noise + 0.25 * ec + 0.02 };
                assert!(ok, "{storage}, share {share:?}: exploitability {ec} vs {eg}");
                for p in 0..2 {
                    assert!((vc[p] - vg[p]).abs() <= ecl + egl + 1e-3, "{storage}, share {share:?}: EV {vc:?} vs {vg:?}");
                }
            }
        }
    }

    /// A fixed share gives the same bits on every run and with any CPU thread count (the race detector of the split:
    /// the two sides write disjoint rows and value slots).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn split_is_bit_identical_across_runs() {
        if !SplitRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        for storage in ["f32", "li", "compact"] {
            for share in [0.3f32, 0.6] {
                let mut first: Option<Vec<u32>> = None;
                for threads in [1, 4, 4] {
                    let mut g = turn_in(storage);
                    let mut s = SplitRun::new(&mut g, Some(share), threads).unwrap();
                    s.iterate(&mut g, 12).unwrap();
                    s.finish(&mut g).unwrap();
                    let mut b = vec![];
                    bits(&g.root, &mut b);
                    match &first {
                        None => first = Some(b),
                        Some(f) => assert!(f == &b, "{storage} share {share}: {threads} threads gave other bits"),
                    }
                }
            }
        }
    }

    /// Marginal bunching on the CPU+GPU split against the CPU alone (`bunching_spots`: the storages and trees the split
    /// takes), the GPU with half the work.
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn split_matches_the_cpu_with_marginal_bunching() {
        if !SplitRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let list: Vec<_> = crate::bunching_spots::spots(true).into_iter().filter(|s| split_refusal(&s.make(false)).is_none()).collect();
        assert!(list.len() >= 8, "the split takes {} of the spots", list.len());
        crate::bunching_spots::agrees_with_the_cpu(&list, &mut |g, iters| {
            let mut s = SplitRun::new(g, Some(0.5), 0)?;
            s.iterate(g, iters)?;
            s.finish(g)
        });
    }

    /// What the split refuses, with the reason, and a tree whose rows the GPU copies (it runs).
    #[test]
    #[cfg_attr(miri, ignore = "Metal (objc2 calls into the GPU driver), which Miri cannot run")]
    fn split_refusals() {
        if !SplitRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let mut g = turn(false);
        assert!(SplitRun::new(&mut g, Some(1.5), 0).err().unwrap().contains("between 0 and 1"));
        // Exact bunching: the subtree kernel's refusal, with the reason.
        let mut g = turn(false);
        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let b = crate::bunching::Bunching::new(&folds, &parse_board("Ks 7d 2c 5h").unwrap(), crate::bunching::BunchingMethod::Exact).unwrap();
        g.set_bunching(&b).unwrap();
        assert!(SplitRun::new(&mut g, Some(0.5), 0).err().unwrap().contains("bunching"));
        // The storages the split's CPU half cannot hold: 16-bit (the subtree kernel alone takes it) and compact with
        // sums (no GPU kernel does, also with the default options). f32, low_memory and compact are accepted.
        let mut g = turn_in("16bit");
        assert!(g.is_compressed() && crate::gpu_kernel::subtree_unsupported(&g).is_none());
        assert!(split_refusal(&g).unwrap().contains("16bit"));
        assert!(SplitRun::new(&mut g, Some(0.5), 0).err().unwrap().contains("16bit"));
        let mut g = turn_in("compact_avg");
        assert!(g.is_compact() && g.has_compact_sums());
        assert!(SplitRun::new(&mut g, Some(0.5), 0).err().unwrap().contains("compact_avg"));
        assert!(SubtreeSolver::new(&mut g).err().unwrap().contains("compact_avg"));
        assert!(crate::gpu::GpuSolver::new(&mut g).err().unwrap().contains("compact_avg"));
        for storage in ["f32", "li", "compact"] {
            assert_eq!(split_refusal(&turn_in(storage)), None, "{storage}");
        }
        // A small river (its arena under one 16 KB page: the GPU copies the rows, and the split keeps the copies in
        // step): runs, and agrees with the CPU after 200 iterations within the GPU paths' bar.
        let mut cfg = TreeConfig { board: parse_board("Ks 7d 2c 5h 9s").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![50.0];
            cfg.sizes[p][2].raise = vec![100.0];
        }
        let make = || Game::new(cfg.clone(), [&Range::parse(OOP).unwrap(), &Range::parse(IP).unwrap()]).unwrap();
        let (mut cpu, mut g) = (make(), make());
        for _ in 0..200 {
            cpu.iterate();
        }
        let mut s = SplitRun::new(&mut g, Some(0.5), 0).unwrap();
        s.iterate(&mut g, 200).unwrap();
        s.finish(&mut g).unwrap();
        let (ec, eg) = (answer(&cpu).0, answer(&g).0);
        assert!((ec - eg).abs() <= 0.25 * ec + 0.02, "river with copied rows: exploitability CPU {ec} split {eg}");
    }
}
