//! The calibration in the background (the owner 2026-12-19: never block a solve, never make the user decide): the first
//! solve on a machine, after its fingerprint changed, or for a class the tuning file lacks starts it; it waits for a
//! quiet machine. (Moved out of tune.rs.)

use super::{calibrate, Profile, AUTO};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use theta_preflop::tuning;

/// For a class the valid tuning file lacks (theta_runtime::tuning::request_background, from a postflop solve's auto):
/// measures the next longer profile in the background (quick, then default, then thorough), once per process.
/// Returns whether a measurement was started; false when the file already holds the thorough profile.
pub fn start_background_fill(why: &str) -> bool {
    static FILLING: AtomicBool = AtomicBool::new(false);
    if tuning::disabled() || !AUTO.load(Ordering::Relaxed) {
        return false;
    }
    if FILLING.load(Ordering::Relaxed) {
        return true;
    }
    let next = match tuning::state() {
        tuning::State::Valid(doc) => match doc["profile"].as_str() {
            Some("quick") => Profile::Default,
            Some("default") => Profile::Thorough,
            _ => return false,
        },
        _ => return false,
    };
    FILLING.store(true, Ordering::Relaxed);
    start_background(why, next);
    true
}

/// Set in the background calibration's process (`theta tune --quick` started by [`start_background`]).
pub const BACKGROUND_ENV: &str = "THETA_TUNE_BACKGROUND";
/// How long the background calibration waits for a quiet machine, in seconds (default 600); then it gives up and the
/// next solve starts it again.
pub const BACKGROUND_WAIT_ENV: &str = "THETA_TUNE_BACKGROUND_WAIT";

/// Starts the quick calibration in the background (the owner 2026-12-19: never block a solve, never make the user decide):
/// a detached `theta tune --quick` at low priority when the `theta` program is beside this one, else a thread of this
/// process (servers). It waits for a quiet machine ([`background_calibrate`]). Until it has saved its file, solves
/// use the built-in thread counts and auto keeps postflop solves on the CPU (never a guess). Once per process; not
/// while another process measures (its lock).
pub(super) fn start_background(why: &str, profile: Profile) {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if (profile == Profile::Quick && STARTED.swap(true, Ordering::Relaxed)) || std::env::var_os(BACKGROUND_ENV).is_some() {
        return;
    }
    let lock = tuning::path().map(|p| p.with_extension("json.lock"));
    let held = lock.as_ref().and_then(|l| std::fs::metadata(l).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age < tuning::LOCK_STALE);
    if held {
        eprintln!("theta: another theta is measuring the speed settings; this run uses the built-in defaults (postflop on the CPU)");
        return;
    }
    let path = tuning::path().map_or("?".into(), |p| p.display().to_string());
    eprintln!("theta: {why}: measuring speed settings in the background ({} profile, saved to {path}); until then the built-in defaults (postflop on the CPU while the GPU is being measured)", profile.name());
    let exe = std::env::current_exe().ok();
    let theta = exe.as_ref().and_then(|e| {
        let name = format!("{}{}", theta_runtime::programs::CLI, std::env::consts::EXE_SUFFIX);
        let sibling = e.with_file_name(&name);
        sibling.is_file().then_some(sibling)
    });
    if let Some(bin) = theta {
        let mut cmd = if cfg!(unix) && std::path::Path::new("/usr/bin/nice").exists() {
            let mut c = std::process::Command::new("/usr/bin/nice");
            c.args(["-n", "10"]).arg(&bin);
            c
        } else {
            std::process::Command::new(&bin)
        };
        cmd.args(["--no-tune", "tune"]).env(BACKGROUND_ENV, profile.name())
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        if cmd.spawn().is_ok() {
            return;
        }
    }
    std::thread::Builder::new().name("theta-tune-background".into()).spawn(move || {
        let _ = background_calibrate(profile);
    }).ok();
}

/// The background calibration: waits (up to `THETA_TUNE_BACKGROUND_WAIT` seconds, default 600) for a quiet machine (the
/// 1-minute load under half the cores), then measures the quick profile and saves it. A machine that never quiets
/// down is not measured (low-confidence numbers would steer auto); the next solve starts it again.
pub fn background_calibrate(profile: Profile) -> Result<Value, String> {
    let wait = std::env::var(BACKGROUND_WAIT_ENV).ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(600);
    let start = Instant::now();
    loop {
        let cores = theta_preflop::sysinfo::cores() as f64;
        let quiet = theta_runtime::sysinfo::load_average().is_none_or(|l| l < 0.5 * cores);
        if quiet || wait == 0 {
            break;
        }
        if start.elapsed() > Duration::from_secs(wait) {
            return Err(format!("the machine stayed busy for {wait} s: not measured (the next solve tries again)"));
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    let _lock = tuning::lock().ok_or("another theta is measuring")?;
    // Measured meanwhile (another process), at least as long a profile: nothing to do.
    if let tuning::State::Valid(doc) = tuning::state() {
        let rank = |p: Option<&str>| match p {
            Some("thorough") => 2,
            Some("default") => 1,
            _ => 0,
        };
        if rank(doc["profile"].as_str()) >= rank(Some(profile.name())) {
            return Err("already measured".into());
        }
    }
    let doc = calibrate(profile, None)?;
    tuning::store(&doc)?;
    Ok(doc)
}

