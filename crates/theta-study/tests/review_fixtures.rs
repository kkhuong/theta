//! Replays HRC's "Quick Analyze" of imported hands: `tests/data/review/*.json` hold what
//! HRC's own `C_bW_` returned for the hand files next to them under several settings
//! (written by `re/harness/compare_review.py --save`), and the port must return the same,
//! bit for bit: whether a hand is reviewed and the reason if not, EQDiff, the verdict, and
//! the range and the equity difference of every hand class.

use theta_preflop::fgs::review::{Outcome, Settings, Verdict};
use theta_study::review::review_all;
use theta_history as history;
use serde_json::Value;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/review")
}

fn settings(v: &Value) -> Settings {
    let number = |key: &str, default: f64| v.get(key).and_then(Value::as_f64).unwrap_or(default);
    let flag = |key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(true);
    Settings {
        payouts: v["payouts"].as_array().unwrap().iter().map(|p| p.as_f64().unwrap()).collect(),
        bounty: number("bounty", 0.0),
        max_effective_bb: number("maxBb", 10.0),
        strict: flag("strict"),
        normalize: flag("normalize"),
        mistake: number("mistake", -0.002),
        warning: number("warning", 0.001),
    }
}

#[test]
fn review_matches_hrc() {
    if theta_preflop::preflop3::table(theta_preflop::compat::mode()).is_err() {
        eprintln!("3wh.dat not available; skipping");
        return;
    }
    let mut fixtures: Vec<PathBuf> = std::fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty());
    let (mut reviewed, mut skipped) = (0, 0);
    for path in fixtures {
        let fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let settings = settings(&fixture["settings"]);
        for file in fixture["files"].as_array().unwrap() {
            let name = file["file"].as_str().unwrap();
            let text = history::decode(&std::fs::read(dir().join(name)).unwrap());
            let import = history::import(&text).unwrap();
            let expected = file["hands"].as_array().unwrap();
            assert_eq!(import.hands.len(), expected.len(), "{name}");
            let results = review_all(&import.hands, &settings);
            for (i, (want, got)) in expected.iter().zip(results).enumerate() {
                let tag = format!("{} {name} hand {i} ({})", path.display(), want["id"]);
                if !want["throws"].is_null() {
                    assert!(got.is_err(), "{tag}: HRC throws");
                    continue;
                }
                match got.unwrap_or_else(|e| panic!("{tag}: {e}")) {
                    Outcome::Skipped(reason) => {
                        skipped += 1;
                        assert_eq!(want["message"].as_str(), Some(reason.as_str()), "{tag}");
                    }
                    Outcome::Reviewed(r) => {
                        reviewed += 1;
                        assert!(want["message"].is_null(), "{tag}: HRC says {}", want["message"]);
                        let eq_diff: f64 = want["eqdiff"].as_str().unwrap().parse().unwrap();
                        assert_eq!(r.eq_diff.to_bits(), eq_diff.to_bits(), "{tag}: EQDiff {} vs {eq_diff}", r.eq_diff);
                        assert_eq!(r.played as i64, want["action"].as_i64().unwrap(), "{tag}");
                        let verdict = [Verdict::Good, Verdict::Warning, Verdict::Mistake][want["verdict"].as_u64().unwrap() as usize];
                        assert_eq!(r.verdict, verdict, "{tag}");
                        match r.result {
                            None => assert!(want["range"].is_null(), "{tag}"),
                            Some(result) => {
                                let range = want["range"].as_str().unwrap().as_bytes();
                                let ev = want["ev"].as_str().unwrap();
                                for class in 0..169 {
                                    assert_eq!(result.range[class], (range[class] - b'0') as f32, "{tag}: range of class {class}");
                                    let bits = u32::from_str_radix(&ev[8 * class..8 * class + 8], 16).unwrap();
                                    let value = f32::from_bits(bits);
                                    assert!(
                                        result.ev[class].to_bits() == bits || (value.is_nan() && result.ev[class].is_nan()),
                                        "{tag}: value of class {class}: {} vs {value}",
                                        result.ev[class]
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(reviewed > 50 && skipped > 10, "{reviewed} reviewed, {skipped} skipped");
}
