//! theta's own save format (`.theta`): the same content as a `.hrcz` ([`Save`]), compressed and
//! indexed so that a large hand opens by reading only the nodes that are looked at.
//!
//! ```text
//! header (64 bytes, kind 0), the summary, the user's notes: `theta_runtime::stored::header`
//! chunks: zstd frames, one after the other behind the summary
//! FGS's values of the next hands, where there are some: one zstd frame ([`crate::next_hands`])
//! directory: one zstd frame:
//!     meta length u32 | meta (JSON) | tree | chunk table | node index
//! ```
//!
//! * **meta**: `{"format": "theta-save", "version": 1, "precision": "f32" | "strategy16", "nodes": n,
//!   "chunks": m, "planes": true, "settings": {...}, "state": {...}}`. `settings` holds `inputs` (what the hand is
//!   built from, [`crate::inputs`]), `method` (how it was dealt) and `hrc`: the `.hrcz` file's `settings.json`, by
//!   which nothing opens and which converts back without loss (theta-hrc's `files::convert`). `state` is its
//!   `state.json`. Locks are in the node data.
//! * **tree**: per node, in id order: parent (i32, -1 for the root), type (u8: 1 decision, 2
//!   end), number of actions on the edge (u8), number of children (u16), street (u8), player
//!   (u8), the edge's actions (u64 each, as in `.hrcz`), the children's ids (i32 each, -1 for one
//!   left out).
//! * **chunk table**: per chunk its offset (u64), stored length (u32) and raw length (u32).
//! * **node index**: per node the chunk (u32, `u32::MAX` for a node without data), offset in the
//!   chunk's raw bytes (u32) and length (u32).
//!
//! A chunk's raw bytes are node records of 32-bit words, concatenated, as byte planes (all first
//! bytes of the words, then all second bytes, ...; floats compress much better that way), then
//! zstd-compressed. A chunk holds consecutive nodes up to about 1 MB.
//!
//! * decision, precision `f32`: kind, buckets, number of locked actions, number of values; per
//!   locked action its index and `buckets` floats; the values (floats). Exactly `.hrcz`'s numbers.
//! * decision, precision `strategy16`: kind `STRATEGY16`, buckets, number of locked actions,
//!   number of actions, HRC's kind, how often the decision was updated (a float); the locked actions as
//!   above; a flag (1 when a node-level row follows); the node-level average (if any) and then each
//!   bucket's average strategy as 16-bit fractions of 65535 (two per word), all zeros for a bucket that
//!   was never updated. Enough to show the hand; reading it gives values that reproduce those
//!   strategies, with zero regrets (sampling more starts the regrets anew).
//!   A decision with frequency targets (kind 63, a node-level nodelock) is stored as with `f32`, so that
//!   the lock survives.
//! * end of the hand: number of rows, number of values, the values (floats).

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use crate::{Body, DecisionData, EndData, Save, SavedNode};
use serde_json::{json, Value};
use std::io::{Read, Seek, Write};
use theta_runtime::file_notes::Notes;
use theta_runtime::stored;

pub use stored::header::{MAGIC, VERSION};
/// The `kind` word of a decision stored as 16-bit strategies.
pub const STRATEGY16: u32 = 0x5354_3136; // "ST16"
const NO_CHUNK: u32 = u32::MAX;
/// An end whose street is not known (HRC's files do not say it).
const NO_STREET: u8 = 0xff;
/// What an end's street is written with: a file from before ends had one has a 0 there, which must not pass for "before the flop".
const STREET: u8 = 0x10;

/// Refuses a file of an earlier Theta that lacks the seed, the ends' streets, `stale`, the checksum of the settings or what the passes over the rare spots did
/// (in 16 bits also which hands have no strategy and how often a decision was dealt to), with the way out where there is one. `ends`: all of its ends say theirs.
fn earlier(meta: &Value, ends: bool) -> Result<(), Error> {
    let (exact, method) = (&meta[crate::enumerated::KEY], &meta["settings"]["method"]);
    let without = |v: &Value| v.is_object() && v.get("seed").is_none();
    if ends && !without(exact) && !without(method) && !crate::inputs::of_an_earlier_theta(&meta["settings"]) {
        return Ok(());
    }
    let way = match exact.is_object() {
        true => "solve the hand again (an .hrcz cannot hold a hand of the enumerated engine)",
        false => "solve the hand again, or convert it with that Theta to .hrcz and with this one back to .theta. An .hrcz does not hold the seed, the sampling, the boards per showdown, FGS's values of the next hands, or notes and tags: \
                  where one of them matters, solve again",
    };
    Err(theta_runtime::fault::said::earlier_theta("the seed, the street each line ends on, whether the EVs are stale, a checksum of the settings, and which rare spots are solved (settings: stale, sha256, rare_spots)", way))
}
/// HRC's store kind of a decision with frequency targets (`theta_preflop::mc` `StoreKind::Target`).
const TARGET_KIND: u32 = 63;

