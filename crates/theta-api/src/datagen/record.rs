//! A fleet record (one JSON line; theta/datagen/README.md) and the validator every record passes before it is written,
//! before upload, and again before training.
//!
//! A record carries its mix and number, block and slot, tags, the complete spot (`inputs`, `run`: the source of truth, it can be
//! solved again from them alone; `beside`), the raw per-combo outputs of the solve (`outputs`, or `error` when the solve failed: failed and
//! unconverged solves are kept), the code that made it, device, machine class and timestamps, and its own checksum.
//!
//! **What a reader does with what it does not know.** A field it does not know is left alone and counted: fields may be added
//! under the same schema only where they change nothing about the others. Everything that changes what the numbers mean is
//! named in `requires`; a reader that does not know one of those words, the schema or the mix passes the record over and
//! counts it ([`Refusal::Unknown`]), and never reads it as something else.
//!
//! leafnet_data's lines from before the fleet (no `schema`) are read as mix 0 (legacy): their own labels, no redraw check;
//! reserved numbers, NaN labels and another net are refused.

use super::blocks::{Blocks, Slot};
use super::facts;
use super::form::Spot;
use super::labels::{whole_commit, Built, Labels};
use super::mixes::{self, Kind, Mix, NetSpec, Tags};
use super::shard::ShardName;
use super::solve::Outputs;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The record form this build writes and reads. 1 and 2 were drafts of 2026-12-22 and 23 that no record was made in.
pub const SCHEMA: u32 = 3;

/// The words of `requires` this build knows.
pub fn known(word: &str) -> bool {
    let (what, which) = word.split_once(':').unwrap_or((word, ""));
    match what {
        "start" => ["flop", "turn", "river"].contains(&which),
        "players" => which.parse::<usize>().is_ok_and(|n| (2..=super::drawn::MAX_PLAYERS).contains(&n)),
        "payoff" => super::drawn::PAYOFFS.contains(&which),
        "bunching" => ["marginal", "separable", "exact"].contains(&which),
        "rake" => which.is_empty(),
        _ => false,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub schema: u32,
    /// What a reader must know to read this record right ([`super::form::View::requires`]).
    pub requires: Vec<String>,
    pub mix: u32,
    /// The mix's recipe hash (mixes.json `sha256`) when the record was made.
    pub mix_sha256: String,
    pub n: u64,
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    /// What kind of data this is (the mix's tags, copied): a short summary for sorting, not solver input.
    pub tags: Tags,
    /// The complete spot: `inputs`, `beside` and `run`.
    #[serde(flatten)]
    pub spot: Spot,
    /// The raw outputs; None when the solve failed (`error` says why).
    pub outputs: Option<Outputs>,
    pub error: Option<String>,
    /// What made the record ([`super::labels::Built`]), and the label version its solver is listed under.
    pub code: Built,
    pub label_version: u32,
    /// cpu or gpu: what solved it; with `gpu_refused` the GPU's reason for leaving it to the CPU.
    pub device: String,
    pub gpu_refused: Option<String>,
    /// GPU solves: the sums mode (f32 or split) and the backend (metal, cubecl-cuda, cubecl-vulkan, cubecl-metal). None on the CPU.
    pub gpu_sums: Option<String>,
    pub gpu_kernel: Option<String>,
    /// A machine class (e.g. runpod-rtx4090, mac-m3pro); never a host name.
    pub machine: String,
    /// Unix seconds.
    pub started: f64,
    pub finished: f64,
    /// Imported data: where it came from and its licence (the mix's `source`, plus the source's own ids).
    pub imported: Option<Value>,
    /// SHA-256 of the line without this field ([`to_line`]); always the last field.
    pub sha256: String,
}

const SEAL: &str = ",\"sha256\":\"";

/// The record as its line, with its checksum: SHA-256 (hex) over the line without the `sha256` field, i.e. with
/// `,"sha256":"..."` before the closing brace taken out.
pub fn to_line(r: &Record) -> Result<String, String> {
    let line = serde_json::to_string(&Record { sha256: String::new(), ..r.clone() }).map_err(|e| e.to_string())?;
    let open = line.strip_suffix(&format!("{SEAL}\"}}")).ok_or("a record's last field is its checksum")?;
    Ok(seal(open))
}

/// Closes a record's text (everything before the checksum, without the last brace).
fn seal(open: &str) -> String {
    let sum = mixes::sha256_hex(format!("{open}}}").as_bytes());
    format!("{open}{SEAL}{sum}\"}}")
}

/// Whether a line carries the checksum of its own text.
pub fn check_seal(line: &str) -> Result<(), String> {
    let line = line.trim_end();
    let (open, rest) = line.rsplit_once(SEAL).ok_or("no checksum (sha256, the last field)")?;
    if rest.len() != 66 || !rest.ends_with("\"}") {
        return Err("sha256 is not the last field of the line".into());
    }
    if seal(open) != line {
        return Err("the line is not the one its checksum was made of".into());
    }
    Ok(())
}

/// Why a record is refused, or (`Unknown`) passed over.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// Not a record of this schema (unparseable, missing fields, wrong shapes).
    Schema(String),
    /// A kind of record this build does not know: passed over and counted, no fault of the record.
    Unknown(String),
    /// The line was changed after it was made.
    Checksum(String),
    /// A mix whose recipe differs from the record's, or not the mix expected.
    WrongMix(String),
    /// Made by a solver that is not listed under the mix's label version, or by a changed checkout.
    WrongLabels(String),
    /// A reserved number (test or eval spots).
    Reserved(String),
    /// The number is not the record's block / slot, or not the block expected.
    WrongBlock(String),
    /// The inputs are not what the number draws.
    RedrawMismatch(String),
    /// A value that must be finite is not.
    NanLabel(String),
    /// A solve that says it converged above the target; with `Expect::converged` every solve above its target.
    AboveTarget(String),
    /// The same (mix, number) twice.
    Duplicate(String),
    /// The record's tags are not its mix's.
    WrongTags(String),
    /// A record of another kind than the net being trained (net, pot_players, payoff).
    WrongNet(String),
    /// The solve ran with other settings than the recipe asks for.
    Settings(String),
    /// The outputs break a rule every solve keeps (sums, best response at least the EV, bounds, decisions).
    Invariant(String),
    /// Two combos that only a suit swap tells apart have different values.
    Twins(String),
}

