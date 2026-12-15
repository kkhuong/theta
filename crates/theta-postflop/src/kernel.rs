//! Options of the fast CFR kernel (`Game::iterate_with`): the CFR variant and regret-based
//! pruning. The default (`KernelOptions::default()`: DCFR, no pruning) is exactly
//! `Game::iterate` (same bits). Measurements: `results/kernel_2026-12-14.md`.
//!
//! Variants (all with alternating updates and the strategy sum weighted by the player's own
//! reach, like `Game::iterate`):
//! - `Dcfr`: Brown & Sandholm 2019, alpha 1.5, beta 0 (negative regrets x 0.5), gamma 2. Default.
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

/// Where the fast kernel splits work across threads: an action node is split across rayon
/// threads while its board has fewer cards than this (4: flop nodes only, 5: flop and turn, the
/// default, 6: every street; chance nodes, all before the river, always split). Answer-neutral:
/// each child writes its own row and the rows are summed in order. theta-api sets it from the
/// knob `postflop.split` (theta_core::tuning).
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

/// The regret / averaging rule of the fast kernel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CfrVariant {
    #[default]
    Dcfr,
    DcfrPf,
    Linear,
    DcfrPlus,
    PcfrPlus,
    PdcfrPlus,
}

impl CfrVariant {
    pub const ALL: [CfrVariant; 6] =
        [CfrVariant::Dcfr, CfrVariant::DcfrPf, CfrVariant::Linear, CfrVariant::DcfrPlus, CfrVariant::PcfrPlus, CfrVariant::PdcfrPlus];

    /// Name as the API and CLI spell it.
    pub fn name(self) -> &'static str {
        match self {
            CfrVariant::Dcfr => "dcfr",
            CfrVariant::DcfrPf => "dcfr-pf",
            CfrVariant::Linear => "linear",
            CfrVariant::DcfrPlus => "dcfr+",
            CfrVariant::PcfrPlus => "pcfr+",
            CfrVariant::PdcfrPlus => "pdcfr+",
        }
    }

    /// Parse a name (`dcfr`, `dcfr-pf`, `linear`, `dcfr+`, `pcfr+`, `pdcfr+`; `_plus` for `+`
    /// and `_` for `-` also accepted).
    pub fn parse(s: &str) -> Result<CfrVariant, String> {
        let k = s.trim().to_ascii_lowercase().replace("_plus", "+").replace('_', "-");
        CfrVariant::ALL
            .into_iter()
            .find(|v| v.name() == k || (k == "lcfr" && *v == CfrVariant::Linear))
            .ok_or_else(|| format!("unknown cfr variant '{s}' (dcfr, dcfr-pf, linear, dcfr+, pcfr+, pdcfr+)"))
    }

    /// Whether the variant keeps a prediction (one more f32 per regret entry).
    pub fn predictive(self) -> bool {
        matches!(self, CfrVariant::PcfrPlus | CfrVariant::PdcfrPlus)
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
            let p = if a == 1.5 { prev * prev.sqrt() } else if a == 1.0 { prev } else { prev.powf(a) };
            (p / (p + 1.0)) as f32
        };
        // ((t-1)/t)^g by repeated products (g = 2 is `r * r`, as `Game::iterate`).
        let pow = |r: f64, g: i32| -> f32 { (0..g).fold(1.0f64, |x, _| x * r) as f32 };
        let gamma = |g: i32| -> f32 { pow(prev / t, g) };
        let dcfr_neg = if prev > 0.0 { 0.5 } else { 0.0 };
        match self {
            CfrVariant::Dcfr => Step { pos: alpha(1.5), neg: dcfr_neg, strat: gamma(2), clip: false, predictive: false },
            CfrVariant::DcfrPf => {
                // postflop-solver counts from 0: its iteration `it = t - 1`.
                let it = t as u32 - 1;
                let p4 = if it == 0 { 0 } else { 1u32 << ((it.leading_zeros() ^ 31) & !1) };
                let tg = (it - p4) as f64;
                Step { pos: alpha(1.5), neg: dcfr_neg, strat: pow(tg / (tg + 1.0), 3), clip: false, predictive: false }
            }
            CfrVariant::Linear => {
                let l = alpha(1.0);
                Step { pos: l, neg: l, strat: gamma(1), clip: false, predictive: false }
            }
            CfrVariant::DcfrPlus => Step { pos: alpha(1.5), neg: 0.0, strat: gamma(4), clip: true, predictive: false },
            CfrVariant::PcfrPlus => Step { pos: 1.0, neg: 0.0, strat: gamma(2), clip: true, predictive: true },
            CfrVariant::PdcfrPlus => Step { pos: alpha(2.3), neg: 0.0, strat: gamma(5), clip: true, predictive: true },
        }
    }
}

/// One iteration's update rule: `R <- R * (R > 0 ? pos : neg) + r` (then `max(R, 0)` with
/// `clip`), `S <- S * strat + reach * sigma`; `predictive` regret-matches `R * pos + m`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Step {
    pub pos: f32,
    pub neg: f32,
    pub strat: f32,
    pub clip: bool,
    pub predictive: bool,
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
}

/// What `Game::solve_with` did.
#[derive(Clone, Copy, Debug)]
pub struct SolveReport {
    pub iterations: u32,
    /// Exploitability of the average strategies, % of the pot (exact best responses).
    pub exploitability_pct: f64,
    /// Seconds iterating and seconds measuring exploitability.
    pub iterate_secs: f64,
    pub check_secs: f64,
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
    pub(crate) aux: Option<Aux>,
    pub(crate) decisions: std::sync::atomic::AtomicU64,
    pub(crate) pruned: std::sync::atomic::AtomicU64,
    pub(crate) terminals: std::sync::atomic::AtomicU64,
}

impl Kernel {
    pub fn new(opts: KernelOptions) -> Kernel {
        Kernel { opts, ..Default::default() }
    }

    /// Pruning counters since the last call (then reset).
    pub fn take_stats(&self) -> KernelStats {
        use std::sync::atomic::Ordering::Relaxed;
        KernelStats { decisions: self.decisions.swap(0, Relaxed), pruned: self.pruned.swap(0, Relaxed), terminals: self.terminals.swap(0, Relaxed) }
    }

    /// Bytes held beyond the game's own storage (predictions).
    pub fn extra_bytes(&self) -> usize {
        fn go(a: &Aux) -> usize {
            a.pred.len() * 4 + a.kids.iter().map(go).sum::<usize>()
        }
        self.aux.as_ref().map_or(0, go)
    }
}

/// Per-node state beside the game tree (same shape): the predictions `m` of a decision
/// (action-major, like `regrets`), and the children.
#[derive(Default)]
pub(crate) struct Aux {
    pub pred: Vec<f32>,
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
    }

    #[test]
    fn dcfr_pf_restarts_at_powers_of_four() {
        // postflop-solver iteration it = t - 1; restart (gamma 0) at it = 0, 1, 4, 16, 64.
        let zero: Vec<u32> = (1..=80).filter(|&t| CfrVariant::DcfrPf.step(t).strat == 0.0).collect();
        assert_eq!(zero, vec![1, 2, 5, 17, 65]);
    }
}
