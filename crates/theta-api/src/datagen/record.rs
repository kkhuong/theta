//! A fleet record (record v1: one JSON line; theta/datagen/README.md) and the validator every record passes
//! before it is written, before upload, and again before training.
//!
//! A record carries its mix and number, block and slot, tags, the complete spot (`inputs`: the source of truth, it
//! can be solved again from it alone), the raw per-combo outputs of the solve (`outputs`, or `error` when the solve
//! failed: failed and unconverged solves are kept), the code, device, precision, machine class and timestamps.
//!
//! leafnet_data's lines from before the fleet (no `schema`) are read as mix 0 (legacy): their own labels, no
//! redraw check; reserved numbers, NaN labels and another net are refused.

use super::arrays;
use super::blocks::{Blocks, Slot};
use super::inputs::Inputs;
use super::mixes::{self, Kind, Mix, NetSpec, Tags};
use super::shard::ShardName;
use super::solve::Outputs;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Record v1: what every mix before int-v3 writes.
pub const SCHEMA: u32 = 1;
/// Record v2 (int-v3 mixes): v1 plus `inputs.context` (stage, field, venue, ante, table, ladder, ICM model, bounties).
/// This build reads both; a mix writes the one its recipe names (`record_schema`).
pub const SCHEMA_V2: u32 = 2;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub schema: u32,
    pub mix: u32,
    /// The mix's recipe hash (mixes.json `sha256`) when the record was made.
    pub mix_sha256: String,
    pub n: u64,
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    /// What kind of data this is (the mix's tags, copied): a short summary for sorting, not solver input.
    pub tags: Tags,
    /// The complete spot.
    pub inputs: Inputs,
    /// The raw outputs; None when the solve failed (`error` says why).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Outputs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub code: Code,
    /// cpu or gpu: what solved it; with `gpu_refused` the GPU's reason for leaving it to the CPU.
    pub device: String,
    pub precision: String,
    /// Strategy storage of the solve: "16-bit" (CPU) or "f32". Players-to-the-flop 3 records need f32 (16-bit
    /// nearest plateaus near 0.4-0.7 % of the pot).
    pub storage: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_refused: Option<String>,
    /// GPU solves: the sums mode (f32 or split) and the kernel, so GPU labels can be found later. None on the CPU.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_sums: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_kernel: Option<String>,
    /// A machine class (e.g. runpod-rtx4090, mac-m3pro); never a host name.
    pub machine: String,
    /// Unix seconds.
    pub started: f64,
    pub finished: f64,
    /// Imported data: where it came from and its licence (the mix's `source`, plus the source's own ids).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extras: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Code {
    /// theta's version and git commit.
    pub version: String,
    pub git: String,
}

/// Why a record is refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    /// Not a record of this schema (unparseable, missing or unknown fields, wrong shapes).
    Schema(String),
    /// Unknown mix, or one whose recipe differs from the record's, or not the mix expected.
    WrongMix(String),
    /// A reserved number (test or eval spots).
    Reserved(String),
    /// The number is not the record's block / slot, or not the block expected.
    WrongBlock(String),
    /// The inputs are not what the number draws.
    RedrawMismatch(String),
    /// A value that must be finite is not.
    NanLabel(String),
    /// A solve that says it converged above the target.
    AboveTarget(String),
    /// The same (mix, number) twice.
    Duplicate(String),
    /// The record's tags are not its mix's.
    WrongTags(String),
    /// A record of another kind than the net being trained (net, pot_players, payoff).
    WrongNet(String),
    /// Ranges in a format that loses what the mix drew (class weights for a per-combo draw).
    RangeFormat(String),
    /// The outputs break a rule every solve keeps (EV sums, best response at least the EV, bounds).
    Invariant(String),
}

