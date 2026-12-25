//! The preflop Monte Carlo GPU path's tests that run everywhere: the twin's pieces against the CPU engine's, the plan's
//! checks, and the twin's whole runs against the CPU engine's run-to-run spread. The device backends' tests
//! (`cubecl_backend::tests`, `metal::tests`) compare their logs with the twin's.

use super::accuracy::{self, gap, spread};
use super::reference::{Reference, Stream, run, strength7};
use super::*;
use crate::mc::McSolver;

/// A spot's solver and its plan.
pub(crate) fn plan_of(spot: &accuracy::Spot, runouts: u32) -> (McSolver, Plan) {
    let s = spot.solver(1, runouts);
    let p = s
        .gpu_plan()
        .unwrap_or_else(|e| panic!("{}: {e}", spot.name));
    (s, p)
}

#[test]
fn strength7_is_the_cpu_evaluator() {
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
        let got = strength7(&cards, &plan.evtab, &plan.hashoff);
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
    let chi: f64 = counts
        .iter()
        .map(|&c| (c as f64 - mean).powi(2) / mean)
        .sum();
    assert!(chi < 100.0, "chi-square of 52 cards {chi}");
    let mean = 20_000.0 * 13.0 / 10.0;
    let chi: f64 = units
        .iter()
        .map(|&c| (c as f64 - mean).powi(2) / mean)
        .sum();
    assert!(chi < 40.0, "chi-square of units {chi}");
    let keys: std::collections::HashSet<u32> = (0..100_000)
        .map(|d| Stream::of_deal([1, 2], d).key)
        .collect();
    assert_eq!(keys.len(), 100_000);
    // `below` is exactly the high word of the product.
    let mut s = Stream { key: 5, ctr: 0 };
    for _ in 0..10_000 {
        let before = s;
        let x = s.word();
        let mut again = before;
        for n in [1u32, 2, 52, 1326, 65535] {
            let mut t = before;
            assert_eq!(t.below(n) as u64, (x as u64 * n as u64) >> 32);
            let _ = &mut again;
        }
    }
}

/// No deal is dealt twice in a long run: the streams of 256 batches of 16,384 deals (4.2 million, keyed as
/// `McSolver::run_gpu` keys them) start with different numbers, and so do the streams of their extra boards. A stream
/// known by 32 bits only has 2^32 deals to give: about 2,000 of these would repeat, and 1.2 million of a run of 100
/// million (how it was until 2026-12-24).
#[test]
fn no_deal_repeats_in_a_long_run() {
    let mut keys = crate::mc::Rng::for_worker(5, 0x0067_7075);
    let mut heads: [Vec<u128>; 2] = Default::default();
    for _ in 0..256 {
        let key = keys.next_long();
        for deal in 0..16_384 {
            let deals = Stream::of_deal([key as u32, (key >> 32) as u32], deal);
            for (heads, mut s) in heads.iter_mut().zip([deals, deals.second()]) {
                heads.push((0..4).fold(0, |h, _| h << 32 | u128::from(s.word())));
            }
        }
    }
    for (what, mut heads) in ["deals", "extra boards"].into_iter().zip(heads) {
        heads.sort_unstable();
        let repeats = heads.windows(2).filter(|w| w[0] == w[1]).count();
        assert_eq!(repeats, 0, "{what} dealt again, of {}", heads.len());
    }
}

