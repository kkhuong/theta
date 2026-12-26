//! One flop of equity realization (theta-preflop's `realize`, which values the flop of its Monte
//! Carlo preflop solver with exact postflop solves): a heads-up flop solved with a small bet tree,
//! and every hand's postflop EV next to its check-down EV (the same game without bets). Plain
//! arguments, so that theta-preflop does not depend on this crate; theta-api passes this to
//! theta-preflop as its flop solver (refactor phase 2; it was theta-realize's `solve_flops`).

use crate::range::Range;
use crate::solver::BuildOptions;
use crate::{Game, StreetSizes, TreeConfig};
use theta_payout::mtt_de::PotWorth;

/// The bet tree of a flop: the same for both players and every street's raises, bets in % of the
/// pot, raises in % of the pot after calling (empty: all-in is the only raise when `allin`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlopBets {
    pub flop: Vec<f64>,
    pub turn: Vec<f64>,
    pub river: Vec<f64>,
    pub raise: Vec<f64>,
    /// Leads of the player out of position into the previous street's aggressor (turn and river),
    /// % of the pot; empty: the street's bet sizes.
    pub donk: Vec<f64>,
    pub allin: bool,
    /// Bets and raises per street.
    pub cap: u32,
}

/// What [`solve_flop_evs`] gives.
#[derive(Clone, Debug)]
pub struct FlopEvs {
    /// Per player (0 out of position), per hand of its range on the board in the solver's order:
    /// the combo (theta-cards' combo index), its postflop EV and its check-down EV, in chips.
    pub hands: [Vec<(usize, f64, f64)>; 2],
    /// Exploitability of the postflop solve (chips) when it stopped, and its iterations.
    pub exploitability: f64,
    pub iterations: u32,
}

/// How the flop games are built: 16-bit storage and only one turn / river card per suit-isomorphic
/// class (`BuildOptions`; exact, up to 3.4x less memory on a monotone flop).
const SMALL: BuildOptions = BuildOptions { compressed: true, isomorphic: true };

pub(crate) fn sizes(bets: &FlopBets) -> [[StreetSizes; 3]; 2] {
    let donk = if bets.donk.is_empty() { None } else { Some(bets.donk.clone()) };
    let street = |bet: &Vec<f64>| StreetSizes { bet: bet.clone(), raise: bets.raise.clone(), reraise: vec![], donk: donk.clone(), allin: bets.allin };
    let one = [street(&bets.flop), street(&bets.turn), street(&bets.river)];
    [one.clone(), one]
}

/// Solves the heads-up flop `board` (pot and effective stack in big blinds, `ranges`: 1326 combo
/// weights per player, out of position first) with `bets`, 20 iterations at a time until the
/// exploitability is at most `target_pct` % of the pot or `max_iterations` are done, and reads
/// every hand's EV; then the same game without bets (the check-down) for the check-down EVs.
/// Both games are built 16-bit and suit-isomorphic, with the fast isomorphism; the solve splits its
/// work over the threads of the rayon pool it is called in.
pub fn solve_flop_evs(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
) -> Result<FlopEvs, String> {
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, None, None, FlopDevice::Cpu, None)
}

/// Tournament payouts for [`solve_flop_evs_icm`]: the two players' stacks behind at the flop
/// (out of position first; at least the effective stack), everyone else's stack (at this table or any
/// other: the whole field left) and the payouts, all in big blinds / prize units.
#[derive(Clone, Debug, PartialEq)]
pub struct FlopIcm {
    pub behind: [f64; 2],
    pub others: Vec<f64>,
    pub payouts: Vec<f64>,
}

impl FlopIcm {
    /// What winning the pot is worth over losing it, per player ($). An error on stacks or payouts that are not numbers, or
    /// no payouts.
    pub fn swing(&self, pot: f64) -> Result<[f64; 2], String> {
        Ok(self.worth(pot)?.map(|w| w.swing))
    }

    /// What losing the pot leaves each player and what winning it adds ($), refusing nothing for being small.
    pub fn worth(&self, pot: f64) -> Result<[PotWorth; 2], String> {
        theta_payout::mtt_de::pot_worth(&self.payouts, self.behind, pot, &self.others)
    }

    /// What the pot is worth to each player; refused where that is practically nothing ([`MIN_POT_WORTH`] of the largest
    /// difference between two places' prizes).
    fn worth_checked(&self, pot: f64) -> Result<[PotWorth; 2], String> {
        let worth = self.worth(pot)?;
        let prizes = (0..2 + self.others.len()).map(|k| self.payouts.get(k).copied().unwrap_or(0.0));
        let (low, high) = prizes.fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
        if high <= low {
            return Err("every place still to be played for pays the same, so no pot is worth anything: solve this spot for chips, or check the payouts and the stacks".into());
        }
        for (p, w) in worth.iter().enumerate() {
            pot_worth_something(p, pot, w.swing, high - low, "the prizes still to be played for")?;
        }
        Ok(worth)
    }
}

/// The least a pot may be worth to a player, as a share of what is at stake (ICM: the largest difference between two
/// places' prizes; a value curve: the player's value), for a flop solve in prize money: a trillionth, a ten-thousandth of
/// a cent where a seat is worth $1,000,000. Below it a label would say how to play a pot nobody would lift a card for.
///
/// It is a choice of meaning for ICM, whose arithmetic goes on far below (`theta_payout::mtt_de::pot_worth`), and of
/// arithmetic for a curve: its values carry the whole equity in f64, right to a few 1e-16 of it, so at this limit a value
/// is still right to about 0.1 % of the pot.
pub const MIN_POT_WORTH: f64 = 1e-12;

/// An error, for a poker player, where winning the pot adds less than [`MIN_POT_WORTH`] of `stake` to player `p`.
fn pot_worth_something(p: usize, pot: f64, swing: f64, stake: f64, of_what: &str) -> Result<(), String> {
    if swing >= MIN_POT_WORTH * stake.abs() && swing > 0.0 {
        return Ok(());
    }
    let who = ["out of position", "in position"][p];
    if !swing.is_finite() || swing < -MIN_POT_WORTH * stake.abs() {
        return Err(format!("winning this pot of {pot} does not gain the player {who} any prize money (it changes by {swing:e}): check the payouts and the stacks"));
    }
    Err(format!(
        "winning this pot of {pot} is worth practically nothing in prize money to the player {who} (less than a trillionth of {of_what}): \
         the prize is as good as decided whatever happens in the hand, so there is no tournament strategy to solve. Solve the spot for chips, or check the payouts and the stacks"
    ))
}

/// Any tournament valuation of the hand's end for [`solve_flop_evs_curve`]: each player's value
/// (prize units) as a function of the out-of-position player's stack after the hand, the other
/// stacks fixed and the in-position player holding the rest of the two players' chips. Given at
/// `stacks` (ascending, big blinds) and linear in between; theta-preflop computes it with the
/// solve's own equity model (ICM, MTT ICM, FGS, bounties: `theta_preflop::realize::end_curve`).
#[derive(Clone, Debug, PartialEq)]
pub struct FlopCurve {
    /// The two players' stacks behind at the flop (out of position first).
    pub behind: [f64; 2],
    /// Out of position's stack after the hand, ascending: from `behind[0] - E` to
    /// `behind[0] + pot + E` (E the effective stack), with `behind[0]` and `behind[0] + pot` among them.
    pub stacks: Vec<f64>,
    /// Per player (out of position first), its value at each of `stacks`.
    pub values: [Vec<f64>; 2],
}

impl FlopCurve {
    /// Checks the shape: at least two points, ascending, finite, one value per point.
    pub fn validate(&self) -> Result<(), String> {
        let n = self.stacks.len();
        if n < 2 || self.values.iter().any(|v| v.len() != n) {
            return Err(format!("a value curve needs at least two points and one value per point per player ({n} points)"));
        }
        if self.stacks.windows(2).any(|w| !(w[1] > w[0])) || self.stacks.iter().chain(self.values.iter().flatten()).any(|x| !x.is_finite()) {
            return Err("a value curve's stacks must ascend and every number be finite".into());
        }
        Ok(())
    }

    /// Player `p`'s value when out of position ends the hand with `s` (clamped to the curve).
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
        let t = (s - x[k - 1]) / (x[k] - x[k - 1]);
        y[k - 1] + t * (y[k] - y[k - 1])
    }

    /// Player `p`'s value when `winner` takes the pot (and nothing more changes hands).
    fn value(&self, pot: f64, p: usize, winner: usize) -> f64 {
        let s = if winner == 0 { self.behind[0] + pot } else { self.behind[0] };
        self.value_at(p, s)
    }

    /// What winning the pot is worth over losing it, per player (prize units).
    pub fn swing(&self, pot: f64) -> [f64; 2] {
        [0, 1].map(|p| self.value(pot, p, p) - self.value(pot, p, 1 - p))
    }
}

/// [`solve_flop_evs`] with the payoffs of a [`FlopCurve`] (`Game::set_utility`), in the same units
/// as [`solve_flop_evs_icm`]: chips of a pot-sized swing per player. What generalises the ICM net's
/// target to FGS, MTT ICM and bounties.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_curve(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    curve: &FlopCurve,
) -> Result<FlopEvs, String> {
    let curve = curve_checked(curve, pot, eff_stack)?;
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Curve(&curve)), None, FlopDevice::Cpu, None)
}

/// Where a flop solve's time goes (process CPU seconds, so meaningful with one solver thread) and, when
/// `snapshots` is set, the hand EVs at every exploitability check: what a solve stopped at that check would
/// have returned (DCFR's averages do not depend on when the solve stops). For the training-data tools
/// (`leafnet_data`, `datagen_probe`): the label noise of a stopping rule and the cost of each phase.
#[derive(Clone, Debug, Default)]
pub struct FlopTrace {
    pub snapshots: bool,
    /// Building the bet tree (and its payoff table).
    pub build: f64,
    /// CFR iterations.
    pub iterate: f64,
    /// Exploitability checks.
    pub check: f64,
    /// Building and evaluating the check-down game.
    pub checkdown: f64,
    /// Reading the hand EVs.
    pub evs: f64,
    /// Bytes of the bet tree's storage (`Game::storage_bytes`).
    pub memory: usize,
    /// (iteration, exploitability in the returned units, the solve's result had it stopped there).
    pub at: Vec<(u32, f64, FlopEvs)>,
    /// Under ICM or a value curve: each player's best-response gain at the last check, in chips of its own pot-sized swing
    /// (the units of its labels). The solve stops when the larger is within the target.
    pub gaps: [f64; 2],
}

