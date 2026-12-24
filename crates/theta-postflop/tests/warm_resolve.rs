//! Head starts for re-solves (results/warm_resolve_2026-12-22, after GTOpen 1.62): `Game::restart_keeping` (a
//! lock changed: keep a share of the old average, the clock back) and `warm::carry` (an edited spot: the regrets of the
//! solve it replaces, matched by action, scaled by the pot, no sums, the clock at 20).

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::warm::{carry, EDIT_CLOCK};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn cfg(board: &str, pot: f64, stack: f64, bets: &[f64]) -> TreeConfig {
    let s = StreetSizes { bet: bets.to_vec(), raise: vec![60.0], reraise: vec![], donk: None, allin: true };
    TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, sizes: [[s.clone(), s.clone(), s.clone()], [s.clone(), s.clone(), s]], cap: 3, ..Default::default() }
}

fn build(c: &TreeConfig) -> Game {
    let r = [Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap()];
    Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap()
}

fn solve(g: &mut Game, pct: f64) -> u32 {
    let target = pct / 100.0 * g.cfg.pot;
    let mut it = 0;
    loop {
        for _ in 0..10 {
            g.iterate();
        }
        it += 10;
        if g.exploitability_fast().0 <= target || it >= 4000 {
            return it;
        }
    }
}

fn root(g: &Game) -> &theta_postflop::tree::ActionNode {
    match &g.root {
        Node::Action(a) => a,
        _ => panic!("root is a decision"),
    }
}

#[test]
fn restart_keeping_keeps_the_average_and_moves_the_clock() {
    let mut g = build(&cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0]));
    for _ in 0..100 {
        g.iterate();
    }
    let before = g.strategy_at("r:0").unwrap().1;
    let regrets = root(&g).regrets.to_vec();
    g.restart_keeping(20, 0.2);
    assert_eq!(g.iteration, 20);
    let after = g.strategy_at("r:0").unwrap().1;
    for (a, b) in before.iter().zip(&after) {
        assert!((a - b).abs() < 1e-6, "{a} -> {b}");
    }
    assert_eq!(root(&g).regrets.to_vec(), regrets, "the regrets stay");
    // The clock never moves forward.
    g.restart_keeping(50, 1.0);
    assert_eq!(g.iteration, 20);
}

#[test]
fn restart_keeping_after_a_lock_replaces_the_pending_restart() {
    let mut g = build(&cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[75.0]));
    for _ in 0..100 {
        g.iterate();
    }
    let (_, mut st) = g.strategy_at("r:0:c").unwrap();
    let n = st.len() / 3;
    for h in 0..n {
        let x = st[h] * 0.5;
        st[h] -= x;
        st[n + h] += x;
    }
    g.lock_strategy("r:0:c", &st, None).unwrap();
    g.restart_keeping(20, 0.2);
    g.iterate();
    // `settle` would have set the clock to 10 and cleared the sums: the clock went on from 20.
    assert_eq!(g.iteration, 21);
    let locked = g.strategy_at("r:0:c").unwrap().1;
    for (a, b) in st.iter().zip(&locked) {
        assert!((a - b).abs() < 1e-5, "the locked rows stay the lock: {a} vs {b}");
    }
}

#[test]
fn carry_into_the_same_tree_copies_the_regrets_only() {
    let c = cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0]);
    let mut old = build(&c);
    solve(&mut old, 1.0);
    let mut new = build(&c);
    let rep = carry(&mut old, &mut new, EDIT_CLOCK).unwrap();
    assert_eq!(rep.mapped, rep.decisions);
    assert_eq!(rep.actions_near + rep.actions_cold, 0);
    assert_eq!(new.iteration, EDIT_CLOCK);
    assert_eq!(root(&new).regrets.to_vec(), root(&old).regrets.to_vec());
    assert!(root(&new).strat_sum.iter().all(|&x| x == 0.0), "no strategy sums are carried");
}

#[test]
fn carry_shares_positive_regret_between_new_sizes_and_scales_by_the_pot() {
    // Old river: check, bet 50 %, all-in. New: the pot and stack doubled (the same depth), check, 33 / 66 %, all-in:
    // both sizes start from the 50 % bet and share its positive regret; every regret doubles with the pot.
    let mut old = build(&cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[50.0]));
    solve(&mut old, 1.0);
    let mut new = build(&cfg("Kh7d2c5s9h", 2000.0, 4000.0, &[33.0, 66.0]));
    let rep = carry(&mut old, &mut new, EDIT_CLOCK).unwrap();
    assert!(rep.actions_near > 0);
    let (o, w) = (root(&old), root(&new));
    assert_eq!((o.actions.len(), w.actions.len()), (3, 4));
    let n = old.t.hands[0].len();
    let row = |r: &[f32], i: usize| r[i * n..(i + 1) * n].to_vec();
    let (or, nr) = (o.regrets.to_vec(), w.regrets.to_vec());
    for h in 0..n {
        assert_eq!(nr[h], 2.0 * or[h], "check");
        assert_eq!(nr[3 * n + h], 2.0 * or[2 * n + h], "all-in");
        for i in [1, 2] {
            let x = or[n + h];
            let want = if x > 0.0 { x * 2.0 * 0.5 } else { x * 2.0 };
            assert_eq!(row(&nr, i)[h], want, "a new size shares the 50 % bet's positive regret");
        }
    }
}

