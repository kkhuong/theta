//! What a `.theta` file says of itself beside the game and its numbers, the same words in every kind of file (docs/reference/saves.md):
//!
//! - `contents`: `"full"` (regrets and sums: can be solved further) or `"strategy"` (the strategies alone, to study);
//! - `solved_with`: the machines it was solved on, for finding faults. **The machine is a note, never an instruction:** nothing that opens,
//!   solves, keys, tunes or estimates reads it; only the writers and what shows a file's details do. No path, serial number, user or
//!   computer name, no time of day;
//! - `changes`: every change of the method on the way (storage, device), with the iteration it happened at;
//! - `tournament`: the table and the prizes behind tournament payoffs, by name.
//!
//! A game carries its [`Notes`] from file to file.

use serde::Deserialize;
use serde_json::{json, Map, Value};

/// Entries kept of each list: the newest.
const MOST: usize = 20;
/// The words of one `solved_with` entry; what a file has besides is not taken over.
const MACHINE: [&str; 21] = [
    "device", "gpu_kernel", "not_on_the_gpu", "threads", "cores", "performance_cores", "cpu", "gpus", "memory_bytes", "peak_process_bytes", "memory_limit_bytes", "os", "arch", "theta",
    "commit", "unit", "algorithm", "iterations_from", "iterations_to", "seconds", "stretches",
];
/// The names at the top of a file's words, of every kind of file. A name that is not here is a newer Theta's: said ([`Notes::unknown`]), not refused.
const TOP: [&str; 37] = [
    "id", "from_preflop", "format", "kind", "precision", "decisions", "nodes", "chunks", "planes", "isomorphic", "compressed", "iteration", "writer", "settings", "state", "storage", "written_as",
    "dead_rivers", "averaging", "averages_restart", "trusted_read", "incentives", "game", "contents", "solved_with", "changes", "tournament", "may_be_passed_over", "needs", "layout",
    "fingerprint", "method", "players", "sums", "suit_twins", "next_hands", "enumerated",
];
/// The names inside the parts of a postflop file that decide or measure something. (`inputs` and the call's settings are refused with a name that is not
/// theirs; the words about the solve are looked at by nobody.)
const PARTS: [(&str, &[&str]); 6] = [
    ("/settings", &["spot", "locks", "iterations", "results", "locked", "locked_by_commands", "played_as_model", "inputs", "target", "held", "stale", "ladders", "pot_worth"]),
    ("/settings/target", &["accuracy_pct", "max_iterations", "accuracy_of", "time_limit_s", "reached_pct", "check_every", "check_timing", "mccfr_samples", "spike_guard", "spike_grace", "evaluator"]),
    ("/settings/results", &["ev", "mes", "exploitability", "largest_gain"]),
    ("/settings/pot_worth", &["won_by", "all_in_won_by"]),
    ("/method", &["algorithm", "pruning", "answer", "random_state"]),
    ("/layout", &["chunks", "directory", "record", "numbers", "after_the_numbers", "order", "answer", "paths", "players", "hands"]),
];

/// The names of `meta` this Theta does not know, those inside a part with the part before them (`settings.target.x`).
fn unknown(meta: &Value) -> Vec<String> {
    let names = |v: &Value, known: &[&str]| v.as_object().into_iter().flatten().map(|(k, _)| k.clone()).filter(|k| !known.contains(&k.as_str())).collect::<Vec<_>>();
    let mut out = names(meta, &TOP);
    if meta["kind"] == "postflop" || meta["kind"] == "multiway" {
        // (A 3+ way file has fewer of them in its settings: `inputs`, `spot`, `pot_worth`, `target`, `results`.)
        for (part, known) in PARTS {
            let of = part[1..].replace('/', ".");
            out.extend(meta.pointer(part).into_iter().flat_map(|v| names(v, known)).map(|k| format!("{of}.{k}")));
        }
    }
    out.truncate(MOST);
    out.iter().map(|k| reason(k)).collect()
}