/// [`solve_flop_evs_curve`] recording a [`FlopTrace`].
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_curve_traced(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    curve: &FlopCurve,
    trace: &mut FlopTrace,
) -> Result<FlopEvs, String> {
    let curve = curve_checked(curve, pot, eff_stack)?;
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Curve(&curve)), Some(trace), FlopDevice::Cpu, None)
}

/// [`solve_flop_evs_icm`] recording a [`FlopTrace`].
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_icm_traced(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: &FlopIcm,
    trace: &mut FlopTrace,
) -> Result<FlopEvs, String> {
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Icm(icm)), Some(trace), FlopDevice::Cpu, None)
}

/// The curve [`solve_flop_evs_curve`] solves with: validated, stacks a rounding below the effective stack lifted to it,
/// every player's swing positive.
fn curve_checked(curve: &FlopCurve, pot: f64, eff_stack: f64) -> Result<FlopCurve, String> {
    curve.validate()?;
    // Stacks read off a chip grid can sit a rounding below the effective stack.
    let mut curve = curve.clone();
    for b in &mut curve.behind {
        if *b < eff_stack && *b > eff_stack - 1e-3 {
            *b = eff_stack;
        }
    }
    for (p, swing) in curve.swing(pot).into_iter().enumerate() {
        pot_worth_something(p, pot, swing, curve.value(pot, p, 1 - p), "what the player's stack is worth")?;
    }
    Ok(curve)
}

#[derive(Clone, Copy)]
enum Payoff<'a> {
    Icm(&'a FlopIcm),
    Curve(&'a FlopCurve),
}

impl Payoff<'_> {
    fn set(&self, game: &mut Game) -> Result<(), String> {
        match *self {
            Payoff::Icm(i) => game.set_icm(i.behind, &i.others, &i.payouts),
            Payoff::Curve(c) => {
                let c = c.clone();
                let start = c.behind;
                game.set_utility(start, move |p, fin| c.value_at(p, fin[0]))
            }
        }
    }
    /// What the pot is worth to each player; an error where a label could not be read in its units (a curve was checked by
    /// `curve_checked`).
    fn worth(&self, pot: f64) -> Result<[PotWorth; 2], String> {
        match *self {
            Payoff::Icm(i) => i.worth_checked(pot),
            Payoff::Curve(c) => {
                let swing = c.swing(pot);
                Ok([0, 1].map(|p| PotWorth { base: 0.0, lose: c.value(pot, p, 1 - p), swing: swing[p] }))
            }
        }
    }
}

/// [`solve_flop_evs`] with ICM payoffs (`Game::set_icm` on both games). Every EV is given in
/// chips of a pot-sized swing: `pot * ($EV - $ if the player loses the pot) / swing`, so that
/// (postflop - check-down) / pot is the player's gain as a share of what the pot is worth to him
/// in prize money (the leaf net's ICM target, `theta_preflop::realize::leafnet`). The
/// exploitability is the larger of the two players' best-response gains, each in chips of its own pot-sized swing (the
/// units of its labels); the solve stops when it is within `target_pct` of the pot.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_icm(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: &FlopIcm,
) -> Result<FlopEvs, String> {
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Icm(icm)), None, FlopDevice::Cpu, None)
}

/// Where a flop solve runs: theta's CPU kernel (16-bit storage, the default) or the GPU (`device: "gpu"`'s kernel,
/// `gpu_kernel::GpuRun`: f32 storage with strategy sums, DCFR; native Metal (feature `gpu`, macOS) or CubeCL (feature
/// `gpu-cubecl`, 2026-12-22), whichever `gpu_kernel::family` picks). Same tree, payoffs and stopping
/// rule; the exploitability checks and the check-down game stay on the CPU. For the leaf-net data generator's GPU
/// worker (`leafnet_data`, LEAFNET_DEVICE=gpu; results/gpu_speed_2026-12-20).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FlopDevice {
    #[default]
    Cpu,
    Gpu,
}

/// The payoffs of [`solve_flop_evs_on`]: chips ([`solve_flop_evs`]), ICM ([`solve_flop_evs_icm`]) or a value curve
/// ([`solve_flop_evs_curve`]).
#[derive(Clone, Copy, Debug)]
pub enum FlopPayoff<'a> {
    Chips,
    Icm(&'a FlopIcm),
    Curve(&'a FlopCurve),
}

/// What [`solve_flop_evs_on`] gives: the answer, the device that solved it and, when the GPU was asked for and
/// refused, why.
#[derive(Clone, Debug)]
pub struct FlopSolved {
    pub evs: FlopEvs,
    pub device: FlopDevice,
    pub gpu_refused: Option<String>,
}

/// [`solve_flop_evs`], [`solve_flop_evs_icm`] or [`solve_flop_evs_curve`] (by `payoff`) on `device`. A spot the GPU
/// refuses (`subtree_plan::tiny_compatible_mass`, memory, any other GPU error) is solved on the CPU and says so: a
/// data set must never miss the spots one device cannot solve. An error is the CPU's.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_on(
    device: FlopDevice,
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    payoff: FlopPayoff,
) -> Result<FlopSolved, String> {
    let curve;
    let p = match payoff {
        FlopPayoff::Chips => None,
        FlopPayoff::Icm(i) => Some(Payoff::Icm(i)),
        FlopPayoff::Curve(c) => {
            curve = curve_checked(c, pot, eff_stack)?;
            Some(Payoff::Curve(&curve))
        }
    };
    let solve = |device| {
        let evs = solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, p, None, device, None)?;
        Ok::<_, String>(FlopSolved { evs, device, gpu_refused: None })
    };
    match solve(device) {
        Err(why) if device == FlopDevice::Gpu => Ok(FlopSolved { gpu_refused: Some(why), ..solve(FlopDevice::Cpu)? }),
        done => done,
    }
}

/// Everything a leaf-net record keeps of one flop solve (`theta datagen`, record v1): per hand, not aggregated.
/// Per player (0 out of position), the hands are the solver's in `combos` (theta-cards combo indexes). EVs, check-down
/// EVs, best-response values and snapshots are in chips; under ICM in chips of a pot-sized swing like
/// [`solve_flop_evs_icm`] (`(x - lose[p]) * pot / swing[p]` of the $ value `x`), so `$ = v * swing / pot + lose`. They are
/// read as differences from the payoff table's zero, so a player almost sure of a prize keeps all the pot's digits.
#[derive(Clone, Debug)]
pub struct FlopFull {
    pub device: FlopDevice,
    pub gpu_refused: Option<String>,
    /// GPU solves: the terminal sums the kernel used, "split" (double-float) or "f32" (`GpuRun::sums`). None on the CPU.
    /// Read from what ran, never from what was asked for.
    pub gpu_sums: Option<&'static str>,
    pub combos: [Vec<usize>; 2],
    pub ev: [Vec<f64>; 2],
    pub checkdown: [Vec<f64>; 2],
    /// Best response against the opponent's average strategy, per hand: at least `ev`.
    pub br: [Vec<f64>; 2],
    /// The EVs at the check nearest half the iterations (`snap_iteration`): a noise estimate.
    pub snap: [Vec<f64>; 2],
    pub snap_iteration: u32,
    /// Under ICM: the chip EV of the solved strategies per hand (None for chips).
    pub chip_ev: Option<[Vec<f64>; 2]>,
    /// Range totals per hand pair (`Game::ev_fast`) of the postflop and check-down games, mapped as the EVs.
    pub ev_total: [f64; 2],
    pub checkdown_total: [f64; 2],
    /// As [`FlopEvs::exploitability`]: chips, the mean of the two best-response gains; under ICM or a curve the larger, each
    /// in chips of its own swing. Each player's own gain, and the curve of the checks: (iteration, exploitability).
    pub exploitability: f64,
    pub exploitability_per_player: [f64; 2],
    pub curve: Vec<(u32, f64)>,
    pub iterations: u32,
    pub converged: bool,
    /// $ when losing the pot and $ swing of the pot, per player (chips: 0 and the pot).
    pub lose: [f64; 2],
    pub swing: [f64; 2],
    pub root: FlopRoot,
    pub tree_bytes: usize,
}

/// The first decisions: out of position's root and in position's reply to each of its actions. Strategies are
/// action-major (actions x the player's hands, `FlopFull::combos` order); action EVs are per hand at each child
/// (`Game::node_hand_evs`), in the units of `FlopFull::ev` (chips; under ICM chips of a pot-sized swing).
#[derive(Clone, Debug, Default)]
pub struct FlopRoot {
    pub actions: Vec<String>,
    pub strategy: Vec<f32>,
    pub action_ev: Vec<f64>,
    /// (out of position's action, in position's actions there, strategy, action EVs); empty where the action ends
    /// the hand or deals a card.
    pub replies: Vec<FlopReply>,
}

/// One entry of [`FlopRoot::replies`].
pub type FlopReply = (String, Vec<String>, Vec<f32>, Vec<f64>);

