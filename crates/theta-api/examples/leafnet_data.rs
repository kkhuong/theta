//! Old generator, its lines are refused by the trainers; use `theta datagen` (datagen/README.md, "To remove").
//!
//! Training data for the learned flop values (`theta_preflop::realize::leafnet`): random 2-way flop
//! spots solved exactly, one flop each, written as JSON lines. Resumable: it leaves out the
//! spot numbers already in the file (a spot depends only on its number).
//!
//!   THETA_THREADS=4 cargo run --release -p theta-api --example leafnet_data -- OUT.jsonl COUNT
//!
//! Env: LEAFNET_TARGET (% pot, default 2), LEAFNET_MAXIT (60), LEAFNET_SPR_MAX (15), LEAFNET_WORKER /
//! LEAFNET_WORKERS (independent processes, each its own OUT file; COUNT is per worker),
//! LEAFNET_STOP_AT (unix seconds), LEAFNET_OFFSET (first spot number, so runs with other settings
//! draw other spots), LEAFNET_ICM=1 (every spot under tournament payouts: a final table, its
//! bubble, a satellite or winner-take-all around the pot; the line gains `icm` with the
//! tournament and its `icm_features`, and `delta` is a share of what the pot is worth in prize
//! money: the ICM net's data), LEAFNET_FGS=1 (the same tournaments valued by FGS, LEAFNET_FGS_DEPTH next hands
//! (2), then ICM: the flop's terminals paid the FGS value of the stacks after the hand; the line gains `tour` with
//! the `tournament_features` and the curve: the tournament net's data), LEAFNET_DEVICE=gpu (the flop solved on the
//! Metal GPU, `theta_postflop::realize::FlopDevice::Gpu`: f32 storage instead of 16-bit, the same tree, target, payoffs
//! and spot draw; the exploitability checks stay on the CPU; the line gains `"device"`, the one that solved it: a
//! spot the GPU refuses is solved on the CPU, never left out, with the reason in `"gpu_refused"`; build with
//! `--features gpu`; results/gpu_speed_2026-12-20). While a file PAUSE sits beside OUT, it finishes the example
//! and sleeps (checking every 10 s).
//! A spot that fails is recorded in OUT.skipped, and a run where more than LEAFNET_MAX_SKIPPED (0.02) of them fail
//! stops with exit code 3 (`spots::Tally`).
//!
//! Each spot: both players' preflop ranges (169 class weights: the top share of hands by all-in
//! equity, 6-65 % wide, sometimes capped (the top 2-10 % taken out), with noisy weights and a
//! mixed edge), a stack-to-pot ratio from 0.6 to 15 (log-uniform), one flop drawn from the 44
//! flop classes by weight, solved with realization's default tree and accuracy (flop 33 %, turn
//! 75 %, river check / all-in, 2 % of the pot or 60 iterations). The line holds the inputs and,
//! per player (out of position first) and class, the postflop minus check-down value (share of the
//! pot) and the class's weight on the board. It waits while `theta tune` runs or while swap grows
//! by 256 MB or more in a minute (the owner's rule: never grow swap), while less than LEAFNET_MIN_FREE_PCT (10) % of
//! memory is free and while the output's disk has less than LEAFNET_MIN_DISK_GB (25) GB free. A stop at any moment
//! loses at most the spot being solved: lines are written whole, and a half-written last line is dropped on resume.
//!
//! Every line carries `label_version` (`spots::label_version`: rounding, target_pct, max_iterations, tree, engine_commit);
//! build with THETA_ENGINE_COMMIT=$(git rev-parse HEAD) so that it names the engine.

