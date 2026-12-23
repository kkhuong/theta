//! The preflop Monte Carlo GPU path's tests that run everywhere: the twin's pieces against the CPU engine's, the plan's
//! checks, and the twin's whole runs against the CPU engine's run-to-run spread. The device backends' tests
//! (`cubecl_backend::tests`, `metal::tests`) compare their logs with the twin's.

use super::accuracy::{self, gap, spread};
use super::reference::{eval7, run, Reference, Stream};
use super::*;
use crate::mc::McSolver;

/// A spot's solver and its plan.
pub(crate) fn plan_of(spot: &accuracy::Spot, runouts: u32) -> (McSolver, Plan) {
    let s = spot.solver(1, runouts);
    let p = s.gpu_plan().unwrap_or_else(|e| panic!("{}: {e}", spot.name));
    (s, p)
}

#[test]
fn eval7_is_the_cpu_evaluator() {
    let plan = accuracy::spots(true)[0].solver(1, 1).gpu_plan().unwrap();
    let mut rng = Stream { key: 12345, ctr: 0 };
    let mut seen = [0u32; 9];
    for round in 0..600_000 {
        // Seven distinct cards; every third set is drawn from few ranks or one suit so that flushes, quads and full houses
        // are common.
        let mut set = 0u64;
        let mut cards = [0u32; 7];
        let (ranks, suits) = match round % 3 {
            0 => (13, 4),
            1 => (5, 4),
            _ => (13, 2),
        };
        for c in cards.iter_mut() {
            loop {
                let card = rng.below(ranks) * 4 + rng.below(suits);
                if set >> card & 1 == 0 {
                    set |= 1 << card;
                    *c = card;
                    break;
                }
            }
        }
        let want = crate::eval::evaluate(set);
        let got = eval7(&cards, &plan.evtab, &plan.hashoff);
        assert_eq!(got as i16, want, "{cards:?}");
        seen[crate::eval::strength_category(want) as usize] += 1;
    }
    assert!(seen.iter().all(|&n| n > 100), "every category: {seen:?}");
}

#[test]
fn the_stream_is_uniform_and_distinct_per_deal() {
    let mut counts = [0u32; 52];
    let mut units = [0u32; 10];
    for deal in 0..20_000 {
        let mut s = Stream::of_deal([7, 9], deal);
        for _ in 0..13 {
            counts[s.below(52) as usize] += 1;
            units[(s.unit() * 10.0) as usize] += 1;
        }
    }
    let mean = 20_000.0 * 13.0 / 52.0;
    let chi: f64 = counts.iter().map(|&c| (c as f64 - mean).powi(2) / mean).sum();
    assert!(chi < 100.0, "chi-square of 52 cards {chi}");
    let mean = 20_000.0 * 13.0 / 10.0;
    let chi: f64 = units.iter().map(|&c| (c as f64 - mean).powi(2) / mean).sum();
    assert!(chi < 40.0, "chi-square of units {chi}");
    let keys: std::collections::HashSet<u32> = (0..100_000).map(|d| Stream::of_deal([1, 2], d).key).collect();
    assert_eq!(keys.len(), 100_000);
    // `below` is exactly the high word of the product.
    let mut s = Stream { key: 5, ctr: 0 };
    for _ in 0..10_000 {
        let before = s;
        let x = s.next();
        let mut again = before;
        for n in [1u32, 2, 52, 1326, 65535] {
            let mut t = before;
            assert_eq!(t.below(n) as u64, (x as u64 * n as u64) >> 32);
            let _ = &mut again;
        }
    }
}

#[test]
fn the_plan_of_every_spot_checks_and_a_damaged_one_does_not() {
    for spot in accuracy::spots(false) {
        let (_, plan) = plan_of(&spot, 8);
        plan.check().unwrap();
        eprintln!("{}: {} nodes, {} decisions, amax {}, dmax {}, {} regrets, {} equities", spot.name, plan.node_count(), plan.decisions(), plan.amax, plan.dmax, plan.reg_len, plan.eq.len());
    }
    let (_, plan) = plan_of(&accuracy::spots(true)[0], 8);
    let damaged = |f: &dyn Fn(&mut Plan)| {
        let mut p = plan.clone();
        f(&mut p);
        assert!(p.check().is_err());
    };
    damaged(&|p| p.kids[0] = p.node_count() as u32);
    damaged(&|p| p.kids[0] = 0);
    damaged(&|p| p.nodes[NODE_STRIDE + 3] += 1);
    damaged(&|p| p.dmax = 2);
    damaged(&|p| p.eq.pop().map(|_| ()).unwrap_or(()));
    damaged(&|p| p.ends[0] = 99);
    damaged(&|p| p.combos[0] = 52);
    damaged(&|p| p.runouts = 17);
    damaged(&|p| p.evtab.pop().map(|_| ()).unwrap_or(()));
    let n = plan.node_count();
    let end = (0..n).find(|&i| plan.nodes[i * NODE_STRIDE] & 0xFF == END).unwrap();
    damaged(&|p| p.nodes[end * NODE_STRIDE + 2] = p.ends.len() as u32);
    let mut snap = Snapshot { regrets: vec![0.0; plan.reg_len], pexp: vec![0.0; n] };
    snap.check(&plan).unwrap();
    snap.regrets[3] = f32::NAN;
    assert!(snap.check(&plan).is_err());
    snap.regrets[3] = 0.0;
    snap.pexp[0] = 1.5;
    assert!(snap.check(&plan).is_err());
    snap.pexp.pop();
    assert!(snap.check(&plan).is_err());
}

