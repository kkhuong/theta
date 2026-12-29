//! A hand of the enumerated engine in a `.theta` file (`enumerated` of its words, docs/reference/theta-format.md): the list of inputs, the tree and the
//! fingerprint are those of every hand before the flop; the numbers are zstd frames of their own, all that the solver knows, in double precision
//! (`theta_preflop::nash::state`). Opened, the hand answers as the solve did and goes on as if it had never been closed, to the bit.
//!
//! The frames: 64-bit little-endian words, one behind the other, a million bytes a frame, as byte planes (every first byte of the words, then every second,
//! ...). The checksum is of the list, of the words beside and of the frames: none of them fits another hand's.

use crate::inputs::{self, Engine, Inputs};
use crate::{fingerprint, Body, Save, SavedNode};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Seek, Write};
use theta_preflop::abstraction::sha256::Sha256;
use theta_preflop::nash::state::{share, Tape};
use theta_preflop::nash::{EquityModel, Solver};
use theta_runtime::fault::said;
use theta_runtime::stored;

/// The name in the file's words.
pub const KEY: &str = "enumerated";
/// Words a frame.
const FRAME: usize = 1 << 17;
/// Frames packed or unpacked side by side.
const TOGETHER: usize = 32;
/// Two values are the same up to this share of the larger.
const SAME: f64 = 1e-6;

/// What is said beside the numbers: every field there, null where there is nothing, and no other.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Words {
    pub iterations: usize,
    /// Of the call that made the hand.
    pub seed: u64,
    pub accuracy: Accuracy,
    /// For whoever reads the file: the nodelocks themselves are in the numbers, and so is the read.
    pub nodelocks: Vec<Nodelock>,
    #[serde(deserialize_with = "inputs::named")]
    pub trusted_read: Option<TrustedRead>,
    /// What an answer says of the models under `models`.
    #[serde(deserialize_with = "inputs::named")]
    pub player_models: Option<Value>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Accuracy {
    /// By seat, what the best response gains.
    pub gains: Vec<f64>,
    pub largest_gain: f64,
    /// "largest gain".
    pub accuracy_of: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Nodelock {
    pub line: String,
    /// By their place.
    pub actions: Vec<usize>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TrustedRead {
    pub trust: f64,
    pub seats: Vec<usize>,
}

/// The numbers of a solve as they lie in the file, and what is said beside them.
#[derive(Debug, Clone, PartialEq)]
pub struct Exact {
    pub words: Words,
    /// A zstd frame and its length unpacked.
    frames: Vec<(Vec<u8>, u32)>,
}

/// What an operation says that reads hands of the Monte Carlo engine only.
pub fn refused(path: &str) -> String {
    format!("{path} is a hand of the enumerated engine (every deal counted): \"load\" and the app open it, this reads hands of the Monte Carlo engine only")
}

/// What a file of HRC's is refused with.
pub const NOT_HRCZ: &str = "an .hrcz holds no results of an enumerated hand: save it as a .theta file (the name ending in .theta), which holds all of it";

fn planes(words: &[u64]) -> Vec<u8> {
    let mut out = vec![0u8; words.len() * 8];
    for (b, plane) in out.chunks_exact_mut(words.len()).enumerate() {
        plane.iter_mut().zip(words).for_each(|(o, w)| *o = (w >> (8 * b)) as u8);
    }
    out
}

fn unplanes(raw: &[u8]) -> Vec<u64> {
    let mut out = vec![0u64; raw.len() / 8];
    if !out.is_empty() {
        for (b, plane) in raw.chunks_exact(raw.len() / 8).enumerate() {
            out.iter_mut().zip(plane).for_each(|(w, &p)| *w |= u64::from(p) << (8 * b));
        }
    }
    out
}

#[derive(Default)]
struct Writing {
    words: Vec<u64>,
    frames: Vec<(Vec<u8>, u32)>,
}

impl Writing {
    fn pack(&mut self) -> Result<(), String> {
        let done: Vec<_> = self.words.par_chunks(FRAME).map(|w| Ok((stored::pack(&planes(w), 3)?, w.len() as u32 * 8))).collect::<Result<_, String>>()?;
        self.frames.extend(done);
        self.words.clear();
        Ok(())
    }

    fn full(&mut self) -> Result<(), String> {
        // (Whole frames only, but for the last.)
        if self.words.len() < FRAME * TOGETHER {
            return Ok(());
        }
        let rest = self.words.split_off(FRAME * TOGETHER);
        self.pack()?;
        self.words = rest;
        Ok(())
    }
}

impl Tape for Writing {
    fn floats(&mut self, values: &mut [f64]) -> Result<(), String> {
        if !values.iter().all(|v| v.is_finite()) {
            return Err("the solve holds something that is no number: it cannot be saved".into());
        }
        self.words.extend(values.iter().map(|v| v.to_bits()));
        self.full()
    }

    fn word(&mut self, value: &mut u64) -> Result<(), String> {
        self.words.push(*value);
        self.full()
    }
}

struct Reading<'a> {
    frames: &'a [(Vec<u8>, u32)],
    words: Vec<u64>,
    at: usize,
}

impl Reading<'_> {
    fn next(&mut self, n: usize) -> Result<&[u64], String> {
        while self.words.len() - self.at < n {
            if self.frames.is_empty() {
                return Err("the numbers of the solve end early".into());
            }
            let (now, later) = self.frames.split_at(self.frames.len().min(TOGETHER));
            self.frames = later;
            self.words.drain(..self.at);
            self.at = 0;
            let more: Vec<Vec<u64>> = now.par_iter().map(|(f, raw)| Ok(unplanes(&stored::unpack(f, u64::from(*raw), stored::CHUNK_MAX)?))).collect::<Result<_, String>>()?;
            more.iter().for_each(|m| self.words.extend(m));
        }
        self.at += n;
        Ok(&self.words[self.at - n..self.at])
    }
}

