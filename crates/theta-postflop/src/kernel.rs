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

use theta_runtime::err;
use theta_runtime::error::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use theta_runtime::choice::{self, Choice};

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

/// Whether the CPU walks take river subtrees (and 3-way turns) in phases, their terminals in SIMD lanes (`river.rs`,
/// `multiway/river.rs`), when nothing says otherwise. On everywhere, on Apple silicon since an M3 Pro was timed
/// (2026-12-24: faster on every spot at 11, 5 and 1 threads, results/cpu_speed_arm64_2026-12-24). The node-by-node walk
/// gives the same bits.
pub const PHASES_DEFAULT: bool = true;

/// 0 off, 1 on, 255 not set yet (read `THETA_RIVER_PHASES`).
static PHASES: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// Whether the CPU walks take river subtrees in phases ([`PHASES_DEFAULT`], `THETA_RIVER_PHASES`, [`set_phases`]).
/// Answer-neutral, but for the last digits with three players and wide ranges ([`set_pairs`]).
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

static PAIRS_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Whether three-player ends may be counted by the weights of pairs (`multiway/showdown/three_way.rs`).
#[inline]
pub(crate) fn pairs() -> bool {
    PAIRS_NOW.load(std::sync::atomic::Ordering::Relaxed)
}

/// Turns that off for the process: for tests that compare ways to walk a tree to the bit. Which ends go by pairs hangs on how many are met together,
/// and their values differ in the last digits.
#[doc(hidden)]
pub fn set_pairs(on: bool) {
    PAIRS_NOW.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The page that names the methods nothing offers.
pub const RESEARCH_METHODS: &str = "docs/reference/research-methods.md";

/// The regret / averaging rule of the fast kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CfrVariant {
    #[default]
    Dcfr,
    /// `Dcfr` with averaging weights `t^3` / `t^4` in place of `t^2` (results/averaging_weight_2026-12-23; the idea of
    /// raising it on 2-way flops and turns: GTOpen 1.66.1, re-implemented).
    DcfrG3,
    DcfrG4,
    DcfrPf,
    Linear,
    DcfrPlus,
    PcfrPlus,
    PdcfrPlus,
    SapcfrPlus,
    ApcfrPlus,
    ApdcfrPlus,
    SapdcfrPlus,
    IroPrmPlus,
    IregPrmPlus,
}

/// How a scale-invariant variant predicts (`CfrVariant::IroPrmPlus`, `IregPrmPlus`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Si {
    /// The last utilities (stored).
    Iro,
    /// The utilities of `normalise(q)` (extra gradient, computed in the walk).
    Ireg,
}

/// (Written by its name; `_plus` for `+`, `_` for `-`, capitals and `lcfr` are taken too.)
impl Choice for CfrVariant {
    const ALL: &'static [CfrVariant] = &CfrVariant::ALL;
    const ALSO: &'static [(&'static str, CfrVariant)] = &[("lcfr", CfrVariant::Linear)];

    fn name(self) -> &'static str {
        CfrVariant::name(self)
    }

    fn unknown(word: &str) -> Error {
        let names: Vec<&str> = CfrVariant::SHOWN.iter().map(|v| v.name()).collect();
        err!("unknown cfr variant '{word}' ({}; research methods: {RESEARCH_METHODS})", names.join(", "))
    }

    fn tidy(word: &str) -> Cow<'_, str> {
        word.trim().to_ascii_lowercase().replace("_plus", "+").replace('_', "-").into()
    }
}

impl Serialize for CfrVariant {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        choice::write(self, s)
    }
}

impl<'de> Deserialize<'de> for CfrVariant {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<CfrVariant, D::Error> {
        choice::take(d)
    }
}

impl CfrVariant {
    pub const ALL: [CfrVariant; 14] = [
        CfrVariant::Dcfr,
        CfrVariant::DcfrG3,
        CfrVariant::DcfrG4,
        CfrVariant::DcfrPf,
        CfrVariant::Linear,
        CfrVariant::DcfrPlus,
        CfrVariant::PcfrPlus,
        CfrVariant::PdcfrPlus,
        CfrVariant::SapcfrPlus,
        CfrVariant::ApcfrPlus,
        CfrVariant::ApdcfrPlus,
        CfrVariant::SapdcfrPlus,
        CfrVariant::IroPrmPlus,
        CfrVariant::IregPrmPlus,
    ];

