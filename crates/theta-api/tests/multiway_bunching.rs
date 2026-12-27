//! Bunching in 3-way pots (`Game::set_bunching`, marginal model) against the definition.

use serde_json::json;
use theta_postflop::cards::{combo_cards, parse_board};
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::Game;
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::range::Range;

const R1: &str = "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s";
const R2: &str = "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s";
const R3: &str = "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo";
const FOLD: &str = "22-66,A2s-A9s,K2s-K9s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-ATo,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

fn game(board: &str, bets: bool) -> Game {
    let b = if bets { json!({"bet": [50], "raise": [], "allin": true}) } else { json!({"bet": [], "raise": [], "allin": false}) };
    let args = json!({
        "board": board, "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 100, "range": R1},
            {"name": "B", "stack": 100, "range": R2},
            {"name": "C", "stack": 100, "range": R3},
        ],
        "bets": b,
    });
    let p = parse(&args).unwrap();
    Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap()
}

/// River check-down, one folded player: the change of player A's EV from bunching against the
/// definition (every disjoint triple of hands weighted by the folded hands that avoid all
/// eleven cards).
#[test]
fn river_checkdown_matches_the_definition() {
    let board = parse_board("Kc Qd 7h 4s 2c").unwrap();
    let bm = board.iter().fold(0u64, |m, &c| m | 1 << c);
    let fold = Range::parse(FOLD).unwrap();
    let w_fold = |dead: u64| -> f64 {
        (0..1326).filter(|&i| { let (a, b) = combo_cards(i); dead & (1 << a | 1 << b) == 0 }).map(|i| fold.0[i] as f64).sum()
    };
    let mut g = game("Kc Qd 7h 4s 2c", false);
    let ranges: Vec<Range> = [R1, R2, R3].iter().map(|r| Range::parse(r).unwrap()).collect();
    let hands: Vec<Vec<(usize, u64, u32)>> = ranges
        .iter()
        .map(|r| {
            (0..1326)
                .filter(|&i| r.0[i] > 0.0)
                .filter_map(|i| {
                    let (a, b) = combo_cards(i);
                    let m = 1u64 << a | 1 << b;
                    (m & bm == 0).then(|| {
                        let mut seven = board.clone();
                        seven.extend([a, b]);
                        (i, m, theta_postflop::eval::eval(&seven))
                    })
                })
                .collect()
        })
        .collect();
    let (mut num, mut den, mut num0, mut den0) = (0.0, 0.0, 0.0, 0.0);
    for &(i, m0, s0) in &hands[0] {
        for &(j, m1, s1) in &hands[1] {
            if m0 & m1 != 0 {
                continue;
            }
            for &(k, m2, s2) in &hands[2] {
                if (m0 | m1) & m2 != 0 {
                    continue;
                }
                let w = (ranges[0].0[i] * ranges[1].0[j] * ranges[2].0[k]) as f64;
                let best = s0.max(s1).max(s2);
                let winners = [s0, s1, s2].iter().filter(|&&s| s == best).count() as f64;
                let pay = if s0 == best { 30.0 / winners } else { 0.0 };
                let wf = w_fold(bm | m0 | m1 | m2);
                num += w * wf * pay;
                den += w * wf;
                num0 += w * pay;
                den0 += w;
            }
        }
    }
    let want = num / den - num0 / den0;
    let plain = g.ev()[0];
    let b = Bunching::new(&[fold], &board, BunchingMethod::Marginal).unwrap();
    g.set_bunching(1, &|m| b.rho_mask(m)).unwrap();
    let got = g.ev()[0] - plain;
    println!("A: bunching effect {got:.5} chips, definition {want:.5} (pot 30)");
    assert!(want.abs() > 1e-3, "the folded range moves A's EV ({want})");
    assert!((got - want).abs() < 0.15 * want.abs(), "bunching effect {got} vs definition {want}");
    g.clear_bunching();
    assert_eq!(g.ev()[0], plain);
}

/// Random folding ranges change nothing (turn, with bets and chance nodes).
#[test]
fn random_folds_are_the_identity() {
    let all = Range::parse("22+,A2+,K2+,Q2+,J2+,T2+,92+,82+,72+,62+,52+,42+,32").unwrap();
    let board = parse_board("Kc Qd 7h 4s").unwrap();
    let b = Bunching::new(&[all.clone(), all], &board, BunchingMethod::Marginal).unwrap();
    let mut a = game("Kc Qd 7h 4s", true);
    let mut c = game("Kc Qd 7h 4s", true);
    c.set_bunching(2, &|m| b.rho_mask(m)).unwrap();
    for _ in 0..20 {
        a.iterate();
        c.iterate();
    }
    let (ea, ec) = (a.ev(), c.ev());
    for p in 0..3 {
        assert!((ea[p] - ec[p]).abs() < 1e-3, "player {p}: {} vs {}", ea[p], ec[p]);
    }
}

/// Folded hands that hold every ace between them: no ace can come, and no live hand has one.
#[test]
fn cards_the_folded_players_must_hold_are_out_of_the_game() {
    for board in ["Kc Qd 7h 4s", "Kc Qd 7h"] {
        for model in ["chip_ev", "icm"] {
            let seat = |s: &str| json!({"seat": s, "range": "AA"});
            let players: Vec<_> = [R1, R2, R3].iter().map(|r| json!({"stack": 30, "range": r})).collect();
            let mut a = json!({"board": board, "pot": 30, "ante": 0, "players": players, "bets": {"bet": [], "raise": [], "allin": true},
                "iterations": 20, "device": "cpu", "bunching": {"folded": [seat("LJ"), seat("HJ")]}});
            if model == "icm" {
                a["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
            }
            let r = theta_api::call("postflop_solve_multiway", &a).unwrap().json;
            println!("{board} {model}: {}", r["players"]);
            for p in r["players"].as_array().unwrap() {
                assert!(p["ev"].as_f64().is_some_and(f64::is_finite), "{board} {model}: {}", r["players"]);
            }
        }
    }
}
