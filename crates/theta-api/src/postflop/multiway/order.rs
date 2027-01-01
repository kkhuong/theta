//! Who sits where in a call of three or more players, and whether they can and are listed as they act: of a call, and of the words of a file.

use super::typed::Player;
use serde_json::Value;
use theta_runtime::error::Error;
use theta_preflop::positions::{Position, Table};
use theta_study::spots::bunching::{nobody_folded, wrong_seats, Seats};

/// A call's `seats`, with the number dealt in where `bunching` says that nobody folded: everybody is in the pot.
pub fn with_nobody_folded(seats: Option<Seats>, bunching: Option<&Value>, in_the_pot: usize) -> Option<Seats> {
    if !bunching.is_some_and(nobody_folded) {
        return seats;
    }
    let seats = seats.unwrap_or_default();
    Some(Seats { players: seats.players.or(Some(in_the_pot)), ..seats })
}

/// Refuses players who cannot sit as they are named, or are listed in another order than they act in after the flop. `seats`: [`with_nobody_folded`].
/// A player named after no seat is taken where the list has them. (The order of places in `table_stacks`: `icm::in_order`.)
pub fn check(players: &[Player], seats: Option<&Seats>, table_stacks: usize) -> Result<(), Error> {
    let table = seats.map_or(Table::default(), Seats::table);
    table.check_count(players.len()).map_err(|e| wrong_seats("seats.players", e))?;
    seats.map_or(Ok(()), |seats| seats.check_pot(table).map_err(|e| e.context("seats")))?;
    if table_stacks == 0 {
        let named: Vec<Position> = players.iter().filter_map(|p| table.named(p.name.as_deref()?)).collect();
        return table.check_order(&named).map_err(|e| wrong_seats("players", e));
    }
    let table = Table { dealt_in: Some(table_stacks), ..table };
    let Some(places) = players.iter().map(|p| p.seat).collect::<Option<Vec<usize>>>() else { return Ok(()) };
    let names: Vec<Option<Position>> = players.iter().map(|p| table.named(p.name.as_deref()?)).collect();
    table.check_names(&places, &names).map_err(|e| wrong_seats("players", e))
}
