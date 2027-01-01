//! FGS's values of the next hands in a `.theta` file (`next_hands` of its words, docs/reference/theta-format.md): a zstd frame of its own behind the
//! chunks. A Theta that does not know the name opens the file all the same and works the values out.
//!
//! The frame: per hand 64-bit little-endian words: the number of players, 1 where nobody posts the small blind, the number of words of the bounties; the
//! stacks (i64); the bounties (f64); the values (f64). As byte planes: every first byte of the words, then every second, ...

use theta_runtime::error::Error;
use serde_json::Value;
use std::io::{Read, Seek};
use std::sync::Arc;
use theta_preflop::abstraction::sha256::Sha256;
use theta_preflop::betting::HandSetup;
use theta_preflop::fgs::known::{differences, worked_out_from, Known, Next};
use theta_preflop::nash::EquityModel;
use theta_runtime::stored;

/// The name in the file's words.
pub const KEY: &str = "next_hands";
/// As it was read: the values, or why they cannot be.
pub type Kept = Option<Result<Arc<Known>, Error>>;

/// Where the values lie in the file, and what they were worked out from.
#[derive(serde::Serialize, serde::Deserialize)]
struct Words {
    at: u64,
    length: u64,
    unpacked: u64,
    hands: u64,
    sha256: String,
    worked_out_from: Value,
}

/// Of what the values were worked out from and of the values: neither fits another's.
fn sum(from: &Value, raw: &[u8]) -> String {
    let mut sum = Sha256::new();
    sum.update(from.to_string().as_bytes());
    sum.update(raw);
    sum.finish_hex()
}

/// The frame and the words that say where it lies (`at`). None: more than a frame takes; the file is then one without them.
pub(crate) fn packed(known: &Known, at: u64) -> Result<Option<(Vec<u8>, Value)>, Error> {
    let mut words: Vec<u64> = vec![];
    for h in &known.hands {
        words.extend([h.stacks.len() as u64, u64::from(h.skip_sb), h.bounty.len() as u64]);
        words.extend(h.stacks.iter().map(|&s| s as u64));
        words.extend(&h.bounty);
        words.extend(h.values.iter().map(|v| v.to_bits()));
    }
    let raw: Vec<u8> = (0..8).flat_map(|b| words.iter().map(move |w| w.to_le_bytes()[b])).collect();
    if raw.len() as u64 > stored::CHUNK_MAX {
        return Ok(None);
    }
    let stored = stored::pack(&raw, 9)?;
    let words = Words { at, length: stored.len() as u64, unpacked: raw.len() as u64, hands: known.hands.len() as u64, sha256: sum(&known.from, &raw), worked_out_from: known.from.clone() };
    Ok(Some((stored, serde_json::to_value(words)?)))
}

/// FGS's values of the next hands the file holds, where they are this hand's; else what is said of them, and they are worked out again.
pub fn of_the_hand(save: &crate::Save, setup: &HandSetup, model: &EquityModel) -> (Option<Arc<Known>>, Vec<String>) {
    let why = match &save.next_hands {
        None => return (None, Vec::new()),
        Some(Ok(known)) => match worked_out_from(setup, model) {
            Some(here) if here == known.from => return (Some(known.clone()), Vec::new()),
            Some(here) => format!("belong to another setup or way of working them out (another {})", differences(&here, &known.from).join(", ")),
            None => "belong to another hand: this one is not valued by FGS".into(),
        },
        Some(Err(why)) => format!("cannot be read ({why})"),
    };
    (None, vec![format!("The values of the next hands (FGS) in the file {why}. They were not used, but worked out again.")])
}

pub(crate) fn read<R: Read + Seek>(words: &Value, reader: &mut R) -> Kept {
    (!words.is_null()).then(|| parse(words, reader).map(Arc::new))
}

fn parse<R: Read + Seek>(words: &Value, reader: &mut R) -> Result<Known, Error> {
    let (Words { at, length, unpacked, hands, sha256, worked_out_from: from }, _) = theta_runtime::words::read(words)?;
    // (Unpacked, as words and as lists.)
    stored::fits(unpacked.saturating_mul(4), "")?;
    let stored = stored::read_at(reader, at, length).map_err(|_| "they end early")?;
    let raw = stored::unpack(&stored, unpacked, stored::CHUNK_MAX)?;
    if sha256 != sum(&from, &raw) {
        return Err("they are damaged: another checksum".into());
    }
    let n = raw.len() / 8;
    let all: Vec<u64> = (0..n).map(|i| u64::from_le_bytes(std::array::from_fn(|b| raw[b * n + i]))).collect();
    let mut rest = &all[..];
    let mut take = |n: u64| -> Result<&[u64], Error> {
        let (head, tail) = usize::try_from(n).ok().and_then(|n| rest.split_at_checked(n)).ok_or("they end early")?;
        rest = tail;
        Ok(head)
    };
    let mut out = vec![];
    for _ in 0..hands {
        let &[players, dead, bounties] = take(3)? else { return Err("they end early".into()) };
        let stacks = take(players)?.iter().map(|&s| s as i64).collect();
        let bounty = take(bounties)?.to_vec();
        let values: Vec<f64> = take(players)?.iter().map(|&v| f64::from_bits(v)).collect();
        if !(2..=10).contains(&players) || dead > 1 || values.iter().any(|v| !v.is_finite() || *v < 0.0) {
            return Err("they are no values of hands".into());
        }
        out.push(Next { stacks, skip_sb: dead == 1, bounty, values });
    }
    if !rest.is_empty() || raw.len() % 8 != 0 {
        return Err("more of them than the file says".into());
    }
    Ok(Known { from, hands: out })
}
