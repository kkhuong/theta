//! Warm start from a coarse solve (ROADMAP "next three", item 2; experiment E11 of
//! docs/research/methods_2026-12-15.md; results/warm_start_2026-12-18).
//!
//! A lighter tree of the same spot (the same board, pot, stacks and ranges, fewer bet sizes: [`coarse_config`]) is
//! solved first; [`transfer`] then maps its regrets (and, if asked, strategy sums) onto the full ("fine") tree, which
//! is solved on from there to its own target. Only iterations are saved: the fine solve's exploitability is measured
//! exactly on the fine tree, as for any solve, so the answer a warm-started solve reports is as exact as a cold one's.
//! Measured, it does not pay (0.72-1.26x a cold solve's time through `postflop_solve`, median 1.03x): no solve calls
//! it; it stays for tree edits and further warm-start experiments (`examples/warm_bench.rs`).
//!
//! [`carry`] is the other use, measured to pay (results/warm_resolve_2026-12-22, after GTOpen 1.62): the re-solve of
//! an edited spot (stacks, bet sizes) starts from the regrets of the solve it replaces; [`edit_refusal`] says where it
//! may (theta-study's `postflop_solve` under the same handle).
//!
//! The mapping (regret transfer, Brown & Sandholm AAAI 2014; [`Method::Strategy`] is their strategy-based warm start,
//! "Strategy-based warm starting for regret minimization in games", AAAI 2016):
//! - The two trees are walked together. A fine decision has a coarse counterpart when the actions on its path map to
//!   coarse actions (and the cards are the same cards): fold, check and call map to themselves, a bet or raise to the
//!   coarse bet or raise nearest in size, measured as a share of the pot (a raise: of the pot after the call) on a log
//!   scale, among the coarse sized bets when there are any (else the all-in); an all-in to the coarse all-in when
//!   there is one. Ties go to the larger size.
//! - Several fine actions mapped to one coarse action each take its whole row (the default, `split: false`: every size
//!   starts as the coarse size), or share it equally (`split: true`: a coarse 75 % bet that stands for the fine 33 %,
//!   75 % and 125 % bets gives each a third, so the decision starts with the coarse strategy, the bets split evenly;
//!   below a shared action the numbers are scaled by the share where they are weighted by that action's frequency,
//!   the opponent's regrets and the actor's own strategy sums, so their weight against later updates stays the
//!   coarse one's).
//! - A fine action with no counterpart (a bet where the coarse decision offers none, a decision of another player
//!   or a terminal in the coarse tree) and everything below it start cold (zero), as in a solve from the start.
//! - Every number is scaled by `WarmOptions::weight` and the fine solve's DCFR clock starts at `weight` x the coarse
//!   solve's iterations, so the coarse solve counts as that many fine iterations.
//!
//! Storages: any to any (f32, 16-bit, the low-memory f32 regrets, the compact storage's 8-bit river), through each
//! node's own encoding. Strategy sums are copied where both trees keep them (`sums`); a fine tree that keeps sums from a
//! coarse one without them starts its sums at zero. Reduced trees (suit isomorphism, dead-card rivers merged) work as
//! built on either side: a card the coarse tree left out is read through its mirror, the hands swapped with the suits. The GPU
//! (`gpu::GpuSolver::new`) starts from the game's regrets, so a warm-started game solves there too.
//!
//! Safe code only; the invariants are checked: the same hands and weights in both games, a fresh fine game, every
//! row the length of its decision, every value written finite, split shares of a coarse action summing to one.

use theta_runtime::error::Error;
use theta_runtime::err;
use rayon::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::solver::{twin_child, Frame, Game, Tables};
use crate::tree::{Action, ActionNode, Node, StreetSizes, TreeConfig};

/// How the coarse solve's numbers enter the fine game (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Regret transfer: the coarse regrets and strategy sums, mapped and scaled by `WarmOptions::weight`.
    Regrets,
    /// Strategy-based (Brown & Sandholm 2016): the coarse answer (its average strategy, or the last iterate) mapped
    /// onto the fine tree, its regrets in the fine game from one iteration of the fine game's own kernel, then
    /// weighted as `WarmOptions::equivalent` iterations of it.
    Strategy,
    /// "Strategy as regrets" (results/leafnet_fast_2026-12-21): each mapped row is the coarse answer (its average
    /// strategy) times the coarse row's positive regret total, scaled by `WarmOptions::weight`, so the first fine
    /// iteration plays the coarse answer itself with regrets of a cold solve's size; no strategy sums; the DCFR clock
    /// starts at `max(1, round(weight x coarse iterations))`.
    StrategyAsRegrets,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarmOptions {
    pub method: Method,
    /// `Method::Regrets`: the coarse solve counts as `weight` x its iterations: regrets and strategy sums are scaled
    /// by it and the fine solve's DCFR clock starts at `max(1, round(weight x coarse iterations))`. In (0, 1].
    pub weight: f64,
    /// `Method::Regrets`: copy the strategy sums (the average strategy) where both games keep them; false: the fine
    /// sums start at zero.
    pub sums: bool,
    /// Several fine actions mapped to one coarse action: true shares its numbers between them (the decision starts
    /// with the coarse strategy, the bets split between the sizes), false gives each the whole (every size starts as
    /// the coarse size: more betting at first).
    pub split: bool,
    /// `Method::Strategy`: the iterations the mapped strategy stands for (the fine solve's DCFR clock after the
    /// warm start), at least 1.
    pub equivalent: u32,
}