impl Refusal {
    fn parts(&self) -> (&'static str, &str) {
        match self {
            Refusal::Schema(s) => ("schema", s),
            Refusal::Unknown(s) => ("unknown", s),
            Refusal::Checksum(s) => ("checksum", s),
            Refusal::WrongMix(s) => ("wrong_mix", s),
            Refusal::WrongLabels(s) => ("wrong_labels", s),
            Refusal::Reserved(s) => ("reserved", s),
            Refusal::WrongBlock(s) => ("wrong_block", s),
            Refusal::RedrawMismatch(s) => ("redraw_mismatch", s),
            Refusal::NanLabel(s) => ("nan_label", s),
            Refusal::AboveTarget(s) => ("above_target", s),
            Refusal::Duplicate(s) => ("duplicate", s),
            Refusal::WrongTags(s) => ("wrong_tags", s),
            Refusal::WrongNet(s) => ("wrong_net", s),
            Refusal::Settings(s) => ("settings", s),
            Refusal::Invariant(s) => ("invariant", s),
            Refusal::Twins(s) => ("twins", s),
        }
    }

    pub fn code(&self) -> &'static str {
        self.parts().0
    }

    /// Passed over rather than refused.
    pub fn passed_over(&self) -> bool {
        matches!(self, Refusal::Unknown(_))
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (code, why) = self.parts();
        write!(f, "{code}: {why}")
    }
}

/// What the caller expects of the records (the worker: its own mix, block and slot; a training run: its net).
#[derive(Clone, Debug, Default)]
pub struct Expect {
    pub mix: Option<u32>,
    pub block: Option<u64>,
    /// (slot, of).
    pub slot: Option<(u64, u64)>,
    /// The net being trained: records of another net, pot size (players in the pot) or payoff are refused.
    pub net: Option<NetSpec>,
    /// Labels to train on: a failed solve, or one that stopped above its target, is refused.
    pub converged: bool,
}

fn check_net(t: &Tags, expect: &Expect) -> Result<(), Refusal> {
    match &expect.net {
        Some(spec) if !spec.accepts(t) => Err(Refusal::WrongNet(format!(
            "a {} record ({}) where a {} net for {} players in the pot with {} payoffs is trained",
            t.label(),
            t.path(),
            spec.net,
            spec.pot_players,
            spec.payoff
        ))),
        _ => Ok(()),
    }
}

