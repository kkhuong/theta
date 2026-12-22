//! The device knobs of the calibration: `postflop.device` (cpu, gpu, both per tree class) and `batch.device` (a flop
//! report with and without a GPU worker). (Moved out of tune.rs, 2026-12-19; time to the target, noise margins, memory
//! checks, quiet-machine marks and a holdout the same day, Kevin: "theta tune must reliably find the fastest path on
//! any machine".)
//!
//! How a class is decided ([`decide`]):
//! - **Candidates**: the CPU; the GPU (the kernel the engine routes the tree to: the subtree kernel, else the
//!   breadth-first one on Metal; the wgpu kernel on its adapter elsewhere), unless the GPU is a software one (Mesa
//!   lavapipe / llvmpipe, WARP, a virtual machine's paravirtual device: never measured, never chosen); both at the
//!   GPU's share 0.3 and 0.5 where the split engine takes the tree.
//! - **What is timed**: a whole `postflop_solve` to an exploitability target (not a time per iteration: a faster
//!   iteration that needs more of them loses), so the tree's build, the copies to and from the GPU and the checks are
//!   in it. A run that does not reach the target within its cap cannot be chosen.
//! - **Statistics**: a warm-up, then at least 3 runs each, interleaved (the order rotates); medians; each candidate's
//!   noise is half its runs' spread over its median. A path other than the CPU is chosen only when it agrees with the
//!   CPU and its median is below the CPU's by at least `max(5 %, twice the larger noise)`; ties go to the CPU.
//! - **Memory**: a path whose estimated memory (the CPU's tree; the GPU's full tree and working rows) is over what the
//!   calibration may use is not run and cannot be chosen; each path's estimate and the process's peak after it are
//!   recorded.
//! - **Quiet machine**: the load and (macOS) the thermal state are read before each class; a class measured busy or
//!   throttled is marked, and the file then says `confidence: low` (solves name it in `run.device_note`).
//! - **Holdout** (default and thorough profiles): other spots of measured classes, each solved by every candidate;
//!   the regret is the chosen path's median over the fastest one's, minus 1.

use super::{agrees, median, memory_room, postflop_spot, timed, Answer, Profile, Session};
use serde_json::{json, Map, Value};
use theta_preflop::tuning;

/// The smallest win a path other than the CPU needs (and twice the noise, if more).
pub const DEVICE_MARGIN: f64 = 0.05;

/// The format-3 device table (theta_runtime::device classes); heads-up classes are `solve/2/...`.
const KNOB: &str = "device";

/// The class of a calibration spot: heads-up postflop_solve, its board's street, the full tree's size, and its legacy
/// feature read as payoff, bunching and storage (chipev | payoffs | exact, `-lowmem` | `-compact` | `-16bit`).
pub(super) fn spot_class(cards: usize, full_tree_bytes: u64, feature: &str) -> theta_runtime::device::Class {
    let (base, storage) = feature.split_once('-').unwrap_or((feature, "f32"));
    let (payoff, bunching) = match base {
        "payoffs" => ("icm", "none"),
        "exact" => ("chipev", "exact"),
        _ => ("chipev", "none"),
    };
    theta_runtime::device::Class::postflop("solve", 2, cards, full_tree_bytes, payoff, bunching, storage)
}

/// The classes a measured class's choice is written under: itself, and for exact bunching the same class with
/// tournament payoffs (format 2's exact class stood for both, and its spots measure chip EV only: kept so an ICM solve
/// with exact bunching keeps today's device; the payoff is a terminal value table on both kernels).
fn written_under(class: &str) -> Vec<String> {
    let mut v = vec![class.to_string()];
    if let Some(c) = theta_runtime::device::Class::parse(class).filter(|c| c.bunching == "exact" && c.payoff == "chipev") {
        v.push(theta_runtime::device::Class { payoff: "icm".into(), ..c }.key());
    }
    v
}

