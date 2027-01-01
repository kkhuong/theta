//! 2-way: random spots, the engine's options, the checks.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::super::checks::Rng;
use super::super::game::{RNode, RefGame, Utility};
use super::super::solve::{
    best_response, ev, exploitability, node_values, Profile, Solver, Variant,
};
use super::gen;
use super::model::{icm, Folded, FoldedRange, Method};
use super::Report;
use crate::bunching::{Bunching, BunchingMethod, Counting};
use crate::kernel::{CfrVariant, KernelOptions, Pruning};
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::{build_compact_with, CompactLevers, Node, StreetCaps, StreetSizes, TreeConfig};
use crate::Game;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Storage {
    F32,
    Bits16,
    /// No strategy sums: the last iterate.
    LowMemory,
    /// 8-bit river rows, the last iterate; the levers on or off.
    Compact(bool),
    /// 8-bit river rows with 16-bit sums.
    CompactAvg,
}

#[derive(Clone, Debug)]
pub enum Money {
    Chips,
    /// ICM: stacks behind, the others' stacks, the prizes, and a bounty on each player's head (paid when the other
    /// player busts him; 0 = none).
    Icm {
        start: [f64; 2],
        others: Vec<f64>,
        payouts: Vec<f64>,
        bounty: [f64; 2],
    },
}

/// What a nodelock does with the hands it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LockKind {
    /// Everything on the first action (a fold facing a bet, else a check): lines nobody reaches.
    First,
    /// Everything on the last action (the biggest bet, or the call).
    Last,
    /// A random mix.
    Mixed,
    /// A random pure action per hand.
    Pure,
}

#[derive(Clone, Copy, Debug)]
pub struct LockSpec {
    /// Set after this many iterations; removed after `until`.
    pub at: u32,
    pub until: Option<u32>,
    /// Which decision (index into the full tree's decisions, modulo their number); 0 = the first.
    pub node: usize,
    pub kind: LockKind,
    /// Only about half the hands.
    pub partial: bool,
    pub seed: u64,
}

#[derive(Clone, Debug)]
pub struct Spec2 {
    pub seed: u64,
    pub board_kind: &'static str,
    pub cfg: TreeConfig,
    pub ranges: [Vec<(u8, u8, f32)>; 2],
    /// (fraction, cap, folds raked too).
    pub rake: Option<(f64, f64, bool)>,
    pub money: Money,
    pub folded: Option<(Vec<FoldedRange>, Method, usize)>,
    pub iso: bool,
    pub storage: Storage,
    pub variant: CfrVariant,
    pub prune: bool,
    pub fast_iso: bool,
    pub locks: Vec<LockSpec>,
    pub iterations: u32,
    /// Iterations after which one step is compared with the reference's.
    pub steps: Vec<u32>,
    pub extra: Extra,
}

/// One further check per spot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extra {
    None,
    /// Save, reload into a fresh game, compare every bit and go on solving both.
    Save,
    /// The same solve on 4 threads.
    Threads,
    /// `expand_isomorphic`: the same answers from the full tree.
    Expand,
    /// The same spot solved with the other isomorphism setting.
    IsoTwin,
    /// `set_compression` on a solved game.
    Compress,
    /// `install_exploitative` / `install_best_response` reach the best-response value.
    BestResponse,
    /// Solve on until the exploitability is small, and compare the value with the reference's own solve.
    Converge,
}

fn street_sizes(r: &mut Rng, small: bool) -> StreetSizes {
    let bets: &[&[f64]] = &[
        &[50.0],
        &[33.0, 100.0],
        &[75.0],
        &[150.0],
        &[],
        &[10.0],
        &[25.0, 66.0, 125.0],
        &[0.0],
        &[300.0],
    ];
    let small_bets: &[&[f64]] = &[&[50.0], &[100.0], &[], &[75.0]];
    let raises: &[&[f64]] = &[&[], &[60.0], &[100.0], &[5.0], &[50.0, 120.0]];
    StreetSizes {
        bet: r.pick(if small { small_bets } else { bets }).to_vec(),
        raise: if small && r.chance(0.6) {
            vec![]
        } else {
            r.pick(raises).to_vec()
        },
        reraise: if r.chance(0.2) {
            r.pick(&[
                vec![vec![50.0]],
                vec![vec![]],
                vec![vec![40.0], vec![100.0]],
            ])
            .clone()
        } else {
            vec![]
        },
        donk: match r.below(5) {
            0 => Some(vec![]),
            1 => Some(vec![25.0]),
            _ => None,
        },
        allin: r.chance(if small { 0.3 } else { 0.45 }),
    }
}

/// Take menus away until the tree is small enough for the reference (which walks every deal through every node).
fn trim(cfg: &mut TreeConfig, r: &mut Rng) {
    let limit = [10000, 900, 60][cfg.board.len() - 3];
    let hands = [vec![], vec![]];
    loop {
        let c = crate::tree::Builder::new(cfg, &hands).count();
        if c.action.iter().sum::<u64>() <= limit {
            return;
        }
        let m = &mut cfg.sizes[r.below(2)][r.below(3)];
        match r.below(5) {
            0 => m.allin = false,
            1 => {
                m.bet.pop();
            }
            2 => {
                m.raise.pop();
            }
            3 => {
                m.reraise.pop();
            }
            _ => cfg.cap = cfg.cap.saturating_sub(1).max(1),
        }
    }
}

/// Groups of `k` counted exactly, or (0) sampled deals.
pub(super) fn counting(k: usize) -> Counting {
    if k == 0 { Counting::Sampled(gen::SAMPLES) } else { Counting::Groups(k) }
}

/// The folded ranges as the engine takes them.
pub(super) fn engine_ranges(f: &[FoldedRange]) -> Vec<Range> {
    f.iter()
        .map(|f| {
            let mut v = vec![0.0f32; 1326];
            for &(a, b, w) in f {
                v[crate::cards::combo_index(a, b)] = w as f32;
            }
            Range(v)
        })
        .collect()
}

/// The reference's weights: the folded hands listed, or for sampled deals the engine's own.
pub(super) fn listed(f: &[FoldedRange], board: &[u8], group: usize, method: BunchingMethod) -> Rc<Folded> {
    if group > 0 {
        return Rc::new(Folded::new(f, board, group));
    }
    match Bunching::build(&engine_ranges(f), board, method, counting(0)) {
        Ok(b) => Rc::new(Folded::given(board, Box::new(move |m| b.rho_mask(m)))),
        // The game refuses the same ranges.
        Err(_) => Rc::new(Folded::given(board, Box::new(|_| 1.0))),
    }
}

impl Spec2 {
    /// `random`, or from seed `gen::EDGE` on an edge case.
    pub fn random(seed: u64) -> Spec2 {
        if seed >= gen::EDGE {
            return Spec2::edge(seed);
        }
        Spec2::plain(seed)
    }

