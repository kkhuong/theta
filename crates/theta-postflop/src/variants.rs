//! `Game::iterate_with`: the fast kernel of `fast.rs` with the options of `crate::kernel`
//! (CFR variants, regret-based pruning). The default options call `fast::walk` itself, so they
//! give `Game::iterate`'s bits. Terminals, chance nodes, isomorphism, bunching, locks and 16-bit
//! storage are those of `fast.rs`; only the decision update differs.

use std::sync::atomic::Ordering::Relaxed;

use rayon::prelude::*;

use super::super::averaging::DEFAULT;
use super::super::{Discount, Game, Rake, Tables};
use super::{add_incentives, chance_sum, deal, fold_terminal, iso_reps, no_reach, regret_match_into, river, river_in_phases, showdown_terminal, Buf, Own, Pay, PayKind};
use crate::kernel::{Aux, Kernel, KernelOptions, SolveReport, Step};
use theta_runtime::gains::{Reached, Target};
use crate::tree::Node;

/// What one update walk does: the step, and the pruning rule when this iteration prunes.
#[derive(Clone, Copy)]
pub(super) struct Ctx<'k> {
    step: Step,
    /// `Some`: prune this iteration.
    prune: Option<crate::kernel::Pruning>,
    k: &'k Kernel,
}

impl<'k> Ctx<'k> {
    /// `k`'s step of iteration `t`, nothing pruned.
    pub(super) fn unpruned(k: &'k Kernel, t: u32) -> Ctx<'k> {
        Ctx { step: k.opts.variant.step(t), prune: None, k }
    }
}

impl Game {
    /// One iteration of the fast kernel with `kernel`'s options (`crate::kernel`): the CFR
    /// variant and regret-based pruning. `KernelOptions::default()` is `iterate()` (same bits).
    /// Keep one `Kernel` per game for the whole solve (the predictive variants store their
    /// predictions in it).
    pub fn iterate_with(&mut self, kernel: &mut Kernel) {
        let opts = kernel.opts;
        let li = opts.last_iterate || opts.variant.last_iterate_only() || (!self.last_iterate && !self.compact_sums && self.is_compact());
        if li != self.last_iterate {
            self.set_last_iterate(li);
        }
        self.unpark_last_iterate();
        self.settle_averaging(opts.variant);
        // `iterate` lends out the game's own kernel: `iterate_dcfr` below reads the hold from the game.
        let hold = kernel.hold_from.or(self.kernel.hold_from);
        self.kernel.hold_from = hold;
        if opts == KernelOptions::default() {
            return self.iterate_dcfr(DEFAULT);
        }
        // The other averaging weights differ in the sums' factor only: the same loop (`averaging.rs`).
        if let (Some(g), None, false) = (opts.variant.averaging(), opts.prune, self.last_iterate) {
            return self.iterate_dcfr(g);
        }
        self.iteration += 1;
        let t = self.iteration;
        let mut step = opts.variant.step(t);
        if hold.is_some_and(|h| t >= h) {
            (step.pos, step.hat) = (step.pos.max(1.0), step.hat.max(1.0));
        }
        // Pruning is for the regret-matching variants only (the scale-invariant ones play a
        // shifted strategy).
        let prune = opts.prune.filter(|p| opts.variant.si().is_none() && t >= p.warmup && (p.revisit == 0 || t % p.revisit != 0));
        if step.predictive && kernel.aux.is_none() {
            kernel.aux = Some(Aux::default());
        }
        let rake = Rake { fraction: self.rake_fraction, cap: self.rake_cap };
        let table = self.payoff.clone();
        let kind = match table.as_deref() {
            Some(t) => PayKind::Table(t),
            None => PayKind::Chips(rake, self.rake_folds),
        };
        let pay = Pay::new(kind, &self.cfg.board);
        let mut aux = kernel.aux.take();
        {
            let ctx = Ctx { step, prune, k: kernel };
            for trav in 0..2 {
                let mut out = vec![0.0f32; self.t.hands[trav].len()];
                match opts.variant.si() {
                    Some(si) => {
                        let mut tl = (si == crate::kernel::Si::Ireg).then(|| vec![0.0f32; out.len()]);
                        let t = tl.as_deref_mut().map(|o| Tilde { reach: &self.t.weights[1 - trav], out: o });
                        walk_si(&self.t, &mut self.root, aux.as_mut(), trav, &self.t.weights[trav], &self.t.weights[1 - trav], ctx, si, pay, &mut out, t)
                    }
                    None => walk_k(&self.t, &mut self.root, aux.as_mut(), trav, &self.t.weights[trav], &self.t.weights[1 - trav], ctx, pay, &mut out),
                }
            }
        }
        kernel.aux = aux;
        self.tie_suit_twins();
    }
}

impl Game {
    /// The CFR variant `iterate` uses from now on (`crate::kernel::CfrVariant`; default DCFR).
    /// Changing it mid-solve keeps the regrets and sums and the iteration count continues, except between the DCFR
    /// averaging weights (`dcfr`, `dcfr-g3`, `dcfr-g4`): the averages then start again (`averaging.rs`).
    pub fn set_cfr_variant(&mut self, v: crate::kernel::CfrVariant) {
        self.kernel.opts = crate::kernel::KernelOptions { variant: v, ..self.kernel.opts }.as_run();
    }

    /// From iteration `from` on, keep positive regrets whole instead of discounting them (`None`, the default: DCFR's
    /// discount x / (x + 1), x = (t-1)^1.5, for the whole solve). A hand's step is about its instantaneous regret over the
    /// sum of its positive regrets; the late discount lets that sum shrink until the alternating updates overshoot and the
    /// current strategy jumps (results/late_jumps_2026-12-24). CPU only: the GPU refuses it.
    pub fn set_regret_hold(&mut self, from: Option<u32>) {
        self.kernel.hold_from = from;
    }

    /// `set_regret_hold`'s iteration.
    pub fn regret_hold(&self) -> Option<u32> {
        self.kernel.hold_from
    }

    /// Regret-based pruning in `iterate` (`None`: off, the default). Exploitability and every
    /// reader still walk the whole tree. Not taken by a variant that never prunes (`KernelOptions::as_run`), and such a variant takes it off for good:
    /// it stays off when another variant follows.
    pub fn set_pruning(&mut self, p: Option<crate::kernel::Pruning>) {
        self.kernel.opts = crate::kernel::KernelOptions { prune: p, ..self.kernel.opts }.as_run();
    }

    /// The pruning `p` with the variant set before, also one that nothing else lets prune (`KernelOptions::as_run`): for tests and measurements.
    #[doc(hidden)]
    pub fn prune_all_the_same(&mut self, p: crate::kernel::Pruning) {
        self.kernel.opts.prune = Some(p);
    }

    /// What the predictive variants keep between iterations (`save`).
    pub(crate) fn predictions(&self) -> Option<&crate::kernel::Aux> {
        self.kernel.aux.as_ref()
    }

    pub(crate) fn take_predictions(&mut self) -> Option<crate::kernel::Aux> {
        self.kernel.aux.take()
    }

    pub(crate) fn set_predictions(&mut self, aux: Option<crate::kernel::Aux>) {
        self.kernel.aux = aux;
    }

    /// The options `iterate` uses.
    pub fn kernel_options(&self) -> KernelOptions {
        self.kernel.opts
    }

    /// Set every kernel option at once (`set_cfr_variant` + `set_pruning` + last iterate).
    /// `last_iterate` (forced by `ireg-prm+`) frees the strategy sums: the answer is then the
    /// current strategy (E3). Turning it off again starts the sums from zero.
    pub fn set_kernel_options(&mut self, o: KernelOptions) {
        let mut o = o.as_run();
        // The compact storage holds no sums anywhere (`tree::build_compact`): always the last iterate, unless it was
        // given sums (`enable_compact_sums`, storage compact_avg).
        o.last_iterate |= o.variant.last_iterate_only() || (self.is_compact() && !self.compact_sums);
        if self.compact_sums && o.last_iterate {
            // Back to the plain compact storage: the sums are dropped below (f32 rows) and here (8-bit rows).
            self.compact_sums = false;
            fn drop8(n: &mut Node) {
                match n {
                    Node::Action(a) => {
                        if let Some(pk) = a.packed.as_deref_mut().filter(|p| p.has_sums8()) {
                            pk.strat = crate::arena::Row::new();
                        }
                        a.children.iter_mut().for_each(drop8);
                    }
                    Node::Chance(c) => c.built_children_mut().iter_mut().for_each(drop8),
                    _ => {}
                }
            }
            drop8(&mut self.root);
        }
        self.kernel.opts = o;
        self.set_last_iterate(o.last_iterate);
    }

    /// Whether low-memory mode is on (the strategy sums are freed).
    pub fn is_last_iterate(&self) -> bool {
        self.last_iterate
    }

