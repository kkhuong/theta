//! What each of three players could still win against a sampled all-in-or-fold solve, counted by a second, plain program: it deals cards, plays the
//! solve's strategies, settles the pots and values the stacks by itself. It shares the solve's tree and strategies and the evaluator of seven cards, nothing
//! of the engines' dealing, pots or equities. To hold `McSolver::gains` against (results/answer_quality_2027-01-01, "Three players").
//!
//!   cargo run --release -p theta-preflop --example three_players_counted -- chips|prizes SOLVE_DEALS COUNT_DEALS [SEED]

use std::collections::BTreeMap;
use theta_cards::bunching::panel::Draw;
use theta_cards::eval::evaluate;
use theta_preflop::betting::{ActionKind, AnteType, HandSetup};
use theta_preflop::hands::{class_of_cards, NUM_CLASSES};
use theta_preflop::mc::{McSolver, Rng, Sampling};
use theta_preflop::nash::EquityModel;
use theta_preflop::tree::TreeRules;

const PLAYERS: usize = 3;
/// Big blinds, first to act first: the button, the small blind, the big blind (who posts the ante, and posts it first).
const STACKS_BB: [f64; PLAYERS] = [12.0, 20.0, 15.0];
const BLINDS_BB: [f64; PLAYERS] = [0.0, 0.5, 1.0];
const ANTE_BB: f64 = 1.0;
const PRIZES: [f64; PLAYERS] = [50.0, 30.0, 20.0];
/// A big blind as the setup counts chips.
const BB: f64 = 200_000.0;
/// New deals the sampled measure takes for each player.
const MEASURED_WITH: u64 = 2_000_000;

