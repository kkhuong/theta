//! Who sat where in a spot of two players: `seats`, the table and the folds say it, each a part, and have to agree.

use super::bunching::{nobody_folded, wrong_seats, Seats};
use super::icm::TableArgs;
use crate::equity::EquityArgs;
use serde::Deserialize;
use serde_json::Value;
use theta_preflop::positions::{Table, WrongSeats};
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

    /// Nobody was dealt in but the two in the pot, as the folds or the table say it.
    pub fn is_heads_up(&self) -> bool {
        let next_hands = self.equity.as_ref().is_some_and(|e| EquityArgs::read(e).is_ok_and(|e| e.plays_next_hands()));
        self.nobody_folded() || self.table.as_ref().unwrap_or(&TableArgs::default()).is_heads_up(next_hands)
    }

    /// Refuses seats no table has, OOP and IP the wrong way round, and parts that say different tables.
    pub fn check(&self) -> Result<(), Error> {
        let Some(seats) = &self.seats else { return Ok(()) };
        if let Some(dealt_in) = seats.players.filter(|&n| n > IN_THE_POT && self.nobody_folded()) {
            return Err(wrong_seats("players", WrongSeats::SomebodyFolded { in_the_pot: IN_THE_POT, dealt_in }));
        }
        seats.check(self.is_heads_up())?;
        let Some((stacks, places)) = self.table.as_ref().and_then(|t| Some((t.table_stacks.as_ref()?, t.seats?))) else { return Ok(()) };
        let table = Table { dealt_in: Some(stacks.len()), ..seats.table() };
        let names = [&seats.oop, &seats.ip].map(|name| table.named(name.as_deref()?));
        table.check_names(&places, &names).map_err(|e| wrong_seats("oop, ip", e))
    }
}

/// Refuses a spot of two players whose seats its solve would refuse; nothing else of it is looked at.
pub fn check(spot: &Value) -> Result<(), Error> {
    WhoSits::deserialize(spot)?.check().map_err(|e| e.context("seats"))
}
