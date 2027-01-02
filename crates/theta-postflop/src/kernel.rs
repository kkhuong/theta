//! Options of the fast CFR kernel (`Game::iterate_with`): the CFR variant and regret-based
//! pruning. The default (`KernelOptions::default()`: DCFR, no pruning) is exactly
//! `Game::iterate` (same bits). Measurements: `results/kernel_2026-12-14.md`.
//!
//! Variants (all with alternating updates and the strategy sum weighted by the player's own
//! reach, like `Game::iterate`):
//! - `Dcfr`: Brown & Sandholm 2019, alpha 1.5, beta 0 (negative regrets x 0.5), gamma 2. Default.
//! - `DcfrG3`, `DcfrG4`: `Dcfr` with gamma 3 or 4 (the averages weighted by t^3 / t^4), in the same loop.
//! - `DcfrPf`: postflop-solver's schedule: DCFR alpha 1.5, beta 0, gamma 3, with the strategy
//!   sum restarted at iterations 1, 4, 16, 64, ... (counted from 0, as postflop-solver does).
//! - `Linear`: linear CFR (DCFR alpha 1, beta 1, gamma 1).
//! - `DcfrPlus`: DCFR+ (Xu et al. 2024): positive regrets discounted with alpha 1.5, regrets
//!   clipped at 0 after each update (CFR+), gamma 4.
//! - `PcfrPlus`: predictive CFR+ (Farina, Kroer & Sandholm 2021): regrets clipped at 0, the
//!   strategy regret-matches `R + m` with `m` the last instantaneous regret, quadratic averaging
//!   (gamma 2). Keeps `m`: one more f32 per regret entry.
//! - `PdcfrPlus`: predictive DCFR+ (Xu et al. 2024): DCFR+ with alpha 2.3, gamma 5 and the
//!   prediction of `PcfrPlus`. Same extra memory.
//! - `SapcfrPlus`: SAPCFR+ (Meng et al. 2025, arXiv 2503.12770): PCFR+ whose prediction enters
//!   the strategy with step 1/3 (`R_hat = [R + r_prev / (1 + 2)]+`), the update with step 1.
//! - `ApcfrPlus`: APCFR+ (same paper): the prediction's step is `1 / (1 + alpha_I)` with the
//!   adaptive `alpha_I = min(sqrt(sum |r_t - r_t-1|^2 / sum |R_t+1 - R_t|^2), 5)` per infoset
//!   (decision x hand). Keeps two more f32 per hand of each decision.
//! - `ApdcfrPlus`: APDCFR+ (same paper, appendix C): `R_hat = [d_t R + r_prev / (1 + alpha_I)]+`,
//!   `R <- [R + d_t r]+`, `d_t = 20 t^1.5 / (500 + t^1.5)`, alpha_max 9, averaging gamma 2.5.
//! - `SapdcfrPlus`: theta's `PdcfrPlus` (alpha 2.3, gamma 5) with the prediction's step fixed at
//!   1/3 (the SAPCFR+ asymmetry on DCFR+).
//! - `IroPrmPlus`: scale-invariant predictive RM+ with the last utilities as prediction
//!   (IRO-PRM+, Li & Huang, arXiv 2611.36410; after IREG-PRM+ of Zhang, Anagnostides & Sandholm,
//!   2510.04407): per infoset `v = q + m - gamma 1` with `|[v]+|_2 = |q|_2`, play `[v]+`
//!   normalised (`z`), then `q <- [v + (u - m) - <u - m, z>]+`, `m <- u` (u: the actions'
//!   counterfactual values).
//! - `IregPrmPlus`: the same with the extra-gradient prediction (IREG-PRM+): `m` is the actions'
//!   values when the traverser plays `normalise(q)` below, computed in the same walk (two value
//!   vectors per node); it is stored for the opponent's walk, where this player plays its `z`.
//!   Always solves for the last iterate (`last_iterate`: the strategy below a decision is only
//!   known after its children).
//!
//! `KernelOptions::last_iterate` (experiment E3, results/experiments_2026-12-14.md): no strategy
//! sums; the answer is the current strategy `normalise([R]+)`, which every reader then uses.
//!
//! Pruning (`Pruning`, off by default): regret-based pruning (Brown & Sandholm 2015/2017; the
//! Libratus / Pluribus practice of skipping actions with very negative regret and revisiting
//! them). At the traverser's decision, an action whose current strategy is exactly 0 for every
//! hand and whose regret is at most `-threshold` (relative, see `Pruning`) for every hand is not
//! walked: its counterfactual values are not needed for the node value (its probability is 0),
//! its regrets and its subtree are left as they are for that iteration. Every `revisit`-th
//! iteration walks everything. Only the update walk prunes: best responses, exploitability, EVs
//! and every reader walk the whole tree, so the exploitability a solve loop measures is exact
//! and a target it reports is met by the average strategy.

