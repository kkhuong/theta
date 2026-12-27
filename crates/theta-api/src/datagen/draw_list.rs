//! `list-v1`: spots from a file, one per line, such as real situations met in play. The recipe pins the file's SHA-256, its
//! length and whether its records may be public; the file itself is not in the repository. It is looked for as
//! `<sha256>.jsonl` in the folder THETA_DATAGEN_LISTS. A machine without it can still read the records made from it: every
//! check but the redraw runs.
//!
//! A line: `{"board": "Ks7d2c", "pot_bb": 6.5, "players": [{"seat": "BB", "behind_bb": 20, "range": "22+,A2s+"}, ...], "table":
//! {...}, "folded": [{"seat": "SB", "range": "72o,..."}], "payoff": {...}, "rake": null}`: a drawn spot's fields ([`super::drawn`]), with ranges as
//! text; the blinds, the ante and who pays it are among them. No names, hand numbers or dates: the reader refuses any other field.

use super::arrays;
use super::drawn::{DrawInfo, Drawn, Folded, Payoff, Rake, Table, COMBO1326};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Numbers in a block (blocks.json's `block_size`, which never changes: it decides which number is which spot).
pub const BLOCK_SIZE: u64 = 1 << 24;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListDraw {
    pub version: String,
    pub file_sha256: String,
    /// Spots in the file.
    pub count: u64,
    /// The only block whose numbers are these spots: line `i` is the block's first number + `i`. In a second block the same
    /// situations would be there again under other numbers, and a copy could be trained on and tested on.
    pub block: u64,
    /// "public" or "private".
    pub visibility: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Situation {
    board: String,
    pot_bb: f64,
    players: Vec<Seated>,
    table: Table,
    #[serde(default)]
    folded: Vec<FoldedText>,
    payoff: Payoff,
    #[serde(default)]
    rake: Option<Rake>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seated {
    seat: String,
    behind_bb: f64,
    range: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FoldedText {
    seat: String,
    range: String,
}

fn weights(text: &str) -> Result<Vec<u16>, String> {
    Ok(theta_postflop::range::Range::parse(text)?.0.iter().map(|&w| (w as f64 * 10_000.0).round() as u16).collect())
}

/// Class weights of a folded range: the mean of a class's combos (what is folded does not depend on suits).
fn classes(text: &str) -> Result<Vec<u16>, String> {
    let w = weights(text)?;
    let t = theta_preflop::hands::combos();
    Ok(t.class_combos.iter().map(|c| (c.iter().map(|&k| w[k as usize] as u64).sum::<u64>() / c.len() as u64) as u16).collect())
}

impl ListDraw {
    pub fn check(&self) -> Result<(), String> {
        if self.version != "list-v1" || self.count == 0 || self.count > BLOCK_SIZE || self.block > u32::MAX as u64 || self.file_sha256.len() != 64 || !["public", "private"].contains(&self.visibility.as_str()) {
            return Err("list-v1: file_sha256 (64 hex digits), count from 1 to a block's size, the block that holds them, visibility public or private".into());
        }
        Ok(())
    }

    /// The line of number `n` (None: another block's number, or past the end).
    pub fn index(&self, n: u64) -> Option<u64> {
        n.checked_sub(self.block * BLOCK_SIZE).filter(|&i| i < self.count)
    }

    /// The file's spots, read once.
    pub fn spots(&self) -> Result<Arc<Vec<Situation>>, String> {
        static READ: Mutex<Option<HashMap<String, Arc<Vec<Situation>>>>> = Mutex::new(None);
        let mut read = READ.lock().unwrap();
        let read = read.get_or_insert_with(HashMap::new);
        if let Some(s) = read.get(&self.file_sha256) {
            return Ok(s.clone());
        }
        let dir = std::env::var("THETA_DATAGEN_LISTS").map_err(|_| "the list of spots is not here (THETA_DATAGEN_LISTS names its folder)")?;
        let path = std::path::Path::new(&dir).join(format!("{}.jsonl", self.file_sha256));
        let bytes = std::fs::read(&path).map_err(|e| format!("the list of spots {}: {e}", path.display()))?;
        if super::mixes::sha256_hex(&bytes) != self.file_sha256 {
            return Err(format!("{}: not the file the recipe pins", path.display()));
        }
        let text = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let list = text
            .lines()
            .enumerate()
            .map(|(i, l)| serde_json::from_str(l).map_err(|e| format!("{} line {}: {e}", path.display(), i + 1)))
            .collect::<Result<Vec<Situation>, String>>()?;
        if list.len() as u64 != self.count {
            return Err(format!("{}: {} spots, the recipe says {}", path.display(), list.len(), self.count));
        }
        // The same situation twice would be a copy that training and test could share.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (i, l) in text.lines().enumerate() {
            let v = serde_json::from_str(l).map_err(|e| format!("{} line {}: {e}", path.display(), i + 1))?;
            if let Some(first) = seen.insert(super::mixes::canonical_json(&v), i + 1) {
                return Err(format!("{}: line {} is line {first} again", path.display(), i + 1));
            }
        }
        let list = Arc::new(list);
        read.insert(self.file_sha256.clone(), list.clone());
        Ok(list)
    }

    pub fn drawn(&self, n: u64) -> Result<Drawn, String> {
        let line = self.index(n).ok_or_else(|| format!("number {n} is not of this list: {} spots in block {}", self.count, self.block))?;
        let spots = self.spots()?;
        let s = &spots[line as usize];
        Ok(Drawn {
            board: s.board.clone(),
            canonical_board: None,
            suit_perm: None,
            players: s.players.iter().map(|p| Ok((p.seat.clone(), p.behind_bb, weights(&p.range)?))).collect::<Result<_, String>>()?,
            pot_bb: s.pot_bb,
            table: s.table.clone(),
            folded: s.folded.iter().map(|f| Ok(Folded { seat: f.seat.clone(), range: arrays::u16s(&classes(&f.range)?) })).collect::<Result<_, String>>()?,
            range_format: COMBO1326.into(),
            payoff: s.payoff.clone(),
            rake: s.rake.clone(),
            draw: DrawInfo { version: self.version.clone(), flop_index: None, flop_weight: None, flop_total: None, spr_centi: None, provenance: serde_json::json!({"line": line}) },
            context: None,
        })
    }
}
