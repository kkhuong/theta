//! The enumerated engine's shares and values at the decisions of solved hands, and its EVs, against dealt cards: every seat a
//! hand, the folders too (results/preflop_fold_bias_2026-12-24).
//!
//!     cargo run --release -p theta-preflop --example bunching_dealt -- SEED_FROM SEED_TO PLAYERS_FROM PLAYERS_TO ITERATIONS DEALS
//!
//! One JSON line per hand and per decision, with bunching off and on. SAVE=DIR keeps the strategies, LOAD=DIR reads another
//! build's instead of solving: two engines are then held to the same cards. Trees above 2,500 nodes are left out.

use theta_preflop::betting::{ActionKind, AnteType, HandSetup, Position};
use theta_preflop::bunching::Bunching;
use theta_preflop::compat::Compat;
use theta_preflop::nash::{AlgorithmKind, EquityModel, NodeKind, Solver};
use theta_preflop::tree::{CheckRules, SimpleRules, Sizings, TreeRules};

#[path = "../tests/common/deal.rs"]
mod deal;
use deal::{dealt, play, Rng};

/// A random ordinary hand: stacks 8 to 60bb, one of three antes, one of four trees.
fn hand(seed: u64, lo: usize, hi: usize) -> (String, Solver, f64) {
    let mut r = Rng(seed.wrapping_mul(0x2545F4914F6CDD1D) ^ 0xABCDEF);
    for _ in 0..4 {
        r.next();
    }
    let n = lo + r.below(hi - lo + 1);
    let deep = [15, 25, 40, 60][r.below(4)];
    let equal = r.below(3) == 0;
    let stacks: Vec<i64> = (0..n)
        .map(|_| {
            if equal {
                deep
            } else {
                8 + r.below(deep as usize - 7) as i64
            }
        })
        .collect();
    let ante = r.below(3);
    let mut setup = HandSetup::new(
        stacks.iter().map(|x| x * 10_000).collect(),
        10_000,
        5_000,
        [0, 10_000, 1_250][ante],
    )
    .with_compat(Compat::Fixed);
    if ante == 1 {
        setup.ante_type = AnteType::BigBlindBlindFirst;
    }
    let tree = r.below(4);
    let size = |x: &[&str]| {
        x.iter()
            .map(|x| Some(Sizings::parse(x).unwrap()))
            .collect::<Vec<_>>()
    };
    let (name, rules) = match tree {
        0 => ("push/fold", TreeRules::PushFold),
        1 => (
            "2.2bb, one flat, limps",
            TreeRules::Simple(SimpleRules {
                sizes: size(&["2.2bb"]),
                flats: vec![1, 1],
                sb_complete: true,
                ..Default::default()
            }),
        ),
        2 => (
            "2.2bb, 3x, flats",
            TreeRules::Simple(SimpleRules {
                sizes: size(&["2.2bb", "3x"]),
                flats: vec![0, 2, 1],
                sb_complete: true,
                ..Default::default()
            }),
        ),
        _ => (
            "2bb, 3x, 2.3x, one flat",
            TreeRules::Simple(SimpleRules {
                sizes: size(&["2bb", "3x", "2.3x"]),
                flats: vec![0, 1, 0],
                sb_complete: false,
                ..Default::default()
            }),
        ),
    };
    let icm = r.below(4) == 0;
    let active = 2 + r.below(2);
    let total: i64 = stacks.iter().sum();
    let (model, unit) = if icm {
        let payouts: Vec<f64> = [50.0, 30.0, 20.0][..].to_vec();
        (
            EquityModel::Icm {
                payouts,
                bounty: None,
            },
            100.0 / total as f64,
        )
    } else {
        (EquityModel::ChipEv { rake: None }, 100.0)
    };
    let s = Solver::with_rules(
        setup,
        model,
        active,
        AlgorithmKind::FictitiousPlay,
        &rules,
        CheckRules::app(false),
    )
    .unwrap();
    let ante = ["none", "BB 1bb", "0.125bb each"][ante];
    (
        format!(
            "{} ; {stacks:?} ; ante {ante} ; {name} ; {active} in a pot",
            if icm { "ICM 50/30/20" } else { "ChipEV" }
        ),
        s,
        unit,
    )
}