/// [`solve_flop_evs_on`] keeping everything per hand ([`FlopFull`]); a spot the GPU refuses is solved on the CPU
/// and says so.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_full(
    device: FlopDevice,
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    payoff: FlopPayoff,
) -> Result<FlopFull, String> {
    let curve;
    let p = match payoff {
        FlopPayoff::Chips => None,
        FlopPayoff::Icm(i) => Some(Payoff::Icm(i)),
        FlopPayoff::Curve(c) => {
            curve = curve_checked(c, pot, eff_stack)?;
            Some(Payoff::Curve(&curve))
        }
    };
    match solve_flop_full_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, p, device) {
        Err(why) if device == FlopDevice::Gpu => {
            let mut out = solve_flop_full_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, p, FlopDevice::Cpu)?;
            out.gpu_refused = Some(why);
            Ok(out)
        }
        done => done,
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_flop_full_with(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: Option<Payoff>,
    device: FlopDevice,
) -> Result<FlopFull, String> {
    // Before the tree is built: a pot worth nothing to a player is refused.
    let worth = icm.map(|i| i.worth(pot)).transpose()?;
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let board = crate::cards::parse_board(board)?;
    let base = TreeConfig { board, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, ..Default::default() };
    let opts = match device {
        FlopDevice::Cpu => SMALL,
        FlopDevice::Gpu => BuildOptions { compressed: false, isomorphic: true },
    };
    let mut game = Game::with_options(TreeConfig { sizes: sizes(bets), ..base.clone() }, [&ranges[0], &ranges[1]], opts)?;
    game.set_fast_isomorphism(true);
    if let Some(i) = icm {
        i.set(&mut game)?;
    }
    let (lose, swing) = worth.map_or(([0.0; 2], [pot; 2]), |w| (w.map(|x| x.base + x.lose), w.map(|x| x.swing)));
    // A value of `g` less its payoff table's zero, in chips of a pot-sized swing (as it is for chips): as `solve_flop_evs_with`.
    let in_chips = |g: &Game, p: usize, x: f64| match worth {
        Some(w) => (x - (w[p].lose - (g.payoff_zero(p) - w[p].base))) * (pot / w[p].swing),
        None => x,
    };
    let target = target_pct / 100.0 * pot;
    let mut check = Game::with_options(base.clone(), [&ranges[0], &ranges[1]], SMALL)?;
    check.set_fast_isomorphism(true);
    if let Some(i) = icm {
        i.set(&mut check)?;
    }
    let mut gpu = match device {
        FlopDevice::Cpu => None,
        FlopDevice::Gpu => Some(flop_gpu_start(&mut game)?),
    };
    let (mut expl, mut curve_pts) = (f64::INFINITY, Vec::new());
    let mut snaps: Vec<(u32, [Vec<f64>; 2])> = Vec::new();
    while game.iteration < max_iterations {
        match gpu.as_mut() {
            Some(g) => flop_gpu_iterate(g, &mut game, 20)?,
            None => {
                for _ in 0..20 {
                    game.iterate();
                }
            }
        }
        // The stop rule of `solve_flop_evs_with`: under ICM or a curve each player's gain, as a share of its own swing.
        let evs;
        (expl, evs) = match game.exploitability_fast_gaps() {
            Some((gap, evs)) => {
                let own = [0, 1].map(|p| gap[p] * pot / swing[p]);
                (if own.iter().any(|x| x.is_nan()) { f64::NAN } else { own[0].max(own[1]) }, evs)
            }
            None => (game.exploitability_fast_evs().0.0, [0, 1].map(|p| game.hand_evs_from_zero(p))),
        };
        if !expl.is_finite() {
            let on = if gpu.is_some() { "GPU" } else { "CPU" };
            return Err(format!("the {on} flop solve's exploitability at iteration {} is not a number ({expl})", game.iteration));
        }
        curve_pts.push((game.iteration, expl));
        snaps.push((game.iteration, evs));
        if expl <= target {
            break;
        }
    }
    let iterations = game.iteration;
    let (last_it, last) = snaps.last().cloned().ok_or("no iterations (max_iterations 0)")?;
    debug_assert_eq!(last_it, iterations);
    let half = snaps.iter().min_by_key(|(it, _)| (2 * *it as i64 - iterations as i64).abs()).cloned().expect("a snapshot");
    let combos = [0, 1].map(|p| game.t.hands[p].iter().map(|&(a, b)| crate::cards::combo_index(a, b)).collect::<Vec<_>>());
    let mapped = |g: &Game, p: usize, v: &[f64]| v.iter().map(|&x| in_chips(g, p, x)).collect::<Vec<f64>>();
    let ev = [0, 1].map(|p| mapped(&game, p, &last[p]));
    let snap = [0, 1].map(|p| mapped(&game, p, &half.1[p]));
    let br = [0, 1].map(|p| mapped(&game, p, &game.hand_br_values_from_zero(p)));
    let down = [0, 1].map(|p| mapped(&check, p, &check.hand_evs_from_zero(p)));
    let ev_total = [0, 1].map(|p| in_chips(&game, p, game.ev_from_zero(p)));
    let checkdown_total = [0, 1].map(|p| in_chips(&check, p, check.ev_from_zero(p)));
    let per = game.exploitability_per_player();
    let exploitability_per_player = [0, 1].map(|p| if icm.is_some() { per[p] * pot / swing[p] } else { per[p] });
    // The first decisions. Action EVs in the payoff the strategies were solved for, mapped as `ev` (under ICM a
    // chip EV per action would not be what the strategy weighs: sum over a of strategy x action EV is `ev`).
    let action_evs = |path: &str, p: usize| -> Result<Vec<f64>, String> { Ok(mapped(&game, p, &game.node_hand_evs_from_zero(path, p)?)) };
    let mut root = FlopRoot::default();
    let (_, strategy) = game.strategy_at("r:0")?;
    root.actions = game.children_at("r:0")?;
    root.strategy = strategy;
    for a in root.actions.clone() {
        let path = format!("r:0:{a}");
        root.action_ev.extend(action_evs(&path, 0)?);
        if let Ok((1, s)) = game.strategy_at(&path) {
            let replies = game.children_at(&path)?;
            let mut evs = Vec::new();
            for r in &replies {
                evs.extend(action_evs(&format!("{path}:{r}"), 1)?);
            }
            root.replies.push((a, replies, s, evs));
        }
    }
    let chip_ev = icm.map(|_| [0, 1].map(|p| game.hand_chip_evs_fast(p)));
    Ok(FlopFull {
        device,
        gpu_refused: None,
        gpu_sums: gpu.as_ref().map(flop_gpu_sums),
        combos,
        ev,
        checkdown: down,
        br,
        snap,
        snap_iteration: half.0,
        chip_ev,
        ev_total,
        checkdown_total,
        exploitability: expl,
        exploitability_per_player,
        curve: curve_pts,
        iterations,
        converged: expl <= target,
        lose,
        swing,
        root,
        tree_bytes: game.storage_bytes(),
    })
}

#[cfg(test)]
thread_local! {
    /// Tests: the next exploitability check of this thread reads NaN (a broken solve).
    static POISON_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The GPU run of a [`FlopDevice::Gpu`] solve (never constructed without the feature).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
type FlopGpu = crate::gpu_kernel::GpuRun;
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
enum FlopGpu {}

/// Whether [`FlopDevice::Gpu`] can run here (a GPU kernel built and its device found), else why not.
pub fn flop_gpu_ready() -> Result<(), String> {
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    return match crate::gpu_kernel::GpuRun::unavailable_reason() {
        None => Ok(()),
        Some(why) => Err(why),
    };
    #[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
    Err("this theta was built without a GPU kernel (feature gpu on macOS, or gpu-cubecl)".into())
}

#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn flop_gpu_start(game: &mut Game) -> Result<FlopGpu, String> {
    crate::gpu_kernel::GpuRun::start(game)
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn flop_gpu_start(_: &mut Game) -> Result<FlopGpu, String> {
    Err("this theta was built without a GPU kernel (feature gpu on macOS, or gpu-cubecl)".into())
}

/// The terminal sums a run uses (`GpuRun::sums`).
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn flop_gpu_sums(gpu: &FlopGpu) -> &'static str {
    gpu.sums()
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn flop_gpu_sums(gpu: &FlopGpu) -> &'static str {
    match *gpu {}
}

/// `count` iterations on the GPU, then the strategy sums (and the iteration count) into the game for its readers.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
fn flop_gpu_iterate(gpu: &mut FlopGpu, game: &mut Game, count: u32) -> Result<(), String> {
    gpu.iterate(count)?;
    gpu.sync_strategy_sums(game)
}
#[cfg(not(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
fn flop_gpu_iterate(gpu: &mut FlopGpu, _: &mut Game, _: u32) -> Result<(), String> {
    match *gpu {}
}

#[allow(clippy::too_many_arguments)]
fn solve_flop_evs_with(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: Option<Payoff>,
    trace: Option<&mut FlopTrace>,
    device: FlopDevice,
    gen: Option<&mut GenSolve>,
) -> Result<FlopEvs, String> {
    solve_flop_evs_raked_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, icm, trace, device, None, gen)
}

/// Rake of a cash game's flop ([`solve_flop_evs_raked`]): a fraction of the whole pot, at most `cap` big blinds per hand
/// (the hand's cap: the preflop pot is raked the same way when the flop is checked down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlopRake {
    pub fraction: f64,
    pub cap: f64,
}

/// [`solve_flop_evs`] of a raked cash game: both games (the bet tree and the check-down) pay `rake` out of every pot, fold
/// or showdown (a pot that saw the flop is raked), so the two players' values add up to the pot minus the rake.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_raked(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    rake: FlopRake,
) -> Result<FlopEvs, String> {
    solve_flop_evs_raked_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, None, None, FlopDevice::Cpu, Some(rake), None)
}

