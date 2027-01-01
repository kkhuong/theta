//! Who sits where in a call of three or more players, and whether they can and are listed as they act: of a call, and of the words of a file.

use super::Warning;
use serde::Deserialize;
use serde_json::Value;
use theta_preflop::positions::{Position, Table, WrongSeats};
use theta_runtime::error::Error;
use theta_study::spots::bunching::{nobody_folded, wrong_seats, Seats};

/// The words of a call that say it. (The others are not read.)
#[derive(Deserialize)]
pub(super) struct WhoSits {
    pub players: Vec<Person>,
    #[serde(default)]
    pub seats: Option<Seats>,
    #[serde(default)]
    pub table_stacks: Option<Vec<Value>>,
    #[serde(default)]
    pub bunching: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct Person {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub seat: Option<usize>,
}

/// A call's `seats`, with the number dealt in where `bunching` says that nobody folded: everybody is in the pot.
pub fn with_nobody_folded(seats: Option<Seats>, bunching: Option<&Value>, in_the_pot: usize) -> Option<Seats> {
    if !bunching.is_some_and(nobody_folded) {
        return seats;
    }
    let seats = seats.unwrap_or_default();
    Some(Seats { players: seats.players.or(Some(in_the_pot)), ..seats })
}

/// Refuses a call of three or more players who cannot sit as it says; nothing else of it is looked at.
pub fn check(call: &Value) -> Result<(), Error> {
    WhoSits::deserialize(call)?.check()
}

/// What the order of the players is taken from without being sure: names that are seats at a table whose size nobody said.
pub(super) fn unsure(names: &[String], table: Table) -> Option<Warning> {
    let strange: Vec<&str> = names.iter().map(String::as_str).filter(|name| table.needs_its_size(name)).collect();
    let message = || format!("{} could be a seat, and which one goes by how many were dealt in (seats.players): the players are taken in the order they are listed in", strange.join(", "));
    (!strange.is_empty()).then(|| Warning { code: "seats_not_known", message: message() })
}

impl WhoSits {
    /// Refuses players who cannot sit as they are named, or are listed in another order than they act in after the flop. A player named after no seat is taken
    /// where the list has them. (The order of places in `table_stacks`: `icm::in_order`.)
    pub fn check(&self) -> Result<(), Error> {
        let in_the_pot = self.players.len();
        let somebody = self.seats.as_ref().and_then(|seats| seats.players).filter(|&n| n > in_the_pot && self.bunching.as_ref().is_some_and(nobody_folded));
        if let Some(dealt_in) = somebody {
            return Err(wrong_seats("seats.players", WrongSeats::SomebodyFolded { in_the_pot, dealt_in }));
        }
        let seats = with_nobody_folded(self.seats.clone(), self.bunching.as_ref(), in_the_pot);
        let table = seats.as_ref().map_or(Table::default(), Seats::table);
        table.check_count(in_the_pot).map_err(|e| wrong_seats("seats.players", e))?;
        seats.map_or(Ok(()), |seats| seats.check_pot(table).map_err(|e| e.context("seats")))?;
        let named = |table: Table| self.players.iter().map(move |p| table.named(p.name.as_deref()?));
        let Some(stacks) = self.table_stacks.as_ref().filter(|stacks| !stacks.is_empty()) else {
            let known: Vec<Position> = named(table).flatten().collect();
            return table.check_order(&known, in_the_pot).map_err(|e| wrong_seats("players", e));
        };
        let table = Table { dealt_in: Some(stacks.len()), ..table };
        let Some(places) = self.players.iter().map(|p| p.seat).collect::<Option<Vec<usize>>>() else { return Ok(()) };
        table.check_names(&places, &named(table).collect::<Vec<_>>()).map_err(|e| wrong_seats("players", e))
    }
}
