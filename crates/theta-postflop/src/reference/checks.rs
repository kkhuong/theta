//! The checks the reference exists for: random small spots, every fast path's strategy, judged by the reference's own
//! best response (results/reference_solver_2026-12-23). Shared by the tests and `examples/reference_check.rs`.

use theta_runtime::error::Error;
use theta_runtime::err;
use super::{ev, exploitability, Profile, RefGame, Solver, Variant};
use crate::cards::{combo_index, Card};
use crate::kernel::CfrVariant;
use crate::range::Range;
use crate::solver::BuildOptions;
use crate::tree::TreeConfig;
use crate::Game;

/// A tiny deterministic generator (xorshift64*), so a failing seed reproduces anywhere.
pub struct Rng(pub u64);

impl Rng {
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Street {
    River,
    Turn,
}

/// A nodelock that keeps the other player from ever calling or raising (a pure-fold row on every hand) at a decision
/// facing a bet: everything below the raise or the call is a line one player's whole range has left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lock {
    None,
    /// Locked before the first iteration.
    FoldAtStart,
    /// Locked after 10 iterations (the lock restarts the averages).
    FoldMidSolve,
    /// The first player's opening decision locked to a mixed row that bets big (the largest action) with about half of
    /// every hand: the other player stops calling it, and the bettor's decisions below the call are a line nobody
    /// opposes (the shape of results/zero_reach_fix_2026-12-23's nodelock repro). Before the first iteration.
    BigBetAtStart,
    /// The same lock after 10 iterations.
    BigBetMidSolve,
    /// The row of results/zero_reach_fix_2026-12-23's repro (tests/nodelock_unreached.rs) at the first decision, before the first iteration.
    ReproRow,
}

#[derive(Clone, Debug)]
pub struct Spot {
    pub seed: u64,
    pub street: Street,
    pub cfg: TreeConfig,
    pub ranges: [Range; 2],
    pub rake: Option<(f64, f64)>,
    pub lock: Lock,
}

impl Spot {
    pub fn random(seed: u64, street: Street, lock: Lock) -> Spot {
        let mut r = Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
        for _ in 0..4 {
            r.next();
        }
        let len = if street == Street::River { 5 } else { 4 };
        let mut deck: Vec<Card> = (0..52).collect();
        let mut board = vec![];
        for _ in 0..len {
            let i = r.below(deck.len());
            board.push(deck.swap_remove(i));
        }
        let mut ranges = [Range::default(), Range::default()];
        for rg in ranges.iter_mut() {
            let k = 4 + r.below(if street == Street::River { 9 } else { 6 });
            let mut n = 0;
            while n < k {
                let (a, b) = (*r.pick(&deck), *r.pick(&deck));
                if a == b {
                    continue;
                }
                let w = *r.pick(&[1.0f32, 1.0, 1.0, 0.5, 0.25]);
                rg.0[combo_index(a, b)] = w;
                n += 1;
            }
        }
        let pot = *r.pick(&[60.0, 100.0, 140.0]);
        let stack = pot * *r.pick(&[0.6, 1.0, 1.5, 2.5]);
        let mut cfg = TreeConfig {
            board,
            pot,
            eff_stack: stack,
            cap: 2 + r.below(2) as u32,
            ..Default::default()
        };
        let menu = [33.0, 50.0, 75.0, 100.0, 150.0];
        for p in 0..2 {
            for st in 0..3 {
                let mut bet = vec![];
                for _ in 0..1 + r.below(2) {
                    let s = *r.pick(&menu);
                    if !bet.contains(&s) {
                        bet.push(s);
                    }
                }
                cfg.sizes[p][st].bet = bet;
                cfg.sizes[p][st].raise = vec![*r.pick(&[50.0, 100.0])];
                cfg.sizes[p][st].allin = r.chance(0.6);
            }
        }
        let rake = r.chance(0.25).then(|| (0.05, *r.pick(&[3.0, 100.0])));
        Spot {
            seed,
            street,
            cfg,
            ranges,
            rake,
            lock,
        }
    }

