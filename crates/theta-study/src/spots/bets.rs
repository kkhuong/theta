//! The bet sizes of a call after the flop (`bets`, and the menus of `runout_bets`): what a person or an agent types becomes the engine's
//! [`StreetSizes`]. One reader and one schema for any number of players; start at [`menus`].
//!
//! ```json
//! {"flop": "33", "river": {"bet": "75,a", "raise": "60 | a"}, "BTN": {"flop": {"bet": "33,125"}}}
//! ```
//!
//! - A list of sizes is text ("33,75,a"), one number or an array, in % of the pot; `a` is the all-in.
//! - A street has `bet`, `raise` (also by raise level) and `donk`; given as sizes alone, they are its bets.
//! - `bet`, `raise` and `donk` beside the streets are for every street.
//! - A player's name holds the same once more, for that player. The more exact place wins, for each of the three kinds on its own: the
//!   player's street, the player's every street, the street, every street, and then the program's defaults (`crate::defaults`).
//! - An `a` in any list of a player's street offers the all-in there as every bet and as every raise.

use super::bunching::Seats;
use super::faults;
use serde_json::{json, Map, Value};
use theta_postflop::street_sizes::StreetSizes;
use theta_runtime::err;
use theta_runtime::error::Error;

pub const STREETS: [&str; 3] = ["flop", "turn", "river"];
pub(crate) const KINDS: [&str; 3] = ["bet", "raise", "donk"];

/// The raise levels a list may name.
const MOST_LEVELS: usize = 16;

/// Two players whose seats nobody gave: who acts first after the flop, and who acts last.
pub const OUT_OF_POSITION: &str = "oop";
pub const IN_POSITION: &str = "ip";

// ---------------------------------------------------------------- a list of sizes