    /// A random spot pushed to one of `gen::EDGE_NAMES`.
    fn edge(seed: u64) -> Spec2 {
        let mut s = Spec2::plain(seed);
        let mut r = gen::rng(seed, 40);
        let r = &mut r;
        // The heavier averages, which the plain spots leave out (their seeds are older).
        if s.variant == CfrVariant::Dcfr {
            s.variant = *r.pick(&[CfrVariant::Dcfr, CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4]);
        }
        let folded = |r: &mut Rng, board: &[u8], n: usize, classes: usize| -> Vec<FoldedRange> {
            (0..n).map(|_| { let k = 1 + r.below(classes); gen::folded_of(r, &board[..3], k) }).collect()
        };
        match seed % gen::EDGES {
            0 => {
                let (n, group) = (3 + r.below(5), 1 + r.below(3));
                let method = *r.pick(&[Method::Exact, Method::Separable, Method::Marginal]);
                s.folded = Some((folded(r, &s.cfg.board, n, if group == 3 { 2 } else { 6 }), method, group));
            }
            1 => {
                let n = 4 + r.below(4);
                let method = *r.pick(&[Method::Separable, Method::Marginal]);
                s.folded = Some((folded(r, &s.cfg.board, n, 6), method, 0));
            }
            2 => s.flop(r),
            3 => {
                let e = s.cfg.eff_stack;
                let start = *r.pick(&[[e, e * 50.0], [e * 50.0, e], [e, e], [e * 2.0, e * 100.0]]);
                let others = r.pick(&[vec![], vec![e * 0.01], vec![e * 1000.0], vec![e * 0.01, e * 200.0, e], vec![0.0]]).clone();
                let payouts = r.pick(&[vec![100.0], vec![30.0; 3], vec![50.0, 0.0], vec![50.0, 30.0, 0.0, 0.0], vec![90.0, 70.0, 50.0, 30.0, 20.0, 10.0, 5.0, 5.0], vec![0.0, 0.0]]).clone();
                let bounty = *r.pick(&[[0.0; 2], [0.0, 1000.0], [25.0, 25.0]]);
                s.money = Money::Icm { start, others, payouts, bounty };
                s.folded = None;
            }
            4 => {
                let (v, kind) = gen::odd_ranges(r, &mut s.cfg.board, 2);
                let mut v = v.into_iter();
                (s.ranges, s.board_kind) = ([v.next().unwrap(), v.next().unwrap()], kind);
                s.folded = None;
            }
            5 => {
                s.iterations = r.below(2) as u32;
                s.steps = if s.iterations == 1 { vec![0] } else { vec![] };
                s.locks.clear();
                s.extra = *r.pick(&[Extra::Save, Extra::Save, Extra::Threads, Extra::Expand, Extra::IsoTwin, Extra::None]);
            }
            _ => {
                if r.chance(0.25) {
                    s.flop(r);
                } else {
                    s.cfg.board = gen::board(r, 4).0;
                }
                s.ranges = [0, 1].map(|_| { let n = 1 + r.below(8); gen::range(r, &s.cfg.board, n, true, s.cfg.board.len() == 4) });
                for p in 0..2 {
                    for st in 0..3 {
                        s.cfg.sizes[p][st] = street_sizes(r, true);
                    }
                }
                trim(&mut s.cfg, r);
                (s.iso, s.fast_iso, s.prune, s.locks) = (true, false, false, vec![]);
                s.iterations = *r.pick(&[300, 1000]);
                s.steps = vec![s.iterations - 1];
                s.extra = *r.pick(&[Extra::None, Extra::Expand, Extra::Save]);
                if s.folded.is_some() || r.chance(0.3) {
                    let n = 1 + r.below(7);
                    let method = *r.pick(&[Method::Exact, Method::Separable, Method::Marginal]);
                    s.folded = Some((folded(r, &s.cfg.board, n, 6), method, 1));
                }
            }
        }
        s
    }

    /// A flop with bets on every street the size allows, 0.1 to 15 pots behind, one to three classes or combos a range.
    fn flop(&mut self, r: &mut Rng) {
        (self.cfg.board, self.board_kind) = gen::board(r, 3);
        let symmetric = r.chance(0.6);
        self.ranges = [0, 1].map(|_| { let n = 1 + r.below(3); gen::range(r, &self.cfg.board, n, symmetric, false) });
        self.cfg.pot = 100.0;
        self.cfg.eff_stack = *r.pick(&[10.0, 50.0, 100.0, 300.0, 700.0, 1500.0]);
        self.cfg.chip_unit = 0.01;
        self.cfg.caps = Default::default();
        self.cfg.cap = 1 + r.below(2) as u32;
        for p in 0..2 {
            self.cfg.sizes[p] = [street_sizes(r, true), Default::default(), Default::default()];
        }
        if r.chance(0.3) {
            self.cfg.sizes[r.below(2)][1] = street_sizes(r, true);
        }
        trim(&mut self.cfg, r);
        self.money = Money::Chips;
        self.folded = None;
        self.locks.clear();
        self.iterations = *r.pick(&[3, 12]);
        self.steps = vec![self.iterations - 1];
    }

