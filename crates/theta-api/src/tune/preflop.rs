//! The preflop classes of the calibration (GPU everywhere plan item 9; owner's decision 4: measured up front by the
//! default profile). `preflop.nash` has a GPU kernel since 2026-12-22 (theta-preflop `nash_gpu`: each iteration's
//! three-way updates on Metal, the rest on the CPU); `preflop.mc` has one since 2026-12-23 (`preflop_mc`), `preflop.fgs` since 2026-12-24 (`preflop_fgs`).
//!
//! **What is timed**: an enumerated solve (the spot's algorithm and tree, the bunching effect as the default has it),
//! from the same built tree, on the CPU (the Nash workload's threads) and with the three-way updates on the GPU (flushes
//! sparser than `nash_gpu::GPU_MIN_WORK` on the CPU, as a real solve). The GPU's one-time set-up (shader, the 92 MB
//! double-float table) is paid in the warm-up, as a program solving many spots pays it once per thread.
//!
//! **Rule**: as the other classes: a warm-up, at least 3 runs each, interleaved; the GPU must beat the CPU by
//! max(5 %, twice the noise) and agree with it: every player's EV and exploitability within
//! `nash_gpu::SOLVE_EV_TOLERANCE` of the largest EV. Ties go to the CPU. Only classes where the GPU is exact
//! (`nash_gpu::exact`: CFR+ on any tree, fictitious play on push/fold) are measured; fictitious play on raise trees is
//! never the GPU under auto.
//!
//! **What is written**: the measured pick of each class (`would_choose`, `gpu_faster`) in the detail, and the same pick
//! in the device table ([`AUTO_MAY_CHOOSE_GPU`], on by the owner's call 2026-12-23: the tuning file decides the
//! device per class; results/preflop_gpu_2026-12-23).
//!
//! **Spots** (classes `preflop.nash/<players>/preflop/<size>/<payoff>/<bunching>/f32+alg=<fp|cfrplus>+tree=<..>`):
//! 6-max chip EV and 6-handed ICM (50/30/20) push/fold by fictitious play, 12bb, and 6-max chip EV 25bb on a 2.2bb /
//! all-in tree by CFR+ (default profile); `--thorough` adds 3-handed chip EV and 9-handed ICM push/fold, and 6-max push/fold
//! by CFR+. BB ante of 1bb posted first, from the stack, everywhere. A class with other players runs on the CPU until
//! measured (classes never stand for another number of players).

use super::flops::{merge, note};
use super::{median, Profile, Session};
use serde_json::{json, Map, Value};
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::bunching::Bunching;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::nash_gpu::{self, TreeKind};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};
use theta_runtime::compat::Compat;

/// Iterations of each timed push/fold solve (raise trees by CFR+: [`RAISE_ITERATIONS`]).
const ITERATIONS: usize = 100;
const RAISE_ITERATIONS: usize = 40;

/// Whether the device table may take the GPU for a class measured faster and exact. On (owner 2026-12-23: the tuning
/// file decides CPU or GPU per class, as for every other path); off would keep the CPU and record the pick only.
pub(crate) const AUTO_MAY_CHOOSE_GPU: bool = true;

/// One spot: players, whether the payoff is ICM, the tree and the algorithm.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    pub players: usize,
    pub icm: bool,
    pub tree: TreeKind,
    pub cfr: bool,
}

impl Spot {
    fn algorithm(self) -> AlgorithmKind {
        if self.cfr {
            AlgorithmKind::CfrPlus { seed: 1 }
        } else {
            AlgorithmKind::FictitiousPlay
        }
    }

    fn iterations(self) -> usize {
        if self.tree == TreeKind::Raise {
            RAISE_ITERATIONS
        } else {
            ITERATIONS
        }
    }
}

fn spots(profile: Profile) -> Vec<Spot> {
    let s = |players, icm, tree, cfr| Spot {
        players,
        icm,
        tree,
        cfr,
    };
    let mut v = vec![
        s(6, false, TreeKind::PushFold, false),
        s(6, true, TreeKind::PushFold, false),
        s(6, false, TreeKind::Raise, true),
    ];
    if profile == Profile::Thorough {
        v.extend([
            s(3, false, TreeKind::PushFold, false),
            s(9, true, TreeKind::PushFold, false),
            s(6, false, TreeKind::PushFold, true),
        ]);
    }
    debug_assert!(v.iter().all(|x| nash_gpu::exact(x.tree, x.algorithm())));
    v
}