use crate::by_decision::ByDecision;
use crate::street::learn::Memory;

pub use crate::method::CfrVariant;

/// Where the fast kernel splits work across threads: an action node is split across rayon
/// threads while its board has fewer cards than this (4: flop nodes only, 5: flop and turn, the
/// default, 6: every street; chance nodes, all before the river, always split). Answer-neutral:
/// each child writes its own row and the rows are summed in order. theta-api sets it from the
/// knob `postflop.split` (theta_preflop::tuning).
static SPLIT_BELOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(5);

/// See [`SPLIT_BELOW`]: the board size below which action nodes split (clamped to 3..=6).
pub fn set_split_below(cards: usize) {
    SPLIT_BELOW.store(cards.clamp(3, 6), std::sync::atomic::Ordering::Relaxed);
}

/// The current split setting ([`set_split_below`]).
#[inline]
pub fn split_below() -> usize {
    SPLIT_BELOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the CPU walks take a street in phases where it pays (`street::Game::in_phases`), their terminals in SIMD lanes (`river.rs`,
/// `multiway/river.rs`), when nothing says otherwise. On everywhere, on Apple silicon since an M3 Pro was timed
/// (2026-12-24: faster on every spot at 11, 5 and 1 threads, results/cpu_speed_arm64_2026-12-24). The node-by-node walk
/// gives the same bits.
pub const PHASES_DEFAULT: bool = true;

/// 0 off, 1 on, 255 not set yet (read `THETA_RIVER_PHASES`).
static PHASES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// Whether the CPU walks take streets in phases ([`PHASES_DEFAULT`], `THETA_RIVER_PHASES`, [`set_phases`]).
/// Answer-neutral, but for the last digits with three players and wide ranges (`multiway::solver::Ctx::pairs`).
#[inline]
pub fn phases() -> bool {
    match PHASES.load(std::sync::atomic::Ordering::Relaxed) {
        255 => {
            let on = theta_runtime::environment::RIVER_PHASES.or(PHASES_DEFAULT);
            // `set_phases` on another thread meanwhile stands.
            use std::sync::atomic::Ordering::Relaxed;
            PHASES.compare_exchange(255, on as u8, Relaxed, Relaxed).map_or_else(|set| set == 1, |_| on)
        }
        m => m == 1,
    }
}

/// Turn the phases on or off for the process.
pub fn set_phases(on: bool) {
    PHASES.store(on as u8, std::sync::atomic::Ordering::Relaxed);
}

/// Most action rows (a decision has one per action) of a subtree walked in phases; a larger one goes node by node until its
/// children fit. A walk's scratch holds 2 to 4 f32 per row and hand of the player (reach and value; the traverser's
/// strategy and, in 16 bits, its decoded regrets): at 1,000 hands at most about 4 MB per thread. Without a bound a large
/// river menu took several times its tree's memory (1,220 decisions in 16 bits: 35 MB against 9), and left the
/// processor's caches (results/cpu_speed_2026-12-23/REVIEW.md).
pub const PHASE_ROWS: usize = 256;

static PHASE_ROWS_NOW: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(PHASE_ROWS);

/// The bound in force ([`PHASE_ROWS`]).
#[inline]
pub(crate) fn phase_rows() -> usize {
    PHASE_ROWS_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether the decisions of a subtree have `left` action rows at most, of a tree of any number of players. `actions`: what follows each action of a
/// decision; None at the end of a hand and where a card is dealt (the cards behind are walks of their own).
pub(crate) fn in_phase_rows<N>(node: &N, actions: &impl Fn(&N) -> Option<&[N]>, left: &mut usize) -> bool {
    let Some(after) = actions(node) else { return true };
    *left >= after.len() && {
        *left -= after.len();
        after.iter().all(|next| in_phase_rows(next, actions, left))
    }
}

/// Another bound for the process: the tests cut small trees into parts with it. Answer-neutral.
#[doc(hidden)]
pub fn set_phase_rows(rows: usize) {
    PHASE_ROWS_NOW.store(rows, std::sync::atomic::Ordering::Relaxed);
}

/// How a scale-invariant variant predicts (`CfrVariant::IroPrmPlus`, `IregPrmPlus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Si {
    /// The last utilities (stored).
    Iro,
    /// The utilities of `normalise(q)` (extra gradient, computed in the walk).
    Ireg,
}

impl CfrVariant {
    /// The scale-invariant update, if any.
    pub(crate) fn si(self) -> Option<Si> {
        match self {
            CfrVariant::IroPrmPlus => Some(Si::Iro),
            CfrVariant::IregPrmPlus => Some(Si::Ireg),
            _ => None,
        }
    }

    /// Whether the variant keeps every regret at or above 0 (what a last-iterate solve needs: `low_memory`, compact).
    pub fn clips_regrets(self) -> bool {
        self.step(2).clip
    }

    /// The rule's numbers for 1-based iteration `t`: the one table, for every solver, on the CPU and on a GPU.
    pub fn step(self, t: u32) -> Step {
        let gamma = |g: u8| averages_factor(t, g);
        let t = t as f64;
        let prev = t - 1.0;
        // x^1.5 as x * sqrt(x): IEEE-exact everywhere (no libm pow), `jmath` for the others.
        let alpha = |a: f64| -> f32 {
            if prev <= 0.0 {
                return 0.0;
            }
            // Other exponents through jmath's pinned `pow` (the C library's could differ in the last bit by OS).
            let p = if a == 1.5 { prev * prev.sqrt() } else if a == 1.0 { prev } else { theta_runtime::jmath::pow(prev, a) };
            (p / (p + 1.0)) as f32
        };
        let dcfr_neg = if prev > 0.0 { 0.5 } else { 0.0 };
        let base = Step { pos: 1.0, neg: 0.0, strat: 1.0, clip: false, predictive: false, hat: 1.0, pred: 1.0, inst: 1.0, adaptive: None };
        match self {
            CfrVariant::Dcfr => Step { pos: alpha(1.5), neg: dcfr_neg, strat: gamma(2), ..base },
            CfrVariant::DcfrG3 => Step { pos: alpha(1.5), neg: dcfr_neg, strat: gamma(3), ..base },
            CfrVariant::DcfrG4 => Step { pos: alpha(1.5), neg: dcfr_neg, strat: gamma(4), ..base },
            CfrVariant::DcfrPf => {
                // postflop-solver counts from 0: its iteration `it = t - 1`.
                let it = t as u32 - 1;
                let p4 = if it == 0 { 0 } else { 1u32 << ((it.leading_zeros() ^ 31) & !1) };
                let tg = (it - p4) as f64;
                Step { pos: alpha(1.5), neg: dcfr_neg, strat: power(tg / (tg + 1.0), 3), ..base }
            }
            CfrVariant::Linear => {
                let l = alpha(1.0);
                Step { pos: l, neg: l, strat: gamma(1), ..base }
            }
            CfrVariant::CfrPlus => Step { strat: gamma(1), clip: true, ..base },
            // (Mccfr: full walks would be plain CFR. It samples deals in a walk of its own, `multiway/solver.rs: mccfr`.)
            CfrVariant::Vanilla | CfrVariant::Mccfr => Step { neg: 1.0, ..base },
            CfrVariant::DcfrPlus => Step { pos: alpha(1.5), strat: gamma(4), clip: true, ..base },
            CfrVariant::PcfrPlus => Step { strat: gamma(2), clip: true, predictive: true, ..base },
            CfrVariant::PdcfrPlus => {
                let a = alpha(2.3);
                Step { pos: a, hat: a, strat: gamma(5), clip: true, predictive: true, ..base }
            }
            // Meng et al. 2025: alpha fixed at 2, the prediction's step 1 / (1 + 2); quadratic
            // averaging (their experiments).
            CfrVariant::SapcfrPlus => Step { strat: gamma(2), clip: true, predictive: true, pred: 1.0 / 3.0, ..base },
            CfrVariant::ApcfrPlus => Step { strat: gamma(2), clip: true, predictive: true, adaptive: Some(5.0), ..base },
            CfrVariant::ApdcfrPlus => {
                // d_t = lambda t^beta / (kappa + t^beta), lambda 20, kappa 500, beta 1.5;
                // average weights ((t-1)/t)^2.5.
                let tb = t * t.sqrt();
                let d = (20.0 * tb / (500.0 + tb)) as f32;
                let r = prev / t;
                Step { hat: d, inst: d, strat: (r * r * r.sqrt()) as f32, clip: true, predictive: true, adaptive: Some(9.0), ..base }
            }
            CfrVariant::SapdcfrPlus => {
                let a = alpha(2.3);
                Step { pos: a, hat: a, strat: gamma(5), clip: true, predictive: true, pred: 1.0 / 3.0, ..base }
            }
            // Scale-invariant: no discount; quadratic averaging when sums are kept.
            CfrVariant::IroPrmPlus | CfrVariant::IregPrmPlus => Step { strat: gamma(2), clip: true, predictive: self.predictive(), ..base },
        }
    }
}

/// One iteration's update rule: `R <- R * (R > 0 ? pos : neg) + inst * r` (then `max(R, 0)`
/// with `clip`), `S <- S * strat + reach * sigma`; `predictive` regret-matches
/// `R * hat + m * pred` (`pred = 1 / (1 + alpha_I)` when `adaptive = Some(alpha_max)`).
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub pos: f32,
    pub neg: f32,
    pub strat: f32,
    pub clip: bool,
    pub predictive: bool,
    /// Multiplier of `R` in the predicted regrets.
    pub hat: f32,
    /// Fixed step of the prediction.
    pub pred: f32,
    /// Weight of this iteration's instantaneous regret in the update.
    pub inst: f32,
    /// Adaptive prediction step (APCFR+): `Some(alpha_max)`.
    pub adaptive: Option<f32>,
}

impl Step {
    /// From iteration `from` on (`Kernel::hold_from`, `multiway::Game::hold_from`) positive regrets are not discounted any more.
    pub(crate) fn held(self, from: Option<u32>, t: u32) -> Step {
        if from.is_some_and(|from| t >= from) { Step { pos: self.pos.max(1.0), hat: self.hat.max(1.0), ..self } } else { self }
    }
}

/// `r^g` by repeated products: no libm `pow`, whose last bit differs by OS.
fn power(r: f64, g: u8) -> f32 {
    (0..g).fold(1.0f64, |x, _| x * r) as f32
}

/// The factor on the strategy sums at iteration `t` (1-based) for averages that weigh iteration t by `t^g`: `((t - 1) / t)^g`. The GPU kernels take it as a
/// number, so any `g` runs in the same shader.
pub(crate) fn averages_factor(t: u32, g: u8) -> f32 {
    power((t as f64 - 1.0) / t as f64, g)
}

/// Regret-based pruning (`KernelOptions::prune`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pruning {
    /// An action is skipped when every hand that reaches the node plays it with probability 0
    /// and has a regret for it of at most `-threshold x` the hand's largest regret at the node
    /// (0 = any zero-probability action). Default 0.
    pub threshold: f32,
    /// Whether hands the traverser never brings to the node (own reach 0) are ignored by the
    /// test above (default true: a subtree no hand of ours reaches is skipped). False: every hand
    /// of the node must have probability 0 for the action.
    pub unreached: bool,
    /// Every `revisit`-th iteration walks the whole tree (updates every regret). Default 10.
    pub revisit: u32,
    /// No pruning before this iteration (regrets are noise early). Default 10.
    pub warmup: u32,
}