/// (F32: the solver's numbers as `.hrcz` has them.)
pub use theta_runtime::stored::Precision;

/// The other words `save_convert` takes for a precision.
pub fn precision(text: &str) -> Result<Precision, Error> {
    match text {
        "float" | "" => Ok(Precision::F32),
        "16" | "u16" => Ok(Precision::Strategy16),
        other => theta_runtime::choice::Choice::read(other),
    }
}

/// What the file says at its top of the numbers behind it. Beside it: `settings` and `state` ([`crate::inputs`]), the numbers of the enumerated engine and FGS's
/// values where it has them (`enumerated`, `next_hands`, by their own modules), the notes on the solve (`file_notes`).
#[derive(serde::Serialize, serde::Deserialize)]
struct OfTheFile {
    format: Format,
    kind: Kind,
    precision: Precision,
    nodes: usize,
    chunks: usize,
    planes: bool,
    writer: String,
    written_as: String,
    /// The hand in words, and how the records lie: for people and other programs.
    game: serde_json::Map<String, Value>,
    layout: Layout,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Format {
    #[serde(rename = "theta-save")]
    Save,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Preflop,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Layout {
    chunks: Value,
    directory: Value,
    tree: Value,
    action: Value,
    decision: Value,
    kinds: Value,
    end: Value,
    answer: Value,
    order: Value,
    buckets: Value,
    /// Read: the order of the 169 hands.
    hands: String,
}

impl OfTheFile {
    fn read(meta: &Value) -> Result<OfTheFile, Error> {
        let words = theta_runtime::words::read::<OfTheFile>(meta).and_then(|(w, _)| match w {
            w if !w.planes => Err("planes: false".into()),
            w if w.layout.hands != hands() => Err("layout.hands: in another order than this Theta's".into()),
            w => Ok(w),
        });
        words.map_err(|e| theta_runtime::fault::said::file_unreadable("This file").error(format!("the file does not say what it holds, or says it in a way this Theta cannot read: {e}")).caused_by(e))
    }
}

/// The 169 hands in the order of the rows.
fn hands() -> String {
    (0..169).map(theta_preflop::hands::class_name).collect::<Vec<_>>().join(" ")
}

/// How to write a `.theta` file.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    pub precision: Precision,
    /// zstd level of the chunks (the directory always uses 9).
    pub level: i32,
    /// Raw bytes per chunk, about.
    pub chunk_bytes: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            precision: Precision::F32,
            level: 3,
            chunk_bytes: 1 << 20,
        }
    }
}

/// Whether the bytes start a `.theta` file.
pub fn is_theta(head: &[u8]) -> bool {
    head.len() >= 8 && &head[..8] == MAGIC
}

/// Whether the file at `path` is a `.theta` file (by its first bytes).
pub fn is_theta_file(path: impl AsRef<std::path::Path>) -> bool {
    let mut head = [0u8; 8];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && is_theta(&head)
}

/// Whether a save to `path` is written in theta's format: a `.theta` path, or one without an
/// extension. `.hrcz` (and anything else) is HRC's format.
pub fn wants_theta(path: impl AsRef<std::path::Path>) -> bool {
    match path.as_ref().extension() {
        None => true,
        Some(e) => e.eq_ignore_ascii_case("theta"),
    }
}

fn planes(words: &[u8]) -> Vec<u8> {
    let n = words.len() / 4;
    let mut out = vec![0u8; words.len()];
    for (i, w) in words.chunks_exact(4).enumerate() {
        out[i] = w[0];
        out[n + i] = w[1];
        out[2 * n + i] = w[2];
        out[3 * n + i] = w[3];
    }
    out
}

fn unplanes(p: &[u8]) -> Vec<u8> {
    let n = p.len() / 4;
    let mut out = vec![0u8; p.len()];
    for i in 0..n {
        out[4 * i] = p[i];
        out[4 * i + 1] = p[n + i];
        out[4 * i + 2] = p[2 * n + i];
        out[4 * i + 3] = p[3 * n + i];
    }
    out
}

fn put(out: &mut Vec<u8>, w: u32) {
    out.extend(w.to_le_bytes());
}

fn put_f32s(out: &mut Vec<u8>, values: &[f32]) {
    for v in values {
        out.extend(v.to_le_bytes());
    }
}

