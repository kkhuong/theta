//! What each solver can do: one list, asked once before a solve by the kernels, by theta-study (before the tree is built) and by
//! theta-api. Plain data, no device. What depends on a spot's numbers (memory, 32-bit indices, a hand with almost no opponents left) or on
//! the machine is not here.

use crate::bunching::BunchingMethod;
use crate::kernel::{CfrVariant, KernelOptions};
use crate::multiway::{self, showdown::Kind, solver::Algorithm};
use crate::tree::Node;
use crate::Game;

/// Who solves. The first five take two players.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Solver {
    Cpu,
    MetalSubtree,
    MetalBreadth,
    /// Takes what the two Metal kernels take together: "the GPU", where it is not known yet which kernel runs.
    Cubecl,
    /// The CPU and the GPU on one solve. The CPU's half updates f32 rows and the compact storage's 8-bit river rows; a 16-bit decision keeps
    /// its sums packed, which its walk of the top tree would never add to.
    Split,
    /// The engine for two to four players.
    ManyCpu,
    /// Its GPU kernels (Metal and CubeCL, one plan).
    ManyGpu,
}

/// How a decision's numbers are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    F32,
    Sixteen,
    Compact,
    /// `compact_avg`.
    CompactSums,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Two(CfrVariant),
    Many(Algorithm),
}

/// What a hand's end is worth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payoff {
    Chips,
    Rake,
    /// Any tournament model (ICM, bounties, satellite, tournament ICM, FGS): a table to the engines.
    Tournament,
}

/// What a solve is made of. [`refusal`] takes it apart without `..`: a new field does not compile until it has an answer for every solver.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    pub players: usize,
    pub rows: Rows,
    /// Average strategies are kept (false: the last iterate, low memory).
    pub sums: bool,
    pub method: Method,
    pub prune: bool,
    /// Regrets kept whole from an iteration on.
    pub hold: bool,
    pub payoff: Payoff,
    pub bunching: Option<BunchingMethod>,
    pub locks: bool,
    /// Trust the read.
    pub trust: bool,
    /// Bonuses on actions (`Game::set_incentives`).
    pub bonus: bool,
    pub evaluator: Kind,
    /// Cards left out for their suit twins.
    pub reduced: bool,
}

/// Why not: `about` the part of the ask that is in the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reason {
    pub about: About,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    Players,
    Storage,
    Bunching,
    Method,
    Extras,
}

impl Ask {
    /// Two players, f32, DCFR, chips, nothing else.
    pub const PLAIN: Ask = Ask {
        players: 2,
        rows: Rows::F32,
        sums: true,
        method: Method::Two(CfrVariant::Dcfr),
        prune: false,
        hold: false,
        payoff: Payoff::Chips,
        bunching: None,
        locks: false,
        trust: false,
        bonus: false,
        evaluator: Kind::Fast,
        reduced: false,
    };

    pub fn of(game: &Game) -> Ask {
        fn walk(n: &Node, locks: &mut bool, bonus: &mut bool) {
            match n {
                _ if *locks && *bonus => {}
                Node::Action(a) => {
                    *locks |= crate::locks::is_locked(a);
                    *bonus |= a.incentives().is_some_and(|v| v.iter().any(|&x| x != 0.0));
                    a.children.iter().for_each(|c| walk(c, locks, bonus));
                }
                Node::Chance(c) => c.built_children().iter().for_each(|c| walk(c, locks, bonus)),
                _ => {}
            }
        }
        let (mut locks, mut bonus) = (false, false);
        walk(&game.root, &mut locks, &mut bonus);
        // (By name, without `..`: a new option does not compile until the list knows it.)
        let KernelOptions { variant, prune, last_iterate } = game.kernel_options();
        let rows = match (game.is_compressed(), game.is_compact(), game.has_compact_sums()) {
            (true, ..) => Rows::Sixteen,
            (_, true, false) => Rows::Compact,
            (_, true, true) => Rows::CompactSums,
            _ => Rows::F32,
        };
        Ask {
            players: 2,
            rows,
            sums: !(game.is_last_iterate() || last_iterate || rows == Rows::Compact),
            method: Method::Two(variant),
            prune: prune.is_some(),
            hold: game.regret_hold().is_some(),
            payoff: if game.payoff.is_some() { Payoff::Tournament } else if game.rake_fraction != 0.0 { Payoff::Rake } else { Payoff::Chips },
            bunching: game.bunching().map(|b| b.method),
            locks,
            trust: game.trust().is_some(),
            bonus,
            evaluator: Kind::Fast,
            // (A rainbow board leaves cards out too, dead-card rivers: no suit stands for another there.)
            reduced: game.is_isomorphic() && game.t.sym.contains(&true),
        }
    }

