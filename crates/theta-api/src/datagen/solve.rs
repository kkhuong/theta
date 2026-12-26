//! Solves a record's inputs (record v1) and keeps the raw per-combo outputs: theta-postflop's flop solve
//! (`realize::solve_flop_full`) directly, nothing aggregated. The solve reads the inputs alone (no mix, no draw).

use super::arrays::{self, f32s_of};
use super::inputs::Inputs;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use theta_postflop::realize::{FlopBets, FlopDevice, FlopFull, FlopPayoff, FullAsk};

/// The outputs of one solve. Arrays are base64 little-endian f32 (strategies u16 in 1/65,535), one value per
/// combo the board does not block, in the theta-cards-v1 combo order ([`arrays`]): 1,176 on a flop. Values are
/// in chips (big blinds); under ICM in chips of a pot-sized swing (`$ = v * swing / pot + lose`, inputs.payoff).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outputs {
    /// "combo" (1,176 per player) or "class" (169 per player: imported class-level data, `ev` and `checkdown` only).
    pub level: String,
    pub combo_order: String,
    pub n: usize,
    /// Per player in the inputs' `order`.
    pub players: Vec<PlayerOut>,
    /// The first decisions (None for imports).
    pub root: Option<RootOut>,
    /// % of the pot: for chips the mean of the players' best-response gains, under ICM the larger of the two, each in chips of
    /// its own pot-sized swing (the units of its labels); and the checks' curve.
    pub exploitability_pct: f64,
    pub curve: Vec<(u32, f64)>,
    pub iterations: u32,
    /// Whether the solve reached the target; a solve that did not is kept (never biased towards easy spots).
    pub converged: bool,
    /// The exploitability curve was flat over the last quarter of the iterations (improved by less than 5 %):
    /// a stalled solve (multiway DCFR with chip rounding can cycle near 1 % of the pot). Set for every solve.
    pub stalled: bool,
    pub retried: bool,
    pub snap_iteration: u32,
    pub seconds: f64,
    pub peak_rss_bytes: Option<u64>,
    pub tree_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extras: BTreeMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerOut {
    /// Postflop EV per combo under the solved strategies.
    pub ev: String,
    /// Check-down EV per combo (showdown with no more betting).
    pub checkdown: String,
    /// Best-response value per combo against the opponent's strategy: at least `ev`; br - ev is the error bar.
    pub br: Option<String>,
    /// EV per combo at the check nearest half the iterations: a noise estimate.
    pub snap: Option<String>,
    /// ICM spots: chip EV per combo of the same strategies.
    pub chip_ev: Option<String>,
    /// Range totals per hand pair (`Game::ev_fast`): postflop and check-down.
    pub ev_total: f64,
    pub checkdown_total: f64,
    /// This player's best-response gain, chips (ICM: chips of a swing).
    pub exploitability: f64,
}

