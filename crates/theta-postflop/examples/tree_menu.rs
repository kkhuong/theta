//! Bet-menu check (results/tree_menu_check_2026-12-23): does a small fixed bet-size menu give the same flop-root
//! values (each player's range EV) as a rich menu, across stack depths; and the same on turn- and river-rooted subgames.
//! Measurement only: no solver, recipe or default is changed.
//!
//!   tree_menu list
//!   tree_menu estimate SPOT TREE
//!   tree_menu flop SPOT OUT_DIR [--trees RICH,A,B,C,A0] [--accuracy PCT] [--max-iters N] [--every N] [--low-memory] [--compressed]
//!       [--loss]        after RICH (f32, first in --trees): each later tree's strategy nodelocked into RICH (SELF = RICH's own: loses 0)
//!       [--loss-flop N] the same with only the flop decisions nodelocked and RICH solved on for N iterations
//!       [--in-menu]    nodelock only lines whose bets the small tree has; elsewhere RICH stays free (else: the nearest size's answer)
//!       [--flop-only-loss] only that one, with one copy of RICH in memory; [--rich-from FILE] a saved RICH solve
//!   tree_menu sub SPOT OUT_DIR [--accuracy PCT] [--max-iters N]       # turn / river roots, RICH vs one-size vs all-in
//!
//! Trees (sizes are % of the pot, the same menu for both players, all-in always offered, raises as tree_study's config:
//! flop raise 60 % of the pot after calling plus all-in, turn and river raises all-in only, cap 2 bets/raises per street):
//!   RICH  flop b25 b33 b50 b75 b125, turn b33 b75 b125, river b33 b75 b125
//!   A     flop b33, turn b75, river all-in only
//!   B     flop b33 b75, turn b75, river b75
//!   C     flop b33, turn b75, river b75
//!   A0    A with mixes.json's raise rule exactly (no sized flop raise: raises all-in only)
//! Chips: 1 bb = 10 chips. EV = the player's share of the pot at the root in chips (the two sum to the pot).

use theta_runtime::error::Error;
use theta_runtime::err;
use std::io::Write;
use std::time::Instant;

use serde_json::{json, Value};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: f64 = 10.0;

const BB_VS_BTN: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const CO_OPEN: &str = "22+,A2s+,K8s+,Q9s+,J9s+,T8s+,97s+,87s,76s,65s,ATo+,KJo+,QJo";
const BTN_FLAT_VS_CO: &str = "22-JJ,A2s-AJs,K9s-KQs,Q9s+,J9s+,T8s+,97s+,86s+,76s,65s,54s,AJo-AQo,KJo+,QJo";
const BB_3BET_VS_BTN: &str = "TT+,AJs+,KQs,AQo+,A5s-A2s,KTs-KJs,QTs+,JTs,T9s,98s,87s,76s,65s";
const BTN_CALL_3BET: &str = "77-QQ,A9s-AQs,KTs+,QTs+,JTs,T9s,98s,87s,AJo-AQo,KQo";
const BTN_3BET_VS_CO: &str = "TT+,AJs+,KQs,AKo,A5s-A3s,KTs-KJs,QTs+,JTs,T9s,98s,87s";
const CO_CALL_3BET: &str = "77-QQ,ATs-AQs,KJs+,QJs,JTs,T9s,AJo-AQo,KQo";
const BTN_OPEN_40: &str = "22+,A2s+,K4s+,Q7s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A4o+,K9o+,Q9o+,J9o+,T9o";
const BB_VS_BTN_40: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q4s,J9s-J6s,T9s-T6s,95s+,85s+,74s+,64s+,53s+,43s,A9o-A2o,KTo-K5o,Q8o+,J8o+,T8o+,97o+,87o,76o";

struct Spot {
    name: &'static str,
    /// Plain-poker description: positions, stacks, line.
    about: &'static str,
    board: &'static str,
    pot_bb: f64,
    stack_bb: f64,
    oop: &'static str,
    ip: &'static str,
}

macro_rules! spot {
    ($n:expr, $a:expr, $b:expr, $p:expr, $s:expr, $o:expr, $i:expr) => {
        Spot { name: $n, about: $a, board: $b, pot_bb: $p, stack_bb: $s, oop: $o, ip: $i }
    };
}

const SRP100: &str = "SRP 100bb BTN (2.5bb) vs BB";
const SRPC100: &str = "SRP 100bb CO (2.5bb) vs BTN call";
const SRP40: &str = "SRP 40bb BTN (2.2bb) vs BB";
const SRP12: &str = "SRP 12bb BTN (2bb) vs BB";
const SRP25: &str = "SRP 25bb BTN (2bb) vs BB";
const TBP100: &str = "3bp 100bb BB (11bb) vs BTN call";
const TBPC100: &str = "3bp 100bb BTN (8bb) vs CO call";
const TBP60: &str = "3bp 60bb BB (9bb) vs BTN call";

