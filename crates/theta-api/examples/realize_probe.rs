//! Times one heads-up realization solve: a 20bb single-raised pot, BB (wide) vs CO (30 %).
//! `realize_probe [flops]`; env BETS (theta_preflop::realize::Bets as JSON), FLOOR, TARGET (% pot).
//! (Was theta-realize's `probe`; the flops are solved by theta-api's `realize_solve_flop`.)
use theta_preflop::hands::NUM_CLASSES;
use theta_api::realize_solve_flop;
use theta_preflop::realize::*;

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(8);
    // Rank classes by a crude strength: high card ranks, pairs first.
    let strength = |c: usize| {
        let (r, col) = (c / 13, c % 13);
        let (hi, lo) = (r.max(col), r.min(col));
        if r == col { 30 + hi * 2 } else { hi * 2 + lo / 2 + if r > col { 2 } else { 0 } }
    };
    let ip: Vec<f64> = (0..NUM_CLASSES).map(|c| if strength(c) >= 22 { 1.0 } else { 0.0 }).collect();
    let oop: Vec<f64> = (0..NUM_CLASSES).map(|c| if strength(c) >= 12 { 1.0 } else { 0.0 }).collect();
    let spot = Spot { node: 0, path: "test".into(), players: vec![5, 7], order: vec![1, 0], pot: 5.5, behind: vec![17.9, 17.9],
        reach: vec![ip, oop], frequency: 1.0 };
    let mut settings = Settings::default();
    settings.flops = n;
    if let Ok(b) = std::env::var("BETS") { settings.bets = serde_json::from_str(&b).unwrap(); }
    if let Ok(f) = std::env::var("FLOOR") { settings.floor = f.parse().unwrap(); }
    if let Ok(f) = std::env::var("TARGET") { settings.target_pct = f.parse().unwrap(); }
    let s = solve_heads_up(&spot, &flops(n), &settings, &realize_solve_flop).unwrap();
    println!("{n} flops: {:.1}s, {} iterations, expl {:.2}% pot; IP cd {:.3} pf {:.3}; OOP cd {:.3} pf {:.3}",
        s.seconds, s.iterations, s.exploitability_pct, s.checkdown[0], s.postflop[0], s.checkdown[1], s.postflop[1]);
}
