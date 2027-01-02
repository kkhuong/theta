//! 3-player MCCFR (external sampling): what it averages and the numbers it draws. A river, chip EV, no ante (the pot is
//! dead money at the root), every player 1000 chips behind, a 50 % bet.

use theta_runtime::error::Error;
use std::sync::Arc;
use theta_postflop::cards::parse_board;
use theta_postflop::convergence::GuardConfig;
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use theta_postflop::multiway::run::{run, Plan};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::Game;
use theta_postflop::multiway::tree::{Caps, Lock, Node, TreeConfig};
use theta_postflop::tree::StreetSizes;
use theta_postflop::range::Range;

struct Chips;
impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        Ok(end.stacks.iter().map(|&s| s as f64).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

fn game() -> Game {
    let menu = StreetSizes {
        bet: vec![50.0],
        raise: vec![],
        allin: false,
        ..Default::default()
    };
    let cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100,
        stacks: vec![1000; 3],
        menus: vec![[menu.clone(), menu.clone(), menu]; 3],
        cap: 1,
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: Caps::default(),
        round_to: 1,
        chip: theta_postflop::multiway::tree::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [false; 6],
    };
    let ranges: Vec<Vec<f32>> = ["AA,KK,QJs", "QQ,JJ,T9s", "AK,KQ,65s"]
        .iter()
        .map(|r| Range::parse(r).unwrap().0)
        .collect();
    let pay = PayoffModel {
        value: Arc::new(Chips),
        seat: vec![0, 1, 2],
        behind: vec![1000; 3],
        pot: 100,
        before: Default::default(),
        rake: None,
        baseline: vec![1000.0; 3],
    };
    Game::new(cfg, &ranges, &pay, Kind::General, 1 << 30).unwrap()
}

/// Lock `line` (player `p`) to `freqs` (per action) for every hand.
fn lock(g: &mut Game, line: &str, p: usize, freqs: &[f32]) {
    let strategy: Vec<Vec<f32>> = freqs.iter().map(|&f| vec![f; 1326]).collect();
    g.lock(line, p, &strategy, &[true; 1326]).unwrap();
}

/// Player 1's average at the decision after player 0 checks: what share of its strategy sums is the check. Player 1
/// checks in the first half of the run and bets in the second (both locked, equally long); player 0 checks 1 % of the
/// time in the first half and 99 % in the second. The average weighs each iteration by player 1's own reach (1 on both
/// halves): half check, half bet. Until 2026-12-22 it was weighted by player 0's sampled reach as well (on the
/// traversals of player 2, who acts after player 1): about a third.
#[test]
fn the_average_is_weighted_by_the_players_own_reach() {
    let mut g = game();
    let Node::Action(root) = &g.root else {
        panic!("player 0 acts first")
    };
    let check = root.actions[0].token(theta_postflop::multiway::tree::UNIT);
    assert_eq!(check, "x");
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    lock(&mut g, "", 0, &[0.01, 0.99]);
    lock(&mut g, "x", 1, &[1.0, 0.0]);
    g.mccfr(20_000, &mut rng).unwrap();
    lock(&mut g, "", 0, &[0.99, 0.01]);
    lock(&mut g, "x", 1, &[0.0, 1.0]);
    g.mccfr(20_000, &mut rng).unwrap();
    let Node::Action(root) = &g.root else {
        unreachable!()
    };
    let Node::Action(a) = &root.children[0] else {
        panic!("player 1 acts after the check")
    };
    assert_eq!(a.player, 1);
    let nh = a.strat_sum.len() / 2;
    let checks: f64 = a.strat_sum[..nh].iter().map(|&x| x as f64).sum();
    let bets: f64 = a.strat_sum[nh..].iter().map(|&x| x as f64).sum();
    let share = checks / (checks + bets);
    assert!(
        (share - 0.5).abs() < 0.05,
        "player 1's average checks {share:.3} (own reach weighting: 0.5)"
    );
}

/// Every decision locked to an even strategy, so what a run adds to the strategy sums depends only on the numbers it
/// draws. A second run on the same game (after a save is loaded, or the next call) draws new ones. Until 2026-12-22
/// every run started the generator from the same seed, so the second run dealt the first one's hands again and added
/// exactly the same sums.
#[test]
fn a_later_run_draws_new_numbers() {
    fn even(n: &mut Node, hands: &[Vec<u16>]) {
        match n {
            Node::Action(a) => {
                let (na, nh) = (a.actions.len(), hands[a.player].len());
                a.lock = Some(Box::new(Lock {
                    mask: vec![true; nh],
                    strategy: vec![1.0 / na as f32; na * nh],
                }));
                for c in a.children.iter_mut() {
                    even(c, hands);
                }
            }
            Node::Chance(c) => c.children.iter_mut().for_each(|c| even(c, hands)),
            Node::Terminal(_) => {}
        }
    }
    let mut g = game();
    let hands = g.ctx.hands.clone();
    even(&mut g.root, &hands);
    g.algorithm = CfrVariant::Mccfr;
    let plan = |iterations| Plan {
        iterations,
        every: 1,
        target_pct: 0.0,
        stop_at_target: false,
        pot: 100.0,
        mccfr_samples: 200,
        unlock_at: vec![],
        guard: GuardConfig::for_last_iterate(false),
    };
    let sums = |g: &Game| {
        let Node::Action(a) = &g.root else {
            unreachable!()
        };
        let Node::Action(b) = &a.children[0] else {
            unreachable!()
        };
        b.strat_sum.to_vec()
    };
    run(&mut g, &plan(1), &mut |_| {}).unwrap();
    let first = sums(&g);
    run(&mut g, &plan(2), &mut |_| {}).unwrap();
    let second: Vec<f32> = sums(&g).iter().zip(&first).map(|(b, a)| b - a).collect();
    assert!(
        first.iter().any(|&x| x > 0.0),
        "the first run adds to the sums"
    );
    assert_ne!(
        first, second,
        "the second run added the first one's sums again (the same deals)"
    );
}
