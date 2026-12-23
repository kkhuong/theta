//! The preflop classes of the calibration (GPU everywhere plan item 9; owner's decision 4: measured up front by the
//! default profile). `preflop.nash` has a GPU kernel since 2026-12-22 (theta-preflop `nash_gpu`: each iteration's
//! three-way updates on Metal, the rest on the CPU); `preflop.mc/*` and `preflop.fgs/*` stay the CPU (no kernel).
//!
//! **What is timed**: an enumerated push/fold solve of [`ITERATIONS`] iterations (fictitious play, the default), from
//! the same built tree, on the CPU (the Nash workload's threads) and with the three-way updates on the GPU. The GPU's
//! one-time set-up (shader, the 92 MB double-float table) is paid in the warm-up, as a program solving many spots pays it
//! once per thread.
//!
//! **Rule**: as the other classes: a warm-up, at least 3 runs each, interleaved; the GPU must beat the CPU by
//! max(5 %, twice the noise) and agree with it: every player's EV and exploitability within
//! `nash_gpu::SOLVE_EV_TOLERANCE` of the largest EV. Ties go to the CPU.
//!
//! **Spots** (classes `preflop.nash/<players>/preflop/<size>/<payoff>/none/f32`): 6-max chip EV and 6-handed ICM
//! (50/30/20), 12bb each with a BB ante of 1bb posted first, from the stack (default profile); `--thorough` adds 3-handed
//! chip EV and 9-handed ICM. A class with other players runs on the CPU until measured (classes never stand for another
//! number of players).

use super::flops::{merge, note};
use super::{median, Profile, Session};
use serde_json::{json, Map};
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::nash_gpu;
use theta_runtime::compat::Compat;

/// Iterations of each timed solve.
const ITERATIONS: usize = 100;

/// One spot: players and whether the payoff is ICM.
fn spots(profile: Profile) -> Vec<(usize, bool)> {
    let mut v = vec![(6, false), (6, true)];
    if profile == Profile::Thorough {
        v.extend([(3, false), (9, true)]);
    }
    v
}

/// The spot's solver: `players` at 12bb (blinds 5,000 / 10,000), a BB ante of 1bb posted first, from the stack; ICM
/// 50/30/20 or chip EV.
pub(crate) fn spot(players: usize, icm: bool) -> Result<Solver, String> {
    let mut setup =
        HandSetup::new(vec![120_000; players], 10_000, 5_000, 10_000).with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = if icm {
        EquityModel::Icm {
            payouts: vec![50.0, 30.0, 20.0],
            bounty: None,
        }
    } else {
        EquityModel::ChipEv { rake: None }
    };
    Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay)
}

/// Seconds of one solve of `base` on the CPU or the GPU, and the solved hand.
fn solve(base: &Solver, gpu: bool) -> Result<(f64, Solver), String> {
    let mut s = base.clone();
    if gpu {
        s.use_gpu(true)?;
    }
    let t = std::time::Instant::now();
    s.iterate(ITERATIONS)?;
    Ok((t.elapsed().as_secs_f64(), s))
}

/// Times (CPU, GPU) and the first answer of each.
type Timed = ([Vec<f64>; 2], [Solver; 2]);

