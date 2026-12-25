//! The calibration in the background (the owner 2026-12-19: never block a solve, never make the user decide): the first
//! solve on a machine, after its fingerprint changed, or for a class the tuning file lacks starts it; it waits for a
//! quiet machine. (Moved out of tune.rs.)

use super::{calibrate, Profile, AUTO};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use theta_preflop::tuning;
use theta_runtime::device::Class;
use theta_runtime::tuning_plan::{self, Level};

/// For a class the valid tuning file lacks (theta_runtime::tuning::request_background, from auto; `class`: its key): the
/// profile of [`fill_with`] in the background, once per process. Returns whether a measurement is waiting or running now.
pub fn start_background_fill(class: &str) -> bool {
    static FILLED: AtomicBool = AtomicBool::new(false);
    if tuning::disabled() || !AUTO.load(Ordering::Relaxed) {
        return false;
    }
    // Without a GPU to race there is nothing to learn.
    if !crate::postflop::gpu_ready() || theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        return false;
    }
    let Some((profile, plan)) = tuning::file_profile() else { return false };
    let Some(next) = Class::parse(class).and_then(|c| fill_with(&profile, plan, &c)) else { return false };
    if !FILLED.swap(true, Ordering::Relaxed) {
        start_background(&format!("{class} not measured"), next);
    }
    background_runs()
}

/// The background calibration this process started: its process, or its thread's flag (true while it runs).
enum Started {
    Program(std::process::Child),
    Thread(std::sync::Arc<AtomicBool>),
}

static STARTED: std::sync::Mutex<Vec<Started>> = std::sync::Mutex::new(Vec::new());

/// Whether one of them waits or runs now: not one that ended, with a file or without.
fn background_runs() -> bool {
    STARTED.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().any(|s| match s {
        Started::Program(c) => matches!(c.try_wait(), Ok(None)),
        Started::Thread(on) => on.load(Ordering::Relaxed),
    })
}

/// The profile that may add `class` to a valid file of `profile` and `plan`: the default one where the file is a quick one's and that measures
/// the class; the file's own again where it is from before that profile measured the class (`tuning_plan::VERSION`): nobody has to measure
/// again, a machine that never meets such a class does not. Never the thorough one, which takes most of an hour: only by hand; nor a
/// shorter one over a thorough file. None: that, or the profile was run and could not (memory, time, a refusal), or none measures it.
fn fill_with(profile: &str, plan: u64, class: &Class) -> Option<Profile> {
    let has = Level::parse(profile)?;
    let needs = tuning_plan::measured_at(class).filter(|l| *l < Level::Thorough).or_else(|| tuning_plan::measured_by(class))?;
    match has {
        _ if needs == Level::Thorough => None,
        Level::Quick if needs > has => Some(Profile::Default),
        Level::Quick | Level::Default if plan < tuning_plan::VERSION => Profile::parse(has.name()).ok(),
        _ => None,
    }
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
    static ONCE: AtomicBool = AtomicBool::new(false);
    if (profile == Profile::Quick && ONCE.swap(true, Ordering::Relaxed)) || std::env::var_os(BACKGROUND_ENV).is_some() {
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
        if let Ok(child) = cmd.spawn() {
            STARTED.lock().unwrap_or_else(|e| e.into_inner()).push(Started::Program(child));
            return;
        }
    }
    let on = std::sync::Arc::new(AtomicBool::new(true));
    STARTED.lock().unwrap_or_else(|e| e.into_inner()).push(Started::Thread(on.clone()));
    let started = std::thread::Builder::new().name("theta-tune-background".into()).spawn({
        let on = on.clone();
        move || {
            let _ = background_calibrate(profile);
            on.store(false, Ordering::Relaxed);
        }
    });
    if started.is_err() {
        on.store(false, Ordering::Relaxed);
    }
}

/// The background calibration: waits (up to `THETA_TUNE_BACKGROUND_WAIT` seconds, default 600) for a quiet machine (the
/// 1-minute load under half the cores, no solve running in any Theta program), then measures the profile and saves it. A solve that starts
/// meanwhile, in any Theta program, has the machine at once: the calibration stops at its next iteration, waits for the machine to be quiet
/// again and starts over. A machine that never quiets
/// down is not measured (low-confidence numbers would steer auto); the next solve starts it again.
pub fn background_calibrate(profile: Profile) -> Result<Value, String> {
    loop {
        if let Some(done) = calibrate_when_quiet(profile)? {
            return Ok(done);
        }
    }
}

