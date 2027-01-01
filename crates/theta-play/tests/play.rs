//! Play vs theta: operations end to end, determinism, review, range updates, re-solving.
//! Long matches (self-play, fixed bots) are `#[ignore]`d: `cargo test --release -p theta-play
//! --test play -- --ignored --nocapture` (results/play_2026-12-14.md).

use theta_runtime::error::Error;
use theta_runtime::gains::{Rule, Target};
use serde_json::json;
use theta_play::session::{Session, Settings, HUMAN, THETA};
use theta_play::{auto_move, rules::Move};

// THETA_PLAY_DIR is process-wide: the tests take turns, each with its own folder (removed when it ends).
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn dir() -> (
    std::sync::MutexGuard<'static, ()>,
    theta_runtime::tempdir::TempDir,
) {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let d = theta_runtime::tempdir::TempDir::new("play");
    std::env::set_var("THETA_PLAY_DIR", &*d);
    (turn, d)
}

fn settings(stack: f64, iterations: u32) -> Settings {
    serde_json::from_value(json!({"stack_bb": stack, "ante": "none", "iterations": iterations})).unwrap()
}

/// Plays `n` hands of the human seat by `policy`, returning the session.
fn run(settings: Settings, seed: u64, n: usize, policy: &str) -> Session {
    let mut s = Session::new(settings, seed).unwrap();
    s.deal().unwrap();
    loop {
        let h = s.current.as_ref().unwrap();
        if h.finished {
            if s.hands.len() + 1 >= n {
                break;
            }
            s.deal().unwrap();
            continue;
        }
        let mv = auto_move(&mut s, policy).unwrap();
        s.act(mv).unwrap();
    }
    s
}

#[test]
fn same_seed_same_game() {
    let _dir = dir();
    let a = run(settings(40.0, 25), 11, 4, "theta");
    let b = run(settings(40.0, 25), 11, 4, "theta");
    let la: Vec<_> = a
        .hands
        .iter()
        .chain(a.current.iter())
        .map(|h| (h.table.log.clone(), h.table.runout))
        .collect();
    let lb: Vec<_> = b
        .hands
        .iter()
        .chain(b.current.iter())
        .map(|h| (h.table.log.clone(), h.table.runout))
        .collect();
    assert_eq!(la, lb);
}

#[test]
fn playing_thetas_main_action_costs_nothing() {
    let _dir = dir();
    let mut s = Session::new(settings(50.0, 40), 5).unwrap();
    s.deal().unwrap();
    let mut decisions = 0;
    while s.hands.len() < 4 {
        let h = s.current.as_ref().unwrap();
        if h.finished {
            s.deal().unwrap();
            continue;
        }
        let t = h.table.clone();
        let l = t.legal().unwrap();
        let probe = if l.check { Move::Check } else { Move::Call };
        let d = s.review_human(probe).unwrap();
        // theta's most frequent action for the human's combo.
        let best = (0..d.actions.len())
            .max_by(|&a, &b| d.actions[a].frequency.total_cmp(&d.actions[b].frequency))
            .unwrap();
        s.act(d.moves[best]).unwrap();
        decisions += 1;
        let h = s.current.as_ref().unwrap();
        let last = h.human.last().unwrap();
        assert_eq!(last.counted_loss_bb, 0.0, "{last:?}");
    }
    assert!(decisions > 4);
}

/// The settled-root check (theta_postflop::settle): a review against a solve whose first decisions had not settled
/// (fixed 30 iterations, under the check's 100-iteration floor) is "unsettled" and counts no EV loss; with room to
/// solve (at most 1500 iterations, each solve stopping at the target once settled) the postflop reviews are graded.
#[test]
fn reviews_are_graded_only_against_settled_solves() {
    let _dir = dir();
    let post = |s: &Session| -> Vec<theta_play::session::Decision> {
        s.hands
            .iter()
            .chain(s.current.iter())
            .flat_map(|h| h.human.iter())
            .filter(|d| d.street > 0)
            .cloned()
            .collect()
    };
    let short = run(settings(20.0, 30), 3, 3, "call");
    let d = post(&short);
    assert!(!d.is_empty());
    for x in &d {
        assert!(
            !x.settled
                && x.verdict == "unsettled"
                && x.ev_loss_bb == 0.0
                && x.counted_loss_bb == 0.0,
            "{x:?}"
        );
    }
    let st = theta_play::stats(&short);
    assert_eq!(st["unsettled_decisions"], d.len());
    let long = run(settings(20.0, 1500), 3, 3, "call");
    let d = post(&long);
    let graded = d.iter().filter(|x| x.settled).count();
    assert!(graded >= 1, "{d:?}");
    for x in &d {
        assert_eq!(x.verdict == "unsettled", !x.settled, "{x:?}");
    }
    println!(
        "{} of {} postflop decisions graded with room to solve",
        graded,
        d.len()
    );
}

#[test]
fn ranges_at_each_street_are_distributions() {
    let _dir = dir();
    // Find a hand that reaches the turn.
    for seed in 1..40 {
        let mut s = Session::new(settings(100.0, 30), seed).unwrap();
        s.deal().unwrap();
        while !s.current.as_ref().unwrap().finished && s.current.as_ref().unwrap().table.street < 2
        {
            let mv = auto_move(&mut s, "call").unwrap();
            s.act(mv).unwrap();
        }
        let h = s.current.as_ref().unwrap();
        if h.ranges.len() >= 2 {
            for r in &h.ranges {
                for seat in [HUMAN, THETA] {
                    assert!(r[seat].iter().all(|&x| (0.0..=1.0).contains(&x)));
                    let max = r[seat].iter().cloned().fold(0.0f32, f32::max);
                    assert!((max - 1.0).abs() < 1e-6, "normalised to the largest weight");
                }
                // theta's hand is in its own range.
                assert!(r[THETA][theta_play::session::combo_of(h.table.hole[THETA])] > 0.0);
            }
            // Board cards are blocked.
            let board = h.table.board().to_vec();
            for (i, (a, b)) in theta_postflop::cards::all_combos().into_iter().enumerate() {
                if board.contains(&a) || board.contains(&b) {
                    assert_eq!(h.ranges[1][0][i], 0.0);
                }
            }
            return;
        }
    }
    panic!("no hand reached the turn");
}