/// The entries of a typed list, which commas, semicolons or spaces part.
pub(super) fn listed(text: &str) -> Vec<String> {
    text.split([',', ';', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

/// A list of sizes as it was typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SizeList {
    /// % of the pot, in the order typed.
    pub percents: Vec<f64>,
    pub all_in: bool,
}

impl SizeList {
    /// "33,75,a", 75 or [33, "a"]; null: none. `what`: its place, for the error.
    pub fn read(v: &Value, what: &str) -> Result<SizeList, Error> {
        let sizes: Vec<String> = match v {
            Value::String(text) => listed(text),
            Value::Array(list) => list
                .iter()
                .map(|x| match x {
                    Value::Number(n) => Ok(n.to_string()),
                    Value::String(s) => Ok(s.trim().to_string()),
                    _ => Err(err!("{what}: sizes are numbers or \"a\"")),
                })
                .collect::<Result<_, _>>()?,
            Value::Number(n) => vec![n.to_string()],
            Value::Null => vec![],
            _ => {
                return Err(err!(
                    "{what}: sizes are a string like \"33,75,a\" or an array"
                ))
            }
        };
        let mut list = SizeList::default();
        for typed in sizes {
            let size = typed.to_ascii_lowercase();
            if matches!(size.as_str(), "a" | "allin" | "all-in" | "all in" | "jam") {
                list.all_in = true;
                continue;
            }
            // (As the app reads them, js/typed.js sizeAs: 75, 75% and b75.)
            let number = size.strip_prefix('b').unwrap_or(&size);
            match number.trim_end_matches('%').parse::<f64>() {
                Ok(x) if x > 0.0 && x.is_finite() => list.percents.push(x),
                _ => return Err(faults::bet_size(what, &typed).into()),
            }
        }
        Ok(list)
    }
}

/// A raise list given by raise level: "33,55 | a" (levels split by `|`) or `[[33, 55], ["a"]]` (an array of
/// lists; a level may also be a string like "33,55"). Level 1 is the first raise, level 2 the re-raise, ...; the
/// last level repeats. None for a plain list (one list for every level).
pub fn raise_levels(v: &Value) -> Option<Vec<Value>> {
    match v {
        Value::String(s) if s.contains('|') => {
            Some(s.split('|').map(|l| json!(l.trim())).collect())
        }
        Value::Array(a) if a.iter().any(Value::is_array) => Some(
            a.iter()
                .map(|l| match l {
                    Value::Array(_) => l.clone(),
                    other => json!([other.clone()]),
                })
                .collect(),
        ),
        _ => None,
    }
}

// ---------------------------------------------------------------- one player's street

/// A menu from its lists. `base`: what holds for a kind that is not given; the all-in is the given lists' to say where there is one.
/// `what`: the place, before the kind's name.
pub(super) fn street(
    bet: Option<&Value>,
    raise: Option<&Value>,
    donk: Option<&Value>,
    base: &StreetSizes,
    what: &str,
) -> Result<StreetSizes, Error> {
    let mut menu = base.clone();
    let mut all_in = None;
    let mut read = |v: &Value, kind: &str| {
        let list = SizeList::read(v, &format!("{what}{kind}"))?;
        *all_in.get_or_insert(false) |= list.all_in;
        Ok::<_, Error>(list.percents)
    };
    if let Some(v) = bet {
        menu.bet = read(v, "bet")?;
    }
    if let Some(v) = donk {
        menu.donk = Some(read(v, "donk")?);
    }
    if let Some(v) = raise {
        menu.reraise.clear();
        match raise_levels(v) {
            None => menu.raise = read(v, "raise")?,
            Some(levels) if levels.len() > MOST_LEVELS => {
                return Err(err!("{what}raise: at most {MOST_LEVELS} raise levels"))
            }
            Some(levels) => {
                for (level, v) in (1u32..).zip(&levels) {
                    menu.set_raise_level(level, read(v, &format!("raise level {level}"))?);
                }
            }
        }
    }
    menu.allin = all_in.unwrap_or(base.allin);
    Ok(menu)
}

// ---------------------------------------------------------------- the whole argument

/// Every player's menus ([flop, turn, river]) of `bets`, for the streets from `first_street` (0: the flop) on; the streets before it are
/// empty. `players`: their names in the order they act.
pub fn menus(
    bets: Option<&Value>,
    players: &[String],
    first_street: usize,
) -> Result<Vec<[StreetSizes; 3]>, Error> {
    let empty = Value::Object(Map::new());
    let bets = bets.unwrap_or(&empty);
    check_names(bets, players)?;
    let defaults = crate::defaults::now();
    let (bet, raise) = (json!(defaults.bet), json!(defaults.raise));
    let last = players.len().saturating_sub(1);
    let mut all = vec![<[StreetSizes; 3]>::default(); players.len()];
    for (p, name) in players.iter().enumerate() {
        let own = bets.get(name.as_str());
        for (s, on) in STREETS.into_iter().enumerate().skip(first_street) {
            let places = [own.and_then(|o| o.get(on)), own, bets.get(on), Some(bets)];
            let given = |kind: &str| {
                places
                    .into_iter()
                    .flatten()
                    .find_map(|place| of_kind(place, kind))
            };
            // (Nobody is left to act behind the last player, who so has no donk bet.)
            let donk = given("donk").filter(|_| p < last);
            let what = format!("bets {name} {on} ");
            all[p][s] = street(
                Some(given("bet").unwrap_or(&bet)),
                Some(given("raise").unwrap_or(&raise)),
                donk,
                &StreetSizes::default(),
                &what,
            )?;
        }
    }
    Ok(all)
}

/// The sizes of `kind` that one place of `bets` gives: an object by its names, sizes alone as its bets.
pub(crate) fn of_kind<'a>(place: &'a Value, kind: &str) -> Option<&'a Value> {
    match place {
        Value::Object(names) => names.get(kind),
        sizes => (kind == "bet").then_some(sizes),
    }
}

/// `bets` with what is for every street written out under each of `streets`, for everybody and for each of `players`: the same menus, for
/// a program that changes one street's sizes. As it was where nothing is for every street.
pub(crate) fn by_street(bets: &mut Value, players: &[String], streets: &[&str]) {
    fn spread(place: &mut Value, streets: &[&str]) {
        let Some(names) = place.as_object_mut() else {
            return;
        };
        for kind in KINDS {
            let Some(sizes) = names.shift_remove(kind) else {
                continue;
            };
            for street in streets {
                let on = names.entry(*street).or_insert_with(|| json!({}));
                if !on.is_object() {
                    *on = json!({"bet": on.take()});
                }
                if let Some(on) = on.as_object_mut().filter(|on| !on.contains_key(kind)) {
                    on.insert(kind.to_string(), sizes.clone());
                }
            }
        }
    }
    spread(bets, streets);
    for name in players {
        if let Some(own) = bets.get_mut(name.as_str()) {
            spread(own, streets);
        }
    }
}

