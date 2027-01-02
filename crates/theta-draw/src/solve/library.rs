//! The trained strategies this computer has, one for a table size and a stack. They take hours to train, so they are only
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

/// A table a strategy is of: how many are dealt in, and the stack of each in big blinds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Table {
    pub players: usize,
    pub big_blinds: u32,
}

impl Table {
    /// The table Theta shows when nobody asks for another stack ([`TableSpec::kept`]).
    pub fn usual(players: usize) -> Table {
        let setup = TableSpec::kept(players).setup;
        Table {
            players,
            big_blinds: setup.stacks[0] / setup.stakes.big_blind(),
        }
    }

    pub fn spec(self) -> TableSpec {
        TableSpec::kept_with(self.players, self.big_blinds)
    }

    /// The name of its file: `3max.bin`, and with another stack than usual `2max-12bb.bin`.
    pub fn file(self) -> String {
        let Table {
            players,
            big_blinds,
        } = self;
        if self == Self::usual(players) {
            format!("{players}max.bin")
        } else {
            format!("{players}max-{big_blinds}bb.bin")
        }
    }

    /// The table of a file of that name.
    fn of_file(name: &str) -> Option<Table> {
        let (players, rest) = name.strip_suffix(".bin")?.split_once("max")?;
        let players = players
            .parse()
            .ok()
            .filter(|n| (2..=MAX_PLAYERS).contains(n))?;
        let table = match rest.strip_prefix('-') {
            None => Self::usual(players),
            Some(stack) => Table {
                players,
                big_blinds: stack.strip_suffix("bb")?.parse().ok()?,
            },
        };
        // A name with a zero too many, or the usual stack spelled out, is none of ours.
        (table.big_blinds > 0 && table.file() == name).then_some(table)
    }
}

/// The tables `folder` has a file for, small ones and short stacks first.
fn tables_in(folder: &Path) -> Vec<Table> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let files = files.filter(|x| x.path().is_file());
    let mut all: Vec<Table> = files
        .filter_map(|x| Table::of_file(x.file_name().to_str()?))
        .collect();
    all.sort_unstable_by_key(|t| (t.players, t.big_blinds));
    all
}

/// The tables there is a strategy for.
pub fn tables() -> Vec<Table> {
    folder().map_or_else(Vec::new, |f| tables_in(&f))
}

/// The one of `tables` that is played like `asked`: itself, or where nobody can be all in any other of that sort.
pub fn played_like(asked: Table, tables: &[Table]) -> Option<Table> {
    let deep = |t: &&Table| t.players == asked.players && t.spec().never_all_in();
    let same = tables.iter().find(|t| **t == asked);
    same.or_else(|| {
        let asked_deep = asked.spec().never_all_in();
        tables.iter().find(|t| asked_deep && deep(t))
    })
    .copied()
}

/// What is read once for a table, and then kept.
struct Read<T>(Mutex<Vec<(Table, Arc<T>)>>);

impl<T> Read<T> {
    fn get(&self, table: Table, read: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
        let mut known = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = known.iter().find(|x| x.0 == table) {
            return Some(x.1.clone());
        }
        let new = Arc::new(read()?);
        known.push((table, new.clone()));
        Some(new)
    }
}

/// The strategy of `table`. None when this computer has none that can be read.
pub fn strategy(table: Table) -> Option<Arc<TableStrategy>> {
    static READ: Read<TableStrategy> = Read(Mutex::new(Vec::new()));
    READ.get(table, || {
        let file = folder()?.join(table.file());
        TableStrategy::open_filed(table.spec(), &file).ok()
    })
}

/// The net that says what follows draw 2, made by `scripts/badugi/draw_two_net.py`.
const NET: &str = "draw2.net";

/// That net for the strategy of `table`. None when this computer has none, or it is of another game.
fn net(table: Table, strategy: &TableStrategy) -> Option<Arc<Net>> {
    static READ: Read<Net> = Read(Mutex::new(Vec::new()));
    READ.get(table, || Net::open_for(strategy, &folder()?.join(NET)).ok())
}

/// Solved rests kept of each sort, some hundred megabytes each.
const KEPT: usize = 2;

