//! Equity realization for the Monte Carlo preflop solver, from exact postflop solves (was the crate
//! theta-realize; merged here in refactor phase 2).
//!
//! theta's Monte Carlo solver ([`crate::mc`]) can play after the flop with a card abstraction and
//! simple bet rules. This module replaces that with exact postflop solving, the way equity
//! realization ("EQR") preflop models work:
//!
//! 1. The preflop tree is built without betting after the flop: a pot that sees a flop is a
//!    showdown on the dealt board ("check-down").
//! 2. For each end of the tree where two players see a flop with chips behind ([`spots`]), the
//!    ranges that reach it are read from the current preflop solution, and the spot is solved
//!    exactly on a weighted set of flops ([`flops`]) with a small bet tree ([`Bets`]). The flop
//!    solves are not done here: the caller gives a [`FlopSolver`] (theta-api passes
//!    theta-postflop's `realize::solve_flop_evs`; preflop and postflop meet only in theta-api).
//! 3. Each hand class's postflop EV minus its check-down EV, as a share of the pot, becomes the
//!    end's table ([`crate::mc::realization`]); the solver adds it to the showdown value
//!    of every deal that ends there. The realization factor of a class is
//!    `R = postflop EV / check-down EV`; `R = 1` everywhere reproduces the check-down model.
//! 4. The preflop solve runs again with the tables; the tables are computed again from the new
//!    ranges, for a given number of rounds (theta-api's `nash` with `postflop: realization`).
//!
//! Ends reached less often than `min_frequency`, and ends with three or more players who see a flop
//! with chips behind, take the frequency-weighted mean table of the solved 2-way ends of the same
//! kind: out of position (not last to act after the flop) or last to act, and stack-to-pot class
//! (documented fallback: theta-multiway's 3-way flop trees are too large to solve per preflop spot
//! in this budget). Without any solved end of that kind, the end keeps the check-down value.
//! With `leafnet3` (opt-in, chip EV) three-way ends are valued by the three-player leaf net ([`leafnet3`]) instead.

pub mod leafnet;
pub mod leafnet3;

use crate::betting::{Compat, Position};
use crate::hands::{class_name, combos, NUM_CLASSES};
use crate::mc::realization::{EndRealization, Realization};
use crate::mc::{McSolver, NodeKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use theta_runtime::gains::{Rule, Target};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The 44 strategically distinct flop classes with their numbers of flops (they add up to 22,100),
/// the set used for theta's referee runs (`results/referee_bb_vs_co_20bb/flops44.json`).
pub const FLOPS44: [(&str, u32); 44] = [
    ("AcTc6d", 1944), ("Kc9d5c", 1764), ("Qc8d6c", 1404), ("AcTd6h", 1296), ("Kc9d5h", 1176), ("Jc7c6d", 1080),
    ("8c5c4d", 1008), ("9c5c4d", 1008), ("Qc8d6h", 936), ("Tc7c2d", 792), ("Jc7d6h", 720), ("9c5d5h", 672),
    ("9c5c5d", 672), ("8c5d4h", 672), ("9c5d4h", 672), ("Tc7d2h", 528), ("Ac5c4d", 432), ("AcKdKh", 288),
    ("AcKcKd", 288), ("Ac5d4h", 288), ("KcQdQh", 264), ("KcQcQd", 264), ("AcTc6c", 264), ("QcJdJh", 240),
    ("QcJcJd", 240), ("Kc9c5c", 220), ("JcTdTh", 216), ("JcTcTd", 216), ("Jc9c8d", 216), ("KcJcTd", 216),
    ("QcTc9d", 216), ("Tc8c7d", 216), ("Tc9d9h", 192), ("Tc9c9d", 192), ("Qc8c6c", 180), ("Jc9d8h", 144),
    ("KcJdTh", 144), ("QcTd9h", 144), ("Tc8d7h", 144), ("Jc7c6c", 144), ("8c5c4c", 112), ("9c5c4c", 112),
    ("Tc7c2c", 112), ("5c5d5h", 52),
];

/// `n` flops drawn from [`FLOPS44`] in proportion to their weights (systematic sampling): each
/// draw counts once, so a flop drawn twice weighs twice. `n >= 44` gives all 44 with their weights.
pub fn flops(n: usize) -> Vec<(String, f64)> {
    flops_at(n, 0.5)
}

/// The flops of round `round` when the rounds average their tables: systematic draws as in
/// [`flops`] with a start that moves by the golden ratio each round, so that successive rounds
/// see different flops and their average covers the 44 classes (round 1 = [`flops`]).
pub fn flops_for_round(n: usize, round: usize) -> Vec<(String, f64)> {
    let offset = (0.5 + 0.618_033_988_75 * round.saturating_sub(1) as f64).fract();
    flops_at(n, offset)
}

fn flops_at(n: usize, offset: f64) -> Vec<(String, f64)> {
    if n >= FLOPS44.len() {
        return FLOPS44.iter().map(|&(f, w)| (f.to_string(), w as f64)).collect();
    }
    let n = n.max(1);
    let total: f64 = FLOPS44.iter().map(|f| f.1 as f64).sum();
    let mut out: Vec<(String, f64)> = Vec::new();
    let (mut at, mut cum) = (0usize, 0.0);
    for i in 0..n {
        let point = (i as f64 + offset) / n as f64 * total;
        while cum + FLOPS44[at].1 as f64 <= point {
            cum += FLOPS44[at].1 as f64;
            at += 1;
        }
        match out.last_mut() {
            Some(last) if last.0 == FLOPS44[at].0 => last.1 += 1.0,
            _ => out.push((FLOPS44[at].0.to_string(), 1.0)),
        }
    }
    out
}

/// The bet tree of the postflop solves: the same for both players, bets in % of the pot, raises
/// in % of the pot after calling (empty: all-in is the only raise when `allin`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bets {
    #[serde(default = "d_flop")]
    pub flop: Vec<f64>,
    #[serde(default = "d_turn")]
    pub turn: Vec<f64>,
    #[serde(default = "d_river")]
    pub river: Vec<f64>,
    #[serde(default)]
    pub raise: Vec<f64>,
    /// Leads of the player out of position into the previous street's aggressor (turn and river),
    /// % of the pot; empty: the street's bet sizes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub donk: Vec<f64>,
    #[serde(default = "d_true")]
    pub allin: bool,
    /// Bets and raises per street.
    #[serde(default = "d_cap")]
    pub cap: u32,
}

fn d_flop() -> Vec<f64> {
    vec![33.0]
}
fn d_turn() -> Vec<f64> {
    vec![75.0]
}
fn d_river() -> Vec<f64> {
    vec![]
}
fn d_true() -> bool {
    true
}
fn d_max_spots() -> usize {
    16
}
fn d_cap() -> u32 {
    2
}

impl Default for Bets {
    fn default() -> Self {
        Bets { flop: d_flop(), turn: d_turn(), river: d_river(), raise: vec![], donk: vec![], allin: true, cap: d_cap() }
    }
}

/// [`Bets::name`] of the tree every leaf-net label used before labels named theirs (2-way; also today's default).
pub const FIRST_LABEL_TREE: &str = "f33_t75_r-_jam_cap2";

impl Bets {
    /// A short stable name of the bet menu, for records (leaf-net labels carry it as `label_version.tree`): the bets
    /// of flop, turn and river in % of the pot (`f33_t75_r-`: several joined by `+`, `-` none), then `raise` and `donk`
    /// sizes when there are any, `jam` or `nojam`, and the bets and raises per street (`cap2`). The order and repeats
    /// of sizes do not change it. Names are compared as text by other tools: never change how an existing menu is named.
    pub fn name(&self) -> String {
        // No `..`: a new field must be given a place in the name.
        let Bets { flop, turn, river, raise, donk, allin, cap } = self;
        let sizes = |v: &[f64]| -> String {
            let mut v = v.to_vec();
            v.sort_by(f64::total_cmp);
            v.dedup();
            if v.is_empty() { "-".into() } else { v.iter().map(f64::to_string).collect::<Vec<_>>().join("+") }
        };
        let mut s = format!("f{}_t{}_r{}", sizes(flop), sizes(turn), sizes(river));
        if !raise.is_empty() {
            s += &format!("_raise{}", sizes(raise));
        }
        if !donk.is_empty() {
            s += &format!("_donk{}", sizes(donk));
        }
        s + if *allin { "_jam" } else { "_nojam" } + &format!("_cap{cap}")
    }
}

/// How the tables are computed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Flops per spot ([`flops`]).
    pub flops: usize,
    pub bets: Bets,
    /// The smallest bet of the flop solves, big blinds, and with it no-limit's smallest raise. None: neither, as every solve from before the rule
    /// (2026-12-30), whose settings do not name it, under HRC's rules, and in what the leaf nets were taught on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_bet: Option<f64>,
    /// Stop a postflop solve at this exploitability (% of the pot) ...
    pub target_pct: f64,
    /// ... held against this number of a solve for chips (`Rule`); under a tournament model it is the larger gain by either rule. Settings from
    /// before it name none, and those of the mean still do (earlier caches and the recipes of the data mixes stay as they are).
    #[serde(default = "before", skip_serializing_if = "is_before")]
    pub accuracy_of: Rule,
    /// ... or after this many iterations.
    pub max_iterations: u32,
    /// Ends reached in fewer deals than this share are not solved but take the mean table of
    /// their kind.
    pub min_frequency: f64,
    /// Every combo is in a solved range with at least this weight, so that every hand class has
    /// a postflop value (one that never reaches the end barely changes the others' play).
    pub floor: f64,
    /// Each round's table of an end is `(1 - damping) * new + damping * previous round's` (0: the new
    /// one only). Damps the swings between rounds (fictitious-play style averaging).
    #[serde(default)]
    pub damping: f64,
    /// At most this many 2-way ends are solved per round (the most frequent); the others take the
    /// mean table of their kind.
    #[serde(default = "d_max_spots")]
    pub max_spots: usize,
    /// Shrinks each solved table toward a fit on hand features ([`smooth`]): 0 keeps the raw
    /// per-class values, 1 keeps only the fit.
    #[serde(default)]
    pub smooth: f64,
    /// Each round's table of an end is the average of every round's so far, round r weighted r
    /// (fictitious play over the tables; later rounds count more). Overrides `damping`. Each round
    /// then solves a different draw of flops ([`flops_for_round`]), so the average covers more.
    #[serde(default)]
    pub average: bool,
    /// Value the 2-way ends with the learned flop values ([`leafnet`]) instead of solving them:
    /// instant, so every 2-way end is valued (`max_spots` and `min_frequency` do not apply).
    #[serde(default)]
    pub leafnet: bool,
    /// With `leafnet` and plain ICM payouts (no bounties): value the 2-way ends with the ICM
    /// leaf net ([`leafnet::shipped_icm`], fed each end's [`leafnet::icm_features`]) instead of
    /// the chip net. Left out of the settings' JSON when off, so earlier caches stay valid.
    #[serde(default, skip_serializing_if = "is_false")]
    pub leafnet_icm: bool,
    /// Exact solves (not `leafnet`) under a tournament model (ICM, MTT ICM, FGS, bounties, ...):
    /// pay every flop terminal what the solve's own equity model says the stacks after the hand
    /// are worth ([`end_curve`]), instead of chips mapped linearly onto the pot's prize-money swing.
    /// No effect under chip EV. Left out of the settings' JSON when off (earlier caches stay valid).
    #[serde(default, skip_serializing_if = "is_false")]
    pub tournament: bool,
    /// Value the ends where three players see the flop with chips behind with the three-player leaf net
    /// ([`leafnet3`]) instead of the mean tables of the 2-way ends of their kind. Chip EV only (under a tournament
    /// model those ends keep the kind means). Experimental, opt-in; left out of the settings' JSON when off (earlier
    /// caches stay valid).
    #[serde(default, skip_serializing_if = "is_false")]
    pub leafnet3: bool,
}

