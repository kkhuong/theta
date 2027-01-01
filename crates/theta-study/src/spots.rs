//! The 2-way postflop sessions (moved from theta-api's `postflop.rs` in refactor phase 6, so that the study services
//! solve without a host): solve a spot, read any node, lock a node and solve again, save and load the tree, and run any
//! PioSOLVER UPI command. theta-api lists these operations and dispatches them here.
//!
//! The engine is theta-postflop's DCFR solver behind theta-pio's Pio command interpreter
//! (`engine.rs`, the only file that talks to it). A solved spot stays in memory under a
//! handle (`"pf1"`, or a name given to `postflop_solve`) until `postflop_close`, so an agent
//! or the GUI can solve once and ask many questions; `save` writes theta's `.theta` file (settings
//! and every number, theta_postflop::save) or Pio's `.cfr` file plus a `<file>.theta.json` with the
//! settings, which `postflop_load` reads back.
//!
//! Players: 0 = OOP (acts first on every street), 1 = IP. Amounts are chips. A hand's EV is
//! Pio's `calc_ev`: the chips it ends the hand with from the pot, minus the chips it puts in
//! after the start of the spot, given that the node is reached. At the root the two players'
//! game values add up to the pot.

// Play as model (player models, crate::models): every decision of one player locked to a model.
mod aim;
pub mod as_model;
/// `postflop_auto_sizing`: automatic bet and raise sizes (GTO Wizard's dynamic sizing).
pub mod auto_sizing;
/// The `bunching` argument (was theta-api's `postflop_bunching.rs`).
/// What a chip is worth: the blinds of every spot.
pub mod blinds;
pub mod bunching;
mod engine;
pub mod exploit;
pub(crate) mod faults;
use theta_runtime::amount::{is_whole, CHIPS_APART};
use theta_runtime::fault::said;
use theta_runtime::gains::Rule;
use theta_postflop::check_timing::CheckTiming;
mod head_start;
mod ladder_record;
mod leak;
/// Exploit ladders: postflop_ladder, postflop_ladders (the node-locking method in steps).
pub mod ladder;
pub mod icm;
pub mod storage;
pub(crate) mod weight;
use weight::kernel_options;
mod resolve;
mod saving;
pub mod summary;
pub(crate) use notes::in_words;
pub use opening::{load, load_cached, load_schema};
use notes::{ may_solve_on, note_run};
use saving::{check_save, native_path, save_any, save_spot};
pub use saving::{save, save_schema};
/// `allin_commit` and the cash-game caps of a call, into the engine.
pub(crate) mod action;
mod aside;
use action::Action;
use aside::{make_room, Aside};
mod caps;
pub mod min_bet;
mod contents;
pub use contents::{board_as_kept, unread};
pub use runout::sizes_of;
use contents::{Kept, Target};
mod cfr_locks;
pub mod cfr_parked;
mod cfr_tree;
mod lock;
mod notes;
mod opening;
mod pace;
#[cfg(test)]
use opening::{load_native, own};
pub use lock::{incentives, incentives_schema, lock, lock_schema, locks, locks_schema};
pub(crate) use lock::values_of_hand;
use lock::{action_index, LockArgs};
mod preset;
/// What a spot is built from, everything filled in: what a file holds.
pub mod resolved;
pub(crate) mod runout;
use caps::{allin_commit, apply_caps};
/// The settled-root check's readers on a spot (crate::settle).
mod settled;
use settled::{decision_frequencies, tracked_decisions};

pub(crate) mod run;
use run::{Estimate, GpuFailure, Info, Solved, Tree};
pub(crate) use run::Answer;
pub use run::{Run, Simplified, StoppedBy};

mod setup;
pub use setup::model_lock_bytes;
mod solving;
use solving::run_solver_loop;
mod stop_rule;
pub use stop_rule::stop_by;
use stop_rule::{fast_question, is_fast};
use setup::{configure, set_up_tree, TreeSetup};
mod upi;
pub use upi::{upi, upi_schema};

mod device;
use device::{choose_device, Device, REQUIRED};
pub use storage::{with_storage_for, After};
pub use device::{any_gpu, gpu_build_hint, gpu_copies_in_host_memory, gpu_identity, gpu_ready, gpu_unready_reason, gpu_unused_reason, solve_class, with_device_warnings, with_required_device, GpuIdentity, DEVICE_REFUSED};

use crate::worst_gain::Sides;
use crate::Output;
pub(crate) use engine::NodeKind;
use engine::{Engine, Results, NUM_COMBOS};
use theta_preflop::evunits;
use theta_preflop::grain::Grain;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use theta_runtime::registry::{self, Limits, Registry};
use std::time::Instant;
use theta_postflop::eqr as tp_eqr;

/// A solved (or loaded) spot: what its files keep of it ([`Kept`] and the engine's numbers), and what they do not, each with the reason.
struct Spot {
    /// The tree with its numbers, nodelocks, bonuses, trusted read and notes: a file has them as `theta_postflop::save` writes them.
    engine: Engine,
    /// All else a file keeps. What a spot has to remember goes in there, and nothing more has to be done for it.
    kept: Kept,

    // ---- Built from `kept.inputs` and the numbers, again on every opening.
    /// Chips in the pot at the root, the effective stack behind, the board at the root.
    pot: f64,
    stack: f64,
    /// The effective stack the tree was built with: what an all-in puts in. A new solve's is the exact stack on theta's
    /// kernel and `set_eff_stack`'s whole number with Pio's algorithms (UPI takes whole chips: a stack of 37.71 builds a
    /// tree whose all-in is 37). Every bet token is
    /// compared with this one, not with `stack`, to tell an all-in from a bet (2026-12-19: "b607" on the
    /// screen). A loaded spot has the engine's own numbers (`read_params`).
    tree_stack: f64,
    board: String,
    /// Pio's 1326 hand names, and the hand class of each ("AKs").
    hands: Vec<String>,
    classes: Vec<String>,
    /// Opened from a `.cfr` that recorded how its averages were built: the weight's exponent, 0 for a last iterate (`weight::note`).
    built: Option<u8>,
    results: Results,
    /// Solved with theta's fast DCFR kernel (`algorithm` "theta", the default) rather than one of
    /// Pio's algorithms through UPI `go`.
    fast: bool,
    /// Terminals pay a tournament model's values (general-sum): values are in payout units.
    general: bool,
    /// The tournament model of a general-sum spot built here (not one read from a file): the ICM EV units
    /// (`icm_units` of postflop_node: $EV against folding, CSTE, CSTE % of pot, TEQ) need its fold values,
    /// chips in play and prizes left.
    payoffs: Option<Arc<icm::Payoffs>>,
    /// Each player's best-response gain.
    gaps: [f64; 2],
    /// What "the pot" is worth in the game's units: the pot in chips under chip EV; under a
    /// tournament model, the $ the pot moves (half of each player's value of winning it over
    /// losing it, at the start). Exploitability is reported as a % of it.
    scale: f64,

    // ---- Of this machine and this run of the program: another's file must not bring them, and the next run has its own.
    threads: usize,
    /// The memory limit the call gave.
    memory_mb: Option<f64>,
    /// Where theta's kernel iterates (`device`).
    device: Device,
    /// Moved out of memory to this `.theta` file by the resource manager (open solves over their budget):
    /// the engine is empty until the spot is used again ([`Spot::reload`]).
    spilled: Option<Aside>,
    /// Read back in another storage than it was set aside in, for want of memory: the file with its exact numbers, kept while the spot is
    /// open, and what the answers say of it.
    exact: Option<(Aside, String)>,
    /// `upi` commands ran on the spot: its state may hold more than a `.theta` file keeps, so it stays in memory.
    upi_touched: bool,
    /// The nodelock edits to undo (`lock::Book`): of the session, as in any editor.
    nodelocks: lock::Book,
    /// A Fast-mode solve that a Default solve of the same question can continue (crate::mode, "Exact"): only while it is as that run left it.
    fast_run: Option<FastRun>,
    /// Opened by the solve cache as the answer of a solve ([`load_cached`]), not by a person from a file.
    from_cache: bool,
    /// What opening its file has to say (words of the file that its settings contradict, settings of a newer version).
    file_notes: Vec<String>,
    /// Held in another storage than its file was solved in (the file's did not fit the memory): what every answer says of it.
    storage_note: Option<String>,
    /// The last solve stopped above its target in a storage without averages (`notes::last_iterate`).
    last_iterate_note: Option<String>,
    /// Of a spot kept open under its file's name ([`spot_for`]): the file as it was read.
    file_stamp: Option<Stamp>,
    /// The full solve whose strategies alone this is: not written over while they are all there is.
    study_of: Option<std::path::PathBuf>,
    /// The run of a file solved again on opening, for the answer.
    run_on_opening: Option<Run>,
}

impl Spot {
    /// The tree in `engine` as built, chip EV on theta's kernel; the caller says what is otherwise.
    fn new(mut engine: Engine, kept: Kept, board: String, pot: f64, stack: f64) -> Result<Spot, String> {
        let hands = engine.hand_order()?;
        let classes = hands.iter().map(|h| class_of(h)).collect();
        Ok(Spot {
            engine, kept, pot, stack, tree_stack: stack, board, hands, classes, built: None, results: Results::default(), fast: true, general: false, payoffs: None, gaps: [0.0; 2], scale: pot,
            threads: 0, memory_mb: None, device: Device::default(), spilled: None, exact: None, upi_touched: false, nodelocks: Default::default(), fast_run: None, from_cache: false, file_notes: vec![],
            storage_note: None, last_iterate_note: None, file_stamp: None, study_of: None, run_on_opening: None,
        })
    }

    /// The answer is the last iterate: no averages are kept.
    fn last_iterate(&self) -> bool {
        self.fast && self.engine.last_iterate()
    }
}

/// What a Default solve needs to continue a Fast solve as if it had run from the start: where the Fast
/// solve stopped in the chunk schedule, and the tree and estimate it reported.
#[derive(Clone)]
struct FastRun {
    /// The spec without the mode's own settings (mode, accuracy, time_limit), as a Default call's would be.
    question: Value,
    /// The game as the Fast solve left it (theta-postflop `Game::state_fingerprint`): a nodelock, a player model,
    /// trust, more iterations or anything else since then makes it another game.
    state: u64,
    done: u64,
    tree: Tree,
    estimate: Option<Estimate>,
    /// `run.bunching`: how the folded players counted, and what it warns of.
    bunching: Option<bunching::argument::Used>,
}

/// The node readers: a fast-kernel spot reads theta-postflop's `Game` (works on the
/// suit-isomorphic tree as it is), any other spot UPI's commands (`show_node`, `show_children`,
/// `show_strategy`, `show_range`, `calc_ev`, `calc_eq_node`).
impl Spot {
    fn node(&mut self, path: &str) -> Result<NodeKind, String> {
        let Spot { engine, pot, board, .. } = self;
        if self.fast {
            engine.game_node(path, *pot, board)
        } else {
            engine.node(path, *pot, board)
        }
    }

    fn children(&mut self, path: &str) -> Result<Vec<String>, String> {
        if self.fast {
            self.engine.game_children(path)
        } else {
            self.engine.children(path)
        }
    }

    fn strategy(&mut self, path: &str) -> Result<Vec<Vec<f64>>, String> {
        if self.fast {
            self.engine.game_strategy(path)
        } else {
            self.engine.rows(&format!("show_strategy {path}"))
        }
    }

    fn range(&mut self, who: usize, path: &str) -> Result<Vec<Vec<f64>>, String> {
        if self.fast {
            self.engine.game_range(who, path).map(|r| vec![r])
        } else {
            self.engine.rows(&format!("show_range {} {path}", if who == 0 { "OOP" } else { "IP" }))
        }
    }

    /// `calc_ev`: chip EV per hand and its matchup weight.
    fn chip_ev(&mut self, who: usize, path: &str) -> Result<Vec<Vec<f64>>, String> {
        if self.fast {
            self.engine.game_ev(who, path)
        } else {
            self.engine.rows(&format!("calc_ev {} {path}", if who == 0 { "OOP" } else { "IP" }))
        }
    }

    fn equity(&mut self, who: usize, path: &str) -> Result<Vec<Vec<f64>>, String> {
        if self.fast {
            self.engine.game_equity(who, path)
        } else {
            self.engine.rows(&format!("calc_eq_node {} {path}", if who == 0 { "OOP" } else { "IP" }))
        }
    }
}

type Spots = Registry<String, Arc<Mutex<Spot>>>;

/// The open spots (the resource manager's registry `postflop.spots`), under a memory budget:
/// `THETA_OPEN_SOLVES_MB`, else the tuning file's `limits.open_solves_mb`, else a quarter of this machine's
/// memory (at least 1 GB). Over it, the spots used longest ago that nobody is using are written to a `.theta`
/// file in theta's cache directory (`spill/`) and their memory freed; one is read back when it is used again,
/// with the same numbers (`.theta` keeps every regret and strategy sum, f32, and the locks). A spot that
/// cannot go through a `.theta` file (Pio's algorithms, a `.cfr` without settings, the GPU or `upi`
/// state) stays in memory. Spots are never dropped: only `postflop_close` closes them.
fn spots() -> &'static Spots {
    static SPOTS: OnceLock<&'static Spots> = OnceLock::new();
    SPOTS.get_or_init(|| {
        let mb = registry::setting(&theta_runtime::environment::OPEN_SOLVES_MB, registry::memory_share_mb(0.25, 1024));
        Registry::spilling("postflop.spots", Limits { max_bytes: mb << 20, ..Default::default() }).in_use(|s| Arc::strong_count(s) > 1).global()
    })
}

fn new_handle() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    loop {
        let h = format!("pf{}{}", NEXT.fetch_add(1, Ordering::Relaxed), theta_runtime::run_id::end());
        if !spots().contains(h.as_str()) {
            return h;
        }
    }
}

fn register(handle: Option<String>, spot: Spot) -> String {
    let handle = handle.filter(|h| !h.trim().is_empty()).unwrap_or_else(new_handle);
    let bytes = spot.resident_bytes();
    // The handle's old spot is gone, and the player model on it.
    as_model::forget(&handle);
    spots().insert(handle.clone(), Arc::new(Mutex::new(spot)), bytes);
    make_room(Some(&handle));
    handle
}

fn open_handles() -> Vec<String> {
    let mut v: Vec<String> = spots().keys();
    v.sort();
    v
}

fn get(handle: &str) -> Result<Arc<Mutex<Spot>>, String> {
    let found = spots().get(handle);
    if let Some(spot) = &found {
        // A spilled spot is read back once the others have made room for it.
        // (A call that broke off inside Theta leaves the spot half changed: no later one goes on from that.)
        let mut s = spot.lock().map_err(|_| theta_runtime::fault::said::spot_gone().text(format!("an earlier call on the spot \"{handle}\" broke off with an error inside Theta: solve it again, or open its saved file")))?;
        if let Some(bytes) = s.spilled.as_ref().map(|a| a.bytes) {
            spots().set_bytes(handle, bytes);
            make_room(Some(handle));
            let read = s.reload();
            spots().set_bytes(handle, s.resident_bytes());
            read?;
        }
    }
    found.ok_or_else(|| {
        let open = open_handles();
        said::spot_gone().text(format!(
            "no postflop spot \"{handle}\" is open in this program{}. A spot is open in the program that solved it until that ends: give its saved file, or ask the server that has it",
            if open.is_empty() { String::new() } else { format!(" (open: {})", open.join(", ")) }
        ))
    })
}

/// What tells one writing of a file from the next: its length, its time and, where the system has them, its number (a file is written beside the
/// old one and takes its place). With it the settings beside a `.cfr`.
type Stamp = [Option<(u64, std::time::SystemTime, u64)>; 2];

fn stamp(path: &str) -> Option<Stamp> {
    let of = |p: &str| {
        let m = std::fs::metadata(p).ok()?;
        #[cfg(unix)]
        let number = std::os::unix::fs::MetadataExt::ino(&m);
        #[cfg(not(unix))]
        let number = 0;
        Some((m.len(), m.modified().ok()?, number))
    };
    of(path).map(|s| [Some(s), of(&sidecar(path))])
}

/// The spot of `handle`, or the tree loaded from `file` (kept open under the file's name).
fn spot_for(handle: &Option<String>, file: &Option<String>) -> Result<(String, Arc<Mutex<Spot>>), String> {
    match (handle, file) {
        (Some(h), _) => Ok((h.clone(), get(h)?)),
        (None, Some(f)) => {
            cfr_parked::opens(f)?;
            let key = format!("file:{f}");
            let now = stamp(f);
            let mut again = None;
            if let Ok(s) = get(&key) {
                // (A file that is gone, or cannot be looked at: the spot as it was opened.)
                let was = s.lock().unwrap().file_stamp;
                if now.is_none() || was == now {
                    return Ok((key, s));
                }
                again = Some("the file was written again since it was opened: read again".to_string());
            }
            let mut spot = load_spot(f, false, false, None)?;
            spot.file_stamp = now;
            spot.file_notes.extend(again);
            let model = spot.kept.model.clone();
            register(Some(key.clone()), spot);
            as_model::opened(&key, model.as_ref());
            Ok((key.clone(), get(&key)?))
        }
        (None, None) => Err("give the handle of a solved spot (from postflop_solve) or a saved file".into()),
    }
}

// ---------------------------------------------------------------- file guard (server confinement)

/// Checks (and may rewrite) a path a UPI command names; set by a server that is confined to a
/// directory, so that `upi` cannot read or write outside it.
pub type PathGuard = fn(&str) -> Result<std::path::PathBuf, String>;
static GUARD: OnceLock<PathGuard> = OnceLock::new();

pub fn set_path_guard(guard: PathGuard) {
    let _ = GUARD.set(guard);
}

// ---------------------------------------------------------------- hands and classes

const RANKS: &str = "23456789TJQKA";

fn rank_of(c: char) -> usize {
    RANKS.find(c.to_ascii_uppercase()).unwrap_or(0)
}

/// "AhKh" -> "AKs", "7d7c" -> "77", "Kd9c" -> "K9o".
pub(crate) fn class_of(hand: &str) -> String {
    let c: Vec<char> = hand.chars().collect();
    if c.len() != 4 {
        return hand.to_string();
    }
    let (r1, s1, r2, s2) = (c[0].to_ascii_uppercase(), c[1], c[2].to_ascii_uppercase(), c[3]);
    let (hi, lo) = if rank_of(r1) >= rank_of(r2) { (r1, r2) } else { (r2, r1) };
    if hi == lo {
        format!("{hi}{lo}")
    } else if s1 == s2 {
        format!("{hi}{lo}s")
    } else {
        format!("{hi}{lo}o")
    }
}

/// The hands of a class "AKs", "AKo", "QQ" or "AK" (suited and offsuit); empty if it is none.
fn class_members(classes: &[String], key: &str) -> Vec<usize> {
    let c: Vec<char> = key.chars().collect();
    if !(2..=3).contains(&c.len()) || !c[..2].iter().all(|ch| RANKS.contains(ch.to_ascii_uppercase())) {
        return vec![];
    }
    let (a, b) = (c[0].to_ascii_uppercase(), c[1].to_ascii_uppercase());
    let (hi, lo) = if rank_of(a) >= rank_of(b) { (a, b) } else { (b, a) };
    let base = format!("{hi}{lo}");
    let wanted: Vec<String> = match c.get(2).map(|s| s.to_ascii_lowercase()) {
        None if hi == lo => vec![base],
        None => vec![format!("{base}s"), format!("{base}o")],
        Some(s @ ('s' | 'o')) if hi != lo => vec![format!("{base}{s}")],
        _ => return vec![],
    };
    (0..classes.len()).filter(|&i| wanted.contains(&classes[i])).collect()
}

