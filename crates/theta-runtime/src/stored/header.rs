//! The first bytes of every `.theta` file, and the user's own remarks, which can be changed without touching anything else.
//!
//! ```text
//! 0  magic "THETASAV" | 8 version u16 | 10 kind u16 | 12 length of the summary u32
//! 16 directory (a report: its document) offset u64 | 24 length u64
//! 32 remarks offset u64 | 40 length u32 (0: none)
//! 44 zeros | 60 CRC-32 of bytes 0 to 59 and the summary, u32
//! 64 the summary (JSON)
//! ```
//!
//! Little-endian. The zeros are for what comes: a reader that finds anything else there does not know the file. Every zstd frame has its own checksum.

use super::{read_at, unpack, SUMMARY_MAX};
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom, Write};

pub const MAGIC: &[u8; 8] = b"THETASAV";
/// The container of every kind of file. It changes only when the header, the directory or the chunks do; what a file holds is said by names inside.
pub const VERSION: u16 = 3;
pub const LEN: usize = 64;
pub const PREFLOP: u16 = 0;
pub const TWO_PLAYERS: u16 = 1;
pub const MULTIWAY: u16 = 2;
pub const REPORT: u16 = 3;
/// The most remarks take, unpacked.
const REMARKS_MAX: u64 = 4 << 20;

/// What the user wrote to a file: a text and tags. No part of the game, its fingerprint or its answers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Remarks {
    pub text: String,
    pub tags: Vec<String>,
    /// What the user knows of the tournament: `name`, `buy_in` (`amount`, `currency`), `entries`, each as typed or null; null: none. No answer depends on it.
    pub tournament: Value,
    /// What a newer Theta keeps there: written back as it is.
    pub others: serde_json::Map<String, Value>,
}

impl Remarks {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.tags.is_empty() && self.tournament.is_null() && self.others.is_empty()
    }

    fn pack(&self) -> Result<Vec<u8>, String> {
        if self.is_empty() {
            return Ok(vec![]);
        }
        let mut v = json!({"text": self.text, "tags": self.tags, "tournament": self.tournament});
        v.as_object_mut().unwrap().extend(self.others.clone());
        let v = serde_json::to_vec(&v).map_err(|e| e.to_string())?;
        if v.len() as u64 > REMARKS_MAX {
            return Err("the notes are too long to save (4 MB at most)".into());
        }
        super::pack(&v, 9)
    }

    fn unpack(frame: &[u8]) -> Option<Remarks> {
        let size = zstd::zstd_safe::get_frame_content_size(frame).ok()??;
        let mut v: serde_json::Map<String, Value> = serde_json::from_slice(&unpack(frame, size, REMARKS_MAX).ok()?).ok()?;
        let tags = v["tags"].as_array()?.iter().map(|t| t.as_str().map(String::from)).collect::<Option<_>>()?;
        let text = v["text"].as_str()?.into();
        let tournament = v.remove("tournament").unwrap_or_default();
        ["text", "tags"].iter().for_each(|k| drop(v.remove(*k)));
        Some(Remarks { text, tags, tournament, others: v })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub kind: u16,
    pub summary: u32,
    /// Offset and length of the directory; of a report's document.
    pub directory: (u64, u64),
    remarks: (u64, u32),
}

fn damaged(why: &str) -> String {
    crate::fault::said::file_unreadable("This file").text(why)
}

impl Header {
    fn bytes(&self, summary: &[u8]) -> [u8; LEN] {
        let mut b = [0; LEN];
        b[..8].copy_from_slice(MAGIC);
        b[8..10].copy_from_slice(&VERSION.to_le_bytes());
        b[10..12].copy_from_slice(&self.kind.to_le_bytes());
        b[12..16].copy_from_slice(&self.summary.to_le_bytes());
        b[16..24].copy_from_slice(&self.directory.0.to_le_bytes());
        b[24..32].copy_from_slice(&self.directory.1.to_le_bytes());
        b[32..40].copy_from_slice(&self.remarks.0.to_le_bytes());
        b[40..44].copy_from_slice(&self.remarks.1.to_le_bytes());
        let sum = checksum(&b, summary);
        b[60..].copy_from_slice(&sum.to_le_bytes());
        b
    }