fn before() -> Rule {
    Rule::BEFORE
}

fn is_before(r: &Rule) -> bool {
    *r == Rule::BEFORE
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// The tournament around a 2-way end for the ICM leaf net: its [`leafnet::icm_features`]
/// (out of position first), from the stacks at the end and the payouts; `None` unless the
/// equity model is plain ICM (no bounties).
pub fn end_icm_features(solver: &McSolver, spot: &Spot) -> Result<Option<[f64; 2]>, String> {
    let crate::nash::EquityModel::Icm { payouts, bounty: None } = &solver.valuation.model else {
        return Ok(None);
    };
    if spot.players.len() != 2 {
        return Ok(None);
    }
    let mut pos = Position::new(&solver.setup);
    for &action in &solver.nodes[spot.node].path {
        pos = pos.replay(action)?;
    }
    let state = &pos.state;
    let seat = |k: usize| spot.players[spot.order[k]];
    let behind = [state.stacks[seat(0)] as f64, state.stacks[seat(1)] as f64];
    let others: Vec<f64> = (0..solver.setup.players()).filter(|p| !spot.players.contains(p)).map(|p| state.stacks[p] as f64).filter(|&s| s > 0.0).collect();
    Ok(Some(leafnet::icm_features(state.pot() as f64, behind, &others, payouts)))
}

/// The ICM net's values in the units the Monte Carlo solver applies them in: the net gives each
/// player's change as a share of what the pot is worth to that player (`s_i`, winning it over
/// losing it), and [`crate::mc::realization`] multiplies every player's share by the end's first
/// player's swing (`s_0`); so player `i`'s values are scaled by `s_i / s_0`.
fn to_end_units(solver: &McSolver, spot: &Spot, solved: &mut Solved) {
    let NodeKind::End(end) = &solver.nodes[spot.node].kind else { return };
    let swing = |seat: usize| {
        let values = (0..end.outcome_count()).map(|o| end.equity(o)[seat]);
        let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    let first = swing(end.players[0]);
    if first <= 0.0 {
        return;
    }
    for (i, d) in solved.delta.iter_mut().enumerate() {
        let k = swing(end.players[i]) / first;
        d.iter_mut().for_each(|x| *x *= k);
    }
}

/// A raked end's exact values in the units the Monte Carlo solver applies them in: [`crate::mc::realization`]
/// multiplies a table by the end's swing (what the winner gets over the loser: the pot minus its rake), while the solve
/// gives shares of the whole pot; so the values are scaled by `pot / swing`.
fn to_swing_units(solver: &McSolver, spot: &Spot, solved: &mut Solved) {
    let k = swing_factor(solver, spot);
    solved.delta.iter_mut().flatten().for_each(|x| *x *= k);
}

/// `pot / swing` of an end ([`to_swing_units`]); 1 when the end has no swing.
fn swing_factor(solver: &McSolver, spot: &Spot) -> f64 {
    let NodeKind::End(end) = &solver.nodes[spot.node].kind else { return 1.0 };
    let swing = crate::mc::realization::swing(end);
    if swing.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return 1.0;
    }
    // The whole pot in the end's units (chip EV: chips).
    let pot = crate::equity::to_chips(&[(spot.pot * solver.setup.big_blind as f64).round() as i64])[0];
    pot / swing
}

/// What the stacks after a 2-way end are worth under the solve's equity model, as a function
/// of the out-of-position player's stack (the in-position player holds the rest of the two
/// players' chips; everyone else's stack as at the end): the payoffs of a flop solved with
/// tournament values (theta-postflop's `realize::FlopCurve`, the same fields). Big blinds and
/// prize units; postflop order (out of position first).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EndCurve {
    pub behind: [f64; 2],
    /// Out of position's stack after the hand, ascending, from losing the effective stack to
    /// winning the pot and the effective stack; losing and winning the pot are points.
    pub stacks: Vec<f64>,
    pub values: [Vec<f64>; 2],
}

impl EndCurve {
    /// Player `p`'s value (prize units) when out of position ends with `s` big blinds (linear
    /// between the points, clamped at the ends).
    pub fn value_at(&self, p: usize, s: f64) -> f64 {
        let (x, y) = (&self.stacks, &self.values[p]);
        let n = x.len();
        if s <= x[0] {
            return y[0];
        }
        if s >= x[n - 1] {
            return y[n - 1];
        }
        let k = x.partition_point(|&v| v <= s).clamp(1, n - 1);
        y[k - 1] + (s - x[k - 1]) / (x[k] - x[k - 1]) * (y[k] - y[k - 1])
    }

    /// What winning the pot (`pot` big blinds) is worth over losing it, per player.
    pub fn swing(&self, pot: f64) -> [f64; 2] {
        let (lose0, win0) = (self.behind[0], self.behind[0] + pot);
        [self.value_at(0, win0) - self.value_at(0, lose0), self.value_at(1, lose0) - self.value_at(1, win0)]
    }
}

/// Points of an [`end_curve`] (besides losing and winning the pot exactly).
pub const CURVE_POINTS: usize = 33;

/// The value curve of the 2-way end `spot` under `solver`'s equity model: `points` stacks of
/// the out-of-position player after the hand, evenly spaced from `behind - E` to
/// `behind + pot + E` (E the effective stack) plus `behind` and `behind + pot`, each valued as an
/// end of the hand by [`crate::nash::Valuation::end`] (prizes, bounties and the next hands as the
/// model has them; a stack of 0 busts its owner, knocked out by the other). `None` under chip EV,
/// for pots of three or more, and when a player outside the pot has no chips left.
pub fn end_curve(solver: &McSolver, spot: &Spot, points: usize) -> Result<Option<EndCurve>, String> {
    end_curve_with(&solver.setup, &solver.valuation, &solver.nodes[spot.node].path, spot, points)
}

/// [`end_curve`] under any `valuation` of `setup`'s hand (for comparisons: the same end valued by
/// another model), the end reached by `path`.
pub fn end_curve_with(
    setup: &crate::betting::HandSetup,
    valuation: &crate::nash::Valuation,
    path: &[crate::betting::Action],
    spot: &Spot,
    points: usize,
) -> Result<Option<EndCurve>, String> {
    if matches!(valuation.model, crate::nash::EquityModel::ChipEv { .. }) || spot.players.len() != 2 {
        return Ok(None);
    }
    let mut pos = Position::new(setup);
    for &action in path {
        pos = pos.replay(action)?;
    }
    let state = &pos.state;
    let (oop, ip) = (spot.players[spot.order[0]], spot.players[spot.order[1]]);
    if setup.stacks.iter().sum::<i64>() + setup.splash != state.stacks.iter().sum::<i64>() + state.pot() {
        return Err(format!("end {}: the chips at the end do not add up to the stacks at the start", spot.path));
    }
    value_curve(setup, valuation, &state.stacks, [oop, ip], state.pot(), points)
}

/// The value curve of a 2-way pot of `pot` chips between seats `players` (out of position
/// first) of `setup`'s hand, everyone's stack behind in `stacks` (chips): what [`end_curve`]
/// computes for an end of a tree, for any table (the leaf net's training spots). `None` when a
/// player outside the pot has no chips.
pub fn value_curve(
    setup: &crate::betting::HandSetup,
    valuation: &crate::nash::Valuation,
    stacks: &[i64],
    players: [usize; 2],
    pot: i64,
    points: usize,
) -> Result<Option<EndCurve>, String> {
    let n = setup.players();
    let [oop, ip] = players;
    if stacks.len() != n || oop == ip || (0..n).any(|p| p != oop && p != ip && stacks[p] <= 0) {
        return Ok(None);
    }
    let (b0, b1) = (stacks[oop], stacks[ip]);
    let total = b0 + b1 + pot;
    let eff = b0.min(b1);
    let (lo, hi) = (b0 - eff, b0 + pot + eff);
    let points = points.max(2);
    let mut grid: Vec<i64> = (0..points).map(|k| lo + ((hi - lo) as f64 * k as f64 / (points - 1) as f64).round() as i64).collect();
    // Losing and winning the pot, and half the stacks behind each way (the leaf net's features).
    grid.extend([b0, b0 + pot, b0 - eff / 2, b0 + pot + eff / 2]);
    grid.sort_unstable();
    grid.dedup();
    let mut set = crate::nash::EndSet::default();
    let mut ids = Vec::with_capacity(grid.len());
    for &s in &grid {
        let mut after = stacks.to_vec();
        after[oop] = s;
        after[ip] = total - s;
        let busted_by = (0..n)
            .map(|p| match after[p] {
                0 if p == oop => Some(vec![ip]),
                0 if p == ip => Some(vec![oop]),
                _ => None,
            })
            .collect();
        ids.push(set.id(&crate::betting::EndState { stacks: after, split: false, busted_by, contestants: 2 })?);
    }
    let values = set.values(setup, valuation)?;
    let bb = setup.big_blind as f64;
    let column = |p: usize| ids.iter().map(|&i| values[i as usize][p]).collect::<Vec<f64>>();
    Ok(Some(EndCurve {
        behind: [b0 as f64 / bb, b1 as f64 / bb],
        stacks: grid.iter().map(|&s| s as f64 / bb).collect(),
        values: [column(oop), column(ip)],
    }))
}

impl Default for Settings {
    fn default() -> Self {
        Settings { flops: 8, bets: Bets::default(), min_bet: None, target_pct: 2.0, accuracy_of: Rule::default(), max_iterations: 60, min_frequency: 0.002, floor: 0.002, damping: 0.0, max_spots: d_max_spots(), smooth: 0.0, average: false, leafnet: false, leafnet_icm: false, tournament: false, leafnet3: false }
    }
}