/// The 169 classes in grid order: rows and columns A..2, suited above the diagonal.
pub fn grid_classes() -> Vec<String> {
    let r: Vec<char> = RANKS.chars().rev().collect();
    let mut out = Vec::with_capacity(169);
    for i in 0..13 {
        for j in 0..13 {
            out.push(if i == j {
                format!("{}{}", r[i], r[j])
            } else if i < j {
                format!("{}{}s", r[i], r[j])
            } else {
                format!("{}{}o", r[j], r[i])
            });
        }
    }
    out
}

/// Refuses a range [`set_range`] could not read.
fn check_range(range: &Value) -> Result<(), String> {
    match range {
        // (Either notation.)
        Value::String(t) => theta_postflop::range::Range::parse(t).map(drop).or_else(|e| {
            let read = theta_preflop::range::parse_range(t).filter(|_| theta_preflop::range_warn::unread(t).is_none());
            if read.is_some_and(|r| r.iter().any(|w| *w > 0.0)) { Ok(()) } else { Err(e) }
        }),
        _ => match the_one(range) {
            Some(("gtow", v)) => theta_runtime::words::part::<crate::gtow::Source>(v).map(drop).map_err(String::from),
            Some(("combos", v)) => theta_runtime::words::part::<Vec<f64>>(v).map(drop).map_err(String::from),
            _ => Err("a string, {\"gtow\": {..}} or {\"combos\": [1326 weights]}".into()),
        },
    }
}

/// The name and the value of an object that has one.
fn the_one(v: &Value) -> Option<(&str, &Value)> {
    v.as_object().filter(|m| m.len() == 1)?.iter().next().map(|(k, v)| (k.as_str(), v))
}

/// Sets a player's range: Pio syntax ("AA,KK:0.5,AhKh", or 1326 weights) first, then HRC's
/// notation ("22+, A2s+, KTo+, 76s:0.5", [50]...[/50] blocks) through theta-preflop's parser.
/// A range as postflop_solve takes it: text, or `{"gtow": {...}}` (GTO Wizard: text, combos or a
/// saved tree), or `{"combos": [1326 weights]}` in theta's (= Pio's) combo order.
fn set_range(e: &mut Engine, who: &str, range: &Value) -> Result<(), String> {
    if let Value::String(t) = range {
        return set_range_text(e, who, t);
    }
    let weights: Option<Vec<f64>> = match the_one(range) {
        Some(("gtow", v)) => {
            let src: crate::gtow::Source = theta_runtime::objects::held(v).map_err(|err| format!("{who} range gtow: {err}"))?;
            Some(crate::gtow::weights(&src)?)
        }
        Some(("combos", v)) => {
            Some(serde_json::from_value(v.clone()).map_err(|err| format!("{who} range combos: {err}"))?)
        }
        _ => None,
    };
    let w = weights.ok_or_else(|| format!("the {who} range: a string, {{\"gtow\": {{..}}}} or {{\"combos\": [1326 weights]}}"))?;
    if w.len() != NUM_COMBOS || w.iter().any(|x| !(x.is_finite() && *x >= 0.0)) {
        return Err(format!("the {who} range: 1326 weights, each at least 0"));
    }
    // theta-preflop's combo order (cards rank * 4 + suit, suits c d h s) is Pio's, which set_range takes.
    let numbers: Vec<String> = w.iter().map(|x| format!("{x}")).collect();
    e.cmd(&format!("set_range {who} {}", numbers.join(" "))).map(|_| ())
}

fn set_range_text(e: &mut Engine, who: &str, text: &str) -> Result<(), String> {
    let t = text.trim();
    if t.is_empty() {
        return Err(said::range_empty(who, faults::range_field(who)).text(format!("the {who} range is empty")));
    }
    let pio = e.cmd(&format!("set_range {who} {}", t.replace('\n', " ")));
    if pio.is_ok() {
        return Ok(());
    }
    // A part neither notation reads is a typo: solving without it would answer another question.
    if let Some(part) = theta_preflop::range_warn::unread(t) {
        return Err(faults::range_text(who, t, &part, &pio.unwrap_err()));
    }
    if let Some(r) = theta_preflop::range::parse_range(t) {
        let terms: Vec<String> = (0..theta_preflop::hands::NUM_CLASSES)
            .filter(|&c| r[c] > 0.0)
            .map(|c| {
                let w = r[c].min(1.0);
                if (w - 1.0).abs() < 1e-7 {
                    theta_preflop::hands::class_name(c)
                } else {
                    format!("{}:{}", theta_preflop::hands::class_name(c), w)
                }
            })
            .collect();
        if terms.is_empty() {
            return Err(said::range_text(who, faults::range_field(who), t).text(format!("the {who} range \"{t}\" has no hands")));
        }
        return e.cmd(&format!("set_range {who} {}", terms.join(","))).map(|_| ());
    }
    Err(faults::range_text(who, t, t, &pio.unwrap_err()))
}

// ---------------------------------------------------------------- bet sizes

const STREETS: [&str; 3] = ["flop", "turn", "river"];

/// "33,75,a" or [33, 75, "a"] as Pio's size tokens.
fn size_tokens(v: &Value, what: &str) -> Result<Vec<String>, String> {
    let items: Vec<String> = match v {
        Value::String(s) => s.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
        Value::Array(a) => a
            .iter()
            .map(|x| match x {
                Value::Number(n) => Ok(n.to_string()),
                Value::String(s) => Ok(s.trim().to_string()),
                _ => Err(format!("{what}: sizes are numbers or \"a\"")),
            })
            .collect::<Result<_, _>>()?,
        Value::Number(n) => vec![n.to_string()],
        Value::Null => vec![],
        _ => return Err(format!("{what}: sizes are a string like \"33,75,a\" or an array")),
    };
    items
        .into_iter()
        .map(|s| {
            let l = s.to_ascii_lowercase();
            if matches!(l.as_str(), "a" | "allin" | "all-in" | "all in" | "jam") {
                return Ok("a".to_string());
            }
            let n = l.trim_end_matches('%');
            match n.parse::<f64>() {
                Ok(x) if x > 0.0 && x.is_finite() => Ok(n.to_string()),
                _ => Err(faults::bet_size(what, &s)),
            }
        })
        .collect()
}

/// A raise list given by raise level: "33,55 | a" (levels split by `|`) or `[[33, 55], ["a"]]` (an array of
/// lists; a level may also be a string like "33,55"). Level 1 is the first raise, level 2 the re-raise, ...; the
/// last level repeats. None for a plain list (one list for every level).
pub fn raise_levels(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::String(s) if s.contains('|') => Some(s.split('|').map(|l| json!(l.trim())).collect()),
        Value::Array(a) if a.iter().any(Value::is_array) => Some(
            a.iter()
                .map(|l| match l {
                    Value::Array(_) => l.clone(),
                    other => json!([other.clone()]),
                })
                .collect(),
        ),
        _ => None,
    }
}

