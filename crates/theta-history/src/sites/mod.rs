//! One parser per hand-history format, each a port of one HRC class, and the
//! pieces they share: the table of seats, the two ways HRC puts the players
//! in action order, and the constructors of actions.
//!
//! The parsers follow the Java statement by statement, including the order in
//! which things can fail: whatever throws in Java returns `Err` here and the
//! hand is rejected.

use super::jdate::ZoneMemory;
use super::jregex::Pattern;
use super::jtext::{round, Thrown};
use super::model::{Event, Hand, PlayerAction, Seat};
use theta_preflop::betting::ActionKind;
use theta_runtime::compat;

pub(crate) mod bovada;
pub(crate) mod cake;
pub(crate) mod coinpoker;
pub(crate) mod fulltilt;
pub(crate) mod gg;
pub(crate) mod ipoker;
pub(crate) mod merge;
pub(crate) mod ongame;
pub(crate) mod pacific;
pub(crate) mod party;
pub(crate) mod pkr;
pub(crate) mod stars;
pub(crate) mod winamax;
pub(crate) mod winning;

/// What lives as long as one import: HRC keeps its date formatters per
/// thread, and one of them (Ongame's) remembers the last zone it parsed.
#[derive(Debug, Default)]
pub struct State {
    pub(crate) ongame_zone: ZoneMemory,
}

/// A hand the iterator produced, or why it was rejected (HRC returns `null`).
pub type Item = Result<Hand, String>;

/// An exception that HRC does not catch: the import of the whole file fails.
#[derive(Debug, Clone, PartialEq)]
pub struct Abort(pub String);

/// A parser as the import sees it (`C_mW_`).
pub(crate) trait Parser: Sync + Send {
    /// The pattern a hand starts with (`C_mS_.a_Pattern`).
    fn head(&self) -> &Pattern;

    /// `C_mS_.m1893_b`: one hand from its text.
    fn parse(&self, text: &str, state: &mut State) -> Thrown<Hand>;

    /// `C_mW_.m1889_a`: all hands of a text. The default is `C_mS_`'s: the
    /// text is cut where the head pattern matches (`C_mT_`), text before the
    /// first match is dropped, and every piece is parsed on its own. At most
    /// `limit` hands are read (HRC's iterator is lazy; the clipboard import
    /// takes one).
    fn hands(&self, text: &str, state: &mut State, limit: usize) -> Result<Vec<Item>, Abort> {
        let mut m = self.head().matcher(text);
        if !m.find() {
            return Ok(Vec::new());
        }
        let mut start = m.start();
        m.region(m.end(0), text.len());
        let mut items = Vec::new();
        while start != text.len() && items.len() < limit {
            let end = if m.find() { m.start() } else { text.len() };
            items.push(crate::antes::settled(self.parse(&text[start..end], state)));
            start = end;
        }
        Ok(items)
    }
}

/// The ten seats of a table, by seat number minus one.
pub(crate) type Seats = Vec<Option<Seat>>;

pub(crate) fn empty_seats() -> Seats {
    vec![None; 10]
}

/// `seats[index] = seat`; Java throws for an index outside the array.
pub(crate) fn put(seats: &mut Seats, index: i64, seat: Seat) -> Thrown<()> {
    match usize::try_from(index).ok().and_then(|i| seats.get_mut(i)) {
        Some(slot) => {
            *slot = Some(seat);
            Ok(())
        }
        None => Err(format!("seat index {index} out of bounds")),
    }
}

pub(crate) fn rotate(seats: &Seats, start: usize, first_slot: usize) -> Vec<Seat> {
    let present: Vec<Seat> = (0..seats.len())
        .filter_map(|i| seats[(start + i) % seats.len()].clone())
        .collect();
    let n = present.len();
    let mut out: Vec<Option<Seat>> = vec![None; n];
    for (k, seat) in present.into_iter().enumerate() {
        out[(first_slot + k) % n] = Some(seat);
    }
    out.into_iter().flatten().collect()
}

/// Slot of the button in action order: third from the end, first when heads-up.
pub(crate) fn button_slot(players: usize) -> usize {
    if players == 2 {
        0
    } else {
        players.wrapping_sub(3) % players.max(1)
    }
}