impl Refusal {
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::Schema(_) => "schema",
            Refusal::WrongMix(_) => "wrong_mix",
            Refusal::Reserved(_) => "reserved",
            Refusal::WrongBlock(_) => "wrong_block",
            Refusal::RedrawMismatch(_) => "redraw_mismatch",
            Refusal::NanLabel(_) => "nan_label",
            Refusal::AboveTarget(_) => "above_target",
            Refusal::Duplicate(_) => "duplicate",
            Refusal::WrongTags(_) => "wrong_tags",
            Refusal::WrongNet(_) => "wrong_net",
            Refusal::RangeFormat(_) => "range_format",
            Refusal::Invariant(_) => "invariant",
        }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Refusal::Schema(s)
        | Refusal::WrongMix(s)
        | Refusal::Reserved(s)
        | Refusal::WrongBlock(s)
        | Refusal::RedrawMismatch(s)
        | Refusal::NanLabel(s)
        | Refusal::AboveTarget(s)
        | Refusal::Duplicate(s)
        | Refusal::WrongTags(s)
        | Refusal::WrongNet(s)
        | Refusal::RangeFormat(s)
        | Refusal::Invariant(s)) = self;
        write!(f, "{}: {s}", self.code())
    }
}

/// What the caller expects of the records (the worker: its own mix, block and slot; a training run: its net).
#[derive(Clone, Debug, Default)]
pub struct Expect {
    pub mix: Option<u32>,
    pub block: Option<u64>,
    /// (slot, of).
    pub slot: Option<(u64, u64)>,
    /// The net being trained: records of another net, pot size (players who see the flop) or payoff are refused.
    pub net: Option<NetSpec>,
}