/// A record that passed.
#[derive(Clone, Debug)]
pub struct Valid {
    pub mix: u32,
    pub n: u64,
    /// The solve failed (no outputs) or did not reach its target.
    pub failed: bool,
    pub unconverged: bool,
    pub legacy: bool,
    /// Whether the spot was drawn again and is the same (false: imported, or a list of spots this machine has not).
    pub redrawn: bool,
    /// Fields this build does not know, left alone.
    pub unknown_fields: Vec<String>,
}

/// Checks one line.
pub fn validate_line(line: &str, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let (r, unknown_fields) = match read_line(line)? {
        Read::Legacy(v) => return validate_legacy(&v, mixes, blocks, expect),
        Read::Record(r, u) => (r, u),
    };
    if mixes::find(mixes, r.mix).is_none() {
        return Err(Refusal::Unknown(format!("mix {} is not in this build's mixes.json", r.mix)));
    }
    Ok(Valid { unknown_fields, ..validate(&r, mixes, blocks, expect)? })
}

pub enum Read {
    Legacy(Value),
    /// The record and the fields of it this build does not know.
    Record(Box<Record>, Vec<String>),
}

/// Reads a line without judging its contents: its form, what it requires of a reader, its checksum, no field missing.
pub fn read_line(line: &str) -> Result<Read, Refusal> {
    let v: Value = serde_json::from_str(line).map_err(|e| Refusal::Schema(format!("not JSON: {e}")))?;
    match v.get("schema") {
        None => return Ok(Read::Legacy(v)),
        Some(s) if s.as_u64() == Some(SCHEMA as u64) => {}
        Some(s) if s.as_u64().is_some_and(|s| s > SCHEMA as u64) => return Err(Refusal::Unknown(format!("schema {s} (this build reads {SCHEMA})"))),
        Some(s) => return Err(Refusal::Schema(format!("schema {s} (this build reads {SCHEMA})"))),
    }
    // Before anything else is read as what this build takes it for.
    let words = v.get("requires").and_then(Value::as_array).ok_or_else(|| Refusal::Schema("requires is missing".into()))?;
    if let Some(w) = words.iter().find(|w| !w.as_str().is_some_and(known)) {
        return Err(Refusal::Unknown(format!("it requires {w}, which this build does not know")));
    }
    check_seal(line).map_err(Refusal::Checksum)?;
    // A list of a newer form, or one with a setting this build has no name for, is another game than this build would read.
    if let Err(e) = super::form::List::parse(&v["inputs"]) {
        let newer = v["inputs"]["version"].as_u64().is_some_and(|n| n > theta_study::spots::resolved::VERSION as u64);
        return Err(if newer || e.contains("unknown field") || e.contains("unknown variant") { Refusal::Unknown(format!("inputs: {e}")) } else { Refusal::Schema(format!("inputs: {e}")) });
    }
    let r: Record = serde_json::from_value(v.clone()).map_err(|e| Refusal::Schema(e.to_string()))?;
    let mine = serde_json::to_value(&r).map_err(|e| Refusal::Schema(e.to_string()))?;
    let (mut missing, mut unknown) = (Vec::new(), Vec::new());
    differing_keys(&mine, &v, "", &mut missing);
    differing_keys(&v, &mine, "", &mut unknown);
    if !missing.is_empty() {
        return Err(Refusal::Schema(format!("missing: {}", missing.join(", "))));
    }
    Ok(Read::Record(Box::new(r), unknown))
}

/// The keys of `a`'s objects that `b`'s have not (paths; every element of a list against its own).
fn differing_keys(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                let path = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                match y.get(k) {
                    Some(w) => differing_keys(v, w, &path, out),
                    None => out.push(path),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => x.iter().zip(y).enumerate().for_each(|(i, (v, w))| differing_keys(v, w, &format!("{at}[{i}]"), out)),
        _ => {}
    }
}