/// The device measurements' own time (not the thread knobs' budget, which a busy machine uses up first): quick 2
/// minutes, default 8, thorough 25, counted from the first class; a class not started in time is listed as not measured.
fn device_budget(profile: Profile) -> std::time::Duration {
    std::time::Duration::from_secs(match profile {
        Profile::Quick => 120,
        Profile::Default => 480,
        Profile::Thorough => 1500,
    })
}

thread_local! {
    static DEVICE_START: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

/// Whether the device measurements' time ([`device_budget`]) is used up (it starts at the first call).
fn device_over_budget(profile: Profile) -> bool {
    let start = DEVICE_START.with(|c| *c.get().get_or_insert_with(std::time::Instant::now));
    DEVICE_START.with(|c| c.set(Some(start)));
    start.elapsed() > device_budget(profile)
}

/// A calibration spot: the class's feature and postflop_solve's arguments (to an accuracy target, with a cap).
struct ClassSpot {
    feature: String,
    args: Value,
}

fn to_target(board: &str, accuracy: f64, cap: u64, stack: u64) -> Value {
    let mut a = postflop_spot(board, cap, stack);
    a["accuracy"] = json!(accuracy);
    a.as_object_mut().unwrap().remove("check_every");
    a
}

fn with_icm(mut a: Value) -> Value {
    a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    a["table"] = json!({"stacks": [2500, 2500], "other_stacks": [3000]});
    a
}

fn exact(mut a: Value) -> Value {
    a["bunching"] = json!({"default": "8max", "in_pot": ["BTN", "BB"], "depth_bb": 20, "method": "exact"});
    a
}

fn storage(mut a: Value, suffix: &str) -> Value {
    match suffix {
        "lowmem" => a["low_memory"] = json!(true),
        "compact" => a["storage"] = json!("compact"),
        "16bit" => a["storage"] = json!("16bit"),
        _ => {}
    }
    a
}

fn flop_small(accuracy: f64, cap: u64) -> Value {
    let mut f = to_target("Kh7d2c", accuracy, cap, 3500);
    f["bets"] = json!({"flop": {"bet": "75", "raise": "a"}, "turn": {"bet": "75", "raise": "a"}, "river": {"bet": "75", "raise": "a"}});
    f["cap"] = json!(1);
    f
}

/// The class spots of a profile: quick (first use: the river's chip EV, payoffs and exact bunching, and the turn
/// with exact bunching, where the GPU wins most), default (river and turn in every feature and storage: a few
/// minutes) and thorough (also the flop).
fn class_spots(profile: Profile) -> Vec<ClassSpot> {
    let (river, turn) = ("Kh7d2c5s9h", "Kh7d2c5s");
    let acc = if profile == Profile::Quick { 0.5 } else { 0.3 };
    let mut v = vec![
        ClassSpot { feature: "chipev".into(), args: to_target(river, acc, 3000, 2000) },
        ClassSpot { feature: "payoffs".into(), args: with_icm(to_target(river, acc, 3000, 2000)) },
        ClassSpot { feature: "exact".into(), args: exact(to_target(river, acc, 3000, 2000)) },
    ];
    if profile == Profile::Quick {
        // A one-size turn (75 % and all-in, cap 1): the same class (turn/small/exact) at a fraction of the time.
        let mut t = exact(to_target(turn, 1.0, 1000, 2000));
        t["bets"] = json!({"turn": {"bet": "75,a", "raise": "a"}, "river": {"bet": "75,a", "raise": "a"}});
        t["cap"] = json!(1);
        v.push(ClassSpot { feature: "exact".into(), args: t });
        return v;
    }
    v.push(ClassSpot { feature: "chipev".into(), args: to_target(turn, acc, 2000, 2000) });
    v.push(ClassSpot { feature: "payoffs".into(), args: with_icm(to_target(turn, acc, 2000, 2000)) });
    v.push(ClassSpot { feature: "exact".into(), args: exact(to_target(turn, 0.5, 2000, 2000)) });
    for suffix in ["lowmem", "compact"] {
        for (board, cap) in [(river, 3000), (turn, 2000)] {
            v.push(ClassSpot { feature: format!("chipev-{suffix}"), args: storage(to_target(board, acc, cap, 2000), suffix) });
            v.push(ClassSpot { feature: format!("exact-{suffix}"), args: storage(exact(to_target(board, 0.5, cap, 2000)), suffix) });
        }
    }
    // Storage 16bit on the subtree kernels (2026-12-21): chip EV and payoffs (16-bit with bunching runs on the CPU).
    for (board, cap) in [(river, 3000), (turn, 2000)] {
        v.push(ClassSpot { feature: "chipev-16bit".into(), args: storage(to_target(board, acc, cap, 2000), "16bit") });
        v.push(ClassSpot { feature: "payoffs-16bit".into(), args: storage(with_icm(to_target(board, acc, cap, 2000)), "16bit") });
    }
    if profile == Profile::Thorough {
        v.push(ClassSpot { feature: "chipev".into(), args: flop_small(0.5, 600) });
        v.push(ClassSpot { feature: "chipev-lowmem".into(), args: storage(flop_small(0.5, 600), "lowmem") });
    }
    v
}

/// Holdout spots: other boards and ranges of measured classes (default and thorough profiles).
fn holdout_spots(profile: Profile) -> Vec<ClassSpot> {
    if profile == Profile::Quick {
        return Vec::new();
    }
    let mut wide = to_target("Qh9c4d2s7h", 0.3, 3000, 2000);
    wide["oop_range"] = json!("22+,A2s+,K2s+,Q6s+,J7s+,T7s+,97s+,86s+,75s+,64s+,54s,A2o+,K8o+,Q9o+,J9o+,T9o");
    let mut v = vec![
        ClassSpot { feature: "chipev".into(), args: wide },
        ClassSpot { feature: "chipev".into(), args: to_target("As8d5c3h", 0.3, 2000, 2000) },
        ClassSpot { feature: "exact".into(), args: exact(to_target("Jc8s5d3h2c", 0.3, 3000, 2000)) },
        ClassSpot { feature: "payoffs".into(), args: with_icm(to_target("Td6h3c2s", 0.3, 2000, 2000)) },
    ];
    if profile == Profile::Thorough {
        let mut f = flop_small(0.5, 600);
        f["board"] = json!("9s8s4d");
        v.push(ClassSpot { feature: "chipev".into(), args: f });
    }
    v
}

/// (busy, throttled): the 1-minute load over half the cores; macOS's thermal or performance warning (`pmset -g therm`
/// records a level). Elsewhere the thermal state is not read (None).
fn machine_state() -> (bool, Option<bool>) {
    let cores = theta_preflop::sysinfo::cores() as f64;
    let busy = std::env::var("THETA_TUNE_BUSY").map(|v| v == "1").unwrap_or_else(|_| theta_runtime::sysinfo::load_average().is_some_and(|l| l >= 0.5 * cores));
    #[cfg(target_os = "macos")]
    let throttled = std::process::Command::new("/usr/bin/pmset").args(["-g", "therm"]).output().ok().map(|o| {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        t.lines().any(|l| {
            let l = l.trim();
            (l.contains("Warning Level") || l.contains("warning level")) && !l.starts_with("Note:")
                || l.starts_with("CPU_Speed_Limit") && l.split('=').nth(1).and_then(|v| v.trim().parse::<u32>().ok()).is_some_and(|v| v < 100)
        })
    });
    #[cfg(not(target_os = "macos"))]
    let throttled = None;
    (busy, throttled)
}

/// One measured path of a class.
#[derive(Clone)]
struct Path {
    name: String,
    args: Value,
    times: Vec<f64>,
    answers: Vec<Answer>,
    converged: bool,
    iterations: Vec<u64>,
    /// Seconds per iteration of each run's solve loop (run.elapsed_ms / iterations): the unit real solves record.
    per_iteration: Vec<f64>,
    ran: Value,
    note: Option<String>,
    memory_est: f64,
    peak_after: Option<u64>,
}

impl Path {
    fn median(&self) -> f64 {
        median(&mut self.times.clone())
    }
    /// Half the spread of the runs over the median.
    fn noise(&self) -> f64 {
        let (lo, hi) = self.times.iter().fold((f64::INFINITY, 0.0f64), |(l, h), &t| (l.min(t), h.max(t)));
        if self.times.len() < 2 { 0.0 } else { (hi - lo) / 2.0 / self.median() }
    }
}

/// A run of a path: seconds, the answer, converged, iterations, what ran (device, kernel, share, loop seconds).
fn run_once(s: &Session, args: &Value) -> Result<(f64, Answer, bool, u64, Value), String> {
    let (t, j) = s.with_chosen(|| timed("postflop_solve", args))?;
    let f = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let run = &j["run"];
    let ran = json!({"device": run["device"], "kernel": run.get("gpu_kernel").cloned().unwrap_or(Value::Null), "gpu_share": run.get("gpu_share").cloned().unwrap_or(Value::Null), "note": run["device_note"],
                     "loop_s": run["elapsed_ms"].as_f64().map(|m| m / 1e3)});
    Ok((t, Answer::Postflop([f(&j["game_value"]["oop"]), f(&j["game_value"]["ip"]), f(&j["exploitability"])], f(&j["pot_value"])),
        run["converged"] == true, run["iterations"].as_u64().unwrap_or(0), ran))
}

/// The decision of one class spot: the paths measured and the choice.
struct Decision {
    class: String,
    choice: tuning::TunedDevice,
    detail: Value,
    paths: Vec<Path>,
}

/// Why a path needing `need` bytes is not run in the calibration's memory `room` (None: it fits).
fn over_room(need: f64, room: Option<f64>) -> Option<String> {
    room.filter(|r| need > *r).map(|r| format!("needs about {:.0} MB, more than the {:.0} MB the calibration may use", need / 1e6, r / 1e6))
}

/// Ok(Err(why)): the class cannot be measured (the CPU path, the reference, does not fit in the memory the calibration
/// may use); the calibration goes on with the next class.
fn decide(s: &mut Session, spot: &ClassSpot, software_gpu: bool) -> Result<Result<Decision, String>, String> {
    s.check()?;
    let mut est_args = spot.args.clone();
    est_args["estimate_only"] = json!(true);
    let est = s.with_chosen(|| crate::call_uncached("postflop_solve", &est_args))?;
    let e = &est.json["estimate"];
    let full = e["memory_bytes_full_tree"].as_f64().unwrap_or(0.0);
    let cpu_need = e["memory_bytes"].as_f64().unwrap_or(full);
    let cards = spot.args["board"].as_str().unwrap_or("").len() / 2;
    let class = spot_class(cards, full as u64, &spot.feature).key();
    let room = memory_room(&s.machine).map(|r| r as f64);
    let gpu_need = full * 1.5;
    let (busy, throttled) = machine_state();
    let mut names = vec!["cpu".to_string()];
    let mut skipped = Map::new();
    if software_gpu {
        skipped.insert("gpu".into(), json!("a software GPU: never measured, never chosen"));
    } else if crate::postflop::gpu_ready() {
        names.push("gpu".into());
        names.push("both:0.3".into());
        names.push("both:0.5".into());
    }
    let mut paths: Vec<Path> = Vec::new();
    for n in &names {
        let need = if n == "cpu" { cpu_need } else { gpu_need };
        if let Some(why) = over_room(need, room) {
            skipped.insert(n.clone(), json!(why));
            continue;
        }
        let mut a = spot.args.clone();
        match n.split_once(':') {
            Some((d, share)) => {
                a["device"] = json!(d);
                a["gpu_share"] = json!(share.parse::<f64>().unwrap_or(0.5));
            }
            None => a["device"] = json!(n),
        }
        paths.push(Path { name: n.clone(), args: a, times: vec![], answers: vec![], converged: true, iterations: vec![], per_iteration: vec![], ran: Value::Null, note: None, memory_est: need, peak_after: None });
    }
    // Without the CPU (the reference every path is compared with) the class is not measured (review 2026-12-20: it
    // panicked when a busy machine's memory room was under the CPU tree's size).
    if let Some(why) = over_room(cpu_need, room) {
        return Ok(Err(format!("{class} not measured: the CPU {why}")));
    }
    // Warm-up: Metal pipelines, tables; a path that does not run as asked (refused) is dropped with the reason.
    let mut kept = Vec::new();
    for mut p in paths {
        s.check()?;
        match run_once(s, &p.args) {
            Ok((_, _, _, _, ran)) => {
                let want = p.name.split(':').next().unwrap_or("").to_string();
                if ran["device"] != want.as_str() {
                    skipped.insert(p.name.clone(), json!(format!("ran on the {}: {}", ran["device"].as_str().unwrap_or("?"), ran["note"].as_str().unwrap_or(""))));
                    continue;
                }
                p.ran = ran;
                kept.push(p);
            }
            Err(e) if p.name == "cpu" => return Err(e),
            Err(e) => {
                skipped.insert(p.name.clone(), json!(e));
            }
        }
    }
    let mut paths = kept;
    let reps = s.repeats().max(3);
    for r in 0..reps {
        for k in 0..paths.len() {
            let i = (k + r) % paths.len();
            s.check()?;
            match run_once(s, &paths[i].args) {
                Ok((t, ans, conv, it, ran)) => {
                    let p = &mut paths[i];
                    if let Some(l) = ran["loop_s"].as_f64().filter(|_| it > 0) {
                        p.per_iteration.push(l / it as f64);
                    }
                    p.times.push(t);
                    p.answers.push(ans);
                    p.converged &= conv;
                    p.iterations.push(it);
                    p.peak_after = theta_runtime::os::peak_rss_bytes();
                }
                Err(e) => paths[i].note = Some(e),
            }
        }
    }
    // The decision.
    let cpu = paths.iter().position(|p| p.name == "cpu").expect("the CPU path");
    let c = paths[cpu].median();
    let mut best = cpu;
    let mut entries = Map::new();
    for (i, p) in paths.iter().enumerate() {
        let m = p.median();
        let agree = if i == cpu { Ok(()) } else { paths[cpu].answers.iter().zip(&p.answers).try_for_each(|(a, b)| agrees(a, b, if spot.feature.contains('-') { 0.5 } else { 0.0 })) };
        let need = DEVICE_MARGIN.max(2.0 * p.noise().max(paths[cpu].noise()));
        let win = 1.0 - m / c;
        let eligible = i != cpu && p.note.is_none() && p.converged && agree.is_ok() && p.times.len() >= 3 && win >= need;
        if eligible && m < paths[best].median() {
            best = i;
        }
        entries.insert(p.name.clone(), json!({
            "median_ms": (m * 1e4).round() / 10.0, "runs_ms": p.times.iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
            "noise": (p.noise() * 1e4).round() / 1e4, "win_vs_cpu": (win * 1e4).round() / 1e4, "margin_needed": if i == cpu { Value::Null } else { json!((need * 1e4).round() / 1e4) },
            "converged": p.converged, "iterations": p.iterations, "agrees": agree.is_ok(), "disagreement": agree.err(), "error": p.note,
            "ran": p.ran, "memory_est_mb": (p.memory_est / 1e6).round(), "peak_rss_mb_after": p.peak_after.map(|b| b >> 20),
        }));
    }
    let choice = tuning::TunedDevice::from_cost_name(&paths[best].name).unwrap_or(tuning::TunedDevice::Cpu);
    let margin = 1.0 - paths[best].median() / c;
    let low = busy || throttled == Some(true);
    let detail = json!({
        "choice": choice.to_json(), "margin": (margin * 1e4).round() / 1e4, "paths": entries, "skipped": skipped,
        "target_pct": spot.args["accuracy"], "board": spot.args["board"], "tree_bytes": full as u64,
        "busy": busy, "throttled": throttled, "low_confidence": low,
        "measured": paths.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        // Each path's cost in the unit real solves record (seconds per iteration per GB of the full tree), so auto can
        // compare them with solves later (theta_runtime::tuning::learned_device).
        "costs": paths.iter().filter(|p| !p.per_iteration.is_empty() && full > 0.0)
            .map(|p| (p.name.clone(), json!((median(&mut p.per_iteration.clone()) / (full / 1e9) * 1e6).round() / 1e6))).collect::<Map<String, Value>>(),
        // The old keys (text tables, results scripts).
        "cpu_ms": entries.get("cpu").map(|e| e["median_ms"].clone()), "gpu_ms": entries.get("gpu").map(|e| e["median_ms"].clone()),
        "gpu_speedup": entries.get("gpu").map(|e| json!(((c / (e["median_ms"].as_f64().unwrap_or(f64::NAN) / 1e3)) * 1000.0).round() / 1000.0)),
        "agrees": entries.get("gpu").map_or(json!(true), |e| e["agrees"].clone()),
    });
    Ok(Ok(Decision { class, choice, detail, paths }))
}

/// Why there is no GPU to measure: the GPU found and what it lacks, or that the build has no GPU path (naming this
/// platform's build feature), or that there is no GPU.
pub(super) fn no_gpu_note() -> String {
    if let Some(why) = theta_study::spots::gpu_unused_reason() {
        return why;
    }
    if !cfg!(any(feature = "gpu", feature = "gpu-wgpu", feature = "gpu-cubecl")) {
        return format!("no GPU path in this build ({}): the CPU", theta_study::spots::gpu_build_hint());
    }
    "no GPU found: the CPU".into()
}

/// CPU vs GPU vs both per tree class (street x size x feature x storage): see the module documentation.
pub(super) fn device_classes(s: &mut Session) -> Result<(), String> {
    let identity = theta_study::spots::gpu_identity();
    let software = identity.as_ref().is_some_and(|g| g.software);
    if !crate::postflop::gpu_ready() {
        s.knobs.insert(KNOB.into(), json!({"value": null, "measured": null, "note": no_gpu_note()}));
        return Ok(());
    }
    DEVICE_START.with(|c| c.set(Some(std::time::Instant::now())));
    let mut table = Map::new();
    let mut detail = Map::new();
    let mut costs = Map::new();
    let mut low = false;
    for spot in class_spots(s.profile) {
        s.check()?;
        if device_over_budget(s.profile) {
            detail.insert(format!("{} {}", spot.args["board"].as_str().unwrap_or("?"), spot.feature), json!({"note": "not measured: the calibration's time was used up"}));
            break;
        }
        let d = match decide(s, &spot, software)? {
            Ok(d) => d,
            Err(why) => {
                detail.insert(format!("{} {}", spot.args["board"].as_str().unwrap_or("?"), spot.feature), json!({"note": why}));
                continue;
            }
        };
        low |= d.detail["low_confidence"] == true;
        for c in written_under(&d.class) {
            table.insert(c.clone(), d.choice.to_json());
            costs.insert(c, d.detail["costs"].clone());
        }
        detail.insert(d.class, d.detail);
    }
    let mut entry = json!({"value": if table.is_empty() { Value::Null } else { Value::Object(table.clone()) }, "default": "the GPU only with exact bunching (no tuning file); an unmeasured class: the CPU",
        "workload": "postflop_solve to an exploitability target (river and turn: theta-check's river_srp / turn_srp trees; flop_small with --thorough), chip EV, ICM 50/30/20, exact bunching (8-max, depth 20 bb); f32, low_memory, compact, 16-bit (chip EV and ICM; 16-bit with bunching runs on the CPU)",
        "candidates": "cpu, gpu (the engine's kernel), both at the GPU's share 0.3 and 0.5; never a software GPU",
        "rule": format!("medians of at least 3 runs after a warm-up; a path other than the CPU needs to agree, reach the target, and beat the CPU by max({:.0} %, twice the noise)", DEVICE_MARGIN * 100.0),
        "gpu": identity.as_ref().map(|g| json!({"name": g.text, "software": g.software})), "low_confidence": low, "costs": costs, "classes": detail});
    if software {
        entry["note"] = json!("a software GPU: only the CPU is measured");
    }
    s.knobs.insert(KNOB.into(), entry);
    if !table.is_empty() {
        s.chosen.push((KNOB.into(), Value::Object(table)));
    }
    if low {
        s.low_confidence = true;
    }
    // The holdout: other spots, every path, the regret of the choice the table makes for them.
    let holdout = holdout_spots(s.profile);
    if !holdout.is_empty() {
        let mut rows = Vec::new();
        for spot in holdout {
            s.check()?;
            if device_over_budget(s.profile) {
                break;
            }
            let Ok(d) = decide(s, &spot, software)? else { continue };
            let cards = spot.args["board"].as_str().unwrap_or("").len() / 2;
            let bytes = d.detail["tree_bytes"].as_u64().unwrap_or(0);
            let chosen = s.with_chosen(|| tuning::tuned(&spot_class(cards, bytes, &spot.feature))).map_or(tuning::TunedDevice::Cpu, |x| x.0);
            let name = match chosen {
                tuning::TunedDevice::Both(x) => format!("both:{}", if (x - 0.3).abs() < 0.05 { "0.3" } else { "0.5" }),
                d => d.name().to_string(),
            };
            let med = |n: &str| d.paths.iter().find(|p| p.name == n && !p.times.is_empty() && p.converged).map(Path::median);
            let fastest = d.paths.iter().filter(|p| !p.times.is_empty() && p.converged).map(|p| (p.median(), p.name.clone())).min_by(|a, b| a.0.total_cmp(&b.0));
            let excess = match (med(&name).or_else(|| med("cpu")), &fastest) {
                (Some(m), Some((f, _))) => m / f - 1.0,
                _ => f64::NAN,
            };
            rows.push(json!({"board": spot.args["board"], "class": d.class, "table_choice": name, "fastest": fastest.as_ref().map(|x| x.1.clone()),
                             "regret": (excess * 1e4).round() / 1e4, "paths": d.detail["paths"]}));
        }
        let excesses: Vec<f64> = rows.iter().filter_map(|r| r["regret"].as_f64()).collect();
        let max = excesses.iter().cloned().fold(0.0f64, f64::max);
        let mean = if excesses.is_empty() { f64::NAN } else { excesses.iter().sum::<f64>() / excesses.len() as f64 };
        s.holdout = Some(json!({"spots": rows, "max_regret": (max * 1e4).round() / 1e4, "mean_regret": (mean * 1e4).round() / 1e4}));
    }
    Ok(())
}

/// The batch device (`batch.device`): a 4-flop report (`postflop_report`, flop_small's tree, report accuracy 1.5 %
/// of the pot) with the CPU worker alone vs with a GPU worker beside it (device both); both is kept only when every
/// flop agrees with the CPU's (values within both exploitabilities + 0.2 % of the pot) and the report is faster by
/// max(5 %, twice the noise). Not measured by the quick profile (auto then keeps the CPU worker alone).
pub(super) fn batch_device(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "batch.device";
    if !crate::postflop::gpu_ready() {
        s.skip(KNOB, &format!("{}: the CPU worker alone", no_gpu_note()));
        return Ok(());
    }
    if theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        s.skip(KNOB, "a software GPU: the CPU worker alone");
        return Ok(());
    }
    if s.profile == Profile::Quick {
        s.skip(KNOB, "not measured by the quick profile (theta tune measures it): the CPU worker alone");
        return Ok(());
    }
    s.check()?;
    if device_over_budget(s.profile) {
        s.skip(KNOB, "not measured: the calibration's time was used up");
        return Ok(());
    }
    let mut spot = flop_small(1.5, 600);
    spot.as_object_mut().unwrap().remove("handle");
    spot.as_object_mut().unwrap().remove("board");
    spot["settle"] = json!(false);
    if let Some(room) = memory_room(&s.machine) {
        spot["memory_mb"] = json!(room / 1_000_000);
    }
    let flops = ["Kh7d2c", "9s8s4d", "AhJc5d", "Qc6c3s"];
    let report = |device: &str| json!({"spot": spot, "flops": flops, "refresh": true, "lead_raise": "", "device": device});
    let run = |device: &str| -> Result<(f64, Value), String> { s.with_chosen(|| timed("postflop_report", &report(device))) };
    let (busy, throttled) = machine_state();
    // Warm-up of both: it must run with a GPU worker, else both is not measured.
    let (_, warm) = run("both")?;
    if warm["run_device"]["used"] != "both" {
        s.skip(KNOB, &format!("not measured: {}", warm["run_device"]["why"].as_str().unwrap_or("the GPU worker did not run")));
        return Ok(());
    }
    let reps = 3;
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
    let noise = |t: &[f64]| {
        let m = median(&mut t.to_vec());
        let (lo, hi) = t.iter().fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
        (hi - lo) / 2.0 / m
    };
    let (c, b) = (median(&mut times[0].clone()), median(&mut times[1].clone()));
    let need = DEVICE_MARGIN.max(2.0 * noise(&times[0]).max(noise(&times[1])));
    let both = disagreement.is_none() && 1.0 - b / c >= need;
    let gpu_flops: u64 = outs[1].iter().map(|o| o["run_device"]["flops_by_device"]["gpu"].as_u64().unwrap_or(0)).sum();
    let value = json!({"flop": if both { "both" } else { "cpu" }});
    if busy || throttled == Some(true) {
        s.low_confidence = true;
    }
    s.knobs.insert(
        KNOB.into(),
        json!({"value": value, "default": "CPU workers only",
               "workload": format!("postflop_report of {} flops (flop_small's tree: one 75 % bet per street, stack 3500) to 1.5 % of the pot, CPU worker alone vs a GPU worker beside it", flops.len()),
               "cpu_ms": (c * 1e4).round() / 10.0, "both_ms": (b * 1e4).round() / 10.0, "speedup": (c / b * 1000.0).round() / 1000.0,
               "margin": ((1.0 - b / c) * 1e4).round() / 1e4, "margin_needed": (need * 1e4).round() / 1e4, "busy": busy, "throttled": throttled,
               "agrees": disagreement.is_none(), "disagreement": disagreement, "gpu_flops_per_report": gpu_flops as f64 / reps as f64,
               "workers": warm["run_device"]["workers"],
               "cpu_runs_ms": times[0].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
               "both_runs_ms": times[1].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>()}),
    );
    s.chosen.push((KNOB.into(), value));
    Ok(())
}

