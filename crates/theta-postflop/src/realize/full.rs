//! The solve of a leaf-net record (`theta datagen`): the label solve (`solve_flop_evs_raked_with`, one copy) with everything
//! kept that a reader could ask for later without solving again: each hand's EV, check-down, best response and EV halfway,
//! every decision before the next card, and what the solver really ran with.

use super::{curve_checked, solve_flop_evs_raked_with, FlopBets, FlopDevice, FlopPayoff, FlopRake, FlopTrace, GenSolve, Payoff};
use crate::kernel::CfrVariant;
use crate::solver::Game;
use std::sync::Arc;

/// What [`solve_flop_full`] solves: a flop, turn or river (by the cards of `board`), two players, out of position first.
#[derive(Clone)]
pub struct FullAsk<'a> {
    pub device: FlopDevice,
    pub board: &'a str,
    pub pot: f64,
    pub eff_stack: f64,
    pub bets: &'a FlopBets,
    pub ranges: [&'a [f32]; 2],
    pub target_pct: f64,
    pub max_iterations: u32,
    /// Iterations between exploitability checks.
    pub check_every: u32,
    pub payoff: FlopPayoff<'a>,
    /// Chip games on the CPU only.
    pub rake: Option<FlopRake>,
    pub bunching: Option<Arc<crate::bunching::Bunching>>,
    pub variant: CfrVariant,
    /// Whether river cards that no hand and no flush tells apart may be solved once.
    pub merge_rivers: bool,
}

/// What the solve ran with, read from the solved game and never from what was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct SolvedWith {
    /// The CFR variant's name ("dcfr") and the exponent its averages are weighted by (`t^averaging`).
    pub algorithm: String,
    pub averaging: u32,
    /// "16-bit" or "f32", and how 16-bit rows round ("none" for f32).
    pub storage: String,
    pub rounding: String,
    /// Whether the tree leaves suits out as twins of others, and river cards as twins of others (dead-card rivers).
    pub suits_reduced: bool,
    pub rivers_merged: bool,
    /// The folded players' cards: "none", or the method their weights were made with.
    pub bunching: String,
}

impl SolvedWith {
    pub(crate) fn of(g: &Game) -> SolvedWith {
        let packed = g.is_compressed();
        SolvedWith {
            algorithm: g.kernel_options().variant.name().into(),
            averaging: g.averaging() as u32,
            storage: if packed { "16-bit" } else { "f32" }.into(),
            rounding: if packed { crate::tree::rounding_name() } else { "none" }.into(),
            suits_reduced: g.is_isomorphic(),
            rivers_merged: g.has_dead_rivers(),
            bunching: "none".into(),
        }
    }
}

/// One decision before the next card. Strategies and EVs are action-major (actions x the player's hands, in the order of
/// `FlopFull::combos`); action EVs are in the units of `FlopFull::ev`, NaN for a hand that no opponent hand meets there.
#[derive(Clone, Debug)]
pub struct StreetNode {
    /// The actions that lead here, joined by ':' (theta-postflop's tokens; "" at the start of the spot).
    pub line: String,
    pub player: usize,
    pub actions: Vec<String>,
    pub strategy: Vec<f32>,
    pub action_ev: Vec<f64>,
}

/// Everything a leaf-net record keeps of one solve: per hand, not aggregated. Per player (0 out of position), the hands are
/// the solver's in `combos` (theta-cards combo indexes). EVs, check-down EVs, best-response values and the EVs halfway are in
/// chips; under a tournament payoff in chips of a pot-sized swing (`(x - lose[p]) * pot / swing[p]` of the prize value `x`), so
/// `prize = v * swing / pot + lose`.
#[derive(Clone, Debug)]
pub struct FlopFull {
    pub device: FlopDevice,
    pub gpu_refused: Option<String>,
    /// GPU solves: the terminal sums the kernel used, "split" (double-float) or "f32". None on the CPU.
    pub gpu_sums: Option<&'static str>,
    pub with: SolvedWith,
    pub combos: Vec<Vec<usize>>,
    pub ev: Vec<Vec<f64>>,
    pub checkdown: Vec<Vec<f64>>,
    /// Best response against the others' average strategies, per hand: at least `ev`.
    pub br: Vec<Vec<f64>>,
    /// The EVs at the check nearest half the iterations (`snap_iteration`): a noise estimate.
    pub snap: Vec<Vec<f64>>,
    pub snap_iteration: u32,
    /// Under a tournament payoff: the chip EV of the solved strategies per hand (None for chips).
    pub chip_ev: Option<Vec<Vec<f64>>>,
    /// Range totals per deal of the solved and the check-down game, mapped as the EVs.
    pub ev_total: Vec<f64>,
    pub checkdown_total: Vec<f64>,
    /// What the solve stops on, in the units of the EVs: 2-way chips the mean of the two best-response gains; under a
    /// tournament payoff, or with three or more players, the largest gain. Each player's own gain, and every check's
    /// (iteration, exploitability).
    pub exploitability: f64,
    pub gains: Vec<f64>,
    pub curve: Vec<(u32, f64)>,
    pub iterations: u32,
    pub converged: bool,
    /// Prize value when losing the pot and what winning it adds, per player (chips: 0 and the pot).
    pub lose: Vec<f64>,
    pub swing: Vec<f64>,
    /// Every decision before the next card, parents first.
    pub nodes: Vec<StreetNode>,
    pub tree_bytes: usize,
}

