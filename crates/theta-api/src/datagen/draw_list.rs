//! `list-v1`: spots from a file, one per line, such as real situations met in play. The recipe pins the file's SHA-256, its
//! length and whether its records may be public; the file itself is not in the repository. It is looked for as
//! `<sha256>.jsonl` in the folder THETA_DATAGEN_LISTS. A machine without it can still read the records made from it: every
//! check but the redraw runs.
//!
//! A line: `{"board": "Ks7d2c", "pot_bb": 6.5, "players": [{"seat": "BB", "behind_bb": 20, "range": "22+,A2s+"}, ...], "table":
//! {...}, "folded": [{"seat": "SB", "range": "72o,..."}], "payoff": {...}, "rake": null}`: a drawn spot's fields ([`super::drawn`]), with ranges as
//! text; the blinds, the ante and who pays it are among them. No names, hand numbers or dates: the reader refuses any other field.

use theta_runtime::err;
use theta_runtime::error::{Context, Error};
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

fn weights(text: &str) -> Result<Vec<u16>, Error> {
    Ok(theta_postflop::range::Range::parse(text)?.0.iter().map(|&w| (w as f64 * 10_000.0).round() as u16).collect())
}

/// Class weights of a folded range: the mean of a class's combos (what is folded does not depend on suits).
fn classes(text: &str) -> Result<Vec<u16>, Error> {
    let w = weights(text)?;
    let t = theta_preflop::hands::combos();
    Ok(t.class_combos.iter().map(|c| (c.iter().map(|&k| w[k as usize] as u64).sum::<u64>() / c.len() as u64) as u16).collect())
}

/// The game of a spot, as a hash: the same for two lines that are the same situation, however they are written. Numbers are read as
/// numbers, ranges as weights per hand (hands the board blocks left out), a field that is null as one left out, folded players in
/// any order; the board's cards in any order (all are dealt when the spot starts); suits swapped throughout are the same; names of
/// seats and the number of seats are labels. The order of the players counts. Two players in chips play for the smaller stack.
fn situation(d: &Drawn) -> Result<String, Error> {
    use serde_json::{json, Value};
    fn plain(v: Value) -> Value {
        match v {
            Value::Number(n) => json!(n.as_f64().unwrap_or(f64::NAN) + 0.0),
            Value::Array(a) => a.into_iter().map(plain).collect(),
            Value::Object(m) => Value::Object(m.into_iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k, plain(v))).collect()),
            v => v,
        }
    }
    let board = arrays::board_cards(&d.board)?;
    let turned = |p: &[u8; 4], c: u8| (c / 4) * 4 + p[(c % 4) as usize];
    // Of the 24 ways to name the suits, the one whose board and then whose ranges come first.
    let perms = super::draw::suit_perms();
    let boards: Vec<Vec<u8>> = perms
        .iter()
        .map(|p| {
            let mut b: Vec<u8> = board.iter().map(|&c| turned(p, c)).collect();
            b.sort_unstable();
            b
        })
        .collect();
    let first = boards.iter().min().expect("24 ways");
    let ranges = perms
        .iter()
        .zip(&boards)
        .filter(|(_, b)| *b == first)
        .map(|(p, b)| {
            let mut out = vec![vec![0u16; 1326]; d.players.len()];
            for x in 0..52u8 {
                for y in 0..x {
                    let (tx, ty) = (turned(p, x), turned(p, y));
                    if !b.contains(&tx) && !b.contains(&ty) {
                        let (from, to) = (theta_postflop::cards::combo_index(x, y), theta_postflop::cards::combo_index(tx, ty));
                        out.iter_mut().zip(&d.players).for_each(|(o, q)| o[to] = q.2[from]);
                    }
                }
            }
            out
        })
        .min()
        .expect("one of the 24");
    let chips = d.payoff.kind == "chip";
    let mut behind: Vec<f64> = d.players.iter().map(|p| p.1).collect();
    if chips && behind.len() == 2 {
        behind = vec![behind[0].min(behind[1]); 2];
    }
    let mut folded: Vec<&str> = d.folded.iter().map(|f| f.range.as_str()).collect();
    folded.sort_unstable();
    let mut table = serde_json::to_value(&d.table)?;
    let t = table.as_object_mut().expect("a table");
    t.remove("seats");
    if chips {
        ["stacks_bb", "places", "moving_button"].iter().for_each(|k| drop(t.remove(*k)));
    }
    let all = plain(json!({"board": first, "ranges": ranges, "behind": behind, "pot": d.pot_bb, "folded": folded, "table": table, "payoff": d.payoff, "rake": d.rake}));
    Ok(super::mixes::sha256_hex(super::mixes::canonical_json(&all).as_bytes()))
}

