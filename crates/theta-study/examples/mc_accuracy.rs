//! How near the sampled measure of a Monte Carlo solve (`McSolver::gains`) comes to the truth: the strategies go into the enumerated engine,
//! whose exploitability counts every hand and board (results/answer_quality_2027-01-01).
//!
//!   cargo run --release -p theta-study --example mc_accuracy -- SPOT SOLVE_DEALS MEASURE_DEALS [SEED]
//!
//! SPOT: hu10, hu20 (all-in or fold, heads-up), hu25r (heads-up with raises), ft3, ft6 (ICM final tables of plateau_preflop.rs), p6 (six players, 12bb, chips).
//!
//!   ... --example mc_accuracy -- moves SPOT [REFERENCE_DEALS]
//!
//! How much the answers still move: solves of more and more deals against one of REFERENCE_DEALS with another seed, at the decisions reached at least 1 % of
//! the time (the worst of them), beside what the measure says. Prints a table (tabs).
//!
//!   ... --example mc_accuracy -- deals SPOT SOLVE_DEALS [MOST]
//!
//! What the measure says of one solve with more and more new deals, up to MOST (500,000): how many are enough. Spots that end in `post` have one bet size after
//! the flop, hands grouped by class.
//!
//!   ... --example mc_accuracy -- settles SPOT [TIMES] [SEED] [MOST_DEALS]
//!
//! A solve that stops by itself: what it finds at each look, and how far its play then is from TIMES as many deals with another seed (4; 0: no such solve). MOST_DEALS: it ends there, settled or not.
//!   ... --example mc_accuracy -- bounds SPOT SOLVE_DEALS MEASURE_DEALS
//!
//! How often the truth is above the upper bound of a seat, and of all seats together, in 40 measures: the bound as it is, and with errors added to it.
//!
//! % of the pot before the first action, its chips valued at the payouts' average for the table.

use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::bunching::Bunching;
use theta_preflop::hands::class_weight;
use theta_preflop::mc::settled::AllSeats;
use theta_preflop::mc::{ClassBuckets, McSolver, Moved, NodeKind, Rng, Sampling, COMMON};
use theta_preflop::mc::settled::Look;
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::tree::{BasicPostflop, CheckRules, GeneralRules, PostflopRules, TreeRules};
use theta_study::rarespots::lines as rare;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: u64| {
        a.get(i)
            .map_or(or, |x| x.parse::<f64>().expect("a number") as u64)
    };
    if a[0] == "moves" {
        return moves(&a[1], number(2, 100_000_000));
    }
    if a[0] == "settles" {
        return settles(&a[1], number(2, 4), number(3, 1), number(4, u64::MAX));
    }
    if a[0] == "hands" {
        return hands(&a[1], number(2, 100_000_000));
    }
    if a[0] == "bounds" {
        return bounds(&a[1], number(2, 300_000), number(3, 20_000));
    }
    if a[0] == "deals" {
        return by_deals(&a[1], number(2, 1_000_000), number(3, 500_000));
    }
    let (solve, measure, seed) = (number(1, 1_000_000), number(2, 30_000), number(3, 1));
    let of = spot(&a[0]);
    let threads = threads();
    let started = std::time::Instant::now();
    let mc = of.solved(solve, seed, MAX_ACTIVE);
    let solved = started.elapsed().as_secs_f64();
    let (pot, n) = (of.pot, of.setup.players());
    let (exact, leaving_out) = (
        counted(&of, &mc, Bunching::Folded),
        counted(&of, &mc, Bunching::None),
    );
    let without: Vec<f64> = (0..n)
        .map(|p| leaving_out.exploitability(p).unwrap())
        .collect();
    let started = std::time::Instant::now();
    let gains = mc.gains(measure, threads, seed + 1000).unwrap();
    println!("{}: {} decisions, {solve} deals in {solved:.2} s; measured with {measure} a player in {:.2} s", a[0], mc.nodes.iter().filter(|n| n.decision().is_some()).count(), started.elapsed().as_secs_f64());
    for (p, g) in gains.iter().enumerate().take(n) {
        let pct = |x: f64| x / pot * 100.0;
        println!(
            "  player {p}: true {:.3} % ({:.3} if the cards of those who folded are left out), measured {:.3} ± {:.3}, at most {:.3}",
            pct(exact.exploitability(p).unwrap()),
            pct(without[p]),
            pct(g.at_least),
            pct(g.error),
            pct(g.at_most)
        );
    }
}

