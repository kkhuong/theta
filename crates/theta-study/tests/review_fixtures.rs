//! Replays HRC's "Quick Analyze" of imported hands: `tests/data/review/*.json` hold what
//! HRC's own `C_bW_` returned for the hand files next to them under several settings
//! (written by `re/harness/compare_review.py --save`), and the port must return the same,
//! bit for bit: whether a hand is reviewed and the reason if not, EQDiff, the verdict, and
//! the range and the equity difference of every hand class.
//!
//! A hand with `differs_from_hrc` is Theta's own answer where HRC is wrong (the entries of docs/reference/hrc-differences.md).
//! `GOLDEN_UPDATE=1` records it for every hand that differs from its recording; the test then fails until the reason is named.

use theta_preflop::fgs::review::{Outcome, Settings};
use theta_study::review::review_all;
use theta_history as history;
use serde_json::{json, Value};
use std::path::PathBuf;
use theta_runtime::recordings::{is_thetas_own, DIFFERS_FROM_HRC};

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

/// What is said of a hand, in the form of the recordings.
fn in_words(outcome: &Result<Outcome, String>) -> Value {
    match outcome {
        Err(e) => json!({"throws": e}),
        Ok(Outcome::Skipped(reason)) => json!({"message": reason}),
        Ok(Outcome::Reviewed(r)) => {
            let mut hand = json!({"message": null, "eqdiff": r.eq_diff.to_string(), "action": r.played as u8, "verdict": r.verdict as u8});
            if let Some(result) = &r.result {
                hand["range"] = json!(result.range.iter().map(|x| x.to_string()).collect::<String>());
                hand["ev"] = json!(result.ev.iter().map(|x| format!("{:08x}", x.to_bits())).collect::<String>());
            }
            hand
        }
    }
}

/// Whether both say the same, to the last bit: why a hand fails is said in other words, and one NaN is as good as another.
fn same(ours: &Value, want: &Value) -> bool {
    let number = |v: &Value| v["eqdiff"].as_str().map(|x| x.parse::<f64>().unwrap().to_bits());
    let evs = |v: &Value| -> Option<Vec<u32>> {
        let bits = v["ev"].as_str()?.as_bytes().chunks(8).map(|b| u32::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap());
        Some(bits.map(|b| if f32::from_bits(b).is_nan() { f32::NAN.to_bits() } else { b }).collect())
    };
    if !ours["throws"].is_null() || !want["throws"].is_null() {
        return ours["throws"].is_null() == want["throws"].is_null();
    }
    if !ours["message"].is_null() || !want["message"].is_null() {
        return ours["message"] == want["message"];
    }
    ["action", "verdict", "range"].iter().all(|k| ours[k] == want[k]) && number(ours) == number(want) && evs(ours) == evs(want)
}

#[test]
fn review_matches_hrc() {
    if theta_preflop::preflop3::table().is_err() {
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
    let update = std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1");
    let (mut reviewed, mut skipped, mut own, mut wrong) = (0, 0, 0, vec![]);
    for path in fixtures {
        let mut fixture: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let settings = settings(&fixture["settings"]);
        for file in fixture["files"].as_array_mut().unwrap() {
            let name = file["file"].as_str().unwrap().to_string();
            let text = history::decode(&std::fs::read(dir().join(&name)).unwrap());
            let import = history::import(&text).unwrap();
            let expected = file["hands"].as_array_mut().unwrap();
            assert_eq!(import.hands.len(), expected.len(), "{name}");
            for (i, (want, got)) in expected.iter_mut().zip(review_all(&import.hands, &settings)).enumerate() {
                let tag = format!("{} {name} hand {i} ({})", path.display(), want["id"]);
                own += usize::from(is_thetas_own(want, &tag));
                let mut got = in_words(&got);
                *(if got["message"].is_null() { &mut reviewed } else { &mut skipped }) += 1;
                if !same(&got, want) {
                    wrong.push(format!("{tag}:\n  {want}\n  {got}"));
                    (got["id"], got[DIFFERS_FROM_HRC]) = (want["id"].take(), want.get(DIFFERS_FROM_HRC).cloned().unwrap_or_else(|| json!([])));
                    *want = got;
                }
            }
        }
        if update {
            std::fs::write(&path, format!("{fixture}\n")).unwrap();
        }
    }
    assert!(wrong.is_empty(), "{} hands differ:\n{}", wrong.len(), wrong.join("\n"));
    assert!(reviewed > 50 && skipped > 10 && own > 0, "{reviewed} reviewed, {skipped} skipped, {own} where HRC is wrong");
}
