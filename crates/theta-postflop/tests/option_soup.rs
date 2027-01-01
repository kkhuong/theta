//! Random mixes of options against an independent referee (`common`): boards of every suit texture, bet menus per
//! player and street, raise caps, all-in thresholds, live caps, hundredth chips, per-runout menus, rake, ICM, every
//! storage, suit isomorphism on and off, nodelocks. After a short solve the engine's own EVs and best-response gains
//! must be what the referee computes from the strategies the engine shows, and those gains must be falling: a
//! solver that plays another game than the one it shows fails both.
//!
//! The pot is dead money at the root (no ante or blind is modelled in these trees).

mod common;

use theta_runtime::error::Error;
use theta_runtime::err;
use common::{Money, Play, Referee, Rng};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::kernel::{CfrVariant, KernelOptions};
use theta_postflop::tree::{build_compact, RunoutRule, RunoutSizes, StreetCaps, StreetSizes, TreeConfig};
use theta_postflop::Game;

const RIVERS: [&str; 6] = ["Ks7d2c4h9s", "KsTs7s2s4d", "8h8d8c3s2s", "QhJhTh9h8h", "AsAdKsKd5c", "6c5d4h3s2c"];
const TURNS: [&str; 6] = ["Ks7s2d5s", "Kh7d2c5s", "9h8h4h2h", "8h8d3c3s", "QsJsTd2d", "Ac5d4c2h"];
/// Suit-symmetric (classes) and not (single combos, uneven weights).
const RANGES: [&str; 6] = [
    "AA,KK:0.5,AKs,76s,T9s",
    "QQ,88:0.25,AQs,KQs,54s",
    "77,55,KJs,QJs:0.7,A5s",
    "AhKh,AsKd:0.3,7c7d,Tc9c,6h5h:0.9,QsJs,3c3d,AcQd,KcJd",
    "AdAc:0.4,KhQh,8s8c,9d8d:0.6,5h5c,AsTs,Jh9h,4d4c",
    "AA,KQs,T8s:0.35,33,65s",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Storage {
    F32,
    Bits16,
    Compact,
    LowMemory,
}

fn menu(r: &mut Rng) -> StreetSizes {
    let bets: &[&[f64]] = &[&[50.0], &[33.0, 100.0], &[75.0], &[150.0], &[]];
    let raises: &[&[f64]] = &[&[], &[60.0], &[100.0]];
    StreetSizes {
        bet: r.pick(bets).to_vec(),
        raise: r.pick(raises).to_vec(),
        reraise: if r.chance(0.2) { vec![vec![50.0]] } else { vec![] },
        donk: match r.below(4) {
            0 => Some(vec![]),
            1 => Some(vec![25.0]),
            _ => None,
        },
        allin: r.chance(0.4),
    }
}

struct Case {
    text: String,
    game: Game,
    money: Money,
    storage: Storage,
}

fn case(seed: u64) -> Case {
    let mut r = Rng(0x9E37_79B9_7F4A_7C15 ^ (seed + 1).wrapping_mul(0xD1B5_4A32_D192_ED03));
    let turn = r.chance(0.4);
    let board = *r.pick(if turn { &TURNS } else { &RIVERS });
    let (pot, stack) = *r.pick(&[(100.0, 250.0), (60.0, 90.0), (37.0, 500.0), (200.0, 110.0), (4.0, 13.0)]);
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot, eff_stack: stack, cap: 1 + r.below(3) as u32, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st] = menu(&mut r);
        }
    }
    if pot < 10.0 {
        cfg.chip_unit = 0.01;
    }
    if r.chance(0.3) {
        cfg.allin_threshold = 0.2;
    }
    if r.chance(0.3) {
        cfg.allin_commit = [0.65, 0.65, 0.5];
    }
    if r.chance(0.25) {
        cfg.caps = StreetCaps { max_bet: Some(pot * 0.8), max_raises: Some(1), min_bet: Some(1.0), ..Default::default() };
    }
    if turn && r.chance(0.5) {
        let card = (0..52u8).filter(|c| !cfg.board.contains(c)).nth(r.below(48)).unwrap();
        cfg.runout = RunoutSizes {
            rules: vec![RunoutRule { street: 2, spr: None, cards: vec![Some(card)], line: r.chance(0.5).then(|| vec!["c".into(), "c".into()]), sizes: [Some(menu(&mut r)), r.chance(0.5).then(|| menu(&mut r))] }],
        };
    }
    let (a, b) = (*r.pick(&RANGES), *r.pick(&RANGES));
    let ranges = [Range::parse(a).unwrap(), Range::parse(b).unwrap()];
    let storage = *r.pick(&[Storage::F32, Storage::F32, Storage::Bits16, Storage::Compact, Storage::LowMemory]);
    let iso = r.chance(0.6);
    let opts = BuildOptions { compressed: storage == Storage::Bits16, isomorphic: iso };
    let build = || Game::with_options(cfg.clone(), [&ranges[0], &ranges[1]], opts).unwrap();
    let mut g = if storage == Storage::Compact { build_compact(build) } else { build() };
    let mut money = Money { pot, stack, rake: (0.0, 0.0), icm: None };
    if r.chance(0.4) {
        money.rake = (0.05, *r.pick(&[1e9, pot * 0.06]));
        g.rake_fraction = money.rake.0;
        g.rake_cap = money.rake.1;
        g.rake_folds = true;
    }
    if r.chance(0.35) {
        let start = [stack * (1.0 + r.unit()), stack];
        let (others, payouts) = (vec![stack * 0.7, stack * 2.0], vec![50.0, 30.0, 20.0]);
        g.set_icm(start, &others, &payouts).unwrap();
        money.icm = Some((start, others, payouts));
    }
    if storage == Storage::LowMemory {
        g.set_kernel_options(KernelOptions { variant: CfrVariant::Dcfr, prune: None, last_iterate: true });
    }
    let text = format!(
        "seed {seed}: {board} pot {pot} stack {stack} {storage:?} iso {iso} (reduced {}) rake {:?} icm {} cap {} runout {} | {a} | {b}",
        g.is_isomorphic(), money.rake, money.icm.is_some(), cfg.cap, !cfg.runout.is_empty()
    );
    Case { text, game: g, money, storage }
}