#[allow(clippy::too_many_arguments)]
fn solve_flop_evs_raked_with(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: Option<Payoff>,
    mut trace: Option<&mut FlopTrace>,
    device: FlopDevice,
    rake: Option<FlopRake>,
    mut gen: Option<&mut GenSolve>,
) -> Result<FlopEvs, String> {
    if rake.is_some() && (icm.is_some() || device != FlopDevice::Cpu) {
        return Err("a raked flop is solved for chips on the CPU".into());
    }
    let set_rake = |g: &mut Game| {
        if let Some(r) = rake {
            g.rake_fraction = r.fraction;
            g.rake_cap = r.cap;
            g.rake_folds = true;
        }
    };
    // Before the tree is built: a pot worth nothing to a player is refused.
    let worth = icm.map(|i| i.worth(pot)).transpose()?;
    let mut clock = Clock(trace.as_ref().map(|_| theta_runtime::os::process_cpu_seconds()));
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let board = crate::cards::parse_board(board)?;
    let base = TreeConfig { board, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, ..Default::default() };
    // The GPU has no 16-bit storage: f32 rows (and strategy sums), still suit-isomorphic.
    let opts = match device {
        FlopDevice::Cpu => SMALL,
        FlopDevice::Gpu => BuildOptions { compressed: false, isomorphic: true },
    };
    let dead_rivers = match device {
        FlopDevice::Cpu => crate::dead_rivers::on_cpu(),
        FlopDevice::Gpu => crate::dead_rivers::on_gpu(),
    };
    let mut game = Game::with_dead_rivers(TreeConfig { sizes: sizes(bets), ..base.clone() }, [&ranges[0], &ranges[1]], opts, dead_rivers)?;
    game.set_fast_isomorphism(true);
    set_rake(&mut game);
    if let Some(i) = icm {
        i.set(&mut game)?;
    }
    // Under ICM: $ per chip of the pot, from the mean swing.
    let scale = worth.map_or(1.0, |w| (w[0].swing + w[1].swing) / 2.0 / pot);
    if let Some(t) = trace.as_deref_mut() {
        t.memory = game.storage_bytes();
    }
    clock.mark(&mut trace, |t| &mut t.build);
    // Opt-in (GenSolve): seed from a neighbouring spot's solve, then solve on to the same target from there.
    let check_every = gen.as_ref().map_or(CHECK_EVERY, |g| if g.check_every == 0 { CHECK_EVERY } else { g.check_every });
    if let Some(g) = gen.as_deref_mut() {
        if let (Some(mut seed), Some(opts)) = (g.seed.take(), g.warm) {
            let t0 = theta_runtime::os::process_cpu_seconds();
            let report = crate::warm::transfer_from_neighbour(&mut seed, &mut game, &opts)?;
            drop(seed);
            // Fine-game iterations the transfer itself ran (Method::Strategy: one, at the DCFR clock 1).
            g.warm_iterations = if opts.method == crate::warm::Method::Strategy { 1 } else { 0 };
            g.report = Some(report);
            g.warm_seconds = theta_runtime::os::process_cpu_seconds() - t0;
        }
    }
    // The DCFR clock after a warm start: the stop rule counts the iterations run from here.
    let clock0 = game.iteration;
    let target = target_pct / 100.0 * pot * scale;
    // A game's EVs of player `p` as `Game::hand_evs_from_zero` gives them, in chips of a pot-sized swing (as they are
    // without ICM). The value of losing the pot is counted from the zero of that game's payoffs too: both are the same small
    // difference from a prize where the player is almost sure of it, and nothing cancels.
    let in_chips = |g: &Game, p: usize, evs: &[f64]| -> Vec<f64> {
        let Some(w) = worth else { return evs.to_vec() };
        let (lose, k) = (w[p].lose - (g.payoff_zero(p) - w[p].base), pot / w[p].swing);
        evs.iter().map(|x| (x - lose) * k).collect()
    };
    // The check-down game's EVs. First when snapshots are wanted (each snapshot needs them).
    let checkdown = |clock: &mut Clock, trace: &mut Option<&mut FlopTrace>| -> Result<[Vec<f64>; 2], String> {
        let mut check = Game::with_options(base.clone(), [&ranges[0], &ranges[1]], SMALL)?;
        check.set_fast_isomorphism(true);
        set_rake(&mut check);
        if let Some(i) = icm {
            i.set(&mut check)?;
        }
        let down = [0, 1].map(|p| in_chips(&check, p, &check.hand_evs_from_zero(p)));
        clock.mark(trace, |t| &mut t.checkdown);
        Ok(down)
    };
    let snapshots = trace.as_ref().is_some_and(|t| t.snapshots);
    let mut early = if snapshots { Some(checkdown(&mut clock, &mut trace)?) } else { None };
    // The hands' EVs from `post` (per player, `Game::hand_evs_from_zero`) and the check-down's (`checkdown`).
    let read = |game: &Game, post: &[Vec<f64>; 2], down: &[Vec<f64>; 2]| -> [Vec<(usize, f64, f64)>; 2] {
        [0, 1].map(|p| {
            let post = in_chips(game, p, &post[p]);
            game.t.hands[p].iter().zip(post.iter().zip(&down[p])).map(|(&(a, b), (&x, &y))| (crate::cards::combo_index(a, b), x, y)).collect()
        })
    };
    let mut expl = f64::INFINITY;
    // The hand EVs the last check walked (games with payoffs: `exploitability_fast_evs`), reused at the end.
    let mut post: Option<[Vec<f64>; 2]> = None;
    // On the GPU: the payoffs are set, so the kernel reads them.
    let mut gpu = match device {
        FlopDevice::Cpu => None,
        FlopDevice::Gpu => Some(flop_gpu_start(&mut game)?),
    };
    while game.iteration - clock0 < max_iterations {
        match gpu.as_mut() {
            Some(g) => flop_gpu_iterate(g, &mut game, check_every)?,
            None => {
                for _ in 0..check_every {
                    game.iterate();
                }
            }
        }
        clock.mark(&mut trace, |t| &mut t.iterate);
        // Under ICM or a curve every player's labels are shares of its own swing: the stop rule holds each player's gain
        // in those units to the target (the mean, in $ of the mean swing, let the smaller-swing player's labels be off by
        // more). `expl` stays in the units of `target` ($ of the mean swing).
        match (worth, game.exploitability_fast_gaps()) {
            (Some(w), Some((gap, evs))) => {
                let own = [0, 1].map(|p| gap[p] * pot / w[p].swing);
                if let Some(t) = trace.as_deref_mut() {
                    t.gaps = own;
                }
                (expl, post) = (if own.iter().any(|x| x.is_nan()) { f64::NAN } else { own[0].max(own[1]) * scale }, Some(evs));
            }
            _ => {
                let ((e, _), evs) = game.exploitability_fast_evs();
                theta_runtime::gains::all_finite("the exploitability", &[e])?;
                (expl, post) = (e, evs);
            }
        }
        if let Some(g) = gen.as_deref_mut() {
            g.curve.push((game.iteration - clock0, expl / scale));
        }
        clock.mark(&mut trace, |t| &mut t.check);
        #[cfg(test)]
        if POISON_CHECK.with(|n| n.replace(false)) {
            expl = f64::NAN;
        }
        // A gain that is not a number (a broken GPU step, NaN regrets) never passes the stop rule silently nor makes a
        // label: the solve is refused with the reason (a GPU solve then runs on the CPU, `solve_flop_evs_on`).
        if !expl.is_finite() {
            let on = if gpu.is_some() { "GPU" } else { "CPU" };
            return Err(format!("the {on} flop solve's exploitability at iteration {} is not a number ({expl})", game.iteration));
        }
        if let Some(down) = &early {
            let evs = post.clone().unwrap_or_else(|| [0, 1].map(|p| game.hand_evs_from_zero(p)));
            let hands = read(&game, &evs, down);
            if let Some(t) = trace.as_deref_mut() {
                t.at.push((game.iteration - clock0, expl / scale, FlopEvs { hands, exploitability: expl / scale, iterations: game.iteration - clock0 }));
            }
            clock.mark(&mut trace, |t| &mut t.evs);
        }
        if expl <= target {
            break;
        }
    }
    let down = match early.take() {
        Some(x) => x,
        None => checkdown(&mut clock, &mut trace)?,
    };
    let post_iterations = game.iteration - clock0;
    let post = post.unwrap_or_else(|| [0, 1].map(|p| game.hand_evs_from_zero(p)));
    let hands = read(&game, &post, &down);
    clock.mark(&mut trace, |t| &mut t.evs);
    if let Some(g) = gen {
        if let Some(o) = g.subs.clone() {
            if icm.is_some() {
                return Err("subgame samples are read from chip solves only".into());
            }
            game.sync_isomorphic();
            g.samples = subgame_samples(&game, &o)?;
        }
        if g.keep {
            g.game = Some(game);
        }
    }
    Ok(FlopEvs { hands, exploitability: expl / scale, iterations: post_iterations })
}

/// Iterations between exploitability checks of a flop solve (the stop rule's cadence).
pub const CHECK_EVERY: u32 = 20;

/// Opt-in extras of a training-data flop solve ([`solve_flop_evs_gen`]; theta-api's `leafnet_data` with
/// LEAFNET_WARM / LEAFNET_SUBS / LEAFNET_CHECK_EVERY; results/leafnet_fast_2026-12-21). The default is a plain solve.
/// None of them changes the stop rule: the solve runs until its own exploitability, measured exactly on its own
/// game, is at most the target or `max_iterations` iterations have run after the seed.
#[derive(Default)]
pub struct GenSolve {
    /// Warm start: a solved game of the same board (a neighbouring spot: other ranges and stacks) and how its answer
    /// seeds this solve (`warm::transfer_from_neighbour`). Taken (and dropped) by the solve.
    pub seed: Option<Game>,
    pub warm: Option<crate::warm::WarmOptions>,
    /// Iterations between exploitability checks (0: [`CHECK_EVERY`]).
    pub check_every: u32,
    /// Read turn subgames as extra samples (chip solves only).
    pub subs: Option<SubOptions>,
    /// Keep the solved game in `game` (the next spot's seed).
    pub keep: bool,
    /// Out: the solved game (with `keep`), the warm start's report, the fine-game iterations the transfer ran
    /// (counted as cost; `FlopEvs::iterations` counts the solve's own), its CPU seconds, the subgame samples.
    pub game: Option<Game>,
    pub report: Option<crate::warm::WarmReport>,
    pub warm_iterations: u32,
    pub warm_seconds: f64,
    pub samples: Vec<SubSample>,
    /// Out: every exploitability check as (iterations run since the seed, exploitability in the returned units).
    pub curve: Vec<(u32, f64)>,
}

/// Which turn subgames [`GenSolve::subs`] reads: after every flop line that ends in the turn card (check-check,
/// bet-call, raise-call) reached by at least `min_reach` of both players' flop range mass, `cards` turn cards
/// drawn by `seed` (distinct, any card an isomorphic build left out included).
#[derive(Clone, Debug)]
pub struct SubOptions {
    pub cards: usize,
    pub min_reach: f64,
    pub seed: u64,
}

/// A turn subgame of a solved flop: a turn-rooted spot and its values under the flop solve's strategies.
#[derive(Clone, Debug)]
pub struct SubSample {
    /// The node (`tree::find` syntax, the turn card last) and its board.
    pub path: String,
    pub board: String,
    /// The pot at the node and the effective stack behind (chips).
    pub pot: f64,
    pub behind: f64,
    /// Per player (0 out of position), per combo with reach at the node: (theta-cards combo index, its reach (the
    /// flop range weight times the flop line's probabilities), postflop EV, check-down EV), EVs in chips of the
    /// node's pot (they add up to it over a matched pair, as a flop solve's do to its pot).
    pub hands: [Vec<(usize, f64, f64, f64)>; 2],
    /// The subgame's own exploitability under the flop solve's average strategies (chips; the mean best-response
    /// gain of the two players against the reaches at the node).
    pub exploitability: f64,
}

