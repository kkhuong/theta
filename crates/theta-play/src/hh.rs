//! A played hand as a PokerStars tournament hand history (the format theta's `import_hands`
//! reads): the human is "Hero" in seat 1, theta "theta" in seat 2; play chips.

use crate::rules::{Kind, Table};
use std::fmt::Write;
use theta_postflop::cards::card_str;

pub const NAMES: [&str; 2] = ["Hero", "theta"];

fn cards(c: &[u8]) -> String {
    c.iter().map(|&x| card_str(x)).collect::<Vec<_>>().join(" ")
}

/// `number` is the hand's id, `session` a number for the tournament id, `date` like
/// `2026/12/14 21:00:00 UTC`, `ante` the ante setting in words. Theta's cards are written as dealt (the log is for review).
pub fn write(t: &Table, number: u64, session: u64, date: &str, ante: &str, level: usize) -> String {
    let s = &t.structure;
    let mut o = String::new();
    let _ = writeln!(
        o,
        "PokerStars Hand #{number}: Tournament #{session}, $0+$0 USD Hold'em No Limit - Level {} ({}/{}) - {date}",
        roman(level.max(1)),
        s.small_blind,
        s.big_blind
    );
    let _ = writeln!(
        o,
        "Table '{session} 1' 2-max Seat #{} is the button",
        t.button + 1
    );
    for (p, name) in NAMES.iter().enumerate() {
        let _ = writeln!(o, "Seat {}: {} ({} in chips)", p + 1, name, t.start[p]);
    }
    let mut street = 0;
    let mut wrote_hole = false;
    for a in &t.log {
        let n = NAMES[a.seat];
        if !wrote_hole && !matches!(a.kind, Kind::Ante | Kind::SmallBlind | Kind::BigBlind) {
            hole(&mut o, t);
            wrote_hole = true;
        }
        if a.street != street {
            street = a.street;
            board_line(&mut o, t, street);
        }
        let allin = if a.allin { " and is all-in" } else { "" };
        let _ = match a.kind {
            Kind::Ante => writeln!(o, "{n}: posts the ante {}{allin}", a.amount),
            Kind::SmallBlind => writeln!(o, "{n}: posts small blind {}{allin}", a.amount),
            Kind::BigBlind => writeln!(o, "{n}: posts big blind {}{allin}", a.amount),
            Kind::Fold => writeln!(o, "{n}: folds"),
            Kind::Check => writeln!(o, "{n}: checks"),
            Kind::Call => writeln!(o, "{n}: calls {}{allin}", a.amount),
            Kind::Bet => writeln!(o, "{n}: bets {}{allin}", a.amount),
            Kind::Raise => writeln!(o, "{n}: raises {} to {}{allin}", a.to - a.over, a.to),
        };
    }
    if !wrote_hole {
        hole(&mut o, t);
    }
    // What comes back unplayed: the bet nobody called, and a regular ante above what a shorter all-in ante matched.
    for (p, name) in NAMES.iter().enumerate().take(2) {
        let back = t.uncalled.filter(|u| u.0 == p).map_or(0, |u| u.1) + t.ante_returned(p);
        if back > 0 {
            let _ = writeln!(o, "Uncalled bet ({back}) returned to {name}");
        }
    }
    if t.showdown {
        for st in street + 1..=3 {
            board_line(&mut o, t, st);
        }
        let _ = writeln!(o, "*** SHOW DOWN ***");
        for p in [other_first(t), 1 - other_first(t)] {
            let _ = writeln!(o, "{}: shows [{}]", NAMES[p], cards(&t.hole[p]));
        }
    }
    for (p, name) in NAMES.iter().enumerate() {
        if t.won[p] > 0 {
            let _ = writeln!(o, "{} collected {} from pot", name, t.won[p]);
        }
    }
    let _ = writeln!(o, "*** SUMMARY ***");
    let _ = writeln!(o, "Total pot {} | Rake 0", t.pot());
    // The session's ante setting (Play vs theta), a line the importers skip.
    let _ = writeln!(o, "Ante setting: {ante}");
    let shown = if t.showdown {
        5
    } else {
        [0, 3, 4, 5][street.min(3)]
    };
    if shown > 0 {
        let _ = writeln!(o, "Board [{}]", cards(&t.runout[..shown]));
    }
    for (p, name) in NAMES.iter().enumerate() {
        let pos = if p == t.button {
            " (button) (small blind)"
        } else {
            " (big blind)"
        };
        let what = if t.folded == Some(p) {
            let st = t
                .log
                .iter()
                .find(|a| a.seat == p && a.kind == Kind::Fold)
                .map_or(0, |a| a.street);
            [
                "folded before the Flop",
                "folded on the Flop",
                "folded on the Turn",
                "folded on the River",
            ][st]
                .to_string()
        } else if t.showdown {
            if t.won[p] > 0 {
                format!("showed [{}] and won ({})", cards(&t.hole[p]), t.won[p])
            } else {
                format!("showed [{}] and lost", cards(&t.hole[p]))
            }
        } else {
            format!("collected ({})", t.won[p])
        };
        let _ = writeln!(o, "Seat {}: {}{pos} {what}", p + 1, name);
    }
    o
}

/// A level number as PokerStars writes it (I, II, ..., XIV).
pub fn roman(mut n: usize) -> String {
    let mut out = String::new();
    for (v, s) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

fn other_first(t: &Table) -> usize {
    // The last aggressor shows first; otherwise the big blind.
    t.log
        .iter()
        .rev()
        .find(|a| {
            matches!(a.kind, Kind::Bet | Kind::Raise)
                && a.street == t.log.last().map_or(0, |l| l.street)
        })
        .map_or(1 - t.button, |a| a.seat)
}

fn hole(o: &mut String, t: &Table) {
    let _ = writeln!(o, "*** HOLE CARDS ***");
    for (p, name) in NAMES.iter().enumerate() {
        let _ = writeln!(o, "Dealt to {} [{}]", name, cards(&t.hole[p]));
    }
}

fn board_line(o: &mut String, t: &Table, street: usize) {
    let r = &t.runout;
    let _ = match street {
        1 => writeln!(o, "*** FLOP *** [{}]", cards(&r[..3])),
        2 => writeln!(o, "*** TURN *** [{}] [{}]", cards(&r[..3]), card_str(r[3])),
        3 => writeln!(o, "*** RIVER *** [{}] [{}]", cards(&r[..4]), card_str(r[4])),
        _ => Ok(()),
    };
}
