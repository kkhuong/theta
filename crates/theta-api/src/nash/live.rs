//! Live sessions: hands of the enumerated engine that stay in memory.
//!
//! `nash` keeps no hand between calls, so whoever works on a hand as a user of HRC does (run,
//! look, lock a range, run on) has to repeat the whole session in every call (`steps`). A live
//! session keeps the solver instead:
//!
//! * [`create`] takes the arguments of `nash` (enumerated engine) and returns the session's id at
//!   once; the tree is built, the first run and any `steps` are done on the session's own thread;
//! * [`status`] says where it stands, with the progress of a run as a job reports it
//!   ("Iteration n/N", `max_exploit`);
//! * [`apply`] does further steps to the hand as it is, without repeating anything;
//! * [`result`] is what `nash` returns for the hand as it is now, also in the middle of a run
//!   (the snapshot is taken between two iterations);
//! * [`cancel`] ends the run of iterations in progress, [`close`] forgets the session.
//!
//! The result of a session is that of `nash` with the same first run and the same steps, to the
//! byte: both run the same code on the same solver (`live_tests.rs` and
//! `re/harness/compare_session.py --live` check it). So a caller that keeps the list of steps
//! can rebuild a session that the server no longer has (after a restart, or once it expired) by
//! creating one with these steps.
//!
//! Sessions hold memory, so there are limits ([`Limits`]): a session nobody asked about for a
//! while is forgotten, and so is the one unused for longest when there are too many, or when
//! their trees together take more memory than allowed.
//!
//! Hands of the Monte Carlo engine are kept the same way, in the same registry and under the same
//! limits ([`mc`]): created from the arguments of `nash` or from a saved hand, they take runs
//! with the arguments of `load` ([`run`]), are shown as `load` shows them ([`result`]), and are
//! written to their working file on request ([`save`]) and now and then as a safety net. Other
//! operations that read a saved hand (`line_stats`, `bunching`, the exports) take
//! `"path": "live:<id>"` and read the session's hand where it is.

use serde::Serialize;
use theta_runtime::fault::Told;
use super::*;
use crate::door;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};
use theta_runtime::running::{self, Id, Kind, Question, Work};

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;

mod mc;
mod stop;
#[cfg(test)]
#[path = "live/selection_tests.rs"]
mod selection_tests;
pub(crate) use mc::{live_hand, Solved};
pub use mc::{run, save};
pub use stop::{resume_after_failed_exit, write_before_exit, Closed};

/// Why a call on a session was not carried out.
#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// No such session: never made, closed, expired, or the server was restarted.
    Unknown,
    /// The session is building its tree or running iterations; steps have to wait for that.
    Busy,
    /// The session broke down (its tree could not be built, or the engine gave up); the message says why.
    Failed(String),
    /// The arguments or a step were refused; the hand is as it was.
    Rejected(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Unknown => write!(f, "{}", theta_runtime::fault::said::hand_gone().text("no such live session (it was closed or has expired, or the server was restarted)")),
            Error::Busy => write!(f, "the session is calculating; wait for it or cancel the run"),
            Error::Failed(message) => write!(f, "the session failed: {message}"),
            Error::Rejected(message) => write!(f, "{message}"),
        }
    }
}

/// How many sessions are kept, for how long after the last call that named them, how much
/// memory their trees may take together, and how often a Monte Carlo hand with changes is
/// written to its working file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    pub max_sessions: usize,
    pub idle: Duration,
    /// Bytes of all trees together (0: no limit). The one unused for longest goes when a new
    /// tree does not fit; a session that is calculating stays, and so does the newest.
    pub max_bytes: u64,
    /// The default of a Monte Carlo session's `autosave_seconds` (zero: only when asked).
    pub autosave: Duration,
}

impl Limits {
    /// 8 sessions, an hour, no memory limit, a write every 5 minutes; `THETA_LIVE_SESSIONS`,
    /// `THETA_LIVE_IDLE_SECONDS`, `THETA_LIVE_MAX_BYTES` and `THETA_LIVE_AUTOSAVE_SECONDS` in the
    /// environment change them (the server sets the memory limit from the machine's memory).
    fn from_environment() -> Limits {
        use theta_runtime::environment::{LIVE_AUTOSAVE_SECONDS, LIVE_IDLE_SECONDS, LIVE_MAX_BYTES, LIVE_SESSIONS};
        Limits {
            max_sessions: LIVE_SESSIONS.or(8).max(1) as usize,
            idle: Duration::from_secs(LIVE_IDLE_SECONDS.or(3600)),
            max_bytes: LIVE_MAX_BYTES.or(0),
            autosave: Duration::from_secs(LIVE_AUTOSAVE_SECONDS.or(300)),
        }
    }
}