impl Default for WarmOptions {
    /// The defaults measured in results/warm_start_2026-12-18.
    fn default() -> Self {
        WarmOptions { method: Method::Regrets, weight: DEFAULT_WEIGHT, sums: false, split: false, equivalent: DEFAULT_EQUIVALENT }
    }
}

/// `WarmOptions::weight` by default (results/warm_start_2026-12-18).
pub const DEFAULT_WEIGHT: f64 = 0.3;
/// `WarmOptions::equivalent` by default (results/warm_start_2026-12-18).
pub const DEFAULT_EQUIVALENT: u32 = 2;

/// What [`transfer`] did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WarmReport {
    /// Decisions of the fine tree, and those that took numbers from a coarse decision.
    pub decisions: u64,
    pub mapped: u64,
    /// Actions of the mapped decisions: the same action in the coarse tree (fold / check / call, a bet of the same
    /// size), a bet mapped to the nearest coarse size, and actions with no counterpart (their subtrees start cold).
    pub actions_same: u64,
    pub actions_near: u64,
    pub actions_cold: u64,
    /// Regret entries written from the coarse game.
    pub entries: u64,
    /// The fine game's DCFR clock after the transfer (`Game::iteration`).
    pub iteration: u32,
}

/// The sizes a coarse tree keeps of a menu (percentages), Fast mode's rule (theta-study `mode::keep_sizes`): `keep`
/// 1 = the middle one (the lower of the two middle ones), 2 = the smallest and the largest, more = those and the next
/// ones from the bottom; a menu with no more than `keep` sizes stays as it is. Sorted.
pub fn coarse_sizes(sizes: &[f64], keep: usize) -> Vec<f64> {
    let mut v: Vec<f64> = sizes.iter().copied().filter(|x| *x > 0.0 && x.is_finite()).collect();
    v.sort_by(f64::total_cmp);
    v.dedup();
    if v.len() <= keep.max(1) {
        return v;
    }
    if keep <= 1 {
        return vec![v[(v.len() - 1) / 2]];
    }
    let mut out = vec![v[0]];
    out.extend(v[1..v.len() - 1].iter().take(keep - 2));
    out.push(v[v.len() - 1]);
    out
}

/// The coarse tree of `cfg`: every bet, raise (at every raise level) and donk menu cut to `keep` sizes by
/// [`coarse_sizes`], the all-ins kept; everything else as `cfg`.
pub fn coarse_config(cfg: &TreeConfig, keep: usize) -> TreeConfig {
    let mut c = cfg.clone();
    for p in 0..2 {
        for st in 0..3 {
            let s: &StreetSizes = &cfg.sizes[p][st];
            c.sizes[p][st] = StreetSizes {
                bet: coarse_sizes(&s.bet, keep),
                raise: coarse_sizes(&s.raise, keep),
                reraise: s.reraise.iter().map(|l| coarse_sizes(l, keep)).collect(),
                donk: s.donk.as_ref().map(|d| coarse_sizes(d, keep)),
                allin: s.allin,
            };
        }
    }
    c
}

/// One action as the mapping sees it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fold,
    Check,
    Call,
    /// A bet or raise: its size as a share of the pot (a raise: the raise over the call, of the pot after the call),
    /// and whether it puts the actor all-in.
    Bet { share: f64, allin: bool },
}

fn invested_of(n: &Node) -> Option<[f64; 2]> {
    match n {
        Node::Action(a) => Some(a.invested),
        Node::Fold { invested, .. } | Node::Showdown { invested, .. } => Some(*invested),
        Node::Chance(c) => c.shape().or(c.built_children().first()).and_then(invested_of),
    }
}

fn kinds(a: &ActionNode, eff_stack: f64) -> Vec<Kind> {
    let p = a.player;
    let o = 1 - p;
    let pot_now = a.pot + a.invested[0] + a.invested[1];
    let facing = (a.invested[o] - a.invested[p]).max(0.0);
    a.actions
        .iter()
        .zip(a.children.iter())
        .map(|(act, child)| match act {
            Action::Fold => Kind::Fold,
            Action::Check => Kind::Check,
            Action::Call => Kind::Call,
            Action::Bet(_) => {
                let after = invested_of(child).unwrap_or(a.invested);
                let added = after[p] - a.invested[p];
                let share = ((added - facing) / (pot_now + facing)).max(1e-9);
                Kind::Bet { share, allin: after[p] >= eff_stack - theta_runtime::amount::CHIPS_APART }
            }
        })
        .collect()
}

