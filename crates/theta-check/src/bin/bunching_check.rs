//! bunching_check: theta's bunching weights (`theta_postflop::bunching`, Exact and Separable)
//! against postflop-solver's `BunchingData` on a river and a turn spot (the trees of theta-check's
//! `river_srp` / `turn_srp`, solved to 0.3 % of the pot).
//!
//!   cargo run --release -p theta-check --bin bunching_check [river|turn] [folded players 1..3]
//!   THETA_BUNCHING_CHECKDOWN=1 ... (no bets: compares the weights alone)
//!
//! postflop-solver takes at most four folded players (four need 3.4 GB), so the check stops at
//! three. Printed per engine: OOP's value (% of the pot), exploitability, OOP's root
//! frequencies, time; then theta vs postflop-solver: value difference and combo-weighted mean
//! |per-hand EV difference| (% of the pot).

use std::collections::HashMap;
use std::time::Instant;

use postflop_solver as pf;
use theta_postflop::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, parse_board};
use theta_postflop::range::Range;
use theta_postflop::solver::{average, BuildOptions};
use theta_postflop::tree::{Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
/// Folding ranges (everything an early, middle and late opener folds; high-to-low for
/// postflop-solver's parser).
const FOLDS: [&str; 3] = [
    "66-22,A9s-A2s,K9s-K2s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,ATo-A2o,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "44-22,A6s-A2s,K8s-K2s,Q9s-Q2s,J9s-J2s,T8s-T2s,92s+,82s+,72s+,62s+,52s+,42s+,32s,A9o-A2o,KTo-K2o,QJo-Q2o,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
    "22,A3s-A2s,K6s-K2s,Q8s-Q2s,J7s-J2s,T6s-T2s,95s-92s,85s-82s,74s-72s,63s-62s,52s,42s,32s,A7o-A2o,K9o-K2o,QTo-Q2o,JTo-J2o,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o",
];
const TARGET: f64 = 0.003;
const MAX_ITERS: u32 = 2000;

/// `THETA_BUNCHING_CHECKDOWN=1`: no bets (the EVs are then the weights' equities alone, a sharp
/// test of the weights: no solving noise).
fn checkdown() -> bool {
    theta_runtime::environment::BUNCHING_CHECKDOWN.on()
}

fn canon(s: &str) -> String {
    let (a, b) = (&s[0..2], &s[2..4]);
    if a < b {
        format!("{a}{b}")
    } else {
        format!("{b}{a}")
    }
}

struct Out {
    secs: f64,
    prep: f64,
    iters: u32,
    expl: f64,
    value: f64,
    hand_ev: [HashMap<String, (f64, f64)>; 2],
    root: Vec<(String, f64)>,
}

fn theta(board: &str, k: usize, method: Option<BunchingMethod>) -> Out {
    let sizes = if checkdown() {
        StreetSizes {
            bet: vec![],
            raise: vec![],
            reraise: vec![],
            donk: None,
            allin: false,
        }
    } else {
        StreetSizes {
            bet: vec![33.0, 75.0],
            raise: vec![],
            reraise: vec![],
            donk: None,
            allin: true,
        }
    };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: 2000.0,
        sizes: [
            [sizes.clone(), sizes.clone(), sizes.clone()],
            [sizes.clone(), sizes.clone(), sizes],
        ],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let (ro, ri) = (
        Range::parse(BB_DEF).unwrap(),
        Range::parse(BTN_OPEN).unwrap(),
    );
    let mut g = Game::with_options(cfg, [&ro, &ri], BuildOptions::default()).unwrap();
    let t0 = Instant::now();
    if let Some(m) = method {
        let folded: Vec<Range> = (0..k).map(|i| Range::parse(FOLDS[i]).unwrap()).collect();
        let b = Bunching::new(&folded, &g.cfg.board, m).unwrap();
        g.set_bunching(&b).unwrap();
        println!(
            "    theta {m:?}: tables {} MB, game weights {} MB",
            b.memory_bytes() >> 20,
            g.bunching().unwrap().memory_bytes() >> 20
        );
    }
    let prep = t0.elapsed().as_secs_f64();
    let t0 = Instant::now();
    let mut it = 0;
    let mut expl = f64::MAX;
    while it < MAX_ITERS {
        g.iterate();
        it += 1;
        if it % 10 == 0 {
            expl = g.exploitability_fast().0;
            if expl <= TARGET * 1000.0 {
                break;
            }
        }
    }
    let secs = t0.elapsed().as_secs_f64();
    let ev = g.ev_fast();
    let mut hand_ev: [HashMap<String, (f64, f64)>; 2] = [HashMap::new(), HashMap::new()];
    for (p, by_hand) in hand_ev.iter_mut().enumerate() {
        let evs = g.hand_evs_fast(p);
        for (i, &(a, b)) in g.t.hands[p].iter().enumerate() {
            by_hand.insert(
                canon(&(card_str(a) + &card_str(b))),
                (evs[i], g.t.weights[p][i] as f64),
            );
        }
    }
    let mut root = vec![];
    g.expand_isomorphic();
    if let Node::Action(a) = &g.root {
        let n = g.t.hands[a.player].len();
        let st = average(&a.strat_sum, a.actions.len(), n);
        let w = &g.t.weights[a.player];
        let tw: f64 = w.iter().map(|&x| x as f64).sum();
        for (k, act) in a.actions.iter().enumerate() {
            let f: f64 = (0..n)
                .map(|h| st[k * n + h] as f64 * w[h] as f64)
                .sum::<f64>()
                / tw;
            root.push((format!("{act:?}"), f));
        }
    }
    Out {
        secs,
        prep,
        iters: it,
        expl: 100.0 * expl / 1000.0,
        value: 100.0 * ev[0] / 1000.0,
        hand_ev,
        root,
    }
}

fn postflop(board: &str, k: usize, bunching: bool) -> Out {
    let sizes = if checkdown() {
        pf::BetSizeOptions::try_from(("", "")).unwrap()
    } else {
        pf::BetSizeOptions::try_from(("33%,75%,a", "a")).unwrap()
    };
    let cards: Vec<&str> = (0..board.len() / 2)
        .map(|i| &board[2 * i..2 * i + 2])
        .collect();
    let (state, turn, river) = match cards.len() {
        4 => (
            pf::BoardState::Turn,
            pf::card_from_str(cards[3]).unwrap(),
            pf::NOT_DEALT,
        ),
        _ => (
            pf::BoardState::River,
            pf::card_from_str(cards[3]).unwrap(),
            pf::card_from_str(cards[4]).unwrap(),
        ),
    };
    let flop = pf::flop_from_str(&cards[..3].concat()).unwrap();
    let card_config = pf::CardConfig {
        range: [BB_DEF.parse().unwrap(), BTN_OPEN.parse().unwrap()],
        flop,
        turn,
        river,
    };
    let tree_config = pf::TreeConfig {
        initial_state: state,
        starting_pot: 1000,
        effective_stack: 2000,
        rake_rate: 0.0,
        rake_cap: 0.0,
        flop_bet_sizes: [sizes.clone(), sizes.clone()],
        turn_bet_sizes: [sizes.clone(), sizes.clone()],
        river_bet_sizes: [sizes.clone(), sizes],
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: 0.0,
        force_allin_threshold: 0.0,
        merging_threshold: 0.0,
    };
    let tree = pf::ActionTree::new(tree_config).unwrap();
    let mut g = pf::PostFlopGame::with_config(card_config, tree).unwrap();
    let t0 = Instant::now();
    if bunching {
        let folded: Vec<pf::Range> = (0..k).map(|i| FOLDS[i].parse().unwrap()).collect();
        let mut data = pf::BunchingData::new(&folded, flop).unwrap();
        data.process(false);
        g.set_bunching_effect(&data).unwrap();
    }
    let prep = t0.elapsed().as_secs_f64();
    g.allocate_memory(false);
    let t0 = Instant::now();
    let mut it = 0;
    let mut expl = f32::MAX;
    while it < MAX_ITERS {
        pf::solve_step(&g, it);
        it += 1;
        if it % 10 == 0 {
            expl = pf::compute_exploitability(&g);
            if (expl as f64) <= TARGET * 1000.0 {
                break;
            }
        }
    }
    pf::finalize(&mut g);
    let secs = t0.elapsed().as_secs_f64();
    g.back_to_root();
    g.cache_normalized_weights();
    let mut hand_ev: [HashMap<String, (f64, f64)>; 2] = [HashMap::new(), HashMap::new()];
    let mut value = 0.0;
    for (p, by_hand) in hand_ev.iter_mut().enumerate() {
        let ev = g.expected_values(p);
        let w = g.normalized_weights(p);
        let names = pf::holes_to_strings(g.private_cards(p)).unwrap();
        if p == 0 {
            value = pf::compute_average(&ev, w) as f64;
        }
        let raw = g.weights(p);
        for (i, nm) in names.iter().enumerate() {
            by_hand.insert(canon(nm), (ev[i] as f64, raw[i] as f64));
        }
    }
    let acts = g.available_actions();
    let st = g.strategy();
    let n = g.private_cards(0).len();
    let w = g.normalized_weights(0);
    let tw: f64 = w.iter().map(|&x| x as f64).sum();
    let root = acts
        .iter()
        .enumerate()
        .map(|(k, a)| {
            (
                format!("{a:?}"),
                (0..n)
                    .map(|h| st[k * n + h] as f64 * w[h] as f64)
                    .sum::<f64>()
                    / tw,
            )
        })
        .collect();
    Out {
        secs,
        prep,
        iters: it,
        expl: 100.0 * expl as f64 / 1000.0,
        value: 100.0 * value / 1000.0,
        hand_ev,
        root,
    }
}

fn show(name: &str, o: &Out) {
    println!(
        "  {name:24} {:4} iters  prep {:6.2}s  solve {:7.2}s  expl {:.3}%  OOP value {:.3}%  root: {}",
        o.iters,
        o.prep,
        o.secs,
        o.expl,
        o.value,
        o.root.iter().map(|(a, f)| format!("{a} {:.1}%", 100.0 * f)).collect::<Vec<_>>().join(", ")
    );
}

/// Combo-weighted mean |per-hand EV difference|, % of the pot (EV in chips, pot 1000).
fn hand_diff(a: &Out, b: &Out, p: usize) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for (k, &(ev, w)) in &a.hand_ev[p] {
        if let Some(&(ev2, _)) = b.hand_ev[p].get(k) {
            if ev.is_finite() && ev2.is_finite() {
                num += w * (ev - ev2).abs();
                den += w;
            }
        }
    }
    100.0 * num / den / 1000.0
}

