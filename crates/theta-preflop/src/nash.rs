//! Push/fold Nash solver ("enumerated" engine).
//!
//! Ported from HRC classes `rC` (tree builder), `mF` (which actions a tree
//! offers), `qY` (decision node), `rk`/`rp`/`rl`/`rr`/`rm`/`rn` (end nodes),
//! `rd` (batched three-way updates), `rx` (Fictitious Play), `rw` (CFR+) and
//! `bE` (the driver loop).
//!
//! Strategies are per hand class (169). Every end node keeps, for each
//! player in it, the weight with which each of that player's classes reaches
//! the node, plus tables of how those weights combine with the preflop
//! all-in results. An iteration
//!
//! 1. walks the tree bottom-up to get the EV of every action for the player
//!    acting at each decision node,
//! 2. walks it top-down, letting the algorithm adjust each node's strategy
//!    and pushing the *change* in reach weights into the end nodes.
//!
//! Because the end nodes are updated by deltas, an algorithm that changes few
//! hands per iteration (Fictitious Play) is cheap even three-way.
//!
//! A decision node's first child is special: it receives the acting player's
//! reach unscaled, and its weight is taken as "everything not going to the
//! other children". For a normal node the first child is the fold.

use crate::betting::{end_states, format_path, Action, ActionKind, Compat, EndState, HandSetup, Position, Rake};
use crate::hands::{class_weight, NUM_CLASSES};
use crate::preflop3::{self, Order};
use crate::tree::{CheckNode, CheckRules, PostflopRules, TreeRules};
use crate::bunching::{self as bunch, Bunching};
use crate::{equity, fgs, preflop};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const N: usize = NUM_CLASSES;

mod view;
const EPS: f64 = 1e-12;

/// HRC throws a `RuntimeException` when its bookkeeping stops adding up
/// (it can, on degenerate trees). The port reports the same conditions as errors.
macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err(format!($($arg)*));
        }
    };
}

pub mod rnr;

/// One number per hand class.
pub type Hands = Vec<f64>;
type Reach = Option<Arc<Hands>>;

/// Bounties on the players' heads (theta-payout).
pub use theta_payout::bounty::{add_bounty_pool, Bounty};

/// How final stacks are valued (`kT` and its calculators).
#[derive(Debug, Clone, PartialEq)]
pub enum EquityModel {
    /// A player's equity is their stack in chips.
    ChipEv { rake: Option<Rake> },
    /// Malmuth-Harville ICM with prizes from first place down. With
    /// bounties, the bounties still in play are valued in proportion to
    /// chips (`ll`).
    Icm { payouts: Vec<f64>, bounty: Option<Bounty> },
    /// ICM for one table of a larger tournament (`kS`, `li`, `lh`).
    /// `other_stacks` are the stacks at the other tables, in chips; with
    /// bounties, each of those players carries `other_bounty`.
    MttIcm {
        payouts: Vec<f64>,
        other_stacks: Vec<f64>,
        bounty: Option<Bounty>,
        other_bounty: f64,
        /// HRC's computation, DE-ICM ([`crate::mtt_de`]), or DE-ICM where HRC would approximate.
        method: crate::mtt_de::MttMethod,
    },
    /// Milestone ("American") satellite, not in HRC: a player whose stack reaches `target` chips
    /// wins a seat worth `seat_value` and leaves; the `seats` still unclaimed go to the players left
    /// under ICM, with `extra` cash for the places after the seats (see [`crate::satellite`]).
    Milestone { seats: usize, seat_value: f64, extra: Vec<f64>, target: f64 },
    /// Future Game Simulation: ICM applied after playing out `depth` more
    /// hands with approximate strategies (see [`crate::fgs`]).
    Fgs {
        payouts: Vec<f64>,
        bounty: Option<Bounty>,
        depth: usize,
        /// Three-way pots are followed up only while the depth is below this (HRC's default is 1).
        depth_3way: usize,
        next_level: Option<fgs::NextLevel>,
    },
    /// Tournament continuation values (experiment E1, [`crate::continuation`]): the stacks are
    /// valued by solving the rest of the tournament (push/fold at these blinds) for the last 2
    /// to 4 players instead of the ICM formula; more players left: ICM. The table is solved
    /// when the valuation is made (`table` None) and cached per spec.
    Continuation { payouts: Vec<f64>, options: crate::continuation::Options, table: crate::continuation::Handle },
}

/// ICM equity for the stacks at the start of a hand; bounties still in play
/// are shared out in proportion to chips (`kE`, `ll.b`).
pub(crate) fn icm_value(payouts: &[f64], stacks: &[i64], bounty: Option<&Bounty>) -> Vec<f64> {
    let mut out = equity::icm(&equity::to_chips(stacks), payouts);
    add_bounty_pool(&mut out, stacks, bounty);
    out
}

/// Equity of each player once a hand has ended: prizes and bounties won in
/// it, plus `next_value` of the survivors' stacks in next-hand seat order.
pub(crate) fn settle_hand(
    payouts: &[f64],
    setup: &HandSetup,
    end: &EndState,
    bounty: Option<&Bounty>,
    next_value: &mut dyn FnMut(&equity::NextHand, Option<&Bounty>) -> Result<Vec<f64>, String>,
) -> Result<Vec<f64>, String> {
    let (mut out, next, next_bounty) = settle_start(payouts, setup, end, bounty);
    let survivors = next_value(&next, next_bounty.as_ref())?;
    settle_finish(&mut out, &next, &survivors);
    Ok(out)
}

/// [`settle_hand`] up to the value of the next hand: prizes and bounties won in the hand, the
/// next hand's seating and its bounties.
pub(crate) fn settle_start(
    payouts: &[f64],
    setup: &HandSetup,
    end: &EndState,
    bounty: Option<&Bounty>,
) -> (Vec<f64>, equity::NextHand, Option<Bounty>) {
    let mut out = equity::bustout_payouts(payouts, &setup.stacks, &end.stacks);
    let next = equity::next_hand(&end.stacks, setup.moving_button, setup.skip_sb);
    let mut next_bounty = None;
    if let Some(bounty) = bounty {
        let (paid, kept) = bounty.awards(&end.busted_by);
        for (o, p) in out.iter_mut().zip(&paid) {
            *o += p;
        }
        next_bounty = Some(bounty.after(&kept, &next));
    }
    (out, next, next_bounty)
}

/// The rest of [`settle_hand`]: the value of the next hand (`survivors`, in its seat order) added.
pub(crate) fn settle_finish(out: &mut [f64], next: &equity::NextHand, survivors: &[f64]) {
    for (i, seat) in next.seat_map.iter().enumerate() {
        if let Some(s) = seat {
            out[i] += survivors[*s];
        }
    }
}

impl EquityModel {
    /// Equity of each player for the given stacks at the start of a hand (`compat`: the hand's mode).
    fn value(&self, stacks: &[i64], bounty: Option<&Bounty>, compat: Compat) -> Result<Vec<f64>, String> {
        match self {
            EquityModel::ChipEv { .. } => Ok(equity::chip_ev(stacks)),
            EquityModel::Icm { payouts, .. } => Ok(icm_value(payouts, stacks, bounty)),
            EquityModel::Milestone { seats, seat_value, extra, target } => Ok(crate::satellite::milestone_values(
                &equity::to_chips(stacks),
                *target,
                *seats,
                *seat_value,
                extra,
                &|s: &[f64], p: &[f64]| equity::icm(s, p),
            )),
            EquityModel::MttIcm { payouts, other_stacks, method, .. } => {
                let chips = equity::to_chips(stacks);
                let mut out = match method.resolve(other_stacks.len(), compat) {
                    crate::mtt_de::MttMethod::De => crate::mtt_de::equities(payouts, &chips, other_stacks)?,
                    _ => crate::mtt::equities(payouts, &chips, other_stacks)?,
                };
                self.add_mtt_bounties(&mut out, stacks, &chips, bounty);
                Ok(out)
            }
            EquityModel::Fgs { .. } => Err("FGS equities need a Valuation".into()),
            EquityModel::Continuation { payouts, table, .. } => Ok(table
                .0
                .as_ref()
                .and_then(|t| t.value(stacks))
                .unwrap_or_else(|| equity::icm(&equity::to_chips(stacks), payouts))),
        }
    }

    /// MTT ICM: all bounties in the tournament, valued in proportion to chips (`li.b`, `lh.a()`),
    /// added to the table's equities `out` (`chips`: `stacks` in chips).
    fn add_mtt_bounties(&self, out: &mut [f64], stacks: &[i64], chips: &[f64], bounty: Option<&Bounty>) {
        if let EquityModel::MttIcm { other_stacks, other_bounty, .. } = self {
                let pool = match bounty {
                    None => 0.0,
                    Some(Bounty::Knockout(amount)) => (stacks.len() + other_stacks.len()) as f64 * amount,
                    Some(Bounty::Progressive { bounties, .. }) => {
                        crate::mtt::stream_sum(bounties) + other_stacks.len() as f64 * other_bounty
                    }
                };
                let all_chips = (crate::mtt::stream_sum(chips) + crate::mtt::stream_sum(other_stacks)) * 100.0;
                for (i, e) in out.iter_mut().enumerate() {
                    *e += stacks[i] as f64 / all_chips * pool;
                }
        }
    }

    fn bounty(&self) -> Option<&Bounty> {
        match self {
            EquityModel::ChipEv { .. } | EquityModel::Milestone { .. } | EquityModel::Continuation { .. } => None,
            EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } => {
                bounty.as_ref()
            }
        }
    }

    pub(crate) fn rake(&self) -> Option<&Rake> {
        match self {
            EquityModel::ChipEv { rake } => rake.as_ref(),
            _ => None,
        }
    }

    fn validate(&self, setup: &HandSetup) -> Result<(), String> {
        ensure!(setup.splash >= 0, "the splash pot must be 0 or more");
        ensure!(
            setup.splash == 0 || !matches!(self, EquityModel::Continuation { .. }),
            "a splash pot cannot go with the continuation model (its table is built for the chips at the table)"
        );
        if let Some(Bounty::Progressive { bounties, factor }) = self.bounty() {
            ensure!(bounties.len() == setup.players(), "one bounty per player is required");
            ensure!((0.0..=1.0).contains(factor), "the progressive factor must be between 0 and 1");
        }
        if let EquityModel::Icm { payouts, .. }
        | EquityModel::MttIcm { payouts, .. }
        | EquityModel::Fgs { payouts, .. }
        | EquityModel::Continuation { payouts, .. } = self
        {
            ensure!(!payouts.is_empty(), "at least one prize is required");
        }
        if let EquityModel::Milestone { seats, seat_value, target, .. } = self {
            ensure!(*seats >= 1, "a satellite needs at least one seat");
            ensure!(*seat_value > 0.0 && *target > 0.0, "seat value and milestone target must be positive");
        }
        if let EquityModel::MttIcm { other_stacks, .. } = self {
            ensure!(other_stacks.iter().all(|&s| s > 0.0), "stacks at the other tables must be positive");
        }
        if let EquityModel::Fgs { depth, next_level, .. } = self {
            // HRC's depth rules give 0 to 20 (0: the end states are valued by ICM directly).
            ensure!((0..=20).contains(depth), "the FGS depth must be between 0 and 20");
            if let Some(level) = next_level {
                ensure!(level.at_depth >= 1, "the next blind level must start at depth 1 or later");
                ensure!(level.big_blind > 0 && level.small_blind >= 0 && level.ante >= 0, "blinds must be positive");
            }
        }
        Ok(())
    }
}

/// An equity model applied to one hand.
#[derive(Clone)]
pub struct Valuation {
    pub model: EquityModel,
    /// Shared by the copies of a solver: it only remembers values it has computed.
    fgs: Option<Arc<fgs::Calculator>>,
    /// The hand's mode ([`HandSetup::compat`]).
    compat: Compat,
}

impl Valuation {
    pub fn new(mut model: EquityModel, setup: &HandSetup) -> Result<Self, String> {
        model.validate(setup)?;
        if let EquityModel::Continuation { payouts, options, table } = &mut model {
            if table.0.is_none() {
                let total: i64 = setup.stacks.iter().sum();
                let spec = options.spec(payouts, total, setup)?;
                let threads = crate::resources::threads_for(crate::tuning::Workload::Nash);
                table.0 = Some(crate::continuation::cached(&spec, threads)?);
            }
        }
        let fgs = match &model {
            EquityModel::Fgs { payouts, depth, depth_3way, next_level, .. } => {
                Some(Arc::new(fgs::Calculator::new(setup, payouts.clone(), *depth, *depth_3way, next_level.clone())?))
            }
            _ => None,
        };
        Ok(Valuation { model, fgs, compat: setup.compat })
    }

    /// Equity of each player before the hand.
    pub fn start(&self, setup: &HandSetup) -> Result<Vec<f64>, String> {
        match &self.fgs {
            // HRC reports the value of these stacks one hand on (`lc.a()`), not of the hand being solved.
            Some(fgs) => fgs.value(&setup.stacks, setup.skip_sb, 1, self.model.bounty()),
            None => self.model.value(&setup.stacks, self.model.bounty(), self.compat),
        }
    }

    /// Equity of each player once the hand has ended in `end`: prizes and
    /// bounties won in this hand plus the value of the stacks next hand.
    pub fn end(&self, setup: &HandSetup, end: &EndState) -> Result<Vec<f64>, String> {
        let bounty = self.model.bounty();
        let payouts = match &self.model {
            EquityModel::ChipEv { .. } => return self.model.value(&end.stacks, None, self.compat),
            EquityModel::Fgs { .. } => return self.fgs.as_ref().expect("FGS calculator").end(setup, 0, end, bounty),
            EquityModel::Continuation { payouts, .. } => {
                return settle_hand(payouts, setup, end, None, &mut |next, _| self.model.value(&next.stacks, None, self.compat));
            }
            EquityModel::Icm { payouts, .. } => &payouts[..],
            EquityModel::Milestone { seats, seat_value, extra, .. } => {
                let payouts = crate::satellite::payouts(*seats, *seat_value, extra);
                return settle_hand(&payouts, setup, end, None, &mut |next, _| self.model.value(&next.stacks, None, self.compat));
            }
            // The players at the other tables are assumed to outlast anyone busting here.
            EquityModel::MttIcm { payouts, other_stacks, .. } => payouts.get(other_stacks.len()..).unwrap_or(&[]),
        };
        settle_hand(payouts, setup, end, bounty, &mut |next, bounty| self.model.value(&next.stacks, bounty, self.compat))
    }
}