/// The limits in force.
pub fn limits() -> Limits {
    registry().lock().unwrap().limits
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Building,
    Running,
    Idle,
    Failed,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Building => "building",
            State::Running => "running",
            State::Idle => "idle",
            State::Failed => "failed",
        }
    }

    fn busy(self) -> bool {
        matches!(self, State::Building | State::Running)
    }
}

struct Status {
    state: State,
    /// Counts the changes made to the hand: a caller that remembers it can tell whether the
    /// session is still the hand it knows.
    revision: u64,
    iterations: usize,
    progress: Option<Value>,
    /// How the last steps went.
    last: Option<Value>,
    error: Option<Told>,
    bytes: usize,
    used: Instant,
    /// What only a Monte Carlo session has.
    mc: Option<mc::McStatus>,
}

impl Status {
    /// Why the session failed, to be returned as an error.
    fn said(&self) -> String {
        self.error.as_ref().map(Told::again).unwrap_or_default()
    }

    fn new(mc: Option<mc::McStatus>) -> Status {
        Status { state: State::Building, revision: 0, iterations: 0, progress: None, last: None, error: None, bytes: 0, used: Instant::now(), mc }
    }

    /// Calculating, or read by an operation: such a session takes no changes and is not dropped.
    fn busy(&self) -> bool {
        self.state.busy() || self.mc.as_ref().is_some_and(|mc| mc.readers > 0)
    }
}

struct Shared {
    status: Mutex<Status>,
    /// Told whenever the session stops being busy.
    settled: Condvar,
    cancel: Arc<AtomicBool>,
    /// The session was closed by its owner: a Monte Carlo hand is not written to its working file.
    discard: AtomicBool,
    /// The amounts of the hand that were rounded ([`super::rounding_warnings`]): every result says so, as `nash` does.
    rounded: Vec<Warning>,
    started: SystemTime,
    /// What it was made with.
    asked: OnceLock<Question>,
}

impl Shared {
    fn new(mc: Option<mc::McStatus>, rounded: Vec<Warning>) -> Arc<Shared> {
        Arc::new(Shared { status: Mutex::new(Status::new(mc)), settled: Condvar::new(), cancel: Arc::default(), discard: AtomicBool::new(false), rounded, started: SystemTime::now(), asked: OnceLock::new() })
    }

    /// The hand as it is shown, with the warnings about rounded amounts.
    fn said(&self, mut shown: Shown) -> Value {
        super::say_warnings(&self.rounded, &mut shown.result, &mut shown.text);
        json!(shown)
    }
}

/// What a session shows of its hand: the answer `nash` or `load` gives of it, and where the session stood then (a run's answer has no such part).
#[derive(Serialize)]
struct Shown {
    result: Value,
    text: String,
    #[serde(flatten)]
    at: Option<At>,
    /// It has the hand's strategies; false: only the warnings of a run on a branch.
    #[serde(skip)]
    of_the_hand: bool,
}

#[derive(Serialize)]
struct At {
    state: &'static str,
    revision: u64,
    iterations: usize,
    progress: Option<Value>,
}

impl At {
    fn of(status: &Status) -> At {
        At { state: status.state.name(), revision: status.revision, iterations: status.iterations, progress: status.progress.clone() }
    }
}

impl From<Output> for Shown {
    fn from(o: Output) -> Shown {
        Shown { result: o.json, text: o.text, at: None, of_the_hand: true }
    }
}

enum Command {
    Steps(Vec<session::Step>),
    Report(Option<ReportArgs>, Sender<Result<Shown, String>>),
    /// Writes the hand to a `.theta` file, also in the middle of a run.
    Save(String, Sender<Result<Value, String>>),
    Mc(mc::McCommand),
}

/// Where a hand of the enumerated engine comes from: the arguments of `nash`, or its file.
enum Source {
    Nash(Value),
    File(String),
}

/// [`save`] of a hand of the enumerated engine.
fn save_enumerated(shared: &Arc<Shared>, commands: &Sender<Command>, path: Option<String>) -> Result<Value, Error> {
    let path = path.ok_or_else(|| Error::Rejected("path: the .theta file to write".into()))?;
    let (reply, answer) = channel();
    commands.send(Command::Save(path, reply)).map_err(|_| Error::Unknown)?;
    match answer.recv() {
        Ok(outcome) => outcome.map_err(Error::Rejected),
        Err(_) => Err(match &*shared.status.lock().unwrap() {
            status if status.state == State::Failed => Error::Failed(status.said()),
            _ => Error::Unknown,
        }),
    }
}

