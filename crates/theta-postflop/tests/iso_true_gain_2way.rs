//! The true gain of a 2-way answer solved with suits reduced: the answer written out on the full tree
//! (`Game::expand_isomorphic`) and measured there. A reduced tree's own gain assumes suit twins play alike.
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::KernelOptions;
use theta_postflop::payoff::TerminalKind;
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game};
use theta_postflop::tree::TreeConfig;

const OOP: &str = "AA,AK,AQ,KQ,QJ,JT,99,T9s,65s,A5s,77";
const IP: &str = "KQ,QJ,JT,T9,77,AJ,AK,88,66,QT,A8s,54s,KJ";

/// Pot 10, `stack` behind (IP covers), no ante (the dead money is the pot); bets of 33 % and 100 %, raises of 100 %, all in, cap 3.
fn game(board: &str, stack: f64, model: &str, bits: u32, iso: bool) -> Game {
    game_of(board, stack, model, bits, iso, OOP)
}

fn game_of(board: &str, stack: f64, model: &str, bits: u32, iso: bool, oop: &str) -> Game {
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 10.0, eff_stack: stack, cap: 3, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if board.replace(' ', "").len() == 6 { vec![75.0] } else { vec![33.0, 100.0] };
            cfg.sizes[p][st].raise = vec![100.0];
        }
    }
    if board.replace(' ', "").len() == 6 {
        cfg.cap = 1;
    }
    let (o, i) = (Range::parse(oop).unwrap(), Range::parse(IP).unwrap());
    let mut g = Game::with_options(cfg, [&o, &i], BuildOptions { compressed: bits == 16, isomorphic: iso }).unwrap();
    let start = [stack, 1.2 * stack];
    match model {
        "chip EV" => {}
        "ICM" => g.set_icm(start, &[20.0, 45.0, 110.0, 35.0], &[40.0, 25.0, 15.0, 10.0, 6.0, 4.0]).unwrap(),
        "satellite" => g.set_icm(start, &[20.0, 45.0, 110.0, 35.0], &[100.0, 100.0, 100.0, 100.0]).unwrap(),
        // The size of the prizes against the pot: a small pot late in a big field.
        "ICM, small pot" => g.set_icm([2000.0, 2100.0], &[900.0, 1800.0, 3100.0], &[4000.0, 2500.0, 1500.0, 1000.0, 600.0]).unwrap(),
        "bounty" => g
            .set_terminal_values(start, |t| {
                let pay = [40.0, 25.0, 15.0, 10.0, 6.0, 4.0];
                let bounty = [12.0, 4.0];
                [0, 1].map(|p| {
                    [0, 1, 2].map(|o| {
                        let mut s = t.stacks[o].to_vec();
                        s.extend([20.0, 45.0, 110.0, 35.0]);
                        let beaten = t.kind == TerminalKind::Showdown && t.stacks[o][1 - p] <= 0.0;
                        theta_postflop::payoff::icm_equity(&s, &pay)[p] + if beaten { bounty[1 - p] } else { 0.0 }
                    })
                })
            })
            .unwrap(),
        x => panic!("{x}"),
    }
    g
}

/// What the pot is worth to a player: winning it checked down over losing it.
fn worth(g: &Game) -> f64 {
    match &g.payoff {
        None => 10.0,
        Some(t) => (0..2).map(|p| t.showdown(p, 10.0, [0.0; 2])).map(|v| v[0] - v[1]).fold(0.0, f64::max),
    }
}

fn gain(g: &Game) -> f64 {
    let x = g.exploitability_per_player();
    x[0].max(x[1])
}

/// 2-way answers under tournament payoffs hold on the full tree as they are reported. (The 2-way engine pays whole
/// equities in f32 and does not hold twins together; it never drifted in the runs of
/// results/3way_icm_baseline_2026-12-24, up to 5,000 iterations.)
#[test]
fn a_reduced_2_way_answer_holds_on_the_full_tree() {
    let spots = [("Ks8s4d7d", 50.0, "ICM", 32), ("8s6s5s2s", 12.0, "ICM", 16), ("AsTs6d3d", 100.0, "satellite", 16), ("7s7h7d2c", 25.0, "bounty", 32), ("KsKh4d7c", 50.0, "chip EV", 16)];
    for (board, stack, model, bits) in spots {
        let mut g = game(board, stack, model, bits, true);
        assert!(g.is_isomorphic());
        for _ in 0..200 {
            g.iterate();
        }
        let w = worth(&g);
        let said = 100.0 * gain(&g) / w;
        g.expand_isomorphic();
        let truly = 100.0 * gain(&g) / w;
        assert!((said - truly).abs() < 5e-3 && truly < 1.0, "{board} {stack} {model}, {bits} bits: reported {said:.4} %, true {truly:.4} % of the pot's worth");
    }
}