/// The strategies of `mc` in the enumerated engine, which counts every hand and board; `folded`: whether the cards of those who folded are out of the deck,
/// as they are where cards are dealt.
fn counted(of: &Spot, mc: &McSolver, folded: Bunching) -> Solver {
    let (setup, model, check) = (of.setup.clone(), of.model.clone(), CheckRules::app(false));
    let algorithm = AlgorithmKind::FictitiousPlay;
    let mut exact =
        Solver::with_rules(setup, model, MAX_ACTIVE, algorithm, &of.rules, check).unwrap();
    let places = rare::exact_decisions(&exact);
    for node in &mc.nodes {
        let NodeKind::Decision(d) = &node.kind else {
            continue;
        };
        let Some(&at) = places.get(&node.path_string()) else {
            panic!("no {}", node.path_string())
        };
        let plays: Vec<Vec<f64>> = (0..169).map(|c| d.average(c)).collect();
        let rows: Vec<theta_preflop::nash::Hands> = (0..d.children.len())
            .map(|k| (0..169).map(|c| plays[c][k]).collect())
            .collect();
        exact.set_strategy(at, &rows).unwrap();
    }
    exact.set_bunching(folded).unwrap();
    exact
}

fn bounds(name: &str, solve: u64, measure: u64) {
    const MEASURES: u64 = 40;
    const ERRORS: [f64; 4] = [0.0, 1.0, 2.0, 3.0];
    let of = spot(name);
    let (players, in_pct) = (of.setup.players(), 100.0 / of.pot);
    let (mut seats_over, mut hands_over, mut worst) = ([0; 4], [0; 4], [0.0f64; 4]);
    for seed in 1..=MEASURES {
        let mc = of.solved(solve, seed, MAX_ACTIVE);
        let exact = counted(&of, &mc, Bunching::Folded);
        let truth: Vec<f64> = (0..players)
            .map(|p| exact.exploitability(p).unwrap())
            .collect();
        let gains = mc.gains(measure, threads(), seed + 1000).unwrap();
        let together = AllSeats::of(&gains, 1.0);
        for (i, errors) in ERRORS.into_iter().enumerate() {
            let below = |truth: f64, at_most: f64, error: f64| truth - at_most - errors * error;
            seats_over[i] += gains
                .iter()
                .zip(&truth)
                .filter(|(g, t)| below(**t, g.at_most, g.error) > 0.0)
                .count();
            let all = below(truth.iter().sum(), together.at_most, together.error);
            hands_over[i] += usize::from(all > 0.0);
            worst[i] = worst[i].max(all * in_pct);
        }
    }
    for (i, errors) in ERRORS.into_iter().enumerate() {
        println!(
            "{name}\t{solve}\t{measure}\t{errors}\t{} of {}\t{} of {MEASURES}\t{:.3}",
            seats_over[i],
            MEASURES * players as u64,
            hands_over[i],
            worst[i]
        );
    }
}

struct Spot {
    setup: HandSetup,
    model: EquityModel,
    rules: TreeRules,
    postflop: PostflopRules,
    /// The blinds and the ante, in the unit of the EVs (chips; amounts are hundredths of them).
    pot: f64,
}

/// Players in a pot at most, where nothing else is measured.
const MAX_ACTIVE: usize = 3;

fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

impl Spot {
    fn solved(&self, deals: u64, seed: u64, max_active: usize) -> McSolver {
        let mut mc = McSolver::with_postflop(
            self.setup.clone(),
            self.model.clone(),
            max_active,
            &self.rules,
            &self.postflop,
            CheckRules::app(false),
            Box::new(ClassBuckets),
            Sampling::Pruned,
            Rng::for_worker(seed, 0),
        )
        .unwrap();
        mc.run_parallel(deals, threads(), seed);
        mc
    }
}

