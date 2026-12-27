//! The 3-way speed changes of results/3way_speed_2026-12-21 give the same bits as the code they replaced:
//! the kernels routed once per payoff table (`Ctx::routes`) against routing at every evaluation, and the one-walk
//! exploitability (`values_both`) against the two walks (`ev()`, then `best_response()`). Chip EV (`sweep_u`,
//! `two_way`) and ICM (`semi`, `folded_showdown`), a turn tree with chance nodes.

use serde_json::{json, Value};
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;

fn spot(equity: Value, board: &str) -> Value {
    json!({
        "board": board, "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 100, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s,98s,A3s"},
            {"name": "B", "stack": 60, "range": "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s,JTs"},
            {"name": "C", "stack": 140, "range": "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo"},
        ],
        "others": [40, 25],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "cap": 2,
        "equity": equity,
    })
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn games() -> Vec<(&'static str, Value)> {
    vec![
        ("chip EV turn", spot(json!({"model": "chip_ev"}), "Kc Qd 7h 4s")),
        ("ICM river", spot(json!({"model": "icm", "payouts": [50, 30, 20]}), "Kc Qd 7h 4s 2c")),
    ]
}

#[test]
fn routed_kernels_same_bits() {
    for (name, args) in games() {
        let p = parse(&args).unwrap();
        let mut a = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        let mut b = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        assert_eq!(a.ctx.routes.len(), a.ctx.payoffs.len() * 3, "{name}: every (payoff table, traverser) planned");
        // b routes at every evaluation, as before.
        b.ctx.routes.clear();
        for _ in 0..6 {
            a.iterate();
            b.iterate();
        }
        let (ea, ga) = a.exploitability();
        let (eb, gb) = b.exploitability();
        assert_eq!(bits(&ea), bits(&eb), "{name}: EVs");
        assert_eq!(bits(&ga), bits(&gb), "{name}: gains");
        for pl in 0..3 {
            assert_eq!(bits(&a.hand_evs(pl)), bits(&b.hand_evs(pl)), "{name}: player {pl}'s hand EVs");
        }
    }
}

#[test]
fn exploitability_one_walk_same_bits() {
    for (name, args) in games() {
        let p = parse(&args).unwrap();
        let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        for it in 0..8 {
            g.iterate();
            if it % 3 == 0 {
                let (e1, g1) = g.exploitability();
                let (e2, g2) = g.exploitability_two_walks();
                assert_eq!(bits(&e1), bits(&e2), "{name}: EVs after {} iterations", it + 1);
                assert_eq!(bits(&g1), bits(&g2), "{name}: gains after {} iterations", it + 1);
            }
        }
    }
}

#[test]
fn hand_evs_from_check_same_bits() {
    for (name, args) in games() {
        let p = parse(&args).unwrap();
        let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        for _ in 0..5 {
            g.iterate();
        }
        let (_, _, values) = g.exploitability_values();
        for (pl, v) in values.iter().enumerate().take(3) {
            assert_eq!(bits(&g.hand_evs_from(pl, v)), bits(&g.hand_evs(pl)), "{name}: player {pl}");
        }
    }
}
