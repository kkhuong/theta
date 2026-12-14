//! Equity realization for the Monte Carlo preflop solver, from exact postflop solves.
//!
//! theta's Monte Carlo solver (theta-core `mc`) can play after the flop with a card abstraction
//! and simple bet rules. This crate replaces that with exact postflop solving, the way equity
//! realization ("EQR") preflop models work:
//!
//! 1. The preflop tree is built without betting after the flop: a pot that sees a flop is a
//!    showdown on the dealt board ("check-down").
//! 2. For each end of the tree where two players see a flop with chips behind ([`spots`]), the
//!    ranges that reach it are read from the current preflop solution, and theta-postflop solves
//!    the spot exactly on a weighted set of flops ([`flops`]) with a small bet tree ([`Bets`]).
//! 3. Each hand class's postflop EV minus its check-down EV, as a share of the pot, becomes the
//!    end's table ([`theta_core::mc::realization`]); the solver adds it to the showdown value
//!    of every deal that ends there. The realization factor of a class is
//!    `R = postflop EV / check-down EV`; `R = 1` everywhere reproduces the check-down model.
//! 4. The preflop solve runs again with the tables; the tables are computed again from the new
//!    ranges, for a given number of rounds (theta-api's `nash` with `postflop: realization`).
//!
//! Ends reached less often than `min_frequency`, and ends with three or more players who see a flop
//! with chips behind, take the frequency-weighted mean table of the solved heads-up ends of the same
//! kind: out of position (not last to act after the flop) or last to act, and stack-to-pot class
//! (documented fallback: theta-multiway's 3-way flop trees are too large to solve per preflop spot
//! in this budget). Without any solved end of that kind, the end keeps the check-down value.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Instant;
use theta_core::betting::Position;
use theta_core::hands::{class_name, combos, NUM_CLASSES};
use theta_core::mc::realization::{EndRealization, Realization};
use theta_core::mc::{McSolver, NodeKind};
use theta_postflop::range::Range;
use theta_postflop::{Game, StreetSizes, TreeConfig};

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
    if n >= FLOPS44.len() {
        return FLOPS44.iter().map(|&(f, w)| (f.to_string(), w as f64)).collect();
    }
    let n = n.max(1);
    let total: f64 = FLOPS44.iter().map(|f| f.1 as f64).sum();
    let mut out: Vec<(String, f64)> = Vec::new();
    let (mut at, mut cum) = (0usize, 0.0);
    for i in 0..n {
        let point = (i as f64 + 0.5) / n as f64 * total;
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
        Bets { flop: d_flop(), turn: d_turn(), river: d_river(), raise: vec![], allin: true, cap: d_cap() }
    }
}

/// How the tables are computed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Flops per spot ([`flops`]).
    pub flops: usize,
    pub bets: Bets,
    /// Stop a postflop solve at this exploitability (% of the pot) ...
    pub target_pct: f64,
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
    /// At most this many heads-up ends are solved per round (the most frequent); the others take the
    /// mean table of their kind.
    #[serde(default = "d_max_spots")]
    pub max_spots: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { flops: 8, bets: Bets::default(), target_pct: 2.0, max_iterations: 60, min_frequency: 0.002, floor: 0.002, damping: 0.0, max_spots: d_max_spots() }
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
                // Postflop the small blind acts first, then the big blind, then seat 0 onwards.
                let key = |seat: usize| (seat + 2) % n;
                order.sort_by_key(|&i| key(end.players[i]));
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

/// The postflop result of one heads-up spot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Solved {
    /// Per `players` entry: postflop minus check-down EV per class, shares of the pot.
    pub delta: Vec<Vec<f64>>,
    /// Per `players` entry: range-weighted mean check-down and postflop share of the pot.
    pub checkdown: Vec<f64>,
    pub postflop: Vec<f64>,
    /// Mean exploitability of the solves, % of the pot; postflop iterations in all; seconds.
    pub exploitability_pct: f64,
    pub iterations: u64,
    pub seconds: f64,
}

