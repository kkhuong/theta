//! `theta tune` and the tuning file (docs/USAGE.md §15, "Auto-tuning"), through the program:
//! the quick profile stays within its budget and writes a valid file; where a value comes from
//! (argument > environment > file > default); a corrupt, old-version or foreign-machine file is
//! ignored and measured again before the next solve; `--no-tune` and `THETA_TUNE=off` skip it;
//! a held lock makes the other process wait and then use the defaults.
//!
//! The tests run the program with a tuning file of their own (THETA_TUNING_FILE) and without the
//! THETA_TUNE=off that `cargo test` sets.

use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;
use theta_runtime::tempdir::TempDir;

fn dir(name: &str) -> TempDir {
    TempDir::new(&format!("tune-{name}"))
}

fn theta(file: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_theta"));
    c.args(args).env_remove("THETA_TUNE").env("THETA_TUNING_FILE", file).env("THETA_CACHE", "off");
    for k in ["THETA_THREADS", "THETA_THREADS_MC", "THETA_DEVICE"] {
        c.env_remove(k);
    }
    for (k, v) in env {
        c.env(k, v);
    }
    c.output().unwrap()
}

fn json_of(out: &Output) -> Value {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&out.stdout)))
}

/// A Monte Carlo estimate: reports the threads it would use, solves nothing (never tunes).
const MC_ESTIMATE: &str = r#"{"stacks": [10, 10, 10], "big_blind": 1, "small_blind": 0.5, "ante": 0, "equity": {"model": "chip_ev"},
    "engine": "monte_carlo", "iterations": 100000, "estimate_only": true}"#;

/// A tiny solve: tunes first when the file is not valid.
const SMALL_SOLVE: &str = r#"{"stacks": [1500, 1200, 490], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 10,
    "equity": {"model": "icm", "payouts": [50, 30, 20]}}"#;

fn estimate_threads(file: &Path, args: &str, env: &[(&str, &str)]) -> u64 {
    json_of(&theta(file, &["call", "--json", "nash", args], env))["estimate"]["threads"].as_u64().unwrap()
}

/// A valid file for this machine with threads.mc = 3, from the fingerprint `--show` reports.
fn write_valid(file: &Path) -> Value {
    let shown = json_of(&theta(file, &["tune", "--show", "--json"], &[]));
    let doc = json!({"format": theta_runtime::tuning::FORMAT, "fingerprint": shown["fingerprint"], "tuned_at": 0, "profile": "test", "seconds": 0,
                     "knobs": {"threads.mc": {"value": 3}}, "speeds": {}});
    std::fs::write(file, serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    doc
}

#[test]
fn precedence_argument_environment_file_default() {
    let d = dir("precedence");
    let file = d.join("tuning.json");
    let cores = std::thread::available_parallelism().unwrap().get() as u64;
    // No file: the default (every core); the estimate never measures.
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[]), cores);
    assert!(!file.exists(), "estimate_only must not tune");
    write_valid(&file);
    let shown = json_of(&theta(&file, &["tune", "--show", "--json"], &[]));
    assert_eq!(shown["state"], "valid", "{shown}");
    assert_eq!(shown["knobs"]["threads.mc"]["source"], "tuning file");
    // The file.
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[]), 3);
    // The environment over the file (the part's own variable over THETA_THREADS).
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[("THETA_THREADS", "2")]), 2);
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[("THETA_THREADS", "2"), ("THETA_THREADS_MC", "4")]), 4);
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[("THETA_THREADS_MC", "auto")]), 3);
    // An explicit argument over both.
    let explicit = MC_ESTIMATE.replace("\"estimate_only\": true", "\"estimate_only\": true, \"threads\": 5");
    assert_eq!(estimate_threads(&file, &explicit, &[("THETA_THREADS_MC", "4")]), 5);
    // THETA_TUNE=off: the file is ignored.
    assert_eq!(estimate_threads(&file, MC_ESTIMATE, &[("THETA_TUNE", "off")]), cores);
    // --reset deletes it.
    let reset = json_of(&theta(&file, &["tune", "--reset", "--json"], &[]));
    assert_eq!(reset["removed"], true);
    assert!(!file.exists());
}

/// A file measured with the other river walk of the CPU (or before the file said which) is not used: its CPU / GPU crossovers
/// are that walk's. The variable that switches the walk for one run leaves the file valid.
#[test]
fn a_file_measured_with_another_cpu_walk_is_not_used() {
    let d = dir("cpu-walk");
    let file = d.join("tuning.json");
    let good = write_valid(&file);
    let state = |env: &[(&str, &str)]| json_of(&theta(&file, &["tune", "--show", "--json"], env))["state"].as_str().unwrap().to_string();
    for walk in ["0", "1"] {
        assert_eq!(state(&[("THETA_RIVER_PHASES", walk)]), "valid", "THETA_RIVER_PHASES={walk}");
    }
    for other in [json!("another walk"), Value::Null] {
        let mut doc = good.clone();
        doc["fingerprint"]["cpu_walk"] = other;
        std::fs::write(&file, doc.to_string()).unwrap();
        let state = state(&[]);
        assert!(state.starts_with("invalid") && state.contains("cpu_walk"), "{state}");
    }
}

