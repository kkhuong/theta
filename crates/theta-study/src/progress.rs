//! How far a solve is, as its progress reports say it: written the same for every number of players, and read by the operations around a solve to
//! say how far they are themselves.

use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// A solve between two stretches of iterations.
pub struct Solving {
    pub iterations: u64,
    /// The iteration limit now.
    pub cap: u64,
    /// Iterations it began with (a saved solve goes on).
    pub from: u64,
    pub elapsed: Duration,
    /// One sentence on where it is.
    pub status: String,
    /// This is the last word.
    pub done: bool,
    pub cancelled: bool,
}

impl Solving {
    /// The report's fields that every solve has.
    pub fn report(&self) -> Value {
        let secs = self.elapsed.as_secs_f64();
        let pace = if secs > 0.0 { (self.iterations - self.from.min(self.iterations)) as f64 / secs } else { 0.0 };
        let left = self.cap.saturating_sub(self.iterations) as f64;
        json!({
            "phase": "postflop", "building": false, "status": self.status,
            "deals": self.iterations, "total": self.cap, "fraction": if self.cap > 0 { (self.iterations as f64 / self.cap as f64).min(1.0) } else { 1.0 },
            "elapsed_ms": self.elapsed.as_millis() as u64, "deals_per_second": pace, "iterations": self.iterations,
            // To the iteration limit: a target met before it ends the solve sooner.
            "time_left_ms": (pace > 0.0 && !self.done).then(|| (left / pace * 1000.0).round()),
            "done": self.done, "cancelled": self.cancelled,
        })
    }
}

#[derive(Deserialize, Default)]
pub(crate) struct At {
    /// Of the iterations.
    pub fraction: Option<f64>,
    pub exploitability_pct: Option<f64>,
    pub status: Option<String>,
}

impl At {
    /// (A report of another kind says nothing of how far a solve is.)
    pub fn of(report: &Value) -> At {
        At::deserialize(report).unwrap_or_default()
    }

    /// Of the iterations, 0 to 1.
    pub fn done(&self) -> f64 {
        self.fraction.unwrap_or(0.0).min(1.0)
    }
}
