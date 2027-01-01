//! What works in this program or waits to: one [`Work`] for each, whatever keeps it (theta-api's jobs and live hands, theta-study's report queue).
//! Each is read where it lives; `GET /api/jobs` puts them into one list, so that a page asks one thing to show them and stop them.

use serde::Serialize;
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};

/// Who keeps it, and so how it is asked about and stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Job,
    /// A hand kept in memory.
    Live,
    /// A flop report of the queue.
    Report,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Waiting,
    Running,
    /// A live hand that calculates nothing now.
    Idle,
    Done,
    Failed,
}

/// Its number or name among those of its kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum Id {
    Number(u64),
    Name(String),
}

/// One line of the list: no arguments and no result, it is asked for every second or two.
#[derive(Clone, Debug, Serialize)]
pub struct Work {
    pub kind: Kind,
    pub id: Id,
    pub operation: String,
    pub state: State,
    /// Told to stop, and not at its next look yet. (Beside `state`, not in it: who waits while that is "running" goes on waiting.)
    pub stopping: bool,
    /// When it began, in ms since 1970; None: it waits.
    pub started: Option<u64>,
    /// Somebody waits for its answer: it ends when they go, and is off the list once it is over.
    pub caller_waits: bool,
    pub progress: Option<Value>,
}

/// What a work was asked.
#[derive(Clone, Debug, Serialize)]
pub struct Question {
    pub operation: String,
    pub arguments: Value,
}

/// A time as [`Work::started`] has it.
pub fn since_1970(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The newest first, and before them what waits.
pub fn newest_first(list: &mut [Work]) {
    list.sort_by_key(|w| std::cmp::Reverse(w.started.unwrap_or(u64::MAX)));
}