/// The spot's solver: `players` at 12bb push/fold or 25bb on a 2.2bb / all-in tree (blinds 5,000 / 10,000), a BB ante
/// of 1bb posted first, from the stack; ICM 50/30/20 or chip EV; the bunching effect as the default has it.
pub(crate) fn spot(sp: Spot) -> Result<Solver, String> {
    let Spot {
        players, icm, tree, ..
    } = sp;
    let stack = if tree == TreeKind::Raise {
        250_000
    } else {
        120_000
    };
    let mut setup =
        HandSetup::new(vec![stack; players], 10_000, 5_000, 10_000).with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = if icm {
        EquityModel::Icm {
            payouts: vec![50.0, 30.0, 20.0],
            bounty: None,
        }
    } else {
        EquityModel::ChipEv { rake: None }
    };
    let rules = match tree {
        TreeKind::PushFold => TreeRules::PushFold,
        TreeKind::Raise => TreeRules::Simple(SimpleRules {
            sizes: vec![Some(Sizings::parse("2.2bb")?), None, None, None],
            ..SimpleRules::default()
        }),
    };
    let mut s = Solver::with_rules(
        setup,
        model,
        3,
        sp.algorithm(),
        &rules,
        CheckRules::app(false),
    )?;
    s.set_bunching(Bunching::default_for(Compat::Fixed))?;
    Ok(s)
}

/// Seconds of one solve of `base` (`iterations`) on the CPU or the GPU, and the solved hand.
fn solve(base: &Solver, gpu: bool, iterations: usize) -> Result<(f64, Solver), String> {
    let mut s = base.clone();
    if gpu {
        s.use_gpu(true)?;
    }
    let t = std::time::Instant::now();
    s.iterate(iterations)?;
    Ok((t.elapsed().as_secs_f64(), s))
}

/// Times (CPU, GPU) and the first answer of each.
type Timed = ([Vec<f64>; 2], [Solver; 2]);

/// `reps` interleaved solves on the CPU and the GPU (`run`: whether on the GPU): the times and the first answer of each. The outer error
/// stops the calibration (cancelled, given up; a CPU failure); the inner one is a GPU failure, which
/// leaves the class on the CPU.
fn timed(
    reps: usize,
    mut run: impl FnMut(bool) -> Result<(f64, Solver), String>,
) -> Result<Result<Timed, String>, String> {
    let mut times = [Vec::new(), Vec::new()];
    let mut answers: [Option<Solver>; 2] = [None, None];
    for rep in 0..reps {
        for k in 0..2 {
            let i = (k + rep) % 2;
            match run(i == 1) {
                Ok((t, solved)) => {
                    times[i].push(t);
                    answers[i].get_or_insert(solved);
                }
                Err(e) if i == 1 && !super::ends(&e) => return Ok(Err(e)),
                Err(e) => return Err(e),
            }
        }
    }
    let [c, g] = answers;
    Ok(Ok((times, [c.expect("solved"), g.expect("solved")])))
}

/// EV and exploitability gaps of two solves, relative to the largest EV.
fn agreement(a: &Solver, b: &Solver) -> Result<f64, String> {
    let n = a.setup.players();
    let mut scale = 1e-12f64;
    let mut worst = 0.0f64;
    for p in 0..n {
        let (ea, eb) = (a.ev(p)?, b.ev(p)?);
        scale = scale.max(ea.abs());
        worst = worst
            .max((ea - eb).abs())
            .max((a.exploitability(p)? - b.exploitability(p)?).abs());
    }
    Ok(worst / scale)
}

/// The classes of the profile's preflop spots, the enumerated engine's, Monte Carlo's and FGS's, nothing solved.
#[cfg(test)]
pub(super) fn planned(profile: Profile) -> Result<Vec<String>, String> {
    if profile == Profile::Quick {
        return Ok(vec![]);
    }
    let mut out = super::preflop_mc::planned(profile);
    out.extend(super::preflop_fgs::planned(profile));
    for sp in spots(profile) {
        out.push(spot(sp)?.gpu_class().key());
    }
    Ok(out)
}

