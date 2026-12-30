//! Old generator, its lines are refused by the trainers; use `theta datagen` (datagen/README.md, "To remove").
//!
//! Training data for the three-player leaf net (`theta_preflop::realize::leafnet3`): random three-way flop spots
//! solved exactly with theta-postflop's 3-player mode (`realize3::solve_flop_evs3`), one flop each, written as
//! JSON lines. Resumable: it counts the lines already in the file and goes on from there (the spot of line n
//! depends only on n). Design and measurements: results/leafnet3_2026-12-20/README.md.
//!
//!   LEAF3_WORKER=0 LEAF3_WORKERS=3 cargo run --release -p theta-api --example leafnet3_data -- OUT.jsonl COUNT
//!
//! Env: LEAF3_TARGET (% of the pot, default 3), LEAF3_MAXIT (30), LEAF3_EVERY (10: iterations between checks),
//! LEAF3_SPR_MAX (15), LEAF3_FLOP / LEAF3_TURN / LEAF3_RIVER (bet sizes, % of the pot, comma-separated; default
//! 33 / none / none: every street also offers all-in, so turn and river are check or all-in, raises are all-in only), LEAF3_CAP (2: bets and raises per
//! street), LEAF3_FLOOR (0.05: the chance that a class outside a range is in it at weight 0.002, so every class
//! gets values over the data), LEAF3_MAX_MB (2500: a spot whose 16-bit state is larger is written as skipped),
//! LEAF3_THREADS (1: solver threads), LEAF3_WORKER / LEAF3_WORKERS (independent processes, each its own OUT file;
//! COUNT is per worker), LEAF3_OFFSET (first spot number), LEAF3_STOP_AT (unix seconds), LEAF3_ESTIMATE=1 (only
//! print each spot's size and estimated CPU time, solve nothing, write nothing).
//!
//! Waits (checking again every 10-60 s) while a file PAUSE sits beside OUT, while `~/Code/.bench_lock` or any
//! `~/Code/.bench_want_*` exists (other jobs' timings; LEAF3_BENCH_DIR overrides ~/Code), while `theta tune` runs,
//! while swap grew by 256 MB or more since the last look (the owner's rule: never grow swap), while less than
//! LEAF3_MIN_FREE_PCT (10) % of memory is free and while the output's disk has less than LEAF3_MIN_DISK_GB (25)
//! GB free. A stop at any moment loses at most the spot being solved: lines are written whole, and a half-written
//! last line is dropped on resume.
//!
//! Each line: `n`, `kind` (srp3: open, flat and the big blind; squeeze: a called squeeze; limp: three limpers;
//! random), the flop, `pot` (10 bb of dead money; no blinds or antes postflop), `behind` (each player's chips
//! behind, postflop order: 0 acts first), `spr` (smallest behind / pot), `ranges` (169 class weights per player),
//! and per player and class `delta` (postflop minus check-down value, share of the pot), `weight` (the class's
//! combo weight on the board) and `checkdown` (check-down value, share of the pot); `exploitability_pct` (largest
//! best-response gain, % of the pot), `iterations`, `seconds`, `memory_mb`, `tree`.

use std::io::{BufRead, Write};
use theta_postflop::realize::FlopBets;
use theta_postflop::realize3::{estimate3, solve_flop_evs3};
use theta_preflop::hands::{combos, NUM_CLASSES};
use theta_preflop::realize::{equity_vs, FLOPS44};

#[path = "leafnet_spots/mod.rs"]
#[allow(dead_code)]
mod spots;
use spots::Rng;

fn swap_used_mb() -> f64 {
    let out = std::process::Command::new("sysctl").arg("vm.swapusage").output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    text.split("used = ").nth(1).and_then(|s| s.split('M').next()).and_then(|s| s.trim().parse().ok()).unwrap_or(0.0)
}

fn disk_free_gb(path: &std::path::Path) -> Option<f64> {
    let out = std::process::Command::new("df").arg("-k").arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let kb: f64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kb / 1048576.0)
}

fn memory_free_share() -> Option<f64> {
    let (a, t) = (theta_runtime::sysinfo::available_memory()?, theta_runtime::sysinfo::total_memory()?);
    (t > 0).then(|| a as f64 / t as f64)
}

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

/// Another job is timing (the shared benchmark lock, or someone waiting for it).
fn bench_busy(dir: &std::path::Path) -> Option<String> {
    if dir.join(".bench_lock").exists() {
        return Some(".bench_lock".into());
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).find(|n| n.starts_with(".bench_want_"))
}