/// For each fine action, the coarse action standing for it (None: no counterpart), and whether it is the same
/// action (true) or the nearest size (false).
fn map_actions(fine: &[Kind], coarse: &[Kind]) -> Vec<Option<(usize, bool)>> {
    fine.iter()
        .map(|f| match *f {
            Kind::Bet { share, allin } => {
                if allin {
                    if let Some(j) = coarse.iter().position(|c| matches!(c, Kind::Bet { allin: true, .. })) {
                        return Some((j, true));
                    }
                }
                // A sized bet maps to a sized coarse bet when the coarse decision has one (the subtrees below
                // look alike: raises, later streets), else to the all-in.
                let sized = coarse.iter().any(|c| matches!(c, Kind::Bet { allin: false, .. }));
                let mut best: Option<(usize, f64, f64)> = None;
                for (j, c) in coarse.iter().enumerate() {
                    if let Kind::Bet { share: s, allin: a } = *c {
                        if sized && !allin && a {
                            continue;
                        }
                        let d = (share.ln() - s.ln()).abs();
                        let better = match best {
                            None => true,
                            Some((_, bd, bs)) => d < bd - 1e-12 || ((d - bd).abs() <= 1e-12 && s > bs),
                        };
                        if better {
                            best = Some((j, d, s));
                        }
                    }
                }
                // The same size: within 0.5 % of each other (chip rounding of the same percentage).
                best.map(|(j, d, _)| (j, d < 0.005))
            }
            other => coarse.iter().position(|c| *c == other).map(|j| (j, true)),
        })
        .collect()
}

/// A coarse decision's regrets as f32 (any storage; the low-memory mode's parked rows were moved back by the caller).
fn read_regrets(a: &ActionNode) -> Vec<f32> {
    match a.packed.as_deref() {
        Some(pk) => {
            let mut v = vec![0.0f32; pk.entries()];
            pk.load_regrets(&mut v);
            v
        }
        None => a.regrets.to_vec(),
    }
}

/// A coarse decision's strategy sums, where it keeps them (f32 or 16-bit; none in the last-iterate modes).
fn read_sums(a: &ActionNode) -> Option<Vec<f32>> {
    match a.packed.as_deref() {
        Some(pk) if pk.is_fp8() || pk.strat.is_empty() => None,
        Some(pk) => {
            let mut v = vec![0.0f32; pk.entries()];
            pk.load_strat(&mut v);
            Some(v)
        }
        None if a.strat_sum.is_empty() => None,
        None => Some(a.strat_sum.to_vec()),
    }
}

/// A coarse decision's answer, per hand normalised (`actions x hands`): its average strategy where it keeps sums,
/// else the regret match of its regrets (the last iterate). A hand with nothing positive plays uniformly.
fn read_strategy(a: &ActionNode, n: usize) -> Vec<f32> {
    let acts = a.actions.len();
    let src = read_sums(a).unwrap_or_else(|| read_regrets(a));
    let mut out = vec![0.0f32; acts * n];
    for h in 0..n {
        let total: f32 = (0..acts).map(|k| src[k * n + h].max(0.0)).sum();
        for k in 0..acts {
            out[k * n + h] = if total > 0.0 { src[k * n + h].max(0.0) / total } else { 1.0 / acts as f32 };
        }
    }
    out
}

/// Whether a fine decision keeps strategy sums.
fn keeps_sums(a: &ActionNode) -> bool {
    match a.packed.as_deref() {
        Some(pk) => !pk.is_fp8() && !pk.strat.is_empty(),
        None => !a.strat_sum.is_empty(),
    }
}

/// Write a fine decision's rows (`hands`: the acting player's, the rows' width) in its own storage.
fn write_rows(a: &mut ActionNode, regrets: &[f32], sums: Option<&[f32]>, hands: usize) {
    debug_assert!(regrets.iter().all(|x| x.is_finite()));
    let zeros;
    let sums = match sums {
        Some(s) => s,
        None => {
            zeros = vec![0.0f32; regrets.len()];
            &zeros
        }
    };
    match a.packed.as_deref_mut() {
        Some(pk) if pk.is_fp8() => {
            debug_assert_eq!(pk.entries(), regrets.len());
            pk.store_regrets(regrets, hands);
            if pk.has_sums8() {
                pk.store_strat(sums);
            }
        }
        Some(pk) => {
            debug_assert_eq!(pk.regrets.len(), regrets.len());
            pk.store_regrets(regrets, 0);
            pk.store_strat(sums);
        }
        None => {
            debug_assert_eq!(a.regrets.len(), regrets.len());
            a.regrets.copy_from_slice(regrets);
            if !a.strat_sum.is_empty() {
                a.strat_sum.copy_from_slice(sums);
            }
        }
    }
}

/// Scales of the numbers below a shared action (module docs): `reg[q]` for player `q`'s regrets, `sum[q]` for its
/// strategy sums.
#[derive(Clone, Copy, Debug)]
struct Scales {
    reg: [f32; 2],
    sum: [f32; 2],
}

#[derive(Default)]
struct Counts {
    decisions: AtomicU64,
    mapped: AtomicU64,
    same: AtomicU64,
    near: AtomicU64,
    cold: AtomicU64,
    entries: AtomicU64,
}

