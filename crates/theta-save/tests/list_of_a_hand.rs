//! The list of a hand before the flop (`theta_save::inputs`) and its fingerprint, from outside: every setting of the hand, one at a time, makes another
//! fingerprint; every field of the list does, or is among those written here that do not; amounts are kept as they were typed, each by its own name. From
//! faults planted in `inputs.rs` and `fingerprint.rs` that no test noticed (2026-12-28).

use theta_runtime::error::Error;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use theta_preflop::betting::{AnteType, Compat, HandSetup, Rake, RakeType, Straddle};
use theta_preflop::fgs::NextLevel;
use theta_preflop::grain::{Grain, MOST_CHIPS};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::{Bounty, EquityModel};
use theta_preflop::tree::caps::{BetCaps, StreetCaps};
use theta_preflop::tree::{CheckRules, PostflopRules, TreeRules};
use theta_runtime::fault::Code;
use theta_save::fingerprint;
use theta_save::inputs::{Engine, Inputs, Parts, Rules};

fn rules(players_in_a_pot: usize) -> Rules {
    Rules { before: TreeRules::PushFold, after: PostflopRules::Off, players_in_a_pot, check: CheckRules::app(false) }
}

fn list_of(setup: &HandSetup, model: &EquityModel, typed: &[(String, f64)]) -> Result<Inputs, Error> {
    let rules = rules(3);
    Inputs::of(Parts { setup, model, rules: Some(&rules), players_in_a_pot: 3, engine: Engine::MonteCarlo, start: None, groups: None, flop_values: None, typed })
}

fn hand() -> HandSetup {
    HandSetup::new(vec![100_000, 90_000, 80_000], 10_000, 5_000, 0).with_compat(Compat::Fixed)
}

fn fgs(ante: i64) -> EquityModel {
    let next_level = Some(NextLevel { at_depth: 1, big_blind: 20_000, small_blind: 10_000, ante });
    EquityModel::Fgs { payouts: vec![65.0, 35.0], bounty: Some(Bounty::Progressive { bounties: vec![1.0, 2.0, 3.0], factor: 0.25 }), depth: 2, depth_3way: 1, next_level }
}

/// Of the hand alone, no list beside.
fn own(setup: &HandSetup, model: &EquityModel) -> String {
    let solver = McSolver::new(setup.clone(), model.clone(), 3, &TreeRules::PushFold, Sampling::Pruned, Rng::new([1, 2, 3, 4])).unwrap_or_else(|e| panic!("{setup:?}: {e}"));
    fingerprint(&solver, &Value::Null)
}

/// Each setting of the hand by itself. The hand is taken apart by name: a new setting does not compile until it is here.
#[test]
fn every_setting_of_the_hand_makes_another_fingerprint() {
    let HandSetup { stacks: _, big_blind: _, small_blind: _, ante: _, ante_type: _, straddle: _, splash: _, skip_sb: _, moving_button: _, caps: _, compat: _, grain: _ } = hand();
    let StreetCaps { max_bet: _, max_bet_total: _, max_raises: _, bet_increment: _, min_bet: _ } = StreetCaps::default();
    type Change = fn(&mut HandSetup);
    let changes: [(&str, Change); 18] = [
        ("nothing", |_| ()),
        ("the last stack", |s| s.stacks[2] += 100),
        ("one player more", |s| s.stacks.push(80_000)),
        ("big_blind", |s| s.big_blind += 100),
        ("small_blind", |s| s.small_blind += 100),
        ("ante", |s| s.ante = 100),
        ("ante, the big blind's, the ante first", |s| (s.ante, s.ante_type) = (100, AnteType::BigBlindAnteFirst)),
        ("ante, the big blind's, the blind first", |s| (s.ante, s.ante_type) = (100, AnteType::BigBlindBlindFirst)),
        ("straddle", |s| s.straddle = Straddle::Single),
        ("splash", |s| s.splash = 100),
        ("a dead small blind", |s| s.skip_sb = true),
        ("moving_button", |s| s.moving_button = true),
        ("rules", |s| s.compat = Compat::Hrc),
        ("max_bet", |s| s.caps.preflop.max_bet = Some(1_000_000)),
        ("max_bet_total", |s| s.caps.preflop.max_bet_total = Some(1_000_000)),
        ("max_raises", |s| s.caps.preflop.max_raises = Some(1_000_000)),
        ("bet_increment", |s| s.caps.preflop.bet_increment = Some(1)),
        ("min_bet, after the flop", |s| s.caps.postflop.min_bet = Some(1)),
    ];
    let mut met = BTreeSet::new();
    for (what, change) in changes {
        let mut setup = hand();
        change(&mut setup);
        assert!(met.insert(own(&setup, &EquityModel::ChipEv { rake: None })), "{what}: the fingerprint of another hand");
    }
    // The same numbers of finer parts are fewer chips.
    assert!(met.insert(own(&hand().with_grain(Grain::ALL[1]), &EquityModel::ChipEv { rake: None })), "how finely chips are counted");
}

