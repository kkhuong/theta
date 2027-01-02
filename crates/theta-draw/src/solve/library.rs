//! The trained strategies this computer has, one for a table size and a stack. They take hours to train, so they are only
//! read: `train_table` makes them.

use super::blueprint::folder;
use super::draw_three::DrawThree;
use super::error::SolveError;
pub use super::net::Net;
use super::rounds::SolvedRounds;
use super::spot::{Choice, Line};
use super::stop::go_on;
use super::table::{TableSpec, TableStrategy};
use crate::rules::Street;
use crate::MAX_PLAYERS;
use std::hash::Hash;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError, Weak};
use std::time::{Duration, SystemTime};
use theta_runtime::err;
use theta_runtime::error::Error;
use theta_runtime::registry::{Limits, Registry};

/// A table a strategy is of: how many are dealt in, and the stack of each in big blinds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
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
            .filter(|number| (2..=MAX_PLAYERS).contains(number))?;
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

/// Whether a file of that name is read from [`kept_in`]: a table's strategy, or the net.
pub fn reads(name: &str) -> bool {
    name == NET || Table::of_file(name).is_some()
}

/// The folder of this computer the strategies are read from. None when nothing may be kept.
pub fn kept_in() -> Option<std::path::PathBuf> {
    folder()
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
    folder().map_or_else(Vec::new, |folder| tables_in(&folder))
}

/// The one of `tables` that is played like `asked`: itself, or where nobody can be all in any other of that sort.
pub fn played_like(asked: Table, tables: &[Table]) -> Option<Table> {
    let deep = |table: &&Table| table.players == asked.players && table.spec().never_all_in();
    let same = tables.iter().find(|table| **table == asked);
    same.or_else(|| {
        let asked_deep = asked.spec().never_all_in();
        tables.iter().find(|table| asked_deep && deep(table))
    })
    .copied()
}

/// A value that is made by one caller while the others who want it wait, and nobody else does.
struct Slot<T>(Mutex<Option<T>>);

/// How often who waits for another's work looks whether it was told to stop.
const PATIENCE: Duration = Duration::from_millis(50);

impl<T> Slot<T> {
    fn wait(&self) -> Result<MutexGuard<'_, Option<T>>, SolveError> {
        loop {
            match self.0.try_lock() {
                Ok(held) => return Ok(held),
                // Whoever broke off left the value as it was.
                Err(TryLockError::Poisoned(held)) => return Ok(held.into_inner()),
                Err(TryLockError::WouldBlock) => go_on()?,
            }
            std::thread::sleep(PATIENCE);
        }
    }
}

type Kept<K, T> = Registry<K, Arc<Slot<T>>>;

/// What this process keeps in memory of one sort: the `most` that were used last, those in use aside.
fn kept<K: Eq + Hash + Clone + Send + Sync + 'static, T: Send + 'static>(
    name: &'static str,
    most: usize,
) -> &'static Kept<K, T> {
    let limits = Limits {
        max_entries: most,
        max_bytes: 0,
        idle: Some(Duration::from_secs(3600)),
    };
    Registry::new(name, limits)
        .in_use(|x| Arc::strong_count(x) > 1)
        .global()
}

fn slot<K: Eq + Hash + Clone + Send + 'static, T: Send + 'static>(
    of: &Kept<K, T>,
    key: K,
) -> Arc<Slot<T>> {
    of.get_or_insert_with(key, || (Arc::new(Slot(Mutex::new(None))), 0))
}

/// Tells a file from the one that stood there before.
type Stamp = (u64, Option<SystemTime>);

/// What a file says, or why it cannot be read: looked at again only when it is another file.
type Filed<T> = (Stamp, Result<Arc<T>, Error>);

