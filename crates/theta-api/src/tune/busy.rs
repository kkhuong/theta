//! Which operations work long enough to matter to the measuring of this machine ([`super`]).

use serde_json::Value;

/// The operations that solve: they wait for the first-use calibration.
pub(super) const SOLVES: &[&str] = &[
    "nash",
    "subtree_from",
    "postflop_solve",
    "postflop_solve_multiway",
    "postflop_report",
    "postflop_patterns",
    "postflop_study",
    "review_hands",
    "hand_histories",
    "line_stats",
    "bunching",
];

/// Whether a call takes the processors for long enough to spoil a measurement beside it: a solve, or a walk of a whole solved tree.
pub(super) fn keeps_the_machine_busy(name: &str, args: &Value) -> bool {
    const MORE: &[&str] = &[
        "postflop_lock",
        "postflop_play_as_model",
        "postflop_ladder",
        "postflop_resolve",
        "postflop_solve_on",
        "postflop_other_sizes",
        "postflop_trust",
        "postflop_auto_sizing",
        "postflop_best_size",
        "postflop_turn_cards",
        "postflop_river_cards",
        "postflop_exploit",
        "postflop_why",
        "postflop_load_multiway",
        "my_hands",
        "play_new",
        "play_act",
    ];
    // A saved spot opened by solving it again.
    let again =
        name == "postflop_load" && args.get("resolve").and_then(Value::as_bool) == Some(true);
    let solves = again || SOLVES.contains(&name) || MORE.contains(&name);
    solves && args.get("estimate_only").and_then(Value::as_bool) != Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A measurement in the background is no good beside work on every processor. (Until 2027-01-02 the river cards and WHY were forgotten.)
    #[test]
    fn long_work_holds_off_a_measurement() {
        for busy in [
            "nash",
            "postflop_solve",
            "postflop_turn_cards",
            "postflop_river_cards",
            "postflop_exploit",
            "postflop_why",
        ] {
            assert!(keeps_the_machine_busy(busy, &json!({})), "{busy}");
            assert!(
                !keeps_the_machine_busy(busy, &json!({"estimate_only": true})),
                "{busy}: an estimate"
            );
        }
        for quick in ["range", "postflop_node", "postflop_load"] {
            assert!(!keeps_the_machine_busy(quick, &json!({})), "{quick}");
        }
        assert!(keeps_the_machine_busy(
            "postflop_load",
            &json!({"resolve": true})
        ));
    }
}
