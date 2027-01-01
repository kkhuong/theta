//! Checks the leaf net against exact solves of a spot on all 44 flop classes (the truth of
//! theta-api's `realize_smoothcheck`): the referee spot of results/realize2_2026-12-14 (8-max 20bb ChipEV, CO opens to
//! 2bb, BB calls, Octopi's ranges; pot 5.5bb, 17.875bb behind; per-flop solves in
//! `perflop_octopi_default.json`).
//!
//!   leafnet_eval <ranges.json> <octopi|gtow> <per-flop.json> [net.tdat]
//!
//! Prints, per player, the weighted root-mean-square error of the net's per-class table against
//! the 44-flop truth (share of the pot; classes weighted by their range weight on the boards), the
//! check-down model's (a table of zeros) and the mean bias (net minus truth over the range: below
//! zero, the net values the player's flop too low and a preflop solve would call / open less).
use theta_preflop::compat::Compat;
use theta_preflop::hands::{class_name, NUM_CLASSES};
use theta_preflop::realize::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ranges: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let who = &args[2];
    let solves: Vec<FlopSolve> = serde_json::from_str(&std::fs::read_to_string(&args[3]).unwrap()).unwrap();
    if let Some(p) = args.get(4) {
        std::env::set_var("THETA_LEAFNET", p);
    }
    let parse = |key: &str| -> Vec<f64> {
        let text = ranges[who.as_str()][key].as_str().unwrap();
        theta_preflop::range::parse_range(text, Compat::Fixed).unwrap().iter().map(|&x| x as f64).collect()
    };
    let (co, bb) = (parse("co"), parse("bb"));
    let spot = Spot { node: 0, path: "CO vs BB".into(), players: vec![5, 7], order: vec![1, 0], pot: 5.5, behind: vec![17.875, 17.875], reach: vec![co, bb], frequency: 1.0 };
    let all = flops(44);
    let weights: Vec<f64> = solves.iter().map(|s| all.iter().find(|f| f.0 == s.flop).map_or(1.0, |f| f.1)).collect();
    let truth = aggregate(&spot, &solves, &weights, 0.0);
    let net = leafnet::shipped().expect("leaf net");
    let pred = net.predict(&spot, Compat::Fixed);
    println!("leaf net {} (spots {}, held-out rms {})", args.get(4).map(String::as_str).unwrap_or("shipped"), net.meta["spots"], net.meta["holdout_rms"]);
    for (i, name) in [(0, "CO (in position)"), (1, "BB (out of position)")] {
        // Class weights on the boards (theta-postflop order: BB is out of position, index 0).
        let pf = if i == 1 { 0 } else { 1 };
        let w: Vec<f64> = (0..NUM_CLASSES).map(|c| solves.iter().zip(&weights).map(|(s, fw)| fw * s.weight[pf][c]).sum::<f64>()).collect();
        let wsum: f64 = w.iter().sum();
        let rms = |t: &dyn Fn(usize) -> f64| ((0..NUM_CLASSES).map(|c| w[c] * (t(c) - truth.delta[i][c]).powi(2)).sum::<f64>() / wsum).sqrt();
        let bias = (0..NUM_CLASSES).map(|c| w[c] * (pred.delta[i][c] - truth.delta[i][c])).sum::<f64>() / wsum;
        println!(
            "{name}: rms net {:.4}, check-down {:.4}; bias {:+.4} (net {:+.4} vs truth {:+.4} over the range)",
            rms(&|c| pred.delta[i][c]),
            rms(&|_| 0.0),
            bias,
            (0..NUM_CLASSES).map(|c| w[c] * pred.delta[i][c]).sum::<f64>() / wsum,
            (0..NUM_CLASSES).map(|c| w[c] * truth.delta[i][c]).sum::<f64>() / wsum,
        );
        let mut worst: Vec<usize> = (0..NUM_CLASSES).filter(|&c| w[c] > 1.0).collect();
        worst.sort_by(|&a, &b| (pred.delta[i][b] - truth.delta[i][b]).abs().total_cmp(&(pred.delta[i][a] - truth.delta[i][a]).abs()));
        for &c in worst.iter().take(5) {
            println!("    {:<4} net {:+.3} truth {:+.3}", class_name(c), pred.delta[i][c], truth.delta[i][c]);
        }
    }
}
