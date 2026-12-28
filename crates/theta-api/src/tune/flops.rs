//! The flop-solve classes of the calibration (GPU everywhere phase 1, 2026-12-22; owner's decision 4: measured up
//! front by the default profile): the realization rounds' flops (`realize/2/flop/<size>/chipev/none/f32+target=2`) and
//! the leaf-net labels (`label/2/flop/<size>/icm/none/f32+target=2`; `--thorough` adds the chip-EV labels and ICM
//! rounds). Labels solved to another target are other classes (the CPU until measured).
//!
//! **What is timed**: a batch of 4 flops solved to the realization target (2 % of the pot, at most 60 iterations:
//! `theta_preflop::realize::Settings::default`), as the rounds and the label generator solve them, on
//! - `cpu`: two CPU workers on the realization threads (`FLOPS_AT_ONCE`, today's rounds),
//! - `workers`: the same plus a GPU worker taking flops from the back (`theta_runtime::workers`),
//! - `gpu`: every flop on the GPU, one after another (measured by `measure_flop_paths` only: both users of these classes
//!   run a GPU choice as one GPU worker beside the CPU workers, so tune races `cpu` and `workers`).
//!
//! **Rule**: as the heads-up classes (`device.rs`): a warm-up, at least 3 runs each, interleaved; a path other than the
//! CPU must beat it by max(5 %, twice the noise) and agree with it on every flop: every hand's postflop EV within the
//! CPU's own one-step spread (`one_step_spread`: what one more CPU iteration moves the answer; the owner's data rule,
//! so GPU labels are only used where they are as precise as the CPU's) and within 2 % of the pot (the label bar; the
//! GPU solves the same tree in f32, the CPU in 16-bit), and the check-down EVs equal. Agreement is judged on a batch
//! with every flop on the GPU (the flops a GPU worker takes depend on timing; the choice must hold for any of them). Ties go
//! to the CPU. The class's size is the GPU's f32 tree (`flop_device::class`): small trees here, which the nearest
//! smaller size rule carries to bigger ones (a GPU worker's win not on a Mac).

use super::{median, Profile, Session};
use serde_json::{json, Map, Value};
use theta_postflop::realize::{FlopBets, FlopDevice, FlopEvs, FlopIcm, FlopPayoff};
use theta_runtime::workers::{self, Job, Plan, Worker};

/// One flop class's spot: its path, payoffs and the batch's flops.
struct FlopSpot {
    path: &'static str,
    icm: Option<FlopIcm>,
}

const FLOPS: [&str; 4] = ["Kh7d2c", "9s8s4d", "AhJc5d", "Qc6c3s"];
const POT: f64 = 5.0;
const EFF: f64 = 15.0;
const TARGET_PCT: f64 = 2.0;
const MAX_IT: u32 = 60;

/// A batch's stopping rule: exploitability target (% of the pot) or iterations.
#[derive(Clone, Copy, Debug)]
struct Target {
    pct: f64,
    max_it: u32,
}

/// The realization rounds' and the labels' rule today ([`TARGET_PCT`], [`MAX_IT`]).
const ROUNDS: Target = Target { pct: TARGET_PCT, max_it: MAX_IT };

fn bets() -> FlopBets {
    let b = theta_preflop::realize::Bets::default();
    FlopBets { flop: b.flop, turn: b.turn, river: b.river, raise: b.raise, donk: b.donk, allin: b.allin, cap: b.cap }
}

/// A third of the combos (every third combo index, weights 1 and 0.5): a small representative tree.
fn ranges() -> [Vec<f32>; 2] {
    let r = |off: usize| (0..1326).map(|i| if (i + off).is_multiple_of(3) { if i % 2 == 0 { 1.0 } else { 0.5 } } else { 0.0 }).collect();
    [r(0), r(1)]
}

fn spots(profile: Profile) -> Vec<FlopSpot> {
    let icm = FlopIcm { behind: [15.0, 22.0], others: vec![25.0, 12.0], payouts: vec![0.5, 0.3, 0.2] };
    let mut v = vec![FlopSpot { path: "realize", icm: None }, FlopSpot { path: "label", icm: Some(icm.clone()) }];
    if profile == Profile::Thorough {
        v.push(FlopSpot { path: "label", icm: None });
        v.push(FlopSpot { path: "realize", icm: Some(icm) });
    }
    v
}