/// Every entry of a launch is one update of one decision and a node is updated once per deal: `(node, deal)` is unique,
/// weights are positive somewhere, values are finite, and the EVs are shares of the pot.
#[test]
fn a_launch_of_the_twin_is_well_formed() {
    for spot in accuracy::spots(true) {
        let (mut s, plan) = plan_of(&spot, 8);
        let snap = s.gpu_snapshot_for_tests(&plan);
        let launch = Launch { key: [3, 4], deals: 2000, capacity: 100_000 };
        let out = Reference.run(&plan, &snap, &launch).unwrap();
        assert_eq!(out.fault, 0, "{}", spot.name);
        let stride = plan.stride();
        let mut keys = std::collections::HashSet::new();
        for e in out.entries.chunks(stride) {
            assert!(keys.insert((e[0], e[1])), "{}: node {} updated twice by deal {}", spot.name, e[0], e[1]);
            let n = (plan.nodes[e[0] as usize * NODE_STRIDE + 1] & 0xFF) as usize;
            let w: Vec<f32> = (0..n).map(|a| f32::from_bits(e[3 + a])).collect();
            assert!(w.iter().all(|&x| x >= 0.0) && w.iter().sum::<f32>() > 0.0);
            assert!((0..n).all(|a| f32::from_bits(e[3 + plan.amax + a]).is_finite()));
            assert!(e[2] & 0xFFFF < CLASSES as u32 && e[2] >> 16 <= 1);
        }
        assert!(out.ev.iter().all(|v| v.is_finite()));
        // Same inputs, same log.
        assert_eq!(run(&plan, &snap, &launch).entries, out.entries);
        let _ = &mut s;
    }
}

/// The apply step on one launch: the CPU engine's own update on the entries, so the counts are the entries'.
#[test]
fn applying_a_log_counts_every_update() {
    let spot = &accuracy::spots(true)[0];
    let (mut s, plan) = plan_of(spot, 1);
    let run = s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
    assert_eq!(run.deals, 3000);
    assert_eq!(s.iterations, 3000);
    let visits: u64 = s.nodes.iter().filter_map(|n| n.decision()).map(|d| d.visits()).sum();
    assert_eq!(visits, run.entries);
    assert!(s.ev().iter().all(|v| v.is_finite()));
}

#[test]
fn a_seed_gives_the_same_hand_whatever_the_batches_do() {
    let spot = &accuracy::spots(true)[0];
    let go = |seed: u64| {
        let (mut s, plan) = plan_of(spot, 8);
        s.run_gpu(&mut Reference, &plan, 6000, seed).unwrap();
        s.run_gpu(&mut Reference, &plan, 3000, seed).unwrap();
        s.nodes.iter().filter_map(|n| n.decision()).flat_map(|d| (0..CLASSES).flat_map(|c| d.average(c)).collect::<Vec<_>>()).map(f64::to_bits).collect::<Vec<_>>()
    };
    assert_eq!(go(11), go(11));
    assert_ne!(go(11), go(12));
}

