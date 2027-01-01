//! Updates of the program itself, for the GUI's banner (README.md, "Updates"; the work is
//! `theta_update`'s):
//!
//! * `GET /api/update` says where things stand, from what the last check found. It never
//!   waits for the network, so the page can ask whenever it likes:
//!   `{"state", "current", "latest", "behind", "title", "at", "why", "published", "built",
//!   "rebuild", "manual", "instructions", "step", "error", "recover", "checked", "boot",
//!   "restarts", "running"}`. `manual` is true where the program does not update itself
//!   (`THETA_UPDATE_MANUAL=1`, [`theta_update::Updater::manual`]): the update is still reported, `instructions`
//!   says how to install it by hand, and `POST /api/update/apply` answers 409 with them.
//!   `state` is `"none"`, `"available"`, `"blocked"` or `"unsupported"` as the check found
//!   it, or where an update stands: `"updating"` (with `step`), `"restarting"`, `"updated"`
//!   (done, and whoever started the program must restart it) or `"failed"` (with `why` and
//!   `recover`). `error` is why the last check could not be made, `boot` changes with every
//!   start of the server, `restarts` says whether the program restarts itself after an
//!   update and `running` counts the calculations that a restart would stop.
//! * `POST /api/update/check` reads the public version file now and answers the same.
//! * `POST /api/update/apply` starts the update in the background and answers at once (202);
//!   `GET /api/update` then reports its steps. While calculations run it answers 409 with
//!   `"running"`, unless the body says `{"force": true}`. When the update is built, the
//!   program restarts itself ([`configure`]): the page finds a new `boot` and reloads.
//!
//! The server reads the public version file by itself only after [`start_checking`]: a
//! server that a test or another program starts makes no request to anywhere.

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
use serde_json::{json, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Once, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use theta_update::{Failed, Updater};

/// How often the public version file is read, and how soon after the start.
const CHECK_EVERY: Duration = Duration::from_secs(10 * 60);
const FIRST_CHECK_AFTER: Duration = Duration::from_secs(8);
/// Between "restarting" and the restart: time for the page to hear of it.
const RESTART_AFTER: Duration = Duration::from_millis(1200);

/// Restarts the program with what an update built. It returns only if that failed, with why.
pub type Restart = dyn Fn() -> String + Send + Sync;

#[derive(Clone)]
enum Phase {
    Idle,
    Updating(String),
    Restarting,
    /// Built; the program does not restart itself.
    Updated,
    Failed(Failed),
}

#[derive(Default)]
struct Shared {
    updater: Option<Arc<Updater>>,
    /// What the last check found, and why the last one could not be made.
    last: Option<theta_update::Status>,
    error: Option<String>,
    checked: bool,
    phase: Option<Phase>,
    restart: Option<Arc<Restart>>,
    /// Jobs started through `/api/jobs`: those still running are calculations a restart stops.
    jobs: Vec<u64>,
}

fn shared() -> MutexGuard<'static, Shared> {
    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();
    SHARED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A number that is another one after every start of the server.
pub fn boot() -> u64 {
    static BOOT: OnceLock<u64> = OnceLock::new();
    *BOOT.get_or_init(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_micros() as u64)
    })
}

/// The version this program was built from.
pub fn built_version() -> Option<u64> {
    theta_update::built_version()
}

/// How the program restarts itself after an update; without it the banner asks the user to.
pub fn configure(restart: Box<Restart>) {
    shared().restart = Some(Arc::from(restart));
}

/// Another updater than this copy's own: for tests, and for a shell that builds more than
/// the workspace (the desktop window).
pub fn set_updater(updater: Updater) {
    let mut shared = shared();
    shared.updater = Some(Arc::new(updater));
    shared.last = None;
    shared.error = None;
    shared.checked = false;
    shared.phase = None;
}

/// After an update, also builds the workspace of another `Cargo.toml` of this copy (a path
/// from its root): the desktop shell is not a member of the main workspace. Returns the
/// copy's root.
pub fn also_build(manifest: &str) -> Result<PathBuf, Error> {
    let mut updater = theta_update::updater()?;
    let root = updater.root.clone();
    let manifest = root.join(manifest);
    updater.build = Box::new(move |root, line| {
        theta_update::updater::cargo_build(root, line)?;
        theta_update::updater::cargo_build_manifest(root, Some(&manifest), line)
    });
    set_updater(updater);
    Ok(root)
}

