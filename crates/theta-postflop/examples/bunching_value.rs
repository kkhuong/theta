//! Does the bunching effect change postflop solutions enough to be worth its cost?
//! (results/bunching_postflop_value_2026-12-23)
//!
//!   cargo run --release -p theta-postflop --example bunching_value -- list
//!   cargo run --release -p theta-postflop --example bunching_value -- run SPOT OUT_DIR [--accuracy PCT] [--max-iters N] [--method separable|marginal]
//!
//!   ... bunching_value -- methods SPOT OUT_DIR [--accuracy PCT] [--max-iters N] [--exact 1]
//!   (the cheap `marginal` model against `separable`: results/bunching_more_spots_2026-12-23)
//!
//! Per spot: solve the game without bunching (S) and with theta's 8-max default folding ranges (B) to the same
//! accuracy, then play S's strategy in B (nodelock S's average strategy at every decision of one player, all runouts,
//! and measure the other player's exact best response in B; no solving) and compare with B's own equilibrium.
//! Method: as `tree_study` (the same lock-and-best-response measure). Chip EV, no ante, 1 bb = 10 chips.
//! The trees are the quality suite's `bunching_srp_Kh7d2c` menu: flop bet 33 %, turn and river bet 75 %, raises all-in,
//! for both players, cap 4, bets in hundredths of a chip (exact sizes), suit-isomorphic f32 DCFR build.

use std::io::Write;
use std::time::Instant;

use serde_json::{json, Value};
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
use theta_postflop::cards::{parse_board, rank, suit};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: f64 = 10.0;

const BB_VS_BTN: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const BB_3BET_VS_BTN: &str = "TT+,AJs+,KQs,AQo+,A5s-A2s,KTs-KJs,QTs+,JTs,T9s,98s,87s,76s,65s";
const BTN_CALL_3BET: &str = "77-QQ,A9s-AQs,KTs+,QTs+,JTs,T9s,98s,87s,AJo-AQo,KQo";

const CO_OPEN: &str = "22+,A2s+,K8s+,Q9s+,J9s+,T8s+,97s+,87s,76s,65s,ATo+,KJo+,QJo";
// Written for this study (no solved source): an early open, the BB's flats against it, and a blind battle.
const U8_OPEN: &str = "55+,A2s+,KTs+,QTs+,JTs,T9s,98s,AJo+,KQo";
const BB_VS_U8: &str = "QQ-22,AQs-A2s,K9s+,Q9s+,J9s+,T8s+,97s+,86s+,75s+,65s,54s,AQo-ATo,KJo+,QJo";
const SB_OPEN: &str = "22+,A2s+,K4s+,Q7s+,J7s+,T7s+,97s+,86s+,75s+,65s,54s,A5o+,K9o+,Q9o+,J9o+,T9o";
const BB_VS_SB: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q4s,J9s-J6s,T9s-T6s,96s+,85s+,75s+,64s+,53s+,43s,A9o-A2o,KJo-K7o,QJo-Q8o,J8o+,T8o+,98o,87o";

