//! The traverser's decisions below an action the opponent no longer takes still learn (results/b200_stall_2026-12-23).
//!
//! CFR's average strategy is weighted by the player's own reach only. The walks used to return at any node the
//! opponent did not reach, so a player's decisions below an opponent action played by no hand got nothing added to
//! their strategy sums: after a restart of the averages (a nodelock set mid-solve), their average strategy stayed
//! uniform (a third each to fold, call and raise against the bet), and in a free solve it went stale wherever regret
//! matching took an action to exactly 0. The other player's best response steered there, and the 3-bet pot T84r with
//! b80 and b200 stalled at about 7 % of the pot.
//!
//! The toy: a turn, pot 100, 150 behind, 75 % and all-in on the turn and river, cap 2. 50 iterations free, then IP's
//! turn decision after a check is nodelocked to check every hand (IP stops betting 75 %), and 30 iterations more.
//! OOP's river decisions after calling that bet have its own reach (it checked and called before the lock) and no
//! opponent reach (the river deal below the bet is a node the walk used to return at), so their regrets stay as
//! they were (no counterfactual value) and their average must equal their current strategy, the regret match.
//! No ante (the pot is dead money).

use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::solver::{regret_match, BuildOptions};
use theta_postflop::tree::Node;
use theta_postflop::{Game, TreeConfig};

fn toy() -> Game {
    let mut cfg = TreeConfig {
        board: parse_board("Kh 7h 2h 5d").unwrap(),
        pot: 100.0,
        eff_stack: 150.0,
        cap: 2,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![75.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,Ah3h,Qh4h").unwrap();
    Game::with_options(
        cfg,
        [&r, &r],
        BuildOptions {
            compressed: false,
            isomorphic: false,
        },
    )
    .unwrap()
}

/// How the iterations are run: the fast kernel or a kernel variant's walk.
#[derive(Clone, Copy, Debug)]
enum How {
    Fast,
    Variant(CfrVariant),
}

fn step(g: &mut Game, how: How) {
    match how {
        How::Fast | How::Variant(_) => g.iterate(),
    }
}

/// OOP's first river decision (the Qs) after calling IP's 75 % turn bet, after the nodelock: (average, current)
/// strategies, action-major, the actions, and OOP's hands that reach the node with at least 1 % of their weight
/// under the average strategies before the lock and after it (`live`).
fn facing_bet(how: How) -> (Vec<f32>, Vec<f32>, usize, Vec<usize>, usize) {
    let mut g = toy();
    if let How::Variant(v) = how {
        g.set_kernel_options(KernelOptions {
            variant: v,
            prune: None,
            last_iterate: false,
        });
    }
    assert_eq!(g.children_at("r:0:c").unwrap(), ["c", "b75", "b150"]);
    for _ in 0..50 {
        step(&mut g, how);
    }
    const AT: &str = "r:0:c:b75:c:Qs";
    let before = g.walk_path(AT).unwrap().reach[0].clone();
    let n_ip = g.t.hands[1].len();
    let mut st = vec![0.0f32; 3 * n_ip];
    st[..n_ip].fill(1.0);
    g.lock_strategy("r:0:c", &st, Some(&vec![true; n_ip]))
        .unwrap();
    for _ in 0..30 {
        step(&mut g, how);
    }
    let (p, avg) = g.strategy_at(AT).unwrap();
    assert_eq!(p, 0);
    let n = g.t.hands[0].len();
    // Reached before the lock (a learned answer) and after it (strategy sums added since the restart).
    let after = g.walk_path(AT).unwrap().reach[0].clone();
    let live: Vec<usize> = (0..n)
        .filter(|&h| before[h].min(after[h]) >= 0.01 * g.t.weights[0][h])
        .collect();
    let Node::Action(a) = g.walk_path(AT).unwrap().node else {
        panic!("not a decision")
    };
    let na = a.actions.len();
    let cur = regret_match(&a.regrets, na, n);
    (avg, cur, n, live, na)
}

#[test]
fn decisions_below_an_untaken_opponent_action_keep_averaging() {
    // The f64 reference walk plays no nodelock rows (it is checked against the fast walk on a free solve below).
    for how in [
        How::Fast,
        How::Variant(CfrVariant::DcfrPlus),
        How::Variant(CfrVariant::Linear),
    ] {
        let (avg, cur, n, live, na) = facing_bet(how);
        assert!(
            live.len() >= 10,
            "{how:?}: OOP should reach the river after calling with much of its range ({} hands)",
            live.len()
        );
        // Not uniform: OOP had learned an answer to the bet before IP stopped betting.
        let uniform = live
            .iter()
            .all(|&h| (0..na).all(|i| (cur[i * n + h] - 1.0 / na as f32).abs() < 1e-3));
        assert!(
            !uniform,
            "{how:?}: the current river strategy should be learned"
        );
        let worst = live
            .iter()
            .flat_map(|&h| (0..na).map(move |i| i * n + h))
            .map(|e| (avg[e] - cur[e]).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-4, "{how:?}: average river strategy below the untaken bet is {worst} away from the current one (stale or uniform)");
    }
}

/// The fast walk and the f64 reference walk, both with the rule above, solve the free toy alike (regret matching
/// takes actions to exactly 0 there, so decisions lose their opponent reach on the way): the same exploitability and
/// EVs to 0.2 % of the pot after 200 iterations. (Single average strategies at nodes either walk barely reaches
/// differ by f32 against f64 rounding, so they are not compared.)
#[test]
fn fast_walk_matches_the_reference_walk() {
    let (mut a, mut b) = (toy(), toy());
    for _ in 0..200 {
        a.iterate();
        b.iterate_reference();
    }
    let pot = a.cfg.pot;
    let (ea, eb) = (a.exploitability().0, b.exploitability().0);
    assert!(
        ea < 0.01 * pot && eb < 0.01 * pot,
        "exploitability fast {ea}, reference {eb}"
    );
    assert!(
        (ea - eb).abs() < 0.002 * pot,
        "exploitability fast {ea}, reference {eb}"
    );
    let (va, vb) = (a.ev(), b.ev());
    for p in 0..2 {
        assert!(
            (va[p] - vb[p]).abs() < 0.002 * pot,
            "EV fast {va:?}, reference {vb:?}"
        );
    }
}
