//! An answer of the solve cache as its file has it.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;

/// A kept answer as it lies in its file.
#[derive(Serialize, Deserialize)]
pub(super) struct Entry {
    pub format: u64,
    pub version: String,
    pub build: String,
    pub compat: String,
    pub operation: String,
    /// Seconds since 1970.
    pub stored_at: u64,
    pub solve_seconds: f64,
    pub provenance: Value,
    /// The extension of the solved tree beside it, and its SHA-256.
    pub artifact: Option<String>,
    /// The tree has the strategies alone.
    pub small: bool,
    pub artifact_sum: Option<String>,
    /// Of `body`, a [`Body`] as text.
    pub sum: String,
    pub body: String,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Body<'a> {
    pub json: Cow<'a, Value>,
    pub text: Cow<'a, str>,
}

/// What the cache holds ([`super::Cache::stats`]).
#[derive(Serialize)]
pub struct Stats {
    pub dir: std::path::PathBuf,
    pub entries: usize,
    pub bytes: u64,
    pub limit_bytes: u64,
    pub effective_limit_bytes: u64,
    pub free_disk_bytes: Option<u64>,
    pub version: String,
    pub compat: &'static str,
    /// Fast packs' entries, not counted above; left out where there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned: Vec<Value>,
}

impl Entry {
    pub fn answer(&self) -> Option<Body<'static>> {
        serde_json::from_str(&self.body).ok().filter(|b: &Body| b.json.is_object())
    }
}