/// Checks a record: mix, tags and labels, reserved numbers, block and slot, the inputs redrawn (or, for imports, their
/// source), the solve's settings, and the outputs' rules.
pub fn validate(r: &Record, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let mix = mixes::find(mixes, r.mix).ok_or_else(|| Refusal::WrongMix(format!("mix {} is not in mixes.json", r.mix)))?;
    if let Some(m) = expect.mix.filter(|&m| m != r.mix) {
        return Err(Refusal::WrongMix(format!("mix {} where mix {m} was expected", r.mix)));
    }
    if mix.kind == Kind::Legacy {
        return Err(Refusal::WrongMix("mix 0 (legacy) is read from leafnet_data's lines only".into()));
    }
    let view = r.spot.view().map_err(Refusal::Schema)?;
    if r.schema != SCHEMA || r.requires != view.requires() {
        return Err(Refusal::Schema(format!("schema {}, requires {:?}: its spot asks for {:?}", r.schema, r.requires, view.requires())));
    }
    if r.mix_sha256 != mix.entry.sha256 {
        return Err(Refusal::WrongMix(format!("mix {} recipe {} (mixes.json: {})", r.mix, r.mix_sha256, mix.entry.sha256)));
    }
    if r.tags != mix.tags {
        return Err(Refusal::WrongTags(format!("the record says {} ({}), mix {} is {} ({})", r.tags.label(), r.tags.path(), r.mix, mix.tags.label(), mix.tags.path())));
    }
    check_net(&r.tags, expect)?;
    if let Some(res) = blocks.reserved(r.mix, r.n) {
        return Err(Refusal::Reserved(format!("{} is in {}-{} ({})", r.n, res.from, res.to, res.why)));
    }
    let block = blocks.block_of(r.n);
    if block != r.block || !blocks.listed(block) {
        return Err(Refusal::WrongBlock(format!("{} is in block {block}, the record says {} (listed: {})", r.n, r.block, blocks.listed(block))));
    }
    if let Some(b) = expect.block.filter(|&b| b != block) {
        return Err(Refusal::WrongBlock(format!("{} is in block {block}, expected block {b}", r.n)));
    }
    let slot = Slot::new(blocks, block, r.slot, r.of).map_err(Refusal::WrongBlock)?;
    if !slot.owns(r.n) {
        return Err(Refusal::WrongBlock(format!("{} is not slot {} of {}", r.n, r.slot, r.of)));
    }
    if let Some((k, s)) = expect.slot.filter(|&ks| ks != (r.slot, r.of)) {
        return Err(Refusal::WrongBlock(format!("slot {} of {}, expected {k} of {s}", r.slot, r.of)));
    }
    r.spot.check().map_err(Refusal::Schema)?;
    if r.spot.run.is_none() != (mix.kind == Kind::Import) {
        return Err(Refusal::Schema("run: how the spot was solved, null for imported data alone".into()));
    }
    let mut redrawn = false;
    if mix.kind == Kind::Import {
        // Imported data: no draw to redraw and no solver of ours; its source must be the mix's.
        let of = |k: &str| (r.imported.as_ref().and_then(|s| s.get(k)), mix.source.as_ref().and_then(|s| s.get(k)));
        if ["dataset", "license"].iter().any(|k| of(k).0 != of(k).1) {
            return Err(Refusal::WrongMix("an imported record without its source and licence".into()));
        }
    } else {
        if !whole_commit(&r.code.git) {
            return Err(Refusal::WrongLabels(format!("built from {:?}: the whole commit of a checkout (40 hex digits)", r.code.git)));
        }
        if r.label_version != mix.label_version {
            return Err(Refusal::WrongLabels(format!("label version {}, mix {} asks for {}", r.label_version, r.mix, mix.label_version)));
        }
        if r.code.clean {
            Labels::builtin().allows(mix.label_version, &r.code.solver).map_err(Refusal::WrongLabels)?;
        } else if expect.converged || mix.entry.status != "proposed" {
            return Err(Refusal::WrongLabels("made by a checkout with uncommitted changes: a trial, never labels".into()));
        }
        // The complete spot must be exactly the redrawn spot under the mix.
        match Spot::new(mix, r.n) {
            Ok(want) if r.spot.same_spot(&want) => redrawn = true,
            Ok(_) => return Err(Refusal::RedrawMismatch(format!("the inputs of spot {} of mix {} are not what it draws", r.n, r.mix))),
            // A list of spots that is not on this machine: everything else is checked.
            Err(_) if mix.draw.as_ref().is_some_and(|d| !d.here()) => {}
            Err(e) => return Err(Refusal::RedrawMismatch(e)),
        }
    }
    let done = |failed: bool, unconverged: bool| Valid { mix: r.mix, n: r.n, failed, unconverged, legacy: false, redrawn, unknown_fields: vec![] };
    let o = match (&r.outputs, &r.error) {
        (None, Some(why)) if expect.converged => return Err(Refusal::AboveTarget(format!("no labels: {why}"))),
        (None, Some(_)) => return Ok(done(true, true)),
        (None, None) => return Err(Refusal::Schema("no outputs and no error".into())),
        (Some(_), Some(_)) => return Err(Refusal::Schema("outputs and an error".into())),
        (Some(o), None) => o,
    };
    if mix.kind != Kind::Import {
        if let Some(why) = super::solve::not_as_asked(&r.spot, &view, &o.solved_with, &r.device) {
            return Err(Refusal::Settings(why));
        }
    }
    facts::check_outputs(&r.spot, o, mix.kind == Kind::Import)?;
    if expect.converged && !o.converged {
        return Err(Refusal::AboveTarget(format!("stopped at {} % of the pot, target {} %", o.exploitability_pct, mix.accuracy_target_pct)));
    }
    Ok(done(false, !o.converged))
}

