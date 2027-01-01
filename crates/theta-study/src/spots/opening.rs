//! Opening a `.theta` file of a 2-way spot: the one way in, for `postflop_load`, a spot read back after it was set aside (`Spot::reload`),
//! a ladder's copy and the solve cache's answers (packs and reports among them).
//!
//! **The order** (docs/reference/saves.md): read what the file says of how it was built ([`theta_postflop::save::Built`]); build that; put
//! the numbers in, every decision's shape checked; only then what today's settings ask for. Nothing of the tree or the storage is guessed
//! from the settings, the device, the tuning file or the memory of this machine: until 2026-12-25 they were, and a 16-bit spot solved on the
//! CPU did not open where its settings led to a GPU.
//!
//! What may still differ from the file: the storage, where the file's does not fit the memory limit and another holds its numbers (f32
//! averages into 16 bits, a last iterate into compact): every answer on the spot says so (`storage_note`), and its next file (`changes`). The device: a kernel that needs the full tree writes it out when a solve goes on,
//! or the CPU goes on where both trees do not fit.
//!
//! A refusal is one of the list in `round_trip_tests.rs`; a new one fails that test until it is on the list with its reason.

use super::contents::{Contents, Worth};
use super::resolved::PotWorth;
use theta_postflop::save::Built;
use super::notes::file_info;
use super::*;

/// A saved spot's file, to be read from its start.
pub(super) fn save_file(path: &str) -> Result<std::io::BufReader<std::fs::File>, theta_runtime::error::Error> {
    let file = std::fs::File::open(path).map_err(|e| said::file(path, &e).error(format!("{path}: {e}")).caused_by(e))?;
    Ok(std::io::BufReader::new(file))
}

/// What the reader asks of their machine. What the writer's settings said of one is not read: the file may come from another person's computer.
#[derive(Clone, Default, Deserialize)]
#[serde(default)]
pub(super) struct Own {
    /// Where a solve that goes on runs (None: as a new solve that names none).
    pub device: Option<Wanted>,
    pub gpu_share: Option<f32>,
    pub threads: Option<u32>,
    pub memory_mb: Option<f64>,
    /// It was in memory in this session.
    #[serde(skip)]
    pub held: bool,
}

impl Own {
    pub fn on(device: Option<Wanted>) -> Own {
        Own { device, ..Own::default() }
    }

    fn put(self, a: SolveArgs) -> SolveArgs {
        let Own { device, gpu_share, threads, memory_mb, held } = self;
        SolveArgs { device, gpu_share, threads, memory_mb, held, ..a }
    }
}

/// A file opened as `postflop_load` opens it; the reader's settings from their words.
#[cfg(test)]
pub(super) fn load_native(path: &str, device: Option<Wanted>) -> Result<Spot, String> {
    open(path, Own::on(device), Take::All)
}
#[cfg(test)]
pub(super) fn own(v: Value) -> Own {
    serde_json::from_value(v).unwrap()
}

/// Which of a file's numbers go into the memory. What is held on the game (nodelocks, bonuses, a trusted read) goes with each.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Take {
    All,
    /// The strategies alone, to study: in the smallest memory there is for them, whatever the file holds.
    Strategies,
}

/// A file's words, and the settings to build its spot with.
struct Read {
    path: String,
    index: theta_postflop::save::Index,
    contents: Contents,
    args: SolveArgs,
    trusted: Option<(usize, f64)>,
    /// What there is to say of the settings; and why it goes on without the pruning they ask for.
    notes: Vec<String>,
    unpruned: Option<String>,
}

