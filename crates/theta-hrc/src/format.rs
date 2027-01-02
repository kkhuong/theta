//! The container: a zip archive of five uncompressed entries.
//!
//! * `settings.json` — the hand, the equity model and how the tree was made
//!   (see [`crate::settings`]).
//! * `state.json` — `eqpre` and `eqpost`, each player's equity before the
//!   hand and as sampled by the last run.
//! * `gametree.dat` — the tree: a node count, then one record per node in no
//!   particular order (`pZ`).
//! * `nodedata.dat` — what each node holds: a node count, then one record
//!   per node with a 32-byte header (`pY`).
//! * `idx.dat` — for every node id, where its two records are; HRC uses it
//!   to show a hand without loading all of it. This reader does not need it.
//!
//! Everything is little-endian. Numbers that the solver keeps as doubles are
//! saved as floats, so a saved hand is not exactly the hand that was solved.

mod error;

pub use error::FormatError;
use serde_json::Value;
use std::io::{Read, Seek, Write};
use theta_preflop::mc::average_of;
use theta_runtime::error::{Context, Error};
use theta_save::{
    decode_action, encode_action, node_data_len, Body, DecisionData, EndData, Save, SavedNode,
};

const DECISION: u8 = 1;
const END: u8 = 2;
/// The "type" of an end node's data.
const END_DATA: u32 = 1024;
const HEADER: usize = 32;

/// Reads little-endian values off the front of a slice.
struct Cursor<'a> {
    bytes: &'a [u8],
    what: &'static str,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        theta_runtime::stored::take(&mut self.bytes, n).ok_or_else(|| FormatError::EndsEarly { what: self.what }.into())
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn count(&mut self) -> Result<usize, Error> {
        usize::try_from(self.i32()?).map_err(|_| FormatError::NegativeCount { what: self.what }.into())
    }

    fn floats(&mut self, n: usize) -> Result<Vec<f32>, Error> {
        let bytes = self.take(n.checked_mul(4).ok_or(FormatError::SizeOverflow)?)?;
        Ok(bytes
            .chunks_exact(4)
            .map(|c| f32::from_le_bytes(c.try_into().unwrap()))
            .collect())
    }
}

fn id_of(value: i32) -> Option<usize> {
    usize::try_from(value).ok()
}

/// One node's record of `gametree.dat` (`pZ.a(InputStream, byte[], Function)`): its id and the node, without data.
fn tree_record(c: &mut Cursor) -> Result<(usize, SavedNode), Error> {
    let id = c.count()?;
    let parent = id_of(c.i32()?);
    let kind = c.u8()?;
    let actions = usize::from(c.u8()?);
    let children = usize::from(c.u16()?);
    let who = if kind == DECISION {
        Some((c.u8()?, c.u8()?))
    } else {
        None
    };
    let actions = (0..actions)
        .map(|_| decode_action(c.u64()?))
        .collect::<Result<Vec<_>, _>>()?;
    let body = match (kind, who) {
        (DECISION, Some((street, player))) => Body::Decision {
            street,
            player,
            children: (0..children)
                .map(|_| c.i32().map(id_of))
                .collect::<Result<_, _>>()?,
            data: None,
        },
        (END, _) => Body::End { data: None, street: None },
        _ => return Err(FormatError::UnknownNodeType { node: id, kind }.into()),
    };
    Ok((
        id,
        SavedNode {
            parent,
            actions,
            body,
        },
    ))
}

/// One node's records, as a viewer reads them through `idx.dat`: `tree` is
/// its record of `gametree.dat` and `data` that of `nodedata.dat`, empty if
/// the file has none for this node.
pub(crate) fn node_from_records(tree: &[u8], data: &[u8]) -> Result<(usize, SavedNode), Error> {
    let (id, mut node) = tree_record(&mut Cursor {
        bytes: tree,
        what: "a node's record",
    })?;
    if !data.is_empty() {
        let mut c = Cursor {
            bytes: data,
            what: "a node's data",
        };
        let found = data_record(&mut c, |_| Some(&mut node))?;
        if found != id {
            return Err(FormatError::DataOfAnother { node: id, found }.into());
        }
    }
    Ok((id, node))
}