/// One batch on `path` ("cpu", "workers", "gpu"): seconds, each flop's answer and the flops the GPU solved.
fn batch(spot: &FlopSpot, path: &str, at: Target, stop: &std::sync::atomic::AtomicBool) -> Result<(f64, Vec<FlopEvs>, usize), String> {
    let (b, r) = (bets(), ranges());
    let payoff = match &spot.icm {
        Some(i) => FlopPayoff::Icm(i),
        None => FlopPayoff::Chips,
    };
    let solve = |k: usize, d: FlopDevice| {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("stopped".to_string());
        }
        theta_postflop::realize::solve_flop_evs_on(d, FLOPS[k], POT, EFF, &b, [&r[0], &r[1]], at.pct, at.max_it, payoff).map(|s| (s.evs, s.device == FlopDevice::Gpu))
    };
    let t = std::time::Instant::now();
    if path == "gpu" {
        let mut out = Vec::new();
        let mut on_gpu = 0;
        for k in 0..FLOPS.len() {
            let (e, g) = solve(k, FlopDevice::Gpu)?;
            on_gpu += g as usize;
            out.push(e);
        }
        return Ok((t.elapsed().as_secs_f64(), out, on_gpu));
    }
    let threads = theta_preflop::resources::threads_for(theta_preflop::tuning::Workload::Realize);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    let plan = Plan { cpu_workers: theta_preflop::realize::FLOPS_AT_ONCE, gpu_worker: path == "workers" };
    let out = workers::run(FLOPS.len(), plan, stop, |k, w| {
        let d = if w == Worker::Gpu { FlopDevice::Gpu } else { FlopDevice::Cpu };
        match pool.install(|| solve(k, d)) {
            Ok(x) => Job::Done(x),
            Err(e) => Job::Failed(e),
        }
    }, |_| {});
    let secs = t.elapsed().as_secs_f64();
    let res = out.into_results()?;
    let on_gpu = res.iter().filter(|x| x.1).count();
    Ok((secs, res.into_iter().map(|x| x.0).collect(), on_gpu))
}

/// The largest gap between two batches' answers, as a share of the pot: (postflop EVs, check-down EVs). Hands that
/// differ in number or combo: infinite.
fn gap(a: &[FlopEvs], b: &[FlopEvs]) -> (f64, f64) {
    let (mut post, mut down) = (0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        for p in 0..2 {
            if x.hands[p].len() != y.hands[p].len() {
                return (f64::INFINITY, f64::INFINITY);
            }
            for (h, g) in x.hands[p].iter().zip(&y.hands[p]) {
                if h.0 != g.0 {
                    return (f64::INFINITY, f64::INFINITY);
                }
                post = post.max((h.1 - g.1).abs() / POT);
                down = down.max((h.2 - g.2).abs() / POT);
            }
        }
    }
    (post, down)
}

/// The CPU's own one-step spread on `cpu` (a batch's CPU answers): each flop solved again on the CPU for exactly one
/// iteration more than it stopped at, and the largest per-hand postflop EV change, as a share of the pot. The CPU is
/// bit-repeatable, so this is what one more step of the same solve moves the answer: the precision a label already has.
/// The owner's data rule (2026-12-22): a GPU answer is only used where it is that close to the CPU's.
fn one_step_spread(spot: &FlopSpot, cpu: &[FlopEvs], stop: &std::sync::atomic::AtomicBool) -> Result<f64, String> {
    let (b, r) = (bets(), ranges());
    let payoff = match &spot.icm {
        Some(i) => FlopPayoff::Icm(i),
        None => FlopPayoff::Chips,
    };
    let threads = theta_preflop::resources::threads_for(theta_preflop::tuning::Workload::Realize);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().map_err(|e| e.to_string())?;
    let mut spread = 0.0f64;
    for (k, a) in cpu.iter().enumerate() {
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("stopped".into());
        }
        // Target 0: no early stop, exactly iterations + 1.
        let next = pool.install(|| theta_postflop::realize::solve_flop_evs_on(FlopDevice::Cpu, FLOPS[k], POT, EFF, &b, [&r[0], &r[1]], 0.0, a.iterations + 1, payoff))?.evs;
        spread = spread.max(gap(std::slice::from_ref(a), std::slice::from_ref(&next)).0);
    }
    Ok(spread)
}