fn spot(name: &str) -> Spot {
    let bb = 200_000i64;
    let bbs = |v: &[f64]| {
        v.iter()
            .map(|&x| (x * bb as f64) as i64)
            .collect::<Vec<i64>>()
    };
    let hand = |stacks: &[f64], payouts: &[f64]| {
        let mut s = HandSetup::new(bbs(stacks), bb, bb / 2, bb);
        s.ante_type = AnteType::BigBlindAnteFirst;
        let model = if payouts.is_empty() {
            EquityModel::ChipEv { rake: None }
        } else {
            EquityModel::Icm {
                payouts: payouts.to_vec(),
                bounty: None,
            }
        };
        (s, model, payouts.iter().take(stacks.len()).sum::<f64>())
    };
    let (setup, model, prizes) = match name {
        "hu10" => hand(&[10.0, 10.0], &[]),
        "hu20" => hand(&[20.0, 20.0], &[]),
        "hu25r" | "hu25post" => hand(&[25.0, 25.0], &[]),
        "p3" | "p3r" | "p3post" => hand(&[20.0, 20.0, 20.0], &[]),
        "p6" | "p6r" => hand(&[if name == "p6" { 12.0 } else { 30.0 }; 6], &[]),
        "ft3" | "ft3r" => hand(&[12.0, 20.0, 15.0], &[50.0, 30.0, 20.0]),
        "sat5r" => hand(&[18.0, 9.0, 25.0, 14.0, 21.0], &[20.0, 20.0, 20.0]),
        "p4r" => hand(&[40.0; 4], &[]),
        "p8r" | "p8post" => hand(&[20.0; 8], &[]),
        "ft6" | "ft6r" => hand(
            &[18.0, 12.5, 25.0, 14.0, 21.0, 16.5],
            &[50.0, 32.0, 22.0, 16.0, 12.5, 10.0],
        ),
        _ => panic!("no such spot"),
    };
    let postflop = if name.ends_with("post") {
        PostflopRules::Basic(BasicPostflop::default())
    } else {
        PostflopRules::Off
    };
    let rules = if name.ends_with('r') || postflop != PostflopRules::Off {
        TreeRules::General(GeneralRules::default())
    } else {
        TreeRules::PushFold
    };
    let chips: i64 = setup.stacks.iter().sum();
    let pot = (2 * setup.big_blind + setup.small_blind) as f64
        * if prizes > 0.0 {
            prizes / chips as f64
        } else {
            0.01
        };
    Spot {
        setup,
        model,
        rules,
        postflop,
        pot,
    }
}

/// A decision of a solve: how often each action is taken, and what each is worth over the first, by hand class.
struct Seen {
    plays: Vec<Vec<f64>>,
    values: Vec<Vec<f64>>,
    reach: Vec<f64>,
}

fn seen(mc: &McSolver, pot: f64) -> Vec<Option<Seen>> {
    let lines = rare::McLines::new(mc).unwrap();
    mc.nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let d = n.decision().filter(|d| d.street == 0)?;
            let steps = lines.line(i).unwrap();
            if rare::line_reach(&steps, mc.setup.players()).reached < 0.01 {
                return None;
            }
            let mut reach: Vec<f64> = (0..169).map(|c| class_weight(c) as f64).collect();
            steps
                .iter()
                .filter(|s| s.actor == d.actor)
                .for_each(|s| reach.iter_mut().zip(&s.strategy).for_each(|(r, x)| *r *= x));
            let values = (0..169)
                .map(|c| {
                    d.action_values(c)
                        .unwrap()
                        .iter()
                        .map(|v| v / pot * 100.0)
                        .collect()
                })
                .collect();
            Some(Seen {
                plays: (0..169).map(|c| d.average(c)).collect(),
                values,
                reach,
            })
        })
        .collect()
}

/// The value below which the share `q` of the weights lies.
fn quantile(mut of: Vec<(f64, f64)>, q: f64) -> f64 {
    of.sort_by(|a, b| a.0.total_cmp(&b.0));
    let all: f64 = of.iter().map(|x| x.1).sum();
    let mut so_far = 0.0;
    of.iter()
        .find(|x| {
            so_far += x.1;
            so_far >= q * all
        })
        .map_or(0.0, |x| x.0)
}

