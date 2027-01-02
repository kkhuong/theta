//! The names of the positions: the one place that lists, orders, reads and writes them. The app's twin is `web/app/js/positions.js`
//! (theta-server), held to this file by `tests/positions.rs`.
//!
//! Our names count back from the big blind: n-handed = the last n of [`NAMES`]. Other names are kept where files and answers have them:
//! theta's own preflop tables ([`seat_names`]: BU, and UTG, UTG+1.. counted from the first seat) and HRC's ([`hrc_names`]). GTO Wizard
//! counts from the first seat too, but its 6-max UTG is our LJ: such a name is read only with the table's size ([`Position::at_table`]).

use std::fmt;

/// Our names in the order they act before the flop.
pub const NAMES: [&str; 9] = ["U9", "U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
/// The positions that statistics and opponent models tell apart: EP is every seat before the LJ.
pub const GROUPS: [&str; 7] = ["EP", "LJ", "HJ", "CO", "BTN", "SB", "BB"];

/// A position, in the order they act before the flop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Position {
    U9,
    U8,
    U7,
    LJ,
    HJ,
    CO,
    BTN,
    SB,
    BB,
}

impl Position {
    pub const ALL: [Position; 9] = {
        use Position::*;
        [U9, U8, U7, LJ, HJ, CO, BTN, SB, BB]
    };

    pub fn name(self) -> &'static str {
        NAMES[self as usize]
    }

    /// One of our names, in either case.
    pub fn of(name: &str) -> Option<Position> {
        NAMES.iter().position(|x| x.eq_ignore_ascii_case(name)).map(|i| Self::ALL[i])
    }

    /// [`Position::of`], or an error that lists the names.
    pub fn read(name: &str) -> Result<Position, UnknownSeat> {
        Self::of(name).ok_or_else(|| UnknownSeat(name.into()))
    }

    /// The position of a name at a table of `players`: ours, or GTO Wizard's (UTG, UTG+1 or UTG1, .. from the first seat, up to the LJ;
    /// 6-handed its UTG is the LJ). `None` for a name that table does not have.
    pub fn at_table(name: &str, players: usize) -> Option<Position> {
        let name = name.trim().to_ascii_uppercase();
        let first = 9usize.checked_sub(players)?;
        let p = match name.strip_prefix("UTG") {
            None => Self::of(&name)?,
            Some(n) => {
                let i = [&["", ""], &["+1", "1"], &["+2", "2"]].iter().position(|x| x.contains(&n))?;
                *Self::ALL[..if players == 6 { 4 } else { 3 }].get(first + i)?
            }
        };
        (players > 1 && p as usize >= first).then_some(p)
    }

    /// Who sits at place `seat` (preflop order, the big blind last) of a table of `n`; after a dead small blind its place stays empty.
    /// `None` before the U9.
    pub fn at(seat: usize, n: usize, dead_sb: bool) -> Option<Position> {
        let back = n.checked_sub(seat + 1)? + usize::from(dead_sb && seat + 1 < n);
        Some(Self::ALL[8usize.checked_sub(back)?])
    }

    /// The place in the order they act after the flop: the blinds first, the button last. Heads-up the big blind is first: the button posts the
    /// small blind, and is called BTN or SB. `dealt_in`: players dealt in, which alone tells the two apart; not said, more than two.
    pub fn after_flop(self, dealt_in: Option<usize>) -> usize {
        let (n, seat) = if dealt_in == Some(2) { (2, usize::from(self == Position::BB)) } else { (NAMES.len(), self as usize) };
        postflop_place(n, false, seat)
    }

    /// Its name among [`GROUPS`].
    pub fn group(self) -> &'static str {
        GROUPS[(self as usize).saturating_sub(2)]
    }
}

/// The seat that acts first after the flop at a table of `n` (seats in preflop order, the big blind last): the first one left of the button. The small
/// blind; the big blind heads-up (the small blind is the button) and with a dead small blind (`dead_sb`). With [`postflop_place`] the one place of this
/// rule: everything that needs who is out of position asks here.
pub fn first_after_flop(n: usize, dead_sb: bool) -> usize {
    if n == 2 || dead_sb { n - 1 } else { n - 2 }
}

/// `seat`'s place in the order of play after the flop: 0 acts first, `n - 1` (the button) last.
pub fn postflop_place(n: usize, dead_sb: bool, seat: usize) -> usize {
    (seat + n - first_after_flop(n, dead_sb)) % n
}