/// The first half of every way to a spot from a file. `contents.kept.typed` is from here on what the open spot says it was solved with.
fn read(path: &str, own: Own) -> Result<Read, String> {
    let here = |e: String| format!("{path}: {e}");
    let mut file = save_file(path)?;
    let index = theta_postflop::save::Index::read(&mut file).map_err(String::from).map_err(here)?;
    let (mut contents, notes) = Contents::read(index.settings(), &index.meta, path)?;
    let (Some(inputs), Some(mut typed)) = (contents.kept.inputs.clone(), contents.kept.typed.take()) else {
        return Err(said::file_unreadable(path).text(format!("{path}: the file does not say what its spot is built from (settings.inputs, settings.spot)")));
    };
    // The board, the pot and the stack are the list's, in the words of the form where they are the same.
    (typed.board, typed.pot, typed.stack) = inputs.typed(&typed).map_err(here)?;
    inputs.blinds()?.say(&mut typed.small_blind, &mut typed.big_blind, &mut typed.ante, &mut typed.ante_type, typed.equity.as_ref());
    // Solved without the players who folded: so it is again, whatever the spot's seats would say to a new solve.
    if inputs.nobody_folded() && typed.bunching.is_none() {
        typed.bunching = Some(json!("none"));
    }
    // A solve goes on, or is solved again, by the method it was started with, whatever is automatic now.
    weight::as_solved(&mut typed, index.method(), index.storage().takes_dcfr_plus());
    let unpruned = weight::asked_in_vain(&typed);
    typed.prune = typed.prune.map(|p| p && unpruned.is_none());
    let args = SolveArgs { inputs: Some(inputs), accuracy_of: Some(contents.kept.target.rule), ..own.put(*typed) };
    contents.kept.typed = Some(args.typed());
    let trusted = index.trusted_read();
    Ok(Read { path: path.into(), index, contents, args, trusted, notes, unpruned })
}

/// The spot of a file, as it was saved.
pub(super) fn open(path: &str, own: Own, take: Take) -> Result<Spot, String> {
    let Read { index, contents, args: a, trusted, notes, unpruned, .. } = read(path, own)?;
    let study = take == Take::Strategies;
    let full = !index.strategies_only();
    let studied = |b: Built| Built { storage: None, averages: false, anywhere: true, ..b };
    let built = index.built().map(|b| if study { studied(b) } else { b }).map_err(|e| format!("{path}: {e}"))?;
    // A trusted read is walked in f32 with sums, and has rows of its own beside the tree.
    let after = trusted.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
    let args = as_built(a.clone(), built);
    let was = solved_in(&args);
    let (mut spot, _) = with_storage_for(after, || build_and_solve(&args, None)).map_err(|e| {
        let smaller = (full && !study).then(|| as_built(a, studied(built)));
        too_large(path, &args, smaller.as_ref(), after, e)
    })?;
    spot.kept = contents.kept;
    if study { spot.engine.load_strategies(path) } else { spot.engine.load_native(path) }.map_err(|e| format!("loading {path}: {e}"))?;
    same_nodelocks(&spot, &contents.commands).map_err(|e| unread(path, &e))?;
    if spot.fast {
        spot.engine.look_for_raw_locks()?;
        let storage = spot.engine.with_game(|g| g.storage())?;
        if storage.rounds() && spot.engine.holds_hands()? {
            spot.file_notes.push(format!("some hands are held by a PioSolver command (combo_lock_node), which storage {} keeps only roughly while the spot solves on: solve it again in f32 with postflop_lock", storage.name()));
        }
    } else {
        // (theta's own kernel reads the held hands from the tree, and its spots keep no state of Pio's.)
        spot.engine.take_frozen_hands();
    }
    if study && full {
        spot.study_of = theta_runtime::tempdir::canonical(path.as_ref()).ok();
        spot.file_notes.push(format!("opened to study: the strategies alone, held in {}; the file itself has the full solve", spot.engine.with_game(|g| g.storage().name())?));
    }
    // Another storage than the file's: only for want of memory, and never without a word.
    let now = spot.engine.with_game(|g| g.storage())?;
    if !built.anywhere && was != now {
        let why = "it does not fit the memory limit here";
        let (was, now) = (was.name(), now.name());
        spot.engine.with_game(|g| g.notes.changed(u64::from(g.iteration), "storage", was, now, why))?;
        spot.storage_note = Some(format!("solved in storage {was} and opened in {now}, as {was} does not fit the memory limit: the numbers are rounded, the file keeps the exact ones"));
        spot.kept.target.pace = spot.kept.target.pace.clone().in_another_storage(spot.last_iterate())?;
    }
    if let Some(why) = unpruned {
        spot.engine.with_game(|g| g.notes.changed(u64::from(g.iteration), "pruning", "on", "off", &why))?;
        spot.file_notes.push(why);
    }
    spot.file_notes.extend(notes);
    spot.file_notes.extend(index.remarks.as_ref().err().map(|e| e.to_string()));
    spot.file_notes.extend(theta_runtime::file_notes::newer_writer(&index.meta));
    let said = spot.engine.with_game(|g| std::mem::take(&mut g.notes.tournament))?;
    tournament(&mut spot, said)?;
    spot.file_notes.extend(spot.kept.model.as_ref().map(contents::PlayedAs::note));
    spot.nodelocks.incentives = spot.engine.with_game(|g| g.incentives_set())?;
    spot.results = spot_results(&mut spot)?;
    let paid_otherwise = paid_otherwise(contents.pot_worth.as_ref(), &spot)?;
    let as_paid = paid_otherwise.is_none();
    spot.file_notes.extend(paid_otherwise);
    if as_paid && full && !study && !built.anywhere && was == now && spot.kept.stale.is_none() {
        spot.file_notes.extend(measured_otherwise(&contents.results, &spot));
    }
    if let Some(note) = spot.storage_note.as_mut().filter(|_| now == KeptIn::Sixteen && !spot.kept.locked.is_empty()) {
        note.push_str(". Its nodelocks hold, and the CPU solves on with them; a new nodelock, and a GPU, need f32 (raise memory_mb)");
    }
    spot.engine.release_pool();
    Ok(spot)
}