/// Strategy rows of a decision for `Strategy16`: the node-level row (if HRC keeps one) and each bucket's; zeros where nothing was ever added up.
fn strategy_rows(record: &DecisionData, actions: usize) -> (Option<Vec<f64>>, Vec<Vec<f64>>) {
    let values: Vec<f64> = record.values.iter().map(|&v| f64::from(v)).collect();
    let rows = (0..record.buckets)
        .map(|b| {
            theta_preflop::mc::average_of(record.kind, actions, &values, b)
                .filter(|_| theta_preflop::mc::saved_has_played(record.kind, actions, &values, b))
                .unwrap_or_else(|| vec![0.0; actions])
        })
        .collect();
    // Node-level sums: kinds 25, 27, 31 and 63 keep them right after the update count.
    let node = match record.kind {
        25 | 27 | 31 | 63 => {
            let prefix = if record.kind == 63 {
                2 * actions + 3
            } else {
                0
            };
            values.get(prefix + 1..prefix + 1 + actions).map(|s| {
                let s: Vec<f64> = s.iter().map(|v| v.max(0.0)).collect();
                let sum: f64 = s.iter().sum();
                if sum > 0.0 {
                    s.iter().map(|v| v / sum).collect()
                } else {
                    vec![0.0; actions]
                }
            })
        }
        _ => None,
    };
    (node, rows)
}

/// 16-bit fractions of a strategy that add up to 65535; zeros stay zeros. A strategy that takes its actions equally often is written one part in 65535 off: who
/// reads it takes equal sums for a hand that learnt nothing (`theta_preflop::mc::saved_has_played`), and that one is all zeros here.
fn quantize(row: &[f64], out: &mut Vec<u16>) {
    let start = out.len();
    let mut left = if row.iter().all(|&p| p == 0.0) { 0 } else { 65535i64 };
    for (i, &p) in row.iter().enumerate() {
        let q = if i + 1 == row.len() {
            left
        } else {
            ((p * 65535.0).round() as i64).clamp(0, left)
        };
        left -= q;
        out.push(q as u16);
    }
    let mut taken = out[start..].iter_mut().filter(|q| **q > 0);
    if let (Some(first), Some(last)) = (taken.next(), taken.next_back()) {
        if *first == *last && taken.all(|q| *q == *last) {
            *first -= 1;
            *last += 1;
        }
    }
}

/// HRC values that give these strategies: kind 23 (per bucket: regrets, weight, sums) or, with
/// a node-level row, 31 (update count, node sums, then per bucket regrets, weight, sums).
fn values_of_strategies(
    updates: f32,
    node: Option<&[f32]>,
    rows: &[Vec<f32>],
    actions: usize,
) -> (u32, Vec<f32>) {
    let mut values = vec![updates];
    let kind = match node {
        Some(n) => {
            values.extend(n);
            31
        }
        None => 23,
    };
    for row in rows {
        values.extend(std::iter::repeat_n(0.0, actions));
        values.push(if row.iter().any(|&p| p > 0.0) { 1.0 } else { 0.0 });
        values.extend(row);
    }
    (kind, values)
}

fn node_record(node: &SavedNode, precision: Precision, out: &mut Vec<u8>) {
    match &node.body {
        Body::Decision {
            data: Some(d),
            children,
            ..
        } => {
            let locked = |out: &mut Vec<u8>| {
                for (action, frequencies) in &d.locked {
                    put(out, *action as u32);
                    put_f32s(out, frequencies);
                }
            };
            let actions = children.len();
            let known =
                theta_preflop::mc::buckets_of(d.kind, actions, d.values.len()) == Some(d.buckets);
            // A node with frequency targets (kind 63, a node-level nodelock) keeps its exact record: its targets, value
            // bounds and former kind are not strategies, and a 16-bit record would load it back as an unlocked node.
            if precision == Precision::Strategy16 && known && actions > 0 && d.kind != TARGET_KIND {
                let (node_row, rows) = strategy_rows(d, actions);
                put(out, STRATEGY16);
                put(out, d.buckets as u32);
                put(out, d.locked.len() as u32);
                put(out, actions as u32);
                put(out, d.kind);
                put_f32s(out, &d.values[..1]);
                locked(out);
                put(out, u32::from(node_row.is_some()));
                let mut q = Vec::with_capacity((rows.len() + 1) * actions);
                if let Some(n) = &node_row {
                    quantize(n, &mut q);
                }
                for r in &rows {
                    quantize(r, &mut q);
                }
                if q.len() % 2 == 1 {
                    q.push(0);
                }
                for pair in q.chunks_exact(2) {
                    put(out, u32::from(pair[0]) | u32::from(pair[1]) << 16);
                }
            } else {
                put(out, d.kind);
                put(out, d.buckets as u32);
                put(out, d.locked.len() as u32);
                put(out, d.values.len() as u32);
                locked(out);
                put_f32s(out, &d.values);
            }
        }
        Body::End { data: Some(e), .. } => {
            put(out, e.rows as u32);
            put(out, e.values.len() as u32);
            put_f32s(out, &e.values);
        }
        _ => {}
    }
}

