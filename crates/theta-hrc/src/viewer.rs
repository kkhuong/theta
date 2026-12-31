//! Viewer saves (`.hrcv`) and reading a save one node at a time.
//!
//! A viewer save is a `.hrcz` with most of it left out (`bR`, which calls
//! `SaveFiles.a(mf, bM, IProgressMonitor, Path, Predicate, Predicate)` with
//! two predicates). With `first` the street of the root:
//!
//! * the tree has the nodes whose parent is a decision on street `first` or
//!   `first + 1` (and the root). A decision of street `first + 2` is
//!   therefore still there, but its children are not: their ids are -1.
//! * only the decisions of street `first` have a record in `nodedata.dat`;
//!   later decisions and all ends of the hand have none.
//!
//! Such a file is enough to look at the first street's strategies and to
//! follow the lines one street further; it cannot be solved further, because
//! the tree is cut off and no end has its equities.
//!
//! HRC shows a save (of either kind) without reading all of it
//! (`ViewHandCommand`, `qf`): `idx.dat` has, for every node id, the offset
//! and length of its record in `gametree.dat` (8 + 4 bytes) and in
//! `nodedata.dat` (8 + 4 bytes, length 0 for a node without data), and the
//! entries are stored uncompressed, so a node is two reads. [`Viewer`] does
//! the same.
//!
//! Files of older HRC versions have `index.dat` instead
//! (`LegacyIndexedSaveReader`, `qj`): 16 bytes per node, the two offsets
//! without the lengths, which the records themselves tell (a tree record by
//! its counts of actions and children, a data record by the length in its
//! header). [`Viewer`] reads both layouts. HRC 4.1.0 can read `index.dat` but
//! no longer writes it, so nothing says what such a file holds for a node
//! without data; here a node has data when the record at its offset names it.
//!
//! [`Viewer`] also opens theta's `.theta` files ([`theta_save::native`]): it reads their directory
//! (settings, state and the whole tree, small) and decompresses a chunk of nodes when one of
//! them is asked for.

use crate::format::{bare_nan_to_null, node_from_records};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use theta_save::{Body, Save, SavedNode};

/// Why an entry of a save is not read where it lies.
enum NoPlace {
    /// It is there, in a form no single node can be read from: no other name is tried.
    Compressed(String),
    /// Not there, or nothing in it.
    Unread(String),
}

impl From<NoPlace> for String {
    fn from(e: NoPlace) -> String {
        let (NoPlace::Compressed(e) | NoPlace::Unread(e)) = e;
        e
    }
}

/// What HRC writes as a viewer save of this hand (see the module
/// documentation). Ids are given anew, in the order a walk from the
/// root meets the nodes that stay, as HRC numbers them (`pZ.a(DecisionNode, Predicate)`).
pub(crate) fn viewer(save: &Save) -> Save {
    let first = save.first_street();
    let street_of = |id: usize| match &save.nodes[id].body {
        Body::Decision { street, .. } => Some(*street),
        Body::End { .. } => None,
    };
    // Pre-order over the nodes that stay.
    let mut new_id = vec![None; save.nodes.len()];
    let mut order = Vec::new();
    let mut stack = vec![0usize];
    while let Some(id) = stack.pop() {
        if id >= save.nodes.len() || new_id[id].is_some() {
            continue;
        }
        new_id[id] = Some(order.len());
        order.push(id);
        if let Body::Decision {
            street, children, ..
        } = &save.nodes[id].body
        {
            if *street <= first + 1 {
                stack.extend(children.iter().rev().flatten());
            }
        }
    }
    let nodes = order
        .iter()
        .map(|&id| {
            let node = &save.nodes[id];
            let body = match &node.body {
                Body::Decision {
                    street,
                    player,
                    children,
                    data,
                } => Body::Decision {
                    street: *street,
                    player: *player,
                    children: children.iter().map(|c| c.and_then(|c| new_id[c])).collect(),
                    data: data.clone().filter(|_| street_of(id) == Some(first)),
                },
                Body::End { street, .. } => Body::End { data: None, street: *street },
            };
            SavedNode {
                parent: node.parent.and_then(|p| new_id[p]),
                actions: node.actions.clone(),
                body,
            }
        })
        .collect();
    Save {
        settings: save.settings.clone(),
        state: save.state.clone(),
        nodes,
        notes: theta_runtime::file_notes::Notes { strategy_only: true, ..save.notes.clone() },
        game: save.game.clone(),
        // (Looked at without being valued.)
        next_hands: None, enumerated: None,
    }
}