/// Who posts an ante says nothing where there is none, now or at a raised level; with one it makes another hand.
#[test]
fn who_posts_an_ante_counts_where_there_is_one() {
    let by = |ante: i64, model: &EquityModel| {
        let of = |ante_type| own(&{ let mut s = hand(); (s.ante, s.ante_type) = (ante, ante_type); s }, model);
        [AnteType::Regular, AnteType::BigBlindAnteFirst, AnteType::BigBlindBlindFirst].map(of).into_iter().collect::<BTreeSet<_>>().len()
    };
    for (what, ante, model, different) in [("no ante", 0, EquityModel::ChipEv { rake: None }, 1), ("an ante", 100, EquityModel::ChipEv { rake: None }, 3), ("none at the raised level", 0, fgs(0), 1), ("one at the raised level", 0, fgs(100), 3)] {
        assert_eq!(by(ante, &model), different, "{what}");
    }
}

/// Every field of the list, one at a time: beside the same hand it makes another fingerprint, but for these.
#[test]
fn every_field_of_the_list_makes_another_fingerprint() {
    // (The hand's own fingerprint has the table, the game and the way bets are made; how a hand is solved and who chose a method are no part of it.)
    const NOT: [&str; 5] = ["/version", "/poker_game", "/betting", "/algorithm", "/payoffs/method_chosen"];
    fn places(v: &Value, at: &str, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => m.iter().for_each(|(k, x)| places(x, &format!("{at}/{k}"), out)),
            Value::Array(l) if !l.is_empty() => l.iter().enumerate().for_each(|(i, x)| places(x, &format!("{at}/{i}"), out)),
            _ => out.push(at.into()),
        }
    }
    let mtt = EquityModel::MttIcm { payouts: vec![50.0, 30.0], other_stacks: vec![7.0, 8.0], bounty: Some(Bounty::Knockout(12.5)), other_bounty: 2.0, method: theta_preflop::mtt_de::MttMethod::De };
    let raked = EquityModel::ChipEv { rake: Some(Rake { fraction: 0.05, cap: 300, kind: RakeType::GgNetwork }) };
    let mut unchanged = BTreeSet::new();
    for model in [raked, mtt, fgs(100), EquityModel::Milestone { seats: 2, seat_value: 100.0, extra: vec![40.0], target: 3000.0 }] {
        let list = list_of(&{ let mut s = hand(); s.ante = 100; s }, &model, &[]).unwrap().to_value().unwrap();
        let of = |list: &Value| theta_save::with_the_list("ab12", list);
        let mut all = vec![];
        places(&list, "", &mut all);
        for place in all {
            let mut v = list.clone();
            let x = v.pointer_mut(&place).unwrap();
            *x = match &*x {
                Value::Number(n) => json!(n.as_f64().unwrap() + 1.0),
                Value::String(s) => json!(format!("{s}, another")),
                Value::Bool(b) => json!(!*b),
                _ => json!({"something": 1}),
            };
            if of(&v) == of(&list) {
                unchanged.insert(place);
            }
        }
    }
    let table = unchanged.iter().filter(|p| p.starts_with("/table/")).count();
    let others: BTreeSet<&str> = unchanged.iter().map(String::as_str).filter(|p| !p.starts_with("/table/")).collect();
    assert_eq!(others, NOT.into_iter().collect(), "in no fingerprint");
    assert!(table > 20, "the table is the hand's: {table}");
}

