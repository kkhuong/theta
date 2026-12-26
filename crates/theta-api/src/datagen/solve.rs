//! Solves a record's inputs and keeps the raw per-combo outputs, nothing aggregated. The solve reads the inputs alone (no
//! mix, no draw): two players go to `realize::solve_flop_full`, three and four to `multiway::solve_full`; both give the same
//! form, so the outputs of any number of players are the same lists.

use super::arrays::{self, f32s_of};
use super::inputs::Inputs;
use super::pays;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use theta_postflop::range::Range;
use theta_postflop::bunching as folded;
use theta_postflop::kernel::CfrVariant;
use theta_postflop::multiway::{self, solver::Algorithm};
use theta_postflop::realize::{self, FlopBets, FlopDevice, FlopFull, FlopPayoff, FlopRake, FullAsk};

/// The outputs of one solve. Arrays are base64 little-endian f32 (strategies u16 in 1/65,535), one value per combo the board
/// does not block, in the theta-cards-v1 combo order ([`arrays`]): 1,176 on a flop, 1,128 on a turn, 1,081 on a river; NaN for
/// a combo outside the player's range (solver weight 0). Values are in chips (big blinds); under prizes in chips of a
/// pot-sized swing (`prize = v * swing / pot + lose`, `inputs.players[]`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outputs {
    /// "combo", or "class" (169 per player: imported class-level data, `ev` and `checkdown` only).
    pub level: String,
    pub combo_order: String,
    pub n: usize,
    /// In the order of `inputs.players`.
    pub players: Vec<PlayerOut>,
    /// Every decision before the next card, parents first (empty for class-level data).
    pub decisions: Vec<Decision>,
    /// What the solve ran with, read from the solved game.
    pub solved_with: SolvedWith,
    /// % of the pot (`inputs.solver.target_pct` says of what), and every check's.
    pub exploitability_pct: f64,
    pub curve: Vec<(u32, f64)>,
    pub iterations: u32,
    /// Whether the solve reached the target; a solve that did not is kept (never biased towards easy spots).
    pub converged: bool,
    /// The exploitability was flat over the last quarter of the iterations (improved by less than 5 %).
    pub stalled: bool,
    pub snap_iteration: u32,
    pub seconds: f64,
    pub peak_rss_bytes: Option<u64>,
    pub tree_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerOut {
    /// EV per combo under the solved strategies.
    pub ev: String,
    /// Check-down EV per combo (showdown with no more betting).
    pub checkdown: String,
    /// Best-response value per combo against the others' strategies: at least `ev`; br - ev is the error bar.
    pub br: Option<String>,
    /// EV per combo at the check nearest half the iterations: a noise estimate.
    pub snap: Option<String>,
    /// Under prizes: chip EV per combo of the same strategies.
    pub chip_ev: Option<String>,
    /// The range's EV per deal, postflop and checked down.
    pub ev_total: f64,
    pub checkdown_total: f64,
    /// This player's best-response gain, in the units of `ev`.
    pub gain: f64,
}

/// One decision: strategies (u16, 1/65,535; 0 for a combo outside the range) and the EV of every action (f32, in the units of
/// `ev`; NaN outside the range, and where no opponent hand can be there), action-major: actions x combos.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    /// The actions that lead here, joined by ':' ("" where the spot starts).
    pub line: String,
    /// Whose decision: the place in `inputs.players`.
    pub player: usize,
    pub actions: Vec<String>,
    pub strategy: String,
    pub action_ev: String,
}

/// The settings the solved game says it has (`inputs.solver` says what was asked for).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SolvedWith {
    pub rules: String,
    pub algorithm: String,
    pub averaging: u32,
    pub storage: String,
    pub rounding: String,
    /// Suits left out of the tree as twins of others; river cards solved once for several.
    pub suits_reduced: bool,
    pub rivers_merged: bool,
    pub bunching: String,
}

/// What the solve gave: the outputs, the device that solved and why the GPU refused when asked for.
#[derive(Clone, Debug)]
pub struct Solved {
    pub outputs: Outputs,
    pub device: &'static str,
    pub gpu_refused: Option<String>,
    /// GPU: the sums mode the solver actually used (f32 or split).
    pub gpu_sums: Option<&'static str>,
}

/// A per-hand vector (the solver's hand order `combos`) in the spot's combo order `order`; `none` where the player has not
/// the combo.
fn reorder<T: Copy>(combos: &[usize], v: &[T], order: &[usize], none: T) -> Vec<T> {
    let mut at = vec![usize::MAX; 1326];
    combos.iter().enumerate().for_each(|(h, &c)| at[c] = h);
    order.iter().map(|&c| v.get(at[c]).copied().unwrap_or(none)).collect()
}

/// Action-major `actions x hands` rows, reordered row by row.
fn rows<T: Copy>(combos: &[usize], v: &[T], order: &[usize], none: T) -> Vec<T> {
    v.chunks(combos.len().max(1)).flat_map(|row| reorder(combos, row, order, none)).collect()
}