/// In priority order: one spot per depth first, so a run cut short still spans the depths.
const SPOTS: &[Spot] = &[
    spot!("srp25_k72r", SRP25, "Kh7d2c", 4.5, 23.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp40_k72r", SRP40, "Kh7d2c", 4.9, 37.8, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("tbp60_k72r", TBP60, "Kh7d2c", 18.5, 51.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("tbp100_a94r", TBP100, "Ac9d4h", 22.5, 89.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("srp100_k72r", SRP100, "Kh7d2c", 5.5, 97.5, BB_VS_BTN, BTN_OPEN),
    spot!("srp12_k72r", SRP12, "Kh7d2c", 4.5, 10.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp25_qjtt", SRP25, "QhJh9c", 4.5, 23.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp40_t98tt", SRP40, "Th9h8c", 4.9, 37.8, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("tbp60_qjtt", TBP60, "QhJh9c", 18.5, 51.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("tbp100_t84r_co", TBPC100, "Ts8c4d", 17.5, 92.0, CO_CALL_3BET, BTN_3BET_VS_CO),
    spot!("srp100_a83r", SRP100, "As8h3d", 5.5, 97.5, BB_VS_BTN, BTN_OPEN),
    spot!("srp25_654tt", SRP25, "6h5h4c", 4.5, 23.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp40_kk4r", SRP40, "KhKd4c", 4.9, 37.8, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("tbp60_654tt", TBP60, "6h5h4c", 18.5, 51.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("tbp100_k72r", TBP100, "Kh7d2c", 22.5, 89.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("srp100_q64r_co", SRPC100, "Qd6s4h", 6.5, 97.5, CO_OPEN, BTN_FLAT_VS_CO),
    spot!("srp25_a83r", SRP25, "As8h3d", 4.5, 23.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp40_q85m", SRP40, "Qh8h5h", 4.9, 37.8, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("tbp60_a94r", TBP60, "Ac9d4h", 18.5, 51.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("srp100_qjtt", SRP100, "QhJh9c", 5.5, 97.5, BB_VS_BTN, BTN_OPEN),
    spot!("srp25_993r", SRP25, "9h9d3c", 4.5, 23.0, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("srp40_765r", SRP40, "7h6d5c", 4.9, 37.8, BB_VS_BTN_40, BTN_OPEN_40),
    spot!("tbp100_qjtt", TBP100, "QhJh9c", 22.5, 89.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("srp100_kk4r", SRP100, "KhKd4c", 5.5, 97.5, BB_VS_BTN, BTN_OPEN),
    spot!("srp100_j95tt_co", SRPC100, "Js9s5d", 6.5, 97.5, CO_OPEN, BTN_FLAT_VS_CO),
    spot!("tbp60_q85m", TBP60, "Qh8h5h", 18.5, 51.0, BB_3BET_VS_BTN, BTN_CALL_3BET),
    spot!("srp100_765r", SRP100, "7h6d5c", 5.5, 97.5, BB_VS_BTN, BTN_OPEN),
];

#[derive(Clone)]
struct Menu {
    bets: [Vec<f64>; 3],
    flop_raise: Vec<f64>,
    cap: u32,
}

fn menu(name: &str) -> Menu {
    let m = |f: &[f64], t: &[f64], r: &[f64], fr: &[f64]| Menu {
        bets: [f.to_vec(), t.to_vec(), r.to_vec()],
        flop_raise: fr.to_vec(),
        cap: 2,
    };
    match name {
        "RICH" => m(&[25.0, 33.0, 50.0, 75.0, 125.0], &[33.0, 75.0, 125.0], &[33.0, 75.0, 125.0], &[60.0]),
        "A" => m(&[33.0], &[75.0], &[], &[60.0]),
        "B" => m(&[33.0, 75.0], &[75.0], &[75.0], &[60.0]),
        "C" => m(&[33.0], &[75.0], &[75.0], &[60.0]),
        "A0" => m(&[33.0], &[75.0], &[], &[]),
        // turn- and river-rooted subgame menus (the flop entry is unused)
        "S_RICH" => m(&[], &[33.0, 75.0, 125.0], &[33.0, 75.0, 125.0], &[]),
        "S_ONE" => m(&[], &[75.0], &[75.0], &[]),
        "S_AI" => m(&[], &[], &[], &[]),
        o if o.starts_with("x:") => {
            // x:25+33/75/75[/raise] flop/turn/river bets and the sized flop raise (default 60; 0 = all-in only)
            let parts: Vec<Vec<f64>> = o[2..].split('/').map(|p| p.split(['+', ',']).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect()).collect();
            let raise: Vec<f64> = parts.get(3).cloned().unwrap_or(vec![60.0]).into_iter().filter(|r| *r > 0.0).collect();
            m(&parts[0], &parts[1], &parts[2], &raise)
        }
        other => panic!("unknown tree {other}"),
    }
}

/// `name`'s menu for a flop pot of `pot_bb`, without flop bets below the 1bb minimum bet (b15 into a 4.5bb pot is 0.68bb).
fn legal_menu(name: &str, pot_bb: f64) -> Menu {
    // Flop sizes in bb (`x:1.1bb+33/75/75`) become % of this pot.
    let name = &match name.split_once('/') {
        Some((flop, rest)) if flop.contains("bb") => {
            let sizes: Vec<String> = flop.trim_start_matches("x:").split('+').map(|s| match s.strip_suffix("bb") {
                Some(bb) => format!("{}", bb.parse::<f64>().unwrap() / pot_bb * 100.0),
                None => s.to_string(),
            }).collect();
            format!("x:{}/{rest}", sizes.join("+"))
        }
        _ => name.to_string(),
    };
    let mut mn = menu(name);
    let had = mn.bets[0].len();
    mn.bets[0].retain(|pct| pct / 100.0 * pot_bb >= 1.0 - 1e-9);
    assert!(had == 0 || !mn.bets[0].is_empty(), "{name}: every flop bet is below 1bb in a {pot_bb}bb pot");
    mn
}

fn config(spot: &Spot, board: &str, pot_bb: f64, stack_bb: f64, mn: &Menu, first_street: usize) -> TreeConfig {
    let street = |s: usize| StreetSizes {
        bet: mn.bets[s].clone(),
        raise: if s == 0 { mn.flop_raise.clone() } else { vec![] },
        reraise: if s == 0 { vec![vec![]] } else { vec![] },
        donk: None,
        allin: true,
    };
    let _ = (spot, first_street); // not needed: board, pot and stack are arguments
    let p = [street(0), street(1), street(2)];
    TreeConfig {
        board: parse_board(board).unwrap(),
        pot: pot_bb * BB,
        eff_stack: stack_bb * BB,
        sizes: [p.clone(), p],
        cap: mn.cap,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    }
}

fn ranges(spot: &Spot) -> (Range, Range) {
    (Range::parse(spot.oop).unwrap(), Range::parse(spot.ip).unwrap())
}

fn build(spot: &Spot, cfg: TreeConfig, low_memory: bool) -> Game {
    build_as(spot, cfg, low_memory, false)
}

fn build_as(spot: &Spot, cfg: TreeConfig, low_memory: bool, compressed: bool) -> Game {
    let (o, i) = ranges(spot);
    let make = || {
        Game::with_options(cfg.clone(), [&o, &i], BuildOptions { compressed, isomorphic: true }).unwrap()
    };
    if !low_memory {
        return make();
    }
    let mut g = theta_postflop::tree::build_without_sums(make);
    g.set_kernel_options(theta_postflop::kernel::KernelOptions {
        variant: theta_postflop::kernel::CfrVariant::DcfrPlus,
        prune: None,
        last_iterate: true,
    });
    g
}

/// Solves to `pct` % of the pot (checked every `every` iterations, at most `max`): (iterations, exploitability chips, seconds).
fn solve(g: &mut Game, pct: f64, max: u32, every: u32) -> (u32, f64, f64) {
    let (it, e, secs, _) = solve_traced(g, pct, max, every, false);
    (it, e, secs)
}

/// `solve`; with `trace`, also [iteration, exploitability % pot, OOP EV % pot, OOP gap, IP gap (% pot)] at each check (the
/// time spent on those extra EV walks is not counted in the seconds).
fn solve_traced(g: &mut Game, pct: f64, max: u32, every: u32, trace: bool) -> (u32, f64, f64, Vec<Value>) {
    let mut log = vec![];
    let mut extra = 0.0;
    let t0 = Instant::now();
    let target = pct / 100.0 * g.cfg.pot;
    let mut it = 0;
    loop {
        g.iterate();
        it += 1;
        if it % every == 0 || it >= max {
            let (e, br) = g.exploitability_fast();
            if trace {
                let t1 = Instant::now();
                let ev = g.ev_fast();
                let p = |x: f64| (x / g.cfg.pot * 1e6).round() / 1e4;
                log.push(json!([it, p(e), p(ev[0]), p(br[0] - ev[0]), p(br[1] - ev[1])]));
                extra += t1.elapsed().as_secs_f64();
            }
            if it % 100 == 0 {
                eprintln!("  it {it}: {:.3}% pot, {:.0}s", e / g.cfg.pot * 100.0, t0.elapsed().as_secs_f64());
            }
            if e <= target || it >= max {
                return (it, e, t0.elapsed().as_secs_f64() - extra, log);
            }
        }
    }
}

/// A spot of `SPOTS`, or `DEPTH@BOARD` (`tbp60@Kh7h2c`): the positions, pot, stacks and ranges of that depth on any flop.
fn spot_of(name: &str) -> &'static Spot {
    if let Some((depth, board)) = name.split_once('@') {
        let like = |s: &&Spot| s.name.split('_').next() == Some(depth) && !s.name.ends_with("_co");
        let base = SPOTS.iter().find(like).unwrap_or_else(|| panic!("unknown depth {depth}"));
        assert_eq!(parse_board(board).unwrap().len(), 3, "{board}: a flop has three cards");
        let leak = |s: &str| -> &'static str { Box::leak(s.to_string().into_boxed_str()) };
        return Box::leak(Box::new(Spot { name: leak(&format!("{depth}_{board}")), board: leak(board), ..*base }));
    }
    SPOTS.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("unknown spot {name}"))
}

/// Opens each tree's EV line: both players' root EV (chips), exploitability and per-player gaps, cost.
fn measure(g: &Game, pot: f64) -> Value {
    let (e, br) = g.exploitability_fast();
    let ev = g.ev_fast();
    json!({"ev_chips": ev, "ev_bb": [ev[0] / BB, ev[1] / BB], "ev_pct_pot": [ev[0] / pot * 100.0, ev[1] / pot * 100.0],
           "exploitability_pct": e / pot * 100.0, "gap_bb": [(br[0] - ev[0]) / BB, (br[1] - ev[1]) / BB],
           "memory_bytes": g.memory_bytes(), "peak_rss_bytes": theta_runtime::os::peak_rss_bytes().unwrap_or(0)})
}

fn opt(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1).cloned())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => {
            for s in SPOTS {
                println!("{:18} {:7} pot {:5}bb behind {:5}bb  {}", s.name, s.board, s.pot_bb, s.stack_bb, s.about);
            }
        }
        Some("estimate") => {
            let spot = spot_of(&args[1]);
            let cfg = config(spot, spot.board, spot.pot_bb, spot.stack_bb, &legal_menu(&args[2], spot.pot_bb), 0);
            let (o, i) = ranges(spot);
            let e = theta_postflop::estimate::estimate(&cfg, [&o, &i], 0, 0.05).unwrap();
            println!("{} {} hands {:?} f32 iso {:.2} GB, 16-bit {:.2} GB, s/iter {:.3}", spot.name, args[2], e.hands,
                e.bytes_isomorphic as f64 / 1e9, e.bytes_isomorphic_compressed as f64 / 1e9, e.seconds_per_iteration_isomorphic);
        }
        Some("flop") => flop(&args[1..]),
        Some("sub") => sub(&args[1..]),
        _ => eprintln!("usage: tree_menu list | estimate SPOT TREE | flop SPOT OUT [--trees ..] | sub SPOT OUT"),
    }
}

fn flop(args: &[String]) {
    let spot = spot_of(&args[0]);
    let out_dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let trees: Vec<String> = opt(args, "--trees").unwrap_or("RICH,A,B,C,A0".into()).split(',').map(String::from).collect();
    let pct: f64 = opt(args, "--accuracy").map(|x| x.parse().unwrap()).unwrap_or(0.05);
    let max: u32 = opt(args, "--max-iters").map(|x| x.parse().unwrap()).unwrap_or(2000);
    let low = args.iter().any(|a| a == "--low-memory");
    let c16 = args.iter().any(|a| a == "--compressed"); // 16-bit storage
    let ip_only = args.iter().any(|a| a == "--ip-bets-only");
    let every: u32 = opt(args, "--every").map(|x| x.parse().unwrap()).unwrap_or(10);
    let pot = spot.pot_bb * BB;
    let mut out = std::fs::OpenOptions::new().create(true).append(true)
        .open(out_dir.join(format!("flop_{}.jsonl", spot.name))).unwrap();
    let loss_on = args.iter().any(|a| a == "--loss");
    let snap = out_dir.join(format!(".{}.rich.theta", spot.name));
    let loss_flop: u32 = opt(args, "--loss-flop").map(|x| x.parse().unwrap()).unwrap_or(0);
    assert!(!(loss_on && c16), "--loss locks need f32 rows");
    let mut rich: Option<(Game, TreeConfig, [f64; 2])> = None;
    let mut rich_run = (0u32, 0f64);
    for name in &trees {
        let own = name == "SELF"; // the method's check: RICH's own strategy
        assert!(!own || rich.is_some(), "SELF needs --loss and RICH before it");
        // With --flop-only-loss, SELF nodelocks RICH's own averages (no second copy of RICH in memory; its row is a dummy tree).
        let light = own && args.iter().any(|a| a == "--flop-only-loss");
        let mn = legal_menu(if light { "S_AI" } else if own { "RICH" } else { name }, spot.pot_bb);
        let t0 = Instant::now();
        let mut cfg = config(spot, spot.board, spot.pot_bb, spot.stack_bb, &mn, 0);
        if ip_only {
            cfg.sizes[0][0].bet = vec![]; // OOP checks to the raiser (or jams): isolates IP's bet size
        }
        let mut g = build_as(spot, cfg, low, c16);
        let build_s = t0.elapsed().as_secs_f64();
        let from = opt(args, "--rich-from").filter(|_| name == "RICH"); // a saved RICH solve instead of solving it
        let (it, e, secs, log) = if light {
            (0, 0.0, 0.0, vec![])
        } else if let Some(p) = &from {
            theta_postflop::save::install(&mut g, &mut std::fs::File::open(p).unwrap()).unwrap();
            (0, g.exploitability_fast().0 / pot * 100.0, 0.0, vec![])
        } else if own {
            theta_postflop::save::install(&mut g, &mut std::fs::File::open(&snap).unwrap()).unwrap();
            (rich_run.0, rich_run.1, 0.0, vec![])
        } else {
            solve_traced(&mut g, pct, max, every, true)
        };
        if name == "RICH" {
            rich_run = (it, e);
        }
        let mut line = measure(&g, pot);
        let mut loss_json = Value::Null;
        let mem = g.memory_bytes();
        // Flop betting frequencies (b<chips>): OOP first to act, IP after a check.
        let (oop_root, ip_after_check) = (freqs(&g, "r:0"), freqs(&g, "r:0:c"));
        let by_suit = if ip_only { suit_detail(&g) } else { Value::Null };
        let mut keep_rich: Option<[f64; 2]> = None;
        if loss_on && name == "RICH" {
            let (_, br) = g.exploitability_fast();
            if from.as_deref() != snap.to_str() {
                theta_postflop::save::save(&g, "{}", std::fs::File::create(&snap).unwrap(), Default::default()).unwrap();
            }
            keep_rich = Some(br);
        } else if let Some((f, rcfg, f_br)) = rich.as_mut().filter(|_| loss_on) {
            let t1 = Instant::now();
            let every_street = !args.iter().any(|a| a == "--flop-only-loss");
            let (l, info) = if every_street { nodelock_loss(f, &g, spot, rcfg, &snap, low, *f_br, None, light) } else { ([f64::NAN; 2], vec![]) };
            let flop_only = (loss_flop > 0).then(|| {
                let (l, info) = nodelock_loss(f, &g, spot, rcfg, &snap, low, *f_br, Some(loss_flop), light);
                json!({"ev_loss_pct_pot": [l[0] / pot * 100.0, l[1] / pot * 100.0], "locks": info})
            });
            loss_json = json!({"flop_only": flop_only, "ev_loss_bb": [l[0] / BB, l[1] / BB], "ev_loss_pct_pot": [l[0] / pot * 100.0, l[1] / pot * 100.0], "locks": info, "lock_s": t1.elapsed().as_secs_f64()});
        }
        if let Some(br) = keep_rich { rich = Some((g, config(spot, spot.board, spot.pot_bb, spot.stack_bb, &mn, 0), br)); }
        let o = line.as_object_mut().unwrap();
        o.insert("nodelock".into(), loss_json);
        o.insert("trace".into(), json!(log)); // [iteration, exploitability, OOP EV, OOP gap, IP gap], % of the pot
        o.insert("kind".into(), json!("flop"));
        o.insert("spot".into(), json!(spot.name));
        o.insert("about".into(), json!(spot.about));
        o.insert("board".into(), json!(spot.board));
        o.insert("pot_bb".into(), json!(spot.pot_bb));
        o.insert("stack_bb".into(), json!(spot.stack_bb));
        o.insert("ante".into(), json!("none (chip EV; dead blinds in the pot)"));
        o.insert("tree".into(), json!(name));
        o.insert("bets".into(), json!(mn.bets));
        o.insert("flop_raise".into(), json!(mn.flop_raise));
        o.insert("cap".into(), json!(mn.cap));
        o.insert("target_pct".into(), json!(pct));
        o.insert("reached_target".into(), json!(e <= pct / 100.0 * pot));
        o.insert("iterations".into(), json!(it));
        o.insert("solve_s".into(), json!(secs));
        o.insert("build_s".into(), json!(build_s));
        o.insert("threads".into(), json!(rayon::current_num_threads()));
        o.insert("low_memory".into(), json!(low));
        o.insert("ip_bets_only".into(), json!(ip_only));
        o.insert("by_suit".into(), by_suit);
        o.insert("oop_root".into(), oop_root);
        o.insert("ip_after_check".into(), ip_after_check);
        o.insert("compressed_16bit".into(), json!(c16));
        writeln!(out, "{line}").unwrap();
        out.flush().unwrap();
        eprintln!("{} {name}: {it} it, {:.3}% pot, {secs:.0}s, {:.2} GB, EV bb {:?}", spot.name, e / pot * 100.0,
            mem as f64 / 1e9, line["ev_bb"]);
    }
    let _ = std::fs::remove_file(&snap);
}

// ---- runout classification (turn- and river-rooted subgames) ----

fn rank_of(c: u8) -> u8 { c / 4 }
fn suit_of(c: u8) -> u8 { c % 4 }

/// How many of the board's ranks fit in the best window of 5 consecutive ranks (the ace also counts low).
fn straight_level(board: &[u8]) -> usize {
    let mut has = [false; 14];
    for &c in board {
        let r = rank_of(c) as usize; // 0 = deuce .. 12 = ace
        has[r + 1] = true;
        if r == 12 { has[0] = true; }
    }
    (0..=9).map(|lo| (lo..lo + 5).filter(|&r| has[r]).count()).max().unwrap()
}
fn suit_level(board: &[u8]) -> usize {
    (0..4).map(|s| board.iter().filter(|&&c| suit_of(c) == s).count()).max().unwrap()
}

/// Four next cards for `board`: (label, card): "blank" (no pair, no new flush or straight possibility, lowest such),
/// "flush" (raises the biggest suit count, the highest such card), "straight" (raises the straight level the most,
/// the highest such), "pair" (pairs the highest board rank).
fn runouts(board: &[u8]) -> Vec<(&'static str, u8)> {
    let live: Vec<u8> = (0..52u8).filter(|c| !board.contains(c)).collect();
    let f0 = suit_level(board);
    let with = |c: u8| { let mut b = board.to_vec(); b.push(c); b };
    let pairs = |c: u8| board.iter().any(|&b| rank_of(b) == rank_of(c));
    let mut out = vec![];
    // blank: the least connected, non-pairing card (fewest straight and flush possibilities), lowest rank
    let blank = live.iter().copied().filter(|&c| !pairs(c)).min_by_key(|&c| (straight_level(&with(c)), suit_level(&with(c)), rank_of(c), suit_of(c)));
    if let Some(c) = blank { out.push(("blank", c)); }
    let fl = live.iter().copied().filter(|&c| !pairs(c)).max_by_key(|&c| (suit_level(&with(c)), rank_of(c), 3 - suit_of(c)));
    if let Some(c) = fl { out.push(("flush", c)); }
    let st = live.iter().copied().filter(|&c| !pairs(c) && suit_level(&with(c)) <= f0).max_by_key(|&c| (straight_level(&with(c)), rank_of(c), 3 - suit_of(c)));
    if let Some(c) = st { out.push(("straight", c)); }
    let top = board.iter().copied().max_by_key(|&c| rank_of(c)).unwrap();
    let pr = live.iter().copied().filter(|&c| rank_of(c) == rank_of(top) && suit_level(&with(c)) <= f0).max_by_key(|&c| 3 - suit_of(c))
        .or_else(|| live.iter().copied().find(|&c| rank_of(c) == rank_of(top)));
    if let Some(c) = pr { out.push(("pair", c)); }
    out
}

fn card_str(c: u8) -> String {
    format!("{}{}", "23456789TJQKA".as_bytes()[rank_of(c) as usize] as char, "cdhs".as_bytes()[suit_of(c) as usize] as char)
}

fn sub(args: &[String]) {
    let spot = spot_of(&args[0]);
    let out_dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let pct: f64 = opt(args, "--accuracy").map(|x| x.parse().unwrap()).unwrap_or(0.05);
    let max: u32 = opt(args, "--max-iters").map(|x| x.parse().unwrap()).unwrap_or(2000);
    let only: Option<String> = opt(args, "--only"); // "turn" or "river"
    let mut out = std::fs::OpenOptions::new().create(true).append(true)
        .open(out_dir.join(format!("sub_{}.jsonl", spot.name))).unwrap();
    // Pots: the flop is bet b33 and called (turn root); the river root is the same pot after the turn is checked through.
    let flop = parse_board(spot.board).unwrap();
    
    let (p0, s0) = (spot.pot_bb, spot.stack_bb);
    let (p1, s1) = (p0 * (1.0 + 0.66), s0 - 0.33 * p0);
    
    let turns = runouts(&flop);
    let mut jobs: Vec<(String, &'static str, String, f64, f64)> = vec![]; // (root, label, board, pot, stack)
    let str_of = |b: &[u8]| b.iter().map(|&c| card_str(c)).collect::<String>();
    if only.as_deref() != Some("river") {
        for (l, c) in &turns {
            let mut b = flop.clone(); b.push(*c);
            jobs.push(("turn".into(), l, str_of(&b), p1, s1));
        }
    }
    if only.as_deref() != Some("turn") {
        let tb = { let mut b = flop.clone(); b.push(turns[0].1); b };
        for (l, c) in runouts(&tb) {
            let mut b = tb.clone(); b.push(c);
            jobs.push(("river".into(), l, str_of(&b), p1, s1)); // river root: flop b33 called, turn checked through
        }
    }
    for (root, label, board, pot_bb, stack_bb) in jobs {
        for name in ["S_RICH", "S_ONE", "S_AI"] {
            let mn = menu(name);
            let t0 = Instant::now();
            let mut g = build(spot, config(spot, &board, pot_bb, stack_bb, &mn, 0), false);
            let build_s = t0.elapsed().as_secs_f64();
            let pot = pot_bb * BB;
            let (it, e, secs) = solve(&mut g, pct, max, 10);
            let mut line = measure(&g, pot);
            let o = line.as_object_mut().unwrap();
            o.insert("kind".into(), json!("sub"));
            o.insert("root".into(), json!(root));
            o.insert("runout".into(), json!(label));
            o.insert("spot".into(), json!(spot.name));
            o.insert("flop".into(), json!(spot.board));
            o.insert("board".into(), json!(board));
            o.insert("pot_bb".into(), json!(pot_bb));
            o.insert("stack_bb".into(), json!(stack_bb));
            o.insert("tree".into(), json!(name));
            o.insert("bets".into(), json!(mn.bets));
            o.insert("target_pct".into(), json!(pct));
            o.insert("reached_target".into(), json!(e <= pct / 100.0 * pot));
            o.insert("iterations".into(), json!(it));
            o.insert("solve_s".into(), json!(secs));
            o.insert("build_s".into(), json!(build_s));
            writeln!(out, "{line}").unwrap();
            out.flush().unwrap();
            eprintln!("{} {root} {label} {board} {name}: {it} it {:.3}% {secs:.1}s EV bb {:?}", spot.name, e / pot * 100.0, line["ev_bb"]);
        }
    }
}

// ---- action translation (copied from tree_study.rs, same repository, same licence: S strategy mapped onto F) ----
use std::collections::HashMap;
use std::sync::Mutex;

/// Betting state along a path: pot before the street, chips in on the street, who acts.
#[derive(Clone, Copy)]
struct St {
    pot: f64,
    inv: [f64; 2],
    actor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fold,
    Call,
    Bet { frac: f64, allin: bool },
}

fn is_action(tok: &str) -> bool {
    tok == "f" || tok == "c" || (tok.starts_with('b') && tok[1..].parse::<f64>().is_ok())
}

impl St {
    fn start(pot: f64) -> St {
        St {
            pot,
            inv: [0.0; 2],
            actor: 0,
        }
    }
    /// `b<to>` tokens are chips invested since the root (all streets), so `inv` is never reset: a card only hands the
    /// first action of the new street to OOP.
    fn kind(&self, tok: &str, stack0: f64) -> Kind {
        match tok {
            "f" => Kind::Fold,
            "c" => Kind::Call,
            _ => {
                let to: f64 = tok[1..].parse().unwrap();
                let (me, op) = (self.actor, 1 - self.actor);
                let after_call =
                    self.pot + self.inv[0] + self.inv[1] + (self.inv[op] - self.inv[me]).max(0.0);
                let frac = (to - self.inv[op]) / after_call;
                Kind::Bet {
                    frac,
                    allin: stack0 - to < 0.5,
                }
            }
        }
    }
    fn apply(&mut self, tok: &str) {
        if !is_action(tok) {
            self.actor = 0;
            return;
        }
        match tok {
            "f" => {}
            "c" => self.inv[self.actor] = self.inv[1 - self.actor],
            _ => self.inv[self.actor] = tok[1..].parse().unwrap(),
        }
        self.actor ^= 1;
    }
}

/// The index in `cands` that plays the role of `want`: the same kind; a bet the all-in where both are all-ins, else the
/// nearest size (ratio of the shares of the pot), else the all-in; no bet left: call.
fn nearest(want: Kind, cands: &[Kind]) -> Option<usize> {
    let find = |f: &dyn Fn(&Kind) -> bool| cands.iter().position(f);
    match want {
        Kind::Fold => find(&|k| *k == Kind::Fold),
        Kind::Call => find(&|k| *k == Kind::Call),
        Kind::Bet { frac, allin } => {
            let allin_i = find(&|k| matches!(k, Kind::Bet { allin: true, .. }));
            if allin {
                if let Some(i) = allin_i {
                    return Some(i);
                }
            }
            let sized = cands
                .iter()
                .enumerate()
                .filter_map(|(i, k)| match k {
                    Kind::Bet {
                        frac: f,
                        allin: false,
                    } => Some((i, (f / frac).ln().abs())),
                    _ => None,
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0);
            sized.or(allin_i).or_else(|| find(&|k| *k == Kind::Call))
        }
    }
}

/// S's strategy for the decision of F at `path` (F's actions `f_tokens`), mapped onto F's actions; None where the
/// translated line in S does not reach a decision of the same player.
struct Translator<'a> {
    s: &'a Game,
    pot0: f64,
    stack0: f64,
    children: HashMap<String, Vec<String>>,
    fallbacks: usize,
    mapped: usize,
    trace: bool,
    /// Refuse a line with a bet S does not have (its size more than 5 % off), instead of taking the nearest one.
    strict: bool,
}

impl Translator<'_> {
    fn s_children(&mut self, path: &str) -> Option<Vec<String>> {
        if let Some(c) = self.children.get(path) {
            return Some(c.clone());
        }
        let c = self.s.children_at(path).ok()?;
        self.children.insert(path.to_string(), c.clone());
        Some(c)
    }

    fn rows(
        &mut self,
        path: &str,
        player: usize,
        f_tokens: &[String],
        nh: usize,
    ) -> Result<Vec<f32>, Error> {
        let toks = theta_postflop::tree::path_tokens(path)?;
        let (mut sf, mut ss) = (St::start(self.pot0), St::start(self.pot0));
        let mut s_path = String::from("r:0");
        for t in &toks {
            if is_action(t) {
                let want = sf.kind(t, self.stack0);
                let cands = self
                    .s_children(&s_path)
                    .ok_or_else(|| err!("no node {s_path} in S"))?;
                // S's translated line already closed the street (a deal comes next) where F's goes on betting: no
                // counterpart decision (a card token is not an action and has no size).
                if !cands.iter().all(|c| is_action(c)) {
                    return Err(err!("{s_path} is a deal in S, F still acts ({t})"));
                }
                let kinds: Vec<Kind> = cands.iter().map(|c| ss.kind(c, self.stack0)).collect();
                let i = nearest(want, &kinds)
                    .ok_or_else(|| err!("{s_path}: nothing like {t} among {cands:?}"))?;
                if self.strict {
                    if let (Kind::Bet { frac: a, allin: x }, k) = (want, kinds[i]) {
                        if !matches!(k, Kind::Bet { frac: b, allin: y } if x == y && (x || (a / b).ln().abs() < 0.05)) {
                            return Err(err!("{t} is not in S's menu at {s_path}"));
                        }
                    }
                }
                if self.trace {
                    println!(
                        "{s_path}: {t} {want:?} -> {} among {cands:?} {kinds:?}",
                        cands[i]
                    );
                }
                sf.apply(t);
                ss.apply(&cands[i]);
                s_path.push(':');
                s_path.push_str(&cands[i]);
            } else {
                sf.apply(t);
                ss.apply(t);
                s_path.push(':');
                s_path.push_str(t);
            }
        }
        let (p, srow) = self.s.strategy_at(&s_path)?;
        if p != player {
            return Err(err!("{s_path} is the other player's decision"));
        }
        let s_tokens = self.s_children(&s_path).ok_or("no children")?;
        let f_kinds: Vec<Kind> = f_tokens.iter().map(|c| sf.kind(c, self.stack0)).collect();
        let mut out = vec![0f32; f_tokens.len() * nh];
        for (j, st) in s_tokens.iter().enumerate() {
            let k = nearest(ss.kind(st, self.stack0), &f_kinds)
                .ok_or_else(|| err!("{s_path}: {st} has no match in {f_tokens:?}"))?;
            for h in 0..nh {
                out[k * nh + h] += srow[j * nh + h];
            }
        }
        Ok(out)
    }
}


/// Per-player EV loss of S's strategy nodelocked into F (every decision of that player, every runout), the other
/// player best-responding exactly in F. Returns (loss chips [OOP, IP], per-player info). F is left at its snapshot.
/// `flop_only` = Some(n): only the flop decisions are nodelocked, F is solved on for n iterations with them, and the loss is
/// the opponent's best response afterwards minus F's own: what S's flop strategy costs with good turn and river play.
#[allow(clippy::too_many_arguments)]
fn nodelock_loss(f: &mut Game, s: &Game, spot: &Spot, rich_cfg: &TreeConfig, snap: &std::path::Path, low: bool, f_br: [f64; 2], flop_only: Option<u32>, own: bool) -> ([f64; 2], Vec<Value>) {
    let mut loss = [0.0f64; 2];
    let mut info = vec![];
    for p in 0..2 {
        let tr = Translator { s, pot0: spot.pot_bb * BB, stack0: spot.stack_bb * BB, children: HashMap::new(), fallbacks: 0, mapped: 0, trace: false, strict: std::env::args().any(|a| a == "--in-menu") };
        let nh = f.t.hands[p].len();
        let shared = Mutex::new(tr);
        let locked = f
            .lock_decisions(p, &|_| false, &|d| {
                if flop_only.is_some() && d.board.len() > 3 {
                    return (None, ());
                }
                if own {
                    return (Some(d.strategy.to_vec()), ());
                }
                let mut tr = shared.lock().unwrap();
                let steps: Vec<String> = (0..d.actions.len()).map(|action| d.step(action).to_string()).collect();
                match tr.rows(d.path, p, &steps, nh) {
                    Ok(r) => { tr.mapped += 1; (Some(r), ()) }
                    Err(_) => { tr.fallbacks += 1; (None, ()) }
                }
            })
            .unwrap();
        let tr = shared.into_inner().unwrap();
        for _ in 0..flop_only.unwrap_or(0) {
            f.iterate();
        }
        let (_, br) = f.exploitability_fast();
        let ev = f.ev_fast();
        loss[p] = br[1 - p] - f_br[1 - p];
        info.push(json!({"gap_pct_pot": [(br[0] - ev[0]) / f.cfg.pot * 100.0, (br[1] - ev[1]) / f.cfg.pot * 100.0],
                         "player": if p == 0 { "OOP" } else { "IP" }, "decisions_locked": locked.locked.len(), "translated": tr.mapped,
                         "left_at_reference_strategy": tr.fallbacks}));
        f.unlock_decisions(p, &|_| false);
        if !f.is_isomorphic() {
            *f = build(spot, rich_cfg.clone(), low);
        }
        theta_postflop::save::install(f, &mut std::fs::File::open(snap).unwrap()).unwrap();
    }
    (loss, info)
}

// (copied from tree_study.rs)
/// Frequencies of the decision at `path` over the acting player's range: (token, share).
fn freqs(g: &Game, path: &str) -> Value {
    let Ok((p, row)) = g.strategy_at(path) else {
        return Value::Null;
    };
    let toks = g.children_at(path).unwrap_or_default();
    let w = &g.t.weights[p];
    let hands = &g.t.hands[p];
    let board = &g.cfg.board;
    let live: Vec<f64> = (0..w.len())
        .map(|h| {
            if board.contains(&hands[h].0) || board.contains(&hands[h].1) {
                0.0
            } else {
                w[h] as f64
            }
        })
        .collect();
    let tw: f64 = live.iter().sum();
    let nh = w.len();
    let mut m = serde_json::Map::new();
    for (k, t) in toks.iter().enumerate() {
        let f: f64 = (0..nh)
            .map(|h| row[k * nh + h] as f64 * live[h])
            .sum::<f64>()
            / tw;
        m.insert(t.clone(), json!((f * 10000.0).round() / 10000.0));
    }
    Value::Object(m)
}

/// Strategy at `path` split by how many cards of the flop's main suit the hand holds: {"0": {share, actions}, ..}.
fn freqs_by_suit(g: &Game, path: &str) -> Value {
    let (p, row) = g.strategy_at(path).unwrap();
    let toks = g.children_at(path).unwrap();
    let board = &g.cfg.board;
    let main = (0..4u8).max_by_key(|&s| board.iter().filter(|&&c| suit_of(c) == s).count()).unwrap();
    let (w, hands) = (&g.t.weights[p], &g.t.hands[p]);
    let nh = w.len();
    let mut tot = [0f64; 3];
    let mut act = vec![[0f64; 3]; toks.len()];
    for h in 0..nh {
        let (a, b) = hands[h];
        if board.contains(&a) || board.contains(&b) {
            continue;
        }
        let n = (suit_of(a) == main) as usize + (suit_of(b) == main) as usize;
        tot[n] += w[h] as f64;
        for k in 0..toks.len() {
            act[k][n] += w[h] as f64 * row[k * nh + h] as f64;
        }
    }
    let all: f64 = tot.iter().sum();
    let mut out = serde_json::Map::new();
    for n in 0..3 {
        let a: serde_json::Map<String, Value> = toks.iter().enumerate().map(|(k, t)| (t.clone(), json!(act[k][n] / tot[n]))).collect();
        out.insert(n.to_string(), json!({"range_share": tot[n] / all, "actions": a}));
    }
    Value::Object(out)
}

/// IP's bet decision after a check and OOP's answer to each IP flop bet, by suit holding. OOP has no sized lead, so its
/// range after the check is (apart from a jam) its whole range.
fn suit_detail(g: &Game) -> Value {
    let mut out = serde_json::Map::new();
    out.insert("ip_after_check".into(), freqs_by_suit(g, "r:0:c"));
    for t in g.children_at("r:0:c").unwrap().iter().filter(|t| t.starts_with('b')) {
        let path = format!("r:0:c:{t}");
        out.insert(format!("oop_vs_{t}"), json!({"all": freqs(g, &path), "by_suit": freqs_by_suit(g, &path)}));
    }
    Value::Object(out)
}