/// What a file may need of its reader (`needs`), by name: none yet. Something new without which the file would be read wrongly gets its name here.
const HAS: [&str; 0] = [];

/// The words every file has of its solve, whatever it is of: written and read as they are here. (`solved_with` is for people: what is odd in an entry is passed
/// over, [`only`].)
#[derive(serde::Serialize, serde::Deserialize)]
struct Said {
    id: String,
    from_preflop: Option<FromPreflop>,
    contents: Contents,
    solved_with: Vec<Value>,
    changes: Vec<Change>,
    /// Null: no tournament payoffs.
    tournament: Option<Map<String, Value>>,
    may_be_passed_over: Vec<String>,
    needs: Vec<String>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Contents {
    Full,
    Strategy,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct FromPreflop {
    id: String,
    line: String,
    fingerprint: String,
}

/// A change of the method on the way, or a device that refused.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub at_iteration: u64,
    pub what: String,
    pub from: String,
    pub to: String,
    pub why: String,
}

impl Said {
    fn read(meta: &Value) -> Result<Said, String> {
        let said = crate::words::read::<Said>(meta).map(|(s, _)| s).and_then(|s| if Id::is_one(&s.id) { Ok(s) } else { Err("id: 32 letters 0 to f".into()) });
        said.map_err(|e| crate::fault::said::file_unreadable("This file").text(format!("the file does not say all of its solve, or in a way this Theta cannot read: {e}")))
    }
}

/// The name of one solve, for a library to find its files by: made when the solve is first saved, the same in every file of it (solved on, nodelocked, its
/// strategies alone). Two solves of one game have two; the fingerprint is the game's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Id(std::sync::OnceLock<String>);

impl Id {
    /// 128 bits as 32 letters, from what no two saves share: the clock, the process, a count, the addresses the system gave it.
    pub fn get(&self) -> &str {
        self.0.get_or_init(|| {
            use std::hash::{BuildHasher, Hash, Hasher};
            static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let half = || {
                // (Its keys are random, from the system.)
                let mut h = std::hash::RandomState::new().build_hasher();
                (std::time::SystemTime::now(), std::process::id(), n).hash(&mut h);
                h.finish()
            };
            format!("{:016x}{:016x}", half(), half())
        })
    }