/// `C_mX_.m1906_a` and its inlined copies: the players in action order given
/// the button's seat number. Fails if nobody sits there.
pub(crate) fn from_button(seats: &Seats, button: i64) -> Thrown<Vec<Seat>> {
    let index = seats
        .iter()
        .rposition(|s| s.as_ref().is_some_and(|s| s.seat as i64 == button));
    let index = index.ok_or("No BU found.")?;
    let players = seats.iter().flatten().count();
    Ok(rotate(seats, index, button_slot(players)))
}

/// Action order when the big blind is known: the seat after it comes first.
/// `None` for the name is Java's `null.equals(..)`, which throws as soon as
/// there is a seat to compare with. A name nobody has puts the first seat first.
pub(crate) fn after_big_blind(seats: &Seats, big_blind: Option<&str>) -> Thrown<Vec<Seat>> {
    let mut index: i64 = -1;
    for (i, seat) in seats.iter().enumerate() {
        if let Some(seat) = seat {
            let name = big_blind.ok_or("no big blind was posted")?;
            if seat.name == name {
                index = i as i64;
                break;
            }
        }
    }
    let len = seats.len() as i64;
    Ok((1..=len)
        .filter_map(|k| seats[((index + k) % len) as usize].clone())
        .collect())
}

/// Action order in the two XML parsers (`C_nl`, `C_nu`): from the dealer's
/// seat index, or from the nearest occupied seat before it; the button's slot
/// depends on whether a small blind was posted.
pub(crate) fn from_dealer(seats: &Seats, dealer: i64, skip_sb: bool) -> Thrown<Vec<Seat>> {
    let len = seats.len() as i64;
    let mut index = seats
        .iter()
        .rposition(|s| s.as_ref().is_some_and(|s| s.seat as i64 == dealer))
        .map(|i| i as i64);
    if index.is_none() {
        let mut j = len + dealer - 1;
        while j >= dealer - 1 {
            // Java's remainder is negative for a negative seat: outside the array.
            let k = usize::try_from(j % len).map_err(|_| "no dealer")?;
            if seats[k].is_some() {
                index = Some(k as i64);
                break;
            }
            j -= 1;
        }
    }
    let index = index.ok_or("no dealer")?;
    let players = seats.iter().flatten().count();
    let slot = if players == 2 {
        0
    } else {
        (players as i64 - if skip_sb { 2 } else { 3 }).rem_euclid(players.max(1) as i64) as usize
    };
    Ok(rotate(seats, index as usize, slot))
}

/// `C_mX_.m1904_a`: after an XML hand is put in order, its actions, which
/// name players by seat, are rewritten to name them by position. HRC builds
/// the new actions with the constructor that takes chips, so the amounts,
/// already in hundredths, are multiplied by 100 once more; the same here in HRC mode. Fixed, the
/// amounts are kept.
pub(crate) fn renumber(hand: &mut Hand) -> Thrown<()> {
    let mut position = [0usize; 11];
    for (i, seat) in hand.seats.iter().enumerate() {
        *usize::try_from(seat.seat)
            .ok()
            .and_then(|s| position.get_mut(s))
            .ok_or("seat out of bounds")? = i;
    }
    for event in hand.events.iter_mut() {
        if let Event::Action(a) = event {
            let player = *position.get(a.player).ok_or("player out of bounds")?;
            *event = if compat::hrc() {
                action(player, a.kind, a.amount as f64, a.all_in)?
            } else {
                action_at(a.street, player, a.kind, a.amount, a.all_in)?
            };
        }
    }
    Ok(())
}

/// The usual choice: after the big blind if one was posted, else from the button.
pub(crate) fn order(seats: &Seats, big_blind: Option<&str>, button: i64) -> Thrown<Vec<Seat>> {
    match big_blind {
        Some(_) => after_big_blind(seats, big_blind),
        None => from_button(seats, button),
    }
}

/// `C_mS_.m1892_a`: index of a player by name; a name containing "[ME]" is "Hero".
pub(crate) fn find(seats: &[Seat], name: &str) -> Thrown<usize> {
    let name = if name.contains("[ME]") { "Hero" } else { name };
    seats
        .iter()
        .position(|s| s.name == name)
        .ok_or_else(|| format!("Player '{name}'not found."))
}

