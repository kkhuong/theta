//! The port's side of `re/harness/run_script.sh`: reads the same cases (one
//! JSON object per line on stdin, or one as the only argument) and prints
//! the same output, so the two can be compared line by line
//! (`re/harness/compare_script.py`). See `ScriptHarness.java` for the input.
//!
//! `"bundled:<name>"` scripts are HRC's own, read from `re/extracted`. With
//! `--native` the tree is built by `theta-preflop`'s ports of those scripts instead
//! (`compare_script.py --native`).

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use std::io::BufRead;
use std::rc::Rc;

use serde_json::{json, Value};
use theta_preflop::betting::{AnteType, HandSetup, Position, Straddle};
use theta_preflop::tree::custom;
use theta_script::{decisions, with_settings, Script, ScriptRules};

fn bundled(name: &str) -> String {
    let file = match name {
        "basic" => "postflop/postflop_basic.js".to_string(),
        n if n.starts_with("postflop_") => format!("postflop/{n}.js"),
        n if n.starts_with("preflop_") => format!("preflop/{n}.js"),
        n => format!("preflop/preflop_{n}.js"),
    };
    format!(
        "{}/../../re/extracted/net/holdemresources/scripting/treescripts/scripts/{file}",
        env!("CARGO_MANIFEST_DIR")
    )
}

fn source(input: &Value, file: &str, settings: &str) -> Result<String, Error> {
    let path = file
        .strip_prefix("bundled:")
        .map_or_else(|| file.to_string(), bundled);
    let text = match input["source"].as_str() {
        Some(text) if file.is_empty() => text.to_string(),
        _ => std::fs::read_to_string(&path).context(&path)?,
    };
    let lines = input
        .get(settings)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| (k.as_str(), v.to_string()));
    Ok(with_settings(&text, lines))
}

fn setup(input: &Value) -> HandSetup {
    let ints = |v: &Value| -> Vec<i64> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect()
    };
    let blinds = ints(&input["blinds"]);
    let mut setup = HandSetup::new(ints(&input["stacks"]), blinds[0], blinds[1], blinds[2])
        .with_compat(theta_preflop::compat::mode());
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

fn probe(input: &Value, setup: &HandSetup) -> Result<Value, Error> {
    let mut pos = Position::new(setup);
    for step in input["at"].as_array().into_iter().flatten() {
        let step = step.as_str().unwrap();
        pos = match &step[..1] {
            "F" => pos.fold(),
            "X" => pos.check(),
            "C" => pos.call(),
            "N" => pos.next_street(),
            "R" => pos.raise_to((step[1..].parse::<f64>().unwrap() * 100.0).round() as i64),
            other => return Err(err!("unknown step {other}")),
        };
    }
    let script = match input["script"].as_str() {
        Some(file) => Script::load(&source(input, file, "settings")?)?,
        None => Script::load("")?,
    };
    let results: Vec<String> = input["probe"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let function = format!(
                "function(ctx){{ return JSON.stringify((function(){{ return ({}); }})()); }}",
                e.as_str().unwrap()
            );
            script
                .eval_with_context(&pos, &function)
                .unwrap_or_else(|message| format!("ERR {message}"))
        })
        .collect();
    Ok(json!({ "probe": results }))
}

#[path = "../tests/common/native.rs"]
mod native;

fn run(line: &str, native_rules: bool) -> Result<Value, Error> {
    let input: Value = serde_json::from_str(line)?;
    let setup = setup(&input);
    if native_rules {
        let max_active = input["maxActive"]
            .as_u64()
            .map_or(setup.players(), |m| m as usize);
        let limit = input["limit"].as_u64().unwrap_or(200_000) as usize;
        let (rules, postflop) = (native::tree_rules(&input), native::postflop_rules(&input));
        let (lines, ends) =
            theta_preflop::tree::custom::decisions(&setup, max_active, &rules, &postflop, limit)?;
        return Ok(json!({ "decisions": lines, "ends": ends }));
    }
    if input.get("probe").is_some() {
        return probe(&input, &setup);
    }
    let whole = input["script"].as_str().or(input.get("source").map(|_| ""));
    let rules: Rc<ScriptRules> = match whole {
        Some(file) => ScriptRules::new(&source(&input, file, "settings")?)?,
        None => {
            let preflop = input["preflop"]
                .as_str()
                .map(|f| source(&input, f, "preflopSettings"))
                .transpose()?;
            let postflop = input["postflop"]
                .as_str()
                .map(|f| source(&input, f, "postflopSettings"))
                .transpose()?;
            ScriptRules::split(preflop.as_deref(), postflop.as_deref())?
        }
    };
    let max_active = input["maxActive"]
        .as_u64()
        .map_or(setup.players(), |m| m as usize);
    let limit = input["limit"].as_u64().unwrap_or(200_000) as usize;
    let Some(function) = input["probeEach"].as_str() else {
        let (lines, ends) = decisions(&setup, max_active, &rules, limit)?;
        return Ok(json!({ "decisions": lines, "ends": ends }));
    };
    // The function sees every decision's context, in a context of its own.
    let prober = Script::load("")?;
    let mut probes = Vec::new();
    let mut visit = |pos: &Position| {
        probes.push(
            prober
                .eval_with_context(pos, function)
                .unwrap_or_else(|m| format!("ERR {m}")),
        )
    };
    let tree = custom::decisions_with(
        &setup,
        max_active,
        &rules.tree_rules(),
        &rules.postflop_rules(),
        limit,
        &mut visit,
    );
    rules.check()?;
    let (lines, ends) = tree?;
    Ok(json!({ "decisions": lines, "ends": ends, "probes": probes }))
}

fn main() {
    // `--native`: build the tree with theta-preflop's ports of HRC's own scripts instead.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let native_rules = args.iter().any(|a| a == "--native");
    let print = |line: &str| {
        println!(
            "{}",
            run(line, native_rules).unwrap_or_else(|message| json!({ "error": message.to_string() }))
        )
    };
    match args.into_iter().find(|a| a != "--native") {
        Some(case) => print(&case),
        None => {
            for line in std::io::stdin().lock().lines() {
                let line = line.unwrap();
                if !line.trim().is_empty() {
                    print(&line);
                }
            }
        }
    }
}
