//! Combinations of options found by the 2026-12-21 audit (results/postflop_audit_2026-12-21) where the answer is
//! not that of the full tree or of the file. Each is the smallest case.

mod common;

use theta_postflop::cards::{parse_board, parse_card};
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::range::Range;
use theta_postflop::save;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, RunoutRule, RunoutSizes, StreetSizes, TreeConfig};
use theta_postflop::Game;

fn sizes(bet: &[f64]) -> StreetSizes {
    StreetSizes { bet: bet.to_vec(), raise: vec![], reraise: vec![], donk: None, allin: false }
}

fn cfg(board: &str) -> TreeConfig {
    let mut c = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 200.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            c.sizes[p][st] = sizes(&[50.0]);
        }
    }
    c
}

const OOP: &str = "AA,KK,AK,AQ,QJ,T9s,76s";
const IP: &str = "QQ,JJ,AK,KQ,JT,98s,55";

fn game(c: TreeConfig, iso: bool) -> Game {
    let (a, b) = (Range::parse(OOP).unwrap(), Range::parse(IP).unwrap());
    Game::with_options(c, [&a, &b], BuildOptions { compressed: false, isomorphic: iso }).unwrap()
}

/// S1: an SPR rule before a rule for one card. The river after check, check has SPR 2, outside the first rule's
/// range, so the 9h gets the second rule's menu (b150) and the 9c, its suit twin, the plain one.
#[test]
#[ignore = "wrong on main (S1), fix not merged"]
fn an_spr_rule_before_a_card_rule_keeps_the_card_rule() {
    let mut c = cfg("Ks7s2d5s");
    c.runout = RunoutSizes {
        rules: vec![
            RunoutRule { street: 2, spr: Some((0.0, 0.5)), cards: vec![], line: None, sizes: [Some(sizes(&[33.0])), None] },
            RunoutRule { street: 2, spr: None, cards: vec![parse_card("9h")], line: None, sizes: [Some(sizes(&[150.0])), None] },
        ],
    };
    let (full, reduced) = (game(c.clone(), false), game(c, true));
    for card in ["9h", "9c"] {
        let path = format!("r:0:c:c:{card}");
        assert_eq!(reduced.children_at(&path).unwrap(), full.children_at(&path).unwrap(), "{card}: the reduced tree's menu");
    }
}

/// S2: a nodelock on a river that separates AhKx from AcKx. The nodelock is below the turn, whose left-out hearts are
/// read through clubs, so the turn plays as if both suits had been nodelocked.
#[test]
#[ignore = "wrong on main (S2), fix not merged"]
fn a_river_nodelock_that_tells_suits_apart_builds_the_full_tree() {
    let run = |iso: bool| {
        let mut g = game(cfg("Ks7s2d5s"), iso);
        let path = "r:0:c:c:9s";
        let (p, st) = g.strategy_at(path).unwrap();
        let n = g.t.hands[p].len();
        // Hands with a heart always bet, every other hand always checks.
        let mut row = vec![0.0f32; st.len()];
        for (h, &(a, b)) in g.t.hands[p].iter().enumerate() {
            let heart = a % 4 == 2 || b % 4 == 2;
            row[if heart { n + h } else { h }] = 1.0;
        }
        g.lock_strategy(path, &row, None).unwrap();
        for _ in 0..200 {
            g.iterate();
        }
        (g.is_isomorphic(), g.ev_fast(), g.strategy_at("r:0").unwrap().1, g.strategy_at("r:0:c:c:9h").unwrap().1)
    };
    let (reduced, full) = (run(true), run(false));
    let gap = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
    println!("still reduced {}; EV {:?} vs {:?}; largest gap at the root {}, on the 9h {}", reduced.0, reduced.1, full.1, gap(&reduced.2, &full.2), gap(&reduced.3, &full.3));
    assert!((reduced.1[0] - full.1[0]).abs() < 1e-3 && gap(&reduced.2, &full.2) < 1e-3, "EV {:?} vs {:?}, root strategy {}", reduced.1, full.1, gap(&reduced.2, &full.2));
}

