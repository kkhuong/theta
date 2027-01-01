//! Speed experiments of 2026-12-22 (results/speed_exp_2026-12-22): measurement first, nothing here changes a solve.
//!
//!   cargo run --release -p theta-postflop --example speed_exp -- CMD SPOTS.json [ID] [options]
//!
//! SPOTS.json: results/flop_target_2026-12-20/spots.json (`[{"id", "args"}]`, the flop accuracy target's four spots:
//! GTO Wizard's MTTGeneral 40.125 library, 8-max, 0.125bb ante from every player taken from the stack, BTN opens 2.3bb,
//! BB calls or 3-bets; the args' pot and stack in bb become chips at 100 a bb). The tree is built here from the args
//! (`spot`): each street's one bet size for both players, every raise all-in, an all-in always offered, the args'
//! cap. Commands (one JSON line per result):
//!
//! - `count SPOTS.json`: how many turn and river subtrees a flop needs with suit isomorphism alone, and with rivers of
//!   one rank in suits that cannot make a flush merged as well ("near-equivalent rivers"), over every flop (suit
//!   symmetric ranges) and per spot with its ranges, where also the exactly equivalent ones (no hand of either range
//!   holds either card) are counted.
//! - `sim SPOTS.json ID [--target PCT] [--every N] [--max N]`: alternating (the default kernel) against simultaneous
//!   updates (`Game::iterate_simultaneous`): iterations to each target, exploitability checks.
//! - `rivers SPOTS.json ID [--target PCT]`: solve to the target, then give every near-equivalent river the solved
//!   strategy (regrets and strategy sums) of the first river of its group, as a merged tree would play it, and measure
//!   the exploitability that adds (and the same for the exactly equivalent groups only, which must add nothing).
//! - `neighbour SPOTS.json ID --seed-stack BB [--seed-target PCT] [--variants regrets:W,sar:W,strategy:T,...]
//!   [--target PCT]`: a cold solve against one warm-started from the same flop at another stack
//!   (`warm::transfer_from_neighbour`), with the seed's own exploitability in the new spot (B&S's g(sigma)).
//!
//! - `dead SPOTS.json ID [--target PCT] [--device cpu|metal|cubecl]`: the lossless dead-card river merge
//!   (`Game::with_dead_rivers`) off and on: tree size, iterations, time, exploitability and EVs; on the CPU, the native
//!   Metal subtree kernel (`--features gpu`) or the CubeCL kernel (`--features gpu-cubecl`), checked every N iterations
//!   (the GPU's sums written back first).
//!
//! `--threads N` everywhere.

use theta_runtime::error::Error;
use theta_runtime::err;
use std::time::Instant;

use serde_json::{json, Value};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{iso_mirrors, Node, StreetSizes, TreeConfig, SUIT_PAIRS};
use theta_postflop::warm::{transfer_from_neighbour, Method, WarmOptions};
use theta_postflop::Game;

type Card = u8;

/// One street's menu from the args: a size list ("33", "75,a", "a") and a raise ("a": all-in only).
fn street(bet: &str) -> StreetSizes {
    let bet: Vec<f64> = bet.split(',').filter(|x| *x != "a").map(|x| x.trim().parse().unwrap()).collect();
    StreetSizes { bet, raise: vec![], reraise: vec![], donk: None, allin: true }
}

/// The spot's tree and ranges (module docs).
fn spot(s: &Value) -> (TreeConfig, [Range; 2]) {
    let a = &s["args"];
    let b = &a["bets"];
    let menu = [street(b["flop"]["bet"].as_str().unwrap()), street(b["turn"]["bet"].as_str().unwrap()), street(b["river"]["bet"].as_str().unwrap())];
    let cfg = TreeConfig {
        board: parse_board(a["board"].as_str().unwrap()).unwrap(),
        pot: (a["pot"].as_f64().unwrap() * 100.0).round(),
        eff_stack: (a["stack"].as_f64().unwrap() * 100.0).round(),
        cap: a["cap"].as_u64().unwrap() as u32,
        sizes: [menu.clone(), menu],
        ..Default::default()
    };
    let r = |k: &str| Range::parse(a[k].as_str().unwrap()).unwrap();
    (cfg, [r("oop_range"), r("ip_range")])
}

