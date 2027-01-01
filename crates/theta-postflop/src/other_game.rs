//! A file whose numbers are not those of the game its settings build here: nothing of it is put in.

use std::fmt;
use theta_runtime::error::Case;
use theta_runtime::fault::{said, Fault};

#[derive(Clone, Debug, PartialEq)]
pub enum OtherGame {
    // The game was built for it in another way than the file's.
    Isomorphism,
    DeadRivers { in_the_file: bool },
    /// Averages of two weights do not mix.
    Averages { file: &'static str, here: &'static str },
    /// The compact storage has the last iterate only.
    AveragesIntoCompact { path: String },
    // The settings give another tree today.
    /// `file`, `today`: how many decisions, and the first that differs. `again`: how it is solved again, where there is more to say.
    Tree { file: (usize, String), today: (usize, String), again: &'static str },
    /// A decision with other numbers of actions and hands.
    Decision { path: String, file: (usize, usize), today: (usize, usize) },
    /// The same decisions of another game (ranges, amounts, prizes).
    Fingerprint { file: String, today: String },
    /// The rows are by place.
    OrderOfHands,
}

impl fmt::Display for OtherGame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use OtherGame::*;
        match self {
            Isomorphism => f.write_str("the file was saved from a game with the other isomorphism setting"),
            DeadRivers { in_the_file } => {
                let on = if *in_the_file { "on" } else { "off" };
                write!(f, "the file was saved from a game with dead-card rivers {on} (THETA_DEAD_RIVERS=0 turns them off); build the game with them {on} (Game::with_dead_rivers)")
            }
            Averages { file, here } => write!(f, "the file was solved with algorithm {file}, this game uses {here}: averages of two weights do not mix"),
            AveragesIntoCompact { path } => {
                write!(f, "{path}: the file holds average strategies, the compact storage only a last iterate in 8 bits: open it with another storage")
            }
            Tree { file: (n, theirs), today: (m, ours), again } => write!(
                f,
                "the file was solved on another tree ({n} decisions) than its settings give today ({m}): the first decision that differs is {theirs} in the file and {ours} today. Solve it again{again}"
            ),
            Decision { path, file, today } => write!(
                f,
                "the file was solved on another tree than its settings give today: the decision at {path} has {} actions and {} hands in the file, {} and {} today",
                file.0, file.1, today.0, today.1
            ),
            Fingerprint { file, today } => f.write_str(&theta_runtime::answers::another("game", today, &file.as_str().into())),
            OrderOfHands => f.write_str("the file has its hands in another order than this Theta: update Theta"),
        }
    }
}

impl std::error::Error for OtherGame {}

impl Case for OtherGame {
    fn fault(&self) -> Option<Fault> {
        use OtherGame::*;
        match self {
            Isomorphism | DeadRivers { .. } | Averages { .. } | AveragesIntoCompact { .. } => None,
            Tree { .. } | Decision { .. } | Fingerprint { .. } => Some(said::file_tree()),
            OrderOfHands => Some(said::file_version(Some(true))),
        }
    }
}

/// Refuses a list of decisions (`file`) that is not the tree's (`today`).
pub(crate) fn same_tree<'a>(file: &[String], today: impl ExactSizeIterator<Item = &'a String> + Clone, again: &'static str) -> Result<(), OtherGame> {
    if file.len() == today.len() && today.clone().eq(file) {
        return Ok(());
    }
    let i = today.clone().zip(file).take_while(|(a, b)| a == b).count();
    let named = |p: Option<&String>| p.map_or("none".to_string(), String::clone);
    Err(OtherGame::Tree { file: (file.len(), named(file.get(i))), today: (today.len(), named(today.clone().nth(i))), again })
}