#[cfg(test)]
mod tests {
    /// Calibration spots get format-3 classes; an exact-bunching choice is also written for tournament payoffs.
    #[test]
    fn spots_get_their_classes() {
        assert_eq!(super::spot_class(5, 1 << 20, "chipev").key(), "solve/2/river/small/chipev/none/f32");
        assert_eq!(super::spot_class(4, 1 << 20, "payoffs-16bit").key(), "solve/2/turn/small/icm/none/16bit");
        assert_eq!(super::spot_class(4, 100 << 20, "exact-lowmem").key(), "solve/2/turn/medium/chipev/exact/lowmem");
        assert_eq!(super::written_under("solve/2/turn/small/chipev/exact/f32"), ["solve/2/turn/small/chipev/exact/f32", "solve/2/turn/small/icm/exact/f32"]);
        assert_eq!(super::written_under("solve/2/turn/small/icm/none/f32"), ["solve/2/turn/small/icm/none/f32"]);
    }

    #[test]
    fn a_path_over_the_memory_room_is_named_not_run() {
        // decide() returns the class as not measured when the CPU (its reference) is over the room, instead of
        // panicking on the missing CPU path (review 2026-12-20).
        assert!(super::over_room(300e6, Some(150e6)).unwrap().contains("300 MB"));
        assert!(super::over_room(100e6, Some(150e6)).is_none());
        assert!(super::over_room(1e12, None).is_none());
    }
}