/// For each theta-postflop combo (`hi * (hi - 1) / 2 + lo`), its hand class.
fn pf_classes() -> Vec<usize> {
    let t = combos();
    let mut out = vec![0; 1326];
    for c in 0..1326 {
        let (hi, lo) = (t.high[c], t.low[c]);
        out[theta_postflop::cards::combo_index(hi, lo)] = t.class[c] as usize;
    }
    out
}

fn sizes(bets: &Bets) -> [[StreetSizes; 3]; 2] {
    let street = |bet: &Vec<f64>| StreetSizes { bet: bet.clone(), raise: bets.raise.clone(), donk: None, allin: bets.allin };
    let one = [street(&bets.flop), street(&bets.turn), street(&bets.river)];
    [one.clone(), one]
}

/// Flops solved at the same time (each solve also splits its own work over every core).
pub const FLOPS_AT_ONCE: usize = 2;

/// Solves a heads-up spot on `flops` and returns its per-class realization.
pub fn solve_heads_up(spot: &Spot, flops: &[(String, f64)], settings: &Settings) -> Result<Solved, String> {
    if spot.players.len() != 2 {
        return Err("solve_heads_up needs two players".into());
    }
    let start = Instant::now();
    let classes = pf_classes();
    // theta-postflop's player 0 is out of position.
    let seat_of = [spot.order[0], spot.order[1]];
    let ranges: Vec<Range> = seat_of
        .iter()
        .map(|&i| Range(classes.iter().map(|&c| (spot.reach[i][c].max(settings.floor)).min(1.0) as f32).collect()))
        .collect();
    let eff = spot.behind.iter().cloned().fold(f64::INFINITY, f64::min);
    // FLOPS_AT_ONCE flops at a time, each solve on every core: the cores stay busy and the memory
    // stays at a few solves.
    type FlopResult = Result<([Vec<(usize, f64, f64)>; 2], f64, u32), String>;
    let solve_flop = |(flop, _): &(String, f64)| -> FlopResult {
            let board = theta_postflop::cards::parse_board(flop)?;
            let base = TreeConfig { board, pot: spot.pot, eff_stack: eff, cap: settings.bets.cap, chip_unit: 0.01, ..Default::default() };
            let mut game = Game::new_compressed(TreeConfig { sizes: sizes(&settings.bets), ..base.clone() }, [&ranges[0], &ranges[1]])?;
            game.set_fast_isomorphism(true);
            let target = settings.target_pct / 100.0 * spot.pot;
            let mut expl = f64::INFINITY;
            while game.iteration < settings.max_iterations {
                for _ in 0..20 {
                    game.iterate();
                }
                expl = game.exploitability_fast().0;
                if expl <= target {
                    break;
                }
            }
            let mut check = Game::new(base, [&ranges[0], &ranges[1]])?;
            check.set_fast_isomorphism(true);
            let mut per = [Vec::new(), Vec::new()];
            for p in 0..2 {
                let post = game.hand_evs_fast(p);
                let down = check.hand_evs_fast(p);
                per[p] = game.t.hands[p]
                    .iter()
                    .zip(post.iter().zip(&down))
                    .map(|(&(a, b), (&x, &y))| (theta_postflop::cards::combo_index(a, b), x, y))
                    .collect();
            }
            Ok((per, expl, game.iteration))
    };
    let mut results: Vec<FlopResult> = Vec::with_capacity(flops.len());
    for chunk in flops.chunks(FLOPS_AT_ONCE) {
        results.extend(chunk.par_iter().map(solve_flop).collect::<Vec<_>>());
    }
    let mut num = vec![vec![0.0; NUM_CLASSES]; 2];
    let mut den = vec![vec![0.0; NUM_CLASSES]; 2];
    let (mut cd, mut pf, mut mass) = ([0.0; 2], [0.0; 2], [0.0; 2]);
    let (mut expl_sum, mut iterations) = (0.0, 0u64);
    let total_weight: f64 = flops.iter().map(|f| f.1).sum();
    for (result, (_, fw)) in results.into_iter().zip(flops) {
        let (per, expl, its) = result?;
        expl_sum += expl / spot.pot * 100.0 * fw / total_weight;
        iterations += its as u64;
        for p in 0..2 {
            for &(combo, post, down) in &per[p] {
                let class = classes[combo];
                let w = ranges[p].0[combo] as f64 * fw;
                num[p][class] += w * (post - down) / spot.pot;
                den[p][class] += w;
                let real = spot.reach[seat_of[p]][class] * fw;
                cd[p] += real * down / spot.pot;
                pf[p] += real * post / spot.pot;
                mass[p] += real;
            }
        }
    }
    // Back to the order of `players`.
    let mut delta = vec![vec![0.0; NUM_CLASSES]; 2];
    let (mut checkdown, mut postflop) = (vec![0.0; 2], vec![0.0; 2]);
    for p in 0..2 {
        let i = seat_of[p];
        for c in 0..NUM_CLASSES {
            delta[i][c] = if den[p][c] > 0.0 { num[p][c] / den[p][c] } else { 0.0 };
        }
        checkdown[i] = cd[p] / mass[p].max(1e-300);
        postflop[i] = pf[p] / mass[p].max(1e-300);
    }
    Ok(Solved { delta, checkdown, postflop, exploitability_pct: expl_sum, iterations, seconds: start.elapsed().as_secs_f64() })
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
    pub seconds: Option<f64>,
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
}

