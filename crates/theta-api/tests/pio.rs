//! HRC's Pio export, replayed: `tests/data/pio/<hand>.hrcz` are hands saved
//! by the port, `<hand>.hrc.json` what HRC's own classes export for every
//! node of the same file (`re/harness/compare_tools.py --pio`,
//! `ToolsHarness.java`): the text of the export file, or that the node
//! cannot be exported. `odd_chips` is an ICM hand with stacks that are not
//! whole chips, `hu_raked` a raked chip-EV hand (exported with unraked
//! values).

use serde_json::{json, Value};

fn replay(name: &str) -> (usize, usize) {
    replay_file(name, "hrcz")
}

fn replay_file(name: &str, extension: &str) -> (usize, usize) {
    let dir = format!("{}/tests/data/pio", env!("CARGO_MANIFEST_DIR"));
    let hrc: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(format!("{dir}/{name}.hrc.json")).unwrap()).unwrap();
    let out = theta_api::call("pio_export", &json!({"path": format!("{dir}/{name}.{extension}"), "all": true})).unwrap();
    let rows = out.json["nodes"].as_array().unwrap();
    assert_eq!(rows.len(), hrc.len());
    let (mut exported, mut refused) = (0, 0);
    for (ours, theirs) in rows.iter().zip(&hrc) {
        assert_eq!(ours["children"], theirs["children"]);
        match theirs.get("text") {
            Some(text) => {
                assert_eq!(&ours["text"], text, "{name}, node {}", ours["path"]);
                exported += 1;
            }
            None => {
                assert!(ours.get("error").is_some(), "{name}, node {}: HRC does not export it", ours["path"]);
                refused += 1;
            }
        }
    }
    (exported, refused)
}

#[test]
fn exports_equal_hrc() {
    assert_eq!(replay("odd_chips"), (3, 13));
    assert_eq!(replay("hu_raked"), (3, 19));
}

/// The viewer save of the same hand (`odd_chips.hrcv`, written by the port):
/// HRC's handler runs on a hand opened in its viewer and gives, node for
/// node, what it gives for the complete save (`compare_tools.py --pio
/// --viewer` wrote the same `odd_chips.hrc.json`, byte for byte).
#[test]
fn viewer_save_equals_hrc() {
    assert_eq!(replay_file("odd_chips", "hrcv"), (3, 13));
}

#[test]
fn one_node() {
    let dir = format!("{}/tests/data/pio", env!("CARGO_MANIFEST_DIR"));
    let file = format!("{dir}/hu_raked.hrcz");
    let out = theta_api::call("pio_export", &json!({"path": file, "node": "C50, X"})).unwrap();
    assert_eq!(out.json["replaced_model"], "chip EV without rake");
    assert!(out.text.starts_with("{\n  \"formatType\": \"HRC Spot Export\""));
    // The fold next to the big blind's check leaves one player.
    let refused = theta_api::call("pio_export", &json!({"path": file, "node": "C50"})).unwrap_err();
    assert!(refused.contains("exactly two players"), "{refused}");
    assert!(theta_api::call("pio_export", &json!({"path": file, "node": "R1"})).unwrap_err().contains("no node"));
    assert!(theta_api::call("pio_export", &json!({"path": file})).unwrap_err().contains("all"));
}
