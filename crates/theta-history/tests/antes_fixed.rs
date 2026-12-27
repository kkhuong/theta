//! Who posted the ante and how much, from the posts of made-up hands (`compat::Fixed`): the chips in the pot before
//! anybody acts must be the ones the hand history says were posted.

use theta_history::view;
use theta_preflop::betting::{AnteType, BettingState, HandSetup};
use theta_preflop::compat::{self, Compat};

/// Seats 1 to `stacks.len()`, the last three BTN, SB, BB; `posts` in the order of the text.
fn hand(
    stacks: &[f64],
    blinds: (f64, f64),
    posts: &[(usize, &str, f64)],
    site: fn(usize, &str, f64) -> String,
    head: &str,
) -> String {
    let n = stacks.len();
    let button = if n == 2 { 1 } else { n - 2 };
    let mut t = head
        .replace("{sb}", &blinds.0.to_string())
        .replace("{bb}", &blinds.1.to_string())
        .replace("{button}", &button.to_string());
    for (i, s) in stacks.iter().enumerate() {
        t += &format!("Seat {}: P{} ({s} in chips)\n", i + 1, i + 1);
    }
    posts
        .iter()
        .for_each(|&(seat, what, chips)| t += &site(seat, what, chips));
    t + "*** HOLE CARDS ***\nDealt to P1 [Kh 8d]\nP1: folds\n*** SUMMARY ***\n"
}

const STARS: &str = "PokerStars Hand #200000000001: Tournament #3000000001, $100+$5 USD Hold'em No Limit - Level X ({sb}/{bb}) - 2026/12/01 20:00:00 UTC\nTable '3000000001 1' 9-max Seat #{button} is the button\n";
const GG: &str = "Poker Hand #TM1: Tournament #30000, Made Up $10 Hold'em No Limit - Level5({sb}/{bb}) - 2026/12/01 20:00:00\nTable '1' 9-max Seat #{button} is the button\n";

fn colon(seat: usize, what: &str, chips: f64) -> String {
    format!("P{seat}: posts {what} {chips}\n")
}

fn setup_of(text: &str) -> Result<HandSetup, String> {
    compat::set(Compat::Fixed);
    let r = theta_history::import(text).unwrap();
    match r.hands.first() {
        Some(h) if h.unsolvable.is_some() => {
            assert_eq!(
                (&view::hand_json(h, false)["nash"], h.events.len()),
                (&serde_json::Value::Null, 1),
                "shown, not solved"
            );
            Err(h.unsolvable.clone().unwrap())
        }
        Some(h) => Ok(h.setup()),
        None => Err(r
            .chunks
            .iter()
            .flat_map(|c| c.rejected.iter().flatten())
            .cloned()
            .collect::<Vec<_>>()
            .join("; ")),
    }
}