    /// Low-memory mode (`KernelOptions::last_iterate`): `on` frees every strategy sum (f32
    /// storage); off allocates them again (zero). Readers (`average_of`) use the regret match
    /// of the regrets where a node has no sums.
    fn set_last_iterate(&mut self, on: bool) {
        self.unpark_last_iterate();
        if on == self.last_iterate {
            return;
        }
        self.last_iterate = on;
        if on {
            // Every sum row dropped: the sums' arena goes with the last one.
            fn free(n: &mut Node) {
                match n {
                    Node::Action(a) => {
                        match a.packed.as_deref_mut() {
                            None => a.strat_sum = crate::arena::Row::new(),
                            // 16-bit rows too: left there, never written again, they read as the answer (uniform).
                            Some(pk) if !pk.is_fp8() => pk.strat = crate::arena::Row::new(),
                            Some(_) => {}
                        }
                        a.children.par_iter_mut().for_each(free);
                    }
                    // Shared river subtrees (compact storage) hold no f32 rows.
                    Node::Chance(c) => c.built_children_mut().par_iter_mut().for_each(free),
                    _ => {}
                }
            }
            free(&mut self.root);
            return;
        }
        // Zero sums again, in one new arena laid out depth-first (as `Builder` does).
        fn need(n: &Node) -> usize {
            match n {
                Node::Action(a) => {
                    let own = if a.packed.is_none() && a.strat_sum.len() != a.regrets.len() { a.regrets.len() } else { 0 };
                    own + a.children.iter().map(need).sum::<usize>()
                }
                Node::Chance(c) => c.built_children().iter().map(need).sum(),
                _ => 0,
            }
        }
        fn give(n: &mut Node, arena: &mut crate::arena::Arena<f32>) {
            match n {
                Node::Action(a) => {
                    if a.packed.is_none() && a.strat_sum.len() != a.regrets.len() {
                        a.strat_sum = arena.row(a.regrets.len());
                    }
                    match a.packed.as_deref_mut() {
                        Some(pk) if !pk.is_fp8() && pk.strat.is_empty() => {
                            pk.strat = crate::arena::Row::zeros(pk.entries());
                            pk.strat_scale = 0.0;
                        }
                        _ => {}
                    }
                    a.children.iter_mut().for_each(|c| give(c, arena));
                }
                Node::Chance(c) => c.built_children_mut().iter_mut().for_each(|c| give(c, arena)),
                _ => {}
            }
        }
        let mut arena = crate::arena::Arena::with_capacity(need(&self.root));
        give(&mut self.root, &mut arena);
    }

    /// Low-memory mode, after solving: move each decision's regrets, floored at 0, into its
    /// strategy sums (no copy), so every reader of `strat_sum` (`average`) reads the last
    /// iterate. `iterate` moves them back first (DCFR's negative regrets are then 0). Nodelocked hands get their rows here: their regrets need not hold
    /// them (a player model put on an opened file, a hero whose regrets start from nothing), and a reader of parked rows does not ask for the nodelock.
    pub fn park_last_iterate(&mut self) {
        if !self.last_iterate || self.parked {
            return;
        }
        fn go(n: &mut Node, depth: usize) {
            match n {
                Node::Action(a) => {
                    if a.packed.is_none() && !a.regrets.is_empty() {
                        let mut r = std::mem::take(&mut a.regrets);
                        r.iter_mut().for_each(|x| *x = x.max(0.0));
                        a.play_locked(&mut r);
                        // Sums of nodes built later (an isomorphic tree expanded) are replaced.
                        a.strat_sum = r;
                    }
                    if depth < 3 {
                        a.children.par_iter_mut().for_each(|c| go(c, depth + 1));
                    } else {
                        a.children.iter_mut().for_each(|c| go(c, depth + 1));
                    }
                }
                // Shared river subtrees (compact storage) hold no f32 rows.
                Node::Chance(c) => {
                    if depth < 3 {
                        c.built_children_mut().par_iter_mut().for_each(|c| go(c, depth + 1));
                    } else {
                        c.built_children_mut().iter_mut().for_each(|c| go(c, depth + 1));
                    }
                }
                _ => {}
            }
        }
        go(&mut self.root, 0);
        self.parked = true;
    }

    /// Undo `park_last_iterate` (called by `iterate`).
    pub fn unpark_last_iterate(&mut self) {
        if !self.parked {
            return;
        }
        fn go(n: &mut Node, depth: usize) {
            match n {
                Node::Action(a) => {
                    if a.packed.is_none() && a.regrets.is_empty() && !a.strat_sum.is_empty() {
                        a.regrets = std::mem::take(&mut a.strat_sum);
                    }
                    if depth < 3 {
                        a.children.par_iter_mut().for_each(|c| go(c, depth + 1));
                    } else {
                        a.children.iter_mut().for_each(|c| go(c, depth + 1));
                    }
                }
                // Shared river subtrees (compact storage) hold no f32 rows.
                Node::Chance(c) => {
                    if depth < 3 {
                        c.built_children_mut().par_iter_mut().for_each(|c| go(c, depth + 1));
                    } else {
                        c.built_children_mut().iter_mut().for_each(|c| go(c, depth + 1));
                    }
                }
                _ => {}
            }
        }
        go(&mut self.root, 0);
        self.parked = false;
    }

    /// Pruning counters of `iterate` since the last call.
    pub fn kernel_stats(&self) -> crate::kernel::KernelStats {
        self.kernel.take_stats()
    }