impl Default for Pruning {
    fn default() -> Self {
        Pruning { threshold: 0.0, unreached: true, revisit: 10, warmup: 10 }
    }
}

/// Options of `Game::iterate_with`.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct KernelOptions {
    pub variant: CfrVariant,
    /// `Some`: regret-based pruning in the update walk (never in best responses).
    pub prune: Option<Pruning>,
    /// Low-memory solving (experiment E3): no strategy sums (`Game::set_kernel_options` frees
    /// them); the answer is the last iterate, the regret match of the regrets, which every
    /// reader then uses. Forced by `CfrVariant::IregPrmPlus`.
    pub last_iterate: bool,
}

impl From<CfrVariant> for KernelOptions {
    fn from(variant: CfrVariant) -> KernelOptions {
        KernelOptions { variant, ..Default::default() }
    }
}

impl KernelOptions {
    /// What runs of these options, wherever they enter a game or a kernel. Linear averaging runs without pruning (the owner, 2026-12-28), as with it a
    /// solve takes far longer to the same answer (docs/reference/solver.md, "Linear averaging runs without pruning"); the scale-invariant variants
    /// never pruned (they play a shifted strategy). For a test of such a mix: `Game::prune_all_the_same`.
    pub fn as_run(self) -> KernelOptions {
        let prunes = self.variant != CfrVariant::Linear && self.variant.si().is_none();
        KernelOptions { prune: self.prune.filter(|_| prunes), ..self }
    }
}