//!
//! Opt-in speed-ups (`spots::Gen`, results/leafnet_fast_2026-12-21): LEAFNET_WARM=strategy (each solve seeded by the
//! last solve on the same flop; the spots taken in blocks of LEAFNET_BLOCK, 220, by flop and stack-to-pot ratio;
//! LEAFNET_WARM_EQ, 2), LEAFNET_CHECK_EVERY (exploitability checks, default every 20 iterations), LEAFNET_SUBS=k (k
//! turn cards per flop line read as extra samples into OUT's `.sub.jsonl`, `source: sub` with the parent's `n`, kept
//! only when the subgame's own gain (by the rule of the solves) is within the target; chip spots). With any of them the lines gain
//! `iterations`, `cpu_seconds` and `warm` / `subs`, and resuming goes by the spot numbers written. The stop rule is
//! the same.
//!
//! Opt-in label modes (`spots::Labels`, results/leafnet_teacher_2026-12-21): LEAFNET_FLOPS=K averages K flops per spot
//! (the spot's own first; LEAFNET_FLOPS_SKIP leaves the first ones out), LEAFNET_LABEL=teacher marks lines solved with
//! a tight LEAFNET_TARGET / LEAFNET_MAXIT. The lines gain `label` with each flop's own values.
use std::io::{BufRead, Write};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::realize::{aggregate, equity_vs, solve_flops, FlopRequest, Settings, Spot};

#[path = "leafnet_spots/mod.rs"]
mod spots;
use spots::{fgs_curve, solve_on_device};
use theta_postflop::realize::{FlopDevice, FlopPayoff};

fn swap_used_mb() -> f64 {
    let out = std::process::Command::new("sysctl").arg("vm.swapusage").output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    // "vm.swapusage: total = 4096.00M  used = 2932.19M  free = ..."
    text.split("used = ").nth(1).and_then(|s| s.split('M').next()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0)
}

/// Free space (GB) on the file system holding `path` (`df -k`); None when unknown.
fn disk_free_gb(path: &std::path::Path) -> Option<f64> {
    let out = std::process::Command::new("df").arg("-k").arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let kb: f64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb / 1048576.0)
}

/// Available memory as a share of the total; None when unknown.
fn memory_free_share() -> Option<f64> {
    let (a, t) = (theta_runtime::sysinfo::available_memory()?, theta_runtime::sysinfo::total_memory()?);
    (t > 0).then(|| a as f64 / t as f64)
}

/// Drops a last line a stop in the middle of a write left without its newline (so resuming never keeps half a spot).
fn drop_partial_line(path: &str) {
    let Ok(bytes) = std::fs::read(path) else { return };
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        return;
    }
    let keep = bytes.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
    eprintln!("{path}: dropping a partial last line ({} bytes)", bytes.len() - keep);
    if let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) {
        f.set_len(keep as u64).ok();
    }
}