/// A file whose CPU / GPU choices were measured with older GPU kernels is not used (GPU builds only: a CPU build has no such
/// choice, and its files stay valid).
#[test]
fn a_file_measured_with_older_gpu_kernels_is_not_used() {
    let d = dir("gpu-kernels");
    let file = d.join("tuning.json");
    let good = write_valid(&file);
    let state = || json_of(&theta(&file, &["tune", "--show", "--json"], &[]))["state"].as_str().unwrap().to_string();
    assert_eq!(state(), "valid");
    let gpu_build = good["fingerprint"]["features"].as_array().is_some_and(|f| !f.is_empty());
    assert_eq!(good["fingerprint"]["gpu_kernels"].is_string(), gpu_build, "{good}");
    if gpu_build {
        for older in [json!("2026-12-20"), Value::Null] {
            let mut doc = good.clone();
            doc["fingerprint"]["gpu_kernels"] = older;
            std::fs::write(&file, doc.to_string()).unwrap();
            assert!(state().starts_with("invalid") && state().contains("gpu_kernels"), "{}", state());
        }
    }
}

#[test]
fn quick_profile_within_budget_and_invalid_files_are_measured_again() {
    let d = dir("quick");
    let file = d.join("tuning.json");
    // `theta tune --quick`: ~15 s on an M3 Pro; on a busy machine it keeps to 15 s by measuring less (it starts no
    // knob it cannot finish in time); allow for other tests running beside it.
    let t = Instant::now();
    let tuned = json_of(&theta(&file, &["tune", "--quick", "--json"], &[]));
    let secs = t.elapsed().as_secs_f64();
    eprintln!("theta tune --quick: {secs:.1} s (calibration {} s)", tuned["seconds"]);
    assert!(tuned["seconds"].as_f64().unwrap() < 120.0, "quick profile took {} s", tuned["seconds"]);
    let shown = json_of(&theta(&file, &["tune", "--show", "--json"], &[]));
    assert_eq!(shown["state"], "valid", "{shown}");
    // The first knob is always measured; on a busy machine (other tests beside this one) a later knob whose runs
    // would pass the profile's time keeps its default, with a note saying so (resource limits, refactor phase 6).
    assert!(tuned["knobs"]["threads.mc"]["candidates"].is_object(), "threads.mc measured: {}", tuned["knobs"]["threads.mc"]);
    for k in ["threads.nash", "threads.fgs", "threads.postflop"] {
        let knob = &tuned["knobs"][k];
        let skipped = knob["note"].as_str().is_some_and(|n| n.starts_with("not measured"));
        assert!(knob["candidates"].is_object() || skipped, "{k} measured or skipped with a reason: {knob}");
    }
    assert!(tuned["machine"]["busy"].is_boolean() && tuned["machine"]["time_limit_s"].as_f64().unwrap() <= 22.5, "{}", tuned["machine"]);
    let shown = json_of(&theta(file.as_path(), &["tune", "--show", "--json"], &[]));
    assert!(shown["limits"]["threads"].as_u64().unwrap() >= 1 && shown["limits"]["tune_threads"].as_u64().unwrap() >= 1, "{}", shown["limits"]);

    // A valid file: a solve does not measure.
    let out = theta(&file, &["call", "--json", "nash", SMALL_SOLVE], &[]);
    assert!(out.status.success());
    assert!(!String::from_utf8_lossy(&out.stderr).contains("measuring"), "{}", String::from_utf8_lossy(&out.stderr));

    // Another machine, an old theta, a corrupt file: ignored, measured again before the solve.
    let good: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let mut foreign = good.clone();
    foreign["fingerprint"]["cpu"] = json!("Some Other CPU");
    let mut old = good.clone();
    old["fingerprint"]["theta_version"] = json!("0.0.1 release 0");
    for (what, text) in [
        ("foreign machine", serde_json::to_string(&foreign).unwrap()),
        ("old version", serde_json::to_string(&old).unwrap()),
        ("corrupt", "{not json".to_string()),
    ] {
        std::fs::write(&file, &text).unwrap();
        let shown = json_of(&theta(&file, &["tune", "--show", "--json"], &[]));
        assert!(shown["state"].as_str().unwrap().starts_with("invalid"), "{what}: {}", shown["state"]);
        // --no-tune: the solve runs on the defaults and leaves the file alone.
        let out = theta(&file, &["--no-tune", "call", "--json", "nash", SMALL_SOLVE], &[]);
        assert!(out.status.success());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("measuring"), "{what}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "{what}: --no-tune wrote the file");
        // A solve answers at once and starts the measurement in the background (stderr says so; the owner 2026-12-19:
        // never block a solve); the background `theta tune --quick` then writes a valid file.
        let t = Instant::now();
        let out = theta(&file, &["call", "--json", "nash", SMALL_SOLVE], &[("THETA_TUNE_BACKGROUND_WAIT", "0")]);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{what}: {err}");
        assert!(err.contains("in the background"), "{what}: {err}");
        assert!(t.elapsed().as_secs() < 60, "{what}: the solve waited for the measurement");
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert!(v["ev"].is_array() || v["ev"].is_object(), "{what}: the solve answered");
        let start = Instant::now();
        loop {
            let shown = json_of(&theta(&file, &["tune", "--show", "--json"], &[]));
            if shown["state"] == "valid" {
                break;
            }
            assert!(start.elapsed().as_secs() < 300, "{what}: no valid file from the background measurement: {}", shown["state"]);
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
}

#[test]
fn a_held_lock_never_blocks_a_solve() {
    let d = dir("lock");
    let file = d.join("tuning.json");
    std::fs::write(d.join("tuning.json.lock"), "1\n").unwrap();
    // Another process "is measuring": `theta tune` refuses; a solve does not wait (it runs on the defaults at once).
    let out = theta(&file, &["tune", "--quick"], &[]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("another theta is measuring"));
    let t = Instant::now();
    let out = theta(&file, &["call", "--json", "nash", SMALL_SOLVE], &[]);
    assert!(out.status.success());
    assert!(t.elapsed().as_secs() < 60, "a solve never waits for the measurement");
    assert!(String::from_utf8_lossy(&out.stderr).contains("built-in defaults"));
    assert!(!file.exists());
}