    fn plain(seed: u64) -> Spec2 {
        let mut r = gen::rng(seed, 2);
        let len = match r.below(100) {
            0..=1 => 3,
            2..=21 => 4,
            _ => 5,
        };
        let (board, board_kind) = gen::board(&mut r, len);
        let symmetric = r.chance(if len == 5 { 0.2 } else { 0.7 });
        let sizes: &[usize] = match len {
            5 => &[1, 2, 4, 6, 9, 14],
            4 => &[1, 2, 4, 6],
            _ => &[1, 2, 3],
        };
        let mut ranges = [0, 1].map(|_| {
            let n = *r.pick(sizes);
            gen::range(&mut r, &board, n, symmetric, len > 3)
        });
        if r.chance(0.08) {
            ranges[1] = ranges[0].clone();
        }
        let (pot, stack) = *r.pick(&[
            (100.0, 250.0),
            (60.0, 90.0),
            (37.0, 500.0),
            (200.0, 110.0),
            (4.0, 13.0),
            (1000.0, 60.0),
            (55.0, 55.0),
            (6.5, 20.25),
            (4400.0, 3000.0),
            (100.0, 3.0),
        ]);
        let mut cfg = TreeConfig {
            board,
            pot,
            eff_stack: stack,
            cap: r.below(5) as u32,
            ..Default::default()
        };
        if len < 5 {
            cfg.cap = cfg.cap.min(2);
        }
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st] = street_sizes(&mut r, len < 5);
                if len == 3 && st > 0 {
                    cfg.sizes[p][st] = StreetSizes::default();
                }
            }
        }
        if pot < 10.0 || r.chance(0.1) {
            cfg.chip_unit = 0.01;
        }
        if r.chance(0.3) {
            cfg.allin_threshold = *r.pick(&[0.1, 0.2, 0.67]);
        }
        if r.chance(0.3) {
            cfg.allin_commit = *r.pick(&[[0.65, 0.65, 0.5], [0.0, 0.3, 0.3], [0.9, 0.9, 0.9]]);
        }
        if r.chance(0.2) {
            cfg.caps = StreetCaps {
                max_bet: r.chance(0.5).then_some((pot * 0.8f64).round()),
                max_bet_total: r.chance(0.3).then_some((pot * 1.7f64).round()),
                max_raises: r.chance(0.5).then(|| r.below(3) as u32),
                bet_increment: r.chance(0.3).then_some(5.0),
                min_bet: r.chance(0.5).then_some(1.5),
            };
        }
        let rake = r.chance(0.3).then(|| {
            (
                *r.pick(&[0.05, 0.03, 0.1]),
                *r.pick(&[1e9, pot * 0.06, pot * 0.01, 0.0]),
                r.chance(0.7),
            )
        });
        trim(&mut cfg, &mut r);
        let money = if r.chance(0.3) {
            let start = [
                stack * (1.0 + r.below(3) as f64 * 0.5),
                stack * (1.0 + r.below(2) as f64),
            ];
            let others: Vec<f64> = (0..r.below(5))
                .map(|_| stack * *r.pick(&[0.1, 0.5, 1.0, 3.0]))
                .collect();
            let payouts = r
                .pick(&[
                    vec![50.0, 30.0, 20.0],
                    vec![100.0],
                    vec![40.0, 40.0],
                    vec![400.0, 250.0, 160.0, 100.0, 60.0],
                ])
                .clone();
            let bounty = if r.chance(0.4) {
                [r.below(3) as f64 * 15.0, r.below(3) as f64 * 15.0]
            } else {
                [0.0; 2]
            };
            Money::Icm {
                start,
                others,
                payouts,
                bounty,
            }
        } else {
            Money::Chips
        };
        // A suit-symmetric folding range (the engine refuses others) on any ranges.
        let folded = r.chance(0.12).then(|| {
            let n = 1 + r.below(if len == 5 { 2 } else { 1 });
            let method = *r.pick(&[Method::Exact, Method::Separable, Method::Marginal]);
            let ranges = (0..n)
                .map(|_| gen::folded(&mut r, &cfg.board[..3]))
                .collect();
            (ranges, method, 1 + r.below(2))
        });
        let storage = match r.below(20) {
            0..=10 => Storage::F32,
            11..=14 => Storage::Bits16,
            15..=16 => Storage::LowMemory,
            17..=18 => Storage::Compact(r.chance(0.7)),
            _ => Storage::CompactAvg,
        };
        let variant = if r.chance(0.6) {
            *r.pick(&[
                CfrVariant::Dcfr,
                CfrVariant::Dcfr,
                CfrVariant::Dcfr,
                CfrVariant::Linear,
                CfrVariant::DcfrPlus,
            ])
        } else {
            *r.pick(&crate::support::variants(crate::support::Solver::Cpu).collect::<Vec<_>>())
        };
        let iterations = match len {
            5 => *r.pick(&[3, 20, 60, 200]),
            4 => *r.pick(&[3, 12, 40]),
            _ => 4,
        };
        let locks = if r.chance(0.35) {
            (0..1 + r.below(3))
                .map(|_| {
                    let at = if r.chance(0.5) {
                        0
                    } else {
                        r.below(iterations as usize) as u32
                    };
                    LockSpec {
                        at,
                        until: r
                            .chance(0.2)
                            .then(|| at + 1 + r.below(iterations as usize) as u32),
                        node: if r.chance(0.4) { 0 } else { r.below(1 << 20) },
                        kind: *r.pick(&[
                            LockKind::First,
                            LockKind::Last,
                            LockKind::Mixed,
                            LockKind::Pure,
                        ]),
                        partial: r.chance(0.35),
                        seed: r.next(),
                    }
                })
                .collect()
        } else {
            vec![]
        };
        let steps = if len == 5 {
            vec![0, 1, iterations / 2, iterations - 1]
        } else {
            vec![iterations - 1]
        };
        let extra = *r.pick(&[
            Extra::Save,
            Extra::Threads,
            Extra::Expand,
            Extra::IsoTwin,
            Extra::Compress,
            Extra::BestResponse,
            Extra::Converge,
            Extra::Converge,
        ]);
        Spec2 {
            seed,
            board_kind,
            cfg,
            ranges,
            rake,
            money,
            folded,
            iso: r.chance(0.6),
            storage,
            variant,
            prune: r.chance(0.12),
            fast_iso: r.chance(0.08),
            locks,
            iterations,
            steps,
            extra,
        }
    }

    pub fn text(&self) -> String {
        let folded = self.folded.as_ref().map(|(f, m, g)| {
            format!(
                "{} folded ({:?} combos), {m:?}, groups of {g}",
                f.len(),
                f.iter().map(Vec::len).collect::<Vec<_>>()
            )
        });
        format!(
            "2-way seed {}: {} ({}) pot {} stack {} cap {} threshold {} commit {:?} unit {} caps {:?}\n  OOP {}\n  IP  {}\n  OOP menu {:?}\n  IP menu {:?}\n  rake {:?} money {:?} bunching {folded:?}\n  iso {} fast_iso {} {:?} {} prune {} iterations {} steps {:?} extra {:?}\n  locks {:?}",
            self.seed,
            gen::board_text(&self.cfg.board),
            self.board_kind,
            self.cfg.pot,
            self.cfg.eff_stack,
            self.cfg.cap,
            self.cfg.allin_threshold,
            self.cfg.allin_commit,
            self.cfg.chip_unit,
            self.cfg.caps,
            gen::text(&self.ranges[0]),
            gen::text(&self.ranges[1]),
            &self.cfg.sizes[0][self.cfg.board.len() - 3..],
            &self.cfg.sizes[1][self.cfg.board.len() - 3..],
            self.rake,
            self.money,
            self.iso,
            self.fast_iso,
            self.storage,
            self.variant.name(),
            self.prune,
            self.iterations,
            self.steps,
            self.extra,
            self.locks,
        )
    }

    /// Whether the two ranges can be dealt together on the board.
    pub(super) fn has_deal(&self) -> [bool; 3] {
        let live: Vec<Vec<(u8, u8)>> = self
            .ranges
            .iter()
            .map(|r| {
                r.iter()
                    .filter(|h| {
                        h.2 > 0.0
                            && !self.cfg.board.contains(&h.0)
                            && !self.cfg.board.contains(&h.1)
                    })
                    .map(|h| (h.0, h.1))
                    .collect()
            })
            .collect();
        let pair = live[0].iter().any(|a| {
            live[1]
                .iter()
                .any(|b| a.0 != b.0 && a.0 != b.1 && a.1 != b.0 && a.1 != b.1)
        });
        [!live[0].is_empty(), !live[1].is_empty(), pair]
    }

    /// Whether the folded hands, as the reference counts them, weight every pair of live hands 0.
    fn folded_leave_no_deal(&self) -> bool {
        let (Some(b), Some((_, method, _))) = (self.brute(), &self.folded) else {
            return false;
        };
        let board = self.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
        let live = [0, 1].map(|p| {
            let cards = self.ranges[p].iter().filter(|h| h.2 > 0.0);
            let cards = cards.map(|h| 1u64 << h.0 | 1 << h.1);
            cards.filter(|m| m & board == 0).collect::<Vec<_>>()
        });
        !live[0].iter().any(|x| {
            live[1].iter().any(|y| {
                x & y == 0
                    && match method {
                        Method::Exact => b.rho(board | x | y) > 0.0,
                        _ => b.rho(board | x) > 0.0 && b.rho(board | y) > 0.0,
                    }
            })
        })
    }

    /// The engine's game (not solved).
    pub fn game(&self, iso: bool) -> Result<Game, Error> {
        self.game_with(iso, crate::dead_rivers::on_cpu())
    }

    /// `game` with its dead-card rivers merged or not (`dead`; only a tree reduced by suits merges).
    fn game_with(&self, iso: bool, dead: bool) -> Result<Game, Error> {
        let ranges = [0, 1].map(|p| Range(gen::weights(&self.ranges[p])));
        let opts = BuildOptions {
            compressed: self.storage == Storage::Bits16,
            isomorphic: iso,
        };
        let build = || Game::with_dead_rivers(self.cfg.clone(), [&ranges[0], &ranges[1]], opts, dead);
        let mut g = match self.storage {
            Storage::Compact(on) => build_compact_with(
                if on {
                    CompactLevers::ON
                } else {
                    CompactLevers::OFF
                },
                build,
            )?,
            Storage::CompactAvg => build_compact_with(CompactLevers::OFF, build)?,
            _ => build()?,
        };
        if let Some((f, c, folds)) = self.rake {
            g.rake_fraction = f;
            g.rake_cap = c;
            g.rake_folds = folds;
        }
        if self.storage == Storage::CompactAvg {
            // Refused on a river-less build only; a river root is 8-bit from its first decision.
            g.enable_compact_sums()?;
        }
        let last = matches!(self.storage, Storage::LowMemory | Storage::Compact(_));
        g.set_kernel_options(KernelOptions {
            variant: self.variant,
            prune: self.prune.then(Pruning::default),
            last_iterate: last,
        });
        match &self.money {
            Money::Chips => {}
            Money::Icm {
                start,
                others,
                payouts,
                bounty,
            } => {
                if *bounty == [0.0; 2] {
                    g.set_icm(*start, others, payouts)?;
                } else {
                    let (o, pay, b) = (others.clone(), payouts.clone(), *bounty);
                    g.set_utility(*start, move |p, fin| {
                        let mut s = vec![fin[0], fin[1]];
                        s.extend_from_slice(&o);
                        crate::payoff::icm_equity(&s, &pay)[p]
                            + if fin[1 - p] <= 0.0 { b[1 - p] } else { 0.0 }
                    })?;
                }
            }
        }
        if let Some((ranges, method, group)) = &self.folded {
            let folded = engine_ranges(ranges);
            let m = match method {
                Method::Exact => BunchingMethod::Exact,
                Method::Separable => BunchingMethod::Separable,
                Method::Marginal => BunchingMethod::Marginal,
            };
            let b = Bunching::build(&folded, &self.cfg.board, m, counting(*group))?;
            g.set_bunching(&b)?;
        }
        g.set_fast_isomorphism(self.fast_iso);
        Ok(g)
    }

    /// The reference's game, with its own money and bunching.
    pub fn reference(&self, g: &Game, folded: Option<Rc<Folded>>) -> Result<RefGame, Error> {
        let utility = match &self.money {
            Money::Chips => None,
            Money::Icm {
                start,
                others,
                payouts,
                bounty,
            } => {
                let (o, pay, b) = (others.clone(), payouts.clone(), *bounty);
                Some(Utility {
                    start: *start,
                    value: Box::new(move |p, fin| {
                        let mut s = vec![fin[0], fin[1]];
                        s.extend_from_slice(&o);
                        icm(&s, &pay)[p] + if fin[1 - p] <= 0.0 { b[1 - p] } else { 0.0 }
                    }),
                })
            }
        };
        let method = self.folded.as_ref().map(|f| f.1);
        let weight = folded.map(|f| -> super::super::game::DealWeight {
            Box::new(move |b, h, k| f.weight(method.unwrap(), b, &[h, k]))
        });
        RefGame::from_game_with(g, utility, weight)
    }

    /// Solved by the engine's f64 walk (`iterate_reference`) instead: one in three of the spots it plays (DCFR on f32 rows, chips,
    /// folds raked, no nodelock, no bunching: its documented limits).
    fn f64_walk(&self) -> bool {
        self.seed % 3 == 0
            && self.storage == Storage::F32
            && self.variant == CfrVariant::Dcfr
            && matches!(self.money, Money::Chips)
            && self.rake.is_none_or(|k| k.2)
            && self.folded.is_none()
            && self.locks.is_empty()
            && !self.prune
            && !self.fast_iso
    }

    /// One iteration of the spot's walk.
    fn iterate(&self, g: &mut Game) {
        if self.f64_walk() {
            g.iterate_reference()
        } else {
            g.iterate()
        }
    }

    pub(super) fn brute(&self) -> Option<Rc<Folded>> {
        self.folded
            .as_ref()
            .map(|(r, m, g)| {
                let m = if *m == Method::Separable { BunchingMethod::Separable } else { BunchingMethod::Marginal };
                listed(r, &self.cfg.board, *g, m)
            })
    }

    /// The locks due after `it` iterations, set and removed.
    pub(super) fn apply_locks(&self, g: &mut Game, paths: &[String], it: u32, r: &mut Report) {
        for l in &self.locks {
            let path = &paths[l.node % paths.len()];
            if l.until == Some(it) {
                if let Err(e) = g.unlock_strategy(path) {
                    r.fail("unlock", format!("{path}: {e}"));
                }
            }
            if l.at != it {
                continue;
            }
            if let Err(e) = g.unshare_along(path) {
                r.fail("lock", format!("{path}: {e}"));
                continue;
            }
            let Ok((p, s)) = g.strategy_at(path) else {
                r.fail("lock", format!("{path} is not readable"));
                continue;
            };
            let n = g.t.hands[p].len();
            let k = s.len() / n;
            let mut rnd = Rng(l.seed | 1);
            let mut row = vec![0.0f32; k * n];
            for h in 0..n {
                match l.kind {
                    LockKind::First => row[h] = 1.0,
                    LockKind::Last => row[(k - 1) * n + h] = 1.0,
                    LockKind::Pure => row[rnd.below(k) * n + h] = 1.0,
                    LockKind::Mixed => {
                        for a in 0..k {
                            row[a * n + h] = rnd.below(5) as f32 * 0.5;
                        }
                        if (0..k).all(|a| row[a * n + h] == 0.0) {
                            row[h] = 1.0;
                        }
                    }
                }
            }
            let mask: Option<Vec<bool>> =
                l.partial.then(|| (0..n).map(|_| rnd.chance(0.5)).collect());
            match g.lock_strategy(path, &row, mask.as_deref()) {
                Ok(()) => r.tally.count(format!("nodelocks {:?}", l.kind)),
                Err(e) if e.to_string().contains("compression") || e.to_string().contains("cannot be nodelocked") || e.to_string().contains("compact storage") => {
                    r.tally.count("nodelocks refused (16-bit or 8-bit rows)")
                }
                Err(e) => r.fail("lock", format!("{path}: {e}")),
            }
        }
    }

    /// Specs one step smaller, for the shrinker.
    pub fn smaller(&self) -> Vec<Spec2> {
        let mut out = vec![];
        let mut push = |f: &dyn Fn(&mut Spec2)| {
            let mut s = self.clone();
            f(&mut s);
            out.push(s);
        };
        if self.extra != Extra::None {
            push(&|s| s.extra = Extra::None);
        }
        if self.folded.is_some() {
            push(&|s| s.folded = None);
        }
        if self.rake.is_some() {
            push(&|s| s.rake = None);
        }
        if !matches!(self.money, Money::Chips) {
            push(&|s| s.money = Money::Chips);
        }
        for i in 0..self.locks.len() {
            push(&|s| {
                s.locks.remove(i);
            });
            if self.locks[i].until.is_some() {
                push(&|s| s.locks[i].until = None);
            }
            if self.locks[i].at > 0 {
                push(&|s| s.locks[i].at = 0);
            }
            if self.locks[i].partial {
                push(&|s| s.locks[i].partial = false);
            }
        }
        if self.prune {
            push(&|s| s.prune = false);
        }
        if self.fast_iso {
            push(&|s| s.fast_iso = false);
        }
        if self.iso {
            push(&|s| s.iso = false);
        }
        if self.storage != Storage::F32 {
            push(&|s| s.storage = Storage::F32);
        }
        if self.variant != CfrVariant::Dcfr {
            push(&|s| s.variant = CfrVariant::Dcfr);
        }
        if self.iterations > 1 {
            for n in [1, self.iterations / 2, self.iterations - 1] {
                push(&|s| {
                    s.iterations = n;
                    s.steps = vec![0, n - 1];
                });
            }
        }
        if !self.cfg.caps.is_off() {
            push(&|s| s.cfg.caps = StreetCaps::default());
        }
        if self.cfg.allin_threshold > 0.0 {
            push(&|s| s.cfg.allin_threshold = 0.0);
        }
        if self.cfg.allin_commit != [0.0; 3] {
            push(&|s| s.cfg.allin_commit = [0.0; 3]);
        }
        if self.cfg.chip_unit != 1.0 {
            push(&|s| s.cfg.chip_unit = 1.0);
        }
        if self.cfg.cap > 0 {
            push(&|s| s.cfg.cap -= 1);
        }
        for p in 0..2 {
            for st in self.cfg.board.len() - 3..3 {
                let m = &self.cfg.sizes[p][st];
                if *m != StreetSizes::default() {
                    push(&|s| s.cfg.sizes[p][st] = StreetSizes::default());
                }
                if m.allin {
                    push(&|s| s.cfg.sizes[p][st].allin = false);
                }
                if !m.raise.is_empty() {
                    push(&|s| s.cfg.sizes[p][st].raise.clear());
                }
                if !m.reraise.is_empty() {
                    push(&|s| s.cfg.sizes[p][st].reraise.clear());
                }
                if m.donk.is_some() {
                    push(&|s| s.cfg.sizes[p][st].donk = None);
                }
                if m.bet.len() > 1 {
                    push(&|s| {
                        s.cfg.sizes[p][st].bet.pop();
                    });
                }
            }
            for i in 0..self.ranges[p].len() {
                if self.ranges[p].len() > 1 {
                    push(&|s| {
                        s.ranges[p].remove(i);
                    });
                }
                if self.ranges[p][i].2 != 1.0 {
                    push(&|s| s.ranges[p][i].2 = 1.0);
                }
            }
        }
        out
    }
}

