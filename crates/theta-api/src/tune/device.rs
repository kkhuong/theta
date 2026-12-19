//! The device knobs of the calibration: `postflop.device` (cpu, gpu, both per tree class) and `batch.device` (a flop
//! report with and without a GPU worker). (Moved out of tune.rs, 2026-12-19.)

use super::{agrees, median, memory_room, postflop, postflop_spot, timed, Answer, Profile, Session, MARGIN};
use serde_json::{json, Map, Value};
use theta_preflop::tuning;

/// CPU vs GPU per tree class (street x size x feature): the CPU (threads as chosen) is the
/// default; the GPU must agree and be faster by [`MARGIN`].
pub(super) fn device_classes(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "postflop.device";
    if !crate::postflop::gpu_ready() {
        s.knobs.insert(KNOB.into(), json!({"value": null, "measured": null,
            "note": "no GPU path in this build or machine (cargo build --release --features gpu, macOS): the CPU"}));
        return Ok(());
    }
    let profile = s.profile;
    let it = |q: u64, d: u64, t: u64| match profile {
        Profile::Quick => q,
        Profile::Default => d,
        Profile::Thorough => t,
    };
    let icm = |mut a: Value| {
        a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
        a["table"] = json!({"stacks": [2500, 2500], "other_stacks": [3000]});
        a
    };
    let with_exact = |mut a: Value| {
        a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
        a
    };
    let river = "Kh7d2c5s9h";
    let turn = "Kh7d2c5s";
    let mut classes: Vec<(String, Value)> = vec![
        ("chipev".into(), postflop_spot(river, it(80, 80, 160), 2000)),
        ("payoffs".into(), icm(postflop_spot(river, it(80, 80, 160), 2000))),
        ("exact".into(), with_exact(postflop_spot(river, it(40, 80, 100), 2000))),
    ];
    if profile != Profile::Quick {
        classes.push(("chipev".into(), postflop_spot(turn, it(0, 60, 120), 2000)));
        classes.push(("payoffs".into(), icm(postflop_spot(turn, it(0, 60, 120), 2000))));
        classes.push(("exact".into(), with_exact(postflop_spot(turn, it(0, 10, 30), 2000))));
    }
    // The last-iterate modes (DCFR+, no sums; on the GPU since 2026-12-18, results/gpu_compact_2026-12-18).
    for (suffix, key, v) in [("lowmem", "low_memory", json!(true)), ("compact", "storage", json!("compact"))] {
        for (board, ic, ie) in [(river, it(80, 80, 160), it(80, 80, 100)), (turn, it(0, 60, 120), it(0, 10, 30))].into_iter().filter(|x| x.1 > 0) {
            let set = |mut a: Value| { a[key] = v.clone(); a };
            classes.push((format!("chipev-{suffix}"), set(postflop_spot(board, ic, 2000))));
            classes.push((format!("exact-{suffix}"), set(with_exact(postflop_spot(board, ie, 2000)))));
        }
    }
    if profile == Profile::Thorough {
        // flop_small: one 75 % bet per street, stack 3500 (about 0.7 GB on the CPU).
        let mut flop = postflop_spot("Kh7d2c", 10, 3500);
        flop["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
        flop["cap"] = json!(1);
        flop["isomorphic"] = json!(false);
        classes.push(("chipev".into(), flop));
    }
    let mut table = Map::new();
    let mut detail = Map::new();
    for (feature, spot) in classes {
        s.check()?;
        if s.over_budget() {
            break;
        }
        // The class, from the tree's size (an estimate: nothing is built).
        let mut est_args = spot.clone();
        est_args["estimate_only"] = json!(true);
        let est = s.with_chosen(|| crate::call_uncached("postflop_solve", &est_args))?;
        let bytes = est.json["estimate"]["memory_bytes_full_tree"].as_u64().unwrap_or(0);
        let cards = spot["board"].as_str().unwrap_or("").len() / 2;
        let class = tuning::device_class(cards, bytes, &feature);
        let need = est.json["estimate"]["memory_bytes"].as_u64().unwrap_or(bytes);
        if memory_room(&s.machine).is_some_and(|room| 2 * need > room) {
            // The CPU and the GPU copy of the spot at once.
            detail.insert(class, json!({"measured": null, "note": format!("not measured: needs about {} MB twice, more than the calibration may use now", need >> 20)}));
            continue;
        }
        let with_device = |d: &str| {
            let mut a = spot.clone();
            a["device"] = json!(d);
            a
        };
        // The devices of this class: the CPU and the GPU, and both (the CPU and the GPU on one solve) where it runs
        // on this spot: its warm-up must run as both, else it is not measured (auto then never picks it).
        let mut devices = vec!["cpu", "gpu"];
        let mut notes = Map::new();
        let reps = s.repeats();
        let mut failed = None;
        // Warm-up of each (Metal pipelines, tables); both's share as the engine chose it in the solve.
        let mut share: Option<f64> = None;
        for d in ["cpu", "gpu", "both"] {
            match s.with_chosen(|| timed("postflop_solve", &with_device(d))) {
                Ok((_, json)) if d == "both" => {
                    if json["run"]["device"] == "both" {
                        share = json["run"]["gpu_share"].as_f64();
                        devices.push("both");
                    } else {
                        notes.insert("both".into(), json!(format!("not measured: {}", json["run"]["device_note"].as_str().unwrap_or("ran on another device"))));
                    }
                }
                Ok(_) => {}
                Err(e) if d == "both" => {
                    notes.insert("both".into(), json!(format!("not measured: {e}")));
                }
                Err(e) => failed = Some(e),
            }
        }
        // Both at the share its warm-up settled on, so every repeat runs the same split.
        let args_of = |d: &str| {
            let mut a = with_device(d);
            if d == "both" {
                if let Some(x) = share {
                    a["gpu_share"] = json!(x);
                }
            }
            a
        };
        let nd = devices.len();
        let mut times: Vec<Vec<f64>> = vec![Vec::new(); nd];
        let mut answers: Vec<Vec<Answer>> = vec![Vec::new(); nd];
        if failed.is_none() {
            'reps: for r in 0..reps {
                for k in 0..nd {
                    // The order rotates each repeat.
                    let i = (k + r) % nd;
                    s.check()?;
                    match s.with_chosen(|| postflop(args_of(devices[i]))) {
                        Ok(run) => {
                            times[i].push(run.seconds);
                            answers[i].push(run.answer);
                        }
                        Err(e) => {
                            failed = Some(e);
                            break 'reps;
                        }
                    }
                }
            }
        }
        if let Some(e) = failed {
            detail.insert(class.clone(), json!({"error": e}));
            continue;
        }
        let noise = if feature.contains('-') { 0.5 } else { 0.0 };
        let medians: Vec<f64> = times.iter().map(|t| median(&mut t.clone())).collect();
        let c = medians[0];
        // The fastest device that agrees with the CPU and beats it by MARGIN; else the CPU.
        let mut best = 0;
        let mut entry = Map::new();
        for i in 1..nd {
            let agree = answers[0].iter().zip(&answers[i]).try_for_each(|(a, b)| agrees(a, b, noise));
            let name = devices[i];
            entry.insert(format!("{name}_agrees"), json!(agree.is_ok()));
            entry.insert(format!("{name}_disagreement"), json!(agree.as_ref().err()));
            entry.insert(format!("{name}_speedup"), json!((c / medians[i] * 1000.0).round() / 1000.0));
            if agree.is_ok() && medians[i] < c * (1.0 - MARGIN) && medians[i] < medians[best] {
                best = i;
            }
        }
        let chosen = match devices[best] {
            "gpu" => tuning::TunedDevice::Gpu,
            "both" => tuning::TunedDevice::Both(share.unwrap_or(0.5) as f32),
            _ => tuning::TunedDevice::Cpu,
        };
        table.insert(class.clone(), chosen.to_json());
        for (i, d) in devices.iter().enumerate() {
            entry.insert(format!("{d}_ms"), json!((medians[i] * 1e4).round() / 10.0));
            entry.insert(format!("{d}_runs_ms"), json!(times[i].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>()));
        }
        entry.insert("measured".into(), json!(devices));
        entry.insert("iterations".into(), spot["max_iterations"].clone());
        entry.insert("tree_bytes".into(), json!(bytes));
        // Kept under the old names too (text tables, results scripts).
        entry.insert("agrees".into(), entry.get("gpu_agrees").cloned().unwrap_or(json!(false)));
        entry.insert("gpu_speedup".into(), entry.get("gpu_speedup").cloned().unwrap_or(Value::Null));
        if let Some(x) = share {
            entry.insert("both_share".into(), json!((x * 1000.0).round() / 1000.0));
        }
        for (k, v) in notes {
            entry.insert(k, v);
        }
        detail.insert(class, Value::Object(entry));
    }
    s.knobs.insert(
        KNOB.into(),
        json!({"value": if table.is_empty() { Value::Null } else { Value::Object(table.clone()) }, "default": "the GPU only with exact bunching",
               "workload": "postflop_solve on the CPU vs the GPU vs both (where both runs), theta-check's river_srp / turn_srp (and flop_small, thorough), chip EV, ICM 50/30/20, exact bunching (8-max, depth 20 bb); f32, low_memory and compact (chipev-lowmem, exact-compact, ...)",
               "classes": detail}),
    );
    if !table.is_empty() {
        s.chosen.push((KNOB.into(), Value::Object(table)));
    }
    Ok(())
}