/// A table, the line before the solved rest, how fine, and the answer.
type Kept<T> = (Table, Vec<Choice>, f64, Arc<T>);

/// What was solved last, the latest first.
struct Solved<T>(Mutex<Vec<Kept<T>>>);

impl<T> Solved<T> {
    /// The answer after `before`, to `target` or finer: made once, as a player walks up and down in it.
    fn get(
        &self,
        table: Table,
        before: &[Choice],
        target: f64,
        make: impl FnOnce() -> Result<T, SolveError>,
    ) -> Result<Arc<T>, SolveError> {
        let mut kept = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let known = kept.iter().position(|x| x.0 == table && x.1 == before);
        let one = match known {
            Some(i) if kept[i].2 <= target => kept.remove(i),
            _ => {
                let made = (table, before.to_vec(), target, Arc::new(make()?));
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
    /// What the player who could win more by playing otherwise from there on still could, as a share of the pot.
    pub off: f64,
    /// Whether `off` is of draw 1 alone, and a net's word.
    pub by_net: bool,
}

/// Whether [`exact`] solves the last rounds of `line`.
pub fn can_solve(table: Table, strategy: &TableStrategy, line: &[Choice]) -> bool {
    let from = |s| strategy.until(line, s).is_some();
    from(Street::Draw2)
        || from(Street::Draw3)
        || from(Street::Draw1) && net(table, strategy).is_some()
}

/// `line` with what comes after draw 1 solved where this computer has a net for it, what comes after draw 2 for the ranges
/// that brings, and what comes after draw 3 once more hand by hand, each to `target` of the pot, from where two players are
/// left. None where [`can_solve`] says so.
pub fn exact(
    table: Table,
    strategy: &TableStrategy,
    line: &[Choice],
    target: f64,
) -> Option<Result<Exact, SolveError>> {
    static ONE: Solved<SolvedRounds> = Solved(Mutex::new(Vec::new()));
    static TWO: Solved<SolvedRounds> = Solved(Mutex::new(Vec::new()));
    static THREE: Solved<DrawThree> = Solved(Mutex::new(Vec::new()));
    if !can_solve(table, strategy, line) {
        return None;
    }
    let spec = strategy.spec();
    let solve = || {
        let (net, mut last) = (net(table, strategy), None::<(Street, Arc<SolvedRounds>)>);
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
            last = Some((street, kept.get(table, before, target, make)?));
        }
        if let Some(before) = strategy.until(line, Street::Draw3) {
            let start = walk(&last, before)?;
            let make = || DrawThree::after(spec, before, start, target);
            let x = THREE.get(table, before, target, make)?;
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
    fn only_tables_with_a_file_are_offered() {
        let dir = theta_runtime::tempdir::TempDir::new("badugi-library");
        assert!(tables_in(dir.path()).is_empty());
        for name in [
            "5max.bin",
            "2max-12bb.bin",
            "2max.bin",
            "2max-60bb.bin",
            "2max-8bb.bin",
            // None of ours.
            "2max-20bb.bin",
            "2max-08bb.bin",
            "2max-0bb.bin",
            "9max.bin",
            "3max-x.bin",
            "draw2.net",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
        }
        let all = tables_in(dir.path());
        let of = |(players, big_blinds)| Table {
            players,
            big_blinds,
        };
        assert_eq!(all, [(2, 8), (2, 12), (2, 20), (2, 60), (5, 40)].map(of));
        for t in &all {
            assert_eq!(Table::of_file(&t.file()), Some(*t));
        }
        // Nobody is all in above 48 big blinds at 2-max, or above 24 with a cap of four bets.
        let like = |t| played_like(of(t), &all);
        assert_eq!(like((2, 12)), Some(of((2, 12))));
        assert_eq!(like((2, 49)), Some(of((2, 60))));
        assert_eq!(like((2, 48)), None);
        assert_eq!(like((2, 30)), None);
        assert_eq!(like((5, 25)), Some(of((5, 40))));
        assert_eq!(like((5, 24)), None);
        assert_eq!(like((3, 100)), None);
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