fn main() {
    theta_runtime::environment::start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let streets: Vec<&str> = if args.is_empty() {
        vec!["river", "turn"]
    } else {
        vec![args[0].as_str()]
    };
    let ks: Vec<usize> = args
        .get(1)
        .map(|s| vec![s.parse().unwrap()])
        .unwrap_or(vec![1, 2, 3]);
    let mut ok = true;
    for street in streets {
        let board = if street == "river" {
            "Kh7d2c5s9h"
        } else {
            "Kh7d2c5s"
        };
        println!(
            "== {street} {board}: BB (OOP) vs BTN, pot 1000, stack 2000, bets 33/75 % + all-in"
        );
        let base_t = theta(board, 0, None);
        let base_p = postflop(board, 0, false);
        show("theta no bunching", &base_t);
        show("pf no bunching", &base_p);
        for &k in &ks {
            println!(" -- {k} folded player(s)");
            let p = postflop(board, k, true);
            show("postflop-solver", &p);
            for m in [
                BunchingMethod::Exact,
                BunchingMethod::Separable,
                BunchingMethod::Marginal,
            ] {
                let t = theta(board, k, Some(m));
                show(&format!("theta {m:?}"), &t);
                let dv = (t.value - p.value).abs();
                let tol = t.expl + p.expl + 0.1;
                let pass = dv <= tol;
                ok &= pass;
                println!(
                    "    vs postflop-solver: value diff {dv:.3}% (allowed {tol:.3}) {}; per-hand EV |diff| OOP {:.3}% IP {:.3}%; bunching effect on the value: theta {:+.3}% pf {:+.3}%",
                    if pass { "PASS" } else { "FAIL" },
                    hand_diff(&t, &p, 0),
                    hand_diff(&t, &p, 1),
                    t.value - base_t.value,
                    p.value - base_p.value
                );
            }
        }
    }
    if !ok {
        std::process::exit(1);
    }
}