#[test]
fn the_plan_of_every_spot_checks_and_a_damaged_one_does_not() {
    for spot in accuracy::spots(false) {
        let (_, plan) = plan_of(&spot, 8);
        plan.check().unwrap();
        eprintln!(
            "{}: {} nodes, {} decisions, amax {}, dmax {}, {} regrets, {} equities",
            spot.name,
            plan.node_count(),
            plan.decisions(),
            plan.amax,
            plan.dmax,
            plan.reg_len,
            plan.eq.len()
        );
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
    let end = (0..n)
        .find(|&i| plan.nodes[i * NODE_STRIDE] & 0xFF == END)
        .unwrap();
    damaged(&|p| p.nodes[end * NODE_STRIDE + 2] = p.ends.len() as u32);
    let mut snap = Snapshot {
        regrets: vec![0.0; plan.reg_len],
        pexp: vec![0.0; n],
    };
    snap.check(&plan).unwrap();
    snap.regrets[3] = f32::NAN;
    assert!(snap.check(&plan).is_err());
    snap.regrets[3] = 0.0;
    snap.pexp[0] = 1.5;
    assert!(snap.check(&plan).is_err());
    snap.pexp.pop();
    assert!(snap.check(&plan).is_err());
}

/// The spots reach every branch of the walk: a fold offered beside a free check, a check after which play goes on, beside a fold that leaves players to act (the 1 %
/// extra walks), and three actions with a tie of the two that are not the fold while no regret is positive.
#[test]
fn the_spots_cover_the_check_flags_and_the_tie() {
    let flagged = |plan: &Plan, flag: u32| {
        (0..plan.node_count())
            .filter(|&i| {
                plan.nodes[i * NODE_STRIDE] & 0xFF == DECISION
                    && plan.nodes[i * NODE_STRIDE] & flag != 0
            })
            .collect::<Vec<_>>()
    };
    let (mut folds, mut checks, mut ties) = (0, 0, 0);
    for spot in accuracy::kernel_spots() {
        let (mut s, plan) = plan_of(&spot, 1);
        folds += flagged(&plan, FLAG_FOLD_DESPITE_CHECK).len();
        // Those whose fold (the first action, the one of the extra walks) leads to a decision.
        checks += flagged(&plan, FLAG_CHECK_CONTINUES)
            .iter()
            .filter(|&&i| {
                let fold = plan.kids[plan.nodes[i * NODE_STRIDE + 2] as usize] as usize;
                plan.nodes[fold * NODE_STRIDE] & 0xFF == DECISION
            })
            .count();
        // As the suites do: some deals first, then the snapshot of the launch compared.
        s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
        let snap = s.gpu_snapshot_for_tests(&plan);
        let out = Reference
            .run(
                &plan,
                &snap,
                &Launch {
                    key: [9, 21],
                    deals: 800,
                    capacity: 100_000,
                },
            )
            .unwrap();
        for e in out.entries.chunks(plan.stride()) {
            let w = &plan.nodes[e[0] as usize * NODE_STRIDE..][..NODE_STRIDE];
            let one = 1f32.to_bits();
            ties += u32::from(
                w[0] & FLAG_FOLD_DESPITE_CHECK != 0 && w[1] & 0xFF == 3 && e[3..6] == [0, one, one],
            );
        }
    }
    eprintln!(
        "{folds} folds beside a check, {checks} checks that go on, {ties} ties of three actions"
    );
    assert!(folds > 0 && checks > 0 && ties > 0);
}

/// Every entry of a launch is one update of one decision and a node is updated once per deal: `(node, deal)` is unique,
/// weights are positive somewhere, values are finite, and the EVs are shares of the pot.
#[test]
fn a_launch_of_the_twin_is_well_formed() {
    for spot in accuracy::kernel_spots() {
        let (mut s, plan) = plan_of(&spot, 8);
        let snap = s.gpu_snapshot_for_tests(&plan);
        let launch = Launch {
            key: [3, 4],
            deals: 2000,
            capacity: 100_000,
        };
        let out = Reference.run(&plan, &snap, &launch).unwrap();
        assert_eq!(out.fault, 0, "{}", spot.name);
        let stride = plan.stride();
        let mut keys = std::collections::HashSet::new();
        for e in out.entries.chunks(stride) {
            assert!(
                keys.insert((e[0], e[1])),
                "{}: node {} updated twice by deal {}",
                spot.name,
                e[0],
                e[1]
            );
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
    let visits: u64 = s
        .nodes
        .iter()
        .filter_map(|n| n.decision())
        .map(|d| d.visits())
        .sum();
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
        s.nodes
            .iter()
            .filter_map(|n| n.decision())
            .flat_map(|d| (0..CLASSES).flat_map(|c| d.average(c)).collect::<Vec<_>>())
            .map(f64::to_bits)
            .collect::<Vec<_>>()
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
    within_the_cpus_spread(&accuracy::spots(!all));
}

/// The same with every form of a nodelock ([`accuracy::locked_spots`]).
#[test]
fn locked_hands_are_within_the_cpu_run_to_run_spread() {
    within_the_cpus_spread(&accuracy::locked_spots());
}

fn within_the_cpus_spread(spots: &[accuracy::Spot]) {
    for spot in spots {
        let mut cpu: Vec<McSolver> = (0..5u64).map(|i| spot.solver(100 + i, 8)).collect();
        for (i, s) in cpu.iter_mut().enumerate() {
            s.run_parallel(spot.deals, 1, 1000 + i as u64);
        }
        let (mut gpu, plan) = plan_of(spot, 8);
        gpu.run_gpu(&mut Reference, &plan, spot.deals, 77).unwrap();
        let (worst, mean_pair) = spread(&cpu);
        let gaps: Vec<_> = cpu.iter().map(|c| gap(&gpu, c)).collect();
        let mean =
            |f: fn(&accuracy::Gap) -> f64| gaps.iter().map(f).sum::<f64>() / gaps.len() as f64;
        let (gev, gst) = (mean(|g| g.ev), mean(|g| g.strategy));
        eprintln!(
            "{}: EV gap gpu-cpu mean {gev:.2e} (cpu pairs: mean {:.2e}, max {:.2e}); strategy gap gpu-cpu mean {gst:.3} (cpu pairs: mean {:.3}, max {:.3})",
            spot.name, mean_pair.ev, worst.ev, mean_pair.strategy, worst.strategy
        );
        assert!(
            gev <= worst.ev,
            "{}: EV gap {gev} past the CPU spread {}",
            spot.name,
            worst.ev
        );
        assert!(
            gst <= worst.strategy,
            "{}: strategy gap {gst} past the CPU spread {}",
            spot.name,
            worst.strategy
        );
    }
}

/// How often the player takes `action` at `node`, over its whole range by the average strategy.
fn frequency(s: &McSolver, node: usize, action: usize) -> f64 {
    let (d, combos) = (s.nodes[node].decision().unwrap(), crate::hands::combos());
    let of = |c: usize| combos.class_combos[c].len() as f64 * d.average(c)[action];
    (0..CLASSES).map(of).sum::<f64>() / COMBOS as f64
}

/// A frequency lock on the device: the range takes the action as often as asked, as near as the CPU's does, whatever the share
/// (the edges are moved by every update, not once per batch: a batch's delay would make them swing).
#[test]
fn a_frequency_target_is_reached_on_the_device() {
    for wanted in [0.05, 0.3, 0.8] {
        let new = || {
            let mut s = accuracy::spots(true)[1].solver(1, 8);
            let compat = s.setup.compat;
            accuracy::decision(&mut s, 0)
                .set_targets(&[None, Some(wanted)], &[0.0; 2], compat)
                .unwrap();
            s
        };
        let (mut cpu, mut twin) = (new(), new());
        cpu.run_parallel(300_000, 1, 5);
        let plan = twin.gpu_plan().unwrap();
        twin.run_gpu(&mut Reference, &plan, 300_000, 5).unwrap();
        let (c, t) = (frequency(&cpu, 0, 1), frequency(&twin, 0, 1));
        let edge = |s: &McSolver| s.nodes[0].decision().unwrap().targets().unwrap()[1].1;
        eprintln!(
            "wanted {wanted}: CPU {c:.4}, device {t:.4}; edges {:.4}, {:.4}",
            edge(&cpu),
            edge(&twin)
        );
        assert!(
            (t - wanted).abs() <= 2.0 * (c - wanted).abs() + 0.01,
            "{t} for {wanted}, the CPU {c}"
        );
    }
}

/// Every action locked with a sum under 1: the CPU's sampler plays what is left as the first action, and so does the device; the
/// strategy kept and shown is the lock.
#[test]
fn what_the_locks_leave_open_is_the_first_action() {
    let mut s = accuracy::spots(true)[0].solver(1, 1);
    let d = accuracy::decision(&mut s, 0);
    d.lock(0, &[0.25; CLASSES]).unwrap();
    d.lock(1, &[0.25; CLASSES]).unwrap();
    let plan = s.gpu_plan().unwrap();
    let launch = Launch {
        key: [3, 4],
        deals: 20_000,
        capacity: 400_000,
    };
    let out = Reference
        .run(&plan, &s.gpu_snapshot_for_tests(&plan), &launch)
        .unwrap();
    for e in out.entries.chunks(plan.stride()).filter(|e| e[0] == 0) {
        assert_eq!((f32::from_bits(e[3]), f32::from_bits(e[4])), (0.75, 0.25));
    }
    s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
    let d = s.nodes[0].decision().unwrap();
    assert_eq!(d.average(7), [0.25, 0.25]);
    // The sums hold the lock's shares, not the filled row's: an unlocked hand shows one half each.
    let d = accuracy::decision(&mut s, 0);
    (d.unlock(0), d.unlock(1));
    let shown = d.average(7);
    assert!((shown[0] - 0.5).abs() < 1e-9, "{shown:?}");
}

/// [`accuracy::even_blinds_spot`] against the CPU engine, without the luck of one seed: each seat's mean EV over 12 twin
/// runs is the mean over 12 CPU runs within four standard errors of the difference.
#[test]
fn the_even_blinds_spot_has_no_bias() {
    use rayon::prelude::*;
    const RUNS: u64 = 12;
    let stat = |evs: &[Vec<f64>], seat: usize| {
        let n = evs.len() as f64;
        let mean = evs.iter().map(|e| e[seat]).sum::<f64>() / n;
        let var = evs.iter().map(|e| (e[seat] - mean).powi(2)).sum::<f64>() / (n - 1.0);
        (mean, var / n)
    };
    let cpu: Vec<Vec<f64>> = (0..RUNS)
        .into_par_iter()
        .map(|i| {
            let spot = accuracy::even_blinds_spot();
            let mut s = spot.solver(100 + i, 8);
            s.run_parallel(spot.deals, 1, 1000 + i);
            s.ev()
        })
        .collect();
    let twin: Vec<Vec<f64>> = (0..RUNS)
        .into_par_iter()
        .map(|i| {
            let spot = accuracy::even_blinds_spot();
            let (mut s, plan) = plan_of(&spot, 8);
            s.run_gpu(&mut Reference, &plan, spot.deals, 500 + i)
                .unwrap();
            s.ev()
        })
        .collect();
    for seat in 0..3 {
        let ((c, vc), (t, vt)) = (stat(&cpu, seat), stat(&twin, seat));
        let se = (vc + vt).sqrt();
        eprintln!("seat {seat}: cpu {c:.3}, twin {t:.3}, standard error of the difference {se:.3}");
        assert!(
            (c - t).abs() <= 4.0 * se,
            "seat {seat}: {c} vs {t}, standard error {se}"
        );
    }
}

/// Exploration (not run by default): the gap of the twin to the CPU runs by batch cap, on the third spot.
#[test]
#[ignore]
fn explore_batch_caps() {
    let spot = &accuracy::spots(true)[2];
    let mut cpu: Vec<McSolver> = (0..5u64).map(|i| spot.solver(100 + i, 8)).collect();
    for (i, s) in cpu.iter_mut().enumerate() {
        s.run_parallel(spot.deals, 1, 1000 + i as u64);
    }
    let (worst, mean_pair) = spread(&cpu);
    eprintln!(
        "cpu pairs: strategy mean {:.3} max {:.3}; ev mean {:.2e}",
        mean_pair.strategy, worst.strategy, mean_pair.ev
    );
    for cap in ["1024", "4096", "32768"] {
        std::env::set_var("THETA_MC_GPU_BATCH", cap);
        for seed in [77u64, 78] {
            let (mut gpu, plan) = plan_of(spot, 8);
            gpu.run_gpu(&mut Reference, &plan, spot.deals, seed)
                .unwrap();
            let gaps: Vec<_> = cpu.iter().map(|c| gap(&gpu, c)).collect();
            let m = gaps.iter().map(|g| g.strategy).sum::<f64>() / 5.0;
            let e = gaps.iter().map(|g| g.ev).sum::<f64>() / 5.0;
            eprintln!("cap {cap} seed {seed}: strategy gap {m:.3}, ev gap {e:.2e}");
        }
    }
}

/// A launch on `backend` and on the twin: the same entries (in the canonical order) and the same EVs, to the bit.
#[allow(dead_code)]
pub(crate) fn assert_same_launch(
    plan: &Plan,
    snap: &Snapshot,
    launch: &Launch,
    backend: &mut dyn Backend,
    what: &str,
) {
    let want = run(plan, snap, launch);
    let got = backend
        .run(plan, snap, launch)
        .unwrap_or_else(|e| panic!("{what}: {e}"));
    assert_eq!((got.fault, want.fault), (0, 0), "{what}");
    assert_eq!(got.count, want.count, "{what}: entries");
    let stride = plan.stride();
    let (a, b) = (canonical(plan, &want), canonical(plan, &got));
    assert_eq!(a.len(), b.len(), "{what}");
    for (x, y) in a.iter().zip(&b) {
        // The words past the actions of a decision with fewer than `amax` are never written: compare the used ones.
        let n = (plan.nodes[want.entries[*x] as usize * NODE_STRIDE + 1] & 0xFF) as usize;
        let (e, f) = (
            &want.entries[*x..*x + stride],
            &got.entries[*y..*y + stride],
        );
        assert_eq!(&e[..3], &f[..3], "{what}");
        assert_eq!(
            &e[3..3 + n],
            &f[3..3 + n],
            "{what}: node {} deal {} weights",
            e[0],
            e[1]
        );
        assert_eq!(
            &e[3 + plan.amax..3 + plan.amax + n],
            &f[3 + plan.amax..3 + plan.amax + n],
            "{what}: node {} deal {} values",
            e[0],
            e[1]
        );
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

/// `mc.metal` compiled as C++ against `metal_shim/metal_stdlib` and run for every deal on the CPU: the Metal source's logic
/// against the twin, bit for bit, on any machine with a C++ compiler (`THETA_CXX`, else `c++`). It checks the source's
/// arithmetic, order of draws and indexing; it cannot check that Apple's compiler accepts the source.
pub(crate) struct CppShim {
    dir: theta_runtime::tempdir::TempDir,
    exe: Option<(std::path::PathBuf, (usize, usize))>,
    serial: u64,
    flags: &'static [&'static str],
    /// Runs what it is given without the proof (`bounds`): to see what a refused plan would have done.
    pub(crate) unproven: bool,
}

/// Compiler flags under which an index outside a buffer or an array ends the program. `None` where the C++ compiler has no
/// address sanitizer (MinGW) or there is none: those tests are skipped then, unless `THETA_GPU_TEST=1`.
pub(crate) fn sanitizer() -> Option<&'static [&'static str]> {
    const FLAGS: &[&str] = &[
        "-fsanitize=address,bounds",
        "-fno-sanitize-recover=all",
        "-g",
    ];
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let works = *WORKS.get_or_init(|| {
        let dir = theta_runtime::tempdir::TempDir::new("sanitizer");
        let (source, exe) = (dir.join("probe.cpp"), dir.join("probe"));
        std::fs::write(
            &source,
            "#include <vector>\nint main(int n, char**) { std::vector<int> v(4); return v.data()[n + 3]; }\n",
        )
        .unwrap();
        let cxx = std::env::var("THETA_CXX").unwrap_or_else(|_| "c++".into());
        let built = std::process::Command::new(cxx)
            .args(FLAGS)
            .arg(&source)
            .arg("-o")
            .arg(&exe)
            .output()
            .is_ok_and(|o| o.status.success());
        // It reads one past the vector: the sanitizer has to say so.
        built
            && std::process::Command::new(&exe)
                .output()
                .is_ok_and(|o| String::from_utf8_lossy(&o.stderr).contains("AddressSanitizer"))
    });
    assert!(
        works || std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"),
        "THETA_GPU_TEST=1 and no C++ compiler with an address sanitizer"
    );
    if !works {
        eprintln!("no C++ compiler with an address sanitizer; skipping");
    }
    works.then_some(FLAGS)
}

impl CppShim {
    pub(crate) fn new() -> Option<CppShim> {
        CppShim::with(&[])
    }

    pub(crate) fn with(flags: &'static [&'static str]) -> Option<CppShim> {
        let cxx = std::env::var("THETA_CXX").unwrap_or_else(|_| "c++".into());
        std::process::Command::new(cxx)
            .arg("--version")
            .output()
            .ok()?;
        let dir = theta_runtime::tempdir::TempDir::new("mc_shim");
        Some(CppShim {
            dir,
            exe: None,
            serial: 0,
            flags,
            unproven: false,
        })
    }

    fn build(&mut self, plan: &Plan) -> Result<(), String> {
        let shape = (plan.dmax, plan.amax);
        if self.exe.as_ref().is_some_and(|(_, s)| *s == shape) {
            return Ok(());
        }
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mc_gpu");
        let exe = self.dir.join(format!("harness_{}_{}", shape.0, shape.1));
        let cxx = std::env::var("THETA_CXX").unwrap_or_else(|_| "c++".into());
        let out = std::process::Command::new(cxx)
            .args(self.flags)
            .args(["-std=c++17", "-O2", "-Wno-attributes", "-I"])
            .arg(src.join("metal_shim"))
            .arg("-I")
            .arg(&src)
            .arg(format!("-DDMAX={}", shape.0))
            .arg(format!("-DAMAX={}", shape.1))
            .arg(src.join("metal_shim/harness.cpp"))
            .arg("-o")
            .arg(&exe)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(format!(
                "the Metal source as C++: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        self.exe = Some((exe, shape));
        Ok(())
    }
}

impl Backend for CppShim {
    fn name(&self) -> String {
        "mc.metal compiled as C++ (CPU)".into()
    }

    fn prepare(&mut self, plan: &Plan) -> Result<(), String> {
        plan.check()?;
        self.build(plan)
    }

    fn run(&mut self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<BatchOut, String> {
        if !self.unproven {
            bounds::Proven::of(plan)?.admit(plan, snap, launch)?;
        }
        self.build(plan)?;
        self.serial += 1;
        let (input, output) = (
            self.dir.join(format!("in{}.bin", self.serial)),
            self.dir.join(format!("out{}.bin", self.serial)),
        );
        let mut bytes: Vec<u8> = Vec::new();
        let mut put = |w: &[u32]| {
            bytes.extend((w.len() as u32).to_le_bytes());
            for x in w {
                bytes.extend(x.to_le_bytes());
            }
        };
        let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<u32>>();
        for a in [
            &plan.nodes,
            &plan.kids,
            &plan.ends,
            &bits(&plan.eq),
            &plan.combos,
            &plan.evtab,
            &plan.hashoff,
            &bits(&snap.regrets),
            &bits(&snap.pexp),
        ] {
            put(a);
        }
        for w in [
            launch.key[0],
            launch.key[1],
            launch.deals,
            launch.capacity,
            plan.seats as u32,
            plan.runouts,
            plan.sampling,
            plan.stride() as u32,
            plan.inv_runouts.to_bits(),
        ] {
            bytes.extend(w.to_le_bytes());
        }
        std::fs::write(&input, bytes).map_err(|e| e.to_string())?;
        let status = std::process::Command::new(&self.exe.as_ref().expect("built").0)
            .arg(&input)
            .arg(&output)
            .env("ASAN_OPTIONS", "detect_leaks=0")
            // A refused input run all the same ends in a sanitizer's report: expected, and long.
            .stderr(if self.unproven {
                std::process::Stdio::null()
            } else {
                std::process::Stdio::inherit()
            })
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err(format!("the harness failed: {status}"));
        }
        let raw = std::fs::read(&output).map_err(|e| e.to_string())?;
        let w: Vec<u32> = raw
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        let n_ev = launch.deals as usize * plan.seats;
        let (count, fault) = (
            w[0],
            w[1] | if w[0] > launch.capacity { FAULT_LOG } else { 0 },
        );
        let _ = (std::fs::remove_file(&input), std::fs::remove_file(&output));
        Ok(BatchOut {
            ev: w[2..2 + n_ev].iter().map(|&b| f32::from_bits(b)).collect(),
            count,
            entries: w[2 + n_ev..].to_vec(),
            fault,
        })
    }
}

#[test]
fn the_metal_source_run_as_cpp_is_the_twin() {
    let Some(mut shim) = CppShim::new() else {
        assert!(
            std::env::var("THETA_GPU_TEST").map_or(true, |v| v != "1"),
            "THETA_GPU_TEST=1 and no C++ compiler"
        );
        eprintln!("no C++ compiler; skipping");
        return;
    };
    for spot in accuracy::kernel_spots() {
        for runouts in [1, 8] {
            let (mut s, plan) = plan_of(&spot, runouts);
            s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
            let snap = s.gpu_snapshot_for_tests(&plan);
            assert_same_launch(
                &plan,
                &snap,
                &Launch {
                    key: [9, 21],
                    deals: 800,
                    capacity: 100_000,
                },
                &mut shim,
                &spot.name,
            );
        }
    }
    device_full_log_is_a_fault(&mut shim);
    // Whole runs through the checked backend: every batch of a run, with the regrets moving. The even-blinds spot's are
    // long enough for the walks one deal in a hundred takes after its check.
    for (spot, deals) in [
        (&accuracy::spots(true)[1], 12_000),
        (&accuracy::even_blinds_spot(), 40_000),
    ] {
        let (mut a, plan) = plan_of(spot, 8);
        let mut checked = Checked {
            device: &mut shim,
            what: spot.name.clone(),
            launches: 0,
        };
        a.run_gpu(&mut checked, &plan, deals, 3).unwrap();
        assert!(checked.launches >= 3);
    }
}

// ---- the suite every device backend runs (CubeCL, Metal): `device_*(&mut backend)` ----

/// A launch of the device and one of the twin on the same snapshot give the same log, entry for entry, and the same EVs to
/// the bit: after some deals have made the regrets and the exploration probabilities real.
#[allow(dead_code)]
pub(crate) fn device_log_is_the_twins(dev: &mut dyn Backend) {
    for spot in accuracy::kernel_spots() {
        for runouts in [1, 8] {
            let (mut s, plan) = plan_of(&spot, runouts);
            s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
            let snap = s.gpu_snapshot_for_tests(&plan);
            dev.prepare(&plan).unwrap();
            assert_same_launch(
                &plan,
                &snap,
                &Launch {
                    key: [9, 21],
                    deals: 1500,
                    capacity: 200_000,
                },
                dev,
                &spot.name,
            );
        }
    }
}

/// Every sampling mode.
#[allow(dead_code)]
pub(crate) fn device_every_sampling_mode(dev: &mut dyn Backend) {
    let spot = &accuracy::spots(true)[2];
    for mode in [PLAIN, EXPLORE, PRUNED] {
        let (mut s, mut plan) = plan_of(spot, 8);
        s.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
        let mut snap = s.gpu_snapshot_for_tests(&plan);
        plan.sampling = mode;
        if mode == PLAIN {
            snap.pexp.fill(0.0);
        }
        dev.prepare(&plan).unwrap();
        assert_same_launch(
            &plan,
            &snap,
            &Launch {
                key: [1, 2],
                deals: 2000,
                capacity: 200_000,
            },
            dev,
            &format!("mode {mode}"),
        );
    }
}

/// A log that does not fit is reported, not truncated silently.
#[allow(dead_code)]
pub(crate) fn device_full_log_is_a_fault(dev: &mut dyn Backend) {
    let (s, plan) = plan_of(&accuracy::spots(true)[0], 1);
    let snap = s.gpu_snapshot_for_tests(&plan);
    dev.prepare(&plan).unwrap();
    let out = dev
        .run(
            &plan,
            &snap,
            &Launch {
                key: [1, 1],
                deals: 500,
                capacity: 10,
            },
        )
        .unwrap();
    assert!(
        out.fault & FAULT_LOG != 0 && out.count > 10 && out.entries.len() == 10 * plan.stride()
    );
}

/// Whole runs: every launch of a run through the checked backend equals the twin's, the hand after the run is the twin's
/// bit for bit, and (the point) it is within reach of the CPU engine's run-to-run spread (a sanity bound here: the
/// twin is held to the spread proper with the full deals, `the_twin_is_within_the_cpu_run_to_run_spread`).
#[allow(dead_code)]
pub(crate) fn device_runs_are_the_twins(dev: &mut dyn Backend) {
    for spot in accuracy::kernel_spots() {
        let (mut a, plan) = plan_of(&spot, 8);
        let (mut b, _) = plan_of(&spot, 8);
        let mut checked = Checked {
            device: dev,
            what: spot.name.clone(),
            launches: 0,
        };
        let (ra, rb) = (
            a.run_gpu(&mut checked, &plan, spot.deals / 4, 31).unwrap(),
            b.run_gpu(&mut Reference, &plan, spot.deals / 4, 31)
                .unwrap(),
        );
        assert_eq!(
            (ra.entries, ra.batches),
            (rb.entries, rb.batches),
            "{}",
            spot.name
        );
        let g = gap(&a, &b);
        assert_eq!(
            (g.ev, g.strategy),
            (0.0, 0.0),
            "{}: the device's hand is not the twin's",
            spot.name
        );
        let mut cpu: Vec<McSolver> = (0..4u64).map(|i| spot.solver(100 + i, 8)).collect();
        for (i, c) in cpu.iter_mut().enumerate() {
            c.run_parallel(spot.deals / 4, 1, 1000 + i as u64);
        }
        let (worst, _) = spread(&cpu);
        let gaps: Vec<_> = cpu.iter().map(|c| gap(&a, c)).collect();
        let (gev, gst) = (
            gaps.iter().map(|g| g.ev).sum::<f64>() / 4.0,
            gaps.iter().map(|g| g.strategy).sum::<f64>() / 4.0,
        );
        eprintln!(
            "{}: device vs cpu EV gap {gev:.2e} (cpu spread {:.2e}), strategy gap {gst:.3} (cpu spread {:.3})",
            spot.name, worst.ev, worst.strategy
        );
        assert!(
            gev <= 3.0 * worst.ev && gst <= 2.0 * worst.strategy,
            "{}",
            spot.name
        );
    }
}

/// A launch that the device dropped without a word, or reported as failed, is an error and nothing of it is applied; the
/// next run is good again.
#[allow(dead_code)]
pub(crate) fn device_dropped_launch_is_no_result(dev: &mut dyn Backend) {
    use gpu_fault::{Fault, inject};
    let (mut want, plan) = plan_of(&accuracy::spots(true)[0], 8);
    want.run_gpu(&mut Reference, &plan, 3000, 5).unwrap();
    for (fault, says) in [
        (Fault::Silent, "never written"),
        (Fault::Error, gpu_fault::INJECTED),
        (Fault::LateError, gpu_fault::INJECTED),
    ] {
        let (mut s, _) = plan_of(&accuracy::spots(true)[0], 8);
        dev.prepare(&plan).unwrap();
        // The second launch fails: the first one's deals stay.
        inject(Some((1, fault)));
        let (run, result) = s.run_gpu_partial(dev, &plan, 3000, 5);
        assert_eq!(inject(None), None, "{fault:?}: the fault was used");
        let e = result.expect_err(&format!("{fault:?}: taken as a result"));
        assert!(e.contains(says), "{fault:?}: {e}");
        assert_eq!((run.deals, s.iterations), (1024, 1024), "{fault:?}");
        let (mut again, _) = plan_of(&accuracy::spots(true)[0], 8);
        again.run_gpu(dev, &plan, 3000, 5).unwrap();
        assert_eq!(again.ev(), want.ev(), "{fault:?}: the run after it");
    }
}

/// Exploration (not run by default): many CPU single-thread runs and several twin runs per spot, the gap distributions.
#[test]
#[ignore]
fn explore_spread_statistics() {
    for spot in accuracy::spots(true) {
        let mut cpu: Vec<McSolver> = (0..8u64).map(|i| spot.solver(100 + i, 8)).collect();
        for (i, s) in cpu.iter_mut().enumerate() {
            s.run_parallel(spot.deals, 1, 1000 + i as u64);
        }
        let mut pairs = Vec::new();
        for i in 0..cpu.len() {
            for j in i + 1..cpu.len() {
                pairs.push(gap(&cpu[i], &cpu[j]));
            }
        }
        let mut gpus = Vec::new();
        for seed in 0..3u64 {
            let (mut g, plan) = plan_of(&spot, 8);
            g.run_gpu(&mut Reference, &plan, spot.deals, 500 + seed)
                .unwrap();
            gpus.push(g);
        }
        let mut cross = Vec::new();
        for g in &gpus {
            for c in &cpu {
                cross.push(gap(g, c));
            }
        }
        let mean = |v: &[accuracy::Gap], f: fn(&accuracy::Gap) -> f64| {
            v.iter().map(f).sum::<f64>() / v.len() as f64
        };
        let max =
            |v: &[accuracy::Gap], f: fn(&accuracy::Gap) -> f64| v.iter().map(f).fold(0.0, f64::max);
        eprintln!(
            "{}: EV cpu-cpu mean {:.2e} max {:.2e}; gpu-cpu mean {:.2e} max {:.2e} | strat cpu-cpu mean {:.3} max {:.3}; gpu-cpu mean {:.3} max {:.3}",
            spot.name,
            mean(&pairs, |g| g.ev),
            max(&pairs, |g| g.ev),
            mean(&cross, |g| g.ev),
            max(&cross, |g| g.ev),
            mean(&pairs, |g| g.strategy),
            max(&pairs, |g| g.strategy),
            mean(&cross, |g| g.strategy),
            max(&cross, |g| g.strategy)
        );
    }
}