/// One try: None where a solve interrupted it.
fn calibrate_when_quiet(profile: Profile) -> Result<Option<Value>, String> {
    let wait = std::env::var(BACKGROUND_WAIT_ENV).ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(600);
    let start = Instant::now();
    loop {
        let cores = theta_preflop::sysinfo::cores() as f64;
        let quiet = theta_runtime::sysinfo::load_average().is_none_or(|l| l < 0.5 * cores);
        // A solve is sat out whatever the wait (0: whatever the load); one of more than ten minutes ends the try.
        let solving = tuning::anyone_solving();
        if !solving && (quiet || wait == 0) {
            break;
        }
        if start.elapsed() > Duration::from_secs(if solving { wait.max(600) } else { wait }) {
            return Err(format!("the machine stayed busy for {wait} s: not measured (the next solve tries again)"));
        }
        std::thread::sleep(Duration::from_secs(if solving { 1 } else { 5 }));
    }
    let _lock = tuning::lock().ok_or("another theta is measuring")?;
    // Measured meanwhile (another process), at least as long a profile: nothing to do.
    if let Some((has, plan)) = tuning::file_profile() {
        let rank = |p: Option<&str>| match p {
            Some("thorough") => 2,
            Some("default") => 1,
            _ => 0,
        };
        if plan >= tuning_plan::VERSION && rank(Some(&has)) >= rank(Some(profile.name())) {
            return Err("already measured".into());
        }
    }
    let doc = match interrupted_by(tuning::anyone_solving, |stop| calibrate(profile, Some(stop))) {
        Some(done) => done?,
        None => {
            eprintln!("theta: a solve started: measuring the speed settings again when the machine is quiet");
            return Ok(None);
        }
    };
    tuning::store(&doc)?;
    Ok(Some(doc))
}

/// Runs `work` until `busy` says that something else wants the machine: then sets the work's stop flag and gives None, whatever it returned.
fn interrupted_by<R>(busy: impl Fn() -> bool + Sync, work: impl FnOnce(std::sync::Arc<AtomicBool>) -> R) -> Option<R> {
    let (stop, over) = (std::sync::Arc::new(AtomicBool::new(false)), AtomicBool::new(false));
    std::thread::scope(|s| {
        let watch = s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                if busy() {
                    stop.store(true, Ordering::Relaxed);
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let done = work(stop.clone());
        over.store(true, Ordering::Relaxed);
        let _ = watch.join();
        (!stop.load(Ordering::Relaxed)).then_some(done)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A valid file from before nodelocked and 3-way solves were raced keeps its choices; the first solve that meets such a class has the
    /// file's own profile run again, once: the new file has the plan, and a class it still lacks is not tried for ever.
    #[test]
    fn an_older_file_is_filled_only_when_a_new_class_is_met() {
        let class = |k: &str| Class::parse(k).unwrap();
        let locked = class("solve/2/turn/small/icm/none/f32+locked");
        let (old, now) = (1, tuning_plan::VERSION);
        assert_eq!(fill_with("quick", old, &locked), Some(Profile::Default));
        assert_eq!(fill_with("default", old, &locked), Some(Profile::Default));
        assert_eq!(fill_with("quick", now, &locked), Some(Profile::Default));
        assert_eq!(fill_with("default", now, &locked), None, "raced and not measured: not again");
        // Never the thorough profile unasked, nor a shorter one over its file.
        for (has, plan) in [("quick", now), ("quick", old), ("default", now), ("default", old), ("thorough", old), ("thorough", now)] {
            assert_eq!(fill_with(has, plan, &class("solve/2/flop/large/chipev/none/f32+locked")), None, "{has}: only --thorough times flops");
        }
        assert_eq!(fill_with("thorough", old, &locked), None);
        // Four players: no profile measures them, so nothing is started for them.
        assert_eq!(fill_with("quick", old, &class("solve/4/turn/large/chipev/none/16bit")), None);
        assert_eq!(fill_with("test", old, &locked), None);
        // A size only the thorough profile has: the default one's smaller race, while the file is without it.
        assert_eq!(fill_with("quick", now, &class("solve/2/turn/medium/icm/none/f32")), Some(Profile::Default));
        assert_eq!(fill_with("default", now, &class("solve/2/turn/medium/icm/none/f32")), None);
    }

    /// A solve that starts in any program stops the work at once, and what it returned is not used; without one it is.
    #[test]
    fn a_solve_interrupts_the_background_run() {
        let busy = AtomicBool::new(false);
        let work = |stop: std::sync::Arc<AtomicBool>| {
            busy.store(true, Ordering::Relaxed);
            let t = Instant::now();
            while !stop.load(Ordering::Relaxed) && t.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(Duration::from_millis(5));
            }
            stop.load(Ordering::Relaxed)
        };
        assert_eq!(interrupted_by(|| busy.load(Ordering::Relaxed), work), None);
        assert_eq!(interrupted_by(|| false, |_| 7), Some(7));
    }
}
