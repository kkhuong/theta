//! Who sits where in a call of three or more players: a call may list players given by seat in any order, everything after it goes by the one they act in
//! ([`as_they_act`]), and whoever cannot sit as they are named, or is listed otherwise, is refused ([`check`]), in the words of a file too.

use super::typed::{Call, Who};
use super::Warning;
use crate::Output;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use theta_preflop::positions::{check_places, postflop_place, Position, Table, WrongSeats};
use theta_runtime::error::Error;
use theta_study::spots::bunching::{check_pot_of_folds, nobody_folded, wrong_seats, Seats};

/// What of a call goes by the order of its players, and who sits where; `rest`: every other word, as it is. (What cannot be read so is refused by whoever
/// reads the call.)
#[derive(Serialize, Deserialize)]
pub(super) struct WhoSits {
    players: Vec<Person>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seats: Option<Seats>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table_stacks: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bunching: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    equity: Option<Prizes>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    locks: Option<Vec<Locked>>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Person {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seat: Option<usize>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Prizes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bounty: Option<Bounty>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Bounty {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bounties: Option<Vec<Value>>,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

#[derive(Serialize, Deserialize)]
struct Locked {
    player: Who,
    #[serde(flatten)]
    rest: Map<String, Value>,
}

/// The call `args` of `postflop_solve_multiway` with its players as they act after the flop, where every one of them is given by seat: a place in
/// `table_stacks`, or a name that is one. What goes by their order goes with them: bounties without `table_stacks`, and a lock's player by number.
pub fn as_they_act(args: &Value) -> Cow<'_, Value> {
    let seated = WhoSits::deserialize(args).ok().and_then(|call| Some((call.order()?, call)));
    // (Most calls list them so.)
    match seated.filter(|(order, _)| !order.is_sorted()) {
        Some((order, call)) => Cow::Owned(json!(call.listed(&order))),
        None => Cow::Borrowed(args),
    }
}

/// Runs `solve` on `call` with its players as they act ([`as_they_act`]), and gives what there is to say of them back as the call lists them: an error with a
/// player's number has the call's, and an answer in another order says so. The one entrance: the solve cache has one answer for every order, so what is said
/// of an order is said here.
pub fn in_any_order(call: &Value, solve: impl FnOnce(&Value) -> Result<Output, String>) -> Result<Output, String> {
    let given = WhoSits::deserialize(call).ok();
    let Some((given, order)) = given.and_then(|given| Some((given.order().filter(|order| !order.is_sorted())?, given))).map(|(order, given)| (given, order)) else { return solve(call) };
    let mut out = solve(&as_they_act(call)).map_err(|e| as_listed(e, &order))?;
    let taken = given.taken_as_small_blind();
    let name = |player: usize| given.players[player].name.clone().unwrap_or_else(|| super::unnamed(player));
    let list = |players: &mut dyn Iterator<Item = usize>| players.map(name).collect::<Vec<_>>().join(", ");
    let (now, then) = (list(&mut order.iter().copied()), list(&mut (0..order.len())));
    let mut told = vec![Warning { code: "players_put_in_order", message: format!("the players are in the order they act in after the flop: {now}. The call lists them {then}") }];
    told.extend(taken.map(|seat| Warning {
        code: "small_blind_taken_as_seated",
        message: format!("seat {seat}, right before the big blind, is taken as the small blind, who acts first. If nobody sat in the small blind it is the button, who acts last: say so (seats.dead_sb: true)"),
    }));
    let lines = theta_runtime::warnings::say(&told, &mut out.json);
    lines.iter().for_each(|line| out.text.push_str(&format!("\n{line}")));
    Ok(out)
}

/// `e` of a call whose players were put in `order`, with the numbers the call gives them (`players[2]`, a fault's field `players.2`).
fn as_listed(e: String, order: &[usize]) -> String {
    let back = |text: &str| {
        let mut parts = text.split("players");
        let mut out = parts.next().unwrap_or_default().to_string();
        for part in parts {
            let number: String = part.chars().skip(1).take_while(char::is_ascii_digit).collect();
            let of_a_player = part.starts_with(['[', '.']).then(|| order.get(number.parse::<usize>().ok()?)).flatten();
            out.push_str("players");
            match of_a_player {
                Some(listed) => out.push_str(&format!("{}{listed}{}", &part[..1], &part[1 + number.len()..])),
                None => out.push_str(part),
            }
        }
        out
    };
    let text = back(&e);
    match theta_runtime::fault::of(&e) {
        Some(mut fault) => {
            fault.field = fault.field.map(|field| back(&field));
            fault.text(text)
        }
        None => text,
    }
}

impl WhoSits {
    /// By place in the order they act: which of the call's players. `None`: not all of them are given by seat, or two by one.
    fn order(&self) -> Option<Vec<usize>> {
        match &self.table_stacks {
            Some(stacks) if !stacks.is_empty() => self.by_place(stacks.len()),
            _ => self.by_name(),
        }
    }

    fn table(&self) -> Table {
        with_nobody_folded(self.seats.clone(), self.bunching.as_ref(), self.players.len()).map_or(Table::default(), |seats| seats.table())
    }

    fn by_name(&self) -> Option<Vec<usize>> {
        let table = self.table();
        let seats: Vec<Position> = self.players.iter().map(|p| table.named(p.name.as_deref()?)).collect::<Option<_>>()?;
        // (Heads-up BB acts first, else SB: nobody said which table it is, and [`check`] asks.)
        if table.dealt_in.is_none() && seats == [Position::BB, Position::SB] {
            return None;
        }
        sorted(seats.len(), |player| seats[player].after_flop(table.dealt_in))
    }

    fn by_place(&self, n: usize) -> Option<Vec<usize>> {
        let places: Vec<usize> = self.players.iter().map(|p| p.seat.filter(|&seat| seat < n)).collect::<Option<_>>()?;
        let table = self.of_places(n, &places);
        sorted(places.len(), |player| postflop_place(n, table.dead_sb, places[player]))
    }

    /// The table of `n` seats at whose `places` the players sit.
    fn of_places(&self, n: usize, places: &[usize]) -> Table {
        let names: Vec<Option<Position>> = self.players.iter().map(|p| Table::default().named(p.name.as_deref()?)).collect();
        Table::of_places(self.seats.as_ref().and_then(|seats| seats.dead_sb), n, places, &names)
    }

    /// The place before the big blind, where the players are listed as only after a dead small blind and nobody says that it was: it is taken as the small
    /// blind's.
    fn taken_as_small_blind(&self) -> Option<usize> {
        let n = self.table_stacks.as_ref()?.len();
        let places: Vec<usize> = self.players.iter().map(|p| p.seat).collect::<Option<_>>()?;
        let said = self.seats.as_ref().and_then(|seats| seats.dead_sb).is_some() || self.of_places(n, &places).dead_sb;
        let fits = |dead_sb| check_places(&places, n, dead_sb).is_ok();
        (n > 2 && !said && !fits(false) && fits(true)).then(|| n - 2)
    }

    /// With the players in `order`.
    fn listed(mut self, order: &[usize]) -> WhoSits {
        // (A player without a name is called by the number the call gave.)
        for (number, player) in self.players.iter_mut().enumerate() {
            player.name.get_or_insert_with(|| super::unnamed(number));
        }
        self.players = order.iter().map(|&player| self.players[player].clone()).collect();
        let by_seat = self.table_stacks.as_ref().is_some_and(|stacks| !stacks.is_empty());
        let bounties = self.equity.as_mut().and_then(|prizes| prizes.bounty.as_mut()?.bounties.as_mut());
        if let Some(bounties) = bounties.filter(|bounties| !by_seat && bounties.len() >= order.len()) {
            let of_players: Vec<Value> = order.iter().map(|&player| bounties[player].clone()).collect();
            bounties.splice(..order.len(), of_players);
        }
        for lock in self.locks.iter_mut().flatten() {
            if let Who::At(number) = lock.player {
                lock.player = Who::At(order.iter().position(|&player| player == number).unwrap_or(number));
            }
        }
        self
    }
}

/// The players by `place`; `None` where two have the same.
fn sorted(players: usize, place: impl Fn(usize) -> usize) -> Option<Vec<usize>> {
    let mut order: Vec<usize> = (0..players).collect();
    order.sort_by_key(|&player| place(player));
    order.windows(2).all(|two| place(two[0]) < place(two[1])).then_some(order)
}

/// A call's `seats`, with the number dealt in where `bunching` says that nobody folded: everybody is in the pot.
pub fn with_nobody_folded(seats: Option<Seats>, bunching: Option<&Value>, in_the_pot: usize) -> Option<Seats> {
    if !bunching.is_some_and(nobody_folded) {
        return seats;
    }
    let seats = seats.unwrap_or_default();
    Some(Seats { players: seats.players.or(Some(in_the_pot)), ..seats })
}

/// Whether a call says its players by a list, not as `oop_range` and `ip_range`.
pub fn lists_players(call: &Value) -> bool {
    #[derive(Deserialize)]
    struct Listed {
        #[serde(default)]
        players: Option<serde::de::IgnoredAny>,
    }
    Listed::deserialize(call).is_ok_and(|call| call.players.is_some())
}

/// Refuses a call of three or more players who cannot sit as it says; nothing else of it is looked at.
pub fn check(call: &Value) -> Result<(), Error> {
    WhoSits::deserialize(&*as_they_act(call))?.check()
}

/// What the order of the players is taken from without being sure: names that are seats at a table whose size nobody said.
pub(super) fn unsure(names: &[String], table: Table) -> Option<Warning> {
    let strange: Vec<&str> = names.iter().map(String::as_str).filter(|name| table.needs_its_size(name)).collect();
    let message = || format!("{} could be a seat, and which one goes by how many were dealt in (seats.players): the players are taken in the order they are listed in", strange.join(", "));
    (!strange.is_empty()).then(|| Warning { code: "seats_not_known", message: message() })
}

impl WhoSits {
    /// As the typed call has it, and nothing of the rest.
    pub fn of(call: &Call) -> Result<WhoSits, String> {
        Ok(WhoSits {
            players: call.players.iter().map(|p| Person { name: p.name.clone(), seat: p.seat, rest: Map::new() }).collect(),
            seats: call.seats.clone(),
            table_stacks: Some(call.table_stacks()?.into_iter().map(Value::from).collect()),
            bunching: call.bunching.clone(),
            equity: None,
            locks: None,
            rest: Map::new(),
        })
    }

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
        let named = |table: Table| self.players.iter().map(|p| table.named(p.name.as_deref()?)).collect::<Vec<_>>();
        let pot = |table: Table, players: &[Option<Position>]| {
            seats.as_ref().map_or(Ok(()), |seats| seats.check_pot(table, players).map_err(|e| e.context("seats")))?;
            check_pot_of_folds(self.bunching.as_ref(), table, players)
        };
        let places = self.players.iter().map(|p| p.seat).collect::<Option<Vec<usize>>>();
        let listed = self.table_stacks.as_ref().map_or(0, Vec::len);
        if listed == 0 {
            let players = named(table);
            pot(table, &players)?;
            return table.check_order(&players).map_err(|e| wrong_seats("players", e));
        }
        table.check_size(listed).map_err(|e| wrong_seats("seats.players", e))?;
        // (A place that is missing, or none of the table's, is refused where the table is built.)
        let Some(places) = places.filter(|places| places.iter().all(|&place| place < listed)) else { return Ok(()) };
        let table = self.of_places(listed, &places);
        table.check_names(&places, &named(table)).map_err(|e| wrong_seats("players", e))?;
        pot(table, &places.iter().map(|&place| Position::at(place, listed, table.dead_sb)).collect::<Vec<_>>())
    }
}
