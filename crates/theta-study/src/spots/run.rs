//! What a solve says of itself: its [`Run`] (`run` in an answer) and what it costs ([`Estimate`], `estimate`). Written into the answers by these structs and
//! read by their fields, by the program and where it takes an answer back (`crate::mode`).

use super::action::{said, Node};
use super::bunching::argument::Used;
use crate::worst_gain::Sides;
use crate::{settle, spike_guard};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use theta_runtime::gains::Rule;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Run {
    pub iterations: u64,
    pub total_iterations: u64,
    pub elapsed_ms: u64,
    pub target_exploitability_pct: f64,
    /// (Of an answer from before the setting: the mean.)
    #[serde(default = "before")]
    pub accuracy_of: Rule,
    pub converged: bool,
    /// Of an exact answer to a player model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exploitability_pct: Option<f64>,
    pub cancelled: bool,
    /// Also where no iteration ran (max_iterations 0): the storage the tree is in. (Some(None): not estimated, as in a solve again. None, as of
    /// `device_note`, `checks`, `check_times` and `iterate_ms`: an exact answer to a player model, which is one walk.)
    #[serde(default, deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub estimate: Option<Option<Estimate>>,
    pub device: String,
    #[serde(default, deserialize_with = "said", skip_serializing_if = "Option::is_none")]
    pub device_note: Option<Option<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<Vec<spike_guard::Checked>>,
    /// Per check: iterations, ms since the start, ms spent iterating.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_times: Option<Vec<(u64, f64, f64)>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iterate_ms: Option<f64>,
    /// Only after a GPU run: "breadth_first" or "subtree", the terminal sums it used ("split": double-float; "f32", the note says why), why that kernel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_kernel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_sums: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_kernel_note: Option<String>,
    /// A GPU was there and not used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_warning: Option<String>,
    /// The CFR variant (and so the averaging weight) the solve ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cfr_variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_share: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_units: Option<Units>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spike_guard: Option<spike_guard::Extended>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accuracy_warning: Option<spike_guard::Spiking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settle: Option<settle::Verdict>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settle_warning: Option<settle::Unsettled>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_limit_s: Option<f64>,
    /// Only of a run with a clock or with the early stop.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_by: Option<StoppedBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_iterate_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu_failure: Option<GpuFailure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solved_from_the_start: Option<String>,
    /// Where the Fast solve stopped that this one goes on from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_from: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bunching: Option<Used>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_start: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub simplified: Option<Simplified>,
    /// Against a player model (`as_model::solve_against`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold_restart: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cold_restart_warning: Option<String>,
    /// Whether it is one walk, not a solve.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_best_response: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exact_best_response_refused: Option<String>,
    /// Of a solve again: whose accuracy the target is, and the one that stays after an exact answer (`super::aim`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_stays_pct: Option<f64>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StoppedBy {
    Cancelled,
    Settled,
    Time,
    Target,
    /// The spike guard saw the last iterate back near its recent best.
    Recovered,
    Iterations,
}

fn before() -> Rule {
    Rule::BEFORE
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Units {
    pub gpu: usize,
    pub all: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GpuFailure {
    pub device: String,
    pub error: String,
    pub lost_ms: u64,
}

/// Fast mode's simpler tree (`super::fast_tree`).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Simplified {
    pub level: usize,
    pub bets: Value,
    pub cap: u32,
    pub text: String,
    pub est_seconds_full: f64,
    pub est_seconds: f64,
}

/// What a solve takes, before its tree is built.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Estimate {
    pub memory_bytes: u64,
    pub memory_bytes_compressed: u64,
    pub isomorphic: bool,
    pub memory_bytes_full_tree: u64,
    pub low_memory: bool,
    pub available_memory: Option<u64>,
    pub ram_bytes: Option<u64>,
    pub memory_limit: Option<u64>,
    pub fits_in_memory: bool,
    pub threads: usize,
    pub nodes: u64,
    pub hands: [usize; 2],
    pub seconds_per_iteration: f64,
    pub est_iterations: u64,
    pub est_seconds: f64,
    pub est_seconds_range: [f64; 2],
    pub method: String,
    pub storage: String,
    pub storage_reason: String,
    pub memory_parts: Value,
    /// Where there is a GPU: the number its run is held to the limit by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gpu: Option<OnGpu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_bytes_compact: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_levers: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compact_levers_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_scale: Option<f64>,
    /// Its cost, then the whole report on the weights (`super::bunching::set`).
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub bunching: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cannot_run: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct OnGpu {
    pub memory_bytes: u64,
    pub kernel: String,
    pub fits_in_memory: bool,
}

impl Estimate {
    pub fn text(&self) -> String {
        format!(
            "{} nodes, {:.0} MB ({:.0} MB compressed; limit {}), about {:.1} s ({:.1} to {:.1} s) for {} iterations on {} threads{}{}",
            self.nodes, self.memory_bytes as f64 / 1e6, self.memory_bytes_compressed as f64 / 1e6,
            self.memory_limit.map_or("none".into(), |b| format!("{:.0} MB", b as f64 / 1e6)),
            self.est_seconds, self.est_seconds_range[0], self.est_seconds_range[1], self.est_iterations, self.threads,
            if self.fits_in_memory { "" } else { " -- over the memory limit: a solve is refused" },
            self.another_storage().map_or(String::new(), |st| format!("; storage {st} ({})", self.storage_reason))
        )
    }

    /// The storage where it is another than the plain one.
    pub fn another_storage(&self) -> Option<&str> {
        Some(self.storage.as_str()).filter(|st| *st != super::storage::Storage::F32.name())
    }
}

/// A call of `postflop_solve` as the program reads its answer.
pub(crate) enum Answer {
    Counted(Box<Estimate>),
    Solved(Box<Done>),
}

pub(crate) struct Done {
    pub run: Run,
    pub root: Node,
    pub exploitability_pct: Option<f64>,
    pub sides: Sides,
    pub iterations: u64,
}

impl Answer {
    pub fn estimate(self) -> Result<Estimate, String> {
        match self {
            Answer::Counted(e) => Ok(*e),
            Answer::Solved(_) => Err("the spot was solved, not estimated".into()),
        }
    }

    pub fn done(self) -> Result<Done, String> {
        match self {
            Answer::Solved(d) => Ok(*d),
            Answer::Counted(_) => Err("the spot was only estimated".into()),
        }
    }
}

/// The tree a solve built.
#[derive(Serialize, Clone)]
pub struct Tree {
    pub nodes: f64,
    pub memory_mb: f64,
    pub isomorphic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smallest_bet: Option<f64>,
}

#[derive(Serialize)]
pub struct Solved {
    pub tree: Tree,
    pub run: Run,
    pub warnings: Vec<String>,
}

/// What `super::build_and_solve` says beside the spot: of a tree that was only estimated or built, or of a solve.
#[derive(Serialize)]
#[serde(untagged)]
pub enum Info {
    Counted { estimate: Box<Estimate> },
    Solved(Box<Solved>),
}

impl Info {
    pub fn solved(self) -> Result<Solved, String> {
        match self {
            Info::Solved(s) => Ok(*s),
            Info::Counted { .. } => Err("the spot was only estimated".into()),
        }
    }
}