/// The player of an action line. HRC looks the name up with [`find`], so a line that looks like
/// an action of somebody not at the table (a chat line can) rejects the hand; that stays so in
/// HRC mode. Fixed, such a line is skipped (`Ok(None)`).
pub(crate) fn actor(seats: &[Seat], name: &str) -> Thrown<Option<usize>> {
    match find(seats, name) {
        Ok(player) => Ok(Some(player)),
        Err(e) if compat::hrc() => Err(e),
        Err(_) => Ok(None),
    }
}

/// `new ly(street, player, kind, amount, allIn)`.
pub(crate) fn action_at(
    street: i8,
    player: usize,
    kind: ActionKind,
    amount: i64,
    all_in: bool,
) -> Thrown<Event> {
    if amount > 140_737_488_355_328 {
        return Err("amount too large".into());
    }
    Ok(Event::Action(PlayerAction {
        street,
        player,
        kind,
        amount,
        all_in,
    }))
}

/// `new ly(player, kind, chips, allIn)`, the deprecated constructor most
/// parsers use: no street, the amount rounded to hundredths.
pub(crate) fn action(player: usize, kind: ActionKind, chips: f64, all_in: bool) -> Thrown<Event> {
    action_at(-1, player, kind, round(chips * 100.0), all_in)
}

/// `String.indexOf`, -1 if absent.
pub(crate) fn index_of(text: &str, needle: &str) -> i64 {
    text.find(needle).map_or(-1, |i| i as i64)
}

/// `text.substring(begin, end)` with Java's bounds check: what was looked for is not in the hand.
pub(crate) fn substring(text: &str, begin: i64, end: i64) -> Thrown<&str> {
    if begin < 0 || end > text.len() as i64 || begin > end {
        return Err("the hand is cut off, or a line of it is missing or unlike the others".into());
    }
    Ok(&text[begin as usize..end as usize])
}

/// Fixed mode, for the formats whose raises give the chips the player adds ("raises [600]" on 888 and on
/// PartyPoker's "Trny:" format, where a big blind of 200 that raises to 600 prints 400): turns each raise into
/// the street total it makes, which is what the model promises and what every reader of a raise's amount uses
/// (My Hands' pots and stacks, the replay's "raises to"). `posts` are the blinds each player posted (index into
/// [`Hand::seats`], hundredths), which count towards the preflop total; antes do not. An all-in that makes no
/// more than the largest total so far is a call of what it adds (PartyPoker's "is all-In" is printed for both).
/// HRC keeps the printed amounts; so does HRC mode.
pub(crate) fn raises_to_totals(hand: &mut Hand, posts: &[(usize, i64)]) {
    if compat::hrc() {
        return;
    }
    let mut street = vec![0i64; hand.seats.len()];
    for &(p, chips) in posts {
        if let Some(s) = street.get_mut(p) {
            *s += chips;
        }
    }
    for event in hand.events.iter_mut() {
        match event {
            Event::Board { .. } => street.iter_mut().for_each(|s| *s = 0),
            Event::Action(a) => {
                let Some(before) = street.get(a.player).copied() else {
                    continue;
                };
                let most = street.iter().copied().max().unwrap_or(0);
                match a.kind {
                    ActionKind::Call => street[a.player] += a.amount,
                    ActionKind::Raise => {
                        let total = before + a.amount;
                        if a.all_in && total <= most {
                            a.kind = ActionKind::Call;
                        } else {
                            a.amount = total;
                        }
                        street[a.player] = total;
                    }
                    ActionKind::Fold | ActionKind::Check => {}
                }
            }
        }
    }
}