    fn is_one(s: &str) -> bool {
        s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub id: Id,
    /// The saved hand before the flop the ranges came from: `id` of its file, `line`, `fingerprint`; null: typed, or from another program.
    /// It opens nothing: a hand that is gone is no fault.
    pub from_preflop: Value,
    /// The numbers are strategies alone (a file written small): no regrets to go on from.
    pub strategy_only: bool,
    pub solved_with: Vec<Value>,
    pub changes: Vec<Change>,
    /// Null: no tournament payoffs.
    pub tournament: Value,
    /// The user's own text and tags. Not in the meta: they have a place of their own in the file (`stored::header`).
    pub remarks: crate::stored::header::Remarks,
    /// What the file it was read from says and this Theta does not know ([`TOP`]).
    pub unknown: Vec<String>,
}

/// Refuses a file of a poker game this Theta does not solve, by its name, and one that needs something this Theta does not have. Asked of every file before
/// anything else in its words is read.
pub fn needs(meta: &Value) -> Result<(), String> {
    crate::poker::solved(&meta["settings"]["inputs"])?;
    let list = match &meta["needs"] {
        Value::Null => return Ok(()),
        v => v.as_array().ok_or("the file's needs cannot be read")?,
    };
    match list.iter().find(|n| !n.as_str().is_some_and(|n| HAS.contains(&n))) {
        None => Ok(()),
        Some(n) => Err(crate::fault::said::file_version(Some(true)).text(format!("the file needs something this Theta does not have ({}): update Theta", reason(n.as_str().unwrap_or("?"))))),
    }
}

/// Refuses a file that does not say all of its solve ([`Said`]), once it is one this Theta can read ([`needs`]).
pub fn whole(meta: &Value) -> Result<(), String> {
    needs(meta)?;
    Said::read(meta).map(drop)
}

/// One stretch of solving on this machine.
#[derive(Clone, Debug, Default)]
pub struct Stretch {
    /// "cpu", "gpu" or "both".
    pub device: String,
    pub gpu_kernel: Option<String>,
    /// Why a GPU that was asked for, or could have been, did not solve.
    pub not_on_the_gpu: Option<String>,
    pub gpu: Option<String>,
    pub threads: usize,
    /// How it was solved, by the name a file's `method` has (None: not said apart).
    pub algorithm: Option<String>,
    pub memory_limit: Option<u64>,
    /// Of iterations or, before the flop, deals.
    pub unit: &'static str,
    pub iterations: (u64, u64),
    pub seconds: f64,
}

#[derive(Deserialize, Default)]
pub struct LastStretch {
    pub iterations_to: Option<u64>,
    pub algorithm: Option<String>,
}

/// The facts of this machine and program that do not change while it runs.
fn here() -> &'static Map<String, Value> {
    static HERE: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    HERE.get_or_init(|| {
        let v = json!({
            "cores": crate::sysinfo::cores(), "performance_cores": crate::sysinfo::performance_cores(), "cpu": crate::sysinfo::cpu_model(),
            "memory_bytes": crate::sysinfo::total_memory(), "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
            "theta": crate::tuning::theta_version(), "commit": option_env!("THETA_COMMIT"),
        });
        v.as_object().cloned().unwrap_or_default()
    })
}

/// A reason as a file keeps it: its first line, short. (A failed driver may say pages.)
fn reason(text: &str) -> String {
    text.trim().lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(300).collect()
}

/// `entry` with `keys` alone, its texts cut to a line: what is taken over from a file.
fn only(entry: &Value, keys: &[&str]) -> Option<Value> {
    let short = |v: &Value| match v {
        Value::String(s) => json!(reason(s)),
        Value::Array(a) => json!(a.iter().filter_map(Value::as_str).take(8).map(reason).collect::<Vec<_>>()),
        Value::Object(_) => Value::Null,
        v => v.clone(),
    };
    let e = entry.as_object()?;
    Some(Value::Object(keys.iter().filter_map(|k| Some((k.to_string(), short(e.get(*k)?)))).collect()))
}

fn newest<T>(mut list: Vec<T>) -> Vec<T> {
    list.drain(..list.len().saturating_sub(MOST));
    list
}

impl Notes {
    /// Into a file's meta. `small`: this file takes the strategies alone.
    pub fn write(&self, meta: &mut Value, small: bool) {
        let said = Said {
            id: self.id.get().into(),
            from_preflop: serde_json::from_value(self.from_preflop.clone()).unwrap_or_default(),
            contents: if small || self.strategy_only { Contents::Strategy } else { Contents::Full },
            solved_with: self.solved_with.clone(),
            changes: self.changes.clone(),
            tournament: self.tournament.as_object().cloned(),
            may_be_passed_over: vec![],
            needs: HAS.map(String::from).to_vec(),
        };
        if let (Some(m), Value::Object(said)) = (meta.as_object_mut(), json!(said)) {
            m.extend(said);
        }
    }

    /// From a file's meta, whose words were asked for ([`whole`]).
    pub fn read(meta: &Value) -> Notes {
        let Ok(said) = Said::read(meta) else { return Notes { unknown: unknown(meta), ..Notes::default() } };
        let short = |c: Change| Change { what: reason(&c.what), from: reason(&c.from), to: reason(&c.to), why: reason(&c.why), ..c };
        Notes {
            id: Id(said.id.into()),
            from_preflop: said.from_preflop.and_then(|h| only(&json!(h), &["id", "line", "fingerprint"])).unwrap_or_default(),
            strategy_only: said.contents == Contents::Strategy,
            solved_with: newest(said.solved_with.iter().filter_map(|e| only(e, &MACHINE)).collect()),
            changes: newest(said.changes.into_iter().map(short).collect()),
            tournament: json!(said.tournament),
            remarks: Default::default(),
            unknown: unknown(meta),
        }
    }

