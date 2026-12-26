//! Looks for decisions that offer the same all-in twice, or a raise over an all-in: chips in fractions can leave a bet a hair
//! below the stack. Builds the trees of drawn spots and of training lines with a few hands a player (the bets do not depend on
//! the ranges) and walks every decision.
//!   cargo run --release -p theta-api --example double_allin SPOTS_PER_RECIPE [LINES.jsonl...]
//! A line needs `pot` and `spr` or `behind`; its tree is the leaf-net one (33 % on the flop, 75 % on the turn, all-in, two bets).

use theta_api::datagen::mixes;
use theta_postflop::range::Range;
use theta_postflop::solver::{BuildOptions, Game};
use theta_postflop::tree::{Action, Node, StreetSizes, TreeConfig};
use theta_preflop::realize::Settings;

#[derive(Default)]
struct Found {
    trees: u64,
    decisions: u64,
    /// Trees with a doubled all-in (pot, stack), and how many decisions have one.
    bad: u64,
    which: Vec<(f64, f64)>,
    /// The first such decision: what each had put in, and its actions.
    first: Option<String>,
    doubled: u64,
}

fn walk(n: &Node, stack: f64, before: [f64; 2], f: &mut Found) -> u64 {
    match n {
        Node::Action(a) => {
            f.decisions += 1;
            // What each action puts in over the whole hand (`invested`), told apart by a millionth of a chip.
            let mut all_ins = 0;
            for x in a.actions.iter() {
                if let Action::Bet(to) = x {
                    let total = before[a.player] + to;
                    all_ins += u64::from(total > stack - 1e-6);
                    all_ins += 2 * u64::from(a.invested[1 - a.player] > stack - 1e-6);
                }
            }
            if all_ins > 1 {
                f.first.get_or_insert_with(|| format!("{:?} put in, the missing part {:e}, actions {}", a.invested, stack - a.invested[1 - a.player], a.actions.iter().map(|x| x.token()).collect::<Vec<_>>().join(" ")));
            }
            u64::from(all_ins > 1) + a.children.iter().map(|c| walk(c, stack, before, f)).sum::<u64>()
        }
        Node::Chance(c) => c.children().iter().map(|k| walk(k, stack, street_start(k).unwrap_or(before), f)).sum(),
        _ => 0,
    }
}

/// What each player had put in when the street of this decision began: at its first decision, `invested`.
fn street_start(n: &Node) -> Option<[f64; 2]> {
    match n {
        Node::Action(a) => Some(a.invested),
        _ => None,
    }
}

fn check(board: &str, pot: f64, stack: f64, s: &Settings, f: &mut Found) {
    let b = &s.bets;
    let street = |bet: &[f64]| StreetSizes { bet: bet.to_vec(), raise: b.raise.clone(), reraise: vec![], donk: (!b.donk.is_empty()).then(|| b.donk.clone()), allin: b.allin };
    let menus = [street(&b.flop), street(&b.turn), street(&b.river)];
    let cfg = TreeConfig { board: theta_postflop::cards::parse_board(board).unwrap(), pot, eff_stack: stack, cap: b.cap, chip_unit: 0.01, sizes: [menus.clone(), menus], ..Default::default() };
    let r = Range::parse("AA,KK,QQ,JJ").unwrap();
    let g = Game::with_options(cfg, [&r, &r], BuildOptions { compressed: true, isomorphic: true }).unwrap_or_else(|e| panic!("{board} {pot} {stack}: {e}"));
    f.trees += 1;
    let bad = walk(&g.root, stack, [0.0; 2], f);
    f.doubled += bad;
    if bad > 0 {
        f.bad += 1;
        f.which.push((pot, stack));
    }
}

fn say(name: &str, f: &Found) {
    println!("{name}: {} trees, {} decisions; with a doubled all-in: {} trees, {} decisions{}", f.trees, f.decisions, f.bad, f.doubled, f.first.as_ref().map_or(String::new(), |x| format!("\n  pot and stack: {:?}\n  the first decision: {x}", f.which)));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let spots: u64 = args.first().and_then(|x| x.parse().ok()).unwrap_or(200);
    let (mut seen, mut leaf) = (Vec::new(), None);
    for m in mixes::builtin().iter().filter(|m| m.draw.is_some()) {
        let s = m.solve.as_ref().unwrap();
        leaf.get_or_insert(s);
        let mut f = Found::default();
        for n in 0..spots {
            let d = m.draw.as_ref().unwrap().drawn(n).unwrap();
            if d.players.len() == 2 {
                check(&d.board, d.pot_bb, d.players[0].1.min(d.players[1].1), s, &mut f);
            }
        }
        if f.trees > 0 {
            say(&format!("mix {} {}", m.id(), m.entry.name), &f);
        }
        seen.push(m.id());
    }
    for file in &args[1..] {
        let mut f = Found::default();
        // A tree depends on pot and stack alone: each pair once.
        let mut pairs: Vec<(f64, f64)> = std::fs::read_to_string(file)
            .unwrap()
            .lines()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|v| {
                let pot = v["pot"].as_f64()?;
                let behind = |b: &serde_json::Value| Some(b[0].as_f64()?.min(b[1].as_f64()?));
                Some((pot, behind(&v["behind"]).or_else(|| Some(v["spr"].as_f64()? * pot))?))
            })
            .collect();
        pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        pairs.dedup();
        for &(pot, stack) in &pairs {
            check("Ks7d2c", pot, stack, leaf.unwrap(), &mut f);
        }
        say(&format!("{file} ({} different pots and stacks)", pairs.len()), &f);
    }
    // The case the fault was found on, with several menus, so that a clean count means something.
    let r = Range::parse("AA,KK").unwrap();
    for (bet, raise, unit) in [("33,75", "60", 0.0001), ("33,75", "60", 0.01), ("50", "50", 0.0001), ("33,50,75,100", "50,100", 0.0001), ("25,60,130", "33,55", 0.0001)] {
        let list = |t: &str| t.split(',').map(|x| x.parse::<f64>().unwrap()).collect::<Vec<f64>>();
        let menu = StreetSizes { bet: list(bet), raise: list(raise), reraise: vec![], donk: None, allin: true };
        let menus = [menu.clone(), menu.clone(), menu];
        let cfg = TreeConfig { board: theta_postflop::cards::parse_board("Ks7d2c9h").unwrap(), pot: 5.375, eff_stack: 22.375, cap: 4, chip_unit: unit, sizes: [menus.clone(), menus], ..Default::default() };
        let g = Game::with_options(cfg, [&r, &r], BuildOptions { compressed: true, isomorphic: true }).unwrap();
        let mut f = Found { trees: 1, ..Default::default() };
        f.doubled = walk(&g.root, 22.375, [0.0; 2], &mut f);
        f.bad = u64::from(f.doubled > 0);
        say(&format!("known case: a turn, pot 5.375, stack 22.375, unit {unit}, bets {bet}, raises {raise}, all-in"), &f);
    }
}