struct Ctx<'a> {
    /// The coarse game's tables (the frames of its mirrors).
    coarse: &'a Tables,
    hands: [usize; 2],
    eff: [f64; 2],
    sums: bool,
    counts: &'a Counts,
    split: bool,
    strategy: bool,
    as_regrets: bool,
    /// [`carry`]: a shared coarse action's share scales only the positive regrets (what speaks for it), and the
    /// numbers below it are not scaled (GTOpen 1.62's edit head start).
    pos_share: bool,
}

/// Decisions in `n`'s subtree (the cold part's count).
fn count_decisions(n: &Node) -> u64 {
    match n {
        Node::Action(a) => 1 + a.children.iter().map(count_decisions).sum::<u64>(),
        Node::Chance(c) => c.children().iter().map(count_decisions).sum(),
        _ => 0,
    }
}

/// Rows of `perm.len()` hands in `perm`'s frame: hand `h` takes hand `perm[h]`'s number.
fn reframed(rows: Vec<f32>, perm: &[u32]) -> Vec<f32> {
    rows.chunks_exact(perm.len())
        .flat_map(|row| perm.iter().map(|&q| row[q as usize]))
        .collect()
}

/// `frame`: the fine subtree's cards and hands in the coarse one (`twin_child`; `None`: the same): a card the coarse
/// tree left out (suit isomorphism, a dead-card river) reads the subtree that stands for it.
fn walk(
    fine: &mut Node,
    coarse: Option<&Node>,
    frame: Option<&Frame>,
    sc: Scales,
    ctx: &Ctx,
    depth: usize,
) {
    let Some(coarse) = coarse else {
        ctx.counts.decisions.fetch_add(count_decisions(fine), Ordering::Relaxed);
        return;
    };
    match (fine, coarse) {
        (Node::Action(fa), Node::Action(ca)) if fa.player == ca.player => {
            let p = fa.player;
            let n = ctx.hands[p];
            let fk = kinds(fa, ctx.eff[0]);
            let ck = kinds(ca, ctx.eff[1]);
            let map = map_actions(&fk, &ck);
            let mut group = vec![0u32; ck.len()];
            for &(j, _) in map.iter().flatten() {
                group[j] += 1;
            }
            // Strategy-based: the coarse answer stands in for the regrets (their regret match is that answer), no sums.
            // Strategy as regrets: the answer times the row's positive regret total (cold-sized regrets playing it).
            let src_r = if ctx.as_regrets {
                let (mut st, reg) = (read_strategy(ca, n), read_regrets(ca));
                let acts = ck.len();
                for h in 0..n {
                    let total: f32 = (0..acts).map(|k| reg[k * n + h].max(0.0)).sum();
                    for k in 0..acts {
                        st[k * n + h] *= total;
                    }
                }
                st
            } else if ctx.strategy {
                read_strategy(ca, n)
            } else {
                read_regrets(ca)
            };
            let src_s = if ctx.sums && !ctx.strategy && !ctx.as_regrets && keeps_sums(fa) { read_sums(ca) } else { None };
            assert_eq!(src_r.len(), ck.len() * n, "a coarse decision's rows are not its actions x hands");
            let (src_r, src_s) = match frame {
                Some(f) => (
                    reframed(src_r, &f.perm[p]),
                    src_s.map(|s| reframed(s, &f.perm[p])),
                ),
                None => (src_r, src_s),
            };
            let mut r = vec![0.0f32; fk.len() * n];
            let mut s = src_s.as_ref().map(|_| vec![0.0f32; fk.len() * n]);
            let mut shares = vec![0.0f32; fk.len()];
            for (i, m) in map.iter().enumerate() {
                let Some((j, same)) = *m else {
                    ctx.counts.cold.fetch_add(1, Ordering::Relaxed);
                    continue;
                };
                if same {
                    ctx.counts.same.fetch_add(1, Ordering::Relaxed);
                } else {
                    ctx.counts.near.fetch_add(1, Ordering::Relaxed);
                }
                let share = if ctx.split { 1.0 / group[j] as f32 } else { 1.0 };
                shares[i] = share;
                let (kr, ks) = (share * sc.reg[p], share * sc.sum[p]);
                if ctx.pos_share {
                    for (d, &x) in r[i * n..(i + 1) * n].iter_mut().zip(&src_r[j * n..(j + 1) * n]) {
                        *d = x * if x > 0.0 { kr } else { sc.reg[p] };
                    }
                } else {
                    for (d, &x) in r[i * n..(i + 1) * n].iter_mut().zip(&src_r[j * n..(j + 1) * n]) {
                        *d = x * kr;
                    }
                }
                if let (Some(s), Some(src)) = (s.as_mut(), src_s.as_ref()) {
                    for (d, &x) in s[i * n..(i + 1) * n].iter_mut().zip(&src[j * n..(j + 1) * n]) {
                        *d = x * ks;
                    }
                }
            }
            // Invariant: split, the shares of every coarse action used sum to one.
            debug_assert!(!ctx.split || group.iter().enumerate().all(|(j, &g)| g == 0
                || (map.iter().zip(&shares).filter(|(m, _)| m.is_some_and(|(k, _)| k == j)).map(|(_, &x)| x).sum::<f32>() - 1.0).abs() < 1e-5));
            assert!(r.iter().all(|x| x.is_finite()), "a warm-start regret is not finite");
            write_rows(fa, &r, s.as_deref(), n);
            ctx.counts.decisions.fetch_add(1, Ordering::Relaxed);
            ctx.counts.mapped.fetch_add(1, Ordering::Relaxed);
            ctx.counts.entries.fetch_add(r.len() as u64, Ordering::Relaxed);
            let o = 1 - p;
            let child_scales: Vec<Scales> = shares
                .iter()
                .map(|&share| {
                    let mut c = sc;
                    if share > 0.0 && share < 1.0 && !ctx.pos_share {
                        c.reg[o] *= share;
                        c.sum[p] *= share;
                    }
                    c
                })
                .collect();
            let work = |(i, child): (usize, &mut Node)| {
                let cc = map[i].map(|(j, _)| &ca.children[j]);
                walk(child, cc, frame, child_scales[i], ctx, depth + 1);
            };
            if depth < 4 {
                fa.children.par_iter_mut().enumerate().for_each(work);
            } else {
                fa.children.iter_mut().enumerate().for_each(work);
            }
        }
        (Node::Chance(fc), Node::Chance(cc)) => {
            let cards = fc.cards.clone();
            let work = |(i, child): (usize, &mut Node)| {
                let (cc, below) = match twin_child(ctx.coarse, cc, cards[i], frame) {
                    Some((j, below)) => (Some(&cc.children()[j]), below),
                    None => (None, None),
                };
                walk(child, cc, below.as_ref().or(frame), sc, ctx, depth + 1);
            };
            if depth < 6 {
                fc.children_mut().par_iter_mut().enumerate().for_each(work);
            } else {
                fc.children_mut().iter_mut().enumerate().for_each(work);
            }
        }
        (f, _) => {
            ctx.counts.decisions.fetch_add(count_decisions(f), Ordering::Relaxed);
        }
    }
}

