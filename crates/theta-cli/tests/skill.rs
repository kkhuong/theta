//! The skill for AI agents (`skills/theta`) stays true: every `sh` block in it is run as an agent would run it, with this
//! `theta` on the PATH and a server of this version, and every field it says an answer has (`# gives: ..`) has to be there.

use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use theta_runtime::quality::{Help, Problem, Quality, Verdict};
use theta_runtime::tempdir::TempDir;
use theta_server::http::HttpServer;

/// The address the skill names; the tests' server has another port.
const WRITTEN_ADDRESS: &str = "127.0.0.1:8787";
const MAIN_FILE_LINES: usize = 200;

fn skill() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/theta")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(skill().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// The text inside each fence of this language.
fn blocks(text: &str, language: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut open: Option<String> = None;
    for line in text.lines() {
        match &mut open {
            Some(block) if line.trim() == "```" => found.push(std::mem::take(block)),
            Some(block) => {
                block.push_str(line);
                block.push('\n');
                continue;
            }
            None if line.trim() == format!("```{language}") => {
                open = Some(String::new());
                continue;
            }
            None => continue,
        }
        open = None;
    }
    found
}

/// A block as a script that stops at the first failure and, at each `# gives:`, keeps Theta's last answer under a number: what the
/// command before it printed (before `jq` cut it), or wrote to the file it names.
fn script(block: &str) -> (String, Vec<Vec<String>>) {
    let mut script = String::from("set -euo pipefail\n");
    let mut promises = Vec::new();
    for line in block.lines() {
        let Some(fields) = line.strip_prefix("# gives:") else {
            script.push_str(line);
            script.push('\n');
            continue;
        };
        let command = script.trim_end().lines().last().unwrap_or_default().to_string();
        let kept = format!("answer-{}", promises.len());
        if let Some((_, file)) = command.rsplit_once(" > ") {
            script.push_str(&format!("cp {file} {kept}\n"));
        } else {
            script.truncate(script.trim_end().len() - command.len());
            let (answer, cut) = command.split_once(" | jq").map_or((command.as_str(), String::new()), |(answer, cut)| (answer, format!(" | jq{cut}")));
            script.push_str(&format!("{answer} | tee {kept}{cut}\n"));
        }
        promises.push(fields.split_whitespace().map(str::to_string).collect());
    }
    (script, promises)
}

/// Whether an answer has the field `a.b[].c`; of a list, whether some entry does.
fn has(answer: &Value, path: &str) -> bool {
    let (first, rest) = path.split_once('.').map_or((path, None), |(first, rest)| (first, Some(rest)));
    let (name, list) = first.strip_suffix("[]").map_or((first, false), |name| (name, true));
    let Some(value) = answer.get(name) else { return false };
    match (rest, list) {
        (None, _) => true,
        (Some(rest), false) => has(value, rest),
        (Some(rest), true) => value.as_array().is_some_and(|entries| entries.iter().any(|entry| has(entry, rest))),
    }
}

/// Runs the blocks of one file in order, in a folder of their own.
fn run(file: &str, server: &str) {
    let folder = TempDir::new("theta-skill");
    let programs = Path::new(env!("CARGO_BIN_EXE_theta")).parent().unwrap();
    let others = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(programs.to_path_buf()).chain(std::env::split_paths(&others))).unwrap();
    let blocks = blocks(&read(file), "sh");
    assert!(!blocks.is_empty(), "{file} shows no command");
    for block in blocks {
        let (script, promises) = script(&block.replace(WRITTEN_ADDRESS, server));
        // windows: the test is ignored there, with the reason
        let out = Command::new("bash").arg("-c").arg(&script).current_dir(folder.path()).env("PATH", &path).output().unwrap();
        let said = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{file}: this block fails:\n{block}\n{said}");
        // curl succeeds with an error in the answer, and `jq -r .text` then prints null.
        assert!(!said.lines().any(|line| line == "null" || line.starts_with("{\"error\"")), "{file}: refused in\n{block}\n{said}");
        for (i, fields) in promises.iter().enumerate() {
            let text = std::fs::read_to_string(folder.path().join(format!("answer-{i}"))).unwrap();
            let answer: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{file}: {e} in {text}\n{block}"));
            let missing: Vec<&String> = fields.iter().filter(|field| !has(&answer, field)).collect();
            assert!(missing.is_empty(), "{file}: no {missing:?} in the answer of\n{block}");
        }
    }
}

fn files() -> Vec<String> {
    let mut files = vec!["SKILL.md".to_string()];
    for entry in std::fs::read_dir(skill().join("references")).unwrap() {
        files.push(format!("references/{}", entry.unwrap().file_name().to_string_lossy()));
    }
    files
}