struct Session {
    shared: Arc<Shared>,
    commands: Sender<Command>,
    /// The hand of a Monte Carlo session, for the operations that read it.
    hand: Option<mc::HandCell>,
}

struct Registry {
    sessions: HashMap<String, Session>,
    limits: Limits,
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        theta_runtime::registry::manage(&Managed);
        Mutex::new(Registry { sessions: HashMap::new(), limits: Limits::from_environment() })
    })
}

/// The live sessions as the resource manager lists them (`theta_runtime::registry::report`, `nash.live`):
/// they keep their own limits (`THETA_LIVE_*`, above), since a session's thread and channels go with it.
struct Managed;

impl theta_runtime::registry::Managed for Managed {
    fn stats(&self) -> theta_runtime::registry::Stats {
        let r = registry().lock().unwrap();
        theta_runtime::registry::Stats {
            name: "nash.live",
            entries: r.sessions.len(),
            resident_bytes: r.sessions.values().map(|s| s.shared.status.lock().unwrap().bytes as u64).sum(),
            limits: theta_runtime::registry::Limits { max_entries: r.limits.max_sessions, max_bytes: r.limits.max_bytes, idle: Some(r.limits.idle) },
            dropped: 0,
            expired: 0,
            spilled: 0,
        }
    }

    fn sweep(&self) {
        registry().lock().unwrap().sweep();
    }
}

/// Sets the limits and returns those before.
pub fn set_limits(limits: Limits) -> Limits {
    let mut registry = registry().lock().unwrap();
    std::mem::replace(&mut registry.limits, Limits { max_sessions: limits.max_sessions.max(1), ..limits })
}

impl Registry {
    /// Forgets the sessions nobody asked about for too long. One that is calculating stays.
    fn sweep(&mut self) {
        let idle = self.limits.idle;
        self.sessions.retain(|_, session| {
            let status = session.shared.status.lock().unwrap();
            status.busy() || status.used.elapsed() < idle
        });
    }

    /// Drops the sessions unused for longest until the trees fit into `max_bytes`; never one
    /// that is calculating, nor `keep`.
    fn fit_memory(&mut self, keep: &str) {
        if self.limits.max_bytes == 0 {
            return;
        }
        loop {
            let total: u64 = self.sessions.values().map(|s| s.shared.status.lock().unwrap().bytes as u64).sum();
            if total <= self.limits.max_bytes {
                return;
            }
            let oldest = self
                .sessions
                .iter()
                .filter(|(id, _)| id.as_str() != keep)
                .filter_map(|(id, session)| {
                    let status = session.shared.status.lock().unwrap();
                    (!status.busy()).then(|| (status.used, id.clone()))
                })
                .min();
            match oldest {
                Some((_, id)) => self.sessions.remove(&id),
                None => return,
            };
        }
    }

    /// Makes room for one more: the session unused for longest goes, never one that is calculating.
    fn make_room(&mut self) -> Result<(), String> {
        while self.sessions.len() >= self.limits.max_sessions {
            let oldest = self
                .sessions
                .iter()
                .filter_map(|(id, session)| {
                    let status = session.shared.status.lock().unwrap();
                    (!status.busy()).then(|| (status.used, id.clone()))
                })
                .min();
            match oldest {
                Some((_, id)) => self.sessions.remove(&id),
                None => return Err(format!("{} live sessions are calculating, which is as many as this server keeps", self.sessions.len())),
            };
        }
        Ok(())
    }
}

/// The session's shared state and the way to its thread; marks it as used.
fn find(id: &str) -> Result<(Arc<Shared>, Sender<Command>), Error> {
    find_session(id).map(|(shared, commands, _)| (shared, commands))
}

/// [`find`], with the hand of a Monte Carlo session.
fn find_session(id: &str) -> Result<(Arc<Shared>, Sender<Command>, Option<mc::HandCell>), Error> {
    let mut registry = registry().lock().unwrap();
    registry.sweep();
    let session = registry.sessions.get(id).ok_or(Error::Unknown)?;
    session.shared.status.lock().unwrap().used = Instant::now();
    Ok((session.shared.clone(), session.commands.clone(), session.hand.clone()))
}

/// Puts a new session into the registry, making room for it, and starts its thread.
fn register(shared: Arc<Shared>, hand: Option<mc::HandCell>, work: impl FnOnce(String, Receiver<Command>) + Send + 'static) -> Result<String, String> {
    if stop::closing() {
        return Err(stop::CLOSING_MESSAGE.into());
    }
    let (commands, inbox) = channel();
    let id = new_id();
    let mut registry = registry().lock().unwrap();
    registry.sweep();
    registry.make_room()?;
    let thread_id = id.clone();
    // The session keeps the thread budget of the call that started it.
    let threads = theta_preflop::resources::budget();
    std::thread::Builder::new()
        .name(format!("theta-live-{id}"))
        .spawn(move || theta_preflop::resources::with_threads(threads, || work(thread_id, inbox)))
        .map_err(|e| format!("cannot start a thread: {e}"))?;
    registry.sessions.insert(id.clone(), Session { shared, commands, hand });
    Ok(id)
}

fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Keyed at random by the standard library; ids are not reused after a restart of the server.
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    hasher.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    format!("{:016x}", hasher.finish())
}

/// Names a file a session is read from.
const PATH: &str = "path";

/// Starts a session from the arguments of `nash` (enumerated engine; `iterations` is the first
/// run, `steps` are done after it) and returns its id. The work is done on a thread of the
/// session: [`status`] is `"building"`, then `"running"`, then `"idle"`, or `"failed"` with the
/// reason if the tree could not be built.
///
/// With `"path"` (a complete save), or `"engine": "monte_carlo"` and the arguments of `nash`,
/// the session holds a hand of the Monte Carlo engine instead ([`mc`]).
pub fn create(args: &Value) -> Result<String, String> {
    let operation = if args.get(PATH).is_some() { "load" } else { "nash" };
    let id = start(&*door::enter(operation, args)?)?;
    if let Ok((shared, _)) = find(&id) {
        let _ = shared.asked.set(Question { operation: operation.into(), arguments: args.clone() });
    }
    Ok(id)
}

/// [`create`], of arguments that went through the door.
fn start(args: &Value) -> Result<String, theta_runtime::error::Error> {
    // A study mode (theta_study::mode): Fast's iterations where none are given; the result says how accurate it is.
    let mode = theta_study::mode::Mode::of_call("nash", args)?;
    // Which kind of session: the arguments are read whole by whoever builds it.
    #[derive(serde::Deserialize)]
    struct Kind {
        path: Option<String>,
        engine: Option<String>,
        save: Option<Value>,
    }
    let Kind { path, engine, save } = crate::parse(args)?;
    let monte_carlo = path.is_some() || engine.as_deref() == Some("monte_carlo");
    // (Said once the session is there: what is wrong with the arguments, its own reader says.)
    let stops = theta_study::mode::DefaultStops::of(args);
    let args = &match mode {
        Some(theta_study::mode::Mode::Fast) if !monte_carlo => {
            theta_study::mode::fast_args("nash", args)?
        }
        _ => theta_study::mode::default_args(args),
    };
    let id = if let Some(path) = path.filter(|p| exact::is_one(p)) {
        // A solved hand of the enumerated engine: there at once, and it goes on where it stopped.
        if let Some(key) = args.as_object().into_iter().flatten().map(|(k, _)| k).find(|k| *k != PATH) {
            return Err(theta_runtime::err!("{key}: a session read from a file of the enumerated engine takes its path only"));
        }
        let rounded = theta_hrc::files::settings_of_file(&path).map(|s| exact::rounded(&s)).unwrap_or_default();
        let shared = Shared::new(None, rounded);
        let (source, thread_shared) = (Source::File(path), shared.clone());
        register(shared, None, move |_, inbox| Worker::run(source, thread_shared, inbox))?
    } else if monte_carlo {
        mc::create(args)?
    } else {
        if save.is_some() {
            return Err("save: the session keeps the hand; /save writes it to a file".into());
        }
        let parsed: NashArgs = crate::parse(args)?;
        let shared = Shared::new(None, super::rounding_warnings(&parsed));
        let (source, thread_shared) = (Source::Nash(args.clone()), shared.clone());
        register(shared, None, move |_, inbox| Worker::run(source, thread_shared, inbox))?
    };
    if let Some(m) = mode {
        modes().lock().unwrap().insert(id.clone(), (m, stops?));
    }
    Ok(id)
}

/// The study mode a session was created with, and where Default would stop its call (for the result's `accuracy`).
type Asked = (theta_study::mode::Mode, theta_study::mode::DefaultStops);

fn modes() -> &'static Mutex<HashMap<String, Asked>> {
    static MODES: OnceLock<Mutex<HashMap<String, Asked>>> = OnceLock::new();
    MODES.get_or_init(Default::default)
}

/// Adds `mode` and `accuracy` to the hand a session shows, as `nash` has them, when it was created with a mode.
fn describe_mode(id: &str, mut shown: Shown) -> Result<Shown, Error> {
    let mode = modes().lock().unwrap().get(id).cloned();
    if let Some((mode, stops)) = mode.filter(|_| shown.of_the_hand) {
        theta_study::mode::describe("nash", mode, theta_study::mode::Source::Asked, &stops, &mut shown.result, &mut shown.text).map_err(Error::Failed)?;
    }
    Ok(shown)
}