fn build(cfg: &TreeConfig, r: &[Range; 2]) -> Game {
    Game::with_options(cfg.clone(), [&r[0], &r[1]], BuildOptions { compressed: false, isomorphic: true }).unwrap()
}

fn pct(g: &Game) -> f64 {
    g.exploitability_fast().0 / g.cfg.pot * 100.0
}

/// Iterate (`step` = one iteration) until the exploitability is at most `target` % of the pot, checked every `every`
/// iterations, at most `max`. Returns the checks [(iteration, % of the pot)] and the seconds spent iterating.
fn run(g: &mut Game, target: f64, every: u32, max: u32, step: &mut dyn FnMut(&mut Game)) -> (Vec<(u32, f64)>, f64) {
    let mut checks: Vec<(u32, f64)> = vec![];
    let mut secs = 0.0;
    let mut it = 0;
    loop {
        let t = Instant::now();
        for _ in 0..every {
            step(g);
        }
        secs += t.elapsed().as_secs_f64();
        it += every;
        let e = pct(g);
        checks.push((it, e));
        if e <= target || it >= max {
            return (checks, secs);
        }
    }
}

/// The first check at or under each of `targets` (iterations; null if never).
fn firsts(checks: &[(u32, f64)], targets: &[f64]) -> Value {
    json!(targets.iter().map(|&t| checks.iter().find(|c| c.1 <= t).map(|c| c.0)).collect::<Vec<_>>())
}

const TARGETS: [f64; 5] = [1.0, 0.5, 0.3, 0.1, 0.05];

// ---------- count ----------

/// Suits a river card can complete a flush in: those with at least two cards on the turn board.
fn flush_suits(board: &[Card]) -> [bool; 4] {
    let mut n = [0; 4];
    board.iter().for_each(|&c| n[(c & 3) as usize] += 1);
    n.map(|k| k >= 2)
}

/// Classes of `cards` under the union of `pairs` (index pairs into `cards`).
fn classes(n: usize, pairs: &[(usize, usize)]) -> usize {
    let mut p: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], x: usize) -> usize {
        let mut x = x;
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for &(a, b) in pairs {
        let (ra, rb) = (find(&mut p, a), find(&mut p, b));
        p[ra] = rb;
    }
    (0..n).filter(|&i| find(&mut p, i) == i).count()
}

/// River subtrees after the turn `turn` of flop `flop` under suit isomorphism (`sym`: the swaps the starting problem
/// allows), and with near-equivalent rivers also merged, and with only the exactly equivalent ones (`dead[c]`: no hand
/// of either range holds card c) merged.
fn river_counts(flop: &[Card], turn: Card, sym: &[bool; 6], dead: Option<&[bool; 52]>) -> (usize, usize, usize) {
    let board: Vec<Card> = flop.iter().copied().chain([turn]).collect();
    let cards: Vec<Card> = (0..52u8).filter(|c| !board.contains(c)).collect();
    let mut iso = vec![];
    for (i, m) in iso_mirrors(&[turn], &cards, sym).iter().enumerate() {
        if let Some((j, _)) = m {
            iso.push((i, *j));
        }
    }
    let fl = flush_suits(&board);
    let mut near = iso.clone();
    let mut exact = iso.clone();
    for i in 0..cards.len() {
        for j in i + 1..cards.len() {
            let (a, b) = (cards[i], cards[j]);
            if a >> 2 == b >> 2 && !fl[(a & 3) as usize] && !fl[(b & 3) as usize] {
                near.push((i, j));
                if dead.is_some_and(|d| d[a as usize] && d[b as usize]) {
                    exact.push((i, j));
                }
            }
        }
    }
    (classes(cards.len(), &iso), classes(cards.len(), &near), classes(cards.len(), &exact))
}