/// An end of the preflop tree where players see a flop with chips behind.
#[derive(Clone, Debug)]
pub struct Spot {
    pub node: usize,
    pub path: String,
    /// Seats in the pot, as in the end node.
    pub players: Vec<usize>,
    /// Positions in `players` in postflop order (first to act first).
    pub order: Vec<usize>,
    /// Pot and chips behind (per `players`), in big blinds.
    pub pot: f64,
    pub behind: Vec<f64>,
    /// Reach of each hand class per `players` entry (product of that player's action
    /// probabilities on the way).
    pub reach: Vec<Vec<f64>>,
    /// Share of deals that end here (without card removal).
    pub frequency: f64,
}

impl Spot {
    pub fn spr(&self) -> f64 {
        self.behind.iter().cloned().fold(f64::INFINITY, f64::min) / self.pot
    }
}

/// Share of the 1326 combos in each class.
fn class_share() -> Vec<f64> {
    let t = combos();
    (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect()
}

/// Every end of `solver`'s tree where two or more players see the flop and none is all-in, with
/// the ranges that reach it under the current average strategies.
pub fn spots(solver: &McSolver) -> Result<Vec<Spot>, String> {
    let n = solver.setup.players();
    let share = class_share();
    let bb = solver.setup.big_blind as f64;
    let mut out = Vec::new();
    // Depth-first walk carrying every seat's reach per class.
    let mut stack: Vec<(usize, Vec<Vec<f64>>)> = vec![(0, vec![vec![1.0; NUM_CLASSES]; n])];
    while let Some((index, reach)) = stack.pop() {
        match &solver.nodes[index].kind {
            NodeKind::Decision(d) => {
                if d.street != 0 {
                    return Err("realization needs a tree without betting after the flop".into());
                }
                let strategy: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| d.average(c)).collect();
                for (a, &child) in d.children.iter().enumerate() {
                    let mut r = reach.clone();
                    for c in 0..NUM_CLASSES {
                        r[d.actor][c] *= strategy[c][a];
                    }
                    stack.push((child, r));
                }
            }
            NodeKind::End(end) => {
                if end.players.len() < 2 {
                    continue;
                }
                let node = &solver.nodes[index];
                let mut pos = Position::new(&solver.setup);
                for &action in &node.path {
                    pos = pos.replay(action)?;
                }
                let state = &pos.state;
                if end.players.iter().any(|&p| state.stacks[p] == 0) {
                    continue;
                }
                let frequency: f64 =
                    reach.iter().map(|r| r.iter().zip(&share).map(|(x, s)| x * s).sum::<f64>()).product();
                let mut order: Vec<usize> = (0..end.players.len()).collect();
                order.sort_by_key(|&i| solver.setup.postflop_place(end.players[i]));
                out.push(Spot {
                    node: index,
                    path: node.path_string(),
                    players: end.players.clone(),
                    order,
                    pot: state.pot() as f64 / bb,
                    behind: end.players.iter().map(|&p| state.stacks[p] as f64 / bb).collect(),
                    reach: end.players.iter().map(|&p| reach[p].clone()).collect(),
                    frequency,
                });
            }
        }
    }
    out.sort_by_key(|s| s.node);
    Ok(out)
}

/// The postflop result of one 2-way spot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Solved {
    /// Per `players` entry: postflop minus check-down EV per class, shares of the pot.
    pub delta: Vec<Vec<f64>>,
    /// Per `players` entry and class: check-down share of the pot on the solved flops.
    #[serde(default)]
    pub checkdown_class: Vec<Vec<f64>>,
    /// Per `players` entry and class: the variance of `delta` from the flop sample (spread of the
    /// per-flop values; empty when unknown).
    #[serde(default)]
    pub noise: Vec<Vec<f64>>,
    /// Per `players` entry: range-weighted mean check-down and postflop share of the pot.
    pub checkdown: Vec<f64>,
    pub postflop: Vec<f64>,
    /// Over the solves, the average of their exploitability (each the mean of its two gains) and of their larger gain (None: not measured), % of the
    /// pot; postflop iterations in all; seconds.
    pub exploitability_pct: f64,
    #[serde(default)]
    pub largest_gain_pct: Option<f64>,
    pub iterations: u64,
    pub seconds: f64,
}

/// For each combo of theta-cards' combo index (`hi * (hi - 1) / 2 + lo`, the postflop solvers'
/// order), its hand class.
fn pf_classes() -> Vec<usize> {
    let t = combos();
    let mut out = vec![0; 1326];
    for c in 0..1326 {
        let (hi, lo) = (t.high[c], t.low[c]);
        out[crate::cards::combo_index(hi, lo)] = t.class[c] as usize;
    }
    out
}

/// One flop of a 2-way spot to solve, in the postflop solver's player order (0 out of
/// position).
#[derive(Clone, Debug)]
pub struct FlopRequest {
    /// The flop as text (`"Kc9d5h"`).
    pub board: String,
    /// Pot and effective stack, in big blinds.
    pub pot: f64,
    pub eff_stack: f64,
    pub bets: Bets,
    /// [`Settings::min_bet`].
    pub min_bet: Option<f64>,
    /// Per player, the weight of each of the 1326 combos (theta-cards' combo index).
    pub ranges: [Vec<f32>; 2],
    /// Stop the solve at this exploitability (% of the pot) or after this many iterations.
    pub target: Target,
    pub max_iterations: u32,
    /// Tournament payoffs of the flop's terminals (`Settings::tournament`): the solver returns
    /// every EV in chips of a pot-sized swing per player (theta-postflop's `solve_flop_evs_curve`).
    /// `None`: chips.
    pub payoff: Option<std::sync::Arc<EndCurve>>,
    /// A cash game's rake: (fraction, cap per hand in big blinds). Both the bet tree and the check-down pay it out of every
    /// pot, fold or showdown (a pot that saw the flop is raked), as the preflop solve rakes a flop it checks down.
    /// `None`: no rake. Only with chips (`payoff: None`).
    pub rake: Option<(f64, f64)>,
}

/// A solved flop: per player, every hand's postflop EV and its check-down EV (the same game
/// without bets).
#[derive(Clone, Debug)]
pub struct FlopEvs {
    /// Per player (0 out of position), per hand of its range on the board in the solver's order:
    /// the combo (theta-cards' combo index), postflop EV and check-down EV, in chips.
    pub hands: [Vec<(usize, f64, f64)>; 2],
    /// Exploitability of the postflop solve when it stopped (chips): the mean of the two players' gains, or the larger under `payoff`; the larger
    /// (None: not measured); and its iterations.
    pub exploitability: f64,
    pub largest_gain: Option<f64>,
    pub iterations: u32,
}

/// What solves a flop: theta-api passes theta-postflop's `realize::solve_flop_evs` (DCFR to the
/// target, 16-bit suit-isomorphic games). Called on [`FLOPS_AT_ONCE`] threads of a rayon pool at a
/// time; the solve may split its own work over that pool.
pub type FlopSolver<'a> = &'a (dyn Fn(&FlopRequest) -> Result<FlopEvs, String> + Sync);

/// Flops solved at the same time (each solve also splits its own work over every core). With the
/// isomorphic 16-bit build a 20bb flop at full ranges takes about 0.7 GB; three at a time peaked at
/// 4.0 GB in a whole 8-max 20bb run, two stay well under it.
pub const FLOPS_AT_ONCE: usize = 2;

/// One flop's solve of a 2-way spot, in the postflop solver's player order (0 out of position):
/// per player and hand class, the range weight of its combos on the board and the
/// weight-times-EV sums (postflop and check-down, chips).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlopSolve {
    pub flop: String,
    pub weight: [Vec<f64>; 2],
    pub post: [Vec<f64>; 2],
    pub down: [Vec<f64>; 2],
    /// Same sums with the *preflop* reach (no floor): the range means.
    pub real: [f64; 2],
    pub real_post: [f64; 2],
    pub real_down: [f64; 2],
    pub exploitability: f64,
    pub largest_gain: Option<f64>,
    pub iterations: u32,
}

/// The two solved ranges of a 2-way spot (the postflop solver's order: out of position first;
/// 1326 combo weights each) and the index in `players` of each.
fn solve_ranges(spot: &Spot, settings: &Settings) -> ([Vec<f32>; 2], [usize; 2]) {
    let classes = pf_classes();
    let seat_of = [spot.order[0], spot.order[1]];
    let range = |i: usize| classes.iter().map(|&c| (spot.reach[i][c].max(settings.floor)).min(1.0) as f32).collect();
    ([range(seat_of[0]), range(seat_of[1])], seat_of)
}

/// Solves a 2-way spot on each of `flops` with `solver` (FLOPS_AT_ONCE at a time, each on every
/// core).
pub fn solve_flops(spot: &Spot, flops: &[(String, f64)], settings: &Settings, solver: FlopSolver) -> Result<Vec<FlopSolve>, String> {
    solve_flops_with(spot, flops, settings, solver, None)
}

/// [`solve_flops`] with tournament payoffs ([`FlopRequest::payoff`]).
pub fn solve_flops_with(
    spot: &Spot,
    flops: &[(String, f64)],
    settings: &Settings,
    solver: FlopSolver,
    payoff: Option<std::sync::Arc<EndCurve>>,
) -> Result<Vec<FlopSolve>, String> {
    solve_flops_raked(spot, flops, settings, solver, payoff, None)
}