    /// Those menus, schemas and errors name. The others are research methods (docs/reference/research-methods.md): taken by name, solved and
    /// saved like these, and never offered.
    pub const SHOWN: [CfrVariant; 4] = [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4, CfrVariant::DcfrPlus];

    /// Name as the API and CLI spell it.
    pub fn name(self) -> &'static str {
        match self {
            CfrVariant::Dcfr => "dcfr",
            CfrVariant::DcfrG3 => "dcfr-g3",
            CfrVariant::DcfrG4 => "dcfr-g4",
            CfrVariant::DcfrPf => "dcfr-pf",
            CfrVariant::Linear => "linear",
            CfrVariant::DcfrPlus => "dcfr+",
            CfrVariant::PcfrPlus => "pcfr+",
            CfrVariant::PdcfrPlus => "pdcfr+",
            CfrVariant::SapcfrPlus => "sapcfr+",
            CfrVariant::ApcfrPlus => "apcfr+",
            CfrVariant::ApdcfrPlus => "apdcfr+",
            CfrVariant::SapdcfrPlus => "sapdcfr+",
            CfrVariant::IroPrmPlus => "iro-prm+",
            CfrVariant::IregPrmPlus => "ireg-prm+",
        }
    }

    pub fn parse(s: &str) -> Result<CfrVariant, Error> {
        Choice::read(s)
    }

    /// Whether the variant stores a prediction (one more f32 per regret entry).
    pub fn predictive(self) -> bool {
        matches!(
            self,
            CfrVariant::PcfrPlus
                | CfrVariant::PdcfrPlus
                | CfrVariant::SapcfrPlus
                | CfrVariant::ApcfrPlus
                | CfrVariant::ApdcfrPlus
                | CfrVariant::SapdcfrPlus
                | CfrVariant::IroPrmPlus
                | CfrVariant::IregPrmPlus
        )
    }

    /// What a 2-way solve with no choice of variant runs, by the cards on the board it starts from (3: a flop, 5: a river)
    /// and, on a flop, the pots behind: `stack` (the effective stack, the shorter one) over `pot`, both at the root and in
    /// the same unit. The one place that decides it.
    ///
    /// - **Turns**: t^4 (551 turns: about 9 % less time, 1.6 % of them over 10 % slower;
    ///   results/averaging_weight_fast_2026-12-24).
    /// - **Flops with one pot or more behind**: t^4 (156 fresh flops: 9 to 10 % less time, none over 10 % slower at 0.3 % of
    ///   the pot and two at 0.1 %; results/averaging_flop_check_2026-12-24). Exactly one pot counts as one; a stack short of the
    ///   pot by less than a millionth of it is a rounded sum (5.5 - 2.2 behind a pot of 1.1 + 2.2), not a shorter stack.
    /// - **Flops with less behind**: t^2 (at half a pot 4 of 36 were over 10 % slower with t^4). So are **rivers** (polar ones
    ///   have a slow tail with t^4).
    pub fn automatic(board_cards: usize, pot: f64, stack: f64) -> CfrVariant {
        match board_cards {
            4 => CfrVariant::DcfrG4,
            3 if stack >= pot * (1.0 - 1e-6) => CfrVariant::DcfrG4,
            _ => CfrVariant::Dcfr,
        }
    }

    /// The variant whose averages are weighted by `t^g` (the inverse of [`CfrVariant::averaging`]).
    pub fn of_averaging(g: u8) -> Option<CfrVariant> {
        CfrVariant::ALL.into_iter().find(|v| v.averaging() == Some(g))
    }

    /// The exponent of the averaging weight, for plain DCFR and its two other weights (`crate::solver`'s `averaging.rs`).
    pub fn averaging(self) -> Option<u8> {
        match self {
            CfrVariant::Dcfr => Some(2),
            CfrVariant::DcfrG3 => Some(3),
            CfrVariant::DcfrG4 => Some(4),
            _ => None,
        }
    }

    /// Whether the variant keeps every regret at or above 0 (what a last-iterate solve needs: `low_memory`, compact).
    pub fn clips_regrets(self) -> bool {
        self.step(2).clip
    }

    /// Whether the variant has only a last iterate (no strategy sums: `IregPrmPlus`).
    pub fn last_iterate_only(self) -> bool {
        self == CfrVariant::IregPrmPlus
    }

    /// The scale-invariant update, if any.
    pub(crate) fn si(self) -> Option<Si> {
        match self {
            CfrVariant::IroPrmPlus => Some(Si::Iro),
            CfrVariant::IregPrmPlus => Some(Si::Ireg),
            _ => None,
        }
    }

    /// Whether the prediction step is adaptive (APCFR+, APDCFR+: two f32 per decision hand).
    pub fn adaptive(self) -> bool {
        matches!(self, CfrVariant::ApcfrPlus | CfrVariant::ApdcfrPlus)
    }

    /// Discounts of 1-based iteration `t`.
    pub(crate) fn step(self, t: u32) -> Step {
        let t = t as f64;
        let prev = t - 1.0;
        // x^1.5 as x * sqrt(x): IEEE-exact everywhere (no libm pow), as `Game::iterate`.
        let alpha = |a: f64| -> f32 {
            if prev <= 0.0 {
                return 0.0;
            }
            // Other exponents through jmath's pinned `pow` (the C library's could differ in the last bit by OS).
            let p = if a == 1.5 { prev * prev.sqrt() } else if a == 1.0 { prev } else { theta_runtime::jmath::pow(prev, a) };
            (p / (p + 1.0)) as f32
        };
        // ((t-1)/t)^g by repeated products (g = 2 is `r * r`, as `Game::iterate`).
        let pow = |r: f64, g: i32| -> f32 { (0..g).fold(1.0f64, |x, _| x * r) as f32 };
        let gamma = |g: i32| -> f32 { pow(prev / t, g) };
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
                Step { pos: alpha(1.5), neg: dcfr_neg, strat: pow(tg / (tg + 1.0), 3), ..base }
            }
            CfrVariant::Linear => {
                let l = alpha(1.0);
                Step { pos: l, neg: l, strat: gamma(1), ..base }
            }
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
pub(crate) struct Step {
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

/// Kernel state kept between iterations: the options, the predictions of the predictive
/// variants (a tree shaped like the game's, built on first use) and counters.
#[derive(Default)]
pub struct Kernel {
    pub opts: KernelOptions,
    /// `Game::set_regret_hold`: from this iteration on, positive regrets are not discounted (None: DCFR as published).
    pub(crate) hold_from: Option<u32>,
    pub(crate) aux: Option<Aux>,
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
        fn go(a: &Aux) -> usize {
            (a.pred.len() + a.acc.len()) * 4 + a.kids.iter().map(go).sum::<usize>()
        }
        self.aux.as_ref().map_or(0, go)
    }
}