/// The classes of the profile's flop spots, nothing solved.
#[cfg(test)]
pub(super) fn planned(profile: Profile) -> Result<Vec<String>, String> {
    let (b, r) = (bets(), ranges());
    let class = |s: &FlopSpot| theta_postflop::flop_device::class(s.path, FLOPS[0], POT, EFF, &b, [&r[0], &r[1]], s.icm.is_some(), ROUNDS.pct).map(|c| c.key());
    if profile == Profile::Quick { Ok(vec![]) } else { spots(profile).iter().map(class).collect() }
}

/// Measures the flop classes and adds them to the device table (`device`): see the module documentation.
pub(super) fn flop_classes(s: &mut Session) -> Result<(), String> {
    const KNOB: &str = "device";
    if s.profile == Profile::Quick {
        note(s, "flop classes (realize/, label/): not measured by the quick profile (theta tune measures them): the CPU");
        return Ok(());
    }
    if theta_postflop::realize::flop_gpu_ready().is_err() || theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        note(s, &format!("flop classes (realize/, label/): {}", super::device::no_gpu_note()));
        return Ok(());
    }
    let mut table = Map::new();
    let mut costs = Map::new();
    let mut detail = Map::new();
    // Set for a solve somebody starts: the batches stop at their next flop.
    let stop = s.stop_flag();
    let mut ended = Ok(());
    'spots: for spot in spots(s.profile) {
        // What ends the calibration ends the loop, with the classes before it kept.
        macro_rules! run {
            ($what:expr) => {
                match s.clean(|| $what) {
                    Err(e) if super::ends(&e) => {
                        ended = Err(e);
                        break 'spots;
                    }
                    r => r,
                }
            };
        }
        let (b, r) = (bets(), ranges());
        let class = theta_postflop::flop_device::class(spot.path, FLOPS[0], POT, EFF, &b, [&r[0], &r[1]], spot.icm.is_some(), ROUNDS.pct)?.key();
        if s.take_class(&class, &mut table, &mut costs, &mut detail) {
            continue;
        }
        if s.device_time_up() {
            if s.cut(&class) {
                note(s, "flop classes: not all measured, the calibration's time was used up");
            }
            continue;
        }
        // The GPU alone is not raced: both users of these classes run a GPU choice as a GPU worker beside the CPU ones
        // (the rounds' worker queue; leafnet_data's process worker 0), so `workers` is what a GPU choice would run
        // (measure_flop_paths below times the GPU alone too). A third less calibration time.
        let names = ["cpu", "workers"];
        // Warm-up (Metal pipelines, tables); a path that fails is not measured.
        let mut skipped = Map::new();
        let mut failed = None;
        let mut kept = Vec::new();
        for n in names {
            match run!(batch(&spot, n, ROUNDS, &stop)) {
                Ok(_) => kept.push(n),
                Err(e) if n == "cpu" => return Err(e),
                Err(e) => {
                    failed = Some(theta_runtime::tuning::gpu_failed_note(&e));
                    skipped.insert(n.into(), json!(e));
                }
            }
        }
        let reps = s.repeats().max(3);
        let mut times: Vec<Vec<f64>> = vec![Vec::new(); kept.len()];
        let mut answers: Vec<Option<Vec<FlopEvs>>> = vec![None; kept.len()];
        let mut on_gpu = vec![0usize; kept.len()];
        for rep in 0..reps {
            for k in 0..kept.len() {
                let i = (k + rep) % kept.len();
                let (t, a, g) = run!(batch(&spot, kept[i], ROUNDS, &stop))?;
                times[i].push(t);
                on_gpu[i] = g;
                answers[i].get_or_insert(a);
            }
        }
        // The data rule: a GPU path agrees only within the CPU's own one-step spread (and the 2 % label bar).
        let spread = run!(one_step_spread(&spot, answers[0].as_deref().unwrap_or(&[]), &stop))?;
        // Agreement is judged on every flop solved on the GPU, not only the flops the GPU worker happened to take
        // (which depend on timing): a GPU choice must be safe for whichever flops it gets.
        let gpu_all = if kept.len() > 1 { Some(run!(batch(&spot, "gpu", ROUNDS, &stop))?) } else { None };
        let noise = |t: &[f64]| {
            let m = median(&mut t.to_vec());
            let (lo, hi) = t.iter().fold((f64::INFINITY, 0.0f64), |(l, h), &x| (l.min(x), h.max(x)));
            (hi - lo) / 2.0 / m
        };
        let c = median(&mut times[0].clone());
        let mut best = 0;
        let mut entries = Map::new();
        for i in 0..kept.len() {
            let m = median(&mut times[i].clone());
            let (post, down) = gap(answers[0].as_deref().unwrap_or(&[]), answers[i].as_deref().unwrap_or(&[]));
            let (gpu_post, gpu_down) = match (&gpu_all, i) {
                (Some((_, a, g)), 1..) if *g == FLOPS.len() => gap(answers[0].as_deref().unwrap_or(&[]), a),
                (Some(_), 1..) => (f64::INFINITY, f64::INFINITY), // some flop refused the GPU: not judged, not chosen
                _ => (0.0, 0.0),
            };
            let agrees = post.max(gpu_post) <= 0.02 && post.max(gpu_post) <= spread && down.max(gpu_down) <= 1e-6;
            let need = super::device::DEVICE_MARGIN.max(2.0 * noise(&times[i]).max(noise(&times[0])));
            let win = 1.0 - m / c;
            // A GPU path that ran every flop on the CPU (refused) measured the CPU: not a GPU win.
            let eligible = i != 0 && agrees && on_gpu[i] > 0 && win >= need;
            if eligible && m < median(&mut times[best].clone()) {
                best = i;
            }
            entries.insert(kept[i].into(), json!({
                "median_ms": (m * 1e4).round() / 10.0, "runs_ms": times[i].iter().map(|t| (t * 1e4).round() / 10.0).collect::<Vec<_>>(),
                "noise": (noise(&times[i]) * 1e4).round() / 1e4, "win_vs_cpu": (win * 1e4).round() / 1e4,
                "margin_needed": if i == 0 { Value::Null } else { json!((need * 1e4).round() / 1e4) },
                "agrees": agrees, "max_ev_gap_pot": (post * 1e5).round() / 1e5, "flops_on_gpu": on_gpu[i],
                "gpu_every_flop_max_ev_gap_pot": if i == 0 { Value::Null } else { json!((gpu_post * 1e5).round() / 1e5) },
                "cpu_one_step_spread_pot": (spread * 1e5).round() / 1e5,
            }));
        }
        let choice = match kept[best] {
            "workers" => json!({"workers": {"gpu": 1, "cpu_threads": 0}}),
            "gpu" => json!("gpu"),
            _ => json!("cpu"),
        };
        table.insert(class.clone(), choice.clone());
        // Seconds per flop, per path (the class's own unit).
        costs.insert(class.clone(), Value::Object(kept.iter().zip(&times).map(|(n, t)| (n.to_string(), json!((median(&mut t.clone()) / FLOPS.len() as f64 * 1e6).round() / 1e6))).collect()));
        detail.insert(class, json!({"choice": choice, "note": failed, "paths": entries, "skipped": skipped, "flops": FLOPS, "target_pct": TARGET_PCT, "max_iterations": MAX_IT,
            "pot": POT, "stack": EFF, "payoff": if spot.icm.is_some() { "icm 50/30/20" } else { "chip EV" }, "ante": "none: the pot is dead money"}));
    }
    s.measured += table.len();
    merge(s, KNOB, table, costs, detail);
    ended
}