fn status_json(id: &str, status: &Status) -> Value {
    let mut value = json!({
        "session": id,
        "engine": if status.mc.is_some() { "monte_carlo" } else { "enumerated" },
        "state": status.state.name(),
        "revision": status.revision,
        "iterations": status.iterations,
        "progress": status.progress,
        "last": status.last,
        "error": null,
        "bytes": status.bytes,
        "idle_ms": status.used.elapsed().as_millis() as u64,
    });
    if let Some(told) = &status.error {
        told.join(&mut value);
    }
    if let Some(mc) = &status.mc {
        mc.describe(&mut value);
    }
    value
}

/// Where a session stands: `{"session", "state": "building" | "running" | "idle" | "failed",
/// "revision", "iterations", "progress", "last", "error", "bytes", "idle_ms"}`. `progress` is
/// that of the latest run of iterations, as a job of `nash` reports it; `last` says how the
/// latest steps went: `{"applied", "of", "cancelled", "partial", "error"}` (`applied` steps were
/// done, of the cancelled one `partial` iterations). `None` for an unknown session.
pub fn status(id: &str) -> Option<Value> {
    let (shared, _) = find(id).ok()?;
    let status = shared.status.lock().unwrap();
    Some(status_json(id, &status))
}

/// [`status`] once the session is neither building nor running.
pub fn wait(id: &str) -> Option<Value> {
    let (shared, _) = find(id).ok()?;
    let mut status = shared.status.lock().unwrap();
    while status.state.busy() {
        status = shared.settled.wait(status).unwrap();
    }
    status.used = Instant::now();
    Some(status_json(id, &status))
}

/// Checks the `view` of a result (as [`result`] takes it) without asking a session for anything,
/// so that a request can be refused before it changes the hand.
pub fn check_view(view: &Value) -> Result<(), Error> {
    view_of(view).map(drop)
}

fn view_of(view: &Value) -> Result<ReportArgs, Error> {
    of_nash(view)
}

/// Some of `nash`'s arguments, through its door.
fn of_nash<T: serde::de::DeserializeOwned>(given: &Value) -> Result<T, Error> {
    let given = door::enter("nash", given).map_err(|e| Error::Rejected(e.into()))?;
    crate::parse(&given).map_err(Error::Rejected)
}

/// Does steps (as `steps` of `nash`) to the hand as it is. Returns at once; the session is
/// `"running"` until they are done and its `last` then says how it went. Steps without an
/// `iterate` among them are done together or, if one is refused, not at all; with one they are
/// done in order up to the first that is refused or cancelled.
pub fn apply(id: &str, steps: &Value) -> Result<(), Error> {
    #[derive(serde::Deserialize)]
    struct Steps {
        steps: Vec<session::Step>,
    }
    let Steps { steps } = of_nash(&json!({"steps": steps}))?;
    let (shared, commands) = find(id)?;
    {
        let mut status = shared.status.lock().unwrap();
        if status.mc.is_some() {
            return Err(Error::Rejected("a Monte Carlo session takes runs with the arguments of load (/run), not steps alone".into()));
        }
        match status.state {
            State::Building | State::Running => return Err(Error::Busy),
            State::Failed => return Err(Error::Failed(status.said())),
            State::Idle => {}
        }
        status.state = State::Running;
        status.progress = None;
        status.last = None;
        shared.cancel.store(false, Ordering::Relaxed);
    }
    commands.send(Command::Steps(steps)).map_err(|_| Error::Unknown)
}

/// What `nash` returns for the hand as it is: `{"result", "text"}` and, as of the same moment,
/// `"state"`, `"revision"`, `"iterations"` and `"progress"`. `view` holds the arguments of
/// `nash` that say what to show (`detail`, `display`, `plots`, `full`, `export`, `pio_export`,
/// `json_export`); without it, those the session was created with. During a run this is the
/// hand between two iterations; while the tree is built the call waits for it.
pub fn result(id: &str, view: Option<&Value>) -> Result<Value, Error> {
    let (shared, commands, hand) = find_session(id)?;
    if hand.is_some() {
        return mc::view(&shared, &commands, view).and_then(|shown| describe_mode(id, shown)).map(|shown| shared.said(shown));
    }
    let view = view.map(view_of).transpose()?;
    let failed = || match &*shared.status.lock().unwrap() {
        status if status.state == State::Failed => Error::Failed(status.said()),
        _ => Error::Unknown,
    };
    let (reply, answer) = channel();
    commands.send(Command::Report(view, reply)).map_err(|_| failed())?;
    answer.recv().map_err(|_| failed())?.map_err(Error::Rejected).and_then(|shown| describe_mode(id, shown)).map(|shown| shared.said(shown))
}