/// Imports the hand in both formats; the pot and what everyone has left are those of the posts.
fn check(
    stacks: &[f64],
    blinds: (f64, f64),
    posts: &[(usize, &str, f64)],
    kind: AnteType,
    ante: f64,
) {
    for head in [STARS, GG] {
        let text = hand(stacks, blinds, posts, colon, head);
        let setup = setup_of(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        assert_eq!(
            (setup.ante_type, setup.ante),
            (kind, (ante * 100.0).round() as i64),
            "{text}"
        );
        let s = BettingState::new(&setup);
        let pot = s.dead + s.bets.iter().sum::<i64>() + s.committed.iter().sum::<i64>();
        assert_eq!(
            pot,
            (posts.iter().map(|p| p.2).sum::<f64>() * 100.0).round() as i64,
            "the pot of\n{text}"
        );
        for (i, stack) in stacks.iter().enumerate() {
            let paid: f64 = posts.iter().filter(|p| p.0 == i + 1).map(|p| p.2).sum();
            assert_eq!(
                s.stacks[i],
                ((stack - paid) * 100.0).round() as i64,
                "P{} in\n{text}",
                i + 1
            );
        }
    }
}

const BLINDS: [(usize, &str, f64); 2] = [(5, "small blind", 100.0), (6, "big blind", 200.0)];

/// Every size as posted: an eighth, a tenth and 12 % of the big blind, sizes nobody uses, fractions.
#[test]
fn an_ante_from_everyone_keeps_its_size() {
    for ante in [25.0, 20.0, 24.0, 30.0, 33.0, 1.0, 199.0, 260.0, 12.5] {
        let mut posts: Vec<_> = (1..=6).map(|i| (i, "the ante", ante)).collect();
        posts.extend(BLINDS);
        check(
            &[3000.0; 6],
            (100.0, 200.0),
            &posts,
            AnteType::Regular,
            ante,
        );
    }
}

#[test]
fn a_big_blind_ante_keeps_its_size() {
    // The big blind's alone whatever its size, also one that would pass for an ante from everyone.
    for ante in [200.0, 150.0, 240.0, 400.0, 25.0, 20.0] {
        let first = [(6, "the ante", ante), BLINDS[0], BLINDS[1]];
        check(
            &[3000.0; 6],
            (100.0, 200.0),
            &first,
            AnteType::BigBlindAnteFirst,
            ante,
        );
        let last = [BLINDS[0], BLINDS[1], (6, "the ante", ante)];
        check(
            &[3000.0; 6],
            (100.0, 200.0),
            &last,
            AnteType::BigBlindBlindFirst,
            ante,
        );
    }
    check(
        &[3000.0; 2],
        (100.0, 200.0),
        &[
            (1, "small blind", 100.0),
            (2, "big blind", 200.0),
            (2, "the ante", 200.0),
        ],
        AnteType::BigBlindBlindFirst,
        200.0,
    );
}

/// A player with less than the ante, wherever in the list: the ante is still what the others posted. GG's, 888's,
/// Party's and CoinPoker's readers took the last ante listed for everyone's, PokerStars' the first.
#[test]
fn a_short_player_does_not_set_the_ante() {
    for short in 1..=4 {
        let mut stacks = [3000.0; 6];
        stacks[short - 1] = 7.0;
        for order in [[1, 2, 3, 4, 5, 6], [6, 5, 4, 3, 2, 1]] {
            let mut posts: Vec<_> = order
                .iter()
                .map(|&i| (i, "the ante", if i == short { 7.0 } else { 25.0 }))
                .collect();
            posts.extend(BLINDS);
            check(&stacks, (100.0, 200.0), &posts, AnteType::Regular, 25.0);
        }
    }
}

/// A big blind with 300 who owes a blind of 200 and an ante of 200: the post made second is the short one, whatever the
/// order of the lines.
#[test]
fn a_short_big_blind_who_cannot_cover_both() {
    let stacks = [3000.0, 3000.0, 3000.0, 3000.0, 3000.0, 300.0];
    let blind_first = [(6, "the ante", 100.0), BLINDS[0], BLINDS[1]];
    check(
        &stacks,
        (100.0, 200.0),
        &blind_first,
        AnteType::BigBlindBlindFirst,
        100.0,
    );
    let ante_first = [(6, "the ante", 200.0), BLINDS[0], (6, "big blind", 100.0)];
    check(
        &stacks,
        (100.0, 200.0),
        &ante_first,
        AnteType::BigBlindAnteFirst,
        200.0,
    );
}

/// "and is all-in" after the amount, names that look like posts, names that begin others.
#[test]
fn all_in_antes_and_odd_names() {
    let mut posts: Vec<_> = (1..=6).map(|i| (i, "the ante", 25.0)).collect();
    posts[2].2 = 10.0;
    posts.extend(BLINDS);
    let text = hand(
        &[3000.0, 3000.0, 10.0, 3000.0, 3000.0, 3000.0],
        (100.0, 200.0),
        &posts,
        colon,
        GG,
    )
    .replace("the ante 10\n", "the ante 10 and is all-in\n")
    .replace("P1", "posts the ante 9")
    .replace("P2", "P")
    .replace("P4", "P 4 ante");
    let setup = setup_of(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    assert_eq!(
        (setup.ante, setup.ante_type),
        (2500, AnteType::Regular),
        "{text}"
    );
}

/// Hands whose posts no rule of the solver describes are imported, with the reason instead of a solve with another pot.
#[test]
fn posts_that_fit_no_rule_are_refused() {
    let button_only = [(4, "the ante", 200.0), BLINDS[0], BLINDS[1]];
    let e = setup_of(&hand(
        &[3000.0; 6],
        (100.0, 200.0),
        &button_only,
        colon,
        STARS,
    ))
    .unwrap_err();
    assert!(e.contains("only P4 posted an ante"), "{e}");
    let mut everyone_and_bb: Vec<_> = (1..=6).map(|i| (i, "the ante", 25.0)).collect();
    everyone_and_bb.push((6, "the ante", 200.0));
    everyone_and_bb.extend(BLINDS);
    let e = setup_of(&hand(
        &[3000.0; 6],
        (100.0, 200.0),
        &everyone_and_bb,
        colon,
        STARS,
    ))
    .unwrap_err();
    assert!(e.contains("posted an ante of"), "{e}");
    // Less than the others with chips behind: not a short ante.
    let mut less: Vec<_> = (1..=6)
        .map(|i| (i, "the ante", if i == 2 { 10.0 } else { 25.0 }))
        .collect();
    less.extend(BLINDS);
    let e = setup_of(&hand(&[3000.0; 6], (100.0, 200.0), &less, colon, GG)).unwrap_err();
    assert!(
        e.contains("P2 posted an ante of 10 and is not all-in"),
        "{e}"
    );
}

/// Every site's own wording: the sample files (an ante from everyone) with only the big blind's ante line left import as
/// a big blind ante, and unchanged as before.
#[test]
fn every_sites_wording() {
    compat::set(Compat::Fixed);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/history/samples");
    let mut sites = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name.starts_with("damaged") {
            continue;
        }
        let text = theta_history::decode(&std::fs::read(&path).unwrap());
        for h in theta_history::import(&text).unwrap().hands {
            if h.blind_chips[2] == 0.0 {
                continue;
            }
            assert_eq!(h.ante_type, Some(AnteType::Regular), "{name}");
            // The big blind by the line that posts it (a seat sitting out may come last); XML by the last seat.
            let posts_bb = h
                .text
                .lines()
                .find(|l| l.to_lowercase().contains("big blind") && !l.starts_with("Seat"));
            let bb = posts_bb
                .and_then(|l| {
                    h.seats
                        .iter()
                        .filter(|s| l.contains(s.name.as_str()))
                        .max_by_key(|s| s.name.len())
                })
                .unwrap_or_else(|| h.seats.last().unwrap());
            let xml = h.text.trim_start().starts_with('<');
            let is_ante = |l: &str| {
                l.to_lowercase().contains("ante")
                    && !l.contains('#')
                    && !l.contains("***")
                    && !l.starts_with("Table")
                    && !l.contains("Level")
                    && !l.contains("ANTE/BLINDS")
                    || xml && (l.contains("type=\"15\"") || l.contains("type=\"ANTE\""))
            };
            let of_bb = |l: &str| {
                if xml {
                    l.contains(&format!("player=\"{}\"", bb.name))
                        || l.contains(&format!("player=\"{}\"", bb.seat))
                } else {
                    l.contains(bb.name.as_str())
                }
            };
            // A hand's text may not stand alone (an XML <game> lacks the session's header; Ongame's lacks the line that
            // ends a hand): then the whole file goes again, and the hand is found by its number.
            // Line endings kept as the file has them: a CRLF file turned LF gains a blank line ("\n\n") where the file had
            // "\r\n\r\n", and the import (HRC's) splits hands at blank lines.
            let strip = |source: &str| -> String {
                source
                    .split_inclusive('\n')
                    .filter(|l| !is_ante(l) || of_bb(l))
                    .collect()
            };
            let mut alone = strip(if xml { text.as_str() } else { h.text.as_str() });
            let mut again = theta_history::import(&alone).unwrap();
            if !again.hands.iter().any(|x| x.id == h.id) {
                alone = strip(&text);
                again = theta_history::import(&alone).unwrap();
            }
            let found = again.hands.iter().find(|x| x.id == h.id);
            let Some(one) = found else {
                panic!("{name}: {:?}\n{alone}", again.chunks)
            };
            assert!(one.ante_type.is_some_and(|k| k != AnteType::Regular), "{name}\n{alone}");
            assert_eq!(one.blind_chips, h.blind_chips, "{name}");
            let v = view::hand_json(one, false);
            // A hand shown but not solvable (h.unsolvable) has no nash arguments to agree with.
            if !v["nash"].is_null() {
                assert_eq!(v["nash"]["ante_type"], v["ante_type"], "{name}");
            }
            assert!(
                v["ante_type"]
                    .as_str()
                    .is_some_and(|k| k.starts_with("bb_")),
                "{name}: {v}"
            );
            sites += 1;
        }
    }
    assert!(sites >= 14, "{sites} hands with antes");
}

/// A header with an ante and no post that was read: who posted it is not said, by the hand or by its arguments for a solve.
#[test]
fn an_ante_nobody_is_said_to_post() {
    compat::set(Compat::Fixed);
    let text = include_str!("data/history/samples/winamax.txt");
    let bare: String = text.lines().filter(|l| !l.contains(" posts ante ")).map(|l| format!("{l}\n")).collect();
    let (read, unread) = (theta_history::import(text).unwrap(), theta_history::import(&bare).unwrap());
    let with_ante = |h: &&theta_history::Hand| h.blind_chips[2] > 0.0;
    assert!(read.hands.iter().filter(with_ante).all(|h| h.ante_type == Some(AnteType::Regular) && !h.ante_unsaid()));
    let hands: Vec<_> = unread.hands.iter().filter(with_ante).collect();
    assert!(!hands.is_empty());
    for h in hands {
        let v = view::hand_json(h, false);
        assert!(h.ante_unsaid() && v["ante"].as_f64() > Some(0.0), "{v}");
        assert!(v.get("ante_type").is_none() && v["nash"].get("ante_type").is_none() && v["nash"].is_object(), "{v}");
        assert!(view::summary(h).contains("who posts it is not said"), "{}", view::summary(h));
    }
}
