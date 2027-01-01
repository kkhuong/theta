//! The hand-history readers with HRC's bugs fixed (`compat::Fixed`). Every expectation is
//! read off the hand histories' own text in `tests/data/history/samples/`; what HRC makes of
//! the same hands is in `tests/data/history/hrc/` and checked by `history_fixtures.rs`, which
//! runs in HRC mode. Each test also shows HRC's output on the same input: the tests of this
//! file take turns ([`mode`]), since the setting is process-wide.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use theta_history::{self as history, Event, Hand, PlayerAction};
use theta_preflop::betting::ActionKind;
use theta_preflop::compat::{self, Compat};

fn sample(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data/history/samples")
        .join(name);
    String::from_utf8(std::fs::read(path).unwrap()).unwrap()
}

static MODE: Mutex<()> = Mutex::new(());

/// Sets the mode for the rest of the test, which holds the guard.
fn mode(m: Compat) -> MutexGuard<'static, ()> {
    let guard = MODE.lock().unwrap_or_else(|e| e.into_inner());
    compat::set(m);
    guard
}

fn import(text: &str, m: Compat) -> history::Import {
    let _guard = mode(m);
    history::import(text).unwrap()
}

fn import_hands(name: &str, m: Compat) -> Vec<Hand> {
    import(&sample(name), m).hands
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

#[test]
fn ipoker_xml_amounts_are_chips() {
    for (m, scale) in [(Compat::Fixed, 1), (Compat::Hrc, 100)] {
        let hands = import_hands("ipoker.xml", m);
        let h = &hands[0];
        // alpha folds, Hero raises to 150, bravo 430, Charlie B calls 380, Hero calls 280
        // (amounts in hundredths of a chip); HRC multiplies them by 100 once more.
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
                (hero, ActionKind::Raise, 15_000 * scale),
                (bravo, ActionKind::Raise, 43_000 * scale),
                (charlie, ActionKind::Call, 38_000 * scale),
                (hero, ActionKind::Call, 28_000 * scale),
            ],
            "{m:?}"
        );
    }
}