/// A table as far as a call says it, for the seats of the players in the pot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Players dealt in; `None`: nobody said, and more than two.
    pub dealt_in: Option<usize>,
    /// Nobody sat in the small blind.
    pub dead_sb: bool,
}

/// A name that is none of our seats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownSeat(pub String);

impl fmt::Display for UnknownSeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown seat '{}' ({})", self.0, NAMES.join(" "))
    }
}

impl std::error::Error for UnknownSeat {}

impl theta_runtime::error::Case for UnknownSeat {
    fn fault(&self) -> Option<theta_runtime::fault::Fault> {
        None
    }
}

/// Why players cannot sit as a call says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrongSeats {
    /// Listed in another order than they act in after the flop.
    OutOfOrder { first: Position, later: Position, dealt_in: Option<usize> },
    OneSeat(Position, Position),
    TooMany { in_the_pot: usize, dealt_in: usize },
    NoSuchSeat { seat: Position, table: Table },
    /// A player at one place of a table, named after the seat at another.
    /// `after_dead_sb`: every name would be right at a table without a small blind.
    NamedOtherwise { name: Position, place: usize, seat: Position, after_dead_sb: bool },
    /// Players listed `listed` of them before (or after) `seat`, where only `seats` seats act before (after) it.
    NoRoom { seat: Position, listed: usize, seats: usize, before: bool },
    /// A call that says twice who is in the pot, and a player's seat once.
    NotInThePot(Position),
    /// The same, and another number of players.
    TwoPots { said: usize, listed: usize },
    /// A table of two sizes: `seats.players` and the seats a call lists.
    TwoSizes { said: usize, listed: usize },
    /// Nobody folded, and more were dealt in than are in the pot.
    SomebodyFolded { in_the_pot: usize, dealt_in: usize },
    /// With two dealt in the button posts the small blind.
    DeadSmallBlindOfTwo,
}

impl fmt::Display for WrongSeats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            WrongSeats::OutOfOrder { first: Position::SB, later: Position::BB, dealt_in: None } => write!(
                f,
                "SB acts before BB at a table of three or more. Heads-up BB acts first: say that two were dealt in (seats.players: 2)"
            ),
            WrongSeats::OutOfOrder { first, later, dealt_in } => {
                let table = if dealt_in == Some(2) { ", with two dealt in" } else { "" };
                write!(f, "{} acts before {} after the flop{table}: list them in that order, each with their own range and stack", first.name(), later.name())
            }
            WrongSeats::OneSeat(a, b) if a == b => write!(f, "two players in the {}", a.name()),
            WrongSeats::OneSeat(a, b) => write!(f, "{} and {} are one seat with two dealt in: the button posts the small blind", a.name(), b.name()),
            WrongSeats::TooMany { in_the_pot, dealt_in } => write!(f, "{in_the_pot} players in the pot, and {dealt_in} were dealt in"),
            WrongSeats::NoSuchSeat { seat, table } => {
                let of = table.dealt_in.map(|n| format!(" of {n}")).unwrap_or_default();
                let dead = if table.dead_sb { " without a small blind" } else { "" };
                write!(f, "a table{of}{dead} has no {}", seat.name())
            }
            WrongSeats::NamedOtherwise { name, place, seat, after_dead_sb } => {
                let other = if after_dead_sb { ": right where nobody sat in the small blind, which has to be said (seats.dead_sb)" } else { "" };
                write!(f, "a player called {} is in seat {place}, which is the {}{other}", name.name(), seat.name())
            }
            WrongSeats::NoRoom { seat, listed, seats, before } => {
                let (side, end) = if before { ("before", "first") } else { ("after", "last") };
                let why = if seats == 0 { format!("acts {end}") } else { format!("has {seats} seats {side} it") };
                write!(f, "{} {why} after the flop, and {listed} of the players are listed {side} it: list them in the order they act", seat.name())
            }
            WrongSeats::NotInThePot(seat) => write!(f, "a player is in the {}, which is not among them: who is in the pot is said twice, and has to be the same", seat.name()),
            WrongSeats::TwoPots { said, listed } => write!(f, "{said} seats, and the call has {listed} players: who is in the pot is said twice, and has to be the same"),
            WrongSeats::TwoSizes { said, listed } => write!(f, "{said}, and table_stacks has {listed} seats: how many were dealt in is one number"),
            WrongSeats::SomebodyFolded { in_the_pot, dealt_in } => write!(f, "nobody folded and {in_the_pot} are in the pot, and {dealt_in} were dealt in"),
            WrongSeats::DeadSmallBlindOfTwo => write!(f, "dead_sb: with two dealt in the button posts the small blind"),
        }
    }
}

