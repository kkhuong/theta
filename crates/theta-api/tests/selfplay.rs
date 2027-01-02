//! Replays HRC's "Create hand histories": `fixtures/selfplay.jsonl` holds, for saved hands beside it (two of them saved by HRC), the text HRC's own
//! classes wrote from a fixed generator state (`re/harness/compare_selfplay.py --save`), and the `hand_histories` operation must write the same:
//! whole hands, hands from a later decision or on a given board, and hands of a postflop calculation.

use theta_runtime::tempdir::TempDir;
use serde_json::json;
use std::path::PathBuf;
use theta_runtime::recordings::Cases;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// A text of ours with what it says in its own way on purpose, the program and the button, as HRC says it.
fn as_hrc_writes(text: &str) -> String {
    text.replace("THETA TOURNAMENT SELFPLAY", "HRC TOURNAMENT SELFPLAY").replace("THETA CASHGAME SELFPLAY", "HRC CASHGAME SELFPLAY").replace("BTN", "BU")
}

#[test]
fn hands_are_written_as_hrc_writes_them() {
    let cases = Cases::read(fixture("selfplay.jsonl"));
    let texts = cases.check(|case, _| {
        let mut args = case["args"].clone();
        // (HRC puts its name before every seat where nothing else is asked for.)
        if args["prefix"].is_null() {
            args["prefix"] = json!("HRC|");
        }
        args["path"] = json!(fixture(case["file"].as_str().unwrap()));
        let out = theta_api::call("hand_histories", &args).unwrap().json;
        assert_eq!(out["hands"], args["hands"], "{}", case["name"]);
        as_hrc_writes(out["text"].as_str().unwrap()).into()
    });
    // (The fourth starts at the big blind's decision after a raise and a fold: every hand has those.)
    let from_there = texts[3].as_str().unwrap();
    assert_eq!(from_there.matches("*** HOLE CARDS ***").count(), 30);
    assert_eq!(from_there.matches("HRC|BU: raises").count(), 30);
}

#[test]
fn where_hands_cannot_start() {
    let call = |from: &str, board: Option<&str>| {
        let mut args = json!({"path": fixture("mc_hu_simple_tree.hrcz").to_str().unwrap(), "hands": 1, "from": from});
        if let Some(board) = board {
            args["board"] = json!(board);
        }
        theta_api::call("hand_histories", &args)
    };
    assert!(call("no such line", None).is_err());
    assert!(call("", Some("AsKs")).unwrap_err().contains("board"));
    // A postflop calculation plays on its own board only.
    let other = theta_api::call(
        "hand_histories",
        &json!({"path": fixture("subtree_hu_river.hrcz").to_str().unwrap(), "hands": 1, "board": "2c3c4c5c6c"}),
    );
    assert!(other.unwrap_err().contains("continue"));
}

#[test]
fn archive() {
    let dir = TempDir::new("selfplay");
    let path = dir.join("hands.zip");
    let out = theta_api::call(
        "hand_histories",
        &json!({
            "path": fixture("mc_hu_simple_tree.hrcz").to_str().unwrap(),
            "hands": 25, "batch_size": 10, "output": path.to_str().unwrap(),
        }),
    )
    .unwrap();
    // As HRC: ceil(25 / 10) files, the last with the remainder.
    let files: Vec<(String, u64)> = out.json["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["name"].as_str().unwrap().to_string(), f["hands"].as_u64().unwrap()))
        .collect();
    assert_eq!(files, [("1.txt".to_string(), 10), ("2.txt".to_string(), 10), ("3.txt".to_string(), 5)]);
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..2], b"PK");
}

/// The archive's path is a person's choice: a folder is refused before a hand is played, a link is written through.
#[test]
fn archive_where_something_is() {
    let dir = TempDir::new("selfplay-there");
    let call = |output: &std::path::Path| {
        theta_api::call("hand_histories", &json!({"path": fixture("mc_hu_simple_tree.hrcz").to_str().unwrap(), "hands": 5, "overwrite": true, "output": output.to_str().unwrap()}))
    };
    let folder = dir.join("folder");
    std::fs::create_dir(&folder).unwrap();
    let error = call(&folder).err().unwrap();
    assert!(error.contains("is a folder") && error.contains("folder: "), "{error}");
    let named = dir.join("named.zip");
    std::fs::write(&named, "an older one").unwrap();
    #[cfg(unix)]
    let output = {
        let link = dir.join("link.zip");
        std::os::unix::fs::symlink(&named, &link).unwrap();
        link
    };
    #[cfg(not(unix))]
    let output = named.clone();
    call(&output).unwrap();
    assert_eq!(&std::fs::read(&named).unwrap()[..2], b"PK");
    #[cfg(unix)]
    assert!(std::fs::symlink_metadata(&output).unwrap().file_type().is_symlink());
}
