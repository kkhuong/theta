//! Soak test (docs/REFACTOR_2026-12.md, phase 0 records it, phase 4 must fix it): one process
//! drives the API the way a long-running server or GUI does, and its resident memory is sampled
//! after every round.
//!
//! Each round: a small postflop solve (a river, or every other round a turn of about 8 MB) opened and
//! never closed (today's behaviour of the GUI and
//! of agents); every 5th round a Play hand (a new stored session, played to its end by theta's own
//! policy) and a line_stats sampling under a new session name; every 10th round a player model
//! built from a small VAULT database and saved, and a flop report of a new spot (the report cache).
//! At the end `postflop_close all` shows how much the open solves held.
//!
//! On demand only (ignored in the normal suite): `scripts/soak.sh [OUT_DIR]`, or
//!     SOAK_ROUNDS=300 SOAK_OUT=dir cargo test --release -p theta-api --test soak -- --ignored --nocapture
//! It writes OUT/soak_rss.csv (round, seconds, rss MB, what ran) and OUT/soak_summary.txt and prints
//! a verdict. Since phase 4 every reading at the reference, the end and after closing is also taken as "held":
//! the physical footprint after the allocator gave its free pages back (macOS; `held_mb`), what theta still
//! holds; the verdict and SOAK_MAX_GROWTH_MB use it (raw RSS swings by tens of MB with the allocator's caches).
//! SOAK_MAX_GROWTH_MB set: the test fails when memory at the end (after closing the
//! solves) is more than that above the reference (the memory after round min(rounds / 6, 50), when every
//! kind of work has run and one-time loads are in; phase 4's gate: memory returns to it).
//! Settings: THETA_THREADS=4, THETA_CACHE=off, THETA_TUNE=off; postflop spots have no ante; Play
//! 30bb with a live ante (1bb BB ante before the blind, from the stack). Since refactor phase 4 the open
//! solves live under the resource manager's budget: `THETA_OPEN_SOLVES_MB` is set to SOAK_OPEN_SOLVES_MB
//! (default 32) so that the run spills idle solves to disk and reads them back; the summary lists every
//! registry of the resource manager (entries, resident bytes, dropped / expired / spilled).

use std::io::Write;
use std::time::Instant;

use serde_json::{json, Value};

/// The process's physical footprint in MB (macOS `proc_pid_rusage` `ri_phys_footprint`: what Activity Monitor
/// shows as Memory and the benchmarks' "footprint"), after asking the allocator to give its free pages back
/// (`malloc_zone_pressure_relief` on every zone). RSS keeps pages the allocator freed but did not return; the
/// footprint does not count those, so it is what theta still holds. Elsewhere: RSS.
fn held_mb() -> f64 {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
            fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut std::ffi::c_void) -> i32;
        }
        // rusage_info_v2: a 16-byte uuid, then u64 fields; ri_phys_footprint is the 8th (byte offset 72).
        let mut info = [0u64; 64];
        // SAFETY: a null zone means every zone, goal 0 as much as possible; the buffer is larger than
        // rusage_info_v2 (flavor 2) and the call writes only into it.
        let ok = unsafe {
            malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
            proc_pid_rusage(std::process::id() as i32, 2, info.as_mut_ptr().cast())
        };
        if ok == 0 {
            return info[9] as f64 / (1024.0 * 1024.0);
        }
    }
    rss_mb()
}

fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1024.0
}