/// What `t` iterations of one fixed strategy leave under the kernel's discounts, per unit of the first iteration's
/// numbers: a positive regret, a negative regret (DCFR halves them each iteration: they stay near twice one
/// iteration's), a strategy sum.
fn equivalent_weights(variant: crate::kernel::CfrVariant, t: u32) -> (f32, f32, f32) {
    let (mut pos, mut neg, mut sums) = (1.0f64, 1.0f64, 1.0f64);
    for u in 2..=t {
        let s = variant.step(u);
        pos = pos * s.pos as f64 + 1.0;
        neg = if s.clip { 0.0 } else { neg * s.neg as f64 + 1.0 };
        sums = sums * s.strat as f64 + 1.0;
    }
    (pos as f32, neg as f32, sums as f32)
}

/// Multiply every decision's positive regrets by `pos`, negative ones by `neg` and strategy sums by `sums` (any
/// storage).
fn rescale(n: &mut Node, pos: f32, neg: f32, sums: f32, hands: [usize; 2], depth: usize) {
    match n {
        Node::Action(a) => {
            let nh = hands[a.player];
            let scale_r = |r: &mut [f32]| r.iter_mut().for_each(|x| *x *= if *x > 0.0 { pos } else { neg });
            match a.packed.as_deref_mut() {
                Some(pk) => {
                    let mut r = vec![0.0f32; pk.entries()];
                    pk.load_regrets(&mut r);
                    scale_r(&mut r);
                    pk.store_regrets(&r, if pk.is_fp8() { nh } else { 0 });
                    if !pk.is_fp8() && !pk.strat.is_empty() {
                        let mut s = vec![0.0f32; pk.entries()];
                        pk.load_strat(&mut s);
                        s.iter_mut().for_each(|x| *x *= sums);
                        pk.store_strat(&s);
                    }
                }
                None => {
                    scale_r(&mut a.regrets);
                    a.strat_sum.iter_mut().for_each(|x| *x *= sums);
                }
            }
            if depth < 4 {
                a.children.par_iter_mut().for_each(|c| rescale(c, pos, neg, sums, hands, depth + 1));
            } else {
                a.children.iter_mut().for_each(|c| rescale(c, pos, neg, sums, hands, depth + 1));
            }
        }
        Node::Chance(c) => {
            if depth < 6 {
                c.children_mut().par_iter_mut().for_each(|c| rescale(c, pos, neg, sums, hands, depth + 1));
            } else {
                c.children_mut().iter_mut().for_each(|c| rescale(c, pos, neg, sums, hands, depth + 1));
            }
        }
        _ => {}
    }
}

/// How [`put_strategies`] writes a decision.
pub(crate) struct WrittenAs {
    pub hands: [usize; 2],
    /// The players whose decisions are written.
    pub of: [bool; 2],
    /// What each hand's strategy sums add up to.
    pub sums: f32,
    /// A player's regrets in `to` as a share of those in `from`.
    pub regrets: [f32; 2],
}

