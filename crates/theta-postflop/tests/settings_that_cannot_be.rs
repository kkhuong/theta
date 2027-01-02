//! What a tree of two players or of more is refused for, one setting at a time, everything else as it should be: typed or read from a file, no solve starts
//! with it. From faults planted in `inputs.rs` and `multiway/inputs.rs` that no test noticed (2026-12-28).

use theta_runtime::error::Error;
use std::sync::Arc;
use theta_postflop::cards::parse_board;
use theta_postflop::inputs;
use theta_postflop::multiway::inputs as many;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::tree as many_tree;
use theta_postflop::range::Range;
use theta_postflop::tree::{RunoutRule, StreetSizes, TreeConfig};
use theta_postflop::tree_error::TreeError;
use theta_runtime::fault::Code;

/// No size of a bet, and no amount of a cap.
const NEVER: [f64; 4] = [0.0, -50.0, f64::INFINITY, f64::NAN];

fn sizes() -> StreetSizes {
    StreetSizes { bet: vec![33.0, 75.0], raise: vec![50.0], reraise: vec![vec![60.0], vec![70.0]], donk: Some(vec![25.0]), allin: true }
}

fn two_players() -> TreeConfig {
    let mut t = TreeConfig { board: parse_board("Kh9h5d2d").unwrap(), pot: 10.0, eff_stack: 30.0, allin_threshold: 0.2, allin_commit: [0.5, 0.6, 1.0], ..Default::default() };
    t.sizes.iter_mut().flatten().for_each(|s| *s = sizes());
    t.runout.rules = vec![RunoutRule { street: 2, cards: vec![], line: None, spr: Some((0.5, 1.5)), sizes: [None, Some(sizes())] }];
    let caps = &mut t.caps;
    (caps.max_bet, caps.max_bet_total, caps.bet_increment, caps.min_bet) = (Some(20.0), Some(25.0), Some(0.5), Some(1.0));
    t
}

#[test]
fn two_players_one_setting_at_a_time() {
    inputs::check(&two_players()).unwrap();
    let refused = |what: &str, change: &dyn Fn(&mut TreeConfig)| {
        let mut t = two_players();
        change(&mut t);
        assert!(inputs::check(&t).is_err(), "{what}");
    };
    type Of = fn(&mut StreetSizes) -> &mut f64;
    let menus: [(&str, Of); 5] = [("a bet", |s| &mut s.bet[1]), ("a raise", |s| &mut s.raise[0]), ("a re-raise", |s| &mut s.reraise[0][0]), ("a later one", |s| &mut s.reraise[1][0]), ("a donk bet", |s| &mut s.donk.as_mut().unwrap()[0])];
    type Cap = fn(&mut TreeConfig) -> &mut Option<f64>;
    let caps: [(&str, Cap); 4] = [("max_bet", |t| &mut t.caps.max_bet), ("max_bet_total", |t| &mut t.caps.max_bet_total), ("bet_increment", |t| &mut t.caps.bet_increment), ("min_bet", |t| &mut t.caps.min_bet)];
    for x in NEVER {
        for (what, of) in menus {
            for (p, s) in (0..2).flat_map(|p| (0..3).map(move |s| (p, s))) {
                refused(&format!("{what} of {x}, player {p}, street {s}"), &|t| *of(&mut t.sizes[p][s]) = x);
            }
            refused(&format!("{what} of {x} in a rule for some runouts"), &|t| *of(t.runout.rules[0].sizes[1].as_mut().unwrap()) = x);
        }
        for (what, of) in caps {
            refused(&format!("{what} {x}"), &|t| *of(t) = Some(x));
        }
        refused(&format!("a pot of {x}"), &|t| t.pot = x);
        // (Nothing behind, and no all-in rule, are 0.)
        if x != 0.0 {
            refused(&format!("a stack of {x}"), &|t| t.eff_stack = x);
            refused(&format!("allin_threshold {x}"), &|t| t.allin_threshold = x);
            (0..3).for_each(|s| refused(&format!("allin_commit {x}, street {s}"), &|t| t.allin_commit[s] = x));
        }
    }
    refused("allin_commit above 1", &|t| t.allin_commit[1] = 1.5);
    // The names of bets tell a ten-thousandth of a chip apart, and no less.
    for (unit, fine) in [(1.0, true), (0.0001, true), (0.00009, false), (0.0, false), (-1.0, false), (f64::INFINITY, false)] {
        assert_eq!(inputs::check(&TreeConfig { chip_unit: unit, ..two_players() }).is_ok(), fine, "a chip unit of {unit}");
        assert_eq!(inputs::too_fine(unit), unit < 0.0001, "{unit}");
    }
    assert!(TreeError::UnitTooFine(0.00009).to_string().contains("0.00009"));
}