fn filed<T>(
    slot: &Slot<Filed<T>>,
    path: &Path,
    read: impl FnOnce() -> Result<T, Error>,
) -> Result<Option<Arc<T>>, Error> {
    let Ok(about) = std::fs::metadata(path) else {
        return Ok(None);
    };
    let stamp = (about.len(), about.modified().ok());
    let mut known = slot.wait()?;
    let now = match known.take() {
        Some(known) if known.0 == stamp => known.1,
        _ => read().map(Arc::new),
    };
    *known = Some((stamp, now.clone()));
    now.map(Some)
}

/// The strategy of `table`. None when this computer has no file of it, an error when it has one that cannot be read.
pub fn strategy(table: Table) -> Result<Option<Arc<TableStrategy>>, Error> {
    static READ: OnceLock<&Kept<Table, Filed<TableStrategy>>> = OnceLock::new();
    let Some(folder) = folder() else {
        return Ok(None);
    };
    let slot = slot(READ.get_or_init(|| kept("badugi.tables", 6)), table);
    let path = folder.join(table.file());
    filed(&slot, &path, || {
        TableStrategy::open_filed(table.spec(), &path)
            .map_err(|error| err!("{} cannot be read: {error}", table.file()))
    })
}

/// The net that says what follows draw 2, made by `scripts/badugi/draw_two_net.py`.
const NET: &str = "draw2.net";

/// That net for `strategy`. None when this computer has none, or it is of another game; an error when its file cannot be read.
pub fn net(strategy: &TableStrategy) -> Result<Option<Arc<Net>>, Error> {
    static READ: OnceLock<&Kept<u64, Filed<Net>>> = OnceLock::new();
    let Some(folder) = folder().filter(|_| Net::knows(strategy)) else {
        return Ok(None);
    };
    // One for all tables whose hands fall into the same buckets.
    let slot = slot(
        READ.get_or_init(|| kept("badugi.nets", 2)),
        strategy.buckets_print(),
    );
    let path = folder.join(NET);
    filed(&slot, &path, || {
        Net::open_for(strategy, &path).map_err(|error| err!("{NET} cannot be used: {error}"))
    })
}

/// The strategy and the net a rest was solved from: what was solved from others is another answer.
#[derive(Clone)]
struct Source {
    strategy: Weak<TableStrategy>,
    net: Option<Weak<Net>>,
}

impl PartialEq for Source {
    fn eq(&self, other: &Source) -> bool {
        let nets = match (&self.net, &other.net) {
            (Some(one), Some(other_net)) => one.ptr_eq(other_net),
            (one, other_net) => one.is_none() && other_net.is_none(),
        };
        nets && self.strategy.ptr_eq(&other.strategy)
    }
}

/// A solved rest, how fine it was asked for and what it was solved from.
type Solved<T> = (f64, Source, Arc<T>);

/// Rests that were solved, by the table and the line before them.
type Rests<T> = Kept<(Table, Vec<Choice>), Solved<T>>;

/// Solved rests kept of each sort, some hundred megabytes each.
const KEPT: usize = 2;

/// The answer after `before`, to `target` or finer: made once, as a player walks up and down in it.
fn rest<T: Send + Sync + 'static>(
    of: &Rests<T>,
    table: Table,
    source: &Source,
    before: &[Choice],
    target: f64,
    make: impl FnOnce() -> Result<T, SolveError>,
) -> Result<Arc<T>, SolveError> {
    let slot = slot(of, (table, before.to_vec()));
    let mut known = slot.wait()?;
    match &*known {
        Some((fine, from, rest)) if *fine <= target && from == source => Ok(rest.clone()),
        _ => {
            let made = Arc::new(make()?);
            *known = Some((target, source.clone(), made.clone()));
            Ok(made)
        }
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

/// Draw 1 is solved with a net only where the line comes up less often than this. Training has seen the others so often that
/// it plays them better than the net's error allows (results/badugi_draw_two_card_2027-01-01).
const RARE: f64 = 0.01;

/// How much of `line` comes before the betting after draw 1, where that is to be solved.
fn until_draw_one<'a>(strategy: &TableStrategy, line: &'a [Choice]) -> Option<&'a [Choice]> {
    let before = strategy.until(line, Street::Draw1)?;
    let steps = strategy.walk(before).ok()?.steps;
    let often: f64 = steps.iter().map(|x| x.mix[x.took]).product();
    (often < RARE).then_some(before)
}

