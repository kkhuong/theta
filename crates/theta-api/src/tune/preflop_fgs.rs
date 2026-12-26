//! The `preflop.fgs` classes of the calibration: FGS's future hands on the GPU (theta-preflop `fgs::gpu`;
//! results/fgs_gpu_2026-12-24).
//!
//! **What is timed**: the building of a push/fold tree under FGS (every end state valued, which is where FGS's time goes) on
//! the CPU (the FGS workload's threads) and with the big batches on the GPU as a real solve does it (batches under
//! `fgs::gpu::Run::min_hands` stay on the CPU), a warm-up first (the kernels' compile, the table's upload), interleaved,
//! medians of at least 3.
//!
//! **Rule**: as the other classes: the GPU must beat the CPU by max(5 %, twice the noise) and agree with it: every end equity
//! within [`AGREEMENT`] of the prize pool. Ties go to the CPU. No device, a refusal or the quick profile: the CPU with the
//! reason. A class not measured is the CPU's.
//!
//! **Spots** (classes `preflop.fgs/<players>/preflop/small/icm/none/f32+depth=<1|2|3>`): the depths automatic depth gives, 4
//! players to depth 3 and 6 to depth 2 (default profile); `--thorough` adds 5 and 7 players to depth 2, 6 to depth 3 and 9 to depth 2. Depth 1
//! is not measured: its batches are too small for a GPU. Stacks 9.5 to 25 bb, BB ante of 1 bb posted first, from the stack,
//! prizes 50/32/22/16/12.5/10/8/6.5/5 (the first as many as players), 3-way pots followed one hand.

use super::flops::note;
use super::{median, Profile, Session};
use serde_json::{json, Map, Value};
use std::sync::Arc;
use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::fgs::gpu;
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
use theta_runtime::compat::Compat;
use theta_runtime::device::{Choice, Decision, Source};

/// The largest gap of an end equity, as a share of the prize pool (ARCHITECTURE.md principle 8: ICM within 1e-12; FGS results
/// within 4 decimals: this is far inside).
const AGREEMENT: f64 = 1e-9;

///
/// `dear`: the ones of 5 to 11 s a run, raced after every other kind of work had its turn. They are in the default profile, as there a GPU
/// gains most of all preflop (M3 Pro: 12 % of a whole solve).
fn spots(profile: Profile, dear: bool) -> &'static [(usize, usize)] {
    match (profile, dear) {
        (_, true) => &[(6, 3), (9, 2)],
        (Profile::Thorough, _) => &[(4, 3), (6, 2), (5, 2), (7, 2)],
        _ => &[(4, 3), (6, 2)],
    }
}

/// The hand of a spot.
fn hand(players: usize, depth: usize) -> (HandSetup, EquityModel) {
    const BB: i64 = 200_000;
    let stacks = [18.0, 12.5, 25.0, 14.0, 21.0, 16.5, 9.5, 12.0, 23.0];
    let prizes = [50.0, 32.0, 22.0, 16.0, 12.5, 10.0, 8.0, 6.5, 5.0];
    let mut setup = HandSetup::new(
        stacks[..players]
            .iter()
            .map(|s| (s * BB as f64) as i64)
            .collect(),
        BB,
        BB / 2,
        BB,
    )
    .with_compat(Compat::Fixed);
    setup.ante_type = AnteType::BigBlindAnteFirst;
    (
        setup,
        EquityModel::Fgs {
            payouts: prizes[..players].to_vec(),
            bounty: None,
            depth,
            depth_3way: 1,
            next_level: None,
        },
    )
}

/// Seconds and every end equity of a tree built on the CPU or with the GPU, and the hands the GPU solved.
fn build(players: usize, depth: usize, on_gpu: bool) -> Result<(f64, Vec<f64>, u64), String> {
    let (setup, model) = hand(players, depth);
    let d = Decision {
        choice: if on_gpu { Choice::Gpu } else { Choice::Cpu },
        note: None,
        warning: None,
        source: Source::Argument,
        class: String::new(),
        auto: false,
        strict: on_gpu,
    };
    // Strict, so that a failure is an error, but with the batches `auto` would send: that is what is timed.
    let mut run = gpu::Run::of(&d, false);
    run.min_hands = gpu::hands_that_pay();
    let run = Arc::new(run);
    let t = std::time::Instant::now();
    let s = gpu::with(&run, || {
        Solver::new(setup, model, 3, AlgorithmKind::FictitiousPlay)
    })?;
    let seconds = t.elapsed().as_secs_f64();
    let ends = s
        .nodes
        .iter()
        .filter_map(|n| {
            if let NodeKind::End(e) = &n.kind {
                Some(e.equity.iter().flatten().copied())
            } else {
                None
            }
        })
        .flatten()
        .collect();
    Ok((seconds, ends, run.stats().hands))
}