/// `delta`, `weight`, `checkdown`: two rows of 169 finite numbers each (legacy lines; a JSON null is a NaN).
pub fn check_labels(l: &Value) -> Result<(), Refusal> {
    for key in ["delta", "weight", "checkdown"] {
        let rows = l.get(key).and_then(Value::as_array).ok_or_else(|| Refusal::Schema(format!("labels.{key} missing")))?;
        if rows.len() != 2 {
            return Err(Refusal::Schema(format!("labels.{key}: {} players", rows.len())));
        }
        for (p, row) in rows.iter().enumerate() {
            let row = row.as_array().ok_or_else(|| Refusal::Schema(format!("labels.{key}[{p}] not a list")))?;
            if row.len() != theta_preflop::hands::NUM_CLASSES {
                return Err(Refusal::Schema(format!("labels.{key}[{p}]: {} classes", row.len())));
            }
            for (c, x) in row.iter().enumerate() {
                match x {
                    Value::Number(num) if num.as_f64().is_some_and(f64::is_finite) => {}
                    Value::Null => return Err(Refusal::NanLabel(format!("labels.{key}[{p}][{c}] is null (NaN)"))),
                    other => return Err(Refusal::NanLabel(format!("labels.{key}[{p}][{c}] is {other}"))),
                }
            }
        }
    }
    Ok(())
}

/// What a shard says it is: its header (a zstd skippable frame, see `shard`). `records_sha256`: of the shard's lines
/// (uncompressed, each with its newline).
pub fn shard_header(mix: &Mix, name: &ShardName, records_sha256: &str) -> Value {
    let mut h = serde_json::json!({
        "theta_shard": 2, "kind": name.kind, "label": mix.tags.label(), "tags": mix.tags,
        "mix": mix.id(), "mix_name": mix.entry.name, "mix_sha256": mix.entry.sha256, "record_schema": SCHEMA, "label_version": mix.label_version,
        "block": name.block, "slot": name.slot, "of": name.of, "first": name.first, "last": name.last, "count": name.count,
        "records_sha256": records_sha256, "label_schema": label_schema(), "made_for": made_for(mix),
    });
    if let Some(src) = &mix.source {
        h["imported"] = src.clone();
    }
    h
}

/// What a mix's records are made for, for whoever has the file alone: the net, the spots, the game's money and how it is solved.
/// (Each record says the payoffs' method that its solve used: `inputs.payoffs.model.method`, `method_chosen`.)
pub fn made_for(mix: &Mix) -> Value {
    let t = &mix.tags;
    serde_json::json!({
        "net": t.net, "pot_players": t.pot_players, "start": t.start, "payoff": t.payoff, "game": t.game, "tree": t.tree, "ante": t.ante, "blinds": t.blinds,
        "accuracy_target_pct": t.accuracy_target_pct, "engine": mix.engine,
    })
}