/// Per-node state beside the game tree (same shape): the predictions `m` of a decision
/// (action-major, like `regrets`), and the children.
#[derive(Default)]
pub(crate) struct Aux {
    pub pred: Vec<f32>,
    /// Adaptive steps (APCFR+): per hand, the sum of `|r_t - r_t-1|^2`, then (second half) the
    /// sum of `|R_t+1 - R_t|^2`.
    pub acc: Vec<f32>,
    pub kids: Vec<Aux>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for v in CfrVariant::ALL {
            assert_eq!(CfrVariant::parse(v.name()).unwrap(), v);
        }
        assert_eq!(CfrVariant::parse("PCFR_PLUS").unwrap(), CfrVariant::PcfrPlus);
        assert_eq!(CfrVariant::parse("dcfr_pf").unwrap(), CfrVariant::DcfrPf);
        assert!(CfrVariant::parse("vanilla").is_err());
        let spelled = CfrVariant::ALL.map(|v| (v.name().replace('+', "_plus").replace('-', "_").to_uppercase(), v));
        choice::check_words::<CfrVariant>(&spelled.each_ref().map(|(w, v)| (w.as_str(), *v)));
    }

    #[test]
    fn only_the_dcfr_family_and_linear_keep_negative_regrets() {
        let negative: Vec<&str> = CfrVariant::ALL.iter().filter(|v| !v.clips_regrets()).map(|v| v.name()).collect();
        assert_eq!(negative, ["dcfr", "dcfr-g3", "dcfr-g4", "dcfr-pf", "linear"]);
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

    #[test]
    fn dcfr_pf_restarts_at_powers_of_four() {
        // postflop-solver iteration it = t - 1; restart (gamma 0) at it = 0, 1, 4, 16, 64.
        let zero: Vec<u32> = (1..=80).filter(|&t| CfrVariant::DcfrPf.step(t).strat == 0.0).collect();
        assert_eq!(zero, vec![1, 2, 5, 17, 65]);
    }
}
