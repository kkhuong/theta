//! How near the sampled measure of a Monte Carlo solve (`McSolver::gains`) comes to the truth: the strategies go into the enumerated engine,
//! whose exploitability counts every hand and board (results/answer_quality_2027-01-01).
//!
//!   cargo run --release -p theta-preflop --example mc_accuracy -- SPOT SOLVE_DEALS MEASURE_DEALS [SEED]
//!
//! SPOT: hu10, hu20 (all-in or fold, heads-up), hu25r (heads-up with raises), ft3, ft6 (ICM final tables of plateau_preflop.rs), p6 (six players, 12bb, chips).
//!
//!   ... --example mc_accuracy -- moves SPOT [REFERENCE_DEALS]
//!
//! How much the answers still move: solves of more and more deals against one of REFERENCE_DEALS with another seed, at the decisions reached at least 1 % of
//! the time (the worst of them), beside what the measure says. Prints a table (tabs).
//!
//!   ... --example mc_accuracy -- deals SPOT SOLVE_DEALS
//!
//! What the measure says of one solve with more and more new deals: how many are enough.
//!
//!   ... --example mc_accuracy -- settles SPOT [TIMES] [SEED]
//!
//! A solve that stops by itself: what it finds at each look, and how far its play then is from TIMES as many deals with another seed (4; 0: no such solve).
//! Further spots: p8 players with 20bb (p8r), the same with one bet size after the flop, hands grouped by class (p8post).
//!
//! % of the pot before the first action, its chips valued at the payouts' average for the table.

use theta_preflop::betting::{AnteType, HandSetup};
use theta_preflop::hands::class_weight;
use theta_preflop::mc::{ClassBuckets, McSolver, Moved, NodeKind, Rng, Sampling, COMMON};
use theta_preflop::mc::settled::{next_look, value_of_chips, Look};
use theta_preflop::nash::{AlgorithmKind, EquityModel, Solver};
use theta_preflop::rare;
use theta_preflop::tree::{BasicPostflop, CheckRules, GeneralRules, PostflopRules, TreeRules};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: u64| a.get(i).map_or(or, |x| x.parse::<f64>().expect("a number") as u64);
    if a[0] == "moves" {
        return moves(&a[1], number(2, 100_000_000));
    }
    if a[0] == "settles" {
        return settles(&a[1], number(2, 4), number(3, 1));
    }
    if a[0] == "deals" {
        return by_deals(&a[1], number(2, 1_000_000));
    }
    let (solve, measure, seed) = (number(1, 1_000_000), number(2, 30_000), number(3, 1));
    let Spot { setup, model, rules, pot, .. } = spot(&a[0]);
    let n = setup.players();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut mc = McSolver::new(setup.clone(), model.clone(), 3, &rules, Sampling::Pruned, Rng::for_worker(seed, 0)).unwrap();
    let started = std::time::Instant::now();
    mc.run_parallel(solve, threads, seed);
    let solved = started.elapsed().as_secs_f64();
    let mut exact = Solver::with_rules(setup, model, 3, AlgorithmKind::FictitiousPlay, &rules, CheckRules::app(false)).unwrap();
    let places = rare::exact_decisions(&exact);
    for node in &mc.nodes {
        let NodeKind::Decision(d) = &node.kind else { continue };
        let Some(&at) = places.get(&node.path_string()) else { panic!("no {}", node.path_string()) };
        let plays: Vec<Vec<f64>> = (0..169).map(|c| d.average(c)).collect();
        let rows: Vec<theta_preflop::nash::Hands> = (0..d.children.len()).map(|k| (0..169).map(|c| plays[c][k]).collect()).collect();
        exact.set_strategy(at, &rows).unwrap();
    }
    let started = std::time::Instant::now();
    let gains = mc.gains(measure, threads, seed + 1000).unwrap();
    println!("{}: {} decisions, {solve} deals in {solved:.2} s; measured with {measure} a player in {:.2} s", a[0], places.len(), started.elapsed().as_secs_f64());
    for (p, g) in gains.iter().enumerate().take(n) {
        let pct = |x: f64| x / pot * 100.0;
        println!("  player {p}: true {:.3} %, measured {:.3} ± {:.3}, at most {:.3}", pct(exact.exploitability(p).unwrap()), pct(g.at_least), pct(g.error), pct(g.at_most));
    }
}

