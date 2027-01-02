//! What a 3-way file holds of a call and says of its solve (docs/reference/saves.md).

use super::{route, Build, Call, Kind, Parsed};
use theta_runtime::gains::Rule;
use theta_study::spots::summary;
use theta_study::spots::resolved::{named, PotWorth};
use serde_json::{json, Value};
use theta_postflop::multiway::save::Index;
use std::collections::BTreeMap;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::Lock;

/// How long a solve runs and how it is looked at on the way, everything filled in (`settings.target` of a file, with a two-player file's names).
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Target {
    /// % of the pot; under a tournament model a solve runs its iterations out.
    pub accuracy_pct: f64,
    /// "largest gain", the only one: a solve stops when every player's gain is within it.
    pub accuracy_of: Rule,
    pub max_iterations: u32,
    pub check_every: u32,
    /// Deals per iteration and player, for the algorithm "mccfr" alone.
    pub mccfr_samples: usize,
    pub spike_guard: bool,
    pub spike_grace: f64,
    /// How a showdown is counted, with one answer.
    pub evaluator: Kind,
}

impl Target {
    /// By the call, else as `file`'s solve ran, else by the program.
    pub(super) fn of(call: &Call, file: Option<&Target>, low_memory: bool) -> Result<Target, String> {
        let guard = theta_study::spike_guard::config(low_memory, call.spike_guard.or(file.map(|t| t.spike_guard)), call.spike_grace.or(file.map(|t| t.spike_grace)))?;
        Ok(Target {
            accuracy_pct: call.target_exploitability.or(file.map(|t| t.accuracy_pct)).unwrap_or(0.3),
            accuracy_of: Rule::Worst,
            max_iterations: call.iterations.or(file.map(|t| t.max_iterations)).unwrap_or(1000),
            check_every: call.check_every.or(file.map(|t| t.check_every)).unwrap_or(25).max(1),
            mccfr_samples: call.mccfr_samples.or(file.map(|t| t.mccfr_samples)).unwrap_or(10000),
            spike_guard: guard.on,
            spike_grace: guard.grace,
            evaluator: call.evaluator.or(file.map(|t| t.evaluator)).unwrap_or(Kind::Fast),
        })
    }

    /// Of a file: a target a solve can go to.
    fn check(&self) -> Result<(), String> {
        if self.accuracy_of != Rule::Worst {
            return Err(format!("accuracy_of: three and more players are solved to the largest gain, not to the {}", json!(self.accuracy_of).as_str().unwrap_or_default()));
        }
        if !(self.accuracy_pct.is_finite() && self.accuracy_pct >= 0.0) {
            return Err(format!("accuracy_pct: {} is below 0", self.accuracy_pct));
        }
        if self.check_every == 0 {
            return Err("check_every: 0 iterations between two looks".into());
        }
        if !(self.spike_grace.is_finite() && self.spike_grace >= 0.0) {
            return Err(format!("spike_grace: {} is below 0", self.spike_grace));
        }
        Ok(())
    }

    /// Into what was typed, where it names one of these: the last solve's numbers, not the first's.
    fn typed(&self, spot: &mut Call) {
        fn put<T>(now: T, x: &mut Option<T>) {
            if x.is_some() {
                *x = Some(now);
            }
        }
        put(self.accuracy_pct, &mut spot.target_exploitability);
        put(self.check_every, &mut spot.check_every);
        put(self.mccfr_samples, &mut spot.mccfr_samples);
        put(self.spike_guard, &mut spot.spike_guard);
        put(self.spike_grace, &mut spot.spike_grace);
        put(self.evaluator, &mut spot.evaluator);
    }
}

/// All a file of three and more players says in its `settings`, as a two-player file's (theta-study `spots/contents.rs`): written and read by this alone.
/// The nodelocks are in the records as well.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Contents {
    /// What the spot is built from.
    #[serde(deserialize_with = "listed")]
    pub inputs: super::inputs::Inputs,
    /// What was typed: the players' names, how it runs; and to fill the form.
    pub spot: Call,
    pub locks: Vec<super::typed::Lock>,
    pub target: Target,
    pub results: Results,
    /// Null: chip EV.
    #[serde(deserialize_with = "named")]
    pub pot_worth: Option<PotWorth>,
}