/// Range frequency (points), a hand's play (points, mean and the 95th percentile), the gap between its two best actions (% of the pot, median and the 95th
/// percentile), the share of hands whose main action the better solve takes under 5 % of the time.
fn apart(now: &Seen, best: &Seen) -> [f64; 6] {
    let (actions, all) = (best.plays[0].len(), best.reach.iter().sum::<f64>());
    let share = |s: &Seen, a: usize| {
        (0..169).map(|c| s.reach[c] * s.plays[c][a]).sum::<f64>() / s.reach.iter().sum::<f64>()
    };
    let range = (0..actions)
        .map(|a| (share(now, a) - share(best, a)).abs())
        .fold(0.0, f64::max)
        * 100.0;
    let (mut play, mut gap, mut wrong) = (vec![], vec![], 0.0);
    for c in (0..169).filter(|&c| best.reach[c] > 0.01) {
        let w = best.reach[c];
        play.push((
            (0..actions)
                .map(|a| (now.plays[c][a] - best.plays[c][a]).abs())
                .sum::<f64>()
                / 2.0
                * 100.0,
            w,
        ));
        let mut order: Vec<usize> = (0..actions).collect();
        order.sort_by(|&a, &b| best.values[c][b].total_cmp(&best.values[c][a]));
        let of = |s: &Seen| s.values[c][order[0]] - s.values[c][order[1]];
        gap.push(((of(now) - of(best)).abs(), w));
        let main = (0..actions)
            .max_by(|&a, &b| now.plays[c][a].total_cmp(&now.plays[c][b]))
            .unwrap();
        wrong += if best.plays[c][main] < 0.05 { w } else { 0.0 };
    }
    let mean = play.iter().map(|p| p.0 * p.1).sum::<f64>() / all;
    [
        range,
        mean,
        quantile(play, 0.95),
        quantile(gap.clone(), 0.5),
        quantile(gap, 0.95),
        wrong / all * 100.0,
    ]
}

/// One line for each hand at each common decision: how many of the deals were its own, and what the action it takes most costs it in truth.
fn hands(name: &str, reference: u64) {
    let of = spot(name);
    let (pot, threads) = (of.pot, threads());
    let solved = |deals: u64, seed: u64| of.solved(deals, seed, MAX_ACTIVE);
    let best = seen(&solved(reference, 99), pot);
    for deals in [300_000, 1_000_000, 3_000_000, 10_000_000] {
        let mc = solved(deals, 1);
        let gain = mc
            .gains(20_000, threads, 1001)
            .unwrap()
            .iter()
            .map(|g| (g.at_least + 2.0 * g.error) / pot * 100.0)
            .fold(0.0, f64::max);
        let learnt: std::collections::HashMap<String, f64> = mc
            .learnt()
            .into_iter()
            .filter_map(|l| Some((l.line, l.moved?.points)))
            .collect();
        for ((now, best), node) in seen(&mc, pot).iter().zip(&best).zip(&mc.nodes) {
            let (Some(now), Some(best), Some(d)) = (now, best, node.decision()) else {
                continue;
            };
            let (range, line) = (apart(now, best)[0], node.path_string());
            for c in (0..169).filter(|&c| best.reach[c] > 0.01) {
                let n = best.plays[c].len();
                let most = |of: &[f64]| (0..n).max_by(|&a, &b| of[a].total_cmp(&of[b])).unwrap();
                let (main, top) = (most(&now.plays[c]), most(&best.values[c]));
                let own = d.visits() as f64 * class_weight(c) as f64 / 1326.0;
                let play = (0..n)
                    .map(|a| (now.plays[c][a] - best.plays[c][a]).abs())
                    .sum::<f64>()
                    / 2.0
                    * 100.0;
                // By the EVs of this solve: what its best action costs in truth, and how far the gap between its two best is off.
                let mine = most(&now.values[c]);
                let second = (0..n)
                    .filter(|&a| a != mine)
                    .max_by(|&a, &b| now.values[c][a].total_cmp(&now.values[c][b]))
                    .unwrap();
                let off = ((now.values[c][mine] - now.values[c][second])
                    - (best.values[c][mine] - best.values[c][second]))
                    .abs();
                let by_ev = best.values[c][top] - best.values[c][mine];
                let gap = {
                    let mut v = now.values[c].clone();
                    v.sort_by(|a, b| b.total_cmp(a));
                    v[0] - v[1]
                };
                println!("{name}\t{deals}\t{gain:.3}\t{line}\t{range:.1}\t{:.1}\t{c}\t{own:.0}\t{:.3}\t{play:.1}\t{:.3}\t{gap:.3}\t{:.3}\t{off:.4}\t{by_ev:.3}", learnt.get(&line).copied().unwrap_or(f64::NAN), best.reach[c], best.values[c][top] - best.values[c][main], best.plays[c][main]);
            }
        }
    }
}

