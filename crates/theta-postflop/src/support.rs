//! What each solver can do: one list, asked once before a solve by the kernels, by theta-study (before the tree is built) and by
//! theta-api. Plain data, no device. What depends on a spot's numbers (memory, 32-bit indices, a hand with almost no opponents left) or on
//! the machine is not here.

use crate::bunching::BunchingMethod;
use crate::kernel::CfrVariant;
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
        let o = game.kernel_options();
        let rows = match (game.is_compressed(), game.is_compact(), game.has_compact_sums()) {
            (true, ..) => Rows::Sixteen,
            (_, true, false) => Rows::Compact,
            (_, true, true) => Rows::CompactSums,
            _ => Rows::F32,
        };
        Ask {
            players: 2,
            rows,
            sums: !(game.is_last_iterate() || o.last_iterate || rows == Rows::Compact),
            method: Method::Two(o.variant),
            prune: o.prune.is_some(),
            hold: game.regret_hold().is_some(),
            payoff: if game.payoff.is_some() { Payoff::Tournament } else if game.rake_fraction != 0.0 { Payoff::Rake } else { Payoff::Chips },
            bunching: game.bunching().map(|b| b.method),
            locks,
            trust: game.trust().is_some(),
            bonus,
            evaluator: Kind::Fast,
            reduced: game.is_isomorphic(),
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

/// Why solver `on` cannot run `ask` (`None`: it can). Asked once per solve.
pub fn refusal(ask: &Ask, on: Solver) -> Option<Reason> {
    use {About as A, BunchingMethod as B, Rows as R, Solver as S};
    // (No payoff is refused anywhere: a new one does not compile until it is named here.)
    let Ask { players, rows, sums, method, prune, hold, payoff: Payoff::Chips | Payoff::Rake | Payoff::Tournament, bunching, locks, trust, bonus, evaluator, reduced } = *ask;
    let no = |about, text: &str| Some(Reason { about, text: text.into() });
    let two = !matches!(on, S::ManyCpu | S::ManyGpu);
    let split = on == S::Split;
    match method {
        Method::Two(_) if two && players == 2 => {}
        Method::Many(_) if on == S::ManyCpu && (2..=4).contains(&players) || on == S::ManyGpu && players == 3 => {}
        Method::Many(_) if on == S::ManyGpu => return no(A::Players, &format!("{players} players: the 3-way GPU kernel has 3 (2 and 4 run on the CPU)")),
        _ => return no(A::Players, &format!("{players} players: 2, or 3 and 4 by the engine for more")),
    }
    // Both engines, the CPU too.
    if rows == R::Sixteen && two && locks && !split {
        return no(A::Storage, NO_LOCKS_IN_16_BITS);
    }
    match (method, on) {
        (Method::Two(v), S::Cpu) => {
            if trust && (rows != R::F32 || !sums) {
                return no(A::Storage, TRUST_NEEDS_SUMS);
            }
            if (rows == R::Compact || rows == R::CompactSums || !sums) && !v.clips_regrets() {
                return no(A::Method, &format!("low_memory (and storage compact) needs a variant that keeps regrets at or above 0 (dcfr+, the default with low_memory; pcfr+, sapcfr+, ...), not {}", v.name()));
            }
            None
        }
        (Method::Two(v), _) => {
            if locks && split {
                return no(A::Extras, "node locks are not on the CPU+GPU split (device gpu runs them)");
            }
            if rows == R::CompactSums {
                return no(A::Storage, "storage compact_avg runs on the CPU only (no GPU kernel keeps its sums)");
            }
            if rows == R::Sixteen && bunching == Some(B::Exact) {
                return no(A::Storage, "storage 16bit with exact bunching runs on the CPU only");
            }
            if rows == R::Sixteen && split {
                return no(A::Storage, "storage 16bit is not on the CPU+GPU split (device gpu runs it)");
            }
            if rows == R::Sixteen && on == S::MetalBreadth {
                return no(A::Storage, "storage 16bit is not on the breadth-first kernel (the subtree kernel runs it)");
            }
            match bunching {
                Some(B::Separable) => return no(A::Bunching, "separable bunching is not on the GPU (methods \"marginal\" and \"exact\" are)"),
                Some(B::Exact) if split => return no(A::Bunching, "exact bunching is not on the CPU+GPU split (device gpu runs it)"),
                Some(B::Exact) if on == S::MetalSubtree => return no(A::Bunching, "exact bunching is not on the subtree kernel"),
                None | Some(B::Marginal | B::Exact) => {}
            }
            if trust {
                return no(A::Extras, "trust the read runs on the CPU only");
            }
            if bonus {
                return no(A::Extras, "bonuses on actions (incentives, set_incentives_node) run on the CPU only");
            }
            if hold {
                return no(A::Method, HOLD);
            }
            // DCFR under any averaging weight (the kernels take the sums' factor as a number, `averaging.rs`), or DCFR+ for the last iterate.
            if prune || if sums { v.averaging().is_none() } else { v != CfrVariant::DcfrPlus } {
                let (what, pruning) = (v.name(), if prune { " with pruning" } else { "" });
                return no(A::Method, &format!("the GPU runs dcfr, dcfr-g3 and dcfr-g4, and dcfr+ with low_memory or storage compact, none with pruning: cfr_variant {what}{pruning} runs on the CPU here"));
            }
            // (No sums beside such rows since 2026-12-24: the kernels read and write both. theta-study never asks for it.)
            (rows == R::Sixteen && !sums).then(|| Reason { about: A::Storage, text: "the last iterate of storage 16bit runs on the CPU only (its rows hold no sums)".into() })
        }
        (Method::Many(Algorithm::Mccfr), S::ManyCpu) => {
            if rows != R::F32 {
                return no(A::Storage, "MCCFR needs f32 storage: set \"compress\": false and a larger memory_limit_mb");
            }
            if !sums {
                return no(A::Storage, "low_memory needs a full-width algorithm (not mccfr)");
            }
            if bunching.is_some() {
                return no(A::Bunching, "MCCFR does not model bunching: use a full-width algorithm (dcfr)");
            }
            if reduced { no(A::Method, "MCCFR needs a tree without suit isomorphism") } else { None }
        }
        (Method::Many(_), S::ManyCpu) => None,
        (Method::Many(a), _) => {
            use Algorithm as M;
            if evaluator != Kind::Fast {
                return no(A::Extras, &format!("evaluator {evaluator:?} runs on the CPU"));
            }
            match a {
                M::Dcfr | M::DcfrG3 | M::DcfrG4 | M::DcfrPf | M::CfrPlus | M::Linear | M::Vanilla | M::DcfrPlus => {}
                M::Mccfr | M::PcfrPlus | M::SapcfrPlus | M::ApcfrPlus | M::ApdcfrPlus => {
                    return no(A::Method, &format!("algorithm {} runs on the CPU (the 3-way GPU kernel has the non-predictive schedules)", a.name()));
                }
            }
            if hold { no(A::Method, HOLD) } else { None }
        }
    }
}

pub(crate) const NO_LOCKS_IN_16_BITS: &str = "storage 16bit cannot be nodelocked: solve the spot again with storage \"f32\" (raise memory_mb if it does not fit), \
    or with low_memory or storage \"compact_avg\", which take no more memory than 16bit";
pub(crate) const TRUST_NEEDS_SUMS: &str = "trust the read needs the average strategies in f32: solve the spot again with storage \"f32\" and without low_memory \
    (raise memory_mb if it does not fit)";
const HOLD: &str = "regrets kept whole from an iteration on (set_regret_hold, hold_from) run on the CPU only";

/// What of `ask` no test has solved on a suit-reduced tree, in words; `None`: all of it.
///
/// Two to four players: **everything this passes is solved by a test** (theta-api `multiway_twin_check.rs` goes through all of it with twins that
/// play alike; twins set apart it measures for each number of players and storage, not for every combination). A new schedule or evaluator does
/// not compile until it is named here, and named tested it is.
pub fn untested(ask: &Ask) -> Option<String> {
    use Algorithm as M;
    let Method::Many(algorithm) = ask.method else { return None };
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

/// Whether `on` solves a suit-reduced tree as it is (false: it writes every suit out first).
pub fn keeps_reduced(bunching: Option<BunchingMethod>, on: Solver) -> bool {
    // (Exact bunching's weights are read per dealt board; the split's top walk sums a deal's children without left-out cards.)
    matches!(on, Solver::Cpu | Solver::ManyCpu) || on != Solver::Split && bunching != Some(BunchingMethod::Exact)
}