/// The classes of the profile's spots.
#[cfg(test)]
pub(super) fn planned(profile: Profile) -> Vec<String> {
    [false, true].iter().flat_map(|d| spots(profile, *d)).map(|&(players, depth)| gpu::class(players, depth).key()).collect()
}

/// The dear spots ([`spots`]), in a turn of their own.
pub(super) fn dear_classes(s: &mut Session) -> Result<(), String> {
    if s.profile == Profile::Quick {
        return Ok(());
    }
    let (mut table, mut costs, mut detail) = (Map::new(), Map::new(), Map::new());
    let ended = fgs_classes(s, true, &mut table, &mut costs, &mut detail);
    s.measured += costs.len();
    super::flops::merge(s, "device", table, costs, detail);
    ended
}

/// Adds the `preflop.fgs` classes to the device table (and costs and detail).
pub(super) fn fgs_classes(
    s: &mut Session,
    dear: bool,
    table: &mut Map<String, Value>,
    costs: &mut Map<String, Value>,
    detail: &mut Map<String, Value>,
) -> Result<(), String> {
    table.insert("preflop.fgs/*".into(), json!("cpu"));
    let skip = if s.profile == Profile::Quick {
        Some("not measured by the quick profile (theta tune measures it)".to_string())
    } else {
        gpu::refusal(Compat::Fixed).or_else(|| gpu::ready().err())
    };
    if let Some(why) = skip {
        detail.insert(
            "preflop.fgs/*".into(),
            json!({"choice": "cpu", "note": format!("preflop.fgs: {why}")}),
        );
        note(s, &format!("preflop.fgs classes: {why}: the CPU"));
        return Ok(());
    }
    detail.insert(
        "preflop.fgs/*".into(),
        json!({"choice": "cpu", "note": "classes not measured: the CPU"}),
    );
    for &(players, depth) in spots(s.profile, dear) {
        let class = gpu::class(players, depth).key();
        if s.take_class(&class, table, costs, detail) {
            continue;
        }
        if s.device_time_up() {
            if s.cut(&class) {
                note(
                    s,
                    "preflop.fgs classes: not all measured, the calibration's time was used up",
                );
            }
            continue;
        }
        let mut cpu_only = |why: String| {
            detail.insert(class.clone(), json!({"choice": "cpu", "note": why}));
            table.insert(class.clone(), json!("cpu"));
        };
        // Warm-up: both sides' tables, the kernels.
        let (_, want, _) = s.clean(|| build(players, depth, false))?;
        let hands = match s.clean(|| build(players, depth, true)) {
            Err(e) if super::ends(&e) => return Err(e),
            Err(e) => {
                cpu_only(theta_runtime::tuning::gpu_failed_note(&e));
                continue;
            }
            Ok((_, _, 0)) => {
                cpu_only("no batch of future hands is big enough for the GPU".into());
                continue;
            }
            Ok((_, _, hands)) => hands,
        };
        let reps = s.repeats().max(3);
        let mut times = [Vec::new(), Vec::new()];
        let mut gap = 0.0f64;
        let mut failed = None;
        'reps: for rep in 0..reps {
            for k in 0..2 {
                let i = (k + rep) % 2;
                match s.clean(|| build(players, depth, i == 1)) {
                    Ok((t, ends, _)) => {
                        times[i].push(t);
                        gap = want
                            .iter()
                            .zip(&ends)
                            .map(|(a, b)| (a - b).abs())
                            .fold(gap, f64::max);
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
            cpu_only(theta_runtime::tuning::gpu_failed_note(&e));
            note(
                s,
                &format!("{class}: the GPU failed while timing, the CPU: {e}"),
            );
            continue;
        }
        let noise = |t: &[f64]| {
            let (lo, hi) = t
                .iter()
                .fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
            (hi - lo) / 2.0 / median(&mut t.to_vec())
        };
        let (c, g) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
        let need = super::device::DEVICE_MARGIN.max(2.0 * noise(&times[0]).max(noise(&times[1])));
        let win = 1.0 - g / c;
        let (_, model) = hand(players, depth);
        let pool: f64 = if let EquityModel::Fgs { payouts, .. } = &model {
            payouts.iter().sum()
        } else {
            1.0
        };
        let agrees = gap <= AGREEMENT * pool;
        let faster = agrees && win >= need;
        let choice = json!(if faster { "gpu" } else { "cpu" });
        let ms = |t: &[f64]| {
            t.iter()
                .map(|x| (x * 1e4).round() / 10.0)
                .collect::<Vec<_>>()
        };
        table.insert(class.clone(), choice.clone());
        costs.insert(
            class.clone(),
            json!({"cpu": (c * 1e6).round() / 1e6, "gpu": (g * 1e6).round() / 1e6}),
        );
        detail.insert(class, json!({
            "choice": choice, "players": players, "depth": depth, "ante": "BB ante 1bb, posted first, from the stack",
            "gpu_hands": hands, "cpu_runs_ms": ms(&times[0]), "gpu_runs_ms": ms(&times[1]), "win_vs_cpu": (win * 1e4).round() / 1e4,
            "margin_needed": (need * 1e4).round() / 1e4, "agrees": agrees, "gpu_faster": faster, "max_gap": gap, "note": "measured pick",
        }));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spots simulate hands, have the BB ante, and give the classes the decision looks up.
    #[test]
    fn spots_are_what_the_notes_say() {
        for &(players, depth) in [false, true].iter().flat_map(|d| spots(Profile::Thorough, *d)) {
            let (setup, model) = hand(players, depth);
            assert_eq!(
                (setup.players(), setup.ante_type),
                (players, AnteType::BigBlindAnteFirst)
            );
            assert!(matches!(model, EquityModel::Fgs { depth: d, .. } if d == depth));
            assert_eq!(
                gpu::class(players, depth).key(),
                format!("preflop.fgs/{players}/preflop/small/icm/none/f32+depth={depth}")
            );
        }
        let (seconds, ends, on_gpu) = build(6, 1, false).unwrap();
        assert!(seconds > 0.0 && ends.len() > 100 && on_gpu == 0);
    }

    /// The two dear classes alone, on a real GPU (minutes on a slow one): each has GPU times, no failure for want of memory, and what lies free
    /// of the device's memory afterwards is under the limit (2026-12-26, a 24 GB card: both ended with "out of device memory").
    #[cfg(feature = "gpu-cubecl")]
    #[test]
    #[ignore = "a race of minutes: on a GPU, by name"]
    fn the_dear_classes_have_gpu_times() {
        use theta_runtime::cubecl_memory::{held, keeps};
        let (client, info) = theta_runtime::cubecl_device::device().unwrap();
        let mut s = Session::new(Profile::Default, crate::tune::Machine::now(), std::time::Duration::from_secs(3600), None);
        let (mut table, mut costs, mut detail) = (Map::new(), Map::new(), Map::new());
        fgs_classes(&mut s, true, &mut table, &mut costs, &mut detail).unwrap();
        eprintln!("{}: {:?}, {} may lie free", info.text(), held(&client), keeps(&client));
        for &(players, depth) in spots(Profile::Default, true) {
            let key = gpu::class(players, depth).key();
            eprintln!("{key}: {}", detail[&key]);
            assert!(detail[&key]["gpu_runs_ms"].as_array().is_some_and(|r| r.len() >= 3) && detail[&key]["agrees"] == true, "{}", detail[&key]);
        }
        assert!(held(&client).free() <= keeps(&client));
    }

    /// The race itself. Without a device: the CPU for the whole path, with the reason. With one (CI: a software device): each
    /// spot's class gets a pick that follows its timings, and the device agreed with the CPU.
    #[test]
    fn the_race_records_a_pick_per_class() {
        let mut s = Session::new(Profile::Default, crate::tune::Machine::now(), std::time::Duration::from_secs(3600), None);
        let (mut table, mut costs, mut detail) = (Map::new(), Map::new(), Map::new());
        fgs_classes(&mut s, false, &mut table, &mut costs, &mut detail).unwrap();
        assert_eq!(table["preflop.fgs/*"], "cpu");
        if gpu::refusal(Compat::Fixed).is_some() || gpu::ready().is_err() {
            assert_eq!(table.len(), 1);
            assert!(detail["preflop.fgs/*"]["note"]
                .as_str()
                .unwrap()
                .contains("preflop.fgs: "));
            return;
        }
        for &(players, depth) in spots(Profile::Default, false) {
            let key = gpu::class(players, depth).key();
            let d = &detail[&key];
            eprintln!("{key}: {d}");
            assert_eq!(table[&key], d["choice"]);
            if d["cpu_runs_ms"].is_array() {
                assert_eq!(d["agrees"], true);
                let faster =
                    d["win_vs_cpu"].as_f64().unwrap() >= d["margin_needed"].as_f64().unwrap();
                assert_eq!(d["choice"], if faster { "gpu" } else { "cpu" });
            } else {
                // Every batch too small for the device on a machine with this many threads.
                assert!(d["note"].as_str().unwrap().contains("big enough"), "{d}");
            }
        }
    }
}