/// The swaps whose two suits hold the same flop ranks (ranges suit symmetric).
fn board_sym(flop: &[Card]) -> [bool; 6] {
    let mut ranks = [0u16; 4];
    flop.iter().for_each(|&c| ranks[(c & 3) as usize] |= 1 << (c >> 2));
    std::array::from_fn(|k| ranks[SUIT_PAIRS[k].0 as usize] == ranks[SUIT_PAIRS[k].1 as usize])
}

/// Per flop: (turn subtrees, river subtrees iso, near, exact) summed over its built turns.
fn flop_counts(flop: &[Card], sym: &[bool; 6], dead: Option<&[bool; 52]>) -> (usize, usize, usize, usize) {
    let turns: Vec<Card> = (0..52u8).filter(|c| !flop.contains(c)).collect();
    let mirrors = iso_mirrors(&[], &turns, sym);
    let mut out = (0, 0, 0, 0);
    for (i, &t) in turns.iter().enumerate() {
        if mirrors[i].is_some() {
            continue;
        }
        let (a, b, c) = river_counts(flop, t, sym, dead);
        out.0 += 1;
        out.1 += a;
        out.2 += b;
        out.3 += c;
    }
    out
}

fn count(spots: &[Value]) {
    // Every flop, suit-symmetric ranges: the gain the near-equivalent merge could give at most (exact merges need dead
    // cards, which suit-symmetric wide ranges rarely have).
    let (mut n, mut tot) = (0u64, [0f64; 4]);
    let mut by_texture: std::collections::BTreeMap<&str, (u64, [f64; 4])> = Default::default();
    for a in 0..52u8 {
        for b in a + 1..52 {
            for c in b + 1..52 {
                let flop = [a, b, c];
                let (t, i, nr, _) = flop_counts(&flop, &board_sym(&flop), None);
                let suits: std::collections::BTreeSet<u8> = flop.iter().map(|x| x & 3).collect();
                let tex = match suits.len() {
                    1 => "monotone",
                    2 => "two-tone",
                    _ => "rainbow",
                };
                let v = [t as f64, i as f64, nr as f64, 0.0];
                n += 1;
                let e = by_texture.entry(tex).or_default();
                e.0 += 1;
                for k in 0..3 {
                    tot[k] += v[k];
                    e.1[k] += v[k];
                }
            }
        }
    }
    let line = |what: &str, n: u64, s: &[f64; 4]| {
        json!({"what": what, "flops": n, "turn_subtrees": s[0] / n as f64, "river_subtrees_iso": s[1] / n as f64,
               "river_subtrees_near": s[2] / n as f64, "near_over_iso": s[2] / s[1]})
    };
    println!("{}", line("all flops", n, &tot));
    for (tex, (k, s)) in &by_texture {
        println!("{}", line(tex, *k, s));
    }
    for s in spots {
        let (cfg, r) = spot(s);
        let g = build(&cfg, &r);
        let mut dead = [true; 52];
        for p in 0..2 {
            for &(x, y) in &g.t.hands[p] {
                dead[x as usize] = false;
                dead[y as usize] = false;
            }
        }
        let flop = &cfg.board[..];
        let sym = g.t.sym_pairs();
        let (t, i, nr, ex) = flop_counts(flop, &sym, Some(&dead));
        let dead_cards: Vec<String> = (0..52u8).filter(|&c| dead[c as usize] && !flop.contains(&c)).map(theta_postflop::cards::card_str).collect();
        println!(
            "{}",
            json!({"spot": s["id"], "board": s["args"]["board"], "sym_pairs": sym, "turn_subtrees": t, "river_subtrees_iso": i,
                   "river_subtrees_near": nr, "river_subtrees_exact": ex, "near_over_iso": nr as f64 / i as f64,
                   "exact_over_iso": ex as f64 / i as f64, "dead_cards": dead_cards})
        );
    }
}