    /// The header and the summary behind it, both whole.
    pub fn read<R: Read + Seek>(r: &mut R) -> Result<(Header, Vec<u8>), String> {
        let early = |e: std::io::Error| damaged(&format!("the file ends early: {e}"));
        let start = read_at(r, 0, 12).map_err(early)?;
        if &start[..8] != MAGIC {
            return Err(damaged("not a .theta file"));
        }
        match u16::from_le_bytes([start[8], start[9]]) {
            VERSION => {}
            // (A flipped bit in the version is damage, not another day's file: with ours in its place the checksum fits.)
            _ if with_our_version(r) => return Err(damaged("the start of the file is damaged (its version)")),
            v if v > VERSION => return Err(crate::fault::said::file_version(Some(true)).text(format!("a .theta file of a newer version ({v}; this Theta reads version {VERSION}): update Theta"))),
            _ => return Err(crate::fault::said::file_version(Some(false)).text("saved by a Theta from before the first release: solve the spot again")),
        }
        let b = read_at(r, 0, LEN as u64).map_err(early)?;
        let word = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let short = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        let h = Header { kind: u16::from_le_bytes([b[10], b[11]]), summary: short(12), directory: (word(16), word(24)), remarks: (word(32), short(40)) };
        if u64::from(h.summary) > SUMMARY_MAX {
            return Err(damaged("the file's summary is damaged"));
        }
        let summary = read_at(r, LEN as u64, h.summary.into()).map_err(early)?;
        if short(60) != checksum(&b, &summary) {
            return Err(damaged("the start of the file is damaged (its checksum does not fit)"));
        }
        if b[44..60].iter().any(|x| *x != 0) {
            return Err(crate::fault::said::file_version(Some(true)).text("the file has something this Theta does not know: update Theta"));
        }
        Ok((h, summary))
    }

    /// Refuses a file of another kind than `want`, with what it is and where it opens.
    pub fn expect(&self, want: u16) -> Result<(), String> {
        let name = |k: u16| match k {
            PREFLOP => Some(("a hand solved from preflop", Some("Preflop"))),
            TWO_PLAYERS => Some(("a postflop spot with two players", Some("Postflop"))),
            MULTIWAY => Some(("a pot with three or more players", Some("3-way"))),
            REPORT => Some(("a report", Some("Postflop"))),
            _ => None,
        };
        if self.kind == want {
            return Ok(());
        }
        let Some((what, page)) = name(self.kind) else {
            return Err(crate::fault::said::file_version(Some(true)).text("a kind of file this Theta does not know: update Theta"));
        };
        Err(crate::fault::said::file_kind(what, page).text(format!("a .theta file of {what}, not of {}", name(want).map_or("this kind", |n| n.0))))
    }

    /// The user's remarks. Damaged ones do not close the file: none, and why.
    pub fn remarks<R: Read + Seek>(&self, r: &mut R) -> Result<Remarks, String> {
        if self.remarks.1 == 0 {
            return Ok(Remarks::default());
        }
        let frame = (u64::from(self.remarks.1) <= REMARKS_MAX).then(|| read_at(r, self.remarks.0, self.remarks.1.into()).ok()).flatten();
        frame.and_then(|f| Remarks::unpack(&f)).ok_or_else(|| damaged("the notes in the file are damaged and cannot be read; the solve is not touched by it"))
    }
}

/// Whether the file's checksum is that of the same bytes with [`VERSION`] as their version.
fn with_our_version<R: Read + Seek>(r: &mut R) -> bool {
    let Ok(mut b) = read_at(r, 0, LEN as u64) else { return false };
    b[8..10].copy_from_slice(&VERSION.to_le_bytes());
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    u64::from(word(12)) <= SUMMARY_MAX && read_at(r, LEN as u64, word(12).into()).is_ok_and(|s| checksum(&b, &s) == word(60))
}

fn checksum(header: &[u8], summary: &[u8]) -> u32 {
    let mut h = crc32fast::Hasher::new();
    h.update(&header[..60]);
    h.update(summary);
    h.finalize()
}

/// Leaves the room for the header and writes the summary: what every file begins with. The place behind it.
pub fn begin<W: Write>(w: &mut W, summary: &[u8]) -> Result<u64, String> {
    w.write_all(&[0; LEN]).and_then(|()| w.write_all(summary)).map_err(|e| e.to_string())?;
    Ok((LEN + summary.len()) as u64)
}

/// Ends a file begun with [`begin`]: its directory (a report's document) at `offset`, the remarks, and the header last.
pub fn end<W: Write + Seek>(w: &mut W, kind: u16, summary: &[u8], offset: u64, directory: &[u8], remarks: &Remarks) -> Result<(), String> {
    if summary.len() as u64 > SUMMARY_MAX {
        return Err("the summary of this file would be longer than a reader takes (1 MB): shorten the notes on its line and positions".into());
    }
    let remarks = remarks.pack()?;
    let length = directory.len() as u64;
    let h = Header { kind, summary: u32::try_from(summary.len()).map_err(|e| e.to_string())?, directory: (offset, length), remarks: (offset + length, remarks.len() as u32) };
    let io = |e: std::io::Error| e.to_string();
    w.write_all(directory).map_err(io)?;
    w.write_all(&remarks).map_err(io)?;
    w.seek(SeekFrom::Start(0)).map_err(io)?;
    w.write_all(&h.bytes(summary)).map_err(io)?;
    w.flush().map_err(io)
}