fn check_net(t: &Tags, expect: &Expect) -> Result<(), Refusal> {
    match &expect.net {
        Some(spec) if !spec.accepts(t) => Err(Refusal::WrongNet(format!(
            "a {} record ({}) where a {} net for {} players to the flop with {} payoffs is trained",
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
}

/// Checks one JSON line.
pub fn validate_line(line: &str, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let v: Value = serde_json::from_str(line).map_err(|e| Refusal::Schema(format!("not JSON: {e}")))?;
    validate_value(&v, mixes, blocks, expect)
}

pub fn validate_value(v: &Value, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    if v.get("schema").is_none() {
        return validate_legacy(v, mixes, blocks, expect);
    }
    if ![Some(SCHEMA as u64), Some(SCHEMA_V2 as u64)].contains(&v.get("schema").and_then(Value::as_u64)) {
        return Err(Refusal::Schema(format!("schema {} (this build reads {SCHEMA} and {SCHEMA_V2})", v["schema"])));
    }
    let r: Record = serde_json::from_value(v.clone()).map_err(|e| Refusal::Schema(e.to_string()))?;
    validate(&r, mixes, blocks, expect)
}

/// Checks a record: mix and tags, reserved numbers, block and slot, the inputs redrawn (or, for imports, their
/// source), the range format, and the outputs' invariants.
pub fn validate(r: &Record, mixes: &[Mix], blocks: &Blocks, expect: &Expect) -> Result<Valid, Refusal> {
    let mix = mixes::find(mixes, r.mix).ok_or_else(|| Refusal::WrongMix(format!("mix {} is not in mixes.json", r.mix)))?;
    if let Some(m) = expect.mix.filter(|&m| m != r.mix) {
        return Err(Refusal::WrongMix(format!("mix {} where mix {m} was expected", r.mix)));
    }
    if mix.kind == Kind::Legacy {
        return Err(Refusal::WrongMix("mix 0 (legacy) is read from leafnet_data's lines only".into()));
    }
    if r.schema != mix.record_schema {
        return Err(Refusal::Schema(format!("a schema {} record of mix {}, which writes schema {}", r.schema, r.mix, mix.record_schema)));
    }
    if r.tags != mix.tags {
        return Err(Refusal::WrongTags(format!("the record says {} ({}), mix {} is {} ({})", r.tags.label(), r.tags.path(), r.mix, mix.tags.label(), mix.tags.path())));
    }
    check_net(&r.tags, expect)?;
    if r.mix_sha256 != mix.entry.sha256 {
        return Err(Refusal::WrongMix(format!("mix {} recipe {} (mixes.json: {})", r.mix, r.mix_sha256, mix.entry.sha256)));
    }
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
    r.inputs.check().map_err(Refusal::Schema)?;
    if !["16-bit", "f32"].contains(&r.storage.as_str()) {
        return Err(Refusal::Schema(format!("storage {:?}: 16-bit or f32", r.storage)));
    }
    if r.inputs.players() == 3 && r.storage != "f32" && r.outputs.is_some() {
        return Err(Refusal::Invariant("3 players to the flop need f32 strategy storage".into()));
    }
    check_range_format(&r.inputs, mix.ranges_per_class())?;
    if mix.kind == Kind::Import {
        // Imported data: no draw to redraw; its source must be the mix's, and its outputs class-level.
        let want = mix.source.as_ref();
        if r.source.as_ref().and_then(|s| s.get("dataset")) != want.and_then(|s| s.get("dataset")) || r.source.as_ref().and_then(|s| s.get("license")) != want.and_then(|s| s.get("license")) {
            return Err(Refusal::WrongMix("an imported record without its source and licence".into()));
        }
    } else {
        // The complete spot must be exactly the redrawn spot under the mix.
        let drawn = mix.draw.as_ref().expect("a drawn mix").draw(r.n);
        let want = Inputs::new(mix, &drawn).map_err(Refusal::Schema)?;
        if !r.inputs.same_spot(&want) {
            return Err(Refusal::RedrawMismatch(format!("the inputs of spot {} of mix {} are not what it draws", r.n, r.mix)));
        }
    }
    let o = match (&r.outputs, &r.error) {
        (None, Some(_)) => return Ok(Valid { mix: r.mix, n: r.n, failed: true, unconverged: true, legacy: false }),
        (None, None) => return Err(Refusal::Schema("no outputs and no error".into())),
        (Some(_), Some(_)) => return Err(Refusal::Schema("outputs and an error".into())),
        (Some(o), None) => o,
    };
    check_outputs(&r.inputs, o, mix.kind == Kind::Import)?;
    Ok(Valid { mix: r.mix, n: r.n, failed: false, unconverged: !o.converged, legacy: false })
}

/// Decodes a per-player f32 array of `n` values.
fn arr(s: &str, n: usize, what: &str) -> Result<Vec<f32>, Refusal> {
    let v = arrays::to_f32s(s).map_err(|e| Refusal::Schema(format!("{what}: {e}")))?;
    if v.len() != n {
        return Err(Refusal::Schema(format!("{what}: {} values, {n} expected", v.len())));
    }
    Ok(v)
}

/// The rules every solve's outputs keep (record v1 write-time validation).
pub fn check_outputs(i: &Inputs, o: &Outputs, import: bool) -> Result<(), Refusal> {
    let pot = i.pot_bb;
    if o.players.len() != i.players() {
        return Err(Refusal::Schema(format!("outputs for {} players, inputs have {}", o.players.len(), i.players())));
    }
    if !o.exploitability_pct.is_finite() && o.converged {
        return Err(Refusal::NanLabel("exploitability not finite".into()));
    }
    if o.converged && o.exploitability_pct > i.solver.target_pct * (1.0 + 1e-9) {
        return Err(Refusal::AboveTarget(format!("converged at {} % of the pot, target {} %", o.exploitability_pct, i.solver.target_pct)));
    }
    if import || o.level == "class" {
        if !import || o.level != "class" || o.n != 169 {
            return Err(Refusal::Schema("class-level outputs are for imported data only (169 per player)".into()));
        }
        let t = theta_preflop::hands::combos();
        for (p, po) in o.players.iter().enumerate() {
            let w = arrays::to_u16s(&i.ranges[p]).map_err(Refusal::Schema)?;
            // A class counts as in the range when it has weight and a combo the board does not block (a class the
            // board blocks entirely has no value: the source writes null).
            let board = arrays::board_cards(&i.board).map_err(Refusal::Schema)?;
            let open = |k: u16| !board.contains(&t.high[k as usize]) && !board.contains(&t.low[k as usize]);
            let class_w: Vec<u16> = (0..169)
                .map(|c| {
                    let live = t.class_combos[c].iter().filter(|&&k| open(k));
                    match i.range_format.as_str() {
                        super::inputs::CLASS169 => if live.count() > 0 { w[c] } else { 0 },
                        _ => live.map(|&k| w[k as usize]).max().unwrap_or(0),
                    }
                })
                .collect();
            for (name, a) in [("ev", &po.ev), ("checkdown", &po.checkdown)] {
                for (c, x) in arr(a, 169, name)?.iter().enumerate() {
                    if class_w[c] > 0 && !x.is_finite() {
                        return Err(Refusal::NanLabel(format!("player {p} {name} of class {c} (in the range) is not finite")));
                    }
                }
            }
        }
        return Ok(());
    }
    let board = arrays::board_cards(&i.board).map_err(Refusal::Schema)?;
    let order = arrays::unblocked_combos(&board);
    let n = order.len();
    if o.level != "combo" || o.n != n || o.combo_order != "theta-cards-v1" {
        return Err(Refusal::Schema(format!("outputs: level combo, {n} combos in theta-cards-v1 order expected")));
    }
    let icm = i.payoff.kind != "chip";
    for (p, po) in o.players.iter().enumerate() {
        // The most a combo can win or lose beyond the pot: the effective stack.
        let behind = i.eff_stack_bb();
        let ev = arr(&po.ev, n, "ev")?;
        let cd = arr(&po.checkdown, n, "checkdown")?;
        let br = arr(po.br.as_ref().ok_or_else(|| Refusal::Schema("br missing".into()))?, n, "br")?;
        let snap = arr(po.snap.as_ref().ok_or_else(|| Refusal::Schema("snap missing".into()))?, n, "snap")?;
        if icm != po.chip_ev.is_some() {
            return Err(Refusal::Schema("chip_ev: ICM spots only, and every ICM spot".into()));
        }
        if let Some(c) = &po.chip_ev {
            arr(c, n, "chip_ev")?;
        }
        let (lose, swing) = (i.payoff.lose[p], i.payoff.swing[p]);
        let prize: f64 = 1.0;
        for k in 0..n {
            let (e, d, b, s) = (ev[k] as f64, cd[k] as f64, br[k] as f64, snap[k] as f64);
            if ![e, d, b, s].iter().all(|x| x.is_finite()) {
                return Err(Refusal::NanLabel(format!("player {p} combo {}: a value is not finite", arrays::combo_name(order[k]))));
            }
            let tol = 1e-4 * pot + 1e-6 * e.abs();
            if b < e - tol {
                return Err(Refusal::Invariant(format!("player {p} combo {}: best response {b} below the EV {e}", arrays::combo_name(order[k]))));
            }
            if icm {
                // $ = v * swing / pot + lose within the prize pool (the ladder as shares: 0 to 1).
                for (what, v) in [("ev", e), ("checkdown", d)] {
                    let dollars = v * swing / pot + lose;
                    if !(-1e-6..=prize + 1e-6).contains(&dollars) {
                        return Err(Refusal::Invariant(format!("player {p} combo {}: {what} is ${dollars}, outside the prize pool", arrays::combo_name(order[k]))));
                    }
                }
            } else if !(-behind - tol..=pot + behind + tol).contains(&e) {
                return Err(Refusal::Invariant(format!("player {p} combo {}: EV {e} outside [-behind, pot + behind]", arrays::combo_name(order[k]))));
            }
            // A check-down only wins, splits or loses the pot: [0, pot] in chips, and under ICM too ($ between losing
            // and winning the pot, mapped to chips of a pot-sized swing).
            if !(-tol..=pot + tol).contains(&d) {
                return Err(Refusal::Invariant(format!("player {p} combo {}: check-down EV {d} outside [0, pot]", arrays::combo_name(order[k]))));
            }
        }
        if !(po.ev_total.is_finite() && po.checkdown_total.is_finite() && po.exploitability.is_finite()) {
            return Err(Refusal::NanLabel(format!("player {p}: a total is not finite")));
        }
    }
    if !icm && i.rake.is_none() {
        // Chips: the range EVs sum to the pot within the exploitability; the check-downs to the pot.
        let ev: f64 = o.players.iter().map(|p| p.ev_total).sum();
        let cd: f64 = o.players.iter().map(|p| p.checkdown_total).sum();
        let gap: f64 = o.players.iter().map(|p| p.exploitability.abs()).sum();
        if (ev - pot).abs() > gap + 1e-3 * pot {
            return Err(Refusal::Invariant(format!("the range EVs sum to {ev}, the pot is {pot} (exploitability {gap})")));
        }
        if (cd - pot).abs() > 1e-3 * pot {
            return Err(Refusal::Invariant(format!("the check-down EVs sum to {cd}, the pot is {pot}")));
        }
    }
    if let Some(root) = &o.root {
        let check_strategy = |s: &str, actions: usize, what: &str| -> Result<(), Refusal> {
            let v = arrays::to_u16s(s).map_err(Refusal::Schema)?;
            if v.len() != actions * n {
                return Err(Refusal::Schema(format!("{what}: {} values for {actions} actions x {n}", v.len())));
            }
            for k in 0..n {
                let sum: u64 = (0..actions).map(|a| v[a * n + k] as u64).sum();
                if sum.abs_diff(65_535) > actions as u64 {
                    return Err(Refusal::Invariant(format!("{what}: combo {} frequencies sum to {sum} / 65,535", arrays::combo_name(order[k]))));
                }
            }
            Ok(())
        };
        check_strategy(&root.strategy, root.actions.len(), "root strategy")?;
        // Out of position's first actions are reached by every combo against the whole other range: finite. (A reply's
        // EVs are NaN after an action no combo takes: nothing reaches them.)
        if let Some(k) = arr(&root.action_ev, root.actions.len() * n, "root action EVs")?.iter().position(|x| !x.is_finite()) {
            return Err(Refusal::NanLabel(format!("root action EV of {} for combo {} is not finite", root.actions[k / n], arrays::combo_name(order[k % n]))));
        }
        for r in &root.replies {
            check_strategy(&r.strategy, r.actions.len(), "reply strategy")?;
            arr(&r.action_ev, r.actions.len() * n, "reply action EVs")?;
        }
    }
    Ok(())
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

/// Class weights (class169) only for a mix that draws its ranges by class (or imports them so): for a per-combo
/// draw they would lose the draw, so they are refused (combo1326 is accepted for any mix).
pub fn check_range_format(i: &Inputs, per_class: bool) -> Result<(), Refusal> {
    use super::inputs::{CLASS169, COMBO1326};
    match i.range_format.as_str() {
        CLASS169 if per_class => Ok(()),
        CLASS169 => Err(Refusal::RangeFormat("class169 ranges for a mix that draws per combo (lossy): use combo1326".into())),
        COMBO1326 => Ok(()),
        other => Err(Refusal::RangeFormat(format!("range_format {other:?}"))),
    }
}

/// What a shard says it is: its header (a zstd skippable frame, see `shard`).
pub fn shard_header(mix: &Mix, name: &ShardName) -> Value {
    let mut h = serde_json::json!({
        "theta_shard": 1, "kind": name.kind, "label": mix.tags.label(), "tags": mix.tags,
        "mix": mix.id(), "mix_name": mix.entry.name, "mix_sha256": mix.entry.sha256, "record_schema": mix.record_schema,
        "block": name.block, "slot": name.slot, "of": name.of, "first": name.first, "last": name.last, "count": name.count,
        "label_schema": label_schema_of(mix.record_schema),
    });
    if let Some(src) = &mix.source {
        h["source"] = src.clone();
    }
    h
}

/// What the arrays of a record v1 are (written into every shard header, so a shard explains itself).
pub fn label_schema() -> Value {
    label_schema_of(SCHEMA)
}

/// [`label_schema`] of record schema `version` (2 adds the `inputs.context` description).
pub fn label_schema_of(version: u32) -> Value {
    let mut v = serde_json::json!({
        "version": version,
        "encoding": "base64 of little-endian values; f32 unless named; strategies u16 (1/65,535); ranges u16 (1/10,000)",
        "combo_order": "theta-cards-v1: card = rank * 4 + suit (2c = 0, 2d, 2h, 2s, ..., As = 51), combo (hi > lo) index hi * (hi - 1) / 2 + lo; outputs list only the combos the board does not block, ascending (1,176 on a flop); datagen/combo_order.txt",
        "class_order": "theta class order (AA, AKs, ..., datagen/README.md) for class169 ranges and level-class outputs",
        "per_player": "every per-player list in inputs.order (first to act first)",
        "outputs.players[].ev": {"unit": "chips (bb); ICM: chips of a pot-sized swing, $ = v * swing / pot + lose", "what": "EV per combo under the solved strategies"},
        "outputs.players[].checkdown": {"unit": "as ev", "what": "check-down EV per combo (showdown, no more betting)"},
        "outputs.players[].br": {"unit": "as ev", "what": "best-response value per combo against the opponent's strategy; br - ev is the error bar"},
        "outputs.players[].snap": {"unit": "as ev", "what": "EV per combo at the check nearest half the iterations (outputs.snap_iteration)"},
        "outputs.players[].chip_ev": {"unit": "chips", "what": "ICM spots: chip EV per combo of the same strategies"},
        "outputs.root.strategy": {"dtype": "u16", "what": "out of position's first decision: actions x combos (action-major)"},
        "outputs.root.action_ev": {"unit": "as ev", "what": "EV per action and combo (action-major); strategy-weighted, out of position's give its ev"},
        "outputs.root.replies[]": {"what": "in position's reply after each out-of-position action: strategy (u16) and action_ev"},
        "inputs.solver_ranges": {"what": "the 1,326 weights the solver read (after the floor), per player"},
    });
    if version >= SCHEMA_V2 {
        v["inputs.context"] = serde_json::json!({"what": "int-v3: stage, share of the field left, players left, field size, places paid, live/online, ante type and size (thousandths of a bb), table format (max seats) and seats taken, ladder id / source / placeholder flag, ICM model, recipe version, stack source, every seated stack at the start of the hand, places to the next pay jump, bounty kind and bounties", "unit": "stacks in hundredths of a bb"});
    }
    v
}

/// Checks a shard's header against its mix, its path (when known) and the net being trained.
pub fn check_shard(header: Option<&Value>, name: Option<&ShardName>, mixes: &[Mix], expect: &Expect) -> Result<(), Refusal> {
    let h = header.ok_or_else(|| Refusal::Schema("a shard without a header".into()))?;
    let id = h["mix"].as_u64().ok_or_else(|| Refusal::Schema("shard header without mix".into()))? as u32;
    let mix = mixes::find(mixes, id).ok_or_else(|| Refusal::WrongMix(format!("shard of unknown mix {id}")))?;
    if let Some(m) = expect.mix.filter(|&m| m != id) {
        return Err(Refusal::WrongMix(format!("a shard of mix {id} where mix {m} was expected")));
    }
    let tags: Tags = serde_json::from_value(h["tags"].clone()).map_err(|e| Refusal::Schema(format!("shard header tags: {e}")))?;
    if tags != mix.tags || h["kind"].as_str() != Some(&mix.tags.path()) || h["mix_sha256"].as_str() != Some(&mix.entry.sha256) {
        return Err(Refusal::WrongTags(format!("the shard header says {} ({}), mix {id} is {} ({})", tags.label(), h["kind"], mix.tags.label(), mix.tags.path())));
    }
    check_net(&tags, expect)?;
    if let Some(src) = &mix.source {
        if h.get("source") != Some(src) {
            return Err(Refusal::WrongMix(format!("a mix {id} shard without its source and licence attribution")));
        }
    }
    if h["record_schema"].as_u64() != Some(mix.record_schema as u64) || h.get("label_schema").is_none() {
        return Err(Refusal::Schema(format!("shard header: record_schema {} and label_schema expected", mix.record_schema)));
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
    Ok(Valid { mix: legacy.id(), n, failed: false, unconverged: false, legacy: true })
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
