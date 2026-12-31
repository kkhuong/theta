//! HRC's own words of a hand, as far as a call of `nash` is made of them.

use serde::Deserialize;
use serde_json::{Map, Value};

/// What is taken from HRC's own words of a hand (its `settings.json`). HRC writes more than this and leaves parts out, by version and kind of hand: what is
/// not there is None, what is there is of its kind.
#[derive(Deserialize)]
pub(super) struct OfHrc {
    pub treeconfig: Option<TreeConfig>,
    #[serde(default)]
    pub engine: Engine,
    pub subtree: Option<Subtree>,
}

#[derive(Deserialize)]
pub(super) struct TreeConfig {
    /// "basic", "ui" or "scripted".
    pub mode: Option<String>,
    pub preflop: Option<Page>,
    pub postflop: Option<Page>,
}

/// The configuration a page of the wizard had: its name, and its settings by theirs.
#[derive(Deserialize)]
pub(super) struct Page {
    pub id: Option<String>,
    pub settings: Option<Map<String, Value>>,
}

#[derive(Deserialize, Default)]
pub(super) struct Engine {
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub maxactive: Option<u64>,
    pub configuration: Option<EngineConfiguration>,
}

#[derive(Deserialize)]
pub(super) struct EngineConfiguration {
    #[serde(default)]
    pub abstractions: Vec<StreetBuckets>,
}

/// A street's hand groups: how many (0: not dealt; below 0: made by a rule, named by `id`).
#[derive(Deserialize)]
pub(super) struct StreetBuckets {
    pub street: i64,
    pub buckets: i64,
    pub id: Option<String>,
}

/// Where a postflop calculation starts.
#[derive(Deserialize)]
pub(super) struct Subtree {
    pub board: Option<String>,
    /// By the player's number.
    #[serde(default)]
    pub players: std::collections::HashMap<String, SubtreePlayer>,
}

#[derive(Deserialize)]
pub(super) struct SubtreePlayer {
    pub range: Option<String>,
}

impl OfHrc {
    pub fn read(settings: &Value) -> Result<OfHrc, String> {
        theta_runtime::words::part(settings).map_err(|e| format!("the hand's settings: {e}"))
    }
}