/// `spot`'s own file, written in this session (set aside, a ladder's copy), as this user's spot: with what they asked of their machine when they
/// solved or opened it. The file does not say it (docs/reference/saves.md); the open spot does.
pub(super) fn read_back(spot: &Spot, path: &str) -> Result<Spot, String> {
    let (device, gpu_share) = spot.kept.typed.as_ref().map(|a| (a.device, a.gpu_share)).unwrap_or_default();
    let own = Own { threads: (spot.threads > 0).then_some(spot.threads as u32), memory_mb: spot.memory_mb, held: true, device, gpu_share };
    // (An answer of the solve cache goes on from the start by itself, and so does its copy.)
    Ok(Spot { from_cache: spot.from_cache, ..open(path, own, Take::All)? })
}

/// The spot of a file solved again from the start, as the file has it, to what its solve went to. `plain`: without its nodelocks, bonuses and trusted read.
/// Built as a new solve of its settings would be (its storage, the device of the reader's choice); what sits on the file's game is put on the empty tree
/// from the file opened by [`open`], in the least memory: none of its numbers is wanted. Where today's program gives its settings another tree, the
/// settings alone are solved, and that is said.
pub(super) fn solve_again(path: &str, plain: bool, own: Own) -> Result<Spot, String> {
    let read = read(path, own.clone())?;
    let trusted = read.trusted.filter(|_| !plain);
    let (again, lost) = if plain { (None, None) } else { resolve::of_file(what_sits_on_it(&read, own), || read.what_sits_on_it_in_words())? };
    let same_game = !plain && lost.is_none();
    let goal = read.contents.kept.target.aim.goal(None, None, &read.args.board);
    // (No time limit: a slower machine would stop earlier.)
    let args = SolveArgs { saved: true, again, time_limit: None, accuracy: Some(goal.accuracy), max_iterations: Some(goal.max), ..read.args };
    let after = trusted.map_or(After::Any, |(hero, _)| After::TrustedRead(1 - hero));
    let (mut spot, run) = with_storage_for(after, || aim::to_the_end(&args, goal))?;
    spot.run_on_opening = Some(run);
    resolve::the_rest(&mut spot, read.contents.kept, same_game, read.index.storage())?;
    tournament(&mut spot, theta_runtime::file_notes::Notes::read(&read.index.meta).tournament)?;
    spot.file_notes.extend(read.notes.into_iter().chain(lost).chain(read.unpruned));
    Ok(spot)
}