impl std::error::Error for WrongSeats {}

impl Table {
    /// Of `n` seats, whose players sit at `places` (preflop order, the big blind last). Nobody was in the small blind where that is `said`, or else where who
    /// sits right before the big blind is called the button (`names`, by player). **The one place that decides it.** The order players are listed in says
    /// nothing: they may be listed in any.
    pub fn of_places(said: Option<bool>, n: usize, places: &[usize], names: &[Option<Position>]) -> Table {
        let button = || places.iter().zip(names).any(|(&place, &name)| place + 2 == n && name == Some(Position::BTN));
        Table { dealt_in: Some(n), dead_sb: n > 2 && said.unwrap_or_else(button) }
    }

    /// [`Table::of_places`] for two players of whom the call says who is in position, at `ip`: nobody who acts last is in the small blind.
    pub fn of_two_places(said: Option<bool>, n: usize, ip: usize) -> Table {
        Table::of_places(said.or((ip + 2 == n).then_some(true)), n, &[], &[])
    }

    /// Refuses another number dealt in than the `listed` seats.
    pub fn check_size(self, listed: usize) -> Result<(), WrongSeats> {
        self.dealt_in.filter(|&said| said != listed).map_or(Ok(()), |said| Err(WrongSeats::TwoSizes { said, listed }))
    }

    /// The seat a player is named after: ours, the button as BU too, and GTO Wizard's where it is said how many were dealt in. `None`: another name.
    pub fn named(self, name: &str) -> Option<Position> {
        let name = our_button(name.trim());
        // (GTO Wizard has no table without a small blind: its names there are those of one player more.)
        let at = |n| Position::at_table(name, n + usize::from(self.dead_sb));
        self.dealt_in.and_then(at).or_else(|| Position::of(name))
    }

    /// Whether a name that is none of ours would be a seat (GTO Wizard's UTG, UTG+1..) were it said how many were dealt in.
    pub fn needs_its_size(self, name: &str) -> bool {
        self.named(name).is_none() && self.dealt_in.is_none() && (2..=NAMES.len()).any(|n| Position::at_table(name, n).is_some())
    }

    fn has(self, seat: Position) -> bool {
        let names = self.dealt_in.map_or(NAMES.len(), |n| n + usize::from(self.dead_sb));
        let heads_up = self.dealt_in == Some(2) && seat == Position::BTN;
        (heads_up || seat as usize + names >= NAMES.len()) && !(self.dead_sb && seat == Position::SB)
    }

    /// Refuses more players in the pot than were dealt in.
    pub fn check_count(self, in_the_pot: usize) -> Result<(), WrongSeats> {
        let few = self.dealt_in.filter(|&n| n < in_the_pot);
        few.map_or(Ok(()), |dealt_in| Err(WrongSeats::TooMany { in_the_pot, dealt_in }))
    }

    /// Refuses seats that this table does not have or that two players share, in whatever order they are named.
    pub fn check_seats(self, seats: &[Position]) -> Result<(), WrongSeats> {
        if self.dead_sb && self.dealt_in == Some(2) {
            return Err(WrongSeats::DeadSmallBlindOfTwo);
        }
        self.check_count(seats.len())?;
        if let Some(&seat) = seats.iter().find(|&&seat| !self.has(seat)) {
            return Err(WrongSeats::NoSuchSeat { seat, table: self });
        }
        let mut by_place = seats.to_vec();
        by_place.sort_by_key(|seat| seat.after_flop(self.dealt_in));
        let shared = by_place.windows(2).find(|two| two[0].after_flop(self.dealt_in) == two[1].after_flop(self.dealt_in));
        shared.map_or(Ok(()), |two| Err(WrongSeats::OneSeat(two[0], two[1])))
    }

    /// Refuses players (`None`: whose seats nobody knows) who are others than those of `in_pot`, which the call gives beside them.
    pub fn check_in_pot(self, in_pot: &[Position], players: &[Option<Position>]) -> Result<(), WrongSeats> {
        if in_pot.len() != players.len() {
            return Err(WrongSeats::TwoPots { said: in_pot.len(), listed: players.len() });
        }
        // (Heads-up BTN and SB are one seat.)
        let place = |seat: Position| seat.after_flop(self.dealt_in);
        let other = players.iter().flatten().find(|&&seat| !in_pot.iter().any(|&p| place(p) == place(seat)));
        other.map_or(Ok(()), |&seat| Err(WrongSeats::NotInThePot(seat)))
    }