impl ListDraw {
    pub fn check(&self) -> Result<(), Error> {
        if self.version != "list-v1" || self.count == 0 || self.count > BLOCK_SIZE || self.block > u32::MAX as u64 || self.file_sha256.len() != 64 || !["public", "private"].contains(&self.visibility.as_str()) {
            return Err(err!("list-v1: file_sha256 (64 hex digits), count from 1 to a block's size, the block that holds them, visibility public or private"));
        }
        Ok(())
    }

    /// The line of number `n` (None: another block's number, or past the end).
    pub fn index(&self, n: u64) -> Option<u64> {
        n.checked_sub(self.block * BLOCK_SIZE).filter(|&i| i < self.count)
    }

    /// The file's spots, read once.
    pub fn spots(&self) -> Result<Arc<Vec<Situation>>, Error> {
        static READ: Mutex<Option<HashMap<String, Arc<Vec<Situation>>>>> = Mutex::new(None);
        let mut read = READ.lock().unwrap();
        let read = read.get_or_insert_with(HashMap::new);
        if let Some(s) = read.get(&self.file_sha256) {
            return Ok(s.clone());
        }
        let dir = theta_runtime::environment::DATAGEN_LISTS.get().ok_or_else(|| err!("the list of spots is not here (THETA_DATAGEN_LISTS names its folder)"))?;
        let path = dir.join(format!("{}.jsonl", self.file_sha256));
        let bytes = std::fs::read(&path).context(path.display()).map_err(|why| why.reworded(|why| format!("the list of spots {why}")))?;
        if super::mixes::sha256_hex(&bytes) != self.file_sha256 {
            return Err(err!("{}: not the file the recipe pins", path.display()));
        }
        let text = String::from_utf8(bytes).map_err(Error::from_cause).context(path.display())?;
        let list = text
            .lines()
            .enumerate()
            .map(|(at, line)| serde_json::from_str(line).context(format_args!("{} line {}", path.display(), at + 1)))
            .collect::<Result<Vec<Situation>, Error>>()?;
        if list.len() as u64 != self.count {
            return Err(err!("{}: {} spots, the recipe says {}", path.display(), list.len(), self.count));
        }
        // Every line is a spot (a bad one is found now, not after days), and none is there twice: a copy could be trained on
        // and tested on.
        let mut seen: HashMap<String, usize> = HashMap::new();
        for (i, s) in list.iter().enumerate() {
            let same = self.of(s, i as u64).and_then(|d| d.check().and_then(|_| situation(&d))).context(format_args!("{} line {}", path.display(), i + 1))?;
            if let Some(first) = seen.insert(same, i + 1) {
                return Err(err!("{}: line {} is the situation of line {first} again", path.display(), i + 1));
            }
        }
        let list = Arc::new(list);
        read.insert(self.file_sha256.clone(), list.clone());
        Ok(list)
    }

    pub fn drawn(&self, n: u64) -> Result<Drawn, Error> {
        let line = self.index(n).ok_or_else(|| err!("number {n} is not of this list: {} spots in block {}", self.count, self.block))?;
        let spots = self.spots()?;
        self.of(&spots[line as usize], line)
    }

    /// A line as a drawn spot.
    fn of(&self, s: &Situation, line: u64) -> Result<Drawn, Error> {
        Ok(Drawn {
            board: s.board.clone(),
            canonical_board: None,
            suit_perm: None,
            players: s.players.iter().map(|p| Ok((p.seat.clone(), p.behind_bb, weights(&p.range)?))).collect::<Result<_, Error>>()?,
            pot_bb: s.pot_bb,
            table: s.table.clone(),
            folded: s.folded.iter().map(|f| Ok(Folded { seat: f.seat.clone(), range: arrays::u16s(&classes(&f.range)?) })).collect::<Result<_, Error>>()?,
            range_format: COMBO1326.into(),
            payoff: s.payoff.clone(),
            rake: s.rake.clone(),
            draw: DrawInfo { version: self.version.clone(), flop_index: None, flop_weight: None, flop_total: None, spr_centi: None, provenance: serde_json::json!({"line": line}) },
            context: None,
        })
    }
}
