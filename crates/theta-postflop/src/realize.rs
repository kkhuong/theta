//! One flop of equity realization (theta-preflop's `realize`, which values the flop of its Monte
//! Carlo preflop solver with exact postflop solves): a heads-up flop solved with a small bet tree,
//! and every hand's postflop EV next to its check-down EV (the same game without bets). Plain
//! arguments, so that theta-preflop does not depend on this crate; theta-api passes this to
//! theta-preflop as its flop solver (refactor phase 2; it was theta-realize's `solve_flops`).

use crate::range::Range;
use crate::solver::BuildOptions;
use crate::{Game, StreetSizes, TreeConfig};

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

fn sizes(bets: &FlopBets) -> [[StreetSizes; 3]; 2] {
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, None, None, FlopDevice::Cpu)
}

/// Tournament payouts for [`solve_flop_evs_icm`]: the two players' stacks behind at the flop
/// (out of position first; at least the effective stack), everyone else's stack and the payouts,
/// all in big blinds / prize units.
#[derive(Clone, Debug, PartialEq)]
pub struct FlopIcm {
    pub behind: [f64; 2],
    pub others: Vec<f64>,
    pub payouts: Vec<f64>,
}

impl FlopIcm {
    /// Player `p`'s ICM value when `winner` takes the pot and `extra` more chips from the other.
    fn value(&self, pot: f64, p: usize, winner: usize, extra: f64) -> f64 {
        let mut stacks = vec![self.behind[0], self.behind[1]];
        stacks[winner] += pot + extra;
        stacks[1 - winner] -= extra;
        stacks.extend_from_slice(&self.others);
        crate::payoff::icm_equity(&stacks, &self.payouts)[p]
    }

