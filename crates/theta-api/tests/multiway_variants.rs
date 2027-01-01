//! Experiment E2 / E3 options (results/experiments_2026-12-14.md): the CFR variants dcfr+,
//! sapcfr+, apcfr+, apdcfr+ and low-memory (last-iterate) solving agree with DCFR at
//! convergence; low memory keeps no strategy sums.

use serde_json::json;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::method::CfrVariant;
use theta_postflop::multiway::solver::Game;

fn heads_up() -> Game {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0,
        "players": [{"name": "OOP", "stack": 100, "range": "KK,QQ,AK,AQ,KJs,65s,54s,A5s,QJs"},
                    {"name": "IP", "stack": 100, "range": "AA,KQ,QJ,JT,T9s,77"}],
        "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 3,
    });
    let p = parse(&args).unwrap();
    Game::new_with(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30, Some(false)).unwrap()
}

fn solve(alg: CfrVariant, low_memory: bool, iters: u32) -> (Vec<f64>, Vec<f64>, usize) {
    let mut g = heads_up();
    g.algorithm = alg;
    if low_memory {
        g.set_last_iterate();
    }
    let bytes = storage(&g.root);
    for _ in 0..iters {
        g.iterate();
    }
    let (ev, gain) = g.exploitability();
    (ev, gain, bytes)
}

fn storage(n: &theta_postflop::multiway::tree::Node) -> usize {
    use theta_postflop::multiway::tree::Node;
    match n {
        Node::Action(a) => 4 * (a.regrets.len() + a.strat_sum.len()) + a.children.iter().map(storage).sum::<usize>(),
        Node::Chance(c) => c.children.iter().map(storage).sum(),
        Node::Terminal(_) => 0,
    }
}

#[test]
fn new_algorithms_agree_with_dcfr() {
    let (ev, gain, _) = solve(CfrVariant::Dcfr, false, 1500);
    assert!(gain.iter().all(|&g| g < 0.3), "{gain:?}");
    for alg in [CfrVariant::DcfrPlus, CfrVariant::SapcfrPlus, CfrVariant::ApcfrPlus, CfrVariant::ApdcfrPlus] {
        let (e, g, _) = solve(alg, false, 1500);
        assert!(g.iter().all(|&x| x < 0.5), "{alg:?}: {g:?}");
        assert!((e[0] - ev[0]).abs() < 0.5 && (e[1] - ev[1]).abs() < 0.5, "{alg:?}: {e:?} vs {ev:?}");
    }
}

#[test]
fn low_memory_keeps_no_sums_and_agrees() {
    let (ev, _, full) = solve(CfrVariant::Dcfr, false, 1500);
    for alg in [CfrVariant::DcfrPlus, CfrVariant::Dcfr] {
        let (e, g, bytes) = solve(alg, true, 1500);
        assert_eq!(2 * bytes, full);
        assert!(g.iter().all(|&x| x < 0.5), "{alg:?}: {g:?}");
        assert!((e[0] - ev[0]).abs() < 0.5 && (e[1] - ev[1]).abs() < 0.5, "{alg:?}: {e:?} vs {ev:?}");
    }
}

#[test]
fn names_parse() {
    let low = |algorithm: &str| theta_api::call("postflop_solve_multiway", &json!({"board": "Kh7d2c5s9h", "pot": 5, "ante": 0, "iterations": 1, "algorithm": algorithm, "players": [{"stack": 20, "range": "QQ"}, {"stack": 20, "range": "AA"}]}));
    low("DCFR_PLUS").unwrap();
    // (Rules of the engine for two players: known words, and no rules here.)
    for word in ["ireg-prm+", "pdcfr+", "nope"] {
        let error = low(word).unwrap_err();
        assert!(error.contains("dcfr, dcfr-g3, dcfr-g4, cfr+, dcfr+, vanilla, mccfr; research methods"), "{word}: {error}");
    }
}

/// `low_memory` through the JSON entry point, on the default 16-bit storage too.
#[test]
fn low_memory_json_on_16_bit_storage() {
    let run = |low: bool| {
        let args = json!({
            "board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0,
            "players": [{"name": "OOP", "stack": 100, "range": "KK,QQ,AK,AQ,KJs,65s,54s,A5s,QJs"},
                        {"name": "IP", "stack": 100, "range": "AA,KQ,QJ,JT,T9s,77"}],
            "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 3,
            "iterations": 1500, "check_every": 1500, "low_memory": low, "threads": 2,
        });
        theta_api::postflop::multiway::solve(args).unwrap()
    };
    let (a, b) = (run(false), run(true));
    let ev = |v: &serde_json::Value, p: usize| v["players"][p]["ev"].as_f64().unwrap();
    for p in 0..2 {
        assert!((ev(&a, p) - ev(&b, p)).abs() < 0.5, "{} vs {}", ev(&a, p), ev(&b, p));
    }
    let gain = |v: &serde_json::Value| v["convergence"].as_array().unwrap().last().unwrap()["max_gain"].as_f64().unwrap();
    assert!(gain(&b) < 0.5, "{}", gain(&b));
}