/// [`solve_flops_with`] and a cash game's rake ([`FlopRequest::rake`]).
pub fn solve_flops_raked(
    spot: &Spot,
    flops: &[(String, f64)],
    settings: &Settings,
    solver: FlopSolver,
    payoff: Option<std::sync::Arc<EndCurve>>,
    rake: Option<(f64, f64)>,
) -> Result<Vec<FlopSolve>, String> {
    if spot.players.len() != 2 {
        return Err("solve_heads_up needs two players".into());
    }
    let classes = pf_classes();
    let (ranges, seat_of) = solve_ranges(spot, settings);
    let eff = spot.behind.iter().cloned().fold(f64::INFINITY, f64::min);
    let solve_flop = |(flop, _): &(String, f64)| -> Result<FlopSolve, String> {
        let request = FlopRequest {
            board: flop.clone(),
            pot: spot.pot,
            eff_stack: eff,
            bets: settings.bets.clone(),
            min_bet: settings.min_bet,
            ranges: ranges.clone(),
            target: Target { pct: settings.target_pct, rule: settings.accuracy_of },
            max_iterations: settings.max_iterations,
            payoff: payoff.clone(),
            rake,
        };
        let evs = solver(&request)?;
        // A value that is not a number never reaches the preflop solve as a flop value.
        if let Some(h) = evs.hands.iter().flatten().find(|h| !(h.1.is_finite() && h.2.is_finite())) {
            return Err(format!("end {} flop {flop}: the flop solve gave combo {} a value that is not a number ({}, check-down {})", spot.path, h.0, h.1, h.2));
        }
        if evs.exploitability.is_nan() {
            return Err(format!("end {} flop {flop}: the flop solve's exploitability is not a number", spot.path));
        }
        let mut out = FlopSolve {
            flop: flop.clone(),
            weight: [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]],
            post: [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]],
            down: [vec![0.0; NUM_CLASSES], vec![0.0; NUM_CLASSES]],
            real: [0.0; 2],
            real_post: [0.0; 2],
            real_down: [0.0; 2],
            exploitability: evs.exploitability,
            largest_gain: evs.largest_gain,
            iterations: evs.iterations,
        };
        for p in 0..2 {
            for &(combo, x, y) in &evs.hands[p] {
                let class = classes[combo];
                let w = ranges[p][combo] as f64;
                out.weight[p][class] += w;
                out.post[p][class] += w * x;
                out.down[p][class] += w * y;
                let real = spot.reach[seat_of[p]][class];
                out.real[p] += real;
                out.real_post[p] += real * x;
                out.real_down[p] += real * y;
            }
        }
        Ok(out)
    };
    let mut results = Vec::with_capacity(flops.len());
    // theta's thread setting for this part (a call's budget, THETA_THREADS_REALIZE / THETA_THREADS,
    // the tuned value, else every core).
    let threads = crate::resources::threads_for(crate::tuning::Workload::Realize);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    // A GPU worker beside the CPU's where the program's planner says so (theta-api: the device decision of the class
    // `realize/2/flop/...`; GPU everywhere phase 1): the shared worker queue, FLOPS_AT_ONCE CPU workers from the front,
    // the GPU worker from the back, the solver reading its worker (`theta_runtime::workers::current`). Both on the
    // realization pool: the GPU worker's checks and check-down game share its threads.
    let plan = match PLANNER.get().zip(flops.first()) {
        None => None,
        Some((planner, (flop, _))) => planner(&FlopRequest {
            board: flop.clone(),
            pot: spot.pot,
            eff_stack: eff,
            bets: settings.bets.clone(),
            min_bet: settings.min_bet,
            ranges: ranges.clone(),
            target: Target { pct: settings.target_pct, rule: settings.accuracy_of },
            max_iterations: settings.max_iterations,
            payoff: payoff.clone(),
            rake,
        })?,
    };
    if let Some(plan) = plan.filter(|p| p.gpu_worker) {
        use theta_runtime::workers::{run, Job, Worker};
        let never = std::sync::atomic::AtomicBool::new(false);
        let plan = theta_runtime::workers::Plan { cpu_workers: plan.cpu_workers.clamp(1, FLOPS_AT_ONCE), gpu_worker: true };
        // `install` runs the job on a pool thread: the worker is set again there (it is a thread-local).
        let out = run(flops.len(), plan, &never, |k, w| match pool.install(|| theta_runtime::workers::as_worker(w, || solve_flop(&flops[k]))) {
            Ok(s) => Job::Done(s),
            Err(e) => Job::Failed(e.into()),
        }, |_| {});
        FLOP_DEVICES.with(|c| {
            let [cpu, gpu] = c.get();
            c.set([cpu + out.count(Worker::Cpu), gpu + out.count(Worker::Gpu)]);
        });
        return out.into_results().map_err(String::from);
    }
    // The CPU, decided: the solver need not decide again per flop (`workers::current` says the CPU).
    let on_cpu = |f: &(String, f64)| theta_runtime::workers::as_worker(theta_runtime::workers::Worker::Cpu, || solve_flop(f));
    for chunk in flops.chunks(FLOPS_AT_ONCE) {
        for r in pool.install(|| chunk.par_iter().map(on_cpu).collect::<Vec<_>>()) {
            results.push(r?);
        }
    }
    FLOP_DEVICES.with(|c| {
        let [cpu, gpu] = c.get();
        c.set([cpu + results.len(), gpu]);
    });
    Ok(results)
}

/// Decides, from a spot's first flop, whether its flops get a GPU worker beside the CPU's (Some(plan) with
/// `gpu_worker`) or run on the CPU as before (None): set once by the program (theta-api: the shared device decision
/// for the class `realize/2/flop/...`). Without it (examples, tests calling this crate alone) every flop runs on the CPU.
/// An error (a device that cannot be had, e.g. `THETA_DEVICE=gpu_only` without a GPU) stops the round with its reason.
pub type FlopPlanner = fn(&FlopRequest) -> Result<Option<theta_runtime::workers::Plan>, String>;

static PLANNER: std::sync::OnceLock<FlopPlanner> = std::sync::OnceLock::new();

/// Sets the [`FlopPlanner`] (the first call wins).
pub fn set_flop_planner(f: FlopPlanner) {
    let _ = PLANNER.set(f);
}

thread_local! {
    /// Flops solved by [`solve_flops_with`] on this thread so far, by worker (CPU, GPU): [`take_flop_devices`].
    static FLOP_DEVICES: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0, 0]) };
}

/// The flops this thread's [`solve_flops_with`] calls solved on the CPU and GPU workers since the last call (a
/// realization round's report: [`compute`] runs on the caller's thread).
pub fn take_flop_devices() -> [usize; 2] {
    FLOP_DEVICES.with(|c| c.replace([0, 0]))
}

/// Combines per-flop solves (with the flops' weights) into a spot's per-class realization.
pub fn aggregate(spot: &Spot, solves: &[FlopSolve], weights: &[f64], seconds: f64) -> Solved {
    let seat_of = [spot.order[0], spot.order[1]];
    let mut num = vec![vec![0.0; NUM_CLASSES]; 2];
    let mut den = vec![vec![0.0; NUM_CLASSES]; 2];
    let mut eq = vec![vec![0.0; NUM_CLASSES]; 2];
    let (mut cd, mut pf, mut mass) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    let (mut expl_sum, mut largest, mut iterations) = (0.0, Some(0.0), 0u64);
    let total_weight: f64 = weights.iter().sum();
    for (f, &fw) in solves.iter().zip(weights) {
        expl_sum += f.exploitability / spot.pot * 100.0 * fw / total_weight;
        largest = largest.zip(f.largest_gain).map(|(sum, x)| sum + x / spot.pot * 100.0 * fw / total_weight);
        iterations += f.iterations as u64;
        for p in 0..2 {
            for c in 0..NUM_CLASSES {
                num[p][c] += fw * (f.post[p][c] - f.down[p][c]) / spot.pot;
                eq[p][c] += fw * f.down[p][c] / spot.pot;
                den[p][c] += fw * f.weight[p][c];
            }
            cd[p] += fw * f.real_down[p] / spot.pot;
            pf[p] += fw * f.real_post[p] / spot.pot;
            mass[p] += fw * f.real[p];
        }
    }
    let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
    let mut share = vec![vec![0.0; NUM_CLASSES]; 2];
    let mut noise = vec![vec![0.0; NUM_CLASSES]; 2];
    for p in 0..2 {
        let i = seat_of[p];
        for c in 0..NUM_CLASSES {
            if den[p][c] <= 0.0 {
                continue;
            }
            let mean = num[p][c] / den[p][c];
            let (mut sq, mut w2, mut n) = (0.0, 0.0, 0.0);
            for (f, &fw) in solves.iter().zip(weights) {
                let w = fw * f.weight[p][c];
                if w > 0.0 {
                    let d = (f.post[p][c] - f.down[p][c]) / f.weight[p][c] / spot.pot;
                    sq += w * w * (d - mean) * (d - mean);
                    w2 += w;
                    n += fw;
                }
            }
            // Flops drawn twice count twice: n draws, n / (n - 1) for the sample variance.
            noise[i][c] = if n > 1.0 && w2 > 0.0 { sq / (w2 * w2) * n / (n - 1.0) } else { 0.0 };
        }
    }
    let (mut checkdown, mut postflop) = (vec![0.0; 2], vec![0.0; 2]);
    for p in 0..2 {
        let i = seat_of[p];
        for c in 0..NUM_CLASSES {
            if den[p][c] > 0.0 {
                delta[i][c] = num[p][c] / den[p][c];
                share[i][c] = eq[p][c] / den[p][c];
            }
        }
        checkdown[i] = cd[p] / mass[p].max(1e-300);
        postflop[i] = pf[p] / mass[p].max(1e-300);
    }
    Solved { delta, checkdown_class: share, noise, checkdown, postflop, exploitability_pct: expl_sum, largest_gain_pct: largest, iterations, seconds }
}

/// Solves a 2-way spot on `flops` with `solver` and returns its per-class realization.
pub fn solve_heads_up(spot: &Spot, flops: &[(String, f64)], settings: &Settings, solver: FlopSolver) -> Result<Solved, String> {
    solve_heads_up_with(spot, flops, settings, solver, None)
}

/// [`solve_heads_up`] with tournament payoffs: the deltas are shares of each player's own swing.
pub fn solve_heads_up_with(
    spot: &Spot,
    flops: &[(String, f64)],
    settings: &Settings,
    solver: FlopSolver,
    payoff: Option<std::sync::Arc<EndCurve>>,
) -> Result<Solved, String> {
    solve_heads_up_raked(spot, flops, settings, solver, payoff, None)
}

/// [`solve_heads_up_with`] and a cash game's rake ([`FlopRequest::rake`]): the deltas stay shares of the pot (raked values).
pub fn solve_heads_up_raked(
    spot: &Spot,
    flops: &[(String, f64)],
    settings: &Settings,
    solver: FlopSolver,
    payoff: Option<std::sync::Arc<EndCurve>>,
    rake: Option<(f64, f64)>,
) -> Result<Solved, String> {
    let start = Instant::now();
    let solves = solve_flops_raked(spot, flops, settings, solver, payoff, rake)?;
    let weights: Vec<f64> = flops.iter().map(|f| f.1).collect();
    Ok(aggregate(spot, &solves, &weights, start.elapsed().as_secs_f64()))
}

/// Preflop all-in equity of each hand class against a range (per class weights 0-1), with card
/// removal between the two hands (the two-way table, [`crate::preflop::matchup`]). Classes that cannot meet the range
/// get 0.5. `compat`: the two-way table of that mode.
pub fn equity_vs(range: &[f64], compat: Compat) -> Vec<f64> {
    (0..NUM_CLASSES)
        .map(|h| {
            let (mut win, mut all) = (0.0, 0.0);
            for (v, &w) in range.iter().enumerate() {
                if w > 0.0 {
                    let m = crate::preflop::matchup(h, v, compat);
                    win += w * (m.win + 0.5 * m.tie);
                    all += w * m.frequency();
                }
            }
            if all > 0.0 { win / all } else { 0.5 }
        })
        .collect()
}

