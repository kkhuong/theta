//! The trained strategies this computer has, one a table size. They take hours to train, so they are only
//! read: `train_table` makes them.

use super::blueprint::folder;
use super::draw_three::DrawThree;
use super::error::SolveError;
use super::net::Net;
use super::rounds::SolvedRounds;
use super::spot::{Choice, Line};
use super::table::{TableSpec, TableStrategy};
use crate::rules::Street;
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

/// What is read once for a table size, and then kept.
struct Read<T>(Mutex<Vec<(usize, Arc<T>)>>);

impl<T> Read<T> {
    fn get(&self, players: usize, read: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = known.iter().find(|x| x.0 == players) {
            return Some(x.1.clone());
        }
        let new = Arc::new(read()?);
        known.push((players, new.clone()));
        Some(new)
    }
}

/// The strategy of a table of `players`. None when this computer has none that can be read.
pub fn strategy(players: usize) -> Option<Arc<TableStrategy>> {
    static READ: Read<TableStrategy> = Read(Mutex::new(Vec::new()));
    READ.get(players, || {
        let file = folder()?.join(file(players));
        TableStrategy::open_filed(TableSpec::kept(players), &file).ok()
    })
}

/// The net that says what follows draw 2, made by `scripts/badugi/draw_two_net.py`.
const NET: &str = "draw2.net";

/// That net for the strategy of a table of `players`. None when this computer has none, or it is of another game.
fn net(players: usize, strategy: &TableStrategy) -> Option<Arc<Net>> {
    static READ: Read<Net> = Read(Mutex::new(Vec::new()));
    READ.get(players, || {
        Net::open_for(strategy, &folder()?.join(NET)).ok()
    })
}

/// Solved rests kept of each sort, some hundred megabytes each.
const KEPT: usize = 2;

/// A table, the line before the solved rest, how fine, and the answer.
type Kept<T> = (usize, Vec<Choice>, f64, Arc<T>);

/// What was solved last, the latest first.
struct Solved<T>(Mutex<Vec<Kept<T>>>);

impl<T> Solved<T> {
    /// The answer after `before`, to `target` or finer: made once, as a player walks up and down in it.
    fn get(
        &self,
        players: usize,
        before: &[Choice],
        target: f64,
        make: impl FnOnce() -> Result<T, SolveError>,
    ) -> Result<Arc<T>, SolveError> {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let known = kept.iter().position(|x| x.0 == players && x.1 == before);
        let one = match known {
            Some(i) if kept[i].2 <= target => kept.remove(i),
            _ => {
                let made = (players, before.to_vec(), target, Arc::new(make()?));
                known.map(|i| kept.remove(i));
                made
            }
        };
        kept.truncate(KEPT - 1);
        kept.insert(0, one);
        Ok(kept[0].3.clone())
    }
}

/// A line whose last rounds were solved for it.
pub struct Exact {
    pub line: Line,
    /// The round it was last solved from.
    pub from: Street,
    /// What a perfect opponent wins on average from there on, as a share of the pot.
    pub off: f64,
    /// Whether `off` is of draw 1 alone, and a net's word.
    pub by_net: bool,
}

/// Whether [`exact`] solves the last rounds of `line`.
pub fn can_solve(players: usize, strategy: &TableStrategy, line: &[Choice]) -> bool {
    let from = |s| strategy.until(line, s).is_some();
    from(Street::Draw2)
        || from(Street::Draw3)
        || from(Street::Draw1) && net(players, strategy).is_some()
}

/// `line` with what comes after draw 1 solved where this computer has a net for it, what comes after draw 2 for the ranges
/// that brings, and what comes after draw 3 once more hand by hand, each to `target` of the pot, from where two players are
/// left. None where [`can_solve`] says so.
pub fn exact(
    players: usize,
    strategy: &TableStrategy,
    line: &[Choice],
    target: f64,
) -> Option<Result<Exact, SolveError>> {
    static ONE: Solved<SolvedRounds> = Solved(Mutex::new(Vec::new()));
    static TWO: Solved<SolvedRounds> = Solved(Mutex::new(Vec::new()));
    static THREE: Solved<DrawThree> = Solved(Mutex::new(Vec::new()));
    if !can_solve(players, strategy, line) {
        return None;
    }
    let spec = strategy.spec();
    let solve = || {
        let (net, mut last) = (net(players, strategy), None::<(Street, Arc<SolvedRounds>)>);
        // For the ranges that what was solved before brings, or the strategy where nothing was.
        let walk = |last: &Option<(_, Arc<SolvedRounds>)>, before: &[Choice]| match last {
            Some((_, x)) => x.walk(before),
            None => strategy.walk(before),
        };
        for (street, kept) in [(Street::Draw1, &ONE), (Street::Draw2, &TWO)] {
            let net = match (street, &net) {
                (Street::Draw1, None) => continue,
                (Street::Draw1, net) => net.as_deref(),
                _ => None,
            };
            let Some(before) = strategy.until(line, street) else {
                continue;
            };
            let start = walk(&last, before)?;
            let make = || SolvedRounds::solve(spec, before, start, net, target);
            last = Some((street, kept.get(players, before, target, make)?));
        }
        if let Some(before) = strategy.until(line, Street::Draw3) {
            let start = walk(&last, before)?;
            let make = || DrawThree::after(spec, before, start, target);
            let x = THREE.get(players, before, target, make)?;
            return Ok(Exact {
                line: x.line(line)?,
                from: Street::Draw3,
                off: x.off,
                by_net: false,
            });
        }
        let (from, x) = last.ok_or(SolveError::NotADecision)?;
        Ok(Exact {
            line: x.line(line)?,
            from,
            off: x.off,
            by_net: from == Street::Draw1,
        })
    };
    Some(solve())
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
            let spot = s.line(&line).and_then(Line::spot).unwrap();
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
