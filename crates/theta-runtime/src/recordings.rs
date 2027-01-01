//! For tests: results recorded from HRC, and theta's own where HRC is wrong.

use serde_json::Value;

/// The key under which a recording of theta's own names why HRC's is not taken: entries of docs/reference/hrc-differences.md.
pub const DIFFERS_FROM_HRC: &str = "differs_from_hrc";

/// Whether a recording is theta's own. Panics if it names no difference, or one that is not in the list.
pub fn is_thetas_own(recording: &Value, what: &str) -> bool {
    let Some(named) = recording.get(DIFFERS_FROM_HRC) else {
        return false;
    };
    let list = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/reference/hrc-differences.md"
    );
    let known = std::fs::read_to_string(list).unwrap_or_else(|e| panic!("{list}: {e}"));
    let named = named
        .as_array()
        .unwrap_or_else(|| panic!("{what}: {DIFFERS_FROM_HRC} is no list"));
    assert!(
        !named.is_empty(),
        "{what}: why HRC is wrong here is not named"
    );
    for entry in named {
        let entry = entry
            .as_str()
            .unwrap_or_else(|| panic!("{what}: {entry} is no name"));
        assert!(
            known.contains(&format!("- **{entry}")),
            "{what}: no entry \"{entry}\" in {list}"
        );
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_recording_of_our_own_names_a_known_difference() {
        assert!(!is_thetas_own(&json!({"result": 1}), "HRC's"));
        assert!(is_thetas_own(
            &json!({DIFFERS_FROM_HRC: ["Dead small blind"]}),
            "ours"
        ));
        for bad in [
            json!([]),
            json!(["No such entry"]),
            json!("Dead small blind"),
        ] {
            let recording = json!({DIFFERS_FROM_HRC: bad});
            assert!(
                std::panic::catch_unwind(|| is_thetas_own(&recording, "bad")).is_err(),
                "{recording}"
            );
        }
    }
}