/// By player, in what the payoffs pay.
#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Results {
    ev: Vec<f64>,
    mes: Vec<f64>,
    largest_gain: f64,
}

impl Results {
    pub(super) fn of(ev: &[f64], gain: &[f64]) -> Results {
        Results { ev: ev.to_vec(), mes: ev.iter().zip(gain).map(|(e, g)| e + g).collect(), largest_gain: gain.iter().copied().fold(f64::NEG_INFINITY, f64::max) }
    }
}

fn listed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<super::inputs::Inputs, D::Error> {
    super::inputs::parse(&serde::Deserialize::deserialize(d)?).map_err(serde::de::Error::custom)
}

impl Contents {
    /// Of the file `path`, and what of it was passed over.
    pub fn read(index: &Index, path: &str) -> Result<(Contents, Vec<String>), String> {
        let unread = |e: String| theta_study::spots::unread(path, &e);
        // (Another word for an algorithm, as it was typed: in the files of before 2026-12-29.)
        let mut settings = index.settings().clone();
        theta_runtime::choice::as_written::<theta_postflop::method::CfrVariant>(&mut settings, "/spot/algorithm");
        let (said, notes) = theta_runtime::file_notes::settings::<Contents>(&settings, &index.meta, "spot").map_err(String::from).map_err(unread)?;
        said.target.check().map_err(|e| unread(format!("settings.target.{e}")))?;
        said.inputs.blinds().map_err(|e| unread(format!("settings.inputs (small_blind, big_blind, ante, ante_type): {e}")))?;
        super::inputs::solved_here(&said.inputs).map_err(|e| format!("{path}: settings.inputs: {e}"))?;
        let (typed, players) = (said.spot.players.len(), said.inputs.players());
        if typed != players {
            return Err(unread(format!("settings.spot.players: {typed} of them, and settings.inputs (tree.stacks) has {players}")));
        }
        if let Some(i) = said.locks.iter().position(|l| !matches!(l.player, super::typed::Who::At(_))) {
            return Err(unread(format!("settings.locks[{i}].player: a player's number")));
        }
        if let Some(i) = said.locks.iter().position(|l| l.strategy.is_empty()) {
            return Err(unread(format!("settings.locks[{i}].strategy: no action (as x, c, f, b50) is named")));
        }
        theta_study::spots::board_as_kept(&said.spot.board).map_err(|e| unread(e.into()))?;
        said.spot.check_words().map_err(|e| unread(format!("settings.spot.{e}")))?;
        // (Read right, and no hand that can be: said as it is of a call.)
        said.spot.check_seats().map_err(|e| format!("{path}: settings.spot: {e}"))?;
        Ok((said, notes))
    }

    /// The settings as typed, by the last solve's numbers and for the reader's machine; a nodelock's player by name, as a call and the app say it.
    pub fn typed(&self) -> Call {
        let mut locks = self.locks.clone();
        locks.iter_mut().for_each(|l| l.player.name_it(&self.spot.players));
        let mut spot = Call { locks: Some(locks).filter(|l| !l.is_empty()), ..self.spot.kept() };
        self.target.typed(&mut spot);
        spot
    }

    /// With the words the writer takes out again (`theta_postflop::multiway::save`: `game`, the summary): the payoff model as used, its part of
    /// the summary. `gain`: every player's, and the pot (None: nothing solved).
    pub(super) fn for_the_writer(&self, parsed: &Parsed, gain: Option<(&[f64], f64)>) -> Result<Value, String> {
        // Every file says what a chip is worth, named by the call or not.
        let (blinds, call) = (parsed.inputs.blinds()?, &self.spot);
        let names = Some(call.players.iter().map(|p| p.name.as_deref()).collect());
        let mut summary = summary::of(summary::Table { seats: call.seats.as_ref(), bunching: call.bunching.as_ref(), names, blinds: Some(blinds), ..Default::default() });
        if let Some((gain, pot)) = gain {
            let largest = self.results.largest_gain;
            summary.accuracy = Some(json!({"gains": gain, "largest_gain": largest, "largest_gain_pct_of_the_pot": parsed.chip_ev.then_some(100.0 * largest / pot)}));
        }
        let v = theta_postflop::file_words::Caller::beside(self, Some(parsed.payoffs.clone()), None, summary);
        Ok(v)
    }
}

