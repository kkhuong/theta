//! Best responses against and with a nodelocked decision: the f64 reference (`Game::exploitability`) and UPI's
//! `set_mes` (`Game::install_exploitative`) leave a nodelocked hand playing its locked rows, as the fast walk does.
//! A polar river (no ante, the pot dead money at the root): OOP KK and 65s against IP QQ, OOP may bet the pot.

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::average;
use theta_postflop::tree::{find, Node, TreeConfig};
use theta_postflop::Game;

fn polar() -> Game {
    let mut cfg = TreeConfig {
        board: parse_board("Kc Qd 7h 4s 2c").unwrap(),
        pot: 100.0,
        eff_stack: 100.0,
        ..Default::default()
    };
    cfg.sizes[0][2].bet = vec![100.0];
    Game::new(
        cfg,
        [
            &Range::parse("KK,65s").unwrap(),
            &Range::parse("QQ").unwrap(),
        ],
    )
    .unwrap()
}

/// OOP's root nodelocked to check: with `mask`, only those hands; `None`, every hand.
fn checked(mask: Option<&dyn Fn(usize) -> bool>) -> (Game, Vec<bool>) {
    let mut g = polar();
    let n = g.t.hands[0].len();
    let m: Vec<bool> = (0..n).map(|h| mask.is_none_or(|f| f(h))).collect();
    let mut st = vec![0.0f32; 2 * n];
    st[..n].fill(1.0);
    g.lock_strategy("r:0", &st, Some(&m)).unwrap();
    for _ in 0..200 {
        g.iterate();
    }
    (g, m)
}

/// The f64 best response follows the nodelock like the fast walk. Until 2026-12-22 OOP's best response bet KK at its
/// locked root, so `exploitability` read 10.7 % of the pot against 0 for `exploitability_fast`.
#[test]
fn the_reference_best_response_keeps_the_nodelock() {
    let (g, _) = checked(None);
    let (exact, br) = g.exploitability();
    let (fast, fast_br) = g.exploitability_fast();
    assert!(
        (exact - fast).abs() < 1e-3,
        "exploitability {exact} (best responses {br:?}) vs fast {fast} ({fast_br:?})"
    );
}

/// `install_exploitative` writes the best response around a nodelock: the locked hands keep checking, the free ones
/// take their best action. Until 2026-12-22 every hand got its best action (KK bet 100 %) while the nodelock stayed.
#[test]
fn set_mes_keeps_the_nodelocked_rows() {
    let kings = |g: &Game, h: usize| theta_postflop::cards::rank(g.t.hands[0][h].0) == 11;
    for whole in [true, false] {
        let probe = polar();
        let is_king = |h: usize| kings(&probe, h);
        let (mut g, mask) = if whole {
            checked(None)
        } else {
            checked(Some(&is_king))
        };
        g.install_exploitative(0);
        let Node::Action(a) = find(&g.root, "r:0").unwrap() else {
            panic!("the root is OOP's decision")
        };
        let n = g.t.hands[0].len();
        let avg = average(&a.strat_sum, 2, n);
        for h in 0..n {
            if mask[h] {
                assert!(
                    (avg[h] - 1.0).abs() < 1e-6,
                    "whole {whole}: nodelocked hand {h} checks {} after set_mes",
                    avg[h]
                );
            } else {
                // 65s bluffs or gives up: a best response is pure.
                assert!(
                    avg[h] == 0.0 || avg[h] == 1.0,
                    "whole {whole}: free hand {h} plays {} (not pure)",
                    avg[h]
                );
            }
        }
        assert!(
            g.exploitability_per_player()[0].abs() < 1e-3 * g.cfg.pot,
            "whole {whole}: OOP still gains after set_mes"
        );
    }
}