/// One test for every file: the folder the server may write in is set for the whole process.
#[test]
#[cfg_attr(not(unix), ignore = "the skill's commands are for a Unix shell: not checked on this system")]
fn every_command_runs_and_answers_as_the_skill_says() {
    for tool in ["bash", "curl", "jq"] {
        assert!(Command::new(tool).arg("--version").output().is_ok(), "the skill's commands use {tool}: install it to run this test");
    }
    let root = TempDir::new("theta-skill-server");
    // For the server in this process and for every `theta` the commands start.
    std::env::set_var("THETA_CACHE_DIR", root.path().join("cache"));
    std::env::set_var("THETA_TUNE", "off");
    theta_server::files::confine_to(root.path().to_path_buf()).unwrap();
    let server = HttpServer::bind("127.0.0.1:0", false).unwrap();
    let address = server.addr().to_string();
    std::thread::scope(|scope| {
        for file in files() {
            let address = &address;
            scope.spawn(move || run(&file, address));
        }
    });
}

/// Every name in a schema: arguments, fields of arguments, fixed values.
fn names(schema: &Value, found: &mut BTreeSet<String>) {
    match schema {
        Value::Object(entries) => entries.iter().for_each(|(key, value)| {
            found.insert(key.clone());
            names(value, found);
        }),
        Value::Array(entries) => entries.iter().for_each(|entry| names(entry, found)),
        Value::String(text) => {
            found.insert(text.clone());
        }
        _ => {}
    }
}

#[test]
fn every_name_in_the_text_is_one_of_thetas() {
    let mut known = BTreeSet::new();
    for op in theta_api::operations() {
        known.insert(op.name.to_string());
        names(&op.input_schema, &mut known);
    }
    // What an answer's `quality` holds and can say.
    names(&serde_json::json!(Quality::not_measured("nobody did")), &mut known);
    names(&serde_json::json!([Verdict::Good, Verdict::GoodBeforeTheFlop, Verdict::Rough, Verdict::NotMeasured, Verdict::NotConverged]), &mut known);
    names(&serde_json::json!([Problem::Hand, Problem::Decision, Problem::Hands, Problem::RareLine, Problem::Model, Problem::Stale, Problem::Stopped, Problem::LaterStreets, Problem::FewerHands, Problem::Unknown]), &mut known);
    names(&serde_json::json!([Help::SolveOn, Help::SolveSpot, Help::Measure]), &mut known);
    for file in files() {
        for field in read(&file).lines().filter_map(|line| line.strip_prefix("# gives:")).flat_map(str::split_whitespace) {
            known.extend(field.split('.').map(|part| part.trim_end_matches("[]").to_string()));
        }
    }
    for file in files() {
        for (i, word) in read(&file).split('`').enumerate() {
            // Between two ticks, and a name with an underscore: an operation, an argument or a field.
            let name = i % 2 == 1 && word.contains('_') && word.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
            assert!(!name || known.contains(word), "{file} names `{word}`, which Theta does not have");
        }
    }
}

#[test]
fn the_skill_is_short_and_has_its_heading() {
    let main = read("SKILL.md");
    assert!(main.lines().count() < MAIN_FILE_LINES, "details belong in references/");
    let heading = main.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---\n")).expect("a heading between two lines of ---").0;
    assert!(heading.contains("name: theta\n"));
    let about = heading.lines().find_map(|line| line.strip_prefix("description: ")).expect("a description");
    assert!(about.len() <= 1024, "agents cut a description at 1024 characters");
    for file in files().iter().filter(|file| *file != "SKILL.md") {
        assert!(main.contains(&format!("({file})")), "SKILL.md does not link {file}");
    }
}

#[test]
#[cfg_attr(not(unix), ignore = "scripts/install-skill.sh is for a Unix shell (Windows: setup.ps1 -Skill)")]
fn the_install_script_copies_the_skill_and_says_where_the_programs_are() {
    let folder = TempDir::new("theta-skill-install");
    let programs = Path::new(env!("CARGO_BIN_EXE_theta")).parent().unwrap();
    let install = || {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/install-skill.sh");
        // windows: the test is ignored there, with the reason
        Command::new("sh").arg(script).arg("--to").arg(folder.path()).arg("--bin").arg(programs).stdin(std::process::Stdio::null()).output().unwrap()
    };
    // A second time is an update.
    for _ in 0..2 {
        let out = install();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    let copy = folder.path().join("theta");
    for file in files() {
        assert_eq!(std::fs::read_to_string(copy.join(&file)).unwrap(), read(&file));
    }
    let named = std::fs::read_to_string(copy.join("programs.txt")).unwrap();
    assert!(Path::new(named.trim()).join("theta").is_file(), "{named}");

    // The user's own change, and another skill of the same name: neither is written over.
    for theirs in [read("SKILL.md") + "My own rule.\n", "---\nname: theta\n---\nAnother skill.\n".to_string()] {
        std::fs::write(copy.join("SKILL.md"), &theirs).unwrap();
        assert!(!install().status.success());
        assert_eq!(std::fs::read_to_string(copy.join("SKILL.md")).unwrap(), theirs);
    }
}