/// What the fields of a record are (written into every shard header, so a shard explains itself).
pub fn label_schema() -> Value {
    serde_json::json!({
        "version": SCHEMA,
        "encoding": "base64 of little-endian values; f32 unless named; strategies u16 (1/65,535); folded ranges u16 (1/10,000)",
        "combo_order": "theta-cards-v1: card = rank * 4 + suit (2c = 0, 2d, 2h, 2s, ..., As = 51), combo (hi > lo) index hi * (hi - 1) / 2 + lo; outputs list only the combos the board does not block, ascending (1,176 on a flop, 1,128 on a turn, 1,081 on a river); datagen/combo_order.txt",
        "class_order": "theta class order (AA, AKs, ..., datagen/README.md) for folded ranges and level-class outputs",
        "players": "every list of players in the order of inputs.hands (first to act first); a decision's player is a place in it",
        "requires": "what a reader must know to read the record right; pass a record over when one of the words is unknown",
        "sha256": "SHA-256 of the record's line without its last field (,\"sha256\":\"...\")",
        "inputs": "the game: the list a .theta file holds (docs/reference/theta-format.md, settings.inputs), every setting said, read and built by the same code; the blinds, the ante and who pays it (small_blind, big_blind, ante, ante_type) are among them",
        "inputs.payoffs.model.method": "how the prizes were valued, and method_chosen why, as in a .theta file",
        "beside": "what the game does not read: seats, each player's own stack, who folded what, where the spot comes from, the draw, the tournament around it (beside.context: stacks in hundredths of a bb, antes in thousandths)",
        "run": "how the solve was asked to run and when to stop; run.pot_worth: what everybody has with the pot won, by who wins it (null: chips)",
        "outputs.fingerprint": "the game that was solved, as built from inputs, in one number",
        "unit": "chips of inputs (the big blind is inputs.big_blind). Under prizes the values are chips of a pot-sized swing: prize = v * (win - lose) / inputs.tree.pot + lose, with win = run.pot_worth.won_by[p][p] and lose = run.pot_worth.won_by[the next player][p]",
        "point_of_view": "a player's value is what it ends with less what it had behind when the spot started, so the pot belongs to nobody until it is won (0: loses the pot and nothing more)",
        "outputs.players[].ev": "EV per combo under the solved strategies; NaN for a combo outside the range",
        "outputs.players[].checkdown": "EV per combo with no more betting",
        "outputs.players[].br": "best-response value per combo against the others' strategies; br - ev is the error bar",
        "outputs.players[].snap": "EV per combo at the check nearest half the iterations (outputs.snap_iteration)",
        "outputs.players[].chip_ev": "under prizes: chip EV per combo of the same strategies",
        "outputs.players[].gain": "the player's best-response gain, in the units of ev",
        "outputs.exploitability_pct": "% of the pot; 2-way chips: the mean of the two gains; else the largest",
        "outputs.decisions[]": "every decision before the next card: line (actions so far, joined by ':'), player, strategy (u16) and action_ev, both action-major (actions x combos)",
        "outputs.solved_with": "the settings the solved game says it ran with; run: the settings asked for",
    })
}

/// Checks a shard's header against its mix, its path (when known) and the net being trained.
pub fn check_shard(header: Option<&Value>, name: Option<&ShardName>, mixes: &[Mix], expect: &Expect) -> Result<(), Refusal> {
    let h = header.ok_or_else(|| Refusal::Schema("a shard without a header".into()))?;
    if h["record_schema"].as_u64().is_some_and(|v| v > SCHEMA as u64) {
        return Err(Refusal::Unknown(format!("a shard of record schema {} (this build reads {SCHEMA})", h["record_schema"])));
    }
    let id = h["mix"].as_u64().ok_or_else(|| Refusal::Schema("shard header without mix".into()))? as u32;
    let mix = mixes::find(mixes, id).ok_or_else(|| Refusal::Unknown(format!("a shard of mix {id}, which is not in this build's mixes.json")))?;
    if let Some(m) = expect.mix.filter(|&m| m != id) {
        return Err(Refusal::WrongMix(format!("a shard of mix {id} where mix {m} was expected")));
    }
    let tags: Tags = serde_json::from_value(h["tags"].clone()).map_err(|e| Refusal::Schema(format!("shard header tags: {e}")))?;
    if tags != mix.tags || h["kind"].as_str() != Some(&mix.tags.path()) || h["mix_sha256"].as_str() != Some(&mix.entry.sha256) {
        return Err(Refusal::WrongTags(format!("the shard header says {} ({}), mix {id} is {} ({})", tags.label(), h["kind"], mix.tags.label(), mix.tags.path())));
    }
    check_net(&tags, expect)?;
    if let Some(src) = &mix.source {
        if h.get("imported") != Some(src) {
            return Err(Refusal::WrongMix(format!("a mix {id} shard without its source and licence attribution")));
        }
    }
    if h["record_schema"].as_u64() != Some(SCHEMA as u64) || h.get("label_schema").is_none() {
        return Err(Refusal::Schema(format!("shard header: record_schema {SCHEMA} and label_schema expected")));
    }
    if let Some(n) = name {
        if n.kind != mix.tags.path() {
            return Err(Refusal::WrongTags(format!("a mix {id} shard ({}) in the folder {}", mix.tags.path(), n.kind)));
        }
        let same = [("mix", n.mix as u64), ("block", n.block), ("slot", n.slot), ("of", n.of), ("first", n.first), ("last", n.last), ("count", n.count)].iter().all(|(k, v)| h[*k].as_u64() == Some(*v));
        if !same {
            return Err(Refusal::WrongBlock(format!("the shard header does not match its name {}", n.file())));
        }
    }
    Ok(())
}