    /// Bytes the kernel holds beyond the tree (the predictions of `pcfr+` / `pdcfr+`).
    pub fn kernel_extra_bytes(&self) -> usize {
        self.kernel.extra_bytes()
    }
}

/// `Discount` of `fast::walk` for a non-clipping, non-predictive step (used by tests).
#[allow(dead_code)]
fn discount(s: Step) -> Discount {
    Discount { pos: s.pos, neg: s.neg, strat: s.strat }
}

/// Children of `aux` matched to `k` children (resized on a shape change), or `None`s.
fn kids(aux: Option<&mut Aux>, k: usize) -> Vec<Option<&mut Aux>> {
    match aux {
        Some(a) => {
            if a.kids.len() != k {
                a.kids.clear();
                a.kids.resize_with(k, Aux::default);
            }
            a.kids.iter_mut().map(Some).collect()
        }
        None => (0..k).map(|_| None).collect(),
    }
}

/// `walk_k` for one subtree in the last-iterate mode of `k` at iteration `t`, without pruning or predictions (the GPU
/// split's CPU units: `solver::UnitWalker`).
// Used only by the GPU split (`crate::gpu_split`, feature gpu on macOS).
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn walk_last_iterate(g: &Tables, node: &mut Node, k: &Kernel, t: u32, trav: usize, rt: &[f32], ro: &[f32], pay: Pay<'_>, out: &mut [f32]) {
    let ctx = Ctx::unpruned(k, t);
    walk_k(g, node, None, trav, rt, ro, ctx, pay, out)
}

/// `fast::walk` with a variant's step. River subtrees go through `river::walk_k` (the same bits) unless the variant
/// predicts, adapts or prunes.
#[allow(clippy::too_many_arguments)]
fn walk_k(
    g: &Tables,
    node: &mut Node,
    aux: Option<&mut Aux>,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: Ctx<'_>,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    let plain = aux.is_none() && ctx.k.opts.prune.is_none() && !ctx.step.predictive && ctx.step.adaptive.is_none();
    if plain && river_in_phases(g, node) && !no_reach(reach_o) && river::fits(node) {
        return river::walk_k(g, node, trav, reach_t, reach_o, ctx, pay, out);
    }
    walk_k_nodes(g, node, aux, trav, reach_t, reach_o, ctx, pay, out)
}

/// `walk_k` at one node (as `fast::walk_nodes`).
#[allow(clippy::too_many_arguments)]
pub(super) fn walk_k_nodes(
    g: &Tables,
    node: &mut Node,
    aux: Option<&mut Aux>,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: Ctx<'_>,
    pay: Pay<'_>,
    out: &mut [f32],
) {
    let own = matches!(node, Node::Action(a) if a.player == trav);
    if !own && no_reach(reach_o) {
        // Worth 0; our decisions below still learn while we reach them (`fast::zero_opponent`,
        // results/b200_stall_2026-12-23).
        out.fill(0.0);
        if no_reach(reach_t) {
            return;
        }
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => return,
            Node::Chance(_) => {}
            Node::Action(a) => {
                let nt = out.len();
                let par = a.board.len() < crate::kernel::split_below() && a.children.len() > 1;
                let ax = kids(aux, a.children.len());
                let one = |(child, mut x): (&mut Node, Option<&mut Aux>)| {
                    let mut row = Buf::new(nt);
                    walk_k_nodes(g, child, x.as_deref_mut(), trav, reach_t, reach_o, ctx, pay, &mut row);
                };
                if par {
                    a.children.par_iter_mut().zip(ax.into_par_iter()).for_each(one);
                } else {
                    a.children.iter_mut().zip(ax).for_each(one);
                }
                return;
            }
        }
    }
    match node {
        Node::Fold { folder, pot, invested, .. } => {
            if ctx.k.opts.prune.is_some() {
                ctx.k.terminals.fetch_add(1, Relaxed);
            }
            fold_terminal(g, trav, reach_o, pay.fold(trav, *folder, *pot, *invested), pay.board, out)
        }
        Node::Showdown { pot, invested, table, .. } => {
            if ctx.k.opts.prune.is_some() {
                ctx.k.terminals.fetch_add(1, Relaxed);
            }
            let c = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, reach_o, c, pay.board, out)
        }
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let k = ch.cards.len();
            let mut cfv = Buf::new(k * n);
            let reps = iso_reps(g, &ch.board, &ch.cards);
            let ax = kids(aux, k);
            // Shared river subtrees (compact storage) as instances (`crate::rivers`), not built where the walk would
            // not enter.
            ch.par_children_mut(cfv.chunks_mut(n).zip(ax).collect(), |i, c, child, (row, mut a)| {
                if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                    return;
                }
                let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                if child.first_player() != Some(trav) && no_reach(&ro) && no_reach(&rt) {
                    row.fill(0.0);
                } else {
                    child.with(|child| walk_k(g, child, a.as_deref_mut(), trav, &rt, &ro, ctx, pay.deal(c), row));
                }
                for &h in &g.card_hands[trav][c as usize] {
                    row[h as usize] = 0.0;
                }
            });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below();
            let step = ctx.step;
            let mut aux = aux;
            if let Some(x) = aux.as_deref_mut() {
                if step.predictive && x.pred.len() != n_act * n {
                    x.pred = vec![0.0; n_act * n];
                }
                if step.adaptive.is_some() && x.acc.len() != 2 * n {
                    x.acc = vec![0.0; 2 * n];
                }
            }
            let mut unpacked = a.packed.as_ref().map(|pk| {
                let mut b = Buf::new(n_act * n);
                pk.load_regrets(&mut b);
                b
            });
            let mut strat = Buf::new(n_act * n);
            {
                let regrets: &[f32] = unpacked.as_deref().unwrap_or(&a.regrets[..]);
                match aux.as_deref().filter(|_| step.predictive) {
                    Some(x) => {
                        // Optimistic regrets: this iteration's discount of R plus the prediction
                        // (with its own step: SAPCFR+ 1/3, APCFR+ adaptive per hand).
                        let mut q = Buf::new(n_act * n);
                        match step.adaptive {
                            None => {
                                for ((q, &r), &m) in q.iter_mut().zip(regrets).zip(&x.pred) {
                                    *q = r * step.hat + m * step.pred;
                                }
                            }
                            Some(amax) => {
                                let w: Vec<f32> = (0..n)
                                    .map(|h| {
                                        let (num, den) = (x.acc[h], x.acc[n + h]);
                                        let a = if den > 0.0 { (num / den).sqrt().min(amax) } else { amax };
                                        1.0 / (1.0 + a)
                                    })
                                    .collect();
                                for (qrow, (rrow, mrow)) in q.chunks_exact_mut(n).zip(regrets.chunks_exact(n).zip(x.pred.chunks_exact(n))) {
                                    for (((q, &r), &m), &w) in qrow.iter_mut().zip(rrow).zip(mrow).zip(&w) {
                                        *q = r * step.hat + m * w;
                                    }
                                }
                            }
                        }
                        regret_match_into(&q, n, &mut strat);
                    }
                    None => regret_match_into(regrets, n, &mut strat),
                }
            }
            if let Some(l) = crate::tree::lock_of(&a.extra) {
                for (srow, lrow) in strat.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
                    for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                        if m {
                            *s = x;
                        }
                    }
                }
            }
            let base = if p == trav { reach_t } else { reach_o };
            let mut reach = Buf::copy_of(&strat);
            for row in reach.chunks_exact_mut(n) {
                for (r, &b) in row.iter_mut().zip(base) {
                    *r *= b;
                }
            }
            // Pruning: the traverser's actions played by no hand and far enough below the
            // hand's best regret. Never at locked nodes.
            let mut skip = vec![false; n_act];
            let learns = !a.locked && a.strategy_lock().is_none() && a.frozen().is_none();
            if p == trav && learns {
                if let Some(pr) = ctx.prune {
                    let th = pr.threshold;
                    let regrets: &[f32] = unpacked.as_deref().unwrap_or(&a.regrets[..]);
                    let mut best = Buf::copy_of(&regrets[..n]);
                    for row in regrets[n..].chunks_exact(n) {
                        for (b, &r) in best.iter_mut().zip(row) {
                            *b = b.max(r);
                        }
                    }
                    for (act, s) in skip.iter_mut().enumerate() {
                        let (srow, rrow) = (&strat[act * n..(act + 1) * n], &regrets[act * n..(act + 1) * n]);
                        *s = (0..n).all(|h| (pr.unreached && reach_t[h] == 0.0) || (srow[h] == 0.0 && rrow[h] <= -th * best[h]));
                    }
                    // Keep at least one action walked (all-zero rows cannot happen: regret
                    // matching sums to one).
                    if skip.iter().all(|&s| s) {
                        skip.fill(false);
                    }
                    ctx.k.decisions.fetch_add(1, Relaxed);
                    ctx.k.pruned.fetch_add(skip.iter().filter(|&&s| s).count() as u64, Relaxed);
                }
            }
            let mut cfv = Buf::new(n_act * nt);
            let mut ax = kids(aux.as_deref_mut().map(|x| &mut *x), n_act);
            let run = |(i, (row, ((child, r), x))): (usize, (&mut [f32], ((&mut Node, &[f32]), &mut Option<&mut Aux>)))| {
                if skip[i] {
                    row.fill(0.0);
                    return;
                }
                if p == trav {
                    walk_k(g, child, x.as_deref_mut(), trav, r, reach_o, ctx, pay, row)
                } else {
                    walk_k(g, child, x.as_deref_mut(), trav, reach_t, r, ctx, pay, row)
                }
            };
            if par && n_act > 1 {
                cfv.par_chunks_mut(nt)
                    .zip(a.children.par_iter_mut().zip(reach.par_chunks(n)).zip(ax.par_iter_mut()))
                    .enumerate()
                    .for_each(run);
            } else {
                cfv.chunks_mut(nt)
                    .zip(a.children.iter_mut().zip(reach.chunks(n)).zip(ax.iter_mut()))
                    .enumerate()
                    .for_each(run);
            }
            drop(ax);
            if p != trav {
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
                return;
            }
            add_incentives(g, a, trav, reach_o, pay.board, &mut cfv);
            // Pruning ignores hands of ours that do not reach the node: such a hand would play a skipped action here, so
            // its value is not known this iteration. It goes up as a NaN and stops at the decision where the hand turns
            // away (it plays that action with probability 0): the regret that would learn from it stays as it is, like
            // a skipped action's. Until 2026-12-23 the hand got the mean value of the walked actions instead, and nine
            // iterations in ten the decision above learned from that made-up number: solves with pruning stalled
            // (results/reference_fuzz_2026-12-23: 0.8 % of the pot with dcfr).
            let mut unknown: Option<Vec<bool>> = None;
            let mut held: Vec<usize> = vec![];
            if ctx.prune.is_some() {
                let mut unk = vec![false; n];
                for act in 0..n_act {
                    for h in 0..n {
                        let i = act * n + h;
                        if skip[act] {
                            unk[h] |= strat[i] > 0.0;
                        } else if cfv[i].is_nan() {
                            cfv[i] = 0.0;
                            if strat[i] > 0.0 {
                                unk[h] = true;
                            } else {
                                held.push(i);
                            }
                        }
                    }
                }
                unknown = unk.iter().any(|&u| u).then_some(unk);
            }
            out.copy_from_slice(&cfv[..n]);
            for (o, s) in out.iter_mut().zip(&strat[..n]) {
                *o *= *s;
            }
            for (crow, srow) in cfv[n..].chunks_exact(n).zip(strat[n..].chunks_exact(n)) {
                for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                    *o += c * s;
                }
            }
            if let Some(unk) = &unknown {
                for (o, _) in out.iter_mut().zip(unk).filter(|x| *x.1) {
                    *o = f32::NAN;
                }
            }
            if a.locked {
                return;
            }
            update_k(a, n, ctx, (unpacked.as_deref_mut(), &reach), &cfv, out, ctx.prune.is_some().then_some(Pruned { skip: &skip, unknown: unknown.as_deref(), held: &held }), aux);
        }
    }
}

/// What a pruning iteration does not learn from at a decision: the skipped actions, the hands of unknown value (NaN in the
/// node's values), and the entries (action x hands + hand, ascending) whose value from below is unknown.
#[derive(Clone, Copy)]
pub(super) struct Pruned<'a> {
    pub skip: &'a [bool],
    pub unknown: Option<&'a [bool]>,
    pub held: &'a [usize],
}

