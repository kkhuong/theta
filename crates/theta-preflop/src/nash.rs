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
use crate::grain::Grain;
use crate::hands::{class_weight, NUM_CLASSES};
use crate::preflop3::{self, Order};
use crate::tree::{CheckNode, CheckRules, PostflopRules, TreeRules};
use crate::bunching::{self as bunch, Bunching};
use crate::{equity, fgs, preflop};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const N: usize = NUM_CLASSES;

mod tilt;
mod view;
/// The three-way updates on the GPU: the solver's device state, the density threshold, the flush ([`crate::nash_gpu`]).
pub(crate) mod gpu;
const EPS: f64 = 1e-12;
/// How far the running sums of a node may be from what they stand for before it is an error. They take in every
/// iteration's changes and round each time, so a weight that is 0 comes out as -1e-12 after a nodelock or a long run;
/// HRC gives the hand up at [`EPS`].
const BROKEN: f64 = 1e-9;

/// HRC throws a `RuntimeException` when its bookkeeping stops adding up
/// (it can, on degenerate trees). The port reports the same conditions as errors.
macro_rules! ensure {
    ($cond:expr, $($arg:tt)*) => {
        if !$cond {
            return Err(format!($($arg)*));
        }
    };
}

mod folded;
mod three_way;
pub mod rnr;
pub mod state;
mod reach;

/// One number per hand class.
pub type Hands = Vec<f64>;
type Reach = Option<Arc<Hands>>;