/// [`solve_flop_evs`] / [`solve_flop_evs_icm`] / [`solve_flop_evs_curve`] (by `icm` / `curve`, at most one) with the
/// opt-in extras of `gen`.
#[allow(clippy::too_many_arguments)]
pub fn solve_flop_evs_gen(
    board: &str,
    pot: f64,
    eff_stack: f64,
    bets: &FlopBets,
    ranges: [&[f32]; 2],
    target_pct: f64,
    max_iterations: u32,
    icm: Option<&FlopIcm>,
    curve: Option<&FlopCurve>,
    gen: &mut GenSolve,
) -> Result<FlopEvs, String> {
    let checked;
    let payoff = match (icm, curve) {
        (Some(_), Some(_)) => return Err("a flop solve takes ICM or a value curve, not both".into()),
        (Some(i), None) => Some(Payoff::Icm(i)),
        (None, Some(c)) => {
            checked = curve_checked(c, pot, eff_stack)?;
            Some(Payoff::Curve(&checked))
        }
        (None, None) => None,
    };
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, payoff, None, FlopDevice::Cpu, Some(gen))
}

/// The flop lines of `game` that end in a turn deal (paths to the chance node).
fn turn_lines(game: &Game, path: &str, out: &mut Vec<String>) -> Result<(), String> {
    let v = game.walk_path(path)?;
    match v.node {
        crate::Node::Chance(_) => out.push(path.to_string()),
        crate::Node::Action(_) => {
            for t in game.children_at(path)? {
                turn_lines(game, &format!("{path}:{t}"), out)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The turn subgames [`SubOptions`] picks, with their values and own exploitability (chip games).
fn subgame_samples(game: &Game, o: &SubOptions) -> Result<Vec<SubSample>, String> {
    let mut lines = Vec::new();
    turn_lines(game, "r:0", &mut lines)?;
    let root_mass = [0, 1].map(|p| game.t.weights[p].iter().map(|&w| w as f64).sum::<f64>().max(1e-300));
    let mut out = Vec::new();
    let mut rng = o.seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut next = move || {
        // splitmix64
        rng = rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    };
    for line in lines {
        let v = game.walk_path(&line)?;
        let mass = [0, 1].map(|p| v.reach[p].iter().map(|&w| w as f64).sum::<f64>() / root_mass[p]);
        if mass.iter().any(|&m| m < o.min_reach) {
            continue;
        }
        let mut cards = game.children_at(&line)?;
        let mut picked = Vec::new();
        while picked.len() < o.cards && !cards.is_empty() {
            let k = (next() % cards.len() as u64) as usize;
            picked.push(cards.swap_remove(k));
        }
        for card in picked {
            let path = format!("{line}:{card}");
            let (invested, node_pot, board, reach) = {
                let node = game.walk_path(&path)?;
                let crate::Node::Action(a) = node.node else { continue };
                (a.invested, a.pot + a.invested[0] + a.invested[1], crate::cards::board_str(&node.board), node.reach.clone())
            };
            let behind = game.cfg.eff_stack - invested[0].max(invested[1]);
            if behind.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                continue;
            }
            // Check-down of the node: its ranges on its board, no bets.
            let combo_reach = |p: usize| -> Vec<f32> {
                let mut r = vec![0.0f32; 1326];
                for (h, &(x, y)) in game.t.hands[p].iter().enumerate() {
                    r[crate::cards::combo_index(x, y)] = reach[p][h];
                }
                r
            };
            let rr = [crate::range::Range(combo_reach(0)), crate::range::Range(combo_reach(1))];
            let cfg = TreeConfig { board: crate::cards::parse_board(&board)?, pot: node_pot, eff_stack: behind, cap: 0, chip_unit: 0.01, ..Default::default() };
            let mut check = Game::with_options(cfg, [&rr[0], &rr[1]], SMALL)?;
            check.set_fast_isomorphism(true);
            let mut hands: [Vec<(usize, f64, f64, f64)>; 2] = [Vec::new(), Vec::new()];
            let mut gain = 0.0;
            for p in 0..2 {
                let (ev, w) = game.node_hand_values(&path, p, false)?;
                let (br, _) = game.node_hand_values(&path, p, true)?;
                let down = check.hand_evs_fast(p);
                let down_of: std::collections::HashMap<usize, f64> =
                    check.t.hands[p].iter().zip(&down).map(|(&(x, y), &d)| (crate::cards::combo_index(x, y), d)).collect();
                let (mut num, mut den) = (0.0, 0.0);
                for (h, &(x, y)) in game.t.hands[p].iter().enumerate() {
                    if w[h].partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) || !ev[h].is_finite() || !br[h].is_finite() {
                        continue;
                    }
                    num += w[h] * (br[h] - ev[h]);
                    den += w[h];
                    let c = crate::cards::combo_index(x, y);
                    // Root-relative EV (what the player ends with minus what he put in from the flop on) to chips of
                    // the node's pot: add back what he has put in.
                    hands[p].push((c, reach[p][h] as f64, ev[h] + invested[p], down_of.get(&c).copied().unwrap_or(f64::NAN)));
                }
                gain += if den > 0.0 { num / den } else { 0.0 };
            }
            out.push(SubSample { path, board, pot: node_pot, behind, hands, exploitability: gain / 2.0 });
        }
    }
    Ok(out)
}

/// The CPU clock of a [`FlopTrace`] (None: not tracing).
struct Clock(Option<f64>);

impl Clock {
    /// Adds the CPU time since the last mark to the phase `f` picks.
    fn mark(&mut self, trace: &mut Option<&mut FlopTrace>, f: fn(&mut FlopTrace) -> &mut f64) {
        if let (Some(t), Some(c)) = (trace.as_deref_mut(), self.0.as_mut()) {
            let now = theta_runtime::os::process_cpu_seconds();
            *f(t) += now - *c;
            *c = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bets() -> FlopBets {
        FlopBets { flop: vec![50.0], turn: vec![], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1 }
    }

    /// Under ICM with very different swings (a short stack covered by a big one), the solve stops only when each
    /// player's best-response gain, in chips of its own pot-sized swing (its labels' units), is within the target: until
    /// 2026-12-22 the rule held the mean (in $ of the mean swing), and the smaller-swing player's labels could be off by
    /// more than the target.
    #[test]
    fn icm_stops_on_each_players_own_swing() {
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 5 == 0 { 1.0 } else { 0.0 }).collect();
        let icm = FlopIcm { behind: [60.0, 6.0], others: vec![30.0, 4.0], payouts: vec![0.5, 0.3, 0.2] };
        let s = icm.swing(4.0).unwrap();
        assert!(s[0] > 1.5 * s[1] || s[1] > 1.5 * s[0], "unequal swings {s:?}");
        for board in ["AcQh5s", "Kh7d2c", "9s8s4d"] {
            let mut trace = FlopTrace::default();
            let r = solve_flop_evs_icm_traced(board, 4.0, 6.0, &bets(), [&ranges, &ranges], 2.0, 2000, &icm, &mut trace).unwrap();
            let worst = trace.gaps[0].max(trace.gaps[1]);
            assert!(r.iterations < 2000, "{board}: converges");
            assert!(worst <= 0.02 * 4.0 + 1e-12, "{board}: gains {:?} in own-swing chips, target 0.08 ({} iterations)", trace.gaps, r.iterations);
            assert!((r.exploitability - worst).abs() < 1e-9 * 4.0, "{board}: reported {} vs {worst}", r.exploitability);
        }
    }

    #[test]
    #[ignore]
    fn measure_icm_stop_rule() {
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 5 == 0 { 1.0 } else { 0.0 }).collect();
        for (behind, others) in [([6.0, 60.0], vec![30.0, 4.0]), ([60.0, 6.0], vec![30.0, 4.0]), ([10.0, 25.0], vec![5.0, 40.0]), ([4.0, 30.0], vec![3.0, 3.0])] {
            let icm = FlopIcm { behind, others, payouts: vec![0.5, 0.3, 0.2] };
            let s = icm.swing(4.0).unwrap();
            for board in ["Kh7d2c", "9s8s4d", "AcQh5s", "7c6c5d"] {
                for target in [0.5, 1.0, 2.0] {
                    let mut trace = FlopTrace::default();
                    let r = solve_flop_evs_icm_traced(board, 4.0, behind[0].min(behind[1]), &bets(), [&ranges, &ranges], target, 2000, &icm, &mut trace).unwrap();
                    println!("MEASURE swings {s:?} {board} target {target}% of pot: reported {:.4}% own-swing gains {:.4}% {:.4}% iterations {}", 100.0 * r.exploitability / 4.0, 100.0 * trace.gaps[0] / 4.0, 100.0 * trace.gaps[1] / 4.0, r.iterations);
                }
            }
        }
    }

    /// A field of 180 with 27 paid: the engine's payoff table and the labels' units pay DE-ICM's values (a busted player
    /// gets the place below everyone left), and a solve converges on each player's own swing.
    #[test]
    fn icm_of_a_big_field_solves_with_tournament_icm() {
        let others: Vec<f64> = (0..178).map(|k| 5.0 + (k * 37 % 60) as f64).collect();
        for (left, what) in [(178, "far from the money"), (26, "the bubble")] {
            let others = others[..left].to_vec();
            let payouts: Vec<f64> = (0..27).map(|k| 1.0 / (k + 3) as f64).collect();
            let icm = FlopIcm { behind: [20.0, 32.0], others: others.clone(), payouts: payouts.clone() };
            let (pot, eff) = (6.0, 20.0);
            let mut game = Game::new(
                TreeConfig { sizes: sizes(&bets()), board: crate::cards::parse_board("Kh7d2c").unwrap(), pot, eff_stack: eff, cap: 1, ..Default::default() },
                [&Range::parse("AA,72o").unwrap(), &Range::parse("KK,QJs").unwrap()],
            )
            .unwrap();
            game.set_icm(icm.behind, &others, &payouts).unwrap();
            let table = game.payoff.clone().unwrap();
            let de = |t: &[f64]| theta_payout::mtt_de::equities(&payouts, t, &others).unwrap();
            let (mut busts, mut plain) = (0, 0);
            for t in game.terminals(icm.behind) {
                let crate::payoff::TerminalKind::Showdown = t.kind else { continue };
                // OOP loses: IP has its chips and the pot.
                let [oop, ip] = t.stacks[1];
                let v = [table.showdown(0, t.pot, t.invested)[1], table.showdown(1, t.pot, t.invested)[0]];
                let want = if oop < 1e-9 {
                    busts += 1;
                    [payouts.get(left + 1).copied().unwrap_or(0.0), de(&[ip])[0]]
                } else {
                    plain += 1;
                    let e = de(&[oop, ip]);
                    [e[0], e[1]]
                };
                assert!((0..2).all(|p| (v[p] - want[p]).abs() < 1e-12), "{what}: {v:?} vs {want:?}");
            }
            assert!(busts > 0 && plain > 0);
            let ranges: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else { 0.0 }).collect();
            let r = solve_flop_evs_icm("Kh7d2c", pot, eff, &bets(), [&ranges, &ranges], 1.0, 2000, &icm).unwrap();
            assert!(r.iterations < 2000 && r.exploitability <= 0.01 * pot + 1e-12, "{what}: {} after {}", r.exploitability, r.iterations);
        }
        let bad = FlopIcm { behind: [20.0, 32.0], others: vec![f64::NAN; 40], payouts: vec![1.0] };
        assert!(solve_flop_evs_icm("Kh7d2c", 6.0, 20.0, &bets(), [&vec![1.0; 1326], &vec![1.0; 1326]], 1.0, 10, &bad).is_err());
    }

    /// A pot worth a tiny share of a player's equity (a big stack in a satellite) still gets right labels: the solver sees
    /// each terminal's value less the player's value of losing the pot. Until 2026-12-24 it saw the whole equity, whose f32
    /// and 16-bit rounding was larger than the pot: 200 / 300 behind ran to the cap at 27 % of the pot, 600 / 700 stopped
    /// at iteration 40 with a reported exploitability of 0 and labels off by up to 257 pots. The reference is the same
    /// tournament with every prize one seat lower (0 for a seat, -1 for none), which changes no decision and leaves
    /// nothing to cancel.
    #[test]
    fn labels_of_a_pot_worth_a_tiny_share_of_the_equity() {
        let ranges = Range::parse("AA,KK,JJ,88,55,AK,AQ,KQ,QJ,JT,87s,65s").unwrap().0;
        let pot = 6.0;
        // What the pot is worth to the player out of position and in position, in seats: 3.8e-11 and 3.3e-12 (near the limit,
        // `MIN_POT_WORTH`), 2.7e-6 and 1.1e-6.
        for (n, seats, behind) in [(150usize, 100usize, [800.0, 900.0]), (9, 7, [600.0, 700.0])] {
            let others: Vec<f64> = (0..n - 2).map(|k| 10.0 + (k * 53 % 60) as f64).collect();
            let solve = |payouts: Vec<f64>| {
                solve_flop_evs_icm("9c9d9h", pot, 20.0, &bets(), [&ranges, &ranges], 1.0, 400, &FlopIcm { behind, others: others.clone(), payouts }).unwrap()
            };
            let got = solve(vec![1.0; seats]);
            let want = solve((0..n).map(|k| if k < seats { 0.0 } else { -1.0 }).collect());
            let what = format!("{seats} seats, {n} left, {behind:?} behind");
            for r in [&got, &want] {
                assert!(r.iterations < 400 && r.exploitability <= 0.01 * pot, "{what}: {} after {}", r.exploitability, r.iterations);
            }
            for p in 0..2 {
                for (x, y) in got.hands[p].iter().zip(&want.hands[p]) {
                    assert!((x.1 - y.1).abs() < 0.01 * pot && (x.2 - y.2).abs() < 1e-3 * pot, "{what}: player {p} {x:?} vs {y:?}");
                }
            }
        }
    }

    /// A pot worth nothing to a player (everyone left is paid the same) or less than the values can resolve is refused with
    /// the reason, whatever the field and for ICM and a curve alike; until 2026-12-24 ICM answered with exploitability 0.
    #[test]
    fn a_pot_worth_nothing_makes_no_label() {
        let ranges = vec![1.0f32; 1326];
        for n in [3usize, 9, 42] {
            let icm = FlopIcm { behind: [20.0, 30.0], others: vec![9.0; n - 2], payouts: vec![1.0; n] };
            let e = solve_flop_evs_icm("Kh7d2c", 6.0, 20.0, &bets(), [&ranges, &ranges], 1.0, 20, &icm).unwrap_err();
            assert!(e.contains("pays the same"), "{n}: {e}");
        }
        // As good as safe: 3 players for 2 seats, stacks a billion times the third's.
        let icm = FlopIcm { behind: [2e9, 3e9], others: vec![5.0], payouts: vec![1.0; 2] };
        let e = solve_flop_evs_icm("Kh7d2c", 6.0, 20.0, &bets(), [&ranges, &ranges], 1.0, 20, &icm).unwrap_err();
        assert!(e.contains("practically nothing"), "{e}");
        let bad = FlopIcm { behind: [20.0, 30.0], others: vec![f64::NAN; 40], payouts: vec![1.0] };
        assert!(bad.swing(6.0).is_err() && FlopIcm { payouts: vec![], ..icm }.swing(6.0).is_err());
        // A curve: flat, falling, and moving in the last digits of its values only.
        for (gain, why) in [(0.0, "practically nothing"), (-0.01, "does not gain"), (1e-15, "practically nothing")] {
            let curve = FlopCurve { behind: [20.0, 30.0], stacks: vec![0.0, 20.0, 26.0, 46.0], values: [0, 1].map(|p| [0.0f64, 1.0, 2.0, 3.0].map(|k| 1.0 + gain * if p == 0 { k } else { 3.0 - k }).to_vec()) };
            let e = solve_flop_evs_curve("Kh7d2c", 6.0, 20.0, &bets(), [&ranges, &ranges], 1.0, 20, &curve).unwrap_err();
            assert!(e.contains(why), "{gain}: {e}");
        }
    }

    /// A curve read off the ICM formula at many points pays what `set_icm` pays: the two solves
    /// agree hand by hand (the curve's only error is its linear interpolation).
    #[test]
    fn icm_curve_matches_icm_payoffs() {
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else { 0.0 }).collect();
        let icm = FlopIcm { behind: [20.0, 30.0], others: vec![25.0, 12.0], payouts: vec![0.5, 0.3, 0.2] };
        let (pot, eff) = (6.0, 20.0);
        let (lo, hi) = (icm.behind[0] - eff, icm.behind[0] + pot + eff);
        let n = 4001;
        let stacks: Vec<f64> = (0..n).map(|k| lo + (hi - lo) * k as f64 / (n - 1) as f64).collect();
        let values = [0, 1].map(|p| {
            stacks
                .iter()
                .map(|&s| {
                    let mut st = vec![s, icm.behind[0] + icm.behind[1] + pot - s];
                    st.extend_from_slice(&icm.others);
                    crate::payoff::icm_equity(&st, &icm.payouts)[p]
                })
                .collect()
        });
        let curve = FlopCurve { behind: icm.behind, stacks, values };
        assert!((curve.swing(pot)[0] - icm.swing(pot).unwrap()[0]).abs() < 1e-9);
        let a = solve_flop_evs_icm("Kh7d2c", pot, eff, &bets(), [&ranges, &ranges], 0.0, 40, &icm).unwrap();
        let b = solve_flop_evs_curve("Kh7d2c", pot, eff, &bets(), [&ranges, &ranges], 0.0, 40, &curve).unwrap();
        for p in 0..2 {
            assert_eq!(a.hands[p].len(), b.hands[p].len());
            for (x, y) in a.hands[p].iter().zip(&b.hands[p]) {
                assert_eq!(x.0, y.0);
                assert!((x.1 - y.1).abs() < 2e-3 * pot && (x.2 - y.2).abs() < 2e-3 * pot, "{x:?} vs {y:?}");
            }
        }
    }

    /// Tournament stacks come off a chip grid (0.0001 of the data's units), so half of them sit a rounding below the
    /// exact effective stack; the solver then refused the spot (29 of 48 dropped, 2026-12-20). They are lifted to it;
    /// a stack that is really shorter stays as it is, for the solver to refuse.
    #[test]
    fn a_stack_rounded_below_the_effective_stack_is_lifted_to_it() {
        let curve = |behind: [f64; 2]| {
            let stacks: Vec<f64> = (0..=50).map(|k| k as f64 * 2.0).collect();
            let values = [stacks.iter().map(|s| s / 100.0).collect(), stacks.iter().map(|s| 1.0 - s / 100.0).collect()];
            FlopCurve { behind, stacks, values }
        };
        // The first two spots the pod dropped: spot 3,000,000's shorter player and spot 3,000,004's.
        for (behind, eff) in [([40.7453, 21.9524], 21.952403085983313), ([14.1503, 16.2665], 14.150353858226356)] {
            let c = super::curve_checked(&curve(behind), 10.0, eff).unwrap();
            assert!(c.behind.iter().all(|&b| b >= eff), "{:?} under {eff}", c.behind);
            assert_eq!(c.behind.iter().cloned().fold(f64::INFINITY, f64::min), eff);
        }
        let short = super::curve_checked(&curve([20.0, 21.9]), 10.0, 21.95).unwrap();
        assert_eq!(short.behind, [20.0, 21.9]);
    }

    /// The GPU flop solve (leaf-net data, `FlopDevice::Gpu`: f32 on Metal or CubeCL) gives the CPU's answer (16-bit) to the
    /// solve's own accuracy: chips, ICM and a curve, a paired (suit-isomorphic) and a two-tone flop; every hand's
    /// postflop EV within 2 % of the pot (the stopping target), the check-down EVs equal (both on the CPU), the
    /// exploitability at the target.
    #[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn gpu_flop_solve_matches_the_cpu() {
        if flop_gpu_ready().is_err() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 5 == 0 { 1.0 } else if i % 5 == 1 { 0.5 } else { 0.0 }).collect();
        let icm = FlopIcm { behind: [20.0, 30.0], others: vec![25.0, 12.0], payouts: vec![0.5, 0.3, 0.2] };
        let (pot, eff) = (6.0, 20.0);
        let bets = FlopBets { flop: vec![33.0], turn: vec![75.0], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1 };
        for board in ["7c7dAh", "Kh9h5d"] {
            for payoff in [FlopPayoff::Chips, FlopPayoff::Icm(&icm)] {
                let solve = |d| solve_flop_evs_on(d, board, pot, eff, &bets, [&ranges, &ranges], 2.0, 60, payoff).unwrap();
                let solve = |d| {
                    let s = solve(d);
                    assert_eq!((s.device, &s.gpu_refused), (d, &None));
                    s.evs
                };
                let (c, g) = (solve(FlopDevice::Cpu), solve(FlopDevice::Gpu));
                assert!(g.exploitability <= 0.02 * pot || g.iterations >= 60, "{board} {payoff:?}: {} at {}", g.exploitability, g.iterations);
                for p in 0..2 {
                    assert_eq!(c.hands[p].len(), g.hands[p].len());
                    for (x, y) in c.hands[p].iter().zip(&g.hands[p]) {
                        assert_eq!(x.0, y.0);
                        assert!((x.2 - y.2).abs() < 1e-6 * pot, "{board} {payoff:?} check-down {x:?} vs {y:?}");
                        assert!((x.1 - y.1).abs() < 0.02 * pot, "{board} {payoff:?} hand {x:?} vs {y:?}");
                    }
                }
            }
        }
    }

    /// A spot the GPU refuses (the f32 sums' guard: all but a trace of the opponent's range is blocked) is solved on the CPU
    /// with the CPU's own bits, naming the reason; a build without the GPU does the same; bad input is still an error.
    #[test]
    #[cfg_attr(miri, ignore = "a flop solve")]
    fn a_refused_gpu_spot_is_solved_on_the_cpu() {
        let kings = Range::parse("KK").unwrap();
        // On KKx OOP's one hand KsKc blocks every king IP can hold; only a trace of queens can call.
        let mut ip = Range::parse("KK,AK").unwrap();
        let qq = Range::parse("QQ").unwrap();
        ip.0.iter_mut().zip(&qq.0).for_each(|(w, &q)| *w += q * 1e-6);
        let bets = FlopBets { flop: vec![33.0], turn: vec![75.0], river: vec![], raise: vec![], donk: vec![], allin: true, cap: 1 };
        let solve = |device, board: &str| solve_flop_evs_on(device, board, 10.0, 20.0, &bets, [&kings.0, &ip.0], 2.0, 20, FlopPayoff::Chips);
        let bits = |e: &FlopEvs| e.hands.iter().flatten().map(|h| (h.0, h.1.to_bits(), h.2.to_bits())).collect::<Vec<_>>();
        let (cpu, gpu) = (solve(FlopDevice::Cpu, "KhKd2c").unwrap(), solve(FlopDevice::Gpu, "KhKd2c").unwrap());
        assert_eq!((cpu.device, &cpu.gpu_refused), (FlopDevice::Cpu, &None));
        assert_eq!(gpu.device, FlopDevice::Cpu);
        let why = gpu.gpu_refused.as_deref().expect("a refusal");
        assert!(if flop_gpu_ready().is_ok() { why.contains("compatible") } else { !why.is_empty() }, "{why}");
        assert!(bits(&cpu.evs) == bits(&gpu.evs) && !bits(&cpu.evs).is_empty());
        assert!(solve(FlopDevice::Gpu, "KhKh2c").is_err());
    }

    /// A leaf-net record's solve (`solve_flop_full`) is the label solve (`solve_flop_evs_on`) with more kept: the same EVs,
    /// check-downs, iterations and exploitability, to the bit, for chips and for tournaments with either player covering, a
    /// field of 180, and a big stack almost sure of a satellite seat (the pot worth under a millionth of what it holds). The
    /// rest is in the units of `ev`: best responses not below it, their weighted gain the player's exploitability, the root's
    /// action EVs averaging to it.
    #[test]
    #[cfg_attr(miri, ignore = "flop solves")]
    fn a_record_solve_is_the_label_solve() {
        let ranges = Range::parse("AA,JJ,88,AK,KQ,JT,87s").unwrap().0;
        let (pot, eff) = (6.0, 20.0);
        let field = |n: usize| -> Vec<f64> { (0..n - 2).map(|k| 10.0 + (k * 53 % 60) as f64).collect() };
        let ladder: Vec<f64> = (0..27).map(|k| 1.0 / (k + 3) as f64).collect();
        let t = |behind: [f64; 2], n: usize, payouts: &[f64]| Some(FlopIcm { behind, others: field(n), payouts: payouts.to_vec() });
        let cases = [
            ("chips", None),
            ("4 left, in position covers", t([20.0, 45.0], 4, &[0.5, 0.3, 0.2])),
            ("4 left, out of position covers", t([45.0, 20.0], 4, &[0.5, 0.3, 0.2])),
            ("180 left, 27 paid", t([20.0, 32.0], 180, &ladder)),
            ("satellite, out of position safe", t([400.0, 20.0], 150, &[1.0; 100])),
            ("satellite, in position safe", t([20.0, 400.0], 150, &[1.0; 100])),
        ];
        for (what, icm) in &cases {
            let payoff = icm.as_ref().map_or(FlopPayoff::Chips, FlopPayoff::Icm);
            let a = solve_flop_evs_on(FlopDevice::Cpu, "9c9d9h", pot, eff, &bets(), [&ranges, &ranges], 1.0, 40, payoff).unwrap().evs;
            let f = solve_flop_full(FlopDevice::Cpu, "9c9d9h", pot, eff, &bets(), [&ranges, &ranges], 1.0, 40, payoff).unwrap();
            assert_eq!((a.iterations, a.exploitability.to_bits()), (f.iterations, f.exploitability.to_bits()), "{what}: {} vs {}", a.exploitability, f.exploitability);
            assert!(f.tree_bytes > 0, "{what}");
            for p in 0..2 {
                assert_eq!(a.hands[p].len(), f.combos[p].len());
                for (k, h) in a.hands[p].iter().enumerate() {
                    assert_eq!((h.0, h.1.to_bits(), h.2.to_bits()), (f.combos[p][k], f.ev[p][k].to_bits(), f.checkdown[p][k].to_bits()), "{what}: player {p}: {h:?} vs {} {}", f.ev[p][k], f.checkdown[p][k]);
                    assert!(f.br[p][k] > f.ev[p][k] - 1e-3 * pot, "{what}: player {p}: best response {} below {}", f.br[p][k], f.ev[p][k]);
                }
                assert!((f.ev_total[p] - f.checkdown_total[p]).abs() < pot + eff, "{what}: totals {:?} {:?}", f.ev_total, f.checkdown_total);
            }
            let worst = f.exploitability_per_player[0].max(f.exploitability_per_player[1]);
            if icm.is_some() {
                assert!((worst - f.exploitability).abs() < 1e-6 * pot, "{what}: {worst} vs {}", f.exploitability);
            }
            let n = f.combos[0].len();
            for h in 0..n {
                let sum: f64 = (0..f.root.actions.len()).map(|k| f.root.strategy[k * n + h] as f64 * f.root.action_ev[k * n + h]).sum();
                assert!((sum - f.ev[0][h]).abs() < 1e-3 * pot, "{what}: the root's action EVs give {sum}, the EV is {}", f.ev[0][h]);
            }
        }
        // A pot worth nothing makes no record either.
        let flat = FlopIcm { behind: [20.0, 30.0], others: vec![9.0; 40], payouts: vec![1.0; 42] };
        let e = solve_flop_full(FlopDevice::Cpu, "9c9d9h", pot, eff, &bets(), [&ranges, &ranges], 1.0, 20, FlopPayoff::Icm(&flat)).unwrap_err();
        assert!(e.contains("pays the same"), "{e}");
    }

    /// Leaf-net records (`solve_flop_full`): the root action EVs are in the units of `ev`, so for every out of
    /// position hand the strategy-weighted action EVs give its EV, under chips and under ICM (they were chip EVs:
    /// under ICM the sum missed `ev` by the ICM tax).
    #[test]
    #[cfg_attr(miri, ignore = "a flop solve")]
    fn root_action_evs_are_in_the_units_of_ev() {
        let ranges: Vec<f32> = (0..1326).map(|i| if i % 7 == 0 { 1.0 } else if i % 7 == 1 { 0.5 } else { 0.0 }).collect();
        let icm = FlopIcm { behind: [20.0, 30.0], others: vec![25.0, 12.0], payouts: vec![0.5, 0.3, 0.2] };
        let (pot, eff) = (6.0, 20.0);
        for payoff in [FlopPayoff::Chips, FlopPayoff::Icm(&icm)] {
            let f = solve_flop_full(FlopDevice::Cpu, "Kh7d2c", pot, eff, &bets(), [&ranges, &ranges], 0.0, 40, payoff).unwrap();
            let n = f.combos[0].len();
            let a = f.root.actions.len();
            assert!(a >= 2 && f.root.strategy.len() == a * n && f.root.action_ev.len() == a * n);
            let mut worst = 0.0f64;
            for h in 0..n {
                let sum: f64 = (0..a).map(|k| f.root.strategy[k * n + h] as f64 * f.root.action_ev[k * n + h]).sum();
                worst = worst.max((sum - f.ev[0][h]).abs());
            }
            assert!(worst < 1e-3 * pot, "{payoff:?}: strategy x action EVs miss ev by {worst}");
        }
    }

    fn class_like(seed: u32, width: u32) -> Vec<f32> {
        // Every combo kept (realization's floor), weights by a hash: the same hands, other weights per seed.
        (0..1326u32).map(|i| if (i.wrapping_mul(2654435761) ^ seed) % 100 < width { 1.0 } else { 0.002 }).collect()
    }

    /// The generator's solve with no extras is the plain solve, bit for bit (the cold reference is unchanged).
    #[test]
    fn gen_without_extras_is_the_plain_solve() {
        let r = [class_like(1, 40), class_like(2, 60)];
        let a = solve_flop_evs("Kh7d2c", 6.0, 20.0, &bets(), [&r[0], &r[1]], 1.0, 40).unwrap();
        let mut g = GenSolve::default();
        let b = solve_flop_evs_gen("Kh7d2c", 6.0, 20.0, &bets(), [&r[0], &r[1]], 1.0, 40, None, None, &mut g).unwrap();
        assert_eq!(a.iterations, b.iterations);
        assert_eq!(a.exploitability.to_bits(), b.exploitability.to_bits());
        assert_eq!(a.hands, b.hands);
        assert!(g.game.is_none() && g.samples.is_empty() && g.report.is_none());
    }

    /// A warm start from a neighbouring spot (same board, other weights and stack) keeps the stop rule: the answer
    /// is within the target measured on its own game, the iterations count from the seed, and with a target of 0 it
    /// runs exactly `max_iterations` more. The warm answer at a tight target agrees with the cold one.
    #[test]
    fn neighbour_warm_start_keeps_the_stop_rule() {
        let (board, pot) = ("Kh7d2c", 6.0);
        let seed_ranges = [class_like(3, 45), class_like(4, 55)];
        let mut g = GenSolve { keep: true, ..Default::default() };
        solve_flop_evs_gen(board, pot, 14.0, &bets(), [&seed_ranges[0], &seed_ranges[1]], 0.5, 200, None, None, &mut g).unwrap();
        let seed = g.game.take().expect("kept");
        let r = [class_like(5, 40), class_like(6, 60)];
        let warm = crate::warm::WarmOptions { method: crate::warm::Method::Strategy, equivalent: 2, ..Default::default() };
        let mut w = GenSolve { seed: Some(seed), warm: Some(warm), keep: true, ..Default::default() };
        let x = solve_flop_evs_gen(board, pot, 20.0, &bets(), [&r[0], &r[1]], 1.0, 200, None, None, &mut w).unwrap();
        assert!(w.report.is_some_and(|rep| rep.mapped > 0), "{:?}", w.report);
        assert_eq!(w.warm_iterations, 1);
        assert!(x.exploitability <= 0.01 * pot + 1e-12, "{}", x.exploitability);
        assert_eq!(w.game.as_ref().unwrap().iteration, 2 + x.iterations);
        // Target 0: exactly max_iterations after the seed's clock.
        let seed = w.game.take().unwrap();
        let mut z = GenSolve { seed: Some(seed), warm: Some(warm), ..Default::default() };
        let y = solve_flop_evs_gen(board, pot, 20.0, &bets(), [&r[0], &r[1]], 0.0, 40, None, None, &mut z).unwrap();
        assert_eq!(y.iterations, 40);
        // Tight solves, cold and warm, give the same values (no pull toward the seed).
        let cold = solve_flop_evs(board, pot, 20.0, &bets(), [&r[0], &r[1]], 0.1, 600).unwrap();
        for p in 0..2 {
            let (mut num, mut den) = (0.0, 0.0);
            for (a, b) in cold.hands[p].iter().zip(&x.hands[p]) {
                assert_eq!(a.0, b.0);
                num += (a.1 - b.1).abs();
                den += 1.0;
            }
            assert!(num / den < 0.02 * pot, "player {p}: mean |cold - warm| {} at 1 % vs 0.1 %", num / den);
        }
        // Strategy as regrets: the same stop rule, the clock at the weight times the seed's.
        let mut g = GenSolve { keep: true, ..Default::default() };
        solve_flop_evs_gen(board, pot, 14.0, &bets(), [&seed_ranges[0], &seed_ranges[1]], 0.5, 200, None, None, &mut g).unwrap();
        let seed_its = g.game.as_ref().unwrap().iteration;
        let sar = crate::warm::WarmOptions { method: crate::warm::Method::StrategyAsRegrets, weight: 0.5, ..Default::default() };
        let mut a = GenSolve { seed: g.game.take(), warm: Some(sar), keep: true, ..Default::default() };
        let q = solve_flop_evs_gen(board, pot, 20.0, &bets(), [&r[0], &r[1]], 1.0, 200, None, None, &mut a).unwrap();
        assert_eq!(a.warm_iterations, 0);
        assert!(q.exploitability <= 0.01 * pot + 1e-12, "{}", q.exploitability);
        assert_eq!(a.game.as_ref().unwrap().iteration, ((0.5 * seed_its as f64).round() as u32).max(1) + q.iterations);
        // Another board is no seed.
        let mut g = GenSolve { keep: true, ..Default::default() };
        solve_flop_evs_gen("Qs8h3d", pot, 14.0, &bets(), [&seed_ranges[0], &seed_ranges[1]], 2.0, 20, None, None, &mut g).unwrap();
        let mut bad = GenSolve { seed: g.game.take(), warm: Some(warm), ..Default::default() };
        assert!(solve_flop_evs_gen(board, pot, 20.0, &bets(), [&r[0], &r[1]], 1.0, 20, None, None, &mut bad).is_err());
    }

    /// Turn subgames: each sample's values are finite and within what the node allows, its check-down EVs add up to
    /// the node's pot over the matched pairs, its own exploitability is not negative, and every combo with reach
    /// is there.
    #[test]
    fn subgame_samples_are_consistent() {
        let (board, pot, eff) = ("Kh7d2c", 6.0, 20.0);
        let r = [class_like(7, 45), class_like(8, 55)];
        let mut g = GenSolve { subs: Some(SubOptions { cards: 2, min_reach: 0.05, seed: 11 }), ..Default::default() };
        solve_flop_evs_gen(board, pot, eff, &bets(), [&r[0], &r[1]], 0.5, 200, None, None, &mut g).unwrap();
        assert!(!g.samples.is_empty());
        for s in &g.samples {
            assert!(s.path.starts_with("r:0:") && s.board.len() == 8, "{} {}", s.path, s.board);
            assert!(s.pot > pot - 1e-9 && s.behind > 0.0 && s.behind <= eff);
            assert!(s.exploitability > -1e-6 * s.pot && s.exploitability.is_finite(), "{}", s.exploitability);
            for p in 0..2 {
                assert!(!s.hands[p].is_empty());
                for &(_, reach, post, down) in &s.hands[p] {
                    assert!(reach >= 0.0 && post.is_finite() && down.is_finite());
                    assert!(down >= -1e-6 && down <= s.pot + 1e-6, "check-down {down} of a pot of {}", s.pot);
                    assert!(post >= -s.behind - 1e-6 && post <= s.pot + s.behind + 1e-6, "postflop {post}");
                }
            }
        }
        // ICM games give no subgame samples.
        let icm = FlopIcm { behind: [20.0, 30.0], others: vec![25.0], payouts: vec![0.6, 0.4] };
        let mut g = GenSolve { subs: Some(SubOptions { cards: 1, min_reach: 0.05, seed: 1 }), ..Default::default() };
        assert!(solve_flop_evs_gen(board, pot, eff, &bets(), [&r[0], &r[1]], 2.0, 20, Some(&icm), None, &mut g).is_err());
    }

    #[test]
    fn curve_interpolates_and_rejects_bad_shapes() {
        let c = FlopCurve { behind: [10.0, 10.0], stacks: vec![0.0, 10.0, 20.0], values: [vec![0.0, 1.0, 3.0], vec![3.0, 1.0, 0.0]] };
        assert!(c.validate().is_ok());
        assert!((c.value_at(0, 15.0) - 2.0).abs() < 1e-12);
        assert_eq!(c.value_at(1, -5.0), 3.0);
        assert_eq!(c.value_at(1, 25.0), 0.0);
        let bad = FlopCurve { stacks: vec![0.0, 0.0, 1.0], ..c.clone() };
        assert!(bad.validate().is_err());
    }

    /// An exploitability check that reads NaN refuses the flop solve with the reason (no label), on the CPU; a GPU
    /// solve whose check reads NaN falls back to the CPU's label, with the reason.
    #[test]
    fn a_flop_solve_whose_gain_is_not_a_number_makes_no_label() {
        let r = [Range::parse("AA-99,AK,AQ,KQ").unwrap(), Range::parse("JJ-66,AJ,KJ,QJ,JT").unwrap()];
        let solve = |device| solve_flop_evs_on(device, "Ks 7d 2c", 10.0, 20.0, &bets(), [&r[0].0, &r[1].0], 0.0, 60, FlopPayoff::Chips);
        POISON_CHECK.with(|n| n.set(true));
        let why = solve(FlopDevice::Cpu).expect_err("refused");
        assert!(why.contains("not a number"), "{why}");
        let cpu = solve(FlopDevice::Cpu).unwrap();
        assert!(cpu.evs.exploitability.is_finite());
        if flop_gpu_ready().is_ok() {
            POISON_CHECK.with(|n| n.set(true));
            let g = solve(FlopDevice::Gpu).unwrap();
            assert_eq!(g.device, FlopDevice::Cpu);
            assert!(g.gpu_refused.as_deref().is_some_and(|w| w.contains("GPU") && w.contains("not a number")), "{:?}", g.gpu_refused);
            let bits = |s: &FlopSolved| -> Vec<(usize, u64, u64)> { s.evs.hands.iter().flatten().map(|&(c, a, b)| (c, a.to_bits(), b.to_bits())).collect() };
            assert_eq!(bits(&g), bits(&cpu));
        }
    }

    /// Data labels: the GPU failing at any step of a flop solve gives the CPU's label to the bit, with the reason; a
    /// half-solved flop never becomes a label.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn a_gpu_failure_never_makes_a_label() {
        use crate::gpu_fault::{inject, Fault};
        if flop_gpu_ready().is_err() {
            return;
        }
        let r = [Range::parse("AA-99,AK,AQ,KQ").unwrap(), Range::parse("JJ-66,AJ,KJ,QJ,JT").unwrap()];
        let solve = |device| solve_flop_evs_on(device, "Ks 7d 2c", 10.0, 20.0, &bets(), [&r[0].0, &r[1].0], 0.0, 60, FlopPayoff::Chips).unwrap();
        let bits = |s: &FlopSolved| -> Vec<(usize, u64, u64)> { s.evs.hands.iter().flatten().map(|&(c, a, b)| (c, a.to_bits(), b.to_bits())).collect() };
        inject(None);
        let good = solve(FlopDevice::Gpu);
        assert!(good.device == FlopDevice::Gpu && good.gpu_refused.is_none(), "{:?}", good.gpu_refused);
        let cpu = solve(FlopDevice::Cpu);
        // 60 iterations: three steps of 20.
        for (skip, fault) in [(0, Fault::Error), (1, Fault::LateError), (1, Fault::Silent), (2, Fault::Silent), (2, Fault::Error), (2, Fault::CopyBack)] {
            inject(Some((skip, fault)));
            let s = solve(FlopDevice::Gpu);
            assert_eq!(inject(None), None, "{fault:?} after {skip} was never reached");
            assert_eq!(s.device, FlopDevice::Cpu, "{fault:?} after {skip}");
            assert!(s.gpu_refused.is_some(), "{fault:?} after {skip}");
            assert_eq!((bits(&s), s.evs.iterations), (bits(&cpu), cpu.evs.iterations), "{fault:?} after {skip}");
        }
    }
}
