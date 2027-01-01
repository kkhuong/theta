//! A 3-way solve whose payoffs stop being numbers ends with an error, never with a result: at the start and midway,
//! f32 and 16-bit, chip EV and ICM. Before 2026-12-21 the loop took the largest gain with `fold(0.0, f64::max)`,
//! which skips NaN: with every gain NaN it read 0 % and the target counted as met.

use serde_json::{json, Value};
use theta_api::postflop::multiway::parse;
use theta_postflop::convergence::GuardConfig;
use theta_postflop::multiway::run::{run, Plan};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;

fn spot(equity: Value) -> Value {
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ"},
            {"name": "B", "stack": 60, "range": "AA,KK,44,AK,KQ,KJ"},
            {"name": "C", "stack": 140, "range": "QQ,TT,22,AQ,KJ,QJ"},
        ],
        "others": [40, 25],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "cap": 2,
        "equity": equity,
    })
}

fn plan(iterations: u32) -> Plan {
    Plan {
        iterations,
        every: 5,
        // Met by any solve at its first check.
        target_pct: 1e9,
        stop_at_target: true,
        pot: 30.0,
        mccfr_samples: 0,
        unlock_at: vec![],
        guard: GuardConfig::for_last_iterate(false),
    }
}

/// Payoffs `which` (None: every table) become `bad`; the planned routes hold payoff cells, so they are worked out again.
fn poison(g: &mut Game, which: Option<usize>, bad: f32) {
    for (i, t) in g.ctx.payoffs.iter_mut().enumerate() {
        if which.is_none_or(|w| w == i) {
            t.fill(bad);
        }
    }
    let kind = g.ctx.kind;
    g.ctx.plan_routes(kind);
}

#[test]
fn values_that_are_not_numbers_end_the_solve_with_an_error() {
    for equity in [json!({"model": "chip_ev"}), json!({"model": "icm", "payouts": [50, 30, 20]})] {
        let p = parse(&spot(equity.clone())).unwrap();
        for packed in [false, true] {
            for before in [0, 7] {
                for bad in [f32::NAN, f32::INFINITY] {
                    let mut g = Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30, Some(packed)).unwrap();
                    assert_eq!(g.packed, packed);
                    let tables = g.ctx.payoffs.len();
                    for _ in 0..before {
                        g.iterate();
                    }
                    let what = format!("{equity}, 16-bit {packed}, {bad} after {before}");
                    // One table first (some lines broken), then all of them (every gain NaN: what read as 0 %).
                    for which in [Some(tables / 2), None] {
                        poison(&mut g, which, bad);
                        let done = g.iterations;
                        match run(&mut g, &plan(done + 5), &mut |_| {}) {
                            Err(e) => assert!(e.to_string().contains("broke down"), "{what}: {e}"),
                            Ok(o) => panic!("{what}, table {which:?}: a result with gains {:?}", o.gain),
                        }
                    }
                    // Also when no iteration is left to run.
                    let done = g.iterations;
                    assert!(run(&mut g, &plan(done), &mut |_| {}).is_err(), "{what}: no iteration left");
                }
            }
        }
    }
}

/// A NaN that gets into the stored regrets, not the payoffs: the check measures the average strategy, which is always a
/// proper one (a NaN regret counts as 0, a NaN sum as uniform), so the gain reported is that strategy's true gain.
#[test]
fn a_nan_in_the_stored_state_never_hides_a_gain() {
    use theta_postflop::multiway::tree::Node;
    let p = parse(&spot(json!({"model": "chip_ev"}))).unwrap();
    for packed in [false, true] {
        let mut g = Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30, Some(packed)).unwrap();
        for _ in 0..7 {
            g.iterate();
        }
        let Node::Action(a) = &mut g.root else { panic!() };
        a.update(|r, s| {
            r[0] = f32::NAN;
            s[1] = f32::NAN;
        });
        for _ in 0..20 {
            g.iterate();
        }
        let (ev, gain) = g.exploitability();
        assert!(ev.iter().chain(&gain).all(|x| x.is_finite()), "16-bit {packed}: {ev:?} {gain:?}");
        assert!((ev.iter().sum::<f64>() - 30.0).abs() < 1e-3, "16-bit {packed}: the EVs add up to the pot: {ev:?}");
        // The gain again on a brute-force evaluator, from the strategy as it is.
        g.ctx.kind = Kind::Brute;
        g.ctx.plan_routes(Kind::Brute);
        let (_, brute) = g.exploitability();
        for (x, y) in gain.iter().zip(&brute) {
            assert!((x - y).abs() < 1e-3, "16-bit {packed}: {gain:?} vs {brute:?}");
        }
    }
}