/// A random range of 169 class weights: the top `width` of hands by all-in equity, the top `cap` taken out,
/// the last tenth mixed, some classes at a random part (as leafnet_data's ranges).
fn range(rng: &mut Rng, order: &[usize], share: &[f64], width: f64, cap: f64) -> Vec<f64> {
    let mut w = vec![0.0; NUM_CLASSES];
    let mut cum = 0.0;
    for &c in order {
        let mid = cum + share[c] / 2.0;
        cum += share[c];
        if mid < cap || mid > cap + width {
            continue;
        }
        w[c] = if mid > cap + width * 0.9 { 0.5 } else { 1.0 };
        if rng.next() < 0.3 {
            w[c] *= 0.5 + 0.5 * rng.next();
        }
    }
    w
}

struct Drawn {
    kind: &'static str,
    ranges: [Vec<f64>; 3],
    spr: f64,
    behind: [f64; 3],
    flop: &'static str,
}

/// Spot `n` (postflop order: 0 acts first; the pot 10 bb).
fn draw(n: usize, order: &[usize], share: &[f64], spr_max: f64) -> Drawn {
    let mut rng = Rng(0x5851_F42D_4C95_7F2D ^ (n as u64 + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    for _ in 0..4 {
        rng.next();
    }
    let mut u = |a: f64, b: f64| a + rng.next() * (b - a);
    let x = u(0.0, 1.0);
    let capped = |r: &mut dyn FnMut(f64, f64) -> f64, chance: f64, lo: f64, hi: f64| if r(0.0, 1.0) < chance { r(lo, hi) } else { 0.0 };
    // (width, cap) per player, then the SPR range.
    let (kind, wc, (s_lo, s_hi)): (&str, [(f64, f64); 3], (f64, f64)) = if x < 0.45 {
        // Open, flat, big blind: the big blind wide and capped (it 3-bets its best), the flat narrow and capped,
        // the opener uncapped. Order: BB, opener, caller (CO opens, BTN calls) or SB caller, BB, opener.
        let bb = (u(0.15, 0.5), capped(&mut u, 0.8, 0.02, 0.08));
        let opener = (u(0.1, 0.4), 0.0);
        let flat = (u(0.05, 0.2), capped(&mut u, 0.7, 0.02, 0.06));
        let w = if u(0.0, 1.0) < 0.7 { [bb, opener, flat] } else { [flat, bb, opener] };
        ("srp3", w, (1.5, 15.0))
    } else if x < 0.65 {
        // A called squeeze: the squeezer narrow and uncapped, the raiser and the caller narrow and capped (they
        // 4-bet their best); the squeezer anywhere in the order.
        let sq = (u(0.03, 0.1), 0.0);
        let a = (u(0.03, 0.1), capped(&mut u, 0.7, 0.01, 0.03));
        let b = (u(0.02, 0.08), capped(&mut u, 0.7, 0.01, 0.03));
        let at = (u(0.0, 3.0) as usize).min(2);
        let mut w = [a, b, sq];
        w.swap(at, 2);
        ("squeeze", w, (0.6, 5.0))
    } else if x < 0.85 {
        // Three limpers (the big blind checks its option): wide, mostly capped.
        let w = [0, 1, 2].map(|_| (u(0.25, 0.85), capped(&mut u, 0.7, 0.03, 0.12)));
        ("limp", w, (3.0, 25.0))
    } else {
        let w = [0, 1, 2].map(|_| (u(0.06, 0.65), capped(&mut u, 0.4, 0.02, 0.1)));
        ("random", w, (0.6, 15.0))
    };
    let hi = s_hi.min(spr_max).max(s_lo * 1.2);
    let spr = (s_lo.ln() + u(0.0, 1.0) * (hi.ln() - s_lo.ln())).exp();
    let pot = 10.0;
    // Stacks per seat: mostly equal (the effective stack), some deeper.
    let behind = [0, 1, 2].map(|_| spr * pot * if u(0.0, 1.0) < 0.6 { 1.0 } else { 1.0 + u(0.0, 1.0) });
    let spr = behind.iter().cloned().fold(f64::INFINITY, f64::min) / pot;
    let total: f64 = FLOPS44.iter().map(|f| f.1 as f64).sum();
    let mut y = u(0.0, total);
    let mut flop = FLOPS44[0].0;
    for (f, w) in FLOPS44 {
        if y < w as f64 {
            flop = f;
            break;
        }
        y -= w as f64;
    }
    let ranges = wc.map(|(width, cap)| range(&mut rng, order, share, width, cap));
    Drawn { kind, ranges, spr, behind, flop }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out_path = args.first().expect("OUT.jsonl").clone();
    let count: usize = args.get(1).and_then(|x| x.parse().ok()).unwrap_or(1000);
    let envf = |k: &str, d: f64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d);
    let sizes = |k: &str, d: &str| -> Vec<f64> { std::env::var(k).unwrap_or(d.into()).split(',').filter_map(|s| s.trim().parse().ok()).collect() };
    let estimate_only = envf("LEAF3_ESTIMATE", 0.0) > 0.0;
    let target = envf("LEAF3_TARGET", 3.0);
    let max_it = envf("LEAF3_MAXIT", 30.0) as u32;
    let every = envf("LEAF3_EVERY", 10.0) as u32;
    let spr_max = envf("LEAF3_SPR_MAX", 15.0);
    let floor_chance = envf("LEAF3_FLOOR", 0.05);
    let max_mb = envf("LEAF3_MAX_MB", 2500.0);
    let threads = envf("LEAF3_THREADS", 1.0).max(1.0) as usize;
    let worker = envf("LEAF3_WORKER", 0.0) as usize;
    let workers = envf("LEAF3_WORKERS", 1.0).max(1.0) as usize;
    let offset = envf("LEAF3_OFFSET", 0.0) as usize;
    let stop_at = envf("LEAF3_STOP_AT", f64::INFINITY);
    let min_free_pct = envf("LEAF3_MIN_FREE_PCT", 10.0);
    let min_disk_gb = envf("LEAF3_MIN_DISK_GB", 25.0);
    let bench_dir = std::env::var_os("LEAF3_BENCH_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Code"));
    let bets = FlopBets {
        flop: sizes("LEAF3_FLOP", "33"),
        turn: sizes("LEAF3_TURN", ""),
        river: sizes("LEAF3_RIVER", ""),
        raise: vec![],
        donk: vec![],
        allin: true,
        cap: envf("LEAF3_CAP", 2.0) as u32,
        min_bet: None,
    };
    let tree = format!("flop {:?} / turn {:?} / river {:?}, all-in always, raises all-in only, cap {}", bets.flop, bets.turn, bets.river, bets.cap);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("pool");
    if !estimate_only {
        drop_partial_line(&out_path);
    }
    let done = if estimate_only { 0 } else { std::fs::File::open(&out_path).map(|f| std::io::BufReader::new(f).lines().count()).unwrap_or(0) };
    let mut file = (!estimate_only).then(|| std::fs::OpenOptions::new().create(true).append(true).open(&out_path).expect("open output"));
    let compat = theta_preflop::compat::mode();
    let strength = equity_vs(&vec![1.0; NUM_CLASSES], compat);
    let mut order: Vec<usize> = (0..NUM_CLASSES).collect();
    order.sort_by(|&a, &b| strength[b].total_cmp(&strength[a]));
    let t = combos();
    let share: Vec<f64> = (0..NUM_CLASSES).map(|c| t.class_combos[c].len() as f64 / 1326.0).collect();
    // The hand class of each combo, by theta-cards' combo index (the postflop engines' order).
    let mut class_of = vec![0usize; 1326];
    for c in 0..1326 {
        class_of[theta_preflop::cards::combo_index(t.high[c], t.low[c])] = t.class[c] as usize;
    }
    let pause = std::path::Path::new(&out_path).parent().map(|d| d.join("PAUSE")).unwrap_or_else(|| "PAUSE".into());
    // Every wait of a data run, checked before each spot and before every iteration of its solve (so a timing run
    // that takes the bench lock waits at most one iteration, not a whole spot).
    let last_swap = std::sync::atomic::AtomicU64::new(swap_used_mb().to_bits());
    let out_dir = std::path::Path::new(&out_path).parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")).to_path_buf();
    let wait = || {
        // The reason of the last wait printed (each reason once, not every 10 s).
        let mut said = String::new();
        loop {
            let (why, secs) = if pause.exists() {
                (format!("{} exists: paused", pause.display()), 10)
            } else if let Some(f) = bench_busy(&bench_dir) {
                (format!("{f} exists (another job's timing): waiting"), 10)
            } else if tune_running() {
                ("theta tune is running: waiting".to_string(), 60)
            } else if let Some(s) = Some(swap_used_mb()).filter(|&s| s > f64::from_bits(last_swap.load(std::sync::atomic::Ordering::Relaxed)) + 256.0) {
                last_swap.store(s.to_bits(), std::sync::atomic::Ordering::Relaxed);
                (format!("swap grew to {s:.0} MB: waiting"), 60)
            } else if let Some(f) = memory_free_share().filter(|&f| f * 100.0 < min_free_pct) {
                (format!("memory {:.0} % free (< {min_free_pct} %): waiting", f * 100.0), 60)
            } else if let Some(g) = disk_free_gb(&out_dir).filter(|&g| g < min_disk_gb) {
                (format!("disk {g:.1} GB free (< {min_disk_gb} GB): waiting"), 300)
            } else {
                if !said.is_empty() {
                    eprintln!("going on");
                }
                return;
            };
            if why != said {
                eprintln!("{why}");
                said = why;
            }
            std::thread::sleep(std::time::Duration::from_secs(secs));
        }
    };
    eprintln!("{done} spots in {out_path}; making {} more; tree: {tree}; target {target}% or {max_it} iterations", count.saturating_sub(done));
    let start = offset + worker + done * workers;
    for n in (start..offset + count * workers).step_by(workers) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        if now >= stop_at {
            eprintln!("stop time reached: stopping");
            break;
        }
        if !estimate_only {
            wait();
        }
        let d = draw(n, &order, &share, spr_max);
        // Every class outside a range is in it at the floor weight with chance LEAF3_FLOOR (decided per spot from
        // its number), so that over the data every class has values without solving every combo every time.
        let mut frng = Rng(0x2545_F491_4F6C_DD1D ^ (n as u64 + 7).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let classes: [Vec<f64>; 3] = d.ranges.clone().map(|r| r.into_iter().map(|w| if w > 0.0 { w } else if frng.next() < floor_chance { 0.002 } else { 0.0 }).collect());
        let combo_w: [Vec<f32>; 3] = classes.clone().map(|r| class_of.iter().map(|&c| r[c] as f32).collect());
        let pot = 10.0;
        let ranges = [&combo_w[0][..], &combo_w[1][..], &combo_w[2][..]];
        let (bytes, cpu) = match estimate3(d.flop, pot, d.behind, &bets, ranges) {
            Ok(e) => e,
            Err(e) => {
                eprintln!("{n}: estimate: {e}");
                (usize::MAX, f64::NAN)
            }
        };
        let mb = bytes as f64 / 1048576.0;
        let hands: Vec<usize> = combo_w.iter().map(|r| r.iter().filter(|&&w| w > 0.0).count()).collect();
        if estimate_only {
            println!("{n}\t{}\t{}\tspr {:.2}\thands {:?}\t{mb:.0} MB\t{cpu:.2} CPU s/it", d.kind, d.flop, d.spr, hands);
            continue;
        }
        let file = file.as_mut().unwrap();
        if mb > max_mb {
            let line = serde_json::json!({"n": n, "kind": d.kind, "flop": d.flop, "spr": d.spr, "skipped": format!("{mb:.0} MB over LEAF3_MAX_MB {max_mb}")});
            writeln!(file, "{line}").expect("write");
            eprintln!("{n}: skipped ({mb:.0} MB)");
            continue;
        }
        let t0 = std::time::Instant::now();
        let solved = pool.install(|| solve_flop_evs3(d.flop, pot, d.behind, &bets, ranges, target, max_it, every, (max_mb * 1.3 * 1048576.0) as usize, &wait));
        let s = match solved {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{n}: {e}");
                let line = serde_json::json!({"n": n, "kind": d.kind, "flop": d.flop, "spr": d.spr, "skipped": e});
                writeln!(file, "{line}").expect("write");
                continue;
            }
        };
        let seconds = t0.elapsed().as_secs_f64();
        let mut delta = vec![vec![0.0; NUM_CLASSES]; 3];
        let mut weight = vec![vec![0.0; NUM_CLASSES]; 3];
        let mut down = vec![vec![0.0; NUM_CLASSES]; 3];
        for p in 0..3 {
            let mut num = vec![0.0; NUM_CLASSES];
            for &(combo, x, y) in &s.hands[p] {
                let (c, w) = (class_of[combo], combo_w[p][combo] as f64);
                weight[p][c] += w;
                num[c] += w * (x - y);
                down[p][c] += w * y;
            }
            for c in 0..NUM_CLASSES {
                if weight[p][c] > 0.0 {
                    delta[p][c] = num[c] / weight[p][c] / pot;
                    down[p][c] /= weight[p][c] * pot;
                }
            }
        }
        let r6 = |v: &Vec<Vec<f64>>| -> Vec<Vec<f64>> { v.iter().map(|r| r.iter().map(|x| (x * 1e6).round() / 1e6).collect()).collect() };
        let line = serde_json::json!({
            "n": n, "kind": d.kind, "flop": d.flop, "pot": pot, "behind": d.behind, "spr": d.spr,
            "ranges": classes, "delta": r6(&delta), "weight": r6(&weight), "checkdown": r6(&down),
            "exploitability_pct": s.exploitability / pot * 100.0, "iterations": s.iterations, "checks": s.checks, "seconds": seconds,
            "memory_mb": s.memory_bytes as f64 / 1048576.0, "est_cpu_per_it": cpu, "tree": tree,
        });
        writeln!(file, "{line}").expect("write");
        file.flush().ok();
        eprintln!("{n}: {} {} spr {:.2} hands {hands:?} {seconds:.1}s {} it {:.2}% pot {:.0} MB", d.kind, d.flop, d.spr, s.iterations, s.exploitability / pot * 100.0, mb);
    }
}