/// The features of a hand class for the smoothing fit: a cubic in its equity against the
/// opponent's range, pair / suited (and their slopes in equity), the ranks, the gap between them,
/// and an ace.
pub fn features(class: usize, equity: f64) -> Vec<f64> {
    let (r, c) = (class / 13, class % 13);
    let (hi, lo) = (r.max(c), r.min(c));
    let pair = (r == c) as u8 as f64;
    let suited = (r > c) as u8 as f64;
    let gap = if r == c { 99 } else { hi - lo - 1 };
    let e = equity - 0.5;
    vec![
        1.0,
        e,
        e * e,
        e * e * e,
        pair,
        suited,
        pair * e,
        suited * e,
        hi as f64 / 12.0,
        lo as f64 / 12.0,
        (gap == 0) as u8 as f64,
        (gap == 1) as u8 as f64,
        (gap == 2) as u8 as f64,
        (hi == 12 && r != c) as u8 as f64,
        e * hi as f64 / 12.0,
        e * lo as f64 / 12.0,
        pair * hi as f64 / 12.0,
        suited * ((gap <= 2) as u8 as f64),
        (hi as f64 / 12.0).powi(2),
        (lo as f64 / 12.0).powi(2),
    ]
}

/// Weighted least squares of `y` on the rows `x` (small ridge for stability).
fn least_squares(x: &[Vec<f64>], y: &[f64], w: &[f64]) -> Option<Vec<f64>> {
    let k = x.first()?.len();
    let mut a = vec![vec![0.0; k + 1]; k];
    for ((row, &yi), &wi) in x.iter().zip(y).zip(w) {
        for i in 0..k {
            for j in 0..k {
                a[i][j] += wi * row[i] * row[j];
            }
            a[i][k] += wi * row[i] * yi;
        }
    }
    let scale = (0..k).map(|i| a[i][i]).fold(0.0, f64::max).max(1e-12);
    for (i, row) in a.iter_mut().enumerate() {
        row[i] += 1e-10 * scale;
    }
    // Gauss-Jordan with partial pivoting.
    for col in 0..k {
        let pivot = (col..k).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))?;
        if a[pivot][col].abs() < 1e-14 {
            return None;
        }
        a.swap(col, pivot);
        for i in 0..k {
            if i != col {
                let f = a[i][col] / a[col][col];
                for j in col..=k {
                    a[i][j] -= f * a[col][j];
                }
            }
        }
    }
    Some((0..k).map(|i| a[i][k] / a[i][i]).collect())
}

/// Smooths one player's class table: fits `delta` on [`features`] (equity against `opponent`'s
/// range), weighting each class by its combos times (`own` reach + 0.25), and returns
/// `fit + (1 - strength) * (delta - fit)` (strength 0: the table unchanged, 1: the fit only).
/// The flop sample's noise is per class (a class that hits the sampled boards looks better than
/// it is); the fit keeps what equity and hand shape explain and shrinks the rest.
pub fn smooth(delta: &[f64], noise: &[f64], own: &[f64], opponent: &[f64], strength: f64, compat: Compat) -> Vec<f64> {
    if strength <= 0.0 {
        return delta.to_vec();
    }
    let eq = equity_vs(opponent, compat);
    let share = class_share();
    let x: Vec<Vec<f64>> = (0..NUM_CLASSES).map(|c| features(c, eq[c])).collect();
    let w: Vec<f64> = (0..NUM_CLASSES).map(|c| share[c] * (own[c] + 0.25)).collect();
    let Some(beta) = least_squares(&x, delta, &w) else { return delta.to_vec() };
    let fit: Vec<f64> = (0..NUM_CLASSES).map(|c| x[c].iter().zip(&beta).map(|(a, b)| a * b).sum()).collect();
    if noise.len() != NUM_CLASSES || noise.iter().all(|&v| v <= 0.0) {
        return (0..NUM_CLASSES).map(|c| fit[c] + (1.0 - strength.min(1.0)) * (delta[c] - fit[c])).collect();
    }
    // Empirical Bayes: what the fit misses is real (variance tau2) plus the flop sample's noise
    // (per class, from the spread of the per-flop values); each class keeps the real part's share.
    let (mut resid, mut var, mut total) = (0.0, 0.0, 0.0);
    for c in 0..NUM_CLASSES {
        resid += w[c] * (delta[c] - fit[c]).powi(2);
        var += w[c] * noise[c];
        total += w[c];
    }
    let tau2 = ((resid - var) / total).max(0.1 * resid / total).max(1e-8);
    (0..NUM_CLASSES)
        .map(|c| {
            let shrink = (strength * noise[c] / (noise[c] + tau2)).min(1.0);
            fit[c] + (1.0 - shrink) * (delta[c] - fit[c])
        })
        .collect()
}

/// Range-weighted mean of a class table.
fn weighted_mean(values: &[f64], reach: &[f64]) -> f64 {
    let share = class_share();
    let (mut s, mut w) = (0.0, 0.0);
    for c in 0..NUM_CLASSES {
        s += values[c] * reach[c] * share[c];
        w += reach[c] * share[c];
    }
    if w > 0.0 {
        s / w
    } else {
        0.0
    }
}

/// One end's table and where it came from.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EndReport {
    pub node: usize,
    pub path: String,
    pub players: Vec<usize>,
    pub pot: f64,
    pub spr: f64,
    pub frequency: f64,
    /// "solved", "cached", "kind mean" (fallback by role and stack-to-pot ratio) or
    /// "check-down" (three or more players).
    pub source: String,
    /// Per player: mean check-down and postflop share of the pot (solved ends), and the mean
    /// realization factor R = postflop / check-down.
    pub checkdown: Vec<f64>,
    pub postflop: Vec<f64>,
    pub realization: Vec<f64>,
    pub exploitability_pct: Option<f64>,
    /// As [`Solved::largest_gain_pct`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest_gain_pct: Option<f64>,
    pub seconds: Option<f64>,
    /// Per player: how far this round's table moved from the previous round's (range-weighted root
    /// mean square of the per-class change, share of the pot), before averaging.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Vec<f64>>,
}

/// Everything one round computed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoundReport {
    pub round: usize,
    pub ends: Vec<EndReport>,
    pub solved: usize,
    pub postflop_solves: usize,
    pub seconds: f64,
    /// Share of the deals that reach a flop-seeing end whose table comes from an exact solve.
    pub solved_share: f64,
    /// Frequency-weighted mean of the solved ends' `change` (all players): the rounds' convergence.
    #[serde(default)]
    pub change: Option<f64>,
    /// What the round could not value as the hand is played (rake after the flop under a net trained without rake).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// The file of one round's exact flop solves ([`compute`]).
#[derive(Clone, Copy, Debug)]
pub struct RoundFile<'a> {
    pub path: &'a Path,
    /// The run repeats the same deals bit for bit (one thread): a saved solve then has to have been made from exactly
    /// these ranges. With more threads the ranges of the same question differ by sampling noise from run to run, and
    /// a saved solve of the same question counts.
    pub repeatable: bool,
}

/// What is stored per round: the exactly solved spots by path.
#[derive(Serialize, Deserialize, Default)]
struct CacheFile {
    spots: std::collections::BTreeMap<String, Stored>,
}

/// One solve with what it was made from. Numbers as their bits: JSON numbers do not all come back exactly.
#[derive(Serialize, Deserialize)]
struct Stored {
    /// [`key_of`] everything the solve depends on besides the ranges ([`solve_inputs`]).
    inputs: String,
    /// [`key_of`] the two ranges.
    ranges: String,
    delta: Vec<Vec<u64>>,
    checkdown_class: Vec<Vec<u64>>,
    noise: Vec<Vec<u64>>,
    checkdown: Vec<u64>,
    postflop: Vec<u64>,
    exploitability_pct: u64,
    #[serde(default)]
    largest_gain_pct: Option<u64>,
    iterations: u64,
    seconds: u64,
}

fn to_bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn of_bits(v: &[u64]) -> Vec<f64> {
    v.iter().map(|&x| f64::from_bits(x)).collect()
}

impl Stored {
    fn new(s: &Solved, inputs: String, ranges: String) -> Stored {
        let Solved { delta, checkdown_class, noise, checkdown, postflop, exploitability_pct, largest_gain_pct, iterations, seconds } = s;
        let rows = |v: &[Vec<f64>]| v.iter().map(|r| to_bits(r)).collect();
        Stored {
            inputs,
            ranges,
            delta: rows(delta),
            checkdown_class: rows(checkdown_class),
            noise: rows(noise),
            checkdown: to_bits(checkdown),
            postflop: to_bits(postflop),
            exploitability_pct: exploitability_pct.to_bits(),
            largest_gain_pct: largest_gain_pct.map(f64::to_bits),
            iterations: *iterations,
            seconds: seconds.to_bits(),
        }
    }

    fn solved(&self) -> Solved {
        let rows = |v: &[Vec<u64>]| v.iter().map(|r| of_bits(r)).collect();
        Solved {
            delta: rows(&self.delta),
            checkdown_class: rows(&self.checkdown_class),
            noise: rows(&self.noise),
            checkdown: of_bits(&self.checkdown),
            postflop: of_bits(&self.postflop),
            exploitability_pct: f64::from_bits(self.exploitability_pct),
            largest_gain_pct: self.largest_gain_pct.map(f64::from_bits),
            iterations: self.iterations,
            seconds: f64::from_bits(self.seconds),
        }
    }
}

/// Everything an exact solve of `spot` depends on besides its two ranges, as a key. Taken apart field by field, so a
/// new field of [`Spot`] has to be placed here (or named as one that does not matter) before this compiles.
fn solve_inputs(spot: &Spot, flop_set: &[(String, f64)], settings: &Settings, curve: Option<&EndCurve>) -> String {
    // `node` only numbers the end; `reach` is the ranges, compared on their own; `frequency` weights the finished table.
    let Spot { node: _, path, players, order, pot, behind, reach: _, frequency: _ } = spot;
    key_of(&format!("{path}|{players:?}|{order:?}|{pot:?}|{behind:?}|{flop_set:?}|{settings:?}|{curve:?}"))
}

/// The kind of player `i` of a spot: out of position (not last to act after the flop) or not, and
/// the stack-to-pot class.
fn kind(spot: &Spot, i: usize) -> (bool, usize) {
    let spr = spot.spr();
    let bucket = if spr < 1.5 { 0 } else if spr < 4.0 { 1 } else { 2 };
    (spot.order.last() != Some(&i), bucket)
}

/// Each end's per-player class tables (`delta`), by the end's path.
pub type Tables = std::collections::BTreeMap<String, Vec<Vec<f64>>>;

