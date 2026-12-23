//! Live-game wager caps (`StreetCaps`) in the built tree (moved out of tree.rs, which is over the size limit).

use super::*;
use crate::cards::parse_board;
use crate::range::Range;

fn river(caps: StreetCaps, stack: f64) -> crate::Game {
    let mut cfg = TreeConfig {
        board: parse_board("Kh 7d 2c 5s 9h").unwrap(),
        pot: 100.0,
        eff_stack: stack,
        cap: 10,
        caps,
        ..Default::default()
    };
    for p in 0..2 {
        cfg.sizes[p][2] = StreetSizes { bet: vec![50.0, 150.0], raise: vec![100.0], reraise: vec![], donk: None, allin: true };
    }
    let r = Range::parse("AA,KK,QQ,77,22,AK,KQ").unwrap();
    crate::Game::new(cfg, [&r, &r]).unwrap()
}

/// (largest increment over the facing bet, most wagers in a line, every total a multiple of `step`).
fn scan(n: &Node, wagers: u32, step: f64, out: &mut (f64, u32, bool)) {
    if let Node::Action(a) = n {
        let largest = a.invested[0].max(a.invested[1]);
        for (act, c) in a.actions.iter().zip(&a.children) {
            if let Action::Bet(t) = act {
                out.0 = out.0.max(t - largest);
                out.1 = out.1.max(wagers + 1);
                out.2 &= (t / step - (t / step).round()).abs() < 1e-9;
                scan(c, wagers + 1, step, out);
            } else {
                scan(c, wagers, step, out);
            }
        }
    }
}

#[test]
fn washington_caps_limit_wagers() {
    let caps = StreetCaps { max_bet: Some(300.0), max_raises: Some(3), bet_increment: Some(5.0), ..Default::default() };
    let g = river(caps, 5000.0);
    let mut s = (0.0, 0, true);
    scan(&g.root, 0, 5.0, &mut s);
    assert!(s.0 <= 300.0 + 1e-9, "largest increment {}", s.0);
    assert_eq!(s.1, 4, "bet + 3 raises");
    assert!(s.2, "totals are $5 multiples");
    // Without caps the same menu goes far past both limits.
    let g = river(StreetCaps::default(), 5000.0);
    let mut s = (0.0, 0, true);
    scan(&g.root, 0, 1.0, &mut s);
    assert!(s.0 > 300.0 && s.1 > 4);
}

#[test]
fn short_stack_all_in_within_the_cap_stays_exact() {
    let caps = StreetCaps { max_bet: Some(300.0), bet_increment: Some(5.0), ..Default::default() };
    let g = river(caps, 233.0);
    let Node::Action(a) = &g.root else { panic!() };
    assert!(a.actions.contains(&Action::Bet(233.0)), "{:?}", a.actions);
}

#[test]
fn total_cap_stops_raises() {
    let caps = StreetCaps { max_bet_total: Some(100.0), ..Default::default() };
    let g = river(caps, 5000.0);
    let Node::Action(a) = &g.root else { panic!() };
    // Bets 50 and 150 -> 50 and 100; all-in -> 100.
    assert_eq!(a.actions, vec![Action::Check, Action::Bet(50.0), Action::Bet(100.0)]);
    let Node::Action(b) = &a.children[2] else { panic!() };
    assert_eq!(b.actions, vec![Action::Check, Action::Bet(50.0), Action::Bet(100.0)].iter().copied().filter(|_| false).chain([Action::Fold, Action::Call]).collect::<Vec<_>>());
}