/// The batch device (`batch.device`): a small flop report (`postflop_report`, 4 flops, a fixed number of iterations)
/// with the CPU worker alone vs with a GPU worker beside it (device both); both is kept only when every flop agrees
/// with the CPU's (values within both exploitabilities + 0.2 % of the pot) and the report is faster by [`MARGIN`].
/// Not measured by the quick profile (auto then keeps the CPU worker alone).
pub(super) fn batch_device(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "batch.device";
    if !crate::postflop::gpu_ready() {
        s.skip(KNOB, "no GPU path in this build or machine: the CPU worker alone");
        return Ok(());
    }
    if s.profile == Profile::Quick {
        s.skip(KNOB, "not measured by the quick profile (theta tune measures it): the CPU worker alone");
        return Ok(());
    }
    s.check()?;
    if s.over_budget() {
        s.skip(KNOB, "not measured: the calibration's time was used up");
        return Ok(());
    }
    let iterations = if s.profile == Profile::Thorough { 20 } else { 10 };
    let mut spot = postflop_spot("Kh7d2c", iterations, 3500);
    spot.as_object_mut().unwrap().remove("handle");
    spot.as_object_mut().unwrap().remove("board");
    spot["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
    spot["cap"] = json!(1);
    spot["settle"] = json!(false);
    if let Some(room) = memory_room(&s.machine) {
        spot["memory_mb"] = json!(room / 1_000_000);
    }
    let flops = ["Kh7d2c", "9s8s4d", "AhJc5d", "Qc6c3s"];
    let report = |device: &str| json!({"spot": spot, "flops": flops, "refresh": true, "lead_raise": "", "device": device});
    let run = |device: &str| -> Result<(f64, Value), String> { s.with_chosen(|| timed("postflop_report", &report(device))) };
    // Warm-up of both: it must run with a GPU worker, else both is not measured.
    let (_, warm) = run("both")?;
    if warm["run_device"]["used"] != "both" {
        s.skip(KNOB, &format!("not measured: {}", warm["run_device"]["why"].as_str().unwrap_or("the GPU worker did not run")));
        return Ok(());
    }
    let reps = if s.machine.busy { 1 } else { 2 };
    let mut times = [Vec::new(), Vec::new()];
    let mut outs: [Vec<Value>; 2] = [Vec::new(), Vec::new()];
    for r in 0..reps {
        for k in 0..2 {
            let i = (k + r) % 2;
            s.check()?;
            let (t, out) = run(if i == 0 { "cpu" } else { "both" })?;
            times[i].push(t);
            outs[i].push(out);
        }
    }
    // Each flop as a postflop answer: OOP's and IP's EV, exploitability (chips; the pot 1000).
    let pot = 1000.0;
    let answer = |row: &Value| {
        let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
        Answer::Postflop([f(&row["oop"]["ev"]), f(&row["ip"]["ev"]), f(&row["exploitability_pct"]) / 100.0 * pot], pot)
    };
    let mut disagreement = None;
    for (a, b) in outs[0].iter().zip(&outs[1]) {
        for (ra, rb) in a["flops"].as_array().into_iter().flatten().zip(b["flops"].as_array().into_iter().flatten()) {
            if let Err(e) = agrees(&answer(ra), &answer(rb), 0.0) {
                disagreement.get_or_insert(format!("{}: {e}", ra["flop"].as_str().unwrap_or("?")));
            }
        }
    }
    let (c, b) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
    let both = disagreement.is_none() && b < c * (1.0 - MARGIN);
    let gpu_flops: u64 = outs[1].iter().map(|o| o["run_device"]["flops_by_device"]["gpu"].as_u64().unwrap_or(0)).sum();
    let value = json!({"flop": if both { "both" } else { "cpu" }});
    s.knobs.insert(
        KNOB.into(),
        json!({"value": value, "default": "CPU workers only",
               "workload": format!("postflop_report of {} flops (flop_small's tree: one 75 % bet per street, stack 3500), {iterations} iterations each, CPU worker alone vs a GPU worker beside it", flops.len()),
               "cpu_ms": (c * 1e4).round() / 10.0, "both_ms": (b * 1e4).round() / 10.0, "speedup": (c / b * 1000.0).round() / 1000.0,
               "agrees": disagreement.is_none(), "disagreement": disagreement, "gpu_flops_per_report": gpu_flops as f64 / reps as f64,
               "workers": warm["run_device"]["workers"],
               "cpu_runs_ms": times[0].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
               "both_runs_ms": times[1].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>()}),
    );
    s.chosen.push((KNOB.into(), value));
    Ok(())
}