/// Refuses a name that says nothing, wherever it stands.
fn check_names(bets: &Value, players: &[String]) -> Result<(), Error> {
    if let Some(name) = players
        .iter()
        .find(|p| STREETS.contains(&p.as_str()) || KINDS.contains(&p.as_str()))
    {
        return Err(err!(
            "a player cannot be called \"{name}\": that is a part of bets"
        ));
    }
    if let Some(twice) = (1..players.len()).find(|&i| players[..i].contains(&players[i])) {
        return Err(err!(
            "players: two of them are called \"{}\": give each a name of its own",
            players[twice]
        ));
    }
    let Some(top) = bets.as_object() else {
        return Err("bets: an object".into());
    };
    for (name, v) in top {
        if players.contains(name) {
            let Some(own) = v.as_object() else {
                return Err(err!(
                    "bets.{name}: an object with flop, turn and river, or bet, raise and donk"
                ));
            };
            for (k, v) in own {
                check_name(k, v, &format!("bets.{name}"), &[])?;
            }
        } else {
            check_name(name, v, "bets", players)?;
        }
    }
    let Some(name) = players.last() else {
        return Ok(());
    };
    let own = &bets[name.as_str()];
    for (place, on) in std::iter::once((own, "")).chain(STREETS.map(|s| (&own[s], s))) {
        let donk = SizeList::read(
            of_kind(place, "donk").unwrap_or(&Value::Null),
            &format!("bets {name} {on} donk"),
        )?;
        if donk != SizeList::default() {
            return Err(err!(
                "bets.{name}: a donk bet of {name}, who acts last: nobody is left to bet into"
            ));
        }
    }
    Ok(())
}

/// A street or a kind of size beside them. `players`: the names there are too.
fn check_name(name: &str, v: &Value, place: &str, players: &[String]) -> Result<(), Error> {
    match name {
        _ if KINDS.contains(&name) => Ok(()),
        _ if STREETS.contains(&name) => match v
            .as_object()
            .and_then(|m| m.keys().find(|k| !KINDS.contains(&k.as_str())))
        {
            Some(k) if k == "allin" => Err(no_flag(&format!("{place}.{name}"))),
            Some(k) => Err(err!(
                "{place}.{name}: unknown kind \"{k}\" ({})",
                KINDS.join(", ")
            )),
            None => Ok(()),
        },
        "allin" => Err(no_flag(place)),
        _ => {
            by_seat_here(name, place, players)?;
            let names: Vec<&str> = players
                .iter()
                .map(String::as_str)
                .chain(STREETS)
                .chain(KINDS)
                .collect();
            Err(err!(
                "{place}: unknown key \"{name}\" ({})",
                names.join(", ")
            ))
        }
    }
}

/// Refuses `oop` and `ip` where the two players have names.
pub(super) fn by_seat_here(name: &str, place: &str, players: &[String]) -> Result<(), Error> {
    match players {
        [first, last] if [OUT_OF_POSITION, IN_POSITION].contains(&name) && !players.iter().any(|p| p == name) => {
            Err(err!("{place}: \"{name}\": the seats are given here, so name the player: {first} acts first after the flop, {last} last"))
        }
        _ => Ok(()),
    }
}

fn no_flag(place: &str) -> Error {
    err!("{place}.allin: write \"a\" among the sizes instead, as in \"33,75,a\": it offers the all-in as a bet and as every raise")
}

// ---------------------------------------------------------------- two players' names

/// What the two players of a spot are called in `bets`: by their seats where `seats` gives both, else out of position and in position.
/// `at_the_table`: [`super::icm::dealt_in`].
pub fn two_players(seats: Option<&Seats>, at_the_table: Option<usize>) -> [String; 2] {
    seats
        .and_then(|seats| seats.of_two(at_the_table))
        .unwrap_or_else(|| [OUT_OF_POSITION, IN_POSITION].map(String::from))
}