fn updater() -> Result<Arc<Updater>, Error> {
    let mut shared = shared();
    if shared.updater.is_none() {
        shared.updater = Some(Arc::new(theta_update::updater()?));
    }
    Ok(Arc::clone(shared.updater.as_ref().expect("just set")))
}

/// Reads the public version file after a moment and then every ten minutes. Not with
/// `THETA_NO_UPDATE_CHECK` set: the program then asks only when told to (Help > Check for Updates).
pub fn start_checking() {
    static STARTED: Once = Once::new();
    // What a Windows update renamed aside, now that the program that ran from it is gone.
    if let Some(exe) = own_exe() {
        theta_update::updater::remove_set_aside_beside(&exe);
    }
    if theta_runtime::environment::NO_UPDATE_CHECK.on() {
        return;
    }
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("theta-update-check".into())
            .spawn(|| {
                std::thread::sleep(FIRST_CHECK_AFTER);
                loop {
                    check_now();
                    std::thread::sleep(CHECK_EVERY);
                }
            });
    });
}

/// Reads the public version file now. During an update nothing is read.
pub fn check_now() {
    if matches!(shared().phase, Some(Phase::Updating(_) | Phase::Restarting)) {
        return;
    }
    let result = updater().and_then(|updater| updater.check());
    let mut shared = shared();
    shared.checked = true;
    match result {
        Ok(status) => {
            // How the last update ended stays on screen until there is something else to say: a
            // newer version, or (after a build that failed) a program that is built after all.
            let news = status.state != theta_update::State::None;
            let over = match &shared.phase {
                Some(Phase::Failed(failed)) => news || !failed.pulled || !status.rebuild,
                Some(Phase::Updated) => news,
                _ => false,
            };
            if over {
                shared.phase = None;
            }
            shared.last = Some(status);
            shared.error = None;
        }
        // Offline, GitHub unreachable: the banner says nothing, the command says why.
        Err(error) => shared.error = Some(error.to_string()),
    }
}

/// The body of `apply`; an empty one is not forced.
#[derive(serde::Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Apply {
    /// Also while something is calculated.
    force: bool,
}

fn apply_args(body: &[u8]) -> Result<Apply, Error> {
    if body.trim_ascii().is_empty() {
        return Ok(Apply::default());
    }
    theta_runtime::words::body(body).context("expected {\"force\": true}")
}

/// A job was started through `/api/jobs`.
pub fn note_job(id: u64) {
    let mut shared = shared();
    shared.jobs.retain(|id| theta_api::control::running(*id));
    shared.jobs.push(id);
}

/// Operations answered while the client waits (`POST /api/<operation>`: the app runs nash, load, convert and the
/// like this way). The guard counts one while it lives.
static WAITED_ON: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One operation a client is waiting for (see [`running`]); dropped when it is answered or panics.
pub struct Calculating(());

impl Calculating {
    pub fn start() -> Calculating {
        WAITED_ON.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Calculating(())
    }
}