struct Words<'a> {
    bytes: &'a [u8],
}

impl Words<'_> {
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(stored::take_u32(&mut self.bytes).ok_or("a node record ends early")?)
    }

    fn f32s(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        let bytes = n.checked_mul(4).ok_or_else(|| err!("a node record of {n} numbers: more than a file can hold"))?;
        let head = stored::take(&mut self.bytes, bytes).ok_or("a node record ends early")?;
        Ok(head
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }
}

/// Puts a record's numbers into the node (whose tree part is known).
fn read_record(node: &mut SavedNode, record: &[u8]) -> Result<(), Error> {
    let mut w = Words { bytes: record };
    match &mut node.body {
        Body::Decision { data, .. } => {
            let kind = w.u32()?;
            let buckets = w.u32()? as usize;
            let nlocked = w.u32()? as usize;
            let n = w.u32()? as usize;
            if kind == STRATEGY16 {
                let actions = n;
                let _hrc_kind = w.u32()?;
                let updates = w.f32s(1)?[0];
                let locked = (0..nlocked)
                    .map(|_| Ok((w.u32()? as usize, w.f32s(buckets)?)))
                    .collect::<Result<Vec<_>, Error>>()?;
                let has_node = w.u32()? == 1;
                let total = (buckets + usize::from(has_node)).checked_mul(actions).filter(|n| actions > 0 && n / 2 <= w.bytes.len()).ok_or("a node's record ends early")?;
                let mut q = Vec::with_capacity(total + 1);
                while q.len() < total {
                    let word = w.u32()?;
                    q.push(word as u16);
                    q.push((word >> 16) as u16);
                }
                let mut rows: Vec<Vec<f32>> = q[..total]
                    .chunks_exact(actions.max(1))
                    .map(|r| r.iter().map(|&v| f32::from(v) / 65535.0).collect())
                    .collect();
                let node_row = if has_node { Some(rows.remove(0)) } else { None };
                let (kind, values) = values_of_strategies(updates, node_row.as_deref(), &rows, actions);
                *data = Some(DecisionData {
                    kind,
                    buckets,
                    locked,
                    values,
                });
            } else {
                let locked = (0..nlocked)
                    .map(|_| Ok((w.u32()? as usize, w.f32s(buckets)?)))
                    .collect::<Result<Vec<_>, Error>>()?;
                let values = w.f32s(n)?;
                *data = Some(DecisionData {
                    kind,
                    buckets,
                    locked,
                    values,
                });
            }
        }
        Body::End { data, .. } => {
            let rows = w.u32()? as usize;
            let n = w.u32()? as usize;
            *data = Some(EndData {
                rows,
                values: w.f32s(n)?,
            });
        }
    }
    if !w.bytes.is_empty() {
        return Err(err!("the record has {} bytes more than its numbers", w.bytes.len()));
    }
    Ok(())
}

fn tree_bytes(nodes: &[SavedNode], out: &mut Vec<u8>) -> Result<(), Error> {
    let id = |v: Option<usize>| v.map_or(-1i32, |v| v as i32);
    for node in nodes {
        out.extend(id(node.parent).to_le_bytes());
        let actions = u8::try_from(node.actions.len())
            .map_err(|_| "more than 255 actions between two nodes")?;
        match &node.body {
            Body::Decision {
                street,
                player,
                children,
                ..
            } => {
                out.extend([1, actions]);
                out.extend(
                    u16::try_from(children.len())
                        .map_err(|_| "too many actions at a node")?
                        .to_le_bytes(),
                );
                out.extend([*street, *player]);
                out.extend(
                    node.actions
                        .iter()
                        .flat_map(|a| crate::encode_action(a).to_le_bytes()),
                );
                out.extend(children.iter().flat_map(|&c| id(c).to_le_bytes()));
            }
            Body::End { street, .. } => {
                out.extend([2, actions, 0, 0, street.map_or(NO_STREET, |s| STREET + s), 0]);
                out.extend(
                    node.actions
                        .iter()
                        .flat_map(|a| crate::encode_action(a).to_le_bytes()),
                );
            }
        }
    }
    Ok(())
}

