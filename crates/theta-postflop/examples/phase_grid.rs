//! Fingerprints of a fixed grid of postflop solves: flop texture x stack depth x street x storage, with the model (chip EV,
//! rake, ICM, nodelock, bunching weights) and the suit reduction rotating over it. For comparing two builds, or the phases on
//! and off (`kernel::phases`), bit for bit; written for the review in results/cpu_speed_arm64_2026-12-24/REVIEW.md.
//! `phase_bits` draws random spots with narrow flop ranges; this one names what it covers.
//!
//!   phase_grid 2way|3way PART PARTS > a.txt     (every PARTS-th case from PART on; RAYON_NUM_THREADS picks the threads)
//!
//! A line per case: its name, then the hash of every regret and sum, every hand's EV, the values, the best responses and
//! the check's numbers, after the first half of the iterations and at the end. No ante or blind is modelled: the pot is dead
//! money at the root. Stacks are given behind, as multiples of the pot (2-way) or in bb with a 9 bb pot (3-way).

use theta_runtime::error::Error;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use theta_cards::bunching::{Bunching, BunchingMethod};
use theta_postflop::cards::parse_board;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::multiway::payoff::{EndValue, HandEnd, PayoffModel, RakeRule};
use theta_postflop::multiway::showdown::Kind;
use theta_postflop::multiway::solver::range_swaps;
use theta_postflop::multiway::{tree as mt, Game as Game3};
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{build_compact, build_without_sums, Node, StreetSizes, TreeConfig};
use theta_postflop::Game;

type H = std::collections::hash_map::DefaultHasher;
/// A case's name and the hash of its solve.
type Solve = fn(usize) -> (String, u64);

/// Flop texture, then a board whose first 3 / 4 / 5 cards are the flop / turn / river.
const BOARDS: [(&str, &str); 8] = [
    ("rainbow-high-dry", "Kh7d2c5s9h"),
    ("rainbow-connected", "9s8d7c2hKd"),
    ("two-tone-high", "Qh9h4c2d2s"),
    ("two-tone-low", "6s4s2d3cTs"),
    ("monotone", "Jh8h3h5cAh"),
    ("paired", "8d8c3hKs3d"),
    ("trips", "5s5h5dQc2h"),
    ("broadway", "TsJdQcKhAs"),
];
const WIDE: [&str; 3] = [
    "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o",
    "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo",
    "TT-22,AQs-A6s,KTs+,QTs+,J9s+,T8s+,98s,87s,76s,65s,AQo-AJo,KQo",
];
const FLOP: [&str; 3] = [
    "99,55,44,A8s,A3s,K9s,QJs,98s,76s,64s,KQo",
    "AA,QQ,88,AKs,A5s,KJs,T9s,87s,AQo",
    "JJ,TT,33,AJs,KQs,65s",
];

fn f32s(v: &[f32], h: &mut H) {
    v.iter().for_each(|x| x.to_bits().hash(h));
}

fn f64s(v: &[f64], h: &mut H) {
    v.iter().for_each(|x| x.to_bits().hash(h));
}

fn hash2(n: &Node, h: &mut H) {
    match n {
        Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.sums(), h);
            a.children.iter().for_each(|c| hash2(c, h));
        }
        Node::Chance(c) => c.children_iter().for_each(|(_, c)| c.with(|n| hash2(n, h))),
        _ => {}
    }
}

fn state2(g: &Game, h: &mut H) {
    hash2(&g.root, h);
    let e = g.exploitability_fast();
    f64s(&[e.0, e.1[0], e.1[1]], h);
    f64s(&g.ev_fast(), h);
    (0..2).for_each(|p| f64s(&g.hand_evs_fast(p), h));
}

/// A row that plays action `h % acts` with hand `h` most of the time; `pure`: action 0 with every hand (the other lines
/// go without reach).
fn locked(acts: usize, hands: usize, pure: bool) -> Vec<f32> {
    let share = |a: usize, h: usize| match (pure, a == h % acts) {
        (true, _) => f32::from(a == 0),
        (_, true) => 0.7,
        _ => 0.3 / (acts - 1).max(1) as f32,
    };
    (0..acts)
        .flat_map(|a| (0..hands).map(move |h| share(a, h)))
        .collect()
}