    /// [`Table::check_seats`], and refuses players listed in another order than they act in after the flop (`None`: whose seats nobody knows), or with more of
    /// them before or after a known seat than there are seats.
    pub fn check_order(self, players: &[Option<Position>]) -> Result<(), WrongSeats> {
        let (listed, in_the_pot) = (players.iter().copied().flatten().collect::<Vec<_>>(), players.len());
        let listed = &listed[..];
        self.check_seats(listed)?;
        let wrong = listed.windows(2).find(|two| two[0].after_flop(self.dealt_in) > two[1].after_flop(self.dealt_in));
        // (With more than two in the pot more than two were dealt in.)
        let dealt_in = self.dealt_in.or((in_the_pot > 2).then_some(in_the_pot));
        if let Some(two) = wrong {
            return Err(WrongSeats::OutOfOrder { first: two[1], later: two[0], dealt_in });
        }
        let place = |seat: Position| seat.after_flop(self.dealt_in);
        let mut places: Vec<usize> = Position::ALL.into_iter().filter(|&seat| self.has(seat)).map(place).collect();
        places.sort_unstable();
        places.dedup();
        for (at, seat) in players.iter().enumerate().filter_map(|(at, seat)| Some((at, (*seat)?))) {
            let before = places.iter().filter(|&&p| p < place(seat)).count();
            let after = places.iter().filter(|&&p| p > place(seat)).count();
            for (listed, seats, before) in [(at, before, true), (in_the_pot - 1 - at, after, false)] {
                if listed > seats {
                    return Err(WrongSeats::NoRoom { seat, listed, seats, before });
                }
            }
        }
        Ok(())
    }

    /// Refuses a player named after another seat than the one at their place (`places`: preflop order, the big blind last, listed as they act after the flop;
    /// `names`: as [`Table::named`], by player). A place without a name of ours says nothing.
    pub fn check_names(self, places: &[usize], names: &[Option<Position>]) -> Result<(), WrongSeats> {
        let Some(n) = self.dealt_in else { return Ok(()) };
        let wrong = |dead_sb: bool| {
            places.iter().zip(names).find_map(|(&place, &name)| {
                let (name, seat) = (name?, Position::at(place, n, dead_sb)?);
                let same = name.after_flop(self.dealt_in) == seat.after_flop(self.dealt_in);
                (!same).then_some((name, place, seat))
            })
        };
        let after_dead_sb = n > 2 && !self.dead_sb && wrong(true).is_none();
        wrong(self.dead_sb).map_or(Ok(()), |(name, place, seat)| Err(WrongSeats::NamedOtherwise { name, place, seat, after_dead_sb }))
    }
}

/// Two places of a table (preflop order, the big blind last) listed in another order than they act in after the flop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlacesOutOfOrder {
    first: usize,
    later: usize,
}

impl fmt::Display for PlacesOutOfOrder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "seat {} acts before seat {} after the flop", self.first, self.later)
    }
}

impl std::error::Error for PlacesOutOfOrder {}

/// Refuses players at these places of a table of `n` who do not act in this order after the flop (`dead_sb`: [`Table::of_places`]).
pub fn check_places(seats: &[usize], n: usize, dead_sb: bool) -> Result<(), PlacesOutOfOrder> {
    let wrong = seats.windows(2).find(|two| postflop_place(n, dead_sb, two[0]) > postflop_place(n, dead_sb, two[1]));
    wrong.map_or(Ok(()), |two| Err(PlacesOutOfOrder { first: two[1], later: two[0] }))
}

/// A name with the button called as we call it (theta's preflop tables and HRC: BU).
pub fn our_button(name: &str) -> &str {
    if name.eq_ignore_ascii_case("BU") { "BTN" } else { name }
}

/// The group of a seat of any table: what is no named position is an early one.
pub fn group_of(name: &str) -> &'static str {
    NAMES.iter().position(|x| *x == our_button(name)).map_or(GROUPS[0], |i| Position::ALL[i].group())
}

/// Our names of a table of `players`, in the order they act before the flop (nine at most; heads-up SB, BB).
pub fn names(players: usize) -> &'static [&'static str] {
    if players < 2 { &[] } else { &NAMES[9 - players.min(9)..] }
}