/// Computes the realization tables for `solver`'s current strategies, solving flops with
/// `flop_solver`. `cache` is this round's file: it only saves exact flop solves (a spot is read from it when it was
/// solved from the same inputs, and written to it otherwise); the solver's ranges are always the ones used for
/// everything else, so the caller samples the round whether the file exists or not. The leaf net solves nothing and
/// leaves the file alone. `previous` are the last round's tables (for `damping`); the
/// new ones are returned too.
pub fn compute(
    solver: &McSolver,
    settings: &Settings,
    round: usize,
    cache: Option<RoundFile>,
    previous: &Tables,
    flop_solver: FlopSolver,
    progress: &mut dyn FnMut(&str),
) -> Result<(Realization, RoundReport, Tables), String> {
    let mut tables = Tables::new();
    let start = Instant::now();
    let spots = spots(solver)?;
    let ranges_seconds = start.elapsed().as_secs_f64();
    // Averaged rounds see different flops each round (their average then covers more of them).
    let flop_set = if settings.average { flops_for_round(settings.flops, round) } else { flops(settings.flops) };
    let cache = cache.filter(|_| !settings.leafnet);
    // A file that is missing, cut short or of another layout holds nothing: its ends are solved again.
    let mut cached: CacheFile = cache
        .and_then(|c| std::fs::read_to_string(c.path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let mut solved: Vec<Option<(Solved, bool)>> = vec![None; spots.len()];
    // Tables in prize units (tournament payoffs: the ICM / tournament net, `tournament` solves): their two
    // players' means need not add up to zero (gambling between two players hands prize money to the rest of
    // the table), so the zero-sum correction below is for chip shares only.
    let mut prize = vec![false; spots.len()];
    let chip_model = matches!(solver.valuation.model, crate::nash::EquityModel::ChipEv { .. });
    // A cash game's rake (fraction, cap per hand in big blinds): a pot that saw the flop is raked, fold or showdown, so the
    // exact flop solves pay it too, and their players' values add up to the pot minus the rake (not to the pot).
    let rake = match &solver.valuation.model {
        crate::nash::EquityModel::ChipEv { rake: Some(r) } if r.fraction > 0.0 && r.cap > 0 => Some((r.fraction, r.cap as f64 / solver.setup.big_blind as f64)),
        _ => None,
    };
    // Ends whose tables are raked (exact solves under rake): their values do not add up to zero.
    let mut raked = vec![false; spots.len()];
    let mut warning = None;
    if rake.is_some() && (settings.leafnet || settings.leafnet3) {
        let w = "flop values from an unraked net: rake after the flop not counted (the leaf nets were trained without rake)";
        progress(&format!("realization round {round}: WARNING: {w}"));
        warning = Some(w.to_string());
    }
    let mut postflop_solves = 0;
    // The most frequent 2-way ends first, at most `max_spots` of them.
    let mut wanted: Vec<usize> = (0..spots.len())
        .filter(|&i| spots[i].players.len() == 2 && (settings.leafnet || spots[i].frequency >= settings.min_frequency))
        .collect();
    wanted.sort_by(|&a, &b| spots[b].frequency.total_cmp(&spots[a].frequency));
    if !settings.leafnet {
        wanted.truncate(settings.max_spots);
    }
    if settings.leafnet {
        let net = leafnet::shipped()?;
        // `icm`: the tournament net (any tournament model, fed each end's value curve) when there is
        // one, else the ICM net (plain ICM only).
        let tour_net = if settings.leafnet_icm { leafnet::shipped_tour()? } else { None };
        let icm_net = if settings.leafnet_icm && tour_net.is_none() { Some(leafnet::shipped_icm()?) } else { None };
        let icm: Vec<Option<[f64; 2]>> = match icm_net {
            Some(_) => wanted.iter().map(|&i| end_icm_features(solver, &spots[i])).collect::<Result<_, _>>()?,
            None => vec![None; wanted.len()],
        };
        let tour: Vec<Option<[[f64; 4]; 2]>> = match tour_net {
            Some(_) => wanted
                .iter()
                .map(|&i| {
                    let spot = &spots[i];
                    Ok(end_curve(solver, spot, CURVE_POINTS)?.map(|c| leafnet::tournament_features(spot.pot, c.behind, |p, s| c.value_at(p, s))))
                })
                .collect::<Result<_, String>>()?,
            None => vec![None; wanted.len()],
        };
        // The ends are independent: valued on the realization threads (GTOpen PR #228 timed its
        // refresh steps; here the net's rows were the time, one end after another).
        let threads = crate::resources::threads_for(crate::tuning::Workload::Realize);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
        let t_net = Instant::now();
        let valued: Vec<(Solved, bool)> = pool.install(|| {
            wanted
                .par_iter()
                .zip(icm.par_iter().zip(&tour))
                .map(|(&i, (f, tf))| {
                    let t = Instant::now();
                    let (mut s, in_prize) = match (icm_net, f) {
                        _ if tour_net.is_some() && tf.is_some() => {
                            let mut s = tour_net.unwrap().predict_tour(&spots[i], tf.unwrap(), solver.setup.compat);
                            to_end_units(solver, &spots[i], &mut s);
                            (s, true)
                        }
                        (Some(n), Some(f)) => {
                            let mut s = n.predict_icm(&spots[i], *f, solver.setup.compat);
                            to_end_units(solver, &spots[i], &mut s);
                            (s, true)
                        }
                        _ => (net.predict(&spots[i], solver.setup.compat), false),
                    };
                    s.seconds = t.elapsed().as_secs_f64();
                    (s, in_prize)
                })
                .collect()
        });
        for (&i, (s, in_prize)) in wanted.iter().zip(valued) {
            solved[i] = Some((s, false));
            prize[i] = in_prize;
        }
        progress(&format!(
            "realization round {round}: {} 2-way ends valued by the leaf net (ranges {ranges_seconds:.2} s, net {:.2} s on {threads} threads)",
            wanted.len(),
            t_net.elapsed().as_secs_f64()
        ));
        wanted.clear();
    }
    // Three-way ends valued by the three-player net (`leafnet3`, chip EV only); they never feed the kind means.
    let mut net3 = vec![false; spots.len()];
    if settings.leafnet3 {
        let three: Vec<usize> = (0..spots.len()).filter(|&i| spots[i].players.len() == 3).collect();
        if !chip_model {
            progress("realization: the three-player leaf net is chip EV only; three-way ends keep the kind means");
        } else if !three.is_empty() {
            let net = leafnet3::shipped3()?;
            let threads = crate::resources::threads_for(crate::tuning::Workload::Realize);
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
            let t_net = Instant::now();
            let valued: Vec<Solved> = pool.install(|| {
                three
                    .par_iter()
                    .map(|&i| {
                        let t = Instant::now();
                        let mut s = leafnet3::predict3(net, &spots[i], solver.setup.compat);
                        s.seconds = t.elapsed().as_secs_f64();
                        s
                    })
                    .collect()
            });
            for (&i, s) in three.iter().zip(valued) {
                solved[i] = Some((s, false));
                net3[i] = true;
            }
            progress(&format!("realization round {round}: {} three-way ends valued by the three-player leaf net ({:.2} s)", three.len(), t_net.elapsed().as_secs_f64()));
        }
    }
    let total = wanted.len();
    for (done, &i) in wanted.iter().enumerate() {
        let spot = &spots[i];
        crate::interrupt::check()?;
        let curve = if settings.tournament { end_curve(solver, spot, CURVE_POINTS)?.map(std::sync::Arc::new) } else { None };
        let inputs = solve_inputs(spot, &flop_set, settings, curve.as_deref());
        let ranges = key_of(&format!("{:?}", spot.reach));
        if let (Some(c), Some(s)) = (cache, cached.spots.get(&spot.path)) {
            if s.inputs == inputs && (!c.repeatable || s.ranges == ranges) {
                solved[i] = Some((s.solved(), true));
                prize[i] = curve.is_some();
                raked[i] = rake.is_some() && curve.is_none();
                continue;
            }
        }
        let tournament = curve.is_some();
        raked[i] = rake.is_some() && !tournament;
        let mut s = solve_heads_up_raked(spot, &flop_set, settings, flop_solver, curve, if tournament { None } else { rake })?;
        if rake.is_some() && !tournament {
            // Shares of the pot the end pays its winner (the pot minus its rake): the units the solver applies them in.
            to_swing_units(solver, spot, &mut s);
        }
        if tournament {
            // Shares of each player's own swing, into the units the solver applies them in.
            to_end_units(solver, spot, &mut s);
            prize[i] = true;
        }
        postflop_solves += flop_set.len();
        progress(&format!(
            "realization round {round}: spot {}/{total} {} pot {:.2}bb spr {:.2} freq {:.4}: R {:.3}/{:.3} ({:.1}s, {:.2}% pot)",
            done + 1,
            spot.path,
            spot.pot,
            spot.spr(),
            spot.frequency,
            s.postflop[0] / s.checkdown[0].max(1e-12),
            s.postflop[1] / s.checkdown[1].max(1e-12),
            s.seconds,
            s.exploitability_pct
        ));
        cached.spots.insert(spot.path.clone(), Stored::new(&s, inputs, ranges));
        solved[i] = Some((s, false));
    }
    // Nothing that is not a number reaches the preflop solve (a net or a solve that went wrong is an error, with its end).
    for (i, s) in solved.iter().enumerate() {
        if let Some((s, _)) = s {
            if s.delta.iter().flatten().any(|x| !x.is_finite()) {
                return Err(format!("end {}: a flop value that is not a number (from {})", spots[i].path, if net3[i] { "the three-player leaf net" } else if settings.leafnet { "the leaf net" } else { "the flop solves" }));
            }
        }
    }
    if let Some(RoundFile { path, .. }) = cache.filter(|_| postflop_solves > 0) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string(&cached).map_err(|e| e.to_string())?;
        // Written whole, so that a stopped run leaves no half file.
        theta_runtime::files::write_whole(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // Mean tables per kind (role, stack-to-pot class) for the ends not solved.
    let mut kinds: std::collections::BTreeMap<(bool, usize), (Vec<f64>, f64)> = Default::default();
    for (i, s) in solved.iter().enumerate() {
        if spots[i].players.len() != 2 {
            continue;
        }
        if let Some((s, _)) = s {
            for p in 0..2 {
                let e = kinds.entry(kind(&spots[i], p)).or_insert((vec![0.0; NUM_CLASSES], 0.0));
                for c in 0..NUM_CLASSES {
                    e.0[c] += s.delta[p][c] * spots[i].frequency;
                }
                e.1 += spots[i].frequency;
            }
        }
    }
    let any_prize = prize.iter().any(|&p| p);
    let any_raked = raked.iter().any(|&r| r);
    // What the rake takes out of each raked solved end (the sum of its players' postflop minus check-down shares, in the
    // units of its tables), and its frequency-weighted mean for the ends valued by kind means.
    let rake_sum = |i: usize| -> f64 {
        let s = &solved[i].as_ref().unwrap().0;
        s.postflop.iter().zip(&s.checkdown).map(|(p, c)| p - c).sum::<f64>() * swing_factor(solver, &spots[i])
    };
    let (mut taken, mut taken_mass) = (0.0, 0.0);
    for i in (0..spots.len()).filter(|&i| raked[i] && solved[i].is_some()) {
        taken += rake_sum(i) * spots[i].frequency;
        taken_mass += spots[i].frequency;
    }
    let mean_taken = if taken_mass > 0.0 { taken / taken_mass } else { 0.0 };
    let mut ends = Vec::new();
    let mut reports = Vec::new();
    let (mut flop_mass, mut solved_mass) = (0.0, 0.0);
    let (mut change_sum, mut change_mass) = (0.0, 0.0);
    for (i, spot) in spots.iter().enumerate() {
        flop_mass += spot.frequency;
        let k = spot.players.len();
        let (delta, source, cdpf, expl, secs) = match &solved[i] {
            Some((s, from_cache)) => {
                solved_mass += spot.frequency;
                let source = if net3[i] { "leafnet3" } else if *from_cache { "cached" } else { "solved" };
                (s.delta.clone(), source, Some((s.checkdown.clone(), s.postflop.clone())), Some(s.exploitability_pct), Some(s.seconds))
            }
            None => {
                let delta: Option<Vec<Vec<f64>>> = (0..k)
                    .map(|p| kinds.get(&kind(spot, p)).map(|(sum, w)| sum.iter().map(|x| x / w).collect()))
                    .collect();
                let mean = if k == 2 { "kind mean" } else { "kind mean (multiway)" };
                match delta {
                    Some(delta) => (delta, mean, None, None, None),
                    None => (vec![vec![0.0; NUM_CLASSES]; k], "check-down", None, None, None),
                }
            }
        };
        let mut delta = delta;
        if solved[i].is_some() && settings.smooth > 0.0 && k == 2 {
            let floored = |r: &Vec<f64>| r.iter().map(|x| x.max(settings.floor)).collect::<Vec<f64>>();
            let noise = &solved[i].as_ref().unwrap().0.noise;
            delta = (0..2)
                .map(|p| smooth(&delta[p], noise.get(p).map_or(&[][..], |v| &v[..]), &spot.reach[p], &floored(&spot.reach[1 - p]), settings.smooth, solver.setup.compat))
                .collect();
        }
        let prev = previous.get(&spot.path).filter(|p| p.len() == k);
        let mut change = None;
        if let (Some(prev), true) = (prev, solved[i].is_some()) {
            let ch: Vec<f64> = (0..k)
                .map(|p| {
                    let d: Vec<f64> = delta[p].iter().zip(&prev[p]).map(|(a, b)| (a - b) * (a - b)).collect();
                    weighted_mean(&d, &spot.reach[p]).sqrt()
                })
                .collect();
            change_sum += ch.iter().sum::<f64>() / k as f64 * spot.frequency;
            change_mass += spot.frequency;
            change = Some(ch);
        }
        let keep = if settings.average { 1.0 - 2.0 / (round as f64 + 1.0) } else { settings.damping };
        if let Some(prev) = prev.filter(|_| keep > 0.0) {
            for (d, p) in delta.iter_mut().zip(prev) {
                for (x, y) in d.iter_mut().zip(p) {
                    *x = (1.0 - keep) * *x + keep * y;
                }
            }
        }
        if source != "check-down" {
            tables.insert(spot.path.clone(), delta.clone());
        }
        let mut mean: Vec<f64> = (0..k).map(|p| weighted_mean(&delta[p], &spot.reach[p])).collect();
        // Chip shares must add up to nothing: chips are only moved between the players. Prize units need not
        // (the ICM / tournament nets, `tournament` solves; kind means when the solved ends are in prize units):
        // forcing them to zero would hand back to both players the prize money postflop gambling costs them. Raked chip
        // shares add up to what the rake takes (the solve's own total, or the mean of the raked solves for a kind mean):
        // the class tables' range means are not exactly the solve's totals, and nothing may be made.
        let in_prize = if solved[i].is_some() { prize[i] } else { any_prize };
        let rake_leaves = if solved[i].is_some() { raked[i] } else { any_raked };
        if !in_prize {
            let target = match (rake_leaves, solved[i].is_some()) {
                (false, _) => 0.0,
                (true, true) => rake_sum(i),
                (true, false) => mean_taken,
            };
            let excess = (mean.iter().sum::<f64>() - target) / k as f64;
            for m in &mut mean {
                *m -= excess;
            }
        }
        let (checkdown, postflop) = cdpf.unwrap_or_else(|| (vec![0.0; k], mean.clone()));
        let realization =
            (0..k).map(|p| if checkdown[p] > 0.0 { postflop[p] / checkdown[p] } else { f64::NAN }).collect();
        if source != "check-down" {
            ends.push((spot.node, EndRealization { players: spot.players.clone(), delta, mean }));
        }
        reports.push(EndReport {
            node: spot.node,
            path: spot.path.clone(),
            players: spot.players.clone(),
            pot: spot.pot,
            spr: spot.spr(),
            frequency: spot.frequency,
            source: source.into(),
            checkdown,
            postflop,
            realization,
            exploitability_pct: expl,
            largest_gain_pct: solved[i].as_ref().and_then(|(s, _)| s.largest_gain_pct),
            seconds: secs,
            change,
        });
    }
    let realization = Realization::new(solver, &ends)?;
    let solved_count = solved.iter().filter(|s| s.is_some()).count();
    Ok((
        realization,
        RoundReport {
            round,
            ends: reports,
            solved: solved_count,
            postflop_solves,
            seconds: start.elapsed().as_secs_f64(),
            solved_share: if flop_mass > 0.0 { solved_mass / flop_mass } else { 0.0 },
            change: if change_mass > 0.0 { Some(change_sum / change_mass) } else { None },
            warning,
        },
        tables,
    ))
}

/// The cache file of a round: `<dir>/<key>-r<round>.json`.
pub fn cache_path(dir: &Path, key: &str, round: usize) -> PathBuf {
    dir.join(format!("{key}-r{round}.json"))
}

/// FNV-1a hash of `text` as 16 hex digits (a stable cache key).
pub fn key_of(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// The names of the 169 hand classes, in the order of the tables (`AA`, `AKs`, ...).
pub fn class_names() -> Vec<String> {
    (0..NUM_CLASSES).map(class_name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;

    fn spot(ip: &[&str], oop: &[&str], pot: f64, behind: f64) -> Spot {
        let reach = |names: &[&str]| {
            let mut r = vec![0.0; NUM_CLASSES];
            for n in names {
                r[class_index(n).unwrap()] = 1.0;
            }
            r
        };
        // Seat 0 in position against the big blind (seat 7 of 8).
        Spot {
            node: 0,
            path: "toy".into(),
            players: vec![0, 7],
            order: vec![1, 0],
            pot,
            behind: vec![behind, behind],
            reach: vec![reach(ip), reach(oop)],
            frequency: 1.0,
        }
    }

    /// With a stub flop solver (every combo in the range: postflop = check-down + 1 chip for the
    /// player out of position, - 1 for the other; check-down 2 chips each): the requests carry the
    /// spot, the tables are the stub's values as shares of the pot, the flops' weights count.
    /// (theta-api's tests/realize.rs solves real flops.)
    #[test]
    fn solve_heads_up_with_a_stub_solver() {
        let s = spot(&["AKs", "QJo"], &["T9s", "22"], 4.0, 10.0);
        let settings = Settings { floor: 0.0, ..Default::default() };
        let seen = std::sync::Mutex::new(Vec::new());
        let stub = |r: &FlopRequest| -> Result<FlopEvs, String> {
            seen.lock().unwrap().push((r.board.clone(), r.pot, r.eff_stack, r.bets.clone(), r.max_iterations));
            let hands = |p: usize| -> Vec<(usize, f64, f64)> {
                (0..1326).filter(|&c| r.ranges[p][c] > 0.0).map(|c| (c, 2.0 + if p == 0 { 1.0 } else { -1.0 }, 2.0)).collect()
            };
            Ok(FlopEvs { hands: [hands(0), hands(1)], exploitability: 0.04, largest_gain: None, iterations: 40 })
        };
        let r = solve_heads_up(&s, &[("Kc9d5h".into(), 3.0), ("8c5c4d".into(), 1.0)], &settings, &stub).unwrap();
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert!(seen.contains(&("Kc9d5h".to_string(), 4.0, 10.0, Bets::default(), 60)), "{seen:?}");
        // Player 0 of the spot is in position (order [1, 0]): it gets the -1.
        let (aks, t9s) = (class_index("AKs").unwrap(), class_index("T9s").unwrap());
        assert!((r.delta[0][aks] + 0.25).abs() < 1e-12, "{}", r.delta[0][aks]);
        assert!((r.delta[1][t9s] - 0.25).abs() < 1e-12, "{}", r.delta[1][t9s]);
        assert_eq!(r.delta[0][t9s], 0.0, "not in the range");
        assert!((r.checkdown[0] - 0.5).abs() < 1e-12 && (r.postflop[0] - 0.25).abs() < 1e-12, "{:?} {:?}", r.checkdown, r.postflop);
        assert!((r.exploitability_pct - 1.0).abs() < 1e-12, "0.04 chips of a pot of 4");
        assert_eq!(r.iterations, 80);
        assert!(r.noise[0][aks].abs() < 1e-12, "the same value on every flop");
        // Three players: not a 2-way spot.
        let mut three = s.clone();
        three.players.push(3);
        assert!(solve_heads_up(&three, &[("Kc9d5h".into(), 1.0)], &settings, &stub).is_err());
    }

    /// A flop solve that gives a value that is not a number is an error naming the end and the flop: it never reaches
    /// the preflop solve as a flop value. (Until 2026-12-22 it went into the realization tables.)
    #[test]
    fn a_flop_value_that_is_not_a_number_is_an_error() {
        let s = spot(&["AKs", "QJo"], &["T9s", "22"], 4.0, 10.0);
        let settings = Settings { floor: 0.0, ..Default::default() };
        let stub = |r: &FlopRequest| -> Result<FlopEvs, String> {
            let hands = |p: usize| -> Vec<(usize, f64, f64)> {
                (0..1326).filter(|&c| r.ranges[p][c] > 0.0).map(|c| (c, if p == 1 { f64::NAN } else { 2.0 }, 2.0)).collect()
            };
            Ok(FlopEvs { hands: [hands(0), hands(1)], exploitability: 0.04, largest_gain: None, iterations: 40 })
        };
        let e = solve_heads_up(&s, &[("Kc9d5h".into(), 1.0)], &settings, &stub).expect_err("an error");
        assert!(e.contains("end toy flop Kc9d5h") && e.contains("not a number"), "{e}");
    }

    /// Under rake every raked end's players get, on every deal, together what the solve says the rake takes (the sum of
    /// their postflop minus check-down shares): the class tables' range means need not add up to it, and until
    /// 2026-12-22 (with the zero-sum step skipped under rake) the difference made chips. Here a stub whose class
    /// values differ by hand class and whose totals pay 0.2 chips of rake.
    #[test]
    fn raked_ends_pay_exactly_the_rake() {
        use crate::betting::{HandSetup, Rake, RakeType};
        use crate::mc::{McSolver, Rng, Sampling};
        use crate::nash::EquityModel;
        use crate::tree::TreeRules;
        let setup = HandSetup::new(vec![2_000; 2], 100, 50, 0);
        let rake = Rake { fraction: 0.05, cap: 300, kind: RakeType::NoFlopNoDrop };
        let rules = TreeRules::General(Default::default());
        let solver = McSolver::new(setup, EquityModel::ChipEv { rake: Some(rake) }, 2, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let stub = |r: &FlopRequest| -> Result<FlopEvs, String> {
            assert_eq!(r.rake, Some((0.05, 3.0)));
            let hands = |p: usize| -> Vec<(usize, f64, f64)> {
                (0..1326).filter(|&c| r.ranges[p][c] > 0.0).map(|c| (c, r.pot * 0.45 + (c % 7) as f64 * 0.01 - 0.1, r.pot * 0.475)).collect()
            };
            Ok(FlopEvs { hands: [hands(0), hands(1)], exploitability: 0.01, largest_gain: None, iterations: 10 })
        };
        // Two ends solved, the others valued by the kind means of the two.
        let settings = Settings { flops: 1, max_spots: 2, ..Default::default() };
        let (table, report, _) = compute(&solver, &settings, 1, None, &Tables::new(), &stub, &mut |_| {}).unwrap();
        let factor = |e: &EndReport| {
            let spot = Spot { node: e.node, path: e.path.clone(), players: e.players.clone(), order: vec![0, 1], pot: e.pot, behind: vec![], reach: vec![], frequency: 0.0 };
            swing_factor(&solver, &spot)
        };
        let taken = |e: &EndReport| factor(e) * e.postflop.iter().zip(&e.checkdown).map(|(p, c)| p - c).sum::<f64>();
        let solved: Vec<&EndReport> = report.ends.iter().filter(|e| e.source == "solved").collect();
        assert_eq!(solved.len(), 2);
        let mean_taken = solved.iter().map(|e| taken(e) * e.frequency).sum::<f64>() / solved.iter().map(|e| e.frequency).sum::<f64>();
        let mut kinds = 0;
        for e in report.ends.iter().filter(|e| e.source == "solved" || e.source.starts_with("kind mean")) {
            let NodeKind::End(end) = &solver.nodes[e.node].kind else { panic!("not an end") };
            let swing = crate::mc::realization::swing(end);
            let want = swing * if e.source == "solved" { taken(e) } else { mean_taken };
            assert!(want < 0.0, "{}: the rake takes something ({want})", e.path);
            for (a, b) in [(0, 0), (5, 100), (168, 13)] {
                let mut classes = vec![0; 2];
                classes[e.players[0]] = a;
                classes[e.players[1]] = b;
                let got: f64 = e.players.iter().map(|&p| table.adjust(e.node, p, &classes)).sum();
                assert!((got - want).abs() < 1e-9, "{} ({}) classes {a} {b}: the players get {got} together, the rake takes {want}", e.path, e.source);
            }
            kinds += usize::from(e.source != "solved");
        }
        assert!(kinds > 0, "ends valued by kind means");
    }

    /// A 2-way end's tournament value curve agrees with the end's own values where the pot is
    /// won or lost outright (the same valuation), and its swings are the end's; chip EV has none.
    #[test]
    fn end_curve_matches_the_end_values() {
        use crate::betting::HandSetup;
        use crate::mc::{McSolver, Rng, Sampling};
        use crate::nash::EquityModel;
        use crate::tree::TreeRules;
        let setup = HandSetup::new(vec![200_000, 300_000, 150_000, 250_000], 10_000, 5_000, 0);
        let rules = TreeRules::General(Default::default());
        let model = EquityModel::Icm { payouts: vec![0.5, 0.3, 0.2], bounty: None };
        let solver = McSolver::new(setup.clone(), model, 2, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let ends: Vec<Spot> = spots(&solver).unwrap().into_iter().filter(|s| s.players.len() == 2).collect();
        assert!(ends.len() > 3);
        for spot in &ends {
            let curve = end_curve(&solver, spot, CURVE_POINTS).unwrap().expect("a curve under ICM");
            assert!(curve.stacks.windows(2).all(|w| w[1] > w[0]));
            let NodeKind::End(end) = &solver.nodes[spot.node].kind else { panic!("not an end") };
            for (k, &seat) in [spot.players[spot.order[0]], spot.players[spot.order[1]]].iter().enumerate() {
                let values: Vec<f64> = (0..end.outcome_count()).map(|o| end.equity(o)[seat]).collect();
                let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| (a.min(v), b.max(v)));
                let sw = curve.swing(spot.pot)[k];
                assert!((sw - (hi - lo)).abs() < 1e-9, "{}: swing {sw} vs the end's {}", spot.path, hi - lo);
                let win = curve.value_at(k, if k == 0 { curve.behind[0] + spot.pot } else { curve.behind[0] });
                assert!((win - hi).abs() < 1e-9, "{}: win {win} vs {hi}", spot.path);
            }
        }
        let chips = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 2, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let s = spots(&chips).unwrap().into_iter().find(|s| s.players.len() == 2).unwrap();
        assert!(end_curve(&chips, &s, CURVE_POINTS).unwrap().is_none());
    }

    /// `leafnet3` values every three-way end with the three-player net (here a net of zero weights, from
    /// THETA_LEAFNET3): each gets the source "leafnet3" and a zero table, the check-down, so a zero net is the plain
    /// solve; the 2-way ends and their kind means are untouched (none solved here: they stay check-down).
    #[test]
    fn three_player_net_values_the_three_way_ends() {
        use crate::betting::HandSetup;
        use crate::mc::{McSolver, Rng, Sampling};
        use crate::nash::EquityModel;
        use crate::tree::TreeRules;
        let dir = theta_runtime::tempdir::TempDir::new("leafnet3");
        let path = dir.path().join("zero.tdat");
        let mut m = leafnet::Mlp::new(&[leafnet3::INPUTS3, 4, 4, 1], 1);
        m.params.iter_mut().flatten().for_each(|x| *x = 0.0);
        let net = leafnet::LeafNet { mean: vec![0.0; leafnet3::INPUTS3], std: vec![1.0; leafnet3::INPUTS3], nets: vec![m], meta: serde_json::json!({}) };
        std::fs::write(&path, net.to_bytes()).unwrap();
        std::env::set_var("THETA_LEAFNET3", &path);
        let setup = HandSetup::new(vec![400_000; 4], 10_000, 5_000, 0);
        let rules = TreeRules::Simple(crate::tree::SimpleRules { flats: vec![1, 1, 0, 0, 0], sb_complete: true, ..Default::default() });
        let solver = McSolver::new(setup, EquityModel::ChipEv { rake: None }, 3, &rules, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap();
        let three = spots(&solver).unwrap().iter().filter(|s| s.players.len() == 3).count();
        assert!(three > 0, "the tree has three-way ends");
        let stub = |_: &FlopRequest| -> Result<FlopEvs, String> { Err("no flop solves in this test".into()) };
        let settings = Settings { leafnet3: true, max_spots: 0, ..Default::default() };
        let (_, report, tables) = compute(&solver, &settings, 1, None, &Tables::new(), &stub, &mut |_| {}).unwrap();
        let net_ends: Vec<&EndReport> = report.ends.iter().filter(|e| e.source == "leafnet3").collect();
        assert_eq!(net_ends.len(), three);
        assert!(report.ends.iter().all(|e| (e.source == "leafnet3") == (e.players.len() == 3)));
        for e in net_ends {
            assert!(tables[&e.path].iter().flatten().all(|&x| x == 0.0));
            assert!(e.postflop.iter().all(|&x| x == 0.0));
        }
        // Off: the three-way ends are check-down (no 2-way end solved, so no kind mean either).
        let off = Settings { max_spots: 0, ..Default::default() };
        let (_, report, _) = compute(&solver, &off, 1, None, &Tables::new(), &stub, &mut |_| {}).unwrap();
        assert!(report.ends.iter().all(|e| e.source == "check-down"));
    }

    /// A table that the features explain exactly is kept by the smoothing at any strength;
    /// strength 0 keeps any table; noise only moves the classes it is in, toward the fit.
    #[test]
    fn smoothing_keeps_what_the_features_explain() {
        let opponent: Vec<f64> = (0..NUM_CLASSES).map(|c| if c % 3 == 0 { 1.0 } else { 0.2 }).collect();
        let own = vec![0.5; NUM_CLASSES];
        let eq = equity_vs(&opponent, Compat::Hrc);
        let exact: Vec<f64> = (0..NUM_CLASSES).map(|c| { let f = features(c, eq[c]); 0.1 * f[1] - 0.05 * f[4] + 0.02 * f[8] }).collect();
        for strength in [0.0, 0.5, 1.0] {
            let s = smooth(&exact, &[], &own, &opponent, strength, Compat::Hrc);
            let err = s.iter().zip(&exact).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            assert!(err < 1e-6, "strength {strength}: {err}");
        }
        let mut noisy = exact.clone();
        noisy[40] += 0.2;
        assert_eq!(smooth(&noisy, &[], &own, &opponent, 0.0, Compat::Hrc), noisy);
        let half = smooth(&noisy, &[], &own, &opponent, 0.5, Compat::Hrc);
        assert!(half[40] < noisy[40] && half[40] > exact[40], "{} {}", half[40], exact[40]);
        // Per-class noise: only the noisy class is shrunk (much); a class without noise stays.
        let mut noise = vec![0.0; NUM_CLASSES];
        noise[40] = 0.04;
        let eb = smooth(&noisy, &noise, &own, &opponent, 1.0, Compat::Hrc);
        assert!((eb[40] - exact[40]).abs() < (noisy[40] - exact[40]).abs() * 0.5, "{}", eb[40]);
    }

    #[test]
    fn rounds_draw_other_flops() {
        assert_eq!(flops_for_round(8, 1), flops(8));
        let (a, b) = (flops_for_round(8, 2), flops_for_round(8, 3));
        assert_ne!(a, flops(8));
        assert_ne!(a, b);
        for f in [a, b] {
            assert_eq!(f.iter().map(|x| x.1).sum::<f64>(), 8.0);
        }
        assert_eq!(flops_for_round(44, 5), flops(44));
    }

    #[test]
    fn flop_draws_follow_the_weights() {
        let all = flops(44);
        assert_eq!(all.iter().map(|f| f.1).sum::<f64>(), 22_100.0);
        let some = flops(8);
        assert_eq!(some.iter().map(|f| f.1).sum::<f64>(), 8.0);
        assert_eq!(some[0].0, "AcTc6d");
    }
}
