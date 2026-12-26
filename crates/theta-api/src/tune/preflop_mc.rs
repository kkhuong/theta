//! The `preflop.mc` classes of the calibration (GPU everywhere plan item 9): the Monte Carlo engine's deals on the GPU
//! (theta-preflop `mc_gpu`; results/preflop_mc_gpu_2026-12-23).
//!
//! **What is timed**: the same hand sampled for [`DEALS`] deals on the CPU (the Monte Carlo workload's threads) and on the
//! GPU, interleaved, a warm-up first (the kernel's compile, the plan's upload), medians of at least 3.
//!
//! **Rule**: as the other classes: the GPU must beat the CPU by max(5 %, twice the noise) and agree with it. A sampled
//! hand has no exact answer to agree with, so the yardstick is the CPU's own spread: the GPU hand's EV gap and strategy
//! gap to a CPU hand ([`theta_preflop::mc_gpu::accuracy::gap`]) must be at most twice the gap between two CPU hands
//! of other seeds (and, for the EVs, at least [`EV_FLOOR`]). Ties go to the CPU. No device, a refusal or the quick
//! profile: the class stays on the CPU with the reason.
//!
//! **Spots** (classes `preflop.mc/<players>/preflop/<size>/<payoff>/none/f32+tree=<pushfold|raise>`; `mc_gpu::accuracy::spots`):
//! 6-max chip EV push/fold at 10 bb, BB ante 1 bb posted first, from the stacks (`chip6_push_bba1`), and 6-handed ICM
//! (50/30/20) push/fold at 6 to 15 bb, a regular ante of 0.125 bb from every seat, from the stacks (`icm6_push_reg0125`);
//! `--thorough` adds 3-handed chip EV on a raise tree at 12 bb, BB ante 1 bb posted first, on top of the stacks
//! (`chip3_raise_bba1_top`), and 9-handed ICM (50/30/20/10/5) push/fold at 6 to 15 bb, BB ante 1 bb posted first, from the
//! stacks (`icm9_push_bba1`). A class with other players runs on the CPU until measured.

use super::flops::note;
use super::{median, Profile, Session};
use serde_json::{json, Map, Value};
use theta_preflop::mc_gpu::{self, accuracy};
use theta_runtime::compat::Compat;

/// Deals of each timed run.
const DEALS: u64 = 400_000;
/// The EV gap below which the GPU agrees whatever the CPU's own spread (EVs of two runs of this size differ by this much).
const EV_FLOOR: f64 = 2e-4;

fn spots(profile: Profile) -> Vec<accuracy::Spot> {
    let all = accuracy::spots(false);
    let want: &[&str] = if profile == Profile::Thorough {
        &[
            "chip6_push_bba1",
            "icm6_push_reg0125",
            "chip3_raise_bba1_top",
            "icm9_push_bba1",
        ]
    } else {
        &["chip6_push_bba1", "icm6_push_reg0125"]
    };
    want.iter()
        .filter_map(|w| all.iter().find(|s| s.name == *w).cloned())
        .collect()
}

/// The classes of the profile's spots.
#[cfg(test)]
pub(super) fn planned(profile: Profile) -> Vec<String> {
    spots(profile).iter().map(|s| s.solver(1, 8).gpu_class().key()).collect()
}