/// `set_bet_sizes` lines for the streets still to come. Player-specific settings
/// (`bets.oop.flop.bet`) win over street ones (`bets.flop.bet`), which win over the defaults.
fn bet_commands(bets: &Option<Value>, board_cards: usize) -> Result<Vec<String>, String> {
    let empty = json!({});
    let bets = bets.as_ref().unwrap_or(&empty);
    let Some(top) = bets.as_object() else { return Err("bets: an object".into()) };
    for k in top.keys() {
        if !matches!(k.as_str(), "oop" | "ip" | "flop" | "turn" | "river") {
            return Err(format!("bets: unknown key \"{k}\" (oop, ip, flop, turn, river)"));
        }
    }
    let first = board_cards - 3;
    let mut out = Vec::new();
    for player in ["oop", "ip"] {
        for street in &STREETS[first..] {
            for kind in ["bet", "raise", "donk"] {
                if kind == "donk" && player == "ip" {
                    continue;
                }
                let pick = |v: Option<&Value>| -> Result<Option<Value>, String> {
                    match v {
                        None => Ok(None),
                        Some(Value::Object(m)) => {
                            for k in m.keys() {
                                if !matches!(k.as_str(), "bet" | "raise" | "donk") {
                                    return Err(format!("bets: unknown kind \"{k}\" (bet, raise, donk)"));
                                }
                            }
                            Ok(m.get(kind).cloned())
                        }
                        // A street given as sizes alone: its bets.
                        Some(other) if kind == "bet" => Ok(Some(other.clone())),
                        Some(_) => Ok(None),
                    }
                };
                let chosen = match pick(bets.get(player).and_then(|p| p.get(*street)))? {
                    Some(v) => Some(v),
                    None => pick(bets.get(*street))?,
                };
                let chosen = match (chosen, kind) {
                    (Some(v), _) => v,
                    (None, "bet") => json!(crate::defaults::now().bet),
                    (None, "raise") => json!(crate::defaults::now().raise),
                    (None, _) => continue,
                };
                // Raises by level: `raise` is level 1, then raise2, raise3, ... (the last repeats).
                if let Some(levels) = raise_levels(&chosen).filter(|_| kind == "raise") {
                    if levels.len() > 16 {
                        return Err(format!("bets {player} {street} raise: at most 16 raise levels"));
                    }
                    for (i, level) in levels.iter().enumerate() {
                        let toks = size_tokens(level, &format!("bets {player} {street} raise level {}", i + 1))?;
                        let k = if i == 0 { "raise".to_string() } else { format!("raise{}", i + 1) };
                        out.push(format!("set_bet_sizes {player},{street},{k},{}", toks.join(",")));
                    }
                    continue;
                }
                let toks = size_tokens(&chosen, &format!("bets {player} {street} {kind}"))?;
                out.push(format!("set_bet_sizes {player},{street},{kind},{}", toks.join(",")));
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- solve

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct SolveArgs {
    /// Build the tree (with payoffs, rake, caps) and stop before solving: `postflop_load` of a
    /// native save installs the file's numbers into it.
    #[serde(skip)]
    build_only: bool,
    board: String,
    pot: f64,
    stack: f64,
    oop_range: Value,
    ip_range: Value,
    #[serde(default)]
    bets: Option<Value>,
    #[serde(default)]
    cap: Option<u32>,
    #[serde(default)]
    allin_threshold: Option<f64>,
    /// GTO Wizard's all-in threshold: a number for every street or {"flop", "turn", "river"}.
    #[serde(default)]
    allin_commit: Option<Value>,
    /// Bet menus by runout and line (`spots::runout`): rules, or {"file": path}.
    #[serde(default)]
    runout_bets: Option<Value>,
    /// Whole tree settings by name (`spots::preset`), already filled into the other fields by `with_presets`.
    #[serde(default)]
    tree_preset: Option<String>,
    /// Bet and raise totals are rounded to multiples of this many chips (`TreeConfig::chip_unit`).
    #[serde(default)]
    chip_unit: Option<f64>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    rake: Option<RakeArgs>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    caps: Option<CapsArgs>,
    #[serde(default)]
    cash: Option<String>,
    /// `spots::blinds`.
    #[serde(default)]
    small_blind: Option<f64>,
    #[serde(default)]
    big_blind: Option<f64>,
    #[serde(default)]
    ante: Option<f64>,
    #[serde(default)]
    ante_type: Option<crate::equity::AnteKind>,
    /// How finely the table of an equity model is counted (`crate::equity::parts_given`).
    #[serde(default, deserialize_with = "crate::equity::parts_given")]
    parts_of_a_chip: Option<Grain>,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    accuracy_of: Option<Rule>,
    #[serde(default)]
    max_iterations: Option<u64>,
    #[serde(default)]
    check_every: Option<u64>,
    #[serde(default)]
    check_timing: Option<CheckTiming>,
    #[serde(default)]
    threads: Option<u32>,
    #[serde(default)]
    memory_mb: Option<f64>,
    #[serde(default)]
    estimate_only: bool,
    #[serde(default)]
    algorithm: Option<Algorithm>,
    #[serde(default)]
    isomorphic: Option<bool>,
    /// Not an input: the settings of a save, solved with the bunching method they name (no switch to exact, `bunching::narrow`).
    #[serde(skip)]
    saved: bool,
    /// Not an input: a native save's dead-card river setting, forced on the rebuilt tree (`opening`).
    #[serde(skip)]
    dead_rivers: Option<bool>,
    /// Not an input: a save being opened (`opening`), whose tree and storage are the file's. Some(whether it holds averages).
    #[serde(skip)]
    opened: Option<bool>,
    /// Not an input: what a saved spot was built from, everything filled in (`resolved`). In place of the settings above that say what the game is.
    #[serde(skip)]
    inputs: Option<Arc<resolved::Inputs>>,
    /// Not an input: the spot of the file that is solved again (`resolve`), whose nodelocks, bonuses and trusted read are put on the tree before it is
    /// solved (`resolve::put_back`).
    #[serde(skip)]
    again: Option<Arc<Mutex<Option<Spot>>>>,
    /// Not an input: a spot of this session read back (`opening::read_back`). Its tree was in memory here.
    #[serde(skip)]
    held: bool,
    #[serde(default)]
    save: Option<String>,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    hands: bool,
    #[serde(default)]
    equity: Option<Value>,
    #[serde(default, deserialize_with = "theta_runtime::objects::maybe")]
    table: Option<icm::TableArgs>,
    /// The bunching effect (`postflop_bunching`): folded players' ranges and the model.
    #[serde(default)]
    bunching: Option<Value>,
    /// Where the players sat before the flop: `inputs::resolve` reads the folded players from it (kept for a save).
    #[serde(default)]
    seats: Option<bunching::Seats>,
    /// "auto" (default), "cpu", "gpu" or "both": where theta's kernel iterates.
    #[serde(default)]
    device: Option<Wanted>,
    /// Device both: the GPU's share of each iteration's work, in (0, 1); absent: measured in the solve.
    #[serde(default)]
    gpu_share: Option<f32>,
    /// theta's kernel: the CFR variant (theta-postflop `kernel::CfrVariant`; default "auto", `weight::automatic`).
    #[serde(default)]
    cfr_variant: Option<Asked<CfrVariant>>,
    /// theta's kernel: regret-based pruning (default false).
    #[serde(default)]
    prune: Option<bool>,
    /// theta's kernel: no strategy sums, the last iterate is the answer (experiment E3).
    #[serde(default)]
    low_memory: Option<bool>,
    /// theta's kernel: "auto" (the default: f32, else 16-bit, else compact, by the estimate and the memory limit),
    /// "f32", "16bit" or "compact" (spots::storage).
    #[serde(default)]
    storage: Option<Asked<Storage>>,
    /// Study mode (crate::mode): "fast" or "default".
    #[serde(default)]
    mode: Option<crate::mode::Mode>,
    /// Stop after this many seconds (Fast mode: crate::mode::FAST_TIME_LIMIT_S).
    #[serde(default)]
    time_limit: Option<f64>,
    /// `save` of a .theta file: "f32" (exact, the default) or "strategy16" (fast packs: 4x smaller).
    #[serde(default, deserialize_with = "saving::save_precision")]
    save_precision: Option<Precision>,
    /// The spike guard (theta-postflop `convergence`; default on for the last-iterate modes) and its grace.
    #[serde(default)]
    spike_guard: Option<bool>,
    #[serde(default)]
    spike_grace: Option<f64>,
    /// The settled-root check (crate::settle; default off, postflop_report turns it on).
    #[serde(default)]
    settle: Option<Value>,
}

impl SolveArgs {
    /// Theta's kernel solves it, not one of Pio's algorithms.
    fn thetas(&self) -> bool {
        self.pio().is_none()
    }

    fn pio(&self) -> Option<Pio> {
        match self.algorithm {
            None | Some(Algorithm::Theta) => None,
            Some(Algorithm::Pio(p)) => Some(p),
        }
    }

    fn blinds(&self) -> Result<blinds::Blinds, String> {
        blinds::Blinds::filled(self.small_blind, self.big_blind)?.with_ante(self.ante, self.ante_type)
    }
}

use theta_postflop::tree::build_without_sums as tp_build_without_sums;
use theta_postflop::tree::build_compact_with as tp_build_compact_with;
use theta_postflop::tree::build_16bit as tp_build_16bit;
use storage::Storage;
use theta_postflop::kernel::CfrVariant;
use theta_postflop::method::{Algorithm, KeptIn, Pio};
use theta_runtime::choice::{self, Asked, Choice};
use theta_runtime::device::Wanted;
use theta_runtime::stored::Precision;
use theta_postflop::support::{keeps_reduced, refusal_about, About, Ask, Method, Payoff, Rows, Solver};

/// Rake as `nash` takes it (`equity.rake`): a share of the pot up to a cap per hand. In a postflop
/// spot the flop has been dealt, so every `type` rakes every pot.
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct RakeArgs {
    pub fraction: f64,
    #[serde(default)]
    pub cap: Option<f64>,
    #[serde(default, rename = "type")]
    pub kind: Option<crate::equity::RakeKind>,
}

/// Betting limits of a cash game (the `max_bet`, `max_raises_per_street`, `bet_increment`,
/// `min_bet` of `nash`'s trees, and the cash presets).
#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct CapsArgs {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bet: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bet_total: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_raises_per_street: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bet_increment: Option<f64>,
    /// Not given: one big blind (`min_bet::fill`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_bet: Option<min_bet::MinBet>,
}

impl CapsArgs {
    /// The smallest bet, chips.
    pub fn smallest_bet(&self) -> Option<f64> {
        self.min_bet.and_then(min_bet::MinBet::chips)
    }
}

pub fn sizes_schema(what: &str) -> Value {
    json!({"type": ["string", "number", "array"], "items": {"type": ["number", "string"]},
           "description": format!("{what}: comma-separated sizes, e.g. \"33,75,a\", or one number; \"a\" adds an all-in; \"\" for none.")})
}

fn street_schema() -> Value {
    json!({"type": ["object", "string", "number", "array"], "items": {"type": ["number", "string"]}, "additionalProperties": false,
           "description": "The street's sizes by kind; given as sizes alone, they are its bets.", "properties": {
        "bet": sizes_schema("Bets in % of the pot"),
        "raise": {"type": ["string", "number", "array"], "items": {"type": ["number", "string", "array"]},
                  "description": "Raises in % of the pot after calling: comma-separated sizes, e.g. \"60,a\" (every raise level). By raise level: levels split by \"|\" (\"33,55 | a\": the first raise 33% or 55%, the re-raise and later only all-in) or an array of lists ([[33, 55], [\"a\"]]); level 1 is the first raise, level 2 the re-raise, ..., and the last level repeats. \"a\" adds an all-in on the street, as a first bet too."},
        "donk": sizes_schema("OOP leads into the previous street's aggressor, % of the pot (default: as bet)"),
    }})
}

fn player_schema() -> Value {
    json!({"type": "object", "additionalProperties": false,
           "properties": {"flop": street_schema(), "turn": street_schema(), "river": street_schema()}})
}

pub fn solve_schema() -> Value {
    let mut s = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["board", "pot", "stack", "oop_range", "ip_range"],
        "properties": {
            "board": {"type": "string", "description": "3 to 5 cards, e.g. \"Kh7d2c\" or \"Kh 7d 2c 5s\"."},
            "pot": {"type": "number", "description": "Chips in the pot when the spot starts."},
            "stack": {"type": "number", "description": "Effective stack behind, in chips."},
            "oop_range": {"oneOf": [{"type": "string"},
                                    {"type": "object", "additionalProperties": false, "required": ["gtow"], "properties": {"gtow": crate::gtow::source_schema()}},
                                    {"type": "object", "additionalProperties": false, "required": ["combos"], "properties": {"combos": {"type": "array", "items": {"type": "number"}}}}],
                          "description": "OOP's range: Pio (\"AA,KK:0.5,AhKh\", or 1326 weights in Pio's hand order) or HRC notation (\"22+, A2s+, KTo+, 76s:0.5\") as a string; or {\"gtow\": {text | combos | file, line, actor}} (GTO Wizard, see gtow_range); or {\"combos\": [1326 weights]}."},
            "ip_range": {"description": "IP's range, as oop_range."},
            "bets": {"type": "object", "additionalProperties": false,
                     "description": "Bet sizes like Pio's tree builder. Street keys apply to both players; oop / ip keys override them. Default on every street: bet \"33,75\", raise \"60\". Raises by raise level: \"raise\": \"33,55 | a\" (first raise, then re-raises; the last level repeats). Example: {\"flop\": {\"bet\": \"33\", \"raise\": \"a\"}, \"ip\": {\"flop\": {\"bet\": \"33,75\"}}, \"turn\": {\"bet\": \"66\"}, \"river\": {\"bet\": \"75,a\"}}.",
                     "properties": {"flop": street_schema(), "turn": street_schema(), "river": street_schema(),
                                    "oop": player_schema(), "ip": player_schema()}},
            "cap": {"type": "integer", "minimum": 0, "description": "Bets and raises per street, the first bet included (engine default 4; 0: checked down)."},
            "allin_threshold": {"type": "number", "description": "A bet that leaves less than this fraction of the pot behind becomes all-in (Pio's add-all-in threshold; default 0)."},
            "allin_commit": {"type": ["number", "object"], "additionalProperties": false,
                             "properties": {"flop": {"type": "number"}, "turn": {"type": "number"}, "river": {"type": "number"}},
                             "description": "GTO Wizard's all-in threshold: a bet or raise that puts in at least this share of the player's chips behind becomes all-in (GTO Wizard's library: 0.65 on the flop and turn). A number for every street, or per street {\"flop\": 0.65, \"turn\": 0.65}; default off."},
            "tree_preset": {"type": "string", "enum": preset::NAMES,
                            "description": "Whole tree settings by name, filled in where the call does not give them. \"gtow_library\": GTO Wizard's library trees for 2-way single-raised pots (flop b33 donk and b20/b33/b55/b83/b125 bets, turn b20/b50 leads and b20-b200 bets, raises 33/55 % then all-in, all-in threshold 0.65, cap 4, min-raise) with GTO Wizard's river sizes by the river's starting SPR as runout_bets rules (two sizes per player per band; GTO Wizard picks one per runout). The call's bets, cap, allin_commit and caps.min_bet win; its runout_bets rules come first."},
            "chip_unit": {"type": "number", "exclusiveMinimum": 0,
                          "description": "Bet and raise totals are rounded to the nearest multiple of this many chips (default 1, whole chips as Pio; 0.01 when a size would otherwise move). GTO Wizard rounds its amounts to 0.05bb: 5 at 100 chips per bb reproduces its raises exactly."},
            "runout_bets": {"type": ["array", "object"],
                            "description": "Bet menus that vary by runout and line, as GTO Wizard's library trees pick one size per player per runout: a list of rules, or {\"file\": path} of a JSON file holding the list (or {\"rules\": [...]}; scripts/gtow_runout_spot.sn writes one from GTO Wizard reads). A rule: {\"street\": \"turn\"|\"river\", \"cards\": \"4h 9s\" (cards dealt after the board, turn first; \"*\" any card; absent: any runout), \"line\": \"c:c\" (the node path's action tokens since the root, cards left out: c check or call, b<chips> a bet or raise named by the bettor's chips since the root; \"\" the street's first decision at the root; absent: any line), \"spr\": [low, high] (the street's starting stack-to-pot ratio, high null = no bound; such a rule names no cards), \"oop\" / \"ip\": {bet, raise, donk} as in bets (kinds left out keep bets)}. The first matching rule wins; a decision no rule matches keeps bets. Suit isomorphism mirrors only cards whose menus match; river subtrees are not shared in the compact storage.",
                            "items": {"type": "object"}},
            "rake": {"type": "object", "additionalProperties": false, "required": ["fraction"],
                     "description": "Rake as nash's equity.rake: a share of the final pot taken from the winner, up to cap chips. Every type rakes a postflop pot (the flop was dealt).",
                     "properties": {"fraction": {"type": "number", "minimum": 0, "exclusiveMaximum": 1, "description": "e.g. 0.05"},
                                    "cap": {"type": "number", "description": "Largest rake per hand, in chips (default none)."},
                                    "type": {"enum": ["no_flop_no_drop", "gg_network", "full"], "default": "full"}}},
            "caps": {"type": "object", "additionalProperties": false,
                     // Pinned text (golden_cli ops_json): theta-core is theta-preflop since refactor phase 2.
                     "description": "Betting limits of a live cash game, as nash's trees take them (the preflop engine's caps semantics): sizes above a cap become the cap, an all-in is offered only within it.",
                     "properties": {"max_bet": {"type": "number", "description": "Largest bet, and largest raise increment over the street's largest bet, in chips."},
                                    "max_bet_total": {"type": "number", "description": "Largest total a player may bet on a street."},
                                    "max_raises_per_street": {"type": "integer", "description": "Raises after the opening bet on each street."},
                                    "bet_increment": {"type": "number", "description": "Bet and raise totals are multiples of this, in chips."},
                                    "min_bet": min_bet::schema()}},
            "bunching": bunching::schema(),
            "seats": bunching::seats_schema(),
            "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "gpu_only", "both"], "default": "auto",
                       "description": "gpu_only: as gpu, but an error instead of a CPU solve when the GPU cannot run it (benchmarks, scripts: a missing driver fails fast). Where theta's kernel iterates. gpu: the GPU (a theta built with --features gpu: Metal, macOS; or with --features gpu-cubecl: the CubeCL kernel, CUDA with gpu-cubecl-cuda, else Vulkan, on Linux and Windows; THETA_GPU_KERNEL picks metal or cubecl where both are built; node locks on Metal and CubeCL, not on both, and not with storage 16bit) for chip EV or tournament payoffs, without bunching or with method marginal or exact (separable: the CPU) (the suit-isomorphic tree as the CPU builds it; the full tree with exact bunching or on device both; about 3x its memory), in f32 storage (dcfr, dcfr-g3, dcfr-g4), storage 16bit (the same three, on the subtree kernels: Metal and CubeCL; not with exact bunching nor device both) or low_memory / storage compact (Metal and CubeCL; dcfr+, the last iterate; the GPU's working rows are about 3x the f32 regrets, so compact saves no memory there); anything else (another cfr_variant, prune) falls back to the CPU with a note (run.device_note). both: the CPU and the GPU on one solve (turn and flop trees: the river subtrees divided between them each iteration); where it cannot run, the device auto would pick, with the reason in run.device_note. auto (or THETA_DEVICE): the device measured fastest on this machine for the tree's class (street, size, chip EV / payoffs / exact bunching, lowmem / compact / 16bit, nodelocks; theta tune, docs/USAGE.md 15), both only where measured; a class not measured: the CPU (nodelocked: the device of the same tree without nodelocks), and run.device_note says so. A solve after postflop_lock or postflop_play_as_model is chosen again, for its nodelocked class. run.device is where the solve ran."},
            "gpu_share": {"type": "number", "exclusiveMinimum": 0, "exclusiveMaximum": 1, "description": "device both: the GPU's share of each iteration's work (absent: measured in the solve, or theta tune's share under auto). run.gpu_share is the share used."},
            "cash": {"type": "string", "description": "A live cash game preset (cash.rs; as nash --cash): fills the blinds, rake and caps where not given. Presets: wa-1-3, wa-3-5-10 (Washington: $300 max bet, bet + 3 raises, 10% rake capped)."},
            "accuracy_of": crate::accuracy::schema(),
            "accuracy": {"type": "number", "description": "Stop when both players' mistakes (accuracy_of) are at most this % of the pot. Default: 0.05 on a flop, 0.5 on a turn or a river (Default mode; Fast mode 1.5)."},
            "max_iterations": {"type": "integer", "description": "Stop after this many iterations. Default: 2000 on a flop, 1200 on a turn or a river."},
            "check_every": {"type": "integer", "description": "Measure exploitability every this many iterations (default: adaptive, 10 to 50)."},
            "check_timing": {"type": "string", "enum": ["predict", "fixed"], "description": "Without check_every: predict (the default, else THETA_CHECK_TIMING) leaves out the checks before the target the exploitability trend predicts (the same stopping check or a later one, never an earlier one); fixed checks after every chunk of a quarter of the iterations, 10 to 50 (as before 2026-12-22)."},
            "threads": {"type": "integer", "description": "Solver threads; 0 or absent: THETA_THREADS, else every core."},
            "memory_mb": {"type": "number", "description": "Memory limit: refuse a tree that needs more than this many MB (default: THETA_MEMORY_MB, else the memory available (without swapping) when the tree is built)."},
            "estimate_only": {"type": "boolean", "default": false, "description": "Do not solve: build the tree, time a few iterations and return estimate {memory_bytes, memory_parts {rows, metadata, tables, scratch, base}, available_memory, memory_limit, fits_in_memory, est_seconds, est_seconds_range, est_iterations, threads, method}. A normal solve has the same estimate in its progress (after the first iterations) and in run.estimate."},
            "low_memory": {"type": "boolean", "default": false,
                           "description": "With algorithm theta (f32 storage; the GPU too, device): keep no strategy sums, half the solver state; the answer is the last iterate (the regret match of the regrets), with cfr_variant dcfr+ unless another regret-clipping variant is given. Measured: 0.53-0.55x the peak memory of a flop at 1.15-1.7x the default's time to 0.3 % pot (results/experiments_2026-12-14.md, E3): for trees that do not fit otherwise."},
            "storage": {"type": "string", "enum": ["auto", "f32", "16bit", "compact", "compact_avg"], "default": "auto",
                        "description": "With algorithm theta (CPU): how the solver keeps its numbers. auto (the default): the first of f32, 16bit and compact whose estimate fits the memory limit (memory_mb), so a tree that fits in f32 is solved exactly as with f32 (run.estimate.storage and storage_reason say which and why; 16bit solves on the CPU, compact on the CPU or the GPU, device). f32: regrets and strategy sums as f32 (or regrets only with low_memory). 16bit: regrets and strategy sums in 16 bits with a scale per decision (half of f32; DCFR's average kept; the sums rounded stochastically, reproducibly, THETA_STOCHASTIC_ROUNDING=0 for round-to-nearest; not with low_memory; takes no nodelocks: f32, low_memory or, for a player model, compact_avg). compact: low_memory (no sums, the last iterate, dcfr+) with the river's regrets in 8 bits (a 4-bit floating point with a scale per decision, unbiased stochastic rounding): 1 byte per river entry instead of 8, about an eighth of the default's solver state on a flop, for trees that do not fit otherwise (a GTO Wizard-exact flop tree: 80 GB -> about 14 GB). Exploitability is measured on the stored answer, so the reported accuracy is exact; reaching it takes about as many iterations as low_memory (results/speed_pass_2026-12-17). compact_avg (CPU only; auto chooses it only in a postflop_report with a villain_model, where f32 does not fit): compact without the levers plus strategy sums (u16 beside each 8-bit river row, f32 before the river) and dcfr+'s average instead of the last iterate (results/storage_compare_2026-12-20)."},
            "cfr_variant": {"anyOf": [{"type": "string", "enum": std::iter::once("auto").chain(theta_postflop::kernel::CfrVariant::SHOWN.iter().map(|v| v.name())).collect::<Vec<_>>()}, {"type": "string"}], "default": "auto",
                            "description": "With algorithm theta (CPU): the CFR variant. auto: t^4 (dcfr-g4) on turns and on flops with an SPR of 1 or more (stack / pot); t^2 (dcfr) on flops with an SPR under 1 and on rivers (dcfr+ with low_memory or storage compact). A saved solve keeps the weight it was started with, where its file says it. run.cfr_variant names what ran on a flop, when you set this and when it is dcfr-g4. dcfr: alpha 1.5, beta 0, gamma 2 (averages weighted by t^2); dcfr-g3 / dcfr-g4 weight the averages by t^3 / t^4, in the same loop, on the GPU too (results/averaging_weight_fast_2026-12-24, averaging_flop_check_2026-12-24); dcfr+ keeps regrets at or above 0. Research methods, none better on real spots, are taken by name too: docs/reference/research-methods.md."},
            "prune": {"type": "boolean", "default": false,
                      "description": "With algorithm theta (CPU): regret-based pruning (skip actions no hand plays at the traverser's decisions, revisit everything every 10th iteration): 8-16 % less work per iteration on a turn, slower below 0.1 % pot. Always off with two of the research methods (docs/reference/research-methods.md; the answer's warnings say so where you asked for it). Exploitability is still measured exactly."},
            "algorithm": {"type": "string", "enum": ["theta", "auto", "original_pio", "pio_cfr", "v4_large", "v4_small"], "default": "theta",
                          "description": "theta: theta's fast DCFR kernel (the default; tournament payoffs and strategy locks work with it). The others: PioSOLVER's algorithms as theta-upi emulates them (set_algorithm, solved with go): what the theta-upi program computes."},
            "isomorphic": {"type": "boolean", "default": true,
                           "description": "With algorithm theta: build the suit-isomorphic tree (a turn or river card whose suit is interchangeable with a lower one, same board ranks and symmetric ranges, is not built; it is read through its twin with the suits swapped). Same results as the full tree; a monotone flop needs about a third of the memory, a two-tone flop about 60 %, a rainbow flop the same. Also rivers that differ only in a card neither range can hold are built once (dead-card rivers, less memory on narrow ranges, rainbow boards too). The result's isomorphic: whether the tree is reduced by either rule. Node queries keep the reduced tree; a lock on one runout or one that treats suits differently, save and upi build the full tree first. false: the full tree from the start."},
            "save": {"type": "string", "description": "Also save the solved tree to this file: .theta (or no extension) for theta's exact native save."},
            "handle": {"type": "string", "description": "Name to keep the solved spot under (default pf1, pf2, ..., on a server with an end of its own for each start); an open spot with that name is replaced."},
            "hands": {"type": "boolean", "default": false, "description": "Include every hand's strategy and EV at the root."},
            "equity": icm::schema(),
            "table": icm::table_schema(),
            "mode": crate::mode::schema(),
            "time_limit": crate::mode::time_limit_schema(),
            "save_precision": {"type": "string", "enum": ["f32", "strategy16"], "default": "f32",
                               "description": "With save to a .theta file: f32 (every regret and strategy sum, exact) or strategy16 (average strategies in 16 bits, about 4x smaller; reopened, EVs within about 1e-4 of the pot; the solve cache keeps fast packs this way)."},
            "spike_guard": crate::spike_guard::schema(),
            "spike_grace": crate::spike_guard::grace_schema(),
            "settle": crate::settle::schema(),
        }
    });
    blinds::schema(&mut s["properties"]);
    s
}

/// Refuses a `postflop_solve` call that its solve could not read, or whose seats cannot be.
pub fn check_call(args: &Value) -> Result<(), String> {
    read_call(args).map(drop)
}

/// The arguments of a `postflop_solve` call as its solve reads them.
fn read_call(args: &Value) -> Result<SolveArgs, String> {
    let call: SolveArgs = crate::parse(&with_presets(&crate::inputs::resolve("postflop_solve", args)?)?)?;
    call.check_seats().map_err(|e| e.context("seats"))?;
    Ok(call)
}

fn check_amounts(a: &SolveArgs) -> Result<(), String> {
    if !(a.pot > 0.0 && a.pot.is_finite()) || !(a.stack >= 0.0 && a.stack.is_finite()) {
        return Err(faults::pot_or_stack(a.pot).text("pot must be positive and stack at least 0"));
    }
    if a.stack == 0.0 && !a.estimate_only {
        return Err(said::stack().text("the effective stack must be positive"));
    }
    Ok(())
}

/// The table a spot's ends are valued at and what they pay; None: chip EV.
fn seat_and_pay(a: &SolveArgs) -> Result<(Option<icm::Seated>, Option<Arc<icm::Payoffs>>), String> {
    let table = match (&a.inputs, &a.equity) {
        (Some(i), _) => i.payoffs()?.map(|t| (t, vec![])),
        (None, Some(eq)) => Some(icm::Payoffs::seat(eq, &a.table.clone().unwrap_or_default(), a.blinds()?, a.pot, a.stack, a.chip_unit, a.parts_of_a_chip)?),
        (None, None) => None,
    };
    Ok(match table {
        // (Chip EV has no table; what is wrong with its rake is said all the same.)
        Some((t, w)) if matches!(t.model, theta_preflop::nash::EquityModel::ChipEv { .. }) => (None, icm::Payoffs::build(t, w).map(|_| None)?),
        Some((t, w)) => {
            let t = resolved::through_a_file(&t)?;
            (Some(t.clone()), Some(Arc::new(icm::Payoffs::build(t, w)?)))
        }
        None => (None, None),
    })
}

/// The folded players and the method, where they count.
fn folded_of(a: &SolveArgs) -> Result<Option<&Value>, String> {
    Ok(match &a.bunching {
        Some(b) if bunching::method(b)?.is_some() => Some(b),
        _ => None,
    })
}

/// The tree's settings and the ranges put into `e`, and the list of everything the spot is built from.
fn read_inputs(e: &mut Engine, a: &SolveArgs, fast: bool, seated: Option<&icm::Seated>, bunching: Option<&Value>) -> Result<(TreeSetup, Arc<resolved::Inputs>), String> {
    let tree = set_up_tree(e, a, fast)?;
    let inputs = match &a.inputs {
        Some(i) => i.clone(),
        None => Arc::new(resolved::of(e, a, seated, bunching)?),
    };
    Ok((tree, inputs))
}

/// Whether `postflop_solve` takes this call: everything it reads, before a tree is built.
pub fn check(args: &Value) -> Result<(), theta_runtime::error::Error> {
    let a = read_call(args)?;
    check_amounts(&a)?;
    let (seated, _) = seat_and_pay(&a)?;
    let bunching = folded_of(&a)?;
    read_inputs(&mut Engine::new(), &a, a.thetas(), seated.as_ref(), bunching)?;
    Ok(())
}

