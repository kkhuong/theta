//! What the operations around a solve read of its progress reports, to say how far they are themselves.

use serde::Deserialize;
use serde_json::Value;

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