/// All four of a rank on the board: on the turn every suit stands for every other (six swaps, 24 orders of the suits), so the river has one card a rank; on the river nothing is left to deal.
/// (Twos and threes are in no range: their rivers are one a rank whatever the suits do, as dead cards, until the tree is written out.)
/// With ranges that treat the suits alike, with one that tells hearts apart (three suits are left), and with one hand of one suit nodelocked (no swap is left; f32, as 16 bits take none).
#[test]
fn four_of_a_rank_hold_on_the_full_tree() {
    for (board, rivers) in [("JhJsJcJd", 12), ("JhJsJcJd2s", 0)] {
        for bits in [32, 16] {
            for (what, oop, built) in [("alike", OOP.to_string(), rivers), ("a range with hearts apart", format!("{OOP},AhTh:0.5"), if rivers > 0 { 10 * 2 + 2 } else { 0 }), ("a nodelock on one suit", OOP.to_string(), 4 * rivers)] {
                let nodelock = what == "a nodelock on one suit";
                if nodelock && bits == 16 {
                    continue;
                }
                for model in ["chip EV", "ICM"] {
                    let make = |iso| {
                        let mut g = game_of(board, 25.0, model, bits, iso, &oop);
                        if nodelock {
                            let n = g.t.hands[0].len();
                            let [a, b] = ["Ah", "Ac"].map(|c| theta_postflop::cards::parse_card(c).unwrap());
                            let mask: Vec<bool> = g.t.hands[0].iter().map(|&(x, y)| [(a, b), (b, a)].contains(&(x, y))).collect();
                            assert_eq!(mask.iter().filter(|&&m| m).count(), 1);
                            let na = match theta_postflop::tree::find(&g.root, "r:0").unwrap() {
                                theta_postflop::tree::Node::Action(a) => a.actions.len(),
                                _ => unreachable!(),
                            };
                            // It checks, whatever it is worth.
                            let row: Vec<f32> = (0..na * n).map(|e| f32::from(u8::from(e < n))).collect();
                            g.lock_strategy("r:0", &row, Some(&mask)).unwrap();
                        }
                        (0..300).for_each(|_| g.iterate());
                        g
                    };
                    let what = format!("{board}, {what}, {model}, {bits} bits");
                    let (mut g, full) = (make(true), make(false));
                    assert_eq!(rivers_built(&g.root), built, "{what}: river cards below the first check");
                    let w = worth(&g);
                    let (said, ev) = (100.0 * gain(&g) / w, g.ev_fast());
                    g.expand_isomorphic();
                    let truly = 100.0 * gain(&g) / w;
                    let other = 100.0 * gain(&full) / w;
                    eprintln!("{what}: reported {said:.4} %, true {truly:.4} %, every suit solved {other:.4} %");
                    assert!((said - truly).abs() < 5e-3 && truly < 1.0 && other < 1.0, "{what}: reported {said:.4} %, true {truly:.4} % of the pot's worth, every suit solved {other:.4} %");
                    for p in 0..2 {
                        assert!((ev[p] - full.ev_fast()[p]).abs() <= (said + other) / 100.0 * w + 1e-6, "{what}: {ev:?}, every suit solved {:?}", full.ev_fast());
                    }
                }
            }
        }
    }
}

/// The cards built at the first deal, 0 where none is left.
fn rivers_built(n: &theta_postflop::tree::Node) -> usize {
    use theta_postflop::tree::Node;
    match n {
        Node::Action(a) => a.children.iter().map(rivers_built).find(|&n| n > 0).unwrap_or(0),
        Node::Chance(c) => c.cards.len(),
        _ => 0,
    }
}

/// Measuring run (results/3way_icm_baseline_2026-12-24): BOARD, STACK, MODEL, BITS=16|32, LAST=1 (the low-memory last
/// iterate), AT=iterations, GPU=1 (feature gpu-cubecl).
#[test]
#[ignore = "a measuring run"]
fn measure() {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or(d.into());
    let (board, model, bits, last) = (env("BOARD", "Ks8s4d7d"), env("MODEL", "ICM").replace("_", " "), env("BITS", "32").parse().unwrap(), env("LAST", "0") == "1");
    for k in env("AT", "100,300,1000").split(',').map(|x| x.parse::<u32>().unwrap()) {
        let mut g = game(&board, env("STACK", "50").parse().unwrap(), &model, bits, true);
        assert!(g.is_isomorphic());
        if last {
            g.set_kernel_options(KernelOptions { last_iterate: true, ..Default::default() });
        }
        if env("GPU", "0") == "1" {
            #[cfg(feature = "gpu-cubecl")]
            {
                let (client, _) = theta_postflop::gpu_cubecl::device().unwrap();
                let mut s = theta_postflop::gpu_cubecl::CubeclSolver::new(client, &mut g).unwrap();
                s.iterate(k).unwrap();
                s.write_back(&mut g).unwrap();
            }
            #[cfg(not(feature = "gpu-cubecl"))]
            panic!("GPU=1 needs the feature gpu-cubecl");
        } else {
            for _ in 0..k {
                g.iterate();
            }
        }
        assert!(g.is_isomorphic() || env("GPU", "0") == "1");
        let w = worth(&g);
        let (said, ev) = (gain(&g), g.ev_fast());
        g.expand_isomorphic();
        let (true_gain, ev2) = (gain(&g), g.ev_fast());
        println!("| {board} | {} | {model} | {bits}{} | {k} | {:.4} | {:.4} | {:.4} |", env("STACK", "50"), if last { " last" } else { "" }, 100.0 * said / w, 100.0 * true_gain / w, 100.0 * (ev[0] - ev2[0]).abs().max((ev[1] - ev2[1]).abs()) / w);
    }
}
