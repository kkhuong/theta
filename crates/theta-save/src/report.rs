//! theta's save of a postflop report (`.theta`, kind "report"): the whole report in one file, the
//! flop report first and then the turn and river reports made from it, so a report that took an
//! evening to solve is opened, never solved again.
//!
//! The report is kept as the JSON the operations return (`postflop_report`'s answer, and the turn
//! and river reports by flop), so the file follows the report as it grows new fields without a
//! format change. The container is the one of every `.theta` file, with header flag 3:
//!
//! ```text
//! header (32 bytes): magic "THETASAV" | version u16 = 1 | flags u16 = 3 | 0 u32 | body offset u64 = 32 | body length u64
//! body: one zstd frame of the document (JSON)
//! ```
//!
//! The document: `{"format": "theta-report", "version": 1, "title", "saved_at" (seconds since
//! 1970), "request" (the postflop_report arguments, or null), "flop" (the flop report), "turn"
//! ({flop: turn report}), "river" ({flop + turn: river report})}`.
//!
//! [`file_kind`] names any `.theta` file by its header flag (preflop, postflop, multiway, report),
//! for the GUI's Open and the desktop app's recent files.

use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::path::Path;

use crate::native::{MAGIC, VERSION};

/// Header flag of a report save (0: preflop hand, 1: heads-up postflop, 2: multiway).
pub const FLAG_REPORT: u16 = 3;
/// Version of the document inside.
pub const DOCUMENT_VERSION: u64 = 1;
const HEADER: usize = 32;
/// A report document is a few MB at most (1755 flops with WHY splits); more is not one of ours.
const MAX_BODY: u64 = 1 << 30;

/// The kind of a `.theta` file by its header flag: "preflop", "postflop", "multiway", "report",
/// or None when the file is not a `.theta` file (or a kind this version does not know).
pub fn file_kind(path: impl AsRef<Path>) -> Option<&'static str> {
    let mut head = [0u8; 12];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .ok()?;
    if &head[..8] != MAGIC {
        return None;
    }
    match u16::from_le_bytes([head[10], head[11]]) {
        0 => Some("preflop"),
        1 => Some("postflop"),
        2 => Some("multiway"),
        FLAG_REPORT => Some("report"),
        _ => None,
    }
}

/// The parts of a report file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    pub title: String,
    /// The `postflop_report` arguments the flop report was made with (Null when not known).
    pub request: Value,
    /// The flop report (`postflop_report`'s answer).
    pub flop: Value,
    /// Turn reports by flop (an object; empty when there are none).
    pub turn: Map<String, Value>,
    /// River reports by flop and turn (an object; empty when there are none).
    pub river: Map<String, Value>,
}

impl Report {
    /// The document as stored, with the time it is saved.
    pub fn document(&self, saved_at: u64) -> Value {
        let flop = |k: &str| self.flop.get(k).cloned().unwrap_or(Value::Null);
        json!({
            "format": "theta-report",
            "version": DOCUMENT_VERSION,
            "kind": "report",
            "writer": concat!("theta ", env!("CARGO_PKG_VERSION")),
            // A report is read, never solved on.
            "contents": "strategy",
            "game": flop("game"),
            "target": {
                "accuracy_pct": self.flop["spot"]["accuracy"], "max_iterations": self.flop["spot"]["max_iterations"],
                "settled_first_decisions": self.flop["spot"]["settle"], "seconds_per_flop": self.flop["spot"]["time_limit"],
                "flops_asked": flop("flops_asked"),
            },
            "tournament": flop("tournament"),
            "solved_with": flop("solved_with"),
            "changes": [],
            "layout": {
                "document": "one zstd frame of JSON from byte 32, its length in the header",
                "flop": "the flop report: a row per flop in flops, averages in overall; game, solved_with and tournament above are its own words",
                "turn": "turn reports by flop", "river": "river reports by flop and turn", "request": "the arguments it was made with",
                "frequencies": "shares of 1", "ev": "chips, or the payoff model's unit", "eqr": "EV / (equity x pot)",
            },
            "title": Some(&self.title).filter(|t| !t.is_empty()),
            "saved_at": saved_at,
            "request": self.request,
            "flop": self.flop,
            "turn": self.turn,
            "river": self.river,
        })
    }