/// The blinds, before them as many of `late` as there are players, before those `early(how many)`.
fn counted_back(players: usize, dead_sb: bool, late: &[&str], early: impl Fn(usize) -> Vec<String>) -> Vec<String> {
    let last = |of: &[&str], n: usize| of[of.len().saturating_sub(n)..].iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let blinds = last(if dead_sb { &["BB"] } else { &["SB", "BB"] }, players);
    let late = last(late, players - blinds.len());
    [early(players - blinds.len() - late.len()), late, blinds].concat()
}

/// The seat names of theta's preflop tables (`nash` gives seats and model assignments these, files have them): UTG, UTG+1.., LJ, HJ, CO, BU,
/// SB (unless `skip_sb`), BB; heads-up SB, BB.
pub fn seat_names(players: usize, skip_sb: bool) -> Vec<String> {
    let early = |n| (0..n).map(|i| if i == 0 { "UTG".into() } else { format!("UTG+{i}") }).collect();
    counted_back(players, skip_sb && players != 2, &["LJ", "HJ", "CO", "BU"], early)
}

/// Our names of the seats of a hand, for people to read, in action order: BTN SB BB and what comes before them, U10 and on before [`NAMES`]. Without a
/// small blind (`skip_sb`) the seats before it stay what they are. `None` for a table of fewer than two.
pub fn our_names(players: usize, skip_sb: bool) -> Option<Vec<String>> {
    /// The seat before LJ: U7, seven players from the end.
    const LAST_EARLY_SEAT: usize = 7;
    let early = |how_many: usize| (LAST_EARLY_SEAT..LAST_EARLY_SEAT + how_many).rev().map(|seat| format!("U{seat}")).collect();
    (players >= 2).then(|| counted_back(players, skip_sb, &["LJ", "HJ", "CO", "BTN"], early))
}