fn parse_tree(c: &mut &[u8], count: usize) -> Result<Vec<SavedNode>, Error> {
    // (A node has 10 bytes and more.)
    let room = c.len() / 10;
    let mut take = |n: usize| stored::take(c, n).ok_or("the tree ends early");
    let mut nodes = Vec::with_capacity(count.min(room));
    for _ in 0..count {
        let parent = i32::from_le_bytes(take(4)?.try_into().unwrap());
        let h = take(6)?;
        let (kind, nactions, nchildren, street, player) = (
            h[0],
            h[1] as usize,
            u16::from_le_bytes([h[2], h[3]]) as usize,
            h[4],
            h[5],
        );
        let actions = (0..nactions)
            .map(|_| crate::decode_action(u64::from_le_bytes(take(8)?.try_into().unwrap())))
            .collect::<Result<Vec<_>, _>>()?;
        let body = match kind {
            1 => Body::Decision {
                street,
                player,
                children: (0..nchildren)
                    .map(|_| {
                        Ok(usize::try_from(i32::from_le_bytes(take(4)?.try_into().unwrap())).ok())
                    })
                    .collect::<Result<_, Error>>()?,
                data: None,
            },
            2 => Body::End { data: None, street: (street != NO_STREET).then(|| street.wrapping_sub(STREET)) },
            k => return Err(err!("a node of unknown type {k}")),
        };
        nodes.push(SavedNode {
            parent: usize::try_from(parent).ok(),
            actions,
            body,
        });
    }
    Ok(nodes)
}

impl Save {
    /// Writes the hand as a `.theta` file. Chunks are compressed in parallel.
    pub fn write_theta<W: Write + Seek>(
        &self,
        mut writer: W,
        options: Options,
    ) -> Result<(), Error> {
        use rayon::prelude::*;
        theta_preflop::interrupt::check()?;
        // Records, grouped into chunks of consecutive nodes.
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut size = 0usize;
        let mut start = 0usize;
        for (i, node) in self.nodes.iter().enumerate() {
            size += crate::node_data_len(node) + 32;
            if size >= options.chunk_bytes {
                groups.push((start, i + 1));
                start = i + 1;
                size = 0;
            }
        }
        if start < self.nodes.len() {
            groups.push((start, self.nodes.len()));
        }
        // a chunk's bytes, its nodes' places and its raw length
        type Chunk = (Vec<u8>, Vec<(u32, u32)>, u32);
        let encoded: Vec<Result<Chunk, Error>> = groups
            .par_iter()
            .map(|&(a, b)| {
                let mut raw = Vec::new();
                let mut places = Vec::with_capacity(b - a);
                for node in &self.nodes[a..b] {
                    let at = raw.len();
                    node_record(node, options.precision, &mut raw);
                    places.push((at as u32, (raw.len() - at) as u32));
                }
                let stored = stored::pack(&planes(&raw), options.level)?;
                Ok((stored, places, raw.len() as u32))
            })
            .collect();
        let small = options.precision == Precision::Strategy16;
        let mut meta = json!(OfTheFile {
            format: Format::Save, kind: Kind::Preflop, precision: options.precision, nodes: self.nodes.len(), chunks: groups.len(), planes: true,
            writer: concat!("theta ", env!("CARGO_PKG_VERSION")).into(), written_as: if small { "average strategies in 16 bits" } else { "f32 regrets and sums" }.into(),
            game: self.game.as_object().cloned().unwrap_or_default(), layout: layout(),
        });
        (meta["settings"], meta["state"]) = (crate::inputs::to_file(&self.settings, &self.state)?, self.state.clone());
        self.notes.write(&mut meta, small);
        let summary = serde_json::to_vec(&stored::summary(&meta, &Default::default()))?;
        let mut offset = stored::header::begin(&mut writer, &summary)?;
        let mut chunk_table = Vec::with_capacity(16 * groups.len());
        let mut index = Vec::with_capacity(12 * self.nodes.len());
        for (chunk, result) in encoded.into_iter().enumerate() {
            let (stored, places, raw_len) = result?;
            writer.write_all(&stored)?;
            chunk_table.extend(offset.to_le_bytes());
            chunk_table.extend((stored.len() as u32).to_le_bytes());
            chunk_table.extend(raw_len.to_le_bytes());
            offset += stored.len() as u64;
            for (at, len) in places {
                let c = if len == 0 { NO_CHUNK } else { chunk as u32 };
                index.extend(c.to_le_bytes());
                index.extend(at.to_le_bytes());
                index.extend(len.to_le_bytes());
            }
        }
        if let Some(exact) = &self.enumerated {
            meta[crate::enumerated::KEY] = exact.write(self, &mut writer, &mut offset)?;
        }
        let known = self.next_hands.as_ref().and_then(|k| k.as_ref().ok());
        if let Some((stored, words)) = known.map(|k| crate::next_hands::packed(k, offset)).transpose()?.flatten() {
            writer.write_all(&stored)?;
            offset += stored.len() as u64;
            meta[crate::next_hands::KEY] = words;
        }
        let meta = serde_json::to_vec(&meta)?;
        let mut directory = Vec::with_capacity(
            meta.len() + chunk_table.len() + index.len() + 64 * self.nodes.len(),
        );
        directory.extend((meta.len() as u32).to_le_bytes());
        directory.extend(&meta);
        tree_bytes(&self.nodes, &mut directory)?;
        directory.extend(&chunk_table);
        directory.extend(&index);
        let directory = stored::pack(&directory, 9)?;
        stored::header::end(&mut writer, stored::header::PREFLOP, &summary, offset, &directory, &self.notes.remarks)
    }