/// Every amount that a call may type between two parts of a chip is written down in full under its own name, and builds the hand it built.
#[test]
fn an_amount_is_kept_as_it_was_typed_by_its_own_name() {
    let caps = |x: i64| StreetCaps { max_bet: Some(x), max_bet_total: Some(x + 1), max_raises: Some(3), bet_increment: Some(x + 2), min_bet: Some(x + 3) };
    let mut setup = HandSetup::new(vec![33_333, 33_334, 33_335], 667, 333, 11).with_compat(Compat::Fixed);
    (setup.splash, setup.caps) = (22, BetCaps { preflop: caps(1_000), postflop: caps(2_000) });
    let raked = EquityModel::ChipEv { rake: Some(Rake { fraction: 0.05, cap: 301, kind: RakeType::Full }) };
    let table = [("stacks[0]", "/table/stacks/0", 33_333), ("stacks[1]", "/table/stacks/1", 33_334), ("stacks[2]", "/table/stacks/2", 33_335), ("big_blind", "/table/big_blind", 667), ("small_blind", "/table/small_blind", 333),
        ("ante", "/table/ante", 11), ("splash", "/table/splash", 22),
        ("max_bet", "/table/bet_caps/0/max_bet", 1_000), ("max_bet_total", "/table/bet_caps/0/max_bet_total", 1_001), ("bet_increment", "/table/bet_caps/0/bet_increment", 1_002), ("min_bet", "/table/bet_caps/0/min_bet", 1_003),
        ("postflop_max_bet", "/table/bet_caps/1/max_bet", 2_000), ("postflop_max_bet_total", "/table/bet_caps/1/max_bet_total", 2_001), ("postflop_bet_increment", "/table/bet_caps/1/bet_increment", 2_002), ("postflop_min_bet", "/table/bet_caps/1/min_bet", 2_003)];
    let level = [("next_level.big_blind", "/payoffs/next_level/big_blind", 20_000), ("next_level.small_blind", "/payoffs/next_level/small_blind", 10_000), ("next_level.ante", "/payoffs/next_level/ante", 7)];
    for (model, more) in [(raked, vec![("rake.cap", "/payoffs/rake/cap", 301)]), (fgs(7), level.to_vec())] {
        let all: Vec<_> = table.iter().chain(&more).collect();
        let counted = list_of(&setup, &model, &[]).unwrap();
        let typed: Vec<(String, f64)> = all.iter().map(|(name, _, units)| (name.to_string(), *units as f64 / 100.0 + 0.001)).collect();
        let list = list_of(&setup, &model, &typed).unwrap();
        for ((name, place, _), (_, x)) in all.iter().zip(&typed) {
            assert_eq!(list.to_value().unwrap().pointer(place), Some(&json!(x)), "{name}");
        }
        let back = Inputs::parse(&serde_json::from_str(&list.to_value().unwrap().to_string()).unwrap()).unwrap();
        assert_eq!(back, list);
        assert_eq!(back.hand().unwrap(), (setup.clone(), model.clone()));
        // The number of another name, though it is as many parts; and one of the name that is not.
        for typed in [("nobody", 333.331), ("small_blind", 3.36)] {
            assert_eq!(list_of(&setup, &model, &[(typed.0.into(), typed.1)]).unwrap(), counted, "{typed:?}");
        }
    }
}

/// A hand whose numbers a list cannot hold to the bit gets no list: it would open as another one.
#[test]
fn a_hand_that_would_come_back_otherwise_has_no_list() {
    let chips = EquityModel::ChipEv { rake: None };
    let mut setup = hand();
    setup.caps.preflop.max_bet = Some((1 << 60) + 1);
    assert!(list_of(&setup, &chips, &[]).unwrap_err().to_string().contains("the hand cannot be saved"));
    // And no list holds a stack of more chips than are counted.
    let whole = list_of(&hand(), &chips, &[]).unwrap().to_value().unwrap();
    let with = |stack: f64| {
        let mut v = whole.clone();
        v["table"]["stacks"][0] = json!(stack);
        Inputs::parse(&v).map(drop)
    };
    with(MOST_CHIPS / 2.0).unwrap();
    assert!(with(MOST_CHIPS).unwrap_err().to_string().contains("too many"));
}

/// What other crates ask a list, and a list of another version: which of the two Thetas is newer.
#[test]
fn a_list_answers_for_its_hand() {
    let mut list = list_of(&hand(), &EquityModel::ChipEv { rake: None }, &[]).unwrap();
    assert_eq!((list.players_in_a_pot(), list.has_groups(), list.tables()), (3, false, None));
    list.set_tables(["a", "b", "c"]);
    assert_eq!((list.has_groups(), list.tables()), (true, Some(["a", "b", "c"].map(String::from))));
    list.set_tables(["d", "b", "c"]);
    assert_eq!(list.tables().unwrap()[0], "d");
    for (version, fix) in [(2, "Update Theta"), (0, "Solve the spot again")] {
        let fault = Inputs::parse(&json!({"version": version})).unwrap_err().fault().cloned().unwrap();
        assert!(fault.code == Code::FileVersion && fault.fix.as_ref().unwrap().contains(fix), "version {version}: {:?}", fault.fix);
    }
}

/// Bounties that grow are one for each player of the table, under every model that has them.
#[test]
fn a_list_has_one_bounty_per_player() {
    let bounty = || Some(Bounty::Progressive { bounties: vec![1.0, 2.0, 3.0], factor: 0.25 });
    let mtt = EquityModel::MttIcm { payouts: vec![50.0, 30.0], other_stacks: vec![7.0], bounty: bounty(), other_bounty: 2.0, method: theta_preflop::mtt_de::MttMethod::De };
    for model in [EquityModel::Icm { payouts: vec![50.0, 30.0], bounty: bounty() }, mtt, fgs(0)] {
        let list = list_of(&hand(), &model, &[]).unwrap().to_value().unwrap();
        Inputs::parse(&list).unwrap();
        for bounties in [json!([]), json!([1.0, 2.0]), json!([1.0, 2.0, 3.0, 4.0])] {
            let mut v = list.clone();
            v["payoffs"]["bounty"]["bounties"] = bounties.clone();
            assert!(Inputs::parse(&v).unwrap_err().to_string().contains("one per player"), "{model:?}: {bounties}");
        }
    }
}
