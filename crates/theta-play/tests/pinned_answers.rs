//! Play's two solve loops as they answer today (results/cleanup_2026-12-25): the exact re-solve of a turn or river
//! (`ExactGame::solve_settled`, a theta-postflop game) and the matrix game of a flop (`solve::run` on a `FlopGame`, and
//! the game under it alone). The table and how it is compared: theta-postflop `tests/pinned_answers.rs`.
//!
//! Not here: a deadline that falls between two checks (`play.rs`, `a_deadline_between_checks_measures_the_answer`).
//!
//! Record again: `PINS_UPDATE=1 cargo test --profile fast-test -p theta-play --test pinned_answers`.

use theta_play::exact::ExactGame;
use theta_play::flop::FlopGame;
use theta_play::rules::{AnteType, Move, Structure, Table as Hand};
use theta_play::tree::{self, Menu};
use theta_postflop::range::Range;
use theta_postflop::settle::{Settle, SettleConfig};
use theta_runtime::gains::{Reached, Rule, Target};

#[path = "../../theta-postflop/tests/common/pins.rs"]
mod pins;
use pins::{Hash, Row, Table};

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pinned_answers.tsv");

/// A 2.5bb open called, 20bb deep, no ante, checked down to `street` (1 the flop, 3 the river).
fn hand(street: usize) -> Hand {
    let c = |s: &str| theta_postflop::cards::parse_card(s).unwrap();
    let s = Structure { stack: 2000, small_blind: 50, big_blind: 100, ante: 0, ante_type: AnteType::None };
    let mut t = Hand::new(s, 0, [[c("As"), c("Ks")], [c("Qh"), c("Qd")]], [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")]);
    t.apply(Move::RaiseTo(250)).unwrap();
    t.apply(Move::Call).unwrap();
    while t.street < street {
        t.apply(Move::Check).unwrap();
        t.apply(Move::Check).unwrap();
    }
    t
}

fn ranges() -> [Vec<f32>; 2] {
    ["22+,A8s+,KTs+,QJs,JTs,AJo+", "55+,A5s+,K9s+,QTs+,T9s,98s,ATo+,KQo"].map(|r| Range::parse(r).unwrap().0)
}

/// The settled-root check off, or on with a window short enough for these solves.
fn settle(on: bool) -> Settle {
    Settle::new(if on { SettleConfig::default_for(false) } else { SettleConfig::OFF })
}

/// Every solve by both rules. The rows of the mean are those from before the setting (until 2026-12-28): it answers to the bit as then.
fn by_both<T: Copy>(x: T) -> [(T, Rule); 2] {
    [Rule::Average, Rule::Worst].map(|r| (x, r))
}

fn name(rule: Rule) -> &'static str {
    if rule == Rule::Average { "" } else { "/largest-gain" }
}

/// The number the rows of the mean do not have.
fn largest(row: &mut Row, now: Reached) {
    if let Some(x) = now.largest {
        row.num("largest", x);
    }
}

#[test]
fn play_loops() {
    let mut t = Table::open(FILE, "play");
    let r = ranges();
    // (street, coarse menu, settled-root check, target % of the pot, most iterations)
    for ((street, coarse, settled, target, most), rule) in [(3, false, false, 0.5, 400), (3, false, true, 0.5, 400), (2, true, false, 1.0, 100), (3, true, false, 0.0, 47)].into_iter().flat_map(by_both) {
        let mut g = ExactGame::build(&hand(street), [&r[0], &r[1]], &[], coarse).unwrap();
        let mut s = settle(settled);
        let now = g.solve_settled(Target { pct: target, rule }, most, None, &mut s).unwrap();
        let mut row = Row::new(&format!("play/exact/street{street}/coarse-{coarse}/settle-{settled}{}", name(rule)));
        row.count("iterations", g.game.iteration as u64).count("snapshots", s.snapshots().len() as u64).num("pct", now.average).nums("ev", &g.game.ev_fast());
        largest(&mut row, now);
        let mut h = Hash::default();
        for p in ["r:0", "r:0:c"] {
            let (_, st) = g.game.strategy_at(p).unwrap();
            st.iter().for_each(|x| h.add(x.to_bits() as u64));
        }
        t.row({
            row.text("strategies", h.text());
            row
        });
    }
    let menu = Menu { bets: vec![0.33, 0.75], raises: vec![0.6], cap: 2 };
    for ((street, settled, target, most), rule) in [(1, false, 5.0, 300), (1, true, 5.0, 300), (3, false, 0.0, 30)].into_iter().flat_map(by_both) {
        let root = hand(street);
        let tr = tree::build(&root, &|t: &Hand| tree::postflop_menu(t, &menu), &[], &|_: &Hand| 0.0);
        let mut g = FlopGame::new(root.board(), [&r[0], &r[1]], tr, 1).unwrap();
        let mut s = settle(settled);
        let now = theta_play::solve::run(&mut g, target, rule, most, None, 4, &mut s).unwrap();
        let mut row = Row::new(&format!("play/matrix/street{street}/settle-{settled}{}", name(rule)));
        row.count("iterations", g.game.iteration as u64).count("snapshots", s.snapshots().len() as u64).num("exploitability", now.average).nums("ev", &g.game.ev());
        largest(&mut row, now);
        let mut h = Hash::default();
        for p in g.tracked() {
            g.game.average(g.game.node_at(&p)).iter().for_each(|x| h.add(x.to_bits() as u64));
        }
        row.text("strategies", h.text());
        // The loop under it, without the settled-root check: the same solve.
        if !settled {
            let tr = tree::build(&root, &|t: &Hand| tree::postflop_menu(t, &menu), &[], &|_: &Hand| 0.0);
            let mut plain = FlopGame::new(root.board(), [&r[0], &r[1]], tr, 1).unwrap();
            let again = theta_play::solve::run(&mut plain.game, target, rule, most, None, 4, &mut settle(false)).unwrap();
            assert_eq!((again, plain.game.iteration), (now, g.game.iteration), "the matrix game alone and in FlopGame");
        }
        t.row(row);
    }
    t.done();
}