#[test]
fn merge_amounts_are_chips() {
    for (m, scale) in [(Compat::Fixed, 1), (Compat::Hrc, 100)] {
        let hands = import_hands("merge.xml", m);
        let h = hand(&hands, "12345678-1");
        let seat = |name: &str| h.seats.iter().position(|s| s.name == name).unwrap();
        let (hero, charlie) = (seat("Hero"), seat("Charlie B"));
        let got = amounts(h);
        // "RAISE .. amount=150" by Hero, "CALL .. amount=380" by Charlie B, "BET .. amount=800".
        assert!(
            got.contains(&(hero, ActionKind::Raise, 15_000 * scale)),
            "{m:?} {got:?}"
        );
        assert!(
            got.contains(&(charlie, ActionKind::Call, 38_000 * scale)),
            "{m:?} {got:?}"
        );
        assert!(
            got.contains(&(hero, ActionKind::Raise, 80_000 * scale)),
            "{m:?} {got:?}"
        );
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
    let fixed = import_hands("fulltilt.txt", Compat::Fixed);
    let hrc = import_hands("fulltilt.txt", Compat::Hrc);
    // "Hero antes 75": HRC reads the last digit.
    assert_eq!(
        hand(&fixed, "23386075400").blind_chips,
        [600.0, 300.0, 75.0]
    );
    assert_eq!(hand(&hrc, "23386075400").blind_chips, [600.0, 300.0, 5.0]);
    // "shorty raises to 835, and is all in" then "Hero calls 835", which is not all in;
    // for HRC every action with an amount is.
    assert_eq!(
        all_in(&fixed, "23386075318"),
        [(83_500, true), (83_500, false)]
    );
    assert_eq!(
        all_in(&hrc, "23386075318"),
        [(83_500, true), (83_500, true)]
    );
    // "BigStack_99 raises to 5,570, and is all in", "Hero calls 640, and is all in".
    assert_eq!(
        all_in(&fixed, "23386075400"),
        [(557_000, true), (64_000, true)]
    );
}

#[test]
fn ipoker_text_noon_is_noon() {
    // "2014-01-05 12:21:31": 1388924491000 ms; HRC reads 00:21:31.
    let fixed = import_hands("ipoker.txt", Compat::Fixed);
    assert_eq!(hand(&fixed, "3513216519").date, Some(1_388_924_491_000));
    let hrc = import_hands("ipoker.txt", Compat::Hrc);
    assert_eq!(
        hand(&hrc, "3513216519").date,
        Some(1_388_924_491_000 - 12 * 3600 * 1000)
    );
}

#[test]
fn pokerstars_dead_small_blind() {
    let fixed = import_hands("pokerstars.txt", Compat::Fixed);
    let hrc = import_hands("pokerstars.txt", Compat::Hrc);
    // Only "alpha: posts big blind 200"; Hero acts first, then delta, then alpha.
    let h = hand(&fixed, "200000000003");
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Hero", "delta", "alpha"]);
    assert_eq!(h.hero, Some(0));
    // HRC: no dead small blind, and alpha (the big blind) on the button.
    let h = hand(&hrc, "200000000003");
    assert!(!h.skip_sb);
    assert_eq!(names(h), ["alpha", "Hero", "delta"]);
    // Hands with a small blind are as before.
    // Fixed mode lists each seat's ante and refuses a hand where a seat posted none; HRC mode does neither, as HRC's
    // import: compared without them.
    assert_eq!(hand(&fixed, "200000000001").antes, [15.0, 15.0, 15.0, 15.0]);
    assert!(hand(&fixed, "200000000002")
        .unsolvable
        .as_deref()
        .is_some_and(|w| w.contains("posted an ante of 0")));
    for id in ["200000000001", "200000000002", "200000000004"] {
        let (mut f, mut h) = (hand(&fixed, id).clone(), hand(&hrc, id).clone());
        (f.antes, h.antes) = (Vec::new(), Vec::new());
        (f.unsolvable, h.unsolvable) = (None, None);
        assert_eq!(f, h, "{id}");
    }

    // "Hero: posts big blind 50" only: Charlie B, alpha, Hero act in that order.
    let h = hand(&import_hands("stars_format.txt", Compat::Fixed), "5550002").clone();
    assert!(h.skip_sb);
    assert_eq!(names(&h), ["Charlie B", "alpha", "Hero"]);
    assert!(!hand(&import_hands("stars_format.txt", Compat::Hrc), "5550002").skip_sb);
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
    let plain = import(&text, Compat::Fixed);
    let fixed = import(&chat, Compat::Fixed);
    assert_eq!(rejected(&fixed), rejected(&plain));
    assert_eq!(fixed.hands.len(), plain.hands.len());
    for (a, b) in fixed.hands.iter().zip(&plain.hands) {
        assert_eq!((&a.seats, &a.events), (&b.seats, &b.events));
    }
    // HRC rejects the hand: "Player 'railbird'not found."
    let hrc = import(&chat, Compat::Hrc);
    assert_eq!(hrc.hands.len(), plain.hands.len() - 1);
    assert_eq!(
        hrc.chunks[0].rejected,
        [Some("Player 'railbird'not found.".to_string())]
    );
}

#[test]
fn unexpected_ipoker_xml_hand_is_skipped() {
    // The second <game> has a big blind by "somebody else", who is not seated: HRC's import
    // of the whole file fails; here that hand is rejected with the reason and the first is read.
    let result = import(&sample("ipoker_abort.xml"), Compat::Fixed);
    assert_eq!(result.hands.len(), 1);
    assert_eq!(result.hands[0].id.as_deref(), Some("7654322001"));
    let rejected: Vec<&Option<String>> = result.chunks.iter().flat_map(|c| &c.rejected).collect();
    assert_eq!(rejected.len(), 2);
    assert!(
        rejected[1].as_deref().unwrap().contains("unknown player"),
        "{rejected:?}"
    );
    let _guard = mode(Compat::Hrc);
    assert!(history::import(&sample("ipoker_abort.xml")).is_err());
}

/// 888 and PartyPoker's "Trny:" format print what a raise adds ("raises [400]" by a big blind of 200 makes 600;
/// in 888's own limit hands a big blind of $0.12 "raises [$0.12]" to $0.24). Fixed, a raise's amount is the street
/// total it makes, as in every other format; HRC keeps the printed number.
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
    let pacific_fixed = import(pacific, Compat::Fixed).hands;
    let party_fixed = import(party, Compat::Fixed).hands;
    let (p, q) = (&pacific_fixed[0], &party_fixed[0]);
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
    // HRC: the printed numbers.
    let pacific_hrc = import(pacific, Compat::Hrc).hands;
    assert_eq!(
        amounts(&pacific_hrc[0])[1],
        (seat(&pacific_hrc[0], "Hero"), ActionKind::Raise, 140_000)
    );
    let party_hrc = import(party, Compat::Hrc).hands;
    assert_eq!(
        amounts(&party_hrc[0])[4],
        (seat(&party_hrc[0], "Hero"), ActionKind::Raise, 75_000)
    );
}

