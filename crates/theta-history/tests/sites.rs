//! The hand-history readers where HRC misreads a hand (docs/reference/hrc-differences.md, "Hand
//! histories"). Every expectation is read off the hand histories' own text, most of it in
//! `tests/data/history/samples/`; `history_fixtures.rs` compares whole files.

use std::path::PathBuf;
use theta_history::{self as history, Event, Hand, PlayerAction};
use theta_preflop::betting::ActionKind;

fn sample(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/history/samples")
        .join(name);
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

fn import(text: &str) -> history::Import {
    history::import(text).unwrap()
}

fn import_hands(name: &str) -> Vec<Hand> {
    import(&sample(name)).hands
}

fn hand<'a>(hands: &'a [Hand], id: &str) -> &'a Hand {
    hands
        .iter()
        .find(|h| h.id.as_deref() == Some(id))
        .unwrap_or_else(|| panic!("no hand {id}"))
}

fn actions(h: &Hand) -> Vec<&PlayerAction> {
    h.events
        .iter()
        .filter_map(|e| match e {
            Event::Action(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn names(h: &Hand) -> Vec<&str> {
    h.seats.iter().map(|s| s.name.as_str()).collect()
}

/// Amounts are in hundredths of a chip.
fn amounts(h: &Hand) -> Vec<(usize, ActionKind, i64)> {
    actions(h)
        .iter()
        .map(|a| (a.player, a.kind, a.amount))
        .collect()
}

/// The `n`th action of a hand: what, how much, all-in.
fn nth(hands: &[Hand], id: &str, n: usize) -> (ActionKind, i64, bool) {
    let a = actions(hand(hands, id))[n];
    (a.kind, a.amount, a.all_in)
}

#[test]
fn ipoker_xml_amounts_are_chips() {
    let hands = import_hands("ipoker.xml");
    let h = &hands[0];
    // alpha folds, Hero raises to 150, bravo 430, Charlie B calls 380, Hero calls 280.
    let seat = |name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
    let (alpha, hero, bravo, charlie) = (
        seat("alpha"),
        seat("Hero"),
        seat("bravo"),
        seat("Charlie B"),
    );
    assert_eq!(
        amounts(h)[..5],
        [
            (alpha, ActionKind::Fold, 0),
            (hero, ActionKind::Raise, 15_000),
            (bravo, ActionKind::Raise, 43_000),
            (charlie, ActionKind::Call, 38_000),
            (hero, ActionKind::Call, 28_000),
        ]
    );
}

#[test]
fn merge_amounts_are_chips() {
    let hands = import_hands("merge.xml");
    let h = hand(&hands, "12345678-1");
    let seat = |name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
    let (hero, charlie) = (seat("Hero"), seat("Charlie B"));
    let got = amounts(h);
    // "RAISE .. amount=150" by Hero, "CALL .. amount=380" by Charlie B, "BET .. amount=800".
    for action in [
        (hero, ActionKind::Raise, 15_000),
        (charlie, ActionKind::Call, 38_000),
        (hero, ActionKind::Raise, 80_000),
    ] {
        assert!(got.contains(&action), "{action:?} {got:?}");
    }
}

#[test]
fn full_tilt_antes_and_all_in() {
    let all_in = |hands: &[Hand], id: &str| -> Vec<(i64, bool)> {
        actions(hand(hands, id))
            .iter()
            .filter(|a| a.amount > 0)
            .map(|a| (a.amount, a.all_in))
            .collect()
    };
    let hands = import_hands("fulltilt.txt");
    // "Hero antes 75".
    assert_eq!(
        hand(&hands, "23386075400").blind_chips,
        [600.0, 300.0, 75.0]
    );
    // "shorty raises to 835, and is all in" then "Hero calls 835", which is not all in.
    assert_eq!(
        all_in(&hands, "23386075318"),
        [(83_500, true), (83_500, false)]
    );
    // "BigStack_99 raises to 5,570, and is all in", "Hero calls 640, and is all in".
    assert_eq!(
        all_in(&hands, "23386075400"),
        [(557_000, true), (64_000, true)]
    );
}

#[test]
fn ipoker_text_noon_is_noon() {
    // "2014-01-05 12:21:31".
    let hands = import_hands("ipoker.txt");
    assert_eq!(hand(&hands, "3513216519").date, Some(1_388_924_491_000));
}

#[test]
fn pokerstars_dead_small_blind() {
    let hands = import_hands("pokerstars.txt");
    // Only "alpha: posts big blind 200"; Hero acts first, then delta, then alpha.
    let h = hand(&hands, "200000000003");
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Hero", "delta", "alpha"]);
    assert_eq!(h.hero, Some(0));
    // Hands with a small blind have none skipped. Each seat's ante is listed, and a hand where a seat posted none is refused.
    assert_eq!(hand(&hands, "200000000001").antes, [15.0, 15.0, 15.0, 15.0]);
    assert!(hand(&hands, "200000000002")
        .unsolvable
        .as_deref()
        .is_some_and(|w| w.contains("posted an ante of 0")));
    for id in ["200000000001", "200000000002", "200000000004"] {
        assert!(!hand(&hands, id).skip_sb, "{id}");
    }

    // "Hero: posts big blind 50" only: Charlie B, alpha, Hero act in that order.
    let hands = import_hands("stars_format.txt");
    let h = hand(&hands, "5550002");
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Charlie B", "alpha", "Hero"]);
}

#[test]
fn chat_line_is_ignored() {
    let text = sample("pokerstars.txt");
    let chat = text.replacen(
        "Dealt to Hero [Ah Kd]\n",
        "Dealt to Hero [Ah Kd]\nrailbird: folds\n",
        1,
    );
    assert_ne!(chat, text);
    let rejected = |i: &history::Import| -> Vec<bool> {
        i.chunks
            .iter()
            .flat_map(|c| c.rejected.iter().map(Option::is_some))
            .collect()
    };
    let (plain, chatted) = (import(&text), import(&chat));
    assert_eq!(rejected(&chatted), rejected(&plain));
    assert_eq!(chatted.hands.len(), plain.hands.len());
    for (a, b) in chatted.hands.iter().zip(&plain.hands) {
        assert_eq!((&a.seats, &a.events), (&b.seats, &b.events));
    }
}

#[test]
fn unexpected_ipoker_xml_hand_is_skipped() {
    // The second <game> has a big blind by "somebody else", who is not seated: that hand is
    // rejected with the reason and the first is read.
    let result = import(&sample("ipoker_abort.xml"));
    assert_eq!(result.hands.len(), 1);
    assert_eq!(result.hands[0].id.as_deref(), Some("7654322001"));
    let rejected: Vec<&Option<history::HandError>> = result.chunks.iter().flat_map(|c| &c.rejected).collect();
    assert_eq!(rejected.len(), 2);
    assert!(
        rejected[1].as_ref().unwrap().to_string().contains("unknown player"),
        "{rejected:?}"
    );
}

/// 888 and PartyPoker's "Trny:" format print what a raise adds ("raises [400]" by a big blind of 200 makes 600;
/// in 888's own limit hands a big blind of $0.12 "raises [$0.12]" to $0.24). A raise's amount is the street
/// total it makes, as in every other format.
#[test]
fn raises_that_print_the_chips_added_are_street_totals() {
    let pacific = "\
#Game No : 370519900
***** 888poker Hand History for Game 370519900 *****
100/200 Blinds No Limit Holdem - *** 12 01 2013 21:00:00
Tournament #12345678 $5 + $0.50 - Table #1 9 Max (Real Money)
Seat 1 is the button
Total number of players : 3
Seat 1: alpha ( 5,000 )
Seat 2: Hero ( 5,000 )
Seat 5: bravo ( 5,000 )
Hero posts small blind [100]
bravo posts big blind [200]
** Dealing down cards **
Dealt to Hero [ Ah, Kd ]
alpha raises [500]
Hero raises [1,400]
bravo folds
alpha calls [1,000]
** Dealing flop ** [ 2c, 7d, 9h ]
Hero bets [1,000]
alpha raises [3,000]
Hero calls [2,000]
** Summary **
alpha collected [ 8,200 ]
";
    let party = "\
#Game No : 5584423700
***** Hand History for Game 5584423700 *****
NL Texas Hold'em $20 USD Buy-in Trny:28523841 Level:6 Blinds-Antes(200/400 -50) - Sunday, July 01, 14:50:30 EDT 2007
Table Speed #1250233 (Real Money)
Seat 5 is the button
Total number of players : 3
Seat 1: alpha ( 2,525 )
Seat 5: bravo_x ( 6,925 )
Seat 8: Hero ( 3,000 )
Trny:28523841 Level:6
Blinds-Antes(200/400 -50)
alpha posts ante [50]
bravo_x posts ante [50]
Hero posts ante [50]
Hero posts small blind [200].
alpha posts big blind [400].
** Dealing down cards **
Dealt to Hero [  9s 9c ]
bravo_x raises [800]
Hero raises [2,000]
alpha is all-In  [2,075]
bravo_x is all-In  [6,075]
Hero is all-In  [750]
** Dealing Flop ** [ 2c, 7d, 4h ]
** Dealing Turn ** [ Ks ]
** Dealing River ** [ 3s ]
";
    let (pacific, party) = (import(pacific).hands, import(party).hands);
    let (p, q) = (&pacific[0], &party[0]);
    let seat = |h: &Hand, name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
    let (alpha, hero, bravo) = (seat(p, "alpha"), seat(p, "Hero"), seat(p, "bravo"));
    assert_eq!(
        amounts(p),
        [
            (alpha, ActionKind::Raise, 50_000),
            (hero, ActionKind::Raise, 150_000), // 100 posted + 1,400
            (bravo, ActionKind::Fold, 0),
            (alpha, ActionKind::Call, 100_000),
            (hero, ActionKind::Raise, 100_000),
            (alpha, ActionKind::Raise, 300_000),
            (hero, ActionKind::Call, 200_000),
        ]
    );
    let (alpha, bravo, hero) = (seat(q, "alpha"), seat(q, "bravo_x"), seat(q, "Hero"));
    assert_eq!(
        amounts(q),
        [
            (bravo, ActionKind::Raise, 80_000),
            (hero, ActionKind::Raise, 220_000), // 200 posted + 2,000
            (alpha, ActionKind::Raise, 247_500), // 400 posted + 2,075, all-in
            (bravo, ActionKind::Raise, 687_500), // 800 + 6,075, all-in
            (hero, ActionKind::Call, 75_000),   // 2,200 + 750 = 2,950: an all-in call
        ]
    );
    assert!(actions(q)[4].all_in);
}

/// GGPoker's "and is all-in": what the push/fold filter's limp all-in, the replay's "(all-in)" and My Hands' mapping
/// of a shove read.
#[test]
fn ggpoker_all_in_is_read() {
    let hands = import_hands("ggpoker.txt");
    let all_in: Vec<(i64, bool)> = hands
        .iter()
        .flat_map(actions)
        .map(|a| (a.amount, a.all_in))
        .collect();
    // "aa11bb: raises 2,279 to 2,404 and is all-in", "Hero: raises 5,222 to 6,122 and is all-in", ...
    for chips in [240_400, 612_200] {
        assert!(all_in.contains(&(chips, true)), "{chips}: {all_in:?}");
    }
    assert!(all_in.iter().any(|a| a.0 > 0 && !a.1), "{all_in:?}");
}

/// CoinPoker: a line of a name nobody at the table has is skipped, as in the other formats (`chat_line_is_ignored`).
#[test]
fn coinpoker_unknown_name_acts_for_nobody() {
    let text = sample("coinpoker.txt");
    let chat = text.replacen("alpha folds\n", "alpha folds\nrailbird folds\n", 1);
    assert_ne!(chat, text);
    let id = "1234567";
    assert_eq!(
        hand(&import(&chat).hands, id).events,
        hand(&import(&text).hands, id).events
    );
}

/// Play vs theta's hand histories (theta-play's `hh::write`) deal both players: "Dealt to Hero", then "Dealt to
/// theta". The first is the hero, whose decisions a review is about.
#[test]
fn stars_first_dealt_is_the_hero() {
    let play = "\
PokerStars Hand #1001: Tournament #77, $0+$0 USD Hold'em No Limit - Level I (100/200) - 2026/12/14 21:00:00 UTC
Table '77 1' 2-max Seat #1 is the button
Seat 1: Hero (20000 in chips)
Seat 2: theta (20000 in chips)
Hero: posts small blind 100
theta: posts big blind 200
*** HOLE CARDS ***
Dealt to Hero [As Ks]
Dealt to theta [Qh Qd]
Hero: raises 400 to 600
theta: calls 400
*** FLOP *** [2c 7d 9h]
theta: checks
Hero: bets 600
theta: folds
Uncalled bet (600) returned to Hero
Hero collected 1200 from pot
*** SUMMARY ***
Total pot 1200 | Rake 0
Seat 1: Hero (button) (small blind) collected (1200)
Seat 2: theta (big blind) folded on the Flop
";
    let hands = import(play).hands;
    let h = &hands[0];
    assert_eq!(h.hero_seat().map(|s| s.name.as_str()), Some("Hero"));
    assert_eq!(h.hero_seat().unwrap().card_names(), ["As", "Ks"]);
    // theta's cards are still read.
    let theta = h.seats.iter().find(|s| s.name == "theta").unwrap();
    assert_eq!(theta.card_names(), ["Qh", "Qd"]);
}

/// PartyPoker's "Trny:" format with a dead small blind (only "posts big blind"), as the PokerStars reader: the small
/// blind is skipped and the big blind acts last.
#[test]
fn party_dead_small_blind() {
    let text = "\
#Game No : 5584423800
***** Hand History for Game 5584423800 *****
NL Texas Hold'em $20 USD Buy-in Trny:28523841 Level:6 Blinds-Antes(200/400 -50) - Sunday, July 01, 14:55:30 EDT 2007
Table Speed #1250233 (Real Money)
Seat 1 is the button
Total number of players : 4
Seat 1: alpha ( 5,000 )
Seat 3: bravo_x ( 6,000 )
Seat 5: Hero ( 7,000 )
Seat 8: delta ( 8,000 )
Trny:28523841 Level:6
Blinds-Antes(200/400 -50)
alpha posts ante [50]
bravo_x posts ante [50]
Hero posts ante [50]
delta posts ante [50]
bravo_x posts big blind [400].
** Dealing down cards **
Dealt to Hero [  9s 9c ]
Hero raises [1,000]
delta folds
alpha folds
bravo_x folds
";
    let hands = import(text).hands;
    let h = &hands[0];
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Hero", "delta", "alpha", "bravo_x"]);
}

/// Bovada's "All-in X" gives the chips added and stands for a call, a bet or a raise alike: one that goes above the
/// largest street total is a raise to that total.
#[test]
fn bovada_all_in_that_raises_is_a_raise() {
    let hands = import_hands("bovada.txt");
    let of = |a: &PlayerAction| (a.kind, a.amount);
    // "Dealer : All-in 8720" over a big blind of 800.
    assert_eq!(
        of(actions(hand(&hands, "3012345900"))[0]),
        (ActionKind::Raise, 872_000)
    );
    // The flop: "Bets 200", "Raises 600 to 600", "All-in 1095" (200 + 1,095 = 1,295, a raise), "Call 695".
    let flop = hand(&hands, "3012345700").street_actions(1);
    assert_eq!(
        flop.iter().map(of).collect::<Vec<_>>(),
        [
            (ActionKind::Check, 0),
            (ActionKind::Raise, 20_000),
            (ActionKind::Raise, 60_000),
            (ActionKind::Raise, 129_500),
            (ActionKind::Call, 69_500)
        ]
    );
    // An all-in for less stays a call: "Raises 100 to 100", "All-in(raise) 1545 to 1545", "All-in 1345".
    let first = actions(hand(&hands, "3012345678"));
    assert_eq!(of(first[first.len() - 1]), (ActionKind::Call, 134_500));
}

/// Winning's older text has one all-in line, "Player X allin  (429)", a raise to that street total, also for an
/// all-in call for less: that one is a call of the difference.
#[test]
fn winning_legacy_all_in_for_less_is_a_call() {
    let text = sample("winning_legacy.txt");
    let bigger = text.replacen("Player Hero raises (180)", "Player Hero raises (600)", 1);
    assert_ne!(bigger, text);
    // bravo, the small blind (30), all in for 429 in all facing 600: calls 399 more.
    assert_eq!(
        nth(&import(&bigger).hands, "123456789", 2),
        (ActionKind::Call, 39_900, true)
    );
    // Over a raise to 180 the same line is a raise.
    assert_eq!(
        nth(&import(&text).hands, "123456789", 2),
        (ActionKind::Raise, 42_900, true)
    );
}

/// Cake's "is all in 240" is a street total, also for an all-in call for less (hand 7CF1C3A5E800000B: the small
/// blind, 250 with a 10 ante, all in for 240 facing a raise to 300): a call of 190.
#[test]
fn cake_all_in_for_less_is_a_call() {
    let hands = import_hands("cake.txt");
    assert_eq!(
        nth(&hands, "7CF1C3A5E800000B", 2),
        (ActionKind::Call, 19_000, true)
    );
    // An open shove stays a raise.
    assert_eq!(nth(&hands, "7CF1C3A5E800000C", 0).0, ActionKind::Raise);
}

/// iPoker's text export writes "Allin" after the verb ("Call Allin 405", "Raise (NF) Allin 2,200"), and "Call Allin"
/// also for more than the bet faced (hand 3513216519: the small blind's 405 more, 430 in all, over a raise to 150):
/// that call is a raise to 430.
#[test]
fn ipoker_text_all_in_is_read() {
    let hands = import_hands("ipoker.txt");
    assert_eq!(
        nth(&hands, "3513216519", 2),
        (ActionKind::Raise, 43_000, true)
    );
    assert_eq!(
        nth(&hands, "3513216600", 0),
        (ActionKind::Raise, 220_000, true)
    );
}

/// CoinPoker's "calls 405 and is all-in", also for more than the bet faced (hand 1234567: the small blind's 405 more,
/// 430 in all, over a raise to 150): that call is a raise to 430.
#[test]
fn coinpoker_all_in_is_read() {
    assert_eq!(
        nth(&import_hands("coinpoker.txt"), "1234567", 2),
        (ActionKind::Raise, 43_000, true)
    );
}

/// A Winamax hand is named by its table, its number there and the second it began: two tables of a tournament can begin one in the same second. (Only the
/// second was kept, and My Hands counted the other table's hand as a repeat.)
#[test]
fn winamax_hands_of_two_tables_in_one_second_are_two() {
    let one = sample("winamax.txt");
    let first = one.split("\n\n").next().unwrap();
    assert!(first.contains("HandId: #346514516-180-1349125483"));
    let other = first.replace("#346514516-180-1349125483", "#346514517-21-1349125483");
    let hands = import(&format!("{first}\n\n\n{other}\n")).hands;
    let ids: Vec<&str> = hands.iter().filter_map(|h| h.id.as_deref()).collect();
    assert_eq!(ids, ["346514516-180-1349125483", "346514517-21-1349125483"]);
}
