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
//! Older forms are not read: a line or shard of one is refused by its version.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::blocks::{Blocks, Slot};
use super::facts;
use super::form::Spot;
use super::labels::{whole_commit, Built, Labels};
use super::mixes::{self, Mix, NetSpec, Tags};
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
    /// SHA-256 of the line without this field ([`to_line`]); always the last field.
    pub sha256: String,
}

const SEAL: &str = ",\"sha256\":\"";

/// The record as its line, with its checksum: SHA-256 (hex) over the line without the `sha256` field, i.e. with
/// `,"sha256":"..."` before the closing brace taken out.
pub fn to_line(r: &Record) -> Result<String, Error> {
    let line = serde_json::to_string(&Record { sha256: String::new(), ..r.clone() })?;
    let open = line.strip_suffix(&format!("{SEAL}\"}}")).ok_or_else(|| err!("a record's last field is its checksum"))?;
    Ok(seal(open))
}

/// Closes a record's text (everything before the checksum, without the last brace).
fn seal(open: &str) -> String {
    let sum = mixes::sha256_hex(format!("{open}}}").as_bytes());
    format!("{open}{SEAL}{sum}\"}}")
}

/// Whether a line carries the checksum of its own text.
pub fn check_seal(line: &str) -> Result<(), Error> {
    let line = line.trim_end();
    let (open, rest) = line.rsplit_once(SEAL).ok_or_else(|| err!("no checksum (sha256, the last field)"))?;
    if rest.len() != 66 || !rest.ends_with("\"}") {
        return Err(err!("sha256 is not the last field of the line"));
    }
    if seal(open) != line {
        return Err(err!("the line is not the one its checksum was made of"));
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

/// A refusal of a kind, for what an error says: `.map_err(because(Refusal::Schema))`.
pub(super) fn because<E: std::fmt::Display>(kind: fn(String) -> Refusal) -> impl Fn(E) -> Refusal {
    move |why| kind(why.to_string())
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
    /// Whether the spot was drawn again and is the same (false: a list of spots this machine has not).
    pub redrawn: bool,
    /// Fields this build does not know, left alone.
    pub unknown_fields: Vec<String>,
}

/// Checks one line.
pub fn validate_line(line: &str, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let (r, unknown_fields) = read_line(line)?;
    if mixes::find(mixes, r.mix).is_none() {
        return Err(Refusal::Unknown(format!("mix {} is not in this build's mixes.json", r.mix)));
    }
    Ok(Valid { unknown_fields, ..validate(&r, mixes, blocks, expect)? })
}

/// Reads a line without judging its contents: its form, what it requires of a reader, its checksum, no field missing. The record, and the fields of it
/// this build does not know.
pub fn read_line(line: &str) -> Result<(Box<Record>, Vec<String>), Refusal> {
    let v: Value = serde_json::from_str(line).map_err(|e| Refusal::Schema(format!("not JSON: {e}")))?;
    match v.get("schema") {
        None => return Err(Refusal::Schema(format!("no schema: a line of an older generator. This program reads records of form {SCHEMA} alone; make the data again (theta datagen worker)"))),
        Some(s) if s.as_u64() == Some(SCHEMA as u64) => {}
        Some(s) if s.as_u64().is_some_and(|s| s > SCHEMA as u64) => return Err(Refusal::Unknown(format!("schema {s} (this build reads {SCHEMA})"))),
        Some(s) => return Err(Refusal::Schema(format!("a record of form {s}, of an older generator. This program reads form {SCHEMA} alone; make the data again (theta datagen worker)"))),
    }
    // Before anything else is read as what this build takes it for.
    let words = v.get("requires").and_then(Value::as_array).ok_or_else(|| Refusal::Schema("requires is missing".into()))?;
    if let Some(w) = words.iter().find(|w| !w.as_str().is_some_and(known)) {
        return Err(Refusal::Unknown(format!("it requires {w}, which this build does not know")));
    }
    check_seal(line).map_err(because(Refusal::Checksum))?;
    theta_runtime::poker::solved(&v["inputs"]).map_err(|e| Refusal::Unknown(e.into()))?;
    // A list of a newer form, or one with a setting this build has no name for, is another game than this build would read.
    if let Err(e) = super::form::List::parse(&v["inputs"]) {
        let newer = v["inputs"]["version"].as_u64().is_some_and(|n| n > theta_study::spots::resolved::VERSION as u64);
        return Err(if newer || e.to_string().contains("unknown field") || e.to_string().contains("unknown variant") { Refusal::Unknown(format!("inputs: {e}")) } else { Refusal::Schema(format!("inputs: {e}")) });
    }
    let r: Record = serde_json::from_value(v.clone()).map_err(|e| Refusal::Schema(e.to_string()))?;
    let mine = serde_json::to_value(&r).map_err(|e| Refusal::Schema(e.to_string()))?;
    let (mut missing, mut unknown) = (Vec::new(), Vec::new());
    differing_keys(&mine, &v, "", &mut missing);
    differing_keys(&v, &mine, "", &mut unknown);
    if !missing.is_empty() {
        return Err(Refusal::Schema(format!("missing: {}", missing.join(", "))));
    }
    Ok((Box::new(r), unknown))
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

/// Checks a record: mix, tags and labels, reserved numbers, block and slot, the spot redrawn, the solve's settings, and the outputs' rules.
pub fn validate(r: &Record, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let mix = mixes::find(mixes, r.mix).ok_or_else(|| Refusal::WrongMix(format!("mix {} is not in mixes.json", r.mix)))?;
    if let Some(m) = expect.mix.filter(|&m| m != r.mix) {
        return Err(Refusal::WrongMix(format!("mix {} where mix {m} was expected", r.mix)));
    }
    let view = r.spot.view().map_err(because(Refusal::Schema))?;
    if r.schema != SCHEMA || r.requires != view.requires() {
        return Err(Refusal::Schema(format!("schema {}, requires {:?}: its spot asks for {:?}", r.schema, r.requires, view.requires())));
    }
    view.filed_under(&r.tags).map_err(because(Refusal::WrongTags))?;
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
    let slot = Slot::new(blocks, block, r.slot, r.of).map_err(because(Refusal::WrongBlock))?;
    if !slot.owns(r.n) {
        return Err(Refusal::WrongBlock(format!("{} is not slot {} of {}", r.n, r.slot, r.of)));
    }
    if let Some((k, s)) = expect.slot.filter(|&ks| ks != (r.slot, r.of)) {
        return Err(Refusal::WrongBlock(format!("slot {} of {}, expected {k} of {s}", r.slot, r.of)));
    }
    r.spot.check().map_err(because(Refusal::Schema))?;
    let mut redrawn = false;
    {
        if !whole_commit(&r.code.git) {
            return Err(Refusal::WrongLabels(format!("built from {:?}: the whole commit of a checkout (40 hex digits)", r.code.git)));
        }
        if r.label_version != mix.label_version {
            return Err(Refusal::WrongLabels(format!("label version {}, mix {} asks for {}", r.label_version, r.mix, mix.label_version)));
        }
        if let Err(why) = Labels::builtin().made_by(mix.label_version, &r.code) {
            if expect.converged || mix.entry.status != "proposed" {
                return Err(Refusal::WrongLabels(format!("{why}: a trial, never labels")));
            }
        }
        // The complete spot must be exactly the redrawn spot under the mix.
        if !mix.draw.has(r.n) {
            return Err(Refusal::RedrawMismatch(format!("mix {} has no spot {}", r.mix, r.n)));
        }
        match Spot::new(mix, r.n) {
            Ok(want) if r.spot.same_spot(&want) => redrawn = true,
            Ok(_) => return Err(Refusal::RedrawMismatch(format!("the inputs of spot {} of mix {} are not what it draws", r.n, r.mix))),
            // A list of spots that is not on this machine: everything else is checked.
            Err(_) if !mix.draw.here() => {}
            Err(why) => return Err(Refusal::RedrawMismatch(why.to_string())),
        }
    }
    let done = |failed: bool, unconverged: bool| Valid { mix: r.mix, n: r.n, failed, unconverged, redrawn, unknown_fields: vec![] };
    let o = match (&r.outputs, &r.error) {
        (None, Some(why)) if expect.converged => return Err(Refusal::AboveTarget(format!("no labels: {why}"))),
        (None, Some(_)) => return Ok(done(true, true)),
        (None, None) => return Err(Refusal::Schema("no outputs and no error".into())),
        (Some(_), Some(_)) => return Err(Refusal::Schema("outputs and an error".into())),
        (Some(o), None) => o,
    };
    if let Some(why) = super::solve::not_as_asked(&r.spot, &view, &o.solved_with, &r.device) {
        return Err(Refusal::Settings(why));
    }
    facts::check_outputs(&r.spot, o)?;
    if expect.converged && !o.converged {
        return Err(Refusal::AboveTarget(format!("stopped at {} % of the pot, target {} %", o.exploitability_pct, mix.accuracy_target_pct)));
    }
    Ok(done(false, !o.converged))
}

/// What a shard says it is: its header (a zstd skippable frame, see `shard`). `records_sha256`: of the shard's lines
/// (uncompressed, each with its newline).
pub fn shard_header(mix: &Mix, name: &ShardName, records_sha256: &str) -> Value {
    serde_json::json!(Header {
        theta_shard: 2, kind: name.kind.clone(), label: mix.tags.label(), tags: mix.tags.clone(),
        mix: mix.id(), mix_name: mix.entry.name.clone(), mix_sha256: mix.entry.sha256.clone(), record_schema: SCHEMA, label_version: mix.label_version,
        block: name.block, slot: name.slot, of: name.of, first: name.first, last: name.last, count: name.count,
        records_sha256: records_sha256.into(), label_schema: label_schema(), made_for: Some(made_for(mix)),
    })
}

/// The words of a shard's header, written and read.
#[derive(Serialize, Deserialize)]
struct Header {
    theta_shard: u32,
    kind: String,
    label: String,
    tags: Tags,
    mix: u32,
    mix_name: String,
    mix_sha256: String,
    record_schema: u32,
    label_version: u32,
    block: u64,
    slot: u64,
    of: u64,
    first: u64,
    last: u64,
    count: u64,
    records_sha256: String,
    label_schema: Value,
    /// One that does not say it is of another mix than any.
    made_for: Option<Value>,
}

impl Header {
    /// The form first: another one has other words.
    fn read(header: Option<&Value>) -> Result<Header, Refusal> {
        #[derive(Deserialize)]
        struct Form {
            record_schema: Option<Value>,
        }
        let h = header.ok_or_else(|| Refusal::Schema("a shard without a header".into()))?;
        let wrong = |e: String| Refusal::Schema(format!("shard header: {e}"));
        let form = theta_runtime::words::part::<Form>(h).map_err(String::from).map_err(wrong)?.record_schema.unwrap_or_default();
        match form.as_u64() {
            Some(v) if v == SCHEMA as u64 => theta_runtime::words::part(h).map_err(String::from).map_err(wrong),
            Some(v) if v > SCHEMA as u64 => Err(Refusal::Unknown(format!("a shard of record schema {form} (this build reads {SCHEMA})"))),
            _ => Err(Refusal::Schema(format!("a shard of record form {form}, of an older generator. This program reads form {SCHEMA} alone; make the data again (theta datagen worker)"))),
        }
    }
}

/// What a mix's records are made for, for whoever has the file alone: the net, the spots, the game's money and how it is solved.
/// (Each record says the payoffs' method that its solve used: `inputs.payoffs.model.method`, `method_chosen`.)
pub fn made_for(mix: &Mix) -> Value {
    let t = &mix.tags;
    serde_json::json!({
        "poker_game": theta_runtime::poker::GAME, "betting": theta_runtime::poker::BETTING, "net": t.net, "pot_players": t.pot_players, "start": t.start, "payoff": t.payoff, "game": t.game, "tree": t.tree, "ante": t.ante, "blinds": t.blinds,
        "accuracy_target_pct": t.accuracy_target_pct, "engine": mix.engine,
    })
}

/// What the fields of a record are (written into every shard header, so a shard explains itself).
pub fn label_schema() -> Value {
    serde_json::json!({
        "version": SCHEMA,
        "encoding": "base64 of little-endian values; f32 unless named; strategies u16 (1/65,535); folded ranges u16 (1/10,000)",
        "combo_order": "theta-cards-v1: card = rank * 4 + suit (2c = 0, 2d, 2h, 2s, ..., As = 51), combo (hi > lo) index hi * (hi - 1) / 2 + lo; outputs list only the combos the board does not block, ascending (1,176 on a flop, 1,128 on a turn, 1,081 on a river); datagen/combo_order.txt",
        "class_order": "theta class order (AA, AKs, ..., datagen/README.md) for folded ranges",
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
        "outputs.exploitability_pct": "% of the pot; the largest of the players' gains, or with run.target.accuracy_of \"mean gain\" (two players for chips, records until 2026-12-28) their mean",
        "outputs.decisions[]": "every decision before the next card: line (actions so far, joined by ':'), player, strategy (u16) and action_ev, both action-major (actions x combos)",
        "outputs.solved_with": "the settings the solved game says it ran with; run: the settings asked for",
    })
}

/// Checks a shard's header against its mix, its path (when known) and the net being trained.
pub fn check_shard(header: Option<&Value>, name: Option<&ShardName>, mixes: &[Mix], expect: &Expect) -> Result<(), Refusal> {
    let h = Header::read(header)?;
    let id = h.mix;
    let mix = mixes::find(mixes, id).ok_or_else(|| Refusal::Unknown(format!("a shard of mix {id}, which is not in this build's mixes.json")))?;
    if let Some(m) = expect.mix.filter(|&m| m != id) {
        return Err(Refusal::WrongMix(format!("a shard of mix {id} where mix {m} was expected")));
    }
    if h.tags != mix.tags || h.kind != mix.tags.path() || h.mix_sha256 != mix.entry.sha256 {
        return Err(Refusal::WrongTags(format!("the shard header says {} (\"{}\"), mix {id} is {} ({})", h.tags.label(), h.kind, mix.tags.label(), mix.tags.path())));
    }
    check_net(&h.tags, expect)?;
    if h.made_for.as_ref() != Some(&made_for(mix)) {
        return Err(Refusal::WrongMix(format!("the shard says it was made for {}, mix {id} is for {}", h.made_for.unwrap_or_default(), made_for(mix))));
    }
    if let Some(n) = name {
        if n.kind != mix.tags.path() {
            return Err(Refusal::WrongTags(format!("a mix {id} shard ({}) in the folder {}", mix.tags.path(), n.kind)));
        }
        if (h.mix, h.block, h.slot, h.of, h.first, h.last, h.count) != (n.mix, n.block, n.slot, n.of, n.first, n.last, n.count) {
            return Err(Refusal::WrongBlock(format!("the shard header does not match its name {}", n.file())));
        }
    }
    Ok(())
}

/// Whether a shard's lines are the ones its header was made for (their number and SHA-256).
pub fn check_lines(header: Option<&Value>, lines: &[String]) -> Result<(), Refusal> {
    let h = Header::read(header)?;
    let sum = mixes::sha256_hex(lines.iter().flat_map(|l| [l.as_str(), "\n"]).collect::<String>().as_bytes());
    if h.count != lines.len() as u64 || h.records_sha256 != sum {
        return Err(Refusal::Checksum(format!("the shard holds {} lines of SHA-256 {sum}, its header says {} of \"{}\"", lines.len(), h.count, h.records_sha256)));
    }
    Ok(())
}