fn call(op: &str, args: Value) -> Value {
    theta_api::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn vault_db(path: &std::path::Path) {
    let p = |seat: u32, name: &str, pos: &str, hero: bool| {
        json!({"seat": seat, "name": name, "stackStart": 3000, "position": pos, "isHero": hero, "holeCards": if hero { json!(["Ad", "5d"]) } else { Value::Null }})
    };
    let a = |seat: u32, t: &str, to: u32| json!({"seat": seat, "type": t, "toAmount": to, "potBefore": 0, "isAllIn": false});
    let mut sql = String::from("CREATE TABLE hands (id INTEGER PRIMARY KEY, big_blind REAL, data TEXT, format TEXT, tour_type TEXT, players_dealt INTEGER, played_at TEXT);\n");
    for k in 0..40 {
        let pre = if k % 2 == 0 {
            vec![a(1, "raise", 250), a(3, "fold", 0), a(2, "call", 250)]
        } else {
            vec![a(1, "fold", 0), a(3, "raise", 300), a(2, "fold", 0)]
        };
        let hand = json!({"hand": {"site": "acr", "level": {"bb": 100}, "players": [p(1, "co", "CO", false), p(2, "me", "BB", true), p(3, "sb", "SB", false)],
                                   "streets": [{"street": "preflop", "actions": pre}]}});
        sql.push_str(&format!(
            "INSERT INTO hands (big_blind, data, format, tour_type, players_dealt, played_at) VALUES (100, '{}', 'mtt', 'NORMAL', 3, '2026-12-01');\n",
            hand.to_string().replace('\'', "''")
        ));
    }
    let mut child = std::process::Command::new("sqlite3").arg(path).stdin(std::process::Stdio::piped()).spawn().expect("sqlite3");
    child.stdin.take().unwrap().write_all(sql.as_bytes()).unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
#[ignore = "on demand: scripts/soak.sh"]
fn soak_memory_growth() {
    let rounds: usize = std::env::var("SOAK_ROUNDS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    let out_dir = std::path::PathBuf::from(std::env::var("SOAK_OUT").unwrap_or_else(|_| std::env::temp_dir().join("theta_soak").display().to_string()));
    std::fs::create_dir_all(&out_dir).unwrap();
    let base = std::env::temp_dir().join(format!("theta_soak_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    std::env::set_var("THETA_THREADS", "4");
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_REPORT_QUEUE", "off");
    let budget = std::env::var("SOAK_OPEN_SOLVES_MB").unwrap_or_else(|_| "32".into());
    std::env::set_var("THETA_OPEN_SOLVES_MB", &budget);
    std::env::set_var("THETA_CACHE_DIR", base.join("cache"));
    std::env::set_var("THETA_PLAY_DIR", base.join("play"));
    std::env::set_var("THETA_MODELS_DIR", base.join("models"));
    let db = base.join("vault.db");
    vault_db(&db);
    let hrcz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/subtree_hu_river.hrcz").canonicalize().unwrap();

    let start = Instant::now();
    let mut csv = String::from("round,seconds,rss_mb,ran\n");
    let mut warm = 0.0;
    let mut warm_held = 0.0;
    let mut first = 0.0;
    let reference_round = (rounds / 6).clamp(1, 50);
    let mut peak: f64 = 0.0;
    let boards = ["Ks9d5c2h2d", "Ah8c4d3s2h", "QhJd7c6s3d", "Tc9c4h4d2s", "8s7s6d3c2h"];
    for r in 0..rounds {
        let mut ran = vec!["solve"];
        // A small solve, never closed: a river (about 0.3 MB) and, every other round, a turn (about 8 MB).
        if r % 2 == 0 {
            call("postflop_solve", json!({"board": boards[r % boards.len()], "pot": 20 + (r % 7) as u32, "stack": 40,
                                           "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
                                           "bets": {"river": {"bet": "50,100", "raise": "100"}}, "accuracy": 0.5, "max_iterations": 200,
                                           "handle": format!("soak-{r}")}));
        } else {
            call("postflop_solve", json!({"board": "Ks7s2h5h", "pot": 100 + r as u32, "stack": 200,
                                           "oop_range": "AA,KK,QQ,AK,AQ,KQ,K7s,76s,55", "ip_range": "QQ-22,AQ,AJ,KJ,QJ,JT,98s",
                                           "bets": {"turn": {"bet": [50]}, "river": {"bet": [75]}}, "max_iterations": 40, "accuracy": 0,
                                           "handle": format!("soak-{r}")}));
        }
        if r % 5 == 0 {
            ran.push("play");
            let s = call("play_new", json!({"stack_bb": 30, "seed": r, "iterations": 20, "ante": "live"}));
            let id = s["session"].as_str().unwrap().to_string();
            for _ in 0..40 {
                let st = call("play_act", json!({"session": id, "auto": "theta"}));
                if st["hand"]["finished"] == true {
                    break;
                }
            }
            ran.push("line_stats");
            call("line_stats", json!({"path": hrcz, "hands": 100, "threads": 1, "rng_state": [r, 2, 3, 4], "session": format!("soak-ls-{r}")}));
        }
        if r % 10 == 0 {
            ran.push("model");
            call("model_from_vault", json!({"db": db, "min_n": 1, "save": format!("soak {r}"), "overwrite": true}));
            ran.push("report");
            call("postflop_report", json!({"spot": {"pot": 10 + r as u32, "stack": 10, "oop_range": "AA,KK,AK", "ip_range": "QQ,JJ,AQs",
                                                     "accuracy": 10, "max_iterations": 10,
                                                     "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}}},
                                            "flops": ["Kh7d2c"]}));
        }
        let m = rss_mb();
        if r == 0 {
            first = m;
        }
        // The reference: after every kind of work has run several times (one-time loads such as
        // the preflop tables and Play's blueprint are in by then).
        if r + 1 == reference_round {
            warm = m;
            warm_held = held_mb();
        }
        peak = peak.max(m);
        csv.push_str(&format!("{},{:.1},{:.1},{}\n", r + 1, start.elapsed().as_secs_f64(), m, ran.join("+")));
        if (r + 1) % 25 == 0 {
            eprintln!("soak: round {} / {rounds}, {:.0} s, rss {m:.0} MB", r + 1, start.elapsed().as_secs_f64());
        }
    }
    let end = rss_mb();
    let end_held = held_mb();
    let registries: String = theta_runtime::registry::report().iter().map(|r| format!("  {}\n", r.json())).collect();
    // Every spot comes back once (the last rounds' are in memory, the others on disk).
    let reread = (0..rounds).step_by((rounds / 10).max(1)).map(|r| call("postflop_node", json!({"handle": format!("soak-{r}"), "line": ""}))).count();
    let open = call("postflop_close", json!({"handle": ""}));
    call("postflop_close", json!({"handle": "all"}));
    std::thread::sleep(std::time::Duration::from_millis(500));
    let closed = rss_mb();
    let closed_held = held_mb();
    csv.push_str(&format!("closed,{:.1},{closed:.1},postflop_close all\n", start.elapsed().as_secs_f64()));
    std::fs::write(out_dir.join("soak_rss.csv"), &csv).unwrap();
    let grow = end - warm;
    let after = closed - warm;
    // What theta holds (the allocator's free pages given back first, macOS): the gate.
    let after_held = closed_held - warm_held;
    let steady = (rounds - reference_round).max(1) as f64;
    let open_n = open["open"].as_array().map_or_else(|| open.to_string().matches("soak-").count(), |a| a.len());
    let verdict = if after_held <= 0.1 * warm_held.max(50.0) {
        "RETURNS: memory goes back to the reference once the solves are closed"
    } else {
        "GROWS: memory stays above the reference (unbounded registries; phase 4 must bring it back)"
    };
    let summary = format!(
        "soak: {rounds} rounds in {:.0} s (THETA_THREADS=4)\n\
         rss after round 1: {first:.1} MB\n\
         rss after round {reference_round} (reference: every kind of work has run, one-time loads in): {warm:.1} MB\n\
         rss after round {rounds}: {end:.1} MB (+{grow:.1} MB over the reference, {:.2} MB per round; +{:.1} MB over round 1)\n\
         peak rss: {peak:.1} MB\n\
         open postflop solves at the end: {open_n} (budget THETA_OPEN_SOLVES_MB={budget}; {reread} read back from disk or memory)\n\
         rss after postflop_close all: {closed:.1} MB ({after:+.1} MB against the reference)\n\
         held (physical footprint after the allocator gave its free pages back): reference {warm_held:.1} MB, round {rounds} {end_held:.1} MB, after closing {closed_held:.1} MB ({after_held:+.1} MB against the reference)\n\
         verdict: {verdict}\n\
         resource manager at the end, before closing:\n{registries}",
        start.elapsed().as_secs_f64(),
        grow / steady,
        end - first,
    );
    std::fs::write(out_dir.join("soak_summary.txt"), &summary).unwrap();
    eprintln!("{summary}");
    let _ = std::fs::remove_dir_all(&base);
    if let Some(max) = std::env::var("SOAK_MAX_GROWTH_MB").ok().and_then(|s| s.parse::<f64>().ok()) {
        assert!(after_held <= max, "memory {after_held:.1} MB above the reference after closing (held, limit {max} MB)");
    }
}