use crate::mtt_de::MttMethod;
/// A table has at most this many players, so the stacks of so many are the most one hand can bring together.
const LARGEST: usize = 10;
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
        /// HRC's computation, DE-ICM ([`crate::mtt_de`]), or by the players left ([`EquityModel::with_method`]).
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
/// it, plus `next_value` of the survivors' stacks in next-hand seat order. `played`: the value
/// depends on the seats ([`equity::next_hand_played`]).
pub(crate) fn settle_hand(
    payouts: &[f64],
    setup: &HandSetup,
    end: &EndState,
    bounty: Option<&Bounty>,
    played: bool,
    next_value: &mut dyn FnMut(&equity::NextHand, Option<&Bounty>) -> Result<Vec<f64>, String>,
) -> Result<Vec<f64>, String> {
    let (mut out, next, next_bounty) = settle_start(payouts, setup, end, bounty, played);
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
    played: bool,
) -> (Vec<f64>, equity::NextHand, Option<Bounty>) {
    let mut out = equity::bustout_payouts(payouts, &setup.stacks, &end.stacks);
    // HRC's seating is kept for the models that only value stacks (a seat changes at most the last bit there) and in HRC mode.
    let seating = if played && !setup.compat.is_hrc() { equity::next_hand_played } else { equity::next_hand };
    let next = seating(&end.stacks, setup.moving_button, setup.skip_sb);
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
    /// The model with the method of tournament ICM named that the hand `setup` is valued with: "auto" is decided here and nowhere
    /// else, from the players with chips at the start of the hand (whoever folds or busts in it counts) and those at the
    /// other tables, so that every street and every end of one hand has the same. In HRC mode it is HRC's. What is decided stays (a file's, on going on with its solve).
    pub fn with_method(mut self, setup: &HandSetup) -> Self {
        if let EquityModel::MttIcm { other_stacks, method, .. } = &mut self {
            if *method == MttMethod::Auto {
                *method = method.resolve(setup.stacks.iter().filter(|&&s| s > 0).count(), other_stacks.len(), setup.compat);
            }
        }
        self
    }

    /// Refuses stacks too far apart for DE-ICM, in plain words, where the hand is valued with it. `who`: a seat's name for a person, and the
    /// argument it came from.
    pub fn check_stacks(&self, setup: &HandSetup, who: &dyn Fn(usize) -> (String, String)) -> Result<(), String> {
        let model = self.clone().with_method(setup);
        let EquityModel::MttIcm { other_stacks, method, .. } = &model else { return Ok(()) };
        if !method.is_de() {
            return Ok(());
        }
        let seats: Vec<usize> = (0..setup.stacks.len()).filter(|&i| setup.stacks[i] > 0).collect();
        let all: Vec<f64> = seats.iter().map(|&i| setup.grain.chips(setup.stacks[i])).chain(other_stacks.iter().map(|&s| setup.grain.outer(s))).collect();
        let Some((at, together)) = crate::mtt_de::too_small(&all, LARGEST) else { return Ok(()) };
        let (name, field) = match seats.get(at) {
            Some(&seat) => who(seat),
            None => (format!("Player {} at the other tables", at - seats.len() + 1), "equity.other_stacks".into()),
        };
        Err(theta_runtime::fault::said::stacks_too_far_apart(&name, all[at], all.len().min(LARGEST), together, &field).into())
    }

    /// Equity of each player for the given stacks at the start of a hand.
    /// `grain`: what they are counted in, for the words of a refusal.
    fn value(&self, stacks: &[i64], bounty: Option<&Bounty>, grain: Grain) -> Result<Vec<f64>, String> {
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
                debug_assert!(*method != MttMethod::Auto, "decided by with_method");
                let chips = equity::to_chips(stacks);
                let mut out = match method {
                    // (A hand that starts so is refused before, by [`Self::check_stacks`]: here an end leaves somebody next to nothing.)
                    m if m.is_de() && crate::mtt_de::too_far_apart(&chips, other_stacks) => {
                        let all: Vec<f64> = chips.iter().chain(other_stacks).copied().collect();
                        let (at, together) = crate::mtt_de::too_small(&all, LARGEST).unwrap_or_default();
                        return Err(theta_runtime::fault::said::stacks_too_far_apart("At one end of the hand a player", grain.outer(all[at]), all.len().min(LARGEST), grain.outer(together), "stacks").into());
                    }
                    m if m.is_de() => crate::mtt_de::equities(payouts, &chips, other_stacks)?,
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

    /// [`Self::value`] of the continuation model for a next hand that may have a dead small blind; the others value stacks alone.
    fn next_value(&self, stacks: &[i64], dead_sb: bool, grain: Grain) -> Result<Vec<f64>, String> {
        if let (true, EquityModel::Continuation { table, .. }) = (dead_sb, self) {
            let threads = crate::resources::threads_for(crate::tuning::Workload::Nash);
            if let Some(values) = table.0.as_ref().map(|t| t.value_dead(stacks, threads)).transpose()?.flatten() {
                return Ok(values);
            }
        }
        self.value(stacks, None, grain)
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
            ensure!(other_stacks.iter().all(|&s| s > 0.0), "{}", theta_runtime::fault::said::other_stacks("equity.other_stacks").text("stacks at the other tables must be positive"));
        }
        if let EquityModel::Fgs { depth, depth_3way, next_level, .. } = self {
            // HRC's depth rules give 0 to 20 (0: the end states are valued by ICM directly).
            ensure!((0..=20).contains(depth), "{}", theta_runtime::fault::said::fgs_depth().text("the FGS depth must be between 0 and 20"));
            ensure!(*depth_3way <= 20, "{}", theta_runtime::fault::said::fgs_depth().text("the FGS depth after an all-in of three or more (depth_3way) must be between 0 and 20"));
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
}

impl Valuation {
    pub fn new(mut model: EquityModel, setup: &HandSetup) -> Result<Self, String> {
        model.validate(setup)?;
        model = model.with_method(setup);
        model.check_stacks(setup, &|seat| (format!("Seat {}", seat + 1), format!("stacks.{seat}")))?;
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
        Ok(Valuation { model, fgs })
    }

    /// Where FGS's future hands were solved, for the answer's `run.fgs` ([`fgs::gpu::Run::block`]).
    pub fn fgs_device(&self) -> Option<serde_json::Value> {
        self.fgs.as_ref()?.device_block()
    }

    /// FGS's values of the next hands, for a file ([`fgs::known`]).
    pub fn next_hands(&self) -> Option<fgs::known::Known> {
        self.fgs.as_ref()?.known()
    }

    /// How many future hands FGS has simulated for this hand (0 where all of them were known).
    pub fn simulated(&self) -> usize {
        self.fgs.as_ref().map_or(0, |f| f.simulated())
    }

    /// Equity of each player before the hand.
    pub fn start(&self, setup: &HandSetup) -> Result<Vec<f64>, String> {
        match &self.fgs {
            // HRC reports the value of these stacks one hand on (`lc.a()`), not of the hand being solved.
            Some(fgs) => fgs.value(&setup.stacks, setup.skip_sb, 1, self.model.bounty()),
            None if setup.skip_sb && matches!(self.model, EquityModel::Continuation { .. }) => self.model.next_value(&setup.stacks, true, setup.grain),
            None => self.model.value(&setup.stacks, self.model.bounty(), setup.grain),
        }
    }

    /// Equity of each player once the hand has ended in `end`: prizes and
    /// bounties won in this hand plus the value of the stacks next hand.
    pub fn end(&self, setup: &HandSetup, end: &EndState) -> Result<Vec<f64>, String> {
        let bounty = self.model.bounty();
        let payouts = match &self.model {
            EquityModel::ChipEv { .. } => return self.model.value(&end.stacks, None, setup.grain),
            EquityModel::Fgs { .. } => return self.fgs.as_ref().expect("FGS calculator").end(setup, 0, end, bounty),
            EquityModel::Continuation { payouts, .. } => {
                return settle_hand(payouts, setup, end, None, true, &mut |next, _| self.model.next_value(&next.stacks, next.skip_sb, setup.grain));
            }
            EquityModel::Icm { payouts, .. } => &payouts[..],
            EquityModel::Milestone { seats, seat_value, extra, .. } => {
                let payouts = crate::satellite::payouts(*seats, *seat_value, extra);
                return settle_hand(&payouts, setup, end, None, false, &mut |next, _| self.model.value(&next.stacks, None, setup.grain));
            }
            // The players at the other tables are assumed to outlast anyone busting here.
            EquityModel::MttIcm { payouts, other_stacks, .. } => payouts.get(other_stacks.len()..).unwrap_or(&[]),
        };
        settle_hand(payouts, setup, end, bounty, false, &mut |next, bounty| self.model.value(&next.stacks, bounty, setup.grain))
    }
}

impl Valuation {
    /// [`Self::end`] of each of `ends`, the same numbers to the last bit. Under ICM
    /// ([`equity::icm_many`]) and MTT ICM computed by DE-ICM ([`crate::mtt_de::equities_many`]) the
    /// tables are valued side by side; otherwise one after the other.
    pub fn end_many(&self, setup: &HandSetup, ends: &[EndState]) -> Vec<Result<Vec<f64>, String>> {
        if let EquityModel::Icm { payouts, bounty } = &self.model {
            if ends.len() > 1 && !classic_ends() {
                let started: Vec<_> = ends.iter().map(|end| settle_start(payouts, setup, end, bounty.as_ref(), false)).collect();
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
            if method.is_de() && ends.len() > 1 && !classic_ends() {
                let bounty = self.model.bounty();
                let tail = payouts.get(other_stacks.len()..).unwrap_or(&[]);
                let started: Vec<_> = ends.iter().map(|end| settle_start(tail, setup, end, bounty, false)).collect();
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
    theta_runtime::environment::ENDS.get() == Some(theta_runtime::environment::Way::Classic)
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
    /// The first child gets the player's whole reach and stands for "everything not going to the others". Right for a
    /// fold: what the player holds no longer matters. A check as the first action (no fold beside it: check nodes
    /// `plain`) goes on with the player's hands, so outside HRC mode it carries the hands that check, like any action.
    rest_first: bool,
    /// The bunching effect: how the players who folded before this decision move its actions' shares ([`tilt`]).
    tilt: Option<Arc<tilt::Tilt>>,
}

impl Decision {
    /// The first child whose reach follows the strategy.
    fn first_moved(&self) -> usize {
        usize::from(self.rest_first)
    }

    /// The node's value from its children's: [`combine_totals`], or their weights added up without a first child that
    /// stands for the rest.
    fn combine_totals(&self, children: &[WeightedEv]) -> Result<WeightedEv, String> {
        let plain = if self.rest_first {
            combine_totals(children)?
        } else {
            let (sum, weight) = sum_totals(children);
            if weight > EPS { WeightedEv { ev: sum / weight, weight } } else { WeightedEv::NONE }
        };
        Ok(match &self.tilt {
            Some(t) => t.total(children, self.rest_first, plain),
            None => plain,
        })
    }
}

#[derive(Debug, Clone)]
pub struct End {
    pub kind: EndKind,
    /// The street the hand is on when it ends, those dealt without a decision counted.
    pub street: u8,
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
    /// The bunching effect on three-way showdowns with folders: what is added to the plain table's outcomes ([`three_way`]).
    shift: Option<Box<three_way::EndShift>>,
}

/// A two-way showdown's bunching effect: who folded on the way, and the matchup table their fold
/// ranges give (from the strategies as they were at the last refresh, [`Solver::refresh_bunching`]). The table
/// says whom a class meets here and what the board brings. How often it gets here is the plain tables' (`weight`,
/// `total`): what the folders do to that is the decisions' matter ([`tilt`]).
#[derive(Debug, Clone)]
struct EndBunch {
    /// Each player who folded on the path and is not in the showdown: `(decision node, child)` of every
    /// action of theirs on the path, the fold last ([`Folders`]).
    folders: Folders,
    /// The folders' fold ranges the table was built from.
    folds: Vec<Hands>,
    /// [`bunch::two_way`]: `(a * N + b) * 3 + outcome`, from class `a`'s side.
    table: Arc<Vec<f64>>,
    /// The table without folders.
    plain: &'static [f64],
    /// How often each class of each player gets here by the plain table, and the hand (zero and unused where three
    /// players put chips in: [`Triple`] has them).
    weight: [Hands; 2],
    total: f64,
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
        ensure!((-BROKEN..=1.0 + BROKEN).contains(&v), "hand weight out of range: {v}");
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
    // A free check is never taken away, except as HRC does (it folds the big blind behind a full pot of short all-ins).
    let hrc = st.compat.is_hrc();
    if !st.has_acted(a) && committed_players >= max_active && (hrc || !pos.can_check()) {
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
        // A flat needs room for another player in the pot, and the rules' consent. A call all-in for no more than the
        // blinds needs the room too: whoever may check behind it (the big blind) is in the pot already.
        let in_pot = (0..n).filter(|&i| st.is_all_in(i) || st.has_acted(i) || st.bets[i] == st.max_bet()).count();
        let room = st.has_acted(a) || st.raises > 1 || in_pot < max_active;
        let allowed = if flat {
            room && if preflop { rules.can_flat(pos) } else { postflop.can_flat(pos) }
        } else {
            room || hrc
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

/// The position after the actions of a node of a given tree, which end the hand on the street `ends_on` where the tree says it ([`crate::mc::TreeNode`]):
/// the streets nobody acts on are dealt here. (Until 2026-12-29 a hand checked down after the big blind's fold of a free check stayed before the flop when
/// its file was opened: not raked, where a hand without a flop is not.)
pub(crate) fn follow<'a>(from: &Position<'a>, node: &crate::mc::TreeNode) -> Result<Position<'a>, String> {
    let mut pos = from.clone();
    for &action in &node.actions {
        pos = pos.replay(action)?;
    }
    let Some(street) = node.ends_on.filter(|_| node.children.is_empty()) else { return Ok(pos) };
    ensure!((pos.state.street..=3).contains(&street), "the tree ends after [{}] on street {street}, which was over by then", format_path(&pos.actions));
    while pos.state.street < street && pos.actor.is_none() {
        pos = pos.next_street();
    }
    Ok(pos)
}

/// Plays the hand out with no more betting: whoever is to act checks, or
/// folds if a bet is open, down to the river.
fn check_down(mut pos: Position) -> Position {
    loop {
        while let Some(a) = pos.actor {
            // A player all-in (a short straddle) has no fold to make; HRC folds them.
            let stays = pos.state.is_all_in(a) && !pos.state.compat.is_hrc();
            pos = if pos.can_check() { pos.check() } else if stays { pos.call() } else { pos.fold() };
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
/// so the result does not depend on the number of threads. Fails once the work of this thread is asked to stop
/// ([`crate::interrupt`]: only while there is no result yet).
fn run_tasks(tasks: &mut [Task], table: &preflop3::Table, compat: Compat) -> Result<(), theta_runtime::error::Error> {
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
    let stop = crate::interrupt::flag();
    let stopped = || stop.as_ref().is_some_and(|f| f.load(Ordering::Relaxed));
    if threads <= 1 {
        work.iter_mut().take_while(|_| !stopped()).for_each(|w| w.run(table, compat));
        return Ok(crate::interrupt::check()?);
    }
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Work>> = work.into_iter().map(Mutex::new).collect();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                crate::resources::as_worker(|| while !stopped() {
                    let Some(slot) = slots.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
                    slot.lock().unwrap().run(table, compat);
                })
            });
        }
    });
    Ok(crate::interrupt::check()?)
}

impl End {
    fn outcomes(&self) -> usize {
        self.states.len()
    }

    /// The node's weight and those of its outcomes are kept apart, each a running sum of every iteration's changes, so
    /// their roundings drift apart. HRC gives the hand up at 1e-12, which a long CFR+ run on a hand near all-in reaches;
    /// here the weight is then taken from the outcomes again, and only a real difference is an error.
    fn check_totals(&mut self) -> Result<(), String> {
        ensure!((-BROKEN..=1.0 + BROKEN).contains(&self.total), "end node frequency out of range: {}", self.total);
        let sum: f64 = self.outcome_total.iter().sum();
        let apart = (sum - self.total).abs();
        ensure!(apart <= BROKEN, "end node frequency {} does not match outcomes {sum}", self.total);
        if apart > EPS {
            self.total = sum;
        }
        Ok(())
    }

    fn add_reach(&mut self, local: usize, delta: &[f64]) -> Result<(), String> {
        self.total_changed();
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
        if let Some(b) = self.bunch.as_mut().filter(|_| self.triple.is_none()) {
            b.add_plain(local, delta, &self.reach[1 - local]);
        }
        self.add_two_way(local, delta, compat)
    }

    /// [`Self::update_two_way`] without the plain weights of a bunched showdown.
    fn add_two_way(&mut self, local: usize, delta: &[f64], compat: Compat) -> Result<(), String> {
        let other = 1 - local;
        // The bunching effect: the folders' table.
        let bunched = self.bunch.as_ref().map(|b| b.table.clone());
        let results: &[f64] = match &bunched {
            Some(table) => table,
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
            for k in 0..3 {
                let v = against[o][map[k]];
                self.table[other][o * 3 + k] += v;
                let change = reach * v;
                self.outcome_total[k] += change;
                self.total += change;
            }
        }
        self.check_totals()
    }

    /// Recomputes a two-way showdown's tables and totals from its players' reach (after its
    /// bunching table changed; the plain weights do not depend on it).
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
        self.add_two_way(1, &reach1, compat)?;
        self.add_two_way(0, &reach0, compat)
    }

    /// How often the hand ends here (by the plain tables, whatever the folders).
    fn weight(&self) -> f64 {
        match (&self.triple, &self.bunch) {
            (Some(t), _) => t.total,
            (None, Some(b)) => b.total,
            (None, None) => self.total,
        }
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
        self.total_changed();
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
        let weight = self.weight();
        match self.kind {
            EndKind::Uncontested | EndKind::UncontestedPair | EndKind::UncontestedTriple => {
                WeightedEv { ev: self.equity[player][0], weight }
            }
            EndKind::Showdown2 | EndKind::Showdown3 => {
                if let Some(share) = self.shifted_total() {
                    return WeightedEv { ev: share.iter().zip(&self.equity[player]).map(|(s, e)| s * e).sum(), weight };
                }
                let ev = |outcomes: &[f64], total: f64| outcomes.iter().zip(&self.equity[player]).map(|(o, e)| o * e).sum::<f64>() / total;
                let ev = self.blocked_outcomes().map_or_else(|| ev(&self.outcome_total, self.total), |(outcomes, total)| ev(&outcomes, total));
                WeightedEv { ev, weight }
            }
        }
    }

    /// EVs of `player` per class (`rp.a(int,int)` / `rl.a(int,int)` / `rq.a(int,int)`
    /// with both arguments equal). `local` is the player's index in the node.
    fn hand_evs(&self, player: usize, local: Option<usize>) -> HandEvs {
        self.hand_evs_cross(player, player, local)
    }

    /// [`Self::hand_evs`] with the EV of one player and the hands of another (`m2310_a(player, of)` of the end node
    /// classes); `local` is the position of `of` among the node's players.
    fn hand_evs_cross(&self, player: usize, of: usize, local: Option<usize>) -> HandEvs {
        let constant = |weight: Hands| {
            let ev = weight.iter().map(|&w| if w < EPS { f64::NAN } else { self.equity[player][0] }).collect();
            HandEvs { ev, weight, kind: 3 }
        };
        match (self.kind, local) {
            (EndKind::UncontestedTriple, _) => {
                let triple = self.triple.as_ref().expect("triple node without triple");
                if triple.players.contains(&of) {
                    constant(triple.weights(of))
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
                        let reached = self.total > EPS || self.blocked_outcomes().is_some();
                        let ev = if reached { self.ev(player).ev } else { f64::NAN };
                        HandEvs::uniform(vec![ev; N], if reached { self.weight() } else { 0.0 })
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
                                if self.shift.is_some() {
                                    ev[h] += self.shifted(local, h, equity);
                                }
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
                    evs.weight = triple.weights(of);
                    evs.kind = 3;
                }
                if let (Some(b), Some(local)) = (&self.bunch, local) {
                    // With the bunching effect: whom the class meets by the folders' table, how often by the plain ones.
                    if self.triple.is_none() {
                        evs.weight = b.weight[local].iter().map(|&w| if w > EPS { w } else { 0.0 }).collect();
                    }
                    self.fill_blocked(local, &self.equity[player], &mut evs);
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
    /// The seed of the call that made the hand, for a later step that goes over to CFR+ without naming one. (What CFR+ draws from now is in its own state.)
    pub seed: u64,
    /// What the hand's files say beside the game and its numbers: its id, the machines it was solved on.
    pub notes: theta_runtime::file_notes::Notes,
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
    /// Flushes sparser than the density threshold ([`crate::nash_gpu::GPU_MIN_WORK`]) run on the CPU: how many did,
    /// and the threshold (`min_work` + `work_per_task` per task, in [`crate::nash_gpu::flush_ops`]).
    pub cpu_flushes: u64,
    pub min_work: u64,
    pub work_per_task: u64,
}

/// How far the children of a node may outweigh it, for one hand class, before [`combine_for_other_player`]
/// reports broken bookkeeping.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outweigh {
    /// HRC's check: not at all (1e-9 absolute; negative weights fail too).
    Strict,
    /// [`Self::Strict`], except for a player who acts after some of the children only: a child where they never put chips in
    /// counts all their classes alike and the node does not, so a class that blocks can be outweighed. For reading a node of a
    /// solve with the bunching effect; the solve itself never asks for such a player.
    Known,
    /// No check (best responses, as HRC).
    Off,
}

/// How far a folder's fold frequency (any class) may move before the bunching tables of its showdowns are
/// rebuilt ([`Solver::refresh_bunching`]). The effect is a few per cent of equity, so a range 0.2 % off moves
/// it by a few parts in 100,000; rebuilding only then skips most late iterations.
const BUNCHING_REFRESH: f64 = 0.002;

/// A bunched end's folders: for each player who folded on the way to it, `(decision node, child index)` of each
/// of their actions on the way, in order (the fold last). A folder's range is the product of those actions'
/// frequencies: the fold frequency alone for a player whose only action was the fold, the raise (or call)
/// frequency times the fold frequency for a third player who put chips in and then folded.
type Folders = Vec<Vec<(usize, usize)>>;
/// The first child holds everything not going to the other children
/// (`qY.b(int,int,boolean)` and the same code in `qY.a(boolean[])`).
///
/// `rest_first` false ([`Decision`]): the children's weights simply add up.
///
/// `tilt`: the bunching effect on the actions' shares. The weights returned are the plain tables' all the same.
fn combine_for_other_player(
    children: &[&HandEvs],
    rest_first: bool,
    check: Outweigh,
    path: &str,
    tilt: Option<&tilt::Tilt>,
) -> Result<HandEvs, String> {
    let first = children[0];
    let check = match check {
        Outweigh::Known if children.iter().any(|c| c.kind < first.kind) => Outweigh::Off,
        Outweigh::Known => Outweigh::Strict,
        check => check,
    };
    let mut ev = vec![0.0; N];
    let mut weight = vec![0.0; N];
    for child in &children[usize::from(rest_first)..] {
        for h in 0..N {
            if child.weight[h] > EPS {
                ev[h] += child.ev[h] * child.weight[h];
                weight[h] += child.weight[h];
            }
        }
    }
    for h in 0..if rest_first { N } else { 0 } {
        let excess = weight[h] - first.weight[h];
        if excess > 0.0 {
            let negative = weight[h] < -BROKEN || first.weight[h] < -BROKEN;
            let broken = match check {
                Outweigh::Strict => excess > 1e-9 || negative,
                Outweigh::Known | Outweigh::Off => false,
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
    if let Some(t) = tilt {
        t.classes(children, rest_first, &mut ev);
    }
    Ok(HandEvs { ev, weight, kind: first.kind })
}

/// The sum of the children's values by weight, and of their weights.
fn sum_totals(children: &[WeightedEv]) -> (f64, f64) {
    let (mut sum, mut weight) = (0.0, 0.0);
    for child in children {
        if child.weight > EPS && !child.ev.is_nan() {
            sum += child.ev * child.weight;
            weight += child.weight;
        }
    }
    (sum, weight)
}

/// `qY.a(qW[])`.
fn combine_totals(children: &[WeightedEv]) -> Result<WeightedEv, String> {
    let first = children[0];
    let (mut sum, mut weight) = sum_totals(&children[1..]);
    let excess = weight - first.weight;
    if excess > 0.0 {
        ensure!(
            !(excess > 1e-5 || weight < -BROKEN || first.weight < -BROKEN),
            "children outweigh the node: {weight} > {}",
            first.weight
        );
    } else {
        sum += first.ev * (first.weight - weight);
        weight = first.weight;
    }
    Ok(if weight > EPS {
        WeightedEv {
            ev: sum / weight,
            weight,
        }
    } else {
        WeightedEv::NONE
    })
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
        ensure!((2..=3).contains(&max_active), "max_active must be 2 or 3");
        let valuation = Self::checked(&setup, model)?;
        crate::interrupt::phase("tree")?;
        let mut nodes = Vec::new();
        {
            let root = settle(Position::new(&setup), &PostflopRules::Off);
            ensure!(root.actor.is_some(), "{}", theta_runtime::fault::said::no_decision().text("nobody has a decision in this hand"));
            // A size setting that is null where a decision needs it: HRC's script throws and so no tree.
            crate::tree::take_error();
            let defer = EndSet::wanted(&valuation);
            let built = build(&mut nodes, &root, None, 0, &setup, &valuation, true, &Source::Rules { rules, check: &check, max_active }, defer);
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
        let kind = if matches!(rules, TreeRules::PushFold) { crate::nash_gpu::TreeKind::PushFold } else { crate::nash_gpu::TreeKind::Raise };
        let mut solver = Self::on(setup, valuation, nodes, algorithm, kind);
        let ones: Vec<Hands> = vec![vec![1.0; N]; solver.setup.players()];
        solver.initialise(0, &ones)?;
        Ok(solver)
    }

    /// What the ends of the hand are valued by, of a table the engine can play.
    fn checked(setup: &HandSetup, model: EquityModel) -> Result<Valuation, String> {
        ensure!((2..=10).contains(&setup.players()), "{}", theta_runtime::fault::said::players().text("between 2 and 10 players are supported"));
        ensure!(setup.stacks.iter().all(|&s| s > 0), "{}", theta_runtime::fault::said::seat_stacks().text("stacks must be positive"));
        ensure!(setup.big_blind > 0 && setup.small_blind >= 0 && setup.ante >= 0, "{}", crate::faults::blinds(setup.big_blind as f64, setup.small_blind as f64).text("blinds must be positive"));
        Valuation::new(model, setup)
    }

    /// The solver on a tree, before anything is in it.
    fn on(setup: HandSetup, valuation: Valuation, nodes: Vec<Node>, algorithm: AlgorithmKind, tree_kind: crate::nash_gpu::TreeKind) -> Self {
        Solver {
            setup,
            valuation,
            nodes,
            algorithm: Algorithm::new(algorithm),
            tasks: Vec::new(),
            iterations: 0,
            rnr: None,
            note: None,
            seed: 1,
            notes: Default::default(),
            gpu: None,
            run_device: None,
            bunching: Bunching::None,
            algorithm_kind: algorithm,
            tree_kind,
        }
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
        while let Some((above, position)) = self.nodes[at].parent {
            // The first action of a decision passes its player's reach on as it is ([`Self::update`]: no change), so
            // nothing would ever bring in a player who only took first actions: they start with every hand.
            if let Some(chosen) = self.nodes[at].edge.first().filter(|_| position != 0) {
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
                // Nobody chose to put chips in yet, but a player whose first action is a check (no fold beside it) comes
                // here with the hands the parent has.
                EndKind::UncontestedPair | EndKind::UncontestedTriple if compat.is_hrc() => {}
                EndKind::UncontestedPair => {
                    for local in 0..2 {
                        end.update_uncontested_pair(local, &reach[node.players[local]].clone(), compat);
                    }
                }
                EndKind::UncontestedTriple => {
                    let triple = end.triple.as_mut().expect("triple node without triple");
                    for local in 0..3 {
                        let start = &reach[triple.players[local]];
                        if start.iter().any(|&x| x != 0.0) {
                            triple.update(local, start, compat)?;
                        }
                    }
                }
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
                    if let Some(triple) = end.triple.as_mut().filter(|_| !compat.is_hrc()) {
                        // The third player, who folded on the way: nothing, unless they only took first actions.
                        for local in 0..3 {
                            let player = triple.players[local];
                            if !node.players.contains(&player) && reach[player].iter().any(|&x| x != 0.0) {
                                triple.update(local, &reach[player], compat)?;
                            }
                        }
                    }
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
            crate::interrupt::check()?;
            self.refresh_bunching()?;
            self.compute_evs(0, &vec![false; slots])?;
            self.update(0, &vec![None; reach_slots])?;
            self.algorithm.advance();
            self.flush()?;
            self.iterations += 1;
        }
        // What is read from the solver now goes with the strategies it has now; the next iteration finds nothing to redo.
        self.refresh_bunching()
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
        let NodeKind::Decision(d) = &mut self.nodes[index].kind else { unreachable!() };
        d.child_evs = results.iter().map(|r| r[actor].clone()).collect();
        if let (Some(s), Some(r)) = (free, d.rnr.as_mut()) {
            r.free_evs = results.iter().map(|x| x[s].clone()).collect();
        }
        let NodeKind::Decision(d) = &self.nodes[index].kind else { unreachable!() };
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
                combine_for_other_player(&evs, d.rest_first, Outweigh::Strict, &path, d.tilt.as_deref())?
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
                                    if i == 0 && d.rest_first {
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

    /// Computes and applies the deferred three-way updates (`rd.a()`).
    fn flush(&mut self) -> Result<(), String> {
        if self.tasks.is_empty() {
            return Ok(());
        }
        let mut tasks = std::mem::take(&mut self.tasks);
        let table = preflop3::table(self.setup.compat)?;
        if !self.flush_on_gpu(&mut tasks)? {
            run_tasks(&mut tasks, table, self.setup.compat)?;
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
            evs.push(self.hand_evs(child, player, best_response && !(d.actor == player && i == 0 && d.rest_first))?);
        }
        let refs: Vec<&HandEvs> = evs.iter().collect();
        if d.actor != player {
            let check = if best_response { Outweigh::Off } else { self.reading_check() };
            return combine_for_other_player(&refs, d.rest_first, check, &node.path_string(), d.tilt.as_deref());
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
                    if best == usize::MAX || better(refs[i].ev[h], refs[best].ev[h]) {
                        best = i;
                    }
                } else if d.strategy[i][h] != 0.0 {
                    locked_share += d.strategy[i][h];
                    ev[h] += d.strategy[i][h] * refs[i].ev[h];
                }
            }
            if best != usize::MAX && locked_share < 1.0 {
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
                d.combine_totals(&children?)
            }
        }
    }

    /// EV of `player` if they switched to a best response (`qZ.a(int,int)`).
    fn best_response_ev(&self, index: usize, player: usize) -> Result<WeightedEv, String> {
        match &self.nodes[index].kind {
            NodeKind::End(end) => Ok(end.ev(player)),
            NodeKind::Decision(d) if d.actor == player => {
                let (mut best, mut now) = (self.hand_evs(index, player, true)?, self.hand_evs(index, player, false)?);
                self.arrive(index, player, &mut [&mut best, &mut now]);
                let gain = best.total().ev - now.total().ev;
                let base = self.total_ev(index, player)?;
                Ok(WeightedEv { ev: base.ev + gain, weight: base.weight })
            }
            NodeKind::Decision(d) => {
                let children: Result<Vec<WeightedEv>, String> =
                    d.children.iter().map(|&c| self.best_response_ev(c, player)).collect();
                d.combine_totals(&children?)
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
        for i in d.first_moved()..n {
            let delta: Hands = (0..N).map(|h| adj[i][h] * reach[h]).collect();
            self.push_reach(children[i], actor, &delta)?;
        }
        self.strategies_set();
        self.refresh_tilts(node)?;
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
                    bytes += d.regrets.as_ref().map_or(0, hands) + d.tilt.as_ref().map_or(0, |t| t.bytes());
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
                    bytes += e.shift.as_ref().map_or(0, |s| s.bytes());
                    if let Some(b) = &e.bunch {
                        bytes += (b.table.capacity() + b.weight[0].capacity() + b.weight[1].capacity()) * 8 + hands(&b.folds) + b.folders.iter().map(|f| f.capacity() * 16 + 24).sum::<usize>();
                    }
                }
            }
        }
        bytes
    }

    /// Number of distinct end states, as HRC counts them.
    pub fn end_state_count(&self) -> usize {
        let states: HashSet<&EndState> =
            self.nodes.iter().filter_map(Node::end).flat_map(|e| e.states.iter()).collect();
        states.len()
    }
}

/// Whether an action worth `a` beats one worth `b`; an action no hand of the others ever meets has no value (NaN) and
/// loses to any that has.
fn better(a: f64, b: f64) -> bool {
    a > b || (b.is_nan() && !a.is_nan())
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

/// What a tree is built from: rules, or the tree itself and the node to go on from (a file's, [`Solver::from_tree`]).
enum Source<'a> {
    Rules { rules: &'a TreeRules, check: &'a CheckRules, max_active: usize },
    Given(&'a [crate::mc::TreeNode], usize),
}

#[allow(clippy::too_many_arguments)]
fn build(
    nodes: &mut Vec<Node>,
    pos: &Position,
    parent: Option<(usize, usize)>,
    parent_actions: usize,
    setup: &HandSetup,
    valuation: &Valuation,
    fold_when_checking: bool,
    source: &Source,
    defer: bool,
) -> Result<usize, String> {
    ensure!(nodes.len() <= 200_000, "the tree has more than 200000 nodes; use fewer raise sizes");
    if nodes.len() % 64 == 0 {
        crate::interrupt::check()?;
    }
    let edge = pos.actions[parent_actions..].to_vec();
    let path = pos.actions.clone();
    // Each with its own place in a given tree.
    let (kids, places) = match source {
        Source::Rules { rules, check, max_active } => (children(pos, *max_active, fold_when_checking, rules, &PostflopRules::Off, check), None),
        Source::Given(tree, id) => {
            let of = &tree[*id].children;
            ensure!(of.is_empty() == pos.actor.is_none(), "the tree does not end where the hand does, after {}", format_path(&path));
            ensure!(pos.actor.is_none() || pos.state.street == 0, "the tree has a decision after the flop");
            let kids = of.iter().map(|&c| Ok((follow(pos, &tree[c])?, true))).collect::<Result<Vec<_>, String>>()?;
            ensure!(kids.iter().all(|k| k.0.actions.len() > pos.actions.len()), "a node of the tree follows no action");
            (kids, Some(of))
        }
    };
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
                    "{}: a hand ending with {} players left after {} put chips in is not supported; the Monte Carlo engine plays it",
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
                street: st.street,
                states,
                equity,
                total: 0.0,
                reach: vec![vec![0.0; N]; players.len()],
                table,
                outcome_total: if showdown { vec![0.0; k] } else { Vec::new() },
                triple,
                bunch: None,
                shift: None,
            }),
            players,
        });
        return Ok(index);
    }
    let mut strategy = vec![vec![0.0; N]; kids.len()];
    strategy[0] = vec![1.0; N];
    let checks = kids[0].0.actions[pos.actions.len()].kind == ActionKind::Check;
    let rest_first = !checks || kids.len() == 1 || setup.compat.is_hrc();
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
            rest_first,
            tilt: None,
        }),
    });
    let mut child_indices = Vec::with_capacity(kids.len());
    for (position, (kid, flag)) in kids.iter().enumerate() {
        let parent = Some((index, position));
        let below = match (source, places) {
            (Source::Given(tree, _), Some(of)) => Some(Source::Given(tree, of[position])),
            _ => None,
        };
        child_indices.push(build(nodes, kid, parent, pos.actions.len(), setup, valuation, *flag, below.as_ref().unwrap_or(source), defer)?);
    }
    let NodeKind::Decision(d) = &mut nodes[index].kind else { unreachable!() };
    d.children = child_indices;
    Ok(index)
}

#[cfg(test)]
mod kernel_tests;

#[cfg(test)]
mod bunching_tests;

#[cfg(test)]
mod end_words_tests {
    use super::*;

    /// A player left with next to nothing at an end is told in the caller's chips, however finely the hand is counted.
    #[test]
    fn an_end_with_a_stack_too_small_is_said_in_chips() {
        for grain in [Grain::of_times(1).unwrap(), Grain::of_times(100).unwrap()] {
            let one = grain.per_chip();
            let setup = HandSetup::new(vec![2_000_000 * one; 2], one, one / 2, 0).with_compat(Compat::Fixed).with_grain(grain);
            let model = EquityModel::MttIcm { payouts: vec![3.0, 2.0, 1.0], other_stacks: vec![grain.inner(8e7); 30], bounty: None, other_bounty: 0.0, method: MttMethod::De };
            let v = Valuation::new(model, &setup).unwrap();
            // A twentieth of a chip against ten stacks of 800 million together.
            let left = one / 20;
            let end = EndState { stacks: vec![left, 4_000_000 * one - left], split: false, busted_by: vec![None; 2], contestants: 2 };
            let e = v.end(&setup, &end).unwrap_err();
            assert!(e.contains("has 0.05 chips and the ten largest stacks have 800,000,000 together"), "{one}: {e}");
        }
    }
}
