//! Who posted an ante, and how much: read from the posts of the hand, never from the site or from the size of the ante
//! (HRC keeps one amount and lets every player post it).
//!
//! Online every player posts the same ante; live, the big blind alone posts one for the table. The amounts are whatever
//! the level, the room or the site says, and are kept as they stand.

use crate::jtext::{amount, parse_int};
use crate::model::Hand;
use crate::sites::{index_of, substring};
use theta_preflop::betting::AnteType;

/// One post before the cards: the seat (index into [`Hand::seats`]) and the chips.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Post {
    seat: usize,
    chips: f64,
    big_blind: bool,
}

/// The value of an attribute of an XML element.
fn attribute<'a>(element: &'a str, name: &str) -> Option<&'a str> {
    let at = element.find(&format!(" {name}=\""))? + name.len() + 3;
    element[at..].split('"').next()
}

/// The amount at the start of `text`, after a currency sign, brackets or the like.
fn chips(text: &str) -> Option<f64> {
    let digits = text.trim_start_matches(|c: char| !c.is_ascii_digit());
    let end = digits
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(digits.len());
    amount(Some(digits[..end].trim_end_matches(['.', ',']))).ok()
}

/// A line of the text formats: "NAME: posts the ante 25", "NAME antes 25", "Player NAME ante (25)", "NAME : Ante chip 25", ...
fn of_line(hand: &Hand, line: &str) -> Option<Post> {
    let line = line.trim();
    let named = |line: &str| {
        let seats = hand
            .seats
            .iter()
            .enumerate()
            .filter(|(_, s)| !s.name.is_empty());
        // The longest name the line starts with: one name can begin another.
        let (seat, name) = seats
            .filter(|(_, s)| line.starts_with(s.name.as_str()))
            .max_by_key(|(_, s)| s.name.len())
            .map(|(i, s)| (i, s.name.len()))?;
        let rest = line[name..].to_lowercase();
        rest.starts_with([' ', ':'])
            .then(|| (seat, rest.trim_start_matches([' ', ':']).to_string()))
    };
    // Bovada names seats by position and marks the hero, whom the parser renames "Hero": "Dealer [ME] : Ante chip 5".
    let hero = || {
        let at = line.find(" [ME]")?;
        let seat = hand.seats.iter().position(|s| s.name == "Hero")?;
        let rest = line[at + 5..].to_lowercase();
        rest.starts_with([' ', ':'])
            .then(|| (seat, rest.trim_start_matches([' ', ':']).to_string()))
    };
    let (seat, rest) = named(line)
        .or_else(|| named(line.strip_prefix("Player ")?))
        .or_else(hero)?;
    let what = ["posts ", "post "]
        .iter()
        .find_map(|p| rest.strip_prefix(p))
        .unwrap_or(&rest);
    let what = what.strip_prefix("the ").unwrap_or(what);
    if let Some(after) = what.strip_prefix("big blind") {
        return Some(Post {
            seat,
            chips: chips(after)?,
            big_blind: true,
        });
    }
    let after = what
        .strip_prefix("antes")
        .or_else(|| what.strip_prefix("ante"))?;
    after.starts_with([' ', '(', '[']).then_some(())?;
    Some(Post {
        seat,
        chips: chips(after)?,
        big_blind: false,
    })
}

/// An element of the two XML formats: iPoker's `<action player="NAME" type="15" sum="25">` and Merge's
/// `<event type="ANTE" player="SEAT" amount="25"/>`.
fn of_element(hand: &Hand, element: &str) -> Option<Post> {
    let kind = attribute(element, "type")?;
    let player = attribute(element, "player")?;
    if element.starts_with("action ") {
        let seat = hand.seats.iter().position(|s| s.name == player)?;
        let big_blind = match kind {
            "2" => true,
            "15" => false,
            _ => return None,
        };
        return Some(Post {
            seat,
            chips: amount(attribute(element, "sum")).ok()?,
            big_blind,
        });
    }
    if element.starts_with("event ") {
        let number = parse_int(Some(player)).ok()?;
        let seat = hand.seats.iter().position(|s| s.seat == number)?;
        let big_blind = match kind {
            "BIG_BLIND" => true,
            "ANTE" => false,
            _ => return None,
        };
        return Some(Post {
            seat,
            chips: chips(attribute(element, "amount")?)?,
            big_blind,
        });
    }
    None
}

