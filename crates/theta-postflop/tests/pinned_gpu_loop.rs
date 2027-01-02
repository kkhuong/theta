//! The 3-way GPU solve's own loop (`gpu_multiway_plan::run`) on any machine: a stand-in for the device that iterates on the
//! CPU. It stops where the CPU's loop (`multiway::run::run`) stops, at the same answer, and no check is lost between them: what
//! one loop for both has to keep.

use theta_runtime::error::Error;
use std::sync::Arc;

use theta_postflop::cards::parse_board;
use theta_postflop::convergence::GuardConfig;
use theta_postflop::gpu_multiway_plan::{self, Solver3};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::run::{self, Plan};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{TreeConfig, UNIT};
use theta_postflop::tree::StreetSizes;
use theta_postflop::range::Range;

struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / UNIT as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn game(last_iterate: bool) -> Game {
    let stacks = vec![20 * UNIT, 25 * UNIT, 30 * UNIT];
    let menu = StreetSizes { bet: vec![75.0], raise: vec![100.0], allin: false, ..Default::default() };
    let cfg = TreeConfig {
        board: parse_board("Ks7s2c4c9h").unwrap(), pot: 10 * UNIT, stacks: stacks.clone(), menus: vec![[menu.clone(), menu.clone(), menu]; 3], cap: 2,
        allin_threshold: 0.0, allin_commit: [0.0; 3], caps: Default::default(), round_to: UNIT, chip: UNIT, sit_out: vec![false; 3], iso_swaps: [false; 6],
    };
    let pay = PayoffModel::new(Arc::new(Chips), vec![0, 1, 2], stacks, 10 * UNIT, Default::default(), None, UNIT).unwrap();
    let r: Vec<Vec<f32>> = ["AA,KK,AKs,QJs", "QQ,AQs,KQs,JTs", "99,A5s,T9s,AJs"].iter().map(|r| Range::parse(r).unwrap().0).collect();
    let mut g = Game::new_with(cfg, &r, &pay, Kind::Fast, 1 << 30, Some(false)).unwrap();
    if last_iterate {
        g.set_last_iterate();
    }
    g
}

/// A device that is a second game on the CPU. `most`: iterations a call takes. `calls`: how it was asked.
struct Stand {
    g: Game,
    most: u32,
    calls: Vec<u32>,
}

impl Solver3 for Stand {
    fn iteration(&self) -> u32 {
        self.g.iterations
    }
    fn iterate(&mut self, count: u32) -> Result<(), Error> {
        assert!(count > 0 && count <= self.most, "{count} iterations asked for");
        self.calls.push(count);
        (0..count).for_each(|_| self.g.iterate());
        Ok(())
    }
    fn most_per_call(&self) -> u32 {
        self.most
    }
    fn exploitability(&mut self, _: &Game, _: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), Error> {
        Ok(self.g.exploitability())
    }
    /// No case here has a lock.
    fn relock(&mut self, _: &Game) -> Result<(), Error> {
        Ok(())
    }
    /// The same solve again: the same bits.
    fn write_back(&mut self, game: &mut Game) -> Result<(), Error> {
        while game.iterations < self.g.iterations {
            game.iterate();
        }
        Ok(())
    }
}

#[test]
fn the_gpu_loop_stops_where_the_cpu_loop_does() {
    // (last iterate, target %, most iterations, checks every)
    for (last, target, iterations, every) in [
        (false, Some(0.5), 300, 10),
        // No iteration at all, a limit that is no check point, and one the target does not reach.
        (false, Some(0.5), 0, 10),
        (false, None, 47, 10),
        (false, Some(1e-6), 60, 25),
        // The last iterate, with the spike guard; a target it meets, and a limit it may stand high at.
        (true, Some(0.5), 300, 10),
        (true, Some(1e-3), 30, 5),
    ] {
        let plan = Plan {
            iterations, every, target_pct: target.unwrap_or(0.0), stop_at_target: target.is_some(), pot: 10.0, mccfr_samples: 0, unlock_at: vec![],
            guard: GuardConfig::for_last_iterate(last),
        };
        let mut cpu = game(last);
        let mut seen = vec![];
        let out = run::run(&mut cpu, &plan, &mut |s| seen.extend(s.check.iter().map(|c| (c.iteration, c.max_gain.to_bits())))).unwrap();
        for most in [1, 7, u32::MAX] {
            let what = format!("last iterate {last}, target {target:?}, {iterations} by {every}, {most} a call");
            let mut s = Stand { g: game(last), most, calls: vec![] };
            let (mut g, mut on_gpu) = (game(last), vec![]);
            let got = gpu_multiway_plan::run(&mut s, &mut g, &plan, true, &mut |s| on_gpu.extend(s.check.iter().map(|c| (c.iteration, c.max_gain.to_bits())))).unwrap();
            assert_eq!(on_gpu, seen, "{what}: the checks");
            assert_eq!((g.iterations, &got.ev, &got.gain), (cpu.iterations, &out.ev, &out.gain), "{what}");
            assert_eq!((got.guard.ending, got.guard.extension), (out.guard.ending, out.guard.extension), "{what}: how it ended");
            // Nothing is read between checks: with no limit a call takes them all.
            assert!(most < u32::MAX || s.calls.len() == seen.len(), "{what}: {} calls for {} checks", s.calls.len(), seen.len());
        }
    }
}