/// One record of `nodedata.dat` (`pY`), stored into the node `find` returns for its id.
fn data_record<'n>(
    c: &mut Cursor,
    find: impl FnOnce(usize) -> Option<&'n mut SavedNode>,
) -> Result<usize, Error> {
    let id = c.count()?;
    let length = c.count()?;
    c.i32()?;
    let kind = c.i32()? as u32;
    let size = c.count()?;
    let locked = c.count()?;
    c.take(8)?;
    let mut payload = Cursor {
        bytes: c.take(length)?,
        what: "a node's data",
    };
    let Some(node) = find(id) else {
        return Err(FormatError::DataWithoutNode(id).into());
    };
    match &mut node.body {
        Body::Decision { data, .. } => {
            let locked = (0..locked)
                .map(|_| Ok((payload.count()?, payload.floats(size)?)))
                .collect::<Result<Vec<_>, Error>>()?;
            let values = payload.floats(payload.bytes.len() / 4)?;
            *data = Some(DecisionData {
                kind,
                buckets: size,
                locked,
                values,
            });
        }
        Body::End { data, .. } => {
            if kind != END_DATA {
                return Err(FormatError::EndDataType { node: id, kind }.into());
            }
            *data = Some(EndData {
                rows: size,
                values: payload.floats(length / 4)?,
            });
        }
    }
    Ok(id)
}

fn parse_tree(bytes: &[u8]) -> Result<Vec<SavedNode>, Error> {
    let mut c = Cursor {
        bytes,
        what: "gametree.dat",
    };
    let count = c.count()?;
    if count > c.bytes.len() {
        return Err(FormatError::EndsEarly { what: c.what }.into());
    }
    let mut nodes: Vec<Option<SavedNode>> = Vec::new();
    nodes.resize_with(count, || None);
    for record in 0..count {
        if record % 4096 == 0 {
            theta_preflop::interrupt::check()?;
        }
        let (id, node) = tree_record(&mut c)?;
        match nodes.get_mut(id) {
            Some(slot @ None) => *slot = Some(node),
            Some(Some(_)) => return Err(FormatError::NodeTwice(id).into()),
            None => return Err(FormatError::NodeOutside { node: id, nodes: count }.into()),
        }
    }
    if !c.bytes.is_empty() {
        return Err(FormatError::DataAfterLastNode.into());
    }
    nodes
        .into_iter()
        .map(|n| n.ok_or_else(|| FormatError::NodesMissing.into()))
        .collect()
}

fn parse_data(bytes: &[u8], nodes: &mut [SavedNode]) -> Result<(), Error> {
    let mut c = Cursor {
        bytes,
        what: "nodedata.dat",
    };
    c.count()?;
    // A viewer save has records for some nodes only, so read what is there.
    let mut records = 0u32;
    while !c.bytes.is_empty() {
        data_record(&mut c, |id| nodes.get_mut(id))?;
        records += 1;
        if records.is_multiple_of(1024) {
            theta_preflop::interrupt::check()?;
        }
    }
    Ok(())
}

/// Why a file is no `.hrcz` / `.hrcv`: in the reader's words, not the archive library's ("Could not find EOCD"); a disk's
/// error as it is. Any file that is no `.theta` file by its first bytes comes here, a damaged one too.
pub(crate) fn not_a_save(e: &zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::Io(e) => format!("not a save file: {e}"),
        _ => "not a saved hand (.theta, .hrcz), or a damaged one".into(),
    }
}

/// Reads a `.hrcz` (or `.hrcv`) file; [`crate::files::read`] reads either format.
pub(crate) fn read<R: Read + Seek>(reader: R) -> Result<Save, Error> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").error(not_a_save(&e)).caused_by(e))?;
    // A small archive can unpack to anything.
    let most = theta_runtime::resources::file_memory_limit();
    let mut entry = |name: &str| -> Result<Vec<u8>, Error> {
        let mut file = zip.by_name(name).map_err(|e| Error::from_cause(e).context(name))?;
        let mut bytes = Vec::with_capacity(file.size().min(file.compressed_size().saturating_mul(16)).min(1 << 30) as usize);
        // In pieces, so that the reading of a large file can be stopped (`theta_preflop::interrupt`).
        loop {
            theta_preflop::interrupt::check()?;
            let read = (&mut file)
                .take(4 << 20)
                .read_to_end(&mut bytes)
                .context(name)?;
            if read == 0 {
                break;
            }
            if most.is_some_and(|most| bytes.len() as u64 > most) {
                let mb = bytes.len() as f64 / 1e6;
                return Err(theta_runtime::fault::said::memory_file(mb, mb).error(format!("{name} of the file unpacks to more than the memory limit, {mb:.0} MB (THETA_MEMORY_MB, or half of this computer's memory)")));
            }
        }
        Ok(bytes)
    };
    let json = |name: &str, bytes: Vec<u8>| -> Result<Value, Error> {
        // Gson writes NaN bare, which is not JSON.
        let text = String::from_utf8(bytes).map_err(|e| Error::from_cause(e).context(name))?;
        serde_json::from_str(&bare_nan_to_null(&text)).context(name)
    };
    let settings = json("settings.json", entry("settings.json")?)?;
    // The same for `state.json`; see also `crate::viewer`.
    let state = json("state.json", entry("state.json")?)?;
    let mut nodes = parse_tree(&entry("gametree.dat")?)?;
    parse_data(&entry("nodedata.dat")?, &mut nodes)?;
    theta_save::set_grain(&mut nodes, theta_save::grain_of(&settings)?);
    Ok(Save { settings, state, nodes, notes: Default::default(), game: Value::Null, next_hands: None, enumerated: None })
}