/// Puts other remarks into the file at `path`. They are added at its end and on the disk before the header, one write of 64 bytes, points at them: a
/// change that fails on the way leaves the file as it was. No number is read or moved.
pub fn set_remarks(path: impl AsRef<std::path::Path>, remarks: &Remarks) -> Result<(), String> {
    let path = path.as_ref();
    let named = |e: std::io::Error| crate::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display()));
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(named)?;
    let (mut h, summary) = Header::read(&mut f).map_err(|e| format!("{}: {e}", path.display()))?;
    let packed = remarks.pack()?;
    h.remarks = (f.seek(SeekFrom::End(0)).map_err(named)?, packed.len() as u32);
    f.write_all(&packed).and_then(|()| f.sync_data()).map_err(named)?;
    f.seek(SeekFrom::Start(0)).map_err(named)?;
    f.write_all(&h.bytes(&summary)).and_then(|()| f.sync_data()).map_err(named)
}

/// The checksum of a file whose header or summary a test has changed, made to fit again.
pub fn seal(file: &mut [u8]) {
    let n = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
    let Some(summary) = file.get(LEN..LEN.saturating_add(n)) else { return };
    let sum = checksum(file, summary);
    file[60..64].copy_from_slice(&sum.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(remarks: &Remarks) -> Vec<u8> {
        let mut w = std::io::Cursor::new(vec![]);
        let at = begin(&mut w, b"{\"kind\": 1}").unwrap();
        w.write_all(b"numbers").unwrap();
        end(&mut w, TWO_PLAYERS, b"{\"kind\": 1}", at + 7, b"directory", remarks).unwrap();
        w.into_inner()
    }

    #[test]
    fn remarks_change_and_nothing_else_does() {
        let dir = crate::tempdir::TempDir::new("remarks");
        let path = dir.join("a.theta");
        let first = Remarks { text: "BTN 3-bet, river overbluffed\nü ♠".into(), tags: vec!["leak".into(), "3bp".into()], ..Default::default() };
        std::fs::write(&path, file(&first)).unwrap();
        let read = || {
            let mut f = std::fs::File::open(&path).unwrap();
            let (h, s) = Header::read(&mut f).unwrap();
            (h.remarks(&mut f).unwrap(), h.kind, h.directory, s)
        };
        assert_eq!(read(), (first, TWO_PLAYERS, (64 + 11 + 7, 9), b"{\"kind\": 1}".to_vec()));
        let before = std::fs::read(&path).unwrap();
        for new in [
            Remarks { text: "other".into(), ..Default::default() },
            Remarks::default(),
            Remarks { tags: vec!["x".into()], ..Default::default() },
            // The tournament, and what only a newer Theta knows (notes on a decision, say).
            Remarks {
                tournament: json!({"name": "Main Event", "buy_in": {"amount": 215, "currency": "$"}, "entries": 1204}),
                others: json!({"by_line": {"x-b30-c": "too thin"}}).as_object().cloned().unwrap(),
                ..Default::default()
            },
        ] {
            set_remarks(&path, &new).unwrap();
            assert_eq!(read(), (new, TWO_PLAYERS, (64 + 11 + 7, 9), b"{\"kind\": 1}".to_vec()));
        }
        let after = std::fs::read(&path).unwrap();
        assert_eq!(after[64..before.len()], before[64..], "what was there is where it was");
        // Stopped after the new remarks were added and before the header was written: the old ones.
        std::fs::write(&path, [&before[..], b"half of the new"].concat()).unwrap();
        assert_eq!(read().0.tags.len(), 2);
        // Damaged remarks close nothing.
        let mut b = before.clone();
        let n = b.len();
        b[n - 3] ^= 1;
        std::fs::write(&path, &b).unwrap();
        let mut f = std::fs::File::open(&path).unwrap();
        assert!(Header::read(&mut f).unwrap().0.remarks(&mut f).unwrap_err().contains("not touched"));
    }

    #[test]
    fn a_header_that_does_not_fit_is_refused_by_what_is_wrong() {
        let good = file(&Remarks::default());
        let read = |b: &[u8]| Header::read(&mut std::io::Cursor::new(b)).map(|h| h.0);
        assert!(read(&good).is_ok());
        for at in (12..LEN).chain(LEN..LEN + 11) {
            let mut b = good.clone();
            b[at] ^= 4;
            // (A longer summary than there is ends early.)
            assert!(["damaged", "ends early"].iter().any(|w| read(&b).unwrap_err().contains(w)), "byte {at}");
        }
        let changed = |at: usize, to: u8| {
            let mut b = good.clone();
            b[at] = to;
            seal(&mut b);
            read(&b).unwrap_err()
        };
        assert!(changed(8, 1).contains("before the first release") && changed(8, 2).contains("solve the spot again"));
        assert!(changed(8, 4).contains("update Theta") && changed(50, 1).contains("update Theta"));
        assert!(read(&good[..40]).is_err() && read(b"THETASAV").is_err() && read(b"PK").is_err());
    }
}