#[test]
#[ignore]
fn match_self_play_and_fixed_bots() {
    let _dir = dir();
    let n: usize = std::env::var("PLAY_HANDS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(200);
    let it: u32 = std::env::var("PLAY_ITER")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(60);
    let policies = std::env::var("PLAY_POLICIES").unwrap_or_else(|_| "theta,call,raise_pot".into());
    for policy in policies.split(',') {
        let mut st: Settings = settings(100.0, it.max(1));
        if it == 0 {
            // Time mode: the default 3 s budget (latency measurement).
            st.iterations = None;
        }
        st.duplicate = true;
        let t0 = std::time::Instant::now();
        let s = run(st, 2026, n, policy);
        let stats = theta_play::stats(&s);
        println!(
            "{policy}: {} hands in {:.0}s, human {:+.1} bb/100 +- {:.1}, all-in EV {:+.1} +- {:.1}; thinking {}",
            stats["hands"],
            t0.elapsed().as_secs_f64(),
            stats["bb_per_100"].as_f64().unwrap(),
            stats["bb_per_100_ci95"].as_f64().unwrap(),
            stats["allin_ev_bb_per_100"].as_f64().unwrap(),
            stats["allin_ev_bb_per_100_ci95"].as_f64().unwrap(),
            stats["theta_thinking"]
        );
    }
}

// ---------------------------------------------------------------- re-solving

use theta_play::exact::{size_pct, ExactGame};
use theta_play::rules::{AnteType, Structure, Table};
use theta_play::tree::Step;

/// The matrix game alone, without the settled-root check.
fn solve_matrix(g: &mut theta_preflop::play_matrix::MGame, target: f64, rule: Rule, most: u32, deadline: Option<std::time::Instant>, every: u32) -> Result<theta_runtime::gains::Reached, Error> {
    theta_play::solve::run(g, target, rule, most, deadline, every, &mut theta_postflop::settle::Settle::new(theta_postflop::settle::SettleConfig::OFF))
}

/// A river spot: 20bb stacks checked to the river (seat 0 on the button, seat 1 out of position).
fn river_root() -> Table {
    let c = |s: &str| theta_postflop::cards::parse_card(s).unwrap();
    let s = Structure {
        stack: 2000,
        small_blind: 50,
        big_blind: 100,
        ante: 0,
        ante_type: AnteType::None,
    };
    let mut t = Table::new(
        s,
        0,
        [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
        [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
    );
    t.apply(Move::RaiseTo(250)).unwrap();
    t.apply(Move::Call).unwrap();
    for _ in 0..2 {
        t.apply(Move::Check).unwrap();
        t.apply(Move::Check).unwrap();
    }
    assert_eq!(t.street, 3);
    t
}

fn wide() -> Vec<f32> {
    let r = theta_postflop::range::Range::parse("22+,A2+,K2+,Q2+,J5+,T6+,96+,86+,75+,65s").unwrap();
    r.0
}

/// Reach-weighted mean absolute difference of two strategies of the same node.
fn strategy_gap(a: &[f32], b: &[f32], reach: &[f32]) -> f64 {
    let n = reach.len();
    let k = a.len() / n;
    let (mut num, mut den) = (0.0f64, 0.0f64);
    for h in 0..n {
        let d: f64 = (0..k)
            .map(|x| (a[x * n + h] - b[x * n + h]).abs() as f64)
            .sum::<f64>()
            / 2.0;
        num += d * reach[h] as f64;
        den += reach[h] as f64;
    }
    num / den
}

/// A payoff that is not a number ends either loop at its first check with an error. (Until 2026-12-27 they ran to the limit and gave
/// it back as the exploitability.)
#[test]
fn a_nan_payoff_ends_the_solve_with_an_error() {
    use theta_play::flop::FlopGame;
    use theta_play::tree::{self, Menu};
    use theta_postflop::settle::{Settle, SettleConfig};
    use theta_postflop::tree::Node;
    fn break_first_fold(n: &mut Node) -> bool {
        match n {
            Node::Fold { pot, .. } => {
                *pot = f64::NAN;
                true
            }
            Node::Action(a) => a.children.iter_mut().any(break_first_fold),
            _ => false,
        }
    }
    let (root, r) = (river_root(), wide());
    let mut exact = ExactGame::build(&root, [&r, &r], &[], false).unwrap();
    assert!(break_first_fold(&mut exact.game.root));
    for (rule, what) in [(Rule::Average, "the exploitability is NaN"), (Rule::Worst, "a player's best-response gain (2 of 2) is NaN")] {
        let e = exact.solve(Target { pct: 0.1, rule }, 200, None).unwrap_err();
        assert!(e.to_string().contains(what), "{e}");
    }
    assert_eq!(exact.game.iteration, 20, "each at its first check");
    // A share of no pot is no number either: it ran to the limit and returned it until 2026-12-28.
    let mut none = ExactGame::build(&root, [&r, &r], &[], false).unwrap();
    none.game.cfg.pot = 0.0;
    assert!(none.solve(0.1, 200, None).unwrap_err().to_string().contains("not a finite number"));
    assert_eq!(none.game.iteration, 10);
    let menu = Menu { bets: vec![0.75], raises: vec![0.6], cap: 2 };
    let tr = tree::build(&root, &|t: &Table| tree::postflop_menu(t, &menu), &[], &|_: &Table| 0.0);
    let mut flop = FlopGame::new(root.board(), [&r, &r], tr, 1).unwrap();
    flop.game.nodes.iter_mut().filter(|n| n.player.is_none()).for_each(|n| n.pot = f64::NAN);
    assert!(theta_play::solve::run(&mut flop, 0.1, Rule::Average, 200, None, 4, &mut Settle::new(SettleConfig::OFF)).unwrap_err().to_string().contains("the exploitability is NaN"));
    assert!(solve_matrix(&mut flop.game, 0.1, Rule::Average, 200, None, 4).is_err());
    assert_eq!(flop.game.iteration, 8);
}

/// A street that was solved, nodelocked and solved on: the averages start again, so the count goes back under the loop. The answer is that of the same
/// iterations by hand; and with the limit reached already nothing starts again, for nothing would follow.
#[test]
fn a_street_solves_on_after_a_nodelock() {
    let (root, r) = (river_root(), wide());
    let new = || {
        let mut g = ExactGame::build(&root, [&r, &r], &[], true).unwrap();
        (0..25).for_each(|_| g.game.iterate());
        let mut s = g.strategy("r:0").unwrap();
        s.reverse();
        g.game.lock_strategy("r:0", &s, None).unwrap();
        g
    };
    let (mut a, mut b) = (new(), new());
    let now = a.solve(Target { pct: 0.0, rule: Rule::Worst }, 43, None).unwrap();
    while b.game.iteration < 43 || b.game.iteration == 25 {
        b.game.iterate();
    }
    let pct = |g: &ExactGame| g.game.gains(Rule::Worst, false).reached().pct_of(g.game.cfg.pot);
    assert_eq!((a.game.iteration, now, a.game.ev_fast()), (43, pct(&b), b.game.ev_fast()));
    let (mut a, b) = (new(), new());
    assert_eq!((a.solve(Target { pct: 0.0, rule: Rule::Worst }, 25, None).unwrap(), a.game.iteration), (pct(&b), 25));
}

#[test]
fn resolving_with_the_blueprints_sizes_reproduces_it() {
    let root = river_root();
    let r = wide();
    let mut a = ExactGame::build(&root, [&r, &r], &[], false).unwrap();
    let ex_a = a.solve(0.1, 2000, None).unwrap().average;
    // OOP (seat 1) bets 75% (1000 into... pot 500: 375); theta (seat 0) answers.
    let bet = Step {
        seat: 1,
        mv: Move::RaiseTo(375),
    };
    let mut t = root.clone();
    t.apply(Move::Check).ok();
    let _ = t;
    let line = vec![bet];
    let pa = a.path(&line).expect("75% is in the menu");
    // Re-solve the street with the same sizes given again as extra sizes (what Play does when
    // it re-solves), OOP's root locked to the blueprint's strategy.
    let (raise, pct) = size_pct(&root, 375);
    assert!(!raise);
    let mut b = ExactGame::build(&root, [&r, &r], &[(1, false, pct)], false).unwrap();
    let s_root = a.strategy("r:0").unwrap();
    b.game.lock_strategy("r:0", &s_root, None).unwrap();
    let ex_b = b.solve(0.1, 2000, None).unwrap().average;
    let pb = b.path(&line).unwrap();
    // River equilibria are not unique hand by hand (indifferent hands mix either way), so
    // compare what is: the reply's action frequencies over the range and the game value.
    let reach = a.game.walk_path(&pa).unwrap().reach[a.player(0)].clone();
    let freqs = |g: &ExactGame, p: &str| -> Vec<f64> {
        let s = g.strategy(p).unwrap();
        let n = reach.len();
        let tot: f64 = reach.iter().map(|&x| x as f64).sum();
        (0..s.len() / n)
            .map(|k| {
                (0..n)
                    .map(|h| s[k * n + h] as f64 * reach[h] as f64)
                    .sum::<f64>()
                    / tot
            })
            .collect()
    };
    let (fa, fb) = (freqs(&a, &pa), freqs(&b, &pb));
    let gap = strategy_gap(&a.strategy(&pa).unwrap(), &b.strategy(&pb).unwrap(), &reach);
    let (va, vb) = (a.game.ev_fast(), b.game.ev_fast());
    let pot = root.pot() as f64;
    println!("exploitability {ex_a:.3}% / {ex_b:.3}% of the pot; reply {fa:.3?} vs {fb:.3?}; per-hand gap {gap:.3}; values {va:.1?} vs {vb:.1?}");
    for (x, y) in fa.iter().zip(&fb) {
        assert!((x - y).abs() < 0.03, "reply frequencies {fa:?} vs {fb:?}");
    }
    assert!(
        (va[0] - vb[0]).abs() / pot < 0.005,
        "game value {va:?} vs {vb:?}"
    );
}

#[test]
fn an_off_tree_size_is_solved_exactly() {
    let root = river_root();
    let r = wide();
    // OOP bets 260 into 500 (52%): not in the river menu (33, 75, 150%).
    let line = vec![Step {
        seat: 1,
        mv: Move::RaiseTo(260),
    }];
    let a = ExactGame::build(&root, [&r, &r], &[], false).unwrap();
    assert!(a.path(&line).is_none());
    let (raise, pct) = size_pct(&root, 260);
    let mut b = ExactGame::build(&root, [&r, &r], &[(1, raise, pct)], false).unwrap();
    let ex = b.solve(0.3, 2000, None).unwrap().average;
    let p = b.path(&line).expect("the exact size is in the new tree");
    assert!(ex < 0.5, "exploitability {ex}% of the pot");
    // theta's (IP) defence against 52% sits between its defence against 33% and 75%.
    let call_share = |g: &ExactGame, path: &str| -> f64 {
        let s = g.strategy(path).unwrap();
        let reach = g.game.walk_path(path).unwrap().reach[1].clone();
        let n = reach.len();
        let acts = g.actions(path);
        let fold = acts
            .iter()
            .position(|a| matches!(a, theta_postflop::tree::Action::Fold))
            .unwrap();
        let tot: f64 = reach.iter().map(|&x| x as f64).sum();
        1.0 - (0..n)
            .map(|h| s[fold * n + h] as f64 * reach[h] as f64)
            .sum::<f64>()
            / tot
    };
    let small = b
        .path(&[Step {
            seat: 1,
            mv: Move::RaiseTo(165),
        }])
        .unwrap();
    let big = b
        .path(&[Step {
            seat: 1,
            mv: Move::RaiseTo(375),
        }])
        .unwrap();
    let (c33, c52, c75) = (
        call_share(&b, &small),
        call_share(&b, &p),
        call_share(&b, &big),
    );
    println!("defence vs 33% {c33:.3}, 52% {c52:.3}, 75% {c75:.3}");
    assert!(
        c33 + 0.02 >= c52 && c52 + 0.02 >= c75,
        "defence is monotone in the size"
    );
}

/// How much the depth-limited flop strategy loses against a full flop tree (flop, turn and
/// river solved exactly) on a low stack-to-pot flop where the full tree fits: theta's flop
/// decisions are locked to the depth-limited strategy in the full game, the rest is solved, and
/// theta's value is compared with the full game's equilibrium value. results/play_2026-12-14.md.
#[test]
#[ignore]
fn depth_limited_flop_against_the_full_tree() {
    use theta_play::flop::{FlopGame, FLOP_DISCOUNT};
    use theta_play::tree::{self, Menu};
    let boards = std::env::var("PLAY_FLOPS").unwrap_or_else(|_| "Kh7d2c,9s8s3d,AhQc5h".into());
    let stack: i64 = std::env::var("PLAY_STACK")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(3000);
    for b in boards.split(',') {
        let board = theta_postflop::cards::parse_board(b).unwrap();
        let s = Structure {
            stack,
            small_blind: 50,
            big_blind: 100,
            ante: 0,
            ante_type: AnteType::None,
        };
        // Seat 0 button raises to 250, seat 1 calls: SRP at the given stack.
        let mut runout = [0u8; 5];
        runout[..3].copy_from_slice(&board);
        let used: Vec<u8> = board.clone();
        let rest: Vec<u8> = (0..52u8).filter(|x| !used.contains(x)).collect();
        runout[3] = rest[0];
        runout[4] = rest[1];
        let mut root = Table::new(s, 0, [[rest[2], rest[3]], [rest[4], rest[5]]], runout);
        root.apply(Move::RaiseTo(250)).unwrap();
        root.apply(Move::Call).unwrap();
        assert_eq!(root.street, 1);
        let ip = theta_postflop::range::Range::parse(
            "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,64s+,54s,A7o+,KTo+,QTo+,JTo",
        )
        .unwrap()
        .0;
        let oop = theta_postflop::range::Range::parse("22-99,A2s-AJs,K2s+,Q6s+,J7s+,T7s+,96s+,85s+,74s+,63s+,53s+,43s,A2o-AJo,K9o+,Q9o+,J9o+,T9o,98o").unwrap().0;
        let ranges = [ip.clone(), oop.clone()]; // seat 0 (button, IP), seat 1 (OOP)
        let pot = root.pot() as f64;
        let t0 = std::time::Instant::now();
        let menu = Menu {
            bets: vec![0.33, 0.75],
            raises: vec![0.6],
            cap: 3,
        };
        let tr = tree::build(
            &root,
            &|t: &Table| tree::postflop_menu(t, &menu),
            &[],
            &|t: &Table| tree::leaf_discount(t, FLOP_DISCOUNT),
        );
        let mut f = FlopGame::new(root.board(), [&ranges[0], &ranges[1]], tr, 1).unwrap();
        let ex_dl = solve_matrix(&mut f.game, pot * 0.005, Rule::Average, 1000, None, 10).unwrap().average;
        let dl_ms = t0.elapsed().as_millis();
        let mut full = ExactGame::build(&root, [&ranges[0], &ranges[1]], &[], false).unwrap();
        let mb = full.game.memory_bytes() >> 20;
        let t1 = std::time::Instant::now();
        let ex_full = full.solve(0.3, 2000, None).unwrap().average;
        let full_ms = t1.elapsed().as_millis();
        let v_full = full.game.ev_fast();
        for seat in [0usize, 1] {
            let mut g = ExactGame::build(&root, [&ranges[0], &ranges[1]], &[], false).unwrap();
            // Lock every flop decision of `seat` that both trees share.
            let (mut locked, mut total) = (0, 0);
            let mut stack_nodes = vec![(0usize, Vec::<Step>::new())];
            while let Some((i, line)) = stack_nodes.pop() {
                let node = &f.tree.nodes[i];
                let Some(p) = node.player else { continue };
                if p == seat {
                    total += 1;
                    if let Some(path) = g.path(&line) {
                        if g.actions(&path).len() == f.tree.moves[i].len() {
                            g.game
                                .lock_strategy(&path, &f.game.average(i), None)
                                .unwrap();
                            locked += 1;
                        }
                    }
                }
                for (a, &ch) in node.children.iter().enumerate() {
                    let mut l = line.clone();
                    l.push(Step {
                        seat: p,
                        mv: f.tree.moves[i][a],
                    });
                    stack_nodes.push((ch, l));
                }
            }
            g.solve(0.3, 2000, None).unwrap();
            let v = g.game.ev_fast();
            let pl = g.player(seat);
            let loss = (v_full[pl] - v[pl]) / pot * 100.0;
            println!(
                "{b} stack {stack} pot {pot}: seat {} ({}) loses {loss:.2}% of the pot with the depth-limited flop ({locked}/{total} flop nodes locked); \
                 depth-limited {dl_ms} ms (exploitability {:.2}% in its own game), full tree {mb} MB {full_ms} ms (exploitability {ex_full:.2}%)",
                seat,
                if seat == 1 { "OOP" } else { "IP" },
                ex_dl / pot * 100.0
            );
        }
    }
}

// ---------------------------------------------------------------- ante presets

fn preset(ante: &str, stack: f64) -> Settings {
    serde_json::from_value(json!({"stack_bb": stack, "ante": ante, "iterations": 10})).unwrap()
}

#[test]
fn ante_presets_pots_and_stacks() {
    let c = |s: &str| theta_postflop::cards::parse_card(s).unwrap();
    let deal = |st: Structure, button: usize| {
        Table::new(
            st,
            button,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
        )
    };
    // Play's big blind is 200 chips. None: 1.5bb, stacks 99.5 / 99.
    let t = deal(preset("none", 100.0).structure(), 0);
    assert_eq!((t.pot(), t.stacks), (300, [19900, 19800]));
    // Online: 0.125bb (25 chips) each, 0.25bb dead: 1.75bb.
    let t = deal(preset("online", 100.0).structure(), 0);
    assert_eq!((t.pot(), t.dead, t.stacks), (350, 50, [19875, 19775]));
    // Live: the big blind posts a 1bb ante and the 1bb blind: 2.5bb.
    let t = deal(preset("live", 100.0).structure(), 0);
    assert_eq!((t.pot(), t.dead, t.stacks), (500, 200, [19900, 19600]));
    // Live with a big blind too short for blind + ante (1.5bb): blind first (the default since 2026-12-16), so the
    // whole 1bb blind is live and 0.5bb of the ante is dead; the small blind still decides.
    let mut st = preset("live", 100.0).structure();
    st.stack = 300;
    let t = deal(st.clone(), 0);
    assert_eq!((t.dead, t.committed[1], t.pot()), (100, 200, 400));
    assert!(!t.finished, "the small blind faces 0.5bb more");
    // Ante first (bb_ante_first): the ante goes in first (1bb), then 0.5bb of the blind.
    st.ante_type = theta_play::rules::AnteType::BbAnteFirst;
    let t = deal(st, 0);
    assert_eq!((t.dead, t.committed[1], t.pot()), (200, 100, 400));
    assert!(
        t.finished,
        "both blinds matched and the big blind all-in: run out"
    );
    // Postflop pots include the antes: live, limp and check to the flop = 3bb.
    let mut t = deal(preset("live", 100.0).structure(), 0);
    t.apply(Move::Call).unwrap();
    t.apply(Move::Check).unwrap();
    assert_eq!((t.street, t.pot()), (1, 600));
    // Different ante settings have different blueprints (the key covers the ante).
    assert_ne!(
        preset("online", 100.0).structure(),
        preset("live", 100.0).structure()
    );
    assert_ne!(
        preset("none", 100.0).structure(),
        preset("online", 100.0).structure()
    );
}

#[test]
fn bb_ante_moves_with_the_big_blind() {
    let _dir = dir();
    let mut s = Session::new(preset("live", 20.0), 9).unwrap();
    s.deal().unwrap();
    let mut posters = vec![];
    for _ in 0..4 {
        let h = s.current.as_ref().unwrap();
        let ante = h
            .table
            .log
            .iter()
            .find(|a| a.kind == theta_play::rules::Kind::Ante)
            .unwrap();
        assert_eq!(
            ante.seat,
            1 - h.table.button,
            "the big blind posts the ante"
        );
        assert_eq!(ante.amount, 200);
        posters.push(ante.seat);
        while !s.current.as_ref().unwrap().finished {
            let mv = auto_move(&mut s, "call").unwrap();
            s.act(mv).unwrap();
        }
        s.deal().unwrap();
    }
    assert_eq!(posters, vec![1, 0, 1, 0]);
}

/// Speed of theta's flop solve at 100bb (single-raised pot, blueprint ranges): iterations,
/// time and exploitability in its own game. results/play_2026-12-14.md.
#[test]
#[ignore]
fn flop_solve_speed() {
    let _dir = dir();
    let budgets = std::env::var("PLAY_BUDGETS").unwrap_or_else(|_| "1000,3000,6000".into());
    for budget in budgets.split(',').map(|x| x.parse::<u64>().unwrap()) {
        let mut st = settings(100.0, 1);
        st.iterations = None;
        st.time_ms = budget;
        let mut s = Session::new(st, 21).unwrap();
        let mut logs = vec![];
        for _ in 0..12 {
            s.deal().unwrap();
            while !s.current.as_ref().unwrap().finished {
                let mv = auto_move(&mut s, "call").unwrap();
                s.act(mv).unwrap();
            }
            logs.extend(s.current.as_ref().unwrap().solve_ms.clone());
        }
        for street in 1..=3 {
            let v: Vec<_> = logs.iter().filter(|x| x.0 == street).collect();
            if v.is_empty() {
                continue;
            }
            let n = v.len() as f64;
            println!(
                "budget {budget} ms, street {street}: {} solves, mean {:.0} ms, mean {:.0} iterations, mean exploitability {:.2}% of the pot",
                v.len(),
                v.iter().map(|x| x.1 as f64).sum::<f64>() / n,
                v.iter().map(|x| x.2 as f64).sum::<f64>() / n,
                v.iter().map(|x| x.3).sum::<f64>() / n
            );
        }
    }
}

// ---------------------------------------------------------------- safe re-solving

mod safe {
    use super::*;
    use theta_play::flop::FlopGame;
    use theta_play::tree::{self, Menu, StreetTree};
    use theta_preflop::play_matrix::{Gadget, GadgetKind, MGame};

    pub const HUMAN: usize = 1; // the big blind, out of position: acts first after the flop
    pub const BOT: usize = 0;

    pub fn spot(board: &str, street: usize) -> Table {
        let b = theta_postflop::cards::parse_board(board).unwrap();
        let rest: Vec<u8> = (0..52u8).filter(|x| !b.contains(x)).collect();
        let mut runout = [0u8; 5];
        runout[..b.len()].copy_from_slice(&b);
        for (k, i) in (b.len()..5).enumerate() {
            runout[i] = rest[k];
        }
        let s = Structure {
            stack: 5000,
            small_blind: 50,
            big_blind: 100,
            ante: 0,
            ante_type: AnteType::None,
        };
        let mut t = Table::new(s, 0, [[rest[10], rest[11]], [rest[12], rest[13]]], runout);
        t.apply(Move::RaiseTo(250)).unwrap();
        t.apply(Move::Call).unwrap();
        while t.street < street {
            t.apply(Move::Check).unwrap();
            t.apply(Move::Check).unwrap();
        }
        t
    }

    pub fn menu() -> Menu {
        Menu {
            bets: vec![0.33, 0.75],
            raises: vec![0.6],
            cap: 3,
        }
    }

    pub fn build(root: &Table, extra: &[(Vec<Step>, Move)]) -> StreetTree {
        let m = menu();
        tree::build(
            root,
            &|t: &Table| tree::postflop_menu(t, &m),
            extra,
            &|_t: &Table| 0.0,
        )
    }

    pub fn game(root: &Table, tr: StreetTree, ranges: &[Vec<f32>; 2]) -> FlopGame {
        FlopGame::new(root.board(), [&ranges[0], &ranges[1]], tr, HUMAN).unwrap()
    }

    /// Copy the decisions of `from` (node `fi`) onto `to` (node `ti`) where the two trees have
    /// the same shape (child by child), for `seat` only.
    pub fn copy(from: &MGame, fi: usize, to: &mut MGame, ti: usize, seat: usize) {
        let (Some(p), Some(q)) = (from.nodes[fi].player, to.nodes[ti].player) else {
            return;
        };
        assert_eq!(p, q);
        let (fc, tc) = (
            from.nodes[fi].children.clone(),
            to.nodes[ti].children.clone(),
        );
        assert_eq!(fc.len(), tc.len(), "trees differ");
        if p == seat {
            to.nodes[ti].locked = Some(from.average(fi));
        }
        for (a, b) in fc.into_iter().zip(tc) {
            copy(from, a, to, b, seat);
        }
    }

    pub struct Outcome {
        pub name: &'static str,
        pub exploitability_pct: f64,
        pub ms: u128,
    }

    /// The bot's full-game exploitability for each way of answering the human's off-tree bet of
    /// `x_frac` of the pot at the street's root.
    pub fn experiment(
        board: &str,
        street: usize,
        x_frac: f64,
        ranges: &[Vec<f32>; 2],
        tremble: f32,
    ) -> (Vec<Outcome>, f64) {
        let root = spot(board, street);
        let pot = root.pot() as f64;
        let x = (pot * x_frac).round() as i64;
        let xmove = Move::RaiseTo(x);
        // The full game, with the off-tree size: solved exactly as the reference.
        let mut g = game(&root, build(&root, &[(vec![], xmove)]), ranges);
        solve_matrix(&mut g.game, pot * 0.0002, Rule::Average, 4000, None, 50).unwrap();
        let v_star = g.game.ev()[HUMAN];
        // The blueprint: the same game without the size.
        let mut b = game(&root, build(&root, &[]), ranges);
        solve_matrix(&mut b.game, pot * 0.0005, Rule::Average, 4000, None, 50).unwrap();
        let gx = g.tree.moves[0].iter().position(|m| *m == xmove).unwrap();
        let gx_node = g.game.nodes[0].children[gx];
        // The nearest in-tree size (by ratio) for translation and the unsafe range.
        let near = (0..b.tree.moves[0].len())
            .filter(|&k| matches!(b.tree.moves[0][k], Move::RaiseTo(_)))
            .min_by(|&i, &j| {
                let d = |k: usize| match b.tree.moves[0][k] {
                    Move::RaiseTo(t) => ((t as f64) / (x as f64)).ln().abs(),
                    _ => f64::INFINITY,
                };
                d(i).total_cmp(&d(j))
            })
            .unwrap();
        // The human's alternative: the best in-tree action's EV for each hand, in the
        // subgame's frame (the bet is already in the pot there).
        let evs = b.game.action_evs(&[]);
        let n_h = b.hands[HUMAN].len();
        let alt: Vec<f32> = (0..n_h)
            .map(|h| {
                evs.iter()
                    .map(|e| e[h])
                    .filter(|v| v.is_finite())
                    .fold(f64::NEG_INFINITY, f64::max) as f32
                    + x as f32
            })
            .collect();
        let mut s_root = root.clone();
        s_root.apply(xmove).unwrap();
        let mut out = vec![];
        let mut evaluate = |name: &'static str, strategy_src: &dyn Fn(&mut MGame), ms: u128| {
            // The bot's strategy everywhere: the blueprint outside the subgame, the method's inside.
            let mut full = game(&root, build(&root, &[(vec![], xmove)]), ranges);
            for (a, &bc) in b.game.nodes[0].children.clone().iter().enumerate() {
                let mv = b.tree.moves[0][a];
                let k = full.tree.moves[0].iter().position(|m| *m == mv).unwrap();
                let fc = full.game.nodes[0].children[k];
                copy(&b.game, bc, &mut full.game, fc, BOT);
            }
            strategy_src(&mut full.game);
            let br = full.game.best_response(HUMAN);
            out.push(Outcome {
                name,
                exploitability_pct: (br - v_star) / pot * 100.0,
                ms,
            });
        };
        // Translation: answer x as if it were the nearest size (the blueprint's strategy there).
        {
            let bn = b.game.nodes[0].children[near];
            evaluate(
                "translation (no re-solve)",
                &|full: &mut MGame| copy(&b.game, bn, full, gx_node, BOT),
                0,
            );
        }
        let solve_sub = |kind: Option<GadgetKind>, tremble: f32| -> (MGame, u128) {
            let t0 = std::time::Instant::now();
            let s = game(&s_root, build(&s_root, &[]), ranges);
            let mut init = s.game.init.clone();
            let mut m = match kind {
                None => {
                    // Unsafe: assume the human's range is its blueprint range for the nearest size.
                    init[HUMAN] = b.game.reach(&[near])[HUMAN].clone();
                    MGame::new(
                        s.game.nodes.clone(),
                        theta_preflop::play_matrix::Matrix::new(
                            s.hands[0].len(),
                            s.hands[1].len(),
                            w_of(&s),
                            &e_of(&s),
                        ),
                        init,
                        HUMAN,
                    )
                }
                Some(k) => MGame::with_gadget(
                    s.game.nodes.clone(),
                    theta_preflop::play_matrix::Matrix::new(
                        s.hands[0].len(),
                        s.hands[1].len(),
                        w_of(&s),
                        &e_of(&s),
                    ),
                    init,
                    HUMAN,
                    Gadget {
                        kind: k,
                        player: HUMAN,
                        alt: alt.clone(),
                        tremble,
                    },
                ),
            };
            // Max-margin moves its opponent's hand distribution every iteration: its own
            // exploitability measure does not settle, so it gets a fixed iteration count.
            let cap = if kind == Some(GadgetKind::MaxMargin) {
                600
            } else {
                2000
            };
            solve_matrix(&mut m, pot * 0.0005, Rule::Average, cap, None, 50).unwrap();
            (m, t0.elapsed().as_millis())
        };
        for (name, kind, tr) in [
            ("unsafe (nearest size's range)", None, 0.0),
            ("resolve gadget", Some(GadgetKind::Resolve), 0.0),
            (
                "resolve gadget, refined",
                Some(GadgetKind::Resolve),
                tremble,
            ),
            ("max-margin gadget", Some(GadgetKind::MaxMargin), 0.0),
        ] {
            let (m, ms) = solve_sub(kind, tr);
            let root_i = m.sub_root;
            evaluate(
                name,
                &|full: &mut MGame| copy(&m, root_i, full, gx_node, BOT),
                ms,
            );
        }
        // The exact answer: the full game's own strategy (about 0).
        {
            let gg = &g.game;
            evaluate(
                "full re-solve of the street (exact here)",
                &|full: &mut MGame| copy(gg, gx_node, full, gx_node, BOT),
                0,
            );
        }
        (out, pot)
    }

    // The matrix's inputs, rebuilt (the game keeps them private).
    pub fn w_of(f: &FlopGame) -> Vec<f32> {
        theta_play::flop::cached_equity(&f.board, &f.hands[0], &f.hands[1]).0
    }
    pub fn e_of(f: &FlopGame) -> Vec<f32> {
        theta_play::flop::cached_equity(&f.board, &f.hands[0], &f.hands[1]).1
    }

    pub fn ranges() -> [Vec<f32>; 2] {
        let bot = theta_postflop::range::Range::parse(
            "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,A7o+,KTo+,QTo+,JTo",
        )
        .unwrap()
        .0;
        let human = theta_postflop::range::Range::parse("22-99,A2s-AJs,K2s+,Q6s+,J7s+,T7s+,96s+,85s+,74s+,64s+,53s+,A2o-AJo,K9o+,Q9o+,J9o+,T9o,98o").unwrap().0;
        [bot, human]
    }
}

#[test]
fn resolve_gadget_protects_the_alternative() {
    let r = safe::ranges();
    let (out, _pot) = safe::experiment("Kh7d2c5s9h", 3, 0.5, &r, 0.01);
    let get = |n: &str| {
        out.iter()
            .find(|o| o.name.starts_with(n))
            .unwrap()
            .exploitability_pct
    };
    for o in &out {
        println!(
            "{:<44} {:>8.3}% of the pot  {:>6} ms",
            o.name, o.exploitability_pct, o.ms
        );
    }
    assert!(get("full re-solve") < 0.2);
    assert!(
        get("resolve gadget") <= get("unsafe") + 0.2,
        "the gadget is not worse than unsafe re-solving"
    );
}

#[test]
#[ignore]
fn safe_resolving_exploitability() {
    let r = safe::ranges();
    let spots: Vec<(&str, usize)> = vec![
        ("Kh7d2c5s9h", 3),
        ("Ah9s6s3d2c", 3),
        ("Kh7d2c5s", 2),
        ("9s8s3dQh", 2),
    ];
    for (board, street) in spots {
        for x in if street == 3 {
            vec![0.5, 1.25]
        } else {
            vec![0.5]
        } {
            let (out, pot) = safe::experiment(board, street, x, &r, 0.01);
            println!(
                "{board} ({}) human bets {:.0}% of {pot} (off-tree; menu 33/75%):",
                if street == 3 {
                    "river"
                } else {
                    "turn, river checked down"
                },
                x * 100.0
            );
            for o in &out {
                println!(
                    "    {:<44} {:>8.3}% of the pot  {:>6} ms",
                    o.name, o.exploitability_pct, o.ms
                );
            }
        }
    }
}

/// One re-solve mode per test (independent games, side by side under nextest; as one test it was among the suite's
/// slowest).
fn off_tree_sizes_get_safe_resolves(mode: &str) {
    let _dir = dir();
    let mut st = settings(60.0, 40);
    st.resolve = mode.into();
    let s = run(st, 77, 6, "odd_size");
    let decisions: Vec<_> = s
        .hands
        .iter()
        .chain(s.current.iter())
        .flat_map(|h| h.human.iter())
        .collect();
    let safe = decisions
        .iter()
        .filter(|d| d.source.contains("safe re-solve"))
        .count();
    // An off-tree size answered by a safe re-solve is reviewed in the solve it protects, with
    // the human's size added as the last action (theta's frequency 0).
    let off = decisions
        .iter()
        .filter(|d| {
            d.street > 0
                && d.street != 2
                && d.chosen == d.actions.len() - 1
                && d.actions[d.chosen].frequency == 0.0
                && d.chosen_label.starts_with("Bet")
        })
        .count();
    println!("{mode}: {} decisions, {off} off-tree bets answered by safe re-solves, {safe} later decisions read from them", decisions.len());
    if mode == "unsafe" {
        assert_eq!(safe, 0);
    } else {
        assert!(
            off > 0,
            "the policy's off-tree bets went through the gadget"
        );
    }
    // Every decision has finite EVs and its chosen action.
    for d in &decisions {
        assert!(d.actions.iter().all(|a| a.ev_bb.is_finite()));
        assert!(d.chosen < d.actions.len());
    }
}

#[test]
fn off_tree_sizes_get_safe_resolves_resolve() {
    off_tree_sizes_get_safe_resolves("resolve");
}

#[test]
fn off_tree_sizes_get_safe_resolves_refined() {
    off_tree_sizes_get_safe_resolves("refined");
}

#[test]
fn off_tree_sizes_get_safe_resolves_unsafe() {
    off_tree_sizes_get_safe_resolves("unsafe");
}

// ---------------------------------------------------------------- tournament mode

fn tourney(t: serde_json::Value) -> Settings {
    serde_json::from_value(json!({"iterations": 15, "tournament": t})).unwrap()
}

/// Play the current hand to its end with a policy.
fn finish(s: &mut Session, policy: &str) {
    while !s.current.as_ref().unwrap().finished {
        let mv = auto_move(s, policy).unwrap();
        s.act(mv).unwrap();
    }
}

#[test]
fn tournament_levels_by_hands_and_antes_change() {
    let _dir = dir();
    let st = tourney(json!({"starting_stack": 3000, "level_hands": 2,
        "levels": [{"sb": 10, "bb": 20, "ante": 0}, {"sb": 15, "bb": 30, "ante": 30, "ante_type": "bb"}, {"sb": 25, "bb": 50, "ante": 5, "ante_type": "regular"}]}));
    let mut s = Session::new(st, 5).unwrap();
    let mut seen = vec![];
    for _ in 0..6 {
        s.deal().unwrap();
        let h = s.current.as_ref().unwrap();
        let antes: Vec<(usize, i64)> = h
            .table
            .log
            .iter()
            .filter(|a| a.kind == theta_play::rules::Kind::Ante)
            .map(|a| (a.seat, a.amount))
            .collect();
        seen.push((h.level, h.table.structure.big_blind, antes.clone()));
        if h.level == 1 {
            assert_eq!(antes, vec![(1 - h.table.button, 30)], "the BB ante");
        }
        if h.level == 2 {
            assert_eq!(antes.len(), 2, "regular antes from both");
        }
        // Chips carry over: the hand starts with the match's stacks.
        let m = s.tournament.as_ref().unwrap();
        assert_eq!(h.table.start, m.stacks);
        finish(&mut s, "call");
        let m = s.tournament.as_ref().unwrap();
        assert_eq!(m.stacks[0] + m.stacks[1], 6000, "no chips appear or vanish");
        if m.winner.is_some() {
            break;
        }
    }
    let levels: Vec<usize> = seen.iter().map(|x| x.0).collect();
    assert_eq!(
        &levels[..levels.len().min(6)],
        &[0, 0, 1, 1, 2, 2][..levels.len().min(6)]
    );
    // The hand history records the level.
    let hh = &s.hands.last().unwrap().result.as_ref().unwrap().history;
    assert!(
        hh.contains("Level II (15/30)")
            || hh.contains("Level III (25/50)")
            || hh.contains("Level I (10/20)")
    );
    let st = theta_play::stats(&s);
    assert!(st["tournament"]["by_level"].as_array().unwrap().len() >= 2);
}

#[test]
fn tournament_levels_by_time_with_pause() {
    let _dir = dir();
    let st = tourney(json!({"preset": "hyper", "count_thinking": true}));
    let mut s = Session::new(st, 6).unwrap();
    s.clock = Some(1_000_000);
    // Rebuild the clock's start under the injected clock.
    s.tournament.as_mut().unwrap().last_ms = 1_000_000;
    s.deal().unwrap();
    assert_eq!(s.current.as_ref().unwrap().level, 0);
    finish(&mut s, "call");
    // Pause for an hour: the level clock does not move; nothing can be played.
    s.pause(true).unwrap();
    s.clock = Some(1_000_000 + 3_600_000);
    assert!(s.deal().is_err(), "paused");
    s.pause(false).unwrap();
    s.deal().unwrap();
    assert_eq!(
        s.current.as_ref().unwrap().level,
        0,
        "paused time does not count"
    );
    finish(&mut s, "call");
    // Three minutes of play later: level 2.
    s.clock = Some(1_000_000 + 3_600_000 + 181_000);
    s.deal().unwrap();
    assert_eq!(s.current.as_ref().unwrap().level, 1);
    assert_eq!(s.current.as_ref().unwrap().table.structure.big_blind, 30);
}

#[test]
fn tournament_ends_when_a_player_busts() {
    let _dir = dir();
    let st = tourney(
        json!({"starting_stack": 400, "level_hands": 50, "levels": [{"sb": 50, "bb": 100, "ante": 0}]}),
    );
    let mut s = Session::new(st, 8).unwrap();
    let mut hands = 0;
    loop {
        s.deal().unwrap();
        hands += 1;
        finish(&mut s, "raise_pot");
        let m = s.tournament.as_ref().unwrap();
        if let Some(w) = m.winner {
            assert_eq!(m.stacks[w], 800);
            assert_eq!(m.stacks[1 - w], 0);
            break;
        }
        assert!(hands < 200, "someone busts");
    }
    assert!(s.deal().unwrap_err().to_string().contains("match is over"));
}

#[test]
fn tournament_blueprints_by_depth_and_ante() {
    use theta_play::session::blueprint_structure;
    let c = |x: &str| theta_postflop::cards::parse_card(x).unwrap();
    let t = |sb: i64, bb: i64, ante: i64, at: AnteType, stacks: [i64; 2]| {
        let s = Structure {
            stack: 0,
            small_blind: sb,
            big_blind: bb,
            ante,
            ante_type: at,
        };
        Table::with_stacks(
            s,
            0,
            [[c("As"), c("Ks")], [c("Qh"), c("Qd")]],
            [c("2c"), c("7d"), c("9h"), c("Tc"), c("3s")],
            stacks,
        )
    };
    // The same depth and ante in other chips: the same blueprint.
    let a = blueprint_structure(&t(10, 20, 0, AnteType::None, [400, 900]));
    let b = blueprint_structure(&t(50, 100, 0, AnteType::None, [2000, 2000]));
    assert_eq!(a, b);
    assert_eq!(a.stack, 20 * 200);
    // Every big blind under 25bb is its own depth; an ante is its own key.
    assert_ne!(
        blueprint_structure(&t(10, 20, 0, AnteType::None, [420, 900])),
        a
    );
    assert_ne!(
        blueprint_structure(&t(10, 20, 20, AnteType::Bb, [400, 900])),
        a
    );
    assert_ne!(
        blueprint_structure(&t(10, 20, 20, AnteType::Bb, [400, 900])),
        blueprint_structure(&t(10, 20, 20, AnteType::Regular, [400, 900]))
    );
    // 37bb and 38bb share the 35bb... no: 37.0 rounds to 35, 38 to 40.
    assert_eq!(
        blueprint_structure(&t(10, 20, 0, AnteType::None, [740, 900])).stack,
        35 * 200
    );
}

/// Latency of Play's safe re-solves at the default 3 s budget (the human bets sizes theta's
/// trees lack): every postflop solve's time, by street. results/play_2026-12-14.md.
#[test]
#[ignore]
fn safe_resolve_latency() {
    let _dir = dir();
    let mut st = settings(100.0, 1);
    st.iterations = None;
    let s = run(st, 31, 8, "odd_size");
    for h in s.hands.iter().chain(s.current.iter()) {
        for (street, ms, it, ex) in &h.solve_ms {
            println!(
                "hand {} street {street}: {ms} ms, {it} iterations, {ex}% of the pot",
                h.number
            );
        }
        for w in &h.wait_ms {
            println!("hand {} answer at street {}: {} ms", h.number, w.0, w.1);
        }
    }
}

/// The BB-ante default is blind first (the owner 2026-12-16): the live preset, a level's "bb" and
/// "bb_blind_first" post the big blind first; "bb_ante_first" keeps the ante first. A big blind with
/// 1.5bb at a 1bb blind + 1bb ante posts a live blind by default and the whole ante ante-first.
#[test]
fn bb_ante_default_is_blind_first() {
    use theta_play::rules::{AnteType, Kind};
    let _dir = dir();
    let live: Settings = serde_json::from_value(json!({"ante": "live"})).unwrap();
    assert_eq!(live.structure().ante_type, AnteType::Bb);
    assert!(
        live.ante_text().contains("after the blind"),
        "{}",
        live.ante_text()
    );
    let preset = theta_play::tournament::preset("live").unwrap();
    assert!(preset.levels.iter().all(|l| l.ante_type == AnteType::Bb));
    for (kind, blind_first) in [
        ("bb", true),
        ("bb_blind_first", true),
        ("bb_ante_first", false),
    ] {
        let st = tourney(json!({"starting_stack": 300, "level_hands": 5,
            "levels": [{"sb": 100, "bb": 200, "ante": 200, "ante_type": kind}]}));
        let mut s = Session::new(st, 3).unwrap();
        s.deal().unwrap();
        let t = &s.current.as_ref().unwrap().table;
        let bb = 1 - t.button;
        let posted = |k: Kind| {
            t.log
                .iter()
                .find(|a| a.kind == k && a.seat == bb)
                .map(|a| a.amount)
        };
        if blind_first {
            assert_eq!(
                (posted(Kind::BigBlind), posted(Kind::Ante)),
                (Some(200), Some(100)),
                "{kind}: a live blind"
            );
        } else {
            assert_eq!(
                (posted(Kind::Ante), posted(Kind::BigBlind)),
                (Some(200), Some(100)),
                "{kind}: the whole ante"
            );
        }
    }
}

/// Blinds in the UI's one compact form (the owner 2026-12-18): BB ante `100/200(200)`, an ante from everyone
/// `100(25)/200(25)`, none `100/200`; the presets of `play_structures` carry it for every level.
#[test]
fn blinds_in_the_compact_form() {
    use theta_play::rules::AnteType;
    use theta_play::session::blinds_text;
    // (The app's blindsOf is held to the same table.)
    let table: serde_json::Value = serde_json::from_str(include_str!("../../theta-server/tests/data/blinds.json")).unwrap();
    for row in table.as_array().unwrap() {
        let number = |name: &str| row[name].as_i64().unwrap();
        let who_posts = match row["payer"].as_str().unwrap() {
            "all" => vec![AnteType::Regular],
            "bb" => vec![AnteType::Bb, AnteType::BbAnteFirst],
            _ => vec![AnteType::None, AnteType::Bb],
        };
        for ante_type in who_posts {
            assert_eq!(blinds_text(number("sb"), number("bb"), number("ante"), ante_type), row["text"].as_str().unwrap());
        }
    }
    assert_eq!(blinds_text(100, 200, 50, AnteType::None), "100/200");
    let v = theta_play::play_structures(&serde_json::json!({}))
        .unwrap()
        .json;
    let live = v["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "live")
        .unwrap();
    assert_eq!(live["levels"][0]["blinds"], "100/200(200)");
    assert_eq!(live["levels"][0]["stack_bb"], 100.0);
    let turbo = v["presets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "turbo")
        .unwrap();
    assert_eq!(turbo["levels"][0]["blinds"], "10/20");
    assert_eq!(turbo["starting_stack"], 1500);
}

/// Theta's thinking time can end between two exploitability checks: the exploitability a solve returns is that of the
/// strategy it returns, not of the last check's (results/late_jumps_2026-12-24).
#[test]
fn a_deadline_between_checks_measures_the_answer() {
    use std::time::{Duration, Instant};
    use theta_play::flop::FlopGame;
    use theta_play::tree::{self, Menu};
    use theta_postflop::settle::{Settle, SettleConfig};
    let (root, r) = (river_root(), wide());
    let menu = Menu {
        bets: vec![0.33, 0.75],
        raises: vec![0.6],
        cap: 3,
    };
    let (mut exact, mut matrix) = (0, 0);
    // Longer and longer deadlines until three stops fell between two checks.
    for ms in (2..2000).step_by(7) {
        if exact == 3 {
            break;
        }
        let mut g = ExactGame::build(&root, [&r, &r], &[], false).unwrap();
        let ex = g.solve(0.0, 100_000, Some(Instant::now() + Duration::from_millis(ms))).unwrap().average;
        let true_ex = g.game.exploitability_fast().0 / g.game.cfg.pot * 100.0;
        let it = g.game.iteration;
        assert_eq!(ex.to_bits(), true_ex.to_bits(), "exact: stopped at {it}");
        exact += (it > 10 && !it.is_multiple_of(10)) as u32;
    }
    for ms in (5..4000).step_by(23) {
        if matrix == 3 {
            break;
        }
        let tr = tree::build(&root, &|t: &Table| tree::postflop_menu(t, &menu), &[], &|_: &Table| 0.0);
        let mut g = FlopGame::new(root.board(), [&r, &r], tr, 1).unwrap();
        let mut off = Settle::new(SettleConfig::OFF);
        let end = Instant::now() + Duration::from_millis(ms);
        let ex = theta_play::solve::run(&mut g, 0.0, Rule::Average, 100_000, Some(end), 4, &mut off).unwrap().average;
        let it = g.game.iteration;
        assert_eq!(ex.to_bits(), g.game.exploitability().to_bits(), "matrix: stopped at {it}");
        matrix += (it > 4 && !it.is_multiple_of(4)) as u32;
    }
    assert!(exact == 3 && matrix == 3, "too few stops between two checks: {exact}, {matrix}");
}