    pub fn of_many(game: &multiway::solver::Game) -> Ask {
        use multiway::tree::Node;
        fn locked(n: &Node) -> bool {
            match n {
                Node::Action(a) => a.lock.is_some() || a.children.iter().any(locked),
                Node::Chance(c) => c.children.iter().any(locked),
                Node::Terminal(_) => false,
            }
        }
        let ctx = &game.ctx;
        Ask {
            players: ctx.n,
            rows: if game.packed { Rows::Sixteen } else { Rows::F32 },
            sums: !game.last_iterate,
            method: Method::Many(game.algorithm),
            hold: game.hold_from.is_some(),
            payoff: if ctx.add_back.iter().any(|&x| x != 0.0) { Payoff::Tournament } else if game.rake.is_some() { Payoff::Rake } else { Payoff::Chips },
            bunching: ctx.bunching.is_some().then_some(BunchingMethod::Marginal),
            locks: locked(&game.root),
            evaluator: ctx.kind,
            reduced: game.is_reduced(),
            ..Ask::PLAIN
        }
    }
}

/// Why solver `on` cannot run `ask` (`None`: it can): the first reason there is. Asked once per solve.
pub fn refusal(ask: &Ask, on: Solver) -> Option<Reason> {
    refusals(ask, on).into_iter().next()
}

/// The reason that lies in the part `about`, whatever else is in the way: for a caller that treats the parts differently. (The first reason of all
/// can hide it: exact bunching on the split hid the variant until 2026-12-28.)
pub fn refusal_about(ask: &Ask, on: Solver, about: About) -> Option<String> {
    refusals(ask, on).into_iter().find(|r| r.about == about).map(|r| r.text)
}