/// What a player has put in, and whether the hand is still his.
#[derive(Clone, Copy)]
struct Seat {
    bet: f64,
    folded: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Worth {
    Chips,
    Prizes,
}

/// The stacks after the hand: each layer of the bets goes to the best hand among those who paid it.
fn settle(seats: &[Seat; PLAYERS], strength: &[i16; PLAYERS]) -> [f64; PLAYERS] {
    let mut stacks = [0.0; PLAYERS];
    for p in 0..PLAYERS {
        stacks[p] = STACKS_BB[p] - seats[p].bet - if p == PLAYERS - 1 { ANTE_BB } else { 0.0 };
    }
    let mut levels: Vec<f64> = seats.iter().filter(|s| !s.folded).map(|s| s.bet).collect();
    levels.sort_by(f64::total_cmp);
    levels.dedup();
    let (mut below, mut ante) = (0.0, ANTE_BB);
    for (i, &level) in levels.iter().enumerate() {
        // (Who folded may have put in more than the last one who stays: it is his all the same.)
        let top = if i + 1 == levels.len() {
            f64::INFINITY
        } else {
            level
        };
        let layer: f64 = seats
            .iter()
            .map(|s| (s.bet.min(top) - below).max(0.0))
            .sum();
        let in_it: Vec<usize> = (0..PLAYERS)
            .filter(|&p| !seats[p].folded && seats[p].bet >= level)
            .collect();
        let best = in_it
            .iter()
            .map(|&p| strength[p])
            .max()
            .expect("somebody stays");
        let winners: Vec<usize> = in_it.into_iter().filter(|&p| strength[p] == best).collect();
        for &w in &winners {
            stacks[w] += (layer + ante) / winners.len() as f64;
        }
        (below, ante) = (level, 0.0);
    }
    stacks
}

/// The chance of first place goes by chips, then the same among the others. Who is out finishes behind everybody with chips; of two who are out the one
/// who had more before the hand finishes higher.
fn prizes(stacks: &[f64; PLAYERS]) -> [f64; PLAYERS] {
    let mut won = [0.0; PLAYERS];
    let mut alive: Vec<usize> = (0..PLAYERS).filter(|&p| stacks[p] > 1e-9).collect();
    let mut out: Vec<usize> = (0..PLAYERS).filter(|&p| stacks[p] <= 1e-9).collect();
    out.sort_by(|&a, &b| STACKS_BB[b].total_cmp(&STACKS_BB[a]));
    for (i, &p) in out.iter().enumerate() {
        won[p] = PRIZES[alive.len() + i];
    }
    share_places(stacks, &mut alive, 0, 1.0, &mut won);
    won
}

fn share_places(
    stacks: &[f64; PLAYERS],
    left: &mut Vec<usize>,
    place: usize,
    chance: f64,
    won: &mut [f64; PLAYERS],
) {
    let chips: f64 = left.iter().map(|&p| stacks[p]).sum();
    for i in 0..left.len() {
        let p = left.remove(i);
        let here = chance * stacks[p] / chips;
        won[p] += here * PRIZES[place];
        share_places(stacks, left, place + 1, here, won);
        left.insert(i, p);
    }
}

/// The solve's tree with its strategies, for a quick walk.
enum Spot {
    Decision {
        player: usize,
        plays: Vec<Vec<f64>>,
        next: Vec<(Seat, Spot)>,
        place: usize,
    },
    End,
}

fn spot(mc: &McSolver, node: usize, seats: [Seat; PLAYERS], places: &mut usize) -> Spot {
    let Some(d) = mc.nodes[node].decision() else {
        return Spot::End;
    };
    let place = *places;
    *places += 1;
    let next = d.children.iter().map(|&child| {
        let action = mc.nodes[child].edge[0];
        let before = seats[d.actor];
        let seat = match action.kind {
            ActionKind::Fold => Seat {
                folded: true,
                ..before
            },
            ActionKind::Check => before,
            ActionKind::Call => Seat {
                bet: before.bet + action.amount as f64 / BB,
                ..before
            },
            ActionKind::Raise => Seat {
                bet: action.amount as f64 / BB,
                ..before
            },
        };
        let mut then = seats;
        then[d.actor] = seat;
        (seat, spot(mc, child, then, places))
    });
    let next = next.collect();
    Spot::Decision {
        player: d.actor,
        plays: (0..NUM_CLASSES).map(|c| d.average(c)).collect(),
        next,
        place,
    }
}

/// For each decision and class of its player: what each action brings, by how often the others let it come there.
type Sums = BTreeMap<usize, Vec<[f64; 4]>>;

struct Deal {
    class: [usize; PLAYERS],
    strength: [i16; PLAYERS],
}

/// What the hand is worth to `who` from here on, the others' chances to get here in `reach`.
fn walk(
    at: &Spot,
    deal: &Deal,
    seats: [Seat; PLAYERS],
    who: usize,
    reach: f64,
    worth: Worth,
    sums: &mut Sums,
) -> f64 {
    let Spot::Decision {
        player,
        plays,
        next,
        place,
    } = at
    else {
        let stacks = settle(&seats, &deal.strength);
        return match worth {
            Worth::Chips => stacks[who],
            Worth::Prizes => prizes(&stacks)[who],
        };
    };
    let strategy = &plays[deal.class[*player]];
    let mut value = 0.0;
    for (a, (seat, below)) in next.iter().enumerate() {
        let mut then = seats;
        then[*player] = *seat;
        let theirs = if *player == who { 1.0 } else { strategy[a] };
        if theirs == 0.0 {
            continue;
        }
        let brings = walk(below, deal, then, who, reach * theirs, worth, sums);
        if *player == who {
            sums.entry(*place)
                .or_insert_with(|| vec![[0.0; 4]; NUM_CLASSES])[deal.class[who]][a] +=
                reach * brings;
        }
        value += strategy[a] * brings;
    }
    value
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: u64| {
        a.get(i)
            .map_or(or, |x| x.parse::<f64>().expect("a number") as u64)
    };
    let worth = if a[0] == "prizes" {
        Worth::Prizes
    } else {
        Worth::Chips
    };
    let (solve, count, seed) = (number(1, 300_000), number(2, 100_000_000), number(3, 1));
    let threads = std::thread::available_parallelism().map_or(1, usize::from);

    let mut setup = HandSetup::new(
        STACKS_BB.map(|s| (s * BB) as i64).to_vec(),
        BB as i64,
        BB as i64 / 2,
        BB as i64,
    );
    setup.ante_type = AnteType::BigBlindAnteFirst;
    let model = match worth {
        Worth::Chips => EquityModel::ChipEv { rake: None },
        Worth::Prizes => EquityModel::Icm {
            payouts: PRIZES.to_vec(),
            bounty: None,
        },
    };
    let mut mc = McSolver::new(
        setup,
        model,
        PLAYERS,
        &TreeRules::PushFold,
        Sampling::Pruned,
        Rng::for_worker(seed, 0),
    )
    .unwrap();
    mc.run_parallel(solve, threads, seed);

    let start = BLINDS_BB.map(|bet| Seat { bet, folded: false });
    let tree = spot(&mc, 0, start, &mut 0);
    let counted: Vec<[Sums; PLAYERS]> = std::thread::scope(|scope| {
        let work = |worker: u64| {
            let tree = &tree;
            move || {
                let mut sums: [Sums; PLAYERS] = Default::default();
                let mut rng = Rng::for_worker(seed + 77, worker);
                for _ in 0..count / threads as u64 {
                    // Cards are drawn one after another, each again while it is out of the deck.
                    let mut used = 0u64;
                    let mut draw = |cards: usize| {
                        let mut drawn = 0u64;
                        while drawn.count_ones() < cards as u32 {
                            let card = 1u64 << rng.below(52);
                            drawn |= card & !used;
                        }
                        used |= drawn;
                        drawn
                    };
                    let hands: [u64; PLAYERS] = std::array::from_fn(|_| draw(2));
                    let board = draw(5);
                    let deal = Deal {
                        class: hands.map(|h| class_of(h)),
                        strength: hands.map(|h| evaluate(h | board)),
                    };
                    for (who, sums) in sums.iter_mut().enumerate() {
                        walk(tree, &deal, start, who, 1.0, worth, sums);
                    }
                }
                sums
            }
        };
        let handles: Vec<_> = (0..threads as u64).map(|w| scope.spawn(work(w))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    // (No decision of a player comes after another of his here: all in or fold.)
    let pot = match worth {
        Worth::Chips => 2.5,
        Worth::Prizes => 2.5 * PRIZES.iter().sum::<f64>() / STACKS_BB.iter().sum::<f64>(),
    };
    let unit = if worth == Worth::Chips {
        BB / 100.0
    } else {
        1.0
    };
    let gains = mc.gains(MEASURED_WITH, threads, seed + 1000).unwrap();
    for who in 0..PLAYERS {
        let mut total: Sums = BTreeMap::new();
        for (place, rows) in counted.iter().flat_map(|sums| &sums[who]) {
            let into = total
                .entry(*place)
                .or_insert_with(|| vec![[0.0; 4]; NUM_CLASSES]);
            into.iter_mut()
                .zip(rows)
                .for_each(|(t, r)| t.iter_mut().zip(r).for_each(|(t, r)| *t += r));
        }
        let mut gain = 0.0;
        each(&tree, &mut |place, plays| {
            for (class, brings) in total.get(&place).into_iter().flatten().enumerate() {
                let played: f64 = plays[class].iter().zip(brings).map(|(x, v)| x * v).sum();
                gain += brings[..plays[class].len()]
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max)
                    - played;
            }
        });
        let (counted, pct) = (gain / count as f64 / pot * 100.0, |x: f64| {
            x / unit / pot * 100.0
        });
        println!(
            "player {who}: counted {counted:.4} %, measured {:.4} ± {:.4}, at most {:.4}",
            pct(gains[who].at_least),
            pct(gains[who].error),
            pct(gains[who].at_most)
        );
    }
}

fn each(at: &Spot, see: &mut impl FnMut(usize, &[Vec<f64>])) {
    if let Spot::Decision {
        plays, next, place, ..
    } = at
    {
        see(*place, plays);
        next.iter().for_each(|(_, below)| each(below, see));
    }
}

fn class_of(hand: u64) -> usize {
    let (low, high) = (hand.trailing_zeros(), 63 - hand.leading_zeros());
    class_of_cards(low as u8, high as u8)
}