/// A save file opened for looking at single nodes (`qf`).
pub struct Viewer<R> {
    reader: R,
    /// Where the data of `idx.dat`, `gametree.dat` and `nodedata.dat` start in the file.
    index: u64,
    tree: u64,
    data: u64,
    /// Sizes of the two entries, to stay inside them.
    tree_size: u64,
    data_size: u64,
    /// The file has `index.dat` (offsets only) instead of `idx.dat`.
    legacy: bool,
    count: usize,
    pub settings: Value,
    pub state: Value,
    /// A `.theta` file: its directory, which reads the nodes (the zip fields are unused).
    native: Option<theta_save::native::Index>,
}

impl Viewer<std::fs::File> {
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display())))?;
        Self::new(file).map_err(|e| format!("{}: {e}", path.display()))
    }
}

impl<R: Read + Seek> Viewer<R> {
    /// What the file says of itself (an `.hrcz` nothing).
    pub fn notes(&self) -> theta_runtime::file_notes::Notes {
        self.native.as_ref().map(|i| theta_runtime::file_notes::Notes { remarks: i.remarks.clone().unwrap_or_default(), ..theta_runtime::file_notes::Notes::read(&i.meta) }).unwrap_or_default()
    }

    /// Reads the settings, the state and where the three binary entries are; for a `.theta`
    /// file its directory.
    pub fn new(mut reader: R) -> Result<Self, String> {
        let mut head = [0u8; 8];
        let theta = reader.read_exact(&mut head).is_ok() && theta_save::native::is_theta(&head);
        reader.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        if theta {
            let mut index = theta_save::native::Index::read(&mut reader)?;
            let (settings, state) = (
                std::mem::take(&mut index.settings),
                std::mem::take(&mut index.state),
            );
            let count = index.len();
            return Ok(Viewer {
                reader,
                index: 0,
                tree: 0,
                data: 0,
                tree_size: 0,
                data_size: 0,
                legacy: false,
                count,
                settings,
                state,
                native: Some(index),
            });
        }
        let mut zip = zip::ZipArchive::new(reader).map_err(|e| theta_runtime::fault::said::file_unreadable("This file").text(crate::format::not_a_save(&e)))?;
        let mut json = |name: &str| -> Result<Value, String> {
            let mut text = String::new();
            let mut file = zip.by_name(name).map_err(|e| format!("{name}: {e}"))?;
            file.read_to_string(&mut text)
                .map_err(|e| format!("{name}: {e}"))?;
            serde_json::from_str(&bare_nan_to_null(&text)).map_err(|e| format!("{name}: {e}"))
        };
        let settings = json("settings.json")?;
        let state = json("state.json")?;
        let mut place = |name: &str| -> Result<(u64, u64), NoPlace> {
            let file = zip.by_name(name).map_err(|e| NoPlace::Unread(format!("{name}: {e}")))?;
            if file.compression() != zip::CompressionMethod::Stored {
                return Err(NoPlace::Compressed(format!("{name} is compressed; HRC stores it as it is, and so it must be to read single nodes")));
            }
            let start = file
                .data_start()
                .ok_or_else(|| NoPlace::Unread(format!("{name}: no data")))?;
            Ok((start, file.size()))
        };
        // `ViewHandCommand`: `idx.dat`, else the older `index.dat`, else "Invalid save format".
        let (index, index_size, legacy) = match place("idx.dat") {
            Ok((start, size)) => (start, size, false),
            Err(error @ NoPlace::Compressed(_)) => return Err(error.into()),
            Err(_) => match place("index.dat") {
                Ok((start, size)) => (start, size, true),
                Err(error @ NoPlace::Compressed(_)) => return Err(error.into()),
                Err(_) => {
                    return Err(
                        "Invalid save format: the file has neither idx.dat nor index.dat".into(),
                    )
                }
            },
        };
        let (tree, tree_size) = place("gametree.dat")?;
        let (data, data_size) = place("nodedata.dat")?;
        let reader = zip.into_inner();
        let count = (index_size / if legacy { 16 } else { 24 }) as usize;
        Ok(Viewer {
            reader,
            index,
            tree,
            data,
            tree_size,
            data_size,
            legacy,
            count,
            settings,
            state,
            native: None,
        })
    }

    /// Whether the file has the older `index.dat` layout.
    pub fn is_legacy(&self) -> bool {
        self.legacy
    }