impl Drop for Calculating {
    fn drop(&mut self) {
        WAITED_ON.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Calculations a restart would stop: running jobs, operations a client is waiting for (they were not counted, so
/// an update restarted the server in the middle of a solve the app had asked for), and live sessions that are
/// iterating.
fn running() -> usize {
    let waited_on = WAITED_ON.load(std::sync::atomic::Ordering::SeqCst);
    let jobs: Vec<u64> = shared().jobs.clone();
    let jobs = jobs.into_iter().filter(|id| theta_api::control::running(*id)).count();
    jobs + theta_api::live::working() + waited_on
}

pub fn status() -> Value {
    let running = running();
    // Made here if it was not yet, for this copy's version; nothing is read from the network.
    let _ = updater();
    let shared = shared();
    let mut value = match &shared.last {
        Some(status) => status.to_json(),
        None => json!({
            "state": "none", "current": shared.updater.as_ref().and_then(|u| theta_update::local_version(&u.root)), "latest": null, "behind": 0,
            "title": "", "at": "", "why": null, "published": false, "built": built_version(), "rebuild": false, "branch": null,
        }),
    };
    value["built"] = json!(shared.updater.as_ref().map_or(built_version(), |u| u.built));
    let manual = shared.updater.as_ref().is_some_and(|u| u.manual);
    value["manual"] = json!(manual);
    value["instructions"] = json!(shared
        .updater
        .as_ref()
        .filter(|u| u.manual)
        .map(|u| theta_update::updater::manual_instructions(&u.root)));
    value["step"] = Value::Null;
    value["recover"] = Value::Null;
    match shared.phase.clone().unwrap_or(Phase::Idle) {
        Phase::Idle => {}
        Phase::Updating(step) => {
            value["state"] = json!("updating");
            value["step"] = json!(step);
        }
        Phase::Restarting => value["state"] = json!("restarting"),
        Phase::Updated => value["state"] = json!("updated"),
        Phase::Failed(failed) => {
            value["state"] = json!("failed");
            value["why"] = json!(failed.error.to_string());
            value["recover"] = json!(failed.recover);
        }
    }
    value["error"] = json!(shared.error);
    value["checked"] = json!(shared.checked);
    value["boot"] = json!(boot());
    value["restarts"] = json!(shared.restart.is_some());
    value["running"] = json!(running);
    value
}

fn set_phase(phase: Phase) {
    shared().phase = Some(phase);
}

/// The update, on its own thread.
fn run_update(updater: Arc<Updater>) {
    let result = updater.apply(&mut |step| set_phase(Phase::Updating(step.to_string())));
    match result {
        Err(failed) => {
            // With the new files here, this copy's version is no longer what the last check saw.
            if failed.pulled {
                if let Ok(status) = updater.check() {
                    shared().last = Some(status);
                }
            }
            failed.error.log();
            set_phase(Phase::Failed(failed));
        }
        Ok(_) => {
            // What the banner shows from now on is the new state of this copy.
            if let Ok(status) = updater.check() {
                shared().last = Some(status);
            }
            let restart = shared().restart.clone();
            match restart {
                None => set_phase(Phase::Updated),
                Some(restart) => {
                    set_phase(Phase::Restarting);
                    std::thread::sleep(RESTART_AFTER);
                    let why = restart();
                    set_phase(Phase::Failed(Failed {
                        error: err!(
                            "The update is built, but the program couldn't restart itself: {why}"
                        ),
                        pulled: true,
                        recover: Some(
                            "Stop it and start it again to use the new version.".to_string(),
                        ),
                    }));
                }
            }
        }
    }
}

pub enum Answer {
    Json(u16, Value),
    MethodNotAllowed(&'static str),
}

/// `/api/update`, `/api/update/check`, `/api/update/apply`.
pub fn handle(method: &str, what: &str, body: &[u8]) -> Answer {
    let reading = method == "GET" || method == "HEAD";
    match what {
        "" if reading => Answer::Json(200, status()),
        "" => Answer::MethodNotAllowed("GET, HEAD"),
        "check" if method == "POST" => {
            check_now();
            Answer::Json(200, status())
        }
        "apply" if method == "POST" => {
            let force = match apply_args(body) {
                Ok(Apply { force }) => force,
                Err(error) => return Answer::Json(400, error.json()),
            };
            let updater = match updater() {
                Ok(updater) => updater,
                Err(error) => return Answer::Json(500, error.json()),
            };
            if updater.manual {
                let instructions = theta_update::updater::manual_instructions(&updater.root);
                return Answer::Json(
                    409,
                    json!({"error": instructions, "manual": true, "instructions": instructions}),
                );
            }
            let running = running();
            let mut shared = shared();
            if matches!(shared.phase, Some(Phase::Updating(_) | Phase::Restarting)) {
                return Answer::Json(
                    409,
                    json!({"error": "An update is already being installed."}),
                );
            }
            if running > 0 && !force {
                let error = format!(
                    "{running} calculation{} running and would be stopped by the restart. Stop or finish {} first, or confirm the update.",
                    if running == 1 { " is" } else { "s are" },
                    if running == 1 { "it" } else { "them" }
                );
                return Answer::Json(409, json!({"error": error, "running": running}));
            }
            shared.phase = Some(Phase::Updating("Starting…".to_string()));
            drop(shared);
            let spawned = std::thread::Builder::new()
                .name("theta-update".into())
                .spawn(move || run_update(updater));
            if let Err(error) = spawned {
                set_phase(Phase::Failed(Failed::from(Error::from(error).context("The update could not be started"))));
            }
            Answer::Json(202, status())
        }
        "check" | "apply" => Answer::MethodNotAllowed("POST"),
        _ => Answer::Json(
            404,
            json!({"error": format!("nothing at /api/update/{what}")}),
        ),
    }
}

/// Replaces this process by `exe ARGS` (what an update built at the same path). The listening
/// socket and every connection close with the old program, so the new one takes the same
/// port. Returns only if that failed.
pub fn reexec(exe: &Path, args: &[OsString], env: &[(&str, String)]) -> String {
    let mut command = std::process::Command::new(exe);
    command.args(args).env("THETA_RESTARTED", "1");
    for (name, value) in env {
        command.env(name, value);
    }
    // The Monte Carlo hands with changes go to their working files first.
    crate::shutdown::write_live_hands("restarting after the update");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let why = command.exec().to_string();
        theta_api::live::resume_after_failed_exit();
        why
    }
    #[cfg(not(unix))]
    {
        // No exec on Windows: start the new program and leave; it waits for the port (see `bind_patiently`).
        match command.spawn() {
            Ok(_) => std::process::exit(0),
            Err(error) => {
                theta_api::live::resume_after_failed_exit();
                error.to_string()
            }
        }
    }
}

/// The program's own executable, to be asked for before an update replaces the file: on
/// Linux the path of a replaced executable can no longer be asked for.
pub fn own_exe() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

/// Whether an update's `cargo build --release` in `root` replaces `exe` (the target directory `target`, default
/// `root/target`): only then is restarting `exe` running the new version. Restarting another copy (a debug build, a
/// program copied elsewhere) runs the old version, which finds itself behind and builds and restarts again, forever.
pub fn update_rebuilds(exe: &Path, root: &Path, target: Option<&Path>) -> bool {
    let target = target.map_or_else(|| root.join("target"), |t| root.join(t));
    // windows: only compared with another path resolved the same way
    match (exe.canonicalize(), target.join("release").canonicalize()) {
        (Ok(exe), Ok(release)) => exe.parent() == Some(release.as_path()),
        _ => false,
    }
}

/// Whether this process is the restart after an update.
pub fn restarted() -> bool {
    theta_runtime::environment::RESTARTED.on()
}

#[cfg(test)]
mod tests {
    use super::{apply_args, running, update_rebuilds, Calculating};

    /// A misspelled `force` was no force, and a stopped update without a word why.
    #[test]
    fn apply_reads_its_body_by_name() {
        assert!(apply_args(b"").is_ok_and(|a| !a.force) && apply_args(b"{}").is_ok_and(|a| !a.force) && apply_args(b"{\"force\": true}").is_ok_and(|a| a.force));
        for wrong in [&b"{\"forced\": true}"[..], b"{\"force\": \"yes\"}", b"force"] {
            assert!(apply_args(wrong).is_err());
        }
    }

    /// An operation answered while the client waits (the app's nash, load, convert) was not a running calculation:
    /// confirming an update restarted the server in the middle of it without the "would be stopped" question.
    #[test]
    fn an_operation_a_client_waits_for_is_running() {
        let before = running();
        let calculating = Calculating::start();
        assert_eq!(running(), before + 1);
        drop(calculating);
        assert_eq!(running(), before);
    }

    /// A server run from a debug build (or a copy elsewhere) restarted itself after an update: the old program,
    /// still behind, built and restarted again.
    #[test]
    fn only_the_program_the_update_builds_is_restarted() {
        let root = theta_runtime::tempdir::TempDir::new("update-rebuilds");
        let root = root.path();
        for dir in ["target/release", "target/debug", "elsewhere/release"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            std::fs::write(root.join(dir).join("theta-website"), b"").unwrap();
        }
        assert!(update_rebuilds(
            &root.join("target/release/theta-website"),
            root,
            None
        ));
        assert!(!update_rebuilds(
            &root.join("target/debug/theta-website"),
            root,
            None
        ));
        assert!(!update_rebuilds(
            &root.join("elsewhere/release/theta-website"),
            root,
            None
        ));
        assert!(update_rebuilds(
            &root.join("elsewhere/release/theta-website"),
            root,
            Some(std::path::Path::new("elsewhere"))
        ));
        assert!(!update_rebuilds(
            &root.join("target/release/theta-website"),
            root,
            Some(&root.join("elsewhere"))
        ));
    }
}