impl Tape for Reading<'_> {
    fn floats(&mut self, values: &mut [f64]) -> Result<(), String> {
        let from = self.next(values.len())?;
        values.iter_mut().zip(from).for_each(|(v, w)| *v = f64::from_bits(*w));
        // (An action no hand of the others ever meets has no value; no number of the solve itself is one.)
        if values.iter().all(|v| v.is_finite()) { Ok(()) } else { Err("the numbers of the solve hold something that is no number".into()) }
    }

    fn word(&mut self, value: &mut u64) -> Result<(), String> {
        *value = self.next(1)?[0];
        Ok(())
    }
}

impl Exact {
    fn sum(settings: &Value, state: &Value, words: &Value, frames: &[(Vec<u8>, u32)]) -> String {
        let mut sum = Sha256::new();
        for v in [&settings[inputs::KEY], &settings[inputs::FINGERPRINT], state, words] {
            sum.update(&theta_runtime::answers::in_bytes(v));
        }
        frames.iter().for_each(|(f, _)| sum.update(f));
        sum.finish_hex()
    }

    /// Puts the frames at `offset`; the words that go into the file.
    pub(crate) fn write<W: Write>(&self, save: &Save, w: &mut W, offset: &mut u64) -> Result<Value, String> {
        let mut words = json!(self.words);
        let sha256 = Self::sum(&save.settings, &save.state, &words, &self.frames);
        words["at"] = json!(*offset);
        words["frames"] = self.frames.iter().map(|(f, raw)| json!([f.len(), raw])).collect();
        words["sha256"] = json!(sha256);
        for (f, _) in &self.frames {
            w.write_all(f).map_err(|e| e.to_string())?;
            *offset += f.len() as u64;
        }
        Ok(words)
    }

