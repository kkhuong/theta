//! Tournament continuation values ("ICM Out!", Li & Huang, arXiv 2608.09586): the value of a
//! stack vector is what the players win by playing the rest of the tournament, solved, instead
//! of the ICM formula. Experiment E1, `results/experiments_2026-12-14.md`.
//!
//! Model: the last `players` (2 to 4) of a tournament play push/fold hands at fixed blinds and
//! ante until one is left. A state is the stacks in seat order of the next hand (theta's order:
//! the big blind last; heads-up the button first). Its value `V(s)` (each player's expected
//! prize money still to come, summing to the prizes of the places still open) solves
//!
//!   `V(s)` = the equilibrium value of the push/fold hand at `s` whose ends pay the prizes of
//!            the players busted in it plus `V(next hand's stacks)` to the survivors,
//!
//! a fixed point over all states, computed by value iteration ("VI-FP", Ganzfried & Sandholm
//! 2008): `V` starts at ICM; each sweep solves every state's hand with theta's push/fold Nash
//! solver (`nash::Solver`, Fictitious Play, warm-started from the previous sweep) against the
//! current `V`, then replaces `V`. Fewer players are solved first (`V` with one player left is
//! the first prize).
//!
//! A big blind who busts with three or more players left leaves a dead small blind in the next hand. Such a hand is a state of its
//! own (`Table::dead`), but not one the fixed point goes through: it is followed by a normal hand, or by one with fewer players. So
//! its values are one more solve of each state against the finished `V`, made when a hand can lead there ([`Table::value_dead`]).
//!
//! Chip discretisation: the states are the grid of stack vectors in multiples of
//! `unit = total / steps` (every stack at least one unit). A hand's end stacks fall between grid
//! points; their value is interpolated linearly on the simplex grid (Kuhn's triangulation of the
//! first `k - 1` stacks; the last is the total minus the others). Stacks below one unit are
//! valued as one unit. `steps` trades accuracy for time (states: `C(steps - 1, k - 1)`).
//!
//! Convergence: the sweep stops when no value moved by more than `tol` (default 1e-4 of the
//! prize pool) or after `max_sweeps`; each hand is solved until every player's exploitability is
//! below `hand_tol` (default 1e-4 of the pool) or `hand_iters` iterations. Both are reported
//! (`Report`).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::betting::{AnteType, Compat, HandSetup};
use crate::equity;
use crate::nash::{AlgorithmKind, EquityModel, Solver};

/// What a continuation table is built for.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    /// Prizes from first place down (only the first `players` matter).
    pub payouts: Vec<f64>,
    /// Chips in play (theta's stack units: hundredths of a chip).
    pub total: i64,
    pub big_blind: i64,
    pub small_blind: i64,
    pub ante: i64,
    pub ante_type: AnteType,
    /// Most players solved (2 to 4).
    pub players: usize,
    /// Grid steps of the total per player count `k` (`steps[k - 2]`).
    pub steps: Vec<usize>,
    /// Sweep tolerance and cap, hand tolerance (prize units) and iteration cap.
    pub tol: f64,
    pub max_sweeps: usize,
    pub hand_tol: f64,
    pub hand_iters: usize,
    /// Policy-evaluation sweeps after each solving sweep (modified policy iteration: the
    /// strategies fixed, `V` re-evaluated until it moves by less than `tol`); 0: plain value
    /// iteration.
    pub eval_sweeps: usize,
    /// Most players in a pot in the solved hands (3; 2 is about 10x faster: a third player
    /// folds after a jam and a call).
    pub max_active: usize,
    /// The mode of the solved hands (the hand's [`HandSetup::compat`]).
    pub compat: Compat,
}

impl Spec {
    /// Defaults for `players` left with `total` chips: grids of 160 / 60 / 24 steps for 2 / 3 / 4
    /// players, tolerances 1e-4 of the prize pool.
    pub fn new(payouts: &[f64], total: i64, setup: &HandSetup, players: usize) -> Spec {
        let pool: f64 = payouts.iter().take(players.max(1)).sum();
        Spec {
            payouts: payouts.to_vec(),
            total,
            big_blind: setup.big_blind,
            small_blind: setup.small_blind,
            ante: setup.ante,
            ante_type: setup.ante_type,
            players,
            steps: vec![160, 60, 24],
            tol: 1e-4 * pool,
            max_sweeps: 200,
            hand_tol: 2.5e-4 * pool,
            hand_iters: 3000,
            eval_sweeps: 50,
            max_active: 3,
            compat: setup.compat,
        }
    }
}