/// Writes the answer of `from` (tables `g`) into the same decisions of `to`, in `to`'s storage: as its strategy sums, and as regrets that play it, so that
/// a last iterate shows it too and a solve that goes on starts from it. Both trees have the same decisions; either may leave cards out. `frame`:
/// `to`'s cards and hands in `from`.
pub(crate) fn put_strategies(to: &mut Node, from: &Node, g: &Tables, frame: Option<&Frame>, by: &WrittenAs) {
    match (to, from) {
        (Node::Action(t), Node::Action(f)) => {
            let n = by.hands[t.player];
            if by.of[t.player] {
                let played = read_strategy(f, n);
                let played = frame.map_or(played.clone(), |fr| reframed(played, &fr.perm[t.player]));
                // One size for every hand of the decision, so that a storage of few bits keeps them all equally well.
                let speaks: f32 = read_regrets(f).iter().map(|x| x.max(0.0)).sum::<f32>() / n as f32;
                let size = if speaks > 0.0 && speaks.is_finite() { speaks } else { 1.0 };
                let times = |k: f32| played.iter().map(|x| x * k).collect::<Vec<f32>>();
                let size = size * by.regrets[t.player];
                write_rows(t, &times(size), Some(&times(by.sums)), n);
            }
            t.children.par_iter_mut().zip(f.children.par_iter()).for_each(|(t, f)| put_strategies(t, f, g, frame, by));
        }
        (Node::Chance(t), Node::Chance(f)) => {
            let cards = t.cards.clone();
            t.children_mut().par_iter_mut().enumerate().for_each(|(i, t)| {
                let (at, below) = twin_child(g, f, cards[i], frame).expect("both trees deal the same cards");
                put_strategies(t, &f.children()[at], g, below.as_ref().or(frame), by);
            });
        }
        _ => {}
    }
}

/// Map `coarse`'s regrets and strategy sums onto `fine` (module docs) and set `fine`'s DCFR clock. `fine` must be
/// fresh (no iteration yet) and both games must be the same spot: the same board, pot, stack, hands and weights.
/// The caller gives both the same payoffs, rake and bunching. `coarse` is changed only in its form: a parked
/// low-memory game is unparked, shared river subtrees are built. Either may be reduced (suit isomorphism, dead-card
/// rivers merged) or the full tree: a card `coarse` left out is read through its mirror.
pub fn transfer(coarse: &mut Game, fine: &mut Game, opts: &WarmOptions) -> Result<WarmReport, Error> {
    transfer_with(coarse, fine, opts, false)
}

/// [`transfer`] from a **neighbouring spot** (`examples/speed_exp.rs`;
/// results/leafnet_fast_2026-12-21): the same board and the same hands (every combo not blocked by the board, as
/// realization's floored ranges give), but other range weights, pot and stacks (so other bet trees; actions map by
/// size as between a coarse and a fine tree). Only the seed changes: the fine solve still runs to its own target,
/// measured exactly on the fine game. Measured, it does not pay with any [`Method`]: seeded solves took more
/// iterations than cold ones, so nothing uses it by default.
pub fn transfer_from_neighbour(seed: &mut Game, fine: &mut Game, opts: &WarmOptions) -> Result<WarmReport, Error> {
    transfer_with(seed, fine, opts, true)
}

fn transfer_with(coarse: &mut Game, fine: &mut Game, opts: &WarmOptions, neighbour: bool) -> Result<WarmReport, Error> {
    let strategy = opts.method == Method::Strategy;
    if strategy && opts.equivalent == 0 {
        return Err("warm start: equivalent iterations must be at least 1".into());
    }
    let as_regrets = opts.method == Method::StrategyAsRegrets;
    if !strategy && !(opts.weight > 0.0 && opts.weight <= 1.0) {
        return Err(err!("warm start weight {} is not in (0, 1]", opts.weight));
    }
    if fine.iteration != 0 {
        return Err("warm start needs a fine game that has not iterated yet".into());
    }
    if coarse.iteration == 0 {
        return Err("the coarse game has not been solved".into());
    }
    if coarse.cfg.board != fine.cfg.board {
        return Err("the warm start's seed is on another board".into());
    }
    if !neighbour && (coarse.cfg.pot != fine.cfg.pot || coarse.cfg.eff_stack != fine.cfg.eff_stack) {
        return Err("the coarse and the fine game are not the same spot (board, pot, stack)".into());
    }
    // A neighbour has its own weights; the hands (rows of every decision) must still be the same.
    if coarse.t.hands != fine.t.hands || (!neighbour && coarse.t.weights != fine.t.weights) {
        return Err("the coarse and the fine game have different ranges".into());
    }
    // The transfer walks both trees node by node: shared river subtrees (compact storage) built for good.
    coarse.unshare_rivers();
    fine.unshare_rivers();
    coarse.unpark_last_iterate();
    fine.unpark_last_iterate();
    let counts = Counts::default();
    let ctx = Ctx {
        coarse: &coarse.t,
        hands: [fine.t.hands[0].len(), fine.t.hands[1].len()],
        eff: [fine.cfg.eff_stack, coarse.cfg.eff_stack],
        sums: opts.sums,
        counts: &counts,
        split: opts.split,
        strategy,
        as_regrets,
        pos_share: false,
    };
    if strategy {
        // The mapped answer as the regrets (scales 1: a strategy is not weighted by reach), then one iteration at the
        // DCFR clock 1, whose discounts are 0: the regrets become the mapped answer's own regrets in the fine game
        // and the sums its reach-weighted strategy. Weighted as `equivalent` iterations of it, the clock there.
        walk(
            &mut fine.root,
            Some(&coarse.root),
            None,
            Scales {
                reg: [1.0; 2],
                sum: [1.0; 2],
            },
            &ctx,
            0,
        );
        fine.iteration = 0;
        fine.iterate();
        let (pos, neg, sums) = equivalent_weights(fine.kernel_options().variant, opts.equivalent);
        rescale(&mut fine.root, pos, neg, sums, ctx.hands, 0);
        fine.iteration = opts.equivalent;
    } else {
        let w = opts.weight as f32;
        walk(
            &mut fine.root,
            Some(&coarse.root),
            None,
            Scales {
                reg: [w; 2],
                sum: [w; 2],
            },
            &ctx,
            0,
        );
        // The sums come with the weight they were built with; without them there is nothing to mix.
        fine.set_averaging(if opts.sums { Some(coarse.averaging()) } else { None });
        fine.iteration = ((opts.weight * coarse.iteration as f64).round() as u32).max(1);
    }
    let get = |x: &AtomicU64| x.load(Ordering::Relaxed);
    Ok(WarmReport {
        decisions: get(&counts.decisions),
        mapped: get(&counts.mapped),
        actions_same: get(&counts.same),
        actions_near: get(&counts.near),
        actions_cold: get(&counts.cold),
        entries: get(&counts.entries),
        iteration: fine.iteration,
    })
}