/// What is stored per round in the cache: the solved spots by path.
#[derive(Serialize, Deserialize, Default)]
struct CacheFile {
    settings: Option<Settings>,
    spots: std::collections::BTreeMap<String, (Vec<usize>, Solved)>,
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

/// Computes the realization tables for `solver`'s current strategies. `cache` is a file for this
/// round: solved spots are read from it when present (same settings) and written to it.
/// `previous` are the last round's tables (for `damping`); the new ones are returned too.
pub fn compute(
    solver: &McSolver,
    settings: &Settings,
    round: usize,
    cache: Option<&Path>,
    previous: &Tables,
    progress: &mut dyn FnMut(&str),
) -> Result<(Realization, RoundReport, Tables), String> {
    let mut tables = Tables::new();
    let start = Instant::now();
    let spots = spots(solver)?;
    let flop_set = flops(settings.flops);
    let mut cached: CacheFile = match cache {
        Some(path) if path.exists() => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let file: CacheFile = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            if file.settings.as_ref() == Some(settings) { file } else { CacheFile::default() }
        }
        _ => CacheFile::default(),
    };
    let mut solved: Vec<Option<(Solved, bool)>> = vec![None; spots.len()];
    let mut postflop_solves = 0;
    // The most frequent heads-up ends first, at most `max_spots` of them.
    let mut wanted: Vec<usize> =
        (0..spots.len()).filter(|&i| spots[i].players.len() == 2 && spots[i].frequency >= settings.min_frequency).collect();
    wanted.sort_by(|&a, &b| spots[b].frequency.total_cmp(&spots[a].frequency));
    wanted.truncate(settings.max_spots);
    let total = wanted.len();
    for (done, &i) in wanted.iter().enumerate() {
        let spot = &spots[i];
        if let Some((players, s)) = cached.spots.get(&spot.path) {
            if *players == spot.players {
                solved[i] = Some((s.clone(), true));
                continue;
            }
        }
        theta_core::interrupt::check()?;
        let s = solve_heads_up(spot, &flop_set, settings)?;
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
        cached.spots.insert(spot.path.clone(), (spot.players.clone(), s.clone()));
        solved[i] = Some((s, false));
    }
    if let Some(path) = cache {
        cached.settings = Some(settings.clone());
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = serde_json::to_string(&cached).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // Mean tables per kind (role, stack-to-pot class) for the ends not solved.
    let mut kinds: std::collections::BTreeMap<(bool, usize), (Vec<f64>, f64)> = Default::default();
    for (i, s) in solved.iter().enumerate() {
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
    let mut ends = Vec::new();
    let mut reports = Vec::new();
    let (mut flop_mass, mut solved_mass) = (0.0, 0.0);
    for (i, spot) in spots.iter().enumerate() {
        flop_mass += spot.frequency;
        let k = spot.players.len();
        let (delta, source, cdpf, expl, secs) = match &solved[i] {
            Some((s, from_cache)) => {
                solved_mass += spot.frequency;
                let source = if *from_cache { "cached" } else { "solved" };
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
        if let Some(prev) = previous.get(&spot.path).filter(|p| p.len() == k && settings.damping > 0.0) {
            for (d, p) in delta.iter_mut().zip(prev) {
                for (x, y) in d.iter_mut().zip(p) {
                    *x = (1.0 - settings.damping) * *x + settings.damping * y;
                }
            }
        }
        if source != "check-down" {
            tables.insert(spot.path.clone(), delta.clone());
        }
        let mut mean: Vec<f64> = (0..k).map(|p| weighted_mean(&delta[p], &spot.reach[p])).collect();
        // The adjustments must add up to nothing: chips are only moved between the players.
        let excess = mean.iter().sum::<f64>() / k as f64;
        for m in &mut mean {
            *m -= excess;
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
            seconds: secs,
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
    use theta_core::hands::class_index;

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

    fn exact(max_iterations: u32) -> Settings {
        Settings { flops: 1, target_pct: 0.05, max_iterations, floor: 0.0, ..Default::default() }
    }

    /// Without any bet postflop play is the check-down: R = 1 for every hand.
    #[test]
    fn no_bets_is_the_check_down() {
        let s = spot(&["AKs", "QJo", "77"], &["T9s", "A5o", "KQo", "22"], 5.5, 17.0);
        let settings = Settings {
            bets: Bets { flop: vec![], turn: vec![], river: vec![], raise: vec![], allin: false, cap: 1 },
            ..exact(20)
        };
        let r = solve_heads_up(&s, &[("Kc9d5h".into(), 1.0)], &settings).unwrap();
        for p in 0..2 {
            assert!(r.delta[p].iter().all(|d| d.abs() < 1e-6), "{:?}", r.delta[p]);
            assert!((r.postflop[p] - r.checkdown[p]).abs() < 1e-6);
        }
        // Means per own hand (card removal makes them add up to about 1, not exactly).
    assert!((r.checkdown[0] + r.checkdown[1] - 1.0).abs() < 0.02, "{:?}", r.checkdown);
    }

    /// A river where the answer is known: IP holds the nuts (KK, a full house on Ks8d4c2h2c,
    /// 3 combos) or air (76o, 12 combos), OOP a bluff catcher (33). Pot 10, all-in 10 behind.
    /// IP bets every nut hand and bluffs n B/(P+B); OOP calls P/(P+B) of the time:
    /// IP's EV = n P (1 + B/(P+B)) = 0.2 * 10 * 1.5 = 3 (check-down: 2). KK realizes 1.5 times its
    /// equity, 76o nothing, 33 gives up a tenth of the pot.
    #[test]
    fn polarized_river_matches_the_known_solution() {
        let s = spot(&["KK", "76o"], &["33"], 10.0, 10.0);
        let settings = Settings {
            bets: Bets { flop: vec![], turn: vec![], river: vec![], raise: vec![], allin: true, cap: 2 },
            ..exact(3000)
        };
        let r = solve_heads_up(&s, &[("Ks8d4c2h2c".into(), 1.0)], &settings).unwrap();
        let kk = class_index("KK").unwrap();
        let air = class_index("76o").unwrap();
        let catcher = class_index("33").unwrap();
        assert!((r.checkdown[0] - 0.2).abs() < 1e-6, "{:?}", r.checkdown);
        assert!((r.postflop[0] - 0.3).abs() < 0.003, "{:?}", r.postflop);
        assert!((r.postflop[1] - 0.7).abs() < 0.003, "{:?}", r.postflop);
        assert!((r.delta[0][kk] - 0.5).abs() < 0.01, "{}", r.delta[0][kk]);
        assert!(r.delta[0][air].abs() < 0.01, "{}", r.delta[0][air]);
        assert!((r.delta[1][catcher] + 0.1).abs() < 0.003, "{}", r.delta[1][catcher]);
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
