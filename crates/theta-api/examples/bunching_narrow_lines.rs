//! How often the folds of real preflop lines make the marginal bunching method unsure: theta-cards' `misdealt_share` over every line
//! of saved GTO Wizard trees (kk/1) that ends with two players and a flop (results/bunching_everywhere_2026-12-24).
//!
//!   cargo run --release -p theta-api --example bunching_narrow_lines -- BOARDS TREE.json [TREE.json ..] > lines.csv
//!
//! Per line: its kind, how often it comes, the live ranges' combos, and the share on BOARDS random flops (and one river on each),
//! with the folds of the line itself (`own`) and those Theta's charts give for the seats (`charts`; `charts6` 6-handed). No ranges are printed.

use serde_json::json;
use theta_library::gtow::{combos_of, Tree};
use theta_postflop::bunching::{misdealt_share, Bunching, BunchingMethod};
use theta_postflop::cards::{card_str, combo_index, Card};
use theta_postflop::range::Range;

fn main() {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let boards: usize = args[0].parse().unwrap();
    println!("tree,kind,line,often,combos_oop,combos_ip,folds,board,share");
    for file in &args[1..] {
        let tree = Tree::load(file).unwrap();
        let name = std::path::Path::new(file).file_stem().unwrap().to_string_lossy().replace("full_8max_", "");
        let depth: f64 = name.split("bb").next().unwrap().parse().unwrap();
        let seats: Vec<String> = {
            // The order they first act in: the line that folds round.
            let mut out: Vec<String> = vec![];
            let mut line = String::new();
            while let Some(s) = tree.spots.iter().find(|s| s.line == line) {
                out.push(s.actor.clone());
                line = if line.is_empty() { "F".into() } else { format!("{line}-F") };
            }
            // Folded to the BB: the hand is over, so the last seat never opens.
            out.push("BB".into());
            out
        };
        let ours = ["U8", "U7", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
        assert_eq!(seats.len(), 8, "{name}: {seats:?}");
        // Every line, by the actions the tree has.
        let mut open = vec![String::new()];
        while let Some(line) = open.pop() {
            let Some(spot) = tree.spots.iter().find(|s| s.line == line) else {
                let codes: Vec<&str> = line.split('-').collect();
                let actors: Option<Vec<String>> = (0..codes.len()).map(|k| tree.spots.iter().find(|s| s.line == codes[..k].join("-")).map(|s| s.actor.clone())).collect();
                let Some(actors) = actors else { continue };
                let last = |who: &String| actors.iter().rposition(|a| a == who).map(|k| codes[k]);
                let live: Vec<usize> = (0..8).filter(|&i| last(&seats[i]).is_none_or(|c| c != "F")).collect();
                // Over with two in: every seat has acted, and both have answered the last raise (a tree lacks rare spots).
                let raise = codes.iter().rposition(|c| c.starts_with('R')).unwrap_or(0);
                let answered = |i: usize| actors.iter().rposition(|a| *a == seats[i]).is_some_and(|k| k >= raise);
                if live.len() != 2 || seats.iter().any(|s| last(s).is_none()) || !live.iter().all(|&i| answered(i)) {
                    continue;
                }
                // An all-in was called: no betting after the flop.
                let raises: Vec<f64> = codes.iter().filter_map(|c| c.strip_prefix('R')).filter_map(|x| x.parse().ok()).collect();
                if raises.last().is_some_and(|&r| r >= depth * 0.9) {
                    continue;
                }
                let kind = ["limped", "raised", "3-bet", "4-bet"][raises.len().min(3)];
                let range = |i: usize| -> Option<Vec<f64>> { tree.range(&line, &seats[i]).ok().map(|r| combos_of(&r)) };
                let (Some(a), Some(b)) = (range(live[0]), range(live[1])) else { continue };
                let combos = |r: &[f64]| r.iter().sum::<f64>();
                let folded = tree.folded_on_line(&line).unwrap();
                let often: f64 = combos(&a) / 1326.0 * combos(&b) / 1326.0 * folded.iter().map(|f| combos(&combos_of(&f.1)) / 1326.0).product::<f64>();
                if often < 1e-5 {
                    continue;
                }
                let own: Vec<Range> = folded.iter().map(|f| Range(combos_of(&f.1).iter().map(|&x| x as f32).collect())).collect();
                let pot = raises.last().map_or(3.5, |r| 2.0 * r + 1.5);
                // Theta's charts for the seats, 8-handed and, where U8 and U7 are not in the pot, 6-handed.
                let charts = |players: usize| -> Option<serde_json::Value> {
                    let spot = json!({"board": "Kh7d2c", "pot": pot, "stack": depth - pot / 2.0, "seats": {"in_pot": [ours[live[0]], ours[live[1]]], "players": players, "big_blind": 1, "depth_bb": depth}});
                    let b = theta_study::inputs::resolve("postflop_solve", &spot).ok()?["bunching"].clone();
                    (b["method"] == "marginal").then_some(b)
                };
                let (eight, six) = (charts(8), charts(6));
                let mut seed = 7u64;
                for _ in 0..boards {
                    let mut board: Vec<Card> = vec![];
                    while board.len() < 5 {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let c = ((seed >> 33) % 52) as Card;
                        if !board.contains(&c) {
                            board.push(c);
                        }
                    }
                    let text: String = board.iter().map(|&c| card_str(c)).collect();
                    let mut show = |folds: &str, t: &Bunching| {
                        for n in [3, 5] {
                            let hands = |r: &[f64]| -> Vec<((Card, Card), f32)> { (0..52u8).flat_map(|x| (0..x).map(move |y| (x, y))).map(|(x, y)| ((x, y), r[combo_index(x, y)] as f32)).filter(|h| h.1 > 0.0).collect() };
                            let share = misdealt_share(t, &board[..n], &[&hands(&a), &hands(&b)]);
                            println!("{name},{kind},{line},{often:.6},{:.0},{:.0},{folds},{},{share:.6}", combos(&a), combos(&b), &text[..2 * n]);
                        }
                    };
                    show("own", &Bunching::new(&own, &board[..3], BunchingMethod::Marginal).unwrap());
                    for (name, b) in [("charts", &eight), ("charts6", &six)] {
                        if let Some(b) = b {
                            show(name, &theta_study::spots::bunching::build(b, &text[..6], false).unwrap().0);
                        }
                    }
                }
                continue;
            };
            for a in &spot.actions {
                let next = if line.is_empty() { a.code.clone() } else { format!("{line}-{}", a.code) };
                // Three players who put chips in on purpose are not a 2-way pot soon enough to matter here.
                if next.split('-').filter(|c| *c != "F").count() <= 5 {
                    open.push(next);
                }
            }
        }
    }
}