/// The DCFR clock a re-solve of an edited spot starts at (GTOpen 1.62's `WARM_CLOCK`).
pub const EDIT_CLOCK: u32 = 20;

/// The new spot's stack-to-pot ratio as a share of the old one's that a head start accepts (GTOpen 1.62's
/// `DEPTH_REACH`: a much shallower tree solves so fast that the head start costs what it saves; a much deeper one
/// plays too differently).
pub const EDIT_DEPTH_REACH: std::ops::RangeInclusive<f64> = 2.0 / 3.0..=2.0;

/// DCFR with strategy sums under any averaging weight, no pruning: the kernels whose regrets are the same bits.
fn plain_dcfr(o: crate::kernel::KernelOptions) -> bool {
    o.variant.averaging().is_some() && o == crate::kernel::KernelOptions { variant: o.variant, ..Default::default() }
}

/// Why the solved `old` game is no head start for the edited `new` one (None: [`carry`] may run). Measured in
/// results/warm_resolve_2026-12-22 for f32 DCFR trees with stack and bet-size edits in chip EV (ICM measured and
/// refused: no reliable gain). Another rake and anything else is refused, so a head start never runs where it was not measured: an
/// unsolved or barely solved old game (fewer than [`EDIT_CLOCK`] iterations), another board, other ranges, a
/// nodelock or a trusted read on the old game (its regrets answer a locked game), tournament payoffs on either, bunching that
/// differs or is not `Marginal` (the same marginal weights: measured, results/bunching_default_2026-12-24), 16-bit or compact storage, another or
/// a last-iterate kernel (any averaging weight will do, on either side: only regrets are carried and they do not depend on it,
/// results/averaging_weight_fast_2026-12-24 "Head starts"), a new game already iterated, or a
/// stack-to-pot ratio outside [`EDIT_DEPTH_REACH`] of the old one.
pub fn edit_refusal(old: &Game, new: &Game) -> Option<String> {
    let spr = |g: &Game| g.cfg.eff_stack / g.cfg.pot;
    let why = if old.iteration < EDIT_CLOCK {
        "the old spot was barely solved"
    } else if old.notes.strategy_only {
        "the old spot holds strategies only"
    } else if new.iteration != 0 {
        "the new spot has started solving"
    } else if old.cfg.board != new.cfg.board {
        "another board"
    } else if old.t.hands != new.t.hands || old.t.weights != new.t.weights {
        "other ranges"
    } else if !old.strategy_locks().is_empty() || old.trust().is_some() {
        "the old spot has nodelocks or a trusted read"
    } else if old.payoff.is_some() || new.payoff.is_some() {
        // ICM / tournament payoffs: measured, no gain on half the stack edits (1.00-1.08x the cold iterations)
        "tournament payoffs (measured: no reliable gain)"
    } else if !match (old.bunching(), new.bunching()) {
        (None, None) => true,
        (Some(a), Some(b)) => a.same_marginals(b),
        _ => false,
    } {
        "another bunching setting (measured only for the marginal method with the same folded players)"
    } else if old.rake_fraction != new.rake_fraction || old.rake_cap != new.rake_cap || old.rake_folds != new.rake_folds {
        "another rake (not measured)"
    } else if !plain_dcfr(old.kernel_options()) || !plain_dcfr(new.kernel_options()) {
        "not the DCFR kernel (dcfr, dcfr-g3, dcfr-g4, no pruning) on both"
    } else if old.is_compressed() || new.is_compressed() || old.is_compact() || new.is_compact() {
        "not f32 storage on both (16-bit and compact were not measured)"
    } else if !(old.cfg.pot > 0.0 && new.cfg.pot > 0.0 && EDIT_DEPTH_REACH.contains(&(spr(new) / spr(old).max(1e-9)))) {
        "the stack-to-pot ratio moved too far"
    } else {
        return None;
    };
    Some(why.to_string())
}