/// The file opened for its nodelocks, bonuses and trusted read.
fn what_sits_on_it(read: &Read, own: Own) -> Result<Spot, String> {
    let own = Own { memory_mb: own.memory_mb, ..Own::on(Some(Wanted::Cpu)) };
    // (A trusted read's walk and Pio's algorithms need the rows as they are; a lock of a raw command has its row in the strategies only, which are rounded there.)
    if read.trusted.is_none() && read.args.thetas() {
        let small = open(&read.path, own.clone(), Take::Strategies)?;
        if small.engine.may_edit_locks().is_ok() {
            return Ok(small);
        }
    }
    open(&read.path, own, Take::All)
}

impl Read {
    fn what_sits_on_it_in_words(&self) -> Vec<String> {
        let kept = &self.contents.kept;
        let bonuses = self.index.bonuses();
        let bonuses = (!bonuses.is_empty()).then(|| format!("the bonuses on actions ({})", bonuses.join(", ")));
        let trust = self.trusted.map(|(hero, p)| format!("the trusted read ({}, {} %)", ["OOP", "IP"][hero], (p * 1000.0).round() / 10.0));
        resolve::named(kept.locked.iter().chain(&self.contents.commands), &Value::Null).into_iter().chain(bonuses).chain(trust).collect()
    }
}

/// What each player has when the pot is lost and won, as the file says it and as this program pays it: a prize or a stack that went astray, or a payoff
/// model computed otherwise since. Said and not refused, as every release opens the files of those before it. A millionth of what the pot is worth is
/// no rounding between machines; of files of strategies too, whose results are not compared.
fn paid_otherwise(said: Option<&PotWorth>, spot: &Spot) -> Result<Option<String>, String> {
    let Some(p) = &spot.payoffs else { return Ok(None) };
    let now = p.pot_worth(spot.pot)?;
    let said = said.ok_or("the file does not say what the pot is worth (settings.pot_worth)")?;
    for ((i, who), all_in) in ["OOP", "IP"].iter().enumerate().flat_map(|x| [false, true].map(|k| (x, k))) {
        let of = |v: &PotWorth, w: usize, i: usize| v.at(all_in, w, i);
        let (lost, won) = (of(&now, 1 - i, i)?, of(&now, i, i)?);
        let (their_lost, their_won) = (of(said, 1 - i, i)?, of(said, i, i)?);
        let least = 1e-6 * (won - lost).abs().max(1e-3 * won.abs());
        if (lost - their_lost).abs() > least || (won - their_won).abs() > least {
            return Ok(Some(format!(
                "this Theta pays the ends otherwise than the one that solved the file: {who} has {their_won:.4} with the pot won{} and {their_lost:.4} with it lost there, {won:.4} and {lost:.4} here. All EVs and the accuracy shown are measured by this Theta's; the strategies are the ones that fitted the old values: solve on, or solve the spot again",
                if all_in { " all-in" } else { "" }
            )));
        }
    }
    Ok(None)
}

