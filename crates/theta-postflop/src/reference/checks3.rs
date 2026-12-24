//! The 3-player counterpart of `checks`: random small spots, the engine's 3-way solver (every algorithm and showdown
//! kind) judged by the reference's side-pot payoff and best response.

use super::checks::Rng;
use super::multi::RefGame3;
use super::multi_solve::{gains, Solver3};
use super::solve::Variant;
use crate::cards::{combo_index, Card};
use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use crate::multiway::showdown::Kind;
use crate::multiway::solver::{Algorithm, Game};
use crate::multiway::tree::{Caps, StreetMenu, TreeConfig, UNIT};
use crate::range::Range;
use std::sync::Arc;

struct Chips;
impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Street3 {
    River,
    Turn,
}

/// A nodelock on the first decision: a mixed row that bets big (the largest action) about half of every hand, so the
/// players behind stop continuing and the bettor's decisions below a call or raise are a line nobody opposes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lock3 {
    None,
    BigBetAtStart,
    BigBetMidSolve,
    /// results/multiway_zero_reach_2026-12-23's lock: after one free iteration the first decision checks with every hand.
    CheckAfterOne,
}

#[derive(Clone)]
pub struct Spot3 {
    pub seed: u64,
    pub street: Street3,
    pub cfg: TreeConfig,
    pub ranges: Vec<Vec<f32>>,
    pub rake: Option<(f64, i64)>,
    pub lock: Lock3,
}

impl Spot3 {
    pub fn random(seed: u64, street: Street3, lock: Lock3) -> Spot3 {
        let mut r = Rng(seed.wrapping_mul(0xA24BAED4963EE407) | 1);
        for _ in 0..4 {
            r.next();
        }
        let len = if street == Street3::River { 5 } else { 4 };
        let mut deck: Vec<Card> = (0..52).collect();
        let mut board = vec![];
        for _ in 0..len {
            let i = r.below(deck.len());
            board.push(deck.swap_remove(i));
        }
        let mut ranges = vec![];
        for _ in 0..3 {
            let mut rg = Range::default();
            let k = 3 + r.below(if street == Street3::River { 4 } else { 2 });
            let mut n = 0;
            while n < k {
                let (a, b) = (*r.pick(&deck), *r.pick(&deck));
                if a == b {
                    continue;
                }
                rg.0[combo_index(a, b)] = *r.pick(&[1.0f32, 1.0, 0.5]);
                n += 1;
            }
            ranges.push(rg.0);
        }
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let pot = *r.pick(&[10.0, 20.0, 30.0]);
        let stacks: Vec<i64> = (0..3)
            .map(|_| u(pot * *r.pick(&[0.5, 1.0, 2.0, 3.0])))
            .collect();
        let menu_sizes = [33.0, 50.0, 75.0, 100.0];
        let menus: Vec<[StreetMenu; 3]> = (0..3)
            .map(|_| {
                let mut m = || StreetMenu {
                    bet: vec![*r.pick(&menu_sizes)],
                    raise: if r.chance(0.5) {
                        vec![*r.pick(&[60.0, 100.0])]
                    } else {
                        vec![]
                    },
                    allin: r.chance(0.5),
                };
                [m(), m(), m()]
            })
            .collect();
        let cfg = TreeConfig {
            board,
            pot: u(pot),
            stacks,
            menus,
            cap: 1 + r.below(2) as u32,
            allin_threshold: 0.0,
            caps: Caps::default(),
            round_to: 1,
            chip: UNIT,
            sit_out: vec![false; 3],
            iso_swaps: [false; 6],
        };
        let rake = r.chance(0.3).then(|| (0.05, *r.pick(&[u(0.5), u(50.0)])));
        Spot3 {
            seed,
            street,
            cfg,
            ranges,
            rake,
            lock,
        }
    }