    /// A report from a stored document; checks its shape.
    pub fn from_document(doc: Value) -> Result<(Report, u64), String> {
        let Value::Object(mut doc) = doc else {
            return Err("not a report document".into());
        };
        if doc.get("format").and_then(Value::as_str) != Some("theta-report") {
            return Err("not a theta report".into());
        }
        let version = doc.get("version").and_then(Value::as_u64).unwrap_or(0);
        if version == 0 || version > DOCUMENT_VERSION {
            return Err(theta_runtime::fault::said::file_version(Some(version > DOCUMENT_VERSION)).text(format!("report version {version}: this theta reads version {DOCUMENT_VERSION}; update theta")));
        }
        let object = |value: Option<Value>, what: &str| match value {
            None | Some(Value::Null) => Ok(Map::new()),
            Some(Value::Object(map)) => Ok(map),
            Some(_) => Err(format!("the report's {what} reports are not an object")),
        };
        let flop = doc.remove("flop").unwrap_or(Value::Null);
        if !flop.is_object() {
            return Err("the file holds no flop report".into());
        }
        let report = Report {
            title: doc
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            request: doc.remove("request").unwrap_or(Value::Null),
            flop,
            turn: object(doc.remove("turn"), "turn")?,
            river: object(doc.remove("river"), "river")?,
        };
        Ok((
            report,
            doc.get("saved_at").and_then(Value::as_u64).unwrap_or(0),
        ))
    }

    /// Writes the report to `path` (whole, then renamed over the old file, so a failed write
    /// never leaves half a report). `more`: what the summary takes from the spot ([`theta_runtime::stored::summary`]). Returns the bytes written.
    pub fn write_file(&self, path: impl AsRef<Path>, saved_at: u64, more: &Value) -> Result<u64, String> {
        let path = path.as_ref();
        let doc = self.document(saved_at);
        let flops = self.flop["flops"].as_array().map_or(0, Vec::len);
        let mut summary = theta_runtime::stored::summary(&doc, more);
        summary["board"] = json!(format!("{flops} flops"));
        let summary = serde_json::to_vec(&summary).map_err(|e| e.to_string())?;
        let body = serde_json::to_vec(&doc).map_err(|e| e.to_string())?;
        let packed =
            zstd::encode_all(&body[..], 9).map_err(|e| format!("compressing the report: {e}"))?;
        let mut bytes = Vec::with_capacity(HEADER + packed.len());
        bytes.extend(MAGIC);
        bytes.extend(VERSION.to_le_bytes());
        bytes.extend(FLAG_REPORT.to_le_bytes());
        bytes.extend((summary.len() as u32).to_le_bytes());
        bytes.extend((HEADER as u64).to_le_bytes());
        bytes.extend((packed.len() as u64).to_le_bytes());
        bytes.extend(&packed);
        bytes.extend(&summary);
        path.file_name()
            .ok_or_else(|| format!("{}: not a file name", path.display()))?;
        // Its own temporary file: two saves of one report (the app and a CLI, two tabs) shared `<name>.part`.
        crate::write_file_atomically(path, |out| out.write_all(&bytes).map_err(|e| e.to_string()))?;
        Ok(bytes.len() as u64)
    }