fn strategy_u16(v: &[f32]) -> Vec<u16> {
    v.iter().map(|&x| (x.clamp(0.0, 1.0) as f64 * 65_535.0).round() as u16).collect()
}

fn outputs_of(inputs: &Inputs, f: &FlopFull, seconds: f64) -> Result<Outputs, String> {
    let order = arrays::unblocked_combos(&arrays::board_cards(&inputs.board)?);
    let pct = 100.0 / inputs.pot_bb;
    let players = (0..f.ev.len())
        .map(|p| {
            let arr = |v: &[f64]| f32s_of(&reorder(&f.combos[p], v, &order, f64::NAN));
            PlayerOut {
                ev: arr(&f.ev[p]),
                checkdown: arr(&f.checkdown[p]),
                br: Some(arr(&f.br[p])),
                snap: Some(arr(&f.snap[p])),
                chip_ev: f.chip_ev.as_ref().map(|x| arr(&x[p])),
                ev_total: f.ev_total[p],
                checkdown_total: f.checkdown_total[p],
                gain: f.gains[p],
            }
        })
        .collect();
    let decisions = f
        .nodes
        .iter()
        .map(|d| Decision {
            line: d.line.clone(),
            player: d.player,
            actions: d.actions.clone(),
            strategy: arrays::u16s(&strategy_u16(&rows(&f.combos[d.player], &d.strategy, &order, 0.0))),
            action_ev: f32s_of(&rows(&f.combos[d.player], &d.action_ev, &order, f64::NAN)),
        })
        .collect();
    let w = &f.with;
    Ok(Outputs {
        level: "combo".into(),
        combo_order: "theta-cards-v1".into(),
        n: order.len(),
        players,
        decisions,
        solved_with: SolvedWith {
            rules: theta_runtime::compat::name().into(),
            // The averaging weight has a field of its own.
            algorithm: if w.algorithm.starts_with("dcfr") { "dcfr".into() } else { w.algorithm.clone() },
            averaging: w.averaging,
            storage: w.storage.clone(),
            rounding: w.rounding.clone(),
            suits_reduced: w.suits_reduced,
            rivers_merged: w.rivers_merged,
            bunching: w.bunching.clone(),
        },
        exploitability_pct: f.exploitability * pct,
        curve: f.curve.iter().map(|&(i, e)| (i, e * pct)).collect(),
        iterations: f.iterations,
        converged: f.converged,
        stalled: stalled(&f.curve, f.iterations),
        snap_iteration: f.snap_iteration,
        seconds,
        peak_rss_bytes: theta_runtime::os::peak_rss_bytes(),
        tree_bytes: Some(f.tree_bytes as u64),
    })
}

/// Whether a solve's exploitability fell by less than 5 % over the last quarter of its iterations.
pub fn stalled(curve: &[(u32, f64)], iterations: u32) -> bool {
    let from = iterations - iterations / 4;
    let start = curve.iter().rev().find(|c| c.0 <= from).or(curve.first());
    match (start, curve.last()) {
        (Some(a), Some(b)) if b.0 > a.0 && a.1 > 0.0 => b.1 > 0.95 * a.1,
        _ => false,
    }
}

/// Why a solve that ran with `got` is not the one asked for (None: it is). A tree without cards to merge merges none, and the
/// GPU keeps f32 whatever the CPU keeps.
pub fn not_as_asked(i: &Inputs, got: &SolvedWith, device: &str) -> Option<String> {
    let s = &i.solver;
    let gpu = device == "gpu";
    let same = [
        ("rules (THETA_COMPAT changes them)", &s.rules, &got.rules),
        ("algorithm", &s.algorithm, &got.algorithm),
        ("bunching", &i.bunching.method, &got.bunching),
        ("storage", if gpu { &got.storage } else { &s.storage }, &got.storage),
        ("rounding (THETA_STOCHASTIC_ROUNDING changes it)", if gpu { &got.rounding } else { &s.rounding }, &got.rounding),
    ];
    if let Some((what, want, have)) = same.into_iter().find(|x| x.1 != x.2) {
        return Some(format!("the recipe asks for {what} {want:?}, the solve ran with {have:?}"));
    }
    if s.averaging != got.averaging {
        return Some(format!("the recipe asks for averages weighted by t^{}, the solve ran with t^{}", s.averaging, got.averaging));
    }
    (got.rivers_merged && !s.merge_rivers).then(|| "the recipe asks for every river card on its own, the solve merged some".into())
}

