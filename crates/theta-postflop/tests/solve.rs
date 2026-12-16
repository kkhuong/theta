use theta_postflop::range::Range;
use theta_postflop::solver::average;
use theta_postflop::tree::{find, Action, Node, TreeConfig};
use theta_postflop::{cards::parse_board, Game};

fn strat(g: &Game, path: &str) -> (Vec<Action>, Vec<(String, Vec<f32>)>) {
    let Node::Action(a) = find(&g.root, path).unwrap() else {
        panic!("{path} is not a decision")
    };
    let hands = &g.t.hands[a.player];
    let n = hands.len();
    let avg = average(&a.strat_sum, a.actions.len(), n);
    let rows = hands
        .iter()
        .enumerate()
        .map(|(h, &c)| {
            (
                theta_postflop::cards::combo_str(c),
                (0..a.actions.len()).map(|i| avg[i * n + h]).collect(),
            )
        })
        .collect();
    (a.actions.to_vec(), rows)
}

/// Polar OOP (3 combos of the nuts, 4 of air) vs a pure bluff-catcher, one pot-size bet.
/// Theory: OOP bets all nuts and 1.5 combos of air (air = 1/3 of the bets); IP calls 50%.
#[test]
fn river_clairvoyance() {
    let mut cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    let oop = Range::parse("KK,65s").unwrap();
    let ip = Range::parse("QQ").unwrap();
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    for _ in 0..3000 {
        g.iterate();
    }
    let (ex, _) = g.exploitability();
    assert!(ex < 0.1, "exploitability {ex}");

    let (acts, rows) = strat(&g, "r:0");
    let bet = acts
        .iter()
        .position(|a| matches!(a, Action::Bet(_)))
        .unwrap();
    let kk: f32 = rows
        .iter()
        .filter(|r| r.0.starts_with('K'))
        .map(|r| r.1[bet])
        .sum::<f32>()
        / 3.0;
    let air: f32 = rows
        .iter()
        .filter(|r| r.0.starts_with('6'))
        .map(|r| r.1[bet])
        .sum::<f32>()
        / 4.0;
    assert!(kk > 0.98, "KK bets {kk}");
    assert!((air - 0.375).abs() < 0.03, "air bets {air}");

    let (acts, rows) = strat(&g, "r:0:b100");
    let call = acts.iter().position(|a| *a == Action::Call).unwrap();
    let qq: f32 = rows.iter().map(|r| r.1[call]).sum::<f32>() / rows.len() as f32;
    assert!((qq - 0.5).abs() < 0.03, "QQ calls {qq}");

    // Theory: KK earns pot + half a bet (150), air earns 0, so OOP's value is 3 * 150 / 7.
    let ev = g.ev();
    assert!((ev[0] - 450.0 / 7.0).abs() < 0.05, "OOP EV {}", ev[0]);
    assert!((ev[0] + ev[1] - 100.0).abs() < 1e-4);
}

/// A turn spot with a real chance node: exploitability must fall as iterations grow.
#[test]
fn turn_converges() {
    let mut cfg = TreeConfig {
        board: parse_board("Ah 9d 5c 2s").unwrap(),
        pot: 60.0,
        eff_stack: 120.0,
        ..Default::default()
    };
    for p in 0..2 {
        for st in 1..3 {
            cfg.sizes[p][st].bet = vec![66.0];
            cfg.sizes[p][st].raise = vec![100.0];
        }
    }
    let oop = Range::parse("A9s,99,55,AT,KQs,JTs,76s,QQ").unwrap();
    let ip = Range::parse("AK,AQ,TT,88,KJs,43s,65s").unwrap();
    let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
    let mut last = f64::INFINITY;
    for k in [20, 100, 300] {
        while g.iteration < k {
            g.iterate();
        }
        let (ex, _) = g.exploitability();
        assert!(ex < last, "{k}: {ex} !< {last}");
        last = ex;
    }
    assert!(last / 60.0 < 0.005, "exploitability {last} ≥ 0.5% pot");
    let ev = g.ev();
    assert!((ev[0] + ev[1] - 60.0).abs() < 1e-4);
}