/// A file's three binary entries: tree, data and index.
type Entries = (Vec<u8>, Vec<u8>, Vec<u8>);

/// The three binary entries: tree, data and index.
fn encode(save: &Save) -> Result<Entries, Error> {
    let count = i32::try_from(save.nodes.len()).map_err(|_| FormatError::TooManyNodes)?;
    let id = |value: Option<usize>| value.map_or(-1, |v| v as i32);
    let mut tree = count.to_le_bytes().to_vec();
    let mut data = count.to_le_bytes().to_vec();
    let mut index = Vec::with_capacity(24 * save.nodes.len());
    for (i, node) in save.nodes.iter().enumerate() {
        let (tree_start, data_start) = (tree.len(), data.len());
        tree.extend((i as i32).to_le_bytes());
        tree.extend(id(node.parent).to_le_bytes());
        let actions = u8::try_from(node.actions.len())
            .map_err(|_| FormatError::TooManyActionsBetween)?;
        let mut header = |kind: u32, size: usize, locked: usize, length: usize| {
            data.extend((i as i32).to_le_bytes());
            data.extend((length as i32).to_le_bytes());
            data.extend(0i32.to_le_bytes());
            data.extend(kind.to_le_bytes());
            data.extend((size as i32).to_le_bytes());
            data.extend((locked as i32).to_le_bytes());
            data.extend([0u8; 8]);
        };
        match &node.body {
            Body::Decision {
                street,
                player,
                children,
                data: record,
            } => {
                let kids =
                    u16::try_from(children.len()).map_err(|_| FormatError::TooManyActionsAt)?;
                tree.extend([DECISION, actions]);
                tree.extend(kids.to_le_bytes());
                tree.extend([*street, *player]);
                tree.extend(
                    node.actions
                        .iter()
                        .flat_map(|a| encode_action(a).to_le_bytes()),
                );
                tree.extend(children.iter().flat_map(|&c| id(c).to_le_bytes()));
                if let Some(record) = record {
                    let length = 4
                        * (record.values.len()
                            + record
                                .locked
                                .iter()
                                .map(|(_, f)| 1 + f.len())
                                .sum::<usize>());
                    header(record.kind, record.buckets, record.locked.len(), length);
                    // (A lock as played leaves a hand open that had no strategy then. HRC knows no such: the lock gets what the hand plays by now.)
                    let values: Vec<f64> = if record.locked.iter().any(|(_, f)| f.iter().any(|f| f.is_nan())) { record.values.iter().map(|&v| v.into()).collect() } else { Vec::new() };
                    let plays = |bucket: usize, action: usize| average_of(record.kind, children.len(), &values, bucket).map_or(1.0 / children.len() as f64, |row| row[action]) as f32;
                    for (action, frequencies) in &record.locked {
                        data.extend((*action as i32).to_le_bytes());
                        data.extend(frequencies.iter().enumerate().flat_map(|(bucket, &f)| if f.is_nan() { plays(bucket, *action) } else { f }.to_le_bytes()));
                    }
                    data.extend(record.values.iter().flat_map(|f| f.to_le_bytes()));
                }
            }
            Body::End { data: record, .. } => {
                tree.extend([END, actions, 0, 0]);
                tree.extend(
                    node.actions
                        .iter()
                        .flat_map(|a| encode_action(a).to_le_bytes()),
                );
                if let Some(record) = record {
                    header(END_DATA, record.rows, 0, 4 * record.values.len());
                    data.extend(record.values.iter().flat_map(|f| f.to_le_bytes()));
                }
            }
        }
        index.extend((tree_start as i64).to_le_bytes());
        index.extend(((tree.len() - tree_start) as i32).to_le_bytes());
        let written = data.len() - data_start;
        index.extend((if written > 0 { data_start as i64 } else { 0 }).to_le_bytes());
        index.extend((written as i32).to_le_bytes());
    }
    if save
        .nodes
        .iter()
        .any(|n| node_data_len(n) + HEADER > 1 << 28)
    {
        return Err(FormatError::TooMuchData.into());
    }
    Ok((tree, data, index))
}