#[derive(Clone)]
struct Spot {
    name: &'static str,
    about: &'static str,
    board: &'static str,
    pot_bb: f64,
    stack_bb: f64,
    oop: &'static str,
    ip: &'static str,
    /// Seats that saw the flop, and the depth of the folding table.
    seats: [&'static str; 2],
    depth: f64,
}

/// A listed spot, or `srp_BOARD` / `3bp_BOARD`: the first study's single-raised or 3-bet pot on any flop.
fn find_spot(name: &str) -> Spot {
    if let Some(s) = SPOTS.iter().find(|s| s.name == name) {
        return s.clone();
    }
    let (kind, board) = name.split_once('_').expect("unknown spot");
    assert!(
        board.len() == 6 && parse_board(board).is_ok(),
        "{name}: not a flop"
    );
    let like = SPOTS
        .iter()
        .find(|s| s.name == format!("{kind}_Kh7d2c"))
        .expect("unknown spot: srp_BOARD or 3bp_BOARD");
    let name: &'static str = Box::leak(name.to_string().into_boxed_str());
    Spot {
        name,
        board: name.split_once('_').unwrap().1,
        ..like.clone()
    }
}

const SPOTS: &[Spot] = &[
    Spot {
        name: "srp_Kh7d2c",
        about: "SRP BTN (2.5bb) vs BB, 100bb, 8-max, no ante",
        board: "Kh7d2c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_6s5s4d",
        about: "SRP BTN (2.5bb) vs BB, 100bb, 8-max, no ante",
        board: "6s5s4d",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_8d8c3h",
        about: "SRP BTN (2.5bb) vs BB, 100bb, 8-max, no ante",
        board: "8d8c3h",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "3bp_Kh7d2c",
        about: "3-bet pot BB (3-bets to 11bb) vs BTN call, 100bb, 8-max, no ante",
        board: "Kh7d2c",
        pot_bb: 22.5,
        stack_bb: 89.0,
        oop: BB_3BET_VS_BTN,
        ip: BTN_CALL_3BET,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    // More spots (2026-12-23, `methods`): textures, positions, depth. Ranges marked (own) are written for this study.
    Spot {
        name: "srp_Ah8d3c",
        about: "SRP BTN vs BB, 100bb",
        board: "Ah8d3c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_QsJs7d",
        about: "SRP BTN vs BB, 100bb",
        board: "QsJs7d",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_Tc9d8h",
        about: "SRP BTN vs BB, 100bb",
        board: "Tc9d8h",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_Kc8c4c",
        about: "SRP BTN vs BB, 100bb",
        board: "Kc8c4c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp_5h4d2c",
        about: "SRP BTN vs BB, 100bb",
        board: "5h4d2c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "co_bb_Jh8d5c",
        about: "SRP CO (2.5bb) vs BB (the BTN defence range), 100bb",
        board: "Jh8d5c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: CO_OPEN,
        seats: ["CO", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "u8_bb_Qh7d3c",
        about: "SRP U8 (2.5bb) vs BB (own ranges), 100bb",
        board: "Qh7d3c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_U8,
        ip: U8_OPEN,
        seats: ["U8", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "sb_bb_Td6s3h",
        about: "SRP SB (3bb) vs BB (own ranges), 100bb",
        board: "Td6s3h",
        pot_bb: 6.0,
        stack_bb: 97.0,
        oop: SB_OPEN,
        ip: BB_VS_SB,
        seats: ["SB", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "sb_bb_As7h4d",
        about: "SRP SB (3bb) vs BB (own ranges), 100bb",
        board: "As7h4d",
        pot_bb: 6.0,
        stack_bb: 97.0,
        oop: SB_OPEN,
        ip: BB_VS_SB,
        seats: ["SB", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "srp20_9s8s4d",
        about: "SRP BTN (2bb) vs BB, 20bb (the 100bb ranges)",
        board: "9s8s4d",
        pot_bb: 4.5,
        stack_bb: 18.0,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        seats: ["BTN", "BB"],
        depth: 20.0,
    },
    Spot {
        name: "3bp_8d8c3h",
        about: "3-bet pot BB (11bb) vs BTN call, 100bb",
        board: "8d8c3h",
        pot_bb: 22.5,
        stack_bb: 89.0,
        oop: BB_3BET_VS_BTN,
        ip: BTN_CALL_3BET,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
    Spot {
        name: "3bp_QsJs7d",
        about: "3-bet pot BB (11bb) vs BTN call, 100bb",
        board: "QsJs7d",
        pot_bb: 22.5,
        stack_bb: 89.0,
        oop: BB_3BET_VS_BTN,
        ip: BTN_CALL_3BET,
        seats: ["BTN", "BB"],
        depth: 100.0,
    },
];

fn config(spot: &Spot) -> TreeConfig {
    let st = |bet: f64| StreetSizes {
        bet: vec![bet],
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let player = || [st(33.0), st(75.0), st(75.0)];
    TreeConfig {
        board: parse_board(spot.board).unwrap(),
        pot: spot.pot_bb * BB,
        eff_stack: spot.stack_bb * BB,
        sizes: [player(), player()],
        cap: 4,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 0.01,
        allin_commit: [0.0; 3],
        runout: Default::default(),
    }
}

fn build(spot: &Spot) -> Game {
    let (o, i) = (
        Range::parse(spot.oop).unwrap(),
        Range::parse(spot.ip).unwrap(),
    );
    Game::with_options(
        config(spot),
        [&o, &i],
        BuildOptions {
            compressed: false,
            isomorphic: true,
        },
    )
    .unwrap()
}

struct Run {
    iterations: u32,
    expl_pct: f64,
    iterate_s: f64,
    check_s: f64,
}

/// Solves to `pct` % of the pot, checked every 10 iterations, at most `max`.
fn solve(g: &mut Game, pct: f64, max: u32) -> Run {
    let target = pct / 100.0 * g.cfg.pot;
    let (mut it, mut iterate_s, mut check_s) = (0u32, 0.0, 0.0);
    loop {
        let t = Instant::now();
        g.iterate();
        iterate_s += t.elapsed().as_secs_f64();
        it += 1;
        if it % 10 == 0 || it >= max {
            let t = Instant::now();
            let e = g.exploitability_fast().0;
            check_s += t.elapsed().as_secs_f64();
            if it % 100 == 0 {
                eprintln!(
                    "  it {it}: {:.3}% pot, {iterate_s:.0}s",
                    e / g.cfg.pot * 100.0
                );
            }
            if e <= target || it >= max {
                return Run {
                    iterations: it,
                    expl_pct: e / g.cfg.pot * 100.0,
                    iterate_s,
                    check_s,
                };
            }
        }
    }
}

fn class_name(a: u8, b: u8) -> String {
    const R: &[u8; 13] = b"23456789TJQKA";
    let (ra, rb) = (rank(a) as usize, rank(b) as usize);
    let (hi, lo) = if ra >= rb { (ra, rb) } else { (rb, ra) };
    if hi == lo {
        format!("{0}{0}", R[hi] as char)
    } else {
        format!(
            "{}{}{}",
            R[hi] as char,
            R[lo] as char,
            if suit(a) == suit(b) { "s" } else { "o" }
        )
    }
}

/// The decision at `path`: (player, action tokens, per-class action mix and weight, overall action frequencies).
struct Decision {
    player: usize,
    tokens: Vec<String>,
    classes: Vec<(String, f64, Vec<f64>)>,
    overall: Vec<f64>,
}

fn decision(g: &Game, path: &str) -> Option<Decision> {
    let (p, row) = g.strategy_at(path).ok()?;
    let tokens = g.children_at(path).ok()?;
    let hands = &g.t.hands[p];
    let w = &g.t.weights[p];
    let nh = hands.len();
    let na = tokens.len();
    let mut by: std::collections::BTreeMap<String, (f64, Vec<f64>)> = Default::default();
    let mut total = vec![0.0; na];
    let mut tw = 0.0;
    for h in 0..nh {
        if g.cfg.board.contains(&hands[h].0) || g.cfg.board.contains(&hands[h].1) {
            continue;
        }
        let wt = w[h] as f64;
        if wt <= 0.0 {
            continue;
        }
        let e = by
            .entry(class_name(hands[h].0, hands[h].1))
            .or_insert((0.0, vec![0.0; na]));
        e.0 += wt;
        tw += wt;
        for k in 0..na {
            let f = row[k * nh + h] as f64;
            e.1[k] += f * wt;
            total[k] += f * wt;
        }
    }
    let classes = by
        .into_iter()
        .map(|(c, (wt, v))| (c, wt, v.iter().map(|x| x / wt).collect()))
        .collect();
    Some(Decision {
        player: p,
        tokens,
        classes,
        overall: total.iter().map(|x| x / tw).collect(),
    })
}

fn round(x: f64, d: i32) -> f64 {
    let m = 10f64.powi(d);
    (x * m).round() / m
}

/// Overall frequencies and the five classes whose mix moved most (total variation distance) from `a` to `b`
/// (classes holding at least 0.5 % of the range only; weight = share of the range's live combos).
fn compare(a: &Decision, b: &Decision) -> Value {
    let tw: f64 = a.classes.iter().map(|c| c.1).sum();
    let mut moves: Vec<(f64, usize)> = vec![];
    for (i, (cn, wt, mix)) in a.classes.iter().enumerate() {
        if wt / tw < 0.005 {
            continue;
        }
        if let Some(j) = b.classes.iter().position(|c| &c.0 == cn) {
            let tv: f64 = 0.5
                * mix
                    .iter()
                    .zip(&b.classes[j].2)
                    .map(|(x, y)| (x - y).abs())
                    .sum::<f64>();
            moves.push((tv, i));
        }
    }
    moves.sort_by(|x, y| y.0.total_cmp(&x.0));
    let top: Vec<Value> = moves
        .iter()
        .take(5)
        .map(|&(tv, i)| {
            let cn = &a.classes[i].0;
            let j = b.classes.iter().position(|c| &c.0 == cn).unwrap();
            let mix = |m: &Vec<f64>| -> Value {
                let mut o = serde_json::Map::new();
                for (t, f) in a.tokens.iter().zip(m) {
                    o.insert(t.clone(), json!(round(f * 100.0, 1)));
                }
                Value::Object(o)
            };
            json!({"class": cn, "range_share_pct": round(a.classes[i].1 / tw * 100.0, 2), "moved_pct": round(tv * 100.0, 1),
                   "no_bunching_pct": mix(&a.classes[i].2), "bunching_pct": mix(&b.classes[j].2)})
        })
        .collect();
    // Mean movement over the whole range (weighted).
    let mut mean_tv = 0.0;
    for (cn, wt, mix) in &a.classes {
        if let Some(j) = b.classes.iter().position(|c| &c.0 == cn) {
            mean_tv += wt / tw
                * 0.5
                * mix
                    .iter()
                    .zip(&b.classes[j].2)
                    .map(|(x, y)| (x - y).abs())
                    .sum::<f64>();
        }
    }
    let fr = |d: &Decision| -> Value {
        let mut o = serde_json::Map::new();
        for (t, f) in d.tokens.iter().zip(&d.overall) {
            o.insert(t.clone(), json!(round(f * 100.0, 1)));
        }
        Value::Object(o)
    };
    json!({"player": if a.player == 0 { "OOP" } else { "IP" }, "actions": a.tokens, "no_bunching_pct": fr(a), "bunching_pct": fr(b),
           "mean_class_movement_pct": round(mean_tv * 100.0, 2), "top5": top})
}

fn decision_paths(g: &Game) -> Vec<(String, String)> {
    let mut v = vec![
        ("OOP at the root".to_string(), "r:0".to_string()),
        ("IP after OOP checks".to_string(), "r:0:c".to_string()),
    ];
    if let Ok(kids) = g.children_at("r:0") {
        if let Some(bet) = kids.iter().find(|t| t.starts_with('b')) {
            v.push((format!("IP facing OOP's {bet}"), format!("r:0:{bet}")));
        }
    }
    if let Ok(kids) = g.children_at("r:0:c") {
        if let Some(bet) = kids.iter().find(|t| t.starts_with('b')) {
            v.push((
                format!("OOP facing IP's {bet} after a check"),
                format!("r:0:c:{bet}"),
            ));
        }
    }
    v
}

fn tables(g: &Game) -> Vec<(String, String, Option<Decision>)> {
    decision_paths(g)
        .into_iter()
        .map(|(l, p)| {
            let d = decision(g, &p);
            (l, p, d)
        })
        .collect()
}

fn run(args: &[String]) {
    let spot = &find_spot(&args[0]);
    let out_dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let (mut pct, mut max, mut method) = (0.3, 1000u32, BunchingMethod::Separable);
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--accuracy" => pct = args[i + 1].parse().unwrap(),
            "--max-iters" => max = args[i + 1].parse().unwrap(),
            "--method" => method = BunchingMethod::parse(&args[i + 1]).unwrap(),
            o => panic!("unknown option {o}"),
        }
        i += 2;
    }
    let pot = spot.pot_bb * BB;
    let method_name = format!("{method:?}").to_lowercase();
    let file = out_dir.join(format!(
        "{}{}.json",
        spot.name,
        if method == BunchingMethod::Separable {
            String::new()
        } else {
            format!("_{method_name}")
        }
    ));
    let common = json!({"spot": spot.name, "about": spot.about, "board": spot.board, "pot_bb": spot.pot_bb, "stack_bb": spot.stack_bb,
        "ante": "none (chip EV; blinds and open only)", "chips_per_bb": BB, "accuracy_pct_of_pot": pct, "max_iterations": max,
        "threads": rayon::current_num_threads(), "oop_range": spot.oop, "ip_range": spot.ip,
        "bunching": {"default": "8max", "in_pot": spot.seats, "depth_bb": spot.depth, "method": method_name, "counting": "auto"},
        "tree": "flop bet 33, turn and river bet 75, raises all-in only, both players, cap 4, chip_unit 0.01, suit-isomorphic f32 DCFR"});

    // 1. Without bunching.
    let mut s = build(spot);
    let s_mem = s.memory_bytes();
    let rs = solve(&mut s, pct, max);
    let (s_expl, s_br) = s.exploitability_fast();
    let s_ev = s.ev_fast();
    eprintln!(
        "{}: no bunching {} it, {:.3}% pot, {:.0}s",
        spot.name, rs.iterations, rs.expl_pct, rs.iterate_s
    );

    // 2. With bunching.
    let (folded, depth) = default_folded("8max", &spot.seats, spot.depth).unwrap();
    let ranges: Vec<Range> = folded.iter().map(|x| x.1.clone()).collect();
    let mut b = build(spot);
    let t0 = Instant::now();
    let bun = Bunching::build(&ranges, &b.cfg.board, method, Counting::Auto).unwrap();
    b.set_bunching(&bun).unwrap();
    let b_prep = t0.elapsed().as_secs_f64();
    let b_mem = b.memory_bytes();
    let rb = solve(&mut b, pct, max);
    let (b_expl, b_br) = b.exploitability_fast();
    let b_ev = b.ev_fast();
    eprintln!(
        "{}: bunching {} it, {:.3}% pot, {:.0}s (prep {b_prep:.1}s)",
        spot.name, rb.iterations, rb.expl_pct, rb.iterate_s
    );

    // 3. Strategy tables, both ways.
    let ts = tables(&s);
    let tb = tables(&b);
    let mut strategies = vec![];
    for ((label, path, ds), (_, _, db)) in ts.iter().zip(tb.iter()) {
        if let (Some(ds), Some(db)) = (ds, db) {
            let mut c = compare(ds, db);
            c["decision"] = json!(label);
            c["path"] = json!(path);
            strategies.push(c);
        }
    }

    // 4. Cross-exploitation: S's strategy in B. Snapshot B's numbers (a lock expands the isomorphic tree).
    let snap = out_dir.join(format!(".{}.b.theta", spot.name));
    theta_postflop::save::save(
        &b,
        "{}",
        std::fs::File::create(&snap).unwrap(),
        Default::default(),
    )
    .unwrap();
    let restore = |b: &mut Game| {
        let mut g = build(spot);
        g.set_bunching(&bun).unwrap();
        theta_postflop::save::install(&mut g, &mut std::fs::File::open(&snap).unwrap()).unwrap();
        *b = g;
    };
    let lock_with_s = |b: &mut Game, p: usize| -> usize {
        let l = b
            .lock_player_with(
                p,
                &|_| false,
                &|n, _avg, _reach| match s.strategy_at(n.path) {
                    Ok((pl, row)) if pl == p => (Some(row), ()),
                    _ => (None, ()),
                },
            )
            .unwrap();
        assert!(
            b.fully_locked(p),
            "the no-bunching strategy was not found at every decision of player {p}"
        );
        l.locked.len()
    };
    let mut cross = vec![];
    let mut loss = [0.0f64; 2];
    for p in 0..2 {
        let n = lock_with_s(&mut b, p);
        let (_, br) = b.exploitability_fast();
        let ev = b.ev_fast();
        loss[p] = br[1 - p] - b_br[1 - p];
        cross.push(json!({"player": if p == 0 { "OOP" } else { "IP" }, "decisions_locked": n, "opponent_br_chips": br[1 - p], "ev_chips": ev,
                          "ev_loss_chips": loss[p], "ev_loss_bb": loss[p] / BB, "ev_loss_pct_pot": loss[p] / pot * 100.0}));
        eprintln!(
            "  {} plays the no-bunching strategy: loses {:.4}bb ({:.3}% pot)",
            if p == 0 { "OOP" } else { "IP" },
            loss[p] / BB,
            loss[p] / pot * 100.0
        );
        restore(&mut b);
    }
    // Both players play S's strategy in B.
    let (n0, n1) = (lock_with_s(&mut b, 0), lock_with_s(&mut b, 1));
    let both_ev = b.ev_fast();
    let (both_expl, _) = b.exploitability_fast();
    let both = json!({"decisions_locked": [n0, n1], "ev_chips": both_ev, "ev_sum_chips": both_ev[0] + both_ev[1],
                      "ev_diff_vs_bunched_equilibrium_bb": [(both_ev[0] - b_ev[0]) / BB, (both_ev[1] - b_ev[1]) / BB],
                      "exploitability_pct_pot": both_expl / pot * 100.0});
    let _ = std::fs::remove_file(&snap);

    // 5. Noise floor: the no-bunching solve run on by half its iterations; how far its own strategy and EV move.
    let tables_before = ts;
    let extra = (rs.iterations / 2).max(50);
    for _ in 0..extra {
        s.iterate();
    }
    let s2_ev = s.ev_fast();
    let (s2_expl, _) = s.exploitability_fast();
    let mut noise = vec![];
    for (label, path, before) in tables_before.iter() {
        if let (Some(d0), Some(d1)) = (before, decision(&s, path)) {
            let mut c = compare(d0, &d1);
            c["decision"] = json!(label);
            noise.push(json!({"decision": label, "mean_class_movement_pct": c["mean_class_movement_pct"], "top5_moved_pct": c["top5"].as_array().map(|a| a.iter().map(|x| x["moved_pct"].clone()).collect::<Vec<_>>())}));
        }
    }

    let d_ev: Vec<f64> = (0..2).map(|p| (b_ev[p] - s_ev[p]) / BB).collect();
    let doc = json!({
        "common": common, "folded_depth_bb": depth, "folded": folded.iter().map(|x| x.0.clone()).collect::<Vec<_>>(),
        "no_bunching": {"iterations": rs.iterations, "exploitability_pct_pot": rs.expl_pct, "exploitability_exact_pct_pot": s_expl / pot * 100.0,
            "iterate_s": rs.iterate_s, "check_s": rs.check_s, "memory_bytes": s_mem, "ev_chips": s_ev, "ev_bb": [s_ev[0] / BB, s_ev[1] / BB], "br_chips": s_br,
            "per_player_gap_bb": [(s_br[0] - s_ev[0]) / BB, (s_br[1] - s_ev[1]) / BB]},
        "bunching": {"iterations": rb.iterations, "exploitability_pct_pot": rb.expl_pct, "exploitability_exact_pct_pot": b_expl / pot * 100.0,
            "iterate_s": rb.iterate_s, "check_s": rb.check_s, "prep_s": b_prep, "memory_bytes": b_mem, "tables_bytes": bun.memory_bytes(), "ev_chips": b_ev,
            "ev_bb": [b_ev[0] / BB, b_ev[1] / BB], "ev_sum_chips": b_ev[0] + b_ev[1], "br_chips": b_br,
            "per_player_gap_bb": [(b_br[0] - b_ev[0]) / BB, (b_br[1] - b_ev[1]) / BB]},
        "ev_difference": {"bb": d_ev, "pct_pot": [d_ev[0] * BB / pot * 100.0, d_ev[1] * BB / pot * 100.0],
            "note": "bunching minus no bunching, per player; the two EVs do not sum to the pot with bunching (ev_sum_chips)"},
        "strategies": strategies,
        "cross_exploitation": {"each_player_plays_no_bunching_strategy_in_bunched_game": cross,
            "loss_bb": [loss[0] / BB, loss[1] / BB], "loss_pct_pot": [loss[0] / pot * 100.0, loss[1] / pot * 100.0],
            "noise_band_bb": [(b_br[1] - b_ev[1]).max(0.0) / BB, (b_br[0] - b_ev[0]).max(0.0) / BB],
            "both_play_no_bunching_strategy": both},
        "noise_floor": {"extra_iterations": extra, "ev_chips_drift": [(s2_ev[0] - s_ev[0]), (s2_ev[1] - s_ev[1])], "exploitability_pct_pot_after": s2_expl / pot * 100.0, "strategy_drift": noise},
        "time_ratio_per_solve": (rb.iterate_s + rb.check_s) / (rs.iterate_s + rs.check_s),
        "time_ratio_per_iteration": (rb.iterate_s / rb.iterations as f64) / (rs.iterate_s / rs.iterations as f64),
    });
    let mut out = std::fs::File::create(&file).unwrap();
    writeln!(out, "{}", serde_json::to_string_pretty(&doc).unwrap()).unwrap();
    eprintln!("{}: wrote {}", spot.name, file.display());
}

/// Is the cheap model enough? One spot solved without bunching (S), with `separable` (B, the reference) and with
/// `marginal` (M), each to the same accuracy; then S's and M's strategies, one player at a time, against a best response
/// in B's game: what playing each costs. Timings: seconds per iteration of the three games, interleaved, 3 rounds.
/// `--exact 1`: also `exact` (E) as the reference for B and M.
fn methods(args: &[String]) {
    let spot = &find_spot(&args[0]);
    let out_dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let opt = |k: &str, d: f64| {
        args.iter()
            .position(|a| a == k)
            .map_or(d, |i| args[i + 1].parse().unwrap())
    };
    let (pct, max, exact) = (
        opt("--accuracy", 0.2),
        opt("--max-iters", 1500.0) as u32,
        opt("--exact", 0.0) > 0.0,
    );
    let pot = spot.pot_bb * BB;
    let (folded, depth) = default_folded("8max", &spot.seats, spot.depth).unwrap();
    let ranges: Vec<Range> = folded.iter().map(|x| x.1.clone()).collect();
    let mut named = vec![
        ("none", None),
        ("marginal", Some(BunchingMethod::Marginal)),
        ("separable", Some(BunchingMethod::Separable)),
    ];
    if exact {
        named.push(("exact", Some(BunchingMethod::Exact)));
    }
    let mut games = vec![];
    let mut rows = serde_json::Map::new();
    for (name, m) in named {
        let mut g = build(spot);
        let t = Instant::now();
        let bun = m.map(|m| Bunching::build(&ranges, &g.cfg.board, m, Counting::Auto).unwrap());
        if let Some(b) = &bun {
            g.set_bunching(b).unwrap();
        }
        let prep = t.elapsed().as_secs_f64();
        let r = solve(&mut g, pct, max);
        let ev = g.ev_fast();
        let br = g.exploitability_fast().1;
        eprintln!(
            "{} {name}: {} it, {:.3}% pot, {:.1}s + checks {:.1}s, prep {prep:.1}s",
            spot.name, r.iterations, r.expl_pct, r.iterate_s, r.check_s
        );
        rows.insert(name.into(), json!({"iterations": r.iterations, "exploitability_pct_pot": r.expl_pct, "iterate_s": r.iterate_s, "check_s": r.check_s, "prep_s": prep,
            "ev_bb": [ev[0] / BB, ev[1] / BB], "gap_bb": [(br[0] - ev[0]) / BB, (br[1] - ev[1]) / BB]}));
        games.push((name, g, bun, br));
    }
    // The strategies as solved, before the timing rounds move them.
    let snap = |name: &str| out_dir.join(format!(".{}.{name}.theta", spot.name));
    for (name, g, _, _) in &games {
        theta_postflop::save::save(
            g,
            "{}",
            std::fs::File::create(snap(name)).unwrap(),
            Default::default(),
        )
        .unwrap();
    }
    let mut per_it: Vec<Vec<f64>> = vec![vec![]; games.len()];
    for round in 0..3 {
        for k in 0..games.len() {
            let i = (k + round) % games.len();
            let n = if games[i].0 == "exact" { 3 } else { 12 };
            let t = Instant::now();
            for _ in 0..n {
                games[i].1.iterate();
            }
            per_it[i].push(t.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
    }
    for ((name, ..), ms) in games.iter().zip(&per_it) {
        rows[*name]["ms_per_iteration"] = json!(ms);
    }
    let load = |bun: &Option<Bunching>, name: &str| {
        let mut g = build(spot);
        if let Some(b) = bun {
            g.set_bunching(b).unwrap();
        }
        theta_postflop::save::install(&mut g, &mut std::fs::File::open(snap(name)).unwrap())
            .unwrap();
        g
    };
    let meta: Vec<(&str, Option<Bunching>, [f64; 2])> =
        games.into_iter().map(|(n, _, b, br)| (n, b, br)).collect();
    // (game played in, strategies tried in it)
    let mut tests = vec![("separable", vec!["none", "marginal"])];
    if exact {
        tests.push(("exact", vec!["none", "marginal", "separable"]));
    }
    let mut losses = vec![];
    for (truth, tried) in tests {
        let (_, bun, base) = meta.iter().find(|m| m.0 == truth).unwrap();
        for name in tried {
            let s = load(&meta.iter().find(|m| m.0 == name).unwrap().1, name);
            let mut lost = [0.0f64; 2];
            for p in 0..2 {
                let mut g = load(bun, truth);
                let l = g.lock_player_with(p, &|_| false, &|n, _avg, _reach| match s
                    .strategy_at(n.path)
                {
                    Ok((pl, row)) if pl == p => (Some(row), ()),
                    _ => (None, ()),
                });
                l.unwrap();
                // A decision left free would keep the reference's own play and make the loss look smaller.
                assert!(
                    g.fully_locked(p),
                    "{name}'s strategy was not found at every decision of player {p}"
                );
                lost[p] = g.exploitability_fast().1[1 - p] - base[1 - p];
            }
            eprintln!(
                "  {name}'s strategy in the {truth} game: OOP loses {:.3}% pot, IP {:.3}% pot",
                lost[0] / pot * 100.0,
                lost[1] / pot * 100.0
            );
            losses.push(json!({"game": truth, "strategy": name, "loss_pct_pot": [lost[0] / pot * 100.0, lost[1] / pot * 100.0], "loss_bb": [lost[0] / BB, lost[1] / BB]}));
        }
    }
    for (name, ..) in &meta {
        let _ = std::fs::remove_file(snap(name));
    }
    let doc = json!({"spot": spot.name, "about": spot.about, "board": spot.board, "pot_bb": spot.pot_bb, "stack_bb": spot.stack_bb, "ante": "none (chip EV)",
        "oop_range": spot.oop, "ip_range": spot.ip, "seats": spot.seats, "folded": folded.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), "folded_depth_bb": depth,
        "accuracy_pct_of_pot": pct, "max_iterations": max, "threads": rayon::current_num_threads(), "solves": rows, "losses": losses,
        "tree": "flop bet 33, turn and river bet 75, raises all-in only, both players, cap 4, chip_unit 0.01, suit-isomorphic f32 DCFR"});
    std::fs::write(
        out_dir.join(format!("{}.json", spot.name)),
        serde_json::to_string_pretty(&doc).unwrap() + "\n",
    )
    .unwrap();
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => SPOTS.iter().for_each(|s| println!("{}  {}  {}", s.name, s.board, s.about)),
        Some("run") if args.len() >= 3 => run(&args[1..]),
        Some("methods") if args.len() >= 3 => methods(&args[1..]),
        _ => eprintln!("usage: bunching_value list | methods SPOT OUT_DIR [--accuracy PCT] [--max-iters N] [--exact 1] | run SPOT OUT_DIR [--accuracy PCT] [--max-iters N] [--method M]"),
    }
}