/// What a user chooses (`equity.model` `continuation`; 0 = the default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    /// Most players solved, 2 to 4 (default: the players at the table, at most 3). With more
    /// players left the stacks are valued by ICM.
    pub players: usize,
    /// Grid steps of the chips in play with 3 players (default 60; 2 players get 8/3 as many,
    /// 4 players 24).
    pub steps: usize,
    /// Players in a pot in the solved future hands: 2 (default, about 10x faster) or 3.
    pub max_active: usize,
}

impl Options {
    /// Players, steps and players in a pot, with the defaults where they are 0, at a table of `players`.
    pub fn filled(&self, players: usize) -> (usize, usize, usize) {
        let or = |x: usize, y: usize| if x == 0 { y } else { x };
        (or(self.players, players.clamp(2, 3)), or(self.steps, 60), or(self.max_active, 2))
    }

    /// The spec of a table for `setup`'s blinds and `total` chips in play.
    pub fn spec(&self, payouts: &[f64], total: i64, setup: &HandSetup) -> Result<Spec, String> {
        let (players, steps, max_active) = self.filled(setup.players());
        if !(2..=4).contains(&players) {
            return Err("continuation: players must be 2 to 4".into());
        }
        if !(6..=400).contains(&steps) {
            return Err("continuation: steps must be 6 to 400".into());
        }
        if !(2..=3).contains(&max_active) {
            return Err("continuation: max_active must be 2 or 3".into());
        }
        let mut spec = Spec::new(payouts, total, setup, players);
        spec.steps = vec![steps * 8 / 3, steps, 24.min(steps)];
        spec.max_active = max_active;
        spec.hand_iters = 400;
        Ok(spec)
    }
}

/// One player count's grid: the value of every state.
#[derive(Debug, Clone)]
pub struct Grid {
    pub k: usize,
    pub steps: usize,
    /// Chips per step (theta's units).
    pub unit: f64,
    pub values: HashMap<Vec<u16>, Vec<f64>>,
}

/// How a table's value iteration went, per player count.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// (players, states, sweeps, last largest change, largest hand exploitability, seconds).
    pub grids: Vec<(usize, usize, usize, f64, f64, f64)>,
}

/// The solved continuation values.
#[derive(Debug, Clone)]
pub struct Table {
    pub spec: Spec,
    /// `grids[k - 2]` for k = 2..=players.
    pub grids: Vec<Grid>,
    pub report: Report,
    /// The same states with a dead small blind (`dead[k - 2]`, from three players on), solved when first asked for.
    dead: Vec<OnceLock<Result<Arc<Grid>, String>>>,
}