/// `walk_k`'s regret and strategy-sum updates at a traverser's decision that is not locked: `down` its decoded regrets
/// (packed storage) and reaches, `cfv` its action rows, `out` the node's values; `pruned` what a pruning iteration leaves out.
#[allow(clippy::too_many_arguments)]
pub(super) fn update_k(a: &mut crate::tree::ActionNode, n: usize, ctx: Ctx<'_>, down: (Option<&mut [f32]>, &[f32]), cfv: &[f32], out: &[f32], pruned: Option<Pruned<'_>>, aux: Option<&mut Aux>) {
    let (mut unpacked, reach) = down;
    let step = ctx.step;
    let n_act = a.actions.len();
    let (pos, neg, clip, inst) = (step.pos, step.neg, step.clip, step.inst);
    let (skip, held) = (pruned.map(|p| p.skip), pruned.map_or(&[][..], |p| p.held));
    // Hands that learn nothing here: nodelocked or frozen ones, and those of unknown value.
    let both: Vec<bool>;
    let mask = match (crate::tree::learn_mask(&a.extra), pruned.and_then(|p| p.unknown)) {
        (Some(x), Some(y)) => {
            both = x.iter().zip(y).map(|(&x, &y)| x || y).collect();
            Some(&both[..])
        }
        (x, y) => x.or(y),
    };
    // A hand under a lock of Pio's plays its regrets as they are: no prediction beside them.
    let still: Option<Vec<bool>> = a.frozen().filter(|_| a.strategy_lock().is_none()).map(<[bool]>::to_vec);
    let regrets: &mut [f32] = match unpacked.as_deref_mut() {
        Some(b) => b,
        None => &mut a.regrets,
    };
    let kept: Vec<f32> = held.iter().map(|&i| regrets[i]).collect();
    // A row's entries that a pruning iteration knows nothing about: their predictions stay too.
    let known = |act: usize, h: usize| !out[h].is_nan() && held.binary_search(&(act * n + h)).is_err();
    let (mut pred, mut acc) = match aux.filter(|_| step.predictive) {
        Some(x) => (Some(&mut x.pred[..]), Some(&mut x.acc[..]).filter(|a| !a.is_empty())),
        None => (None, None),
    };
    for (act, (rrow, crow)) in regrets.chunks_exact_mut(n).zip(cfv.chunks_exact(n)).enumerate() {
        if skip.is_some_and(|s| s[act]) {
            continue;
        }
        // APCFR+: |r_t - r_t-1|^2 and |R_t+1 - R_t|^2 per hand (old R kept for the second).
        let old = acc.is_some().then(|| Buf::copy_of(rrow));
        match mask {
            None if clip && inst == 1.0 => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    *x = (*x * coef + (c - v)).max(0.0);
                }
            }
            None if inst == 1.0 => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    *x = *x * coef + (c - v);
                }
            }
            None => {
                for ((x, &c), &v) in rrow.iter_mut().zip(crow).zip(out.iter()) {
                    let coef = if *x > 0.0 { pos } else { neg };
                    let y = *x * coef + inst * (c - v);
                    *x = if clip { y.max(0.0) } else { y };
                }
            }
            Some(mask) => {
                for (((x, &c), &v), &m) in rrow.iter_mut().zip(crow).zip(out.iter()).zip(mask) {
                    if !m {
                        let coef = if *x > 0.0 { pos } else { neg };
                        let y = *x * coef + inst * (c - v);
                        *x = if clip { y.max(0.0) } else { y };
                    }
                }
            }
        }
        if let (Some(a), Some(old), Some(p)) = (acc.as_deref_mut(), old.as_deref(), pred.as_deref()) {
            let m_old = &p[act * n..(act + 1) * n];
            for h in (0..n).filter(|&h| pruned.is_none() || known(act, h)) {
                let dr = (crow[h] - out[h]) - m_old[h];
                let dq = rrow[h] - old[h];
                a[h] += dr * dr;
                a[n + h] += dq * dq;
            }
        }
        if let Some(p) = pred.as_deref_mut() {
            for (h, ((m, &c), &v)) in p[act * n..(act + 1) * n].iter_mut().zip(crow).zip(out.iter()).enumerate() {
                if pruned.is_none() || known(act, h) {
                    *m = c - v;
                }
            }
            for h in still.iter().flat_map(|f| (0..n).filter(|&h| f[h])) {
                p[act * n + h] = 0.0;
            }
        }
    }
    for (&i, &r) in held.iter().zip(&kept) {
        regrets[i] = r;
    }
    let gamma = step.strat;
    // A hand of unknown value does not reach the node: it adds nothing to its sums, which are discounted as every hand's are.
    let update = |s: &mut [f32]| match crate::tree::learn_mask(&a.extra) {
        None => {
            for (x, &r) in s.iter_mut().zip(reach.iter()) {
                *x = *x * gamma + r;
            }
        }
        Some(mask) => {
            for (srow, rrow) in s.chunks_exact_mut(n).zip(reach.chunks_exact(n)) {
                for ((x, &r), &m) in srow.iter_mut().zip(rrow).zip(mask) {
                    if !m {
                        *x = *x * gamma + r;
                    }
                }
            }
        }
    };
    let sums = !ctx.k.opts.last_iterate && !ctx.k.opts.variant.last_iterate_only();
    if let Some(pk) = a.packed.as_deref_mut() {
        pk.store_regrets(unpacked.as_deref().unwrap(), n);
        if sums {
            let mut ss = Buf::new(n_act * n);
            pk.load_strat(&mut ss);
            update(&mut ss);
            pk.store_strat(&ss);
        }
    } else if sums && !a.strat_sum.is_empty() {
        update(&mut a.strat_sum);
    }
}

// ------------------------------------------------------------------ scale-invariant PRM+ (E2/E3)

/// The shift `gamma` with `sum_i max(w_i - gamma, 0)^2 = norm^2` (`norm > 0`), in f64: the
/// active set is the largest entries; the first `k` whose root lies at or above the next entry
/// is it (the sum is decreasing in `gamma`). `w` is sorted in place (descending).
pub(crate) fn equal_norm_shift(w: &mut [f64], norm: f64) -> f64 {
    // Insertion sort: a decision has a handful of actions.
    for i in 1..w.len() {
        let mut j = i;
        while j > 0 && w[j - 1] < w[j] {
            w.swap(j - 1, j);
            j -= 1;
        }
    }
    let n2 = norm * norm;
    let (mut sum, mut sq) = (0.0f64, 0.0f64);
    let mut g = w[0] - norm;
    for k in 1..=w.len() {
        sum += w[k - 1];
        sq += w[k - 1] * w[k - 1];
        let kf = k as f64;
        let disc = (sum * sum - kf * (sq - n2)).max(0.0);
        g = (sum - disc.sqrt()) / kf;
        if k == w.len() || g >= w[k] {
            break;
        }
    }
    g
}

/// Played strategy of a scale-invariant learner for every hand (action-major `n_act x n`):
/// `z = normalise([q + m - gamma]+)` with `|[q + m - gamma]+|_2 = |q|_2`; a hand with `q = 0`
/// plays uniformly (its `m` is ignored). `shift[h]` gets gamma (NaN for `q = 0`).
fn si_strategy(q: &[f32], m: &[f32], n: usize, z: &mut [f32], shift: &mut [f32]) {
    let k = q.len() / n;
    let mut w = [0.0f64; 64];
    let mut sorted = [0.0f64; 64];
    assert!(k <= 64, "{k} actions");
    for h in 0..n {
        let mut norm = 0.0f64;
        for a in 0..k {
            let x = q[a * n + h] as f64;
            norm += x * x;
        }
        if norm <= 0.0 {
            for a in 0..k {
                z[a * n + h] = 1.0 / k as f32;
            }
            shift[h] = f32::NAN;
            continue;
        }
        for a in 0..k {
            w[a] = q[a * n + h] as f64 + m[a * n + h] as f64;
        }
        sorted[..k].copy_from_slice(&w[..k]);
        let g = equal_norm_shift(&mut sorted[..k], norm.sqrt());
        let mut tot = 0.0f64;
        for x in &w[..k] {
            tot += (x - g).max(0.0);
        }
        for a in 0..k {
            z[a * n + h] = ((w[a] - g).max(0.0) / tot) as f32;
        }
        shift[h] = g as f32;
    }
}

/// The scale-invariant update of one hand's regrets `q` (in place) after seeing the actions'
/// values `u` (per action), with prediction `m`, played `z` and shift `gamma` of `si_strategy`:
/// `q <- [q + m - gamma + (u - m) - <u - m, z>]+`, or for `q = 0` (NaN shift)
/// `q <- [u - <u, z>]+`.
#[inline]
fn si_update(q: &mut [f32], u: &[f32], m: &[f32], z: &[f32], gamma: f32, n: usize, h: usize) {
    let k = q.len() / n;
    if gamma.is_nan() {
        let base: f64 = (0..k).map(|a| u[a * n + h] as f64 * z[a * n + h] as f64).sum();
        for a in 0..k {
            q[a * n + h] = ((u[a * n + h] as f64 - base).max(0.0)) as f32;
        }
        return;
    }
    let base: f64 = (0..k).map(|a| (u[a * n + h] as f64 - m[a * n + h] as f64) * z[a * n + h] as f64).sum();
    for a in 0..k {
        let i = a * n + h;
        let v = q[i] as f64 + m[i] as f64 - gamma as f64;
        q[i] = (v + (u[i] as f64 - m[i] as f64) - base).max(0.0) as f32;
    }
}

/// The second value pass of IREG-PRM+: the traverser's values when both players play
/// `normalise(q)` (`reach` is the opponent's reach in that profile, `out` the values).
struct Tilde<'a> {
    reach: &'a [f32],
    out: &'a mut [f32],
}