/// Every setting of a spot before `build_tree`, in a fresh engine. Returns the board as set.
fn build_and_solve(a: &SolveArgs, handle_hint: Option<&str>) -> Result<(Spot, Info), String> {
    check_amounts(a)?;
    let fast = a.thetas();
    // A file's spot is built from what the file has; a call's is filled in first (`resolved::of`), and built from that all the same.
    let of_a_file;
    let a = match &a.inputs {
        Some(i) => {
            let (board, pot, stack) = i.typed(a)?;
            of_a_file = SolveArgs { bunching: i.bunching()?, board, pot, stack, ..a.clone() };
            &of_a_file
        }
        None => a,
    };
    let (seated, payoffs) = seat_and_pay(a)?;
    if payoffs.is_some() && !fast {
        return Err("tournament payoffs (icm, mtt_icm, fgs, bounties, satellites) need algorithm \"theta\" (the default)".into());
    }
    // On (`Some`): the folded players and the method (`inputs::resolve` put them there); off, or not known: None.
    let bunching = folded_of(a)?;
    if bunching.is_some() && !fast {
        return Err("bunching needs algorithm \"theta\" (the default): the Pio walks do not model it".into());
    }
    let threads = a.threads.unwrap_or(0) as usize;
    let quick = is_fast(a);
    let accuracy = a.accuracy.unwrap_or(if quick { crate::mode::FAST_ACCURACY_PCT } else { crate::mode::default_accuracy_pct(crate::mode::board_cards(&a.board)) });
    let time_limit = a.time_limit.or(quick.then_some(crate::mode::FAST_TIME_LIMIT_S)).filter(|t| *t > 0.0);
    let mut e = Engine::new();
    let (TreeSetup { board, isomorphic }, inputs) = read_inputs(&mut e, a, fast, seated.as_ref(), bunching)?;
    let (tree, ranges) = inputs.tree()?;
    e.set_tree_inputs(tree, ranges);
    let board_len = crate::mode::board_cards(&board);
    let available_mb = available_memory_mb(&mut e);
    // memory_mb, else theta's memory setting (THETA_MEMORY_MB, else the memory available).
    let limit_mb = a.memory_mb.unwrap_or_else(|| storage::default_limit_mb(available_mb));
    // A nodelock may have made the tree of a spot read back larger than `memory_mb` since. The device is still chosen by the call's own limit.
    let hold_mb = if a.held { limit_mb.max(storage::default_limit_mb(available_mb)) } else { limit_mb };
    // (As arguments of its own, so that a save names the count.)
    if let Some(b) = bunching.and_then(|b| bunching::sampled_where_tight(b, hold_mb)) {
        return build_and_solve(&SolveArgs { bunching: Some(b), ..a.clone() }, handle_hint);
    }
    // The method first, so that the estimate counts it.
    let narrow = match bunching.map(|b| bunching::settle(b, a, &mut e, board_len, handle_hint)).transpose()? {
        Some(bunching::Settled::Exact(answer)) => return Ok(*answer),
        Some(bunching::Settled::AsGiven(n)) => n,
        None => None,
    };
    // The estimate, from the settings alone: nothing of the tree is allocated yet.
    let est = e.estimate(threads, accuracy.max(0.01))?;
    let cost = bunching::cost(bunching, est.hands, board_len)?;
    // The storage (spots::storage): asked, or auto, the first that fits. Low memory: regrets only, 4 bytes per entry
    // in f32, as much as 16-bit regrets and sums.
    // storage compact_avg (results/storage_compare_2026-12-20): compact without the levers, plus strategy sums (u16 beside
    // the 8-bit river rows, f32 before the river) and DCFR+'s average; CPU only. Asked for, or automatic for a report
    // against a player model (storage::After::Nodelocks; results/report_model_fit_2026-12-24).
    let asked = choice::named(a.storage);
    if asked == Some(Storage::CompactAvg) && (!fast || a.low_memory.unwrap_or(false)) {
        return Err("storage compact_avg needs algorithm \"theta\" and keeps strategy sums (not with low_memory)".into());
    }
    if matches!(asked, Some(Storage::Compact | Storage::CompactAvg | Storage::Sixteen)) && !fast {
        return Err(format!("storage {} needs algorithm \"theta\" (the default)", asked.unwrap().name()));
    }
    let low_asked = a.low_memory.unwrap_or(false) && fast;
    let requested = device::requested_device(a.device)?;
    // Opening a save needs no GPU: `gpu_only` holds for a solve that goes on from it (`device::start`).
    let gpu_only = requested == Wanted::GpuOnly;
    let requested = if gpu_only && a.opened.is_some() { Wanted::Gpu } else { requested };
    let strict = a.opened.is_none() && (REQUIRED.with(|r| r.get()) || gpu_only);
    if low_asked && asked == Some(Storage::Sixteen) {
        return Err("storage 16bit keeps strategy sums: not with low_memory (f32 regrets only, or storage compact)".into());
    }
    let ask = storage::Ask { asked, fast, low_memory: low_asked, gpu_required: strict, opened: a.opened, variant: choice::named(a.cfr_variant), beside: cost.held, least: cost.building };
    let storage::Plan { storage, bytes: mut need_bytes, reason: storage_reason, mut levers, mut levers_reason, mut lock_bytes } = storage::plan(&est, isomorphic, board_len, ask, hold_mb)?;
    let compact_avg = storage == Storage::CompactAvg;
    // The compact tree, with sums (compact_avg) or without.
    let compact = matches!(storage, Storage::Compact | Storage::CompactAvg);
    let sixteen = storage == Storage::Sixteen;
    let low_memory = (low_asked || compact) && fast;
    // The kernel and the device, before the tree is counted: a GPU run can need the full one where the CPU solves the reduced one. What is
    // refused here is refused below, after the memory; an estimate alone then counts the CPU's tree.
    let choose = || -> Result<_, String> {
        let mut kernel = kernel_options(a, compact)?;
        if compact_avg {
            // DCFR+ (or the regret-clipping variant asked) with its average: the sums are kept.
            kernel.last_iterate = false;
        }
        if !fast && kernel != Default::default() {
            return Err("cfr_variant and prune need algorithm \"theta\" (theta's kernel)".into());
        }
        let board_cards = crate::mode::board_cards(&board);
        // What the solve is made of, for the list of what each solver can do (theta-postflop `support`); `gpu`: where a GPU would run it.
        let theta_postflop::kernel::KernelOptions { variant, prune, last_iterate } = kernel;
        let made_of = Ask {
            rows: match storage {
                Storage::F32 => Rows::F32,
                Storage::Sixteen => Rows::Sixteen,
                Storage::Compact => Rows::Compact,
                Storage::CompactAvg => Rows::CompactSums,
            },
            sums: !last_iterate,
            method: Method::Two(variant),
            prune: prune.is_some(),
            payoff: if payoffs.is_some() { Payoff::Tournament } else { Payoff::Chips },
            bunching: bunching.and_then(|b| bunching::method(b).ok().flatten()),
            ..Ask::PLAIN
        };
        let gpu = if requested == Wanted::Both { Solver::Split } else { Solver::Cubecl };
        let refused = |about| refusal_about(&made_of, gpu, about);
        // The GPU kernels solve the suit-isomorphic tree as it is (2026-12-20, results/gtopen_port_2026-12-20), except
        // with exact bunching and on device both (the CPU+GPU split), which expand it (CubeCL too since 2026-12-22, 16 bits since 2026-12-25).
        let gpu_reduced = isomorphic && keeps_reduced(made_of.bunching, gpu);
        let counted = device::Counted { est: &est, board_cards, sixteen, compact, low_memory, trim: levers.trim, bunching, freed: cost.freed, asks: requested != Wanted::Cpu, limit_mb };
        let gpu_need = counted.need(gpu_reduced, requested == Wanted::Both);
        // What names the class: the tree's size, not this process's memory for it.
        let size = |reduced| theta_postflop::estimate::size_bytes(device::gpu_tree_bytes(&est, reduced) as u64, est.hands, board_cards, est.threads);
        // The storages no GPU takes here: the CPU with the reason (an error under gpu_only).
        let cpu_why = refused(About::Storage).or_else(|| {
            device::gpu_locks_why((gpu_need.bytes + cost.held) as f64, if gpu_reduced { &est.count_isomorphic } else { &est.count }, est.hands, requested, limit_mb)
        });
        let mut device = choose_device(
            if cpu_why.is_some() { Some(Wanted::Cpu) } else if a.opened.is_some() { Some(requested) } else { a.device },
            fast,
            &made_of,
            size(gpu_reduced),
            limit_mb,
            board_cards,
            counted.storage(),
            gpu_need,
            cost.held,
            a.gpu_share,
        )?;
        let asked = requested.names_gpu().then(|| requested.name());
        if let Some(why) = cpu_why {
            if let Some(d) = asked {
                if strict {
                    return Err(said::gpu().text(format!("{DEVICE_REFUSED}{d}: {why}")));
                }
                device.note = Some(format!("solved on the CPU: {why}"));
                device.warning = device::loud(&why);
            } else if requested == Wanted::Auto && device::gpu_worth_telling() {
                device.note = Some(format!("auto chose the CPU: {why}"));
            }
            device.again.gpu_why = Some(why);
        }
        if gpu_reduced {
            // A lock that breaks a suit symmetry builds the tree in full (`device::choose_again`).
            device.again.full_bytes = size(false);
            device.again.needs[1] = counted.need_expanded();
        }
        if let Some(why) = refused(About::Method) {
            if let Some(d) = asked.filter(|_| strict) {
                return Err(said::gpu().text(format!("{DEVICE_REFUSED}{d}: {why}")));
            }
            let again = device::Again { gpu_why: Some(why.clone()), ..device.again.clone() };
            if device.gpu {
                device = Device { class: device.class.take(), tree_bytes: device.tree_bytes, auto: device.auto, warning: asked.and_then(|_| device::loud(&why)), ..Device::cpu(Some(format!("solved on the CPU: {why}"))) };
            }
            device.again = again;
        }
        if device.both.is_some() && requested != Wanted::Both {
            // Auto picked both by the GPU's own size: the split takes the full tree and its count.
            if let Some(why) = counted.split_refusal(cost.held) {
                device = device.left_for_the_cpu(&why);
            }
        }
        Ok((kernel, device, gpu_reduced, gpu_need, counted.need(false, requested == Wanted::Both).bytes))
    };
    let chosen = choose();
    // The tree that is built (a save's: the file's), and its bytes in this storage.
    let in_full = a.opened.is_none() && chosen.as_ref().is_ok_and(|(_, device, gpu_reduced, ..)| device.gpu && (!gpu_reduced || device.both.is_some()));
    if in_full && isomorphic {
        let full = storage::plan(&est, false, board_len, storage::Ask { asked: Some(storage), ..ask }, hold_mb)?;
        (need_bytes, levers, levers_reason, lock_bytes) = (full.bytes, full.levers, full.levers_reason, full.lock_bytes);
    }
    let isomorphic = isomorphic && !in_full;
    // The compact storage does not merge dead-card rivers.
    let count_of = |compact: bool| match (isomorphic, compact) {
        (true, true) => &est.count_isomorphic_unmerged,
        (true, false) => &est.count_isomorphic,
        _ => &est.count,
    };
    let (nodes, seconds_per_iteration) = if isomorphic {
        (est.count_isomorphic.nodes(), est.seconds_per_iteration_isomorphic)
    } else {
        (est.count.nodes(), est.seconds_per_iteration)
    };
    // This machine's measured speed against the model's (theta tune): measured / predicted
    // seconds per iteration on the calibration's turn, kept within 4x either way.
    let speed_scale = theta_preflop::tuning::speed("postflop_estimate_scale").map(|x| x.clamp(0.25, 4.0));
    let seconds_per_iteration = seconds_per_iteration * speed_scale.unwrap_or(1.0) * cost.time_factor;
    let need_mb = need_bytes as f64 / 1e6;
    let max_iterations = a.max_iterations.unwrap_or(crate::mode::default_max_iterations(crate::mode::board_cards(&a.board)));
    let iterations = (est.iterations as u64).min(max_iterations).max(1);
    let est_seconds = cost.seconds + seconds_per_iteration * iterations as f64;
    let mut parts = storage::parts(count_of(compact), est.hands, board_len, est.threads, storage, levers, low_memory, lock_bytes);
    if bunching.is_some() {
        parts["bunching"] = json!(cost.held);
    }
    let mut estimate = Estimate {
        memory_bytes: need_bytes, memory_bytes_compressed: if isomorphic { est.bytes_isomorphic_compressed } else { est.bytes_compressed },
        isomorphic, memory_bytes_full_tree: est.bytes_uncompressed, low_memory,
        available_memory: available_mb.map(|m| (m * 1048576.0) as u64), ram_bytes: est.ram_bytes,
        memory_limit: limit_mb.is_finite().then_some((limit_mb * 1e6) as u64),
        fits_in_memory: need_mb <= limit_mb, threads: est.threads, nodes, hands: est.hands,
        seconds_per_iteration, est_iterations: iterations, est_seconds, est_seconds_range: [est_seconds * 0.5, est_seconds * 1.5],
        storage: storage.name().into(), storage_reason: storage_reason.to_string(), memory_parts: parts,
        // Where there is a GPU: the number its run is held to the limit by (`device`'s refusal names the same one).
        gpu: chosen.as_ref().ok().and_then(|c| c.3.estimate(cost.held, limit_mb)),
        memory_bytes_compact: compact.then_some(need_bytes), compact_levers: compact.then(|| levers.name().to_string()), compact_levers_reason: compact.then(|| levers_reason.to_string()),
        speed_scale, bunching: Value::Null, cannot_run: None, device: None,
        method: "theta-postflop's estimate: the tree is counted, not built (the suit-isomorphic tree when isomorphic); memory = the \
                   storage's rows (f32 8 bytes per regret entry, 4 without sums or in 16 bits, compact 4 before the river and 1 on it; with the compact levers (compact_levers, \
                   only when the tree does not fit without them) the river rows without the hands the turn and river cards block) + the node metadata \
                   (counted exactly; with the levers, one river subtree shape per river deal) + one showdown table per river board + 2 KB per thread and hand (a river: 256 bytes) + \
                   13 MB (23 MB for a tree that deals cards), memory_parts by part (checked against peak RSS); time = 3.3 ns per work unit on one M3 Pro thread, threads' speed-up by tree size, \
                   iterations to the target from the theta-check spots (river 80, turn 120, flop 240 at 0.3% of the pot); \
                   +-50% on time, more on a loaded machine".into(),
    };
    if let Some(x) = speed_scale {
        estimate.method.push_str(&format!(" Time scaled by {x:.2}: this machine's measured speed (theta tune)."));
    }
    if let Some(b) = bunching {
        let cards = crate::mode::board_cards(&board);
        estimate.bunching = bunching::estimate(b, est.hands, cards)?;
        if let Some(n) = narrow.as_ref().filter(|_| a.estimate_only) {
            n.report(&mut estimate.bunching);
        }
    }
    if a.estimate_only {
        estimate.cannot_run = cost.refused.or_else(|| (need_mb > limit_mb).then(|| format!("the solve needs about {need_mb:.0} MB, more than the memory limit {limit_mb:.0} MB")));
        let pace = pace::Pace::of(&RunLimits::default(), None, false)?;
        return Ok((Spot::new(e, Kept::new(a, inputs, pace), board, a.pot, a.stack)?, Info::Counted { estimate: Box::new(estimate) }));
    }
    if let Some(why) = cost.refused {
        return Err(format!("bunching: {why}"));
    }
    if need_mb > hold_mb {
        return Err(said::memory(need_mb, hold_mb).text(format!(
            "the tree needs about {need_mb:.0} MB in storage {}, more than the memory limit {hold_mb:.0} MB ({}; {storage_reason}{}); use fewer bet sizes, a lower cap, \
             or set memory_mb. Estimate: {}",
            storage.name(),
            match available_mb {
                Some(m) => format!("{m:.0} MB available"),
                None => "available memory unknown".into(),
            },
            if compact { format!("; compact levers {levers_reason}") } else { String::new() },
            json!(estimate)
        )));
    }
    if compact && a.save.as_deref().is_some_and(|p| !native_path(p)) {
        return Err(theta_pio::CFR_NO_COMPACT.into());
    }
    let (kernel, mut device, gpu_reduced, _, gpu_full) = chosen?;
    if device.gpu && (!gpu_reduced || device.both.is_some()) {
        if a.opened.is_some() {
            // The kernels write a file's reduced tree out in full when a solve goes on, both held for a moment: where they do not fit, the CPU.
            // (Exact bunching and device both; neither takes 16 bits.)
            let reduced = match low_memory {
                true => est.bytes_isomorphic_low_memory,
                _ => est.bytes_isomorphic,
            };
            let need = (reduced + gpu_full + cost.held) as f64 / 1e6;
            if isomorphic && need > limit_mb {
                let why = format!("the GPU needs the saved tree written out in full, about {need:.0} MB while that is done, over the memory limit {limit_mb:.0} MB");
                device = device.left_for_the_cpu(&why);
                device.again.gpu_why = Some(why);
            }
            device.again.beside = if isomorphic { reduced } else { 0 };
        } else {
            // A GPU run that needs the full tree (exact bunching, device both): build it so, rather than build the
            // reduced one and expand it. (`in_full`: counted so above.)
            e.set_isomorphic_build(false);
        }
    }
    device.strict |= gpu_only;
    estimate.device = Some(device.name().to_string());
    let _building = theta_runtime::control::building();
    theta_runtime::interrupt::phase("tree")?;
    // What the solve takes is known before the tree is there, which on a wide flop is seconds.
    if let Some(told) = theta_runtime::control::current().and_then(|c| c.progress) {
        let before = crate::progress::Solving {
            iterations: 0, cap: max_iterations, from: 0, elapsed: std::time::Duration::ZERO, status: "Building the tree".into(), done: false, cancelled: false,
        };
        let mut report = before.report();
        report["phase"] = json!("tree");
        report["building"] = json!(true);
        report["estimate"] = json!(estimate);
        told(&report);
    }
    // Low memory: no strategy sums are ever allocated.
    let built = if compact {
        tp_build_compact_with(levers, || e.cmd("build_tree"))?
    } else if sixteen {
        tp_build_16bit(|| e.cmd("build_tree"))?
    } else if kernel.last_iterate {
        // The GPU's last-iterate mode keeps no sums either.
        tp_build_without_sums(|| e.cmd("build_tree"))?
    } else {
        e.cmd("build_tree")?
    };
    theta_runtime::interrupt::check()?;
    // "build_tree ok! nodes N memory X MB"
    let words: Vec<&str> = built.split_whitespace().collect();
    let after = |key: &str| words.iter().position(|w| *w == key).and_then(|i| words.get(i + 1)).and_then(|w| w.parse::<f64>().ok());
    let (nodes, memory_mb) = (after("nodes").unwrap_or(0.0), after("memory").unwrap_or(0.0));
    set_rake(&mut e, &inputs)?;
    let general = payoffs.is_some();
    if let Some(p) = &payoffs {
        set_payoffs(&mut e, p)?;
    }
    let weighed = bunching.map(|b| bunching::set(b, &a.board, &mut e, &mut estimate.bunching)).transpose()?;
    if compact_avg {
        e.enable_compact_sums()?;
    }
    if fast && kernel != Default::default() {
        e.set_kernel_options(kernel)?;
    }
    theta_runtime::interrupt::check()?;
    drop(_building);
    theta_runtime::control::building_done();
    // The stack the tree was built with: exact on theta's kernel (`configure`); Pio's walks read `set_eff_stack` as a
    // whole number (`%lld`: 37.71 is 37). Not `show_effective_stack`, which is the most anyone puts in along the tree
    // (5 in a 10bb pot with only a half-pot bet and no all-in).
    let pace = pace::Pace::of(&RunLimits::of(a), None, fast && e.last_iterate())?;
    let new = Spot::new(e, Kept::new(a, inputs, pace), board, a.pot, a.stack)?;
    let scale = payoffs.as_ref().map_or(Ok(a.pot), |p| p.pot_value(a.pot))?;
    let mut spot = Spot { tree_stack: tree_stack(a), fast, threads, memory_mb: a.memory_mb, general, scale, device, payoffs, ..new };
    name_tournament(&spot.engine, spot.payoffs.as_deref(), a)?;
    // (`bunching.from_preflop`: the saved hand whose line the spot was made with.)
    let hand = a.bunching.as_ref().map_or(Value::Null, bunching::from_hand);
    spot.engine.with_game(|g| g.notes.from_preflop = hand)?;
    if let Some(from) = a.again.as_ref().and_then(|x| x.lock().unwrap().take()) {
        resolve::put_back(&mut spot, from)?;
    }
    if a.build_only {
        return Ok((spot, Info::Counted { estimate: Box::new(estimate) }));
    }
    let head_start = head_start::head_start(&spot, handle_hint);
    let limits = RunLimits { accuracy, max: max_iterations, time_limit, ..RunLimits::of(a) };
    let mut used = bunching::of_run(weighed.as_ref(), &bunching::why_none(a.bunching.as_ref(), fast));
    if let Some(n) = &narrow {
        used.doubt = n.doubt();
    }
    let stopped = || Err(theta_runtime::interrupt::STOPPED.to_string());
    if theta_runtime::control::cancelled() {
        return stopped();
    }
    let mut run = run_solver_with(&mut spot, &limits, handle_hint, Some(estimate))?;
    if run.cancelled && run.iterations == 0 && limits.start_at == 0 {
        // Nothing was solved: to read the tree's first decision would only take longer than the solve did.
        return stopped();
    }
    spot.aimed(accuracy, max_iterations, time_limit, run.iterations > 0);
    (run.bunching, run.head_start) = (Some(used), Some(head_start).filter(|h| !h.is_null()));
    let tree = Tree { nodes, memory_mb, isomorphic: spot.engine.is_isomorphic().unwrap_or(false), smallest_bet: a.caps.as_ref().and_then(CapsArgs::smallest_bet) };
    // A Fast run the spike guard extended checked more often than a Default run would: Default solves anew.
    if quick && run.spike_guard.is_none() {
        spot.fast_run = Some(FastRun { question: fast_question(a), state: spot.engine.state()?, done: run.iterations, tree: tree.clone(), estimate: run.estimate.clone().flatten(), bunching: run.bunching.clone() });
    }
    let warnings = notes::warnings(&spot, a)?;
    Ok((spot, Info::Solved(Box::new(Solved { tree, run, warnings }))))
}

