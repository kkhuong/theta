//! Replays HRC's "Create hand histories": for saved hands in `re/harness/fixtures/` the
//! text HRC's own classes wrote from a fixed generator state is kept next to them
//! (`re/harness/compare_selfplay.py --save`), and the `hand_histories` operation must
//! write the same text.

use theta_runtime::tempdir::TempDir;
use serde_json::json;
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// The arguments `compare_selfplay.py` gives both sides.
fn replay(name: &str, hands: u64, seed: u64, format: &str, prefix: &str, postfix: &str) {
    let expected = std::fs::read_to_string(fixture(&format!("{name}.txt"))).unwrap();
    let out = theta_api::call(
        "hand_histories",
        &json!({
            "path": fixture(&format!("{name}.hrcz")).to_str().unwrap(),
            "hands": hands, "batch_size": hands, "rng_state": [seed, 2, 3, 4], "format": format,
            "prefix": prefix, "postfix": postfix,
            "first_hand": 7000000001u64, "tournament": 1700000000000u64, "date": "2026/01/02 03:04:05 UTC",
        }),
    )
    .unwrap();
    assert_eq!(out.json["hands"], hands);
    let text = out.json["text"].as_str().unwrap();
    for (i, (want, got)) in expected.lines().zip(text.lines()).enumerate() {
        assert_eq!(want, got, "{name}, line {}", i + 1);
    }
    assert_eq!(expected, text, "{name}");
}

#[test]
fn progressive_knockout_with_side_pots() {
    replay("selfplay_3way_pko", 40, 21, "tournament", "HRC|", "");
}

#[test]
fn raked_cash_game_with_postflop_play() {
    replay("selfplay_hu_raked_postflop", 40, 22, "cash", "", "#1");
}

#[test]
fn a_file_saved_by_hrc() {
    // The save file is `mc_hu_simple_tree.hrcz`, written by HRC itself.
    let expected = std::fs::read_to_string(fixture("selfplay_mc_hu_simple_tree.txt")).unwrap();
    let out = theta_api::call(
        "hand_histories",
        &json!({
            "path": fixture("mc_hu_simple_tree.hrcz").to_str().unwrap(),
            "hands": 30, "batch_size": 30, "rng_state": [23, 2, 3, 4], "format": "tournament",
            "first_hand": 7000000001u64, "tournament": 1700000000000u64, "date": "2026/01/02 03:04:05 UTC",
        }),
    )
    .unwrap();
    assert_eq!(out.json["text"].as_str().unwrap(), expected);
}

/// Hands that start at a later decision, on a given board, or in a postflop calculation
/// (`compare_selfplay.py --node N --board CARDS --save`).
fn replay_from(file: &str, expected: &str, hands: u64, seed: u64, from: &str, board: Option<&str>) {
    let expected = std::fs::read_to_string(fixture(expected)).unwrap();
    let mut args = json!({
        "path": fixture(file).to_str().unwrap(),
        "hands": hands, "batch_size": hands, "rng_state": [seed, 2, 3, 4], "format": "tournament", "from": from,
        "first_hand": 7000000001u64, "tournament": 1700000000000u64, "date": "2026/01/02 03:04:05 UTC",
    });
    if let Some(board) = board {
        args["board"] = json!(board);
    }
    let out = theta_api::call("hand_histories", &args).unwrap();
    assert_eq!(out.json["text"].as_str().unwrap(), expected, "{file} from {from}");
}

#[test]
fn after_a_selected_sequence() {
    // The fourth decision: the big blind after a raise and a fold. Every hand starts with those.
    replay_from("selfplay_3way_pko.hrcz", "selfplay_3way_pko_from_node.txt", 30, 31, "4", None);
    let text = std::fs::read_to_string(fixture("selfplay_3way_pko_from_node.txt")).unwrap();
    assert_eq!(text.matches("*** HOLE CARDS ***").count(), 30);
    assert_eq!(text.matches("HRC|BU: raises").count(), 30);
}

#[test]
fn on_a_fixed_board() {
    replay_from("selfplay_3way_pko.hrcz", "selfplay_3way_pko_board.txt", 30, 32, "3", Some("Ks9c7h"));
}

#[test]
fn a_postflop_calculation_saved_by_hrc() {
    replay_from("subtree_hu_river.hrcz", "selfplay_subtree_hu_river.txt", 30, 33, "", None);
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