/// Whether [`exact`] solves the last rounds of `line`.
pub fn can_solve(strategy: &TableStrategy, net: Option<&Net>, line: &[Choice]) -> bool {
    let from = |s| strategy.until(line, s).is_some();
    from(Street::Draw2)
        || from(Street::Draw3)
        || net.is_some() && until_draw_one(strategy, line).is_some()
}

/// `line` with what comes after draw 1 solved where the line is rare and this computer has a net for it, what comes after draw 2 for the ranges
/// that brings, and what comes after draw 3 once more hand by hand, each to `target` of the pot, from where two players are
/// left. None where [`can_solve`] says so. Told to stop, it leaves off with [`SolveError::Stopped`].
pub fn exact(
    table: Table,
    strategy: &Arc<TableStrategy>,
    net: Option<&Arc<Net>>,
    line: &[Choice],
    target: f64,
    values: bool,
) -> Option<Result<Exact, SolveError>> {
    static ROUNDS: OnceLock<[&Rests<SolvedRounds>; 2]> = OnceLock::new();
    static LAST: OnceLock<&Rests<DrawThree>> = OnceLock::new();
    let source = Source {
        strategy: Arc::downgrade(strategy),
        net: net.map(Arc::downgrade),
    };
    let net = net.map(|net| &**net);
    if !can_solve(strategy, net, line) {
        return None;
    }
    let rounds =
        ROUNDS.get_or_init(|| ["badugi.draw1", "badugi.draw2"].map(|name| kept(name, KEPT)));
    let spec = strategy.spec();
    let solve = || {
        let mut last = None::<(Street, Arc<SolvedRounds>)>;
        // For the ranges that what was solved before brings, or the strategy where nothing was.
        let walk = |last: &Option<(_, Arc<SolvedRounds>)>, before: &[Choice]| match last {
            Some((_, solved)) => solved.walk(before),
            None => strategy.walk(before),
        };
        for (street, of) in [Street::Draw1, Street::Draw2].into_iter().zip(rounds) {
            let net = match (street, net) {
                (Street::Draw1, None) => continue,
                (Street::Draw1, net) => net,
                _ => None,
            };
            let before = match street {
                Street::Draw1 => until_draw_one(strategy, line),
                _ => strategy.until(line, street),
            };
            let Some(before) = before else {
                continue;
            };
            let start = walk(&last, before)?;
            let make = || SolvedRounds::solve(spec, before, start, net, target);
            last = Some((street, rest(of, table, &source, before, target, make)?));
        }
        if let Some(before) = strategy.until(line, Street::Draw3) {
            let start = walk(&last, before)?;
            let make = || DrawThree::after(spec, before, start, target);
            let of = LAST.get_or_init(|| kept("badugi.draw3", KEPT));
            let solved = rest(of, table, &source, before, target, make)?;
            return Ok(Exact {
                line: solved.line(line, values)?,
                from: Street::Draw3,
                off: solved.off,
                by_net: false,
            });
        }
        let (from, solved) = last.ok_or(SolveError::NotADecision)?;
        Ok(Exact {
            line: solved.line(line, values)?,
            from,
            off: solved.off,
            by_net: from == Street::Draw1,
        })
    };
    Some(solve())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::BetAction;
    use crate::solve::table::TableTrainer;
    use std::cell::Cell;
    use std::sync::atomic::AtomicBool;
    use theta_runtime::control::{self, Control};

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

    /// Work that was told to stop before it began.
    fn told_to_stop() -> Control {
        Control {
            cancel: Arc::new(AtomicBool::new(true)),
            ..Default::default()
        }
    }

    #[test]
    fn who_waits_for_a_rest_can_leave_and_other_rests_are_not_held_up() {
        let of: &Rests<u32> = kept("badugi.test-rests", KEPT);
        let table = Table::usual(3);
        let trained = |passes| {
            let mut t = TableTrainer::new(TableSpec::whole_hand(2, 40, 1)).unwrap();
            t.train(passes, 1);
            Arc::new(t.strategy())
        };
        let (strategy, newer) = (trained(1), trained(2));
        let source = |s| Source {
            strategy: Arc::downgrade(s),
            net: None,
        };
        let (from, from_newer) = (&source(&strategy), &source(&newer));
        let other = [Choice::Bet(BetAction::Fold)];
        rest(of, table, from, &[], 0.01, || {
            std::thread::scope(|s| {
                let same = || {
                    control::under(told_to_stop(), || {
                        rest(of, table, from, &[], 0.01, || Ok(2))
                    })
                };
                let left = s.spawn(same).join().unwrap();
                assert!(matches!(left, Err(SolveError::Stopped)));
                let made = s.spawn(|| rest(of, table, from, &other, 0.01, || Ok(3)));
                assert_eq!(*made.join().unwrap().unwrap(), 3);
            });
            Ok(1)
        })
        .unwrap();
        // Kept for who asks for no more, made anew for who does, and not lost where that one leaves off.
        let again = |target, x| rest(of, table, from, &[], target, || x).map(|x| *x);
        assert_eq!(again(0.02, Ok(4)).unwrap(), 1);
        assert!(again(0.001, Err(SolveError::Stopped)).is_err());
        assert_eq!(again(0.01, Ok(5)).unwrap(), 1);
        assert_eq!(again(0.001, Ok(6)).unwrap(), 6);
        // Nor for another strategy of the same table.
        let new = rest(of, table, from_newer, &[], 0.01, || Ok(7));
        assert_eq!(*new.unwrap(), 7);
    }

    #[test]
    fn a_damaged_file_is_named_once_and_read_again_when_it_is_another() {
        let dir = theta_runtime::tempdir::TempDir::new("badugi-filed");
        let (path, slot) = (dir.path().join("x"), Slot(Mutex::new(None)));
        let reads = Cell::new(0);
        let read = || {
            filed(&slot, &path, || {
                reads.set(reads.get() + 1);
                let text = std::fs::read_to_string(&path).unwrap();
                text.parse::<u32>().map_err(|e| err!("{e}"))
            })
        };
        assert!(matches!(read(), Ok(None)));
        std::fs::write(&path, "broken").unwrap();
        assert!(read().is_err() && read().is_err());
        assert_eq!(reads.get(), 1);
        std::fs::write(&path, "12").unwrap();
        assert_eq!(read().unwrap(), Some(Arc::new(12)));
        assert_eq!(read().unwrap(), Some(Arc::new(12)));
        assert_eq!(reads.get(), 2);
    }

    #[test]
    fn draw_one_is_solved_only_where_a_line_is_rare() {
        use crate::solve::draw_three::tests::most_played;
        let mut t = TableTrainer::new(TableSpec::whole_hand(2, 400, 1)).unwrap();
        t.train(200, 2);
        let s = t.strategy();
        let often = |line: &[Choice]| -> f64 {
            let steps = s.walk(line).unwrap().steps;
            steps.iter().map(|x| x.mix[x.took]).product()
        };
        let usual = most_played(&s, Street::Draw1);
        assert!(often(&usual) > RARE);
        assert_eq!(until_draw_one(&s, &usual), None);
        // The same betting, with the draws least made.
        let bets = usual.len() - 2;
        let draws = (0..=4).flat_map(|a| (0..=4).map(move |b| [a, b].map(Choice::Draw)));
        let lines = draws.map(|d| [&usual[..bets], &d].concat());
        let rare: Vec<_> = lines
            .filter(|x| s.walk(x).is_ok() && often(x) < RARE)
            .collect();
        assert!(!rare.is_empty());
        for x in rare {
            assert_eq!(until_draw_one(&s, &x), Some(&x[..]));
        }
    }
}