/// The folded players' cards for the solver (None: "none").
fn bunching(i: &Inputs) -> Result<Option<Arc<folded::Bunching>>, String> {
    if i.bunching.method == "none" {
        return Ok(None);
    }
    let ranges = i
        .folded
        .iter()
        .map(|f| {
            let w = arrays::to_u16s(&f.range)?;
            Ok(Range(super::inputs::floored(super::inputs::CLASS169, &w, 0.0)?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let counting = if i.bunching.samples == 0 { folded::Counting::Groups(3) } else { folded::Counting::Sampled(i.bunching.samples) };
    let method = folded::BunchingMethod::parse(&i.bunching.method)?;
    let board = theta_postflop::cards::parse_board(&i.board)?;
    Ok(Some(Arc::new(folded::Bunching::build(&ranges, &board, method, counting)?)))
}

fn solve_two(i: &Inputs, device: FlopDevice, target_pct: f64) -> Result<FlopFull, String> {
    let w = i.solver_weights()?;
    let (icm, ends) = (pays::flop_icm(i)?, pays::ends(i)?);
    let payoff = match (&icm, &ends) {
        (Some(t), _) => FlopPayoff::Icm(t),
        (None, Some(e)) => FlopPayoff::Ends(e),
        (None, None) => FlopPayoff::Chips,
    };
    let (t, s) = (&i.tree, &i.solver);
    let bets = FlopBets { flop: t.flop.clone(), turn: t.turn.clone(), river: t.river.clone(), raise: t.raise.clone(), donk: t.donk.clone(), allin: t.allin, cap: t.cap };
    if (s.algorithm.as_str(), s.storage.as_str()) != ("dcfr", "16-bit") {
        return Err(format!("2-way solves run dcfr in 16-bit storage, the spot asks for {} in {}", s.algorithm, s.storage));
    }
    realize::solve_flop_full(&FullAsk {
        device,
        board: &i.board,
        pot: i.pot_bb,
        eff_stack: i.eff_stack_bb(),
        bets: &bets,
        ranges: [&w[0], &w[1]],
        target_pct,
        // One run to the larger cap: a second try from nothing would walk the same way to the first cap.
        max_iterations: s.max_iterations.max(s.retry_max_iterations),
        check_every: s.check_every,
        payoff,
        rake: i.rake.as_ref().map(|r| FlopRake { fraction: r.pct / 100.0, cap: r.cap_bb.unwrap_or(1e9) }),
        bunching: bunching(i)?,
        variant: u8::try_from(s.averaging).ok().and_then(CfrVariant::of_averaging).ok_or_else(|| format!("averages weighted by t^{} (2, 3 or 4)", s.averaging))?,
        merge_rivers: s.merge_rivers,
    })
}

fn solve_many(i: &Inputs, target_pct: f64) -> Result<FlopFull, String> {
    let parsed = pays::many_players(i)?;
    let s = &i.solver;
    let algorithm = match (s.algorithm.as_str(), s.averaging) {
        ("dcfr", 2) => Algorithm::Dcfr,
        ("dcfr", 3) => Algorithm::DcfrG3,
        ("dcfr", 4) => Algorithm::DcfrG4,
        (a, g) => return Err(format!("{a} with averages weighted by t^{g}: not solved by this build")),
    };
    multiway::solve_full(&multiway::ManyAsk {
        cfg: parsed.cfg,
        ranges: &parsed.ranges,
        payoff: &parsed.payoff,
        bunching: bunching(i)?.as_deref(),
        algorithm,
        target_pct,
        max_iterations: s.max_iterations.max(s.retry_max_iterations),
        check_every: s.check_every,
        max_memory: multiway::solver::default_memory_limit(),
    })
}

/// Solves a record's inputs alone.
pub fn solve_inputs(inputs: &Inputs, device: FlopDevice) -> Result<Solved, String> {
    solve_inputs_at(inputs, device, inputs.solver.target_pct)
}

/// [`solve_inputs`] at another target (the pilot's sweep).
pub fn solve_inputs_at(inputs: &Inputs, device: FlopDevice, target_pct: f64) -> Result<Solved, String> {
    inputs.solvable()?;
    let start = std::time::Instant::now();
    let f = if inputs.players.len() == 2 { solve_two(inputs, device, target_pct)? } else { solve_many(inputs, target_pct)? };
    // The values are in the units the inputs state: the solver must have worked them out the same way.
    for (p, x) in inputs.players.iter().enumerate() {
        if (f.lose[p] - x.lose).abs() > 1e-9 * x.lose.abs().max(1.0) || (f.swing[p] - x.swing).abs() > 1e-6 * x.swing {
            return Err(format!("player {p}: the solver values the pot at {} from {}, the inputs say {} from {}", f.swing[p], f.lose[p], x.swing, x.lose));
        }
    }
    let device = match f.device {
        FlopDevice::Gpu => "gpu",
        FlopDevice::Cpu => "cpu",
    };
    let outputs = outputs_of(inputs, &f, start.elapsed().as_secs_f64())?;
    if let Some(why) = not_as_asked(inputs, &outputs.solved_with, device) {
        return Err(why);
    }
    Ok(Solved { outputs, device, gpu_refused: f.gpu_refused, gpu_sums: f.gpu_sums })
}