/// Regrets and strategy sums of every decision in the path's own suits (f64), and the step of a 16-bit row.
struct Rows {
    regrets: Vec<Vec<f64>>,
    sums: Vec<Vec<f64>>,
    step: Vec<[f64; 2]>,
}

fn rows(g: &Game, rg: &RefGame) -> Rows {
    let n = rg.nodes.len();
    let mut out = Rows {
        regrets: vec![vec![]; n],
        sums: vec![vec![]; n],
        step: vec![[0.0; 2]; n],
    };
    for (i, node) in rg.nodes.iter().enumerate() {
        let RNode::Act { player, kids, .. } = node else {
            continue;
        };
        let v = g.walk_path(&rg.paths[i]).expect("path");
        let Node::Action(a) = v.node else {
            unreachable!()
        };
        let m = kids.len() * rg.hands[*player].len();
        let (mut r, mut s) = (vec![0.0f32; m], vec![0.0f32; m]);
        match a.packed.as_deref() {
            Some(pk) => {
                pk.load_regrets(&mut r);
                pk.load_strat(&mut s);
                let big = |x: &[f32]| x.iter().fold(0.0f32, |m, y| m.max(y.abs())) as f64;
                out.step[i] = [big(&r) / 32767.0, big(&s) / 65535.0];
            }
            None => {
                r.copy_from_slice(&a.regrets);
                if a.strat_sum.len() == m {
                    s.copy_from_slice(&a.strat_sum);
                }
            }
        }
        let nh = rg.hands[*player].len();
        let own = |x: &[f32]| -> Vec<f64> {
            (0..m)
                .map(|j| {
                    let h = j % nh;
                    let t = v.perm.as_ref().map_or(h, |q| q[*player][h] as usize);
                    x[j - h + t] as f64
                })
                .collect()
        };
        out.regrets[i] = own(&r);
        out.sums[i] = own(&s);
    }
    out
}

