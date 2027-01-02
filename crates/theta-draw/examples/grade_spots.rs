//! How far a saved table strategy is from perfect from a round on, on usual lines and on rare ones.
//!
//!     cargo run --release -p theta-draw --example grade_spots -- FILE PLAYERS LINES [STREET] [UNTIL] [SEED] [BETS] [EARLIER_DRAWS] [STACK] [LINES_OF]
//!
//! STREET is "draw 3" (the default, a second a line), "draw 2" or "draw 1" (about a minute). The perfect opponent leaves the strategy until
//! the round UNTIL is over, draw 3 unless said: with UNTIL the same as STREET, what that round alone gives up. BETS a round and
//! EARLIER_DRAWS remembered are for a strategy made with others than Theta keeps, STACK (big blinds each) for one of another
//! depth; "-" stands for what Theta keeps. LINES_OF is another strategy of the same game, whose lines are graded: two
//! strategies are only compared fairly on the same lines.
//!
//! Half of the lines are played as the strategy plays, the other half with ever more actions picked blindly. Each that
//! leaves two players at STREET is graded: what a perfect opponent wins from there on, as a share of the pot, beside
//! how often that line comes up at all. What a strategy never does is not walked.

use std::path::Path;
use theta_draw::hands::draw_value::Rng;
use theta_draw::rules::Street;
use theta_draw::solve::table::{TableSpec, TableStrategy};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, players, lines, ..] = &args[..] else {
        eprintln!(
            "grade_spots FILE PLAYERS LINES [STREET] [UNTIL] [SEED] [BETS] [EARLIER_DRAWS] [STACK] [LINES_OF]"
        );
        std::process::exit(2);
    };
    let (players, lines): (usize, usize) = (
        players.parse().expect("PLAYERS"),
        lines.parse().expect("LINES"),
    );
    let round = |i: usize| {
        args.get(i).map_or(Street::Draw3, |x| {
            let found = Street::ALL.into_iter().find(|s| s.word() == x);
            found.expect("a round, such as \"draw 2\"")
        })
    };
    let (street, until) = (round(3), round(4));
    let seed = args.get(5).map_or(1, |s| s.parse().expect("SEED"));
    let other = |i: usize| args.get(i).filter(|x| *x != "-");
    let mut spec = other(8).map_or(TableSpec::kept(players), |x| {
        TableSpec::kept_with(players, x.parse().expect("STACK"))
    });
    if let Some(bets) = other(6) {
        spec.max_bets = bets.parse().expect("BETS");
    }
    if let Some(draws) = other(7) {
        spec.two_way.earlier_draws = draws.parse().expect("EARLIER_DRAWS");
    }
    let s = TableStrategy::open_filed(spec.clone(), Path::new(file)).expect("FILE");
    let leads = other(9).map(|x| TableStrategy::open_filed(spec, Path::new(x)).expect("LINES_OF"));
    let leads = leads.as_ref().unwrap_or(&s);
    let mut rng = Rng::new(seed);
    let (mut usual, mut all) = (Vec::new(), Vec::new());
    while all.len() < lines {
        let played = all.len() % 2 == 0;
        let blind = if played { 0.0 } else { rng.unit() };
        let Some((line, often)) = leads.some_line(street, blind, &mut rng) else {
            continue;
        };
        // None: training never was there at all.
        let off = s.loss_after(&line, until).ok();
        all.push((often, off));
        if played {
            usual.extend(off);
        }
    }
    println!(
        "{players}-max, {} passes, {lines} lines, from {street} until after {until}",
        s.passes()
    );
    let mean = usual.iter().sum::<f64>() / usual.len() as f64;
    println!(
        "as it is played: off by {:.2}% of the pot on average",
        100.0 * mean
    );
    for (name, from, to) in [
        ("1 in 1,000 or more", 1e-3, 1.1),
        ("1 in 10,000", 1e-4, 1e-3),
        ("1 in 100,000", 1e-5, 1e-4),
        ("1 in a million", 1e-6, 1e-5),
        ("1 in 10 million", 1e-7, 1e-6),
        ("1 in a billion", 1e-9, 1e-7),
        ("rarer", 0.0, 1e-9),
    ] {
        let of: Vec<Option<f64>> = all
            .iter()
            .filter(|x| x.0 >= from && x.0 < to)
            .map(|x| x.1)
            .collect();
        let mut off: Vec<f64> = of.iter().flatten().copied().collect();
        off.sort_by(f64::total_cmp);
        if let (Some(half), Some(most)) = (off.get(off.len() / 2), off.last()) {
            println!(
                "{name:20} {:3} lines: half are off by less than {:.2}%, the worst by {:.1}%; {} never trained",
                of.len(),
                100.0 * half,
                100.0 * most,
                of.len() - off.len()
            );
        }
    }
}