// ---------- sim ----------

fn sim(s: &Value, target: f64, every: u32, max: u32, only_sim: Option<u32>) {
    let (cfg, r) = spot(s);
    // `--simultaneous-cap N`: only the simultaneous run, capped at N iterations.
    let mut cap = only_sim.unwrap_or(max);
    let modes: &[&str] = if only_sim.is_some() { &["simultaneous"] } else { &["alternating", "simultaneous"] };
    for &mode in modes {
        let mut g = build(&cfg, &r);
        let (checks, secs) = if mode == "alternating" {
            let x = run(&mut g, target, every, max, &mut |g| g.iterate());
            // Past 2.5x alternating's iterations no shared walk could pay for simultaneous updates: stop there.
            cap = (x.0.last().unwrap().0 * 5 / 2).min(max);
            x
        } else {
            run(&mut g, target, every, cap, &mut |g| g.iterate_simultaneous().unwrap())
        };
        let it = checks.last().unwrap().0;
        println!(
            "{}",
            json!({"spot": s["id"], "mode": mode, "target": target, "iterations": it, "exploitability_pct": checks.last().unwrap().1,
                   "seconds": secs, "s_per_iter": secs / it as f64, "first_at": firsts(&checks, &TARGETS), "targets": TARGETS,
                   "checks": checks})
        );
    }
}

// ---------- rivers ----------

/// Copy, at every built river deal, the regrets and strategy sums of each group's first card onto the group's other
/// cards: only the rows of hands holding neither card (identity hand map: the same turn node, so the same reaches;
/// hands holding the target card are dead there, hands holding the source card keep their own rows). Groups: same
/// rank, suits that cannot make a flush on this board, and with `exact_only` both cards dead (no hand holds them).
/// Returns (deals, river cards built, groups).
fn copy_rivers(n: &mut Node, hands: &[Vec<(Card, Card)>; 2], exact_only: Option<&[bool; 52]>, acc: &mut (usize, usize, usize)) {
    match n {
        Node::Action(a) => a.children.iter_mut().for_each(|c| copy_rivers(c, hands, exact_only, acc)),
        Node::Chance(ch) => {
            if ch.board.len() == 4 {
                let fl = flush_suits(&ch.board);
                let cards: Vec<Card> = ch.cards.to_vec();
                let mut rep: Vec<usize> = (0..cards.len()).collect();
                for j in 0..cards.len() {
                    for i in 0..j {
                        let (a, b) = (cards[i], cards[j]);
                        let ok = a >> 2 == b >> 2
                            && !fl[(a & 3) as usize]
                            && !fl[(b & 3) as usize]
                            && exact_only.is_none_or(|d| d[a as usize] && d[b as usize]);
                        if ok && rep[i] == i {
                            rep[j] = i;
                            break;
                        }
                    }
                }
                acc.0 += 1;
                acc.1 += cards.len();
                acc.2 += rep.iter().enumerate().filter(|(i, r)| i == *r).count();
                let kids = ch.built_children_mut();
                for j in 0..cards.len() {
                    let i = rep[j];
                    if i == j {
                        continue;
                    }
                    let (lo, hi) = kids.split_at_mut(j);
                    copy_subtree(&lo[i], &mut hi[0], hands, cards[i], cards[j]);
                }
            } else {
                ch.built_children_mut().iter_mut().for_each(|c| copy_rivers(c, hands, exact_only, acc));
            }
        }
        _ => {}
    }
}

