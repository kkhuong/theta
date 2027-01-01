//! WHY timing and agreement (results/gtopen2_2026-12-16, item 1): solves a spot once (cached in
//! `WHY_BENCH_DIR`, default the system temporary folder), then times `Game::why` at its decisions
//! and, with `both`, compares it with the piece-by-piece reference walk (`Game::why_by_pieces`)
//! bit for bit.
//!
//!   cargo run --release -p theta-postflop --example why_bench -- SPOT ITERATIONS [new|ref|both] [REPS] [LINE]
//!
//! SPOT: flop_aj6 (AcJd6s, BB defend vs BTN open, pot 1000, stack 3500, bets 33/75 % + all-in, raises
//! all-in, isomorphic build), flop_aj6s (the same with one bet size, 75 %), turn_srp (Kh7d2c5s), river_srp (Kh7d2c5s9h); same ranges and sizes.

use std::time::Instant;

use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB_DEF: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";

fn build(name: &str) -> Game {
    let board = match name {
        "flop_aj6" | "flop_aj6s" => "AcJd6s",
        "turn_srp" => "Kh7d2c5s",
        "river_srp" => "Kh7d2c5s9h",
        _ => panic!("unknown spot {name}"),
    };
    let bets = if name == "flop_aj6s" { vec![75.0] } else { vec![33.0, 75.0] };
    let sizes = StreetSizes { bet: bets, raise: vec![], reraise: vec![], donk: None, allin: true };
    let cfg = TreeConfig {
        board: parse_board(board).unwrap(),
        pot: 1000.0,
        eff_stack: 3500.0,
        sizes: [[sizes.clone(), sizes.clone(), sizes.clone()], [sizes.clone(), sizes.clone(), sizes]],
        cap: 2,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    };
    let (o, i) = (Range::parse(BB_DEF).unwrap(), Range::parse(BTN_OPEN).unwrap());
    Game::with_options(cfg, [&o, &i], BuildOptions { compressed: false, isomorphic: true }).unwrap()
}

fn solved(name: &str, iters: usize) -> Game {
    let dir = std::env::var("WHY_BENCH_DIR").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned());
    let file = format!("{dir}/why_bench_{name}_{iters}.tsave");
    let mut g = build(name);
    if let Ok(f) = std::fs::File::open(&file) {
        theta_postflop::save::install(&mut g, &mut std::io::BufReader::new(f)).unwrap();
        return g;
    }
    let t = Instant::now();
    for _ in 0..iters {
        g.iterate();
    }
    eprintln!("solved {name} {iters} iterations in {:.1} s, exploitability {:.3} % of the pot", t.elapsed().as_secs_f64(), 100.0 * g.exploitability_fast().0 / g.cfg.pot);
    let f = std::fs::File::create(&file).unwrap();
    theta_postflop::save::save(&g, "{}", std::io::BufWriter::new(f), Default::default()).unwrap();
    g
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().expect("spot").clone();
    let iters: usize = args.get(1).map_or(100, |x| x.parse().unwrap());
    let mode = args.get(2).map_or("both", String::as_str).to_string();
    let reps: usize = args.get(3).map_or(1, |x| x.parse().unwrap());
    let g = solved(&name, iters);
    let only = args.get(4).cloned();
    for line in ["r:0", "r:0:c"].into_iter().filter(|l| only.as_deref().is_none_or(|o| o == *l)) {
        let opp = match g.walk_path(line).unwrap().node {
            theta_postflop::tree::Node::Action(a) => 1 - a.player,
            _ => continue,
        };
        let groups: Vec<u16> = (0..g.t.hands[opp].len()).map(|j| (j % 7) as u16).collect();
        let time = |f: &dyn Fn() -> theta_postflop::solver::why::WhySplit| {
            let mut best = f64::MAX;
            let mut v = None;
            for _ in 0..reps {
                let t = Instant::now();
                let w = f();
                best = best.min(t.elapsed().as_secs_f64());
                v = Some(w);
            }
            (best, v.unwrap())
        };
        let new = (mode != "ref").then(|| time(&|| g.why_of_own_play(line, None, None, &groups).unwrap()));
        let old = (mode != "new").then(|| time(&|| g.why_by_pieces(line, None, None, &groups).unwrap()));
        let best = (mode != "ref").then(|| time(&|| g.why(line, None, None, &groups).unwrap()));
        if let Some((seconds, _)) = &best {
            eprintln!("{name} {line}: by the best play afterwards {seconds:.3} s");
        }
        let w = new.as_ref().or(old.as_ref()).unwrap();
        let mut out = format!(
            "{{\"spot\":\"{name}\",\"iterations\":{iters},\"line\":\"{line}\",\"hands\":{},\"pieces\":{}",
            w.1.gain.len(),
            w.1.pieces
        );
        if let Some((t, _)) = &new {
            out += &format!(",\"new_s\":{t:.4}");
        }
        if let Some((t, _)) = &old {
            out += &format!(",\"ref_s\":{t:.4}");
        }
        if let (Some((tn, a)), Some((to, b))) = (&new, &old) {
            let (mut bits, mut max) = (0usize, 0f64);
            let mut cmp = |x: f64, y: f64| {
                if x.to_bits() != y.to_bits() && !(x.is_nan() && y.is_nan()) {
                    bits += 1;
                    max = max.max((x - y).abs());
                }
            };
            for h in 0..a.gain.len() {
                cmp(a.gain[h], b.gain[h]);
                for k in 0..theta_postflop::solver::why::NP {
                    cmp(a.parts[h][k], b.parts[h][k]);
                    assert_eq!(a.who[h][k].len(), b.who[h][k].len(), "hand {h} part {k}: who differs");
                    for (x, y) in a.who[h][k].iter().zip(&b.who[h][k]) {
                        assert_eq!(x.0, y.0);
                        cmp(x.1, y.1);
                    }
                }
            }
            out += &format!(",\"speedup\":{:.2},\"numbers_differing\":{bits},\"max_abs_diff\":{max:.3e}", to / tn);
        }
        println!("{out}}}");
    }
}