struct Chips;

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64 / 100.0).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

#[test]
fn many_players_one_setting_at_a_time() {
    let menu = StreetSizes { bet: vec![50.0], raise: vec![60.0], allin: true, ..Default::default() };
    for n in 3..=4usize {
        let good = many::plain(parse_board("Kh9h5d2d3c").unwrap(), 1_200, vec![2_000; n], [menu.clone(), menu.clone(), menu.clone()], 2, 100, [false; 6]);
        let ranges: Vec<Vec<f32>> = ["QQ", "JJ", "TT", "88"][..n].iter().map(|r| Range::parse(r).unwrap().0).collect();
        // (The payoffs are the good pot's: what is asked is whether the tree is refused.)
        let payoff = PayoffModel::new(Arc::new(Chips), (0..n).collect(), good.stacks.clone(), good.pot, Default::default(), None, 100).unwrap();
        let build = |change: &dyn Fn(&mut many_tree::TreeConfig)| {
            let mut tree = good.clone();
            change(&mut tree);
            many::Spot { tree: &tree, ranges: &ranges, payoff: &payoff }.game(&theta_postflop::multiway::solver::Build::without_bunching(Kind::Fast, 1 << 30, Some(false))).map(drop)
        };
        build(&|_| ()).unwrap();
        let refused = |what: &str, why: &str, change: &dyn Fn(&mut many_tree::TreeConfig)| {
            let e = build(change).expect_err(&format!("{n} players, {what}"));
            assert!(e.to_string().contains(why), "{n} players, {what}: {e}");
        };
        for x in [0, -100] {
            refused(&format!("a pot of {x}"), "they cannot be", &|t| t.pot = x);
            refused(&format!("{x} parts of a chip"), "they cannot be", &|t| t.chip = x);
        }
        (0..n).for_each(|p| refused("a stack below nothing", "they cannot be", &|t| t.stacks[p] = -1));
        for x in NEVER {
            for (p, s) in (0..n).flat_map(|p| (0..3).map(move |s| (p, s))) {
                refused(&format!("a bet of {x}"), "bets and raises", &|t| t.menus[p][s].bet[0] = x);
                refused(&format!("a raise of {x}"), "bets and raises", &|t| t.menus[p][s].raise[0] = x);
            }
            if x != 0.0 {
                refused(&format!("allin_threshold {x}"), "allin_threshold", &|t| t.allin_threshold = x);
            }
        }
        refused("a menu too few", "one of each per player", &|t| drop(t.menus.pop()));
        refused("one too few who may sit out", "one of each per player", &|t| t.sit_out.truncate(n - 1));
    }
}

/// A file of a later form asks for another Theta, one of an earlier form for another solve.
#[test]
fn a_list_of_another_version_says_which_is_newer() {
    for (version, fix) in [(inputs::VERSION + 1, "Update Theta"), (inputs::VERSION - 1, "Solve the spot again")] {
        let e = inputs::read::<inputs::Tree>(&serde_json::json!({"version": version})).unwrap_err();
        let fault = e.fault().unwrap();
        assert!(fault.code == Code::FileVersion && fault.fix.as_ref().unwrap().contains(fix), "version {version}: {:?}", fault.fix);
    }
}
