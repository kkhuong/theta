//! Training data for the learned flop values (`theta_preflop::realize::leafnet`): random heads-up flop
//! spots solved exactly, one flop each, written as JSON lines. Resumable: it counts the lines
//! already in the file and goes on from there (the spot of line n depends only on n).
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
//!
//! Each spot: both players' preflop ranges (169 class weights: the top share of hands by all-in
//! equity, 6-65 % wide, sometimes capped (the top 2-10 % taken out), with noisy weights and a
//! mixed edge), a stack-to-pot ratio from 0.6 to 15 (log-uniform), one flop drawn from the 44
//! flop classes by weight, solved with realization's default tree and accuracy (flop 33 %, turn
//! 75 %, river check / all-in, 2 % of the pot or 60 iterations). The line holds the inputs and,
//! per player (out of position first) and class, the postflop minus check-down value (share of the
//! pot) and the class's weight on the board. It waits while `theta tune` runs or while swap grows
//! by 256 MB or more in a minute (Kevin's rule: never grow swap), while less than LEAFNET_MIN_FREE_PCT (10) % of
//! memory is free and while the output's disk has less than LEAFNET_MIN_DISK_GB (25) GB free. A stop at any moment
//! loses at most the spot being solved: lines are written whole, and a half-written last line is dropped on resume.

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
    let start = offset + worker + done * workers;
    let (mut written, mut gpu_refused, mut skipped) = (0, 0, 0);
    for n in (start..offset + count * workers).step_by(workers) {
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
            // Kevin's machine rules: at least LEAFNET_MIN_FREE_PCT (10) % of memory free and LEAFNET_MIN_DISK_GB (25)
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
        let spots::Drawn { oop, ip, spr, flop, tour } = spots::draw(n, &order, spr_max, icm_mode);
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
        let flops = vec![(flop.to_string(), 1.0)];
        let curve = match (&tour, fgs_mode) {
            (Some((icm, _)), true) => match fgs_curve(icm, pot, fgs_depth) {
                Ok(c) => Some(c),
                Err(e) => {
                    eprintln!("{n}: FGS curve: {e}");
                    skipped += 1;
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
        let solver: theta_preflop::realize::FlopSolver = if curve.is_some() {
            &curve_solver
        } else if tour.is_some() {
            &icm_solver
        } else {
            &chips
        };
        let solves = match solve_flops(&spot, &flops, &settings, solver) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{n}: {e}");
                skipped += 1;
                continue;
            }
        };
        let solved = aggregate(&spot, &solves, &[1.0], t.elapsed().as_secs_f64());
        let mut line = serde_json::json!({
            "n": n, "flop": flop, "spr": spr, "pot": pot, "oop": oop, "ip": ip,
            "delta": solved.delta, "weight": [solves[0].weight[0].clone(), solves[0].weight[1].clone()],
            "checkdown": solved.checkdown_class, "exploitability_pct": solved.exploitability_pct, "seconds": solved.seconds,
        });
        if given.into_inner().unwrap() == FlopDevice::Gpu {
            let why = refused.into_inner().unwrap();
            line["device"] = serde_json::json!(if why.is_some() { "cpu" } else { "gpu" });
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
        writeln!(file, "{line}").expect("write");
        file.flush().ok();
        written += 1;
        eprintln!("{n}: {flop} spr {spr:.2} {:.1}s {:.2}% pot", solved.seconds, solved.exploitability_pct);
    }
    eprintln!("this run: {written} spots written, {gpu_refused} of them refused by the GPU and solved on the CPU; {skipped} skipped with an error");
}

/// LEAFNET_DEVICE=auto: the device of a label spot from the shared decision (class `label/2/flop/...`, THETA_DEVICE
/// honoured). Only process worker 0 may take the GPU (mac_data.sh starts the workers as processes: one GPU worker
/// beside the CPU ones, never every process on one GPU). A class that cannot be read, or a decision error: the CPU.
fn label_device(r: &FlopRequest, worker: usize, tournament: bool) -> FlopDevice {
    // Nothing tuned to the GPU for labels (and THETA_DEVICE not asking for it): the CPU, without sizing the tree.
    let asked = theta_runtime::device::requested(None);
    if worker != 0 || (asked == "auto" && !theta_runtime::tuning::device_table_uses_gpu("label/")) || asked == "cpu" {
        return FlopDevice::Cpu;
    }
    let b = &r.bets;
    let bets = theta_postflop::realize::FlopBets { flop: b.flop.clone(), turn: b.turn.clone(), river: b.river.clone(), raise: b.raise.clone(), donk: b.donk.clone(), allin: b.allin, cap: b.cap };
    let class = theta_postflop::flop_device::class("label", &r.board, r.pot, r.eff_stack, &bets, [&r.ranges[0], &r.ranges[1]], tournament, r.target_pct);
    match class.and_then(|c| theta_postflop::flop_device::decide(&asked, &c)) {
        Ok(d) => theta_postflop::flop_device::device_for(&d, Some(theta_runtime::workers::Worker::Gpu)),
        Err(_) => FlopDevice::Cpu,
    }
}