/// The stack the tree of `a` is built with.
fn tree_stack(a: &SolveArgs) -> f64 {
    if a.thetas() { a.stack } else { tree_stack_of(a.stack) }
}

/// The stack UPI's `set_eff_stack` builds (whole chips; a stack below one chip as it is).
fn tree_stack_of(stack: f64) -> f64 {
    if stack >= 1.0 { stack.trunc() } else { stack }
}

/// Sizes of the first street that whole chips would move by more than 3% of themselves; when
/// there are any, the spot is built in hundredths of a chip so every size is exact.
fn rounding_warnings(a: &SolveArgs) -> Result<Vec<String>, String> {
    let cards = crate::mode::board_cards(&a.board);
    let street = ["flop", "turn", "river"][cards.clamp(3, 5) - 3];
    let mut out = Vec::new();
    for line in bet_commands(&a.bets, cards.clamp(3, 5))? {
        let parts: Vec<&str> = line.trim_start_matches("set_bet_sizes ").split(',').collect();
        if parts.len() < 4 || parts[1] != street || parts[2] != "bet" {
            continue;
        }
        for x in parts[3..].iter().filter_map(|t| t.parse::<f64>().ok()) {
            let chips = x / 100.0 * a.pot;
            let whole = chips.round().max(1.0);
            if chips > 0.0 && ((whole - chips) / chips).abs() > 0.03 && chips < a.stack {
                let w = format!(
                    "a {x}% bet ({chips:.2} chips) is played as {whole} chips ({:.0}% of the pot): the engine bets whole chips; give amounts in smaller units (pot {} becomes {}) for exact sizes",
                    whole / a.pot * 100.0, a.pot, a.pot * 100.0
                );
                if !out.contains(&w) {
                    out.push(w);
                }
            }
        }
    }
    Ok(out)
}

/// Fills in the smallest bet ([`min_bet::fill`]), then rake and caps from a cash preset (`cash`), where the arguments do not give them.
pub fn with_cash(args: &Value) -> Result<Value, String> {
    let mut args = args.clone();
    min_bet::fill(&mut args)?;
    #[derive(Deserialize)]
    struct Preset {
        cash: Option<String>,
    }
    // (What is no object is refused by the reader of the spot.)
    let preset = args.is_object().then(|| crate::parse::<Preset>(&args)).transpose()?;
    if let Some(name) = preset.and_then(|p| p.cash) {
        crate::cash::require(&name)?.apply_postflop(&mut args);
    }
    Ok(args)
}

/// `with_cash`, then the tree preset (`tree_preset`, `spots::preset`).
pub fn with_presets(args: &Value) -> Result<Value, String> {
    let mut args = with_cash(args)?;
    preset::apply(&mut args)?;
    Ok(args)
}

/// Names the tournament of `a` (its payout model `p`) in the game, for the files of the spot.
fn name_tournament(e: &Engine, p: Option<&icm::Payoffs>, a: &SolveArgs) -> Result<(), String> {
    let Some(p) = p else { return Ok(()) };
    let given = |k: &str| a.equity.as_ref().and_then(|e| e.get(k)).is_some_and(|v| !v.is_null());
    let words = p.tournament(!given("depth") || given("depth_rules"), &Value::Null);
    e.with_game(|g| g.notes.tournament = words)
}

/// Makes the tree's terminals pay the tournament model's values (general-sum).
fn set_payoffs(e: &mut Engine, p: &icm::Payoffs) -> Result<(), String> {
    e.with_game(|g| p.put_on(g))?
}

impl RunLimits {
    /// How `a` has its solve looked at on the way.
    fn of(a: &SolveArgs) -> RunLimits {
        RunLimits { check_every: a.check_every, check_timing: a.check_timing, spike_guard: a.spike_guard, spike_grace: a.spike_grace, settle: a.settle.clone(), ..Default::default() }
    }
}

impl SolveArgs {
    /// The settings as a call would give them, for an answer.
    fn said(&self) -> Value {
        let mut all = json!(self);
        let typed = |mut v: Value| {
            v.as_object_mut().into_iter().for_each(|m| m.retain(|_, v| !v.is_null()));
            v
        };
        all["device"] = json!(self.device);
        all["gpu_share"] = json!(self.gpu_share);
        all["seats"] = typed(json!(self.seats));
        typed(all)
    }

    /// What was typed, for a spot to keep: without where it is kept, how it is shown and what a file adds.
    fn typed(&self) -> Box<SolveArgs> {
        // (The FGS depth as the number it is solved with, whatever is the default by the time a file is opened.)
        Box::new(SolveArgs {
            equity: crate::equity::with_fgs_depth(&self.equity, ("table", json!(self.table))),
            board: theta_postflop::cards::board_as_written(&self.board),
            // The rules themselves, not a file's path: a save must load back after the file moved (review 2026-12-20 #18).
            runout_bets: runout::as_saved(&self.runout_bets),
            prune: self.prune.map(|p| p && weight::asked_in_vain(self).is_none()),
            // (`Kept::target` and `Kept::inputs` have them.)
            accuracy_of: None, parts_of_a_chip: None,
            threads: None, memory_mb: None, estimate_only: false, save: None, save_precision: None, handle: None, hands: false,
            build_only: false, saved: false, dead_rivers: None, opened: None, inputs: None, again: None, held: false,
            ..self.clone()
        })
    }

    /// Takes out what belongs to the machine it was solved on, not to the spot: of a file being written, and of one being opened (it may be another
    /// person's).
    fn without_machine(&mut self) {
        (self.device, self.gpu_share, self.threads, self.memory_mb) = (None, None, None, None);
        [&mut self.oop_range, &mut self.ip_range].into_iter().chain([&mut self.bunching, &mut self.equity].into_iter().flatten()).for_each(crate::inputs::without_paths);
    }

    /// Refuses a word that stands for one of a few, and a size, that no solve could read: of a file, whose tree is not built from these.
    fn check_words(&self) -> Result<(), String> {
        let in_words = |k: &str, r: Result<(), String>| r.map_err(|e| format!("{k}: {e}"));
        let cards = theta_postflop::cards::parse_board(&self.board).map_err(|e| format!("board: {e}"))?.len();
        if !(3..=5).contains(&cards) {
            return Err(format!("board: {cards} cards"));
        }
        in_words("pot, stack", check_amounts(self))?;
        in_words("oop_range", check_range(&self.oop_range))?;
        in_words("ip_range", check_range(&self.ip_range))?;
        in_words("small_blind, big_blind, ante", self.blinds().map(drop))?;
        for (k, x) in [("accuracy", self.accuracy), ("time_limit", self.time_limit), ("spike_grace", self.spike_grace)] {
            if x.is_some_and(|x| !(x.is_finite() && x >= 0.0)) {
                return Err(format!("{k}: {} is below 0", x.unwrap_or_default()));
            }
        }
        in_words("runout_bets", self.runout_bets.as_ref().map_or(Ok(()), |r| runout::parse(r, cards, &Default::default()).map(drop)))?;
        in_words("bets", bet_commands(&self.bets, cards).map(drop))?;
        in_words("allin_commit", allin_commit(&self.allin_commit).map(drop))?;
        in_words("settle", crate::settle::config(self.settle.as_ref(), false).map(drop))?;
        self.equity.as_ref().map_or(Ok(()), crate::equity::EquityArgs::check).map_err(|e| format!("equity.{e}"))?;
        self.check_seats().map_err(|e| e.context("seats"))?;
        in_words("bunching", self.bunching.as_ref().map_or(Ok(()), bunching::check))
    }

    /// Refuses seats no table has, and OOP and IP the wrong way round.
    fn check_seats(&self) -> Result<(), theta_runtime::error::Error> {
        let Some(seats) = &self.seats else { return Ok(()) };
        seats.check(self.is_heads_up())?;
        // (Who sits where said twice: one table, or another game than one of the two says.)
        let Some((stacks, places)) = self.table.as_ref().and_then(|t| Some((t.table_stacks.as_ref()?, t.seats?))) else { return Ok(()) };
        let table = theta_preflop::positions::Table { dealt_in: Some(stacks.len()), ..seats.table() };
        let names = [&seats.oop, &seats.ip].map(|name| table.named(name.as_deref()?));
        table.check_names(&places, &names).map_err(|e| bunching::wrong_seats("oop, ip", e))
    }

    /// Nobody was dealt in but the two in the pot, as the folds or the table say it.
    fn is_heads_up(&self) -> bool {
        let next_hands = self.equity.as_ref().is_some_and(|e| crate::equity::EquityArgs::read(e).is_ok_and(|e| e.plays_next_hands()));
        self.bunching.as_ref().is_some_and(bunching::nobody_folded) || self.table.as_ref().unwrap_or(&Default::default()).is_heads_up(next_hands)
    }
}

/// Every setting, null where nothing was typed: a file's form. (No `..`: a new setting is decided on here. What [`SolveArgs::typed`] takes out is not written.)
impl serde::Serialize for SolveArgs {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let SolveArgs {
            board, pot, stack, oop_range, ip_range, bets, cap, allin_threshold, allin_commit, runout_bets, tree_preset, chip_unit, rake, caps, cash, small_blind, big_blind, ante, ante_type,
            accuracy, max_iterations, algorithm, isomorphic, equity, table, bunching, seats, cfr_variant, prune, low_memory, storage, mode, time_limit, spike_guard,
            spike_grace, settle, check_timing, check_every,
            // (The machine's, not the spot's: in no file, `SolveArgs::without_machine`.)
            device: _, gpu_share: _, parts_of_a_chip: _, accuracy_of: _, threads: _, memory_mb: _, estimate_only: _, save: _, save_precision: _, handle: _, hands: _,
            build_only: _, saved: _, dead_rivers: _, opened: _, inputs: _, again: _, held: _,
        } = self;
        json!({
            "board": board, "pot": pot, "stack": stack, "oop_range": oop_range, "ip_range": ip_range, "bets": bets, "cap": cap, "allin_threshold": allin_threshold,
            "allin_commit": allin_commit, "runout_bets": runout_bets, "tree_preset": tree_preset, "chip_unit": chip_unit, "rake": rake, "caps": caps, "cash": cash,
            "small_blind": small_blind, "big_blind": big_blind, "ante": ante, "ante_type": ante_type, "accuracy": accuracy, "max_iterations": max_iterations, "algorithm": algorithm,
            "isomorphic": isomorphic, "equity": equity, "table": table, "bunching": bunching, "seats": seats, "cfr_variant": cfr_variant,
            "prune": prune, "low_memory": low_memory, "storage": storage, "mode": mode, "time_limit": time_limit, "spike_guard": spike_guard, "spike_grace": spike_grace, "settle": settle,
            "check_timing": check_timing, "check_every": check_every,
        }).serialize(s)
    }
}

/// Iterates until the number the spot stops by ([`Spot::stops_by`]) is at most `accuracy`% of the pot, `max` more iterations are
/// done, or the operation is cancelled. Reports progress between chunks.
fn run_solver(spot: &mut Spot, accuracy: f64, max: u64, check_every: Option<u64>, handle: Option<&str>) -> Result<Run, String> {
    // Looks and the spike guard as the spot's solve had them.
    let own = match &spot.kept.typed {
        Some(a) => RunLimits { check_every: check_every.or(a.check_every), ..RunLimits::of(a) },
        None => RunLimits { check_every, ..RunLimits::default() },
    };
    run_solver_with(spot, &RunLimits { accuracy, max, time_limit: None, ..own }, handle, None)
}

/// When a run stops: at `accuracy` % of the pot, after `max` iterations (counted from `start_at`), or after
/// `time_limit` seconds (checked between chunks). `start_at` > 0 continues a run that stopped there: the
/// chunks (and so the points where exploitability is measured) follow on as if it had never stopped.
#[derive(Default)]
struct RunLimits {
    accuracy: f64,
    max: u64,
    check_every: Option<u64>,
    /// `check_timing` ("predict" / "fixed"; None: THETA_CHECK_TIMING, else predict).
    check_timing: Option<CheckTiming>,
    time_limit: Option<f64>,
    start_at: u64,
    /// `spike_guard` / `spike_grace` (crate::spike_guard; None: the default of the spot's mode).
    spike_guard: Option<bool>,
    spike_grace: Option<f64>,
    /// `settle` (crate::settle; None: off).
    settle: Option<Value>,
}

/// Seconds theta's estimate gives a solve of `a` to `accuracy` (the tree is counted, not built).
fn estimated_seconds(a: &SolveArgs, accuracy: f64) -> Result<f64, String> {
    let mut e = Engine::new();
    let isomorphic = set_up_tree(&mut e, a, a.thetas())?.isomorphic;
    let est = e.estimate(a.threads.unwrap_or(0) as usize, accuracy.max(0.01))?;
    let per = if isomorphic { est.seconds_per_iteration_isomorphic } else { est.seconds_per_iteration };
    let scale = theta_preflop::tuning::speed("postflop_estimate_scale").map_or(1.0, |x| x.clamp(0.25, 4.0));
    let cards = crate::mode::board_cards(&a.board);
    let cost = bunching::expected_cost(a.bunching.as_ref(), &a.board, &mut e, est.hands, cards)?;
    Ok(cost.seconds + per * scale * cost.time_factor * est.iterations as f64)
}

/// Fast mode's tree: the call's own when theta's estimate reaches the Fast target within a third of the
/// time budget (the estimate is about 2x optimistic at 1-2 % of the pot, results/break_mode_2026-12-17), else
/// the first of crate::mode::SIMPLIFY_LEVELS that does (the last one if none does). Returns the arguments to
/// solve and what was simplified (null: nothing).
fn fast_tree(a: &SolveArgs) -> Result<(SolveArgs, Option<Simplified>), String> {
    if a.bets.is_none() && !a.thetas() {
        return Ok((a.clone(), None));
    }
    let accuracy = a.accuracy.unwrap_or(crate::mode::FAST_ACCURACY_PCT);
    let budget = a.time_limit.unwrap_or(crate::mode::FAST_TIME_LIMIT_S);
    let full = estimated_seconds(a, accuracy)?;
    if budget <= 0.0 || full <= budget / 3.0 {
        return Ok((a.clone(), None));
    }
    let cards = crate::mode::board_cards(&a.board);
    let streets = &STREETS[cards.clamp(3, 5) - 3..];
    let default = json!({"bet": "33,75", "raise": "60"});
    let mut last = None;
    for (i, level) in crate::mode::SIMPLIFY_LEVELS.iter().enumerate() {
        let mut b = a.clone();
        b.bets = Some(crate::mode::simplify_bets(&a.bets, *level, streets, &default));
        let cap = a.cap.or(a.caps.as_ref().and_then(|c| c.max_raises_per_street).map(|r| r + 1));
        b.cap = Some(cap.map_or(level.cap, |c| c.min(level.cap)));
        let secs = estimated_seconds(&b, accuracy)?;
        let text = crate::mode::simplification_text(a.bets.as_ref().unwrap_or(&json!({})), b.bets.as_ref().unwrap(), cap, b.cap.unwrap());
        // A level that leaves the tree as it is (the call's sizes are already that small) is no simplification.
        if text == "the same sizes" {
            continue;
        }
        let info = Simplified { level: i + 1, bets: json!(b.bets), cap: b.cap.unwrap_or(level.cap), text, est_seconds_full: full, est_seconds: secs };
        let fits = secs <= budget / 3.0;
        last = Some((b, Some(info)));
        if fits {
            break;
        }
    }
    // No level makes the tree smaller: the call's own tree (the time limit stops it).
    Ok(last.unwrap_or_else(|| (a.clone(), None)))
}

/// The memory a tree takes (`build_tree`) and what the machine has.
fn available_memory_mb(e: &mut Engine) -> Option<f64> {
    let text = e.cmd("show_memory").ok()?;
    text.lines().find_map(|l| l.strip_prefix("Available Phys Memory:")).and_then(|v| v.trim().trim_end_matches("MB").trim().parse::<f64>().ok())
}

fn run_solver_with(spot: &mut Spot, limits: &RunLimits, handle: Option<&str>, memory: Option<Estimate>) -> Result<Run, String> {
    let again = may_solve_on(spot, limits.max)?;
    if again {
        spot.engine.restart_solve()?;
        spot.kept.iterations = 0;
    }
    let (before, reduced) = (spot.kept.iterations, spot.engine.is_isomorphic().unwrap_or(false));
    let mut run = run_solver_guarded(spot, limits, handle, memory)?;
    if again {
        run.solved_from_the_start = Some("the cached answer held the strategies only".into());
    }
    if limits.max > 0 && spot.fast {
        let from = if run.gpu_failure.is_none() { before.min(spot.kept.iterations) } else { 0 };
        note_run(spot, &run, from, reduced);
    }
    Ok(run)
}

fn run_solver_guarded(spot: &mut Spot, limits: &RunLimits, handle: Option<&str>, memory: Option<Estimate>) -> Result<Run, String> {
    let started = Instant::now();
    let run = match run_solver_loop(spot, limits, handle, memory.clone(), None) {
        Err(Stopped::GpuFailed(why)) => after_gpu_failure(spot, limits, handle, memory, started, why),
        Err(Stopped::Error(e)) => Err(e),
        Ok(run) => Ok(run),
    };
    // The solve's threads (kept from chunk to chunk) go with the call, also on an error.
    spot.engine.release_pool();
    // Iterations after a nodelock change: the strategies are the nodelocked spot's again (averages restart with it).
    // The run's own count: the engine's iteration goes back (restart_averaging) after a nodelock change.
    if run.as_ref().is_ok_and(|r| r.iterations > limits.start_at) {
        spot.kept.stale = None;
    }
    run
}