    /// Reads a whole `.theta` file; chunks are decompressed in parallel.
    pub fn read_theta<R: Read + Seek>(mut reader: R) -> Result<Save, Error> {
        use rayon::prelude::*;
        let mut index = Index::read(&mut reader)?;
        // Unpacked, and as numbers beside that: said before any of it is.
        let raw: u64 = index.chunks.iter().map(|c| u64::from(c.2)).sum();
        stored::fits(raw.saturating_mul(2), ": load with lazy and nodes shows it decision by decision without loading it")?;
        let enumerated = crate::enumerated::Exact::read(&index, &mut reader)?;
        let next_hands = crate::next_hands::read(&index.meta[crate::next_hands::KEY], &mut reader);
        let mut nodes = std::mem::take(&mut index.tree);
        // All chunks, read in order and decoded side by side.
        let mut stored = Vec::with_capacity(index.chunks.len());
        for &(offset, len, _) in &index.chunks {
            theta_preflop::interrupt::check()?;
            stored.push(stored::read_at(&mut reader, offset, len.into())?);
        }
        let raws: Vec<Result<Vec<u8>, Error>> = stored
            .into_par_iter()
            .zip(index.chunks.par_iter())
            .map(|(bytes, &(_, _, raw_len))| decode_chunk(&bytes, raw_len))
            .collect();
        let raws = raws.into_iter().collect::<Result<Vec<_>, _>>()?;
        for (id, (node, &(chunk, at, len))) in nodes.iter_mut().zip(&index.places).enumerate() {
            if chunk == NO_CHUNK {
                continue;
            }
            let raw = raws
                .get(chunk as usize)
                .ok_or_else(|| err!("node {id} points to a missing chunk"))?;
            let record = stored::part(raw, at, len)
                .ok_or_else(|| err!("node {id} points outside its chunk"))?;
            read_record(node, record).context(format_args!("node {id}"))?;
        }
        Ok(Save { notes: Notes { remarks: index.remarks.unwrap_or_default(), ..Notes::read(&index.meta) }, game: index.meta["game"].take(), settings: index.settings, state: index.state, nodes, next_hands, enumerated })
    }
}

/// How the records lie in the file, in the file's own words: another program can read it by them.
fn layout() -> Layout {
    let words = json!({
        "chunks": "zstd frames behind the summary; each a run of records as byte planes: every first byte of the 32-bit little-endian words, then every second, third and fourth",
        "directory": "zstd frame at the header's offset: length of the meta (u32), the meta, the tree, per chunk offset (u64), stored and raw length (u32), per node chunk (all ones: no record), offset, length (u32)",
        "tree": ["parent: i32, -1 none", "type: u8, 1 decision, 2 end", "actions on the way here: u8", "children: u16", "street: u8, of an end where the hand is by then, and 16; 255 not known", "player: u8", "the actions: u64 each", "the children: i32 each"],
        "action": "bits 0-7 0 fold, 1 check, 2 call, 3 raise; 8-11 seat; 12 all-in; 13-15 street; 16-63 amount in game.table.smallest_amount",
        "decision": ["kind (below)", "buckets", "locked actions", "values", "per locked action its index and a frequency per bucket (f32)", "the values (f32)"],
        "kinds": {
            "23": "updates, then per bucket the regrets, their weight, the sums", "25": "updates, the node's sums, then per bucket the regrets",
            "27": "updates, the node's sums, then per bucket the regrets, the sums", "31": "updates, the node's sums, then per bucket the regrets, their weight, the sums",
            "63": "target frequencies, lowest and highest value, edges, the kind before, then as 31 with sums of values for the regrets",
            "strategies": "0x53543136: buckets, locked actions, actions, the kind before, updates (f32), the locks, 1 where the node's row follows, then the rows: u16 fractions of 65535, two a word; a bucket's zeros: never updated",
        },
        "end": ["rows", "values", "per row (the first player still in, then each next one behind 0, level 1 or ahead 2 of the best so far: base 3) a value per seat (f32)"],
        "answer": "the average strategy: a bucket's sums divided by their total; kind 25 its regrets above 0. All zeros: the bucket was never updated and has no strategy",
        "order": "by bucket, then by action, the actions as the node's children",
        "buckets": "before the flop the 169 hands below, after it the groups of settings.engine.configuration",
        "hands": hands(),
    });
    serde_json::from_value(words).expect("the names above are the struct's")
}