/// Counters of the last iterations (`Kernel::stats`).
#[derive(Clone, Copy, Debug, Default)]
pub struct KernelStats {
    /// Traverser decisions visited and actions skipped by pruning, since the last reset.
    pub decisions: u64,
    pub pruned: u64,
    /// Terminal evaluations (fold and showdown sweeps) of the update walk, counted when pruning
    /// is configured: the work measure.
    pub terminals: u64,
}

/// Kernel state kept between iterations: the options, what the predictive variants remember of every decision (made on first use) and counters.
#[derive(Default)]
pub struct Kernel {
    pub opts: KernelOptions,
    /// `Game::set_regret_hold`: from this iteration on, positive regrets are not discounted (None: DCFR as published).
    pub(crate) hold_from: Option<u32>,
    pub(crate) remembered: Option<ByDecision<Remembered>>,
    pub(crate) decisions: std::sync::atomic::AtomicU64,
    pub(crate) pruned: std::sync::atomic::AtomicU64,
    pub(crate) terminals: std::sync::atomic::AtomicU64,
}

impl Kernel {
    pub fn new(opts: KernelOptions) -> Kernel {
        Kernel { opts: opts.as_run(), ..Default::default() }
    }

    /// Pruning counters since the last call (then reset).
    pub fn take_stats(&self) -> KernelStats {
        use std::sync::atomic::Ordering::Relaxed;
        KernelStats { decisions: self.decisions.swap(0, Relaxed), pruned: self.pruned.swap(0, Relaxed), terminals: self.terminals.swap(0, Relaxed) }
    }