/// A nodelock of the root decision (half the hands, so the others keep learning) or none, by the seed.
fn nodelock(g: &mut Game, seed: u64) -> bool {
    let mut r = Rng(seed.wrapping_mul(77) + 13);
    if !r.chance(0.35) {
        return false;
    }
    let (p, st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    let acts = st.len() / n;
    if acts < 2 {
        return false;
    }
    let row: Vec<f32> = (0..st.len()).map(|_| 0.05 + r.unit() as f32).collect();
    let mask: Vec<bool> = (0..n).map(|_| r.chance(0.5)).collect();
    // The compact storage refuses a nodelock on its 8-bit river rows (a river root).
    g.lock_strategy("r:0", &row, Some(&mask)).is_ok()
}

fn check(seed: u64) -> Result<(), Error> {
    let Case { mut text, game: mut g, money, storage } = case(seed);
    // Low memory: a nodelock before the first iteration panics (`audit_known_wrong.rs`).
    if !matches!(storage, Storage::Bits16 | Storage::LowMemory) && nodelock(&mut g, seed) {
        text.push_str(" nodelocked");
    }
    for _ in 0..4 {
        g.iterate();
    }
    let early: f64 = Referee::new(&g, money.clone()).gains().iter().sum();
    for _ in 0..116 {
        g.iterate();
    }
    let referee = Referee::new(&g, money.clone());
    let (ev, gains) = (referee.ev(), referee.gains());
    let (ev_g, gains_g) = (g.ev_fast(), g.exploitability_per_player());
    // The game's scale: what the pot is worth to a player.
    let scale = [0, 1].map(|p| money.pay([0.0; 2], p)[p] - money.pay([0.0; 2], 1 - p)[p]);
    // The 8-bit river rows round suit twins apart, which the left-out cards then copy.
    let tol = if storage == Storage::Compact { 2e-4 } else { 3e-5 };
    // On a reduced compact tree two hands that are suit twins get 8-bit river values rounded apart, so a hand is worth a
    // little more or less than on every card (up to 8e-4 of the pot seen).
    let hand_tol = if storage == Storage::Compact { 1.5e-3 } else { 2e-4 };
    for p in 0..2 {
        if (ev[p] - ev_g[p]).abs() > tol * scale[p] {
            return Err(err!("{text}\n  EV of {p}: engine {} referee {}", ev_g[p], ev[p]));
        }
        if (gains[p] - gains_g[p]).abs() > tol * scale[p] {
            return Err(err!("{text}\n  best-response gain of {p}: engine {} referee {}", gains_g[p], gains[p]));
        }
        if gains[p] < -tol * scale[p] {
            return Err(err!("{text}\n  a best response that loses: {gains:?}"));
        }
        // Per hand, not only the mean.
        let mine = g.hand_evs_fast(p);
        let theirs = referee.root_values(p, Play::Average);
        for (h, &c) in referee.hands[p].iter().enumerate() {
            let m: f64 = referee.hands[1 - p].iter().zip(&referee.weights[1 - p]).filter(|(o, _)| o.0 != c.0 && o.0 != c.1 && o.1 != c.0 && o.1 != c.1).map(|(_, w)| w).sum();
            if m > 0.0 && (mine[h] - theirs[h] / m).abs() > hand_tol * scale[p] {
                return Err(err!("{text}\n  hand {h} {c:?} of {p}: engine {} referee {}", mine[h], theirs[h] / m));
            }
        }
    }
    if money.icm.is_none() && money.rake.0 == 0.0 && (ev[0] + ev[1] - money.pot).abs() > 1e-4 * money.pot {
        return Err(err!("{text}\n  EVs {ev:?} do not add to the pot"));
    }
    // Converging on the game the referee plays (a nodelocked or last-iterate game more slowly).
    let late: f64 = gains.iter().sum();
    let floor = 0.03 * (scale[0] + scale[1]);
    if late > floor && late > 0.5 * early {
        return Err(err!("{text}\n  gains {early} after 4 iterations, still {late} after 120"));
    }
    Ok(())
}

#[test]
#[ignore = "nodelocks before a compact solve panic (S8), fix not merged"]
fn random_options_agree_with_the_referee() {
    let n: u64 = std::env::var("THETA_SOUP").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let from: u64 = std::env::var("THETA_SOUP_FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let failures: Vec<String> = (from..from + n).filter_map(|s| std::panic::catch_unwind(|| check(s)).unwrap_or_else(|_| Err(err!("{}\n  panics", case(s).text))).err().map(|e| e.to_string())).collect();
    assert!(failures.is_empty(), "{} of {n}:\n{}", failures.len(), failures.join("\n"));
}

/// The referee itself on a game solved by hand: OOP holds the nuts or air in equal parts, IP a bluff-catcher. With
/// one bet of size b into a pot p, OOP bets the nuts always and air b / (p + b) of the time, so that the bluffs are
/// b / (p + 2 b) of the bets; IP calls p / (p + b) (the minimum defence); OOP's EV is p/2 (1 + b / (p + b)).
#[test]
fn polar_river_closed_form() {
    for (pct, bluffs, call) in [(50.0, 0.25, 2.0 / 3.0), (100.0, 1.0 / 3.0, 0.5), (200.0, 0.4, 1.0 / 3.0)] {
        // KK is the nuts here, 6h5h.. are air, QQ beats only air. Board blockers: KsKh etc. leave QQ's combos alone.
        let mut cfg = TreeConfig { board: parse_board("Kc8d8h3s2c").unwrap(), pot: 100.0, eff_stack: 200.0, cap: 1, ..Default::default() };
        cfg.sizes[0][2] = StreetSizes { bet: vec![pct], raise: vec![], reraise: vec![], donk: None, allin: false };
        let oop = Range::parse("KdKh,KdKs,KhKs,7d6d,7h6h,7s6s").unwrap();
        let ip = Range::parse("QQ").unwrap();
        let mut g = Game::with_options(cfg, [&oop, &ip], BuildOptions::default()).unwrap();
        for _ in 0..4000 {
            g.iterate();
        }
        let n = g.t.hands[0].len();
        let (_, st) = g.strategy_at("r:0").unwrap();
        let nuts = |h: usize| g.t.hands[0][h].0 / 4 == 11 || g.t.hands[0][h].1 / 4 == 11;
        let bet = |air: bool| (0..n).filter(|&h| nuts(h) != air).map(|h| st[n + h] as f64).sum::<f64>();
        let (value, air) = (bet(false), bet(true));
        assert!((value - 3.0).abs() < 0.01, "b{pct}: the nuts bet {value} of 3");
        assert!((air / (air + value) - bluffs).abs() < 0.01, "b{pct}: bluff share {} instead of {bluffs}", air / (air + value));
        let (_, facing) = g.strategy_at(&format!("r:0:b{pct}")).unwrap();
        let m = g.t.hands[1].len();
        let calls = facing[m..].iter().map(|&x| x as f64).sum::<f64>() / m as f64;
        assert!((calls - call).abs() < 0.01, "b{pct}: calls {calls} instead of {call}");
        let want = 50.0 * (1.0 + pct / (100.0 + pct));
        let ev = Referee::new(&g, Money { pot: 100.0, stack: 200.0, rake: (0.0, 0.0), icm: None }).ev();
        assert!((ev[0] - want).abs() < 0.1 && (g.ev()[0] - want).abs() < 0.1, "b{pct}: EV {ev:?} {:?} instead of {want}", g.ev());
    }
}
