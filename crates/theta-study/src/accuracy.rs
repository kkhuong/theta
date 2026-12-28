//! The setting `accuracy_of` in the schemas: which number the accuracy of a 2-way solve is held against (`theta_runtime::gains::Rule`).

use serde_json::{json, Value};
use theta_runtime::gains::Rule;

const WORDS: &str = "What the accuracy is held against in a 2-way pot (two players left in the hand, however many were dealt in). \"largest gain\": the solve stops when every player's mistake is within the accuracy \
    (what the player could still win by switching to the best response). \"mean gain\": it stops when the average of the two is, as every solve did until 2026-12-28: \
    fewer iterations, and one player's mistake can then be up to twice the accuracy. The answer always has both numbers (exploitability_pct is the average, worst_gain the largest). \
    Pio's own algorithms and its text commands stop by the average whatever is set here, as Pio does; pots with three and more players by the largest gain.";

/// Of an operation that solves a new spot.
pub fn schema() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()], "default": Rule::default().name(), "description": WORDS})
}

/// Of an operation that solves an open spot again.
pub fn schema_again() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()],
        "description": "What the accuracy is held against (as postflop_solve's accuracy_of): \"largest gain\", every player's mistake, or \"mean gain\", the average of the two. Default: as the spot was solved last (a file from before 2026-12-28: mean gain)."})
}

/// Of the postflop solves that value a preflop solve's flops (`postflop: realization`).
pub fn schema_of_flops() -> Value {
    json!({"type": "string", "enum": [Rule::Worst.name(), Rule::Average.name()], "default": Rule::default().name(),
        "description": "What target_pct is held against in each postflop solve for chips (as postflop_solve's accuracy_of): \"largest gain\", every player's mistake, or \"mean gain\", the average of the two. Under a tournament model (tournament) it is always the larger."})
}