/// Solves a record's spot; a spot the GPU refuses is solved on the CPU and says so.
pub fn solve_flop_full(ask: &FullAsk) -> Result<FlopFull, String> {
    match solve(ask) {
        Err(why) if ask.device == FlopDevice::Gpu => {
            let mut out = solve(&FullAsk { device: FlopDevice::Cpu, ..ask.clone() })?;
            out.gpu_refused = Some(why);
            Ok(out)
        }
        done => done,
    }
}

fn solve(a: &FullAsk) -> Result<FlopFull, String> {
    let curve;
    let payoff = match a.payoff {
        FlopPayoff::Chips => None,
        FlopPayoff::Icm(i) => Some(Payoff::Icm(i)),
        FlopPayoff::Curve(c) => {
            curve = curve_checked(c, a.pot, a.eff_stack)?;
            Some(Payoff::Curve(&curve))
        }
        FlopPayoff::Ends(e) => Some(Payoff::Ends(e)),
    };
    let worth = payoff.map(|p| p.worth(a.pot)).transpose()?;
    let mut trace = FlopTrace { snapshots: true, ..Default::default() };
    let mut gen = GenSolve {
        check_every: a.check_every,
        keep: true,
        variant: Some(a.variant),
        merge_rivers: Some(a.merge_rivers),
        bunching: a.bunching.clone(),
        ..Default::default()
    };
    let evs = solve_flop_evs_raked_with(
        a.board, a.pot, a.eff_stack, a.bets, a.ranges, a.target_pct, a.max_iterations, payoff, Some(&mut trace), a.device, a.rake, Some(&mut gen),
    )?;
    let (Some(mut game), Some(check)) = (gen.game.take(), gen.check.take()) else { return Err("the solve kept no game".into()) };
    let (lose, swing) = worth.map_or(([0.0; 2], [a.pot; 2]), |w| (w.map(|x| x.base + x.lose), w.map(|x| x.swing)));
    // A value of `g` less its payoff table's zero, in chips of a pot-sized swing (as the label solve gives them).
    let in_chips = |g: &Game, p: usize, x: f64| match worth {
        Some(w) => (x - (w[p].lose - (g.payoff_zero(p) - w[p].base))) * (a.pot / w[p].swing),
        None => x,
    };
    let half = trace.at.iter().min_by_key(|(it, ..)| (2 * *it as i64 - evs.iterations as i64).abs()).ok_or("no iterations (max_iterations 0)")?;
    let col = |h: &[Vec<(usize, f64, f64)>; 2], f: fn(&(usize, f64, f64)) -> f64| h.iter().map(|v| v.iter().map(f).collect()).collect::<Vec<Vec<f64>>>();
    let br = (0..2).map(|p| game.hand_br_values_from_zero(p).into_iter().map(|x| in_chips(&game, p, x)).collect()).collect();
    let gains = match worth {
        Some(_) => trace.gaps.to_vec(),
        None => game.exploitability_per_player().to_vec(),
    };
    let mut nodes = Vec::new();
    street_nodes(&game, "r:0", &|p, x| in_chips(&game, p, x), &mut nodes)?;
    let mut with = SolvedWith::of(&game);
    if let Some(b) = &a.bunching {
        with.bunching = format!("{:?}", b.method()).to_lowercase();
    }
    Ok(FlopFull {
        device: a.device,
        gpu_refused: None,
        gpu_sums: gen.gpu_sums,
        with,
        combos: evs.hands.iter().map(|v| v.iter().map(|h| h.0).collect()).collect(),
        ev: col(&evs.hands, |h| h.1),
        checkdown: col(&evs.hands, |h| h.2),
        br,
        snap: col(&half.2.hands, |h| h.1),
        snap_iteration: half.0,
        ev_total: (0..2).map(|p| in_chips(&game, p, game.ev_from_zero(p))).collect(),
        checkdown_total: (0..2).map(|p| in_chips(&check, p, check.ev_from_zero(p))).collect(),
        exploitability: evs.exploitability,
        gains,
        curve: trace.at.iter().map(|x| (x.0, x.1)).collect(),
        iterations: evs.iterations,
        // The loop compares in other units: the last bit is not a miss.
        converged: evs.exploitability <= a.target_pct / 100.0 * a.pot * (1.0 + 1e-12),
        lose: lose.to_vec(),
        swing: swing.to_vec(),
        nodes,
        tree_bytes: trace.memory,
        // Last: it takes the payoffs off the game.
        chip_ev: worth.map(|_| (0..2).map(|p| game.hand_chip_evs_fast(p)).collect()),
    })
}

/// Every decision from `path` on down to the next card.
fn street_nodes(game: &Game, path: &str, units: &dyn Fn(usize, f64) -> f64, out: &mut Vec<StreetNode>) -> Result<(), String> {
    if !matches!(game.walk_path(path)?.node, crate::Node::Action(_)) {
        return Ok(());
    }
    let (player, strategy) = game.strategy_at(path)?;
    let actions = game.children_at(path)?;
    let children: Vec<String> = actions.iter().map(|a| format!("{path}:{a}")).collect();
    let mut action_ev = Vec::with_capacity(strategy.len());
    for c in &children {
        action_ev.extend(game.node_hand_evs_from_zero(c, player)?.into_iter().map(|x| units(player, x)));
    }
    let line = path.strip_prefix("r:0").unwrap_or(path).trim_start_matches(':').to_string();
    out.push(StreetNode { line, player, actions, strategy, action_ev });
    children.iter().try_for_each(|c| street_nodes(game, c, units, out))
}
