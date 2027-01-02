//! The pre-flight gate (RECORD_V1_SPEC.md; datagen/preflight.json): no mix opens and no worker starts on an open
//! mix until every item passes. Items with commits pass when every commit is in this checkout's history; the
//! rest carry a status set by hand with evidence. Self-checks of this build run too.

use theta_runtime::error::{Context, Error};
use serde::Deserialize;
use serde_json::{json, Value};

pub const PREFLIGHT_JSON: &str = include_str!("../../../../datagen/preflight.json");

/// Why GPU data solves are refused until the gate's GPU items pass.
pub const GPU_REFUSED: &str = "data solves are CPU only until theta-gpu-df split sums pass their acceptance test (pre-flight gate: gpu-df-split-sums)";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[allow(dead_code)]
    about: String,
    items: Vec<Item>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    what: String,
    commits: Vec<String>,
    status: String,
    evidence: String,
}

/// One line per item: (id, passed, why).
pub fn check(text: &str, in_history: &dyn Fn(&str) -> Option<bool>) -> Result<Vec<(String, bool, String)>, Error> {
    let f: File = serde_json::from_str(text).context("preflight.json")?;
    let mut out = Vec::new();
    for it in f.items {
        let (ok, why) = match it.status.as_str() {
            "auto" if it.commits.is_empty() => (false, "auto with no commits".to_string()),
            "auto" => {
                let missing: Vec<&str> = it.commits.iter().map(String::as_str).filter(|c| in_history(c) != Some(true)).collect();
                if missing.is_empty() {
                    (true, format!("merged: {}", it.commits.join(", ")))
                } else {
                    (false, format!("not in this history (or unknown): {}", missing.join(", ")))
                }
            }
            "passed" if !it.evidence.trim().is_empty() => (true, it.evidence.clone()),
            "passed" => (false, "passed without evidence".into()),
            s => (false, format!("{s}: {}", it.what)),
        };
        out.push((it.id, ok, why));
    }
    out.extend(self_checks());
    Ok(out)
}

fn self_checks() -> Vec<(String, bool, String)> {
    let b = super::blocks::Blocks::builtin();
    let reserved = b.reserved.iter().any(|r| r.from <= 9_000_000 && r.to >= 9_099_999);
    let floor = super::mixes::builtin().iter().all(|m| m.solve.floor > 0.0);
    vec![
        ("self-reserved-range".into(), reserved, "blocks.json reserves 9,000,000-9,099,999".into()),
        ("self-floor-stored".into(), floor, "every solved mix states its floor; records store it (beside.floor; the list has every hand's weight after it)".into()),
    ]
}

/// `git merge-base --is-ancestor` in the current checkout (None when git is not there).
pub fn git_in_history(sha: &str) -> Option<bool> {
    let st = std::process::Command::new("git").args(["merge-base", "--is-ancestor", sha, "HEAD"]).stderr(std::process::Stdio::null()).status().ok()?;
    match st.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    }
}

/// The gate as JSON and text; Err when any item fails.
pub fn run() -> Result<(Value, String), (Value, String)> {
    let lines = match check(PREFLIGHT_JSON, &git_in_history) {
        Ok(l) => l,
        Err(why) => return Err((json!({"error": why.to_string()}), why.to_string())),
    };
    let text: String = lines.iter().map(|(id, ok, why)| format!("{} {id}: {why}\n", if *ok { "PASS" } else { "FAIL" })).collect();
    let all = lines.iter().all(|l| l.1);
    let v = json!({"passed": all, "items": lines.iter().map(|(id, ok, why)| json!({"id": id, "passed": ok, "why": why})).collect::<Vec<_>>()});
    if all { Ok((v, text)) } else { Err((v, text)) }
}