#[test]
fn carry_refuses_another_spot_or_a_used_game() {
    let c = cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[50.0]);
    let mut old = build(&c);
    let mut fresh = build(&c);
    assert!(carry(&mut old, &mut fresh, EDIT_CLOCK).is_err(), "an unsolved old game");
    solve(&mut old, 2.0);
    let mut other_board = build(&cfg("Kh7d2c5s9c", 1000.0, 2000.0, &[50.0]));
    assert!(carry(&mut old, &mut other_board, EDIT_CLOCK).is_err());
    let r = [Range::parse("AA,KK,QQ").unwrap(), Range::parse(BTN_OPEN).unwrap()];
    let mut other_range = Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    assert!(carry(&mut old, &mut other_range, EDIT_CLOCK).is_err());
    let mut used = build(&c);
    used.iterate();
    assert!(carry(&mut old, &mut used, EDIT_CLOCK).is_err());
}

#[test]
fn a_head_started_edit_reaches_the_cold_answer() {
    // A turn, the stack 10 % deeper: the head-started and the cold re-solve both reach 0.2 % of the pot, measured on
    // the new tree, and their values agree within the sum of their exploitabilities.
    let target = 0.2;
    let mut old = build(&cfg("Kh7d2c5s", 1000.0, 2000.0, &[33.0, 75.0]));
    solve(&mut old, target);
    let c = cfg("Kh7d2c5s", 1000.0, 2200.0, &[33.0, 75.0]);
    let mut cold = build(&c);
    solve(&mut cold, target);
    let mut warm = build(&c);
    carry(&mut old, &mut warm, EDIT_CLOCK).unwrap();
    solve(&mut warm, target);
    let (ec, ew) = (cold.exploitability_fast().0, warm.exploitability_fast().0);
    assert!(ec <= target / 100.0 * 1000.0 && ew <= target / 100.0 * 1000.0);
    let (vc, vw) = (cold.ev_fast(), warm.ev_fast());
    for p in 0..2 {
        assert!((vc[p] - vw[p]).abs() <= 2.0 * (ec + ew), "player {p}: cold {} warm {}", vc[p], vw[p]);
    }
}

#[test]
fn edit_refusal_follows_the_measured_cases() {
    use theta_postflop::warm::edit_refusal;
    let c = cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[50.0]);
    let mut old = build(&c);
    assert!(edit_refusal(&old, &build(&c)).is_some(), "unsolved");
    solve(&mut old, 2.0);
    assert!(old.iteration >= EDIT_CLOCK);
    // A size edit and a 10 % stack edit are near.
    assert_eq!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9h", 1000.0, 2000.0, &[33.0, 75.0]))), None);
    assert_eq!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9h", 1000.0, 2200.0, &[50.0]))), None);
    // Any averaging weight on either side (a turn's default is t^4); another kernel is refused.
    use theta_postflop::kernel::{CfrVariant, KernelOptions, Pruning};
    let with = |variant, prune| {
        let mut g = build(&c);
        g.set_kernel_options(KernelOptions { variant, prune, last_iterate: false });
        g
    };
    for v in [CfrVariant::Dcfr, CfrVariant::DcfrG3, CfrVariant::DcfrG4] {
        assert_eq!(edit_refusal(&old, &with(v, None)), None, "{}", v.name());
        assert!(edit_refusal(&old, &with(v, Some(Pruning::default()))).is_some(), "{} pruned", v.name());
    }
    for v in [CfrVariant::DcfrPf, CfrVariant::DcfrPlus, CfrVariant::Linear] {
        assert!(edit_refusal(&old, &with(v, None)).is_some(), "{}", v.name());
    }
    // Stack-to-pot ratio: at most twice and at least two thirds of the old one.
    assert_eq!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9h", 1000.0, 4000.0, &[50.0]))), None);
    assert!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9h", 1000.0, 4100.0, &[50.0]))).is_some());
    assert!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9h", 1000.0, 1300.0, &[50.0]))).is_some());
    // Another board, other ranges.
    assert!(edit_refusal(&old, &build(&cfg("Kh7d2c5s9c", 1000.0, 2000.0, &[50.0]))).is_some());
    let r = [Range::parse("AA,KK,QQ").unwrap(), Range::parse(BTN_OPEN).unwrap()];
    let other = Game::with_options(c.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap();
    assert!(edit_refusal(&old, &other).is_some());
    // Bunching: only the marginal method with the same folded players on both.
    {
        use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod};
        let folds = |depth: f64| -> Vec<Range> { default_folded("8max", &["BTN", "BB"], depth).unwrap().0.into_iter().skip(3).map(|f| f.1).collect() };
        let bunched = |depth: f64, m: BunchingMethod| {
            let mut g = build(&c);
            g.set_bunching(&Bunching::new(&folds(depth), &c.board, m).unwrap()).unwrap();
            g
        };
        let mut old = bunched(20.0, BunchingMethod::Marginal);
        solve(&mut old, 2.0);
        assert_eq!(edit_refusal(&old, &bunched(20.0, BunchingMethod::Marginal)), None);
        for new in [build(&c), bunched(100.0, BunchingMethod::Marginal), bunched(20.0, BunchingMethod::Separable)] {
            assert!(edit_refusal(&old, &new).is_some());
        }
    }
    // Chips against payoffs.
    let mut icm = build(&c);
    icm.set_icm([2000.0, 2000.0], &[3000.0, 1500.0], &[50.0, 30.0, 20.0]).unwrap();
    assert!(edit_refusal(&old, &icm).is_some());
    // A nodelocked old game answers another game.
    let (_, st) = old.strategy_at("r:0:c").unwrap();
    old.lock_strategy("r:0:c", &st, None).unwrap();
    assert!(edit_refusal(&old, &build(&c)).is_some());
}