/// The posts in the order of the text.
fn posts(hand: &Hand) -> Vec<Post> {
    if hand.text.trim_start().starts_with('<') {
        return hand
            .text
            .split('<')
            .filter_map(|e| of_element(hand, e))
            .collect();
    }
    let cards = index_of(&hand.text, "HOLE CARDS");
    let before = if cards > 0 {
        substring(&hand.text, 0, cards).unwrap_or(&hand.text)
    } else {
        &hand.text
    };
    before.lines().filter_map(|l| of_line(hand, l)).collect()
}

/// Sets the ante and who posts it from the posts of the hand; a hand without any keeps what its parser read. The ante is
/// the largest one posted, and a smaller post counts as short only of a player all-in from it. Posts that fit neither
/// rule the solver has leave the hand as it is with the reason in [`Hand::unsolvable`]: its pot would not be the hand's.
fn settle(hand: &mut Hand) {
    let posts = posts(hand);
    let n = hand.seats.len();
    let mut paid = vec![0.0f64; n];
    posts
        .iter()
        .filter(|p| !p.big_blind)
        .for_each(|p| paid[p.seat] += p.chips);
    let payers: Vec<usize> = (0..n).filter(|&i| paid[i] > 0.0).collect();
    let largest = paid.iter().copied().fold(0.0, f64::max);
    match payers[..] {
        [] => return,
        [only] if n > 1 => {
            if only != n - 1 {
                hand.unsolvable = Some(format!(
                    "only {} posted an ante, and that is not the big blind",
                    hand.seats[only].name
                ));
            }
            let at = |big_blind: bool| {
                posts
                    .iter()
                    .position(|p| p.seat == only && p.big_blind == big_blind)
            };
            let blind = at(true).map_or(0.0, |i| posts[i].chips);
            let nothing_left = hand.seats[only].stack - blind - largest <= theta_runtime::amount::CHIPS_APART;
            // The order matters to a big blind who cannot cover both: the one posted second is the one cut short.
            // Hand histories list the ante first whatever the order, so the amounts say it where they can.
            let ante_first = if nothing_left {
                blind < hand.blind_chips[0] - theta_runtime::amount::CHIPS_APART
            } else {
                at(false) < at(true)
            };
            hand.ante_type = Some(if ante_first {
                AnteType::BigBlindAnteFirst
            } else {
                AnteType::BigBlindBlindFirst
            });
        }
        _ => {
            hand.ante_type = Some(AnteType::Regular);
            // Everyone posts the ante, or what they have.
            if let Some(i) =
                (0..n).find(|&i| (paid[i] - largest.min(hand.seats[i].stack)).abs() > theta_runtime::amount::CHIPS_APART)
            {
                hand.unsolvable = Some(format!(
                    "{} posted an ante of {} and is not all-in, where the largest is {largest}",
                    hand.seats[i].name, paid[i]
                ));
            }
        }
    }
    hand.blind_chips[2] = largest;
    hand.antes = paid;
}

/// A parsed hand with its antes settled (HRC mode: as parsed, and who posted them).
pub(crate) fn settled(hand: Result<Hand, String>) -> Result<Hand, String> {
    let mut hand = hand?;
    if theta_runtime::compat::hrc() {
        let mut read = hand.clone();
        settle(&mut read);
        // (More than one posted it: every player's, though one who sat out posted none, as HRC takes it.)
        hand.ante_type = read.ante_type.filter(|k| read.unsolvable.is_none() || *k == AnteType::Regular);
    } else {
        settle(&mut hand);
    }
    Ok(hand)
}