fn by_deals(name: &str, solve: u64, most: u64) {
    let of = spot(name);
    let (pot, threads, players) = (of.pot, threads(), of.setup.players());
    let mc = of.solved(solve, 1, players);
    println!("spot\tsolve_deals\tmeasure_deals\tseconds\tplayer\tat_least\terror\tat_most");
    for deals in [
        2_000, 5_000, 20_000, 100_000, 500_000, 2_000_000, 10_000_000,
    ]
    .into_iter()
    .filter(|&d| d <= most)
    {
        let started = std::time::Instant::now();
        let gains = mc.gains(deals, threads, 5).unwrap();
        let seconds = started.elapsed().as_secs_f64();
        for (p, g) in gains.iter().enumerate() {
            let pct = |x: f64| x / pot * 100.0;
            println!(
                "{name}\t{solve}\t{deals}\t{seconds:.2}\t{p}\t{:.3}\t{:.3}\t{:.3}",
                pct(g.at_least),
                pct(g.error),
                pct(g.at_most)
            );
        }
    }
}

fn moves(name: &str, reference: u64) {
    let of = spot(name);
    let (pot, threads) = (of.pot, threads());
    let solved = |deals: u64, seed: u64| {
        let started = std::time::Instant::now();
        (
            of.solved(deals, seed, MAX_ACTIVE),
            started.elapsed().as_secs_f64(),
        )
    };
    let best = seen(&solved(reference, 99).0, pot);
    println!("spot\tdecisions\tlooked_at\tdeals\tseconds\tmeasure_s\tgain_pct\terror\tat_most\trange_freq_pp\thand_freq_pp\thand_freq_p95\tgap_p50\tgap_p95\tmain_action_wrong_pct\tmoved_pp\tmoved_gap_p95\tunder_visited");
    for deals in [
        10_000, 30_000, 100_000, 300_000, 1_000_000, 3_000_000, 10_000_000,
    ]
    .into_iter()
    .filter(|&d| d * 5 <= reference)
    {
        let (mc, seconds) = solved(deals, 1);
        let started = std::time::Instant::now();
        let gains = mc.gains(20_000, threads, 1001).unwrap();
        let measured = started.elapsed().as_secs_f64();
        let worst = gains
            .iter()
            .max_by(|a, b| a.at_least.total_cmp(&b.at_least))
            .unwrap();
        let most = gains.iter().map(|g| g.at_most).fold(0.0, f64::max);
        let now = seen(&mc, pot);
        let pairs: Vec<[f64; 6]> = now
            .iter()
            .zip(&best)
            .filter_map(|(n, b)| Some(apart(n.as_ref()?, b.as_ref()?)))
            .collect();
        let common: Vec<_> = mc
            .learnt()
            .into_iter()
            .filter(|l| l.reached >= COMMON)
            .collect();
        let largest = |of: &dyn Fn(&Moved) -> f64| {
            common
                .iter()
                .filter_map(|l| l.moved.as_ref())
                .map(of)
                .fold(0.0, f64::max)
        };
        let (points, noise) = (
            largest(&|m| m.points),
            largest(&|m| m.ev_noise.unwrap_or(0.0)) / pot * 100.0,
        );
        let under_visited = common.iter().filter(|l| !l.visited_enough).count();
        let worst_of = |k: usize| pairs.iter().map(|p| p[k]).fold(0.0, f64::max);
        print!(
            "{name}\t{}\t{}\t{deals}\t{seconds:.2}\t{measured:.2}\t{:.3}\t{:.3}\t{:.3}",
            best.iter()
                .len()
                .min(mc.nodes.iter().filter(|n| n.decision().is_some()).count()),
            pairs.len(),
            worst.at_least / pot * 100.0,
            worst.error / pot * 100.0,
            most / pot * 100.0
        );
        println!(
            "{}",
            (0..6)
                .map(|k| format!("\t{:.2}", worst_of(k)))
                .collect::<String>()
                + &format!("\t{:.2}\t{:.2}\t{under_visited}", points, noise)
        );
    }
}