/// Every reason, by rank.
fn refusals(ask: &Ask, on: Solver) -> Vec<Reason> {
    use {About as A, Algorithm as M, BunchingMethod as B, Solver as S};
    // (No payoff is refused anywhere: a new one does not compile until it is named here.)
    let Ask { players, rows, sums, method, prune, hold, payoff: Payoff::Chips | Payoff::Rake | Payoff::Tournament, bunching, locks, trust, bonus, evaluator, reduced } = *ask;
    let those = |rules: &[(bool, About, &str)]| rules.iter().filter(|r| r.0).map(|r| Reason { about: r.1, text: r.2.into() }).collect();
    let (f32s, sixteen, compact, with_sums) = match rows {
        Rows::F32 => (true, false, false, false),
        Rows::Sixteen => (false, true, false, false),
        Rows::Compact => (false, false, true, false),
        Rows::CompactSums => (false, false, true, true),
    };
    let (exact, separable) = match bunching {
        None | Some(B::Marginal) => (false, false),
        Some(B::Exact) => (true, false),
        Some(B::Separable) => (false, true),
    };
    let split = on == S::Split;
    match (method, on) {
        (Method::Two(v), S::Cpu) => those(&[
            (players != 2, A::Players, "this engine takes two players"),
            (sixteen && locks, A::Storage, NO_LOCKS_IN_16_BITS),
            (trust && !(f32s && sums), A::Storage, TRUST_NEEDS_SUMS),
            ((compact || !sums) && !v.clips_regrets(), A::Method, &format!("low_memory (and storage compact) needs a variant that keeps regrets at or above 0 (dcfr+, the default with low_memory; pcfr+, sapcfr+, ...), not {}", v.name())),
        ]),
        (Method::Two(v), S::MetalSubtree | S::MetalBreadth | S::Cubecl | S::Split) => those(&[
            (players != 2, A::Players, "this engine takes two players"),
            (locks && split, A::Extras, "node locks are not on the CPU+GPU split (device gpu runs them)"),
            (locks && sixteen, A::Storage, NO_LOCKS_IN_16_BITS),
            (with_sums, A::Storage, "storage compact_avg runs on the CPU only (no GPU kernel keeps its sums)"),
            (sixteen && exact, A::Storage, "storage 16bit with exact bunching runs on the CPU only"),
            (sixteen && split, A::Storage, "storage 16bit is not on the CPU+GPU split (device gpu runs it)"),
            (sixteen && on == S::MetalBreadth, A::Storage, "storage 16bit is not on the breadth-first kernel (the subtree kernel runs it)"),
            (separable, A::Bunching, "separable bunching is not on the GPU (methods \"marginal\" and \"exact\" are)"),
            (exact && split, A::Bunching, "exact bunching is not on the CPU+GPU split (device gpu runs it)"),
            (exact && on == S::MetalSubtree, A::Bunching, "exact bunching is not on the subtree kernel"),
            (trust, A::Extras, "trust the read runs on the CPU only"),
            (bonus, A::Extras, "bonuses on actions (incentives, set_incentives_node) run on the CPU only"),
            (hold, A::Method, HOLD),
            // DCFR under any averaging weight (the kernels take the sums' factor as a number, `averaging.rs`), or DCFR+ for the last iterate.
            (prune || if sums { v.averaging().is_none() } else { v != CfrVariant::DcfrPlus }, A::Method, &format!(
                "the GPU runs dcfr, dcfr-g3 and dcfr-g4, and dcfr+ with low_memory or storage compact, none with pruning: cfr_variant {}{} runs on the CPU here", v.name(), if prune { " with pruning" } else { "" })),
            // (No sums beside such rows since 2026-12-24: the kernels read and write both. theta-study never asks for it.)
            (sixteen && !sums, A::Storage, "the last iterate of storage 16bit runs on the CPU only (its rows hold no sums)"),
        ]),
        (Method::Many(a), S::ManyCpu) => those(&[
            (!(2..=4).contains(&players), A::Players, "this engine takes two to four players"),
            (a == M::Mccfr && !f32s, A::Storage, "MCCFR needs f32 storage: set \"compress\": false and a larger memory_limit_mb"),
            (a == M::Mccfr && !sums, A::Storage, "low_memory needs a full-width algorithm (not mccfr)"),
            (a == M::Mccfr && bunching.is_some(), A::Bunching, "MCCFR does not model bunching: use a full-width algorithm (dcfr)"),
            (a == M::Mccfr && reduced, A::Method, "MCCFR needs a tree without suit isomorphism"),
        ]),
        (Method::Many(a), S::ManyGpu) => those(&[
            (players != 3, A::Players, &format!("{players} players: the 3-way GPU kernel has 3 (2 and 4 run on the CPU)")),
            (evaluator != Kind::Fast, A::Extras, &format!("evaluator {evaluator:?} runs on the CPU")),
            (match a {
                M::Dcfr | M::DcfrG3 | M::DcfrG4 | M::DcfrPf | M::CfrPlus | M::Linear | M::Vanilla | M::DcfrPlus => false,
                M::Mccfr | M::PcfrPlus | M::SapcfrPlus | M::ApcfrPlus | M::ApdcfrPlus => true,
            }, A::Method, &format!("algorithm {} runs on the CPU (the 3-way GPU kernel has the non-predictive schedules)", a.name())),
            (hold, A::Method, HOLD),
        ]),
        (Method::Two(_), S::ManyCpu | S::ManyGpu) | (Method::Many(_), _) => those(&[(true, A::Method, "the schedule of the other engine")]),
    }
}