fn copy_subtree(src: &Node, dst: &mut Node, hands: &[Vec<(Card, Card)>; 2], from: Card, to: Card) {
    match (src, dst) {
        (Node::Action(s), Node::Action(d)) => {
            // The bodies themselves, so the two rows borrow as separate fields.
            let d = &mut **d;
            assert_eq!(s.actions.len(), d.actions.len());
            let h = &hands[d.player];
            let n = h.len();
            let keep: Vec<bool> = h.iter().map(|&(x, y)| x != from && y != from && x != to && y != to).collect();
            for (rows_s, rows_d) in [(&s.regrets[..], &mut d.regrets[..]), (&s.strat_sum[..], &mut d.strat_sum[..])] {
                for (rs, rd) in rows_s.chunks_exact(n).zip(rows_d.chunks_exact_mut(n)) {
                    for k in 0..n {
                        if keep[k] {
                            rd[k] = rs[k];
                        }
                    }
                }
            }
            for (cs, cd) in s.children.iter().zip(d.children.iter_mut()) {
                copy_subtree(cs, cd, hands, from, to);
            }
        }
        (Node::Chance(_), _) => panic!("a chance node below a river"),
        _ => {}
    }
}

fn rivers(s: &Value, target: f64, every: u32, max: u32) {
    let (cfg, r) = spot(s);
    let mut g = build(&cfg, &r);
    let t = Instant::now();
    let (checks, _) = run(&mut g, target, every, max, &mut |g| g.iterate());
    let solve_s = t.elapsed().as_secs_f64();
    let e0 = checks.last().unwrap().1;
    let ev0 = g.ev_fast();
    let hands = g.t.hands.clone();
    let mut dead = [true; 52];
    for side in &hands {
        for &(x, y) in side {
            dead[x as usize] = false;
            dead[y as usize] = false;
        }
    }
    let mut out = json!({"spot": s["id"], "target": target, "iterations": checks.last().unwrap().0, "solve_s": solve_s, "exploitability_pct": e0});
    for (what, only) in [("exact", Some(&dead)), ("near", None)] {
        if what == "near" {
            // The same solve again (deterministic: the same bits), without the exact copy.
            g = build(&cfg, &r);
            run(&mut g, target, every, max, &mut |g| g.iterate());
        }
        let mut acc = (0, 0, 0);
        copy_rivers(&mut g.root, &hands, only, &mut acc);
        let e1 = pct(&g);
        let ev1 = g.ev_fast();
        out[what] = json!({"river_deals": acc.0, "river_cards_built": acc.1, "river_groups": acc.2,
                           "subtree_ratio": acc.2 as f64 / acc.1 as f64, "exploitability_pct": e1, "added_pct": e1 - e0,
                           "ev_change_pct": [(ev1[0] - ev0[0]) / cfg.pot * 100.0, (ev1[1] - ev0[1]) / cfg.pot * 100.0]});
    }
    println!("{out}");
}

// ---------- neighbour ----------

/// `--variants`: `method:x` items, comma separated: `regrets:W`, `sar:W` (strategy as regrets; W the weight) or
/// `strategy:T` (T equivalent iterations).
fn variants(v: &str) -> Vec<WarmOptions> {
    v.split(',')
        .map(|item| {
            let (m, x) = item.split_once(':').expect("method:x");
            let x: f64 = x.parse().unwrap();
            let d = WarmOptions::default();
            match m {
                "regrets" => WarmOptions { method: Method::Regrets, weight: x, ..d },
                "sar" => WarmOptions { method: Method::StrategyAsRegrets, weight: x, ..d },
                "strategy" => WarmOptions { method: Method::Strategy, equivalent: x as u32, ..d },
                _ => panic!("unknown warm method {m}"),
            }
        })
        .collect()
}