/// Ends the run of iterations in progress; the hand keeps those done, and the steps after it
/// are left out. False for an unknown session.
pub fn cancel(id: &str) -> bool {
    match find(id) {
        Ok((shared, _)) => {
            if shared.status.lock().unwrap().state.busy() {
                shared.cancel.store(true, Ordering::Relaxed);
            }
            true
        }
        Err(_) => false,
    }
}

/// Forgets a session and frees its memory (a run in progress is stopped; a Monte Carlo hand is
/// not written to its working file). False for an unknown session.
pub fn close(id: &str) -> bool {
    modes().lock().unwrap().remove(id);
    match registry().lock().unwrap().sessions.remove(id) {
        Some(session) => {
            session.shared.discard.store(true, Ordering::Relaxed);
            session.shared.cancel.store(true, Ordering::Relaxed);
            true
        }
        None => false,
    }
}

/// The sessions there are: `{"sessions": [status, ..], "count", "bytes", "max_sessions",
/// "idle_seconds"}`; `bytes` is the memory of their trees, about.
pub fn summary() -> Value {
    let mut registry = registry().lock().unwrap();
    registry.sweep();
    let (mut sessions, mut bytes) = (Vec::new(), 0);
    for (id, session) in &registry.sessions {
        let status = session.shared.status.lock().unwrap();
        bytes += status.bytes;
        sessions.push((status.used, status_json(id, &status)));
    }
    // The last used first.
    sessions.sort_by_key(|(used, _)| std::cmp::Reverse(*used));
    let sessions: Vec<Value> = sessions.into_iter().map(|(_, s)| s).collect();
    json!({
        "count": sessions.len(),
        "bytes": bytes,
        "max_sessions": registry.limits.max_sessions,
        "idle_seconds": registry.limits.idle.as_secs(),
        "max_bytes": registry.limits.max_bytes,
        "autosave_seconds": registry.limits.autosave.as_secs(),
        "sessions": sessions,
    })
}

/// The sessions, for the list of what works here.
pub(crate) fn works() -> Vec<Work> {
    let registry = registry().lock().unwrap();
    let work = |(id, session): (&String, &Session)| {
        let shared = &session.shared;
        let status = shared.status.lock().unwrap();
        Work {
            kind: Kind::Live, id: Id::Name(id.clone()), operation: shared.asked.get().map_or("nash", |q| &q.operation).into(),
            about: shared.asked.get().and_then(|question| running::about(&question.arguments)),
            amounts: None,
            state: match status.state {
                State::Building | State::Running => running::State::Running,
                State::Idle => running::State::Idle,
                State::Failed => running::State::Failed,
            },
            stopping: status.state.busy() && shared.cancel.load(Ordering::Relaxed), started: Some(running::since_1970(shared.started)), caller_waits: false,
            progress: status.progress.clone(),
        }
    };
    registry.sessions.iter().map(work).collect()
}

/// What a session was made with. `None` for an unknown one.
pub fn arguments(id: &str) -> Option<Question> {
    registry().lock().unwrap().sessions.get(id)?.shared.asked.get().cloned()
}

/// Sessions that are building or calculating.
pub fn working() -> usize {
    registry().lock().unwrap().sessions.values().filter(|s| s.shared.status.lock().unwrap().state.busy()).count()
}

/// The thread of a session: it owns the hand and does everything to it, one thing at a time.
struct Worker {
    shared: Arc<Shared>,
    inbox: Receiver<Command>,
    /// Steps that arrived while iterations ran.
    later: VecDeque<Command>,
    /// Nobody holds the session any more.
    gone: bool,
    solver: Solver,
    seed: u64,
    factor: f64,
    trace: Vec<Value>,
    json_settings: Value,
    view: ReportArgs,
    /// What is said of the file the hand was opened from.
    info: Option<Value>,
    /// The iterations the hand's notes already have, and when those since began ([`exact::note`]).
    noted: (usize, Instant),
}

/// The engine gave up; the hand cannot be used any more.
struct Broken(String);