/// The twin against the CPU engine: after the spot's deals, the GPU's EVs and strategies are as close to the CPU's as two
/// CPU runs are to each other ([`README`]): the mean of the GPU's gaps to the CPU runs is at most the largest gap between
/// two CPU runs. `THETA_MC_GPU_SPOTS=all` runs every spot (minutes).
#[test]
fn the_twin_is_within_the_cpu_run_to_run_spread() {
    let all = std::env::var("THETA_MC_GPU_SPOTS").is_ok_and(|v| v == "all");
    for spot in accuracy::spots(!all) {
        let mut cpu: Vec<McSolver> = (0..5u64).map(|i| spot.solver(100 + i, 8)).collect();
        for (i, s) in cpu.iter_mut().enumerate() {
            s.run_parallel(spot.deals, 2, 1000 + i as u64);
        }
        let (mut gpu, plan) = plan_of(&spot, 8);
        gpu.run_gpu(&mut Reference, &plan, spot.deals, 77).unwrap();
        let (worst, mean_pair) = spread(&cpu);
        let gaps: Vec<_> = cpu.iter().map(|c| gap(&gpu, c)).collect();
        let mean = |f: fn(&accuracy::Gap) -> f64| gaps.iter().map(f).sum::<f64>() / gaps.len() as f64;
        let (gev, gst) = (mean(|g| g.ev), mean(|g| g.strategy));
        eprintln!(
            "{}: EV gap gpu-cpu mean {gev:.2e} (cpu pairs: mean {:.2e}, max {:.2e}); strategy gap gpu-cpu mean {gst:.3} (cpu pairs: mean {:.3}, max {:.3})",
            spot.name, mean_pair.ev, worst.ev, mean_pair.strategy, worst.strategy
        );
        assert!(gev <= worst.ev, "{}: EV gap {gev} past the CPU spread {}", spot.name, worst.ev);
        assert!(gst <= worst.strategy, "{}: strategy gap {gst} past the CPU spread {}", spot.name, worst.strategy);
    }
}

/// Exploration (not run by default): the gap of the twin to the CPU runs by batch cap, on the third spot.
#[test]
#[ignore]
fn explore_batch_caps() {
    let spot = &accuracy::spots(true)[2];
    let mut cpu: Vec<McSolver> = (0..5u64).map(|i| spot.solver(100 + i, 8)).collect();
    for (i, s) in cpu.iter_mut().enumerate() {
        s.run_parallel(spot.deals, 2, 1000 + i as u64);
    }
    let (worst, mean_pair) = spread(&cpu);
    eprintln!("cpu pairs: strategy mean {:.3} max {:.3}; ev mean {:.2e}", mean_pair.strategy, worst.strategy, mean_pair.ev);
    for cap in ["1024", "4096", "32768"] {
        std::env::set_var("THETA_MC_GPU_BATCH", cap);
        for seed in [77u64, 78] {
            let (mut gpu, plan) = plan_of(spot, 8);
            gpu.run_gpu(&mut Reference, &plan, spot.deals, seed).unwrap();
            let gaps: Vec<_> = cpu.iter().map(|c| gap(&gpu, c)).collect();
            let m = gaps.iter().map(|g| g.strategy).sum::<f64>() / 5.0;
            let e = gaps.iter().map(|g| g.ev).sum::<f64>() / 5.0;
            eprintln!("cap {cap} seed {seed}: strategy gap {m:.3}, ev gap {e:.2e}");
        }
    }
}

/// A launch on `backend` and on the twin: the same entries (in the canonical order) and the same EVs, to the bit.
#[allow(dead_code)]
pub(crate) fn assert_same_launch(plan: &Plan, snap: &Snapshot, launch: &Launch, backend: &mut dyn Backend, what: &str) {
    let want = run(plan, snap, launch);
    let got = backend.run(plan, snap, launch).unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!((got.fault, want.fault), (0, 0), "{what}");
    assert_eq!(got.count, want.count, "{what}: entries");
    let stride = plan.stride();
    let (a, b) = (canonical(plan, &want), canonical(plan, &got));
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(&b) {
        // The words past the actions of a decision with fewer than `amax` are never written: compare the used ones.
        let n = (plan.nodes[want.entries[*x] as usize * NODE_STRIDE + 1] & 0xFF) as usize;
        let (e, f) = (&want.entries[*x..*x + stride], &got.entries[*y..*y + stride]);
        assert_eq!(&e[..3], &f[..3], "{what}");
        assert_eq!(&e[3..3 + n], &f[3..3 + n], "{what}: node {} deal {} weights", e[0], e[1]);
        assert_eq!(&e[3 + plan.amax..3 + plan.amax + n], &f[3 + plan.amax..3 + plan.amax + n], "{what}: node {} deal {} values", e[0], e[1]);
    }
    let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&got.ev), bits(&want.ev), "{what}: EVs");
}

/// A backend that runs every launch on a device and on the twin, requires the same log and EVs, and returns the twin's:
/// a whole run through it checks every batch of the run (`mc::run_gpu` drives it like any backend).
pub(crate) struct Checked<'a> {
    pub device: &'a mut dyn Backend,
    pub what: String,
    pub launches: u32,
}

impl Backend for Checked<'_> {
    fn name(&self) -> String {
        format!("{} checked against the twin", self.device.name())
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        self.device.prepare(plan)
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        self.launches += 1;
        let what = format!("{} launch {}", self.what, self.launches);
        assert_same_launch(plan, snap, launch, self.device, &what);
        Ok(run(plan, snap, launch))
    }
}