/// The file's results against those measured on opening: the same strategies in the same storage give the same numbers, unless this program pays the
/// ends or counts the folded hands otherwise than the one that solved it. A thousandth of the pot is no rounding.
fn measured_otherwise(said: &Worth, spot: &Spot) -> Option<String> {
    let now = Worth::from(&spot.results);
    let pairs = [(said.ev[0], now.ev[0]), (said.ev[1], now.ev[1]), (said.exploitability, now.exploitability)];
    let off = pairs.iter().filter_map(|(a, b)| Some((a.as_ref()? - b.as_ref()?).abs())).fold(0.0, f64::max);
    (off > 1e-3 * spot.scale).then(|| format!(
        "this Theta reads other values from the file than the one that solved it (up to {:.2} % of the pot): its payoffs or its count of the folded hands are others now. The strategies are the ones that fitted the old values: solve on, or solve the spot again",
        off / spot.scale * 100.0
    ))
}

/// The nodelocks the file's settings name, by whom they were put, against those its numbers were solved with ([`Contents::of`] names every one).
fn same_nodelocks(spot: &Spot, commands: &[String]) -> Result<(), String> {
    let held = spot.engine.locked_paths()?;
    let names = || spot.kept.locked.iter().chain(commands);
    let (said, there): (std::collections::HashSet<&String>, std::collections::HashSet<&String>) = (names().collect(), held.iter().collect());
    match (names().find(|p| !there.contains(p)), held.iter().find(|p| !said.contains(p))) {
        (Some(p), _) => Err(format!("settings.locked, settings.locked_by_commands: the numbers of the solve have no nodelock at '{p}'")),
        (_, Some(p)) => Err(format!("settings.locked, settings.locked_by_commands: neither names the nodelock at '{p}', which the numbers of the solve have")),
        _ => Ok(()),
    }
}

/// `e`, where it says that the tree of `path` does not fit, in the words of somebody who opens a file: its bets are what they are. What each
/// storage that holds its numbers takes, and `smaller`, the strategies alone, where they fit.
fn too_large(path: &str, args: &SolveArgs, smaller: Option<&SolveArgs>, after: After, e: String) -> String {
    use theta_runtime::fault;
    if !fault::of(&e).is_some_and(|f| f.code == fault::Code::Memory) {
        return e;
    }
    let size = |a: &SolveArgs| {
        let Info::Counted { estimate } = with_storage_for(after, || build_and_solve(&SolveArgs { estimate_only: true, build_only: false, ..a.clone() }, None)).ok()?.1 else { return None };
        Some((estimate.memory_bytes as f64 / 1e6, estimate.memory_limit? as f64 / 1e6, estimate.storage))
    };
    let Some((_, limit, _)) = size(args) else { return e };
    // (f32, 16 bits and compact by name: which of them hold this file is `build_and_solve`'s to say.)
    let mut sizes: Vec<(f64, String)> = [Storage::F32, Storage::Sixteen, Storage::Compact].into_iter()
        .filter_map(|s| {
            let (mb, _, got) = size(&SolveArgs { storage: Some(Asked::Named(s)), low_memory: args.low_memory.filter(|_| s == Storage::F32), memory_mb: Some(1e9), ..args.clone() })?;
            (got == s.name() && !(s == Storage::Compact && args.opened == Some(true))).then_some((mb, got))
        })
        .collect();
    sizes.sort_by(|a, b| b.0.total_cmp(&a.0));
    let least = sizes.last().map_or(0.0, |s| s.0);
    let list: Vec<String> = sizes.iter().map(|(mb, s)| format!("{mb:.0} MB in {s}")).collect();
    let study = smaller.and_then(size).filter(|(mb, limit, _)| mb <= limit);
    let instead = match &study {
        Some((mb, _, storage)) => format!("; its strategies alone, to study, fit ({mb:.0} MB in {storage}): postflop_load with contents \"strategy\""),
        None => String::new(),
    };
    let said = fault::said::memory_file(least, limit);
    // (The field: the app then asks whether to open it so.)
    if study.is_some() { said.field("contents") } else { said }.text(format!(
        "{path}: its tree needs {}, more than the memory limit {limit:.0} MB (THETA_MEMORY_MB, or the memory available){instead}. Else close other spots, or open it on a computer with more memory",
        list.join(" or ")
    ))
}