/// Every decision's strategy, node by node, as little-endian doubles.
fn save(s: &Solver, file: &str) {
    let rows = s
        .nodes
        .iter()
        .filter_map(|n| n.decision())
        .flat_map(|d| d.strategy.iter().flatten());
    std::fs::write(
        file,
        rows.flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();
}

fn load(s: &mut Solver, file: &str) {
    let bytes = std::fs::read(file).unwrap();
    let mut rows = bytes.as_chunks::<{ 8 * 169 }>().0.iter().map(|r| {
        r.as_chunks::<8>()
            .0
            .iter()
            .map(|x| f64::from_le_bytes(*x))
            .collect::<Vec<f64>>()
    });
    for i in 0..s.nodes.len() {
        let Some(k) = s.nodes[i].decision().map(|d| d.children.len()) else {
            continue;
        };
        let strategy: Vec<Vec<f64>> = (0..k).map(|_| rows.next().unwrap()).collect();
        s.set_strategy(i, &strategy).unwrap();
    }
    assert!(rows.next().is_none());
}

/// The pot at a decision in big blinds.
fn pot(s: &Solver, at: usize) -> f64 {
    let start = Position::new(&s.setup);
    let mut bets = start.state.bets.clone();
    let mut pot = s.setup.stacks.iter().sum::<i64>() - start.state.stacks.iter().sum::<i64>();
    for a in &s.nodes[at].path {
        let p = a.player as usize;
        let add = match a.kind {
            ActionKind::Raise => a.amount - bets[p],
            ActionKind::Call => a.amount,
            _ => 0,
        };
        bets[p] += add;
        pot += add;
    }
    pot as f64 / s.setup.big_blind as f64
}

const FORMS: [(&str, Bunching); 2] = [("none", Bunching::None), ("folded", Bunching::Folded)];

fn main() {
    let a: Vec<usize> = std::env::args()
        .skip(1)
        .map(|x| x.parse().unwrap())
        .collect();
    let (from, to, lo, hi, iterations, deals) = (a[0], a[1], a[2], a[3], a[4], a[5]);
    for seed in from..to {
        let (name, mut s, unit) = hand(seed as u64, lo, hi);
        if s.nodes.len() > 2_500 {
            println!(
                "{{\"hand\":{seed},\"skipped\":\"{} nodes\"}}",
                s.nodes.len()
            );
            continue;
        }
        eprintln!("{seed}: {name}: {} nodes", s.nodes.len());
        let t0 = std::time::Instant::now();
        s.set_bunching(Bunching::Folded).unwrap();
        match std::env::var("LOAD") {
            Ok(dir) => load(&mut s, &format!("{dir}/{seed}.bin")),
            _ => s.iterate(iterations).unwrap(),
        }
        if let Ok(dir) = std::env::var("SAVE") {
            save(&s, &format!("{dir}/{seed}.bin"));
        }
        let t1 = t0.elapsed().as_secs_f64();
        eprintln!("  solved in {t1:.1} s");
        let n = s.setup.players();
        let hands = 6_000_000;
        let (played, visits) = play(&s, hands, seed as u64 + 99);
        // Closing decisions: nobody acts after the actor's fold.
        let mut nodes: Vec<usize> = (0..s.nodes.len())
            .filter(|&i| {
                let NodeKind::Decision(d) = &s.nodes[i].kind else {
                    return false;
                };
                let folds = s.nodes[i]
                    .path
                    .iter()
                    .filter(|a| a.kind == ActionKind::Fold)
                    .count();
                visits[i] >= 30
                    && folds > 0
                    && matches!(s.nodes[d.children[0]].kind, NodeKind::End(_))
                    && s.nodes[d.children[0]].edge[0].kind == ActionKind::Fold
                    && d.children.len() > 1
            })
            .collect();
        nodes.sort_by_key(|&i| std::cmp::Reverse(visits[i]));
        let acted: Vec<bool> = (0..s.nodes.len())
            .map(|i| {
                s.nodes[i]
                    .decision()
                    .is_some_and(|d| s.nodes[i].path.iter().any(|a| a.player as usize == d.actor))
            })
            .collect();
        // The commonest where the actor has a range already, the commonest where not, and rare ones.
        let mut chosen: Vec<(usize, &str)> = Vec::new();
        chosen.extend(
            nodes
                .iter()
                .copied()
                .filter(|&i| acted[i])
                .take(3)
                .map(|i| (i, "common")),
        );
        chosen.extend(
            nodes
                .iter()
                .copied()
                .filter(|i| !acted[*i])
                .take(2)
                .map(|i| (i, "common")),
        );
        let rare: Vec<usize> = nodes
            .iter()
            .copied()
            .filter(|&i| (visits[i] as usize) < hands / 1000 && !chosen.iter().any(|c| c.0 == i))
            .collect();
        let mut r = Rng(seed as u64 * 77 + 5);
        for _ in 0..3.min(rare.len()) {
            let i = rare[r.below(rare.len())];
            if !chosen.iter().any(|c| c.0 == i) {
                chosen.push((i, "rare"));
            }
        }
        let truth: Vec<_> = chosen
            .iter()
            .map(|&(i, _)| dealt(&s, i, deals, i as u64 + 1))
            .collect();
        eprintln!("  dealt at {:.1} s", t0.elapsed().as_secs_f64());
        let mut rows: Vec<String> = Vec::new();
        for (form, f) in FORMS {
            s.set_bunching(f).unwrap();
            let evs: Vec<f64> = (0..n).map(|p| s.ev(p).unwrap() / unit).collect();
            let gain: f64 = (0..n).map(|p| s.exploitability(p).unwrap() / unit).sum();
            println!("{{\"hand\":{seed},\"what\":\"root\",\"form\":\"{form}\",\"players\":{n},\"spec\":\"{name}\",\"nodes\":{},\"solve_s\":{t1:.2},\"ev\":{evs:.4?},\"dealt\":{:.4?},\"err\":{:.4?},\"exploitability\":{gain:.5}}}", s.nodes.len(), played.mean.iter().map(|x| x / unit).collect::<Vec<_>>(), played.error.iter().map(|x| x / unit).collect::<Vec<_>>());
            for (&(i, kind), t) in chosen.iter().zip(&truth) {
                let Some((shares, values)) = t else { continue };
                let (share, share_err, val, val_err) =
                    (&shares.mean, &shares.error, &values.mean, &values.error);
                let d = s.nodes[i].decision().unwrap();
                let raiser = s.nodes[i]
                    .path
                    .iter()
                    .rev()
                    .find(|a| a.kind == ActionKind::Raise)
                    .map_or(d.actor, |a| a.player as usize);
                let w = s.node_weight(i, raiser).unwrap();
                let mut e: Vec<f64> = d
                    .children
                    .iter()
                    .map(|&c| s.node_weight(c, raiser).unwrap() / w)
                    .collect();
                e[0] = (1.0 - e[1..].iter().sum::<f64>()).max(0.0);
                let folds = s.nodes[i]
                    .path
                    .iter()
                    .filter(|a| a.kind == ActionKind::Fold)
                    .count();
                let in_pot = s.nodes[i].players.len();
                let pot = pot(&s, i);
                let v = |p: usize| (s.node_ev(i, p).unwrap() - val[p]) / unit / pot;
                rows.push(format!("{{\"hand\":{seed},\"what\":\"node\",\"form\":\"{form}\",\"kind\":\"{kind}\",\"players\":{n},\"acted\":{},\"in_pot\":{in_pot},\"folds\":{folds},\"reach\":{:.6},\"path\":\"{}\",\"pot\":{pot:.2},\"share\":{e:.5?},\"dealt\":{share:.5?},\"share_err\":{share_err:.5?},\"raiser_off\":{:.5},\"actor_off\":{:.5},\"value_err\":{:.5}}}", acted[i], visits[i] as f64 / hands as f64, s.nodes[i].path_string(), v(raiser), v(d.actor), val_err[raiser] / unit / pot));
            }
        }
        for r in rows {
            println!("{r}");
        }
    }
}