    /// The 3-way river of results/multiway_zero_reach_2026-12-23 (Ks7d2c9h4s, pot 10, 40 behind each, one 75 % bet or all-in,
    /// cap 1, no ante, chip EV; examples/multiway_zero_reach.rs `river`).
    pub fn river_repro(lock: Lock3) -> Spot3 {
        let u = |x: f64| (x * UNIT as f64).round() as i64;
        let menu = StreetMenu {
            bet: vec![75.0],
            raise: vec![],
            allin: true,
        };
        let cfg = TreeConfig {
            board: crate::cards::parse_board("Ks7d2c9h4s").unwrap(),
            pot: u(10.0),
            stacks: vec![u(40.0); 3],
            menus: vec![[menu.clone(), menu.clone(), menu]; 3],
            cap: 1,
            allin_threshold: 0.0,
            caps: Caps::default(),
            round_to: UNIT,
            chip: UNIT,
            sit_out: vec![false; 3],
            iso_swaps: [false; 6],
        };
        let texts = [
            "KQs,KJs,K9s,A7s,77,99,QJs,JTs,T8s,65s,A5s,QTo",
            "AK,KT,98s,97s,88,TT,JJ,Q9s,A2s,76s",
            "AA,K8s,KJo,A9s,T9s,22,44,QQ,J9s,53s",
        ];
        let ranges = texts.iter().map(|t| Range::parse(t).unwrap().0).collect();
        Spot3 {
            seed: 0,
            street: Street3::River,
            cfg,
            ranges,
            rake: None,
            lock,
        }
    }

    pub fn payoff(&self) -> PayoffModel {
        PayoffModel {
            value: Arc::new(Chips),
            seat: vec![0, 1, 2],
            behind: self.cfg.stacks.clone(),
            pot: self.cfg.pot,
            rake: self.rake.map(|(fraction, cap)| RakeRule { fraction, cap }),
            baseline: self.cfg.stacks.iter().map(|&s| s as f64).collect(),
        }
    }

    pub fn game(&self, kind: Kind) -> Result<Game, String> {
        Game::new(
            self.cfg.clone(),
            &self.ranges,
            &self.payoff(),
            kind,
            1 << 30,
        )
    }