/// The tournament in words as the settings give it; `said`, the file's own, adds what only it knows. Where the two differ, a note.
fn tournament(spot: &mut Spot, said: Value) -> Result<(), String> {
    let built = spot.payoffs.as_ref().map_or(Value::Null, |p| p.tournament(false, &said));
    if !said.is_null() {
        spot.file_notes.extend(theta_preflop::named::differs(&said, &built));
    }
    spot.engine.with_game(|g| g.notes.tournament = built)
}

/// The storage a file with the settings `a` ([`as_built`]) was solved in. (Pio's algorithms know no other than f32.)
fn solved_in(a: &SolveArgs) -> KeptIn {
    if !a.thetas() {
        return KeptIn::F32;
    }
    choice::named(a.storage).unwrap_or(Storage::F32).kept_in(a.low_memory == Some(true))
}

/// The settings `a` of a file with its tree and storage as `built`.
pub(super) fn as_built(mut a: SolveArgs, built: Built) -> SolveArgs {
    (a.build_only, a.saved, a.opened) = (true, true, Some(built.averages));
    (a.isomorphic, a.dead_rivers) = (Some(built.isomorphic), Some(built.dead_rivers));
    // (None: strategies alone, for viewing: what the settings ask for, else f32.)
    let low = a.low_memory == Some(true);
    let storage = match built.storage {
        Some(KeptIn::LowMemory) => {
            a.low_memory = Some(true);
            Some(Storage::F32)
        }
        Some(s) => {
            a.low_memory = Some(false);
            Some(match s {
                KeptIn::F32 | KeptIn::LowMemory => Storage::F32,
                KeptIn::Sixteen => Storage::Sixteen,
                KeptIn::Compact => Storage::Compact,
                KeptIn::CompactAvg => Storage::CompactAvg,
            })
        }
        None if choice::named(a.storage).is_none() && !low => Some(Storage::F32),
        None => None,
    };
    if let Some(s) = storage {
        a.storage = Some(Asked::Named(s));
    }
    a
}

// ---------------------------------------------------------------- postflop_load

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LoadArgs {
    file: String,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    resolve: bool,
    #[serde(default)]
    plain: bool,
    #[serde(default)]
    hands: bool,
    #[serde(default)]
    device: Option<Wanted>,
    #[serde(default)]
    contents: Option<String>,
}

pub fn load_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["file"], "properties": {
        "file": {"type": "string", "description": "A .theta file (theta's postflop save)."},
        "handle": {"type": "string", "description": "Name to keep it under (default pf1, pf2, ..., on a server with an end of its own for each start)."},
        "resolve": {"type": "boolean", "default": false, "description": "Instead of reading the saved strategies, solve the spot again from the saved settings, to the accuracy the file was solved to (its last solve's; one that ran its iterations out: the accuracy it had reached) by the same rule and with at least its iteration limit, with the averaging weight it was solved with (cfr_variant). The spot is solved as the file has it: its nodelocks (a player model's too), bonuses (postflop_incentives) and trusted read hold. A file whose tree is not the one its settings give today (it is refused on opening) is solved from the settings alone, and the answer's file_info.notes name the nodelocks, bonuses and trusted read that were not taken over."},
        "plain": {"type": "boolean", "default": false, "description": "With resolve: solve the game alone, without the file's nodelocks, bonuses and trusted read."},
        "hands": {"type": "boolean", "default": false},
        "contents": {"type": "string", "enum": ["strategy"], "description": "Of a .theta file: open the strategies alone, to study, though it holds the full solve. For a tree that does not fit the memory: strategies take the least (about a quarter of f32). Nothing can be solved on from it but from the start; the file is not changed."},
        "device": {"type": "string", "enum": ["auto", "cpu", "gpu", "gpu_only", "both"], "description": "Where a solve that goes on from the file runs (resolve, a nodelock), as postflop_solve's device; default auto. Reading needs no GPU. The file does not choose: it may come from another computer."},
    }})
}

