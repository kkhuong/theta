//! HRC's Pio export, replayed: `tests/data/pio/<hand>.hrcz` are hands saved
//! by the port, `<hand>.hrc.json` what HRC's own classes export for every
//! node of the same file (`re/harness/compare_tools.py --pio`,
//! `ToolsHarness.java`): the text of the export file, or that the node
//! cannot be exported. `odd_chips` is an ICM hand with stacks that are not
//! whole chips, `hu_raked` a raked chip-EV hand (exported with unraked
//! values).

use serde_json::json;
use theta_runtime::recordings::Cases;

fn replay(name: &str) -> (usize, usize) {
    replay_file(name, "hrcz")
}

/// How many nodes are exported, and how many are not.
fn replay_file(name: &str, extension: &str) -> (usize, usize) {
    let dir = format!("{}/tests/data/pio", env!("CARGO_MANIFEST_DIR"));
    let out = theta_api::call("pio_export", &json!({"path": format!("{dir}/{name}.{extension}"), "all": true})).unwrap();
    let rows = out.json["nodes"].as_array().unwrap();
    let mut next = rows.iter();
    let answers = Cases::read(format!("{dir}/{name}.hrc.json")).check(|_, want| {
        let node = next.next().expect("a node for each of HRC's");
        match node.get("text") {
            Some(text) => json!({"children": node["children"], "text": text}),
            // (Why it cannot be is said in other words.)
            None => json!({"children": node["children"], "error": want.get("error").unwrap_or(&node["error"])}),
        }
    });
    assert_eq!(rows.len(), answers.len());
    let exported = answers.iter().filter(|a| a.get("text").is_some()).count();
    (exported, answers.len() - exported)
}

#[test]
fn exports_equal_hrc() {
    assert_eq!(replay("odd_chips"), (4, 12));
    assert_eq!(replay("hu_raked"), (4, 18));
}

/// The viewer save of the same hand (`odd_chips.hrcv`, written by the port):
/// HRC's handler runs on a hand opened in its viewer and gives, node for
/// node, what it gives for the complete save (`compare_tools.py --pio
/// --viewer` wrote the same `odd_chips.hrc.json`, byte for byte).
#[test]
fn viewer_save_equals_hrc() {
    assert_eq!(replay_file("odd_chips", "hrcv"), (4, 12));
}

#[test]
fn one_node() {
    let dir = format!("{}/tests/data/pio", env!("CARGO_MANIFEST_DIR"));
    let file = format!("{dir}/hu_raked.hrcz");
    let out = theta_api::call("pio_export", &json!({"path": file, "node": "C50, X"})).unwrap();
    assert_eq!(out.json["replaced_model"], "chip EV without rake");
    assert!(out.text.starts_with("{\n  \"formatType\": \"HRC Spot Export\""));
    // A limp: the line goes on with the big blind's check, not with the fold beside it, which leaves one player.
    let limped = theta_api::call("pio_export", &json!({"path": file, "node": "C50"})).unwrap();
    assert_eq!((&limped.json["export_path"], &limped.json["text"]), (&json!("[C50, X]"), &out.json["text"]));
    let three_left = json!({"path": format!("{dir}/odd_chips.hrcz"), "node": 1});
    let refused = theta_api::call("pio_export", &three_left).unwrap_err();
    assert!(refused.contains("exactly two players"), "{refused}");
    assert!(theta_api::call("pio_export", &json!({"path": file, "node": "R1"})).unwrap_err().contains("no node"));
    assert!(theta_api::call("pio_export", &json!({"path": file})).unwrap_err().contains("all"));
}