/// What `p` can win against the other's average strategy, written out in full: for every hand every plan (one action at each of its decisions; a nodelocked
/// hand its locked row there), every hand it may meet, every line to its end. Nothing here reads the engine's walks: only the strategies, the terminals' chips
/// and `theta_cards`' seven-card values. With `free`, the nodelocks do not bind.
fn written_out(g: &Game, p: usize, free: bool) -> f64 {
    use theta_cards::eval::evaluate;
    let board = g.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
    let bits = |h: (u8, u8)| 1u64 << h.0 | 1u64 << h.1;
    fn decisions(n: &Node, p: usize, path: &str, out: &mut Vec<(String, usize)>) {
        if let Node::Action(a) = n {
            if a.player == p {
                out.push((path.to_string(), a.actions.len()));
            }
            a.children.iter().enumerate().for_each(|(i, c)| decisions(c, p, &format!("{path}/{i}"), out));
        }
    }
    // The chips `p` wins from here with hand `h` against `o`, following `plan`.
    #[allow(clippy::too_many_arguments)]
    fn go(g: &Game, n: &Node, p: usize, path: &str, h: usize, o: usize, plan: &dyn Fn(&str, usize) -> Vec<f64>, wins: f64) -> f64 {
        match n {
            Node::Fold { folder, pot, invested, .. } => if *folder == p { -invested[p] } else { *pot + invested[1 - p] },
            Node::Showdown { pot, invested, .. } => wins * (*pot + invested[0] + invested[1]) - invested[p],
            Node::Action(a) => {
                let row = if a.player == p {
                    plan(path, a.actions.len())
                } else {
                    let (k, nh) = (a.actions.len(), g.t.hands[a.player].len());
                    let avg = average(&a.strat_sum, k, nh);
                    (0..k).map(|i| avg[i * nh + o] as f64).collect()
                };
                a.children.iter().enumerate().zip(row).filter(|(_, x)| *x > 0.0).map(|((i, c), x)| x * go(g, c, p, &format!("{path}/{i}"), h, o, plan, wins)).sum()
            }
            Node::Chance(_) => panic!("a river"),
        }
    }
    let mut at = vec![];
    decisions(&g.root, p, "", &mut at);
    let node = |path: &str| path.split('/').filter(|x| !x.is_empty()).fold(&g.root, |n, i| match n {
        Node::Action(a) => &a.children[i.parse::<usize>().unwrap()],
        _ => unreachable!(),
    });
    let (mine, theirs) = (&g.t.hands[p], &g.t.hands[1 - p]);
    let (mut total, mut pairs) = (0.0, 0.0);
    for (h, &a) in mine.iter().enumerate() {
        let meets: Vec<(usize, f64, f64)> = theirs.iter().enumerate().filter(|(_, &b)| bits(a) & bits(b) == 0).map(|(o, &b)| {
            let (x, y) = (evaluate(board | bits(a)), evaluate(board | bits(b)));
            (o, g.t.weights[1 - p][o] as f64, if x > y { 1.0 } else if x == y { 0.5 } else { 0.0 })
        }).collect();
        let plans: usize = at.iter().map(|x| x.1).product();
        let best = (0..plans).map(|mut k| {
            let picks: Vec<(String, usize)> = at.iter().map(|(path, n)| { let i = k % n; k /= n; (path.clone(), i) }).collect();
            let plan = |path: &str, n: usize| -> Vec<f64> {
                if let (false, Node::Action(a)) = (free, node(path)) {
                    if let Some(l) = a.strategy_lock().filter(|l| l.mask[h]) {
                        return (0..n).map(|i| l.strategy[i * mine.len() + h] as f64).collect();
                    }
                }
                let i = picks.iter().find(|x| x.0 == path).unwrap().1;
                (0..n).map(|j| f64::from(u8::from(i == j))).collect()
            };
            meets.iter().map(|&(o, w, wins)| w * go(g, &g.root, p, "", h, o, &plan, wins)).sum::<f64>()
        }).fold(f64::NEG_INFINITY, f64::max);
        let w = g.t.weights[p][h] as f64;
        total += w * best;
        pairs += w * meets.iter().map(|m| m.1).sum::<f64>();
    }
    total / pairs
}

/// Pio's five numbers on a spot nodelocked in Theta honour the nodelock: a whole decision, part of a range, mixed rows, both players. (Until 2026-12-25 a locked
/// hand took its best action there.) Pio's own lock on the same decision, and a spot without one, say what they said.
#[test]
fn pios_results_keep_thetas_nodelocks() {
    let build = || {
        let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            (cfg.sizes[p][2].bet, cfg.sizes[p][2].raise) = (vec![50.0], vec![100.0]);
        }
        Game::new(cfg, [&Range::parse("KK,AQ,65s,JTs:0.5").unwrap(), &Range::parse("QQ,KJs,A5s,T9s").unwrap()]).unwrap()
    };
    let half = |h: usize| h.is_multiple_of(2);
    let cases: [(&str, &[&str], &dyn Fn(usize) -> bool); 4] = [("no nodelock", &[], &half), ("a whole decision", &["r:0"], &|_| true), ("half a range", &["r:0"], &half), ("both players", &["r:0", "r:0:c"], &half)];
    for (name, paths, mask) in cases {
        let mut g = build();
        for path in paths {
            let Node::Action(a) = find(&g.root, path).unwrap() else { panic!("{path}") };
            let (k, n) = (a.actions.len(), g.t.hands[a.player].len());
            let st: Vec<f32> = (0..k * n).map(|x| if x < n { 0.8 } else { 0.2 / (k - 1) as f32 }).collect();
            g.lock_strategy(path, &st, Some(&(0..n).map(mask).collect::<Vec<_>>())).unwrap();
        }
        (0..60).for_each(|_| g.iterate());
        let line = g.results_line();
        for p in 0..2 {
            let (true_mes, unbound) = (written_out(&g, p, false), written_out(&g, p, true));
            assert!((line[2 + p] - true_mes).abs() < 1e-3, "{name}, player {p}: MES {} for {true_mes} written out ({unbound} without the nodelock)", line[2 + p]);
            assert!(paths.len() <= p || unbound > true_mes + 1.0, "{name}, player {p}: the nodelock costs nothing here");
        }
        let (x, _) = g.exploitability();
        assert!((line[4] - x).abs() < 1e-3, "{name}: {} beside {x}", line[4]);
        assert!((line[4] - (line[2] + line[3] - line[0] - line[1]) / 2.0).abs() < 1e-9, "{name}");
    }
}