/// Every composition of `steps` into `k` parts of at least 1, in a fixed order.
pub fn states(k: usize, steps: usize) -> Vec<Vec<u16>> {
    fn rec(k: usize, left: usize, cur: &mut Vec<u16>, out: &mut Vec<Vec<u16>>) {
        if k == 1 {
            cur.push(left as u16);
            out.push(cur.clone());
            cur.pop();
            return;
        }
        for x in 1..=left.saturating_sub(k - 1) {
            cur.push(x as u16);
            rec(k - 1, left - x, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    if steps >= k {
        rec(k, steps, &mut Vec::new(), &mut out);
    }
    out
}

impl Grid {
    /// Value of real-valued grid coordinates `x` (summing to `steps`), interpolated on Kuhn's
    /// triangulation of the first `k - 1` coordinates.
    fn interpolate(&self, x: &[f64]) -> Vec<f64> {
        let k = self.k;
        let t = self.steps as f64;
        // At least one unit each, renormalised to the total.
        let mut x: Vec<f64> = x.iter().map(|&v| v.max(1.0)).collect();
        let sum: f64 = x.iter().sum();
        if sum > t {
            // Take the excess from the stacks above one unit, in proportion.
            let free: f64 = x.iter().map(|&v| v - 1.0).sum();
            let cut = (sum - t) / free.max(1e-12);
            for v in x.iter_mut() {
                *v = 1.0 + (*v - 1.0) * (1.0 - cut);
            }
        }
        let d = k - 1;
        let base: Vec<i64> = x[..d].iter().map(|v| v.floor() as i64).collect();
        let frac: Vec<f64> = x[..d].iter().zip(&base).map(|(v, b)| v - *b as f64).collect();
        let mut order: Vec<usize> = (0..d).collect();
        order.sort_by(|&a, &b| frac[b].partial_cmp(&frac[a]).unwrap());
        let mut out = vec![0.0; k];
        let mut vertex = base.clone();
        let add = |vertex: &[i64], w: f64, out: &mut [f64]| {
            if w <= 0.0 {
                return;
            }
            let v = self.at(vertex);
            for (o, x) in out.iter_mut().zip(v) {
                *o += w * x;
            }
        };
        let w0 = 1.0 - frac[order[0]];
        add(&vertex, w0, &mut out);
        for j in 0..d {
            vertex[order[j]] += 1;
            let w = frac[order[j]] - if j + 1 < d { frac[order[j + 1]] } else { 0.0 };
            add(&vertex, w, &mut out);
        }
        out
    }

    /// The value of the grid state with first coordinates `first` (the last is the rest),
    /// moved inside the grid when it falls outside.
    fn at(&self, first: &[i64]) -> &[f64] {
        let k = self.k;
        let t = self.steps as i64;
        let mut s: Vec<i64> = first.iter().map(|&v| v.max(1)).collect();
        // The last stack must be at least one unit: take from the largest.
        loop {
            let rest = t - s.iter().sum::<i64>();
            if rest >= 1 {
                s.push(rest);
                break;
            }
            let i = (0..k - 1).max_by_key(|&i| s[i]).unwrap();
            s[i] -= 1;
        }
        let key: Vec<u16> = s.iter().map(|&v| v as u16).collect();
        self.values.get(&key).map(|v| &v[..]).expect("grid state")
    }
}

impl Table {
    /// Each player's value (seat order of the next hand) for `stacks` (theta's units); one
    /// player left: the first prize. `None` for more players than the table solves.
    pub fn value(&self, stacks: &[i64]) -> Option<Vec<f64>> {
        let k = stacks.len();
        if k == 1 {
            return Some(vec![self.spec.payouts.first().copied().unwrap_or(0.0)]);
        }
        let g = self.grids.get(k.checked_sub(2)?)?;
        let total: f64 = stacks.iter().map(|&s| s as f64).sum();
        let x: Vec<f64> = stacks.iter().map(|&s| s as f64 / total * g.steps as f64).collect();
        Some(g.interpolate(&x))
    }

    /// [`Self::value`] when the next hand has a dead small blind (the big blind busted; three or more players left: with two
    /// there is none). Solves the states' hands on first use; `threads`: for that.
    pub fn value_dead(&self, stacks: &[i64], threads: usize) -> Result<Option<Vec<f64>>, String> {
        let k = stacks.len();
        if k < 3 || k - 2 >= self.grids.len() {
            return Ok(self.value(stacks));
        }
        let total: f64 = stacks.iter().map(|&s| s as f64).sum();
        let g = self.dead_grid(k, threads)?;
        let x: Vec<f64> = stacks.iter().map(|&s| s as f64 / total * g.steps as f64).collect();
        Ok(Some(g.interpolate(&x)))
    }

    /// The values of `k` players' states with a dead small blind: each state's hand solved once against the finished table.
    fn dead_grid(&self, k: usize, threads: usize) -> Result<Arc<Grid>, String> {
        let solve = || -> Result<Arc<Grid>, String> {
            let g = &self.grids[k - 2];
            let all = states(k, g.steps);
            let model = EquityModel::Continuation { payouts: self.spec.payouts.clone(), options: Default::default(), table: Handle(Some(Arc::new(self.clone()))) };
            let mut solvers: Vec<Option<Solver>> = (0..all.len()).map(|_| None).collect();
            let solved = solve_states(&self.spec, &all, true, g.unit, &model, &mut solvers, threads, true)?;
            let values = all.into_iter().zip(solved.into_iter().map(|(v, _)| v)).collect();
            Ok(Arc::new(Grid { k, steps: g.steps, unit: g.unit, values }))
        };
        self.dead[k - 2].get_or_init(solve).clone()
    }

    /// Solve the table (value iteration per player count, 2 first). `progress` gets each sweep's
    /// (players, sweep, largest change).
    pub fn build(spec: Spec, threads: usize, progress: &mut dyn FnMut(usize, usize, f64)) -> Result<Table, String> {
        if !(2..=4).contains(&spec.players) {
            return Err("continuation: 2 to 4 players".into());
        }
        let mut table = Table { spec: spec.clone(), grids: Vec::new(), report: Report::default(), dead: vec![OnceLock::new(); spec.players - 1] };
        for k in 2..=spec.players {
            let started = std::time::Instant::now();
            let steps = spec.steps.get(k - 2).copied().unwrap_or(24);
            let unit = spec.total as f64 / steps as f64;
            let all = states(k, steps);
            // ICM start.
            let payouts: Vec<f64> = spec.payouts.clone();
            let icm = |s: &[u16]| -> Vec<f64> {
                let chips: Vec<f64> = s.iter().map(|&v| v as f64 * unit).collect();
                equity::icm(&chips, &payouts[..payouts.len().min(k)])
            };
            let values: HashMap<Vec<u16>, Vec<f64>> = all.iter().map(|s| (s.clone(), icm(s))).collect();
            table.grids.push(Grid { k, steps, unit, values });
            let mut solvers: Vec<Option<Solver>> = (0..all.len()).map(|_| None).collect();
            let (mut sweeps, mut change, mut worst_hand) = (0, f64::MAX, 0.0f64);
            while sweeps < spec.max_sweeps && change > spec.tol {
                let snapshot = Arc::new(table.clone());
                let model = EquityModel::Continuation { payouts: spec.payouts.clone(), options: Default::default(), table: Handle(Some(snapshot)) };
                let results = solve_states(&spec, &all, false, unit, &model, &mut solvers, threads, true)?;
                change = 0.0;
                worst_hand = 0.0;
                let g = table.grids.last_mut().unwrap();
                for (s, (v, e)) in all.iter().zip(results) {
                    let old = g.values.get_mut(s).unwrap();
                    for (o, n) in old.iter_mut().zip(&v) {
                        change = change.max((n - *o).abs());
                        *o = *n;
                    }
                    worst_hand = worst_hand.max(e);
                }
                sweeps += 1;
                progress(k, sweeps, change);
                // Policy evaluation with the strategies just found.
                for _ in 0..spec.eval_sweeps {
                    let snapshot = Arc::new(table.clone());
                    let model = EquityModel::Continuation { payouts: spec.payouts.clone(), options: Default::default(), table: Handle(Some(snapshot)) };
                    let results = solve_states(&spec, &all, false, unit, &model, &mut solvers, threads, false)?;
                    let mut moved = 0.0f64;
                    let g = table.grids.last_mut().unwrap();
                    for (s, (v, _)) in all.iter().zip(results) {
                        let old = g.values.get_mut(s).unwrap();
                        for (o, n) in old.iter_mut().zip(&v) {
                            moved = moved.max((n - *o).abs());
                            *o = *n;
                        }
                    }
                    if moved < spec.tol {
                        break;
                    }
                }
            }
            if (3..spec.players).contains(&k) {
                // The next count's hands lead there: solved once here, not in every sweep's snapshot.
                table.dead_grid(k, threads)?;
            }
            table.report.grids.push((k, all.len(), sweeps, change, worst_hand, started.elapsed().as_secs_f64()));
        }
        Ok(table)
    }
}

/// The setup of a grid state (`s` in steps of `unit`).
pub fn setup_of(spec: &Spec, s: &[u16], unit: f64) -> HandSetup {
    let k = s.len();
    let mut stacks: Vec<i64> = s.iter().map(|&v| (v as f64 * unit).round() as i64).collect();
    // Keep the total exact.
    let diff = spec.total - stacks.iter().sum::<i64>();
    stacks[k - 1] += diff;
    let mut setup = HandSetup::new(stacks, spec.big_blind, spec.small_blind, spec.ante).with_compat(spec.compat);
    setup.ante_type = spec.ante_type;
    setup
}

/// Solve every state's hand (`dead`: with a dead small blind) against `model`; (values, largest exploitability) per state.
#[allow(clippy::too_many_arguments)]
fn solve_states(
    spec: &Spec,
    all: &[Vec<u16>],
    dead: bool,
    unit: f64,
    model: &EquityModel,
    solvers: &mut [Option<Solver>],
    threads: usize,
    iterate: bool,
) -> Result<Vec<(Vec<f64>, f64)>, String> {
    let threads = threads.max(1);
    let chunk = all.len().div_ceil(threads).max(1);
    let results: Vec<Result<Vec<(Vec<f64>, f64)>, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = all
            .chunks(chunk)
            .zip(solvers.chunks_mut(chunk))
            .map(|(states, slots)| {
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(states.len());
                    for (s, slot) in states.iter().zip(slots.iter_mut()) {
                        out.push(if iterate { solve_hand(spec, s, dead, unit, model, slot)? } else { evaluate_hand(s, model, slot)? });
                    }
                    Ok(out)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("continuation worker")).collect()
    });
    let mut out = Vec::with_capacity(all.len());
    for r in results {
        out.extend(r?);
    }
    Ok(out)
}

/// Solve one state's hand (`dead`: with a dead small blind) to `hand_tol`, warm-started from `slot`; its values and largest
/// exploitability.
pub fn solve_hand(spec: &Spec, s: &[u16], dead: bool, unit: f64, model: &EquityModel, slot: &mut Option<Solver>) -> Result<(Vec<f64>, f64), String> {
    let k = s.len();
    match slot {
        Some(solver) => {
            solver.revalue(model.clone())?;
            solver.reheat(20.0);
        }
        None => {
            let mut setup = setup_of(spec, s, unit);
            setup.skip_sb = dead;
            *slot = Some(Solver::new(setup, model.clone(), spec.max_active.clamp(2, 3).min(k), AlgorithmKind::FictitiousPlay)?);
        }
    }
    let solver = slot.as_mut().unwrap();
    let t0 = std::time::Instant::now();
    let measure = |solver: &Solver| -> Result<f64, String> {
        theta_runtime::gains::worst_gain(&(0..k).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, String>>()?)
    };
    // Warm starts are often already within tolerance: measure first, then iterate in doubling
    // chunks (an exploitability costs about an iteration per player).
    let mut worst = measure(solver)?;
    let (mut done, mut chunk) = (0, 25);
    while worst > spec.hand_tol && done < spec.hand_iters {
        solver.iterate(chunk)?;
        done += chunk;
        chunk = (chunk * 2).min(1000);
        worst = measure(solver)?;
    }
    if std::env::var("THETA_CONT_DEBUG").is_ok() {
        eprintln!("hand {s:?}: {done} iterations, worst {worst:.1}, {:.3}s", t0.elapsed().as_secs_f64());
    }
    let v = (0..k).map(|p| solver.ev(p)).collect::<Result<Vec<f64>, String>>()?;
    Ok((v, worst))
}

/// The values of a solved state's hand under `model`, its strategies kept.
fn evaluate_hand(s: &[u16], model: &EquityModel, slot: &mut Option<Solver>) -> Result<(Vec<f64>, f64), String> {
    let solver = slot.as_mut().ok_or("evaluate before solve")?;
    solver.revalue(model.clone())?;
    let v = (0..s.len()).map(|p| solver.ev(p)).collect::<Result<Vec<f64>, String>>()?;
    Ok((v, 0.0))
}

/// A shared table in an `EquityModel` (compared by its spec).
#[derive(Clone, Default)]
pub struct Handle(pub Option<Arc<Table>>);

impl std::fmt::Debug for Handle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.0 {
            Some(t) => write!(f, "Continuation({} players)", t.spec.players),
            None => write!(f, "Continuation(unbuilt)"),
        }
    }
}