/// How much the plays are apart that changed places between two looks at a decision: the gap between a hand's two best actions (% of the pot), averaged over
/// the hands by how much of the range changed its play.
fn apart_where_it_changed(before: &Seen, now: &Seen) -> f64 {
    let (mut gaps, mut changed) = (0.0, 0.0);
    for class in 0..169 {
        let moved: f64 = now.plays[class].iter().zip(&before.plays[class]).map(|(a, b)| (a - b).abs()).sum::<f64>() * now.reach[class];
        let mut values = now.values[class].clone();
        values.sort_by(|a, b| b.total_cmp(a));
        gaps += moved * (values[0] - values[1]);
        changed += moved;
    }
    gaps / changed
}

/// Solves until the hand has settled, as a call without a number of deals does, and holds the play at every look against `times` as many deals with
/// another seed.
fn settles(name: &str, times: u64, seed: u64, most: u64) {
    let of = spot(name);
    let (pot, threads) = (of.pot, threads());
    let players = if of.postflop == PostflopRules::Off { MAX_ACTIVE } else { of.setup.players() };
    let mut mc = of.solved(0, seed, players);
    let started = std::time::Instant::now();
    let mut dealing = 0.0;
    let mut at_looks = vec![];
    println!("spot\tseed\tthreads\tdeals\tdealing_s\tlooking_s\tnew_deals\tgain_at_least_bb\terror_bb\tgain_at_most_bb\tmoved_pp\tline\tsettled\tworth_bb");
    let mut dealt = 0;
    while at_looks.last().is_none_or(|(look, _): &(Look, _)| !look.settled() && look.deals < most) {
        let begun = std::time::Instant::now();
        let next = mc.next_look(dealt);
        mc.run_parallel(next - dealt, threads, seed);
        dealing += begun.elapsed().as_secs_f64();
        dealt = next;
        let look = mc.look(threads).unwrap().expect("something is measured");
        let farthest = look.farthest.clone().expect("remembered at half the deals");
        let now = seen(&mc, pot);
        println!("{name}\t{seed}\t{threads}\t{dealt}\t{dealing:.0}\t{:.0}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.2}\t{}\t{}\t{:.4}", started.elapsed().as_secs_f64() - dealing, mc.accuracy.as_ref().unwrap().deals_each,
            look.gain.at_least, look.gain.error, look.gain.at_most, farthest.points, farthest.line, look.settled(), farthest.worth_bb.unwrap_or(f64::NAN));
        at_looks.push((look, now));
    }
    if times == 0 {
        return;
    }
    let best = seen(&of.solved(times * dealt, seed + 98, players), pot);
    println!("spot\tseed\tdeals\treference_deals\tdecisions\tworst_range_pp\tmean_range_pp\tworst_hand_pp\tmean_hand_pp");
    for (look, now) in at_looks {
        let pairs: Vec<[f64; 6]> = now.iter().zip(&best).filter_map(|(n, b)| Some(apart(n.as_ref()?, b.as_ref()?))).collect();
        let worst = |k: usize| pairs.iter().map(|p| p[k]).fold(0.0, f64::max);
        let mean = |k: usize| pairs.iter().map(|p| p[k]).sum::<f64>() / pairs.len() as f64;
        println!("{name}\t{seed}\t{}\t{}\t{}\t{:.2}\t{:.2}\t{:.2}\t{:.2}", look.deals, times * dealt, pairs.len(), worst(0), mean(0), worst(1), mean(1));
        let mut spots: Vec<(f64, f64, String)> = now.iter().zip(&best).zip(&mc.nodes)
            .filter_map(|((now, best), node)| Some((apart(now.as_ref()?, best.as_ref()?)[0], apart_where_it_changed(now.as_ref()?, best.as_ref()?), node.path_string())))
            .collect();
        spots.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (points, worth_pct, line) in spots.iter().take(5) {
            println!("#\t{name}\t{seed}\t{}\t{points:.2} points\t{:.4}bb\t{line}", look.deals, worth_pct / 100.0 * pot / mc.big_blind_value().unwrap());
        }
    }
}