/// Why a solve loop ended without an answer.
enum Stopped {
    Error(String),
    /// A GPU step failed (its error, or no trace of its work: theta-postflop `gpu_fault`): the rows are not to be used.
    GpuFailed(String),
}

impl From<String> for Stopped {
    fn from(e: String) -> Stopped {
        Stopped::Error(e)
    }
}

impl From<theta_runtime::error::Error> for Stopped {
    fn from(e: theta_runtime::error::Error) -> Stopped {
        Stopped::Error(e.into())
    }
}

/// The GPU failed in a solve: the game starts again from scratch (never from rows it left half updated) and is solved
/// on the CPU, the answer saying so; a device that was required (`gpu_only`, [`with_required_device`]) is an error.
fn after_gpu_failure(spot: &mut Spot, limits: &RunLimits, handle: Option<&str>, memory: Option<Estimate>, started: Instant, why: String) -> Result<Run, String> {
    let device = if spot.device.strict { "gpu_only" } else { spot.device.current().name() };
    spot.engine.restart_solve().map_err(|e| format!("the GPU failed during the solve ({why}); {e}"))?;
    spot.kept.iterations = 0;
    spot.results = spot_results(spot)?;
    if spot.device.strict || device::REQUIRED.with(|r| r.get()) {
        return Err(said::gpu().text(format!("{}{device}: the GPU failed during the solve: {why}", device::DEVICE_REFUSED)));
    }
    let lost = started.elapsed();
    let again = RunLimits { start_at: 0, time_limit: limits.time_limit.map(|t| (t - lost.as_secs_f64()).max(0.0)), settle: limits.settle.clone(), check_timing: limits.check_timing.clone(), ..*limits };
    let note = format!("the GPU failed during the solve ({why}); solved again from the start on the CPU");
    let mut run = match run_solver_loop(spot, &again, handle, memory, Some(note)) {
        Ok(run) => run,
        Err(Stopped::Error(e) | Stopped::GpuFailed(e)) => return Err(e),
    };
    run.gpu_failure = Some(GpuFailure { device: device.into(), error: why, lost_ms: lost.as_millis() as u64 });
    run.time_limit_s = limits.time_limit;
    Ok(run)
}

/// Game values and exploitability now: the fast walk for a fast spot (it knows terminal
/// payoffs and nodelocks), Pio's `calc_results` otherwise. That text counts what the hands of a nodelock on part of a range
/// could win too, which no solve can take away: the fast walk on such a spot of Pio's algorithms as well.
fn spot_results(spot: &mut Spot) -> Result<Results, String> {
    if spot.fast || spot.engine.holds_hands()? {
        let (r, gaps) = spot.engine.fast_results(spot.threads)?;
        spot.gaps = gaps;
        Ok(r)
    } else {
        let r = spot.engine.results()?;
        spot.gaps = [r.mes[0] - r.ev[0], r.mes[1] - r.ev[1]];
        Ok(r)
    }
}

impl Spot {
    /// The exploitability of the solve in % of the pot (of what it is worth, under a payout model).
    fn exploitability_pct(&self) -> f64 {
        self.results.exploitability / self.scale * 100.0
    }

    fn sides(&self) -> Sides {
        Sides::of(self.results.gain, self.scale, &bunching::two_seats(self.kept.typed.as_deref()))
    }
}

fn results_json(spot: &Spot) -> Value {
    let r = &spot.results;
    let mut out = json!({
        "game_value": {"oop": r.ev[0], "ip": r.ev[1]},
        "best_response": {"oop": r.mes[0], "ip": r.mes[1]},
        "exploitability": r.exploitability,
        "exploitability_pct": spot.exploitability_pct(),
        "gain": {"oop": spot.gaps[0], "ip": spot.gaps[1]},
        "units": if spot.general { "payouts" } else { "chips" },
        "pot_value": spot.scale,
        "algorithm": if spot.fast { "theta" } else { "pio" },
        "iterations": spot.kept.iterations,
        "isomorphic": spot.engine.is_isomorphic().unwrap_or(false),
    });
    spot.sides().put(&mut out);
    if let Some(method) = spot.payoffs.as_ref().and_then(|p| p.icm_method()) {
        out["icm_method"] = json!(method);
    }
    // Only when set: answers without a pending nodelock change are as before (`lock::Book::stale`).
    if let Some(why) = &spot.kept.stale {
        out["stale"] = json!(why);
    }
    // With the results wherever they are shown: of a solve, a nodelock, a file solved on.
    if let Some(why) = &spot.last_iterate_note {
        out["last_iterate_note"] = json!(why);
    }
    if let Some(why) = spot.exact.as_ref().map(|(_, why)| why).or(spot.storage_note.as_ref()) {
        out["storage_note"] = json!(why);
    }
    out
}

pub fn solve(args: &Value) -> Result<Output, String> {
    solve_and_read(args).map(|(_, out)| out)
}

/// [`solve`], with what the operations that solve several spots read of the answer.
pub(crate) fn solve_and_read(args: &Value) -> Result<(Answer, Output), String> {
    let a = read_call(args)?;
    let handle = a.handle.clone().filter(|h| !h.trim().is_empty()).unwrap_or_else(new_handle);
    check_save(&a)?;
    // Default on the handle of a Fast solve of the same question: continue it ("Exact", crate::mode).
    if !a.estimate_only && !is_fast(&a) {
        if let Some(out) = continue_fast(&a, &handle)? {
            return Ok(out);
        }
    }
    // Fast: a simpler tree where the full one would not reach the target in time.
    let (a, simplified) = if is_fast(&a) && !a.estimate_only { fast_tree(&a)? } else { (a, None) };
    let (mut spot, info) = build_and_solve(&a, Some(&handle))?;
    if a.estimate_only {
        let Info::Counted { estimate } = info else { return Err("the estimate is missing".into()) };
        let mut text = estimate.text();
        let mut json = json!({"estimate_only": true, "estimate": estimate});
        if let Some(w) = weight::asked_in_vain(&a) {
            text.push_str(&format!("\nwarning: {w}"));
            json["warnings"] = json!([w]);
        }
        return Ok((Answer::Counted(estimate), Output { json, text }));
    }
    let mut solved = info.solved()?;
    if simplified.is_some() {
        solved.run.simplified = simplified;
        // A simpler tree is another question: a Default solve cannot continue it.
        spot.fast_run = None;
    }
    finish_solve(spot, &a, handle, solved)
}

/// The result of a solve (new or continued): saves where asked, reports the root, keeps the spot open.
fn finish_solve(mut spot: Spot, a: &SolveArgs, handle: String, solved: Solved) -> Result<(Answer, Output), String> {
    let Solved { tree, run, warnings } = solved;
    let mut saved = None;
    let mut save_error = None;
    if let Some(path) = &a.save {
        // The tree is solved: whatever the file does (a full disk), the answer is given and the spot stays open to be saved again.
        match save_spot(&mut spot, path, a.save_precision == Some(Precision::Strategy16)) {
            Ok(v) => saved = Some(v),
            Err(e) => save_error = Some(e),
        }
    }
    let mut root = read_node(&mut spot, "r:0", vec![], a.hands)?;
    let mut out = results_json(&spot);
    let m = out.as_object_mut().unwrap();
    m.insert("handle".into(), json!(handle));
    m.insert("pot".into(), json!(spot.pot));
    m.insert("stack".into(), json!(spot.stack));
    m.insert("board".into(), json!(spot.board));
    m.insert("tree".into(), json!(tree));
    m.insert("run".into(), json!(run));
    let of_the_run = [run.device_warning.as_ref(), run.bunching.as_ref().and_then(|b| b.doubt.warning.as_ref())];
    let all: Vec<&String> = warnings.iter().chain(of_the_run.into_iter().flatten()).collect();
    if !all.is_empty() {
        m.insert("warnings".into(), json!(all));
    }
    // The spike guard's flag (crate::spike_guard): the grace ran out with the last iterate still spiking.
    if let Some(w) = &run.accuracy_warning {
        m.insert("accuracy_warning".into(), json!(w));
    }
    // The settled-root check's flag (crate::settle): a limit stopped the solve with the first decisions still moving.
    if let Some(w) = &run.settle_warning {
        m.insert("settle_warning".into(), json!(w));
    }

    if saved.is_some() {
        m.insert("saved".into(), json!(saved));
    }
    let mut text = format!("{}\n\n{}", results_text(&spot, &handle), root.text);
    if let Some(x) = a.caps.as_ref().and_then(CapsArgs::smallest_bet) {
        text.push_str(&format!("\n{}", min_bet::in_words(x)));
    }
    // A storage other than f32 (spots::storage): which and why.
    if let Some((est, st)) = run.estimate.iter().flatten().find_map(|e| Some((e, e.another_storage()?))) {
        text.push_str(&format!("\nstorage {st}: {}", est.storage_reason));
    }
    text.push_str(&run.bunching.as_ref().map_or(String::new(), bunching::run_text));
    let lines = [crate::accuracy::not_reached(&run), crate::spike_guard::run_text(&run), run.settle_warning.as_ref().map(|w| w.text())];
    lines.iter().flatten().for_each(|line| text.push_str(&format!("\n{line}")));
    warnings.iter().for_each(|w| text.push_str(&format!("\nwarning: {w}")));
    if let Some(e) = save_error {
        let then = format!("The solved spot is open as \"{handle}\": save it again (postflop_save)");
        text.push_str(&format!("\nwarning: {}", theta_runtime::unsaved::mark(m, &e, &then, |w| json!(w))));
    }
    m.insert("root".into(), root.json.take());
    let answer = run::Done { run, root, exploitability_pct: Some(spot.exploitability_pct()).filter(|x| x.is_finite()), sides: spot.sides(), iterations: spot.kept.iterations };
    register(Some(handle), spot);
    Ok((Answer::Solved(Box::new(answer)), Output { json: out, text }))
}

/// "Exact" after Fast (crate::mode): a Default solve whose handle holds a Fast solve of the same question on the
/// same tree continues it from where it stopped. The chunks and the points where exploitability is measured are
/// the ones a Default solve from scratch goes through, so the answer is the same (tests/fast_mode.rs), sooner.
/// None when there is nothing to continue (another question, a simpler tree, anything changed on the spot since, the
/// GPU, Pio's algorithms).
fn continue_fast(a: &SolveArgs, handle: &str) -> Result<Option<(Answer, Output)>, String> {
    let Some(found) = spots().get(handle).filter(|s| !s.is_poisoned()) else { return Ok(None) };
    let question = fast_question(a);
    {
        let s = found.lock().unwrap();
        let fits = s.fast_run.as_ref().is_some_and(|b| b.question == question)
            && s.fast
            && !s.upi_touched
            && !s.device.gpu
            && s.fast_run.as_ref().is_some_and(|b| s.engine.state().is_ok_and(|now| now == b.state));
        if !fits {
            return Ok(None);
        }
    }
    drop(found);
    let Some(found) = spots().remove(handle) else { return Ok(None) };
    let mut spot = match Arc::try_unwrap(found) {
        Ok(m) => m.into_inner().unwrap(),
        Err(arc) => {
            // In use elsewhere: put it back and solve anew.
            spots().insert(handle.to_string(), arc, 0);
            return Ok(None);
        }
    };
    if spot.spilled.is_some() {
        spot.reload()?;
    }
    let b = spot.fast_run.take().expect("checked above");
    let accuracy = a.accuracy.unwrap_or(crate::mode::default_accuracy_pct(crate::mode::board_cards(&a.board)));
    let limits = RunLimits {
        accuracy,
        max: a.max_iterations.unwrap_or(crate::mode::default_max_iterations(crate::mode::board_cards(&a.board))),
        time_limit: a.time_limit.filter(|t| *t > 0.0),
        start_at: b.done,
        ..RunLimits::of(a)
    };
    spot.kept.target.rule = a.accuracy_of.unwrap_or_default();
    // (The Fast run's own looks are not this one's.)
    spot.kept.target.pace = pace::Pace::of(&RunLimits::of(a), None, spot.last_iterate())?;
    let mut run = run_solver_with(&mut spot, &limits, Some(handle), b.estimate)?;
    spot.aimed(accuracy, limits.max, limits.time_limit, true);
    (run.continued_from, run.bunching) = (Some(b.done), b.bunching);
    // (An ante the call does not say was told by a save since: the spot keeps it.)
    let told = spot.kept.typed.as_ref().map_or((None, None), |b| (b.ante, b.ante_type));
    spot.kept.typed = Some(Box::new(SolveArgs { ante: a.ante.or(told.0), ante_type: a.ante_type.or(told.1), ..*a.typed() }));
    let warnings = notes::warnings(&spot, a)?;
    finish_solve(spot, a, handle.to_string(), Solved { tree: b.tree, run, warnings }).map(Some)
}

fn results_text(spot: &Spot, handle: &str) -> String {
    let r = &spot.results;
    format!(
        "{handle}: {} pot {} stack {}\nEV OOP {:.3}  IP {:.3} {}  exploitable for {:.4} {} ({:.3}% of the pot on average{}{}) after {} iterations",
        spot.board,
        spot.pot,
        spot.stack,
        r.ev[0],
        r.ev[1],
        if spot.general { "$" } else { "chips" },
        r.exploitability,
        if spot.general { "$" } else { "chips" },
        r.exploitability / spot.scale * 100.0,
        if spot.general { format!(", worth {:.3} $", spot.scale) } else { String::new() },
        spot.sides().words(spot.exploitability_pct(), 3).map_or(String::new(), |w| format!("; {w}")),
        spot.kept.iterations
    ) + &spot.storage_note.as_ref().map_or(String::new(), |note| format!("\n{note}"))
}

// ---------------------------------------------------------------- nodes

fn fmt_num(x: f64) -> String {
    if is_whole(x) {
        format!("{}", x.round() as i64)
    } else {
        format!("{x:.2}")
    }
}

/// A size's % of the pot as a menu name: whole percent, or one decimal where it is not near a whole one (`b33`,
/// `r32.9`).
fn fmt_pct(pct: f64) -> String {
    let r = pct.round();
    if (pct - r).abs() < 0.05 {
        format!("{}", r as i64)
    } else {
        format!("{pct:.1}")
    }
}

/// Each player's chips since the root when the street of the decision at `path` began: the largest bet token before
/// the path's last card (both players had matched it), 0 on the root's street. Tokens name the bettor's chips since
/// the root (`b696` on the turn after a 198 flop bet: 498 on the turn).
fn street_chips(path: &str) -> f64 {
    let toks: Vec<&str> = path.split(':').skip(2).collect();
    match toks.iter().rposition(|t| lock::is_card_name(t)) {
        Some(last) => toks[..last].iter().filter_map(|t| t.strip_prefix('b')?.parse::<f64>().ok()).fold(0.0, f64::max),
        None => 0.0,
    }
}

/// A card of a typed path as its node is named: "ah" is "Ah". Everything that keeps or reads a path goes by that name.
fn named_cards(path: &str) -> String {
    use theta_postflop::cards::{card_str, parse_card};
    path.split(':').map(|t| if t.len() == 2 { parse_card(t).map_or(t.into(), card_str) } else { t.into() }).collect::<Vec<String>>().join(":")
}

/// Follows an action line ("check, bet 33, call, Ah, bet 75") or takes a Pio path ("r:0:c:b33").
/// Returns the Pio path and a label per step.
fn resolve(spot: &mut Spot, line: &str) -> Result<(String, Vec<String>), String> {
    let line = line.trim();
    if line.starts_with("r:0") {
        return Ok((named_cards(line), vec![]));
    }
    let mut path = "r:0".to_string();
    let mut labels = Vec::new();
    for raw in line.split([',', '/', '>']).map(str::trim).filter(|s| !s.is_empty()) {
        let t = raw.to_ascii_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        let kind = spot.node(&path)?;
        let children = spot.children(&path)?;
        let choose = |m: &str| -> Result<String, String> { Ok(m.to_string()) };
        let next: String = match &kind {
            NodeKind::Chance { .. } => children
                .iter()
                .find(|c| c.eq_ignore_ascii_case(&t))
                .cloned()
                .ok_or_else(|| format!("at {path} a card is dealt: \"{raw}\" is not one of {}", children.join(" ")))?,
            NodeKind::End { what } => return Err(format!("the hand is over at {path} ({what}); \"{raw}\" cannot follow")),
            NodeKind::Decision { player, pot, invested, .. } => {
                let bets: Vec<(String, Action)> = children
                    .iter()
                    .filter(|c| c.starts_with('b'))
                    .map(|c| (c.clone(), spot.action(&path, c, *player, *pot, *invested)))
                    .collect();
                let options = || children.iter().map(|c| spot.action(&path, c, *player, *pot, *invested).label).collect::<Vec<_>>().join(", ");
                let no = || format!("no action \"{raw}\" at {path}; the choices are: {}", options());
                let words: Vec<&str> = t.split(' ').collect();
                match words[0] {
                    "f" | "fold" if children.iter().any(|c| c == "f") => choose("f")?,
                    "x" | "k" | "c" | "check" | "call" if children.iter().any(|c| c == "c") => choose("c")?,
                    "a" | "allin" | "all-in" | "jam" | "shove" | "all" => {
                        bets.iter().max_by(|x, y| x.1.to.partial_cmp(&y.1.to).unwrap()).map(|b| b.0.clone()).ok_or_else(no)?
                    }
                    w if (w.starts_with('b') || w.starts_with('r')) && w.len() > 1 && w[1..].parse::<f64>().is_ok() && words.len() == 1 => {
                        let tok = format!("b{}", &w[1..]);
                        if children.contains(&tok) { tok } else { return Err(no()) }
                    }
                    "bet" | "raise" | "b" | "r" => {
                        if bets.is_empty() {
                            return Err(no());
                        }
                        match words.get(1) {
                            None if bets.len() == 1 => bets[0].0.clone(),
                            None => return Err(format!("\"{raw}\" at {path}: which size? {}", options())),
                            Some(size) => {
                                let s = size.trim_end_matches('%');
                                let want: f64 = s.parse().map_err(|_| no())?;
                                bets.iter()
                                    .min_by(|x, y| {
                                        let d = |a: &Action| (a.pct_pot.unwrap_or(0.0) - want).abs();
                                        d(&x.1).partial_cmp(&d(&y.1)).unwrap()
                                    })
                                    .map(|b| b.0.clone())
                                    .unwrap()
                            }
                        }
                    }
                    _ => return Err(no()),
                }
            }
        };
        let label = match &kind {
            NodeKind::Decision { player, pot, invested, .. } => {
                let who = if *player == 0 { "OOP" } else { "IP" };
                format!("{who} {}", spot.action(&path, &next, *player, *pot, *invested).label)
            }
            _ => next.clone(),
        };
        labels.push(label);
        path = format!("{path}:{next}");
    }
    Ok((path, labels))
}

fn finite(x: f64) -> Value {
    if x.is_finite() {
        json!(x)
    } else {
        Value::Null
    }
}