impl Valuation {
    /// [`Self::end`] of each of `ends`, the same numbers to the last bit. Under ICM
    /// ([`equity::icm_many`]) and MTT ICM computed by DE-ICM ([`crate::mtt_de::equities_many`]) the
    /// tables are valued side by side; otherwise one after the other.
    pub fn end_many(&self, setup: &HandSetup, ends: &[EndState]) -> Vec<Result<Vec<f64>, String>> {
        if let EquityModel::Icm { payouts, bounty } = &self.model {
            if ends.len() > 1 && !classic_ends() {
                let started: Vec<_> = ends.iter().map(|end| settle_start(payouts, setup, end, bounty.as_ref())).collect();
                let chips: Vec<Vec<f64>> = started.iter().map(|(_, next, _)| equity::to_chips(&next.stacks)).collect();
                let tables = equity::icm_many(&chips, payouts);
                return started
                    .into_iter()
                    .zip(tables)
                    .map(|((mut out, next, next_bounty), mut table)| {
                        add_bounty_pool(&mut table, &next.stacks, next_bounty.as_ref());
                        settle_finish(&mut out, &next, &table);
                        Ok(out)
                    })
                    .collect();
            }
        }
        if let EquityModel::MttIcm { payouts, other_stacks, method, .. } = &self.model {
            if method.resolve(other_stacks.len(), self.compat) == crate::mtt_de::MttMethod::De && ends.len() > 1 && !classic_ends() {
                let bounty = self.model.bounty();
                let tail = payouts.get(other_stacks.len()..).unwrap_or(&[]);
                let started: Vec<_> = ends.iter().map(|end| settle_start(tail, setup, end, bounty)).collect();
                let chips: Vec<Vec<f64>> = started.iter().map(|(_, next, _)| equity::to_chips(&next.stacks)).collect();
                if let Ok(tables) = crate::mtt_de::equities_many(payouts, &chips, other_stacks) {
                    return started
                        .into_iter()
                        .zip(tables)
                        .zip(&chips)
                        .map(|(((mut out, next, next_bounty), mut table), chips)| {
                            self.model.add_mtt_bounties(&mut table, &next.stacks, chips, next_bounty.as_ref());
                            settle_finish(&mut out, &next, &table);
                            Ok(out)
                        })
                        .collect();
                }
                // A failure: each on its own, for the message of the first that fails.
            }
        }
        ends.iter().map(|end| self.end(setup, end)).collect()
    }
}

/// `THETA_ENDS=classic`: [`Valuation::end_many`] values every end on its own (for comparisons).
fn classic_ends() -> bool {
    static CLASSIC: OnceLock<bool> = OnceLock::new();
    *CLASSIC.get_or_init(|| std::env::var("THETA_ENDS").is_ok_and(|v| v == "classic"))
}

#[cfg(test)]
thread_local! {
    /// Makes this thread's trees value their ends where they are built, as before [`EndSet`].
    pub(crate) static INLINE_ENDS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Every field of an `EndState`, so equal keys are equal results whatever the valuation reads.
type EndKey = (Vec<i64>, bool, Vec<Option<Vec<usize>>>, usize);

/// The different results of the ends of a tree, collected while it is built and valued
/// afterwards on every thread allowed ([`EndSet::values`]). Under ICM one value takes the whole field,
/// and with FGS one takes a simulation of the next hands; a tree has tens of thousands of ends
/// with the same results again and again, and each different one is valued once.
///
/// The values are the same, to the last bit, as valuing each end where it is built:
/// [`Valuation::end`] depends on nothing but its arguments (FGS remembers the next hands it
/// has valued, and each is a pure function of its stacks), so every value is computed by the
/// same code from the same `EndState` whichever thread computes it and in whatever order.
#[derive(Default)]
pub(crate) struct EndSet {
    /// Each different result once, in the order first met.
    states: Vec<EndState>,
    seen: HashMap<EndKey, u32>,
}

impl EndSet {
    /// Whether the ends of trees valued by `valuation` are collected: ICM, MTT ICM and FGS,
    /// whose values are costly. Chip EV is a division.
    pub(crate) fn wanted(valuation: &Valuation) -> bool {
        #[cfg(test)]
        if INLINE_ENDS.with(|f| f.get()) {
            return false;
        }
        matches!(
            valuation.model,
            EquityModel::Icm { .. } | EquityModel::MttIcm { .. } | EquityModel::Fgs { .. } | EquityModel::Continuation { .. }
        )
    }

    /// The number of `state` among the different results, adding it if it is new.
    pub(crate) fn id(&mut self, state: &EndState) -> Result<u32, String> {
        let key: EndKey = (state.stacks.clone(), state.split, state.busted_by.clone(), state.contestants);
        if let Some(&id) = self.seen.get(&key) {
            return Ok(id);
        }
        let id = u32::try_from(self.states.len()).map_err(|_| "too many different hand results".to_string())?;
        self.seen.insert(key, id);
        self.states.push(state.clone());
        Ok(id)
    }

    /// The equities of every different result, by number, worked out on [`crate::resources::threads`] threads. A failure
    /// is the one of the lowest number, the first a build valuing as it goes would have met.
    pub(crate) fn values(self, setup: &HandSetup, valuation: &Valuation) -> Result<Vec<Vec<f64>>, String> {
        use std::sync::atomic::AtomicBool;
        drop(self.seen);
        let states = self.states;
        let total = states.len();
        // FGS: the hands the results lead to, valued breadth first on every thread allowed.
        if let Some(fgs) = &valuation.fgs {
            fgs.prepare_ends(setup, &states, valuation.model.bounty());
        }
        let stop = crate::interrupt::flag();
        let stopped = || stop.as_ref().is_some_and(|f| f.load(Ordering::Relaxed));
        let cores = crate::resources::threads_for(crate::tuning::Workload::Nash);
        // Few results: one at a time, each with FGS's own threads for the next hands.
        let threads = if total < 2 * cores { 1 } else { cores };
        // Small batches: values differ in cost, so idle threads keep taking work.
        const BATCH: usize = 8;
        let next = AtomicUsize::new(0);
        let halted = AtomicBool::new(false);
        let work = |nested: bool| {
            let before = fgs::set_nested(nested);
            let mut done: Vec<(usize, Result<Vec<f64>, String>)> = Vec::new();
            loop {
                if stopped() {
                    halted.store(true, Ordering::Relaxed);
                    break;
                }
                let first = next.fetch_add(BATCH, Ordering::Relaxed);
                if first >= total {
                    break;
                }
                let last = (first + BATCH).min(total);
                done.extend((first..last).zip(valuation.end_many(setup, &states[first..last])));
            }
            fgs::set_nested(before);
            done
        };
        let mut values: Vec<Option<Result<Vec<f64>, String>>> = (0..total).map(|_| None).collect();
        let parts: Vec<Vec<(usize, Result<Vec<f64>, String>)>> = if threads <= 1 {
            vec![work(false)]
        } else {
            std::thread::scope(|scope| {
                // Each thread values whole results; FGS then simulates the next hands of each
                // on that thread alone, rather than every thread starting threads of its own.
                let handles: Vec<_> =
                    (0..threads).map(|_| scope.spawn(|| crate::resources::as_worker(|| work(true)))).collect();
                handles.into_iter().map(|h| h.join().expect("an equity worker panicked")).collect()
            })
        };
        for (i, v) in parts.into_iter().flatten() {
            values[i] = Some(v);
        }
        if halted.load(Ordering::Relaxed) || stopped() {
            return Err(crate::interrupt::STOPPED.to_string());
        }
        values.into_iter().map(|v| v.expect("every result was valued")).collect()
    }
}

/// Probability of being dealt each class. HRC computes it in single precision.
fn prior() -> &'static [f64] {
    static P: OnceLock<Vec<f64>> = OnceLock::new();
    P.get_or_init(|| (0..N).map(|c| (class_weight(c) / 1326.0f32) as f64).collect())
}

/// Heads-up results `[tie, first wins, second wins]`, indexed `(first * 169 + second) * 3`.
/// From the two-way table of mode `compat`.
fn two_way(compat: Compat) -> &'static [f64] {
    static T: [OnceLock<Vec<f64>>; 2] = [OnceLock::new(), OnceLock::new()];
    T[usize::from(compat.is_hrc())].get_or_init(|| {
        let mut t = Vec::with_capacity(N * N * 3);
        for a in 0..N {
            for b in 0..N {
                let m = preflop::matchup(a, b, compat);
                t.extend([m.tie, m.win, m.lose]);
            }
        }
        t
    })
}

/// Position of each class in HRC's `sklansky.range` ranking; breaks ties in Fictitious Play.
fn sklansky_rank() -> &'static [usize] {
    theta_cards::ranked::sklansky_rank()
}

/// EV and weight of each hand class of one player at a node (`ra`).
#[derive(Debug, Clone)]
pub struct HandEvs {
    pub ev: Hands,
    /// How often the class gets here, not counting the player's own strategy.
    pub weight: Hands,
    /// How informative `weight` is: 2 = the same factor for every class
    /// (the player is not in the node), 3 = per class.
    kind: u8,
}

impl HandEvs {
    fn uniform(ev: Hands, factor: f64) -> Self {
        HandEvs { ev, weight: prior().iter().map(|p| p * factor).collect(), kind: 2 }
    }