/// Fixed mode, for formats whose all-in line is always a raise to a street total (Winning's older text: "Player X
/// allin  (429)"), which they print for an all-in call for less as well: a raise to no more than the largest total so
/// far is a call of the difference. `posts` as for [`raises_to_totals`]. HRC keeps the raise to less.
pub(crate) fn all_in_raises_for_less_are_calls(hand: &mut Hand, posts: &[(usize, i64)]) {
    if compat::hrc() {
        return;
    }
    let mut street = vec![0i64; hand.seats.len()];
    for &(p, chips) in posts {
        if let Some(s) = street.get_mut(p) {
            *s += chips;
        }
    }
    for event in hand.events.iter_mut() {
        match event {
            Event::Board { .. } => street.iter_mut().for_each(|s| *s = 0),
            Event::Action(a) => {
                let Some(before) = street.get(a.player).copied() else {
                    continue;
                };
                let most = street.iter().copied().max().unwrap_or(0);
                match a.kind {
                    ActionKind::Call => street[a.player] += a.amount,
                    ActionKind::Raise => {
                        if a.all_in && a.amount <= most {
                            a.kind = ActionKind::Call;
                            street[a.player] = a.amount.max(before);
                            a.amount = (a.amount - before).max(0);
                        } else {
                            street[a.player] = a.amount;
                        }
                    }
                    ActionKind::Fold | ActionKind::Check => {}
                }
            }
        }
    }
}

/// Fixed mode, for formats with an all-in line the reader takes for a call whatever it was (Bovada's "All-in X",
/// iPoker text's "Call Allin X", X the chips added; only Bovada's "All-in(raise)" says it raises): an all-in call
/// whose street total goes above the largest total so far is a bet or raise to that total. Raises are street totals already; `posts` are
/// the blinds each player posted (index into [`Hand::seats`], hundredths). HRC reads every such line as a call.
pub(crate) fn all_in_calls_that_raise(hand: &mut Hand, posts: &[(usize, i64)]) {
    if compat::hrc() {
        return;
    }
    let mut street = vec![0i64; hand.seats.len()];
    for &(p, chips) in posts {
        if let Some(s) = street.get_mut(p) {
            *s += chips;
        }
    }
    for event in hand.events.iter_mut() {
        match event {
            Event::Board { .. } => street.iter_mut().for_each(|s| *s = 0),
            Event::Action(a) => {
                let Some(before) = street.get(a.player).copied() else {
                    continue;
                };
                let most = street.iter().copied().max().unwrap_or(0);
                match a.kind {
                    ActionKind::Call => {
                        let total = before + a.amount;
                        if a.all_in && total > most {
                            a.kind = ActionKind::Raise;
                            a.amount = total;
                        }
                        street[a.player] = total;
                    }
                    ActionKind::Raise => street[a.player] = a.amount,
                    ActionKind::Fold | ActionKind::Check => {}
                }
            }
        }
    }
}

/// Street number of a board line in the parsers that count from 0: flop 0, turn 1, river 2.
pub(crate) fn street_from_zero(name: &str) -> i32 {
    match name.chars().next() {
        Some('F' | 'f') => 0,
        Some('T' | 't') => 1,
        Some('R' | 'r') => 2,
        _ => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(numbers: &[i32]) -> Seats {
        let mut seats = empty_seats();
        for &n in numbers {
            put(
                &mut seats,
                n as i64 - 1,
                Seat::new(&format!("p{n}"), n, 1000.0),
            )
            .unwrap();
        }
        seats
    }

    fn names(seats: &[Seat]) -> Vec<&str> {
        seats.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn action_order() {
        let seats = table(&[1, 3, 4, 7]);
        assert_eq!(
            names(&from_button(&seats, 3).unwrap()),
            ["p1", "p3", "p4", "p7"]
        );
        assert_eq!(
            names(&from_button(&seats, 7).unwrap()),
            ["p4", "p7", "p1", "p3"]
        );
        assert!(from_button(&seats, 2).is_err());
        assert_eq!(
            names(&from_button(&table(&[2, 9]), 9).unwrap()),
            ["p9", "p2"]
        );
        assert_eq!(
            names(&after_big_blind(&seats, Some("p4")).unwrap()),
            ["p7", "p1", "p3", "p4"]
        );
        assert_eq!(
            names(&after_big_blind(&seats, Some("nobody")).unwrap()),
            ["p1", "p3", "p4", "p7"]
        );
        assert!(after_big_blind(&seats, None).is_err());
        assert!(after_big_blind(&empty_seats(), None).unwrap().is_empty());
        assert!(from_button(&empty_seats(), 1).is_err());
        assert!(put(&mut empty_seats(), 10, Seat::new("x", 11, 1.0)).is_err());
        assert!(put(&mut empty_seats(), -1, Seat::new("x", 0, 1.0)).is_err());
    }
}