struct Spot {
    setup: HandSetup,
    model: EquityModel,
    rules: TreeRules,
    postflop: PostflopRules,
    /// The blinds and the ante, in the unit of the EVs.
    pot: f64,
}

fn spot(name: &str) -> Spot {
    let bb = 200_000i64;
    let bbs = |v: &[f64]| v.iter().map(|&x| (x * bb as f64) as i64).collect::<Vec<i64>>();
    let hand = |stacks: &[f64], payouts: &[f64]| {
        let mut s = HandSetup::new(bbs(stacks), bb, bb / 2, bb);
        s.ante_type = AnteType::BigBlindAnteFirst;
        let model = if payouts.is_empty() { EquityModel::ChipEv { rake: None } } else { EquityModel::Icm { payouts: payouts.to_vec(), bounty: None } };
        (s, model)
    };
    let (setup, model) = match name {
        "hu10" => hand(&[10.0, 10.0], &[]),
        "hu20" => hand(&[20.0, 20.0], &[]),
        "hu25r" => hand(&[25.0, 25.0], &[]),
        "p3" | "p3r" => hand(&[20.0, 20.0, 20.0], &[]),
        "p6" | "p6r" => hand(&[if name == "p6" { 12.0 } else { 30.0 }; 6], &[]),
        "ft3" => hand(&[12.0, 20.0, 15.0], &[50.0, 30.0, 20.0]),
        "ft6" | "ft6r" => hand(&[18.0, 12.5, 25.0, 14.0, 21.0, 16.5], &[50.0, 32.0, 22.0, 16.0, 12.5, 10.0]),
        "p8r" | "p8post" => hand(&[20.0; 8], &[]),
        _ => panic!("no such spot"),
    };
    let postflop = if name.ends_with("post") { PostflopRules::Basic(BasicPostflop::default()) } else { PostflopRules::Off };
    let rules = if name.ends_with('r') || postflop != PostflopRules::Off { TreeRules::General(GeneralRules::default()) } else { TreeRules::PushFold };
    let start = McSolver::new(setup.clone(), model.clone(), 3, &TreeRules::PushFold, Sampling::Pruned, Rng::for_worker(1, 0)).unwrap().start_equity().unwrap();
    let pot = value_of_chips(&setup, &start, 2 * setup.big_blind + setup.small_blind);
    Spot { setup, model, rules, postflop, pot }
}

/// A decision of a solve: how often each action is taken, and what each is worth over the first, by hand class.
struct Seen {
    plays: Vec<Vec<f64>>,
    values: Vec<Vec<f64>>,
    reach: Vec<f64>,
}

fn seen(mc: &McSolver, pot: f64) -> Vec<Option<Seen>> {
    let lines = rare::McLines::new(mc).unwrap();
    mc.nodes.iter().enumerate().map(|(i, n)| {
        let d = n.decision()?;
        let steps = lines.line(i).unwrap();
        if rare::line_reach(&steps, mc.setup.players()).reached < 0.01 {
            return None;
        }
        let mut reach: Vec<f64> = (0..169).map(|c| class_weight(c) as f64).collect();
        steps.iter().filter(|s| s.actor == d.actor).for_each(|s| reach.iter_mut().zip(&s.strategy).for_each(|(r, x)| *r *= x));
        let values = (0..169).map(|c| d.action_values(c).unwrap().iter().map(|v| v / pot * 100.0).collect()).collect();
        Some(Seen { plays: (0..169).map(|c| d.average(c)).collect(), values, reach })
    }).collect()
}

/// The value below which the share `q` of the weights lies.
fn quantile(mut of: Vec<(f64, f64)>, q: f64) -> f64 {
    of.sort_by(|a, b| a.0.total_cmp(&b.0));
    let all: f64 = of.iter().map(|x| x.1).sum();
    let mut so_far = 0.0;
    of.iter().find(|x| { so_far += x.1; so_far >= q * all }).map_or(0.0, |x| x.0)
}

