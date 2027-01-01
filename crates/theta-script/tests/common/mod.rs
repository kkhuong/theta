//! Shared by the tests: reading cases in the format of
//! `re/harness/ScriptHarness.java` and building their trees.
#![allow(dead_code)]

pub mod native;

use theta_runtime::error::Error;
use std::path::PathBuf;
use std::rc::Rc;

use serde_json::Value;
use theta_preflop::betting::{AnteType, HandSetup, Straddle};
use theta_script::{decisions, with_settings, ScriptRules};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

pub fn lines(name: &str) -> Vec<Value> {
    let path = fixture(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

pub fn setup(input: &Value) -> HandSetup {
    let ints = |v: &Value| -> Vec<i64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect()
    };
    let blinds = ints(&input["blinds"]);
    let mut setup = HandSetup::new(ints(&input["stacks"]), blinds[0], blinds[1], blinds[2]);
    setup.skip_sb = input["skipSb"].as_bool().unwrap_or(false);
    setup.ante_type = match input["anteType"].as_i64().unwrap_or(0) {
        1 => AnteType::BigBlindAnteFirst,
        2 => AnteType::BigBlindBlindFirst,
        _ => AnteType::Regular,
    };
    setup.straddle = match input["straddleType"].as_i64().unwrap_or(0) {
        1 => Straddle::Single,
        2 => Straddle::Double,
        3 => Straddle::Button,
        _ => Straddle::Off,
    };
    setup
}

pub fn max_active(input: &Value, setup: &HandSetup) -> usize {
    input["maxActive"]
        .as_u64()
        .map_or(setup.players(), |m| m as usize)
}

pub fn limit(input: &Value) -> usize {
    input["limit"].as_u64().unwrap_or(200_000) as usize
}

/// HRC's own scripts are not in the repository; `None` without `re/extracted`.
fn bundled(name: &str) -> Option<String> {
    let file = match name {
        n if n.starts_with("postflop_") => format!("postflop/{n}.js"),
        n => format!("preflop/preflop_{n}.js"),
    };
    std::fs::read_to_string(
        root()
            .join("re/extracted/net/holdemresources/scripting/treescripts/scripts")
            .join(file),
    )
    .ok()
}

/// The text of a case's script with its settings appended; `None` if it is one of HRC's and missing.
fn source(input: &Value, file: &str, settings: &str) -> Option<String> {
    let text = match (file.strip_prefix("bundled:"), input["source"].as_str()) {
        (Some(name), _) => bundled(name)?,
        (None, Some(text)) if file.is_empty() => text.to_string(),
        _ => std::fs::read_to_string(root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}")),
    };
    let lines = input
        .get(settings)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.as_str(), v.to_string()));
    Some(with_settings(&text, lines))
}

/// The rules of a case; `None` if it needs a script of HRC's that is not there.
pub fn rules(input: &Value) -> Option<Result<Rc<ScriptRules>, Error>> {
    if let Some(file) = input["script"].as_str().or(input.get("source").map(|_| "")) {
        return Some(ScriptRules::new(&source(input, file, "settings")?));
    }
    let preflop = match input["preflop"].as_str() {
        Some(file) => Some(source(input, file, "preflopSettings")?),
        None => None,
    };
    let postflop = match input["postflop"].as_str() {
        Some(file) => Some(source(input, file, "postflopSettings")?),
        None => None,
    };
    Some(ScriptRules::split(preflop.as_deref(), postflop.as_deref()))
}

/// The tree of a case as the script builds it.
pub fn script_tree(input: &Value) -> Option<Result<(Vec<String>, usize), Error>> {
    let setup = setup(input);
    Some(
        rules(input)?
            .and_then(|rules| decisions(&setup, max_active(input, &setup), &rules, limit(input))),
    )
}
