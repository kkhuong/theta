//! What works in this program or waits to: one [`Work`] for each, whatever keeps it (theta-api's jobs and live hands, theta-study's report queue).
//! Each is read where it lives; `GET /api/jobs` puts them into one list, so that a page asks one thing to show them and stop them.

use crate::amount::big_blinds_text;
use serde::{Deserialize, Serialize};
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
    /// What it works on, in a few words ([`about`]).
    pub about: Option<String>,
    /// The chips of a spot after the flop is dealt: two solves of one board are told apart by them.
    pub amounts: Option<Amounts>,
    pub state: State,
    /// Told to stop, and not at its next look yet. (Beside `state`, not in it: who waits while that is "running" goes on waiting.)
    pub stopping: bool,
    /// When it began, in ms since 1970; None: it waits.
    pub started: Option<u64>,
    /// Somebody waits for its answer: it ends when they go, and is off the list once it is over.
    pub caller_waits: bool,
    pub progress: Option<Value>,
}

/// In the chips of the question.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Amounts {
    pub pot: f64,
    /// What the players have behind: the least and the most of them.
    pub least_behind: Option<f64>,
    pub most_behind: Option<f64>,
    /// None: the question does not say it.
    pub big_blind: Option<f64>,
}

/// What a work was asked.
#[derive(Clone, Debug, Serialize)]
pub struct Question {
    pub operation: String,
    pub arguments: Value,
}

/// A time as [`Work::started`] has it.
pub fn since_1970(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The newest first, and before them what waits.
pub fn newest_first(list: &mut [Work]) {
    list.sort_by_key(|w| std::cmp::Reverse(w.started.unwrap_or(u64::MAX)));
}

/// What the arguments of an operation say of the spot, whichever operation it is.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Spot {
    board: Option<String>,
    seats: Seats,
    players: Vec<Player>,
    stacks: Vec<f64>,
    big_blind: Option<f64>,
    pot: Value,
    stack: Value,
    path: Option<String>,
    file: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Seats {
    oop: Option<String>,
    ip: Option<String>,
    in_pot: Vec<String>,
}

#[derive(Deserialize)]
struct Player {
    name: Option<String>,
    #[serde(default)]
    stack: Value,
}

/// What a question is about, for a line in a list: "Kh7d2c, BB and BTN", "6 players, 12 to 30 bb", or the file it reads. None where it says nothing of
/// the kind (a question to a spot that is open already).
pub fn about(arguments: &Value) -> Option<String> {
    // (Arguments of another shape are some other operation's.)
    let spot = Spot::deserialize(arguments).unwrap_or_default();
    let who = match (spot.seats.oop, spot.seats.ip) {
        (Some(oop), Some(ip)) => vec![oop, ip],
        _ if !spot.seats.in_pot.is_empty() => spot.seats.in_pot,
        _ => spot
            .players
            .into_iter()
            .filter_map(|player| player.name)
            .collect(),
    };
    let parts = [
        spot.board.filter(|board| !board.trim().is_empty()),
        names(&who),
        table(&spot.stacks, spot.big_blind),
    ];
    let said: Vec<String> = parts.into_iter().flatten().collect();
    if said.is_empty() {
        return spot
            .path
            .or(spot.file)
            .and_then(|file_path| Some(file_path.rsplit(['/', '\\']).next()?.to_string()));
    }
    Some(said.join(", "))
}

/// The pot and the stacks of a question; None where it names no pot.
pub fn amounts(arguments: &Value) -> Option<Amounts> {
    let spot = Spot::deserialize(arguments).ok()?;
    let players = spot.players.iter().map(|player| &player.stack);
    let behind = || {
        players
            .clone()
            .chain([&spot.stack])
            .filter_map(Value::as_f64)
    };
    Some(Amounts {
        pot: spot.pot.as_f64()?,
        least_behind: behind().reduce(f64::min),
        most_behind: behind().reduce(f64::max),
        big_blind: spot.big_blind,
    })
}

/// "SB, BB and BTN".
fn names(who: &[String]) -> Option<String> {
    let (last, others) = who.split_last()?;
    Some(if others.is_empty() {
        last.clone()
    } else {
        format!("{} and {last}", others.join(", "))
    })
}

/// "6 players, 12 to 30 bb".
fn table(stacks: &[f64], big_blind: Option<f64>) -> Option<String> {
    let least = stacks.iter().copied().reduce(f64::min)?;
    let most = stacks.iter().copied().fold(least, f64::max);
    let players = format!("{} players", stacks.len());
    let Some(big_blind) = big_blind.filter(|size| *size > 0.0) else {
        return Some(players);
    };
    let [least, most] = [least, most].map(|stack| big_blinds_text(stack / big_blind));
    Some(if least == most {
        format!("{players}, {least} bb")
    } else {
        format!("{players}, {least} to {most} bb")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_question_says_what_it_is_about() {
        for (arguments, said) in [
            (
                json!({"board": "Kh7d2c", "pot": 6, "seats": {"oop": "BB", "ip": "BTN"}}),
                Some("Kh7d2c, BB and BTN"),
            ),
            (json!({"board": "Kh7d2c", "pot": 6}), Some("Kh7d2c")),
            (
                json!({"board": "Kh7d2c", "players": [{"name": "SB"}, {"name": "BB"}, {"name": "BTN"}]}),
                Some("Kh7d2c, SB, BB and BTN"),
            ),
            (
                json!({"stacks": [1500, 1500, 1500], "big_blind": 100}),
                Some("3 players, 15 bb"),
            ),
            (
                json!({"stacks": [1250, 3000], "big_blind": 100}),
                Some("2 players, 12.5 to 30 bb"),
            ),
            (
                json!({"path": "/home/me/hands/final.theta", "threads": 2}),
                Some("final.theta"),
            ),
            (
                json!({"path": "C:\\hands\\final.theta"}),
                Some("final.theta"),
            ),
            (json!({"handle": "pf1", "line": "r:0"}), None),
            (json!({"players": 6}), None),
        ] {
            assert_eq!(about(&arguments).as_deref(), said, "{arguments}");
        }
    }

    #[test]
    fn a_question_says_its_pot_and_stacks() {
        let of = |arguments: Value| {
            amounts(&arguments).map(|a| (a.pot, a.least_behind, a.most_behind, a.big_blind))
        };
        assert_eq!(
            of(json!({"pot": 10, "stack": 60, "big_blind": 2})),
            Some((10.0, Some(60.0), Some(60.0), Some(2.0)))
        );
        assert_eq!(
            of(json!({"pot": 9, "players": [{"stack": 30}, {"stack": 12.5}]})),
            Some((9.0, Some(12.5), Some(30.0), None))
        );
        assert_eq!(of(json!({"stacks": [1500, 1500], "big_blind": 100})), None);
    }
}