/// The nodelocks a file's settings say against those its numbers were solved with. `until`: from which iteration a line is free again.
pub(super) fn same_locks(said: BTreeMap<String, Lock>, held: BTreeMap<String, Lock>, until: &[(u32, String)], iteration: u32) -> Result<(), String> {
    let free = |line: &str| until.iter().any(|(at, l)| l == line && *at <= iteration);
    if let Some(line) = said.keys().find(|l| !held.contains_key(*l) && !free(l)) {
        return Err(format!("the nodelock at '{line}' is not in the numbers of the solve"));
    }
    for (line, held) in &held {
        let l = said.get(line).ok_or_else(|| format!("the numbers of the solve have a nodelock at '{line}', which is not said here"))?;
        if l.mask != held.mask || l.strategy.iter().zip(&held.strategy).any(|(a, b)| (a - b).abs() > 1e-6) {
            return Err(format!("the nodelock at '{line}' has other hands or frequencies than the one the numbers were solved with"));
        }
    }
    Ok(())
}

/// As the two-player file's: what the file says it is worth against what is measured from it here. A thousandth of the pot is no rounding.
pub(super) fn measured_otherwise(said: &Contents, ev: &[f64], gain: &[f64], parsed: &Parsed) -> Result<Option<String>, String> {
    let (there, here) = (&said.results, Results::of(ev, gain));
    let pairs = there.ev.iter().chain(&there.mes).zip(here.ev.iter().chain(&here.mes));
    let off = pairs.map(|(a, b)| (a - b).abs()).fold(if there.ev.len() == ev.len() && there.mes.len() == ev.len() { 0.0 } else { f64::INFINITY }, f64::max);
    let pct = 100.0 * off / super::inputs::swing(parsed)?;
    Ok((pct > 0.1).then(|| format!(
        "this Theta reads other values from the file than the one that solved it (up to {pct:.2} % of the pot): its payoffs or its count of the folded hands are others now. The strategies are the ones that fitted the old values: solve on, or solve the spot again"
    )))
}

/// What a save of `call` keeps: `save_settings` where the caller gives them (theta-api its own call, with what it reads itself), else the call. Second: what
/// the save has to say: names that are no setting, which nobody read and a file's reader could only wonder at.
pub(super) fn settings_of(call: &Call) -> Result<(Call, Vec<String>), String> {
    let Value::Object(given) = &call.save_settings else { return Ok((call.kept(), vec![])) };
    let (mut given, mut notes) = (given.clone(), vec![]);
    loop {
        let e = match Call::read(&Value::Object(given.clone())) {
            Ok(call) => return Ok((call.kept(), notes)),
            Err(e) => e,
        };
        let name = e.to_string().split("unknown field `").nth(1).and_then(|r| r.split('`').next()).filter(|k| given.contains_key(*k)).map(String::from);
        let Some(k) = name else { return Err(e.into()) };
        given.shift_remove(&k);
        notes.push(format!("{k}: no setting of this solve, which did not read it; not in the file"));
    }
}

/// The answer's `saved`. `notes`: of [`settings_of`].
pub(super) fn saved(path: &str, precision: &str, bytes: u64, started: std::time::Instant, notes: &[String]) -> Value {
    let mut saved = json!({"file": path, "format": "theta", "kind": "multiway", "precision": precision, "bytes": bytes, "ms": started.elapsed().as_millis() as u64});
    if !notes.is_empty() {
        saved["warnings"] = json!(notes);
    }
    saved
}