/// The preflop classes; what is measured is kept whatever ends them.
pub(super) fn preflop_classes(s: &mut Session) -> Result<(), String> {
    let (mut table, mut costs, mut detail) = (Map::new(), Map::new(), Map::new());
    let ended = classes(s, &mut table, &mut costs, &mut detail);
    s.measured += costs.len();
    merge(s, "device", table, costs, detail);
    ended
}

fn classes(s: &mut Session, table: &mut Map<String, Value>, costs: &mut Map<String, Value>, detail: &mut Map<String, Value>) -> Result<(), String> {
    // The Monte Carlo and FGS classes: measured, CPU or GPU (the nash classes below return early when they cannot be measured).
    super::preflop_mc::mc_classes(s, table, costs, detail)?;
    super::preflop_fgs::fgs_classes(s, false, table, costs, detail)?;
    // preflop.nash: the CPU for every class not measured below.
    table.insert("preflop.nash/*".into(), json!("cpu"));
    let skip = if s.profile == Profile::Quick {
        Some("not measured by the quick profile (theta tune measures it)".to_string())
    } else {
        nash_gpu::refusal(Compat::Fixed)
    };
    if let Some(why) = skip {
        detail.insert(
            "preflop.nash/*".into(),
            json!({"choice": "cpu", "note": format!("preflop.nash: {why}")}),
        );
        note(s, &format!("preflop.nash classes: {why}: the CPU"));
        return Ok(());
    }
    detail.insert(
        "preflop.nash/*".into(),
        json!({"choice": "cpu", "note": "classes not measured: the CPU"}),
    );
    detail.insert(
        "preflop.nash/*+alg=fp+tree=raise".into(),
        json!({"choice": "cpu", "note": format!("not measured: {}", nash_gpu::NOT_EXACT)}),
    );
    for sp in spots(s.profile) {
        let (players, icm, iterations) = (sp.players, sp.icm, sp.iterations());
        let base = spot(sp)?;
        let class = base.gpu_class().key();
        if s.take_class(&class, table, costs, detail) {
            continue;
        }
        if s.device_time_up() {
            if s.cut(&class) {
                note(
                    s,
                    "preflop.nash classes: not all measured, the calibration's time was used up",
                );
            }
            continue;
        }
        // What the kernel does not take is the CPU's under every device, so it is no failure and nothing to time.
        if let Some(why) = base.gpu_refusal() {
            note(s, &format!("{class}: not measured, the CPU: {why}"));
            detail.insert(
                class.clone(),
                json!({"choice": "cpu", "note": format!("not measured: {why}")}),
            );
            table.insert(class, json!("cpu"));
            continue;
        }
        // Warm-up: the GPU's shader and table on this thread, the CPU's three-way table.
        let warm = s.clean(|| solve(&base, false, iterations)).and_then(|_| s.clean(|| solve(&base, true, iterations)));
        if let Err(e) = warm {
            if super::ends(&e) {
                return Err(e);
            }
            detail.insert(
                class.clone(),
                json!({"choice": "cpu", "note": theta_runtime::tuning::gpu_failed_note(&e)}),
            );
            table.insert(class, json!("cpu"));
            continue;
        }
        let reps = s.repeats().max(3);
        let (times, answers) = match timed(reps, |gpu| s.clean(|| solve(&base, gpu, iterations)))? {
            Ok(m) => m,
            Err(e) => {
                // A GPU failure mid-measurement: this class stays on the CPU, the calibration goes on.
                note(
                    s,
                    &format!("{class}: the GPU failed while timing, the CPU: {e}"),
                );
                detail.insert(
                    class.clone(),
                    json!({"choice": "cpu", "note": theta_runtime::tuning::gpu_failed_note(&e)}),
                );
                table.insert(class, json!("cpu"));
                continue;
            }
        };
        let gap = agreement(&answers[0], &answers[1])?;
        let noise = |t: &[f64]| {
            let m = median(&mut t.to_vec());
            let (lo, hi) = t
                .iter()
                .fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
            (hi - lo) / 2.0 / m
        };
        let (c, g) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
        let need = super::device::DEVICE_MARGIN.max(2.0 * noise(&times[0]).max(noise(&times[1])));
        let win = 1.0 - g / c;
        let agrees = gap <= nash_gpu::SOLVE_EV_TOLERANCE;
        // The measured pick (exact classes only, see `spots`); the device table takes it (AUTO_MAY_CHOOSE_GPU).
        let faster = agrees && win >= need;
        let pick = if faster { "gpu" } else { "cpu" };
        let choice = json!(if AUTO_MAY_CHOOSE_GPU { pick } else { "cpu" });
        let flushes = answers[1].gpu().map_or(
            json!(null),
            |g| json!({"gpu": g.batches, "cpu_sparse": g.cpu_flushes, "min_work": g.min_work, "work_per_task": g.work_per_task}),
        );
        let ms = |t: &[f64]| {
            t.iter()
                .map(|x| (x * 1e4).round() / 10.0)
                .collect::<Vec<_>>()
        };
        table.insert(class.clone(), choice.clone());
        costs.insert(class.clone(), json!({"cpu": (c / iterations as f64 * 1e6).round() / 1e6, "gpu": (g / iterations as f64 * 1e6).round() / 1e6}));
        detail.insert(class, json!({
            "choice": choice, "would_choose": pick, "iterations": iterations, "players": players,
            "payoff": if icm { "icm 50/30/20" } else { "chip EV" }, "tree": sp.tree.name(), "algorithm": nash_gpu::algorithm_name(sp.algorithm()),
            "stacks_bb": if sp.tree == TreeKind::Raise { 25 } else { 12 }, "ante": "BB ante 1bb, posted first, from the stack",
            "bunching": base.bunching().name(), "flushes": flushes,
            "cpu_runs_ms": ms(&times[0]), "gpu_runs_ms": ms(&times[1]), "win_vs_cpu": (win * 1e4).round() / 1e4,
            "margin_needed": (need * 1e4).round() / 1e4, "agrees": agrees, "gpu_faster": faster,
            "note": if AUTO_MAY_CHOOSE_GPU { "measured pick" } else { "measured pick recorded; the device table keeps the CPU until the owner's call (results/preflop_gpu_2026-12-23)" },
            "max_ev_gap": gap,
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spots have three-way showdowns (the GPU has work) and carry the BB ante.
    #[test]
    fn spots_are_what_the_notes_say() {
        for sp in spots(Profile::Thorough) {
            let s = spot(sp).unwrap();
            assert_eq!(s.setup.players(), sp.players);
            assert_eq!(s.setup.ante_type, AnteType::BigBlindAnteFirst);
            assert_eq!(s.bunching(), Bunching::default_for(Compat::Fixed));
            assert!(s.gpu_exact(), "{sp:?}: only exact classes are measured");
            // With the default bunching the raise tree has ends the kernel refuses: tune writes the CPU and the reason.
            assert_eq!(
                s.gpu_refusal().is_some(),
                sp.tree == TreeKind::Raise,
                "{sp:?}"
            );
            let class = s.gpu_class();
            assert_eq!(class.path, "preflop.nash");
            assert!(
                class.key().ends_with(&format!(
                    "+alg={}+tree={}",
                    nash_gpu::algorithm_name(sp.algorithm()),
                    sp.tree.name()
                )),
                "{}",
                class.key()
            );
        }
    }

    /// A GPU failure while timing leaves the class on the CPU (the inner error); the calibration is not stopped.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    #[test]
    fn a_gpu_failure_while_timing_keeps_the_cpu() {
        use theta_runtime::gpu_fault::{inject, Fault};
        if nash_gpu::ready().is_err() {
            return;
        }
        // 6-max push/fold by CFR+: dense flushes, all past the density threshold.
        let base = spot(spots(Profile::Thorough)[5]).unwrap();
        // The third GPU batch fails: inside the first GPU solve of the timed loop.
        inject(Some((2, Fault::Error)));
        let r = timed(3, |gpu| solve(&base, gpu, ITERATIONS));
        inject(None);
        let Err(gpu_failed) = r.expect("the calibration goes on") else {
            panic!("the GPU did not fail");
        };
        assert!(
            gpu_failed.contains("the GPU failed at iteration"),
            "{gpu_failed}"
        );
        // Without a fault: both paths timed.
        let (times, _) = timed(1, |gpu| solve(&base, gpu, ITERATIONS)).unwrap().unwrap();
        assert_eq!((times[0].len(), times[1].len()), (1, 1));
    }
}