    /// Reads a report file. Returns the report and the time it was saved.
    pub fn read_file(path: impl AsRef<Path>) -> Result<(Report, u64), String> {
        let path = path.as_ref();
        let mut file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).text(format!("{}: {e}", path.display())))?;
        let mut head = [0u8; HEADER];
        file.read_exact(&mut head)
            .map_err(|_| format!("{}: not a theta file", path.display()))?;
        if &head[..8] != MAGIC {
            return Err(format!("{}: not a theta file", path.display()));
        }
        let flag = u16::from_le_bytes([head[10], head[11]]);
        if flag != FLAG_REPORT {
            let kind = match flag {
                0 => "a preflop hand",
                1 => "a postflop tree",
                2 => "a multiway game",
                _ => "not a report",
            };
            return Err(format!("{}: {kind}, not a report", path.display()));
        }
        let version = u16::from_le_bytes([head[8], head[9]]);
        if version != VERSION {
            return Err(format!(
                "{}: theta file version {version}, this theta reads {VERSION}",
                path.display()
            ));
        }
        let word = |at: usize| u64::from_le_bytes(head[at..at + 8].try_into().unwrap());
        let (offset, length) = (word(16), word(24));
        if offset != HEADER as u64 || length > MAX_BODY {
            return Err(format!("{}: a damaged report file", path.display()));
        }
        let packed = theta_runtime::stored::read_at(&mut file, offset, length).map_err(|_| format!("{}: the report file is cut short", path.display()))?;
        // (The summary behind it, whole too: a file cut off anywhere is no copy.)
        let summary = u32::from_le_bytes(head[12..16].try_into().unwrap());
        theta_runtime::stored::read_at(&mut file, offset + length, summary.into()).map_err(|_| format!("{}: the report file is cut short", path.display()))?;
        let mut body = Vec::new();
        zstd::stream::read::Decoder::new(&packed[..])
            .and_then(|d| d.take(MAX_BODY).read_to_end(&mut body))
            .map_err(|e| format!("{}: a damaged report file ({e})", path.display()))?;
        let doc: Value = serde_json::from_slice(&body)
            .map_err(|e| format!("{}: a damaged report file ({e})", path.display()))?;
        Report::from_document(doc).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use theta_runtime::tempdir::TempDir;

    fn sample() -> Report {
        let mut turn = Map::new();
        turn.insert(
            "Kh7d2c".into(),
            json!({"turns": [{"card": "As", "oop": {"bet": 0.4}}]}),
        );
        let mut river = Map::new();
        river.insert("Kh7d2c As".into(), json!({"rivers": [{"card": "3h"}]}));
        Report {
            title: "BTN vs BB 40bb".into(),
            request: json!({"spot": {"pot": 5.5, "stack": 37.5}, "flops": "quick"}),
            flop: json!({"flops": [{"flop": "Kh7d2c", "weight": 1}], "overall": {"oop": {"check": 0.6}}}),
            turn,
            river,
        }
    }

    #[test]
    fn round_trip_and_kind() {
        let dir = TempDir::new("report-rt");
        let path = dir.join("r.theta");
        let report = sample();
        let bytes = report.write_file(&path, 1_766_000_000, &Value::Null).unwrap();
        assert_eq!(bytes, std::fs::metadata(&path).unwrap().len());
        assert_eq!(
            std::fs::read_dir(&*dir).unwrap().count(),
            1,
            "a temporary file is left"
        );
        let (back, at) = Report::read_file(&path).unwrap();
        assert_eq!(back, report);
        assert_eq!(at, 1_766_000_000);
        assert_eq!(file_kind(&path), Some("report"));
    }

    #[test]
    fn refuses_what_is_not_a_report() {
        let dir = TempDir::new("report-bad");
        let text = dir.join("a.theta");
        std::fs::write(&text, b"hello, not a theta file at all").unwrap();
        assert!(Report::read_file(&text)
            .unwrap_err()
            .contains("not a theta file"));
        assert_eq!(file_kind(&text), None);
        // A postflop tree's header: named, and refused as a report.
        let mut head = Vec::from(&MAGIC[..]);
        head.extend(VERSION.to_le_bytes());
        head.extend(1u16.to_le_bytes());
        head.extend([0u8; 20]);
        let tree = dir.join("t.theta");
        std::fs::write(&tree, &head).unwrap();
        assert_eq!(file_kind(&tree), Some("postflop"));
        assert!(Report::read_file(&tree)
            .unwrap_err()
            .contains("a postflop tree"));
        // Cut short.
        let path = dir.join("r.theta");
        sample().write_file(&path, 0, &Value::Null).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
        assert!(Report::read_file(&path).unwrap_err().contains("cut short"));
        // A newer document version.
        let doc = json!({"format": "theta-report", "version": 99, "flop": {}});
        assert!(Report::from_document(doc)
            .unwrap_err()
            .contains("update theta"));
        assert!(
            Report::from_document(json!({"format": "theta-report", "version": 1}))
                .unwrap_err()
                .contains("no flop report")
        );
    }
}