fn neighbour(s: &Value, seed_stack: f64, seed_target: f64, vars: &[WarmOptions], target: f64, every: u32, max: u32) {
    let (cfg, r) = spot(s);
    // Cold.
    let mut g = build(&cfg, &r);
    let (cold, cold_s) = run(&mut g, target, every, max, &mut |g| g.iterate());
    drop(g);
    println!("{}", json!({"spot": s["id"], "mode": "cold", "target": target, "iterations": cold.last().unwrap().0, "seconds": cold_s,
                           "first_at": firsts(&cold, &TARGETS), "targets": TARGETS, "checks": cold}));
    // Seed: the same flop at another stack, solved to `seed_target`.
    let mut seed_cfg = cfg.clone();
    seed_cfg.eff_stack = (seed_stack * 100.0).round();
    let mut seed = build(&seed_cfg, &r);
    let (sc, seed_s) = run(&mut seed, seed_target, every, max, &mut |g| g.iterate());
    // g(sigma): the seed's answer, mapped as B&S do (one iteration at clock 1 counted as 1), measured in the new spot,
    // and the iterations a cold solve needs to get there (the most a warm start can save, Brown & Sandholm 2016).
    let mut probe = build(&cfg, &r);
    transfer_from_neighbour(&mut seed, &mut probe, &WarmOptions { method: Method::Strategy, equivalent: 1, ..Default::default() }).unwrap();
    let start = pct(&probe);
    drop(probe);
    let g_sigma = cold.iter().find(|c| c.1 <= start).map(|c| c.0);
    for o in vars {
        let mut g = build(&cfg, &r);
        let t = Instant::now();
        let rep = transfer_from_neighbour(&mut seed, &mut g, o).unwrap();
        let map_s = t.elapsed().as_secs_f64();
        let clock = g.iteration;
        let (warm, warm_s) = run(&mut g, target, every, max, &mut |g| g.iterate());
        println!(
            "{}",
            json!({"spot": s["id"], "mode": "warm", "method": format!("{:?}", o.method), "weight": o.weight, "equivalent": o.equivalent,
                   "seed_stack_bb": seed_stack, "stack_bb": cfg.eff_stack / 100.0, "seed_target": seed_target, "seed_iterations": sc.last().unwrap().0,
                   "seed_s": seed_s, "map_s": map_s, "seed_exploitability_in_new_spot_pct": start, "cold_iterations_to_that": g_sigma,
                   "clock": clock, "mapped": rep.mapped, "decisions": rep.decisions,
                   "target": target, "iterations": warm.last().unwrap().0, "seconds": warm_s, "first_at": firsts(&warm, &TARGETS),
                   "targets": TARGETS, "checks": warm})
        );
    }
}

// ---------- dead ----------

/// River cards built and dead-card mirrors (`IDENTITY_PAIR`) over the tree.
fn river_cards(n: &Node) -> (usize, usize) {
    match n {
        Node::Action(a) => a.children.iter().map(river_cards).fold((0, 0), |x, y| (x.0 + y.0, x.1 + y.1)),
        Node::Chance(c) if c.board.len() == 4 => (c.cards.len(), c.mirrors.iter().filter(|m| m.pair == theta_postflop::tree::IDENTITY_PAIR).count()),
        Node::Chance(c) => c.built_children().iter().map(river_cards).fold((0, 0), |x, y| (x.0 + y.0, x.1 + y.1)),
        _ => (0, 0),
    }
}

/// `run` on a GPU kernel: `every` iterations a chunk, the strategy sums written back before each check. Err: the
/// kernel refused the tree, or this build has no such kernel.
#[allow(unused_variables, unused_mut)]
fn run_gpu(
    device: &str,
    g: &mut Game,
    target: f64,
    every: u32,
    max: u32,
) -> Result<(Vec<(u32, f64)>, f64), Error> {
    let mut checks: Vec<(u32, f64)> = vec![];
    let mut secs = 0.0;
    let mut it = 0;
    match device {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        "metal" => {
            let mut sv = theta_postflop::gpu_subtree::SubtreeSolver::new(g)?;
            loop {
                let t = Instant::now();
                theta_postflop::gpu_commands::in_commands(every, |n| sv.iterate(n))?;
                sv.sync_strategy_sums(g);
                secs += t.elapsed().as_secs_f64();
                it += every;
                let e = pct(g);
                checks.push((it, e));
                if e <= target || it >= max {
                    sv.finish(g);
                    return Ok((checks, secs));
                }
            }
        }
        #[cfg(feature = "gpu-cubecl")]
        "cubecl" => {
            let (client, _) = theta_postflop::gpu_cubecl::device()?;
            let mut sv = theta_postflop::gpu_cubecl::CubeclSolver::new(client, g)?;
            loop {
                let t = Instant::now();
                sv.iterate(every)?;
                sv.sync_strategy_sums(g)?;
                secs += t.elapsed().as_secs_f64();
                it += every;
                let e = pct(g);
                checks.push((it, e));
                if e <= target || it >= max {
                    sv.finish(g)?;
                    return Ok((checks, secs));
                }
            }
        }
        other => Err(err!("device {other}: not in this build (cpu, metal with --features gpu, cubecl with --features gpu-cubecl)")),
    }
}

