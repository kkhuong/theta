use super::*;

/// Whether somebody may bet where a player's stack is in, but for the rounding of sums.
fn bets_over_an_all_in(n: &Node, stack: f64) -> bool {
    match n {
        Node::Action(a) => {
            let all_in = a.invested[0].max(a.invested[1]) > stack - 1e-6;
            all_in && a.actions.iter().any(|x| matches!(x, Action::Bet(_))) || a.children.iter().any(|c| bets_over_an_all_in(c, stack))
        }
        Node::Chance(c) => c.children().iter().take(1).any(|c| bets_over_an_all_in(c, stack)),
        _ => false,
    }
}

/// Stacks and pots in fractions of a chip: until 2026-12-26 one tree in five in cents had a bet a rounding below the stack, and an "all-in" over it.
#[test]
fn an_all_in_of_fractional_chips_is_the_last_bet() {
    let r = crate::range::Range::parse("AA").unwrap();
    for (step, unit) in [(0.01, 0.01), (0.125, 0.001), (1.0 / 7.0, 0.01), (1.0 / 3.0, 0.0001)] {
        for i in 1..40 {
            let (pot, stack) = (f64::from(i * 7 % 83 + 1) * step, f64::from(i * 37 % 401 + 1) * step);
            let mut cfg = TreeConfig { board: crate::cards::parse_board("Kh 9h 5d 2d").unwrap(), pot, eff_stack: stack, chip_unit: unit, ..Default::default() };
            for sizes in cfg.sizes.iter_mut().flatten() {
                *sizes = StreetSizes { bet: vec![33.0, 75.0], raise: vec![50.0], allin: true, ..Default::default() };
            }
            let g = crate::solver::Game::new(cfg, [&r, &r]).unwrap();
            assert!(!bets_over_an_all_in(&g.root, stack), "pot {pot}, stack {stack}, unit {unit}");
        }
    }
}