fn two(case: usize) -> (String, u64) {
    let (street, case) = (case % 5, case / 5);
    let (b, case) = (case % 8, case / 8);
    let (d, s) = (case % 4, case / 4);
    let (cards, half) = [(5, 6), (5, 6), (4, 3), (4, 3), (3, 1)][street];
    let depth = [0.5, 2.0, 4.5, 12.0][d];
    let storage = ["f32", "16bit", "compact", "li"][s];
    // Each (texture, depth, storage) meets two models on the river, two on the turn.
    let model = [
        "chips", "rake", "icm", "lock", "pure", "bunching", "rake+icm",
    ][(b + 2 * d + 3 * s + 4 * street) % 7];
    let iso = (b + d + s + street).is_multiple_of(2);
    let bets = match (cards, d) {
        (3, _) => vec![75.0],
        (_, 0) => vec![33.0],
        _ => vec![33.0, 100.0],
    };
    let sizes = StreetSizes {
        bet: bets,
        raise: if cards == 5 { vec![60.0] } else { vec![] },
        reraise: vec![],
        donk: None,
        allin: cards != 3 || d < 2,
    };
    let street_sizes = [sizes.clone(), sizes.clone(), sizes];
    let board = parse_board(&BOARDS[b].1[..2 * cards]).unwrap();
    let cfg = TreeConfig {
        board: board.clone(),
        pot: 100.0,
        eff_stack: 100.0 * depth,
        sizes: [street_sizes.clone(), street_sizes],
        cap: if cards == 5 { 3 } else { 1 },
        ..Default::default()
    };
    let r = if cards == 3 { FLOP } else { WIDE };
    let (o, i) = (Range::parse(r[0]).unwrap(), Range::parse(r[1]).unwrap());
    let make = || {
        let how = BuildOptions {
            compressed: storage == "16bit",
            isomorphic: iso,
        };
        Game::with_options(cfg.clone(), [&o, &i], how)
    };
    let mut g = match storage {
        "li" => build_without_sums(make),
        "compact" => build_compact(make),
        _ => make(),
    }
    .unwrap();
    if matches!(storage, "li" | "compact") {
        g.set_kernel_options(KernelOptions {
            variant: CfrVariant::DcfrPlus,
            prune: None,
            last_iterate: true,
        });
    }
    let mut h = H::new();
    let mut did = "";
    if model.contains("rake") {
        (g.rake_fraction, g.rake_cap) = (0.05, 8.0);
    }
    if model.contains("icm") {
        let stacks = [100.0 * depth * 1.6, 100.0 * depth];
        g.set_icm(stacks, &[150.0, 40.0], &[50.0, 30.0, 20.0])
            .unwrap();
    }
    if model == "bunching" {
        let folded = [Range::parse("22-77,A2o-A8o,K9o,QTo,J9s").unwrap()];
        let b = Bunching::new(&folded, &board[..3], BunchingMethod::Marginal).unwrap();
        g.set_bunching(&b).unwrap();
    }
    if matches!(model, "lock" | "pure") {
        let (p, row) = g.strategy_at("r:0").unwrap();
        let n = g.t.hands[p].len();
        let row = locked(row.len() / n, n, model == "pure");
        let mask: Vec<bool> = (0..n).map(|h| h % 3 != 0).collect();
        let part = (model == "lock").then_some(&mask[..]);
        did = match g.lock_strategy("r:0", &row, part) {
            Ok(_) => " locked",
            Err(_) => " lock refused",
        };
    }
    for _ in 0..2 {
        (0..half).for_each(|_| g.iterate());
        state2(&g, &mut h);
    }
    let street = ["flop", "turn", "river"][cards - 3];
    let name = format!(
        "2way {street} {} behind {depth} pots {storage} {model}{did} iso {iso}",
        BOARDS[b].0
    );
    (name, h.finish())
}

fn chips(end: &HandEnd) -> Vec<f64> {
    end.stacks
        .iter()
        .map(|&s| s as f64 / mt::UNIT as f64)
        .collect()
}

/// Chip EV, or (`Some`) Malmuth-Harville with two more players at the table.
struct Value(bool);

impl EndValue for Value {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        fn equity(stacks: &[f64], who: usize, pay: &[f64]) -> f64 {
            let (Some(first), true) = (pay.first(), stacks[who] > 0.0) else {
                return 0.0;
            };
            let total: f64 = stacks.iter().sum();
            let mut v = stacks[who] / total * first;
            for k in (0..stacks.len()).filter(|&k| k != who && stacks[k] > 0.0) {
                let mut rest = stacks.to_vec();
                rest[k] = 0.0;
                v += stacks[k] / total * equity(&rest, who, &pay[1..]);
            }
            v
        }
        let mut stacks = chips(end);
        if self.0 {
            return Ok(stacks);
        }
        stacks.extend([22.0, 60.0]);
        Ok((0..end.stacks.len())
            .map(|p| equity(&stacks, p, &[40.0, 28.0, 18.0, 14.0]))
            .collect())
    }
    fn chip_ev(&self) -> bool {
        self.0
    }
}

fn hash3(n: &mt::Node, h: &mut H) {
    match n {
        mt::Node::Action(a) => {
            f32s(&a.regrets, h);
            f32s(&a.strat_sum, h);
            if let Some(p) = a.packed.as_ref() {
                p.regrets.hash(h);
                p.strat.hash(h);
                f32s(&[p.rscale / 32767.0, p.sscale / 65535.0], h);
            }
            a.children.iter().for_each(|c| hash3(c, h));
        }
        mt::Node::Chance(c) => c.children.iter().for_each(|c| hash3(c, h)),
        mt::Node::Terminal(_) => {}
    }
}