/// The largest payoff a player can win or lose in this game (the unit of every bar).
fn scale(spec: &Spec2) -> f64 {
    match &spec.money {
        Money::Chips => spec.cfg.pot + spec.cfg.eff_stack,
        Money::Icm {
            payouts, bounty, ..
        } => payouts.iter().sum::<f64>() + bounty[0] + bounty[1],
    }
}

/// One iteration of the engine against the reference's own pass from the same state, player by player: player 0's
/// pass from both old regrets, player 1's from his old ones and the engine's new ones of player 0, so that an exact
/// tie broken by rounding cannot spread. `one` runs the iteration (the CPU walk, or a GPU kernel); `loose` multiplies the bars.
pub(super) fn step(
    spec: &Spec2,
    g: &mut Game,
    rg: &RefGame,
    variant: Variant,
    r: &mut Report,
    one: &mut dyn FnMut(&mut Game),
    loose: f64,
) {
    g.unpark_last_iterate();
    g.settle();
    let before = rows(g, rg);
    one(g);
    g.unpark_last_iterate();
    let after = rows(g, rg);
    let sums = !g.is_last_iterate();
    let mut s = Solver::new(rg, variant);
    let unit = scale(spec);
    // The engine leaves a deal's 1 / (cards that can come) out of the regrets below it (it multiplies the values on their
    // way up), the reference has it in them: one factor for a whole decision, so no strategy depends on it.
    let deal: Vec<f64> = rg
        .paths
        .iter()
        .map(|p| {
            let dealt = p
                .split(':')
                .skip(2)
                .filter(|t| crate::cards::parse_card(t).is_some())
                .count();
            (0..dealt)
                .map(|i| rg.deck_after(rg.board.len() + i))
                .product()
        })
        .collect();
    let scaled = |v: &Vec<f64>, i: usize| -> Vec<f64> { v.iter().map(|x| x / deal[i]).collect() };
    let bits16 = spec.storage == Storage::Bits16;
    for p in 0..2 {
        let regrets: Vec<Vec<f64>> = rg
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| match n {
                RNode::Act { player, .. } if *player < p => scaled(&after.regrets[i], i),
                _ => scaled(&before.regrets[i], i),
            })
            .collect();
        s.load(regrets, before.sums.clone(), g.iteration);
        s.pass(p);
        let opp: f64 = rg.weights[1 - p].iter().sum::<f64>()
            * if rg.deal_weight.is_some() { 2.0 } else { 1.0 };
        for (i, n) in rg.nodes.iter().enumerate() {
            let RNode::Act { player, lock, kids } = n else {
                continue;
            };
            if *player != p || !s.reached[i] {
                continue;
            }
            let nh = rg.hands[p].len();
            // The reference's own increments: a row nobody can come to keeps whatever the engine left there.
            for x in 0..kids.len() * nh {
                if lock.as_ref().is_some_and(|(m, _)| m[x % nh]) || !s.visited(i, x) {
                    continue;
                }
                let (mine, theirs) = (s.regrets[i][x] * deal[i], after.regrets[i][x]);
                let mut bar = loose * (2e-6 * unit * opp + 1e-6 * mine.abs());
                if bits16 {
                    bar += 1.01 * after.step[i][0];
                }
                r.bar("step regret", (mine - theirs).abs(), bar, || {
                    format!(
                        "iteration {}, {} action {} hand {:?}: reference {mine:.6}, engine {theirs:.6}",
                        g.iteration,
                        rg.paths[i],
                        x / nh,
                        rg.hands[p][x % nh]
                    )
                });
                if sums {
                    let (mine, theirs) = (s.sums[i][x], after.sums[i][x]);
                    let mut bar = loose * 2e-6 * (1.0 + mine.abs());
                    if bits16 {
                        bar += 1.01 * after.step[i][1];
                    }
                    r.bar("step sum", (mine - theirs).abs(), bar, || {
                        format!(
                            "iteration {}, {} action {} hand {:?}: reference {mine:.8}, engine {theirs:.8}",
                            g.iteration,
                            rg.paths[i],
                            x / nh,
                            rg.hands[p][x % nh]
                        )
                    });
                }
                if !r.bad.is_empty() {
                    return;
                }
            }
        }
    }
    r.tally.count("steps compared");
}

/// The engine's strategies, checked as strategies: finite, not negative, summing to 1, locked hands on their rows.
fn profile(g: &Game, rg: &RefGame, r: &mut Report) -> Option<Profile> {
    let prof = match Profile::from_game(rg, g) {
        Ok(p) => p,
        Err(e) => {
            r.fail("strategy", e);
            return None;
        }
    };
    for (i, n) in rg.nodes.iter().enumerate() {
        let RNode::Act { player, kids, lock } = n else {
            continue;
        };
        let nh = rg.hands[*player].len();
        for h in 0..nh {
            let row: Vec<f64> = (0..kids.len()).map(|a| prof.0[i][a * nh + h]).collect();
            let sum: f64 = row.iter().sum();
            if row.iter().any(|x| !x.is_finite() || *x < 0.0) || (sum - 1.0).abs() > 1e-5 {
                r.fail(
                    "frequencies",
                    format!("{} hand {:?}: {row:?}", rg.paths[i], rg.hands[*player][h]),
                );
                return None;
            }
            if let Some((m, l)) = lock {
                if m[h] && (0..kids.len()).any(|a| (row[a] - l[a * nh + h]).abs() > 1e-5) {
                    r.fail(
                        "lock kept",
                        format!(
                            "{} hand {:?} plays {row:?} against its nodelock",
                            rg.paths[i], rg.hands[*player][h]
                        ),
                    );
                    return None;
                }
            }
        }
    }
    Some(prof)
}

