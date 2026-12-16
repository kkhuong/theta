//! Times the three showdown evaluators on one 3-way showdown terminal of a spot (JSON file, river).
//! `cargo run --release -p theta-api --example multiway_bench_eval -- spot.json`
use std::time::Instant;
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::showdown::{Kind, Terminal};
use theta_postflop::multiway::solver::{river_strengths, Game};

fn main() {
    let path = std::env::args().nth(1).expect("spot.json");
    let args: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let p = parse(&args).unwrap();
    let g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 32).unwrap();
    let (strength, ns) = river_strengths(&p.cfg.board);
    let mut bm = 0u64;
    for &c in &p.cfg.board {
        bm |= 1 << c;
    }
    let refs: Vec<&[f32]> = g.ctx.init.iter().map(|v| v.as_slice()).collect();
    let (pi, _) = g.ctx.folded.iter().enumerate().find(|(_, f)| f.iter().all(|x| !x)).expect("a 3-way showdown");
    let t = Terminal {
        trav: 0,
        hands: &g.ctx.hands,
        strength: &strength,
        n_strength: ns,
        reach: &refs,
        table: &g.ctx.payoffs[pi],
        folded: &g.ctx.folded[pi],
        board: bm,
        order: None,
    };
    let n = g.ctx.hands[0].len();
    println!("hands per player: {:?}", g.ctx.hands.iter().map(|h| h.len()).collect::<Vec<_>>());
    let mut a = vec![0f32; n];
    let mut b = vec![0f32; n];
    let mut c = vec![0f32; n];
    let time = |f: &mut dyn FnMut(), reps: usize| {
        let t0 = Instant::now();
        for _ in 0..reps {
            f();
        }
        t0.elapsed().as_secs_f64() / reps as f64
    };
    let mut d = vec![0f32; n];
    let td = time(&mut || t.eval(Kind::Fast, &mut d), 20);
    let reps: usize = std::env::args().nth(2).and_then(|x| x.parse().ok()).unwrap_or(50);
    let tf = time(&mut || t.fast(&mut a), reps);
    let tg = time(&mut || t.general(&mut b), 3);
    let tb = time(&mut || t.brute(&mut c), 1);
    let err = |x: &[f32]| x.iter().zip(&c).map(|(p, q)| (p - q).abs()).fold(0f32, f32::max);
    let scale = c.iter().fold(0f32, |m, x| m.max(x.abs()));
    println!("separable: {}", t.separable());
    println!("default {:.6} s   max |diff| vs brute {:.3e}", td, err(&d));
    println!("fast    {:.6} s   max |diff| vs brute {:.3e} (scale {:.3e})", tf, err(&a), scale);
    println!("general {:.6} s   max |diff| vs brute {:.3e}", tg, err(&b));
    println!("brute   {:.6} s", tb);
}
