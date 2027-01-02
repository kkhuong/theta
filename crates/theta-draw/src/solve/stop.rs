//! How a solve hears that nobody waits for it any more, and says how far it is.

use super::error::SolveError;
use crate::rules::Street;
use serde_json::json;
use theta_runtime::control;

/// An error once the work of this thread was told to stop.
pub(super) fn go_on() -> Result<(), SolveError> {
    if control::cancelled() {
        Err(SolveError::Stopped)
    } else {
        Ok(())
    }
}

/// Tells whoever waits what a player could still win by playing otherwise, as a share of the pot, once `from` and what is solved with it
/// is played.
pub(super) fn so_far(from: Street, off: f64) {
    if let Some(say) = control::current().and_then(|c| c.progress) {
        let status = format!(
            "Solving from {from} on: {:.2}% of the pot so far",
            100.0 * off
        );
        say(&json!({"status": status, "off": off}));
    }
}