/// HRC's names of the seats in action order (its `pJ`), with the small blind or (`skip_sb`) without. `None` outside 1 to 10 players,
/// where HRC has no names.
pub fn hrc_names(players: usize, skip_sb: bool) -> Option<Vec<String>> {
    const EARLY: [&str; 7] = ["", "UTG", "UTG MP", "UTG EP MP", "UTG EP MP1 MP2", "UTG EP1 EP2 MP1 MP2", "UTG EP1 EP2 MP1 MP2 MP3"];
    let early = |n: usize| EARLY[n].split_whitespace().map(String::from).collect();
    (1..=10).contains(&players).then(|| counted_back(players, skip_sb, &["HJ", "CO", "BU"], early))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_reads_our_names_of_the_seats() {
        let of = |players, skip_sb| our_names(players, skip_sb).unwrap();
        for n in 2..=9 {
            assert_eq!(of(n, false), names(n));
        }
        assert_eq!(of(3, true), ["CO", "BTN", "BB"]);
        assert_eq!(of(10, false)[..2], ["U10", "U9"]);
        assert_eq!(of(9, true)[..2], ["U10", "U9"]);
        assert_eq!(of(2, true), ["BTN", "BB"]);
        assert_eq!((our_names(0, false), our_names(1, false)), (None, None));
    }

    /// Every table written out, as the lists were before they were one.
    #[test]
    fn every_table_has_the_names_it_always_had() {
        let hrc = |n, skip| hrc_names(n, skip).unwrap().join(",");
        let with = ["BB", "SB,BB", "BU,SB,BB", "CO,BU,SB,BB", "HJ,CO,BU,SB,BB", "UTG,HJ,CO,BU,SB,BB", "UTG,MP,HJ,CO,BU,SB,BB", "UTG,EP,MP,HJ,CO,BU,SB,BB", "UTG,EP,MP1,MP2,HJ,CO,BU,SB,BB", "UTG,EP1,EP2,MP1,MP2,HJ,CO,BU,SB,BB"];
        let without = ["BB", "BU,BB", "CO,BU,BB", "HJ,CO,BU,BB", "UTG,HJ,CO,BU,BB", "UTG,MP,HJ,CO,BU,BB", "UTG,EP,MP,HJ,CO,BU,BB", "UTG,EP,MP1,MP2,HJ,CO,BU,BB", "UTG,EP1,EP2,MP1,MP2,HJ,CO,BU,BB", "UTG,EP1,EP2,MP1,MP2,MP3,HJ,CO,BU,BB"];
        for n in 1..=10 {
            assert_eq!((hrc(n, false).as_str(), hrc(n, true).as_str()), (with[n - 1], without[n - 1]));
        }
        assert!(hrc_names(0, false).is_none() && hrc_names(11, false).is_none());
        let theta = |n, skip| seat_names(n, skip).join(",");
        let with = ["", "BB", "SB,BB", "BU,SB,BB", "CO,BU,SB,BB", "HJ,CO,BU,SB,BB", "LJ,HJ,CO,BU,SB,BB", "UTG,LJ,HJ,CO,BU,SB,BB", "UTG,UTG+1,LJ,HJ,CO,BU,SB,BB", "UTG,UTG+1,UTG+2,LJ,HJ,CO,BU,SB,BB", "UTG,UTG+1,UTG+2,UTG+3,LJ,HJ,CO,BU,SB,BB"];
        let without = ["", "BB", "SB,BB", "CO,BU,BB", "HJ,CO,BU,BB", "LJ,HJ,CO,BU,BB", "UTG,LJ,HJ,CO,BU,BB", "UTG,UTG+1,LJ,HJ,CO,BU,BB", "UTG,UTG+1,UTG+2,LJ,HJ,CO,BU,BB"];
        for (n, x) in with.iter().enumerate() {
            assert_eq!(theta(n, false), *x);
        }
        for (n, x) in without.iter().enumerate() {
            assert_eq!(theta(n, true), *x);
        }
        assert_eq!((names(0).len(), names(1).len(), names(2), names(3), names(6)), (0, 0, &["SB", "BB"][..], &["BTN", "SB", "BB"][..], &["LJ", "HJ", "CO", "BTN", "SB", "BB"][..]));
    }

    /// GTO Wizard's tables, name by name; a name of a bigger table is none of a smaller one.
    #[test]
    fn a_name_that_depends_on_the_table_is_read_with_its_size() {
        let gtow = ["SB BB", "BTN SB BB", "CO BTN SB BB", "HJ CO BTN SB BB", "UTG HJ CO BTN SB BB", "UTG LJ HJ CO BTN SB BB", "UTG UTG+1 LJ HJ CO BTN SB BB", "UTG UTG+1 UTG+2 LJ HJ CO BTN SB BB"];
        for (n, table) in (2..).zip(gtow) {
            for (seat, name) in table.split(' ').enumerate() {
                for name in [name.to_string(), name.replace('+', ""), format!(" {} ", name.to_lowercase())] {
                    assert_eq!(Position::at_table(&name, n), Position::at(seat, n, false), "{name} of {n}");
                }
            }
            for name in ["UTG", "UTG+1", "UTG+2", "UTG+3", "UTG+", "BU", "EP", "MP", ""] {
                assert_eq!(Position::at_table(name, n).is_some(), table.split(' ').any(|x| x == name), "{name} of {n}");
            }
            for (i, name) in NAMES.iter().enumerate() {
                assert_eq!(Position::at_table(name, n).map(|p| p as usize), (i >= 9 - n).then_some(i), "{name} of {n}");
            }
        }
        assert_eq!((Position::at_table("BB", 1), Position::at_table("BB", 10)), (None, None));
    }

    #[test]
    fn a_place_its_position_and_its_order_after_the_flop() {
        for (i, p) in Position::ALL.into_iter().enumerate() {
            assert_eq!((p as usize, p.name(), Position::read(&p.name().to_lowercase())), (i, NAMES[i], Ok(p)));
        }
        assert_eq!(Position::read("BU").unwrap_err().to_string(), "unknown seat 'BU' (U9 U8 U7 LJ HJ CO BTN SB BB)");
        let table = |n, dead| (0..n).map(|s| Position::at(s, n, dead).map_or("-", Position::name)).collect::<Vec<_>>().join(" ");
        assert_eq!((table(4, false).as_str(), table(4, true).as_str()), ("CO BTN SB BB", "HJ CO BTN BB"));
        assert_eq!((table(9, true).as_str(), Position::at(3, 3, false)), ("- U9 U8 U7 LJ HJ CO BTN BB", None));
        let mut after = Position::ALL;
        after.sort_by_key(|p| p.after_flop(None));
        assert_eq!(after.map(Position::name), ["SB", "BB", "U9", "U8", "U7", "LJ", "HJ", "CO", "BTN"]);
        assert_eq!(["U9", "U7", "LJ", "BTN", "BU", "SB", "BB", "UTG+1", "MP"].map(group_of), ["EP", "EP", "LJ", "BTN", "BTN", "SB", "BB", "EP", "EP"]);
    }
}