/// A note on the device table's entry (kept beside its other notes).
pub(super) fn note(s: &mut Session, why: &str) {
    let e = s.knobs.entry("device").or_insert_with(|| json!({"value": null}));
    let mut notes: Vec<Value> = e.get("notes").and_then(Value::as_array).cloned().unwrap_or_default();
    notes.push(json!(why));
    e["notes"] = json!(notes);
}

/// Adds measured classes to the device table (`value`, `costs`, `classes`) and keeps the table in force for what is
/// measured later.
pub(super) fn merge(s: &mut Session, knob: &str, table: Map<String, Value>, costs: Map<String, Value>, detail: Map<String, Value>) {
    if table.is_empty() && detail.is_empty() {
        return;
    }
    let e = s.knobs.entry(knob).or_insert_with(|| json!({"value": null}));
    let mut value = e["value"].as_object().cloned().unwrap_or_default();
    value.extend(table);
    if !value.is_empty() {
        e["value"] = Value::Object(value.clone());
    }
    for (key, add) in [("costs", costs), ("classes", detail)] {
        let mut m = e[key].as_object().cloned().unwrap_or_default();
        m.extend(add);
        e[key] = Value::Object(m);
    }
    s.chosen.retain(|(k, _)| k != knob);
    if !value.is_empty() {
        s.chosen.push((knob.into(), Value::Object(value)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measurement of `results/gpu_everywhere_1_2026-12-22`: every flop class of the thorough profile on every path,
    /// `THETA_FLOP_REPS` interleaved runs (default 3), one JSON line per class. Ignored: minutes, and needs a GPU.
    #[test]
    #[ignore]
    ///
    /// Also: THETA_FLOP_TARGET (% of the pot, default 2) and THETA_FLOP_MAX_IT (default 60): another stopping rule;
    /// THETA_FLOP_PATHS (default `cpu,workers,gpu`; the CPU always first); THETA_FLOP_CLASSES (e.g. `label/icm`, default
    /// all); THETA_FLOP_REPS=0 runs each path once (gaps only, no timing). Each line also has the CPU's one-step spread.
    fn measure_flop_paths() {
        let never = std::sync::atomic::AtomicBool::new(false);
        let env = |k: &str| std::env::var(k).ok();
        let reps: usize = env("THETA_FLOP_REPS").and_then(|v| v.parse().ok()).unwrap_or(3);
        let at = Target { pct: env("THETA_FLOP_TARGET").and_then(|v| v.parse().ok()).unwrap_or(TARGET_PCT), max_it: env("THETA_FLOP_MAX_IT").and_then(|v| v.parse().ok()).unwrap_or(MAX_IT) };
        let paths = env("THETA_FLOP_PATHS").unwrap_or_else(|| "cpu,workers,gpu".into());
        let mut names: Vec<&str> = vec!["cpu"];
        names.extend(paths.split(',').filter(|p| *p != "cpu"));
        let classes = env("THETA_FLOP_CLASSES");
        for spot in spots(Profile::Thorough) {
            let payoff = if spot.icm.is_some() { "icm" } else { "chipev" };
            let key = format!("{}/{payoff}", spot.path);
            if classes.as_ref().is_some_and(|c| !c.split(',').any(|x| x == key)) {
                continue;
            }
            let n = names.len();
            let mut times = vec![Vec::new(); n];
            let mut answers: Vec<Option<Vec<FlopEvs>>> = vec![None; n];
            let mut on_gpu = vec![0usize; n];
            for (i, name) in names.iter().enumerate() {
                let (t, a, g) = batch(&spot, name, at, &never).unwrap();
                if reps == 0 {
                    times[i].push(t);
                    on_gpu[i] = g;
                    answers[i] = Some(a);
                }
            }
            for rep in 0..reps {
                for k in 0..n {
                    let i = (k + rep) % n;
                    let (t, a, g) = batch(&spot, names[i], at, &never).unwrap();
                    times[i].push(t);
                    on_gpu[i] = g;
                    answers[i].get_or_insert(a);
                }
            }
            let spread = one_step_spread(&spot, answers[0].as_deref().unwrap(), &never).unwrap();
            let iterations: Vec<u32> = answers[0].as_deref().unwrap().iter().map(|e| e.iterations).collect();
            let row: Vec<Value> = (0..n)
                .map(|i| {
                    let (post, down) = gap(answers[0].as_deref().unwrap(), answers[i].as_deref().unwrap());
                    let it: Vec<u32> = answers[i].as_deref().unwrap().iter().map(|e| e.iterations).collect();
                    json!({"path": names[i], "median_s": median(&mut times[i].clone()), "runs_s": times[i], "flops_on_gpu": on_gpu[i], "iterations": it,
                           "max_ev_gap_pot": post, "max_checkdown_gap_pot": down, "within_cpu_one_step_spread": post <= spread})
                })
                .collect();
            println!("{}", json!({"path": spot.path, "payoff": payoff, "flops": FLOPS, "target_pct": at.pct, "max_iterations": at.max_it,
                                  "cpu_iterations": iterations, "cpu_one_step_spread_pot": spread, "paths": row}));
        }
    }

    #[test]
    fn gaps_are_shares_of_the_pot() {
        let e = |x: f64| FlopEvs { hands: [vec![(1, x, 0.5)], vec![(2, 0.0, 0.0)]], exploitability: 0.0, held: 0.0, largest: None, iterations: 1 };
        assert!((gap(&[e(1.0)], &[e(1.05)]).0 - 0.05 / POT).abs() < 1e-12);
        assert_eq!(gap(&[e(1.0)], &[e(1.0)]), (0.0, 0.0));
        let other = FlopEvs { hands: [vec![(3, 1.0, 0.5)], vec![(2, 0.0, 0.0)]], exploitability: 0.0, held: 0.0, largest: None, iterations: 1 };
        assert!(gap(&[e(1.0)], &[other]).0.is_infinite());
    }
}