/// [`two_players`] of a spot's arguments.
pub(crate) fn two_players_of(spot: &Value) -> Result<[String; 2], Error> {
    let said: super::who_sits::WhoSits = serde::Deserialize::deserialize(spot)?;
    Ok(two_players(said.seats.as_ref(), said.at_the_table()))
}

// ---------------------------------------------------------------- what whole chips do to a size

/// The step of the bets of a tree whose call names none: whole chips, or the fine one where whole chips would move a first bet of `street` by more than
/// [`MOVED`] of itself. `behind`: the most that can be called.
pub fn chip_step(menus: &[[StreetSizes; 3]], street: usize, pot: f64, behind: f64) -> f64 {
    let moved = menus.iter().flat_map(|m| &m[street].bet).any(|percent| {
        let chips = percent / 100.0 * pot;
        let played = chips.round().max(1.0);
        chips > 0.0 && chips < behind && ((played - chips) / chips).abs() > MOVED
    });
    if moved {
        crate::defaults::now().fine_chip_unit
    } else {
        1.0
    }
}

/// The share of itself by which a bet may move before the spot is counted in parts of a chip.
const MOVED: f64 = 0.03;

// ---------------------------------------------------------------- the schema

fn sizes_schema(what: &str) -> Value {
    json!({"type": ["string", "number", "array"], "items": {"type": ["number", "string"]},
           "description": format!("{what}: comma-separated sizes, e.g. \"33,75,a\", or one number; \"a\" adds an all-in; \"\" for none.")})
}

/// `bet`, `raise` and `donk`.
fn kinds_schema() -> Map<String, Value> {
    let raise = json!({"type": ["string", "number", "array"], "items": {"type": ["number", "string", "array"]},
        "description": "Raises in % of the pot after calling: comma-separated sizes, e.g. \"60,a\" (every raise level). By raise level: levels split by \"|\" (\"33,55 | a\": the first raise 33% or 55%, the re-raise and later only all-in) or an array of lists ([[33, 55], [\"a\"]]); level 1 is the first raise, level 2 the re-raise, ..., and the last level repeats. \"a\" adds an all-in on the street, as a first bet too."});
    Map::from_iter([
        ("bet".to_string(), sizes_schema("Bets in % of the pot")),
        ("raise".to_string(), raise),
        ("donk".to_string(), sizes_schema("Bets into the last aggressor of the street before, who has yet to act, % of the pot (default: as bet)")),
    ])
}

/// The streets, and the kinds for every street.
fn menus_schema() -> Map<String, Value> {
    let street = json!({"type": ["object", "string", "number", "array"], "items": {"type": ["number", "string"]}, "additionalProperties": false,
        "description": "The street's sizes by kind; given as sizes alone, they are its bets.", "properties": kinds_schema()});
    STREETS
        .iter()
        .map(|s| (s.to_string(), street.clone()))
        .chain(kinds_schema())
        .collect()
}

/// `bets`, for any number of players.
pub fn schema() -> Value {
    // (No `type` for a player's own: the reader says what to write where something else stands under a name.)
    json!({"type": "object", "properties": menus_schema(),
        "additionalProperties": {"properties": menus_schema(), "description": "One player's own sizes, by the player's name: an object like this one. They win over those for everybody."},
        "description": format!("Bet sizes by street, for every player; bet, raise and donk beside the streets are for every street. Under a player's name the same for that player alone: the name given in players; with two players their seats where seats are given (\"BB\", \"BTN\"), else \"oop\" and \"ip\". The more exact place wins. Default on every street: bet \"{}\", raise \"{}\". Raises by raise level: \"raise\": \"33,55 | a\" (first raise, then the re-raise and later), or an array of lists. \"a\" in any list of a player's street offers that player the all-in there as every bet and every raise, in a donk list too. The last to act has no donk bet: a donk list for everybody counts for the others, \"a\" and all, and one under the last player's name is refused.", crate::defaults::TODAY.bet, crate::defaults::TODAY.raise)})
}

#[cfg(test)]
#[path = "bets_tests.rs"]
mod tests;