/// A head start for the re-solve of an edited spot (GTOpen 1.62, `warm.rs` `carry_regrets`; results/warm_resolve_2026-12-22):
/// `old` is the solved spot before the edit, `new` the edited one, built and not iterated yet. The same board and
/// ranges; the pot, the stacks and the bet sizes may differ. The trees are walked together as in [`transfer`]
/// (fold / check / call alike, all-in with all-in, a bet with the nearest size); only the regrets are carried, in
/// the pot's units (scaled by `new` pot / `old` pot), new sizes that start from one old size share its positive
/// regret; no strategy sums (the average starts empty); the DCFR clock starts at `clock`.
pub fn carry(old: &mut Game, new: &mut Game, clock: u32) -> Result<WarmReport, Error> {
    if new.iteration != 0 {
        return Err("a head start needs a game that has not iterated yet".into());
    }
    if old.iteration == 0 {
        return Err("the old game has not been solved".into());
    }
    if old.cfg.board != new.cfg.board {
        return Err("the two games are of different boards".into());
    }
    if old.t.hands != new.t.hands || old.t.weights != new.t.weights {
        return Err("the two games have different ranges".into());
    }
    if !(old.cfg.pot > 0.0 && new.cfg.pot > 0.0) {
        return Err("a pot is not positive".into());
    }
    old.unshare_rivers();
    new.unshare_rivers();
    old.unpark_last_iterate();
    new.unpark_last_iterate();
    let unit = (new.cfg.pot / old.cfg.pot) as f32;
    let counts = Counts::default();
    let ctx = Ctx {
        coarse: &old.t,
        hands: [new.t.hands[0].len(), new.t.hands[1].len()],
        eff: [new.cfg.eff_stack, old.cfg.eff_stack],
        sums: false,
        counts: &counts,
        split: true,
        strategy: false,
        as_regrets: false,
        pos_share: true,
    };
    walk(
        &mut new.root,
        Some(&old.root),
        None,
        Scales {
            reg: [unit; 2],
            sum: [0.0; 2],
        },
        &ctx,
        0,
    );
    new.iteration = clock;
    new.set_averaging(None);
    let get = |x: &AtomicU64| x.load(Ordering::Relaxed);
    Ok(WarmReport {
        decisions: get(&counts.decisions),
        mapped: get(&counts.mapped),
        actions_same: get(&counts.same),
        actions_near: get(&counts.near),
        actions_cold: get(&counts.cold),
        entries: get(&counts.entries),
        iteration: new.iteration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarse_sizes_keep_the_middle() {
        assert_eq!(coarse_sizes(&[], 1), Vec::<f64>::new());
        assert_eq!(coarse_sizes(&[75.0], 1), vec![75.0]);
        // Fast mode's rule: the middle one, the lower of two.
        assert_eq!(coarse_sizes(&[75.0, 33.0], 1), vec![33.0]);
        assert_eq!(coarse_sizes(&[33.0, 75.0, 125.0], 1), vec![75.0]);
        assert_eq!(coarse_sizes(&[19.67, 32.79, 54.92, 82.79, 124.59], 1), vec![54.92]);
        assert_eq!(coarse_sizes(&[20.0, 32.94, 55.29, 82.94, 124.71, 200.0], 2), vec![20.0, 200.0]);
        assert_eq!(coarse_sizes(&[20.0, 32.94, 55.29, 82.94], 3), vec![20.0, 32.94, 82.94]);
        assert_eq!(coarse_sizes(&[33.0, 75.0], 2), vec![33.0, 75.0]);
    }

    #[test]
    fn nearest_bet_and_allin() {
        let b = |share: f64, allin: bool| Kind::Bet { share, allin };
        let coarse = [Kind::Check, b(0.75, false), b(3.0, true)];
        let fine = [Kind::Check, b(0.33, false), b(0.75, false), b(1.25, false), b(3.0, true)];
        let m = map_actions(&fine, &coarse);
        assert_eq!(m, vec![Some((0, true)), Some((1, false)), Some((1, true)), Some((1, false)), Some((2, true))]);
        // No bet in the coarse decision: the fine bets have no counterpart.
        let m = map_actions(&fine, &[Kind::Check]);
        assert_eq!(m, vec![Some((0, true)), None, None, None, None]);
        // An all-in maps to the nearest size when the coarse decision has no all-in.
        let m = map_actions(&[b(4.0, true)], &[Kind::Fold, Kind::Call, b(0.6, false)]);
        assert_eq!(m, vec![Some((2, false))]);
        // A sized bet nearer the all-in than the sized coarse bet still maps to the sized bet; with no sized coarse
        // bet, to the all-in.
        let m = map_actions(&[b(1.25, false)], &[Kind::Check, b(0.75, false), b(2.0, true)]);
        assert_eq!(m, vec![Some((1, false))]);
        let m = map_actions(&[b(1.25, false)], &[Kind::Check, b(2.0, true)]);
        assert_eq!(m, vec![Some((1, false))]);
    }
}
