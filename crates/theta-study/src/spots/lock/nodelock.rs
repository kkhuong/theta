//! One nodelock, and the list of a spot's: what somebody set or asked to hold, decision by decision. One value a decision, so what is known of it goes with it
//! and comes back with it, whatever is added here. What each hand plays is in the tree alone ([`super::Engine::lock_at`]).

use crate::spots::engine::NodeLock as Rows;
use crate::spots::set_shares::SetShare;
use serde::{Deserialize, Serialize};
use theta_runtime::err;
use theta_runtime::error::Error;

/// A decision that is nodelocked.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::spots) struct Nodelock {
    pub path: String,
    pub asked: Asked,
    /// How the player model on the spot played here when the nodelock was put over it: it does again once the nodelock is off. None: no model, or one that
    /// was put on later and left the decision out.
    pub model: Option<Rows>,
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

impl Asked {
    fn only_holds(&self) -> bool {
        match self {
            Asked::EarlierPlay => true,
            Asked::Set { .. } | Asked::Unknown => false,
        }
    }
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
            .is_some_and(|nodelock| nodelock.asked.only_holds())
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
        let Some(nodelock) = self.at(path) else {
            return &[];
        };
        match &nodelock.asked {
            Asked::Set { shares, .. } => shares,
            Asked::EarlierPlay | Asked::Unknown => &[],
        }
    }

    /// The decision `path` is nodelocked, for what `asked` says. One that was keeps its place in the list, and the model's play that it was put over.
    pub fn put(&mut self, path: &str, asked: Asked) {
        match self.0.iter_mut().find(|nodelock| nodelock.path == path) {
            Some(nodelock) => nodelock.asked = asked,
            None => self.0.push(Nodelock {
                path: path.into(),
                asked,
                model: None,
            }),
        }
    }

    /// The nodelock at `path` was just put over this play of the player model.
    pub fn was_put_over(&mut self, path: &str, model: Rows) {
        if let Some(nodelock) = self.0.iter_mut().find(|nodelock| nodelock.path == path) {
            nodelock.model = Some(model);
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

    /// The model on the spot is another one, or none: what it played comes back no more.
    pub fn forget_the_model(&mut self) {
        self.0.iter_mut().for_each(|nodelock| nodelock.model = None);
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
        let held = self.0.iter().filter(|nodelock| nodelock.asked.only_holds());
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
    type Error = Error;

    fn try_from(lines: Lines) -> Result<Nodelocks, Error> {
        let mut nodelocks = Nodelocks::default();
        for path in &lines.locked {
            nodelocks.put(path, Asked::Unknown);
        }
        for path in &lines.held {
            if !nodelocks.has(path) {
                return Err(err!("held: {path} is not among the nodelocked decisions"));
            }
            nodelocks.put(path, Asked::EarlierPlay);
        }
        Ok(nodelocks)
    }
}