    /// Those of the file; None: a hand of the Monte Carlo engine. The list says which, so that neither passes for the other.
    pub(crate) fn read<R: Read + Seek>(index: &crate::native::Index, r: &mut R) -> Result<Option<Exact>, String> {
        let damaged = |why: &str| said::file_unreadable("This file").text(format!("the numbers of the solve: {why}"));
        let list = Inputs::among(&index.settings)?.ok_or("no list")?;
        let words = &index.meta[KEY];
        match (list.engine()?, words.is_object()) {
            (Engine::MonteCarlo, false) if words.is_null() => return Ok(None),
            (Engine::Enumerated(..), true) => {}
            _ => return Err(damaged("they are not of the algorithm the file names")),
        }
        let mut words = words.clone();
        let m = words.as_object_mut().expect("asked above");
        let mut take = |k: &str| m.shift_remove(k).unwrap_or(Value::Null);
        let (at, frames, sha256) = (take("at"), take("frames"), take("sha256"));
        let mut at = at.as_u64().ok_or_else(|| damaged("no place"))?;
        let mut sizes: Vec<(u64, u32)> = Vec::new();
        for f in frames.as_array().ok_or_else(|| damaged("no frames"))? {
            let size = |i: usize| f[i].as_u64().ok_or_else(|| damaged("a frame without a size"));
            let raw = u32::try_from(size(1)?).ok().filter(|r| *r as usize <= FRAME * 8 && r % 8 == 0 && *r > 0).ok_or_else(|| damaged("a frame of no size of a frame"))?;
            sizes.push((size(0)?, raw));
        }
        // Unpacked into the hand, beside the frames of a moment.
        stored::fits(sizes.iter().map(|s| u64::from(s.1)).sum::<u64>().saturating_mul(2), "")?;
        let mut read = Vec::with_capacity(sizes.len());
        for (len, raw) in sizes {
            theta_preflop::interrupt::check()?;
            read.push((stored::read_at(r, at, len).map_err(|_| damaged("the file ends early"))?, raw));
            at = at.saturating_add(len);
        }
        if sha256.as_str() != Some(&Self::sum(&index.settings, &index.state, &words, &read)) {
            return Err(damaged("they are damaged, or belong to another hand (another checksum)"));
        }
        let words = Words::deserialize(words).map_err(|e| damaged(&e.to_string()))?;
        Ok(Some(Exact { words, frames: read }))
    }

    /// How many bytes the numbers take in the file, and unpacked.
    pub fn bytes(&self) -> (u64, u64) {
        self.frames.iter().fold((0, 0), |(a, b), (f, raw)| (a + f.len() as u64, b + u64::from(*raw)))
    }
}

/// How well a hand is solved: per player what the best response gains, and the worst.
fn accuracy(solver: &Solver) -> Result<(Vec<f64>, Vec<f64>), String> {
    let of = |f: &dyn Fn(usize) -> Result<f64, String>| (0..solver.setup.players()).map(f).collect::<Result<Vec<f64>, String>>();
    Ok((of(&|p| solver.ev(p))?, of(&|p| solver.exploitability(p))?))
}

impl Save {
    /// Everything `solver` knows. `settings`: HRC's words of the hand, with the list it was built from under [`inputs::KEY`].
    pub fn of_enumerated(solver: &mut Solver, mut settings: Value) -> Result<Save, String> {
        if solver.setup.stacks.iter().any(|&s| s >= 1 << 47) {
            return Err("a stack this large cannot be saved: a file holds amounts below 1.4e12 chips".into());
        }
        // (A step may have gone over to the other algorithm.)
        settings[inputs::KEY]["algorithm"] = json!(if solver.is_fictitious_play() { "fictitious_play" } else { "cfr_plus" });
        let list = Inputs::among(&settings)?.ok_or("the hand has no list of what it is built from")?;
        let Engine::Enumerated(_, folded) = list.engine()? else { return Err("the list is of a hand of the Monte Carlo engine".into()) };
        if folded != solver.bunching() {
            return Err("the list names another way of counting the folded cards than the solve has".into());
        }
        settings[inputs::FINGERPRINT] = json!(fingerprint::of_enumerated(solver, &settings[inputs::KEY]));
        let nodes = solver.nodes.iter().map(|n| SavedNode {
            parent: n.parent.map(|p| p.0),
            actions: n.edge.clone(),
            body: match n.decision() {
                Some(d) => Body::Decision { street: 0, player: d.actor as u8, children: d.children.iter().map(|&c| Some(c)).collect(), data: None },
                None => Body::End { data: None, street: n.end().map(|e| e.street) },
            },
        });
        let nodes = nodes.collect();
        let (ev, gains) = accuracy(solver)?;
        let nodelocks = (0..solver.nodes.len()).filter_map(|i| {
            let d = solver.nodes[i].decision()?;
            let actions: Vec<usize> = (0..d.children.len()).filter(|&a| solver.is_locked(i, a)).collect();
            (!actions.is_empty()).then(|| Nodelock { line: solver.nodes[i].path_string(), actions })
        }).collect();
        let words = Words {
            iterations: solver.iterations,
            seed: solver.seed,
            accuracy: Accuracy { largest_gain: theta_runtime::gains::worst_gain(&gains)?, gains, accuracy_of: "largest gain".into() },
            nodelocks,
            trusted_read: solver.trust().map(|(trust, seats)| TrustedRead { trust, seats: seats.to_vec() }),
            player_models: solver.note.as_deref().map(serde_json::from_str::<Value>).transpose().map_err(|e| e.to_string())?,
        };
        let mut tape = Writing::default();
        solver.state(&mut tape, false)?;
        tape.pack()?;
        solver.notes.id.get();
        let mut save = Save {
            settings,
            state: json!({"eqpre": solver.start_equity()?, "eqpost": ev}),
            nodes,
            notes: solver.notes.clone(),
            game: Value::Null,
            next_hands: solver.valuation.next_hands().map(|k| Ok(k.into())),
            enumerated: Some(Exact { words, frames: tape.frames }),
        };
        save.spell_out(&solver.setup, &solver.valuation.model);
        save.game["bunching"] = json!(solver.bunching().name());
        save.game["method"] = json!({"engine": "enumerated", "algorithm": save.settings[inputs::KEY]["algorithm"]});
        Ok(save)
    }

