//! What a program that calls `theta` once per question needs: the arguments of one operation, and a plain answer when
//! it names a spot an earlier call solved.

use std::process::{Command, Output};

fn theta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_theta")).args(args).output().unwrap()
}

#[test]
fn ops_shows_one_operation_or_one_argument() {
    let text = theta(&["ops", "nash"]);
    assert!(text.status.success());
    let text = String::from_utf8(text.stdout).unwrap();
    assert!(text.contains("stacks (array of number, required)"), "{text}");
    assert!(text.contains("nash.equity"), "{text}");

    let schema = theta(&["--json", "ops", "nash.equity.bounty"]);
    let schema: serde_json::Value = serde_json::from_slice(&schema.stdout).unwrap();
    assert_eq!(schema["name"], "nash.equity.bounty");
    assert!(schema["schema"].is_object());

    let wrong = theta(&["ops", "nash.equty"]);
    assert_eq!(wrong.status.code(), Some(1));
    assert!(String::from_utf8(wrong.stderr).unwrap().contains("equity"));
}

#[test]
fn a_handle_of_an_earlier_call_is_refused_with_the_way_out() {
    let refused = theta(&["call", "postflop_node", r#"{"handle": "pf1", "line": ""}"#]);
    assert_eq!(refused.status.code(), Some(1));
    let message = String::from_utf8(refused.stderr).unwrap();
    assert!(message.contains("\"save\"") && message.contains("\"file\"") && message.contains("http"), "{message}");
}

/// A refusal to write over a file names the way this program has, not the API's argument.
#[test]
fn a_file_that_is_there_is_replaced_by_this_programs_flag() {
    let dir = theta_runtime::tempdir::TempDir::new("cli-replace");
    let file = dir.file("hand.theta");
    std::fs::write(&file, "mine").unwrap();
    let hand = ["--stacks", "1000,1000", "--blinds", "100,50,0", "--iterations", "1", "--save", &file];
    let refused = theta(&[&["nash"], &hand[..]].concat());
    let said = String::from_utf8(refused.stderr).unwrap();
    assert!(said.contains("exists already; give --replace") && !said.contains("overwrite"), "{said}");
    assert!(theta(&[&["--replace", "nash"], &hand[..]].concat()).status.success());
}

/// A library file that is not there was an empty library: nothing was printed, and the exit code was 0.
#[test]
fn a_library_that_is_not_there_is_an_error() {
    let dir = theta_runtime::tempdir::TempDir::new("cli-no-library");
    let file = dir.file("none.json");
    for asked in ["ranges", "structures"] {
        let out = theta(&[asked, &file]);
        assert_eq!(out.status.code(), Some(1), "{asked}");
        let message = String::from_utf8(out.stderr).unwrap();
        assert!(message.contains("none.json"), "{asked}: {message}");
    }
}