/// Out of position's first decision and in position's reply to each of its actions: strategies (u16, 1/65,535,
/// action-major: actions x combos) and the EV per action and combo in the units of `ev` (f32, action-major; under ICM
/// chips of a pot-sized swing, the payoff the strategies were solved for).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RootOut {
    pub actions: Vec<String>,
    pub strategy: String,
    pub action_ev: String,
    pub replies: Vec<ReplyOut>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyOut {
    pub after: String,
    pub actions: Vec<String>,
    pub strategy: String,
    pub action_ev: String,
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

fn bets(inputs: &Inputs) -> FlopBets {
    let t = &inputs.tree;
    FlopBets { flop: t.flop.clone(), turn: t.turn.clone(), river: t.river.clone(), raise: t.raise.clone(), donk: t.donk.clone(), allin: t.allin, cap: t.cap }
}

/// Reorders a per-hand vector (the solver's hand order `combos`) into the spot's combo order `order`.
fn reorder<T: Copy>(combos: &[usize], v: &[T], order: &[usize]) -> Result<Vec<T>, String> {
    let mut at = vec![usize::MAX; 1326];
    for (h, &c) in combos.iter().enumerate() {
        at[c] = h;
    }
    order.iter().map(|&c| if at[c] == usize::MAX { Err(format!("combo {} has no value (weight 0?)", arrays::combo_name(c))) } else { Ok(v[at[c]]) }).collect()
}

/// Action-major `actions x hands` rows, reordered row by row.
fn reorder_rows<T: Copy>(combos: &[usize], v: &[T], order: &[usize]) -> Result<Vec<T>, String> {
    let n = combos.len().max(1);
    let mut out = Vec::with_capacity(v.len() / n * order.len());
    for row in v.chunks(n) {
        out.extend(reorder(combos, row, order)?);
    }
    Ok(out)
}

fn strategy_u16(v: &[f32]) -> Vec<u16> {
    v.iter().map(|&x| (x.clamp(0.0, 1.0) as f64 * 65_535.0).round() as u16).collect()
}

fn outputs_of(inputs: &Inputs, f: &FlopFull, retried: bool, seconds: f64) -> Result<Outputs, String> {
    let order = arrays::unblocked_combos(&arrays::board_cards(&inputs.board)?);
    let pot = inputs.pot_bb;
    let mut players = Vec::new();
    for p in 0..2 {
        let c = &f.combos[p];
        let arr = |v: &[f64]| reorder(c, v, &order).map(|x| f32s_of(&x));
        players.push(PlayerOut {
            ev: arr(&f.ev[p])?,
            checkdown: arr(&f.checkdown[p])?,
            br: Some(arr(&f.br[p])?),
            snap: Some(arr(&f.snap[p])?),
            chip_ev: f.chip_ev.as_ref().map(|x| arr(&x[p])).transpose()?,
            ev_total: f.ev_total[p],
            checkdown_total: f.checkdown_total[p],
            exploitability: f.gains[p],
        });
    }
    let node = |line: &str| f.nodes.iter().find(|n| n.line == line);
    let rows = |n: &theta_postflop::realize::StreetNode| -> Result<(String, String), String> {
        let c = &f.combos[n.player];
        Ok((arrays::u16s(&strategy_u16(&reorder_rows(c, &n.strategy, &order)?)), f32s_of(&reorder_rows(c, &n.action_ev, &order)?)))
    };
    let r = node("").ok_or("the solve kept no first decision")?;
    let (strategy, action_ev) = rows(r)?;
    let replies = r.actions.iter().filter_map(|a| node(a)).map(|n| rows(n).map(|(strategy, action_ev)| ReplyOut { after: n.line.clone(), actions: n.actions.clone(), strategy, action_ev }));
    let root = RootOut { actions: r.actions.clone(), strategy, action_ev, replies: replies.collect::<Result<_, String>>()? };
    let scale_pct = 100.0 / pot;
    Ok(Outputs {
        level: "combo".into(),
        combo_order: "theta-cards-v1".into(),
        n: order.len(),
        players,
        root: Some(root),
        exploitability_pct: f.exploitability * scale_pct,
        curve: f.curve.iter().map(|&(i, e)| (i, e * scale_pct)).collect(),
        iterations: f.iterations,
        converged: f.converged,
        stalled: stalled(&f.curve, f.iterations),
        retried,
        snap_iteration: f.snap_iteration,
        seconds,
        peak_rss_bytes: theta_runtime::os::peak_rss_bytes(),
        tree_bytes: Some(f.tree_bytes as u64),
        extras: BTreeMap::new(),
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

/// Solves a record's inputs alone; a solve that stops above the target runs again with the retry cap.
pub fn solve_inputs(inputs: &Inputs, device: FlopDevice) -> Result<Solved, String> {
    solve_inputs_at(inputs, device, inputs.solver.target_pct)
}

/// [`solve_inputs`] at another target (the pilot's sweep).
pub fn solve_inputs_at(inputs: &Inputs, device: FlopDevice, target_pct: f64) -> Result<Solved, String> {
    inputs.solvable()?;
    let start = std::time::Instant::now();
    let w = inputs.solver_weights()?;
    let icm = inputs.flop_icm()?;
    let payoff = match &icm {
        Some(t) => FlopPayoff::Icm(t),
        None => FlopPayoff::Chips,
    };
    let b = bets(inputs);
    let run = |iters: u32| {
        theta_postflop::realize::solve_flop_full(&FullAsk {
            device,
            board: &inputs.board,
            pot: inputs.pot_bb,
            eff_stack: inputs.eff_stack_bb(),
            bets: &b,
            ranges: [&w[0], &w[1]],
            target_pct,
            max_iterations: iters,
            check_every: inputs.solver.check_every,
            payoff,
            rake: None,
            bunching: None,
            variant: theta_postflop::kernel::CfrVariant::Dcfr,
            merge_rivers: true,
        })
    };
    let mut f = run(inputs.solver.max_iterations)?;
    let mut retried = false;
    if !f.converged && inputs.solver.retry_max_iterations > inputs.solver.max_iterations {
        f = run(inputs.solver.retry_max_iterations)?;
        retried = true;
    }
    let device_name = match f.device {
        FlopDevice::Gpu => "gpu",
        FlopDevice::Cpu => "cpu",
    };
    let gpu_refused = f.gpu_refused.clone();
    let outputs = outputs_of(inputs, &f, retried, start.elapsed().as_secs_f64())?;
    Ok(Solved { outputs, device: device_name, gpu_refused, gpu_sums: f.gpu_sums })
}

/// The arithmetic of the flop solver on a device.
pub fn precision(device: &str) -> &'static str {
    if device == "gpu" {
        "gpu: f32 storage and arithmetic"
    } else {
        "cpu: 16-bit strategy storage, f32 arithmetic"
    }
}