pub fn load(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    cfr_parked::opens(&a.file)?;
    load_any(a)
}

pub(super) fn load_any(a: LoadArgs) -> Result<Output, String> {
    if a.plain && !a.resolve {
        return Err("plain goes with resolve: true (an opened file has what it has; postflop_lock unlock_all takes nodelocks off)".into());
    }
    let spot = match a.contents.as_deref() {
        None => load_spot(&a.file, a.resolve, a.plain, a.device)?,
        Some("strategy") if a.resolve => return Err("contents \"strategy\" reads the file, resolve solves it again: one of them".into()),
        Some("strategy") if theta_save::native::is_theta_file(&a.file) => open(&a.file, Own::on(a.device), Take::Strategies)?,
        Some("strategy") => return Err(format!("{}: contents is for .theta files (a .cfr has strategies only)", a.file)),
        Some(other) => return Err(format!("contents {other:?}: \"strategy\", or leave it out")),
    };
    opened(&a, spot)
}

/// `postflop_load` of a file of the solve cache: the answer of a solve, which goes on from the start where the file is a fast pack's.
pub fn load_cached(args: &Value) -> Result<Output, String> {
    let a: LoadArgs = crate::parse(args)?;
    cfr_parked::opens(&a.file)?;
    let mut spot = load_spot(&a.file, a.resolve, false, a.device)?;
    spot.from_cache = true;
    opened(&a, spot)
}

fn opened(a: &LoadArgs, mut spot: Spot) -> Result<Output, String> {
    let handle = a.handle.clone().filter(|h| !h.trim().is_empty()).unwrap_or_else(new_handle);
    let root = read_node(&mut spot, "r:0", vec![], a.hands)?;
    let mut out = results_json(&spot);
    out["handle"] = json!(handle);
    out["pot"] = json!(spot.pot);
    out["stack"] = json!(spot.stack);
    out["board"] = json!(spot.board);
    // What a solve again goes to where its call names no number (the app fills its form with it).
    let goal = spot.goal(None, None);
    out["target"] = json!({"accuracy_pct": goal.accuracy, "accuracy_of": spot.stops_by(), "max_iterations": goal.max, "from": goal.from});
    let mut settings = spot.kept.typed.as_ref().map_or(Value::Null, |a| a.said());
    // (Under chip EV the rules change nothing after the flop.)
    let list = spot.kept.inputs.as_ref();
    crate::rules::put_back(&mut settings, list.and_then(|i| i.rules_of_payoffs()), list.and_then(|i| i.grain()), super::icm::grain_of_call);
    out["spot"] = settings;
    // (What the form shows where the call named no sizes.)
    if let Some(i) = &spot.kept.inputs {
        out["inputs"] = json!({"tree": i.tree_in_words()});
    }
    // The averaging weight of what was read or solved again, as run.cfr_variant of a solve; not where a .cfr does not say it.
    if let Some(v) = weight::named(&spot)? {
        out["cfr_variant"] = json!(v);
    }
    out["file_info"] = file_info(&spot)?;
    let mut text = format!("{}\n\n{}", results_text(&spot, &handle), root.text);
    let warnings: Vec<String> = spot.nodelocks.guessed.clone().into_iter().chain(super::notes::of_the_mix(&spot)?).collect();
    if !warnings.is_empty() {
        warnings.iter().for_each(|w| text.push_str(&format!("\nwarning: {w}")));
        out["warnings"] = json!(warnings);
    }
    out["root"] = root.json;
    if let Some(run) = spot.run_on_opening.take() {
        crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
        out["run"] = json!(run);
    }
    let model = spot.kept.model.clone();
    let handle = register(Some(handle), spot);
    super::as_model::opened(&handle, model.as_ref());
    Ok(Output { json: out, text })
}