/// Range frequency (points), a hand's play (points, mean and the 95th percentile), the gap between its two best actions (% of the pot, median and the 95th
/// percentile), the share of hands whose main action the better solve takes under 5 % of the time.
fn apart(now: &Seen, best: &Seen) -> [f64; 6] {
    let (actions, all) = (best.plays[0].len(), best.reach.iter().sum::<f64>());
    let share = |s: &Seen, a: usize| (0..169).map(|c| s.reach[c] * s.plays[c][a]).sum::<f64>() / s.reach.iter().sum::<f64>();
    let range = (0..actions).map(|a| (share(now, a) - share(best, a)).abs()).fold(0.0, f64::max) * 100.0;
    let (mut play, mut gap, mut wrong) = (vec![], vec![], 0.0);
    for c in (0..169).filter(|&c| best.reach[c] > 0.01) {
        let w = best.reach[c];
        play.push(((0..actions).map(|a| (now.plays[c][a] - best.plays[c][a]).abs()).sum::<f64>() / 2.0 * 100.0, w));
        let mut order: Vec<usize> = (0..actions).collect();
        order.sort_by(|&a, &b| best.values[c][b].total_cmp(&best.values[c][a]));
        let of = |s: &Seen| s.values[c][order[0]] - s.values[c][order[1]];
        gap.push(((of(now) - of(best)).abs(), w));
        let main = (0..actions).max_by(|&a, &b| now.plays[c][a].total_cmp(&now.plays[c][b])).unwrap();
        wrong += if best.plays[c][main] < 0.05 { w } else { 0.0 };
    }
    let mean = play.iter().map(|p| p.0 * p.1).sum::<f64>() / all;
    [range, mean, quantile(play, 0.95), quantile(gap.clone(), 0.5), quantile(gap, 0.95), wrong / all * 100.0]
}

fn by_deals(name: &str, solve: u64) {
    let Spot { setup, model, rules, pot, .. } = spot(name);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let players = setup.players();
    let mut mc = McSolver::new(setup, model, players, &rules, Sampling::Pruned, Rng::for_worker(1, 0)).unwrap();
    mc.run_parallel(solve, threads, 1);
    println!("spot\tsolve_deals\tmeasure_deals\tseconds\tplayer\tat_least\terror\tat_most");
    for deals in [2_000, 5_000, 20_000, 100_000, 500_000] {
        let started = std::time::Instant::now();
        let gains = mc.gains(deals, threads, 5).unwrap();
        let seconds = started.elapsed().as_secs_f64();
        for (p, g) in gains.iter().enumerate() {
            let pct = |x: f64| x / pot * 100.0;
            println!("{name}\t{solve}\t{deals}\t{seconds:.2}\t{p}\t{:.3}\t{:.3}\t{:.3}", pct(g.at_least), pct(g.error), pct(g.at_most));
        }
    }
}

fn moves(name: &str, reference: u64) {
    let Spot { setup, model, rules, pot, .. } = spot(name);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let solved = |deals: u64, seed: u64| {
        let mut mc = McSolver::new(setup.clone(), model.clone(), 3, &rules, Sampling::Pruned, Rng::for_worker(seed, 0)).unwrap();
        let started = std::time::Instant::now();
        mc.run_parallel(deals, threads, seed);
        (mc, started.elapsed().as_secs_f64())
    };
    let best = seen(&solved(reference, 99).0, pot);
    println!("spot\tdecisions\tlooked_at\tdeals\tseconds\tmeasure_s\tgain_pct\terror\tat_most\trange_freq_pp\thand_freq_pp\thand_freq_p95\tgap_p50\tgap_p95\tmain_action_wrong_pct\tmoved_pp\tmoved_gap_p95\tunder_visited");
    for deals in [10_000, 30_000, 100_000, 300_000, 1_000_000, 3_000_000, 10_000_000].into_iter().filter(|&d| d * 5 <= reference) {
        let (mc, seconds) = solved(deals, 1);
        let started = std::time::Instant::now();
        let gains = mc.gains(20_000, threads, 1001).unwrap();
        let measured = started.elapsed().as_secs_f64();
        let worst = gains.iter().max_by(|a, b| a.at_least.total_cmp(&b.at_least)).unwrap();
        let most = gains.iter().map(|g| g.at_most).fold(0.0, f64::max);
        let now = seen(&mc, pot);
        let pairs: Vec<[f64; 6]> = now.iter().zip(&best).filter_map(|(n, b)| Some(apart(n.as_ref()?, b.as_ref()?))).collect();
        let common: Vec<_> = mc.learnt().into_iter().filter(|l| l.reached >= COMMON).collect();
        let largest = |of: &dyn Fn(&Moved) -> f64| common.iter().filter_map(|l| l.moved.as_ref()).map(of).fold(0.0, f64::max);
        let (points, noise) = (largest(&|m| m.points), largest(&|m| m.ev_noise.unwrap_or(0.0)) / pot * 100.0);
        let under_visited = common.iter().filter(|l| !l.visited_enough).count();
        let worst_of = |k: usize| pairs.iter().map(|p| p[k]).fold(0.0, f64::max);
        print!("{name}\t{}\t{}\t{deals}\t{seconds:.2}\t{measured:.2}\t{:.3}\t{:.3}\t{:.3}", best.iter().len().min(mc.nodes.iter().filter(|n| n.decision().is_some()).count()), pairs.len(), worst.at_least / pot * 100.0, worst.error / pot * 100.0, most / pot * 100.0);
        println!("{}", (0..6).map(|k| format!("\t{:.2}", worst_of(k))).collect::<String>() + &format!("\t{:.2}\t{:.2}\t{under_visited}", points, noise));
    }
}