fn decode_chunk(stored: &[u8], raw_len: u32) -> Result<Vec<u8>, Error> {
    Ok(unplanes(&stored::unpack(stored, raw_len.into(), stored::CHUNK_MAX)?))
}

/// A `.theta` file's directory: everything but the node data, which [`Index::node`] reads a
/// chunk at a time.
pub struct Index {
    precision: Precision,
    pub settings: Value,
    pub state: Value,
    pub meta: Value,
    /// The nodes without their numbers.
    pub tree: Vec<SavedNode>,
    /// Per chunk: offset, stored length, raw length.
    chunks: Vec<(u64, u32, u32)>,
    /// Per node: chunk, offset, length.
    places: Vec<(u32, u32, u32)>,
    /// The last chunk read.
    cache: Option<(u32, Vec<u8>)>,
    /// The user's own text and tags; or why they cannot be read.
    pub remarks: Result<stored::header::Remarks, Error>,
}

impl Index {
    /// Reads the header and the directory.
    pub fn read<R: Read + Seek>(reader: &mut R) -> Result<Index, Error> {
        theta_preflop::interrupt::phase("loading")?;
        use stored::header;
        let (header, _) = header::Header::read(reader)?;
        header.expect(header::PREFLOP)?;
        let remarks = header.remarks(reader);
        let directory = stored::directory(reader, &header)?;
        let (mut meta, mut c) = stored::words(&directory)?;
        theta_runtime::file_notes::whole(&meta)?;
        let words = OfTheFile::read(&meta)?;
        let (count, chunks) = (words.nodes, words.chunks);
        let mut tree = parse_tree(&mut c, count)?;
        if chunks.checked_mul(16).and_then(|n| n.checked_add(12 * count)) != Some(c.len()) {
            return Err("the directory's tables do not match its counts".into());
        }
        let word = |b: &[u8], i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        let chunk_table: Vec<(u64, u32, u32)> = (0..chunks)
            .map(|i| {
                let e = &c[16 * i..16 * i + 16];
                (
                    u64::from_le_bytes(e[..8].try_into().unwrap()),
                    word(e, 8),
                    word(e, 12),
                )
            })
            .collect();
        let rest = &c[16 * chunks..];
        let places: Vec<(u32, u32, u32)> = (0..count).map(|i| (word(rest, 12 * i), word(rest, 12 * i + 4), word(rest, 12 * i + 8))).collect();
        stored::in_order(&chunk_table, &places, Some(NO_CHUNK))?;
        let mut streets = tree.iter().filter_map(|n| match n.body {
            Body::End { street, .. } => street,
            Body::Decision { .. } => None,
        });
        // (Below `STREET`: an earlier file's, far above 3 by now.)
        earlier(&meta, streets.all(|s| s < 0x80))?;
        let (settings, state) = crate::inputs::from_file(&mut meta)?;
        crate::set_grain(&mut tree, crate::grain_of(&settings)?);
        Ok(Index { precision: words.precision, settings, state, meta, tree, chunks: chunk_table, places, cache: None, remarks })
    }

    pub fn len(&self) -> usize {
        self.places.len()
    }

    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// The precision the file was written with.
    pub fn precision(&self) -> Precision {
        self.precision
    }

    /// One node, with its numbers when `with_data`; reads (and keeps) its chunk.
    pub fn node<R: Read + Seek>(
        &mut self,
        reader: &mut R,
        id: usize,
        with_data: bool,
    ) -> Result<SavedNode, Error> {
        let mut node = self
            .tree
            .get(id)
            .cloned()
            .ok_or_else(|| err!("the file has {} nodes, no node {id}", self.tree.len()))?;
        let (chunk, at, len) = self.places[id];
        if !with_data || chunk == NO_CHUNK {
            return Ok(node);
        }
        if self.cache.as_ref().is_none_or(|(c, _)| *c != chunk) {
            let &(offset, stored_len, raw_len) = self
                .chunks
                .get(chunk as usize)
                .ok_or("a node points to a missing chunk")?;
            let stored = stored::read_at(reader, offset, stored_len.into())?;
            self.cache = Some((chunk, decode_chunk(&stored, raw_len)?));
        }
        let raw = &self.cache.as_ref().unwrap().1;
        let record = stored::part(raw, at, len)
            .ok_or_else(|| err!("node {id} points outside its chunk"))?;
        read_record(&mut node, record).context(format_args!("node {id}"))?;
        Ok(node)
    }
}