impl Worker {
    fn run(source: Source, shared: Arc<Shared>, inbox: Receiver<Command>) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| Worker::life(source, &shared, inbox)));
        let error = match outcome {
            Ok(Ok(())) => return,
            Ok(Err(Broken(message))) => message,
            Err(panic) => {
                let detail = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("no message");
                format!("internal error: {detail}")
            }
        };
        // The hand is gone with this thread; the session stays to say why.
        let mut status = shared.status.lock().unwrap();
        status.state = State::Failed;
        status.error = Some(error.into());
        status.bytes = 0;
        shared.settled.notify_all();
    }

    fn life(source: Source, shared: &Arc<Shared>, inbox: Receiver<Command>) -> Result<(), Broken> {
        // Whatever of the tree's construction looks at a job's cancel flag sees the session's.
        let control = crate::control::Control { cancel: shared.cancel.clone(), progress: None };
        let mut info = None;
        let prepared = crate::control::under(control, || match &source {
            Source::Nash(args) => prepare(crate::parse(args)?),
            Source::File(path) => {
                let opened = exact::open(path)?;
                info = Some(opened.info.clone());
                Ok(Prepared::Enumerated(Box::new(opened.hand()?)))
            }
        });
        let Prepared::Enumerated(hand) = prepared.map_err(Broken)? else { return Err(Broken("not a hand of the enumerated engine".into())) };
        let hand = *hand;
        let noted = (hand.solver.iterations - hand.traced, Instant::now());
        let mut worker = Worker {
            shared: shared.clone(),
            inbox,
            later: VecDeque::new(),
            gone: false,
            solver: hand.solver,
            seed: hand.seed,
            factor: hand.factor,
            trace: hand.trace,
            json_settings: hand.json_settings,
            view: hand.view,
            info,
            noted,
        };
        {
            let mut status = shared.status.lock().unwrap();
            status.state = State::Running;
            status.iterations = worker.solver.iterations;
            status.bytes = worker.solver.memory_bytes();
        }
        // A calibration in the background stops for the session's work, as it does for `nash`.
        let solving = theta_runtime::tuning::solving();
        // The first run, then the steps of the call, as `nash` does them.
        let (done, cancelled) = worker.iterate(hand.first, hand.traced, None)?;
        let mut last = if cancelled {
            json!({"applied": 0, "of": hand.steps.len(), "cancelled": true, "partial": done, "error": null})
        } else {
            worker.steps(&hand.steps)?.0
        };
        theta_runtime::warnings::say(&hand.said, &mut last);
        worker.settle(last, true);
        drop(solving);
        while !worker.gone {
            let command = match worker.later.pop_front() {
                Some(command) => command,
                None => match worker.inbox.recv() {
                    Ok(command) => command,
                    Err(_) => break,
                },
            };
            match command {
                Command::Report(view, reply) => worker.report(view, reply),
                Command::Steps(steps) => {
                    let _solving = theta_runtime::tuning::solving();
                    let (last, changed) = worker.steps(&steps)?;
                    worker.settle(last, changed);
                }
                Command::Save(path, reply) => worker.save(&path, reply),
                Command::Mc(command) => command.refuse(),
            }
        }
        Ok(())
    }

    /// The session is idle again.
    fn settle(&mut self, last: Value, changed: bool) {
        let mut status = self.shared.status.lock().unwrap();
        status.state = State::Idle;
        status.revision += u64::from(changed);
        status.iterations = self.solver.iterations;
        status.bytes = self.solver.memory_bytes();
        status.last = Some(last);
        status.used = Instant::now();
        self.shared.cancel.store(false, Ordering::Relaxed);
        self.shared.settled.notify_all();
    }

    /// Runs iterations one at a time, so that the run can be watched, looked into and stopped
    /// in between. `before` iterations of the run are already done. Returns how many it did and
    /// whether it was stopped.
    fn iterate(&mut self, count: usize, before: usize, step: Option<usize>) -> Result<(usize, bool), Broken> {
        let started = Instant::now();
        self.noted = (self.solver.iterations - before, started);
        let total = before + count;
        let mut exploit: Option<f64> = None;
        let mut measured = started;
        for done in 1..=count {
            if self.shared.cancel.load(Ordering::Relaxed) {
                self.note();
                return Ok((done - 1, true));
            }
            self.solver.iterate(1).map_err(|why| Broken(why.into()))?;
            if done == count || exploit.is_none() || measured.elapsed().as_millis() >= 300 {
                exploit = Some(max_exploit(&self.solver, self.factor).map_err(|why| Broken(why.into()))?);
                measured = Instant::now();
            }
            {
                let mut status = self.shared.status.lock().unwrap();
                status.progress = Some(enumerated_progress(step, before + done, total, started, exploit, done == count));
                status.iterations = self.solver.iterations;
            }
            self.serve();
        }
        self.note();
        Ok((count, false))
    }

    /// The iterations since the last note, with the machine, into the hand's notes for its files.
    fn note(&mut self) {
        exact::note(&mut self.solver, self.noted.0, self.noted.1.elapsed().as_secs_f64());
        self.noted = (self.solver.iterations, Instant::now());
    }

    fn save(&mut self, path: &str, reply: Sender<Result<Value, String>>) {
        if self.shared.status.lock().unwrap().state == State::Running {
            self.note();
        }
        let started = Instant::now();
        let written = exact::write(&mut self.solver, &self.json_settings, path).map(|()| {
            let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
            json!({"path": path, "viewer": false, "bytes": bytes, "ms": started.elapsed().as_millis() as u64})
        });
        let _ = reply.send(written);
    }

    /// Between two iterations: answers those who want to see the hand.
    fn serve(&mut self) {
        loop {
            match self.inbox.try_recv() {
                Ok(Command::Report(view, reply)) => self.report(view, reply),
                Ok(Command::Save(path, reply)) => self.save(&path, reply),
                Ok(Command::Mc(command)) => command.refuse(),
                Ok(steps) => self.later.push_back(steps),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.gone = true;
                    self.shared.cancel.store(true, Ordering::Relaxed);
                    return;
                }
            }
        }
    }

    fn report(&mut self, view: Option<ReportArgs>, reply: Sender<Result<Shown, String>>) {
        let view = view.as_ref().unwrap_or(&self.view);
        // A plot works on the tree and leaves it a little changed: it gets a copy.
        let output = if view.plots.is_empty() {
            super::report(&mut self.solver, view, &self.trace, &self.json_settings, false)
        } else {
            super::report(&mut self.solver.clone(), view, &self.trace, &self.json_settings, false)
        };
        let answer = output.map(|mut output| {
            if let Some(info) = &self.info {
                output.json["file_info"] = info.clone();
            }
            let status = self.shared.status.lock().unwrap();
            Shown { at: Some(At { iterations: self.solver.iterations, ..At::of(&status) }), ..output.into() }
        });
        // Nobody may be waiting any more.
        let _ = reply.send(answer);
    }

    /// Does the steps; returns how it went (the session's `last`) and whether the hand changed.
    /// [`Self::steps_inner`], with what the range parser ignored in the steps' ranges as
    /// `"range_warnings"` of the outcome (as [`crate::call`] adds them).
    fn steps(&mut self, steps: &[session::Step]) -> Result<(Value, bool), Broken> {
        let mut heard = session::Heard::default();
        let (outcome, warnings) = theta_preflop::range_warn::collect(|| self.steps_inner(steps, &mut heard));
        let (mut last, changed) = outcome?;
        theta_runtime::warnings::say(&heard.warnings, &mut last);
        if !warnings.is_empty() {
            last["range_warnings"] = warnings.iter().map(|w| json!({"range": w.range, "warning": w.message})).collect();
        }
        Ok((last, changed))
    }

    fn steps_inner(&mut self, steps: &[session::Step], heard: &mut session::Heard) -> Result<(Value, bool), Broken> {
        let of = steps.len();
        let outcome = |applied: usize, error: Option<String>| {
            let mut last = json!({"applied": applied, "of": of, "cancelled": false, "partial": null, "error": null});
            if let Some(e) = error {
                Told::from(e).join(&mut last);
            }
            last
        };
        // A step that is refused must leave the hand as it was, so such steps are done to a copy.
        if !steps.iter().any(|step| matches!(step, session::Step::Iterate(_))) {
            let mut copy = self.solver.clone();
            return Ok(match session::run_nash(steps, &mut copy, self.seed, self.factor, heard) {
                Ok(_) => {
                    self.solver = copy;
                    (outcome(of, None), of > 0)
                }
                Err(error) => (outcome(0, Some(error)), false),
            });
        }
        let mut changed = false;
        for (index, step) in steps.iter().enumerate() {
            match step {
                session::Step::Iterate(run) => {
                    heard.iterated();
                    let count = match session::begin_iterate(run, &mut self.solver, self.seed) {
                        Ok(count) => count,
                        Err(error) => return Ok((outcome(index, Some(error)), changed)),
                    };
                    changed = true;
                    let (done, cancelled) = self.iterate(count, 0, Some(index))?;
                    if cancelled {
                        return Ok((json!({"applied": index, "of": of, "cancelled": true, "partial": done, "error": null}), changed));
                    }
                }
                other => {
                    let mut copy = self.solver.clone();
                    match session::run_nash(std::slice::from_ref(other), &mut copy, self.seed, self.factor, heard) {
                        Ok(_) => self.solver = copy,
                        Err(error) => return Ok((outcome(index, Some(error)), changed)),
                    }
                    changed = true;
                }
            }
        }
        Ok((outcome(of, None), changed))
    }
}
