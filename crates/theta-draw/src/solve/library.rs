//! The trained strategies this computer has, one a table size. They take hours to train, so they are only
//! read: `train_table` makes them.

use super::blueprint::folder;
use super::draw_three::DrawThree;
use super::error::SolveError;
use super::spot::Choice;
use super::table::{TableSpec, TableStrategy};
use crate::MAX_PLAYERS;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The file of the strategy of [`TableSpec::kept`].
pub fn file(players: usize) -> String {
    format!("{players}max.bin")
}

/// Table sizes `folder` has a file for.
fn sizes_in(folder: &Path) -> Vec<usize> {
    (2..=MAX_PLAYERS)
        .filter(|&n| folder.join(file(n)).is_file())
        .collect()
}

/// Table sizes there is a strategy for.
pub fn sizes() -> Vec<usize> {
    folder().map_or_else(Vec::new, |f| sizes_in(&f))
}

/// The strategy of a table of `players`, read once. None when this computer has none that can be read.
pub fn strategy(players: usize) -> Option<Arc<TableStrategy>> {
    static READ: Mutex<Vec<(usize, Arc<TableStrategy>)>> = Mutex::new(Vec::new());
    let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = read.iter().find(|s| s.0 == players) {
        return Some(s.1.clone());
    }
    let s = Arc::new(
        TableStrategy::open_filed(TableSpec::kept(players), &folder()?.join(file(players))).ok()?,
    );
    read.push((players, s.clone()));
    Some(s)
}

/// Rounds after draw 3 kept, some hundred megabytes each.
const ROUNDS: usize = 2;
type Round = (usize, Vec<Choice>, Arc<DrawThree>);

/// The exact betting after `before` ([`draw_three::before`]), to `target` of the pot or better. Solved once: a player
/// walks up and down in it.
///
/// [`draw_three::before`]: super::draw_three::before
pub fn after_draw_three(
    players: usize,
    strategy: &TableStrategy,
    before: &[Choice],
    target: f64,
) -> Result<Arc<DrawThree>, SolveError> {
    static SOLVED: Mutex<Vec<Round>> = Mutex::new(Vec::new());
    let mut solved = SOLVED.lock().unwrap_or_else(|e| e.into_inner());
    let round = match solved.iter().position(|r| r.0 == players && r.1 == before) {
        Some(i) if solved[i].2.off <= target => solved.remove(i),
        known => {
            let round = DrawThree::solve(strategy, before, target)?;
            known.map(|i| solved.remove(i));
            (players, before.to_vec(), Arc::new(round))
        }
    };
    solved.truncate(ROUNDS - 1);
    solved.insert(0, round);
    Ok(solved[0].2.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sizes_with_a_file_are_offered() {
        let dir = theta_runtime::tempdir::TempDir::new("badugi-library");
        assert!(sizes_in(dir.path()).is_empty());
        for n in [2, 3, 5] {
            std::fs::write(dir.path().join(file(n)), b"").unwrap();
        }
        assert_eq!(sizes_in(dir.path()), [2, 3, 5]);
    }

    /// How long a strategy takes to open and its first decisions to read. FILE, PLAYERS.
    #[test]
    #[ignore = "needs a trained file"]
    fn opening_times() {
        use crate::rules::BetAction::{Call, Fold, Raise};
        use crate::solve::spot::Choice::{Bet, Draw};
        let players: usize = std::env::var("PLAYERS").unwrap().parse().unwrap();
        let at = std::time::Instant::now();
        let s = TableStrategy::open_filed(
            TableSpec::kept(players),
            Path::new(&std::env::var("FILE").unwrap()),
        )
        .unwrap();
        eprintln!("opened in {:?}, {} passes", at.elapsed(), s.passes());
        let mut line = vec![Bet(Fold); players - 3];
        for next in [
            None,
            Some(Bet(Raise)),
            Some(Bet(Fold)),
            Some(Bet(Call)),
            Some(Draw(1)),
            Some(Draw(0)),
        ] {
            line.extend(next);
            let at = std::time::Instant::now();
            let spot = s.spot(&line).unwrap();
            eprintln!(
                "{} {} {:?}: {:.1}% unseen, {:?}",
                spot.actor.word(),
                spot.street.word(),
                at.elapsed(),
                100.0 * spot.unseen,
                spot.players.iter().map(|p| p.word()).collect::<Vec<_>>()
            );
        }
    }
}