    /// What winning the pot is worth over losing it, per player ($).
    pub fn swing(&self, pot: f64) -> [f64; 2] {
        [0, 1].map(|p| self.value(pot, p, p, 0.0) - self.value(pot, p, 1 - p, 0.0))
    }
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Curve(&curve)), None, FlopDevice::Cpu)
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
    /// Bytes of the bet tree's storage (`Game::memory_bytes`).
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Curve(&curve)), Some(trace), FlopDevice::Cpu)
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Icm(icm)), Some(trace), FlopDevice::Cpu)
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
    let s = curve.swing(pot);
    if s.iter().any(|&x| !(x > 0.0)) {
        return Err(format!("the value curve gives a pot no worth to a player (swings {s:?})"));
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
    fn swing(&self, pot: f64) -> [f64; 2] {
        match *self {
            Payoff::Icm(i) => i.swing(pot),
            Payoff::Curve(c) => c.swing(pot),
        }
    }
    fn lose(&self, pot: f64, p: usize) -> f64 {
        match *self {
            Payoff::Icm(i) => i.value(pot, p, 1 - p, 0.0),
            Payoff::Curve(c) => c.value(pot, p, 1 - p),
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
    solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, Some(Payoff::Icm(icm)), None, FlopDevice::Cpu)
}

/// Where a flop solve runs: theta's CPU kernel (16-bit storage, the default) or the GPU (`device: "gpu"`'s kernel,
/// `gpu_kernel::GpuRun`: f32 storage with strategy sums, DCFR; feature `gpu`, macOS). Same tree, payoffs and stopping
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
        let evs = solve_flop_evs_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, p, None, device)?;
        Ok::<_, String>(FlopSolved { evs, device, gpu_refused: None })
    };
    match solve(device) {
        Err(why) if device == FlopDevice::Gpu => Ok(FlopSolved { gpu_refused: Some(why), ..solve(FlopDevice::Cpu)? }),
        done => done,
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: the next exploitability check of this thread reads NaN (a broken solve).
    static POISON_CHECK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The GPU run of a [`FlopDevice::Gpu`] solve (never constructed without the feature).
#[cfg(all(feature = "gpu", target_os = "macos"))]
type FlopGpu = crate::gpu_kernel::GpuRun;
#[cfg(not(all(feature = "gpu", target_os = "macos")))]
enum FlopGpu {}

/// Whether [`FlopDevice::Gpu`] can run here (a build with the feature `gpu` on a Mac with a Metal device), else why not.
pub fn flop_gpu_ready() -> Result<(), String> {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    return if crate::gpu_kernel::GpuRun::available() { Ok(()) } else { Err("no Metal device".into()) };
    #[cfg(not(all(feature = "gpu", target_os = "macos")))]
    Err("this theta was built without the Metal GPU (feature gpu, macOS)".into())
}

#[cfg(all(feature = "gpu", target_os = "macos"))]
fn flop_gpu_start(game: &mut Game) -> Result<FlopGpu, String> {
    crate::gpu_kernel::GpuRun::start(game)
}
#[cfg(not(all(feature = "gpu", target_os = "macos")))]
fn flop_gpu_start(_: &mut Game) -> Result<FlopGpu, String> {
    Err("this theta was built without the Metal GPU (feature gpu, macOS)".into())
}

/// `count` iterations on the GPU, then the strategy sums (and the iteration count) into the game for its readers.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn flop_gpu_iterate(gpu: &mut FlopGpu, game: &mut Game, count: u32) -> Result<(), String> {
    gpu.iterate(count)?;
    gpu.sync_strategy_sums(game)
}
#[cfg(not(all(feature = "gpu", target_os = "macos")))]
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
) -> Result<FlopEvs, String> {
    solve_flop_evs_raked_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, icm, trace, device, None)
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
    solve_flop_evs_raked_with(board, pot, eff_stack, bets, ranges, target_pct, max_iterations, None, None, FlopDevice::Cpu, Some(rake))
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
    let mut clock = Clock(trace.as_ref().map(|_| theta_runtime::os::process_cpu_seconds()));
    let ranges = [Range(ranges[0].to_vec()), Range(ranges[1].to_vec())];
    let board = crate::cards::parse_board(board)?;
    let base = TreeConfig { board, pot, eff_stack, cap: bets.cap, chip_unit: 0.01, ..Default::default() };
    // The GPU has no 16-bit storage: f32 rows (and strategy sums), still suit-isomorphic.
    let opts = match device {
        FlopDevice::Cpu => SMALL,
        FlopDevice::Gpu => BuildOptions { compressed: false, isomorphic: true },
    };
    let mut game = Game::with_options(TreeConfig { sizes: sizes(bets), ..base.clone() }, [&ranges[0], &ranges[1]], opts)?;
    game.set_fast_isomorphism(true);
    set_rake(&mut game);
    // Under ICM: $ per chip of the pot, from the mean swing.
    let scale = match icm {
        Some(i) => {
            i.set(&mut game)?;
            let s = i.swing(pot);
            (s[0] + s[1]) / 2.0 / pot
        }
        None => 1.0,
    };
    if let Some(t) = trace.as_deref_mut() {
        t.memory = game.memory_bytes();
    }
    clock.mark(&mut trace, |t| &mut t.build);
    let target = target_pct / 100.0 * pot * scale;
    // The check-down game: its EVs, and the map to chips of a pot-sized swing (identity without ICM). First when
    // snapshots are wanted (each snapshot needs its EVs).
    let checkdown = |clock: &mut Clock, trace: &mut Option<&mut FlopTrace>| -> Result<([Vec<f64>; 2], [(f64, f64); 2]), String> {
        let mut check = Game::with_options(base.clone(), [&ranges[0], &ranges[1]], SMALL)?;
        check.set_fast_isomorphism(true);
        set_rake(&mut check);
        let mut to_chips = [(0.0, 1.0); 2];
        if let Some(i) = icm {
            i.set(&mut check)?;
            let s = i.swing(pot);
            to_chips = [0, 1].map(|p| (i.lose(pot, p), pot / s[p]));
        }
        let down = [0, 1].map(|p| check.hand_evs_fast(p));
        clock.mark(trace, |t| &mut t.checkdown);
        Ok((down, to_chips))
    };
    let snapshots = trace.as_ref().is_some_and(|t| t.snapshots);
    let mut early = if snapshots { Some(checkdown(&mut clock, &mut trace)?) } else { None };
    // The hands' EVs from `post` (per player, `Game::hand_evs_fast`) and the check-down's.
    let read = |game: &Game, post: &[Vec<f64>; 2], down: &[Vec<f64>; 2], to_chips: &[(f64, f64); 2]| -> [Vec<(usize, f64, f64)>; 2] {
        [0, 1].map(|p| {
            let post = &post[p];
            let (lose, k) = to_chips[p];
            let chips = |x: f64| if icm.is_some() { (x - lose) * k } else { x };
            game.t.hands[p].iter().zip(post.iter().zip(&down[p])).map(|(&(a, b), (&x, &y))| (crate::cards::combo_index(a, b), chips(x), chips(y))).collect()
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
    while game.iteration < max_iterations {
        match gpu.as_mut() {
            Some(g) => flop_gpu_iterate(g, &mut game, 20)?,
            None => {
                for _ in 0..20 {
                    game.iterate();
                }
            }
        }
        clock.mark(&mut trace, |t| &mut t.iterate);
        // Under ICM or a curve every player's labels are shares of its own swing: the stop rule holds each player's gain
        // in those units to the target (the mean, in $ of the mean swing, let the smaller-swing player's labels be off by
        // more). `expl` stays in the units of `target` ($ of the mean swing).
        match (icm, game.exploitability_fast_gaps()) {
            (Some(i), Some((gap, evs))) => {
                let s = i.swing(pot);
                let own = [0, 1].map(|p| gap[p] * pot / s[p]);
                if let Some(t) = trace.as_deref_mut() {
                    t.gaps = own;
                }
                (expl, post) = (if own.iter().any(|x| x.is_nan()) { f64::NAN } else { own[0].max(own[1]) * scale }, Some(evs));
            }
            _ => {
                let ((e, _), evs) = game.exploitability_fast_evs();
                (expl, post) = (e, evs);
            }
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
        if let Some((down, to_chips)) = &early {
            let evs = post.clone().unwrap_or_else(|| [0, 1].map(|p| game.hand_evs_fast(p)));
            let hands = read(&game, &evs, down, to_chips);
            if let Some(t) = trace.as_deref_mut() {
                t.at.push((game.iteration, expl / scale, FlopEvs { hands, exploitability: expl / scale, iterations: game.iteration }));
            }
            clock.mark(&mut trace, |t| &mut t.evs);
        }
        if expl <= target {
            break;
        }
    }
    let (down, to_chips) = match early.take() {
        Some(x) => x,
        None => checkdown(&mut clock, &mut trace)?,
    };
    let post = post.unwrap_or_else(|| [0, 1].map(|p| game.hand_evs_fast(p)));
    let hands = read(&game, &post, &down, &to_chips);
    clock.mark(&mut trace, |t| &mut t.evs);
    Ok(FlopEvs { hands, exploitability: expl / scale, iterations: game.iteration })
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
        let s = icm.swing(4.0);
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
            let s = icm.swing(4.0);
            for board in ["Kh7d2c", "9s8s4d", "AcQh5s", "7c6c5d"] {
                for target in [0.5, 1.0, 2.0] {
                    let mut trace = FlopTrace::default();
                    let r = solve_flop_evs_icm_traced(board, 4.0, behind[0].min(behind[1]), &bets(), [&ranges, &ranges], target, 2000, &icm, &mut trace).unwrap();
                    println!("MEASURE swings {s:?} {board} target {target}% of pot: reported {:.4}% own-swing gains {:.4}% {:.4}% iterations {}", 100.0 * r.exploitability / 4.0, 100.0 * trace.gaps[0] / 4.0, 100.0 * trace.gaps[1] / 4.0, r.iterations);
                }
            }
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
        assert!((curve.swing(pot)[0] - icm.swing(pot)[0]).abs() < 1e-9);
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

    /// The GPU flop solve (leaf-net data, `FlopDevice::Gpu`: f32 on Metal) gives the CPU's answer (16-bit) to the
    /// solve's own accuracy: chips, ICM and a curve, a paired (suit-isomorphic) and a two-tone flop; every hand's
    /// postflop EV within 2 % of the pot (the stopping target), the check-down EVs equal (both on the CPU), the
    /// exploitability at the target.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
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
        let why = solve(FlopDevice::Cpu).err().expect("refused");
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