pub(crate) const NO_LOCKS_IN_16_BITS: &str = "storage 16bit cannot be nodelocked: solve the spot again with storage \"f32\" (raise memory_mb if it does not fit), \
    or with low_memory or storage \"compact_avg\", which take no more memory than 16bit";
pub(crate) const TRUST_NEEDS_SUMS: &str = "trust the read needs the average strategies in f32: solve the spot again with storage \"f32\" and without low_memory \
    (raise memory_mb if it does not fit)";
const HOLD: &str = "regrets kept whole from an iteration on (set_regret_hold, hold_from) run on the CPU only";

/// What of `ask` no test has solved right on a suit-reduced tree, in words; `None`: all of it is tested. Such a solve takes the reduced tree all
/// the same and its answer says so (the owner, 2026-12-27).
///
/// Two players: `support_tests::features_solve_together_on_reduced_trees` solves every combination on the CPU, and
/// `features_solve_together_on_every_gpu_kernel` on the kernels of the machine it runs on.
/// Two to four players by their engine: theta-api `multiway_twin_check.rs` goes through all of it with twins that play alike; twins set apart
/// it measures for each number of players and storage, not for every combination. A new variant, schedule or evaluator does not compile until it is
/// named here, and named tested it is.
pub fn untested(ask: &Ask) -> Option<String> {
    use {Algorithm as M, CfrVariant as V};
    let algorithm = match ask.method {
        Method::Many(a) => a,
        Method::Two(V::Dcfr | V::DcfrG3 | V::DcfrG4 | V::DcfrPf | V::Linear | V::DcfrPlus | V::PcfrPlus | V::PdcfrPlus | V::SapcfrPlus | V::ApcfrPlus | V::ApdcfrPlus | V::SapdcfrPlus | V::IroPrmPlus) => return None,
        // (Offered nowhere: theta-study refuses it.)
        Method::Two(V::IregPrmPlus) => return Some("cfr_variant ireg-prm+".into()),
    };
    if !(2..=4).contains(&ask.players) {
        return Some(format!("{} players", ask.players));
    }
    match (ask.evaluator, algorithm) {
        // The two that judge the fast one: they get the whole tree.
        (Kind::General, _) => Some("evaluator \"general\"".into()),
        (Kind::Brute, _) => Some("evaluator \"brute\"".into()),
        (Kind::Fast, M::Mccfr) => Some("mccfr".into()),
        (Kind::Fast, M::Dcfr | M::DcfrG3 | M::DcfrG4 | M::DcfrPf | M::CfrPlus | M::Linear | M::Vanilla | M::PcfrPlus | M::DcfrPlus | M::SapcfrPlus | M::ApcfrPlus | M::ApdcfrPlus) => None,
    }
}

/// Whether `ask` gets to its answer very slowly, on the full tree as on the reduced one: linear averaging with pruning (turns, 2026-12-28: after
/// 6,000 iterations 3.2 % of the pot, without pruning 0.014 %). The trusted read has a walk of its own, without pruning.
pub fn slow(ask: &Ask) -> bool {
    ask.method == Method::Two(CfrVariant::Linear) && ask.prune && !ask.trust
}

/// What an answer for two players says of the mix of options it was solved with (`None`: nothing).
pub fn note(ask: &Ask) -> Option<String> {
    if slow(ask) {
        return Some("cfr_variant linear with prune converges very slowly, on any board: solve with prune off".into());
    }
    let what = untested(ask).filter(|_| ask.reduced)?;
    Some(format!("matching suits were solved once, which has not been tested together with {what}"))
}

/// Whether `on` solves a suit-reduced tree as it is (false: it writes every suit out first).
pub fn keeps_reduced(bunching: Option<BunchingMethod>, on: Solver) -> bool {
    // (Exact bunching's weights are read per dealt board; the split's top walk sums a deal's children without left-out cards.)
    matches!(on, Solver::Cpu | Solver::ManyCpu) || on != Solver::Split && bunching != Some(BunchingMethod::Exact)
}