fn row(rows: &Result<Vec<Vec<f64>>, String>, i: usize) -> Option<Vec<f64>> {
    rows.as_ref().ok().and_then(|r| r.get(i)).filter(|r| r.len() == NUM_COMBOS).cloned()
}

/// Weighted mean over hands. For an EV or an equity the weights are how often each hand is dealt there, reach x the opponent's combos it leaves
/// (`hand_ev_weight` of [`player_view`]; x how often it takes the action, for an action's EV); for a frequency the reach
/// alone. A hand that meets no combo of the opponent has weight 0 and no EV: it is left out.
fn mean(values: &[f64], weights: &[f64], idx: &[usize]) -> Option<f64> {
    let (mut s, mut w) = (0.0, 0.0);
    for &i in idx {
        if weights[i] > 0.0 && values[i].is_finite() {
            s += values[i] * weights[i];
            w += weights[i];
        }
    }
    (w > 0.0).then(|| s / w)
}

/// A number or null.
fn opt(x: Option<f64>) -> Value {
    x.map(finite).unwrap_or(Value::Null)
}

impl action::Worth {
    fn of(v: &tp_eqr::Values, chip_ev: Option<Option<f64>>, combos: Option<f64>) -> action::Worth {
        let number = |x: Option<f64>| x.filter(|x| x.is_finite());
        action::Worth { ev: number(v.ev), eq: number(v.eq), eqr: number(v.eqr), combos, chip_ev, icm_units: None }
    }
}

/// A player at a node: what the answer says, and the rows of 1326 it is of (NaN where a hand has no value).
struct View {
    json: Value,
    rows: action::Rows,
    hand_eqr: Vec<Option<f64>>,
    hand_chip_ev: Option<Vec<f64>>,
    combos: f64,
    values: action::Worth,
    /// By hand class, in the order of the grid.
    classes: Vec<(String, action::Worth)>,
}

/// One player's range, EVs and equities at a node. `at`: at a decision, this player's EQR pot P
/// (theta_postflop::eqr::eqr_pot) and what he has put in since the root. `per_class`: also the
/// values per hand class (`class_values`).
fn player_view(spot: &mut Spot, who: usize, path: &str, at: Option<(f64, f64)>, per_class: bool) -> View {
    let range = row(&spot.range(who, path), 0).unwrap_or_else(|| vec![0.0; NUM_COMBOS]);
    // Under a payout model (ICM, bounties) the engine's own reader gives EVs in payout units;
    // calc_ev (Pio's reader) is in chips.
    let ev_rows = if spot.general {
        spot.engine.node_evs(path, who).map(|(ev, w)| {
            let m = w.iter().zip(&range).map(|(&w, &r)| if r > 0.0 { w / r } else { 0.0 }).collect();
            vec![ev, m]
        })
    } else {
        spot.chip_ev(who, path)
    };
    let eq_rows = spot.equity(who, path);
    let all: Vec<usize> = (0..NUM_COMBOS).collect();
    let combos: f64 = range.iter().sum();
    let mut v = json!({"combos": combos, "ev": null, "equity": null}); // filled below (key order kept)
    let (hand_ev, hand_eq) = (row(&ev_rows, 0), row(&eq_rows, 0));
    v["range"] = json!(range);
    v["hand_ev"] = json!(hand_ev);
    v["hand_equity"] = json!(hand_eq);
    // EV / EQ / EQR (theta_postflop::eqr): averages weighted by reach x matchups. Under a payout
    // model EV is in payout units and EQR comes from the chip EV of the same strategies.
    let nan = || vec![f64::NAN; NUM_COMBOS];
    let ev = hand_ev.clone().unwrap_or_else(nan);
    let eq = hand_eq.clone().unwrap_or_else(nan);
    let weight: Vec<f64> = match row(&ev_rows, 1) {
        Some(m) if spot.general => m.iter().zip(&range).map(|(m, r)| m * r).collect(),
        Some(w) => w,
        None => vec![0.0; NUM_COMBOS],
    };
    v["hand_ev_weight"] = json!(weight);
    let chip = if spot.general { row(&spot.chip_ev(who, path), 0) } else { None };
    let eqr_ev = chip.clone().unwrap_or_else(|| if spot.general { nan() } else { ev.clone() });
    let (pot, invested) = at.unwrap_or((f64::NAN, 0.0));
    let range_values = tp_eqr::values(&ev, &eqr_ev, &eq, &weight, 0..NUM_COMBOS, invested, pot);
    let values = action::Worth::of(&range_values, chip.as_ref().map(|c| mean(c, &weight, &all)), None);
    v["values"] = json!(values);
    // The older `ev` and `equity` are the same averages (weights: reach x matchups, once).
    v["ev"] = json!(values.ev);
    v["equity"] = json!(values.eq);
    let hand_eqr = tp_eqr::hand_eqr(&eqr_ev, &eq, &weight, invested, pot);
    v["hand_eqr"] = json!(hand_eqr.iter().map(|x| opt(*x)).collect::<Vec<_>>());
    if let Some(c) = &chip {
        v["hand_chip_ev"] = json!(c.iter().map(|&x| finite(x)).collect::<Vec<_>>());
    }
    // Per hand class (with hands), and the inputs node_report reuses for the acting player's grid.
    // The hands of each class in one pass (not one scan of the 1326 per class).
    let mut by_class: std::collections::HashMap<&str, Vec<usize>> = std::collections::HashMap::new();
    for i in (0..NUM_COMBOS).filter(|&i| range[i] > 0.0) {
        by_class.entry(spot.classes[i].as_str()).or_default().push(i);
    }
    let mut classes = vec![];
    for c in grid_classes().into_iter().filter(|_| per_class) {
        let Some(idx) = by_class.get(c.as_str()) else { continue };
        let of = tp_eqr::values(&ev, &eqr_ev, &eq, &weight, idx.iter().copied(), invested, pot);
        classes.push((c, action::Worth::of(&of, chip.as_ref().map(|ch| mean(ch, &weight, idx)), Some(idx.iter().map(|&i| range[i]).sum()))));
    }
    View { json: v, rows: action::Rows { range, ev: hand_ev, equity: hand_eq, dealt: weight }, hand_eqr, hand_chip_ev: chip, combos, values, classes }
}

/// The decision at `path`'s street (for theta_postflop::eqr::eqr_pot): what each player had put in
/// since the root when the street began (equal for both: every bet was called; 0 on the spot's
/// first street), and each player's chips on the street at his latest decision on it up to and
/// including `path` (0 if he has not decided on it yet). Reads the decisions after the last dealt card.
fn street_decisions(spot: &mut Spot, path: &str) -> Result<(f64, [f64; 2]), String> {
    let tokens = theta_postflop::tree::path_tokens(path)?;
    let first = tokens.iter().rposition(|t| lock::is_card_name(t)).map_or(0, |i| i + 1);
    let prefix = |k: usize| if k == 0 { "r:0".to_string() } else { format!("r:0:{}", tokens[..k].join(":")) };
    let (mut start, mut decided) = (None, [0.0; 2]);
    for k in first..=tokens.len() {
        let p = prefix(k);
        match spot.node(&p)? {
            NodeKind::Decision { player, invested, .. } => {
                let s = *start.get_or_insert(invested[0].min(invested[1]));
                decided[player] = invested[player] - s;
            }
            other => return Err(format!("{p}: a decision was expected on the street, found {other:?}")),
        }
    }
    Ok((start.unwrap_or(0.0), decided))
}

#[cfg(test)]
fn node_report(spot: &mut Spot, path: &str, labels: Vec<String>, with_hands: bool) -> Result<Value, String> {
    read_node(spot, path, labels, with_hands).map(|n| n.json)
}

/// Everything about one node, as an answer says it and as the program reads it. `with_hands` adds every hand of the player to act.
fn read_node(spot: &mut Spot, path: &str, labels: Vec<String>, with_hands: bool) -> Result<action::Node, String> {
    let kind = spot.node(path)?;
    // At a decision: each player's EQR pot P (GTO Wizard's, theta_postflop::eqr::eqr_pot: the
    // street's starting pot + his chips on this street + his chips on it at his latest decision:
    // facing a bet, those chips twice) and what he has put in since the root.
    let at = match &kind {
        NodeKind::Decision { pot, invested, .. } => {
            let (start, decided) = street_decisions(spot, path)?;
            let street_pot = pot + 2.0 * start;
            Some(([0, 1].map(|who| tp_eqr::eqr_pot(street_pot, invested[who] - start, decided[who])), *invested))
        }
        _ => None,
    };
    let actor = match &kind {
        NodeKind::Decision { player, .. } => Some(*player),
        _ => None,
    };
    let mut views = [0, 1].map(|who| player_view(spot, who, path, at.map(|(p, inv)| (p[who], inv[who])), with_hands || actor == Some(who)));
    let mut node = action::Node {
        json: Value::Null, path: path.into(), line: labels, kind: kind.clone(), actions: vec![], hands: vec![],
        combos: views.each_ref().map(|v| v.combos), dealt: views.each_ref().map(|v| v.rows.dealt.iter().filter(|x| x.is_finite()).sum()),
        values: views.each_mut().map(|v| std::mem::take(&mut v.values)), rows: views.each_mut().map(|v| std::mem::take(&mut v.rows)), behind: [0.0; 2], to_call: 0.0, pot_value: 0.0, eqr_pot: at.map_or([f64::NAN; 2], |x| x.0),
        locked: false, ev_units: if spot.general { "payout" } else { "chips" }, cards: 0, text: String::new(),
    };
    // ICM EV units ($EV against folding now, CSTE, CSTE % of pot, TEQ) under a payout model built here.
    let units = match (&spot.payoffs, &kind) {
        (Some(pay), NodeKind::Decision { pot, invested, .. }) => IcmUnits::of(pay, spot.pot, pot + invested[0] + invested[1], *invested, node.values.each_ref().map(|v| v.ev)).transpose(),
        _ => None,
    };
    let in_units = |ev: Option<f64>, who: usize| units.as_ref().and_then(|u| u.as_ref().ok()).map(|u| u.json(ev, who));
    let mut out = json!({"path": path, "line": node.line, "ev_units": node.ev_units});
    if let Some((p, _)) = at {
        out["eqr_pot"] = json!({"oop": p[0], "ip": p[1]});
    }
    if spot.general {
        out["ev_note"] = json!("node, action and hand EVs are in payout units, as the game values");
        out["eqr_note"] = json!("EQR is taken from the chip EV of the same strategies (chip_ev, in chips): under a payout model the EV in payout units has no pot share");
    }
    let class_grid = |range: &[f64], classes: &[String]| -> Map<String, Value> {
        let mut m = Map::new();
        for c in grid_classes() {
            let w: f64 = (0..NUM_COMBOS).filter(|&i| classes[i] == c).map(|i| range[i]).sum();
            if w > 0.0 {
                m.insert(c, json!(w));
            }
        }
        m
    };
    out["type"] = json!(kind.name());
    match &kind {
        NodeKind::End { what } => {
            out["what"] = json!(what);
        }
        NodeKind::Chance { board } => {
            out["board"] = json!(board);
            let cards = spot.children(path)?;
            node.cards = cards.len();
            out["cards"] = json!(cards);
        }
        NodeKind::Decision { player, board, pot, invested } => {
            let p = *player;
            let name = if p == 0 { "OOP" } else { "IP" };
            let children = spot.children(path)?;
            let actions = spot.actions(path)?;
            let strat = spot.strategy(path)?;
            if strat.len() != children.len() {
                return Err(format!("show_strategy {path}: {} rows for {} actions", strat.len(), children.len()));
            }
            // (A combo the board blocks has NaN in the rows: mean() skips it.)
            let View { hand_eqr: eqr, hand_chip_ev: chip, classes, .. } = &views[p];
            let action::Rows { range, ev, equity: eq, dealt } = &node.rows[p];
            // EV of each hand after each action: calc_ev of the player to act at the child.
            let action_ev: Vec<Option<Vec<f64>>> = children
                .iter()
                .map(|c| {
                    let child = format!("{path}:{c}");
                    if spot.general {
                        spot.engine.node_evs(&child, p).ok().map(|(ev, _)| ev)
                    } else {
                        row(&spot.chip_ev(p, &child), 0)
                    }
                })
                .collect();
            let all: Vec<usize> = (0..NUM_COMBOS).collect();
            node.actions = action::taken(actions, &strat, range, &all);
            for (k, a) in node.actions.iter_mut().enumerate() {
                a.ev = action_ev[k].as_ref().map(|aev| mean(aev, &(0..NUM_COMBOS).map(|i| dealt[i] * strat[k][i]).collect::<Vec<_>>(), &all));
            }
            // The 13x13 grid of the player to act.
            let mut grid = Map::new();
            for c in grid_classes() {
                let idx: Vec<usize> = (0..NUM_COMBOS).filter(|&i| spot.classes[i] == c && range[i] > 0.0).collect();
                if idx.is_empty() {
                    continue;
                }
                let combos: f64 = idx.iter().map(|&i| range[i]).sum();
                let freqs: Vec<Value> = (0..children.len()).map(|k| mean(&strat[k], range, &idx).map(finite).unwrap_or(Value::Null)).collect();
                let mut cell = json!({"combos": combos, "strategy": freqs});
                let cell_ev = ev.as_ref().map(|ev| mean(ev, dealt, &idx));
                if let Some(ev) = cell_ev {
                    cell["ev"] = opt(ev);
                }
                if let Some(eq) = eq {
                    cell["equity"] = mean(eq, dealt, &idx).map(finite).unwrap_or(Value::Null);
                }
                let aevs: Vec<Value> = action_ev
                    .iter()
                    .enumerate()
                    .map(|(k, aev)| match aev {
                        Some(aev) => {
                            let w: Vec<f64> = (0..NUM_COMBOS).map(|i| dealt[i] * strat[k][i]).collect();
                            mean(aev, &w, &idx).map(finite).unwrap_or(Value::Null)
                        }
                        None => Value::Null,
                    })
                    .collect();
                cell["action_ev"] = json!(aevs);
                // EQR (and the chip EV it comes from under a payout model): theta_postflop::eqr.
                let cv = classes.iter().find(|x| x.0 == c).map(|x| &x.1);
                cell["eqr"] = json!(cv.and_then(|v| v.eqr));
                if spot.general {
                    cell["chip_ev"] = json!(cv.and_then(|v| v.chip_ev));
                }
                if let Some(u) = in_units(cell_ev.flatten(), p) {
                    cell["icm_units"] = u;
                }
                grid.insert(c, cell);
            }
            out["player"] = json!(name);
            out["board"] = json!(board);
            out["pot"] = json!(pot + invested[0] + invested[1]);
            // The pot in the unit of the EVs: prize money under a payout model (the root's value per chip).
            node.pot_value = if spot.general { (pot + invested[0] + invested[1]) * spot.scale / spot.pot } else { pot + invested[0] + invested[1] };
            out["pot_value"] = json!(node.pot_value);
            out["invested"] = json!({"oop": invested[0], "ip": invested[1]});
            node.to_call = invested[0].max(invested[1]) - invested[p];
            out["to_call"] = json!(node.to_call);
            // The street began with both players level at what the last one had put in.
            let before = street_chips(path);
            node.behind = invested.map(|x| spot.tree_stack - x);
            out["behind"] = json!({"oop": node.behind[0], "ip": node.behind[1]});
            out["pot_start"] = json!(pot + 2.0 * before);
            out["spr"] = finite((spot.tree_stack - before) / (pot + 2.0 * before));
            node.locked = spot.kept.locked.iter().any(|l| l == path);
            out["locked"] = json!(node.locked);
            // Strategies from before a nodelock change no solve has followed yet (`lock::Book::stale`).
            if let Some(why) = &spot.kept.stale {
                out["stale"] = json!(why);
            }
            out["actions"] = json!(node.actions);
            out["grid"] = Value::Object(grid);
            if with_hands {
                node.hands = (0..NUM_COMBOS).filter(|&i| range[i] > 0.0).map(|i| action::Hand {
                    at: i, weight: range[i], equity: eq.as_ref().map(|e| e[i]).filter(|x| x.is_finite()),
                    strategy: strat.iter().map(|r| if r[i].is_finite() { r[i] } else { 0.0 }).collect(),
                    action_ev: action_ev.iter().map(|a| a.as_ref().map_or(f64::NAN, |a| if a[i].is_finite() { a[i] } else { f64::NAN })).collect(),
                }).collect();
                let hands: Vec<Value> = (0..NUM_COMBOS)
                    .filter(|&i| range[i] > 0.0)
                    .map(|i| {
                        let mut h = json!({
                            "hand": spot.hands[i], "weight": range[i], "ev_weight": dealt[i],
                            "strategy": strat.iter().map(|r| finite(r[i])).collect::<Vec<_>>(),
                            "ev": ev.as_ref().map(|e| finite(e[i])),
                            "equity": eq.as_ref().map(|e| finite(e[i])),
                            "action_ev": action_ev.iter().map(|a| a.as_ref().map(|a| finite(a[i]))).collect::<Vec<_>>(),
                            "eqr": opt(eqr[i]),
                        });
                        if spot.general {
                            h["chip_ev"] = json!(chip.as_ref().map(|e| finite(e[i])));
                        }
                        if let Some(u) = in_units(ev.as_ref().map(|e| e[i]), p) {
                            h["icm_units"] = u;
                        }
                        h
                    })
                    .collect();
                out["hands"] = json!(hands);
            }
        }
    }
    let ranges_of = node.rows.each_ref().map(|r| class_grid(&r.range, &spot.classes));
    if let Some(u) = &units {
        out["icm_units"] = u.as_ref().map_or_else(|e| json!({"error": e}), |u| u.said.clone());
    }
    node.text = node_text(&node, at.map(|x| x.0));
    // Ranges per class for both players; the 1326 rows only on request.
    let mut ranges = Map::new();
    for (who, (View { json: mut v, classes, .. }, grid)) in views.into_iter().zip(ranges_of).enumerate() {
        let m = v.as_object_mut().unwrap();
        if with_hands {
            let class_values = classes.into_iter().map(|(c, x)| {
                let icm_units = in_units(x.ev, who);
                (c, json!(action::Worth { icm_units, ..x }))
            });
            m.insert("class_values".into(), Value::Object(class_values.collect()));
        }
        m.insert("grid".into(), Value::Object(grid));
        if !with_hands {
            for k in ["range", "hand_ev", "hand_equity", "hand_eqr", "hand_chip_ev", "hand_ev_weight"] {
                m.remove(k);
            }
        } else {
            for k in ["hand_ev", "hand_equity"] {
                if let Some(Value::Array(a)) = m.get_mut(k) {
                    for x in a.iter_mut() {
                        if !x.as_f64().is_some_and(f64::is_finite) {
                            *x = Value::Null;
                        }
                    }
                }
            }
        }
        ranges.insert(if who == 0 { "oop".into() } else { "ip".into() }, v);
    }
    out["players"] = Value::Object(ranges);
    node.json = out;
    Ok(node)
}

/// The ICM EV units of a decision (theta_preflop::evunits: GTO Wizard's CSTE, CSTE % of pot, TEQ and $EV against folding).
struct IcmUnits {
    basis: evunits::UnitsBasis,
    /// Each player's value of folding now.
    fold: [f64; 2],
    /// `icm_units`: the basis (chips in play = every stack + the pot, prizes left, the pot now, the table $EV = OOP's + IP's $EV here), the values of
    /// folding and each player's range in the units.
    said: Value,
}