impl PartialEq for Handle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.spec == b.spec,
            (None, None) => true,
            _ => false,
        }
    }
}

/// Tables built in this process, by spec (a build takes seconds to minutes).
pub fn cached(spec: &Spec, threads: usize) -> Result<Arc<Table>, String> {
    static CACHE: OnceLock<Mutex<Vec<Arc<Table>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(t) = cache.lock().unwrap().iter().find(|t| t.spec == *spec) {
        return Ok(t.clone());
    }
    let t = Arc::new(Table::build(spec.clone(), threads, &mut |_, _, _| {})?);
    cache.lock().unwrap().push(t.clone());
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositions() {
        assert_eq!(states(3, 5).len(), 6); // C(4, 2)
        assert_eq!(states(2, 10).len(), 9);
        assert!(states(4, 24).iter().all(|s| s.iter().map(|&v| v as usize).sum::<usize>() == 24 && s.iter().all(|&v| v >= 1)));
    }

    #[test]
    fn interpolation_is_exact_at_grid_points_and_linear_between() {
        let mut values = HashMap::new();
        for s in states(3, 12) {
            // A linear function of the stacks.
            values.insert(s.clone(), vec![s[0] as f64 * 2.0 + 1.0, s[1] as f64 - s[2] as f64, 7.0]);
        }
        let g = Grid { k: 3, steps: 12, unit: 1.0, values };
        let v = g.interpolate(&[3.0, 4.0, 5.0]);
        assert!((v[0] - 7.0).abs() < 1e-12 && (v[1] + 1.0).abs() < 1e-12);
        let v = g.interpolate(&[3.25, 4.5, 4.25]);
        assert!((v[0] - 7.5).abs() < 1e-9 && (v[1] - 0.25).abs() < 1e-9 && (v[2] - 7.0).abs() < 1e-12, "{v:?}");
    }

    /// A model whose payouts are not numbers: an error on a fresh hand and on a warm-started one, never "exploitable by 0".
    #[test]
    fn a_hand_with_a_nan_value_is_an_error() {
        let setup = HandSetup::new(vec![1000, 1000], 100, 50, 0);
        let spec = Spec { hand_iters: 50, max_active: 2, ..Spec::new(&[2.0, 1.0], 2000, &setup, 2) };
        let good = EquityModel::Icm { payouts: vec![2.0, 1.0], bounty: None };
        for bad in [f64::NAN, f64::INFINITY] {
            let broken = EquityModel::Icm { payouts: vec![bad, 1.0], bounty: None };
            assert!(solve_hand(&spec, &[80, 80], false, 12.5, &broken, &mut None).is_err(), "{bad}: a fresh hand");
            let mut slot = None;
            assert!(solve_hand(&spec, &[80, 80], false, 12.5, &good, &mut slot).unwrap().1.is_finite());
            assert!(solve_hand(&spec, &[80, 80], false, 12.5, &broken, &mut slot).is_err(), "{bad}: midway");
        }
    }

    /// A big blind busted with three left: the value is that of the hand with nobody in the small blind, solved here on its own at a
    /// state of the grid. The button, who would have paid the next small blind in it, and everybody else share the prizes.
    #[test]
    fn a_dead_small_blind_is_a_hand_of_its_own() {
        let setup = HandSetup::new(vec![300_000; 4], 60_000, 30_000, 6_000).with_compat(Compat::Fixed);
        let spec = Options { players: 4, steps: 8, max_active: 2 }.spec(&[50.0, 30.0, 20.0], 1_200_000, &setup).unwrap();
        let table = Arc::new(Table::build(spec.clone(), 4, &mut |_, _, _| {}).unwrap());
        assert!(table.dead[1].get().is_some(), "four players lead to three with a dead small blind");
        let model = EquityModel::Continuation { payouts: spec.payouts.clone(), options: Default::default(), table: Handle(Some(table.clone())) };
        let mut largest = 0.0f64;
        for s in [[3u16, 3, 2], [1, 5, 2], [4, 2, 2]] {
            let mut hand = setup_of(&spec, &s, 150_000.0);
            let live = table.value(&hand.stacks).unwrap();
            let dead = table.value_dead(&hand.stacks, 2).unwrap().unwrap();
            assert!((dead.iter().sum::<f64>() - 100.0).abs() < 1e-6, "{dead:?}");
            hand.skip_sb = true;
            let mut solver = Solver::new(hand, model.clone(), 2, AlgorithmKind::FictitiousPlay).unwrap();
            solver.iterate(2000).unwrap();
            // The table's hands stop at 0.025 of the pool, so a player may be a little further off than that.
            for p in 0..3 {
                let own = solver.ev(p).unwrap();
                assert!((dead[p] - own).abs() < 0.08, "{s:?}: {dead:?}, player {p} on its own {own}");
                largest = largest.max((dead[p] - live[p]).abs());
            }
        }
        assert!(largest > 0.15, "no difference from a posted small blind: {largest}");
        // Two players have no dead small blind.
        assert_eq!(table.value_dead(&[500_000, 700_000], 1).unwrap(), table.value(&[500_000, 700_000]));
    }

    /// Which ends lead to a dead small blind, at tables of three to five with an ante from everybody or from the big blind: the end is
    /// worth the table's value of the next hand, with the seats and the small blind the rules of play give (written out by hand), to
    /// the last bit. The hands with a dead small blind are also solved here on their own.
    #[test]
    fn only_a_busted_big_blind_leaves_a_dead_small_blind() {
        use crate::nash::Valuation;
        for (ante, ante_type) in [(6_000, AnteType::Regular), (60_000, AnteType::BigBlindBlindFirst)] {
            let mut setup = HandSetup::new(vec![240_000; 5], 60_000, 30_000, ante).with_compat(Compat::Fixed);
            setup.ante_type = ante_type;
            let spec = Options { players: 4, steps: 8, max_active: 2 }.spec(&[50.0, 30.0, 20.0], 1_200_000, &setup).unwrap();
            let table = Arc::new(Table::build(spec.clone(), 4, &mut |_, _, _| {}).unwrap());
            let model = EquityModel::Continuation { payouts: spec.payouts.clone(), options: Default::default(), table: Handle(Some(table.clone())) };
            // (what, chips left in units of 150,000, the big blind last; the next hand's seats; nobody posts its small blind)
            type Case = (&'static str, &'static [i64], &'static [usize], bool);
            let cases: &[Case] = &[
                ("5 left 4, big blind busts", &[2, 1, 3, 2, 0], &[1, 2, 3, 0], true),
                ("5 left 4, small blind busts", &[2, 1, 3, 0, 2], &[1, 2, 4, 0], false),
                ("5 left 3, both blinds bust", &[2, 1, 5, 0, 0], &[1, 2, 0], true),
                ("4 left 3, big blind busts", &[3, 1, 4, 0], &[1, 2, 0], true),
                ("4 left 3, small blind busts", &[3, 1, 0, 4], &[1, 3, 0], false),
                ("4 left 3, button busts", &[3, 0, 1, 4], &[2, 3, 0], false),
                ("4, a short big blind lives", &[3, 2, 2, 1], &[1, 2, 3, 0], false),
                ("4 left 2, both blinds bust", &[3, 5, 0, 0], &[1, 0], false),
                ("3 left 2, big blind busts", &[3, 5, 0], &[1, 0], false),
            ];
            for &(what, left, seats, dead) in cases {
                let stacks: Vec<i64> = left.iter().map(|&x| x * 150_000).collect();
                // One who busts had a unit from the winner, so the total is that of the table.
                let busted = left.iter().filter(|&&x| x == 0).count() as i64;
                let winner = (0..left.len()).max_by_key(|&i| left[i]).unwrap();
                let mut hand = setup.clone();
                hand.stacks = stacks.iter().enumerate().map(|(i, &x)| if x == 0 { 150_000 } else if i == winner { x - busted * 150_000 } else { x }).collect();
                let end = crate::betting::EndState {
                    busted_by: left.iter().map(|&x| (x == 0).then(|| vec![winner])).collect(),
                    stacks: stacks.clone(),
                    split: false,
                    contestants: 2,
                };
                let got = Valuation::new(model.clone(), &hand).unwrap().end(&hand, &end).unwrap();
                let next: Vec<i64> = seats.iter().map(|&s| stacks[s]).collect();
                let (live, no_small_blind) = (table.value(&next).unwrap(), table.value_dead(&next, 2).unwrap().unwrap());
                let survivors: Vec<f64> = seats.iter().map(|&s| got[s]).collect();
                assert_eq!(survivors, if dead { &no_small_blind[..] } else { &live[..] }, "{what}, {ante_type:?}");
                assert_eq!(live != no_small_blind, seats.len() > 2, "{what}: the two are different hands");
                if dead {
                    let mut hand = setup.clone();
                    (hand.stacks, hand.skip_sb) = (next, true);
                    let mut solver = Solver::new(hand, model.clone(), 2, AlgorithmKind::FictitiousPlay).unwrap();
                    solver.iterate(1500).unwrap();
                    for (p, v) in survivors.iter().enumerate() {
                        let own = solver.ev(p).unwrap();
                        assert!((v - own).abs() < 0.12, "{what}, {ante_type:?}: player {p} has {v}, on its own {own}");
                    }
                }
                assert!((got.iter().sum::<f64>() - 100.0).abs() < 1e-6, "{what}: {got:?}");
            }
        }
    }
}