impl Save {
    /// Writes a `.theta` file through a temporary file next to `path` (named for this process and call, so that two
    /// writers of one path never share it), synced before it replaces `path`, and removed if anything fails.
    pub fn write_theta_file(
        &self,
        path: impl AsRef<std::path::Path>,
        options: Options,
    ) -> Result<(), Error> {
        crate::write_file_atomically(path.as_ref(), |out| self.write_theta(out, options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Body, DecisionData, Save, SavedNode};

    fn round_trip(save: &Save, precision: Precision) -> Save {
        let mut bytes = std::io::Cursor::new(Vec::new());
        save.write_theta(
            &mut bytes,
            Options {
                precision,
                ..Default::default()
            },
        )
        .unwrap();
        bytes.set_position(0);
        Save::read_theta(bytes).unwrap()
    }

    /// A decision with frequency targets (a node-level nodelock, kind 63) saved at strategy16 came back as kind
    /// 31 without its targets: sampling on from the file solved without the lock.
    #[test]
    fn strategy16_keeps_a_node_lock() {
        let actions = 2;
        // Targets 0.3 / 0.7, lowest and highest value, edges, former kind (31); counter, node sums; one bucket.
        let mut values = vec![0.3, 0.7, -1.0, 2.0, 0.0, 0.0, 31.0];
        values.extend([5.0, 1.5, 3.5]);
        values.extend([0.1, -0.1, 1.0, 2.0, 3.0]);
        assert_eq!(
            theta_preflop::mc::buckets_of(TARGET_KIND, actions, values.len()),
            Some(1)
        );
        let data = DecisionData {
            kind: TARGET_KIND,
            buckets: 1,
            locked: vec![],
            values,
        };
        let save = Save {
            settings: crate::inputs::tests::settings(json!({})),
            state: json!({"eqpre": [1.0, 1.0], "eqpost": [null, null]}),
            nodes: vec![SavedNode {
                parent: None,
                actions: vec![],
                body: Body::Decision {
                    street: 0,
                    player: 0,
                    children: vec![None; actions],
                    data: Some(data.clone()),
                },
            }],
            notes: Notes::default(),
            game: json!({}),
            next_hands: None, enumerated: None,
        };
        for precision in [Precision::F32, Precision::Strategy16] {
            let back = round_trip(&save, precision);
            let Body::Decision { data: Some(d), .. } = &back.nodes[0].body else {
                panic!("no decision data")
            };
            assert_eq!(d, &data, "{precision:?}");
        }
    }

    #[test]
    fn a_record_with_more_than_its_numbers_is_refused() {
        let node = |data| SavedNode { parent: None, actions: vec![], body: Body::Decision { street: 0, player: 0, children: vec![None; 2], data } };
        let whole = node(Some(DecisionData { kind: 23, buckets: 1, locked: vec![], values: vec![1.0, 0.0, 0.0, 1.0, 0.25, 0.75] }));
        let end = SavedNode { parent: None, actions: vec![], body: Body::End { data: Some(EndData { rows: 1, values: vec![1.0, 2.0] }), street: None } };
        for (from, mut to) in [(&whole, node(None)), (&end, SavedNode { body: Body::End { data: None, street: None }, ..end.clone() })] {
            for precision in [Precision::F32, Precision::Strategy16] {
                let mut bytes = vec![];
                node_record(from, precision, &mut bytes);
                read_record(&mut to, &bytes).unwrap();
                bytes.extend([0; 4]);
                assert!(read_record(&mut to, &bytes).unwrap_err().to_string().contains("4 bytes more"));
            }
        }
    }

    /// Two writers of one path shared the temporary file `<path>.tmp`: their bytes mixed and the mix was renamed in.
    #[test]
    fn writers_of_one_path_do_not_share_a_temporary_file() {
        let td = theta_runtime::tempdir::TempDir::new("save-writers");
        let path = td.join("hand.theta");
        let save = |n: usize| Save {
            settings: crate::inputs::tests::settings(json!({"n": n, "pad": "x".repeat(200_000 * n)})),
            state: json!({"eqpre": [1.0, 1.0], "eqpost": [null, null]}),
            nodes: vec![SavedNode {
                parent: None,
                actions: vec![],
                body: Body::End { data: None, street: None },
            }],
            notes: Notes::default(),
            game: json!({}),
            next_hands: None, enumerated: None,
        };
        let (a, b) = (save(1), save(2));
        std::thread::scope(|scope| {
            for s in [&a, &b] {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..20 {
                        s.write_theta_file(path, Options::default()).unwrap();
                    }
                });
            }
        });
        let back = Save::read_theta(std::fs::File::open(&path).unwrap()).unwrap();
        assert!(back == a || back == b);
        let left: Vec<_> = std::fs::read_dir(td.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            left,
            [std::ffi::OsString::from("hand.theta")],
            "no temporary file is left"
        );
    }
}