/// Dead-card rivers off and on: tree size, iterations, time, exploitability and EVs.
fn dead(s: &Value, target: f64, every: u32, max: u32, device: &str) {
    let (cfg, r) = spot(s);
    let mut res = vec![];
    for on in [false, true] {
        let t = Instant::now();
        let mut g = Game::with_dead_rivers(
            cfg.clone(),
            [&r[0], &r[1]],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
            on,
        )
        .unwrap();
        let build_s = t.elapsed().as_secs_f64();
        let (built, mirrors) = river_cards(&g.root);
        let (nodes, entries) = g.root.count();
        let (checks, secs) = if device == "cpu" {
            run(&mut g, target, every, max, &mut |g| g.iterate())
        } else {
            run_gpu(device, &mut g, target, every, max).unwrap_or_else(|e| panic!("{device}: {e}"))
        };
        let ev = g.ev_fast();
        let it = checks.last().unwrap().0;
        let line = json!({"spot": s["id"], "device": device, "dead_rivers": on, "river_cards_built": built, "dead_mirrors": mirrors, "nodes": nodes,
                          "entries": entries, "build_s": build_s, "iterations": it, "seconds": secs, "s_per_iter": secs / it as f64,
                          "exploitability_pct": checks.last().unwrap().1, "ev": ev, "first_at": firsts(&checks, &TARGETS),
                          "targets": TARGETS, "checks": checks});
        println!("{line}");
        res.push((it, secs, ev, checks.last().unwrap().1));
    }
    let pot = cfg.pot;
    println!(
        "{}",
        json!({"spot": s["id"], "device": device, "summary": true, "same_iterations": res[0].0 == res[1].0,
                           "time_ratio_on_off": res[1].1 / res[0].1,
                           "ev_diff_pct_pot": [(res[1].2[0] - res[0].2[0]).abs() / pot * 100.0, (res[1].2[1] - res[0].2[1]).abs() / pot * 100.0],
                           "exploitability_diff_pct": res[1].3 - res[0].3}));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let num = |k: &str, d: f64| get(k).map_or(d, |x| x.parse().unwrap());
    if let Some(t) = get("--threads") {
        rayon::ThreadPoolBuilder::new().num_threads(t.parse().unwrap()).build_global().unwrap();
    }
    let cmd = args[0].as_str();
    let spots: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&args[1]).expect("SPOTS.json")).expect("JSON");
    let one = || spots.iter().find(|s| s["id"] == args[2].as_str()).expect("spot id").clone();
    let target = num("--target", 0.05);
    let every = num("--every", 10.0) as u32;
    let max = num("--max", 6000.0) as u32;
    match cmd {
        "count" => count(&spots),
        "sim" => sim(&one(), target, every, max, get("--simultaneous-cap").map(|x| x.parse().unwrap())),
        "rivers" => rivers(&one(), target, every, max),
        "dead" => dead(
            &one(),
            target,
            every,
            max,
            &get("--device").unwrap_or_else(|| "cpu".into()),
        ),
        "neighbour" => neighbour(
            &one(),
            num("--seed-stack", 0.0),
            num("--seed-target", 0.05),
            &variants(&get("--variants").unwrap_or_else(|| "regrets:0.3".into())),
            target,
            every,
            max,
        ),
        _ => panic!("unknown command {cmd}"),
    }
}