/// `reps` interleaved solves of `base` on the CPU and the GPU: the times and the first answer of each. The outer error
/// stops the calibration (`check`: cancelled or out of time; a CPU failure); the inner one is a GPU failure, which
/// leaves the class on the CPU.
fn timed(
    base: &Solver,
    reps: usize,
    mut check: impl FnMut() -> Result<(), String>,
) -> Result<Result<Timed, String>, String> {
    let mut times = [Vec::new(), Vec::new()];
    let mut answers: [Option<Solver>; 2] = [None, None];
    for rep in 0..reps {
        for k in 0..2 {
            let i = (k + rep) % 2;
            check()?;
            match solve(base, i == 1) {
                Ok((t, solved)) => {
                    times[i].push(t);
                    answers[i].get_or_insert(solved);
                }
                Err(e) if i == 1 => return Ok(Err(e)),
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

pub(super) fn preflop_classes(s: &mut Session) -> Result<(), String> {
    let mut table = Map::new();
    let mut costs = Map::new();
    let mut detail = Map::new();
    // The paths without a kernel: the CPU, not measured.
    for path in ["preflop.mc", "preflop.fgs"] {
        table.insert(format!("{path}/*"), json!("cpu"));
        detail.insert(format!("{path}/*"), json!({"choice": "cpu", "note": format!("not measured: {}", theta_runtime::device::PREFLOP_NO_KERNEL)}));
    }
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
        merge(s, "device", table, costs, detail);
        return Ok(());
    }
    detail.insert(
        "preflop.nash/*".into(),
        json!({"choice": "cpu", "note": "classes not measured: the CPU"}),
    );
    for (players, icm) in spots(s.profile) {
        s.check()?;
        if s.over_budget() {
            note(
                s,
                "preflop.nash classes: not all measured, the calibration's time was used up",
            );
            break;
        }
        let base = spot(players, icm)?;
        let class = nash_gpu::class(players, base.memory_bytes(), icm).key();
        // Warm-up: the GPU's shader and table on this thread, the CPU's three-way table.
        let warm = solve(&base, false).and_then(|_| solve(&base, true));
        if let Err(e) = warm {
            detail.insert(
                class.clone(),
                json!({"choice": "cpu", "note": format!("the GPU failed: {e}")}),
            );
            table.insert(class, json!("cpu"));
            continue;
        }
        let reps = s.repeats().max(3);
        let (times, answers) = match timed(&base, reps, || s.check())? {
            Ok(m) => m,
            Err(e) => {
                // A GPU failure mid-measurement: this class stays on the CPU, the calibration goes on.
                note(
                    s,
                    &format!("{class}: the GPU failed while timing, the CPU: {e}"),
                );
                detail.insert(
                    class.clone(),
                    json!({"choice": "cpu", "note": format!("the GPU failed: {e}")}),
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
        // Measured and recorded, but the CPU stays the choice: the GPU is opt-in (`device: "gpu"`) while fictitious
        // play's best response can take the other side of a near tie once the last bits differ (raise trees: EVs about
        // 1e-4 apart after 100 iterations, results/preflop_gpu_2026-12-22), and a class covers every tree.
        let faster = agrees && win >= need;
        let choice = json!("cpu");
        let ms = |t: &[f64]| {
            t.iter()
                .map(|x| (x * 1e4).round() / 10.0)
                .collect::<Vec<_>>()
        };
        table.insert(class.clone(), choice.clone());
        costs.insert(class.clone(), json!({"cpu": (c / ITERATIONS as f64 * 1e6).round() / 1e6, "gpu": (g / ITERATIONS as f64 * 1e6).round() / 1e6}));
        detail.insert(class, json!({
            "choice": choice, "iterations": ITERATIONS, "players": players, "payoff": if icm { "icm 50/30/20" } else { "chip EV" },
            "stacks_bb": 12, "ante": "BB ante 1bb, posted first, from the stack",
            "cpu_runs_ms": ms(&times[0]), "gpu_runs_ms": ms(&times[1]), "win_vs_cpu": (win * 1e4).round() / 1e4,
            "margin_needed": (need * 1e4).round() / 1e4, "agrees": agrees, "gpu_faster": faster,
            "note": "the GPU is opt-in (device gpu): fictitious play near ties, results/preflop_gpu_2026-12-22", "max_ev_gap": gap,
        }));
    }
    merge(s, "device", table, costs, detail);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spots have three-way showdowns (the GPU has work) and carry the BB ante.
    #[test]
    fn spots_are_what_the_notes_say() {
        for (players, icm) in spots(Profile::Thorough) {
            let s = spot(players, icm).unwrap();
            assert_eq!(s.setup.players(), players);
            assert_eq!(s.setup.ante_type, AnteType::BigBlindAnteFirst);
            assert_eq!(
                nash_gpu::class(players, s.memory_bytes(), icm).path,
                "preflop.nash"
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
        let base = spot(3, false).unwrap();
        // The third GPU batch fails: inside the first GPU solve of the timed loop.
        inject(Some((2, Fault::Error)));
        let r = timed(&base, 3, || Ok(()));
        inject(None);
        let Err(gpu_failed) = r.expect("the calibration goes on") else {
            panic!("the GPU did not fail");
        };
        assert!(
            gpu_failed.contains("the GPU failed at iteration"),
            "{gpu_failed}"
        );
        // Without a fault: both paths timed.
        let (times, _) = timed(&base, 1, || Ok(())).unwrap().unwrap();
        assert_eq!((times[0].len(), times[1].len()), (1, 1));
    }
}
