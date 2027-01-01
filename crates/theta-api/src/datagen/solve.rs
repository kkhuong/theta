//! Solves a record's spot and keeps the raw per-combo outputs, nothing aggregated. The solve reads the record's list and how it is
//! run (`run`) alone (no mix, no draw). The game is the list's, by its own `game`; two players go to `realize::solve_full`, three
//! and four to `multiway::solve_full`; both give the same form, so the outputs of any number of players are the same lists.

use super::arrays::{self, f32s_of};
use super::form::{self, List, Spot, View};
use serde::{Deserialize, Serialize};
use theta_postflop::kernel::CfrVariant;
use theta_postflop::multiway::{self, solver::Algorithm};
use theta_postflop::realize::{self, FlopDevice, FlopFull, FullAsk};
use theta_postflop::solver::{BuildOptions, Target};

/// The outputs of one solve. Arrays are base64 little-endian f32 (strategies u16 in 1/65,535), one value per combo the board
/// does not block, in the theta-cards-v1 combo order ([`arrays`]): 1,176 on a flop, 1,128 on a turn, 1,081 on a river; NaN for
/// a combo outside the player's range (solver weight 0). Values are in chips (the list's); under prizes in chips of a
/// pot-sized swing (`prize = v * (win - lose) / pot + lose`, `run.pot_worth`, [`form::PotWorth::lose_win`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outputs {
    /// "combo": every value is one combo's.
    pub level: String,
    pub combo_order: String,
    pub n: usize,
    /// The game that was solved, as built from `inputs`, in one number (`save::fingerprint_of`).
    pub fingerprint: String,
    /// In the order of `inputs.hands`.
    pub players: Vec<PlayerOut>,
    /// Every decision before the next card, parents first (empty for class-level data).
    pub decisions: Vec<Decision>,
    /// What the solve ran with, read from the solved game.
    pub solved_with: SolvedWith,
    /// % of the pot (`run.target.accuracy_of` says of what), and every check's.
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
    /// Whose decision: the place in `inputs.hands`.
    pub player: usize,
    pub actions: Vec<String>,
    pub strategy: String,
    pub action_ev: String,
}

/// The settings the solved game says it has (`run` says what was asked for).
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

fn outputs_of(v: &View, f: &FlopFull, seconds: f64) -> Result<Outputs, String> {
    let order = arrays::unblocked_combos(&arrays::board_cards(&v.board)?);
    let pct = 100.0 / v.pot;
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
        fingerprint: f.fingerprint.clone(),
        n: order.len(),
        players,
        decisions,
        solved_with: SolvedWith {
            rules: theta_runtime::compat::name().into(),
            // The averaging weight has a field of its own.
            algorithm: if ["dcfr-g3", "dcfr-g4", "dcfrg3", "dcfrg4"].contains(&w.algorithm.as_str()) { "dcfr".into() } else { w.algorithm.clone() },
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

/// Why a solve that ran with `got` is not the one asked for (None: it is). The GPU keeps f32 whatever the CPU keeps.
pub fn not_as_asked(s: &Spot, v: &View, got: &SolvedWith, device: &str) -> Option<String> {
    let r = &s.run;
    let gpu = device == "gpu";
    let same = [
        ("rules (THETA_COMPAT changes them)", s.inputs.rules(), got.rules.as_str()),
        ("algorithm", &r.algorithm, &got.algorithm),
        ("bunching", &v.bunching, &got.bunching),
        ("storage", if gpu { &got.storage } else { &r.storage }, &got.storage),
        ("rounding (THETA_STOCHASTIC_ROUNDING changes it)", if gpu { &got.rounding } else { &r.rounding }, &got.rounding),
    ];
    if let Some((what, want, have)) = same.into_iter().find(|x| x.1 != x.2) {
        return Some(format!("the recipe asks for {what} {want:?}, the solve ran with {have:?}"));
    }
    (r.averaging != got.averaging).then(|| format!("the recipe asks for averages weighted by t^{}, the solve ran with t^{}", r.averaging, got.averaging))
}

/// Solves a record's spot by the record's list and `run` alone.
pub fn solve_spot(s: &Spot, device: FlopDevice) -> Result<Solved, String> {
    s.solvable()?;
    let start = std::time::Instant::now();
    let (v, r) = (s.view()?, &s.run);
    // The values are in the units the record states: this machine must work out the same worth of the pot.
    let worth = s.inputs.pot_worth()?;
    if !form::same_worth(&r.pot_worth, &worth) {
        return Err(format!("what the pot is worth: {worth:?} here, the record says {:?}", r.pot_worth));
    }
    let worth = worth.map(|w| w.lose_win());
    let down = s.inputs.checked_down()?;
    let unknown = || format!("{} with averages weighted by t^{}: not solved by this build", r.algorithm, r.averaging);
    let (target_pct, max_iterations, check_every, bunching) = (r.target.accuracy_pct, r.target.max_iterations, r.check_every, v.bunching.clone());
    let f = match (&s.inputs, &down) {
        (List::Two(i), List::Two(down)) => {
            let variant = match r.algorithm.as_str() {
                "dcfr" => u8::try_from(r.averaging).ok().and_then(CfrVariant::of_averaging),
                "dcfr+" if r.averaging == 4 => Some(CfrVariant::DcfrPlus),
                _ => None,
            };
            let packed = r.storage == "16-bit";
            realize::solve_full(&FullAsk {
                device,
                build: &|o| Ok(i.game(BuildOptions { compressed: o.compressed && packed, ..o })?),
                checkdown: &|o| Ok(down.game(o)?),
                fingerprint: &|g| i.fingerprint(g),
                pot: v.pot,
                worth: worth.map(|w| [w[0], w[1]]),
                bunching,
                target: Target { pct: target_pct, rule: form::rule_of(r, 2, &v.payoff).ok_or("run: accuracy_of")? },
                max_iterations,
                check_every,
                variant: variant.ok_or_else(unknown)?,
            })?
        }
        (List::Many(i), List::Many(down)) => {
            let algorithm = match (r.algorithm.as_str(), r.averaging) {
                ("dcfr", 2) => Algorithm::Dcfr,
                ("dcfr", 3) => Algorithm::DcfrG3,
                ("dcfr", 4) => Algorithm::DcfrG4,
                ("dcfr+", 4) => Algorithm::DcfrPlus,
                _ => return Err(unknown()),
            };
            let List::Many(chips) = s.inputs.in_chips()? else { return Err("the list in chips has other players".into()) };
            let game = |i: &crate::postflop::multiway::inputs::Inputs| Ok(i.game(algorithm, multiway::solver::default_memory_limit(), Some(false))?);
            multiway::solve_full(&multiway::ManyAsk { build: &|| game(i), checkdown: &|| game(down), fingerprint: &|g| i.fingerprint(g), in_chips: &|| game(&chips), worth, bunching, algorithm, target_pct, max_iterations, check_every })?
        }
        _ => return Err("the list checked down has other players".into()),
    };
    let device = match f.device {
        FlopDevice::Gpu => "gpu",
        FlopDevice::Cpu => "cpu",
    };
    let outputs = outputs_of(&v, &f, start.elapsed().as_secs_f64())?;
    if let Some(why) = not_as_asked(s, &v, &outputs.solved_with, device) {
        return Err(why);
    }
    Ok(Solved { outputs, device, gpu_refused: f.gpu_refused, gpu_sums: f.gpu_sums })
}