    /// Weighted average over the classes (`ra.a()`).
    fn total(&self) -> WeightedEv {
        let (mut sum, mut weight) = (0.0, 0.0);
        for h in 0..N {
            if self.weight[h] > 0.0 {
                sum += self.weight[h] * self.ev[h];
                weight += self.weight[h];
            }
        }
        if weight == 0.0 {
            WeightedEv::NONE
        } else {
            WeightedEv { ev: sum / weight, weight }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct WeightedEv {
    ev: f64,
    weight: f64,
}

impl WeightedEv {
    const NONE: WeightedEv = WeightedEv { ev: f64::NAN, weight: 0.0 };
}

fn most_informative(evs: &[&HandEvs]) -> usize {
    let mut best = 0;
    for i in 1..evs.len() {
        if evs[i].kind > evs[best].kind {
            best = i;
        }
    }
    best
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndKind {
    /// Everyone else folded.
    Uncontested,
    /// Everyone else folded, one of them after putting chips in voluntarily;
    /// that player's range still matters through card removal.
    UncontestedPair,
    /// Everyone else folded, two of them after putting chips in.
    UncontestedTriple,
    Showdown2,
    Showdown3,
}

#[derive(Debug, Clone)]
pub struct Decision {
    pub actor: usize,
    /// Node indices of the children; the edge to each is that node's `edge`.
    pub children: Vec<usize>,
    /// `strategy[child][class]`: probability of taking that action.
    pub strategy: Vec<Hands>,
    /// Children whose strategy is fixed.
    locked: Vec<bool>,
    /// EVs of each child for the acting player, from the last bottom-up pass.
    child_evs: Vec<Option<HandEvs>>,
    /// Fictitious Play: running estimate of how many classes still want to change.
    fp_active: Option<f64>,
    /// CFR+: accumulated positive regrets.
    regrets: Option<Vec<Hands>>,
    /// Trust the read: this decision's read and free type (`rnr`), when its player is ruled.
    rnr: Option<Box<rnr::NodeRnr>>,
}

#[derive(Debug, Clone)]
pub struct End {
    pub kind: EndKind,
    /// Final stacks for each showdown outcome.
    pub states: Vec<EndState>,
    /// `equity[player][outcome]` for every player at the table.
    pub equity: Vec<Vec<f64>>,
    /// Probability of the hand ending here.
    total: f64,
    /// `reach[i][class]` for the i-th player of the node.
    reach: Vec<Hands>,
    /// Showdowns: `table[i][class * outcomes + outcome]`, the outcome weights
    /// of that class against the other players' current reach.
    table: Vec<Vec<f64>>,
    /// Showdowns: weight of each outcome over all hands.
    outcome_total: Vec<f64>,
    /// Set when three players put chips in but at most two are left: their
    /// ranges still interact through card removal.
    triple: Option<Triple>,
    /// The bunching effect ([`crate::bunching`]): set on two-way showdowns with folders when the solve
    /// models it.
    bunch: Option<Box<EndBunch>>,
}

/// A two-way showdown's bunching effect: who folded on the way, and the matchup table their fold
/// ranges give (from the strategies as they were at the last refresh, [`Solver::refresh_bunching`]).
#[derive(Debug, Clone)]
struct EndBunch {
    /// `(decision node, child)` of each fold on the path by a player not in the showdown.
    folders: Vec<(usize, usize)>,
    /// The folders' fold ranges the table was built from.
    folds: Vec<Hands>,
    /// [`bunch::TwoWay::table`]: `(a * N + b) * 3 + outcome`, from class `a`'s side.
    table: Arc<Vec<f64>>,
    /// [`bunch::TwoWay::norm`]: each class's weights are divided by it.
    norm: Arc<Vec<f64>>,
}

/// Reach and card-removal weights of three players who all put chips in,
/// whether or not they are still in the hand (`rt`).
#[derive(Debug, Clone)]
struct Triple {
    players: Vec<usize>,
    reach: Vec<Hands>,
    /// `weight[i][class]`: how often that class of player i meets the other
    /// two players' current ranges.
    weight: Vec<Hands>,
    /// Probability of the hand ending here.
    total: f64,
}

/// Probability of three classes being dealt together, as
/// `table[first][second * (second + 1) / 2 + third]` with `third <= second` (`ri`).
/// From the three-way table of mode `compat`.
pub(crate) fn three_way_frequency(compat: Compat) -> Result<&'static [Vec<f64>], String> {
    static T: [OnceLock<Vec<Vec<f64>>>; 2] = [OnceLock::new(), OnceLock::new()];
    let table = preflop3::table(compat)?;
    Ok(T[usize::from(compat.is_hrc())].get_or_init(|| {
        (0..N)
            .map(|a| {
                let mut row = Vec::with_capacity(N * (N + 1) / 2);
                for b in 0..N {
                    for c in 0..=b {
                        row.push(table.frequency(a, b, c));
                    }
                }
                row
            })
            .collect()
    }))
}

/// What a change in one player's reach does to the other two players'
/// weights and to the total (`rd.a(ru)` and the loop of `rt.a(int, double[])`).
pub(crate) fn triple_changes(
    delta: &[f64],
    reach_c: &[f64],
    reach_d: &[f64],
    weight_c: &mut [f64],
    weight_d: &mut [f64],
    total: &mut f64,
    frequency: &[Vec<f64>],
) {
    // For each `a` and each pair `x >= y`: `w = delta[a] * frequency(a, x, y)`, then
    //   weight_c[x] += w * reach_d[y]; weight_d[y] += w * reach_c[x]; total += w * reach_c[x] * reach_d[y];
    // and for `x != y` the same with `x` and `y` swapped. Each entry and the total get their
    // additions in that order; `weight_c[x]` and `weight_d[x]` are kept in registers while `x` is
    // the first of the pair (no other update of them comes in between), so the only chain of
    // dependent additions left is the total's.
    let (reach_c, reach_d) = (&reach_c[..N], &reach_d[..N]);
    let (weight_c, weight_d) = (&mut weight_c[..N], &mut weight_d[..N]);
    let mut sum = *total;
    for a in 0..N {
        let da = delta[a];
        if da == 0.0 {
            continue;
        }
        let row = &frequency[a][..N * (N + 1) / 2];
        let mut i = 0;
        for x in 0..N {
            let (rcx, rdx) = (reach_c[x], reach_d[x]);
            let (mut wcx, mut wdx) = (weight_c[x], weight_d[x]);
            for y in 0..x {
                let (rcy, rdy) = (reach_c[y], reach_d[y]);
                if rcx > 0.0 || rdy > 0.0 || rcy > 0.0 || rdx > 0.0 {
                    let w = da * row[i + y];
                    wcx += w * rdy;
                    weight_d[y] += w * rcx;
                    sum += w * rcx * rdy;
                    weight_c[y] += w * rdx;
                    wdx += w * rcy;
                    sum += w * rcy * rdx;
                }
            }
            i += x;
            if rcx > 0.0 || rdx > 0.0 {
                let w = da * row[i];
                wcx += w * rdx;
                wdx += w * rcx;
                sum += w * rcx * rdx;
            }
            i += 1;
            weight_c[x] = wcx;
            weight_d[x] = wdx;
        }
    }
    *total = sum;
}

/// [`triple_changes`] as it was written first (`rd.a(ru)`), for the tests.
#[cfg(test)]
fn triple_changes_reference(
    delta: &[f64],
    reach_c: &[f64],
    reach_d: &[f64],
    weight_c: &mut [f64],
    weight_d: &mut [f64],
    total: &mut f64,
    frequency: &[Vec<f64>],
) {
    for a in 0..N {
        if delta[a] == 0.0 {
            continue;
        }
        let row = &frequency[a];
        let mut i = 0;
        for x in 0..N {
            for y in 0..=x {
                if reach_c[x] > 0.0 || reach_d[y] > 0.0 || reach_c[y] > 0.0 || reach_d[x] > 0.0 {
                    let w = delta[a] * row[i];
                    weight_c[x] += w * reach_d[y];
                    weight_d[y] += w * reach_c[x];
                    *total += w * reach_c[x] * reach_d[y];
                    if x != y {
                        weight_c[y] += w * reach_d[x];
                        weight_d[x] += w * reach_c[y];
                        *total += w * reach_c[y] * reach_d[x];
                    }
                }
                i += 1;
            }
        }
    }
}

fn add_checked(values: &mut [f64], delta: &[f64]) -> Result<(), String> {
    for h in 0..N {
        values[h] += delta[h];
        let v = values[h];
        ensure!(!v.is_nan() && v >= -EPS && v <= 1.0 + EPS, "hand weight out of range: {v}");
    }
    Ok(())
}

impl Triple {
    fn new(players: Vec<usize>) -> Self {
        Triple { players, reach: vec![vec![0.0; N]; 3], weight: vec![vec![0.0; N]; 3], total: 0.0 }
    }

    /// `rt.a(int, double[])`: immediate update, used at setup.
    fn update(&mut self, local: usize, delta: &[f64], compat: Compat) -> Result<(), String> {
        let (c, d, _) = OTHERS[local];
        add_checked(&mut self.reach[local], delta)?;
        let mut weight_c = std::mem::take(&mut self.weight[c]);
        let mut weight_d = std::mem::take(&mut self.weight[d]);
        triple_changes(delta, &self.reach[c], &self.reach[d], &mut weight_c, &mut weight_d, &mut self.total, three_way_frequency(compat)?);
        self.weight[c] = weight_c;
        self.weight[d] = weight_d;
        Ok(())
    }

    /// Per-class weights of `player`, or the same factor for all if they are not one of the three.
    fn weights(&self, player: usize) -> Hands {
        match self.players.iter().position(|&p| p == player) {
            Some(local) => self.weight[local].clone(),
            None => {
                let factor = if self.total > EPS { self.total } else { 0.0 };
                prior().iter().map(|p| p * factor).collect()
            }
        }
    }
}

#[derive(Debug, Clone)]
pub enum NodeKind {
    Decision(Decision),
    End(End),
}

#[derive(Debug, Clone)]
pub struct Node {
    /// The parent node and this node's position among its children.
    pub parent: Option<(usize, usize)>,
    /// Actions leading here from the parent (more than one if a player was forced all-in).
    pub edge: Vec<Action>,
    /// All actions from the start of the hand.
    pub path: Vec<Action>,
    /// Decision and uncontested nodes: players who checked, called or raised.
    /// Showdowns: the players in the showdown.
    pub players: Vec<usize>,
    pub kind: NodeKind,
}

impl Node {
    fn local(&self, player: usize) -> Option<usize> {
        self.players.iter().position(|&p| p == player)
    }

    pub fn path_string(&self) -> String {
        format_path(&self.path)
    }

    pub fn decision(&self) -> Option<&Decision> {
        match &self.kind {
            NodeKind::Decision(d) => Some(d),
            NodeKind::End(_) => None,
        }
    }

    pub fn end(&self) -> Option<&End> {
        match &self.kind {
            NodeKind::End(e) => Some(e),
            NodeKind::Decision(_) => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tree shape (`mF` with HRC's default sizing: raise all-in or fold)
// ---------------------------------------------------------------------------

/// Advances a position to the next real decision (`mF.a(lB)`): a player
/// with no chips left calls for nothing, and when a street's betting is over
/// the next street starts if the rules have betting there.
pub(crate) fn settle<'a>(mut pos: Position<'a>, postflop: &PostflopRules) -> Position<'a> {
    loop {
        match pos.actor {
            None if pos.state.street < 3 && postflop.has_next_street(&pos) => pos = pos.next_street(),
            Some(a) if pos.state.is_all_in(a) => pos = pos.call(),
            _ => return pos,
        }
    }
}

/// The positions reachable from `pos` (`mF.a()`).
///
/// With [`TreeRules::PushFold`] a raise is always the largest useful one and
/// a call is only offered when it ends the player's action: it is all-in,
/// or nobody can raise any more. Other rules add raise sizes and "flat"
/// calls. Once `max_active` players are in the pot, everyone else must fold.
///
/// A player who may check and raise is also offered what `check` says for
/// the street. `fold_when_checking` is false below a [`CheckNode::FoldTree`]
/// fold, where HRC stops offering it (and simplifies the postflop bet
/// sizes); the flag is returned for each child.
pub(crate) fn children<'a>(
    pos: &Position<'a>,
    max_active: usize,
    fold_when_checking: bool,
    rules: &TreeRules,
    postflop: &PostflopRules,
    check: &CheckRules,
) -> Vec<(Position<'a>, bool)> {
    let Some(a) = pos.actor else {
        return Vec::new();
    };
    let st = &pos.state;
    let n = st.players();
    let preflop = st.street == 0;
    let committed_players = (0..n).filter(|&i| st.is_all_in(i) || st.has_acted(i)).count();
    if !st.has_acted(a) && committed_players >= max_active {
        return vec![(settle(pos.fold(), postflop), fold_when_checking)];
    }
    let mut raises: Vec<i64> = if !pos.can_raise() {
        Vec::new()
    } else if preflop {
        rules.raise_sizes(pos)
    } else if fold_when_checking {
        postflop.raise_sizes(pos)
    } else {
        PostflopRules::simplified(pos, postflop.raise_sizes(pos))
    };
    for size in &mut raises {
        *size = pos.clamp_raise(*size);
    }
    raises.sort_unstable();
    raises.dedup();
    // A live game's bet caps (port only; none unless asked for).
    if !pos.setup.caps.is_off() {
        raises = pos.setup.caps.apply(pos, raises);
    }
    let mut out = Vec::new();
    if pos.can_check() {
        if !raises.is_empty() && fold_when_checking {
            match check.0[st.street as usize] {
                CheckNode::Plain => {}
                CheckNode::CheckDown => out.push((check_down(pos.fold()), true)),
                CheckNode::FoldTree => out.push((settle(pos.fold(), postflop), false)),
                CheckNode::Fold => out.push((settle(pos.fold(), postflop), true)),
            }
        }
        out.push((settle(pos.check(), postflop), fold_when_checking));
    } else {
        out.push((settle(pos.fold(), postflop), fold_when_checking));
        let total = st.stacks[a] + st.bets[a];
        let flat = st.max_bet() < total.min(st.max_opponent_total(a)) && !raises.is_empty();
        let allowed = !flat || {
            // A flat needs room for another player in the pot, and the rules' consent.
            let in_pot = (0..n).filter(|&i| st.is_all_in(i) || st.has_acted(i) || st.bets[i] == st.max_bet()).count();
            (st.has_acted(a) || st.raises > 1 || in_pot < max_active) && if preflop { rules.can_flat(pos) } else { postflop.can_flat(pos) }
        };
        if allowed {
            out.push((settle(pos.call(), postflop), fold_when_checking));
        }
    }
    for to in raises {
        out.push((settle(pos.raise_to(to), postflop), fold_when_checking));
    }
    out
}

/// Plays the hand out with no more betting: whoever is to act checks, or
/// folds if a bet is open, down to the river.
fn check_down(mut pos: Position) -> Position {
    loop {
        while pos.actor.is_some() {
            pos = if pos.can_check() { pos.check() } else { pos.fold() };
        }
        if pos.state.street >= 3 {
            return pos;
        }
        pos = pos.next_street();
    }
}

// ---------------------------------------------------------------------------
// Algorithms
// ---------------------------------------------------------------------------

/// `java.util.Random`, so CFR+ runs can be compared with HRC's.
#[derive(Debug, Clone)]
struct JavaRandom(u64);

impl JavaRandom {
    const MASK: u64 = (1 << 48) - 1;

    fn new(seed: u64) -> Self {
        JavaRandom((seed ^ 0x5DEECE66D) & Self::MASK)
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & Self::MASK;
        (self.0 >> (48 - bits)) as i32
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
}

/// `Double.compare`: orders -0.0 below 0.0 and NaN above everything.
fn java_compare(a: f64, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a < b {
        Less
    } else if a > b {
        Greater
    } else {
        let bits = |x: f64| if x.is_nan() { 0x7ff8_0000_0000_0000u64 as i64 } else { x.to_bits() as i64 };
        bits(a).cmp(&bits(b))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgorithmKind {
    /// HRC's default for push/fold trees.
    FictitiousPlay,
    /// CFR+; `seed` drives the random partial updates of the first 25 iterations.
    CfrPlus { seed: u64 },
}

#[derive(Debug, Clone)]
enum Algorithm {
    FictitiousPlay {
        iteration: u32,
        /// Grows slowly; its inverse is the step size after the warm-up.
        divisor: f64,
        step: f64,
    },
    CfrPlus {
        iteration: u32,
        decay: f64,
        random: JavaRandom,
    },
}

impl Algorithm {
    fn new(kind: AlgorithmKind) -> Self {
        match kind {
            AlgorithmKind::FictitiousPlay => Algorithm::FictitiousPlay { iteration: 0, divisor: 3.0, step: 1.0 },
            AlgorithmKind::CfrPlus { seed } => {
                Algorithm::CfrPlus { iteration: 0, decay: 1e-5, random: JavaRandom::new(seed) }
            }
        }
    }

    /// Starts the step-size schedule over, keeping what the nodes have learned (`qX.a()`).
    fn restart(&mut self) {
        match self {
            Algorithm::FictitiousPlay { iteration, divisor, step } => {
                *iteration = 0;
                *divisor = 3.0;
                *step = 1.0;
            }
            Algorithm::CfrPlus { iteration, decay, .. } => {
                *iteration = 0;
                *decay = 1e-5;
            }
        }
    }

    /// Fictitious Play: steps of `1 / divisor` again (at most), without the full steps of the
    /// first iterations: a warm start keeps its strategy and can still move.
    fn reheat(&mut self, divisor: f64) {
        if let Algorithm::FictitiousPlay { iteration, divisor: d, step } = self {
            *iteration = (*iteration).max(21);
            *d = d.min(divisor);
            *step = 1.0 / *d;
        }
    }

    /// Called once per iteration, after the tree was updated.
    fn advance(&mut self) {
        match self {
            Algorithm::FictitiousPlay { iteration, divisor, step } => {
                let previous = *iteration;
                *iteration += 1;
                if previous > 20 {
                    *step = 1.0 / *divisor;
                    *divisor += 0.05 * crate::jmath::ln((*iteration + 10) as f64);
                } else {
                    *step = 1.0;
                }
            }
            Algorithm::CfrPlus { iteration, decay, .. } => {
                *iteration += 1;
                *decay = if *iteration < 25 { 1e-5 } else { 1.0 };
            }
        }
    }

    /// Change to apply to the node's strategy, `[child][class]`.
    fn adjust(&mut self, node: &mut Decision) -> Result<Vec<Hands>, String> {
        let adjustment = match self {
            Algorithm::FictitiousPlay { step, .. } => fictitious_play(node, *step),
            Algorithm::CfrPlus { iteration, decay, random } => cfr_plus(node, *iteration, *decay, random)?,
        };
        validate(node, &adjustment)?;
        Ok(adjustment)
    }
}

/// Moves each class towards its best action, but only for the classes that
/// gain most from changing (`rx`).
fn fictitious_play(node: &mut Decision, step: f64) -> Vec<Hands> {
    const UPDATE_SHARE: f64 = 0.4;
    const ACTIVE_BLEND: f64 = 0.02;
    const INITIAL_ACTIVE: f64 = 10.0;
    const SNAP: f64 = 5.0;

    let n = node.children.len();
    let evs: Vec<&Hands> = node.child_evs.iter().map(|e| &e.as_ref().expect("EVs not computed").ev).collect();
    let s = &node.strategy;
    let mut adj = vec![vec![0.0; N]; n];
    let mut gain = vec![0.0; N];
    for h in 0..N {
        let mut best = usize::MAX;
        for i in 0..n {
            if !node.locked[i] && (best == usize::MAX || evs[i][h] > evs[best][h]) {
                best = i;
            }
        }
        let mut moved = 0.0;
        for i in 0..n {
            if node.locked[i] {
                continue;
            }
            moved += step * s[i][h];
            adj[i][h] = -step * s[i][h];
            if s[i][h] != 0.0 {
                gain[h] += evs[best][h] - evs[i][h];
            }
            // What little would be left on a worse action is moved as well.
            if best != i && s[i][h] * (1.0 - step) < step / SNAP {
                moved += s[i][h] * (1.0 - step);
                adj[i][h] = -s[i][h];
            }
        }
        adj[best][h] += moved;
    }

    let rank = sklansky_rank();
    let mut order: Vec<usize> = (0..N).collect();
    order.sort_by(|&a, &b| java_compare(gain[b], gain[a]).then(rank[a].cmp(&rank[b])));
    let active = node.fp_active.unwrap_or(INITIAL_ACTIVE);
    let updates = ((active * UPDATE_SHARE + 0.5).floor() as usize).max(2);
    let wanting = gain.iter().filter(|&&g| g > 0.0).count();
    node.fp_active = Some(active * (1.0 - ACTIVE_BLEND) + ACTIVE_BLEND * wanting as f64);

    let keep: HashSet<usize> = order[..updates.min(N)].iter().copied().collect();
    for h in (0..N).filter(|h| !keep.contains(h)) {
        for row in adj.iter_mut() {
            row[h] = 0.0;
        }
    }
    adj
}

/// Regret matching on accumulated positive regrets (`rw`).
fn cfr_plus(node: &mut Decision, iteration: u32, decay: f64, random: &mut JavaRandom) -> Result<Vec<Hands>, String> {
    const FULL_UPDATES_FROM: u32 = 25;

    let n = node.children.len();
    let child_evs: Vec<&HandEvs> = node.child_evs.iter().map(|e| e.as_ref().expect("EVs not computed")).collect();
    let weight = &child_evs[most_informative(&child_evs)].weight;
    let s = &node.strategy;
    let regrets = node.regrets.get_or_insert_with(|| vec![vec![0.0; N]; n]);

    let mut locked_share = vec![0.0; N];
    for i in (0..n).filter(|&i| node.locked[i]) {
        for h in 0..N {
            locked_share[h] += s[i][h];
        }
    }
    // EV of the current strategy over the actions whose EV is known.
    let mut current = vec![0.0; N];
    let mut unknown = vec![0.0; N];
    for i in (0..n).filter(|&i| !node.locked[i]) {
        for h in 0..N {
            if !child_evs[i].ev[h].is_nan() {
                current[h] += child_evs[i].ev[h] * s[i][h] / (1.0 - locked_share[h]);
            } else {
                unknown[h] += s[i][h] / (1.0 - locked_share[h]);
            }
        }
    }
    for h in 0..N {
        if unknown[h] < 1.0 {
            current[h] /= 1.0 - unknown[h];
        } else {
            current[h] = f64::NAN;
        }
    }

    let mut regret_sum = vec![0.0; N];
    for h in 0..N {
        for i in (0..n).filter(|&i| !node.locked[i]) {
            let ev = child_evs[i].ev[h];
            if weight[h] > 1e-12 && !ev.is_nan() && !current[h].is_nan() {
                regrets[i][h] += weight[h] * (ev - current[h]);
                ensure!(!regrets[i][h].is_nan(), "regret is NaN");
            }
            if regrets[i][h] < 0.0 {
                regrets[i][h] = 0.0;
            } else {
                regrets[i][h] *= decay;
            }
            regret_sum[h] += regrets[i][h];
        }
    }

    let unlocked = node.locked.iter().filter(|&&l| !l).count();
    let mut adj = vec![vec![0.0; N]; n];
    for h in 0..N {
        // Early iterations update a random subset of the classes.
        if iteration >= FULL_UPDATES_FROM || random.next_int(1 + 60 / (iteration as i32 + 5)) == 0 {
            for i in (0..n).filter(|&i| !node.locked[i]) {
                let target = if regret_sum[h] > 0.0 {
                    regrets[i][h] / regret_sum[h]
                } else if !node.locked[0] {
                    if i == 0 { 1.0 } else { 0.0 }
                } else {
                    1.0 / unlocked as f64
                };
                adj[i][h] = (1.0 - locked_share[h]) * target - s[i][h];
            }
        }
    }
    Ok(adj)
}

/// HRC's sanity checks on an adjustment (`rv`).
fn validate(node: &Decision, adj: &[Hands]) -> Result<(), String> {
    let mut sum = vec![0.0; N];
    for i in 0..adj.len() {
        for h in 0..N {
            sum[h] += adj[i][h];
            let v = node.strategy[i][h] + adj[i][h];
            ensure!((-1e-13..=1.0000000000001).contains(&v), "strategy adjustment out of range: {v}");
            ensure!(!node.locked[i] || adj[i][h] == 0.0, "adjustment to a locked action");
        }
    }
    for (h, total) in sum.iter().enumerate() {
        ensure!(total.abs() <= 1e-13, "adjustments for class {h} do not sum to zero: {total}");
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Three-way end node updates
// ---------------------------------------------------------------------------

/// For the i-th player of a three-way showdown: the other two players and
/// the seat order that puts player i first (`rj`).
const OTHERS: [(usize, usize, Order); 3] = [(1, 2, Order::P123), (0, 2, Order::P213), (0, 1, Order::P312)];

/// A deferred update of one player's table in a three-way showdown (`ro`).
///
/// `out[x][outcome]` = sum over the changing player's classes `a` and
/// another player's classes `b` of `delta[a] * other[b] * results(a, x, b)`.
#[derive(Clone)]
struct TableTask {
    node: usize,
    local: usize,
    /// True: `x` is the first of the two other players and the node totals
    /// are updated too. False: `x` is the second.
    first: bool,
    delta: Arc<Hands>,
    other: Hands,
    /// Reach of the player whose table is updated (only when `first`).
    target_reach: Option<Hands>,
    out: Vec<[f64; 13]>,
}

/// A deferred update of a [`Triple`] (`ru`).
#[derive(Clone)]
struct TripleTask {
    node: usize,
    local: usize,
    delta: Hands,
    reach_c: Hands,
    reach_d: Hands,
    weight_c: Hands,
    weight_d: Hands,
    total: f64,
}

#[derive(Clone)]
enum Task {
    Table(TableTask),
    Triple(TripleTask),
}

/// Rows `x0..x0 + out.len()` of a [`TableTask`]: `out[x][outcome]` = sum over the changing
/// player's classes `a` (outer) and the other player's classes `b` (inner) of
/// `delta[a] * other[b] * results(a, x, b)[outcome]`: the additions of
/// `preflop3::Table::add_results` in the same order, with the 13 sums kept in registers and the
/// renumbering of each triple's outcomes a constant of the code (one copy per renumbering).
pub(crate) fn table_rows(delta: &[f64], other: &[f64], x0: usize, out: &mut [[f64; 13]], table: &preflop3::Table) {
    let changed: Vec<(usize, f64)> = (0..N).filter(|&h| delta[h] != 0.0).map(|h| (h, delta[h])).collect();
    let present: Vec<(usize, f64)> = (0..N).filter(|&h| other[h] != 0.0).map(|h| (h, other[h])).collect();
    #[inline(always)]
    fn add<const P: usize>(acc: &mut [f64; 13], row: &[f64; 13], w: f64) {
        let map = &preflop3::PERMS[P];
        for i in 0..13 {
            acc[i] += w * row[map[i]];
        }
    }
    for (dx, out) in out.iter_mut().enumerate() {
        let x = x0 + dx;
        let mut acc = [0.0f64; 13];
        for &(a, da) in &changed {
            for &(b, ob) in &present {
                let w = da * ob;
                if w != 0.0 {
                    let (row, perm) = table.row_id(a, x, b);
                    match perm {
                        0 => add::<0>(&mut acc, row, w),
                        1 => add::<1>(&mut acc, row, w),
                        2 => add::<2>(&mut acc, row, w),
                        3 => add::<3>(&mut acc, row, w),
                        4 => add::<4>(&mut acc, row, w),
                        _ => add::<5>(&mut acc, row, w),
                    }
                }
            }
        }
        *out = acc;
    }
}

impl TripleTask {
    fn compute(&mut self, compat: Compat) {
        let frequency = three_way_frequency(compat).expect("three-way table was loaded when the task was created");
        self.weight_c = vec![0.0; N];
        self.weight_d = vec![0.0; N];
        self.total = 0.0;
        triple_changes(&self.delta, &self.reach_c, &self.reach_d, &mut self.weight_c, &mut self.weight_d, &mut self.total, frequency);
    }
}

/// Rows of a table task given out per piece of work: the whole task. Pieces of 13 rows (so that
/// the threads would finish together) were measured on the 6-max nash benchmark and were not
/// faster (results/pre_perf_2026-12-15/README.md).
const TABLE_ROWS: usize = N;

/// Computes the tasks on [`crate::resources::threads`] threads. Each task is independent (and so
/// is each row of a table task); every number is computed by the same code from the same inputs,
/// so the result does not depend on the number of threads.
fn run_tasks(tasks: &mut [Task], table: &preflop3::Table, compat: Compat) {
    enum Work<'a> {
        Rows { delta: &'a [f64], other: &'a [f64], x0: usize, out: &'a mut [[f64; 13]] },
        Triple(&'a mut TripleTask),
    }
    impl Work<'_> {
        fn run(&mut self, table: &preflop3::Table, compat: Compat) {
            match self {
                Work::Rows { delta, other, x0, out } => table_rows(delta, other, *x0, out, table),
                Work::Triple(t) => t.compute(compat),
            }
        }
    }
    // The triple tasks (one long sequential sum each) first, then the rows.
    let mut work: Vec<Work> = Vec::new();
    let mut rows: Vec<Work> = Vec::new();
    for task in tasks.iter_mut() {
        match task {
            Task::Table(t) => {
                t.out = vec![[0.0; 13]; N];
                let TableTask { delta, other, out, .. } = t;
                for (c, chunk) in out.chunks_mut(TABLE_ROWS).enumerate() {
                    rows.push(Work::Rows { delta, other, x0: c * TABLE_ROWS, out: chunk });
                }
            }
            Task::Triple(t) => work.push(Work::Triple(t)),
        }
    }
    work.append(&mut rows);
    let threads = crate::resources::threads_for(crate::tuning::Workload::Nash).min(work.len());
    if threads <= 1 {
        work.iter_mut().for_each(|w| w.run(table, compat));
        return;
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Work>> = work.into_iter().map(Mutex::new).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                crate::resources::as_worker(|| loop {
                    let Some(slot) = slots.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    slot.lock().unwrap().run(table, compat);
                })
            });
        }
    });
}

impl End {
    fn outcomes(&self) -> usize {
        self.states.len()
    }

    fn check_totals(&self) -> Result<(), String> {
        ensure!((-EPS..=1.0 + EPS).contains(&self.total), "end node frequency out of range: {}", self.total);
        let sum: f64 = self.outcome_total.iter().sum();
        ensure!((sum - self.total).abs() <= EPS, "end node frequency {} does not match outcomes {sum}", self.total);
        Ok(())
    }

    fn add_reach(&mut self, local: usize, delta: &[f64]) -> Result<(), String> {
        add_checked(&mut self.reach[local], delta)
    }

    /// `rs.a(int, double[])`: like [`Self::update_uncontested`], but the two
    /// players' ranges interact through card removal.
    fn update_uncontested_pair(&mut self, local: usize, delta: &[f64], compat: Compat) {
        let other = 1 - local;
        let results = two_way(compat);
        for h in 0..N {
            if delta[h] == 0.0 {
                continue;
            }
            self.reach[local][h] += delta[h];
            for o in 0..N {
                let r = &results[(h * N + o) * 3..(h * N + o) * 3 + 3];
                let change = delta[h] * (r[0] + r[1] + r[2]);
                self.table[other][o] += change;
                self.total += change * self.reach[other][o];
            }
        }
    }

    /// `rr.a(int, double[])`.
    fn update_uncontested(&mut self, local: usize, delta: &[f64]) {
        let prior = prior();
        for h in 0..N {
            let change = prior[h] * delta[h];
            self.reach[local][h] += delta[h];
            self.total += change;
        }
    }

    /// `rm.a(int, double[])`.
    fn update_two_way(&mut self, local: usize, delta: &[f64], compat: Compat) -> Result<(), String> {
        let other = 1 - local;
        // The bunching effect: the folders' table; each class's own weights are divided by its
        // `norm` (the totals keep the joint weights).
        let bunched = self.bunch.as_ref().map(|b| (b.table.clone(), b.norm.clone()));
        let results: &[f64] = match &bunched {
            Some((table, _)) => table,
            None => two_way(compat),
        };
        let mut against = vec![[0.0f64; 3]; N];
        for h in 0..N {
            if delta[h] != 0.0 {
                let row = &results[h * N * 3..(h + 1) * N * 3];
                for o in 0..N {
                    for k in 0..3 {
                        against[o][k] += delta[h] * row[o * 3 + k];
                    }
                }
            }
        }
        // Results are stored from the changing player's side; swap win and
        // loss when that player is the second of the node.
        let map: [usize; 3] = if local < other { [0, 1, 2] } else { [0, 2, 1] };
        for o in 0..N {
            self.reach[local][o] += delta[o];
            let reach = self.reach[other][o];
            let norm = bunched.as_ref().map(|(_, n)| n[o]);
            for k in 0..3 {
                let v = against[o][map[k]];
                match norm {
                    Some(n) => self.table[other][o * 3 + k] += v / n,
                    None => self.table[other][o * 3 + k] += v,
                }
                let change = reach * v;
                self.outcome_total[k] += change;
                self.total += change;
            }
        }
        self.check_totals()
    }

    /// Recomputes a two-way showdown's tables and totals from its players' reach (after its
    /// bunching table changed).
    fn rebuild_two_way(&mut self, compat: Compat) -> Result<(), String> {
        debug_assert_eq!(self.kind, EndKind::Showdown2);
        let reach0 = std::mem::replace(&mut self.reach[0], vec![0.0; N]);
        let reach1 = std::mem::replace(&mut self.reach[1], vec![0.0; N]);
        for t in self.table.iter_mut() {
            t.iter_mut().for_each(|v| *v = 0.0);
        }
        self.outcome_total.iter_mut().for_each(|v| *v = 0.0);
        self.total = 0.0;
        // Player 1 first (player 0's reach is still zero: no totals), then player 0 against it.
        self.update_two_way(1, &reach1, compat)?;
        self.update_two_way(0, &reach0, compat)
    }

    /// `rn.a(int, double[])`: immediate three-way update, used at setup.
    fn update_three_way(&mut self, local: usize, delta: &[f64], table: &preflop3::Table) -> Result<(), String> {
        let (c, d, order) = OTHERS[local];
        let mut for_c = vec![[0.0f64; 13]; N];
        let mut for_d = vec![[0.0f64; 13]; N];
        for a in 0..N {
            if delta[a] == 0.0 {
                continue;
            }
            for hc in 0..N {
                for hd in 0..N {
                    if self.reach[c][hc] > 0.0 || self.reach[d][hd] > 0.0 {
                        table.add_results(a, hc, hd, &mut for_c[hc], self.reach[d][hd] * delta[a]);
                        table.add_results(a, hc, hd, &mut for_d[hd], self.reach[c][hc] * delta[a]);
                    }
                }
            }
        }
        self.add_reach(local, delta)?;
        let map = order.map();
        for h in 0..N {
            let reach = self.reach[c][h];
            for k in 0..13 {
                let v = for_c[h][map[k]];
                self.table[c][h * 13 + k] += v;
                let change = reach * v;
                self.outcome_total[k] += change;
                self.total += change;
            }
            for k in 0..13 {
                self.table[d][h * 13 + k] += for_d[h][map[k]];
            }
        }
        self.check_totals()
    }

    /// `rn.a(rj, int, double[], double[][])`: applies a finished [`Task`].
    fn apply_task(&mut self, task: &TableTask) -> Result<(), String> {
        let (c, d, order) = OTHERS[task.local];
        let map = order.map();
        if task.first {
            let reach = task.target_reach.as_ref().expect("task without target reach");
            for h in 0..N {
                for k in 0..13 {
                    let v = task.out[h][map[k]];
                    self.table[c][h * 13 + k] += v;
                    let change = reach[h] * v;
                    self.outcome_total[k] += change;
                    self.total += change;
                }
            }
            self.check_totals()?;
        } else {
            // The task had the two other players swapped.
            let swapped = Order::P132.map();
            for h in 0..N {
                for k in 0..13 {
                    self.table[d][h * 13 + k] += task.out[h][swapped[map[k]]];
                }
            }
        }
        Ok(())
    }

    /// EV of `player` over all hands, and the probability of ending here.
    fn ev(&self, player: usize) -> WeightedEv {
        let weight = self.triple.as_ref().map_or(self.total, |t| t.total);
        match self.kind {
            EndKind::Uncontested | EndKind::UncontestedPair | EndKind::UncontestedTriple => {
                WeightedEv { ev: self.equity[player][0], weight }
            }
            EndKind::Showdown2 | EndKind::Showdown3 => {
                let mut sum = 0.0;
                for k in 0..self.outcomes() {
                    sum += self.outcome_total[k] * self.equity[player][k];
                }
                WeightedEv { ev: sum / self.total, weight }
            }
        }
    }

    /// EVs of `player` per class (`rp.a(int,int)` / `rl.a(int,int)` / `rq.a(int,int)`
    /// with both arguments equal). `local` is the player's index in the node.
    fn hand_evs(&self, player: usize, local: Option<usize>) -> HandEvs {
        let constant = |weight: Hands| {
            let ev = weight.iter().map(|&w| if w < EPS { f64::NAN } else { self.equity[player][0] }).collect();
            HandEvs { ev, weight, kind: 3 }
        };
        match (self.kind, local) {
            (EndKind::UncontestedTriple, _) => {
                let triple = self.triple.as_ref().expect("triple node without triple");
                if triple.players.contains(&player) {
                    constant(triple.weights(player))
                } else {
                    let reached = triple.total > EPS;
                    let ev = if reached { self.equity[player][0] } else { f64::NAN };
                    HandEvs::uniform(vec![ev; N], if reached { triple.total } else { 0.0 })
                }
            }
            (EndKind::Uncontested, Some(_)) => constant(prior().to_vec()),
            (EndKind::UncontestedPair, Some(local)) => constant(self.table[local].clone()),
            (_, local) => {
                let mut evs = match local {
                    // Not in the node: every class has the node's average EV.
                    None => {
                        let reached = self.total > EPS;
                        let ev = if reached { self.ev(player).ev } else { f64::NAN };
                        HandEvs::uniform(vec![ev; N], if reached { self.total } else { 0.0 })
                    }
                    Some(local) => {
                        let k = self.outcomes();
                        let equity = &self.equity[player];
                        let mut ev = vec![0.0; N];
                        let mut weight = vec![0.0; N];
                        for h in 0..N {
                            let row = &self.table[local][h * k..(h + 1) * k];
                            for o in 0..k {
                                ev[h] += row[o] * equity[o];
                                weight[h] += row[o];
                            }
                            if weight[h] > EPS {
                                ev[h] /= weight[h];
                            } else {
                                ev[h] = f64::NAN;
                                weight[h] = 0.0;
                            }
                        }
                        HandEvs { ev, weight, kind: 3 }
                    }
                };
                // A showdown after a third player folded: EVs from the
                // showdown, weights from all three ranges (`rq`).
                if let Some(triple) = &self.triple {
                    evs.weight = triple.weights(player);
                    evs.kind = 3;
                }
                evs
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Solver
// ---------------------------------------------------------------------------

/// `Clone` copies the hand as it is: the copy and the original go on independently and, given
/// the same calls, alike.
#[derive(Clone)]
pub struct Solver {
    pub setup: HandSetup,
    pub valuation: Valuation,
    /// The tree in pre-order; node 0 is the root.
    pub nodes: Vec<Node>,
    algorithm: Algorithm,
    tasks: Vec<Task>,
    pub iterations: usize,
    /// Trust the read (`rnr`): the ruled seats and the trust level, when it is on.
    rnr: Option<rnr::Rnr>,
    /// Free text a front end keeps with the hand (theta-api: the player models of the solve, as JSON).
    pub note: Option<String>,
    /// The three-way updates on the GPU (`nash_gpu`, class `preflop.nash`), when the device decision chose it.
    gpu: Option<GpuFlush>,
    /// The device decision of the solve as a front end reports it (theta-api: the answer's `run` block), set with it.
    pub run_device: Option<theta_runtime::device::RunDevice>,
    /// The bunching effect ([`crate::bunching`]); [`Solver::set_bunching`].
    bunching: Bunching,
    /// The algorithm and the tree as the solve was built: the device class's `alg=` and `tree=`
    /// ([`Solver::gpu_class`]).
    algorithm_kind: AlgorithmKind,
    tree_kind: crate::nash_gpu::TreeKind,
}

/// The device state of a solve whose three-way updates run on the GPU ([`Solver::use_gpu`]).
#[derive(Clone, Debug, Default)]
pub struct GpuFlush {
    /// `gpu_only`: a GPU failure is an error instead of the CPU for the rest of the solve.
    pub strict: bool,
    /// Still on the GPU (false after a failure under auto / gpu: the rest runs on the CPU).
    pub on: bool,
    /// The first GPU failure, and the flushes done on the GPU before it.
    pub failure: Option<String>,
    pub batches: u64,
    /// Tasks sent to the GPU, and their (changed x present) class pairs: how dense the work was.
    pub tasks: u64,
    pub pairs: u64,
    /// Flushes with less work than `min_work` class pairs ([`crate::nash_gpu::GPU_MIN_WORK`]) run on the CPU: how many
    /// did, and the threshold.
    pub cpu_flushes: u64,
    pub min_work: u64,
}

/// How far the children of a node may outweigh it, for one hand class, before [`combine_for_other_player`]
/// reports broken bookkeeping.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outweigh {
    /// HRC's check: not at all (1e-9 absolute; negative weights fail too).
    Strict,
    /// With the bunching effect: a node's children are conditioned on different folders, so their weights need
    /// not add up exactly; allow an excess up to this fraction of the node's weight. Negative weights still fail.
    Loose(f64),
    /// No check (best responses, as HRC).
    Off,
}

/// The loose bound with the bunching effect on. The per-class normalisation keeps each class's total weight;
/// what moves between siblings is how the folders' conditioning shifts weight between the opponents' classes.
/// Half the node's weight is well beyond that and still catches real bookkeeping bugs (a child counted
/// twice, a sign flip).
const BUNCHING_OUTWEIGH: f64 = 0.5;

/// How far a folder's fold frequency (any class) may move before the bunching tables of its showdowns are
/// rebuilt ([`Solver::refresh_bunching`]). The effect is a few per cent of equity, so a range 0.2 % off moves
/// it by a few parts in 100,000; rebuilding only then skips most late iterations.
const BUNCHING_REFRESH: f64 = 0.002;

/// A bunched end's folders: (decision node, child index of the fold) on the way to it.
type Folders = Vec<(usize, usize)>;
/// A bunching table and its per-class normalisation, shared by the ends with the same folders.
type SharedTable = (Arc<Vec<f64>>, Arc<Vec<f64>>);

impl Outweigh {
    fn of(bunching: Bunching) -> Self {
        match bunching {
            Bunching::None => Outweigh::Strict,
            Bunching::Folded => Outweigh::Loose(BUNCHING_OUTWEIGH),
        }
    }
}

/// The first child holds everything not going to the other children
/// (`qY.b(int,int,boolean)` and the same code in `qY.a(boolean[])`).
fn combine_for_other_player(children: &[&HandEvs], check: Outweigh, path: &str) -> Result<HandEvs, String> {
    let first = children[0];
    let mut ev = vec![0.0; N];
    let mut weight = vec![0.0; N];
    for child in &children[1..] {
        for h in 0..N {
            if child.weight[h] > EPS {
                ev[h] += child.ev[h] * child.weight[h];
                weight[h] += child.weight[h];
            }
        }
    }
    for h in 0..N {
        let excess = weight[h] - first.weight[h];
        if excess > 0.0 {
            let negative = weight[h] < -EPS || first.weight[h] < -EPS;
            let broken = match check {
                Outweigh::Strict => excess > 1e-9 || negative,
                Outweigh::Loose(fraction) => excess > 1e-9 + fraction * first.weight[h].abs() || negative,
                Outweigh::Off => false,
            };
            ensure!(!broken, "{path}: children outweigh the node: {} > {}", weight[h], first.weight[h]);
        } else {
            ev[h] += first.ev[h] * (first.weight[h] - weight[h]);
            weight[h] = first.weight[h];
        }
    }
    for h in 0..N {
        if weight[h] > EPS {
            ev[h] /= weight[h];
        } else {
            ev[h] = f64::NAN;
            weight[h] = 0.0;
        }
    }
    Ok(HandEvs { ev, weight, kind: first.kind })
}

/// `qY.a(qW[])`.
fn combine_totals(children: &[WeightedEv]) -> Result<WeightedEv, String> {
    let first = children[0];
    let (mut sum, mut weight) = (0.0, 0.0);
    for child in &children[1..] {
        if child.weight > EPS && !child.ev.is_nan() {
            sum += child.ev * child.weight;
            weight += child.weight;
        }
    }
    let excess = weight - first.weight;
    if excess > 0.0 {
        ensure!(
            !(excess > 1e-5 || weight < -EPS || first.weight < -EPS),
            "children outweigh the node: {weight} > {}",
            first.weight
        );
    } else {
        sum += first.ev * (first.weight - weight);
        weight = first.weight;
    }
    Ok(if weight > EPS { WeightedEv { ev: sum / weight, weight } } else { WeightedEv::NONE })
}

impl EquityModel {
    /// Whether knocking a player out pays a bounty.
    pub fn has_bounty(&self) -> bool {
        match self {
            EquityModel::ChipEv { .. } | EquityModel::Milestone { .. } | EquityModel::Continuation { .. } => false,
            EquityModel::Icm { bounty, .. } | EquityModel::MttIcm { bounty, .. } | EquityModel::Fgs { bounty, .. } => {
                bounty.is_some()
            }
        }
    }
}

impl Solver {
    /// Builds the push/fold tree. `max_active` is the number of players that
    /// may be in a pot; HRC uses 3, the most its end nodes support.
    pub fn new(setup: HandSetup, model: EquityModel, max_active: usize, algorithm: AlgorithmKind) -> Result<Self, String> {
        let check = CheckRules::app(model.has_bounty());
        Self::with_rules(setup, model, max_active, algorithm, &TreeRules::PushFold, check)
    }

    /// Builds a preflop tree with the given raise sizes and calls. Hands that
    /// are not all-in at the end are valued as if checked down, as in HRC's
    /// preflop-only calculations.
    pub fn with_rules(
        setup: HandSetup,
        model: EquityModel,
        max_active: usize,
        algorithm: AlgorithmKind,
        rules: &TreeRules,
        check: CheckRules,
    ) -> Result<Self, String> {
        let n = setup.players();
        ensure!((2..=10).contains(&n), "between 2 and 10 players are supported");
        ensure!((2..=3).contains(&max_active), "max_active must be 2 or 3");
        ensure!(setup.stacks.iter().all(|&s| s > 0), "stacks must be positive");
        ensure!(setup.big_blind > 0 && setup.small_blind >= 0 && setup.ante >= 0, "blinds must be positive");
        let valuation = Valuation::new(model, &setup)?;
        crate::interrupt::phase("tree")?;
        let mut nodes = Vec::new();
        {
            let root = settle(Position::new(&setup), &PostflopRules::Off);
            ensure!(root.actor.is_some(), "nobody has a decision in this hand");
            // A size setting that is null where a decision needs it: HRC's script throws and so no tree.
            crate::tree::take_error();
            let defer = EndSet::wanted(&valuation);
            let built = build(&mut nodes, &root, None, 0, &setup, &valuation, max_active, true, rules, &check, defer);
            if let Some(message) = crate::tree::take_error() {
                return Err(message);
            }
            built?;
            if defer {
                fill_end_equities(&mut nodes, &setup, &valuation)?;
            }
            ensure!(nodes.len() <= 200_000, "the tree has more than 200000 nodes; use fewer raise sizes");
        }
        let needs_three_way = nodes.iter().any(
            |node: &Node| matches!(&node.kind, NodeKind::End(e) if e.kind == EndKind::Showdown3 || e.triple.is_some()),
        );
        // The tables of the showdowns: the three-way equities, and every end node's starting reach.
        crate::interrupt::phase("equities")?;
        if needs_three_way {
            preflop3::table(setup.compat)?;
        }
        let mut solver =
            Solver {
                setup,
                valuation,
                nodes,
                algorithm: Algorithm::new(algorithm),
                tasks: Vec::new(),
                iterations: 0,
                rnr: None,
                note: None,
                gpu: None,
                run_device: None,
                bunching: Bunching::None,
                algorithm_kind: algorithm,
                tree_kind: if matches!(rules, TreeRules::PushFold) {
                    crate::nash_gpu::TreeKind::PushFold
                } else {
                    crate::nash_gpu::TreeKind::Raise
                },
            };
        let ones: Vec<Hands> = vec![vec![1.0; N]; n];
        solver.initialise(0, &ones)?;
        Ok(solver)
    }

    /// For a showdown outside HRC mode (the hand's [`HandSetup::compat`]): the players who
    /// checked (or called nothing) by choice at a decision above the end
    /// node's parent.
    ///
    /// HRC starts a showdown with every hand of each player who only checked
    /// or called nothing on the way, as if those actions were forced (the big
    /// blind's walk, a closing check), and with nothing for the others, whose
    /// reach the first update brings in. That holds for a check that closes
    /// the betting, but not for one made earlier by choice, as the small
    /// blind does when the blinds are equal: his range at the showdown is then
    /// all hands while at the fold beside it (an uncontested end that starts
    /// from his real reach) it is none, and the first pass finds the children
    /// of the decision heavier than the decision ("children outweigh the
    /// node", HRC's failure on about 9 random hands in 100). Such a player
    /// starts from nothing, like any player who chose.
    fn checked_before(&self, index: usize) -> Vec<usize> {
        let showdown = matches!(&self.nodes[index].kind, NodeKind::End(e) if matches!(e.kind, EndKind::Showdown2 | EndKind::Showdown3));
        let mut players = Vec::new();
        if !showdown || self.setup.compat.is_hrc() {
            return players;
        }
        let Some((mut at, _)) = self.nodes[index].parent else { return players };
        while let Some((above, _)) = self.nodes[at].parent {
            if let Some(chosen) = self.nodes[at].edge.first() {
                if chosen.kind == ActionKind::Check || (chosen.kind == ActionKind::Call && chosen.amount == 0) {
                    players.push(chosen.player as usize);
                }
            }
            at = above;
        }
        players
    }

    /// Sets the starting reach of every end node (`rC.a(qZ)`).
    fn initialise(&mut self, index: usize, reach: &[Hands]) -> Result<(), String> {
        let compat = self.setup.compat;
        let checked_before = self.checked_before(index);
        let node = &mut self.nodes[index];
        match &mut node.kind {
            NodeKind::Decision(d) => {
                let actor = d.actor;
                let children = d.children.clone();
                let strategy = d.strategy.clone();
                for (i, child) in children.into_iter().enumerate() {
                    if matches!(self.nodes[child].kind, NodeKind::End(_)) {
                        // End nodes start from the reach of their parent.
                        self.initialise(child, reach)?;
                    } else {
                        let mut below = reach.to_vec();
                        for h in 0..N {
                            below[actor][h] *= strategy[i][h];
                        }
                        self.initialise(child, &below)?;
                    }
                }
            }
            NodeKind::End(end) => match end.kind {
                EndKind::Uncontested => {
                    if index % 64 == 0 {
                        crate::interrupt::check()?;
                    }
                    if let Some(&player) = node.players.first() {
                        end.reach = vec![reach[player].clone()];
                        end.total = 0.0;
                        for h in 0..N {
                            end.total += reach[player][h] * prior()[h];
                        }
                    } else {
                        end.total = 1.0;
                    }
                }
                EndKind::UncontestedPair | EndKind::UncontestedTriple => {}
                EndKind::Showdown2 | EndKind::Showdown3 => {
                    crate::interrupt::check()?;
                    // Players who never chose anything on the way here are in with every hand.
                    let mut chose: HashSet<usize> = node
                        .path
                        .iter()
                        .filter(|a| a.kind != ActionKind::Check && !(a.kind == ActionKind::Call && a.amount == 0))
                        .map(|a| a.player as usize)
                        .collect();
                    chose.extend(checked_before);
                    let ones = vec![1.0; N];
                    for local in 0..node.players.len() {
                        if !chose.contains(&node.players[local]) {
                            if end.kind == EndKind::Showdown2 {
                                end.update_two_way(local, &ones, compat)?;
                                if let Some(triple) = &mut end.triple {
                                    let local = triple.players.iter().position(|&p| p == node.players[local]).unwrap();
                                    triple.update(local, &ones, compat)?;
                                }
                            } else {
                                end.update_three_way(local, &ones, preflop3::table(compat)?)?;
                            }
                        }
                    }
                }
            },
        }
        Ok(())
    }

    /// Runs `count` iterations (`bE.a(int, boolean, IProgressMonitor)`).
    ///
    /// An error means the engine's bookkeeping broke down, which HRC reports
    /// as an exception too; the solver should not be used afterwards.
    pub fn iterate(&mut self, count: usize) -> Result<(), String> {
        let (slots, reach_slots) = (self.ev_slots(), self.reach_slots());
        for _ in 0..count {
            self.refresh_bunching()?;
            self.compute_evs(0, &vec![false; slots])?;
            self.update(0, &vec![None; reach_slots])?;
            self.algorithm.advance();
            self.flush()?;
            self.iterations += 1;
        }
        Ok(())
    }

    /// Bottom-up pass (`qZ.a(boolean[])`): EVs per class for the wanted
    /// players, remembering at each decision node the EVs of its actions.
    fn compute_evs(&mut self, index: usize, wanted: &[bool]) -> Result<Vec<Option<HandEvs>>, String> {
        let (actor, children) = match &self.nodes[index].kind {
            NodeKind::End(end) => {
                let node = &self.nodes[index];
                // A ruled seat's free type (an extra slot, `rnr`) reads the seat's own values.
                return Ok((0..wanted.len())
                    .map(|p| {
                        let q = self.slot_seat(p);
                        wanted[p].then(|| end.hand_evs(q, node.local(q)))
                    })
                    .collect());
            }
            NodeKind::Decision(d) => (d.actor, d.children.clone()),
        };
        let mut below = wanted.to_vec();
        below[actor] = true;
        let free = self.free_slot(actor);
        if let Some(s) = free {
            below[s] = true;
        }
        let seats: Vec<usize> = (0..wanted.len()).map(|p| self.slot_seat(p)).collect();
        let mut results = Vec::with_capacity(children.len());
        for &child in &children {
            results.push(self.compute_evs(child, &below)?);
        }
        let path = self.nodes[index].path_string();
        // With the bunching effect a node's children are conditioned on different folders, so their
        // weights need not add up exactly: a looser check ([`Outweigh`]).
        let check = Outweigh::of(self.bunching);
        let NodeKind::Decision(d) = &mut self.nodes[index].kind else { unreachable!() };
        d.child_evs = results.iter().map(|r| r[actor].clone()).collect();
        if let (Some(s), Some(r)) = (free, d.rnr.as_mut()) {
            r.free_evs = results.iter().map(|x| x[s].clone()).collect();
        }
        let mut out = Vec::with_capacity(wanted.len());
        for p in 0..wanted.len() {
            if !wanted[p] {
                out.push(None);
                continue;
            }
            let evs: Vec<&HandEvs> = results.iter().map(|r| r[p].as_ref().unwrap()).collect();
            out.push(Some(if p == actor {
                own_evs(d, &evs)
            } else if seats[p] == actor {
                // The free type's own continuation values.
                own_evs_of(d.rnr.as_ref().map_or(&d.strategy, |r| &r.free), &evs)
            } else {
                combine_for_other_player(&evs, check, &path)?
            }));
        }
        Ok(out)
    }

    /// Top-down pass (`qZ.a(double[][], qX, rc)`): adjusts strategies and
    /// brings the end nodes up to date with the new reach of every player.
    fn update(&mut self, index: usize, reach: &[Reach]) -> Result<(), String> {
        let compat = self.setup.compat;
        let ruled = match &self.nodes[index].kind {
            NodeKind::Decision(d) => self.rnr_of(d.actor),
            NodeKind::End(_) => None,
        };
        let players = self.setup.players();
        let node = &mut self.nodes[index];
        match &mut node.kind {
            NodeKind::Decision(d) => {
                let n = d.children.len();
                let locked = d.locked.iter().filter(|&&l| l).count();
                if let (Some((p, k)), true) = (ruled, d.rnr.is_some()) {
                    let mut r = d.rnr.take().expect("checked");
                    // Trust the read: the free type learns on its own strategy, then the decision
                    // plays the mixture of the two types.
                    r.swap_into(d);
                    let adjusted = if locked + 1 < n { self.algorithm.adjust(d) } else { Ok(Vec::new()) };
                    let applied = adjusted.and_then(|adj| {
                        for i in 0..adj.len() {
                            for h in 0..N {
                                let v = d.strategy[i][h] + adj[i][h];
                                ensure!((-EPS..=1.0 + EPS).contains(&v), "strategy out of range: {v}");
                                d.strategy[i][h] = v.clamp(0.0, 1.0);
                            }
                        }
                        Ok(())
                    });
                    r.swap_into(d);
                    applied?;
                    d.strategy = r.mixture(p, reach[players + 2 * k].as_deref(), reach[players + 2 * k + 1].as_deref());
                    d.rnr = Some(r);
                } else if locked + 1 < n {
                    let adj = self.algorithm.adjust(d)?;
                    for i in 0..n {
                        for h in 0..N {
                            let v = d.strategy[i][h] + adj[i][h];
                            ensure!((-EPS..=1.0 + EPS).contains(&v), "strategy out of range: {v}");
                            d.strategy[i][h] = v.clamp(0.0, 1.0);
                        }
                    }
                }
                let actor = d.actor;
                let children = d.children.clone();
                let below: Vec<Vec<Reach>> = (0..n)
                    .map(|i| {
                        (0..reach.len())
                            .map(|p| {
                                if p >= players {
                                    // A ruled seat's read / free reach: the true product, child 0 too.
                                    return match (&d.rnr, ruled) {
                                        (Some(r), Some((_, k))) if (p - players) / 2 == k => {
                                            let row = if (p - players) % 2 == 0 { &r.read[i] } else { &r.free[i] };
                                            let mut x = row.clone();
                                            if let Some(above) = &reach[p] {
                                                for h in 0..N {
                                                    x[h] *= above[h];
                                                }
                                            }
                                            Some(Arc::new(x))
                                        }
                                        _ => reach[p].clone(),
                                    };
                                }
                                if p == actor {
                                    if i == 0 {
                                        return reach[p].clone();
                                    }
                                    let mut r = d.strategy[i].clone();
                                    if let Some(above) = &reach[p] {
                                        for h in 0..N {
                                            r[h] *= above[h];
                                        }
                                    }
                                    Some(Arc::new(r))
                                } else if node.players.contains(&p) {
                                    reach[p].clone()
                                } else {
                                    None
                                }
                            })
                            .collect()
                    })
                    .collect();
                for (child, reach) in children.into_iter().zip(below) {
                    self.update(child, &reach)?;
                }
            }
            NodeKind::End(end) => {
                if let Some(triple) = &mut end.triple {
                    for local in 0..3 {
                        let Some(new) = &reach[triple.players[local]] else { continue };
                        let delta: Hands = (0..N).map(|h| new[h] - triple.reach[local][h]).collect();
                        add_checked(&mut triple.reach[local], &delta)?;
                        let (c, d, _) = OTHERS[local];
                        let count = |v: &[f64]| v.iter().filter(|&&x| x != 0.0).count();
                        if count(&delta) * (count(&triple.reach[c]) + count(&triple.reach[d])) > 0 {
                            self.tasks.push(Task::Triple(TripleTask {
                                node: index,
                                local,
                                delta,
                                reach_c: triple.reach[c].clone(),
                                reach_d: triple.reach[d].clone(),
                                weight_c: Vec::new(),
                                weight_d: Vec::new(),
                                total: 0.0,
                            }));
                        }
                    }
                }
                if end.kind == EndKind::UncontestedTriple {
                    return Ok(());
                }
                for (local, &player) in node.players.iter().enumerate() {
                    let Some(new) = &reach[player] else { continue };
                    let delta: Hands = (0..N).map(|h| new[h] - end.reach[local][h]).collect();
                    match end.kind {
                        EndKind::Uncontested => end.update_uncontested(local, &delta),
                        EndKind::UncontestedPair => end.update_uncontested_pair(local, &delta, compat),
                        EndKind::UncontestedTriple => unreachable!(),
                        EndKind::Showdown2 => end.update_two_way(local, &delta, compat)?,
                        EndKind::Showdown3 => {
                            // The player's own reach changes now; what it does to
                            // the other two players' tables is computed in `flush`,
                            // from their reach as it is at this moment.
                            end.add_reach(local, &delta)?;
                            let (c, d, _) = OTHERS[local];
                            let delta = Arc::new(delta);
                            let changed = delta.iter().any(|&x| x != 0.0);
                            for first in [true, false] {
                                let other = if first { end.reach[d].clone() } else { end.reach[c].clone() };
                                if changed && other.iter().any(|&x| x != 0.0) {
                                    self.tasks.push(Task::Table(TableTask {
                                        node: index,
                                        local,
                                        first,
                                        delta: delta.clone(),
                                        other,
                                        target_reach: first.then(|| end.reach[c].clone()),
                                        out: Vec::new(),
                                    }));
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// The three-way updates of this solve from now on on the GPU (`nash_gpu`; the decision is the caller's:
    /// `nash_gpu::decide`). `strict` (`gpu_only`): a GPU failure is then an error; otherwise the solve goes on on the
    /// CPU from that flush (nothing was applied from the failed batch) and [`Solver::gpu`] says why. Errors: the GPU
    /// refuses this solve (HRC's mode, no device, no kernel in this build).
    pub fn use_gpu(&mut self, strict: bool) -> Result<(), String> {
        if let Some(why) = crate::nash_gpu::refusal(self.setup.compat) {
            return Err(format!("{}gpu: {why}", theta_runtime::device::DEVICE_REFUSED));
        }
        if self.flush_reads_bunched() {
            return Err(format!("{}gpu: {}", theta_runtime::device::DEVICE_REFUSED, crate::nash_gpu::BUNCHED_FLUSH_REFUSAL));
        }
        self.gpu = Some(GpuFlush { strict, on: true, min_work: crate::nash_gpu::GPU_MIN_WORK, ..GpuFlush::default() });
        Ok(())
    }

    /// Flushes with less work than `min_work` class pairs run on the CPU ([`crate::nash_gpu::GPU_MIN_WORK`] by
    /// default; 0: every flush on the GPU). No effect without [`Solver::use_gpu`].
    pub fn set_gpu_min_work(&mut self, min_work: u64) {
        if let Some(g) = &mut self.gpu {
            g.min_work = min_work;
        }
    }

    /// Whether an end whose updates go through a flush (a three-way showdown, or a two-way end with a triple) reads a
    /// bunched table: the GPU kernel reads only the plain three-way table, so such a solve stays on the CPU. False
    /// today: the bunching effect covers two-way showdowns only ([`Solver::folders_of`]), whose updates the CPU makes
    /// during the walk.
    pub(crate) fn flush_reads_bunched(&self) -> bool {
        self.nodes.iter().any(|n| {
            matches!(&n.kind, NodeKind::End(e) if e.bunch.is_some() && (e.kind == EndKind::Showdown3 || e.triple.is_some()))
        })
    }

    /// Whether some end models the bunching effect (the tests).
    #[cfg(test)]
    pub(crate) fn has_bunched_ends(&self) -> bool {
        self.nodes.iter().any(|n| matches!(&n.kind, NodeKind::End(e) if e.bunch.is_some()))
    }

    /// The device class of this solve ([`crate::nash_gpu::class`]): players, tree bytes, payoff, bunching, algorithm
    /// and tree.
    pub fn gpu_class(&self) -> theta_runtime::device::Class {
        let tournament = !matches!(self.valuation.model, EquityModel::ChipEv { .. });
        crate::nash_gpu::class(self.setup.players(), self.memory_bytes(), tournament, self.tree_kind, self.algorithm_kind, self.bunching)
    }

    /// Whether the GPU gives this solve the CPU's answer ([`crate::nash_gpu::exact`]).
    pub fn gpu_exact(&self) -> bool {
        crate::nash_gpu::exact(self.tree_kind, self.algorithm_kind)
    }

    /// The GPU state of the solve (None: the CPU only).
    pub fn gpu(&self) -> Option<&GpuFlush> {
        self.gpu.as_ref()
    }

    /// The tasks of one flush on the GPU: Ok(true) when their results are in, Ok(false) when the CPU is to compute them
    /// (no GPU, or it failed under auto / gpu: recorded, the CPU from then on). A failure under `gpu_only` is an error.
    fn flush_on_gpu(&mut self, tasks: &mut [Task]) -> Result<bool, String> {
        use crate::nash_gpu::{Batch, Job, JobOut};
        let Some(g) = self.gpu.as_mut().filter(|g| g.on) else { return Ok(false) };
        // The density threshold, counted as `nash_gpu::work` counts a packed batch, before anything is packed.
        if g.min_work > 0 {
            let nonzero = |v: &[f64]| v.iter().filter(|&&x| x != 0.0).count() as u64;
            let work: u64 = tasks
                .iter()
                .map(|t| match t {
                    Task::Table(t) => nonzero(&t.delta) * nonzero(&t.other),
                    Task::Triple(t) => nonzero(&t.delta) * N as u64,
                })
                .sum();
            if work < g.min_work {
                g.cpu_flushes += 1;
                return Ok(false);
            }
        }
        let batch = Batch::pack(
            &tasks
                .iter()
                .map(|t| match t {
                    Task::Table(t) => Job::Table { delta: &t.delta, other: &t.other },
                    Task::Triple(t) => Job::Triple { delta: &t.delta, reach_c: &t.reach_c, reach_d: &t.reach_d },
                })
                .collect::<Vec<_>>(),
        );
        let raw = crate::nash_gpu::backend().and_then(|mut b| b.run(&batch));
        #[cfg(test)]
        if let Ok(raw) = &raw {
            gpu_capture::record(&batch, raw, tasks);
        }
        let outs = raw.and_then(|raw| batch.unpack(&raw));
        match outs {
            Ok(outs) => {
                for (task, out) in tasks.iter_mut().zip(outs) {
                    match (task, out) {
                        (Task::Table(t), JobOut::Table(rows)) => t.out = rows,
                        (Task::Triple(t), JobOut::Triple { weight_c, weight_d, total }) => {
                            t.weight_c = weight_c;
                            t.weight_d = weight_d;
                            t.total = total;
                        }
                        _ => return Err("preflop GPU batch: results in another order than the tasks".into()),
                    }
                }
                g.batches += 1;
                g.tasks += batch.heads.len() as u64;
                g.pairs += crate::nash_gpu::work(&batch);
                Ok(true)
            }
            Err(e) if g.strict => Err(format!("{}gpu: the GPU failed at iteration {}: {e}", theta_runtime::device::DEVICE_REFUSED, self.iterations + 1)),
            Err(e) => {
                g.on = false;
                g.failure = Some(format!("at iteration {} (after {} batches on the GPU): {e}", self.iterations + 1, g.batches));
                Ok(false)
            }
        }
    }

    /// Computes and applies the deferred three-way updates (`rd.a()`).
    fn flush(&mut self) -> Result<(), String> {
        if self.tasks.is_empty() {
            return Ok(());
        }
        let mut tasks = std::mem::take(&mut self.tasks);
        let table = preflop3::table(self.setup.compat)?;
        if !self.flush_on_gpu(&mut tasks)? {
            run_tasks(&mut tasks, table, self.setup.compat);
        }
        // HRC applies the showdown tables first, then the triples.
        for task in &tasks {
            if let Task::Table(t) = task {
                let NodeKind::End(end) = &mut self.nodes[t.node].kind else { unreachable!() };
                end.apply_task(t)?;
            }
        }
        for task in &tasks {
            if let Task::Triple(t) = task {
                let NodeKind::End(end) = &mut self.nodes[t.node].kind else { unreachable!() };
                let triple = end.triple.as_mut().expect("triple task for a node without triple");
                let (c, d, _) = OTHERS[t.local];
                add_checked(&mut triple.weight[c], &t.weight_c)?;
                add_checked(&mut triple.weight[d], &t.weight_d)?;
                triple.total += t.total;
            }
        }
        Ok(())
    }

    /// Per-class EVs of `player` at a node, optionally with `player` best-responding below it.
    fn hand_evs(&self, index: usize, player: usize, best_response: bool) -> Result<HandEvs, String> {
        let node = &self.nodes[index];
        let d = match &node.kind {
            NodeKind::End(end) => return Ok(end.hand_evs(player, node.local(player))),
            NodeKind::Decision(d) => d,
        };
        // At the player's own nodes the first child is never evaluated with a
        // best response (`qY.c`).
        let mut evs = Vec::with_capacity(d.children.len());
        for (i, &child) in d.children.iter().enumerate() {
            evs.push(self.hand_evs(child, player, best_response && !(d.actor == player && i == 0))?);
        }
        let refs: Vec<&HandEvs> = evs.iter().collect();
        if d.actor != player {
            return combine_for_other_player(&refs, if best_response { Outweigh::Off } else { Outweigh::of(self.bunching) }, &node.path_string());
        }
        if !best_response {
            return Ok(own_evs(d, &refs));
        }
        let mut ev = vec![0.0; N];
        for h in 0..N {
            let mut best = usize::MAX;
            let mut locked_share = 0.0;
            for i in 0..refs.len() {
                if !d.locked[i] {
                    if best == usize::MAX || refs[i].ev[h] > refs[best].ev[h] {
                        best = i;
                    }
                } else {
                    locked_share += d.strategy[i][h];
                    ev[h] += d.strategy[i][h] * refs[i].ev[h];
                }
            }
            if best != usize::MAX {
                ev[h] += (1.0 - locked_share) * refs[best].ev[h];
            }
        }
        let source = refs[most_informative(&refs)];
        Ok(HandEvs { ev, weight: source.weight.clone(), kind: source.kind })
    }

    fn total_ev(&self, index: usize, player: usize) -> Result<WeightedEv, String> {
        match &self.nodes[index].kind {
            NodeKind::End(end) => Ok(end.ev(player)),
            NodeKind::Decision(d) => {
                let children: Result<Vec<WeightedEv>, String> =
                    d.children.iter().map(|&c| self.total_ev(c, player)).collect();
                combine_totals(&children?)
            }
        }
    }

    /// EV of `player` if they switched to a best response (`qZ.a(int,int)`).
    fn best_response_ev(&self, index: usize, player: usize) -> Result<WeightedEv, String> {
        match &self.nodes[index].kind {
            NodeKind::End(end) => Ok(end.ev(player)),
            NodeKind::Decision(d) if d.actor == player => {
                let gain =
                    self.hand_evs(index, player, true)?.total().ev - self.hand_evs(index, player, false)?.total().ev;
                let base = self.total_ev(index, player)?;
                Ok(WeightedEv { ev: base.ev + gain, weight: base.weight })
            }
            NodeKind::Decision(d) => {
                let children: Result<Vec<WeightedEv>, String> =
                    d.children.iter().map(|&c| self.best_response_ev(c, player)).collect();
                combine_totals(&children?)
            }
        }
    }

    /// Value the end states with `model` instead (same tree, same strategies): a warm start for
    /// a solve under new payoffs (the continuation tables' value iteration).
    pub fn revalue(&mut self, model: EquityModel) -> Result<(), String> {
        self.valuation = Valuation::new(model, &self.setup)?;
        fill_end_equities(&mut self.nodes, &self.setup, &self.valuation)
    }

    /// Fictitious Play: steps of at most `1 / divisor` from now on, keeping the strategies (a warm
    /// start after `revalue`; `restart` would jump to best responses first).
    pub fn reheat(&mut self, divisor: f64) {
        self.algorithm.reheat(divisor);
    }

    /// Equity of each player before the hand.
    pub fn start_equity(&self) -> Result<Vec<f64>, String> {
        self.valuation.start(&self.setup)
    }

    /// Equity of `player` under the current strategies.
    pub fn ev(&self, player: usize) -> Result<f64, String> {
        Ok(self.total_ev(0, player)?.ev)
    }

    /// How much `player` could gain by deviating; zero at equilibrium.
    pub fn exploitability(&self, player: usize) -> Result<f64, String> {
        Ok(self.best_response_ev(0, player)?.ev - self.ev(player)?)
    }

    /// Per-class EV of `player` at the root, and the EV of each class's best response.
    pub fn hand_evs_at_root(&self, player: usize) -> Result<(Hands, Hands), String> {
        Ok((self.hand_evs(0, player, false)?.ev, self.hand_evs(0, player, true)?.ev))
    }

    /// Per-class EV of `player` at any node under the current strategies
    /// (`qZ.a(int, int)` with the player twice); HRC's range views and
    /// exports show these.
    pub fn hand_evs_at(&self, node: usize, player: usize) -> Result<Hands, String> {
        if node >= self.nodes.len() {
            return Err("no such node".into());
        }
        Ok(self.hand_evs(node, player, false)?.ev)
    }

    /// Fixes one action of a decision node to `target` (a frequency per hand
    /// class) and excludes it from further solving (`bE.a(lR, int, float[])`).
    ///
    /// The node's other actions make room: what the locked action gains is
    /// taken from the actions with the lowest EV first, and what it gives up
    /// goes to those with the highest EV first.
    pub fn lock(&mut self, node: usize, action: usize, target: &[f64]) -> Result<(), String> {
        ensure!(target.len() == N, "a locked range needs {N} frequencies");
        ensure!(target.iter().all(|t| (0.0..=1.0).contains(t)), "locked frequencies must be between 0 and 1");
        let (actor, children) = match self.nodes.get(node).map(|n| &n.kind) {
            Some(NodeKind::Decision(d)) => (d.actor, d.children.clone()),
            _ => return Err(format!("node {node} is not a decision")),
        };
        let n = children.len();
        ensure!(action < n, "node {node} has {n} actions");
        let mut evs = Vec::with_capacity(n);
        for &child in &children {
            evs.push(self.hand_evs(child, actor, false)?.ev);
        }
        // The acting player's own reach of this node.
        let mut reach = vec![1.0; N];
        let mut at = node;
        while let Some((parent, position)) = self.nodes[at].parent {
            if let NodeKind::Decision(d) = &self.nodes[parent].kind {
                if d.actor == actor {
                    for h in 0..N {
                        reach[h] *= d.strategy[position][h];
                    }
                }
            }
            at = parent;
        }

        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        let mut adj = vec![vec![0.0; N]; n];
        for h in 0..N {
            adj[action][h] = target[h] - d.strategy[action][h];
            let gain = adj[action][h] > 0.0;
            if adj[action][h] != 0.0 {
                // Unlocked actions first; among them by EV, worst first when
                // taking from them and best first when giving to them.
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by(|&a, &b| {
                    d.locked[a].cmp(&d.locked[b]).then(if gain {
                        java_compare(evs[a][h], evs[b][h])
                    } else {
                        java_compare(evs[b][h], evs[a][h])
                    })
                });
                let mut remaining = adj[action][h].abs();
                for i in order.into_iter().filter(|&i| i != action) {
                    if gain {
                        let take = d.strategy[i][h].min(remaining);
                        adj[i][h] = -take;
                        remaining -= take;
                    } else {
                        let give = (1.0 - d.strategy[i][h]).min(remaining);
                        adj[i][h] = give;
                        remaining -= give;
                    }
                }
            }
            for i in 0..n {
                d.strategy[i][h] += adj[i][h];
            }
        }
        d.locked[action] = true;
        // Bring the end nodes below up to date; the first child carries the
        // player's whole reach and needs no update.
        for i in 1..n {
            let delta: Hands = (0..N).map(|h| adj[i][h] * reach[h]).collect();
            self.push_reach(children[i], actor, &delta)?;
        }
        Ok(())
    }

    /// Makes the algorithm take large steps again, as HRC does by default
    /// when a calculation is re-run. Use after [`Self::lock`] on a solved
    /// tree, or the other ranges adapt only slowly.
    pub fn restart(&mut self) {
        self.algorithm.restart();
    }

    /// Lets the solver adjust a locked action again.
    pub fn unlock(&mut self, node: usize, action: usize) -> Result<(), String> {
        match self.nodes.get_mut(node).map(|n| &mut n.kind) {
            Some(NodeKind::Decision(d)) if action < d.locked.len() => {
                d.locked[action] = false;
                Ok(())
            }
            _ => Err(format!("node {node} has no action {action}")),
        }
    }

    /// Applies a change in `player`'s reach to everything below a node (`qZ.a(int, double[])`).
    fn push_reach(&mut self, index: usize, player: usize, delta: &[f64]) -> Result<(), String> {
        let compat = self.setup.compat;
        let node = &mut self.nodes[index];
        let local = node.local(player);
        match &mut node.kind {
            NodeKind::Decision(d) => {
                let children = d.children.clone();
                if d.actor == player {
                    let scaled: Vec<Hands> =
                        (1..children.len()).map(|i| (0..N).map(|h| delta[h] * d.strategy[i][h]).collect()).collect();
                    self.push_reach(children[0], player, delta)?;
                    for (child, delta) in children[1..].iter().zip(&scaled) {
                        self.push_reach(*child, player, delta)?;
                    }
                } else if local.is_some() {
                    for child in children {
                        self.push_reach(child, player, delta)?;
                    }
                }
            }
            NodeKind::End(end) => {
                if let Some(local) = local {
                    match end.kind {
                        EndKind::Uncontested => end.update_uncontested(local, delta),
                        EndKind::UncontestedPair => end.update_uncontested_pair(local, delta, compat),
                        EndKind::Showdown2 => end.update_two_way(local, delta, compat)?,
                        EndKind::Showdown3 => end.update_three_way(local, delta, preflop3::table(compat)?)?,
                        EndKind::UncontestedTriple => {}
                    }
                }
                if let Some(triple) = &mut end.triple {
                    if let Some(local) = triple.players.iter().position(|&p| p == player) {
                        triple.update(local, delta, compat)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// The heap memory of the tree, about: the per-class vectors of every node.
    pub fn memory_bytes(&self) -> usize {
        let hands = |v: &Vec<Hands>| v.iter().map(|h| h.capacity() * 8 + 24).sum::<usize>();
        let mut bytes = self.nodes.capacity() * std::mem::size_of::<Node>();
        for node in &self.nodes {
            bytes += (node.edge.capacity() + node.path.capacity()) * std::mem::size_of::<Action>() + node.players.capacity() * 8;
            match &node.kind {
                NodeKind::Decision(d) => {
                    bytes += d.children.capacity() * 8 + hands(&d.strategy) + d.locked.capacity();
                    bytes += d.child_evs.iter().flatten().map(|e| (e.ev.capacity() + e.weight.capacity()) * 8).sum::<usize>();
                    bytes += d.regrets.as_ref().map_or(0, hands);
                }
                NodeKind::End(e) => {
                    bytes += e.states.capacity() * std::mem::size_of::<EndState>()
                        + e.states.iter().map(|s| s.stacks.capacity() * 8).sum::<usize>()
                        + hands(&e.equity)
                        + hands(&e.reach)
                        + hands(&e.table)
                        + e.outcome_total.capacity() * 8;
                    if let Some(t) = &e.triple {
                        bytes += t.players.capacity() * 8 + hands(&t.reach) + hands(&t.weight);
                    }
                    if let Some(b) = &e.bunch {
                        bytes += (b.table.capacity() + b.norm.capacity()) * 8 + hands(&b.folds) + b.folders.capacity() * 16;
                    }
                }
            }
        }
        bytes
    }

    /// Whether the solve models the bunching effect.
    pub fn bunching(&self) -> Bunching {
        self.bunching
    }

    /// Turns the bunching effect on or off ([`crate::bunching`]). On: every two-way showdown that
    /// players folded on the way to weights its matchups by the folders' fold ranges, which follow the
    /// strategies being solved (refreshed when a folder's range moves by more than 0.002 in some class;
    /// nodelocked folders keep theirs).
    /// Three-way showdowns, and two-way showdowns after a third player put chips in and folded, keep
    /// the plain tables.
    pub fn set_bunching(&mut self, bunching: Bunching) -> Result<(), String> {
        if bunching == Bunching::Folded {
            bunch::BoardTable::get()?;
        }
        self.bunching = bunching;
        let compat = self.setup.compat;
        let folders: Vec<Option<Vec<(usize, usize)>>> =
            (0..self.nodes.len()).map(|i| if bunching == Bunching::Folded { self.folders_of(i) } else { None }).collect();
        for (index, folders) in folders.into_iter().enumerate() {
            let NodeKind::End(end) = &mut self.nodes[index].kind else { continue };
            let had = end.bunch.take().is_some();
            match folders {
                Some(folders) if !folders.is_empty() => {
                    end.bunch = Some(Box::new(EndBunch {
                        folders,
                        folds: Vec::new(),
                        table: Arc::new(Vec::new()),
                        norm: Arc::new(Vec::new()),
                    }));
                }
                _ if had => end.rebuild_two_way(compat)?,
                _ => {}
            }
        }
        if self.gpu.is_some() && self.flush_reads_bunched() {
            return Err(format!("{}gpu: {}", theta_runtime::device::DEVICE_REFUSED, crate::nash_gpu::BUNCHED_FLUSH_REFUSAL));
        }
        self.refresh_bunching()
    }

    /// The folds on the way to a two-way showdown that the bunching effect applies to: `(decision,
    /// child)` for every fold by a player not in the showdown. `None` for other nodes.
    fn folders_of(&self, index: usize) -> Option<Vec<(usize, usize)>> {
        let node = &self.nodes[index];
        let NodeKind::End(end) = &node.kind else { return None };
        if end.kind != EndKind::Showdown2 || end.triple.is_some() {
            return None;
        }
        let mut folders = Vec::new();
        let mut at = index;
        while let Some((parent, position)) = self.nodes[at].parent {
            if let NodeKind::Decision(d) = &self.nodes[parent].kind {
                let fold = self.nodes[at].edge.first().is_some_and(|a| a.kind == ActionKind::Fold && a.player as usize == d.actor);
                if fold && !node.players.contains(&d.actor) {
                    folders.push((parent, position));
                }
            }
            at = parent;
        }
        folders.reverse();
        Some(folders)
    }

    /// Rebuilds the bunching tables of the two-way showdowns whose folders' fold ranges changed since
    /// the last refresh, on [`crate::resources::threads`] threads (each table on one thread, so the
    /// numbers do not depend on the thread count).
    fn refresh_bunching(&mut self) -> Result<(), String> {
        if self.bunching != Bunching::Folded {
            return Ok(());
        }
        let compat = self.setup.compat;
        // Ends with the same folders (the same fold actions on the way) share one table: one job per folder
        // set, then every end of the set takes the result.
        let mut jobs: Vec<(Folders, Vec<Hands>)> = Vec::new();
        let mut ends: Vec<(usize, usize)> = Vec::new();
        let mut job_of: HashMap<Folders, usize> = HashMap::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let NodeKind::End(End { bunch: Some(b), .. }) = &node.kind else { continue };
            if let Some(&j) = job_of.get(&b.folders) {
                ends.push((index, j));
                continue;
            }
            let folds: Vec<Hands> = b
                .folders
                .iter()
                .map(|&(d, child)| match &self.nodes[d].kind {
                    NodeKind::Decision(d) => d.strategy[child].clone(),
                    NodeKind::End(_) => unreachable!("a folder's node is a decision"),
                })
                .collect();
            // Rebuild when a folder's range moved by more than BUNCHING_REFRESH for some class since the
            // table was built (fictitious play moves the ranges by less every iteration).
            let moved = b.table.is_empty()
                || b.folds.len() != folds.len()
                || b.folds.iter().zip(&folds).any(|(old, new)| old.iter().zip(new).any(|(x, y)| (x - y).abs() > BUNCHING_REFRESH));
            if moved {
                job_of.insert(b.folders.clone(), jobs.len());
                ends.push((index, jobs.len()));
                jobs.push((b.folders.clone(), folds));
            } else {
                job_of.insert(b.folders.clone(), usize::MAX);
            }
        }
        ends.retain(|&(_, j)| j != usize::MAX);
        if jobs.is_empty() {
            return Ok(());
        }
        let board = bunch::BoardTable::get()?;
        let results = two_way(compat);
        let build = |folds: &[Hands]| {
            let models: Vec<bunch::FolderModel> = folds.iter().map(|f| bunch::FolderModel::new(f)).collect();
            bunch::two_way(results, &models, board)
        };
        let threads = crate::resources::threads_for(crate::tuning::Workload::Nash).min(jobs.len());
        let built: Vec<bunch::TwoWay> = if threads <= 1 {
            jobs.iter().map(|(_, folds)| build(folds)).collect()
        } else {
            let next = AtomicUsize::new(0);
            let slots: Vec<Mutex<Option<bunch::TwoWay>>> = jobs.iter().map(|_| Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(|| {
                        crate::resources::as_worker(|| loop {
                            let i = next.fetch_add(1, Ordering::Relaxed);
                            let Some((_, folds)) = jobs.get(i) else { break };
                            *slots[i].lock().unwrap() = Some(build(folds));
                        })
                    });
                }
            });
            slots.into_iter().map(|s| s.into_inner().unwrap().expect("every table was built")).collect()
        };
        let built: Vec<SharedTable> = built.into_iter().map(|t| (Arc::new(t.table), Arc::new(t.norm))).collect();
        for (index, j) in ends {
            let NodeKind::End(end) = &mut self.nodes[index].kind else { unreachable!() };
            let b = end.bunch.as_mut().expect("job for a bunched end");
            b.folds.clone_from(&jobs[j].1);
            b.table = Arc::clone(&built[j].0);
            b.norm = Arc::clone(&built[j].1);
            end.rebuild_two_way(compat)?;
        }
        Ok(())
    }

    /// Number of distinct end states, as HRC counts them.
    pub fn end_state_count(&self) -> usize {
        let states: HashSet<&EndState> =
            self.nodes.iter().filter_map(Node::end).flat_map(|e| e.states.iter()).collect();
        states.len()
    }
}

/// EVs of the acting player: each class's EV under its current mix (`qY.a(int)`).
fn own_evs(d: &Decision, children: &[&HandEvs]) -> HandEvs {
    own_evs_of(&d.strategy, children)
}

fn own_evs_of(strategy: &[Hands], children: &[&HandEvs]) -> HandEvs {
    let mut ev = vec![0.0; N];
    for h in 0..N {
        for (i, child) in children.iter().enumerate() {
            if strategy[i][h] > 0.0 {
                ev[h] += child.ev[h] * strategy[i][h];
            }
        }
    }
    let source = children[most_informative(children)];
    HandEvs { ev, weight: source.weight.clone(), kind: source.kind }
}

/// Adds the node for `pos` and everything below it (`rC.a(rD, int)`).
/// `equity[player][outcome]` from the equities of each outcome.
fn end_equity(players: usize, per_outcome: &[Vec<f64>]) -> Vec<Vec<f64>> {
    (0..players).map(|p| per_outcome.iter().map(|e| e[p]).collect()).collect()
}

/// Gives every end of a tree built with `defer` its equities: the different results of all
/// ends valued once each, on every thread allowed ([`EndSet`]); the same values as valuing each end as
/// it is built.
fn fill_end_equities(nodes: &mut [Node], setup: &HandSetup, valuation: &Valuation) -> Result<(), String> {
    let mut set = EndSet::default();
    let mut ids: Vec<Vec<u32>> = Vec::new();
    for node in nodes.iter() {
        if let NodeKind::End(end) = &node.kind {
            ids.push(end.states.iter().map(|s| set.id(s)).collect::<Result<_, _>>()?);
        }
    }
    let values = set.values(setup, valuation)?;
    let mut ids = ids.into_iter();
    for node in nodes.iter_mut() {
        if let NodeKind::End(end) = &mut node.kind {
            let per_outcome: Vec<Vec<f64>> =
                ids.next().expect("one list per end").iter().map(|&id| values[id as usize].clone()).collect();
            end.equity = end_equity(setup.players(), &per_outcome);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn build(
    nodes: &mut Vec<Node>,
    pos: &Position,
    parent: Option<(usize, usize)>,
    parent_actions: usize,
    setup: &HandSetup,
    valuation: &Valuation,
    max_active: usize,
    fold_when_checking: bool,
    rules: &TreeRules,
    check: &CheckRules,
    defer: bool,
) -> Result<usize, String> {
    ensure!(nodes.len() <= 200_000, "the tree has more than 200000 nodes; use fewer raise sizes");
    if nodes.len() % 64 == 0 {
        crate::interrupt::check()?;
    }
    let edge = pos.actions[parent_actions..].to_vec();
    let path = pos.actions.clone();
    let kids = children(pos, max_active, fold_when_checking, rules, &PostflopRules::Off, check);
    let index = nodes.len();
    let st = &pos.state;
    if kids.is_empty() {
        let unfolded = st.unfolded_players();
        let acted = st.acted_players();
        let mut triple = None;
        let (kind, players) = match (unfolded.len(), acted.len()) {
            (0..=1, 0..=1) => (EndKind::Uncontested, acted),
            (0..=1, 2) => (EndKind::UncontestedPair, acted),
            (0..=1, 3) => {
                triple = Some(Triple::new(acted.clone()));
                (EndKind::UncontestedTriple, acted)
            }
            (2, 2) => (EndKind::Showdown2, unfolded),
            (2, 3) => {
                triple = Some(Triple::new(acted));
                (EndKind::Showdown2, unfolded)
            }
            (3, _) => (EndKind::Showdown3, unfolded),
            // HRC has no end node for these either.
            _ => {
                return Err(format!(
                    "{}: a hand ending with {} players left after {} put chips in is not supported",
                    format_path(&path),
                    unfolded.len(),
                    acted.len()
                ))
            }
        };
        let states = end_states(pos, valuation.model.rake());
        // Deferred: filled in once the tree is built ([`fill_end_equities`]).
        let equity = if defer {
            Vec::new()
        } else {
            let per_outcome = states.iter().map(|s| valuation.end(setup, s)).collect::<Result<Vec<Vec<f64>>, String>>()?;
            end_equity(st.players(), &per_outcome)
        };
        let k = states.len();
        let table = match kind {
            EndKind::Uncontested => Vec::new(),
            _ => vec![vec![0.0; N * k]; players.len()],
        };
        let showdown = matches!(kind, EndKind::Showdown2 | EndKind::Showdown3);
        nodes.push(Node {
            parent,
            edge,
            path,
            kind: NodeKind::End(End {
                kind,
                states,
                equity,
                total: 0.0,
                reach: vec![vec![0.0; N]; players.len()],
                table,
                outcome_total: if showdown { vec![0.0; k] } else { Vec::new() },
                triple,
                bunch: None,
            }),
            players,
        });
        return Ok(index);
    }
    let mut strategy = vec![vec![0.0; N]; kids.len()];
    strategy[0] = vec![1.0; N];
    nodes.push(Node {
        parent,
        edge,
        path,
        players: st.acted_players(),
        kind: NodeKind::Decision(Decision {
            actor: pos.actor.unwrap(),
            children: Vec::new(),
            strategy,
            locked: vec![false; kids.len()],
            child_evs: Vec::new(),
            fp_active: None,
            regrets: None,
            rnr: None,
        }),
    });
    let mut child_indices = Vec::with_capacity(kids.len());
    for (position, (kid, flag)) in kids.iter().enumerate() {
        let parent = Some((index, position));
        child_indices.push(build(nodes, kid, parent, pos.actions.len(), setup, valuation, max_active, *flag, rules, check, defer)?);
    }
    let NodeKind::Decision(d) = &mut nodes[index].kind else { unreachable!() };
    d.children = child_indices;
    Ok(index)
}

/// The GPU flushes of a solve, kept for the tests (this thread only, while capturing): each batch, the kernel's raw
/// results and the tasks' f64 inputs, so a test can hold real solves' batches to the twin bit for bit and to the
/// engine's f64 tasks.
#[cfg(test)]
pub(crate) mod gpu_capture {
    use super::Task;
    use crate::nash_gpu::{Batch, Df, TABLE, TRIPLE};
    use std::cell::RefCell;

    /// One flush: the batch, its raw results, the tasks' hands lists and (kind, indices of the lists) per task.
    pub(crate) struct Flush {
        pub batch: Batch,
        pub raw: Vec<Df>,
        pub lists: Vec<Vec<f64>>,
        pub jobs: Vec<(u32, [usize; 3])>,
    }

    type Capture = Option<(usize, Vec<Flush>)>;

    thread_local! {
        static CAPTURE: RefCell<Capture> = const { RefCell::new(None) };
    }

    /// Captures the next `keep` GPU flushes of this thread.
    pub(crate) fn start(keep: usize) {
        CAPTURE.with(|c| *c.borrow_mut() = Some((keep, Vec::new())));
    }

    /// The flushes captured since [`start`]; capturing stops.
    pub(crate) fn take() -> Vec<Flush> {
        CAPTURE.with(|c| c.borrow_mut().take().map(|(_, v)| v).unwrap_or_default())
    }

    pub(super) fn record(batch: &Batch, raw: &[Df], tasks: &[Task]) {
        CAPTURE.with(|c| {
            let mut c = c.borrow_mut();
            let Some((keep, v)) = c.as_mut() else { return };
            if v.len() >= *keep {
                return;
            }
            let (mut lists, mut jobs) = (Vec::new(), Vec::new());
            for t in tasks {
                let at = lists.len();
                match t {
                    Task::Table(t) => {
                        lists.push(t.delta.to_vec());
                        lists.push(t.other.clone());
                        jobs.push((TABLE, [at, at + 1, 0]));
                    }
                    Task::Triple(t) => {
                        lists.push(t.delta.clone());
                        lists.push(t.reach_c.clone());
                        lists.push(t.reach_d.clone());
                        jobs.push((TRIPLE, [at, at + 1, at + 2]));
                    }
                }
            }
            v.push(Flush { batch: batch.clone(), raw: raw.to_vec(), lists, jobs });
        });
    }
}

#[cfg(test)]
mod kernel_tests {
    use super::*;

    /// A small deterministic generator for the test inputs.
    fn numbers(seed: u64, len: usize, zeros: f64) -> Vec<f64> {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                let u = (state >> 11) as f64 / (1u64 << 53) as f64;
                if u < zeros {
                    0.0
                } else {
                    u
                }
            })
            .collect()
    }

    /// [`triple_changes`] gives the first version's numbers to the last bit: sparse and dense
    /// reaches, deltas of both signs, weights that start non-zero.
    #[test]
    fn triple_changes_match_reference() {
        let Ok(frequency) = three_way_frequency(Compat::Hrc) else {
            eprintln!("3wh.dat not available; skipping");
            return;
        };
        for (case, zeros) in [0.0, 0.3, 0.9, 0.99].into_iter().enumerate() {
            let seed = case as u64 * 10;
            let delta: Vec<f64> = numbers(seed + 1, N, zeros).iter().enumerate().map(|(i, v)| if i % 3 == 0 { -v } else { *v }).collect();
            let reach_c = numbers(seed + 2, N, zeros);
            let reach_d = numbers(seed + 3, N, zeros);
            let start_c = numbers(seed + 4, N, 0.0);
            let start_d = numbers(seed + 5, N, 0.0);
            let (mut wc, mut wd, mut total) = (start_c.clone(), start_d.clone(), 0.25);
            triple_changes(&delta, &reach_c, &reach_d, &mut wc, &mut wd, &mut total, frequency);
            let (mut rc, mut rd, mut rtotal) = (start_c, start_d, 0.25);
            triple_changes_reference(&delta, &reach_c, &reach_d, &mut rc, &mut rd, &mut rtotal, frequency);
            assert_eq!(total.to_bits(), rtotal.to_bits(), "total, zeros {zeros}");
            assert!(wc.iter().zip(&rc).all(|(a, b)| a.to_bits() == b.to_bits()), "weight_c, zeros {zeros}");
            assert!(wd.iter().zip(&rd).all(|(a, b)| a.to_bits() == b.to_bits()), "weight_d, zeros {zeros}");
        }
    }

    /// The rows of a table task as `preflop3::Table::add_results` adds them up, to the last bit.
    #[test]
    fn table_rows_match_add_results() {
        let Ok(table) = preflop3::table(Compat::Hrc) else {
            eprintln!("3wh.dat not available; skipping");
            return;
        };
        for (case, zeros) in [0.0, 0.5, 0.95].into_iter().enumerate() {
            let seed = 100 + case as u64 * 10;
            let delta: Vec<f64> = numbers(seed + 1, N, zeros).iter().enumerate().map(|(i, v)| if i % 2 == 0 { -v } else { *v }).collect();
            let other = numbers(seed + 2, N, zeros);
            let mut got = vec![[0.0f64; 13]; N];
            table_rows(&delta, &other, 0, &mut got, table);
            for x in 0..N {
                let mut want = [0.0f64; 13];
                for a in (0..N).filter(|&a| delta[a] != 0.0) {
                    for b in (0..N).filter(|&b| other[b] != 0.0) {
                        table.add_results(a, x, b, &mut want, delta[a] * other[b]);
                    }
                }
                assert!(want.iter().zip(&got[x]).all(|(a, b)| a.to_bits() == b.to_bits()), "row {x}, zeros {zeros}");
            }
        }
    }
}

#[cfg(test)]
mod outweigh_tests {
    use super::*;

    fn evs(weight: f64) -> HandEvs {
        HandEvs { ev: vec![1.0; N], weight: vec![weight; N], kind: 3 }
    }

    /// HRC's strict check fails on any excess; the bunching effect's loose check allows a bounded one and still
    /// fails past it, and on negative weights.
    #[test]
    fn loose_check_is_bounded() {
        let node = evs(1.0);
        let small = evs(1.1);
        let large = evs(1.6);
        let negative = evs(-0.1);
        let loose = Outweigh::of(Bunching::Folded);
        assert!(combine_for_other_player(&[&node, &small], Outweigh::Strict, "t").is_err());
        assert!(combine_for_other_player(&[&node, &small], loose, "t").is_ok());
        assert!(combine_for_other_player(&[&node, &large], loose, "t").is_err());
        assert!(combine_for_other_player(&[&negative, &small], loose, "t").is_err());
        assert!(combine_for_other_player(&[&node, &large], Outweigh::Off, "t").is_ok());
        assert_eq!(Outweigh::of(Bunching::None), Outweigh::Strict);
    }
}
