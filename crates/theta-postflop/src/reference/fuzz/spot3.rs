//! The multiway solver (mostly 3 players, some 2 and 4): random spots, the engine's options, the checks.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::super::checks::Rng;
use super::super::multi::{Money3, Profile3, RNode3, RefGame3};
use super::super::multi_solve::{gains, hand_values, Solver3};
use super::super::solve::Variant;
use super::gen;
use super::model::{icm, Folded, FoldedRange, Method};
use super::Report;
use crate::bunching::{Bunching, BunchingMethod};
use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use crate::multiway::showdown::Kind;
use crate::method::CfrVariant;
use crate::multiway::solver::Game;
use crate::multiway::tree::{Caps, TreeConfig, UNIT};
use crate::tree::StreetSizes;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// The engine's 3-way best response keeps nodelocked rows (finding F1 of results/reference_solver_2026-12-23, fixed 2026-12-25).
pub const BEST_RESPONSE_HONOURS_LOCKS: bool = true;

#[derive(Clone, Debug, PartialEq)]
pub struct Prizes {
    pub payouts: Vec<f64>,
    /// Per seat: the money its head pays out now, and what of it goes on the winner's own head (counted 1 : 1).
    pub bounty: Vec<f64>,
}

/// The engine's side of the money: theta-payout's ICM (what theta-api's valuations use).
struct EngineMoney(Option<Prizes>);
impl EndValue for EngineMoney {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        let chips: Vec<f64> = end.stacks.iter().map(|&s| s as f64).collect();
        let Some(m) = &self.0 else { return Ok(chips) };
        let mut v = theta_payout::equity::icm_with_busted(&chips, &m.payouts);
        for (seat, by) in end.busted_by.iter().enumerate() {
            for &w in by.iter().flatten() {
                v[w] += m.bounty[seat] / by.as_ref().unwrap().len() as f64;
            }
        }
        Ok(v)
    }
    fn chip_ev(&self) -> bool {
        self.0.is_none()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lock3 {
    pub at: u32,
    pub until: Option<u32>,
    pub node: usize,
    pub kind: super::spot2::LockKind,
    pub partial: bool,
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Extra3 {
    None,
    Save,
    Threads,
    IsoTwin,
    BestResponse,
    Converge,
}

#[derive(Clone, Debug)]
pub struct Spec3 {
    pub seed: u64,
    pub board_kind: &'static str,
    pub cfg: TreeConfig,
    pub ranges: Vec<Vec<(u8, u8, f32)>>,
    pub rake: Option<(f64, i64)>,
    /// Stacks of seats not in the hand, before and after the players' seats.
    pub out: (Vec<i64>, Vec<i64>),
    pub prizes: Option<Prizes>,
    pub folded: Option<(Vec<FoldedRange>, usize)>,
    pub kind: Kind,
    pub algorithm: CfrVariant,
    pub packed: bool,
    pub last_iterate: bool,
    pub locks: Vec<Lock3>,
    pub iterations: u32,
    pub steps: Vec<u32>,
    pub extra: Extra3,
}

fn units(x: f64) -> i64 {
    (x * UNIT as f64).round() as i64
}

/// Suit twins kept equal by the 3-way solver (since 2026-12-24): `step` allows nothing for a drift (seed 52317 was that bug seen
/// early), and long reduced solves must have the gain they report.
pub const TWINS_TIED: bool = true;

/// Smaller menus until the reference, where every deal walks every node, can walk the tree.
fn trim(cfg: &mut TreeConfig, r: &mut Rng) {
    let n = cfg.stacks.len();
    let limit = [30000, 1500, 150][cfg.board.len() - 3] / if n == 4 { 2 } else { 1 };
    while crate::multiway::tree::build(cfg, limit).is_err() {
        let m = &mut cfg.menus[r.below(n)][r.below(3)];
        match r.below(4) {
            0 => m.allin = false,
            1 => {
                m.bet.pop();
                m.donk = None;
            }
            2 => {
                m.raise.pop();
                m.reraise.pop();
            }
            _ => cfg.cap = cfg.cap.saturating_sub(1).max(1),
        }
    }
}

impl Spec3 {
    /// `plain`, or from seed `gen::EDGE` on an edge case.
    pub fn random(seed: u64) -> Spec3 {
        if seed >= gen::EDGE {
            return Spec3::edge(seed);
        }
        Spec3::plain(seed)
    }

    /// A random spot pushed to one of `gen::EDGE_NAMES`.
    fn edge(seed: u64) -> Spec3 {
        let mut s = Spec3::plain(seed);
        let mut r = gen::rng(seed, 41);
        let r = &mut r;
        let n = s.cfg.stacks.len();
        // `lo` to `lo + span - 1` folded players.
        let folded = |r: &mut Rng, board: &[u8], lo: usize, span: usize| -> Vec<FoldedRange> {
            let k = lo + r.below(span);
            (0..k).map(|_| { let c = 1 + r.below(6); gen::folded_of(r, &board[..3], c) }).collect()
        };
        match seed % gen::EDGES {
            0 => s.folded = Some((folded(r, &s.cfg.board, 3, 4), 1 + r.below(2))),
            1 => {
                s.folded = Some((folded(r, &s.cfg.board, 4, 3), 0));
            }
            2 => s.reboard(r, 3, 2),
            3 => {
                let deep = s.cfg.pot * 3;
                for p in 0..n {
                    s.cfg.stacks[p] = match r.below(5) {
                        0 => 0,
                        1 => 1,
                        2 => deep * 100,
                        _ => deep,
                    };
                }
                let seats = n + s.out.0.len() + s.out.1.len();
                let payouts = r.pick(&[vec![100.0], vec![30.0; 4], vec![50.0, 0.0], vec![50.0, 30.0, 0.0, 0.0, 0.0], vec![90.0, 70.0, 50.0, 30.0, 20.0, 10.0, 5.0, 5.0, 2.0], vec![0.0; 3]]).clone();
                let bounty = (0..seats).map(|_| *r.pick(&[0.0, 0.0, 25.0, 1000.0])).collect();
                s.prizes = Some(Prizes { payouts, bounty });
                s.folded = None;
                trim(&mut s.cfg, r);
            }
            4 => {
                let (v, kind) = gen::odd_ranges(r, &mut s.cfg.board, n);
                (s.ranges, s.board_kind, s.folded) = (v, kind, None);
            }
            5 => {
                s.iterations = r.below(2) as u32;
                s.steps = if s.iterations == 1 { vec![0] } else { vec![] };
                s.locks.clear();
                s.extra = *r.pick(&[Extra3::Save, Extra3::Save, Extra3::Threads, Extra3::IsoTwin, Extra3::None]);
            }
            _ => {
                let len = if r.chance(0.2) && n < 4 { 3 } else { 4 };
                s.reboard(r, len, 3);
                s.cfg.iso_swaps = [true; 6];
                if s.algorithm == CfrVariant::Mccfr {
                    s.algorithm = CfrVariant::Dcfr;
                }
                s.kind = Kind::Fast;
                // Longer only once the twins are tied: they drift, and the reported gain with them.
                s.iterations = if TWINS_TIED { *r.pick(&[300, 1000]) } else { 12 };
                s.steps = vec![s.iterations - 1];
                s.extra = *r.pick(&[Extra3::None, Extra3::Save]);
                if r.chance(0.3) {
                    s.folded = Some((folded(r, &s.cfg.board, 1, 5), 1));
                }
            }
        }
        s
    }

    /// Another board of `len` cards, whole hand classes as ranges, small menus, 0.1 to 15 pots behind.
    fn reboard(&mut self, r: &mut Rng, len: usize, classes: usize) {
        (self.cfg.board, self.board_kind) = gen::board(r, len);
        let n = self.cfg.stacks.len();
        self.ranges = (0..n).map(|_| { let k = 1 + r.below(classes); gen::range(r, &self.cfg.board, k, true, false) }).collect();
        self.cfg.stacks = (0..n).map(|_| (self.cfg.pot as f64 * *r.pick(&[0.1, 0.5, 1.0, 3.0, 7.0, 15.0])) as i64).collect();
        self.cfg.menus = (0..n)
            .map(|_| {
                std::array::from_fn(|st| {
                    if len == 3 && st > 0 {
                        return StreetSizes::default();
                    }
                    StreetSizes { bet: r.pick(&[vec![50.0], vec![100.0], vec![]]).clone(), raise: if r.chance(0.3) { vec![60.0] } else { vec![] }, allin: r.chance(0.3), ..Default::default() }
                })
            })
            .collect();
        self.folded = None;
        self.locks.clear();
        self.iterations = 3;
        self.steps = vec![2];
        trim(&mut self.cfg, r);
    }

    fn plain(seed: u64) -> Spec3 {
        use super::spot2::LockKind;
        let mut r = gen::rng(seed, 3);
        let n = match r.below(20) {
            0..=1 => 2,
            2..=3 => 4,
            _ => 3,
        };
        let len = match r.below(100) {
            0..=1 if n < 4 => 3,
            2..=17 => 4,
            _ => 5,
        };
        let (board, board_kind) = gen::board(&mut r, len);
        let symmetric = r.chance(if len == 5 { 0.15 } else { 0.6 });
        let sizes: &[usize] = match (len, n) {
            (5, 4) => &[1, 2, 3],
            (5, _) => &[1, 2, 3, 5, 7],
            (4, 4) => &[1, 2],
            (4, _) => &[1, 2, 3],
            _ => &[1, 2],
        };
        let mut ranges: Vec<_> = (0..n)
            .map(|_| {
                let k = *r.pick(sizes);
                gen::range(&mut r, &board, k, symmetric, len == 5)
            })
            .collect();
        if r.chance(0.1) {
            ranges[1] = ranges[0].clone();
        }
        // Some combos every player can hold: the kernels add a combo back that all of them share (a planted bug there
        // went unseen without this). Its own stream, so the other spots stay the seed's; rivers
        // only, the reference is too slow for more.
        let mut shared = gen::rng(seed, 33);
        if len == 5 && n < 4 && shared.chance(0.3) {
            let common = gen::range(&mut shared, &board, 3, symmetric, false);
            for range in &mut ranges {
                for &(a, b, w) in &common {
                    if !range.iter().any(|h| (h.0, h.1) == (a, b)) {
                        range.push((a, b, w));
                    }
                }
            }
        }
        let pot = *r.pick(&[10.0, 20.0, 33.33, 7.5, 100.0]);
        let stacks: Vec<i64> = (0..n)
            .map(|_| units(pot * *r.pick(&[0.0, 0.1, 0.5, 1.0, 1.0, 2.0, 3.0, 7.0])))
            .collect();
        let small = len < 5 || n == 4;
        let menus = (0..n)
            .map(|_| {
                std::array::from_fn(|st| {
                    if len == 3 && st > 0 {
                        return StreetSizes::default();
                    }
                    StreetSizes {
                        bet: r
                            .pick::<&[f64]>(if small {
                                &[&[50.0], &[100.0], &[]]
                            } else {
                                &[&[50.0], &[33.0, 100.0], &[75.0], &[], &[200.0]]
                            })
                            .to_vec(),
                        raise: if r.chance(0.5) {
                            r.pick(&[vec![60.0], vec![100.0], vec![5.0]]).clone()
                        } else {
                            vec![]
                        },
                        allin: r.chance(if small { 0.25 } else { 0.4 }),
                        ..Default::default()
                    }
                })
            })
            .collect();
        let caps = if r.chance(0.15) {
            Caps {
                max_bet: r.chance(0.5).then_some(units(pot * 0.8)),
                max_bet_total: r.chance(0.3).then_some(units(pot * 1.7)),
                max_raises: r.chance(0.5).then(|| r.below(3) as u32),
                bet_increment: r.chance(0.3).then_some(units(1.0)),
                min_bet: r.chance(0.5).then_some(units(1.5)),
            }
        } else {
            Caps::default()
        };
        let mut sit_out = vec![false; n];
        if r.chance(0.08) {
            sit_out[r.below(n)] = true;
        }
        let mut cfg = TreeConfig {
            board,
            pot: units(pot),
            stacks,
            menus,
            cap: if small { r.below(3) } else { r.below(4) } as u32,
            allin_threshold: *r.pick(&[0.0, 0.0, 0.1, 0.67]),
            allin_commit: [0.0; 3],
            caps,
            round_to: *r.pick(&[1, 10, UNIT, UNIT]),
            chip: UNIT,
            sit_out,
            iso_swaps: [r.chance(0.6); 6],
        };
        // Raises by level, donk bets and the share of the stack that is all-in, for a third of the spots: a stream of their own, so the others stay the seed's.
        let mut finer = gen::rng(seed, 34);
        if finer.chance(0.33) {
            for m in cfg.menus.iter_mut().flat_map(|streets| &mut streets[len - 3..]) {
                if finer.chance(0.5) {
                    m.donk = Some(finer.pick(&[vec![25.0], vec![]]).clone());
                }
                if finer.chance(0.5) {
                    m.reraise = finer.pick(&[vec![vec![50.0]], vec![vec![]], vec![vec![], vec![80.0]]]).clone();
                }
            }
            cfg.allin_commit = [*finer.pick(&[0.0, 0.5, 0.65]); 3];
        }
        trim(&mut cfg, &mut r);
        let rake = r.chance(0.3).then(|| {
            (
                *r.pick(&[0.05, 0.1]),
                *r.pick(&[units(pot * 0.03), i64::MAX / 4, 0, units(pot * 0.2)]),
            )
        });
        let prizes = r.chance(0.35).then(|| Prizes {
            payouts: r
                .pick(&[
                    vec![50.0, 30.0, 20.0],
                    vec![100.0],
                    vec![40.0, 40.0],
                    vec![400.0, 250.0, 160.0, 100.0, 60.0],
                ])
                .clone(),
            bounty: vec![],
        });
        let mut side = |k: usize| -> Vec<i64> {
            (0..k)
                .map(|_| units(pot * *r.pick(&[0.2, 1.0, 4.0])))
                .collect()
        };
        let out = if prizes.is_some() {
            (side(1), side(2))
        } else {
            (vec![], vec![])
        };
        let prizes = prizes.map(|mut p| {
            let seats = n + out.0.len() + out.1.len();
            p.bounty = if r.chance(0.5) {
                (0..seats).map(|_| r.below(3) as f64 * 12.0).collect()
            } else {
                vec![0.0; seats]
            };
            p
        });
        let folded = r.chance(0.12).then(|| {
            let k = 1 + r.below(2);
            (
                (0..k)
                    .map(|_| gen::folded(&mut r, &cfg.board[..3]))
                    .collect(),
                1 + r.below(2),
            )
        });
        let algorithm = if r.chance(0.65) {
            *r.pick(&[
                CfrVariant::Dcfr,
                CfrVariant::Dcfr,
                CfrVariant::CfrPlus,
                CfrVariant::Linear,
                CfrVariant::Vanilla,
                CfrVariant::DcfrPlus,
            ])
        } else {
            *r.pick(&[
                CfrVariant::DcfrPf,
                CfrVariant::PcfrPlus,
                CfrVariant::SapcfrPlus,
                CfrVariant::ApcfrPlus,
                CfrVariant::ApdcfrPlus,
                CfrVariant::Mccfr,
            ])
        };
        let iterations = match len {
            5 => *r.pick(&[3, 20, 60]),
            4 => *r.pick(&[3, 12]),
            _ => 3,
        };
        let locks = if r.chance(0.35) {
            (0..1 + r.below(3))
                .map(|_| {
                    let at = if r.chance(0.5) {
                        0
                    } else {
                        r.below(iterations as usize) as u32
                    };
                    Lock3 {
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
        Spec3 {
            seed,
            board_kind,
            cfg,
            ranges,
            rake,
            out,
            prizes,
            folded,
            kind: *r.pick(&[Kind::Fast, Kind::Fast, Kind::General, Kind::Brute]),
            algorithm,
            packed: algorithm != CfrVariant::Mccfr && r.chance(0.3) || r.chance(0.03),
            last_iterate: algorithm != CfrVariant::Mccfr && r.chance(0.12),
            locks,
            iterations,
            steps: if len == 5 {
                vec![0, iterations / 2, iterations - 1]
            } else {
                vec![iterations - 1]
            },
            extra: *r.pick(&[
                Extra3::Save,
                Extra3::Threads,
                Extra3::IsoTwin,
                Extra3::BestResponse,
                Extra3::Converge,
                Extra3::Converge,
            ]),
        }
    }

    pub fn text(&self) -> String {
        format!(
            "multiway seed {}: {} ({}) pot {} stacks {:?} (units) cap {} threshold {} round {} caps {:?} sit out {:?}\n  ranges {}\n  menus {:?}\n  rake {:?} prizes {:?} seats out {:?} bunching {}\n  iso {} {:?} {:?} 16-bit {} last iterate {} iterations {} steps {:?} extra {:?}\n  locks {:?}",
            self.seed,
            gen::board_text(&self.cfg.board),
            self.board_kind,
            self.cfg.pot,
            self.cfg.stacks,
            self.cfg.cap,
            self.cfg.allin_threshold,
            self.cfg.round_to,
            self.cfg.caps,
            self.cfg.sit_out,
            self.ranges.iter().map(|x| gen::text(x)).collect::<Vec<_>>().join(" | "),
            self.cfg.menus.iter().map(|m| &m[self.cfg.board.len() - 3..]).collect::<Vec<_>>(),
            self.rake,
            self.prizes,
            self.out,
            self.folded.as_ref().map_or("none".into(), |f| format!("{} folded, groups of {}", f.0.len(), f.1)),
            self.cfg.iso_swaps[0],
            self.kind,
            self.algorithm,
            self.packed,
            self.last_iterate,
            self.iterations,
            self.steps,
            self.extra,
            self.locks,
        )
    }

    fn behind(&self) -> Vec<i64> {
        [&self.out.0[..], &self.cfg.stacks[..], &self.out.1[..]].concat()
    }

    fn seat(&self) -> Vec<usize> {
        (0..self.cfg.stacks.len())
            .map(|p| p + self.out.0.len())
            .collect()
    }

    /// Chip EV is net of the stack; money is net of an arbitrary number per player.
    fn baseline(&self) -> Vec<f64> {
        match &self.prizes {
            None => self.cfg.stacks.iter().map(|&s| s as f64).collect(),
            Some(_) => (0..self.cfg.stacks.len()).map(|p| 3.0 * p as f64).collect(),
        }
    }

    /// Money only: per player, what the engine's values are net of inside, and what it adds back in the EVs it reports.
    /// (Marginal bunching weights do not add up exactly from one street to the next, so an EV depends a little on it.)
    /// The engine chooses it and reports whole equities.
    fn net_of(&self, g: &Game) -> (Vec<f64>, Vec<f64>) {
        (g.ctx.add_back.clone(), g.ctx.add_back.clone())
    }

    pub fn game(&self) -> Result<Game, Error> {
        let ranges: Vec<Vec<f32>> = self.ranges.iter().map(|r| gen::weights(r)).collect();
        let payoff = PayoffModel {
            value: Arc::new(EngineMoney(self.prizes.clone())),
            seat: self.seat(),
            behind: self.behind(),
            pot: self.cfg.pot,
            before: Default::default(),
            rake: self.rake.map(|(fraction, cap)| RakeRule { fraction, cap }),
            baseline: self.baseline(),
        };
        let mut g = Game::new_with(
            self.cfg.clone(),
            &ranges,
            &payoff,
            self.kind,
            1 << 30,
            Some(self.packed),
        )?;
        g.algorithm = self.algorithm;
        if self.last_iterate {
            g.set_last_iterate();
        }
        if let Some((ranges, group)) = &self.folded {
            let folded = super::spot2::engine_ranges(ranges);
            let b = Bunching::build(
                &folded,
                &self.cfg.board,
                // The tables up to six dead cards: the turn, the river and one hand need four.
                BunchingMethod::Marginal,
                super::spot2::counting(*group),
            )?;
            g.set_bunching(folded.len(), &|m| b.rho_mask(m)).unwrap();
        }
        Ok(g)
    }

    pub fn reference(
        &self,
        g: &Game,
        folded: Option<Rc<Folded>>,
    ) -> Result<(RefGame3, Profile3), Error> {
        let money = self.prizes.clone().map(|m| Money3 {
            behind: self.behind(),
            seat: self.seat(),
            baseline: self.net_of(g).0,
            value: {
                let memo: std::cell::RefCell<HashMap<Vec<i64>, Vec<f64>>> = Default::default();
                Box::new(move |stacks, busted| {
                    let mut v = memo
                        .borrow_mut()
                        .entry(stacks.to_vec())
                        .or_insert_with(|| {
                            let s: Vec<f64> = stacks.iter().map(|&x| x as f64).collect();
                            icm(&s, &m.payouts)
                        })
                        .clone();
                    for (seat, by) in busted.iter().enumerate() {
                        if let Some(by) = by {
                            for &w in by {
                                v[w] += m.bounty[seat] / by.len() as f64;
                            }
                        }
                    }
                    v
                })
            },
        });
        let factor = folded.map(|f| -> super::super::multi::DealWeight3 {
            Box::new(move |b, h| f.weight(Method::Marginal, b, h))
        });
        RefGame3::from_game_with(g, self.rake, self.cfg.pot, money, factor)
    }

    pub(super) fn has_deal(&self) -> bool {
        fn rec(s: &Spec3, p: usize, used: u64) -> bool {
            p == s.ranges.len()
                || s.ranges[p].iter().any(|h| {
                    let m = 1u64 << h.0 | 1 << h.1;
                    used & m == 0 && rec(s, p + 1, used | m)
                })
        }
        rec(self, 0, self.cfg.board.iter().fold(0, |m, &c| m | 1 << c))
    }

    pub(super) fn apply_locks(
        &self,
        g: &mut Game,
        acts: &[(String, usize, usize)],
        it: u32,
        r: &mut Report,
    ) -> bool {
        use super::spot2::LockKind;
        let mut any = false;
        for l in &self.locks {
            let (line, player, k) = &acts[l.node % acts.len()];
            if l.until == Some(it) {
                any = true;
                if let Err(e) = g.unlock(line) {
                    r.fail("unlock", format!("{line}: {e}"));
                }
            }
            if l.at != it {
                continue;
            }
            any = true;
            let mut rnd = Rng(l.seed | 1);
            let mut row = vec![vec![0.0f32; 1326]; *k];
            for h in 0..1326 {
                match l.kind {
                    LockKind::First => row[0][h] = 1.0,
                    LockKind::Last => row[k - 1][h] = 1.0,
                    LockKind::Pure => row[rnd.below(*k)][h] = 1.0,
                    LockKind::Mixed => {
                        for x in row.iter_mut() {
                            x[h] = rnd.below(5) as f32 * 0.5;
                        }
                        if row.iter().all(|x| x[h] == 0.0) {
                            row[0][h] = 1.0;
                        }
                    }
                }
            }
            let mask: Vec<bool> = (0..1326).map(|_| !l.partial || rnd.chance(0.5)).collect();
            match g.lock(line, *player, &row, &mask) {
                Ok(()) => r.tally.count(format!("multiway nodelocks {:?}", l.kind)),
                Err(e) => r.fail("lock", format!("{line}: {e}")),
            }
        }
        any
    }

    pub fn smaller(&self) -> Vec<Spec3> {
        let mut out = vec![];
        let mut push = |f: &dyn Fn(&mut Spec3)| {
            let mut s = self.clone();
            f(&mut s);
            out.push(s);
        };
        if self.extra != Extra3::None {
            push(&|s| s.extra = Extra3::None);
        }
        if self.folded.is_some() {
            push(&|s| s.folded = None);
        }
        if self.rake.is_some() {
            push(&|s| s.rake = None);
        }
        if let Some(p) = &self.prizes {
            push(&|s| {
                s.prizes = None;
                s.out = (vec![], vec![]);
            });
            if p.bounty.iter().any(|&b| b > 0.0) {
                push(&|s| {
                    s.prizes
                        .as_mut()
                        .unwrap()
                        .bounty
                        .iter_mut()
                        .for_each(|b| *b = 0.0)
                });
            }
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
        if self.packed {
            push(&|s| s.packed = false);
        }
        if self.last_iterate {
            push(&|s| s.last_iterate = false);
        }
        if self.kind != Kind::Brute {
            push(&|s| s.kind = Kind::Brute);
        }
        if self.algorithm != CfrVariant::Dcfr {
            push(&|s| s.algorithm = CfrVariant::Dcfr);
        }
        if self.cfg.iso_swaps[0] {
            push(&|s| s.cfg.iso_swaps = [false; 6]);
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
            push(&|s| s.cfg.caps = Caps::default());
        }
        if self.cfg.allin_threshold > 0.0 {
            push(&|s| s.cfg.allin_threshold = 0.0);
        }
        if self.cfg.allin_commit != [0.0; 3] {
            push(&|s| s.cfg.allin_commit = [0.0; 3]);
        }
        if self.cfg.cap > 0 {
            push(&|s| s.cfg.cap -= 1);
        }
        for p in 0..self.ranges.len() {
            if self.cfg.sit_out[p] {
                push(&|s| s.cfg.sit_out[p] = false);
            }
            for st in self.cfg.board.len() - 3..3 {
                if self.cfg.menus[p][st] != StreetSizes::default() {
                    push(&|s| s.cfg.menus[p][st] = StreetSizes::default());
                }
                if self.cfg.menus[p][st].allin {
                    push(&|s| s.cfg.menus[p][st].allin = false);
                }
                if !self.cfg.menus[p][st].raise.is_empty() {
                    push(&|s| s.cfg.menus[p][st].raise.clear());
                }
                if !self.cfg.menus[p][st].reraise.is_empty() {
                    push(&|s| s.cfg.menus[p][st].reraise.clear());
                }
                if self.cfg.menus[p][st].donk.is_some() {
                    push(&|s| s.cfg.menus[p][st].donk = None);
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

/// (line, player, number of actions) of every decision of the engine's tree.
pub(super) fn decisions(rg: &RefGame3) -> Vec<(String, usize, usize)> {
    rg.nodes
        .iter()
        .zip(&rg.lines)
        .filter_map(|(n, l)| match (n, l) {
            (RNode3::Act { player, kids, .. }, Some(l)) => Some((l.clone(), *player, kids.len())),
            _ => None,
        })
        .collect()
}

pub(super) struct Rows {
    pub(super) regrets: Vec<Vec<f64>>,
    pub(super) sums: Vec<Vec<f64>>,
    pub(super) step: Vec<[f64; 2]>,
}

/// The engine's regrets and sums at every decision of the reference's (full) tree, hands in the real suits.
pub(super) fn rows(g: &Game, rg: &RefGame3) -> Rows {
    let mut at: HashMap<usize, (Vec<f32>, Vec<f32>, [f64; 2])> = HashMap::new();
    crate::multiway::tree::walk(&g.root, g.ctx.cfg.chip, &mut vec![], &mut |_, a| {
        let (r, s) = a.state();
        let step = a
            .packed
            .as_ref()
            .map_or([0.0; 2], |p| [p.rscale as f64 / 32767.0, p.sscale as f64 / 65535.0]);
        at.insert(a as *const _ as usize, (r.to_vec(), s.to_vec(), step));
    });
    let n = rg.nodes.len();
    let mut out = Rows {
        regrets: vec![vec![]; n],
        sums: vec![vec![]; n],
        step: vec![[0.0; 2]; n],
    };
    for i in 0..n {
        let RNode3::Act { player, kids, .. } = &rg.nodes[i] else {
            continue;
        };
        let nh = rg.hands[*player].len();
        let (id, map) = &rg.source[i];
        let (r, s, step) = &at[id];
        let own = |x: &[f32]| -> Vec<f64> {
            (0..kids.len() * nh)
                .map(|j| x.get(j / nh * nh + map[j % nh]).map_or(0.0, |&v| v as f64))
                .collect()
        };
        out.regrets[i] = own(r);
        out.sums[i] = own(s);
        out.step[i] = *step;
    }
    out
}

fn scale(spec: &Spec3) -> f64 {
    match &spec.prizes {
        None => (spec.cfg.pot + spec.cfg.stacks.iter().sum::<i64>()) as f64,
        // At least the largest number the values are net of (`baseline`): with prizes of 0 only that is left to round.
        Some(p) => (p.payouts.iter().sum::<f64>() + p.bounty.iter().sum::<f64>()).max(3.0 * spec.cfg.stacks.len() as f64),
    }
}

/// How far apart player `p`'s hands that are the same but for interchangeable suits are played before a card is dealt:
/// the largest difference of the products of frequencies on the way to a decision's action.
fn twins_apart(rg: &RefGame3, now: &Profile3, p: usize) -> f64 {
    // Which hand stands for which, from the first cards the tree leaves out.
    let mut maps: Vec<&Vec<usize>> = vec![];
    for (i, n) in rg.nodes.iter().enumerate() {
        let own = matches!(n, RNode3::Act { player, .. } if *player == p);
        if own && rg.lines[i].is_none() && rg.board_len[i] == rg.board.len() + 1 {
            let m = &rg.source[i].1;
            if !maps.contains(&m) {
                maps.push(m);
            }
        }
    }
    if maps.is_empty() {
        return 0.0;
    }
    let nh = rg.hands[p].len();
    let mut worst = 0.0f64;
    let mut todo = vec![(0, vec![1.0f64; nh])];
    while let Some((i, reach)) = todo.pop() {
        if rg.board_len[i] > rg.board.len() {
            continue;
        }
        for m in &maps {
            for h in 0..nh {
                worst = worst.max((reach[h] - reach[m[h]]).abs());
            }
        }
        let RNode3::Act { player, kids, .. } = &rg.nodes[i] else {
            continue;
        };
        for (a, &k) in kids.iter().enumerate() {
            let next = if *player == p {
                (0..nh).map(|h| reach[h] * now.0[i][a * nh + h]).collect()
            } else {
                reach.clone()
            };
            todo.push((k, next));
        }
    }
    worst
}

pub(super) fn step(
    spec: &Spec3,
    g: &mut Game,
    rg: &RefGame3,
    variant: Variant,
    r: &mut Report,
    one: &mut dyn FnMut(&mut Game),
    loose: f64,
) {
    let before = rows(g, rg);
    one(g);
    let after = rows(g, rg);
    let mut s = Solver3::new(rg, variant);
    let unit = scale(spec);
    // The engine keeps a deal's 1 / (cards that can come) out of the regrets below it (as 2-way, `spot2::step`).
    let deal: Vec<f64> = (0..rg.nodes.len())
        .map(|i| {
            (rg.board.len()..rg.board_len[i])
                .map(|b| rg.deck_after(b))
                .product()
        })
        .collect();
    let scaled = |v: &Vec<f64>, i: usize| -> Vec<f64> { v.iter().map(|x| x / deal[i]).collect() };
    for p in 0..rg.n {
        let regrets: Vec<Vec<f64>> = rg
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| match n {
                RNode3::Act { player, .. } if *player < p => scaled(&after.regrets[i], i),
                _ => scaled(&before.regrets[i], i),
            })
            .collect();
        s.load(regrets, before.sums.clone(), g.iterations);
        let twins = twins_apart(rg, &s.current(), p);
        r.bar("3-way suit twins apart (reach)", twins, 1e-3, || format!("player {p}: {twins:.3e}"));
        s.pass(p);
        let opp: f64 = (0..rg.n)
            .filter(|&q| q != p)
            .map(|q| rg.weights[q].iter().sum::<f64>())
            .product::<f64>()
            * if rg.deal_factor.is_some() { 2.0 } else { 1.0 };
        for (i, n) in rg.nodes.iter().enumerate() {
            let RNode3::Act { player, lock, kids } = n else {
                continue;
            };
            if *player != p || !s.reached[i] {
                continue;
            }
            let nh = rg.hands[p].len();
            for x in 0..kids.len() * nh {
                if lock.as_ref().is_some_and(|(m, _)| m[x % nh]) || !s.visited(i, x) {
                    continue;
                }
                let place = || {
                    format!(
                        "iteration {}, node {i} line {:?} player {p} action {} hand {:?}",
                        g.iterations,
                        rg.lines[i],
                        x / nh,
                        rg.hands[p][x % nh]
                    )
                };
                let (mine, theirs) = (s.regrets[i][x] * deal[i], after.regrets[i][x]);
                let bar = loose * (4e-6 * unit * opp + 1e-6 * mine.abs()) + 1.01 * after.step[i][0];
                r.bar("3-way step regret", (mine - theirs).abs(), bar, || {
                    format!("{}: reference {mine:.6}, engine {theirs:.6}", place())
                });
                if !g.last_iterate {
                    let (mine, theirs) = (s.sums[i][x], after.sums[i][x]);
                    let mut bar = loose * 2e-6 * (1.0 + mine.abs()) + 1.01 * after.step[i][1];
                    if rg.lines[i].is_none() && !TWINS_TIED {
                        // A left-out card's row is its twin's, reached by the twin hand (seed 52317).
                        bar += twins;
                    }
                    r.bar("3-way step sum", (mine - theirs).abs(), bar, || {
                        format!("{}: reference {mine:.8}, engine {theirs:.8}", place())
                    });
                }
                if !r.bad.is_empty() {
                    return;
                }
            }
        }
    }
    r.tally.count("multiway steps compared");
}

pub(super) fn frequencies(rg: &RefGame3, prof: &Profile3, r: &mut Report) -> bool {
    for (i, n) in rg.nodes.iter().enumerate() {
        let RNode3::Act { player, kids, lock } = n else {
            continue;
        };
        let nh = rg.hands[*player].len();
        for h in 0..nh {
            let row: Vec<f64> = (0..kids.len()).map(|a| prof.0[i][a * nh + h]).collect();
            let sum: f64 = row.iter().sum();
            if row.iter().any(|x| !x.is_finite() || *x < 0.0) || (sum - 1.0).abs() > 1e-5 {
                r.fail(
                    "3-way frequencies",
                    format!("node {i} line {:?}: {row:?}", rg.lines[i]),
                );
                return false;
            }
            if let Some((m, l)) = lock {
                if m[h] && (0..kids.len()).any(|a| (row[a] - l[a * nh + h]).abs() > 1e-5) {
                    r.fail(
                        "3-way lock kept",
                        format!("node {i} line {:?}: {row:?}", rg.lines[i]),
                    );
                    return false;
                }
            }
        }
    }
    true
}

pub(super) fn judge(spec: &Spec3, g: &Game, rg: &RefGame3, prof: &Profile3, r: &mut Report) {
    // As 2-way (`spot2::judge`): the error of subtracting colliding hands grows with the share that collides.
    let all: f64 = rg.weights.iter().map(|w| w.iter().sum::<f64>()).product();
    let left: f64 = rg.deals().iter().map(|h| rg.deal_weight(h)).sum();
    let bar = scale(spec) * (1e-6 + 1e-7 * all / left);
    let (gain, e) = gains(rg, prof, BEST_RESPONSE_HONOURS_LOCKS);
    let (mut ee, ge) = g.exploitability();
    let back = if spec.prizes.is_some() { spec.net_of(g).1 } else { vec![0.0; rg.n] };
    ee.iter_mut().zip(&back).for_each(|(e, b)| *e -= b);
    for p in 0..rg.n {
        r.bar("3-way EV", (e[p] - ee[p]).abs(), bar, || {
            format!("player {p}: reference {:.5}, engine {:.5}", e[p], ee[p])
        });
        r.bar("3-way gain", (gain[p] - ge[p]).abs(), 2.0 * bar, || {
            format!("player {p}: reference {:.5}, engine {:.5}", gain[p], ge[p])
        });
        if ge[p] < -2.0 * bar {
            r.fail(
                "3-way gain",
                format!("player {p}'s best response loses {}", ge[p]),
            );
        }
        let (v, w) = hand_values(rg, prof, p, false);
        let he: Vec<f64> = g.hand_evs(p).iter().map(|x| x - back[p]).collect();
        let all: f64 = (0..rg.n)
            .filter(|&q| q != p)
            .map(|q| rg.weights[q].iter().sum::<f64>())
            .product();
        for h in 0..v.len() {
            if w[h] <= 1e-5 * all {
                continue;
            }
            r.bar(
                "3-way hand EV",
                (v[h] - he[h] * w[h]).abs(),
                bar * all,
                || {
                    format!(
                        "player {p} hand {:?}: reference {:.5}, engine {:.5}",
                        rg.hands[p][h],
                        v[h] / w[h],
                        he[h]
                    )
                },
            );
        }
    }
    if spec.prizes.is_none() && spec.rake.is_none() && spec.folded.is_none() {
        let sum: f64 = ee.iter().sum();
        r.bar(
            "3-way money conserved",
            (sum - spec.cfg.pot as f64).abs(),
            4.0 * bar,
            || format!("EVs {ee:?} do not sum to the pot {}", spec.cfg.pot),
        );
    }
}

pub(super) fn step_variant(a: CfrVariant) -> Option<Variant> {
    match a {
        CfrVariant::Dcfr => Some(Variant::Dcfr),
        CfrVariant::CfrPlus => Some(Variant::PlusScaled),
        CfrVariant::Linear => Some(Variant::Linear),
        CfrVariant::Vanilla => Some(Variant::Vanilla),
        CfrVariant::DcfrPlus => Some(Variant::DcfrPlus),
        _ => None,
    }
}

fn same_bits(a: &Game, b: &Game) -> Result<(), Error> {
    let read = |g: &Game| {
        let mut v: Vec<Vec<f32>> = vec![];
        crate::multiway::tree::walk(&g.root, g.ctx.cfg.chip, &mut vec![], &mut |_, n| {
            v.push(n.average_strategy(g.ctx.hands[n.player].len()));
            let (r, s) = n.state();
            v.push(r.to_vec());
            v.push(s.to_vec());
        });
        v
    };
    let (x, y) = (read(a), read(b));
    for (i, (p, q)) in x.iter().zip(&y).enumerate() {
        if p.len() != q.len() || p.iter().zip(q).any(|(m, n)| m.to_bits() != n.to_bits()) {
            return Err(err!(
                "decision {} differs ({})",
                i / 3,
                ["average", "regrets", "sums"][i % 3]
            ));
        }
    }
    let (x, y) = (a.exploitability(), b.exploitability());
    if x != y {
        return Err(err!("EVs and gains {x:?} and {y:?}"));
    }
    Ok(())
}

pub fn check(seed: u64) -> Report {
    run(&Spec3::random(seed))
}

pub fn run(spec: &Spec3) -> Report {
    let s = spec.clone();
    super::guarded(
        spec.seed,
        std::panic::AssertUnwindSafe(move || run_inner(&s)),
    )
}

fn iterate(spec: &Spec3, g: &mut Game, rng: &mut u64) -> Result<(), Error> {
    if spec.algorithm == CfrVariant::Mccfr {
        let done = g.iterations;
        g.mccfr(20, rng)?;
        g.iterations = done + 1;
        Ok(())
    } else {
        g.iterate();
        Ok(())
    }
}

fn run_inner(spec: &Spec3) -> Report {
    let mut r = Report::new(spec.seed);
    let deal = spec.has_deal();
    let mut g = match spec.game() {
        Ok(g) => g,
        Err(e) => {
            if deal && !e.to_string().contains("cannot all be dealt") && !e.to_string().contains("is empty") {
                r.fail("3-way build", e);
            } else {
                r.tally.count("spots refused (no deal)");
            }
            return r;
        }
    };
    if !deal {
        r.fail(
            "3-way build",
            format!(
                "a game nobody can be dealt into was built; EVs {:?}",
                g.ev()
            ),
        );
        return r;
    }
    let brute = spec
        .folded
        .as_ref()
        .map(|(f, k)| super::spot2::listed(f, &spec.cfg.board, *k, BunchingMethod::Marginal));
    let (mut rg, _) = match spec.reference(&g, brute.clone()) {
        Ok(x) => x,
        Err(e) => {
            r.fail("3-way definition", e);
            return r;
        }
    };
    if !(rg.deals().iter().map(|h| rg.deal_weight(h)).sum::<f64>() > 0.0) {
        r.tally
            .count("spots skipped (the folded hands leave no deal)");
        return r;
    }
    if let Err(e) = super::tree3::check(&spec.cfg, &rg) {
        r.fail("3-way tree", e);
    }
    let n = rg.n;
    let street = ["flop", "turn", "river"][spec.cfg.board.len() - 3];
    if spec.seed >= gen::EDGE {
        r.tally.count(format!("edge: {}", gen::EDGE_NAMES[(spec.seed % gen::EDGES) as usize]));
    }
    r.tally.count(format!("{n} players (multiway) {street}"));
    r.tally.count(format!("multiway board {}", spec.board_kind));
    r.tally
        .count(format!("multiway algorithm {:?}", spec.algorithm));
    r.tally.count(format!("multiway showdown {:?}", spec.kind));
    for (on, name) in [
        (spec.packed, "multiway 16-bit"),
        (spec.last_iterate, "multiway low memory"),
        (spec.rake.is_some(), "multiway rake"),
        (spec.folded.is_some(), "multiway bunching"),
        (!spec.locks.is_empty(), "multiway with nodelocks"),
        (
            spec.prizes
                .as_ref()
                .is_some_and(|p| p.bounty.iter().all(|&b| b == 0.0)),
            "multiway ICM",
        ),
        (
            spec.prizes
                .as_ref()
                .is_some_and(|p| p.bounty.iter().any(|&b| b > 0.0)),
            "multiway ICM with bounties",
        ),
        (
            spec.cfg.stacks.windows(2).any(|w| w[0] != w[1]),
            "multiway unequal stacks",
        ),
    ] {
        if on {
            r.tally.count(name);
        }
    }
    let reduced = rg.lines.iter().any(Option::is_none);
    if reduced {
        r.tally.count("multiway reduced by suits");
    }
    let acts = decisions(&rg);
    // A reduced tree cannot hold a nodelock on one of several interchangeable cards (nor one that tells suits apart):
    // the engine's caller builds the full tree then (docs/reference/multiway.md).
    let locks = !reduced && !acts.is_empty();
    let variant = step_variant(spec.algorithm);
    let mut rng = 0x2545F4914F6CDD1D ^ spec.seed;
    let mccfr_refused = spec.algorithm == CfrVariant::Mccfr
        && (spec.folded.is_some()
            || g.ctx.cfg.iso_swaps.iter().any(|&x| x)
            || spec.last_iterate
            || spec.packed);
    if mccfr_refused {
        if g.mccfr(1, &mut 1).is_ok() {
            r.fail(
                "3-way refusal",
                "MCCFR ran on a game it does not support".to_string(),
            );
        }
        r.tally
            .count("MCCFR refused (bunching, suits, 16-bit rows or low memory)");
        return r;
    }
    for it in 0..spec.iterations {
        if locks && spec.apply_locks(&mut g, &acts, it, &mut r) {
            rg = match spec.reference(&g, brute.clone()) {
                Ok(x) => x.0,
                Err(e) => {
                    r.fail("3-way definition", e);
                    return r;
                }
            };
        }
        match variant {
            Some(v) if spec.steps.contains(&it) => {
                step(spec, &mut g, &rg, v, &mut r, &mut |g| g.iterate(), 1.0)
            }
            _ => {
                if let Err(e) = iterate(spec, &mut g, &mut rng) {
                    r.tally.count("MCCFR found no deal");
                    if spec.algorithm != CfrVariant::Mccfr {
                        r.fail("3-way iterate", e);
                    }
                    return r;
                }
            }
        }
        if !r.bad.is_empty() {
            return r;
        }
    }
    let (rg, prof) = match spec.reference(&g, brute.clone()) {
        Ok(x) => x,
        Err(e) => {
            r.fail("3-way definition", e);
            return r;
        }
    };
    if !frequencies(&rg, &prof, &mut r) {
        return r;
    }
    judge(spec, &g, &rg, &prof, &mut r);
    if r.bad.is_empty() {
        extra(spec, g, &rg, &prof, &acts, locks, brute, &mut r);
    }
    r
}

#[allow(clippy::too_many_arguments)]
fn extra(
    spec: &Spec3,
    mut g: Game,
    rg: &RefGame3,
    prof: &Profile3,
    acts: &[(String, usize, usize)],
    locks: bool,
    brute: Option<Rc<Folded>>,
    r: &mut Report,
) {
    let mccfr = spec.algorithm == CfrVariant::Mccfr;
    let replay = |b: &mut Game| {
        let mut rng = 0x2545F4914F6CDD1D ^ spec.seed;
        for it in 0..spec.iterations {
            if locks {
                spec.apply_locks(b, acts, it, &mut Report::new(0));
            }
            let _ = iterate(spec, b, &mut rng);
        }
    };
    match spec.extra {
        Extra3::None => {}
        Extra3::Save => {
            let mut buf = std::io::Cursor::new(vec![]);
            let settings = serde_json::json!({});
            if let Err(e) = crate::multiway::save::save(&g, &settings, &mut buf, Default::default())
            {
                return r.fail("3-way save", e);
            }
            let mut b = spec.game().unwrap();
            buf.set_position(0);
            if let Err(e) = crate::multiway::save::install(&mut b, &mut buf) {
                return r.fail("3-way save", e);
            }
            r.tally.count("multiway saves reloaded");
            if let Err(e) = same_bits(&g, &b) {
                return r.fail("3-way save", format!("reloaded: {e}"));
            }
            if !mccfr {
                for _ in 0..5 {
                    g.iterate();
                    b.iterate();
                }
                if let Err(e) = same_bits(&g, &b) {
                    r.fail("3-way save continued", e);
                }
            }
        }
        Extra3::Threads => {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()
                .unwrap();
            let b = pool.install(|| {
                let mut b = spec.game().unwrap();
                replay(&mut b);
                b
            });
            r.tally.count("multiway solves repeated on 4 threads");
            if let Err(e) = same_bits(&g, &b) {
                r.fail("3-way threads", e);
            }
        }
        Extra3::IsoTwin => {
            // Every showdown kind and the full tree from the same start: the same answers up to rounding, judged by
            // the reference on each one's own strategies.
            let mut t = spec.clone();
            t.cfg.iso_swaps = [!spec.cfg.iso_swaps[0]; 6];
            t.kind = match spec.kind {
                Kind::Fast => Kind::General,
                Kind::General => Kind::Brute,
                Kind::Brute => Kind::Fast,
            };
            if mccfr {
                return;
            }
            let mut b = t.game().unwrap();
            let (tg, _) = t.reference(&b, brute.clone()).unwrap();
            if !locks || tg.lines.iter().any(Option::is_none) {
                // Locks were skipped on the reduced twin: compare without.
                if !spec.locks.is_empty() {
                    return;
                }
            }
            replay(&mut b);
            let (tg, tp) = t.reference(&b, brute).unwrap();
            r.tally
                .count("multiway spots solved with the other suit setting and showdown kernel");
            judge(&t, &b, &tg, &tp, r);
        }
        Extra3::BestResponse => {
            if g.last_iterate || !spec.locks.is_empty() {
                return;
            }
            let p = spec.seed as usize % rg.n;
            let (gain, e) = gains(rg, prof, true);
            let want = gain[p] + e[p];
            let back = if spec.prizes.is_some() { spec.net_of(&g).1[p] } else { 0.0 };
            let said = g.install_best_response(p) - back;
            r.tally.count("multiway best responses installed");
            let (qg, q) = spec.reference(&g, brute).unwrap();
            let got = gains(&qg, &q, true).1[p];
            let bar = 2e-5 * scale(spec);
            r.bar("3-way best response installed", (got - want).abs().max((said - want).abs()), bar, || {
                format!("player {p}: plays for {got:.5}, engine says {said:.5}, best response {want:.5}")
            });
        }
        Extra3::Converge => {
            // No guarantee for 3 players: measured. A 2-way or checked-to-the-end game must get there.
            if mccfr || spec.cfg.board.len() < 5 || spec.prizes.is_some() || spec.folded.is_some() {
                return;
            }
            let (_, first) = g.exploitability();
            for _ in 0..1500 {
                g.iterate();
            }
            let (_, gain) = g.exploitability();
            let worst = gain.iter().cloned().fold(0.0, f64::max) / spec.cfg.pot as f64;
            r.tally.count("multiway spots solved on");
            if BEST_RESPONSE_HONOURS_LOCKS || spec.locks.is_empty() {
                r.tally.worst(
                    "3-way gain after 1500 more iterations (share of the pot)",
                    worst,
                    spec.seed,
                );
                if worst > 0.05 && !spec.last_iterate {
                    r.fail(
                        "3-way converges",
                        format!("gains {first:?} -> {gain:?}, pot {}", spec.cfg.pot),
                    );
                }
            }
            let (qg, q) = spec.reference(&g, brute).unwrap();
            if frequencies(&qg, &q, r) {
                judge(spec, &g, &qg, &q, r);
            }
        }
    }
}