/// GGPoker's "and is all-in": HRC's pattern stops before it, so no GG action was ever all-in (the push/fold filter's
/// limp all-in, the replay's "(all-in)", My Hands' mapping of a shove). Fixed, it is read.
#[test]
fn ggpoker_all_in_is_read() {
    let all_in = |hands: &[Hand]| -> Vec<(i64, bool)> {
        hands
            .iter()
            .flat_map(|h| {
                actions(h)
                    .into_iter()
                    .filter(|a| a.amount > 0)
                    .map(|a| (a.amount, a.all_in))
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let fixed = all_in(&import_hands("ggpoker.txt", Compat::Fixed));
    let hrc = all_in(&import_hands("ggpoker.txt", Compat::Hrc));
    // "aa11bb: raises 2,279 to 2,404 and is all-in", "Hero: raises 5,222 to 6,122 and is all-in", ...
    for chips in [240_400, 612_200] {
        assert!(fixed.contains(&(chips, true)), "{chips}: {fixed:?}");
        assert!(hrc.contains(&(chips, false)), "{chips}: {hrc:?}");
    }
    assert!(hrc.iter().all(|a| !a.1));
    assert_eq!(fixed.len(), hrc.len());
}

/// CoinPoker: HRC gives the action of a name nobody at the table has to the first player; fixed, the line is
/// skipped, as in the other formats (`chat_line_is_ignored`).
#[test]
fn coinpoker_unknown_name_acts_for_nobody() {
    let text = sample("coinpoker.txt");
    let chat = text.replacen("alpha folds\n", "alpha folds\nrailbird folds\n", 1);
    assert_ne!(chat, text);
    let id = "1234567";
    let plain = import(&text, Compat::Fixed).hands;
    let fixed = import(&chat, Compat::Fixed).hands;
    assert_eq!(hand(&fixed, id).events, hand(&plain, id).events);
    let hrc = import(&chat, Compat::Hrc).hands;
    let h = hand(&hrc, id);
    assert_eq!(actions(h).len(), actions(hand(&plain, id)).len() + 1);
    assert!(
        actions(h)
            .iter()
            .any(|a| a.kind == ActionKind::Fold && a.player == 0),
        "{:?}",
        actions(h)
    );
}

/// Play vs theta's hand histories (theta-play's `hh::write`) deal both players: "Dealt to Hero", then "Dealt to
/// theta". HRC takes the last "Dealt to" for the hero, so a pasted Play hand reviewed theta's decisions as the
/// user's; fixed, the first is the hero.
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
    let fixed = import(play, Compat::Fixed).hands;
    let h = &fixed[0];
    assert_eq!(h.hero_seat().map(|s| s.name.as_str()), Some("Hero"));
    assert_eq!(h.hero_seat().unwrap().card_names(), ["As", "Ks"]);
    // theta's cards are still read.
    let theta = h.seats.iter().find(|s| s.name == "theta").unwrap();
    assert_eq!(theta.card_names(), ["Qh", "Qd"]);
    let hrc = import(play, Compat::Hrc).hands;
    assert_eq!(hrc[0].hero_seat().map(|s| s.name.as_str()), Some("theta"));
}

/// PartyPoker's "Trny:" format with a dead small blind (only "posts big blind"): HRC orders from the button, so the
/// player after the button (the real big blind) is taken for the small blind and the next player for the big blind.
/// Fixed, as the PokerStars reader: the small blind is skipped and the big blind acts last.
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
    let fixed = import(text, Compat::Fixed).hands;
    let h = &fixed[0];
    assert!(h.skip_sb);
    assert_eq!(names(h), ["Hero", "delta", "alpha", "bravo_x"]);
    let hrc = import(text, Compat::Hrc).hands;
    assert!(!hrc[0].skip_sb);
    assert_eq!(names(&hrc[0]).last(), Some(&"Hero"));
}

/// Bovada's "All-in X" gives the chips added and stands for a call, a bet or a raise alike; HRC reads it as a call
/// always, so an open shove ("Dealer : All-in 8720" over a big blind of 800) was a limp, and an all-in re-raise on
/// the flop a call. Fixed, an all-in that goes above the largest street total is a raise to that total.
#[test]
fn bovada_all_in_that_raises_is_a_raise() {
    let fixed = import_hands("bovada.txt", Compat::Fixed);
    let hrc = import_hands("bovada.txt", Compat::Hrc);
    let shove = |hands: &[Hand]| -> (ActionKind, i64) {
        let a = actions(hand(hands, "3012345900"))[0];
        (a.kind, a.amount)
    };
    assert_eq!(shove(&fixed), (ActionKind::Raise, 872_000));
    assert_eq!(shove(&hrc), (ActionKind::Call, 872_000));
    // The flop: "Bets 200", "Raises 600 to 600", "All-in 1095" (200 + 1,095 = 1,295, a raise), "Call 695".
    let flop = |hands: &[Hand]| -> Vec<(ActionKind, i64)> {
        hand(hands, "3012345700")
            .street_actions(1)
            .iter()
            .map(|a| (a.kind, a.amount))
            .collect()
    };
    assert_eq!(
        flop(&fixed),
        [
            (ActionKind::Check, 0),
            (ActionKind::Raise, 20_000),
            (ActionKind::Raise, 60_000),
            (ActionKind::Raise, 129_500),
            (ActionKind::Call, 69_500)
        ]
    );
    assert_eq!(flop(&hrc)[3], (ActionKind::Call, 109_500));
    // An all-in for less stays a call: "Raises 100 to 100", "All-in(raise) 1545 to 1545", "All-in 1345".
    let first = actions(hand(&fixed, "3012345678"))
        .into_iter()
        .map(|a| (a.kind, a.amount))
        .collect::<Vec<_>>();
    assert_eq!(first.last(), Some(&(ActionKind::Call, 134_500)));
}

/// Winning's older text has one all-in line, "Player X allin  (429)", a raise to that street total, also for an
/// all-in call for less: HRC keeps it a raise (to less than the bet faced), so the call counted as a raise (PFR,
/// 3-bet, a re-shove in the push/fold review). Fixed: a call of the difference.
#[test]
fn winning_legacy_all_in_for_less_is_a_call() {
    let text = sample("winning_legacy.txt");
    let bigger = text.replacen("Player Hero raises (180)", "Player Hero raises (600)", 1);
    assert_ne!(bigger, text);
    let short = |hands: &[Hand]| -> (ActionKind, i64, bool) {
        let a = actions(hand(hands, "123456789"))[2];
        (a.kind, a.amount, a.all_in)
    };
    // bravo, the small blind (30), all in for 429 in all facing 600: calls 399 more.
    assert_eq!(
        short(&import(&bigger, Compat::Fixed).hands),
        (ActionKind::Call, 39_900, true)
    );
    assert_eq!(
        short(&import(&bigger, Compat::Hrc).hands),
        (ActionKind::Raise, 42_900, true)
    );
    // Over a raise to 180 the same line is a raise, both ways.
    assert_eq!(
        short(&import(&text, Compat::Fixed).hands),
        (ActionKind::Raise, 42_900, true)
    );
}

/// Cake's "is all in 240" is a street total, also for an all-in call for less (hand 7CF1C3A5E800000B: the small
/// blind, 250 with a 10 ante, all in for 240 facing a raise to 300). HRC: a raise to 240; fixed: a call of 190.
#[test]
fn cake_all_in_for_less_is_a_call() {
    let short = |hands: &[Hand]| -> (ActionKind, i64, bool) {
        let a = actions(hand(hands, "7CF1C3A5E800000B"))[2];
        (a.kind, a.amount, a.all_in)
    };
    assert_eq!(
        short(&import_hands("cake.txt", Compat::Fixed)),
        (ActionKind::Call, 19_000, true)
    );
    assert_eq!(
        short(&import_hands("cake.txt", Compat::Hrc)),
        (ActionKind::Raise, 24_000, true)
    );
    // An open shove stays a raise.
    let shove = actions(hand(
        &import_hands("cake.txt", Compat::Fixed),
        "7CF1C3A5E800000C",
    ))[0]
        .kind;
    assert_eq!(shove, ActionKind::Raise);
}

/// iPoker's text export writes "Allin" after the verb ("Call Allin 405", "Raise (NF) Allin 2,200"); HRC drops it, so
/// no iPoker action was all-in, and a "Call Allin" for more than the bet faced (hand 3513216519: the small blind's 405
/// more, 430 in all, over a raise to 150) stayed a call. Fixed: the flag is read and that call is a raise to 430.
#[test]
fn ipoker_text_all_in_is_read() {
    let got = |hands: &[Hand], id: &str| -> Vec<(ActionKind, i64, bool)> {
        actions(hand(hands, id))
            .iter()
            .map(|a| (a.kind, a.amount, a.all_in))
            .collect()
    };
    let fixed = import_hands("ipoker.txt", Compat::Fixed);
    let hrc = import_hands("ipoker.txt", Compat::Hrc);
    assert_eq!(
        got(&fixed, "3513216519")[2],
        (ActionKind::Raise, 43_000, true)
    );
    assert_eq!(
        got(&hrc, "3513216519")[2],
        (ActionKind::Call, 40_500, false)
    );
    assert_eq!(
        got(&fixed, "3513216600")[0],
        (ActionKind::Raise, 220_000, true)
    );
    assert_eq!(
        got(&hrc, "3513216600")[0],
        (ActionKind::Raise, 220_000, false)
    );
}

/// CoinPoker's "calls 405 and is all-in": HRC never reads the words, so no CoinPoker action was all-in, and a call
/// for more than the bet faced (hand 1234567: the small blind's 405 more, 430 in all, over a raise to 150) stayed a
/// call. Fixed: the flag is read and that call is a raise to 430.
#[test]
fn coinpoker_all_in_is_read() {
    let third = |hands: &[Hand]| -> (ActionKind, i64, bool) {
        let a = actions(hand(hands, "1234567"))[2];
        (a.kind, a.amount, a.all_in)
    };
    assert_eq!(
        third(&import_hands("coinpoker.txt", Compat::Fixed)),
        (ActionKind::Raise, 43_000, true)
    );
    assert_eq!(
        third(&import_hands("coinpoker.txt", Compat::Hrc)),
        (ActionKind::Call, 40_500, false)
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
    let hands = import(&format!("{first}\n\n\n{other}\n"), Compat::Fixed).hands;
    let ids: Vec<&str> = hands.iter().filter_map(|h| h.id.as_deref()).collect();
    assert_eq!(ids, ["346514516-180-1349125483", "346514517-21-1349125483"]);
}
