//! theta's save of a postflop report (`.theta`, kind "report"): the whole report in one file, the
//! flop report first and then the turn and river reports made from it, so a report that took an
//! evening to solve is opened, never solved again.
//!
//! The report is kept as the JSON the operations return (`postflop_report`'s answer, and the turn
//! and river reports by flop), so the file follows the report as it grows new fields without a
//! format change. The container is the one of every `.theta` file, with header flag 3:
//!
//! ```text
//! header (`theta_runtime::stored::header`), kind 3, its directory the document
//! summary: JSON
//! document: one zstd frame of JSON
//! remarks: the user's own text and tags
//! ```
//!
//! The document: `{"format": "theta-report", "version": 1, "title", "saved_at" (seconds since
//! 1970), "request" (the postflop_report arguments, or null), "flop" (the flop report), "turn"
//! ({flop: turn report}), "river" ({flop + turn: river report})}`.
//!
//! [`file_kind`] names any `.theta` file by its header flag (preflop, postflop, multiway, report),
//! for the GUI's Open and the desktop app's recent files.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::path::Path;

use crate::native::MAGIC;
use theta_runtime::{stored, words};

/// The kind of a report file.
pub const FLAG_REPORT: u16 = stored::header::REPORT;
/// Version of the document inside.
pub const DOCUMENT_VERSION: u64 = 1;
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
    /// The user's own text and tags, which have a place of their own in the file.
    pub remarks: stored::header::Remarks,
}

const FORMAT: &str = "theta-report";

/// What says that a document is a report this Theta can read.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Form {
    format: String,
    version: u64,
}

/// What is read of a document: the rest of its words are of these, for people.
#[derive(Deserialize)]
struct Document {
    title: Option<String>,
    saved_at: u64,
    request: Value,
    flop: Map<String, Value>,
    turn: Map<String, Value>,
    river: Map<String, Value>,
}

