//! The names of the positions: the one place that lists, orders, reads and writes them. The app's twin is `web/app/js/positions.js`
//! (theta-server), held to this file by `tests/positions.rs`.
//!
//! Our names count back from the big blind: n-handed = the last n of [`NAMES`]. Other names are kept where files and answers have them:
//! theta's own preflop tables ([`seat_names`]: BU, and UTG, UTG+1.. counted from the first seat) and HRC's ([`hrc_names`]). GTO Wizard
//! counts from the first seat too, but its 6-max UTG is our LJ: such a name is read only with the table's size ([`Position::at_table`]).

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
    pub fn read(name: &str) -> Result<Position, String> {
        Self::of(name).ok_or_else(|| format!("unknown seat '{name}' ({})", NAMES.join(" ")))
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

    /// The place in the order they act after the flop: the blinds first, the button last. (Heads-up the small blind has the button: not here.)
    pub fn after_flop(self) -> usize {
        (self as usize + 2) % NAMES.len()
    }

    /// Its name among [`GROUPS`].
    pub fn group(self) -> &'static str {
        GROUPS[(self as usize).saturating_sub(2)]
    }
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
        assert_eq!(Position::read("BU").unwrap_err(), "unknown seat 'BU' (U9 U8 U7 LJ HJ CO BTN SB BB)");
        let table = |n, dead| (0..n).map(|s| Position::at(s, n, dead).map_or("-", Position::name)).collect::<Vec<_>>().join(" ");
        assert_eq!((table(4, false).as_str(), table(4, true).as_str()), ("CO BTN SB BB", "HJ CO BTN BB"));
        assert_eq!((table(9, true).as_str(), Position::at(3, 3, false)), ("- U9 U8 U7 LJ HJ CO BTN BB", None));
        let mut after = Position::ALL;
        after.sort_by_key(|p| p.after_flop());
        assert_eq!(after.map(Position::name), ["SB", "BB", "U9", "U8", "U7", "LJ", "HJ", "CO", "BTN"]);
        assert_eq!(["U9", "U7", "LJ", "BTN", "BU", "SB", "BB", "UTG+1", "MP"].map(group_of), ["EP", "EP", "LJ", "BTN", "BTN", "SB", "BB", "EP", "EP"]);
    }
}
