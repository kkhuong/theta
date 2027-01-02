//! How well draw 1 is played with a net for what follows it, beside the trained table.
//!
//!     cargo run --release -p theta-draw --example grade_draw_one -- FILE PLAYERS NET LINES [SEED]
//!
//! Every other line is played as the strategy plays, the rest with ever more actions picked blindly, and none comes twice. Draw 1 is solved with the
//! net (200 passes), then all 144 spots after it without the net (200 passes), which says what a perfect opponent really
//! wins. A minute or two a line on a graphics card (feature `gpu-cubecl`), many minutes on a processor.

use std::path::Path;
use theta_draw::hands::draw_value::Rng;
use theta_draw::rules::Street;
use theta_draw::solve::draw_one::{Grade, Grader};
use theta_draw::solve::spot::Choice;
use theta_draw::solve::table::{TableSpec, TableStrategy};
use theta_draw::solve::SolveError;

const PASSES: (u32, u32) = (200, 200);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, net, lines, rest @ ..] = &args[..] else {
        eprintln!("grade_draw_one FILE PLAYERS NET LINES [SEED]");
        std::process::exit(2);
    };
    let (lines, seed): (usize, u64) = (lines.parse()?, rest.first().map_or(Ok(1), |x| x.parse())?);
    let s = TableStrategy::open_filed(TableSpec::kept(players.parse()?), Path::new(file))?;
    let grader = Grader::new(&s, Path::new(net), PASSES)?;
    let mut rng = Rng::new(seed);
    let (mut all, mut seen): (Vec<(bool, Grade)>, Vec<Vec<Choice>>) = Default::default();
    println!("% of the pot a perfect opponent wins by leaving the strategy in draw 1");
    while all.len() < lines {
        let usual = all.len() % 2 == 0;
        let blind = if usual { 0.0 } else { rng.unit() };
        let Some((line, often)) = s.some_line(Street::Draw1, blind, &mut rng) else {
            continue;
        };
        if seen.contains(&line) {
            continue;
        }
        seen.push(line.clone());
        let x = match grader.grade(&line) {
            Ok(x) => x,
            // Training never was there at all.
            Err(e) if e.case() == Some(&SolveError::NeverPlayed) => continue,
            Err(e) => return Err(e.into()),
        };
        println!(
            "pot {:4}, 1 in {:.0}: trained {:.2}, with the net {:.2} (it says {:.2}); the net is {:.2} off about what follows",
            x.pot,
            1.0 / often,
            100.0 * x.trained,
            100.0 * x.solved,
            100.0 * x.claimed,
            100.0 * x.net
        );
        all.push((usual, x));
    }
    for (name, usual) in [("usual lines", true), ("rare lines", false)] {
        let of: Vec<Grade> = all.iter().filter(|x| x.0 == usual).map(|x| x.1).collect();
        let mean = |f: fn(&Grade) -> f64| 100.0 * of.iter().map(f).sum::<f64>() / of.len() as f64;
        println!(
            "{name}, {}: trained {:.2}, with the net {:.2}; the net is {:.2} off",
            of.len(),
            mean(|x| x.trained),
            mean(|x| x.solved),
            mean(|x| x.net)
        );
    }
    Ok(())
}