/// How far apart two hands that are the same but for interchangeable suits are played, before any card is dealt that tells
/// the suits apart: the largest difference of the products of frequencies on the way there (a row the hand never comes to
/// counts for nothing).
fn twins_apart(g: &Game, rg: &RefGame, prof: &Profile) -> f64 {
    let mut worst = 0.0f64;
    for p in 0..2 {
        let nh = rg.hands[p].len();
        let mut todo = vec![(0, vec![1.0f64; nh], vec![])];
        while let Some((i, reach, dealt)) = todo.pop() {
            let live = crate::tree::live_pairs(&dealt, &g.t.sym);
            for k in (0..6).filter(|&k| live[k]) {
                let q = g.t.suit_perm[p][k].as_ref().expect("a symmetric range");
                for h in 0..nh {
                    worst = worst.max((reach[h] - reach[q[h] as usize]).abs());
                }
            }
            match &rg.nodes[i] {
                RNode::Act { player, kids, .. } => {
                    for (a, &k) in kids.iter().enumerate() {
                        let next = if *player == p {
                            (0..nh).map(|h| reach[h] * prof.0[i][a * nh + h]).collect()
                        } else {
                            reach.clone()
                        };
                        todo.push((k, next, dealt.clone()));
                    }
                }
                RNode::Chance { cards, .. } => {
                    for &(c, k) in cards {
                        let mut d = dealt.clone();
                        d.push(c);
                        todo.push((k, reach.clone(), d));
                    }
                }
                _ => {}
            }
        }
    }
    worst
}

/// The engine's readings of the strategies it holds against the reference's.
pub(super) fn judge(
    spec: &Spec2,
    g: &Game,
    rg: &RefGame,
    r: &mut Report,
    rnd: &mut Rng,
) -> Option<Profile> {
    let prof = profile(g, rg, r)?;
    let unit = scale(spec);
    // Card removal is by subtraction in f32: where nearly every pair of hands collides, what is left of the weights is a
    // small difference of big sums, and the relative error grows with how much was cancelled (seed 546: 22 against 22 on
    // a deuce, and a hand of weight 1e-4: all but 1 in 2500 of the weight collides).
    let all: f64 = rg.weights.iter().map(|w| w.iter().sum::<f64>()).product();
    // A reduced tree's readers value a left-out card as its twin with the suits swapped, which takes suit twins to have
    // come there alike. Rounding (8-bit and 16-bit rows round by a dither that differs from hand to hand) leaves twins a
    // little apart, and the reading is off by as much (seed 11208: 8-bit rivers, twins 3e-4 apart, 5e-5 of the pot). Fast
    // isomorphism values the runouts it skips the same way (seed 51269).
    let apart = if g.is_isomorphic() || g.t.fast_iso {
        twins_apart(g, rg, &prof)
    } else {
        0.0
    };
    r.tally.worst(
        &format!("suit twins apart, {:?} (share of a hand)", spec.storage),
        apart,
        spec.seed,
    );
    // Compact rows are tied (`Game::tie_suit_twins`). f32 and 16-bit ones are not, and stay equal but for the last bits of
    // sums taken in another order: 5 of 669 edge spots had a hand's EV off by up to 1.8e-6 of the largest payoff for it
    // (edge seed 40569). Never allow more than 1e-5. Fast isomorphism skips runouts in every storage.
    let tied = matches!(spec.storage, Storage::Compact(_) | Storage::CompactAvg);
    let apart = if tied { 0.0 } else { apart.min(1e-5) };
    let bar = unit * (5e-7 + 1e-7 * all / rg.pair_weight() + apart);
    let (x, br) = exploitability(rg, &prof);
    let e = ev(rg, &prof);
    let (xf, brf) = g.exploitability_fast();
    let ef = g.ev_fast();
    r.bar("exploitability (f32 reader)", (x - xf).abs(), bar, || {
        format!("reference {x:.6}, engine {xf:.6}")
    });
    for p in 0..2 {
        r.bar(
            "best response (f32 reader)",
            (br[p] - brf[p]).abs(),
            bar,
            || format!("player {p}: reference {:.6}, engine {:.6}", br[p], brf[p]),
        );
        r.bar("EV (f32 reader)", (e[p] - ef[p]).abs(), bar, || {
            format!("player {p}: reference {:.6}, engine {:.6}", e[p], ef[p])
        });
    }
    let gaps = g.exploitability_per_player();
    for p in 0..2 {
        r.bar(
            "gain per player",
            (br[p] - e[p] - gaps[p]).abs(),
            bar,
            || {
                format!(
                    "player {p}: reference {:.6}, engine {:.6}",
                    br[p] - e[p],
                    gaps[p]
                )
            },
        );
    }
    // The f64 readers: chips only, and folds raked always (documented on `Game::payoff`, `Game::rake_folds`).
    let f64_reads = matches!(spec.money, Money::Chips) && spec.rake.is_none_or(|k| k.2);
    if f64_reads {
        let (xe, bre) = g.exploitability();
        let ee = g.ev();
        r.bar("exploitability (f64 reader)", (x - xe).abs(), bar, || {
            format!("reference {x:.6}, engine {xe:.6}")
        });
        for p in 0..2 {
            r.bar(
                "best response (f64 reader)",
                (br[p] - bre[p]).abs(),
                bar,
                || format!("player {p}: reference {:.6}, engine {:.6}", br[p], bre[p]),
            );
            r.bar("EV (f64 reader)", (e[p] - ee[p]).abs(), bar, || {
                format!("player {p}: reference {:.6}, engine {:.6}", e[p], ee[p])
            });
        }
    }
    if matches!(spec.money, Money::Chips)
        && spec.rake.is_none()
        && spec
            .folded
            .as_ref()
            .is_none_or(|f| f.1 == Method::Exact && f.0.len() <= f.2)
    {
        r.bar(
            "money conserved",
            (ef[0] + ef[1] - spec.cfg.pot).abs(),
            2.0 * bar,
            || format!("EVs {ef:?} do not sum to the pot {}", spec.cfg.pot),
        );
    }
    // Per hand, at the root and at a few decisions, for both players, playing on and responding best.
    let acts: Vec<usize> = (0..rg.nodes.len())
        .filter(|&i| matches!(rg.nodes[i], RNode::Act { .. }))
        .collect();
    let mut at = vec![0usize];
    for _ in 0..2 {
        at.push(*rnd.pick(&acts));
    }
    for ni in at {
        for p in 0..2 {
            for best in [false, true] {
                let (v, w, own) = node_values(rg, &prof, p, ni, best);
                let (ev, weight) = match g.node_hand_values(&rg.paths[ni], p, best) {
                    Ok(x) => x,
                    Err(e) => {
                        r.fail("node EV", format!("{}: {e}", rg.paths[ni]));
                        return None;
                    }
                };
                let all: f64 = rg.weights[1 - p].iter().sum();
                for h in 0..v.len() {
                    let ww = w[h] * own[h];
                    r.bar(
                        "node weight",
                        (ww - weight[h]).abs(),
                        (1e-6 + apart) * all * (1.0 + own[h]),
                        || {
                            format!(
                                "{} player {p} hand {:?}: reference {ww:.7}, engine {:.7}",
                                rg.paths[ni], rg.hands[p][h], weight[h]
                            )
                        },
                    );
                    if w[h] <= 1e-5 * all {
                        continue; // (almost) no opponent hand: a ratio of two rounding errors
                    }
                    if !ev[h].is_finite() {
                        r.fail(
                            "node EV",
                            format!(
                                "{} player {p} hand {:?}: {}",
                                rg.paths[ni], rg.hands[p][h], ev[h]
                            ),
                        );
                        return None;
                    }
                    // The engine sums in f32 over the opponent's whole reach: the bar is on the sum, not the ratio.
                    r.bar(
                        "node EV",
                        (v[h] - ev[h] * w[h]).abs(),
                        (5e-7 + apart) * unit * all,
                        || {
                            format!(
                                "{} player {p} hand {:?} best {best}: reference {:.6}, engine {:.6}",
                                rg.paths[ni],
                                rg.hands[p][h],
                                v[h] / w[h],
                                ev[h]
                            )
                        },
                    );
                    if ni == 0 && !best {
                        let he = g.hand_evs_fast(p)[h];
                        r.bar(
                            "hand EV",
                            (v[h] - he * w[h]).abs(),
                            (5e-7 + apart) * unit * all,
                            || {
                                format!(
                                    "player {p} hand {:?}: reference {:.6}, engine {he:.6}",
                                    rg.hands[p][h],
                                    v[h] / w[h]
                                )
                            },
                        );
                    }
                }
            }
        }
    }
    Some(prof)
}