/// `walk_k` for the scale-invariant variants (`Si`). With IREG-PRM+ (`tl`), a second pass in the
/// same walk values the traverser's actions when both players play `normalise(q)` (the
/// extra-gradient prediction `m`); the main pass has both play their `z`.
#[allow(clippy::too_many_arguments)]
fn walk_si(
    g: &Tables,
    node: &mut Node,
    aux: Option<&mut Aux>,
    trav: usize,
    reach_t: &[f32],
    reach_o: &[f32],
    ctx: Ctx<'_>,
    si: crate::kernel::Si,
    pay: Pay<'_>,
    out: &mut [f32],
    tl: Option<Tilde<'_>>,
) {
    use crate::kernel::Si;
    let own = matches!(node, Node::Action(a) if a.player == trav);
    let mut tl = tl;
    if !own && no_reach(reach_o) && tl.as_ref().is_none_or(|t| no_reach(t.reach)) {
        // As `walk_k`: worth 0, but our decisions below still learn while we reach them.
        out.fill(0.0);
        if let Some(t) = tl.as_mut() {
            t.out.fill(0.0);
        }
        if no_reach(reach_t) {
            return;
        }
        match node {
            Node::Fold { .. } | Node::Showdown { .. } => return,
            Node::Chance(_) => {}
            Node::Action(a) => {
                let nt = out.len();
                let zeros = tl.as_ref().map(|t| t.reach);
                let par = a.board.len() < crate::kernel::split_below() && a.children.len() > 1;
                let ax = kids(aux, a.children.len());
                let one = |(child, mut x): (&mut Node, Option<&mut Aux>)| {
                    let (mut row, mut row2) = (Buf::new(nt), Buf::new(nt));
                    let t = zeros.map(|reach| Tilde { reach, out: &mut row2 });
                    walk_si(g, child, x.as_deref_mut(), trav, reach_t, reach_o, ctx, si, pay, &mut row, t);
                };
                if par {
                    a.children.par_iter_mut().zip(ax.into_par_iter()).for_each(one);
                } else {
                    a.children.iter_mut().zip(ax).for_each(one);
                }
                return;
            }
        }
    }
    match node {
        Node::Fold { folder, pot, invested, .. } => {
            let v = pay.fold(trav, *folder, *pot, *invested);
            fold_terminal(g, trav, reach_o, v, pay.board, out);
            if let Some(t) = tl {
                fold_terminal(g, trav, t.reach, v, pay.board, t.out);
            }
        }
        Node::Showdown { pot, invested, table, .. } => {
            let c = pay.showdown(trav, *pot, *invested);
            showdown_terminal(g, table, trav, reach_o, c, pay.board, out);
            if let Some(t) = tl {
                showdown_terminal(g, table, trav, t.reach, c, pay.board, t.out);
            }
        }
        Node::Chance(ch) => {
            let ch = &mut **ch;
            let n = out.len();
            let k = ch.cards.len();
            let dual = tl.is_some();
            let mut cfv = Buf::new(k * n);
            let mut cfv2 = Buf::new(if dual { k * n } else { 0 });
            let reps = iso_reps(g, &ch.board, &ch.cards);
            let ax = kids(aux, k);
            let ro2_all: Option<&[f32]> = tl.as_ref().map(|t| t.reach);
            let rows2: Vec<Option<&mut [f32]>> = if dual { cfv2.chunks_mut(n).map(Some).collect() } else { (0..k).map(|_| None).collect() };
            // Shared river subtrees (compact storage) as instances (`crate::rivers`).
            let items: Vec<_> = cfv.chunks_mut(n).zip(rows2).zip(ax).collect();
            ch.par_children_mut(items, |i, c, child, ((row, mut row2), mut a)| {
                    if reps.as_ref().is_some_and(|r| r[i].is_some()) {
                        return;
                    }
                    let (rt, ro) = deal(g, trav, c, reach_t, reach_o);
                    let ro2 = ro2_all.map(|r| {
                        let mut b = Buf::copy_of(r);
                        for &h in &g.card_hands[1 - trav][c as usize] {
                            b[h as usize] = 0.0;
                        }
                        b
                    });
                    let t = match (row2.as_deref_mut(), ro2.as_deref()) {
                        (Some(o), Some(r)) => Some(Tilde { reach: r, out: o }),
                        _ => None,
                    };
                    child.with(|child| walk_si(g, child, a.as_deref_mut(), trav, &rt, &ro, ctx, si, pay.deal(c), row, t));
                    for &h in &g.card_hands[trav][c as usize] {
                        row[h as usize] = 0.0;
                        if let Some(r2) = row2.as_deref_mut() {
                            r2[h as usize] = 0.0;
                        }
                    }
                });
            let sum = chance_sum(g, trav, &cfv, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
            for (o, s) in out.iter_mut().zip(&sum) {
                *o = (s * ch.weight) as f32;
            }
            if let Some(t) = tl {
                let sum = chance_sum(g, trav, &cfv2, n, reps.as_deref(), &ch.mirrors, &Own::NONE);
                for (o, s) in t.out.iter_mut().zip(&sum) {
                    *o = (s * ch.weight) as f32;
                }
            }
        }
        Node::Action(a) => {
            let a = &mut **a;
            let p = a.player;
            let n_act = a.actions.len();
            let n = g.hands[p].len();
            let nt = out.len();
            let par = a.board.len() < crate::kernel::split_below();
            let dual = tl.is_some();
            let mut aux = aux;
            if let Some(x) = aux.as_deref_mut() {
                if x.pred.len() != n_act * n {
                    x.pred = vec![0.0; n_act * n];
                }
            }
            let mut unpacked = a.packed.as_ref().map(|pk| {
                let mut b = Buf::new(n_act * n);
                pk.load_regrets(&mut b);
                b
            });
            let lock_rows = |s: &mut [f32]| {
                if let Some(l) = crate::tree::lock_of(&a.extra) {
                    for (srow, lrow) in s.chunks_exact_mut(n).zip(l.strategy.chunks_exact(n)) {
                        for ((s, &x), &m) in srow.iter_mut().zip(lrow).zip(&l.mask) {
                            if m {
                                *s = x;
                            }
                        }
                    }
                }
            };
            // normalise(q): the second pass's strategy (IREG) and the reported last iterate.
            let mut tilde = Buf::new(n_act * n);
            regret_match_into(unpacked.as_deref().unwrap_or(&a.regrets[..]), n, &mut tilde);
            lock_rows(&mut tilde);
            // z from the stored prediction (IRO everywhere; IREG at the opponent's decisions,
            // its prediction from its own last walk); the traverser's IREG z needs the children.
            let mut z = Buf::new(n_act * n);
            let mut shift = vec![f32::NAN; n];
            let stored_m = aux.as_deref().filter(|_| si == Si::Iro || p != trav).map(|x| &x.pred[..]);
            match stored_m {
                Some(m) => {
                    si_strategy(unpacked.as_deref().unwrap_or(&a.regrets[..]), m, n, &mut z, &mut shift);
                    lock_rows(&mut z);
                }
                None => z.copy_from_slice(&tilde),
            }
            let base = if p == trav { reach_t } else { reach_o };
            let mut reach = Buf::copy_of(&z);
            for row in reach.chunks_exact_mut(n) {
                for (r, &b) in row.iter_mut().zip(base) {
                    *r *= b;
                }
            }
            // The opponent's reach in the second pass (its normalise(q)).
            let reach2 = match (&tl, p != trav) {
                (Some(t), true) => {
                    let mut r2 = Buf::copy_of(&tilde);
                    for row in r2.chunks_exact_mut(n) {
                        for (r, &b) in row.iter_mut().zip(t.reach) {
                            *r *= b;
                        }
                    }
                    Some(r2)
                }
                _ => None,
            };
            let ro2_same: Option<&[f32]> = tl.as_ref().map(|t| t.reach);
            let mut cfv = Buf::new(n_act * nt);
            let mut cfv2 = Buf::new(if dual { n_act * nt } else { 0 });
            {
                let mut ax = kids(aux.as_deref_mut().map(|x| &mut *x), n_act);
                let mut rows2: Vec<Option<&mut [f32]>> = if dual { cfv2.chunks_mut(nt).map(Some).collect() } else { (0..n_act).map(|_| None).collect() };
                let run = |(i, ((row, row2), ((child, r), x))): (usize, ((&mut [f32], &mut Option<&mut [f32]>), ((&mut Node, &[f32]), &mut Option<&mut Aux>)))| {
                    let r2: Option<&[f32]> = match &reach2 {
                        Some(r2) => Some(&r2[i * n..(i + 1) * n]),
                        None => ro2_same,
                    };
                    let t = match (row2.as_deref_mut(), r2) {
                        (Some(o), Some(r)) => Some(Tilde { reach: r, out: o }),
                        _ => None,
                    };
                    if p == trav {
                        walk_si(g, child, x.as_deref_mut(), trav, r, reach_o, ctx, si, pay, row, t)
                    } else {
                        walk_si(g, child, x.as_deref_mut(), trav, reach_t, r, ctx, si, pay, row, t)
                    }
                };
                if par && n_act > 1 {
                    cfv.par_chunks_mut(nt).zip(rows2.par_iter_mut()).zip(a.children.par_iter_mut().zip(reach.par_chunks(n)).zip(ax.par_iter_mut())).enumerate().for_each(run);
                } else {
                    cfv.chunks_mut(nt).zip(rows2.iter_mut()).zip(a.children.iter_mut().zip(reach.chunks(n)).zip(ax.iter_mut())).enumerate().for_each(run);
                }
            }
            if p != trav {
                out.copy_from_slice(&cfv[..nt]);
                for row in cfv[nt..].chunks_exact(nt) {
                    for (o, &c) in out.iter_mut().zip(row) {
                        *o += c;
                    }
                }
                if let Some(t) = tl {
                    t.out.copy_from_slice(&cfv2[..nt]);
                    for row in cfv2[nt..].chunks_exact(nt) {
                        for (o, &c) in t.out.iter_mut().zip(row) {
                            *o += c;
                        }
                    }
                }
                return;
            }
            add_incentives(g, a, trav, reach_o, pay.board, &mut cfv);
            if let Some(t) = &tl {
                add_incentives(g, a, trav, t.reach, pay.board, &mut cfv2);
            }
            // IREG: the prediction is the actions' values under normalise(q) for both players.
            if si == Si::Ireg {
                si_strategy(unpacked.as_deref().unwrap_or(&a.regrets[..]), &cfv2, n, &mut z, &mut shift);
                lock_rows(&mut z);
            }
            out.fill(0.0);
            for (crow, srow) in cfv.chunks_exact(n).zip(z.chunks_exact(n)) {
                for ((o, &c), &s) in out.iter_mut().zip(crow).zip(srow) {
                    *o += c * s;
                }
            }
            if let Some(t) = tl {
                t.out.fill(0.0);
                for (crow, srow) in cfv2.chunks_exact(n).zip(tilde.chunks_exact(n)) {
                    for ((o, &c), &s) in t.out.iter_mut().zip(crow).zip(srow) {
                        *o += c * s;
                    }
                }
            }
            if a.locked {
                return;
            }
            let mask = crate::tree::learn_mask(&a.extra);
            let regrets: &mut [f32] = match unpacked.as_deref_mut() {
                Some(b) => b,
                None => &mut a.regrets,
            };
            {
                let m: &[f32] = match (si, aux.as_deref()) {
                    (Si::Iro, Some(x)) => &x.pred,
                    _ => &cfv2,
                };
                for h in 0..n {
                    if mask.is_some_and(|m| m[h]) {
                        continue;
                    }
                    si_update(regrets, &cfv, m, &z, shift[h], n, h);
                }
            }
            if let Some(x) = aux.as_deref_mut() {
                x.pred.copy_from_slice(if si == Si::Iro { &cfv } else { &cfv2 });
                // (As in `update_k`: no prediction beside a held row.)
                if let Some(f) = a.frozen().filter(|_| a.strategy_lock().is_none()) {
                    for row in x.pred.chunks_exact_mut(n) {
                        row.iter_mut().zip(f).filter(|x| *x.1).for_each(|x| *x.0 = 0.0);
                    }
                }
            }
            let sums = !ctx.k.opts.last_iterate && si == Si::Iro;
            let gamma = ctx.step.strat;
            let update = |s: &mut [f32]| {
                for (i, (x, &r)) in s.iter_mut().zip(reach.iter()).enumerate() {
                    if !mask.is_some_and(|m| m[i % n]) {
                        *x = *x * gamma + r;
                    }
                }
            };
            if let Some(pk) = a.packed.as_deref_mut() {
                pk.store_regrets(unpacked.as_deref().unwrap(), n);
                if sums {
                    let mut ss = Buf::new(n_act * n);
                    pk.load_strat(&mut ss);
                    update(&mut ss);
                    pk.store_strat(&ss);
                }
            } else if sums && !a.strat_sum.is_empty() {
                update(&mut a.strat_sum);
            }
        }
    }
}

impl Game {
    /// Iterate with `opts` until the gains are within `target` (% of the pot, and by which rule)
    /// (checked every `every` iterations by the exact, never pruned, best response of
    /// `exploitability_fast`) or `max_iters` iterations. Chip EV (with a utility the check is
    /// in utility units, as `exploitability_fast`). The spike guard (`crate::convergence`) is on
    /// for the last-iterate modes (`opts.last_iterate`, a last-iterate-only variant, the compact
    /// storage) and off otherwise: [`Game::solve_guarded`] chooses. An error where the exploitability is not a number.
    pub fn solve_with(&mut self, opts: KernelOptions, target: impl Into<Target>, every: u32, max_iters: u32) -> Result<SolveReport, String> {
        let last_iterate = opts.last_iterate || opts.variant.last_iterate_only() || (self.is_compact() && !self.compact_sums);
        self.solve_guarded(opts, target, every, max_iters, crate::convergence::GuardConfig::for_last_iterate(last_iterate))
    }

    /// `solve_with` with the spike guard's settings given: when `max_iters` arrives while the
    /// latest check is a spike, it iterates on (grace, checks twice as close) until a check is back
    /// in the band of the recent best or at the target, and flags the answer if the grace runs out
    /// (`SolveReport::guard`). Without a spike at the limit the iterations are those of the loop
    /// without the guard.
    pub fn solve_guarded(&mut self, opts: KernelOptions, target: impl Into<Target>, every: u32, max_iters: u32, guard: crate::convergence::GuardConfig) -> Result<SolveReport, String> {
        use crate::convergence::{Guard, Limit};
        let mut k = Kernel::new(opts);
        let (mut ti, mut tm) = (0.0, 0.0);
        let target = target.into();
        let mut now = Reached { average: f64::MAX, largest: None };
        // Before the count starts: a restart moves the clock back.
        self.settle_averaging(opts.variant);
        let start = self.iteration;
        let mut g = Guard::new(guard, target.pct);
        let mut cap = max_iters as u64;
        while ((self.iteration - start) as u64) < cap {
            let t0 = std::time::Instant::now();
            // `every` iterations per check (a check may pass `max_iters`, as before the guard); while the guard
            // extends the solve, half as many, up to its limit.
            let n = if g.extending() { g.spacing(every.max(1) as u64).min(cap - (self.iteration - start) as u64) } else { every.max(1) as u64 };
            for _ in 0..n {
                self.iterate_with(&mut k);
            }
            let t1 = std::time::Instant::now();
            let gains = self.gains(target.rule, false);
            let pct = |x: f64| 100.0 * x / self.cfg.pot;
            let e = pct(gains.held()?);
            now = Reached { average: pct(gains.average), largest: gains.largest().map(pct) };
            tm += t1.elapsed().as_secs_f64();
            ti += (t1 - t0).as_secs_f64();
            let done = (self.iteration - start) as u64;
            g.record(done, e);
            if e <= target.pct || g.settled() {
                break;
            }
            if done >= cap && g.extend(Limit::Iterations, done, ti + tm, max_iters as u64, None) {
                cap = g.iteration_cap(cap);
            }
        }
        let done = self.iteration - start;
        Ok(SolveReport { iterations: done, exploitability_pct: now.average, largest_gain_pct: now.largest, iterate_secs: ti, check_secs: tm, guard: g.finish(done as u64, ti + tm, false) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::parse_board;
    use crate::kernel::{CfrVariant, Pruning};
    use crate::range::Range;
    use crate::tree::TreeConfig;

    fn turn() -> Game {
        turn_in(false)
    }

    fn turn_in(compressed: bool) -> Game {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 1000.0, eff_stack: 2000.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 1..3 {
                cfg.sizes[p][st].bet = vec![33.0, 75.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
        let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
        Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions { compressed, ..Default::default() }).unwrap()
    }

    /// A decision's regrets, out of the 16-bit rows too.
    fn regrets(a: &crate::tree::ActionNode) -> Vec<f32> {
        match a.packed.as_deref() {
            Some(p) => {
                let mut r = vec![0f32; p.entries()];
                p.load_regrets(&mut r);
                r
            }
            None => a.regrets.to_vec(),
        }
    }

    fn bits(g: &Game) -> Vec<u32> {
        fn go(n: &Node, v: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    v.extend(regrets(a).iter().chain(a.strat_sum.iter()).map(|x| x.to_bits()));
                    a.children.iter().for_each(|c| go(c, v));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| go(c, v)),
                _ => {}
            }
        }
        let mut v = vec![];
        go(&g.root, &mut v);
        v
    }

    /// A bonus on an action moves every variant and storage as it moves DCFR: at the root, on a river below a card, with a trusted read. (Until 2026-12-26 only DCFR's own loop knew of it; the others took it and solved on as if there were none.)
    #[test]
    fn a_bonus_moves_every_variant() {
        const RIVER: &str = "r:0:c:c:9h:c";
        let often = |g: &Game, path: &str| {
            let (p, s) = g.strategy_at(path).unwrap();
            let (w, n) = (g.walk_path(path).unwrap().reach[p].clone(), g.t.hands[p].len());
            (0..n).map(|h| (s[h] * w[h]) as f64).sum::<f64>() / w.iter().map(|&x| x as f64).sum::<f64>()
        };
        let small = |compressed: bool| {
            let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s").unwrap(), pot: 100.0, eff_stack: 100.0, cap: 1, ..Default::default() };
            (0..2).for_each(|p| (1..3).for_each(|st| cfg.sizes[p][st].bet = vec![50.0]));
            let (oop, ip) = (Range::parse("AA,KQs,77,A5s,QJs,T9s,86s").unwrap(), Range::parse("KK,AKs,KJs,99,65s,JTs").unwrap());
            Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions { compressed, ..Default::default() }).unwrap()
        };
        // How often OOP checks the turn and IP that river, with and without a bonus for it.
        let solve = |opts: KernelOptions, compressed: bool, trust: bool, bonus: f32| {
            let mut g = small(compressed);
            if trust {
                g.set_trust(0, 0.5).unwrap();
            }
            for path in ["r:0", RIVER] {
                g.set_incentives(path, Some(vec![bonus, 0.0])).unwrap();
            }
            let mut k = Kernel::new(opts);
            for _ in 0..300 {
                if trust { g.iterate() } else { g.iterate_with(&mut k) }
            }
            ["r:0", RIVER].map(|p| often(&g, p))
        };
        let plain = KernelOptions::default();
        let (free, moved) = (solve(plain, false, false, 0.0), solve(plain, false, false, -12.0));
        assert!((0..2).all(|i| free[i] - moved[i] > 0.15), "{free:?} {moved:?}");
        let mut runs: Vec<(String, [f64; 2])> = vec![("a trusted read".into(), solve(plain, false, true, -12.0))];
        for v in CfrVariant::ALL {
            for (what, last_iterate, prune, compressed) in [("", false, None, false), ("last iterate", true, None, false), ("pruned", false, Some(Pruning::default()), false), ("16 bits", false, None, true)] {
                if last_iterate && !v.clips_regrets() || v.last_iterate_only() && !last_iterate {
                    continue;
                }
                runs.push((format!("{} {what}", v.name()), solve(KernelOptions { variant: v, prune, last_iterate }, compressed, false, -12.0)));
            }
        }
        let wrong: Vec<String> = runs.iter().filter(|(_, is)| (0..2).any(|i| (is[i] - moved[i]).abs() > 0.5 * (free[i] - moved[i]))).map(|(n, is)| format!("{n}: {is:?}")).collect();
        assert!(wrong.is_empty(), "without {free:?}, DCFR with the bonus {moved:?}\n{}", wrong.join("\n"));
    }

    /// The generic walk with DCFR's step (forced through `walk_k` by a pruning that never
    /// starts) gives `iterate`'s bits.
    #[test]
    fn generic_walk_with_dcfr_is_iterate() {
        let (mut a, mut b) = (turn(), turn());
        let mut k = Kernel::new(KernelOptions { variant: CfrVariant::Dcfr, prune: Some(Pruning { warmup: u32::MAX, ..Default::default() }), last_iterate: false });
        for _ in 0..12 {
            a.iterate();
            b.iterate_with(&mut k);
        }
        assert!(bits(&a) == bits(&b));
        let _ = discount(CfrVariant::Dcfr.step(3));
    }

    /// `set_regret_hold(Some(n))`: the same bits up to iteration n - 1, then only the discount of the positive regrets is gone
    /// (their sum grows past the default's) and the solve still converges. With averages under t^2 and t^4 and as a last
    /// iterate in f32, both weights in 16 bits, and through the general kernel (a pruning that never starts).
    #[test]
    fn regret_hold_starts_at_its_iteration() {
        let dcfr = KernelOptions::default();
        let last = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let t4 = KernelOptions { variant: CfrVariant::DcfrG4, prune: None, last_iterate: false };
        let general = KernelOptions { prune: Some(Pruning { warmup: u32::MAX, ..Default::default() }), ..t4 };
        for (opts, compressed) in [(dcfr, false), (t4, false), (last, false), (general, false), (dcfr, true), (t4, true)] {
            let new = |hold| {
                let mut g = turn_in(compressed);
                g.set_kernel_options(opts);
                g.set_regret_hold(hold);
                g
            };
            let (mut a, mut b) = (new(None), new(Some(9)));
            let gpu = |g: &Game| crate::support::refusal(&crate::support::Ask::of(g), crate::support::Solver::Cubecl);
            assert!(gpu(&b).is_some_and(|w| w.text.contains("set_regret_hold")), "{opts:?}: the GPU would solve without it");
            assert!(gpu(&a).is_none_or(|w| !w.text.contains("set_regret_hold")));
            for _ in 0..8 {
                a.iterate();
                b.iterate();
            }
            assert!(!bits(&a).is_empty() && bits(&a) == bits(&b), "{opts:?}: changed before its iteration");
            a.iterate();
            b.iterate();
            assert!(bits(&a) != bits(&b), "{opts:?}, 16 bits {compressed}: no effect at its iteration");
            for _ in 9..60 {
                a.iterate();
                b.iterate();
            }
            let sum = |g: &Game| {
                let mut s = 0.0;
                fn go(n: &Node, s: &mut f64) {
                    match n {
                        Node::Action(a) => {
                            *s += regrets(a).iter().map(|&r| r.max(0.0) as f64).sum::<f64>();
                            a.children.iter().for_each(|c| go(c, s));
                        }
                        Node::Chance(c) => c.children().iter().for_each(|c| go(c, s)),
                        _ => {}
                    }
                }
                go(&g.root, &mut s);
                s
            };
            assert!(sum(&b) > sum(&a), "{opts:?}: {} against {}", sum(&b), sum(&a));
            let (ea, eb) = (a.exploitability_fast().0, b.exploitability_fast().0);
            assert!(eb < 2.0 * ea, "{opts:?}: {eb} against {ea}");
        }
    }

    /// A tree expanded in the middle of a solve drops what a predictive variant kept between iterations: a chance node's children have other
    /// places, and a prediction read from the old ones would be another card's. The solve goes on to the same answer.
    #[test]
    fn an_expanded_tree_drops_the_predictions() {
        let new = || {
            let mut cfg = TreeConfig { board: parse_board("Kh 7h 2c 5c").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 1..3 {
                    cfg.sizes[p][st].bet = vec![75.0];
                }
            }
            let (oop, ip) = (Range::parse("99-55,A9s-A6s,KTs-K8s,QTs,98s,K9o").unwrap(), Range::parse("AA,77,A7s+,K9s+,T8s+,KQo").unwrap());
            let mut g = Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap();
            g.set_kernel_options(KernelOptions { variant: CfrVariant::PcfrPlus, prune: None, last_iterate: false });
            g
        };
        let (mut a, mut b) = (new(), new());
        for i in 0..400 {
            if i == 20 {
                assert!(b.predictions().is_some());
                b.expand_isomorphic();
                assert!(b.predictions().is_none(), "the old tree's predictions are kept");
            }
            a.iterate();
            b.iterate();
        }
        let ((ea, _), (eb, _)) = (a.exploitability_fast(), b.exploitability_fast());
        let (va, vb) = (a.ev_fast()[0], b.ev_fast()[0]);
        assert!(ea < 1.0 && eb < 1.0 && (va - vb).abs() <= ea + eb, "{va} ({ea}) against {vb} ({eb})");
    }

    /// The average is never read back: with t^2, t^3 and t^4 the regrets (so every iteration's strategy) are the same
    /// bits, in f32 and in 16-bit storage, and only the sums differ.
    #[test]
    fn averaging_exponent_leaves_the_regrets_alone() {
        fn rows(n: &Node, regrets: &mut Vec<u32>, sums: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    match &a.packed {
                        Some(pk) => {
                            regrets.push(pk.regret_scale.to_bits());
                            regrets.extend(pk.regrets.iter().map(|&x| x as u32));
                            sums.extend(pk.strat.iter().map(|&x| x as u32));
                        }
                        None => {
                            regrets.extend(a.regrets.iter().map(|x| x.to_bits()));
                            sums.extend(a.strat_sum.iter().map(|x| x.to_bits()));
                        }
                    }
                    a.children.iter().for_each(|c| rows(c, regrets, sums));
                }
                Node::Chance(c) => c.children().iter().for_each(|c| rows(c, regrets, sums)),
                _ => {}
            }
        }
        for compressed in [false, true] {
            let run = |variant| {
                let mut g = turn();
                g.set_compression(compressed);
                let mut k = Kernel::new(KernelOptions { variant, prune: None, last_iterate: false });
                for _ in 0..12 {
                    g.iterate_with(&mut k);
                }
                let (mut r, mut s) = (vec![], vec![]);
                rows(&g.root, &mut r, &mut s);
                (r, s)
            };
            let (r2, s2) = run(CfrVariant::Dcfr);
            for v in [CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
                let (r, s) = run(v);
                assert!(!r.is_empty() && r == r2, "{} (16-bit: {compressed}): other regrets", v.name());
                assert!(s != s2, "{} (16-bit: {compressed}): the same sums", v.name());
            }
        }
    }

    /// Every variant converges on the turn, and pruning keeps results thread-count independent.
    #[test]
    fn variants_converge_and_pruning_is_deterministic() {
        // IREG-PRM+ does not converge on this turn (results/experiments_2026-12-14.md, E2); it
        // has its own test on a river.
        for v in CfrVariant::ALL.into_iter().filter(|&v| v != CfrVariant::IregPrmPlus) {
            let mut g = turn();
            let r = g.solve_with(KernelOptions { variant: v, prune: None, last_iterate: false }, 1.0, 10, 400).unwrap();
            let (it, e) = (r.iterations, r.exploitability_pct);
            println!("{}: {it} iterations, {e:.3}% pot", v.name());
            assert!(e <= 1.0, "{} did not reach 1% pot: {e}", v.name());
        }
        let opts = KernelOptions { variant: CfrVariant::Dcfr, prune: Some(Pruning::default()), last_iterate: false };
        let run = |threads: usize| {
            rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap().install(|| {
                let mut g = turn();
                let mut k = Kernel::new(opts);
                for _ in 0..60 {
                    g.iterate_with(&mut k);
                }
                let s = k.take_stats();
                (bits(&g), s.pruned, g.exploitability_fast().0)
            })
        };
        let (b1, p1, e1) = run(1);
        let (b4, p4, e4) = run(4);
        println!("pruned {p1} actions, exploitability {e1}");
        assert!(p1 > 0 && p1 == p4 && e1 == e4 && b1 == b4);
    }

    fn river() -> Game {
        let mut cfg = TreeConfig { board: parse_board("Kh 7d 2c 5s 9h").unwrap(), pot: 1000.0, eff_stack: 2000.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![33.0, 75.0];
            cfg.sizes[p][2].allin = true;
        }
        let oop = Range::parse("99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o").unwrap();
        let ip = Range::parse("22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo").unwrap();
        Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions::default()).unwrap()
    }

    /// The equal-norm shift solves `sum max(w - g, 0)^2 = n^2`.
    #[test]
    fn equal_norm_shift_is_exact() {
        let mut seed = 7u64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64 * 4.0 - 2.0
        };
        for k in 1..7 {
            for _ in 0..200 {
                let w: Vec<f64> = (0..k).map(|_| rnd()).collect();
                let n = rnd().abs() + 0.01;
                let g = equal_norm_shift(&mut w.clone(), n);
                let f: f64 = w.iter().map(|&x| (x - g).max(0.0).powi(2)).sum();
                assert!((f - n * n).abs() < 1e-9 * (1.0 + n * n), "{w:?} {n} {g} {f}");
            }
        }
    }

    /// The E2 variants reach the same game values as DCFR at convergence (river, 0.05 % pot).
    #[test]
    fn new_variants_agree_with_dcfr_at_convergence() {
        let mut d = river();
        assert!(d.solve_with(KernelOptions::default(), 0.05, 10, 2000).unwrap().exploitability_pct <= 0.05);
        let ev = d.ev_fast();
        for v in [CfrVariant::SapcfrPlus, CfrVariant::ApcfrPlus, CfrVariant::ApdcfrPlus, CfrVariant::SapdcfrPlus, CfrVariant::IroPrmPlus] {
            let mut g = river();
            let r = g.solve_with(KernelOptions { variant: v, prune: None, last_iterate: false }, 0.05, 10, 3000).unwrap();
            assert!(r.exploitability_pct <= 0.05, "{}: {}", v.name(), r.exploitability_pct);
            let e = g.ev_fast();
            // Two 0.05 %-pot equilibria: values within 0.2 % of the pot.
            for p in 0..2 {
                assert!((e[p] - ev[p]).abs() < 2.0, "{} player {p}: {} vs {}", v.name(), e[p], ev[p]);
            }
        }
    }

    /// IREG-PRM+ converges on a small river (its last iterate).
    #[test]
    fn ireg_prm_plus_converges_on_a_small_river() {
        let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 100.0, eff_stack: 100.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            cfg.sizes[p][2].bet = vec![100.0];
        }
        let (o, i) = (Range::parse("KK,65s").unwrap(), Range::parse("QQ").unwrap());
        let mut g = Game::with_options(cfg, [&o, &i], crate::solver::BuildOptions::default()).unwrap();
        let r = g.solve_with(KernelOptions { variant: CfrVariant::IregPrmPlus, prune: None, last_iterate: false }, 0.01, 10, 400).unwrap();
        assert!(r.exploitability_pct <= 0.01, "{}", r.exploitability_pct);
        assert!(g.is_last_iterate());
    }

    /// Low-memory mode: no strategy sums (half the storage), the readers read the last iterate,
    /// parking moves the regrets into the sums for the `strat_sum` readers and back, and the
    /// answer agrees with DCFR's average.
    #[test]
    fn last_iterate_mode_halves_storage_and_agrees() {
        let mut d = river();
        d.solve_with(KernelOptions::default(), 0.05, 10, 2000).unwrap();
        let full = d.storage_bytes();
        let ev = d.ev_fast();
        let mut g = river();
        let o = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        g.set_kernel_options(o);
        assert!(g.is_last_iterate());
        assert_eq!(2 * g.storage_bytes(), full);
        let r = g.solve_with(o, 0.05, 10, 3000).unwrap();
        assert!(r.exploitability_pct <= 0.05, "{}", r.exploitability_pct);
        let e = g.ev_fast();
        for p in 0..2 {
            assert!((e[p] - ev[p]).abs() < 2.0, "player {p}: {} vs {}", e[p], ev[p]);
        }
        // Parked: the f64 readers (strategy sums) see the same strategy.
        let before = g.exploitability_fast().0;
        g.park_last_iterate();
        assert_eq!(2 * g.storage_bytes(), full);
        let (x, _) = g.exploitability();
        assert!((x - before).abs() < 1e-3 * g.cfg.pot, "{x} vs {before}");
        assert_eq!(g.exploitability_fast().0, before);
        // `iterate` unparks and goes on.
        g.iterate_with(&mut Kernel::new(o));
        assert_eq!(2 * g.storage_bytes(), full);
        // Back to normal: sums again.
        g.set_kernel_options(KernelOptions::default());
        assert_eq!(g.storage_bytes(), full);
    }

    /// Parked rows are what every reader takes, so they hold the nodelocked hands' rows whatever the regrets held: a player model put on a game that
    /// was not parked (an opened file), and a hero with a nodelock of his own whose regrets start from nothing (2026-12-26: both kept other rows, and the
    /// EVs were of another strategy than the best responses). Low memory and the compact storage; the measure is the lock itself.
    #[test]
    fn parked_rows_hold_the_nodelocks() {
        fn locked_rows(n: &Node, at: &mut usize) {
            match n {
                Node::Action(a) => {
                    if let (Some(l), None) = (a.strategy_lock(), a.packed.as_deref()) {
                        for (i, &x) in a.strat_sum.iter().enumerate() {
                            assert!(!l.mask[i % l.mask.len()] || x == l.strategy[i], "{x} where the nodelock has {}", l.strategy[i]);
                        }
                        assert!(!a.strat_sum.is_empty());
                        *at += 1;
                    }
                    a.children.iter().for_each(|c| locked_rows(c, at));
                }
                Node::Chance(c) => c.built_children().iter().for_each(|c| locked_rows(c, at)),
                _ => {}
            }
        }
        let o = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        for compact in [false, true] {
            let mut g = if compact { crate::tree::build_compact(turn) } else { turn() };
            g.set_kernel_options(o);
            for _ in 0..40 {
                g.iterate();
            }
            // As an opened file is: not parked. IP's turn decisions play their first action half the time, the last one the other half.
            g.lock_player_with(1, &|_| false, &|n, avg, _| {
                if n.board_len == 5 {
                    return (None, ());
                }
                let (k, nh) = (n.tokens.len(), avg.len() / n.tokens.len());
                let mut st = vec![0f32; avg.len()];
                for h in 0..nh {
                    st[h] += 0.5;
                    st[(k - 1) * nh + h] += 0.5;
                }
                (Some(st), ())
            }).unwrap();
            g.park_last_iterate();
            let mut seen = 0;
            locked_rows(&g.root, &mut seen);
            assert!(seen > 0, "compact {compact}: nothing nodelocked");
            // The nodelocked player is the one who starts from nothing.
            g.restart_cold_hero(1).unwrap();
            locked_rows(&g.root, &mut seen);
            for _ in 0..5 {
                g.iterate();
            }
            g.park_last_iterate();
            locked_rows(&g.root, &mut seen);
            let (ev, (_, br)) = (g.ev_fast(), g.exploitability_fast());
            assert!((0..2).all(|p| br[p] - ev[p] > -1e-3), "compact {compact}: best responses {br:?} under the EVs {ev:?}");
        }
    }

    /// The adaptive variants work on 16-bit storage too.
    #[test]
    fn apcfr_plus_on_compressed_storage() {
        let mut g = turn();
        g.set_compression(true);
        let e = g.solve_with(KernelOptions { variant: CfrVariant::ApcfrPlus, prune: None, last_iterate: false }, 1.0, 10, 400).unwrap().exploitability_pct;
        assert!(e <= 1.0, "{e}");
    }

    /// `set_cfr_variant` / `set_pruning` make `iterate` use the options (same bits as
    /// `iterate_with`).
    #[test]
    fn game_options_drive_iterate() {
        let (mut a, mut b) = (turn(), turn());
        let o = KernelOptions { variant: CfrVariant::PdcfrPlus, prune: Some(Pruning::default()), last_iterate: false };
        a.set_kernel_options(o);
        assert_eq!(a.kernel_options(), o);
        let mut k = Kernel::new(o);
        for _ in 0..15 {
            a.iterate();
            b.iterate_with(&mut k);
        }
        assert!(bits(&a) == bits(&b));
        assert!(a.kernel_extra_bytes() > 0 && a.kernel_stats().decisions > 0);
    }

    /// The predictive variants work on 16-bit storage too.
    #[test]
    fn pcfr_plus_on_compressed_storage() {
        let mut g = turn();
        g.set_compression(true);
        let e = g.solve_with(KernelOptions { variant: CfrVariant::PcfrPlus, prune: Some(Pruning::default()), last_iterate: false }, 1.0, 10, 400).unwrap().exploitability_pct;
        assert!(e <= 1.0, "{e}");
    }
}

impl Game {
    /// Evaluation of f16 storage (`results/kernel_2026-12-14.md`): round every regret and strategy
    /// sum of the f32 tree to half precision (one power-of-two scale per node and array), as
    /// storing them in f16 would. Call after each iteration. Not a storage mode.
    #[doc(hidden)]
    pub fn emulate_f16_storage(&mut self) {
        fn go(n: &mut Node) {
            match n {
                Node::Action(a) => {
                    crate::simd::quantize_f16_scaled(&mut a.regrets);
                    crate::simd::quantize_f16_scaled(&mut a.strat_sum);
                    a.children.par_iter_mut().for_each(go);
                }
                Node::Chance(c) => c.built_children_mut().par_iter_mut().for_each(go),
                _ => {}
            }
        }
        go(&mut self.root);
    }
}
