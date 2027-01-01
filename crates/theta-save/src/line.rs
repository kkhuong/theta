//! A line of play before a calculation that starts after the flop, as every `.theta` file writes one (docs/reference/saves.md, "A line of play"): `f` fold,
//! `x` check, `c` call, `b250` a bet or raise to 250 chips on this street (before the flop with the blind that is posted), joined by `-`; `/As9c7h` the
//! cards that begin a street. What nobody decides, the calls of a player who is all-in already, is not written.

use theta_runtime::error::Error;
use theta_runtime::err;
use theta_preflop::betting::{Action, ActionKind, HandSetup, Position};
use theta_preflop::cards::{cards_to_string, parse_cards, Board};

/// `pos` after what happens by itself: the calls of players who are all-in.
fn forced(mut pos: Position) -> Position {
    while pos.actor.is_some_and(|a| pos.state.is_all_in(a)) {
        pos = pos.call();
    }
    pos
}

/// The actions `line` on `board`, up to the street the board ends with.
pub fn to_file(setup: &HandSetup, line: &[Action], board: &Board) -> Result<String, Error> {
    let mut pos = Position::new(setup);
    let mut out: Vec<String> = vec![];
    let deal = |street: usize, out: &mut Vec<String>| {
        let of = |s: usize| board.streets.get(s).copied().ok_or("the line goes past its board");
        out.push(format!("/{}", cards_to_string(of(street)? & !of(street - 1)?)));
        Ok::<_, Error>(())
    };
    for a in line {
        while usize::from(a.street) > usize::from(pos.state.street) {
            pos = forced(pos);
            deal(usize::from(pos.state.street) + 1, &mut out)?;
            pos = pos.next_street();
        }
        if !pos.state.is_all_in(usize::from(a.player)) {
            out.push(match a.kind {
                ActionKind::Fold => "f".into(),
                ActionKind::Check => "x".into(),
                ActionKind::Call => "c".into(),
                ActionKind::Raise => format!("b{}", setup.grain.chips(a.amount)),
            });
        }
        pos = pos.replay(*a)?;
    }
    let last = board.streets.len() - 1;
    if usize::from(pos.state.street) < last && forced(pos.clone()).actor.is_some() {
        return Err(err!("the board is that of street {last}, but the first decision of the tree is on street {}", pos.state.street));
    }
    for street in usize::from(pos.state.street) + 1..board.streets.len() {
        deal(street, &mut out)?;
    }
    Ok(out.join("-"))
}

/// The position a file's line leads to.
fn at<'a>(setup: &'a HandSetup, line: &str) -> Result<Position<'a>, Error> {
    let mut pos = Position::new(setup);
    for t in line.split('-').filter(|t| !t.is_empty()) {
        pos = forced(pos);
        let wrong = || err!("line: {t} is not possible in {line}");
        if let Some(cards) = t.strip_prefix('/') {
            let many = parse_cards(cards).map_or(0, |c| c.count_ones());
            if pos.actor.is_some() || pos.state.street > 2 || many != if pos.state.street == 0 { 3 } else { 1 } {
                return Err(wrong());
            }
            pos = pos.next_street();
            continue;
        }
        if pos.actor.is_none() {
            return Err(wrong());
        }
        pos = match t {
            "f" => pos.fold(),
            "x" if pos.can_check() => pos.check(),
            "c" => pos.call(),
            _ => {
                let to = t.strip_prefix('b').and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite() && *x > 0.0).ok_or_else(wrong)?;
                if !pos.may_have_raised() {
                    return Err(wrong());
                }
                let next = pos.raise_as_given(setup.grain.units(to));
                // (A size that cannot be would be moved to one that can.)
                next.actions.last().filter(|a| a.amount == setup.grain.units(to)).ok_or_else(wrong)?;
                next
            }
        };
    }
    Ok(pos)
}

pub fn from_file(setup: &HandSetup, line: &str) -> Result<Vec<Action>, Error> {
    Ok(at(setup, line)?.actions)
}

/// By seat: neither folded nor all-in after `line`.
pub fn still_to_act(setup: &HandSetup, line: &[Action]) -> Result<Vec<bool>, Error> {
    let mut pos = Position::new(setup);
    for a in line {
        pos = pos.replay(*a)?;
    }
    Ok((0..setup.players()).map(|p| !pos.state.is_folded(p) && !pos.state.is_all_in(p)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_there_and_back() {
        let setup = HandSetup::new(vec![150_000, 30_000, 210_000], 10_000, 5_000, 1_250);
        let board = Board::parse("As9c7h 3h Kd").unwrap();
        // The small blind is all-in with its call; its later calls are nobody's decision.
        for text in ["b600-c-c-/As9c7h-x-x-/3h-b200-c-/Kd", "b600-c-c-/As9c7h-b300-c-/3h-x-x-/Kd", "f-f-/As9c7h-/3h-/Kd"] {
            let line = from_file(&setup, text);
            if text.starts_with("f-f") {
                assert!(line.is_err(), "the hand is over");
                continue;
            }
            assert_eq!(to_file(&setup, &line.unwrap(), &board).unwrap(), text);
        }
        for bad in ["b600-c-c-/As9c7h-x-x-/3h7d", "b600-x", "b600-/As9c7h", "b100", "c-c-/As", "b600-b9000000", "q"] {
            assert!(from_file(&setup, bad).is_err(), "{bad}");
        }
        let fine = HandSetup::new(vec![1_500_000, 900_000], 10_000, 5_000, 1_250).with_grain(theta_preflop::grain::Grain::of_times(100).unwrap());
        let text = "b2.125-c-/As9c7h-x-x-/3h-b1.5-c-/Kd";
        assert_eq!(to_file(&fine, &from_file(&fine, text).unwrap(), &board).unwrap(), text);
    }
}