    /// Notes a stretch of solving: one entry per machine and way of solving, the next stretch on the same one adds to it.
    pub fn solved(&mut self, s: Stretch) {
        if s.iterations.1 <= s.iterations.0 && s.seconds <= 0.0 {
            return;
        }
        let mut e = here().clone();
        let mut put = |k: &str, v: Value| drop(e.insert(k.into(), v));
        put("device", json!(s.device));
        put("gpu_kernel", json!(s.gpu_kernel.as_deref().map(reason)));
        put("not_on_the_gpu", json!(s.not_on_the_gpu.as_deref().map(reason)));
        put("gpus", json!(s.gpu.map(|g| vec![reason(&g)])));
        put("threads", json!(s.threads));
        put("algorithm", json!(s.algorithm));
        put("unit", json!(s.unit));
        let counts = ["iterations_from", "iterations_to", "seconds", "stretches", "peak_process_bytes"];
        let peak = crate::os::peak_rss_bytes();
        // (What is free is another number every moment: part of the way of solving it made every stretch an entry of its own. The least of them stays.)
        let least = |a: Option<u64>, b: Option<u64>| a.into_iter().chain(b).min();
        if let Some(last) = self.solved_with.last_mut().filter(|l| e.iter().all(|(k, v)| l[k] == *v)) {
            last["iterations_to"] = json!(s.iterations.1);
            last["seconds"] = json!(round(last["seconds"].as_f64().unwrap_or(0.0) + s.seconds));
            last["stretches"] = json!(last["stretches"].as_u64().unwrap_or(1).saturating_add(1));
            last["memory_limit_bytes"] = json!(least(s.memory_limit, last["memory_limit_bytes"].as_u64()));
            last["peak_process_bytes"] = json!(peak.max(last["peak_process_bytes"].as_u64()));
            return;
        }
        e.insert("memory_limit_bytes".into(), json!(s.memory_limit));
        for (k, v) in counts.iter().zip([json!(s.iterations.0), json!(s.iterations.1), json!(round(s.seconds)), json!(1), json!(peak)]) {
            e.insert(k.to_string(), v);
        }
        self.solved_with.push(Value::Object(e));
        self.solved_with = newest(std::mem::take(&mut self.solved_with));
    }

    /// What the last stretch was solved by, and to which iteration; nothing where nothing was solved or its entry cannot be read.
    pub fn last_stretch(&self) -> LastStretch {
        self.solved_with.last().and_then(|e| LastStretch::deserialize(e).ok()).unwrap_or_default()
    }

    /// Notes a change of the method or a device that refused, once in a row.
    pub fn changed(&mut self, at_iteration: u64, what: &str, from: &str, to: &str, why: &str) {
        let now = Change { at_iteration, what: what.into(), from: from.into(), to: to.into(), why: reason(why) };
        if !self.changes.last().is_some_and(|l| Change { at_iteration, ..l.clone() } == now) {
            self.changes.push(now);
            self.changes = newest(std::mem::take(&mut self.changes));
        }
    }

    /// What a save has to say of [`Notes::unknown`]: it is not carried over, as it may be a result of the numbers before.
    pub fn not_carried_over(&self) -> Option<String> {
        (!self.unknown.is_empty()).then(|| {
            format!("the file this was opened from also holds {}, from a newer Theta: this one does not know it, and the saved file is without it", self.unknown.join(", "))
        })
    }

    /// Everything solved is forgotten: a solve from the start.
    pub fn from_the_start(&mut self) {
        *self = Notes { from_preflop: std::mem::take(&mut self.from_preflop), tournament: std::mem::take(&mut self.tournament), remarks: std::mem::take(&mut self.remarks), unknown: std::mem::take(&mut self.unknown), ..Notes::default() };
    }

    /// Refuses to solve on where there is nothing to go on from. `again`: how to solve it from the start.
    pub fn may_solve_on(&self, again: &str) -> Result<(), String> {
        if !self.strategy_only {
            return Ok(());
        }
        Err(crate::fault::said::strategy_only().text(format!("this file holds the strategies only (contents \"strategy\"), without the regrets a solve goes on from: {again}")))
    }

