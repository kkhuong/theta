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
/// profile of [`fill_with`] in the background, once per process. Returns whether a measurement was started.
pub fn start_background_fill(class: &str) -> bool {
    static FILLING: AtomicBool = AtomicBool::new(false);
    if tuning::disabled() || !AUTO.load(Ordering::Relaxed) {
        return false;
    }
    // Without a GPU to race there is nothing to learn.
    if !crate::postflop::gpu_ready() || theta_study::spots::gpu_identity().is_some_and(|g| g.software) {
        return false;
    }
    let tuning::State::Valid(doc) = tuning::state() else { return false };
    let Some(next) = Class::parse(class).and_then(|c| fill_with(&doc, &c)) else { return false };
    if !FILLING.swap(true, Ordering::Relaxed) {
        start_background(&format!("{class} not measured"), next);
    }
    true
}

/// The profile that may add `class` to the valid file `doc`: the next longer one than the file's, where some longer profile
/// measures the class; the file's own again where it is from before that profile measured the class
/// (`tuning_plan::VERSION`): nobody has to measure again, a machine that never meets such a class does not. None: the profile was
/// run and could not (memory, time, a refusal), or none measures it.
fn fill_with(doc: &Value, class: &Class) -> Option<Profile> {
    let has = Level::parse(doc["profile"].as_str()?)?;
    let needs = tuning_plan::measured_at(class).or_else(|| tuning_plan::measured_by(class))?;
    Some(match has {
        Level::Quick if needs > has => Profile::Default,
        Level::Default if needs > has => Profile::Thorough,
        _ if older_plan(doc) => Profile::parse(has.name()).ok()?,
        _ => return None,
    })
}

/// Whether the file is from a theta whose profiles measured fewer classes.
fn older_plan(doc: &Value) -> bool {
    doc["device_plan"].as_u64().unwrap_or(1) < tuning_plan::VERSION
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
        if !older_plan(&doc) && rank(doc["profile"].as_str()) >= rank(Some(profile.name())) {
            return Err("already measured".into());
        }
    }
    let doc = calibrate(profile, None)?;
    tuning::store(&doc)?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A valid file from before nodelocked and 3-way solves were raced keeps its choices; the first solve that meets such a class has the
    /// file's own profile run again, once: the new file has the plan, and a class it still lacks is not tried for ever.
    #[test]
    fn an_older_file_is_filled_only_when_a_new_class_is_met() {
        let class = |k: &str| Class::parse(k).unwrap();
        let locked = class("solve/2/turn/small/icm/none/f32+locked");
        let of = |profile: &str, plan: Option<u64>| {
            let mut d = json!({"profile": profile});
            if let Some(p) = plan {
                d["device_plan"] = json!(p);
            }
            d
        };
        let now = Some(tuning_plan::VERSION);
        assert_eq!(fill_with(&of("quick", None), &locked), Some(Profile::Default));
        assert_eq!(fill_with(&of("default", None), &locked), Some(Profile::Default));
        assert_eq!(fill_with(&of("thorough", None), &locked), Some(Profile::Thorough));
        assert_eq!(fill_with(&of("quick", now), &locked), Some(Profile::Default));
        assert_eq!(fill_with(&of("default", now), &locked), None, "raced and not measured: not again");
        assert_eq!(fill_with(&of("thorough", now), &locked), None);
        assert_eq!(fill_with(&of("default", now), &class("solve/2/flop/large/chipev/none/f32+locked")), Some(Profile::Thorough));
        // Four players: no profile measures them, so nothing is started for them.
        assert_eq!(fill_with(&of("quick", None), &class("solve/4/turn/large/chipev/none/16bit")), None);
        assert_eq!(fill_with(&of("test", None), &locked), None);
        // A size of its own in a longer profile: the smaller one's race does not stand for it.
        assert_eq!(fill_with(&of("default", now), &class("solve/2/turn/medium/icm/none/f32")), Some(Profile::Thorough));
        assert_eq!(fill_with(&of("default", now), &class("solve/2/turn/medium/icm/none/16bit")), None);
    }
}