fn step_variant(v: CfrVariant) -> Option<Variant> {
    match v {
        CfrVariant::Dcfr => Some(Variant::Dcfr),
        CfrVariant::DcfrG3 => Some(Variant::DcfrG3),
        CfrVariant::DcfrG4 => Some(Variant::DcfrG4),
        CfrVariant::Linear => Some(Variant::Linear),
        CfrVariant::DcfrPlus => Some(Variant::DcfrPlus),
        _ => None,
    }
}

/// A solve of the spot from the start, with its locks: the game after `spec.iterations`.
fn replay(spec: &Spec2, g: &mut Game, paths: &[String], r: &mut Report) {
    for it in 0..spec.iterations {
        spec.apply_locks(g, paths, it, r);
        spec.iterate(g);
    }
}

fn same_bits(a: &mut Game, b: &mut Game, paths: &[String]) -> Result<(), Error> {
    for g in [&mut *a, &mut *b] {
        g.unshare_rivers();
        g.sync_isomorphic();
    }
    for p in paths {
        let (x, y) = (a.strategy_at(p)?.1, b.strategy_at(p)?.1);
        if let Some(i) = (0..x.len()).find(|&i| x[i].to_bits() != y[i].to_bits()) {
            return Err(err!("{p} entry {i}: {} and {}", x[i], y[i]));
        }
    }
    let (x, y) = (a.exploitability_fast(), b.exploitability_fast());
    if x.0.to_bits() != y.0.to_bits() {
        return Err(err!("exploitability {} and {}", x.0, y.0));
    }
    Ok(())
}

pub fn check(seed: u64) -> Report {
    run(&Spec2::random(seed))
}

pub fn run(spec: &Spec2) -> Report {
    let s = spec.clone();
    super::guarded(
        spec.seed,
        std::panic::AssertUnwindSafe(move || run_inner(&s)),
    )
}