/// Adds the `preflop.mc` classes to the device table (and costs and detail).
pub(super) fn mc_classes(
    s: &mut Session,
    table: &mut Map<String, Value>,
    costs: &mut Map<String, Value>,
    detail: &mut Map<String, Value>,
) -> Result<(), String> {
    table.insert("preflop.mc/*".into(), json!("cpu"));
    let skip = if s.profile == Profile::Quick {
        Some("not measured by the quick profile (theta tune measures it)".to_string())
    } else {
        mc_gpu::refusal(Compat::Fixed).or_else(|| mc_gpu::ready().err())
    };
    if let Some(why) = skip {
        detail.insert(
            "preflop.mc/*".into(),
            json!({"choice": "cpu", "note": format!("preflop.mc: {why}")}),
        );
        note(s, &format!("preflop.mc classes: {why}: the CPU"));
        return Ok(());
    }
    detail.insert(
        "preflop.mc/*".into(),
        json!({"choice": "cpu", "note": "classes not measured: the CPU"}),
    );
    let threads = theta_preflop::resources::resolve_threads_for(
        theta_preflop::tuning::Workload::MonteCarlo,
        0,
    );
    for spot in spots(s.profile) {
        let mut base = spot.solver(1, 8);
        let class = base.gpu_class().key();
        if s.take_class(&class, table, costs, detail) {
            continue;
        }
        if s.device_time_up() {
            if s.cut(&class) {
                note(
                    s,
                    "preflop.mc classes: not all measured, the calibration's time was used up",
                );
            }
            continue;
        }
        let run = |gpu: bool, seed: u64| -> Result<(f64, theta_preflop::mc::McSolver), String> {
            let mut m = spot.solver(seed, 8);
            if gpu {
                m.use_gpu(true)?;
            }
            let t = std::time::Instant::now();
            m.sample_deals(DEALS, Some(threads), seed)?;
            Ok((t.elapsed().as_secs_f64(), m))
        };
        if let Err(e) = base.use_gpu(true).and_then(|()| s.clean(|| run(true, 1)).map(|_| ())) {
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
        s.clean(|| run(false, 1))?;
        let reps = s.repeats().max(3);
        let mut times = [Vec::new(), Vec::new()];
        let mut first: [Option<theta_preflop::mc::McSolver>; 2] = [None, None];
        let mut failed = None;
        'reps: for rep in 0..reps {
            for k in 0..2 {
                let i = (k + rep) % 2;
                match s.clean(|| run(i == 1, 10 + rep as u64)) {
                    Ok((t, m)) => {
                        times[i].push(t);
                        first[i].get_or_insert(m);
                    }
                    Err(e) if i == 1 && !super::ends(&e) => {
                        failed = Some(e);
                        break 'reps;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if let Some(e) = failed {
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
        let [cpu, gpu] = first;
        let (cpu, gpu) = (cpu.expect("timed"), gpu.expect("timed"));
        let other = s.clean(|| run(false, 99))?.1;
        let (g, c) = (accuracy::gap(&gpu, &cpu), accuracy::gap(&other, &cpu));
        let agrees = g.ev <= (2.0 * c.ev).max(EV_FLOOR) && g.strategy <= 2.0 * c.strategy.max(1e-3);
        let noise = |t: &[f64]| {
            let m = median(&mut t.to_vec());
            let (lo, hi) = t
                .iter()
                .fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
            (hi - lo) / 2.0 / m
        };
        let (ct, gt) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
        let need = super::device::DEVICE_MARGIN.max(2.0 * noise(&times[0]).max(noise(&times[1])));
        let win = 1.0 - gt / ct;
        let faster = agrees && win >= need;
        let choice = json!(if faster { "gpu" } else { "cpu" });
        let ms = |t: &[f64]| {
            t.iter()
                .map(|x| (x * 1e4).round() / 10.0)
                .collect::<Vec<_>>()
        };
        table.insert(class.clone(), choice.clone());
        costs.insert(class.clone(), json!({"cpu": (ct / DEALS as f64 * 1e9).round() / 1e9, "gpu": (gt / DEALS as f64 * 1e9).round() / 1e9}));
        detail.insert(
            class,
            json!({
                "choice": choice, "deals": DEALS, "players": spot.setup.players(), "spot": spot.name,
                "ante": accuracy::ante_text(&spot.setup, spot.name.ends_with("_top")),
                "device": gpu.gpu().map(|p| p.device().to_string()),
                "cpu_runs_ms": ms(&times[0]), "gpu_runs_ms": ms(&times[1]), "win_vs_cpu": (win * 1e4).round() / 1e4,
                "margin_needed": (need * 1e4).round() / 1e4, "agrees": agrees, "gpu_faster": faster,
                "ev_gap_gpu_cpu": g.ev, "ev_gap_cpu_cpu": c.ev, "strategy_gap_gpu_cpu": g.strategy, "strategy_gap_cpu_cpu": c.strategy,
                "note": "measured pick",
            }),
        );
    }
    Ok(())
}