fn tune_running() -> bool {
    std::process::Command::new("pgrep").args(["-f", "(^|/)theta tune"]).output().map(|o| !o.stdout.is_empty()).unwrap_or(false)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args.first().expect("OUT.jsonl").clone();
    let count: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(1000);
    drop_partial_line(&out_path);
    let done = std::fs::File::open(&out_path).map(|f| std::io::BufReader::new(f).lines().count()).unwrap_or(0);
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("open output");
    let strength = equity_vs(&vec![1.0; NUM_CLASSES], theta_preflop::compat::mode());
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    // Cost knobs (measured in results/leafnet_2026-12-14/README.md): accuracy, iterations, SPR cap.
    let envf = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let mut settings = Settings { flops: 1, ..Default::default() };
    settings.target_pct = envf("LEAFNET_TARGET", settings.target_pct);
    settings.max_iterations = envf("LEAFNET_MAXIT", settings.max_iterations as f64) as u32;
    let spr_max = envf("LEAFNET_SPR_MAX", 15.0);
    // LEAFNET_ICM=1: every spot under tournament payouts (`tournament`), for the ICM net.
    // LEAFNET_FGS=1: the same tournaments valued by FGS (LEAFNET_FGS_DEPTH next hands, default 2, then ICM): the
    // flop's terminals paid the FGS value curve (`fgs_curve`); the line gains `tour` (its `tournament_features`,
    // the depth) instead of `icm`, for the tournament net (leafnet_train with LEAFNET_TOUR=1).
    let fgs_mode = envf("LEAFNET_FGS", 0.0) > 0.0;
    let fgs_depth = envf("LEAFNET_FGS_DEPTH", 2.0) as usize;
    let icm_mode = envf("LEAFNET_ICM", 0.0) > 0.0 || fgs_mode;
    // LEAFNET_DEVICE=gpu: the flop on the GPU (its own LEAFNET_OFFSET range and file in mac_data.sh); cpu: the CPU;
    // auto or unset (2026-12-22, GPU everywhere): the shared device decision of each spot's class
    // `label/2/flop/<size>/<payoff>/none/f32` (theta_postflop::flop_device): the CPU unless `theta tune` measured the
    // GPU faster for it (a `workers` choice: the GPU for worker 0 of LEAFNET_WORKERS, the CPU for the others). Metal or
    // CubeCL, whichever this build has.
    let asked = std::env::var("LEAFNET_DEVICE").unwrap_or_else(|_| "auto".into());
    let device = match asked.as_str() {
        "gpu" => Some(FlopDevice::Gpu),
        "cpu" => Some(FlopDevice::Cpu),
        "auto" | "" => None,
        d => panic!("LEAFNET_DEVICE {d:?}: cpu, gpu or auto"),
    };
    // A GPU worker that cannot reach the GPU stops at once (it would skip every spot number otherwise).
    if device == Some(FlopDevice::Gpu) {
        if let Err(e) = theta_postflop::realize::flop_gpu_ready() {
            eprintln!("LEAFNET_DEVICE=gpu: {e}");
            std::process::exit(2);
        }
    }
    // Independent workers: worker k of n makes the examples whose number is k mod n.
    let worker = envf("LEAFNET_WORKER", 0.0) as usize;
    let workers = envf("LEAFNET_WORKERS", 1.0).max(1.0) as usize;
    // Stop at this time (unix seconds), e.g. 8am.
    let stop_at = envf("LEAFNET_STOP_AT", f64::INFINITY);
    let min_free_pct = envf("LEAFNET_MIN_FREE_PCT", 10.0);
    let min_disk_gb = envf("LEAFNET_MIN_DISK_GB", 25.0);
    let pause = std::path::Path::new(&out_path).parent().map(|d| d.join("PAUSE")).unwrap_or_else(|| "PAUSE".into());
    let swap0 = swap_used_mb();
    let mut last_swap = swap0;
    eprintln!("{done} examples in {out_path}; making {} more (swap at start {swap0:.0} MB)", count.saturating_sub(done));
    // Resume: this worker's next number after the lines it already wrote.
    let offset = envf("LEAFNET_OFFSET", 0.0) as usize;
    // By number, not by line count: a skipped spot leaves no line, and counting would solve later spots twice.
    let mut tally = spots::Tally::from_env(&out_path);
    let mut gpu_refused = 0;
    // Opt-in speed-ups (spots::Gen; results/leafnet_fast_2026-12-21). Off: the spots in number order, as always.
    let gen = spots::Gen::from_env();
    let labels = spots::Labels::from_env();
    assert!(!(gen.active() && labels.count > 1), "LEAFNET_FLOPS > 1 does not combine with LEAFNET_WARM / _CHECK_EVERY / _SUBS (one flop per spot)");
    // The speed-ups solve on the CPU only, and a line names one device: several flops could be solved on both.
    assert!(!((gen.active() || labels.count > 1) && device == Some(FlopDevice::Gpu)), "LEAFNET_WARM, _CHECK_EVERY, _SUBS and LEAFNET_FLOPS > 1 need LEAFNET_DEVICE=cpu");
    // Under auto the same: the CPU, so that one line's flops are never split between devices.
    let device = if (gen.active() || labels.count > 1) && device.is_none() { Some(FlopDevice::Cpu) } else { device };
    // Opt-in spot ledger (LEDGER=path, or LEDGER_RANGE=a..b on a pod): the spot numbers come from it instead of this
    // worker's slice (crates/theta-ledger, docs/USAGE.md "Spot ledger"); without them nothing changes.
    let ds = if fgs_mode { "hu-fgs" } else if icm_mode { "hu-icm" } else { "hu" };
    let mut feed = theta_ledger::Feed::from_env(ds, offset as u64, std::path::Path::new(&out_path), "n").unwrap_or_else(|e| panic!("{e}"));
    feed = feed.map(|f| f.with_limit(count as u64));
    // A warm start needs its spots sorted by flop; the ledger hands them out in number order.
    assert!(!(feed.is_some() && gen.warm.is_some()), "LEAFNET_WARM does not combine with LEDGER / LEDGER_RANGE");
    // A worker that died after writing a line and before telling the ledger: the number comes back, the line is there.
    let have = if feed.is_some() { spots::numbers_in(&out_path) } else { Default::default() };
    let slice = if feed.is_some() { Vec::new() } else { gen.order(&out_path, offset, worker, workers, count, envf("LEAFNET_BLOCK", 220.0) as usize, |n| {
        let d = spots::draw(n, &order, spr_max, icm_mode);
        (d.flop, d.spr)
    }) };
    let mut slice = slice.into_iter();
    let sub_path = out_path.strip_suffix(".jsonl").unwrap_or(&out_path).to_string() + ".sub.jsonl";
    let mut sub_file = (gen.subs > 0).then(|| std::fs::OpenOptions::new().create(true).append(true).open(&sub_path).expect("open the subgame file"));
    loop {
        let next = match feed.as_mut() {
            Some(f) => f.next_spot().map(|n| n as usize),
            None => slice.next(),
        };
        let Some(n) = next else { break };
        // The accuracy test sets' spots: a training line there leaks the test into training.
        if spots::TEST_SPOTS.contains(&n) {
            eprintln!("spot {n} is in the test sets' numbers {:?}: choose another LEAFNET_OFFSET / ledger range", spots::TEST_SPOTS);
            drop(feed);
            std::process::exit(2);
        }
        if have.contains(&n) {
            if let Some(f) = feed.as_mut() { f.done(n as u64); }
            continue;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        if now >= stop_at {
            eprintln!("stop time reached: stopping");
            break;
        }
        // While PAUSE exists (another job is timing benchmarks): sleep, checking every 10 s.
        let mut said = false;
        while pause.exists() {
            if !said {
                eprintln!("{} exists: paused", pause.display());
                said = true;
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
        loop {
            if tune_running() {
                eprintln!("theta tune is running: waiting");
                std::thread::sleep(std::time::Duration::from_secs(60));
                continue;
            }
            // Swap rarely shrinks on macOS: wait while it is growing (by 256 MB since the last look).
            let s = swap_used_mb();
            if s > last_swap + 256.0 {
                eprintln!("swap grew to {s:.0} MB: waiting");
                last_swap = s;
                std::thread::sleep(std::time::Duration::from_secs(60));
                continue;
            }
            last_swap = s;
            // The owner's machine rules: at least LEAFNET_MIN_FREE_PCT (10) % of memory free and LEAFNET_MIN_DISK_GB (25)
            // free on the output's disk, else wait.
            if let Some(f) = memory_free_share().filter(|&f| f * 100.0 < min_free_pct) {
                eprintln!("memory {:.0} % free (< {min_free_pct} %): waiting", f * 100.0);
                std::thread::sleep(std::time::Duration::from_secs(60));
                continue;
            }
            let dir = std::path::Path::new(&out_path).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
            if let Some(g) = disk_free_gb(dir).filter(|&g| g < min_disk_gb) {
                eprintln!("disk {g:.1} GB free (< {min_disk_gb} GB): waiting");
                std::thread::sleep(std::time::Duration::from_secs(300));
                continue;
            }
            break;
        }
        let spots::Drawn { oop, ip, spr, flop, flop_at, tour } = spots::draw(n, &order, spr_max, icm_mode);
        let pot = 10.0;
        let spot = Spot {
            node: 0,
            path: format!("leafnet-{n}"),
            players: vec![0, 1],
            order: vec![0, 1],
            pot,
            behind: vec![spr * pot, spr * pot],
            reach: vec![oop.clone(), ip.clone()],
            frequency: 1.0,
        };
        let t = std::time::Instant::now();
        let flops = labels.flops(flop_at);
        let weights: Vec<f64> = flops.iter().map(|f| f.1).collect();
        let curve = match (&tour, fgs_mode) {
            (Some((icm, _)), true) => match fgs_curve(icm, pot, fgs_depth) {
                Ok(c) => Some(c),
                Err(e) => {
                    if tally.fail(feed.as_mut(), n, &format!("FGS curve: {e}")) {
                        break;
                    }
                    continue;
                }
            },
            _ => None,
        };
        // Why the GPU refused this spot (the CPU then solved it), and the device it was given.
        let refused = std::sync::Mutex::new(None);
        let given = std::sync::Mutex::new(device.unwrap_or(FlopDevice::Cpu));
        let solve_on = |r: &FlopRequest, payoff: FlopPayoff| {
            let d = match device {
                Some(d) => d,
                None => label_device(r, worker, icm_mode),
            };
            *given.lock().unwrap() = d;
            let (evs, why) = solve_on_device(r, d, payoff)?;
            *refused.lock().unwrap() = why;
            Ok(evs)
        };
        let icm_solver = |r: &FlopRequest| solve_on(r, FlopPayoff::Icm(&tour.as_ref().unwrap().0));
        let curve_solver = |r: &FlopRequest| solve_on(r, FlopPayoff::Curve(curve.as_ref().unwrap()));
        let chips = |r: &FlopRequest| solve_on(r, FlopPayoff::Chips);
        let n64 = n as u64;
        let gen_solver = |r: &FlopRequest| gen.solve(r, n64, tour.as_ref().filter(|_| curve.is_none()).map(|t| &t.0), curve.as_ref());
        let cpu0 = theta_runtime::os::process_cpu_seconds();
        let solver: theta_preflop::realize::FlopSolver = if gen.active() {
            &gen_solver
        } else if curve.is_some() {
            &curve_solver
        } else if tour.is_some() {
            &icm_solver
        } else {
            &chips
        };
        let solves = match solve_flops(&spot, &flops, &settings, solver) {
            Ok(s) => s,
            Err(e) => {
                if tally.fail(feed.as_mut(), n, &e) {
                    break;
                }
                continue;
            }
        };
        let solved = aggregate(&spot, &solves, &weights, t.elapsed().as_secs_f64());
        let mean_weight = spots::mean_weight(&solves, &flops);
        // A NaN would be written as null and read back as a value.
        if let Err(e) = spots::finite_label(&solved.delta, &mean_weight, solved.exploitability_pct) {
            if tally.fail(feed.as_mut(), n, &format!("a label that is not a number: {e}")) {
                break;
            }
            continue;
        }
        let mut line = serde_json::json!({
            "n": n, "flop": flop, "spr": spr, "pot": pot, "oop": oop, "ip": ip,
            "delta": solved.delta, "weight": mean_weight,
            "checkdown": solved.checkdown_class, "exploitability_pct": solved.exploitability_pct, "largest_gain_pct": solved.largest_gain_pct, "seconds": solved.seconds,
            "label_version": spots::label_version(theta_postflop::tree::rounding_name(), &settings),
        });
        if given.into_inner().unwrap() == FlopDevice::Gpu {
            let why = refused.into_inner().unwrap();
            line["device"] = serde_json::json!(if why.is_some() { "cpu" } else { "gpu" });
            if why.is_none() {
                // The GPU stores f32, so the CPU store's 16-bit rounding is not this label's.
                line["label_version"] = spots::label_version("f32", &settings);
            }
            if let Some(why) = why {
                eprintln!("{n}: the GPU refused it, solved on the CPU: {why}");
                line["gpu_refused"] = serde_json::json!(why);
                gpu_refused += 1;
            }
        }
        if let (Some((icm, kind)), Some(c)) = (&tour, &curve) {
            let features = theta_preflop::realize::leafnet::tournament_features(pot, c.behind, |p, s| c.value_at(p, s));
            line["tour"] = serde_json::json!({"features": features, "model": "fgs", "depth": fgs_depth, "kind": kind,
                "behind": icm.behind, "others": icm.others, "payouts": icm.payouts, "curve": {"stacks": c.stacks, "values": c.values},
                "ante": "BB ante 1bb posted first, from the stack; blinds 0.5/1; in position on the button, out of position in the big blind"});
        } else if let Some((icm, kind)) = &tour {
            let features = theta_preflop::realize::leafnet::icm_features(pot, icm.behind, &icm.others, &icm.payouts);
            line["icm"] = serde_json::json!({"features": features, "kind": kind, "behind": icm.behind, "others": icm.others, "payouts": icm.payouts});
        }
        if gen.active() {
            gen.annotate(&mut line, n64, flop, &settings, solves[0].iterations, cpu0, sub_file.as_mut(), &sub_path);
        }
        if labels.active() {
            labels.annotate(&mut line, &solves, &flops, pot, theta_runtime::os::process_cpu_seconds() - cpu0);
        }
        writeln!(file, "{line}").expect("write");
        file.flush().ok();
        if let Some(f) = feed.as_mut() { f.done(n as u64); }
        tally.written += 1;
        eprintln!("{n}: {flop} spr {spr:.2} {:.1}s {:.2}% pot", solved.seconds, solved.exploitability_pct);
    }
    if gpu_refused > 0 {
        eprintln!("{gpu_refused} spots refused by the GPU and solved on the CPU");
    }
    // finish() may end the process: the unfinished numbers go back to the ledger first.
    drop(feed);
    tally.finish();
}

/// LEAFNET_DEVICE=auto: the device of a label spot from the shared decision (class `label/2/flop/...`, THETA_DEVICE
/// honoured). Only process worker 0 may take the GPU (mac_data.sh starts the workers as processes: one GPU worker
/// beside the CPU ones, never every process on one GPU). A class that cannot be read, or a decision error: the CPU.
fn label_device(r: &FlopRequest, worker: usize, tournament: bool) -> FlopDevice {
    // Nothing tuned to the GPU for labels (and THETA_DEVICE not asking for it): the CPU, without sizing the tree.
    let asked = theta_runtime::device::requested(None).unwrap_or(theta_runtime::device::Wanted::Cpu);
    if worker != 0 || (asked == theta_runtime::device::Wanted::Auto && !theta_runtime::tuning::device_table_uses_gpu("label/")) || asked == theta_runtime::device::Wanted::Cpu {
        return FlopDevice::Cpu;
    }
    let b = &r.bets;
    let bets = theta_postflop::realize::FlopBets { flop: b.flop.clone(), turn: b.turn.clone(), river: b.river.clone(), raise: b.raise.clone(), donk: b.donk.clone(), allin: b.allin, cap: b.cap, min_bet: r.min_bet };
    let class = theta_postflop::flop_device::class("label", &r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], tournament, r.target.pct);
    match class.and_then(|c| theta_postflop::flop_device::decide(asked, &c)) {
        Ok(d) => theta_postflop::flop_device::device_for(&d, Some(theta_runtime::workers::Worker::Gpu)),
        Err(_) => FlopDevice::Cpu,
    }
}
