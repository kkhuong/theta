//! The b200 flop stall (results/b200_stall_2026-12-23): small reproductions of tree_study's 3bp100_co_btn_t84r tree.
//!
//!   cargo run --release -p theta-postflop --features reference --example b200_stall -- SIZES ITERS [ref|fast] [key=value ...]
//!
//! SIZES: the aggressor's (IP's) flop bets, e.g. 20,25,33,50,70,75,80,100,150,200. Keys: board= pot= stack= (bb)
//! oop= ip= (ranges) every= (print interval) later= (turn/river bets, e.g. 75) fraise= (flop raise %) cap=
//! oopallin=0|1 (OOP's flop all-in raise) dump=PATH (print the menu at a path).
//! Prints the exploitability (% pot) and both players' best-response gains (chips) every `every` iterations.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: f64 = 10.0;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sizes: Vec<f64> = args[0].split(',').map(|x| x.parse().unwrap()).collect();
    let iters: u32 = args[1].parse().unwrap();
    let mode = args
        .get(2)
        .map(String::as_str)
        .unwrap_or("fast")
        .to_string();
    let kv = |k: &str, d: &str| -> String {
        args.iter()
            .skip(3)
            .find_map(|a| a.strip_prefix(&format!("{k}=")).map(str::to_string))
            .unwrap_or_else(|| d.to_string())
    };
    let board = kv("board", "Ts8c4d");
    let pot: f64 = kv("pot", "17.5").parse().unwrap();
    let stack: f64 = kv("stack", "92").parse().unwrap();
    let oop = kv("oop", "77-QQ,ATs-AQs,KJs+,QJs,JTs,T9s,AJo-AQo,KQo");
    let ip = kv(
        "ip",
        "TT+,AJs+,KQs,AKo,A5s-A3s,KTs-KJs,QTs+,JTs,T9s,98s,87s",
    );
    let every: u32 = kv("every", "50").parse().unwrap();
    let later: Vec<f64> = kv("later", "75")
        .split(',')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().unwrap())
        .collect();
    let fraise: Vec<f64> = kv("fraise", "60")
        .split(',')
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().unwrap())
        .collect();
    let cap: u32 = kv("cap", "3").parse().unwrap();
    let oop_allin = kv("oopallin", "0") == "1";
    let later_s = StreetSizes {
        bet: later.clone(),
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let flop_ip = StreetSizes {
        bet: sizes,
        raise: fraise.clone(),
        reraise: vec![vec![]],
        donk: None,
        allin: true,
    };
    let flop_oop = StreetSizes {
        bet: vec![],
        raise: fraise,
        reraise: vec![vec![]],
        donk: None,
        allin: oop_allin,
    };
    let b = parse_board(&board).unwrap();
    let streets = |f: StreetSizes| [f, later_s.clone(), later_s.clone()];
    let cfg = TreeConfig {
        board: b,
        pot: pot * BB,
        eff_stack: stack * BB,
        sizes: [streets(flop_oop), streets(flop_ip)],
        cap,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let (o, i) = (Range::parse(&oop).unwrap(), Range::parse(&ip).unwrap());
    let iso = kv("iso", "1") == "1";
    let mut g = Game::with_options(
        cfg,
        [&o, &i],
        BuildOptions {
            compressed: false,
            isomorphic: iso,
        },
    )
    .unwrap();
    let var = kv("var", "");
    if !var.is_empty() {
        g.set_kernel_options(theta_postflop::kernel::KernelOptions {
            variant: theta_postflop::kernel::CfrVariant::parse(&var).unwrap(),
            prune: None,
            last_iterate: false,
        });
    }
    let dump = kv("dump", "");
    if !dump.is_empty() {
        for path in dump.split(';') {
            println!("{path}: {:?}", g.describe_at(path));
            println!("  children {:?}", g.children_at(path));
        }
    }
    eprintln!(
        "hands {} {} memory {:.2} GB",
        g.t.hands[0].len(),
        g.t.hands[1].len(),
        g.memory_bytes() as f64 / 1e9
    );
    let t0 = Instant::now();
    for it in 1..=iters {
        if mode == "ref" {
            g.iterate_reference();
        } else {
            g.iterate();
        }
        if it % every == 0 || it == iters {
            let (e, br) = if mode == "ref" {
                g.exploitability()
            } else {
                g.exploitability_fast()
            };
            let ev = if mode == "ref" { g.ev() } else { g.ev_fast() };
            println!(
                "{it} {:.3}% pot gaps {:.3} {:.3} chips ev {:.3} {:.3} {:.0}s",
                e / g.cfg.pot * 100.0,
                br[0] - ev[0],
                br[1] - ev[1],
                ev[0],
                ev[1],
                t0.elapsed().as_secs_f64()
            );
        }
    }
    // vals=PATH: for the decision at PATH, each child's value to the actor (its range at PATH), under the average
    // strategies and under the actor's best response below the child.
    let vals = kv("vals", "");
    for path in vals.split(';').filter(|p| !p.is_empty()) {
        let (p, _) = g.strategy_at(path).unwrap();
        let (ev_here, w) = g.node_hand_values(path, p, false).unwrap();
        let (br_here, _) = g.node_hand_values(path, p, true).unwrap();
        let tot: f64 = w.iter().sum();
        let avg = |x: &[f64]| x.iter().zip(&w).map(|(a, b)| a * b).sum::<f64>() / tot;
        let mut line = format!(
            "{path} (player {p}) node avg {:.3} br {:.3}:",
            avg(&ev_here),
            avg(&br_here)
        );
        for k in g.children_at(path).unwrap() {
            let c = format!("{path}:{k}");
            let (a, _) = g.node_hand_values(&c, p, false).unwrap();
            let (b, _) = g.node_hand_values(&c, p, true).unwrap();
            line += &format!(" {k} avg {:.3} br {:.3};", avg(&a), avg(&b));
        }
        println!("{line}");
    }
    let show = kv("show", "");
    for path in show.split(';').filter(|p| !p.is_empty()) {
        match g.strategy_at(path) {
            Ok((p, s)) => {
                let kids = g.children_at(path).unwrap_or_default();
                let nh = g.t.hands[p].len();
                let w = g.walk_path(path).unwrap().reach[p].clone();
                let tot: f64 = w.iter().map(|&x| x as f64).sum();
                let mix: Vec<String> = kids
                    .iter()
                    .enumerate()
                    .map(|(a, k)| {
                        let f: f64 = (0..nh)
                            .map(|h| s[a * nh + h] as f64 * w[h] as f64)
                            .sum::<f64>()
                            / tot;
                        format!("{k} {:.3}", f)
                    })
                    .collect();
                println!("{path} (player {p}): {}", mix.join(", "));
                if let theta_postflop::tree::Node::Action(a) = g.walk_path(path).unwrap().node {
                    if !a.regrets.is_empty() {
                        let cur = theta_postflop::solver::regret_match(&a.regrets, kids.len(), nh);
                        let cmix: Vec<String> = kids
                            .iter()
                            .enumerate()
                            .map(|(i, k)| {
                                let f: f64 = (0..nh)
                                    .map(|h| cur[i * nh + h] as f64 * w[h] as f64)
                                    .sum::<f64>()
                                    / tot;
                                format!("{k} {:.3}", f)
                            })
                            .collect();
                        println!(
                            "    current (own-reach weighted; tree hand order): {}",
                            cmix.join(", ")
                        );
                    }
                }
            }
            Err(e) => println!("{path}: {e}"),
        }
    }
}