    /// Bytes held beyond the game's own storage (predictions).
    pub fn extra_bytes(&self) -> usize {
        Remembered::bytes(self.remembered.as_ref())
    }
}

/// What a rule that predicts remembers of a decision between rounds (`street::learn::Memory` says what the rows are).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Remembered {
    pub prediction: Vec<f32>,
    /// Empty unless the rule weighs its predictions.
    pub misses_and_moves: Vec<f32>,
}

impl Remembered {
    /// What the rule's memory of a whole tree takes.
    pub fn bytes(of_tree: Option<&ByDecision<Remembered>>) -> usize {
        of_tree.map_or(0, |kept| kept.bytes(|decision| 4 * (decision.prediction.len() + decision.misses_and_moves.len())))
    }

    /// Rows for a decision of `actions` and `hands` where `step` has use for them: of zeros where there are none yet.
    pub fn fit(&mut self, step: &Step, actions: usize, hands: usize) {
        if step.predictive && self.prediction.len() != actions * hands {
            self.prediction = vec![0.0; actions * hands];
        }
        if step.adaptive.is_some() && self.misses_and_moves.len() != 2 * hands {
            self.misses_and_moves = vec![0.0; 2 * hands];
        }
    }

    pub fn memory(&mut self) -> Memory<'_> {
        Memory { prediction: &mut self.prediction, misses_and_moves: Some(&mut self.misses_and_moves[..]).filter(|sums| !sums.is_empty()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_keeps_negative_regrets() {
        let negative: Vec<&str> = CfrVariant::ALL.iter().filter(|v| !v.clips_regrets()).map(|v| v.name()).collect();
        assert_eq!(negative, ["dcfr", "dcfr-g3", "dcfr-g4", "dcfr-pf", "linear", "vanilla", "mccfr"]);
    }

    /// The averaging exponent changes the strategy sums' discount and nothing else.
    #[test]
    fn heavier_averages_change_only_the_strategy_discount() {
        for t in 1..200 {
            let d = CfrVariant::Dcfr.step(t);
            for (v, g) in [(CfrVariant::DcfrG3, 3), (CfrVariant::DcfrG4, 4)] {
                let s = v.step(t);
                assert_eq!(format!("{:?}", Step { strat: d.strat, ..s }), format!("{d:?}"));
                assert!((s.strat as f64 - ((t - 1) as f64 / t as f64).powi(g)).abs() < 1e-7);
            }
        }
    }

    /// Every rule's numbers in rounds 1, 2 and 7, worked out apart from this file from the constants of each rule's paper: kept of a positive regret, of a
    /// negative one, of the strategy sums, the weight of the regrets beside the prediction and that of the round; then the prediction's step, or its cap.
    #[test]
    fn every_rule_has_the_constants_of_its_paper() {
        let expected = "
            dcfr: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.50000 0.25000 1.00000 1.00000 | 0.93629 0.50000 0.73469 1.00000 1.00000; prediction none
            dcfr-g3: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.50000 0.12500 1.00000 1.00000 | 0.93629 0.50000 0.62974 1.00000 1.00000; prediction none
            dcfr-g4: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.50000 0.06250 1.00000 1.00000 | 0.93629 0.50000 0.53978 1.00000 1.00000; prediction none
            dcfr-pf: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.50000 0.00000 1.00000 1.00000 | 0.93629 0.50000 0.29630 1.00000 1.00000; prediction none
            linear: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.50000 0.50000 1.00000 1.00000 | 0.85714 0.85714 0.85714 1.00000 1.00000; prediction none
            vanilla: 1.00000 1.00000 1.00000 1.00000 1.00000 | 1.00000 1.00000 1.00000 1.00000 1.00000 | 1.00000 1.00000 1.00000 1.00000 1.00000; prediction none
            cfr+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.50000 1.00000 1.00000 | 1.00000 0.00000 0.85714 1.00000 1.00000; prediction none
            dcfr+: 0.00000 0.00000 0.00000 1.00000 1.00000 | 0.50000 0.00000 0.06250 1.00000 1.00000 | 0.93629 0.00000 0.53978 1.00000 1.00000; prediction none
            pcfr+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.25000 1.00000 1.00000 | 1.00000 0.00000 0.73469 1.00000 1.00000; prediction 1.00000
            pdcfr+: 0.00000 0.00000 0.00000 0.00000 1.00000 | 0.50000 0.00000 0.03125 0.50000 1.00000 | 0.98403 0.00000 0.46266 0.98403 1.00000; prediction 1.00000
            sapcfr+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.25000 1.00000 1.00000 | 1.00000 0.00000 0.73469 1.00000 1.00000; prediction 0.33333
            apcfr+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.25000 1.00000 1.00000 | 1.00000 0.00000 0.73469 1.00000 1.00000; prediction 5 at most
            apdcfr+: 1.00000 0.00000 0.00000 0.03992 0.03992 | 1.00000 0.00000 0.17678 0.11250 0.11250 | 1.00000 0.00000 0.68019 0.71435 0.71435; prediction 9 at most
            sapdcfr+: 0.00000 0.00000 0.00000 0.00000 1.00000 | 0.50000 0.00000 0.03125 0.50000 1.00000 | 0.98403 0.00000 0.46266 0.98403 1.00000; prediction 0.33333
            iro-prm+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.25000 1.00000 1.00000 | 1.00000 0.00000 0.73469 1.00000 1.00000; prediction 1.00000
            ireg-prm+: 1.00000 0.00000 0.00000 1.00000 1.00000 | 1.00000 0.00000 0.25000 1.00000 1.00000 | 1.00000 0.00000 0.73469 1.00000 1.00000; prediction 1.00000
            mccfr: 1.00000 1.00000 1.00000 1.00000 1.00000 | 1.00000 1.00000 1.00000 1.00000 1.00000 | 1.00000 1.00000 1.00000 1.00000 1.00000; prediction none
";
        let round = |v: CfrVariant, t: u32| {
            let Step { pos, neg, strat, hat, inst, .. } = v.step(t);
            [pos, neg, strat, hat, inst].map(|x| format!("{x:.5}")).join(" ")
        };
        let prediction = |v: CfrVariant| match v.step(2) {
            Step { predictive: false, .. } => "none".into(),
            Step { adaptive: Some(cap), .. } => format!("{cap} at most"),
            Step { pred, .. } => format!("{pred:.5}"),
        };
        let lines = CfrVariant::ALL.map(|v| format!("{}: {}; prediction {}", v.name(), [1, 2, 7].map(|t| round(v, t)).join(" | "), prediction(v)));
        let of = |lines: &mut dyn Iterator<Item = String>| {
            let mut lines: Vec<String> = lines.collect();
            lines.sort();
            lines
        };
        assert_eq!(of(&mut lines.into_iter()), of(&mut expected.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty())));
    }

    /// DCFR's numbers written out: the table gives these bits, and so does what two players take of it, on the CPU and on a GPU.
    #[test]
    fn dcfr_is_the_formula_to_the_last_bit() {
        for t in (1..=3000).chain([10_000, 1_000_000]) {
            let (n, prev) = (t as f64, t as f64 - 1.0);
            let pos = if prev > 0.0 { let p = prev * prev.sqrt(); (p / (p + 1.0)) as f32 } else { 0.0 };
            let neg = if prev > 0.0 { 0.5 } else { 0.0 };
            let bits = |x: [f32; 3]| x.map(f32::to_bits);
            let (dcfr, plus) = (CfrVariant::Dcfr.step(t), CfrVariant::DcfrPlus.step(t));
            assert_eq!(bits([dcfr.pos, dcfr.neg, dcfr.strat]), bits([pos, neg, ((prev / n) * (prev / n)) as f32]), "{t}");
            assert_eq!((plus.pos.to_bits(), plus.neg, plus.clip), (pos.to_bits(), 0.0, true), "{t}");
            for g in 2..=4u8 {
                let sums = (0..g).fold(1.0, |x, _| x * (prev / n)) as f32;
                let taken = |d: Step| bits([d.pos, d.neg, d.strat]);
                assert_eq!(taken(Step::on_gpu(t, g, false)), bits([pos, neg, sums]), "{t}");
                assert_eq!(taken(Step::on_gpu(t, g, true)), bits([pos, 0.0, sums]), "{t}");
            }
        }
    }

    #[test]
    fn dcfr_pf_restarts_at_powers_of_four() {
        // postflop-solver iteration it = t - 1; restart (gamma 0) at it = 0, 1, 4, 16, 64.
        let zero: Vec<u32> = (1..=80).filter(|&t| CfrVariant::DcfrPf.step(t).strat == 0.0).collect();
        assert_eq!(zero, vec![1, 2, 5, 17, 65]);
    }
}