/// Whether a shard's lines are the ones its header was made for (their number and SHA-256).
pub fn check_lines(header: Option<&Value>, lines: &[String]) -> Result<(), Refusal> {
    let h = header.ok_or_else(|| Refusal::Schema("a shard without a header".into()))?;
    let sum = mixes::sha256_hex(lines.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>().as_bytes());
    if h["count"].as_u64() != Some(lines.len() as u64) || h["records_sha256"].as_str() != Some(&sum) {
        return Err(Refusal::Checksum(format!("the shard holds {} lines of SHA-256 {sum}, its header says {} of {}", lines.len(), h["count"], h["records_sha256"])));
    }
    Ok(())
}

/// leafnet_data's line as mix 0 (legacy).
fn validate_legacy(v: &Value, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let legacy = mixes.iter().find(|m| m.kind == Kind::Legacy).ok_or_else(|| Refusal::WrongMix("no legacy mix".into()))?;
    if let Some(m) = expect.mix.filter(|&m| m != legacy.id()) {
        return Err(Refusal::WrongMix(format!("a legacy line (mix {}) where mix {m} was expected", legacy.id())));
    }
    let n = v.get("n").and_then(Value::as_u64).ok_or_else(|| Refusal::Schema("legacy line without n".into()))?;
    for k in ["flop", "spr", "oop", "ip"] {
        if v.get(k).is_none() {
            return Err(Refusal::Schema(format!("legacy line without {k}")));
        }
    }
    check_net(&legacy_tags(v, &legacy.tags), expect)?;
    if let Some(res) = blocks.reserved(legacy.id(), n) {
        return Err(Refusal::Reserved(format!("{n} is in {}-{} ({})", res.from, res.to, res.why)));
    }
    check_labels(&legacy_labels(v))?;
    // The accuracy such a line was solved to: its own target where it names one, else the 2 % of leafnet_data.
    let target = v["label_version"]["target_pct"].as_f64().unwrap_or(2.0);
    let unconverged = match v.get("exploitability_pct").and_then(Value::as_f64) {
        Some(e) if e.is_finite() => e > target,
        _ => return Err(Refusal::NanLabel("exploitability_pct is missing or not a number".into())),
    };
    if expect.converged && unconverged {
        return Err(Refusal::AboveTarget(format!("stopped at {} % of the pot, target {target} %", v["exploitability_pct"])));
    }
    Ok(Valid { mix: legacy.id(), n, failed: false, unconverged, legacy: true, redrawn: false, unknown_fields: vec![] })
}

/// A legacy line's own tags: the legacy mix's, with the payoff read from the line (`tour`: fgs, `icm`: icm, else
/// chip) and game mtt for tournament lines.
pub fn legacy_tags(v: &Value, base: &Tags) -> Tags {
    let mut t = base.clone();
    let has = |k: &str| v.get(k).is_some_and(|x| !x.is_null());
    let (payoff, game) = if has("tour") {
        ("fgs", "mtt")
    } else if has("icm") {
        ("icm", "mtt")
    } else {
        ("chip", "any")
    };
    t.payoff = payoff.into();
    t.game = game.into();
    t
}

/// A legacy line's labels as JSON (delta, weight, checkdown: 2 x 169 per key), for readers of mix 0.
pub fn legacy_labels(v: &Value) -> Value {
    serde_json::json!({"delta": v.get("delta"), "weight": v.get("weight"), "checkdown": v.get("checkdown")})
}
