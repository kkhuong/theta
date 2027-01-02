//! For tests: results recorded from HRC, and theta's own where HRC is wrong.
//!
//! A recorded case is an object: what was asked, and HRC's answer under `hrc`, or theta's under `theta` with the names of the
//! differences beside it ([`DIFFERS_FROM_HRC`]). [`Cases`] reads a file of them, compares, and records.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The key under which a recording of theta's own names why HRC's is not taken: entries of docs/reference/hrc-differences.md.
pub const DIFFERS_FROM_HRC: &str = "differs_from_hrc";

/// Whose answer a case holds.
const HRCS: &str = "hrc";
const THETAS: &str = "theta";

/// Whether a recording is theta's own. Panics if it names no difference, or one that is not in the list.
pub fn is_thetas_own(recording: &Value, what: &str) -> bool {
    let Some(named) = recording.get(DIFFERS_FROM_HRC) else {
        return false;
    };
    let list = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/reference/hrc-differences.md"
    );
    let known = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{list}: {e}"));
    let named = named
        .as_array()
        .unwrap_or_else(|| panic!("{what}: {DIFFERS_FROM_HRC} is no list"));
    assert!(
        !named.is_empty(),
        "{what}: why HRC is wrong here is not named"
    );
    for entry in named {
        let entry = entry
            .as_str()
            .unwrap_or_else(|| panic!("{what}: {entry} is no name"));
        assert!(
            known.contains(&format!("- **{entry}")),
            "{what}: no entry \"{entry}\" in {list}"
        );
    }
    true
}

/// Whether the tests record theta's answers where they differ: `GOLDEN_UPDATE=1`.
pub fn updating() -> bool {
    std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1")
}

/// A file of recorded cases: one per line (`.jsonl`), or a JSON document with a list of them.
pub struct Cases {
    path: PathBuf,
    document: Value,
    /// The document's field that is the list; None: the document is.
    at: Option<&'static str>,
}

impl Cases {
    /// Of a file that has nothing but cases.
    pub fn read(path: impl AsRef<Path>) -> Cases {
        Cases::of(path.as_ref(), None)
    }

    /// Of a document whose field `at` is the list of them.
    pub fn among(path: impl AsRef<Path>, at: &'static str) -> Cases {
        Cases::of(path.as_ref(), Some(at))
    }

    fn of(path: &Path, at: Option<&'static str>) -> Cases {
        let path = path.to_path_buf();
        let bad = |e: &dyn std::fmt::Display| -> ! { panic!("{}: {e}", path.display()) };
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| bad(&e));
        let parse = |t: &str| serde_json::from_str(t).unwrap_or_else(|e| bad(&e));
        let document = if is_lines(&path) {
            text.lines().map(parse).collect()
        } else {
            parse(&text)
        };
        Cases { path, document, at }
    }

    /// Compares theta's answer of every case (`ours` of the case and of what it has to be) with the recorded one. The answers, for what
    /// else a test asks of them. With `GOLDEN_UPDATE=1` theta's are recorded where they differ; the test then fails until each names
    /// its difference from HRC.
    pub fn check(mut self, mut ours: impl FnMut(&Value, &Value) -> Value) -> Vec<Value> {
        let (mut answers, mut wrong) = (vec![], vec![]);
        let list = match self.at {
            Some(field) => &mut self.document[field],
            None => &mut self.document,
        };
        let list = list.as_array_mut().expect("a list of cases");
        for (i, case) in list.iter_mut().enumerate() {
            let what = format!("{} case {i}", self.path.display());
            let want = &case[if is_thetas_own(case, &what) { THETAS } else { HRCS }];
            let got = ours(case, want);
            if let Some(d) = first_difference(&got, want, "") {
                wrong.push(format!("{what}{d}"));
                let m = case.as_object_mut().expect("a case is an object");
                m.remove(HRCS);
                m.insert(THETAS.into(), got.clone());
                m.entry(DIFFERS_FROM_HRC).or_insert(json!([]));
            }
            answers.push(got);
        }
        if updating() && !wrong.is_empty() {
            let text = match &self.document {
                Value::Array(list) if is_lines(&self.path) => {
                    list.iter().map(|c| format!("{c}\n")).collect()
                }
                document => format!("{document}\n"),
            };
            std::fs::write(&self.path, text).unwrap();
        }
        assert!(
            wrong.is_empty(),
            "{} cases differ:\n{}",
            wrong.len(),
            wrong.join("\n")
        );
        answers
    }
}