fn state3(g: &Game3, h: &mut H) {
    hash3(&g.root, h);
    let now = g.gains();
    f64s(&now.ev, h);
    f64s(&now.gain, h);
    now.root.iter().for_each(|v| f32s(v, h));
}

fn three(case: usize) -> (String, u64) {
    let u = |x: f64| (x * mt::UNIT as f64).round() as i64;
    let (street, case) = (case % 4, case / 4);
    let (b, case) = (case % 8, case / 8);
    let (d, packed) = (case % 5, case / 5 == 1);
    let (cards, half) = [(5, 2), (5, 2), (4, 1), (3, 1)][street];
    let stacks = [
        [5.0; 3],
        [12.0, 30.0, 9.0],
        [45.0, 20.0, 30.0],
        [60.0; 3],
        [97.5; 3],
    ][d];
    let model = [
        "chips", "icm", "rake", "lock", "icm+rake", "pure", "bunching", "icm+lock",
    ][(b + 3 * d + 5 * packed as usize + 4 * (street / 2) + street) % 8];
    let menu = StreetSizes {
        bet: if cards == 5 {
            vec![33.0, 75.0]
        } else {
            vec![50.0]
        },
        raise: vec![],
        allin: cards != 3 && (cards == 5 || d < 3),
        ..Default::default()
    };
    let ranges: Vec<Vec<f32>> = if cards == 5 { WIDE } else { FLOP }
        .iter()
        .map(|t| Range::parse(t).unwrap().0.to_vec())
        .collect();
    let mut cfg = mt::TreeConfig {
        board: parse_board(&BOARDS[b].1[..2 * cards]).unwrap(),
        pot: u(9.0),
        stacks: stacks.map(u).to_vec(),
        menus: vec![[menu.clone(), menu.clone(), menu]; 3],
        cap: if cards == 5 { 2 } else { 1 },
        allin_threshold: 0.0,
        allin_commit: [0.0; 3],
        caps: mt::Caps::default(),
        round_to: u(0.1),
        chip: mt::UNIT,
        sit_out: vec![false; 3],
        iso_swaps: [false; 6],
    };
    // (The nodelock below tells suits apart: `Game::lock` takes it on the full tree alone.)
    let iso = (b + d + packed as usize).is_multiple_of(2) && !model.contains("lock");
    if iso {
        cfg.iso_swaps = range_swaps(&cfg, &ranges);
    }
    let pay = PayoffModel {
        value: Arc::new(Value(!model.contains("icm"))),
        seat: vec![0, 1, 2],
        behind: cfg.stacks.clone(),
        pot: cfg.pot,
        before: Default::default(),
        rake: model.contains("rake").then(|| RakeRule {
            fraction: 0.05,
            cap: u(1.0),
        }),
        baseline: vec![0.0; 3],
    };
    let mut g = Game3::new_with(cfg, &ranges, &pay, Kind::Fast, 1 << 32, Some(packed)).unwrap();
    if model == "bunching" {
        g.set_bunching(2, &|dead| 1.0 + 0.01 * (dead % 97) as f64 / 97.0).unwrap();
    }
    if model.contains("lock") || model == "pure" {
        let mt::Node::Action(a) = &g.root else {
            panic!("a decision")
        };
        let (player, acts) = (a.player, a.actions.len());
        let rows = locked(acts, 1326, model == "pure");
        let rows: Vec<Vec<f32>> = rows.chunks(1326).map(|r| r.to_vec()).collect();
        let mask: Vec<bool> = (0..1326).map(|h| model == "pure" || h % 3 != 0).collect();
        g.lock("", player, &rows, &mask).unwrap();
    }
    let mut h = H::new();
    for _ in 0..2 {
        (0..half).for_each(|_| g.iterate());
        state3(&g, &mut h);
    }
    let street = ["flop", "turn", "river"][cards - 3];
    let storage = if packed { "16bit" } else { "f32" };
    let name = format!(
        "3way {street} {} behind {stacks:?} {storage} {model} iso {iso}",
        BOARDS[b].0
    );
    (name, h.finish())
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [kind, part, parts] = &a[..] else {
        panic!("phase_grid 2way|3way PART PARTS")
    };
    let (part, parts): (usize, usize) = (part.parse().unwrap(), parts.parse().unwrap());
    let (cases, solve): (usize, Solve) = match kind.as_str() {
        "2way" => (5 * 8 * 4 * 4, two),
        "3way" => (4 * 8 * 5 * 2, three),
        k => panic!("kind {k}"),
    };
    for case in (part..cases).step_by(parts) {
        let (name, bits) = solve(case);
        println!("{case} {bits:016x} {name}");
    }
}
