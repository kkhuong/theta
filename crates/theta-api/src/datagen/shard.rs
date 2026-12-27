//! Shards: records batched into zstd-compressed JSON lines under
//! `data/<net>/<pot_players>p/<payoff>/mix-<m>/block-<b>/slot-<k>/of<S>-<first>-<last>-<count>.jsonl.zst` (the
//! first three folders are the mix's tags, so a person browsing the dataset sees what kind of data it is). The name
//! says which numbers it covers: every number of slot k of S from `first` to `last` (reserved numbers have no
//! record), so a worker lists the names to know what is done without downloading anything.
//!
//! Every shard starts with a header in a zstd skippable frame (what the shard is: kind, mix, its sha256 and tags,
//! block, slot, numbers). Standard zstd readers skip it, so the records read as plain JSON lines anywhere;
//! [`read_header`] reads it.

use std::io::{BufRead, Read, Write};
use std::path::Path;

/// What a shard's name says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShardName {
    /// The kind folders, `<net>/<pot_players>p/<payoff>` (the mix's `Tags::path`).
    pub kind: String,
    pub mix: u32,
    pub block: u64,
    pub slot: u64,
    pub of: u64,
    pub first: u64,
    pub last: u64,
    pub count: u64,
}

impl ShardName {
    pub fn dir(kind: &str, mix: u32, block: u64, slot: u64) -> String {
        format!("data/{kind}/mix-{mix}/block-{block}/slot-{slot}")
    }

    /// The path in the dataset.
    pub fn path(&self) -> String {
        format!("{}/{}", Self::dir(&self.kind, self.mix, self.block, self.slot), self.file())
    }

    pub fn file(&self) -> String {
        format!("of{}-{:010}-{:010}-{}.jsonl.zst", self.of, self.first, self.last, self.count)
    }

    /// Parses a dataset path; None for anything else (other files are ignored, never guessed at).
    pub fn parse(path: &str) -> Option<ShardName> {
        let parts: Vec<&str> = path.split('/').collect();
        let [data, net, players, payoff, mix, block, slot, file] = parts.as_slice() else { return None };
        let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if *data != "data" || !word(net) || !word(payoff) || !players.strip_suffix('p').is_some_and(|p| p.parse::<u32>().is_ok()) {
            return None;
        }
        let kind = format!("{net}/{players}/{payoff}");
        let mix = mix.strip_prefix("mix-")?.parse().ok()?;
        let block = block.strip_prefix("block-")?.parse().ok()?;
        let slot = slot.strip_prefix("slot-")?.parse().ok()?;
        let stem = file.strip_suffix(".jsonl.zst")?.strip_prefix("of")?;
        let f: Vec<&str> = stem.split('-').collect();
        let [of, first, last, count] = f.as_slice() else { return None };
        let s = ShardName { kind, mix, block, slot, of: of.parse().ok()?, first: first.parse().ok()?, last: last.parse().ok()?, count: count.parse().ok()? };
        (s.first <= s.last && s.of > 0 && s.slot < s.of).then_some(s)
    }
}

/// The first skippable-frame magic number of zstd (0x184D2A50-0x184D2A5F are skipped by every decoder).
const SKIPPABLE: u32 = 0x184D_2A50;

/// Compresses the JSON lines file `src` into `dst`, after `header` in a skippable frame (written beside, then
/// renamed: never half a shard).
pub fn compress(src: &Path, dst: &Path, header: &serde_json::Value) -> Result<(), String> {
    let tmp = dst.with_extension("zst.tmp");
    let input = std::fs::File::open(src).map_err(|e| format!("{}: {e}", src.display()))?;
    let mut out = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let h = serde_json::to_vec(header).map_err(|e| e.to_string())?;
    out.write_all(&SKIPPABLE.to_le_bytes()).and_then(|_| out.write_all(&(h.len() as u32).to_le_bytes())).and_then(|_| out.write_all(&h)).map_err(|e| e.to_string())?;
    let mut enc = zstd::Encoder::new(out, 9).map_err(|e| e.to_string())?;
    std::io::copy(&mut std::io::BufReader::new(input), &mut enc).map_err(|e| e.to_string())?;
    let f = enc.finish().map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    theta_runtime::files::replace(&tmp, dst).map_err(|e| e.to_string())
}