fn run_inner(spec: &Spec2) -> Report {
    let mut r = Report::new(spec.seed);
    let mut rnd = gen::rng(spec.seed, 77);
    let deal = spec.has_deal();
    let mut g = match spec.game(spec.iso) {
        Ok(g) => g,
        Err(e) => {
            let folded = e.to_string().contains("no pair of live hands can be dealt") && spec.folded_leave_no_deal();
            if deal == [true; 3] && !folded && !e.to_string().contains("cannot all be dealt") && !e.to_string().contains("is empty") {
                r.fail("build", e);
            } else {
                r.tally.count("spots refused (no deal)");
            }
            return r;
        }
    };
    if deal != [true; 3] {
        r.fail(
            "build",
            format!("a game nobody can be dealt into was built (OOP, IP, both: {deal:?}); its EVs are {:?}", g.ev_fast()),
        );
        return r;
    }
    let brute = spec.brute();
    // The compact storage's shared river subtrees have no nodes to read until they are built for good
    // (`Game::unshare_rivers`, what theta-study's reader does): the definition comes from a second game, the solve runs shared.
    let mut shared = spec.storage == Storage::Compact(true);
    let first = if shared {
        let mut d = spec.game(spec.iso).unwrap();
        d.unshare_rivers();
        spec.reference(&d, brute.clone())
    } else {
        spec.reference(&g, brute.clone())
    };
    let mut rg = match first {
        Ok(x) => x,
        Err(e) => {
            r.fail("definition", e);
            return r;
        }
    };
    let z = rg.pair_weight();
    if !(z > 0.0) {
        r.tally
            .count("spots skipped (the folded hands leave no deal)");
        return r;
    }
    if let Err(e) = super::tree2::check(&spec.cfg, &rg) {
        r.fail("tree", e);
    }
    let street = ["flop", "turn", "river"][spec.cfg.board.len() - 3];
    if spec.seed >= gen::EDGE {
        r.tally.count(format!("edge: {}", gen::EDGE_NAMES[(spec.seed % gen::EDGES) as usize]));
    }
    r.tally.count(format!("2 players {street}"));
    r.tally
        .count(format!("2 players board {}", spec.board_kind));
    r.tally
        .count(format!("2 players storage {:?}", spec.storage));
    r.tally
        .count(format!("2 players variant {}", spec.variant.name()));
    if g.is_isomorphic() {
        r.tally.count("2 players reduced by suits");
    }
    if spec.rake.is_some() {
        r.tally.count("2 players rake");
    }
    if let Money::Icm { bounty, .. } = &spec.money {
        r.tally.count(if *bounty == [0.0; 2] {
            "2 players ICM"
        } else {
            "2 players ICM with bounties"
        });
    }
    if let Some(f) = &spec.folded {
        r.tally.count(format!("2 players bunching {:?}", f.1));
    }
    if spec.f64_walk() {
        r.tally.count("2 players on the f64 walk");
    }
    if !spec.locks.is_empty() {
        r.tally.count("2 players with nodelocks");
    }
    let paths: Vec<String> = rg
        .nodes
        .iter()
        .zip(&rg.paths)
        .filter(|(n, _)| matches!(n, RNode::Act { .. }))
        .map(|(_, p)| p.clone())
        .collect();
    let comparable = !matches!(spec.storage, Storage::Compact(_) | Storage::CompactAvg)
        && !spec.prune
        && !spec.fast_iso;
    let variant = step_variant(spec.variant).filter(|_| comparable);
    let locks_now = |g: &Game| g.strategy_locks().len();
    let mut seen = 0;
    for it in 0..spec.iterations {
        spec.apply_locks(&mut g, &paths, it, &mut r);
        if locks_now(&g) != seen || spec.locks.iter().any(|l| l.at == it || l.until == Some(it)) {
            // The reference reads the locks again (its tree does not change).
            g.unshare_rivers();
            rg = match spec.reference(&g, brute.clone()) {
                Ok(x) => x,
                Err(e) => {
                    r.fail("definition", e);
                    return r;
                }
            };
            seen = locks_now(&g);
            shared = false;
        }
        match variant {
            Some(v) if spec.steps.contains(&it) => {
                step(spec, &mut g, &rg, v, &mut r, &mut |g| spec.iterate(g), 1.0)
            }
            _ => spec.iterate(&mut g),
        }
        if !r.bad.is_empty() {
            return r;
        }
    }
    if shared {
        let before = g.exploitability_fast();
        g.unshare_rivers();
        let after = g.exploitability_fast();
        if before.0.to_bits() != after.0.to_bits() || before.1 != after.1 {
            r.fail(
                "unshare",
                format!("exploitability {before:?} shared, {after:?} unshared"),
            );
        }
    }
    // The runouts fast isomorphism skipped are stale until copied from their twins (documented on `sync_isomorphic`).
    g.sync_isomorphic();
    let Some(prof) = judge(spec, &g, &rg, &mut r, &mut rnd) else {
        return r;
    };
    if r.bad.is_empty() {
        extra(spec, &mut g, &rg, &prof, &paths, &mut r, &mut rnd);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn extra(
    spec: &Spec2,
    g: &mut Game,
    rg: &RefGame,
    prof: &Profile,
    paths: &[String],
    r: &mut Report,
    rnd: &mut Rng,
) {
    let unit = scale(spec);
    match spec.extra {
        Extra::None => {}
        Extra::Save => {
            let mut buf = std::io::Cursor::new(vec![]);
            if let Err(e) = crate::save::save(g, "{}", &mut buf, Default::default()) {
                r.fail("save", e);
                return;
            }
            // Rebuilt as the caller rebuilds it: a game whose nodelock grew the full tree is built full, and one whose dead-card rivers a nodelock on a
            // river built one by one, without the merge.
            let mut b = match spec.game_with(g.is_isomorphic(), g.has_dead_rivers()) {
                Ok(b) => b,
                Err(e) => return r.fail("save", e),
            };
            if b.is_isomorphic() && !b.has_dead_rivers() && spec.game(true).is_ok_and(|x| x.has_dead_rivers()) {
                r.tally.count("saves with dead-card rivers built one by one");
            }
            // A nodelock turned fast isomorphism off (`Game::attach_at`).
            b.set_fast_isomorphism(g.t.fast_iso);
            buf.set_position(0);
            if let Err(e) = crate::save::install(&mut b, &mut buf) {
                r.fail("save", e);
                return;
            }
            r.tally.count("saves reloaded");
            if let Err(e) = same_bits(g, &mut b, paths) {
                return r.fail("save", format!("reloaded: {e}"));
            }
            if !spec.fast_iso {
                for _ in 0..5 {
                    g.iterate();
                    b.iterate();
                }
                if let Err(e) = same_bits(g, &mut b, paths) {
                    r.fail("save continued", e);
                }
            }
        }
        Extra::Threads => {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()
                .unwrap();
            let mut b = pool.install(|| {
                let mut b = spec.game(spec.iso).unwrap();
                replay(spec, &mut b, paths, &mut Report::new(0));
                b
            });
            r.tally.count("solves repeated on 4 threads");
            if let Err(e) = same_bits(g, &mut b, paths) {
                r.fail("threads", e);
            }
        }
        Extra::Expand => {
            let was = g.is_isomorphic();
            g.expand_isomorphic();
            if was {
                r.tally.count("reduced trees expanded");
            }
            for p in paths {
                match (g.strategy_at(p), rg.paths.iter().position(|x| x == p)) {
                    (Ok((_, s)), Some(i)) => {
                        if let Some(k) = (0..s.len()).find(|&k| s[k] as f64 != prof.0[i][k]) {
                            return r.fail(
                                "expand",
                                format!("{p} entry {k}: {} before, {} after", prof.0[i][k], s[k]),
                            );
                        }
                    }
                    _ => return r.fail("expand", format!("{p} is gone")),
                }
            }
            judge(spec, g, rg, r, rnd);
        }
        Extra::IsoTwin => {
            let mut b = match spec.game(!spec.iso) {
                Ok(b) => b,
                Err(e) => return r.fail("iso twin", e),
            };
            if b.is_isomorphic() == g.is_isomorphic() {
                return;
            }
            r.tally.count("spots solved reduced and full");
            replay(spec, &mut b, paths, &mut Report::new(0));
            b.unshare_rivers();
            b.sync_isomorphic();
            let Some(q) = profile(&b, rg, r) else { return };
            // Rounding may break exact ties apart, so the strategies may differ where a hand is indifferent: in a
            // two-player zero-sum game each value is within its solve's exploitability of the game's value.
            let zero_sum =
                matches!(spec.money, Money::Chips) && spec.rake.is_none() && spec.folded.is_none();
            let (xa, xb) = (exploitability(rg, prof).0, exploitability(rg, &q).0);
            let (ea, eb) = (ev(rg, prof), ev(rg, &q));
            if zero_sum && rg_free(rg) {
                r.bar(
                    "iso twin",
                    (ea[0] - eb[0]).abs(),
                    2.0 * (xa + xb) + 1e-5 * unit,
                    || {
                        format!(
                            "OOP's EV {:.5} and {:.5}, exploitability {xa:.5} and {xb:.5}",
                            ea[0], eb[0]
                        )
                    },
                );
            }
        }
        Extra::Compress => {
            if spec.storage != Storage::F32 || g.is_last_iterate() {
                return;
            }
            let (x0, _) = exploitability(rg, prof);
            g.set_compression(true);
            r.tally.count("solved games compressed");
            judge(spec, g, rg, r, rnd);
            let Some(q) = profile(g, rg, r) else { return };
            let (x1, _) = exploitability(rg, &q);
            // A 16-bit sum is off by at most 1/65535 of its row's largest: a hand of tiny weight can move a lot, the
            // range as a whole little.
            r.bar("compress", (x1 - x0).abs(), 2e-3 * unit, || {
                format!("exploitability {x0:.6} in f32, {x1:.6} in 16 bits")
            });
        }
        Extra::BestResponse => {
            if g.is_last_iterate() || matches!(spec.storage, Storage::CompactAvg) || g.t.fast_iso {
                return;
            }
            let p = rnd.below(2);
            let want = best_response(rg, prof)[p];
            // `install_exploitative` ignores nodelocks and plays the f64 readers' money (documented).
            let plain = matches!(spec.money, Money::Chips)
                && spec.rake.is_none_or(|k| k.2)
                && rg_free(rg)
                && spec.folded.is_none();
            if plain {
                g.install_exploitative(p);
                r.tally.count("best responses installed");
                let Some(q) = profile(g, rg, r) else { return };
                let got = ev(rg, &q)[p];
                r.bar("best response installed", (got - want).abs(), 1e-5 * unit, || {
                    format!("player {p}: {got:.6} after `install_exploitative`, best response {want:.6}")
                });
            }
        }
        Extra::Converge => converge(spec, g, rg, r),
    }
}

/// No nodelock in the reference's game.
fn rg_free(rg: &RefGame) -> bool {
    !rg.nodes
        .iter()
        .any(|n| matches!(n, RNode::Act { lock: Some(_), .. }))
}

/// Solve on: the exploitability must fall under 0.3 % of the pot (chips, no rake: the only case with a guarantee), and the
/// value must be the one the reference's own solve finds.
fn converge(spec: &Spec2, g: &mut Game, rg: &RefGame, r: &mut Report) {
    let zero_sum = matches!(spec.money, Money::Chips)
        && spec.rake.is_none()
        && spec.folded.as_ref().is_none_or(|f| f.1 == Method::Exact);
    if !zero_sum || spec.fast_iso || spec.cfg.board.len() == 3 {
        return;
    }
    // 8- and 16-bit rows and the last iterate of plain variants are not promised to get there.
    // IREG-PRM+ is known not to converge on turns and is not offered (results/experiments_2026-12-14.md, E2).
    let promised = matches!(spec.storage, Storage::F32 | Storage::Bits16)
        && spec.variant != CfrVariant::IregPrmPlus;
    if !promised {
        return;
    }
    let river = spec.cfg.board.len() == 5;
    let target = if river { 0.003 } else { 0.01 } * spec.cfg.pot;
    let max = if river { 6000 } else { 600 };
    let mut n = 0;
    while n < max {
        for _ in 0..50 {
            g.iterate();
        }
        n += 50;
        if g.exploitability_fast().0 <= 0.5 * target {
            break;
        }
    }
    r.tally.count("spots solved to the target");
    let Some(p) = profile(g, rg, r) else { return };
    let x = exploitability(rg, &p).0;
    r.bar("converges", x, target, || {
        format!(
            "exploitability {x:.5} after {n} more iterations (pot {})",
            spec.cfg.pot
        )
    });
    if !river || rg.hands[0].len() * rg.hands[1].len() > 80 {
        return;
    }
    let mut s = Solver::new(rg, Variant::PlusLinear);
    let mut k = 0;
    while k < 1000 {
        s.run(100);
        k += 100;
        if s.exploitability() <= target {
            break;
        }
    }
    let q = s.average();
    let y = exploitability(rg, &q).0;
    let (a, b) = (ev(rg, &p), ev(rg, &q));
    r.tally
        .count("values compared with the reference's own solve");
    r.bar(
        "value",
        (a[0] - b[0]).abs(),
        2.0 * (x + y) + 1e-6 * scale(spec),
        || {
            format!(
                "OOP's value {:.5} (engine), {:.5} (reference), exploitability {x:.5} and {y:.5}",
                a[0], b[0]
            )
        },
    );
}