    /// For the answer of whatever opens a file and shows its details (`file_info`): what there is.
    pub fn told(&self) -> Value {
        let mut told = json!({"contents": if self.strategy_only { "strategy" } else { "full" }});
        if !self.solved_with.is_empty() {
            told["solved_with"] = json!(self.solved_with);
        }
        if !self.changes.is_empty() {
            told["changes"] = json!(self.changes);
        }
        if let Some(id) = self.id.0.get() {
            told["solve_id"] = json!(id);
        }
        if !self.from_preflop.is_null() {
            told["from_preflop"] = self.from_preflop.clone();
        }
        if !self.tournament.is_null() {
            told["tournament"] = self.tournament.clone();
        }
        if !self.unknown.is_empty() {
            told["not_known_here"] = json!(self.unknown);
        }
        told
    }
}

/// A file of a newer Theta that opens all the same: said once, whatever is new in it.
pub fn newer_writer(meta: &Value) -> Option<String> {
    let version = |t: &str| t.split(['.', '-', '+']).take(3).map(|x| x.parse().ok()).collect::<Option<Vec<u32>>>();
    let theirs = meta["writer"].as_str()?.rsplit(' ').next()?;
    let here = env!("CARGO_PKG_VERSION");
    (version(theirs)? > version(here)?).then(|| format!("written by a newer Theta ({}; this one is {here}): what it says beyond what this one knows is not shown", reason(theirs)))
}

/// A setting `name` in a file that this Theta does not know. The file may list it under `may_be_passed_over` (its writer knows that it changes no
/// answer; nothing is on the list today): what to say of it then. Anything else could change the answer: refused.
pub fn unknown_setting(meta: &Value, name: &str) -> Result<String, String> {
    if meta["may_be_passed_over"].as_array().is_some_and(|l| l.iter().any(|x| x == name)) {
        return Ok(format!("the file has a setting this Theta does not know, {name}, which changes no answer: passed over"));
    }
    Err(crate::fault::said::file_version(Some(true)).text(format!("the file has a setting this Theta does not know ({name}): a newer version made it, update Theta")))
}

/// The `settings` of a file as a `T` ([`crate::words`]), and what there is to say of them: `typed`, their part with what the user typed, may have names
/// its writer lists as passed over. `meta`: what the file says beside them.
pub fn settings<T: serde::de::DeserializeOwned + serde::Serialize>(settings: &Value, meta: &Value, typed: &str) -> Result<(T, Vec<String>), String> {
    let (mut settings, mut notes) = (settings.clone(), vec![]);
    loop {
        let (e, unknown) = match crate::words::read::<T>(&settings) {
            Ok((t, beyond)) => match beyond.iter().find_map(|k| k.strip_prefix(typed)?.strip_prefix('.')) {
                // (A newer Theta's name beside these or in one of their parts is told, [`unknown`]; deeper it is a part of something.)
                None => return beyond.iter().find(|k| k.contains('[') || k.matches('.').count() > 1).map_or(Ok((t, notes)), |k| Err(format!("settings.{k}: unknown field"))),
                Some(k) => (String::new(), Some(k.to_string())),
            },
            Err(e) => {
                let name = e.split("unknown field `").nth(1).and_then(|r| r.split('`').next()).map(String::from);
                (e, name)
            }
        };
        match unknown {
            Some(k) if settings[typed].get(&k).is_some() => {
                notes.push(unknown_setting(meta, &k)?);
                settings[typed].as_object_mut().map(|m| m.remove(&k));
            }
            // (Inside another setting: nothing there can be passed over.)
            Some(k) => return Err(format!("settings.{e}. {}", unknown_setting(&Value::Null, &k).unwrap_err())),
            None => return Err(format!("settings.{e}")),
        }
    }
}

/// A file solved in the other mode (`compat`): the game goes by the program's, so its numbers are of slightly other rules.
/// `here`: this program's.
pub fn mode_note(said: &Value, here: &str) -> Option<String> {
    let said = said.as_str().filter(|m| ["fixed", "hrc"].contains(m) && **m != *here)?;
    Some(format!("solved in mode {said}, this program runs in mode {here} (HRC's own bugs reproduced or not): measured by this one's rules"))
}

fn round(seconds: f64) -> f64 {
    (seconds * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_on_the_same_machine_adds_to_its_entry() {
        let mut n = Notes::default();
        let s = |device: &str, a, b| Stretch { device: device.into(), threads: 4, iterations: (a, b), seconds: 1.5, ..Default::default() };
        n.solved(Stretch { memory_limit: Some(7), ..s("cpu", 0, 100) });
        n.solved(Stretch { memory_limit: Some(5), ..s("cpu", 100, 150) });
        n.solved(s("gpu", 150, 200));
        assert_eq!(n.solved_with.len(), 2);
        let first = &n.solved_with[0];
        assert_eq!(first["memory_limit_bytes"], 5);
        assert_eq!((&first["iterations_from"], &first["iterations_to"], &first["seconds"], &first["stretches"]), (&json!(0), &json!(150), &json!(3.0), &json!(2)));
        // Every word is there, unknown ones as null; and it comes back from a file as it was, without what is not ours.
        assert!(first.get("gpu_kernel").is_some_and(Value::is_null) && first.get("commit").is_some());
        let mut meta = json!({});
        n.write(&mut meta, false);
        assert_eq!(Notes::read(&meta), n);
        meta["solved_with"][0]["owner"] = json!("someone");
        assert_eq!(Notes::read(&meta), n);
        for i in 0..50 {
            n.solved(s(if i % 2 == 0 { "cpu" } else { "gpu" }, i, i + 1));
        }
        assert_eq!(n.solved_with.len(), MOST);
        // A small file.
        n.write(&mut meta, true);
        assert!(Notes::read(&meta).may_solve_on("solve it again").unwrap_err().contains("solve it again"));
    }

    #[test]
    fn a_reason_goes_into_a_file_as_its_first_line() {
        let why = format!("the GPU failed: {}\nsecond line", "x".repeat(1000));
        let mut n = Notes::default();
        n.solved(Stretch { device: "cpu".into(), not_on_the_gpu: Some(why.clone()), iterations: (0, 1), ..Default::default() });
        n.changed(1, "device", "gpu", "cpu", &why);
        n.changed(1, "device", "gpu", "cpu", &why);
        let said = n.changes[0].why.as_str();
        assert!(n.changes.len() == 1 && said.starts_with("the GPU failed: x") && said.len() == 300 && n.solved_with[0]["not_on_the_gpu"] == said);
    }

    #[test]
    fn a_newer_writer_is_said() {
        assert!(newer_writer(&json!({"writer": "theta 99.0.0"})).is_some_and(|n| n.contains("99.0.0")));
        for w in [json!({"writer": format!("theta {}", env!("CARGO_PKG_VERSION"))}), json!({"writer": "theta 0.0.9"}), json!({"writer": "x"}), json!({})] {
            assert_eq!(newer_writer(&w), None, "{w}");
        }
    }

    #[test]
    fn a_newer_name_inside_a_part_is_said_too() {
        let meta = json!({"kind": "postflop", "settings": {"target": {"accuracy_pct": 1, "of_later": 2}, "seat_odds": []}, "layout": {}});
        assert_eq!(Notes::read(&meta).unknown, ["settings.seat_odds", "settings.target.of_later"]);
    }

    #[test]
    fn a_small_file_saved_again_in_full_numbers_is_still_strategies() {
        let again = |strategy_only: bool| {
            let mut meta = json!({"precision": "f32"});
            Notes { strategy_only, ..Default::default() }.write(&mut meta, false);
            whole(&meta).unwrap();
            Notes::read(&meta).strategy_only
        };
        assert!(again(true) && !again(false));
    }
}