/// Solves until the hand has settled, as a call without a number of deals does, and holds the play at every look against `times` as many deals with
/// another seed.
fn settles(name: &str, times: u64, seed: u64) {
    let Spot { setup, model, rules, postflop, pot } = spot(name);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let new = |seed| {
        let (players, check) = (if postflop == PostflopRules::Off { 3 } else { setup.players() }, CheckRules::app(false));
        McSolver::with_postflop(setup.clone(), model.clone(), players, &rules, &postflop, check, Box::new(ClassBuckets), Sampling::Pruned, Rng::for_worker(seed, 0)).unwrap()
    };
    let mut mc = new(seed);
    let started = std::time::Instant::now();
    let mut dealing = 0.0;
    let mut at_looks = vec![];
    println!("spot\tseed\tthreads\tdeals\tdealing_s\tlooking_s\tnew_deals\tgain_at_least_bb\terror_bb\tgain_at_most_bb\tmoved_pp\tline\tsettled");
    let mut dealt = 0;
    while at_looks.last().is_none_or(|(look, _): &(Look, _)| !look.settled()) {
        let begun = std::time::Instant::now();
        mc.run_parallel(next_look(dealt) - dealt, threads, seed);
        dealing += begun.elapsed().as_secs_f64();
        dealt = next_look(dealt);
        let look = mc.look(threads).unwrap().expect("something is measured");
        let farthest = look.farthest.clone().expect("remembered at half the deals");
        println!("{name}\t{seed}\t{threads}\t{dealt}\t{dealing:.0}\t{:.0}\t{}\t{:.4}\t{:.4}\t{:.4}\t{:.2}\t{}\t{}", started.elapsed().as_secs_f64() - dealing, mc.accuracy.as_ref().unwrap().deals_each,
            look.gain.at_least, look.gain.error, look.gain.at_most, farthest.points, farthest.line, look.settled());
        at_looks.push((look, seen(&mc, pot)));
    }
    if times == 0 {
        return;
    }
    let mut best = new(seed + 98);
    best.run_parallel(times * dealt, threads, seed + 98);
    let best = seen(&best, pot);
    println!("spot\tseed\tdeals\treference_deals\tdecisions\tworst_range_pp\tmean_range_pp\tworst_hand_pp\tmean_hand_pp");
    for (look, now) in at_looks {
        let pairs: Vec<[f64; 6]> = now.iter().zip(&best).filter_map(|(n, b)| Some(apart(n.as_ref()?, b.as_ref()?))).collect();
        let worst = |k: usize| pairs.iter().map(|p| p[k]).fold(0.0, f64::max);
        let mean = |k: usize| pairs.iter().map(|p| p[k]).sum::<f64>() / pairs.len() as f64;
        println!("{name}\t{seed}\t{}\t{}\t{}\t{:.2}\t{:.2}\t{:.2}\t{:.2}", look.deals, times * dealt, pairs.len(), worst(0), mean(0), worst(1), mean(1));
    }
}
