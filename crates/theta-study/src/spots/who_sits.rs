//! Who sat where in a spot of two players: `seats`, the table and the folds say it, each a part, and have to agree.

use super::bunching::{check_pot_of_folds, nobody_folded, wrong_seats, Seats};
use super::icm::TableArgs;
use serde::Deserialize;
use serde_json::Value;
use theta_preflop::positions::{check_places, Table, WrongSeats};
use theta_runtime::error::Error;

/// The words of a spot that say it. (The others are not read.)
#[derive(Deserialize, Default)]
pub(super) struct WhoSits {
    #[serde(default)]
    pub seats: Option<Seats>,
    #[serde(default)]
    pub table: Option<TableArgs>,
    #[serde(default)]
    pub equity: Option<Value>,
    #[serde(default)]
    pub bunching: Option<Value>,
}

const IN_THE_POT: usize = 2;

impl WhoSits {
    fn nobody_folded(&self) -> bool {
        self.bunching.as_ref().is_some_and(nobody_folded)
    }

    /// How many were dealt in, as the table or the folds say it ([`super::icm::dealt_in`]).
    pub fn at_the_table(&self) -> Option<usize> {
        super::icm::dealt_in(self.table.as_ref(), self.equity.as_ref(), self.bunching.as_ref())
    }

    /// How the small blind was read where the places alone say that it was dead, for the answer: whoever is in position right before the big blind is the button.
    fn taken_as_dead(&self) -> Option<String> {
        let table = self.table.as_ref()?;
        let (n, [_, ip]) = (table.table_stacks.as_ref()?.len(), table.seats?);
        let (said, named) = self.seats.as_ref().map_or((None, [None; 2]), |seats| (seats.dead_sb, seats.two()));
        let only_by_place = said.is_none() && named[1].is_none() && Table::of_two_places(None, n, ip).dead_sb;
        only_by_place.then(|| format!("table.seats: IP is in seat {ip}, right before the big blind, and acts last, so nobody is taken to have sat in the small blind (seats.dead_sb: true says it)"))
    }

    /// Refuses seats no table has, OOP and IP the wrong way round, and parts that say different tables.
    pub fn check(&self) -> Result<(), Error> {
        let Some(seats) = &self.seats else { return Ok(()) };
        if let Some(dealt_in) = seats.players.filter(|&n| n > IN_THE_POT && self.nobody_folded()) {
            return Err(wrong_seats("players", WrongSeats::SomebodyFolded { in_the_pot: IN_THE_POT, dealt_in }));
        }
        let at_the_table = self.table.as_ref().and_then(|t| Some((t.table_stacks.as_ref()?.len(), t.seats?)));
        if let Some((n, _)) = at_the_table {
            seats.table().check_size(n).map_err(|e| wrong_seats("players", e))?;
        }
        seats.check(self.at_the_table())?;
        check_pot_of_folds(self.bunching.as_ref(), seats.table(), &seats.two())?;
        let Some((n, places)) = at_the_table else { return Ok(()) };
        let table = Table::of_two_places(seats.dead_sb, n, places[1]);
        check_places(&places, n, table.dead_sb).map_err(|e| theta_runtime::err!("table: {e}"))?;
        let names = [&seats.oop, &seats.ip].map(|name| table.named(name.as_deref()?));
        table.check_names(&places, &names).map_err(|e| wrong_seats("oop, ip", e))
    }
}

/// Refuses a spot of two players whose seats its solve would refuse; nothing else of it is looked at.
pub fn check(spot: &Value) -> Result<(), Error> {
    WhoSits::deserialize(spot)?.check().map_err(|e| e.context("seats"))
}

/// What there is to say of how the seats of a call of two players were read (`WhoSits::taken_as_dead`). Said at the entrance: the solve cache has one answer
/// for every way to say who sits where.
pub fn how_read(call: &Value) -> Option<String> {
    WhoSits::deserialize(call).ok()?.taken_as_dead()
}