    /// Lock the first decision when due (`iteration` iterations done); true if it did.
    pub fn apply_lock(&self, g: &mut Game) -> bool {
        let due = match self.lock {
            Lock3::None => return false,
            Lock3::BigBetAtStart => g.iterations == 0,
            Lock3::BigBetMidSolve => g.iterations == 10,
            Lock3::CheckAfterOne => g.iterations == 1,
        };
        if !due {
            return false;
        }
        let crate::multiway::tree::Node::Action(root) = &g.root else {
            return false;
        };
        let (player, k) = (root.player, root.actions.len());
        if k < 2 {
            return false;
        }
        if self.lock == Lock3::CheckAfterOne {
            let strategy: Vec<Vec<f32>> = (0..k)
                .map(|a| vec![if a == 0 { 1.0 } else { 0.0 }; 1326])
                .collect();
            return g.lock("", player, &strategy, &[true; 1326]).is_ok();
        }
        let mut r = Rng(self.seed ^ 0xB16B00B5);
        let strategy: Vec<Vec<f32>> = (0..k)
            .map(|a| {
                (0..1326)
                    .map(|_| {
                        if a == k - 1 {
                            1.0 + r.below(3) as f32
                        } else {
                            r.below(3) as f32 * 0.5
                        }
                    })
                    .collect()
            })
            .collect();
        g.lock("", player, &strategy, &[true; 1326]).is_ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path3 {
    pub algorithm: Algorithm,
    pub kind: Kind,
}

impl Path3 {
    pub fn name(&self) -> String {
        format!(
            "3-way {} / {:?}",
            Algorithm::NAMES
                .iter()
                .zip(ALGS.iter())
                .find(|(_, a)| **a == self.algorithm)
                .map_or("?", |(n, _)| n),
            self.kind
        )
    }
}

const ALGS: [Algorithm; 11] = [
    Algorithm::Dcfr,
    Algorithm::DcfrPf,
    Algorithm::CfrPlus,
    Algorithm::DcfrPlus,
    Algorithm::PcfrPlus,
    Algorithm::SapcfrPlus,
    Algorithm::ApcfrPlus,
    Algorithm::ApdcfrPlus,
    Algorithm::Linear,
    Algorithm::Vanilla,
    Algorithm::Mccfr,
];

pub struct Outcome3 {
    pub path: Path3,
    pub iterations: u32,
    /// Largest best-response gain, reference and engine (units); per-player gains and EVs.
    pub gain_reference: Vec<f64>,
    pub gain_engine: Vec<f64>,
    pub ev_reference: Vec<f64>,
    pub ev_engine: Vec<f64>,
    pub pot: f64,
    /// The reference's gains when a nodelocked hand cannot deviate (the heads-up engine's convention); `gain_reference` lets
    /// every hand deviate, as the 3-way engine does (README: finding).
    pub gain_honouring_locks: Vec<f64>,
}

/// The engine's 3-way solver is f32: the bar for its numbers against the reference's f64 (share of the pot).
pub const AGREE3: f64 = 2e-4;

pub fn run3(spot: &Spot3, path: Path3, target: f64, max_iters: u32) -> Result<Outcome3, String> {
    let mut g = spot.game(path.kind)?;
    g.algorithm = path.algorithm;
    run3_game(spot, g, path, target, max_iters)
}

fn run3_game(
    spot: &Spot3,
    mut g: Game,
    path: Path3,
    target: f64,
    max_iters: u32,
) -> Result<Outcome3, String> {
    let pot = spot.cfg.pot as f64;
    let mut locked = spot.apply_lock(&mut g);
    let mut n = 0;
    loop {
        for _ in 0..10 {
            g.iterate();
            n += 1;
            locked |= spot.apply_lock(&mut g);
        }
        let (_, gain) = g.exploitability();
        // With a lock the engine's gain of the locked player never falls (it counts his deviation from the lock): a locked spot
        // runs its `max_iters` and the reference judges the result.
        let worst = gain.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        if (worst <= target * pot && spot.lock == Lock3::None) || n >= max_iters {
            break;
        }
    }
    if !locked && spot.lock != Lock3::None {
        return Err(format!(
            "seed {}: the {:?} lock was not applied",
            spot.seed, spot.lock
        ));
    }
    judge3(spot, &g, path, n)
}

/// The reference's reading of the strategy a 3-way game holds (after any solver wrote its state back), next to the engine's.
pub fn judge3(spot: &Spot3, g: &Game, path: Path3, iterations: u32) -> Result<Outcome3, String> {
    let pot = spot.cfg.pot as f64;
    let n = iterations;
    let (ev_engine, gain_engine) = g.exploitability();
    let (rg, prof) = RefGame3::from_game(g, spot.rake, spot.cfg.pot)?;
    let (gain_reference, ev_reference) = gains(&rg, &prof, false);
    let (gain_honouring_locks, _) = gains(&rg, &prof, true);
    Ok(Outcome3 {
        path,
        iterations: n,
        gain_reference,
        gain_engine,
        ev_reference,
        ev_engine,
        pot,
        gain_honouring_locks,
    })
}

impl Outcome3 {
    pub fn verdict(&self, target: f64) -> Result<(), String> {
        let p = self.pot;
        let mut bad = vec![];
        // Finding F1: the engine's best response lets a locked hand deviate; its fix (branch theta-3way-nodelocks) makes it keep
        // its row. Either convention is right here, whole vector at a time (without a lock they are the same); once the fix
        // is in, only `gain_honouring_locks` is, and `the_3way_best_response_honours_nodelocks` loses its `ignore`.
        let agrees = |g: &[f64]| {
            g.iter()
                .zip(&self.gain_engine)
                .all(|(a, b)| (a - b).abs() <= AGREE3 * p)
        };
        let gains_agree = agrees(&self.gain_reference) || agrees(&self.gain_honouring_locks);
        for q in 0..self.gain_reference.len() {
            if !gains_agree && (self.gain_reference[q] - self.gain_engine[q]).abs() > AGREE3 * p {
                bad.push(format!(
                    "player {q} gain: reference {:.4} != engine {:.4}",
                    self.gain_reference[q], self.gain_engine[q]
                ));
            }
            if (self.ev_reference[q] - self.ev_engine[q]).abs() > AGREE3 * p {
                bad.push(format!(
                    "player {q} EV: reference {:.4} != engine {:.4}",
                    self.ev_reference[q], self.ev_engine[q]
                ));
            }
        }
        let worst = self
            .gain_honouring_locks
            .iter()
            .cloned()
            .fold(f64::NEG_INFINITY, f64::max);
        if worst > target * p {
            bad.push(format!(
                "not within the target: largest reference gain {:.4} ({:.4} % of the pot) after {} iterations, target {:.4} %",
                worst,
                worst / p * 100.0,
                self.iterations,
                target * 100.0
            ));
        }
        if bad.is_empty() {
            Ok(())
        } else {
            Err(format!("{}: {}", self.path.name(), bad.join("; ")))
        }
    }
}

/// Step agreement (check c) for 3 players: the engine's `Algorithm::Vanilla` / `Dcfr` against the reference's plain CFR /
/// DCFR, one iteration at a time from the engine's own state (see `checks::step_agreement`): the worst relative
/// difference of the regrets and of the strategy sums over `n` iterations, on entries the reference's pass touched.
/// Regret differences are relative to 1 + 1 % of the pot + the regret: the engine adds f32 values of the size of the pot, so a
/// regret that is exactly 0 comes out as rounding noise of about 1e-7 of the pot.
pub fn step_agreement3(spot: &Spot3, n: u32, variant: Variant) -> Result<(f64, f64), String> {
    let mut g = spot.game(Kind::General)?;
    g.algorithm = match variant {
        Variant::Vanilla => Algorithm::Vanilla,
        Variant::Dcfr => Algorithm::Dcfr,
        Variant::PlusLinear | Variant::PlusScaled => Algorithm::CfrPlus,
        Variant::Linear => Algorithm::Linear,
        Variant::DcfrPlus => Algorithm::DcfrPlus,
        Variant::DcfrG3 | Variant::DcfrG4 => return Err("the 3-way solver has no gamma 3 or 4".into()),
    };
    let (rg, _) = RefGame3::from_game(&g, spot.rake, spot.cfg.pot)?;
    let read = |g: &Game| -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
        let mut r = vec![];
        let mut s = vec![];
        crate::multiway::tree::walk(&g.root, UNIT, &mut vec![], &mut |_, a| {
            let (rr, ss) = a.state();
            r.push(rr.iter().map(|&x| x as f64).collect::<Vec<f64>>());
            s.push(ss.iter().map(|&x| x as f64).collect::<Vec<f64>>());
        });
        (r, s)
    };
    // Engine decisions in pre-order -> the reference's node indices.
    let act_ids: Vec<usize> = rg
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, super::multi::RNode3::Act { .. }))
        .map(|(i, _)| i)
        .collect();
    let expand = |v: Vec<Vec<f64>>| -> Vec<Vec<f64>> {
        let mut out = vec![vec![]; rg.nodes.len()];
        for (k, x) in v.into_iter().enumerate() {
            out[act_ids[k]] = x;
        }
        out
    };
    let mut s = Solver3::new(&rg, variant);
    let (mut dr, mut ds) = (0.0f64, 0.0f64);
    for t in 0..n {
        let (r0, s0) = read(&g);
        s.load(expand(r0), expand(s0), t);
        g.iterate();
        s.iterate();
        let (r1, s1) = read(&g);
        let (r1, s1) = (expand(r1), expand(s1));
        for i in 0..rg.nodes.len() {
            for x in 0..r1[i].len() {
                if !s.touched[i][x] {
                    continue;
                }
                let floor = 1.0 + 0.01 * spot.cfg.pot as f64;
                dr = dr.max((r1[i][x] - s.regrets[i][x]).abs() / (floor + r1[i][x].abs()));
                ds = ds.max((s1[i][x] - s.sums[i][x]).abs() / (1.0 + s1[i][x].abs()));
            }
        }
    }
    Ok((dr, ds))
}