impl IcmUnits {
    /// None: a model without a plain ladder (milestone satellites). `ev`: each player's range's.
    fn of(pay: &icm::Payoffs, spot_pot: f64, pot_now: f64, invested: [f64; 2], ev: [Option<f64>; 2]) -> Result<Option<IcmUnits>, String> {
        let Some(parts) = pay.units_parts(spot_pot) else { return Ok(None) };
        let (chips, prizes) = parts?;
        let [oop, ip] = ev.map(|x| x.filter(|x| x.is_finite()));
        // Missing (a player with no range): no table $EV, so no TEQ.
        let table_ev = oop.zip(ip).map_or(0.0, |(a, b)| a + b);
        let basis = evunits::UnitsBasis::new(chips, prizes, pot_now, table_ev)?;
        let fold = [pay.fold_value(0, invested, pot_now)?, pay.fold_value(1, invested, pot_now)?];
        let said = json!({
            "chips_in_play": chips, "prizes_left": prizes, "pot": pot_now, "table_ev": table_ev,
            "chips_per_payout": basis.chips_per_dollar(),
            // One payout unit in each unit: every unit is linear in $EV, so a reader converts any EV of this node
            // (an action's, a combo's) as (EV - fold value) x this.
            "per_payout": units_json(&basis, Some(1.0)),
            "fold_value": {"oop": fold[0], "ip": fold[1]},
            "oop": units_json(&basis, oop.map(|x| x - fold[0])),
            "ip": units_json(&basis, ip.map(|x| x - fold[1])),
            "note": "usd: EV in payout units minus the player's value of folding now; cste = usd x chips_in_play / prizes_left (chips in play: every stack behind plus the pot; prizes left: places 1 to the players left, bounties not included); cste_pot = cste / pot (1 = 100%); teq = usd / table_ev (OOP's + IP's EV here)",
        });
        Ok(Some(IcmUnits { basis, fold, said }))
    }

    /// An EV of `who` in payout units (None, or no number: null) against folding now.
    fn json(&self, ev: Option<f64>, who: usize) -> Value {
        units_json(&self.basis, ev.filter(|x| x.is_finite()).map(|x| x - self.fold[who]))
    }
}

fn units_json(basis: &evunits::UnitsBasis, gain: Option<f64>) -> Value {
    match gain.map(|x| basis.units(x)) {
        Some(Ok(u)) => json!({"usd": finite(u.usd), "cste": finite(u.cste), "cste_pot": opt(u.cste_pot), "teq": opt(u.teq)}),
        _ => Value::Null,
    }
}

fn node_text(node: &action::Node, eqr_pot: Option<[f64; 2]>) -> String {
    let line = &node.line;
    let mut s = format!("{}{}\n", node.path, if line.is_empty() { String::new() } else { format!("  ({})", line.join(", ")) });
    let ev = |x: Option<f64>| x.filter(|x| x.is_finite()).map_or("-".into(), |x| format!("{x:.3}"));
    match &node.kind {
        NodeKind::Decision { player, board, pot, invested } => {
            let who = ["OOP", "IP"][*player];
            s.push_str(&format!("{who} to act on {board}, pot {}, to call {}\n", fmt_num(pot + invested[0] + invested[1]), fmt_num(node.to_call)));
            for a in &node.actions {
                s.push_str(&format!("  {:<20} {:>6.1}%   EV {}\n", a.action.label, a.frequency.unwrap_or(0.0) * 100.0, ev(a.ev.flatten())));
            }
        }
        NodeKind::Chance { board } => s.push_str(&format!("card dealt to {board}: {}\n", node.cards)),
        NodeKind::End { what } => s.push_str(&format!("end: {what}\n")),
    }
    let side = |p: usize| format!("{} combos, EV {}, equity {}", format_args!("{:.1}", node.combos[p]), ev(node.values[p].ev), ev(node.values[p].eq));
    s.push_str(&format!("OOP {}   IP {}", side(0), side(1)));
    // EQR at a decision (theta_postflop::eqr): pot-share EV / (EQ x P), P GTO Wizard's pot.
    if let Some(pots) = eqr_pot {
        let r = |p: usize| node.values[p].eqr.map_or("-".into(), |x| format!("{:.1}%", x * 100.0));
        let pot = |p: usize| Some(pots[p]).filter(|x| x.is_finite()).map_or("-".into(), fmt_num);
        s.push_str(&format!("\nEQR (EV as a share of the pot / (equity x P)): OOP {} (P {})   IP {} (P {})", r(0), pot(0), r(1), pot(1)));
    }
    s
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeArgs {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    line: String,
    #[serde(default)]
    hands: bool,
}

pub fn node_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["line"],
        "properties": {
            "handle": {"type": "string", "description": "A spot solved by postflop_solve (or loaded)."},
            "file": {"type": "string", "description": "Instead of handle: a saved .theta file, kept open under \"file:<path>\" and read again when it was written again."},
            "line": {"type": "string", "description": "The actions from the root, comma separated: \"check, bet 33, call, Ah, bet 75\" (\"bet 33\" is the size nearest 33% of the pot, \"b120\" bets to 120 chips invested, \"allin\", \"x\"/\"check\", \"c\"/\"call\", \"f\"/\"fold\", a card for a chance node), or a Pio path \"r:0:c:b33:c:Ah\". \"\" is the root."},
            "hands": {"type": "boolean", "default": false, "description": "Also every hand: weight, strategy, EV, equity, EV of each action, and both players' 1326 rows."},
        }
    })
}

/// A node of an open spot or a file, for the operations that read several, and the spot's name.
pub(crate) fn node_at(handle: &Option<String>, file: &Option<String>, line: &str, hands: bool) -> Result<(String, action::Node), String> {
    let (handle, spot) = spot_for(handle, file)?;
    let mut spot = spot.lock().unwrap();
    let (path, labels) = resolve(&mut spot, line)?;
    Ok((handle, read_node(&mut spot, &path, labels, hands)?))
}

pub fn node(args: &Value) -> Result<Output, String> {
    let a: NodeArgs = crate::parse(args)?;
    let (handle, spot) = spot_for(&a.handle, &a.file)?;
    let mut spot = spot.lock().unwrap();
    let (path, labels) = resolve(&mut spot, &a.line)?;
    let action::Node { json: mut n, text, .. } = read_node(&mut spot, &path, labels, a.hands)?;
    n["handle"] = json!(handle);
    n["results"] = results_json(&spot);
    if a.handle.is_none() && !spot.file_notes.is_empty() {
        n["file_notes"] = json!(spot.file_notes);
    }
    Ok(Output { json: n, text })
}

/// A decision of an open spot, as `postflop_node` has it, and one hand there.
pub(crate) struct Decision {
    pub actions: Vec<action::Taken>,
    pub to_call: f64,
    /// Its name as the spot has it; none: not in the range there, or not asked for.
    pub hand: Option<(String, action::Hand)>,
}

/// None: no decision (a card, or the end of the hand).
pub(crate) fn decision(handle: &str, path: &str, hand: Option<&str>) -> Result<Option<Decision>, String> {
    let spot = get(handle)?;
    let mut spot = spot.lock().unwrap();
    if !matches!(spot.node(path)?, NodeKind::Decision { .. }) {
        return Ok(None);
    }
    let node = read_node(&mut spot, path, vec![], hand.is_some())?;
    let hand = hand.and_then(|h| node.hands.into_iter().find(|x| same_combo(&spot.hands[x.at], h))).map(|x| (spot.hands[x.at].clone(), x));
    Ok(Some(Decision { actions: node.actions, to_call: node.to_call, hand }))
}

/// The steps of `path` after the root: the path each is made at, and its token.
fn steps(path: &str) -> Vec<(String, &str)> {
    let tokens: Vec<&str> = path.split(':').collect();
    (2..tokens.len()).map(|at| (tokens[..at].join(":"), tokens[at])).collect()
}

/// The decisions on the way to `path`, from the first; not `path` itself.
fn decisions_before(spot: &mut Spot, path: &str) -> Result<Vec<String>, theta_runtime::error::Error> {
    let mut decisions = Vec::new();
    for (before, _) in steps(path) {
        if matches!(spot.node(&before)?, NodeKind::Decision { .. }) {
            decisions.push(before);
        }
    }
    Ok(decisions)
}

/// "AhKd" and "KdAh" are one combo.
pub(crate) fn same_combo(a: &str, b: &str) -> bool {
    a == b || (a.len() == 4 && b.len() == 4 && a[..2] == b[2..] && a[2..] == b[..2])
}

// ---------------------------------------------------------------- save, load, close

fn sidecar(path: &str) -> String {
    format!("{path}.theta.json")
}

/// The pot, board and effective stack of the tree in the engine (`show_tree_params`).
fn read_params(e: &mut Engine) -> Result<(f64, f64, String), String> {
    let text = e.cmd("show_tree_params")?;
    let mut pot = 0.0;
    let mut board = String::new();
    for line in text.lines() {
        if let Some(b) = line.strip_prefix("board:") {
            board = b.split_whitespace().collect();
        } else if let Some(p) = line.strip_prefix("pot:") {
            pot = p.split_whitespace().filter_map(|x| x.parse::<f64>().ok()).sum();
        }
    }
    let stack = e.cmd("show_effective_stack")?.trim().parse::<f64>().unwrap_or(0.0);
    Ok((pot, stack, board))
}

/// The rake of a built tree.
fn set_rake(e: &mut Engine, inputs: &resolved::Inputs) -> Result<(), String> {
    if let Some(r) = &inputs.rake {
        if let Err(e2) = r.check() {
            let _ = e.cmd("free_tree");
            return Err(e2.into());
        }
        e.cmd(&format!("set_rake {} {}", r.fraction, r.cap.unwrap_or(1e9)))?;
        // (That command reads 32-bit numbers: the game has the list's, whichever algorithm it is for. `Rake::as_pio_reads`.)
        e.with_game(|g| r.put_on(g))??;
    }
    Ok(())
}

/// The settings theta wrote beside the `.cfr` at `path`.
fn cfr_settings(path: &str) -> Result<Value, String> {
    let beside = sidecar(path);
    let alone = |why: &str, there: bool| {
        said::file_settings(path, there).text(format!("{path}: {why}. Theta opens a .cfr with the settings file it wrote beside it: put that next to it, solve the spot again, or set the spot up with upi commands and load_tree there"))
    };
    let text = match std::fs::read_to_string(&beside) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(alone(&format!("its settings file {beside} is missing"), false)),
        Err(e) => return Err(said::file(&beside, &e).text(format!("{beside}: {e}"))),
    };
    let mut meta: Value = serde_json::from_str(&text).map_err(|e| said::file_unreadable(&beside).text(format!("{beside}: {e}")))?;
    if !meta["spot"].is_object() {
        return Err(alone(&format!("its settings file {beside} does not say how the spot was set up"), true));
    }
    meta.get_mut("spot").map_or(Ok(()), crate::equity::saved_fgs_depth)?;
    Ok(meta)
}

/// A file of a spot (`.theta`: [`opening`]; `.cfr`: here), or with `resolve_again` its settings solved anew.
/// `plain`: solved anew without what the file has nodelocked, its bonuses and its trusted read.
fn load_spot(path: &str, resolve_again: bool, plain: bool, device: Option<Wanted>) -> Result<Spot, String> {
    std::fs::metadata(path).map_err(|e| said::file(path, &e).text(format!("{path}: {e}")))?;
    if theta_postflop::multiway::save::file_kind(path) == Some(theta_runtime::stored::header::MULTIWAY) {
        return Err(said::file_kind("a pot with three or more players", Some("3-way")).text(format!("{path} is a multiway game: open it with postflop_load_multiway")));
    }
    if theta_save::native::is_theta_file(path) {
        let own = opening::Own::on(device);
        return if resolve_again { opening::solve_again(path, plain, own) } else { opening::open(path, own, opening::Take::All) };
    }
    if path.ends_with(".theta") {
        return Err(said::file_unreadable(path).text(format!("{path}: not a .theta file, or its first bytes are damaged")));
    }
    // (Before anything is built: without its settings a .cfr was compared with an empty session's tree and called damaged, until 2026-12-26.)
    let meta = cfr_settings(path)?;
    let built = weight::noted(&meta);
    let mut unpruned = None;
    let mut contents = contents::Contents::read(&meta, &Value::Null, path)?.0;
    if let Some(a) = &mut contents.kept.typed {
        weight::keep(a, built.filter(|g| *g > 0));
        unpruned = weight::asked_in_vain(a);
        a.prune = a.prune.map(|p| p && unpruned.is_none());
        // (The table is seated again below: as the file's list says, never as a new call's. One without a list is of before the big blind had a say.)
        a.parts_of_a_chip = Some(contents.kept.inputs.as_ref().and_then(|i| i.grain()).unwrap_or_else(|| icm::grain_of_amounts(&json!(a))));
    }
    let kept = contents.kept;
    if resolve_again {
        let Some(typed) = kept.typed.clone().map(|a| SolveArgs { device, ..*a }) else { return Err(format!("{path}: no settings")) };
        let Target { aim, rule, .. } = kept.target;
        let goal = aim.goal(None, None, &typed.board);
        let (again, lost) = if plain { (None, None) } else { resolve::of_file(load_spot(path, false, false, None), || resolve::named(kept.locked.iter(), &meta))? };
        let same_game = !plain && lost.is_none();
        let a = SolveArgs { saved: true, again, accuracy_of: Some(rule), time_limit: None, accuracy: Some(goal.accuracy), max_iterations: Some(goal.max), ..typed.clone() };
        let (mut spot, info) = aim::to_the_end(&a, goal)?;
        spot.run_on_opening = Some(info);
        let storage = spot.engine.with_game(|g| g.storage())?;
        resolve::the_rest(&mut spot, Kept { typed: Some(Box::new(typed)), ..kept }, same_game, storage)?;
        spot.file_notes.extend(lost.into_iter().chain(unpruned));
        return Ok(spot);
    }
    let mut e = Engine::new();
    // theta-upi's load_tree builds the tree from the session's settings and checks that the file
    // has the same shape, then reads the strategies: the settings come first.
    // The payout model of the saved spot (its equity and table), for the ICM EV units of postflop_node.
    let mut payoffs = None;
    let mut weights = None;
    let mut inputs = None;
    let mut solved: Option<SolveArgs> = None;
    if let Some(a) = kept.typed.as_deref().cloned() {
        configure(&mut e, &a)?;
        let table = a.equity.as_ref().map(|eq| icm::Payoffs::seat(eq, &a.table.clone().unwrap_or_default(), a.blinds()?, a.pot, a.stack, a.chip_unit, a.parts_of_a_chip)).transpose()?;
        let table = table.filter(|(t, _)| !matches!(t.model, theta_preflop::nash::EquityModel::ChipEv { .. })).map(|(t, w)| Ok::<_, String>((resolved::through_a_file(&t)?, w))).transpose()?;
        // The rest of the tree settings the solve used (as build_and_solve): exact sizes, caps (min-raise),
        // allin_commit. Without them a .cfr of such a tree did not load back (2026-12-17).
        if !rounding_warnings(&a)?.is_empty() {
            e.set_chip_unit(crate::defaults::now().fine_chip_unit);
        }
        apply_caps(&mut e, &a);
        runout::apply(&mut e, &a)?;
        let folds = a.bunching.as_ref().filter(|b| !matches!(bunching::method(b), Ok(None)));
        // (As a solve: what a .theta file made from this spot is built from.)
        inputs = Some(Arc::new(resolved::of(&mut e, &a, table.as_ref().map(|t| &t.0), folds)?));
        payoffs = table.map(|(t, w)| icm::Payoffs::build(t, w).map(Arc::new)).transpose()?;
        if let Some(b) = folds {
            weights = Some(bunching::build(b, &a.board, false)?.0);
        }
        solved = Some(a);
    }
    e.cfr(&format!("load_tree {path}")).map_err(|m| {
        if m.contains(theta_pio::OTHER_TREE) {
            return said::file_tree().text(format!("loading {path}: {m}. {}", cfr_tree::again(path)));
        }
        said::file_unreadable(path).text(format!("loading {path}: {m}"))
    })?;
    if solved.is_some() {
        cfr_tree::check(&e, &meta, path)?;
    }
    let (pot, stack, board) = read_params(&mut e)?;
    // The pot and the stack the tree was built with: Pio's text has whole chips only (a pot of 7.5 read as 0), and its `show_effective_stack` is the
    // most anyone can put in (100 of 250 with one bet of 100).
    let (pot, stack, tree_stack) = solved.as_ref().map_or((pot, stack, stack), |a| (a.pot, a.stack, tree_stack(a)));
    // (Until 2026-12-26 a .cfr's spot was read, and solved on, without its rake.)
    if let (Some(a), Some(i)) = (&solved, &inputs) {
        set_rake(&mut e, i)?;
        name_tournament(&e, payoffs.as_deref(), a)?;
    }
    if let Some(v) = weight::after_load(kept.typed.as_deref(), &board, pot, stack) {
        e.set_kernel_options(theta_postflop::kernel::KernelOptions { variant: v, prune: solved.as_ref().and_then(|a| a.prune).unwrap_or(false).then(Default::default), last_iterate: false })?;
    }
    // A spot saved under a payout model (ICM, bounties): its terminals pay the model's values again, so
    // EVs read back in payout units (before 2026-12-22 a loaded ICM spot reported chip EVs as "chips").
    let general = payoffs.is_some();
    let scale = match &payoffs {
        Some(p) => {
            set_payoffs(&mut e, p)?;
            p.pot_value(pot)?
        }
        None => pot,
    };
    // A spot solved with bunching: its terminals are weighted again (until 2026-12-24 a loaded .cfr read its EVs without).
    if let Some(w) = &weights {
        e.restore_bunching(w)?;
    }
    let new = Spot::new(e, Kept { inputs, ..kept }, board, pot, stack)?;
    let mut spot = Spot { tree_stack, built, general, scale, payoffs, ..new };
    spot.file_notes.extend(unpruned);
    spot.nodelocks.guessed = cfr_locks::put_back(&mut spot, &meta)?;
    // Theta's own measure, as after a .theta: Pio's `calc_results` counts chips, knows no bunching weights and has three decimals of a chip (until
    // 2026-12-26 a pot of 5.5 solved to 0.008 % said 0.000 %).
    spot.results = spot_results(&mut spot)?;
    spot.engine.release_pool();
    Ok(spot)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseArgs {
    handle: String,
}

pub fn close_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {
        "handle": {"type": "string", "description": "The spot to close and free, \"all\" for every one, or \"\" to only list the open spots."},
    }})
}

pub fn close(args: &Value) -> Result<Output, String> {
    let a: CloseArgs = crate::parse(args)?;
    let closed: Vec<String> = if a.handle == "all" {
        let all = open_handles();
        spots().clear();
        as_model::forget_all();
        all
    } else if a.handle.is_empty() {
        vec![]
    } else {
        spots().remove(a.handle.as_str()).ok_or_else(|| format!("no postflop spot \"{}\" is open", a.handle))?;
        as_model::forget(&a.handle);
        vec![a.handle.clone()]
    };
    let open = open_handles();
    Ok(Output { text: format!("closed: {}\nopen: {}", closed.join(", "), open.join(", ")), json: json!({"closed": closed, "open": open}) })
}

#[cfg(test)]
mod cfr_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod inputs_tests;
#[cfg(test)]
mod round_trip_tests;
#[cfg(test)]
mod ways_in_tests;
#[cfg(test)]
mod words_tests;
#[cfg(test)]
mod pio_lock_tests;