fn is_lines(path: &Path) -> bool {
    path.extension() == Some("jsonl".as_ref())
}

/// The first place two answers differ, with both. (1 and 1.0 are one number.)
pub fn first_difference(ours: &Value, want: &Value, at: &str) -> Option<String> {
    match (ours, want) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (a, b))| first_difference(a, b, &format!("{at}[{i}]"))),
        (Value::Object(a), Value::Object(b))
            if a.len() == b.len() && a.keys().all(|k| b.contains_key(k)) =>
        {
            a.iter()
                .find_map(|(k, v)| first_difference(v, &b[k], &format!("{at}.{k}")))
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => None,
        _ => (ours != want).then(|| format!("{at}: {ours} for {want}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cases_are_compared_with_whose_answer_is_recorded() {
        let dir = crate::tempdir::TempDir::new("recorded-cases");
        let path = dir.path().join("x.jsonl");
        let own = json!({"ask": 2, "theta": {"x": [4]}, DIFFERS_FROM_HRC: ["Dead small blind"]});
        std::fs::write(&path, format!("{}\n{own}\n", json!({"ask": 1, "hrc": {"x": [1]}}))).unwrap();
        let squares = |case: &Value, _: &Value| json!({"x": [case["ask"].as_u64().unwrap().pow(2)]});
        assert_eq!(Cases::read(&path).check(squares)[1], json!({"x": [4]}));
        let said = std::panic::catch_unwind(|| {
            Cases::read(&path).check(|case, want| if case["ask"] == 2 { json!({"x": [5]}) } else { want.clone() })
        });
        let said = *said.unwrap_err().downcast::<String>().unwrap();
        assert!(said.contains("case 1.x[0]: 5 for 4"), "{said}");
    }

    /// Every object in `v` that says it differs from HRC.
    fn own_in<'a>(v: &'a Value, found: &mut Vec<&'a Value>) {
        if v.get(DIFFERS_FROM_HRC).is_some() {
            found.push(v);
        }
        match v {
            Value::Array(a) => a.iter().for_each(|x| own_in(x, found)),
            Value::Object(o) => o.values().for_each(|x| own_in(x, found)),
            _ => {}
        }
    }

    /// Here, and not only where each crate replays its recordings: a change of the docs alone runs this module's tests (scripts/page-tests.sh) and no solver's.
    #[test]
    #[cfg_attr(miri, ignore = "reads the source tree")]
    fn every_recording_of_our_own_names_a_known_difference() {
        let theta = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let crates = std::fs::read_dir(theta.join("crates")).unwrap().map(|e| e.unwrap().path().join("tests"));
        let mut own = 0;
        for folder in crates.chain([theta.join("fixtures")]) {
            for file in crate::files::all_under(&folder, &["json", "jsonl"]) {
                if !std::fs::read_to_string(&file).is_ok_and(|t| t.contains(DIFFERS_FROM_HRC)) {
                    continue;
                }
                let (cases, mut found) = (Cases::read(&file), vec![]);
                own_in(&cases.document, &mut found);
                for recording in found {
                    own += usize::from(is_thetas_own(recording, &file.display().to_string()));
                }
            }
        }
        assert!(own > 0, "no recording of theta's own under {}", theta.display());
    }

    #[test]
    fn a_recording_of_our_own_names_a_known_difference() {
        assert!(!is_thetas_own(&json!({"result": 1}), "HRC's"));
        assert!(is_thetas_own(
            &json!({DIFFERS_FROM_HRC: ["Dead small blind"]}),
            "ours"
        ));
        for bad in [
            json!([]),
            json!(["No such entry"]),
            json!("Dead small blind"),
        ] {
            let recording = json!({DIFFERS_FROM_HRC: bad});
            assert!(
                std::panic::catch_unwind(|| is_thetas_own(&recording, "bad")).is_err(),
                "{recording}"
            );
        }
    }
}
