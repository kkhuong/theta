//! The calibration in the background (the owner 2026-12-19: never block a solve, never make the user decide): the first
//! solve on a machine, after its fingerprint changed, or for a class the tuning file lacks starts it; it waits for a
//! quiet machine. (Moved out of tune.rs.)

use super::pause::{joined, standing, times, watched, MOST_TRIES};
use super::{calibrate_with, Pause, Profile, AUTO, RUNNING};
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
    // (A calibration that runs in this process is one: what it meets is its own to measure.)
    if tuning::disabled() || !AUTO.load(Ordering::Relaxed) || RUNNING.load(Ordering::Relaxed) {
        return false;
    }
    // Without a GPU to race there is nothing to learn.
    if !crate::postflop::gpu_ready() || theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        return false;
    }
    let Some((profile, plan)) = tuning::file_profile() else { return false };
    let again = tuning::measured_low(class);
    let next = Class::parse(class).and_then(|c| if again { again_with(&profile, &c) } else { fill_with(&profile, plan, &c) });
    let Some(next) = next else { return false };
    // Given up often enough on this machine.
    if matches!(tuning::state(), tuning::State::Valid(doc) if times(&doc, next) >= MOST_TRIES) {
        return background_runs();
    }
    if !FILLED.swap(true, Ordering::Relaxed) {
        start_background(&format!("{class} {}", if again { "measured on a busy machine" } else { "not measured" }), next);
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

/// The profile that measures `class` once more, which the file of `profile` has from a busy machine: the file's own, or the default one for what
/// that added to a quick file. None: only the thorough profile does, or the file is a thorough one's: by hand.
fn again_with(profile: &str, class: &Class) -> Option<Profile> {
    let has = Level::parse(profile).filter(|l| *l < Level::Thorough)?;
    let needs = tuning_plan::measured_at(class).filter(|l| *l < Level::Thorough)?;
    Profile::parse(has.max(needs).name()).ok()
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
/// meanwhile, in any Theta program, has the machine at once, and so has another program that keeps half the cores busy: the calibration stands
/// still, keeps what it has and goes on when the machine is quiet again ([`super::pause`]). A class the file has from a busy machine is
/// measured once more. After too many such pauses, or an hour of them, it saves what it has beside what the file had; the next
/// calibration in the background goes on from there, three times at most. A machine that never quiets
/// down is not measured (low-confidence numbers would steer auto); the next solve starts it again.
pub fn background_calibrate(profile: Profile) -> Result<Value, String> {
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
        if plan >= tuning_plan::VERSION && rank(Some(&has)) >= rank(Some(profile.name())) && !tuning::any_measured_low() {
            return Err("already measured".into());
        }
    }
    let old = match tuning::state() {
        tuning::State::Valid(doc) => Some(doc),
        _ => None,
    };
    // `theta tune` by hand ends this one (`tune::run`); what it measured is saved first.
    let _mark = tuning::in_background();
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let pause = Pause { end: tuning::asked_to_end, heeds_load: wait > 0, ..Pause::new(stop.clone(), tuning::anyone_solving) };
    let doc = watched(&stop, || tuning::anyone_solving() || tuning::asked_to_end(), || calibrate_with(profile, None, Some(pause), old.as_ref().map(|o| standing(o, profile))))?;
    let doc = joined(old.as_ref(), doc);
    tuning::store(&doc)?;
    Ok(doc)
}

/// The calibration lock for a run somebody asked for: one in the background ends for it, with what it measured saved. None: another run
/// somebody asked for has it.
pub(super) fn by_hand() -> Option<tuning::Lock> {
    let mut lock = tuning::lock();
    if lock.is_none() {
        let wait = match tuning::end_background() {
            tuning::InBackground::None => return None,
            tuning::InBackground::Dead => Duration::ZERO,
            // It stops at its next iteration; a solve that cannot stop takes seconds.
            tuning::InBackground::Asked => {
                eprintln!("theta: ending the measurement in the background");
                Duration::from_secs(120)
            }
        };
        let asked = Instant::now();
        lock = tuning::lock();
        while lock.is_none() && asked.elapsed() < wait {
            std::thread::sleep(Duration::from_millis(100));
            lock = tuning::lock();
        }
    }
    if lock.is_some() {
        tuning::clear_background();
    }
    lock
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
        // Measured on a busy machine: the file's own profile, or the one that added it; never the thorough one, nor a shorter one over its file.
        assert_eq!(again_with("quick", &class("solve/2/river/small/chipev/none/f32")), Some(Profile::Quick));
        assert_eq!(again_with("quick", &locked), Some(Profile::Default));
        assert_eq!(again_with("default", &class("solve/2/river/small/chipev/none/f32")), Some(Profile::Default));
        assert_eq!(again_with("default", &class("solve/2/turn/medium/icm/none/f32")), None);
        assert_eq!(again_with("thorough", &class("solve/2/river/small/chipev/none/f32")), None);
    }
}