    /// A node through `index.dat` (`LegacyIndexedSaveReader.m2357_a` and
    /// `m2359_b`): the entry gives the two offsets, the records their lengths.
    fn legacy_node(&mut self, id: usize) -> Result<SavedNode, String> {
        let entry = self.read_at(self.index + 16 * id as u64, 16)?;
        let tree_at = u64::from_le_bytes(entry[..8].try_into().unwrap());
        let data_at = u64::from_le_bytes(entry[8..].try_into().unwrap());
        // id, parent, type, number of actions, then for a decision children (2 bytes), street, player.
        if tree_at
            .checked_add(12)
            .is_none_or(|end| end > self.tree_size)
        {
            return Err(format!("the index points node {id} outside gametree.dat"));
        }
        let head = self.read_at(self.tree + tree_at, 12)?;
        let actions = usize::from(head[9]);
        let children = usize::from(u16::from_le_bytes([head[10], head[11]]));
        let tree_len = if head[8] == 1 {
            14 + 8 * actions + 4 * children
        } else {
            12 + 8 * actions
        };
        if tree_at + tree_len as u64 > self.tree_size {
            return Err(format!(
                "the record of node {id} runs past the end of gametree.dat"
            ));
        }
        let tree = self.read_at(self.tree + tree_at, tree_len)?;
        // The data record starts with the node's id and the length of what follows its 32-byte header.
        let mut data = Vec::new();
        if data_at
            .checked_add(32)
            .is_some_and(|end| end <= self.data_size)
        {
            let header = self.read_at(self.data + data_at, 32)?;
            let named = i32::from_le_bytes(header[..4].try_into().unwrap());
            let length = i32::from_le_bytes(header[4..8].try_into().unwrap());
            if named as i64 == id as i64
                && length >= 0
                && data_at + 32 + length as u64 <= self.data_size
            {
                data = self.read_at(self.data + data_at, 32 + length as usize)?;
            }
        }
        let (found, node) = node_from_records(&tree, &data)?;
        if found != id {
            return Err(format!(
                "the index points node {id} to the record of node {found}"
            ));
        }
        Ok(node)
    }

    /// Number of nodes in the file.
    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    fn read_at(&mut self, offset: u64, length: usize) -> Result<Vec<u8>, String> {
        let mut bytes = vec![0; length];
        self.reader
            .seek(SeekFrom::Start(offset))
            .map_err(|e| e.to_string())?;
        self.reader
            .read_exact(&mut bytes)
            .map_err(|e| format!("the file ends early: {e}"))?;
        Ok(bytes)
    }

    /// The node with this id: its place in the tree and, if the file has
    /// them, the numbers it holds (`qf.b(int)` twice: the tree record and
    /// the data record). Node 0 is the root; children are ids, `None` for
    /// one the file leaves out.
    pub fn node(&mut self, id: usize) -> Result<SavedNode, String> {
        self.read_node(id, true)
    }

    /// [`Viewer::node`] without the numbers: its place in the tree only (`data` is `None`),
    /// one read less. A file with the older index reads the numbers anyway.
    pub fn tree_node(&mut self, id: usize) -> Result<SavedNode, String> {
        self.read_node(id, false)
    }

    fn read_node(&mut self, id: usize, with_data: bool) -> Result<SavedNode, String> {
        let mut node = self.stored_node(id, with_data)?;
        theta_save::set_grain(std::slice::from_mut(&mut node), theta_save::grain_of(&self.settings)?);
        Ok(node)
    }

    /// The node as the file has it: its actions do not know the hand's grain.
    fn stored_node(&mut self, id: usize, with_data: bool) -> Result<SavedNode, String> {
        if id >= self.count {
            return Err(format!("the file has {} nodes, no node {id}", self.count));
        }
        if let Some(index) = &mut self.native {
            return index.node(&mut self.reader, id, with_data).map_err(String::from);
        }
        if self.legacy {
            return self.legacy_node(id);
        }
        let entry = self.read_at(self.index + 24 * id as u64, 24)?;
        let long = |at: usize| u64::from_le_bytes(entry[at..at + 8].try_into().unwrap());
        let int = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        let (tree_at, tree_len, data_at, data_len) = (long(0), int(8), long(12), int(20));
        let tree = self.read_at(self.tree + tree_at, tree_len)?;
        let data = if data_len == 0 || !with_data {
            Vec::new()
        } else {
            self.read_at(self.data + data_at, data_len)?
        };
        let (found, node) = node_from_records(&tree, &data)?;
        if found != id {
            return Err(format!(
                "the index points node {id} to the record of node {found}"
            ));
        }
        Ok(node)
    }
}
