//! Dead-card rivers are on by default (2026-12-23) and `THETA_DEAD_RIVERS=0` turns them off. One test in its own
//! process, because it sets the environment variable.

use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

/// Identity mirrors (dead-card rivers merged) over the tree.
fn identity_mirrors(n: &Node) -> usize {
    match n {
        Node::Action(a) => a.children.iter().map(identity_mirrors).sum(),
        Node::Chance(c) => {
            c.mirrors
                .iter()
                .filter(|m| m.pair == theta_postflop::tree::IDENTITY_PAIR)
                .count()
                + c.children().iter().map(identity_mirrors).sum::<usize>()
        }
        _ => 0,
    }
}

fn game() -> Game {
    let none = StreetSizes::default();
    let s = StreetSizes {
        bet: vec![66.0],
        raise: vec![],
        allin: true,
        ..Default::default()
    };
    let cfg = TreeConfig {
        board: theta_postflop::cards::parse_board("Ks7d2c4h").unwrap(),
        pot: 4400.0,
        eff_stack: 3000.0,
        cap: 2,
        sizes: [[none.clone(), s.clone(), s.clone()], [none, s.clone(), s]],
        ..Default::default()
    };
    // A narrow 4-bet pot: no hand holds a 3, 6, 8, 9, T or J.
    let r = [
        Range::parse("QQ+,AKs,AKo,A5s").unwrap(),
        Range::parse("QQ+,AKs,AKo").unwrap(),
    ];
    Game::with_options(cfg, [&r[0], &r[1]], BuildOptions::default()).unwrap()
}

#[test]
fn dead_rivers_are_on_by_default_and_the_environment_turns_them_off() {
    std::env::remove_var("THETA_DEAD_RIVERS");
    assert!(identity_mirrors(&game().root) > 0, "on by default");
    std::env::set_var("THETA_DEAD_RIVERS", "0");
    assert_eq!(
        identity_mirrors(&game().root),
        0,
        "THETA_DEAD_RIVERS=0 turns it off"
    );
    std::env::set_var("THETA_DEAD_RIVERS", "1");
    assert!(
        identity_mirrors(&game().root) > 0,
        "THETA_DEAD_RIVERS=1 is still on"
    );
    std::env::remove_var("THETA_DEAD_RIVERS");
}
