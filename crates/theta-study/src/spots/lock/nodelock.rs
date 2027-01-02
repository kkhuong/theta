//! One nodelock, and the list of a spot's: what somebody set or asked to hold, decision by decision. One value a decision, so what is known of it goes with it
//! and comes back with it, whatever is added here. What each hand plays is in the tree alone ([`super::Engine::lock_at`]).

use crate::spots::set_shares::SetShare;
use serde::{Deserialize, Serialize};

/// A decision that is nodelocked.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::spots) struct Nodelock {
    pub path: String,
    pub asked: Asked,
}

/// What was asked for.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::spots) enum Asked {
    /// On purpose, by `postflop_lock`.
    Set {
        /// The hands (1326) that were named. The others of a whole decision are nodelocked as the solve had them.
        named: Vec<bool>,
        /// The shares of the range that were asked for (`set_shares`); none for hands written down.
        shares: Vec<SetShare>,
    },
    /// Only held as it was solved, so that later ranges arrive as before (`earlier`; the app groups them).
    EarlierPlay,
    /// A file's, or made without `postflop_lock` (an exploit ladder's step, a PioSolver command): nobody knows which hands were meant.
    Unknown,
}

/// The nodelocks of a spot, in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(into = "Lines", try_from = "Lines")]
pub(in crate::spots) struct Nodelocks(Vec<Nodelock>);

impl Nodelocks {
    pub fn at(&self, path: &str) -> Option<&Nodelock> {
        self.0.iter().find(|nodelock| nodelock.path == path)
    }

    pub fn has(&self, path: &str) -> bool {
        self.at(path).is_some()
    }

    /// Whether `path` is only held as it was solved.
    pub fn holds(&self, path: &str) -> bool {
        self.at(path)
            .is_some_and(|nodelock| nodelock.asked == Asked::EarlierPlay)
    }

    /// The hands named at `path`; None: no nodelock there, or nobody knows.
    pub fn named(&self, path: &str) -> Option<&Vec<bool>> {
        match &self.at(path)?.asked {
            Asked::Set { named, .. } => Some(named),
            Asked::EarlierPlay | Asked::Unknown => None,
        }
    }

    /// The shares of the range asked for at `path`.
    pub fn shares(&self, path: &str) -> &[SetShare] {
        match self.at(path).map(|nodelock| &nodelock.asked) {
            Some(Asked::Set { shares, .. }) => shares,
            _ => &[],
        }
    }

    /// The decision `path` is nodelocked, for what `asked` says; one that was keeps its place in the list.
    pub fn put(&mut self, path: &str, asked: Asked) {
        match self.0.iter_mut().find(|nodelock| nodelock.path == path) {
            Some(nodelock) => nodelock.asked = asked,
            None => self.0.push(Nodelock {
                path: path.into(),
                asked,
            }),
        }
    }

    /// The same for one that has to be on the list: what is known of it stays.
    pub fn put_unknown(&mut self, path: &str) {
        if !self.has(path) {
            self.put(path, Asked::Unknown);
        }
    }

    /// Only the decisions that `stays` are nodelocked still.
    pub fn keep(&mut self, stays: impl Fn(&str) -> bool) {
        self.0.retain(|nodelock| stays(&nodelock.path));
    }

    pub fn take_off(&mut self, path: &str) {
        self.keep(|other| other != path);
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Every decision that is nodelocked.
    pub fn locked(&self) -> Vec<String> {
        self.0
            .iter()
            .map(|nodelock| nodelock.path.clone())
            .collect()
    }

    /// Those of them that are only held as they were solved.
    pub fn held(&self) -> Vec<String> {
        let held = self
            .0
            .iter()
            .filter(|nodelock| nodelock.asked == Asked::EarlierPlay);
        held.map(|nodelock| nodelock.path.clone()).collect()
    }
}

/// A file's words for them.
#[derive(Serialize, Deserialize)]
struct Lines {
    /// The decisions nodelocked by Theta's operations.
    #[serde(with = "crate::spots::contents::lines")]
    locked: Vec<String>,
    /// Those of them that only keep earlier play as it was solved.
    #[serde(with = "crate::spots::contents::lines")]
    held: Vec<String>,
}

impl From<Nodelocks> for Lines {
    fn from(nodelocks: Nodelocks) -> Lines {
        Lines {
            locked: nodelocks.locked(),
            held: nodelocks.held(),
        }
    }
}

impl TryFrom<Lines> for Nodelocks {
    type Error = String;

    fn try_from(lines: Lines) -> Result<Nodelocks, String> {
        let mut nodelocks = Nodelocks::default();
        for path in &lines.locked {
            nodelocks.put(path, Asked::Unknown);
        }
        for path in &lines.held {
            if !nodelocks.has(path) {
                return Err(format!(
                    "held: {path} is not among the nodelocked decisions"
                ));
            }
            nodelocks.put(path, Asked::EarlierPlay);
        }
        Ok(nodelocks)
    }
}