/// The header of a shard (None when the file does not start with one).
pub fn read_header(path: &Path) -> Result<Option<serde_json::Value>, String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut head = [0u8; 8];
    if f.read_exact(&mut head).is_err() || u32::from_le_bytes(head[..4].try_into().unwrap()) != SKIPPABLE {
        return Ok(None);
    }
    let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
    if len > 1 << 20 {
        return Err(format!("{}: a {len}-byte header", path.display()));
    }
    let mut h = vec![0u8; len];
    f.read_exact(&mut h).map_err(|e| format!("{}: header: {e}", path.display()))?;
    serde_json::from_slice(&h).map(Some).map_err(|e| format!("{}: header: {e}", path.display()))
}

/// The lines of a `.jsonl` or `.jsonl.zst` file.
pub fn read_lines(path: &Path) -> Result<Vec<String>, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let reader: Box<dyn Read> = if path.extension().is_some_and(|e| e == "zst") {
        Box::new(zstd::Decoder::new(f).map_err(|e| e.to_string())?)
    } else {
        Box::new(f)
    };
    std::io::BufReader::new(reader).lines().map(|l| l.map_err(|e| format!("{}: {e}", path.display()))).collect()
}

/// Drops a last line a stop in the middle of a write left without its newline.
pub fn drop_partial_line(path: &Path) -> std::io::Result<()> {
    let Ok(bytes) = std::fs::read(path) else { return Ok(()) };
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        return Ok(());
    }
    let keep = bytes.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
    std::fs::OpenOptions::new().write(true).open(path)?.set_len(keep as u64)
}

/// Appends one whole line and flushes it.
pub fn append_line(path: &Path, line: &str) -> std::io::Result<()> {
    // (Opened for appending alone: `drop_partial_line` cuts through a handle of its own.)
    // windows: only appended to here; `drop_partial_line` cuts through a handle opened with write
    let mut f = std::fs::File::options().create(true).append(true).open(path)?;
    f.write_all(format!("{line}\n").as_bytes())?;
    f.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip_and_odd_paths_are_ignored() {
        let s = ShardName { kind: "flop-leaf/2p/icm".into(), mix: 1, block: 2, slot: 3, of: 8, first: 33554435, last: 33554699, count: 34 };
        assert_eq!(s.path(), "data/flop-leaf/2p/icm/mix-1/block-2/slot-3/of8-0033554435-0033554699-34.jsonl.zst");
        assert_eq!(ShardName::parse(&s.path()), Some(s));
        for odd in [
            "data/flop-leaf/2p/icm/mix-1/block-2/slot-3/README.md",
            "status/1-2-3.json",
            "data/mix-1/block-2/slot-3/of8-1-2-3.jsonl.zst",
            "data/flop-leaf/2p/icm/mix-1/block-2/slot-9/of8-1-2-3.jsonl.zst",
            "data/flop-leaf/2p/icm/mix-1/block-2/slot-3/of8-5-2-3.jsonl.zst",
            "data/flop-leaf/two/icm/mix-1/block-2/slot-3/of8-1-2-3.jsonl.zst",
            "data/Flop/2p/icm/mix-1/block-2/slot-3/of8-1-2-3.jsonl.zst",
        ] {
            assert_eq!(ShardName::parse(odd), None, "{odd}");
        }
    }

    /// The header rides in a skippable frame: plain zstd reading sees only the records.
    #[test]
    fn the_header_is_skipped_by_plain_readers() {
        let dir = theta_runtime::tempdir::TempDir::new("theta-shard-test");
        let src = dir.path().join("a.jsonl");
        std::fs::write(&src, "{\"a\":1}\n{\"a\":2}\n").unwrap();
        let dst = dir.path().join("a.jsonl.zst");
        let h = serde_json::json!({"theta_shard": 1, "kind": "flop-leaf/2p/chip"});
        compress(&src, &dst, &h).unwrap();
        assert_eq!(read_header(&dst).unwrap(), Some(h));
        assert_eq!(read_lines(&dst).unwrap(), vec!["{\"a\":1}", "{\"a\":2}"]);
        let plain = zstd::decode_all(std::fs::File::open(&dst).unwrap()).unwrap();
        assert_eq!(plain, b"{\"a\":1}\n{\"a\":2}\n");
        assert_eq!(read_header(&src).unwrap(), None);
    }
}