    /// The solver of a file of the enumerated engine as it was saved, and what this Theta values otherwise than the file says. No iteration is run, and no
    /// next hand of FGS where the file has them.
    pub fn enumerated_solver(&self) -> Result<(Solver, Vec<String>), String> {
        let exact = self.enumerated.as_ref().ok_or("a hand of the Monte Carlo engine")?;
        let list = Inputs::among(&self.settings)?.ok_or("the file has no list of what the hand is built from")?;
        let damaged = |e: String| said::file_unreadable("This file").text(e);
        let (mut solver, from_the_file, mut told) = crate::setup::enumerated_of_a_file(&list, self)?;
        let here = fingerprint::of_enumerated(&solver, &self.settings[inputs::KEY]);
        if self.settings[inputs::FINGERPRINT].as_str() != Some(&here) {
            return Err(theta_runtime::answers::another("hand", &here, &self.settings[inputs::FINGERPRINT]));
        }
        let mut tape = Reading { frames: &exact.frames, words: vec![], at: 0 };
        let apart = solver.state(&mut tape, true).map_err(damaged)?;
        if tape.at != tape.words.len() || !tape.frames.is_empty() {
            return Err(damaged("the file has more numbers than the solve".into()));
        }
        solver.notes = self.notes.clone();
        solver.seed = exact.words.seed;
        solver.note = exact.words.player_models.as_ref().map(Value::to_string);
        // What is worth something else here than in the file: its own values stay.
        const WHY: &str = "The strategies were solved with the file's values, which stay; to solve with this Theta's, solve the hand again.";
        let shown = |v: f64| if matches!(solver.valuation.model, EquityModel::ChipEv { .. }) { solver.setup.grain.value(v) } else { v };
        if let Some(a) = apart.filter(|a| share((a.file, a.here)) > SAME) {
            told.push(format!("This Theta values ends of the hand otherwise than the file; most after {}: {} in the file, {} here. {WHY}", a.path, shown(a.file), shown(a.here)));
        }
        let (ev, gains) = accuracy(&solver)?;
        let start = solver.start_equity()?;
        let scale = start.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(f64::MIN_POSITIVE);
        for (what, file, here) in [("the players' stacks before the hand", &self.state["eqpre"], &start), ("the strategies", &self.state["eqpost"], &ev), ("the best responses to them", &json!(exact.words.accuracy.gains), &gains)] {
            let file: Vec<f64> = file.as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            if file.len() != here.len() || file.iter().zip(here).any(|(a, b)| (a - b).abs() > SAME * scale) {
                let list = |v: &[f64]| v.iter().map(|&v| shown(v).to_string()).collect::<Vec<_>>().join(", ");
                told.push(format!("This Theta values {what} otherwise than the file: {} in the file, {} here. {WHY}", list(&file), list(here)));
            }
        }
        if from_the_file && solver.valuation.simulated() > 0 {
            told.push("The file does not have all of its values of the next hands (FGS): the missing ones were worked out again.".into());
        }
        Ok((solver, told))
    }
}