/// S13: a file saved from f32 storage opened into a game of another storage (what `storage: "auto"` builds when the
/// memory limit is lower at the load than at the solve): the strategies shown, or a refusal.
#[test]
#[ignore = "wrong on main (S13), not fixed"]
fn a_file_opened_in_another_storage_shows_the_saved_strategies_or_is_refused() {
    let mut g = game(cfg("Ks7s2d5s"), true);
    for _ in 0..60 {
        g.iterate();
    }
    let mut bytes = std::io::Cursor::new(vec![]);
    save::save(&g, "{}", &mut bytes, save::Options::default()).unwrap();
    let paths = ["r:0", "r:0:c", "r:0:c:c:9s", "r:0:b50:c:Ah"];
    let mut wrong = vec![];
    for kind in ["f32", "16bit", "compact", "low_memory"] {
        let mut into = match kind {
            "compact" => build_compact(|| game(cfg("Ks7s2d5s"), true)),
            _ => game(cfg("Ks7s2d5s"), true),
        };
        if kind == "16bit" {
            into.set_compression(true);
        }
        if kind == "low_memory" {
            into.set_kernel_options(KernelOptions { variant: CfrVariant::Dcfr, prune: None, last_iterate: true });
        }
        bytes.set_position(0);
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            save::install(&mut into, &mut bytes).map(|_| {
                paths.iter().map(|p| g.strategy_at(p).unwrap().1.iter().zip(&into.strategy_at(p).unwrap().1).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
            })
        }));
        match r {
            Err(_) => wrong.push(format!("{kind}: panics")),
            Ok(Ok(gap)) if gap > 1e-3 => wrong.push(format!("{kind}: a frequency off by {gap}")),
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S5: trust at 0 is the free game, at 1 the nodelocked one, whatever the storage; or it is refused.
#[test]
#[ignore = "panics on main (S5), fix not merged"]
fn trust_on_the_last_iterate_is_right_or_refused() {
    for compact in [false, true] {
        let build = || game(cfg("Ks7s2d5s"), true);
        let mut g = if compact { build_compact(build) } else { build() };
        g.set_kernel_options(KernelOptions { variant: CfrVariant::Dcfr, prune: None, last_iterate: true });
        for _ in 0..60 {
            g.iterate();
        }
        g.park_last_iterate();
        let (p, st) = g.strategy_at("r:0:c").unwrap();
        let n = g.t.hands[p].len();
        let row: Vec<f32> = (0..st.len()).map(|i| if i < n { 1.0 } else { 0.0 }).collect();
        g.lock_strategy("r:0:c", &row, None).unwrap();
        if g.set_trust(0, 0.5).is_err() {
            continue;
        }
        for _ in 0..200 {
            g.iterate();
        }
        let t = g.trust_readout().unwrap();
        println!("compact {compact}: {t:?}");
        assert!(t.exploitability < 2.0, "compact {compact}: {t:?}");
    }
}

/// S3: a price on a river action after a card that stands for its suit twin. The full tree prices one card.
#[test]
#[ignore = "wrong on main (S3), fix not merged"]
fn incentives_on_one_runout_price_that_runout_only() {
    let run = |iso: bool, card: &str| {
        let mut g = game(cfg("Ks7s2d5s"), iso);
        g.set_incentives(&format!("r:0:c:c:{card}"), Some(vec![0.0, 40.0])).unwrap();
        for _ in 0..200 {
            g.iterate();
        }
        g.ev_fast()
    };
    for card in ["9c", "9h"] {
        let (r, f) = (run(true, card), run(false, card));
        assert!((r[0] - f[0]).abs() < 1e-3, "{card}: EV {r:?} on the reduced tree, {f:?} on the full one");
    }
}

/// S20: a turn card that pairs the flop makes two suits alike on the board (Ks7s2d + 2c: clubs and diamonds; the
/// ranges hold no deuce), but not for the players: on the flop AdQd had a backdoor flush draw and AcQc had not, so
/// they reach the turn differently.
/// The reduced tree must build both rivers there. The strategies are the same before and after
/// `expand_isomorphic`; so must be their value and what they can be exploited for.
#[test]
fn a_turn_that_pairs_the_flop_keeps_both_suits() {
    let mut wrong = vec![];
    for (board, turn) in [("Ks7h2d", "2c"), ("Ks7s2d", "2c")] {
        let mut c = cfg(board);
        for p in 0..2 {
            c.sizes[p][0] = sizes(&[75.0]);
        }
        let mut g = game(c.clone(), true);
        let mut full = game(c, false);
        for _ in 0..200 {
            g.iterate();
            full.iterate();
        }
        let line = format!("r:0:b75:c:{turn}");
        let gap = |a: &Game, b: &Game, at: &str| a.strategy_at(at).unwrap().1.iter().zip(&b.strategy_at(at).unwrap().1).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
        let gaps = [gap(&g, &full, "r:0"), gap(&g, &full, &line)];
        let before = (g.ev_fast(), g.exploitability_fast().0);
        g.expand_isomorphic();
        let after = (g.ev_fast(), g.exploitability_fast().0);
        println!("{board} {turn}: reduced says EV {:?} exploitable {:.4}; the same strategies on every card EV {:?} exploitable {:.4}; full tree EV {:?} exploitable {:.4}; strategy gaps flop {:.4}, turn {:.4}",
            before.0, before.1, after.0, after.1, full.ev_fast(), full.exploitability_fast().0, gaps[0], gaps[1]);
        if (before.0[0] - after.0[0]).abs() > 1e-3 || (before.1 - after.1).abs() > 1e-3 {
            wrong.push(format!("{board} {turn}: exploitability {:.4} said, {:.4} true", before.1, after.1));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// S8: a nodelock set before the first iteration of a low-memory solve is kept or refused, not a panic.
#[test]
#[ignore = "panics on main (S8), fix not merged"]
fn a_nodelock_before_a_low_memory_solve_works_or_is_refused() {
    let mut g = game(cfg("Ks7s2d5s"), true);
    g.set_kernel_options(KernelOptions { variant: CfrVariant::Dcfr, prune: None, last_iterate: true });
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let row: Vec<f32> = (0..st.len()).map(|i| if i < n { 1.0 } else { 0.0 }).collect();
    let _ = g.lock_strategy("r:0", &row, None);
}