    /// The narrow 4-bet pot of tests/nodelock_unreached.rs (Ks7d2c4h, pot 4,400, 3,000 behind, no ante, cap 2, b66 and all-in).
    pub fn repro(lock: Lock) -> Spot {
        let mut cfg = TreeConfig {
            board: crate::cards::parse_board("Ks 7d 2c 4h").unwrap(),
            pot: 4400.0,
            eff_stack: 3000.0,
            cap: 2,
            ..Default::default()
        };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![66.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let ranges = [
            Range::parse("QQ+,AKs,AKo,A5s").unwrap(),
            Range::parse("QQ+,AKs,AKo").unwrap(),
        ];
        Spot {
            seed: 0,
            street: Street::Turn,
            cfg,
            ranges,
            rake: None,
            lock,
        }
    }

    /// The repro's family: a random turn card set, narrow strong ranges, low SPR, b66 and all-in, cap 2, a locked first decision.
    pub fn random_narrow(seed: u64, lock: Lock) -> Spot {
        let mut r = Rng(seed.wrapping_mul(0xD6E8FEB86659FD93) | 1);
        for _ in 0..4 {
            r.next();
        }
        let mut s = Spot::repro(lock);
        s.seed = seed;
        let mut deck: Vec<Card> = (0..52).collect();
        let mut board = vec![];
        for _ in 0..4 {
            let i = r.below(deck.len());
            board.push(deck.swap_remove(i));
        }
        s.cfg.board = board;
        let menu = [
            "QQ+,AKs,AKo,A5s",
            "JJ+,AQs+,AKo",
            "TT+,AJs+,KQs,AQo+",
            "99+,AJs+,KQs,AKo,76s",
            "QQ+,AKs",
        ];
        s.ranges = [
            Range::parse(r.pick(&menu)).unwrap(),
            Range::parse(r.pick(&menu)).unwrap(),
        ];
        s.cfg.pot = 4400.0;
        s.cfg.eff_stack = *r.pick(&[1500.0, 3000.0, 4500.0]);
        s
    }

    pub fn game(&self, isomorphic: bool) -> Game {
        let mut g = Game::with_options(
            self.cfg.clone(),
            [&self.ranges[0], &self.ranges[1]],
            BuildOptions {
                compressed: false,
                isomorphic,
            },
        )
        .expect("spot builds");
        if let Some((f, c)) = self.rake {
            g.rake_fraction = f;
            g.rake_cap = c;
        }
        g
    }

    /// A decision facing a bet, picked by the seed: (path, actions x hands pure-fold row).
    fn fold_lock(&self, g: &Game) -> Option<(String, Vec<f32>)> {
        let rg = RefGame::from_game(g).ok()?;
        let mut cands = vec![];
        for (i, n) in rg.nodes.iter().enumerate() {
            if let super::game::RNode::Act { player, kids, .. } = n {
                let toks = g.children_at(&rg.paths[i]).ok()?;
                if toks.first().map(String::as_str) == Some("f") && kids.len() > 1 {
                    cands.push((i, *player, kids.len()));
                }
            }
        }
        if cands.is_empty() {
            return None;
        }
        let (i, player, k) = cands[(self.seed as usize / 7) % cands.len()];
        let n = rg.hands[player].len();
        let mut row = vec![0.0f32; k * n];
        for x in row.iter_mut().take(n) {
            *x = 1.0; // action 0 is the fold
        }
        Some((rg.paths[i].clone(), row))
    }

    fn repro_row(&self, g: &Game) -> Option<(String, Vec<f32>)> {
        let k = g.children_at("r:0").ok()?.len();
        let n = g.t.hands[0].len();
        Some((
            "r:0".into(),
            (0..k * n)
                .map(|x| 1.0 + ((x % n) * 3 + x / n) as f32 % 4.0)
                .collect(),
        ))
    }

    fn big_bet_lock(&self, g: &Game) -> Option<(String, Vec<f32>)> {
        let toks = g.children_at("r:0").ok()?;
        let k = toks.len();
        if k < 2 {
            return None;
        }
        let n = g.t.hands[0].len();
        let mut r = Rng(self.seed ^ 0xB16B00B5);
        let mut row = vec![0.0f32; k * n];
        for h in 0..n {
            for a in 0..k {
                row[a * n + h] = if a == k - 1 {
                    1.0 + r.below(3) as f32
                } else {
                    r.below(3) as f32 * 0.5
                };
            }
        }
        Some(("r:0".into(), row))
    }

    /// Apply the spot's lock (if any) to a game that has run `iteration` iterations; true if it did.
    pub fn apply_lock(&self, g: &mut Game) -> bool {
        let due = match self.lock {
            Lock::None => return false,
            Lock::FoldAtStart | Lock::BigBetAtStart | Lock::ReproRow => g.iteration == 0,
            Lock::FoldMidSolve | Lock::BigBetMidSolve => g.iteration == 10,
        };
        if !due {
            return false;
        }
        let lock = if self.lock == Lock::ReproRow {
            self.repro_row(g)
        } else if matches!(self.lock, Lock::BigBetAtStart | Lock::BigBetMidSolve) {
            self.big_bet_lock(g)
        } else {
            self.fold_lock(g)
        };
        match lock {
            Some((path, row)) => g.lock_strategy(&path, &row, None).is_ok(),
            None => false,
        }
    }
}

/// How a fast path runs its iterations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    /// `Game::iterate`: the fast DCFR walk.
    FastDcfr,
    /// `Game::iterate_reference`: the engine's f64 walk.
    F64Reference,
    /// `iterate` with another CFR variant of the fast kernel.
    Variant(CfrVariant),
    /// The fast DCFR on the isomorphic build.
    Isomorphic,
    /// A GPU kernel (Metal, CubeCL) that solved the game and wrote it back (`gpu_tests`).
    Gpu(&'static str),
}

impl Walk {
    pub fn name(&self) -> String {
        match self {
            Walk::FastDcfr => "fast::walk (DCFR)".into(),
            Walk::F64Reference => "f64 reference walk".into(),
            Walk::Variant(v) => format!("walk by {}", v.name()),
            Walk::Isomorphic => "fast::walk, isomorphic build".into(),
            Walk::Gpu(k) => format!("GPU kernel {k}"),
        }
    }
}

pub struct Outcome {
    pub walk: Walk,
    pub iterations: u32,
    /// The reference best response's exploitability of the strategy the walk produced, chips.
    pub reference: f64,
    /// The engine's own f64 exploitability of the same strategy (`Game::exploitability`).
    pub engine: f64,
    /// The engine's fast (f32) exploitability (`Game::exploitability_fast`).
    pub engine_fast: f64,
    /// Both players' EV under the strategy: reference, engine (`Game::ev`).
    pub ev_reference: [f64; 2],
    pub ev_engine: [f64; 2],
    pub pot: f64,
}

/// Run `walk` on the spot until the engine's own exploitability is under `target` (a share of the pot) or `max_iters`
/// iterations, then read the strategy with the reference.
pub fn run_walk(spot: &Spot, walk: Walk, target: f64, max_iters: u32) -> Outcome {
    let mut g = spot.game(walk == Walk::Isomorphic);
    if let Walk::Variant(v) = walk {
        g.set_cfr_variant(v);
    }
    let pot = g.cfg.pot;
    let mut locked = spot.apply_lock(&mut g);
    let mut n = 0;
    loop {
        for _ in 0..20 {
            match walk {
                Walk::F64Reference => g.iterate_reference(),
                _ => g.iterate(),
            }
            n += 1;
            locked |= spot.apply_lock(&mut g);
        }
        let e = if walk == Walk::F64Reference {
            g.exploitability().0
        } else {
            g.exploitability_fast().0
        };
        if e <= target * pot || n >= max_iters {
            break;
        }
    }
    // A lock that was refused would leave an unlocked spot, which passes without checking what the family is for.
    assert!(
        locked || spot.lock == Lock::None,
        "seed {}: the {:?} lock was not applied",
        spot.seed,
        spot.lock
    );
    judge(&g, walk, n)
}

/// The reference's reading of the strategy a game holds (after any solver, CPU or GPU, wrote its state), next to the engine's.
pub fn judge(g: &Game, walk: Walk, iterations: u32) -> Outcome {
    let pot = g.cfg.pot;
    let engine = g.exploitability().0;
    let engine_fast = g.exploitability_fast().0;
    let ev_engine = g.ev();
    let rg = RefGame::from_game(g).expect("definition");
    let prof = Profile::from_game(&rg, g).expect("strategies");
    let reference = exploitability(&rg, &prof).0;
    let ev_reference = ev(&rg, &prof);
    Outcome {
        walk,
        iterations,
        reference,
        engine,
        engine_fast,
        ev_reference,
        ev_engine,
        pot,
    }
}

/// The bars (fractions of the pot). The engine's f64 readers and the reference see the same f32 strategy: they agree
/// to rounding. `exploitability_fast` and `ev_fast` run on f32 sums: the documented f32 bar.
pub const AGREE_F64: f64 = 2e-6;
pub const AGREE_F32: f64 = 1e-3;

impl Outcome {
    /// `Err` with the numbers when any of the checks fails (accuracy `target` as a share of the pot).
    pub fn verdict(&self, target: f64) -> Result<(), Error> {
        let p = self.pot;
        let mut bad = vec![];
        if (self.reference - self.engine).abs() > AGREE_F64 * p {
            bad.push(format!(
                "reference exploitability {:.6} != engine f64 {:.6}",
                self.reference, self.engine
            ));
        }
        if (self.reference - self.engine_fast).abs() > AGREE_F32 * p {
            bad.push(format!(
                "reference exploitability {:.6} != engine f32 {:.6}",
                self.reference, self.engine_fast
            ));
        }
        for q in 0..2 {
            if (self.ev_reference[q] - self.ev_engine[q]).abs() > AGREE_F64 * p {
                bad.push(format!(
                    "player {q} EV: reference {:.6} != engine {:.6}",
                    self.ev_reference[q], self.ev_engine[q]
                ));
            }
        }
        if self.reference > target * p {
            bad.push(format!(
                "the strategy is not within the target: reference exploitability {:.6} ({:.4} % of the pot) after {} iterations, target {:.4} %",
                self.reference,
                self.reference / p * 100.0,
                self.iterations,
                target * 100.0
            ));
        }
        if bad.is_empty() {
            Ok(())
        } else {
            Err(err!(
                "{} on seed spot {:?}: {}",
                self.walk.name(),
                self.walk,
                bad.join("; ")
            ))
        }
    }
}

/// Value agreement: the game values at the engine's solved strategy and at the reference's own converged solve lie
/// within the sum of the two exploitabilities (each player's value is within one exploitability of the game value).
pub fn value_agreement(spot: &Spot, target: f64) -> Result<String, Error> {
    let g = {
        let mut g = spot.game(false);
        spot.apply_lock(&mut g);
        let mut n = 0;
        while n < 1500 {
            for _ in 0..20 {
                g.iterate();
                n += 1;
                spot.apply_lock(&mut g);
            }
            if g.exploitability_fast().0 <= target * g.cfg.pot {
                break;
            }
        }
        g
    };
    let rg = RefGame::from_game(&g)?;
    let theirs = Profile::from_game(&rg, &g)?;
    let (e_eng, _) = exploitability(&rg, &theirs);
    let v_eng = ev(&rg, &theirs);
    let mut s = Solver::new(&rg, Variant::PlusLinear);
    let mut done = 0;
    while done < 3000 {
        s.run(100);
        done += 100;
        if s.exploitability() <= target * g.cfg.pot * 0.5 {
            break;
        }
    }
    let mine = s.average();
    let (e_ref, _) = exploitability(&rg, &mine);
    let v_ref = ev(&rg, &mine);
    for q in 0..2 {
        let gap = (v_eng[q] - v_ref[q]).abs();
        if gap > e_eng + e_ref + 1e-9 {
            return Err(err!(
                "player {q}: value {:.5} (engine) vs {:.5} (reference solve) differ by {gap:.5} > exploitabilities {e_eng:.5} + {e_ref:.5}",
                v_eng[q], v_ref[q]
            ));
        }
    }
    Ok(format!(
        "values engine {:.4}/{:.4}, reference {:.4}/{:.4}; exploitability {e_eng:.5} (engine) + {e_ref:.5} (reference), {done} reference iterations",
        v_eng[0], v_eng[1], v_ref[0], v_ref[1]
    ))
}

/// Step agreement (check c): the engine's DCFR walks (`iterate` = `fast::walk`, or `iterate_reference`) against the
/// reference's DCFR, one iteration at a time: before every iteration the reference takes over the engine's regrets and
/// strategy sums (so an exact tie that f32 breaks the other way cannot grow), both run the iteration, and the new
/// regrets and sums are compared. Returns the worst `|difference| / (1 + |engine value|)` over `n` iterations, of the
/// regrets and of the strategy sums, over every decision of the full tree.
pub fn step_agreement(spot: &Spot, n: u32, f64_walk: bool) -> (f64, f64) {
    let mut g = spot.game(false);
    let rg = RefGame::from_game(&g).expect("definition");
    let read = |g: &Game| -> (Vec<Vec<f64>>, Vec<Vec<f64>>) {
        let mut r = vec![vec![]; rg.nodes.len()];
        let mut s = vec![vec![]; rg.nodes.len()];
        for (i, node) in rg.nodes.iter().enumerate() {
            if let super::game::RNode::Act { .. } = node {
                if let crate::tree::Node::Action(a) = g.walk_path(&rg.paths[i]).expect("path").node
                {
                    r[i] = a.regrets.iter().map(|&x| x as f64).collect();
                    s[i] = a.strat_sum.iter().map(|&x| x as f64).collect();
                }
            }
        }
        (r, s)
    };
    let mut s = Solver::new(&rg, Variant::Dcfr);
    let (mut dr, mut ds) = (0.0f64, 0.0f64);
    for t in 0..n {
        let (r0, s0) = read(&g);
        s.load(r0, s0, t);
        if f64_walk {
            g.iterate_reference();
        } else {
            g.iterate();
        }
        s.iterate();
        let (r1, s1) = read(&g);
        for i in 0..rg.nodes.len() {
            for x in 0..r1[i].len() {
                if !s.touched[i][x] {
                    continue; // a subtree nobody reached this iteration: the engine does not discount it (README)
                }
                dr = dr.max((r1[i][x] - s.regrets[i][x]).abs() / (1.0 + r1[i][x].abs()));
                ds = ds.max((s1[i][x] - s.sums[i][x]).abs() / (1.0 + s1[i][x].abs()));
            }
        }
    }
    (dr, ds)
}