/// `e`, where it says that the tree of the file `path` does not fit, in the words of somebody who opens a file: its bets are what they are.
pub(super) fn too_large(path: Option<&str>, parsed: &Parsed, how: &Build, e: String) -> String {
    use theta_runtime::fault;
    let sizes = theta_postflop::multiway::solver::estimate(&parsed.cfg, &parsed.ranges, &parsed.payoff, &Build { compress: None, ..*how });
    match (path, sizes) {
        (Some(path), Ok(s)) if fault::of(&e).is_some_and(|f| f.code == fault::Code::Memory) => {
            let mb = |b: usize| b as f64 / 1e6;
            fault::said::memory_file(mb(s.bytes.min(s.bytes_packed)), mb(how.max_memory)).text(format!(
                "{path}: its tree needs {:.0} MB in f32 or {:.0} MB in 16 bits, more than the memory limit {:.0} MB (memory_limit_mb, or the memory available). Close other spots, or open it on a computer with more memory",
                mb(s.bytes), mb(s.bytes_packed), mb(how.max_memory)
            ))
        }
        _ => e,
    }
}

/// What opening the file has to say: ends paid otherwise, words of it that its settings contradict, a newer writer. Second: this Theta pays as the file says,
/// so that its results can be compared.
pub(super) fn read_with(loaded: Option<(&Index, &Contents)>, g: &Game, parsed: &Parsed) -> Result<(Vec<String>, bool), String> {
    let Some((i, said)) = loaded else { return Ok((vec![], true)) };
    let paid_otherwise = super::inputs::paid_otherwise(said.pot_worth.as_ref(), parsed)?;
    let as_paid = paid_otherwise.is_none();
    let notes = [
        paid_otherwise,
        theta_preflop::named::differs(&theta_runtime::file_notes::Notes::read(&i.meta).tournament, &g.notes.tournament),
        theta_runtime::file_notes::newer_writer(&i.meta),
    ];
    Ok((notes.into_iter().flatten().collect(), as_paid))
}

/// How a call ran: the device asked for, its threads and memory limit, the iteration it began at.
pub(super) struct Ran {
    pub device: route::Device,
    pub threads: usize,
    pub max_mem: usize,
    pub before: u64,
    pub seconds: f64,
}

/// Notes the call for the game's files (`theta_runtime::file_notes`): another storage than the file's, a GPU that refused or failed, the machine.
/// What of it the answer says besides.
pub(super) fn note(g: &mut Game, compress: Option<super::Compress>, loaded: Option<&Index>, routed: &route::Routed, ran: Ran) -> Vec<String> {
    let mut said = vec![];
    let packed = g.packed;
    if let Some(was) = loaded.map(|i| i.words.compressed).filter(|c| *c != packed) {
        let name = |sixteen: bool| if sixteen { "16bit" } else { "f32" };
        let asked = matches!(compress, Some(super::Compress::Said(_)));
        let why = if asked { "asked for (compress)" } else { "it does not fit the memory limit here" };
        g.notes.changed(ran.before, "storage", name(was), name(packed), why);
        said.push(format!("solved in storage {}, opened in {}: {why}; the gains are measured again", name(was), name(packed)));
    }
    let now = u64::from(g.iterations);
    if now <= ran.before && routed.gpu_failure.is_none() {
        return said;
    }
    let on_gpu = routed.backend != "cpu";
    let asked = matches!(ran.device, route::Device::Gpu | route::Device::GpuOnly);
    if let Some(why) = &routed.gpu_failure {
        g.notes.changed(ran.before, "device", "gpu", "cpu", &format!("the GPU failed, solved again: {why}"));
    } else if let Some(why) = routed.note.as_ref().filter(|_| asked && !on_gpu) {
        g.notes.changed(ran.before, "device", "gpu", "cpu", why);
    }
    g.notes.solved(theta_runtime::file_notes::Stretch {
        device: if on_gpu { "gpu".into() } else { "cpu".into() },
        gpu_kernel: on_gpu.then(|| routed.backend.to_string()),
        not_on_the_gpu: routed.note.clone().filter(|_| !on_gpu),
        gpu: on_gpu.then(theta_study::spots::gpu_identity).flatten().map(|g| g.text),
        threads: ran.threads,
        memory_limit: Some(ran.max_mem as u64),
        unit: "iterations",
        algorithm: None,
        iterations: (ran.before, now),
        seconds: ran.seconds,
    });
    said
}