/// Writes the file as HRC does: uncompressed, with 64-bit sizes.
pub(crate) fn write<W: Write + Seek>(save: &Save, writer: W) -> Result<(), Error> {
    let (tree, data, index) = encode(save)?;
    let pretty = |value: &Value| serde_json::to_vec_pretty(value);
    let mut zip = zip::ZipWriter::new(writer);
    // "Made by Unix" on every OS (the zip crate's default is DOS on Windows), so a file is the same bytes wherever it
    // was written (2026-12-18: golden_formats' .hrcz round trip differed on Windows in that header byte).
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true)
        .system(zip::System::Unix);
    for (name, bytes) in [
        ("settings.json", pretty(&theta_save::inputs::without_ours(&save.settings))?),
        ("state.json", pretty(&nan_as_text(&save.state))?),
        ("gametree.dat", tree),
        ("nodedata.dat", data),
        ("idx.dat", index),
    ] {
        zip.start_file(name, options)
            .map_err(|e| Error::from_cause(e).context(name))?;
        if name == "state.json" {
            // Gson's spelling of a value that is not a number.
            let text = String::from_utf8(bytes).unwrap().replace("\"NaN\"", "NaN");
            zip.write_all(text.as_bytes()).context(name)?;
        } else {
            zip.write_all(&bytes).context(name)?;
        }
    }
    zip.finish().map_err(Error::from_cause)?;
    Ok(())
}

/// Gson writes a double that is not a number as a bare `NaN`; JSON has no
/// such thing. Outside strings, turn it into `null`.
pub(crate) fn bare_nan_to_null(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_string = false;
    let mut escaped = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if !in_string && rest.starts_with("NaN") {
            out.push_str("null");
            rest = &rest[3..];
            continue;
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The reverse, in two steps: `null` equities become the text "NaN" here and
/// lose their quotes once serialised.
fn nan_as_text(state: &Value) -> Value {
    let mut state = state.clone();
    for key in ["eqpre", "eqpost"] {
        if let Some(list) = state.get_mut(key).and_then(Value::as_array_mut) {
            for value in list.iter_mut().filter(|v| v.is_null()) {
                *value = Value::String("NaN".into());
            }
        }
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::betting::{Action, ActionKind};

    #[test]
    fn a_file_that_is_no_save_is_named_in_plain_words() {
        for bytes in [&b""[..], b"XHETASAV\x01\x00\x00\x00", b"PK\x03\x04 cut off"] {
            let e = read(std::io::Cursor::new(bytes)).err().unwrap();
            assert!(e.to_string().contains("damaged") && !e.to_string().contains("EOCD") && !e.to_string().contains("Zip"), "{e}");
        }
    }

    #[test]
    fn files_round_trip() {
        let fold = Action { street: 0, player: 0, kind: ActionKind::Fold, amount: 0, all_in: false, grain: Default::default() };
        let shove = Action { street: 0, player: 0, kind: ActionKind::Raise, amount: 100_000, all_in: true, grain: Default::default() };
        let save = Save {
            settings: serde_json::json!({"handdata": {"stacks": [100000, 100000]}}),
            state: serde_json::json!({"eqpre": [1.0, 2.0], "eqpost": [null, null]}),
            nodes: vec![
                SavedNode {
                    parent: None,
                    actions: Vec::new(),
                    body: Body::Decision {
                        street: 0,
                        player: 0,
                        children: vec![Some(1), Some(2)],
                        data: Some(DecisionData {
                            kind: 23,
                            buckets: 1,
                            locked: vec![(1, vec![0.25])],
                            values: vec![7.0, 1.0, -1.0, 2.0, 3.0, 4.0],
                        }),
                    },
                },
                SavedNode {
                    parent: Some(0),
                    actions: vec![fold],
                    body: Body::End {
                        street: None,
                        data: Some(EndData {
                            rows: 1,
                            values: vec![0.5, 1.5],
                        }),
                    },
                },
                SavedNode {
                    parent: Some(0),
                    actions: vec![shove],
                    body: Body::End { data: None, street: None },
                },
            ],
            notes: Default::default(),
            game: Value::Null,
            next_hands: None, enumerated: None,
        };
        let mut bytes = std::io::Cursor::new(Vec::new());
        write(&save, &mut bytes).unwrap();
        assert_eq!(
            read(std::io::Cursor::new(bytes.into_inner())).unwrap(),
            save
        );
    }

    #[test]
    fn bare_nan() {
        assert_eq!(
            bare_nan_to_null(r#"{"a": [NaN, 1.0], "b": "NaN\"NaN"}"#),
            r#"{"a": [null, 1.0], "b": "NaN\"NaN"}"#
        );
    }
}