impl Report {
    /// The document as stored, with the time it is saved.
    pub fn document(&self, saved_at: u64) -> Value {
        let flop = |k: &str| self.flop.get(k).cloned().unwrap_or(Value::Null);
        json!({
            "format": FORMAT,
            "version": DOCUMENT_VERSION,
            "kind": "report",
            "writer": concat!("theta ", env!("CARGO_PKG_VERSION")),
            // A report is read, never solved on.
            "contents": "strategy",
            "game": flop("game"),
            "target": {
                "accuracy_pct": self.flop["spot"]["accuracy"], "accuracy_of": self.flop["accuracy_of"].as_str().unwrap_or(theta_runtime::gains::Rule::BEFORE.name()), "max_iterations": self.flop["spot"]["max_iterations"],
                "settled_first_decisions": self.flop["spot"]["settle"], "seconds_per_flop": self.flop["spot"]["time_limit"],
                "flops_asked": flop("flops_asked"),
            },
            "tournament": flop("tournament"),
            "solved_with": flop("solved_with"),
            "changes": [],
            "needs": [],
            "layout": {
                "document": "one zstd frame of JSON, its place and length in the header",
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
    pub fn from_document(doc: Value) -> Result<(Report, u64), Error> {
        let Form { format, version } = words::part(&doc)?;
        if format != FORMAT {
            return Err(err!("not a Theta report (its format is {format:?}, a report's {FORMAT:?})"));
        }
        if version == 0 || version > DOCUMENT_VERSION {
            return Err(theta_runtime::fault::said::file_version(Some(version > DOCUMENT_VERSION)).error(format!("report version {version}: this theta reads version {DOCUMENT_VERSION}; update theta")));
        }
        theta_runtime::file_notes::needs(&json!({"needs": doc["needs"]}))?;
        let Document { title, saved_at, request, flop, turn, river } = serde_json::from_value(doc).context("the report cannot be read")?;
        Ok((Report { title: title.unwrap_or_default(), request, flop: flop.into(), turn, river, remarks: Default::default() }, saved_at))
    }

    /// Writes the report to `path` (whole, then renamed over the old file, so a failed write
    /// never leaves half a report). `more`: what the summary takes from the spot ([`theta_runtime::stored::summary`]). Returns the bytes written.
    pub fn write_file(&self, path: impl AsRef<Path>, saved_at: u64, more: &Value) -> Result<u64, Error> {
        let path = path.as_ref();
        let doc = self.document(saved_at);
        let flops = self.flop["flops"].as_array().map_or(0, Vec::len);
        let more: Option<stored::SpotSummary> = words::part(more).context("summary")?;
        let mut summary = stored::summary(&doc, &more.unwrap_or_default());
        summary["board"] = json!(format!("{flops} flops"));
        let summary = serde_json::to_vec(&summary)?;
        let body = serde_json::to_vec(&doc)?;
        let packed = stored::pack(&body, 9)?;
        let mut bytes = std::io::Cursor::new(Vec::with_capacity(stored::header::LEN + summary.len() + packed.len()));
        let offset = stored::header::begin(&mut bytes, &summary)?;
        stored::header::end(&mut bytes, FLAG_REPORT, &summary, offset, &packed, &self.remarks)?;
        let bytes = bytes.into_inner();
        path.file_name()
            .ok_or_else(|| err!("{}: not a file name", path.display()))?;
        // Its own temporary file: two saves of one report (the app and a CLI, two tabs) shared `<name>.part`.
        crate::write_file_atomically(path, |out| Ok(out.write_all(&bytes)?))?;
        Ok(bytes.len() as u64)
    }

    /// Reads a report file. Returns the report and the time it was saved.
    pub fn read_file(path: impl AsRef<Path>) -> Result<(Report, u64), Error> {
        let path = path.as_ref();
        let mut file = std::fs::File::open(path).map_err(|e| theta_runtime::fault::said::file(&path.display().to_string(), &e).error(format!("{}: {e}", path.display())).caused_by(e))?;
        let (header, _) = stored::header::Header::read(&mut file).context(path.display())?;
        header.expect(FLAG_REPORT).context(path.display())?;
        let (offset, length) = header.directory;
        if length > MAX_BODY {
            return Err(err!("{}: a damaged report file", path.display()));
        }
        let packed = stored::read_at(&mut file, offset, length).map_err(|e| err!("{}: the report file is cut short", path.display()).caused_by(e))?;
        let remarks = header.remarks(&mut file).unwrap_or_default();
        let mut body = Vec::new();
        zstd::stream::read::Decoder::new(&packed[..])
            .and_then(|d| d.take(MAX_BODY).read_to_end(&mut body))
            .map_err(|e| err!("{}: a damaged report file ({e})", path.display()).caused_by(e))?;
        let doc: Value = serde_json::from_slice(&body)
            .map_err(|e| err!("{}: a damaged report file ({e})", path.display()).caused_by(e))?;
        let (report, saved_at) = Report::from_document(doc).context(path.display())?;
        Ok((Report { remarks, ..report }, saved_at))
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
            remarks: Default::default(),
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
            .unwrap_err().to_string()
            .contains("not a .theta file"));
        assert_eq!(file_kind(&text), None);
        // A postflop tree's header: named, and refused as a report.
        let mut head = std::io::Cursor::new(vec![]);
        let at = stored::header::begin(&mut head, b"{}").unwrap();
        stored::header::end(&mut head, stored::header::TWO_PLAYERS, b"{}", at, b"", &Default::default()).unwrap();
        let head = head.into_inner();
        let tree = dir.join("t.theta");
        std::fs::write(&tree, &head).unwrap();
        assert_eq!(file_kind(&tree), Some("postflop"));
        assert!(Report::read_file(&tree)
            .unwrap_err().to_string()
            .contains("a postflop spot with two players, not of a report"));
        // Cut short.
        let path = dir.join("r.theta");
        sample().write_file(&path, 0, &Value::Null).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
        assert!(Report::read_file(&path).unwrap_err().to_string().contains("cut short"));
        // A newer document version.
        let doc = json!({"format": "theta-report", "version": 99, "flop": {}});
        assert!(Report::from_document(doc)
            .unwrap_err().to_string()
            .contains("update theta"));
        // A part that is missing or misspelled is named: a report without its turns opened as one that never had any.
        for part in ["saved_at", "request", "flop", "turn", "river"] {
            let mut doc = sample().document(0);
            let gone = doc.as_object_mut().unwrap().remove(part).unwrap();
            doc[format!("{part}x")] = gone;
            assert!(Report::from_document(doc).unwrap_err().to_string().contains(part), "{part}");
        }
    }
}
