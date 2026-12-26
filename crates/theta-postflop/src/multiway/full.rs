//! A leaf-net record's solve with any number of players this engine takes (2 to 4): what `realize::solve_flop_full` keeps of a
//! 2-way solve, in the same form ([`FlopFull`]), so a record of three players is a record of two with a longer list.

use super::payoff::{EndValue, HandEnd, PayoffModel};
use super::showdown::Kind;
use super::solver::{values, values_both, Algorithm, Game, Mode};
use super::tree::{EndKey, Node, StreetMenu, TreeConfig};
use super::twins;
use crate::bunching::Bunching;
use crate::realize::{FlopDevice, FlopFull, SolvedWith, StreetNode};
use std::sync::Arc;

pub struct ManyAsk<'a> {
    pub cfg: TreeConfig,
    /// 1,326 combo weights per player, in the order they act.
    pub ranges: &'a [Vec<f32>],
    pub payoff: &'a PayoffModel,
    pub bunching: Option<&'a Bunching>,
    pub algorithm: Algorithm,
    /// Stop when every player's best-response gain is within this share (%) of what the pot is worth to that player.
    pub target_pct: f64,
    pub max_iterations: u32,
    pub check_every: u32,
    pub max_memory: usize,
}

/// Chips, whatever the hand's payoffs: the chip EV of strategies solved for prizes.
struct Chips(f64);

impl EndValue for Chips {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
        Ok(end.stacks.iter().map(|&s| s as f64 / self.0).collect())
    }
    fn chip_ev(&self) -> bool {
        true
    }
}

/// One player's values: per hand (EV, best response), and per deal.
struct Values {
    ev: Vec<f64>,
    br: Vec<f64>,
    ev_total: f64,
    br_total: f64,
}

impl Game {
    /// Per hand and per deal, net of the payoffs' baseline (what a hand wins, never whole equities).
    fn net_values(&self) -> Vec<Values> {
        (0..self.ctx.n)
            .map(|p| {
                let nh = self.ctx.hands[p].len();
                let (mut avg, mut best) = (vec![0f32; nh], vec![0f32; nh]);
                values_both(&self.ctx, &self.root, p, &self.ctx.init, &mut avg, &mut best, self.ctx.board_mask);
                let norm = self.norm(p);
                let w = &self.ctx.init[p];
                let total: f64 = norm.iter().zip(w).map(|(x, &w)| x * w as f64).sum();
                let per_hand = |v: &[f32]| v.iter().zip(&norm).map(|(&x, &d)| if d > 0.0 { x as f64 / d } else { 0.0 }).collect();
                let per_deal = |v: &[f32]| v.iter().zip(w).map(|(&x, &w)| x as f64 * w as f64).sum::<f64>() / total;
                Values { ev: per_hand(&avg), br: per_hand(&best), ev_total: per_deal(&avg), br_total: per_deal(&best) }
            })
            .collect()
    }

    /// Every decision from `node` on down to the next card.
    fn street(&self, node: &Node, reach: &[Vec<f32>], line: &str, scale: &[f64], out: &mut Vec<StreetNode>) {
        let Node::Action(a) = node else { return };
        let (p, nh) = (a.player, self.ctx.hands[a.player].len());
        let strategy = a.average_strategy(nh);
        // Each hand's compatible opponents here (as `node_ev` counts them): a value per one of them.
        let norm = self.compatible(p, reach);
        let mut action_ev = Vec::with_capacity(strategy.len());
        for c in &a.children {
            let mut v = vec![0f32; nh];
            values(&self.ctx, c, p, reach, &mut v, Mode::Avg, self.ctx.board_mask);
            action_ev.extend(v.iter().zip(&norm).map(|(&x, &d)| if d > 0.0 { x as f64 / d as f64 * scale[p] } else { f64::NAN }));
        }
        let tokens = a.tokens(self.ctx.cfg.chip);
        out.push(StreetNode { line: line.to_string(), player: p, actions: tokens.clone(), strategy: strategy.clone(), action_ev });
        for (k, c) in a.children.iter().enumerate() {
            let mut next = reach.to_vec();
            next[p].iter_mut().zip(&strategy[k * nh..(k + 1) * nh]).for_each(|(r, &s)| *r *= s);
            let at = if line.is_empty() { tokens[k].clone() } else { format!("{line}:{}", tokens[k]) };
            self.street(c, &next, &at, scale, out);
        }
    }
}

/// What the pot is worth to each player in the payoffs' units: won outright with no more chips put in, over the baseline
/// (nothing of it won).
pub fn pot_worth(m: &PayoffModel) -> Result<Vec<f64>, String> {
    let n = m.seat.len();
    let key = EndKey { invested: vec![0; n], folded: vec![false; n] };
    let table = m.table(&key, &mut Default::default())?;
    Ok((0..n).map(|p| (0..super::payoff::codes(n)).map(|c| table[c * n + p] as f64).fold(0.0, f64::max)).collect())
}

pub fn solve_full(a: &ManyAsk) -> Result<FlopFull, String> {
    let (n, chip) = (a.ranges.len(), a.cfg.chip as f64);
    let pot = a.payoff.pot as f64 / chip;
    let chips = a.payoff.value.chip_ev();
    let mut cfg = a.cfg.clone();
    let ask = twins::Ask {
        players: n,
        kind: Kind::Fast,
        algorithm: a.algorithm,
        packed: Some(false),
        low_memory: false,
        payoff: match (chips, a.payoff.rake) {
            (false, _) => twins::Payoff::Tournament,
            (true, Some(_)) => twins::Payoff::Rake,
            (true, None) => twins::Payoff::Chips,
        },
        bunching: a.bunching.is_some(),
    };
    if twins::tested(&ask).is_err() {
        cfg.iso_swaps = [false; 6];
    }
    let swing = if chips { vec![pot; n] } else { pot_worth(a.payoff)? };
    let lose = if chips { vec![0.0; n] } else { a.payoff.baseline.clone() };
    if let Some(p) = (0..n).find(|&p| !(swing[p] > crate::realize::MIN_POT_WORTH * lose[p].abs().max(f64::MIN_POSITIVE) && swing[p].is_finite())) {
        return Err(format!("winning this pot is worth practically nothing in prize money to player {p}: there is no strategy to solve"));
    }
    let scale: Vec<f64> = swing.iter().map(|s| pot / s).collect();
    let build = |cfg: TreeConfig, payoff: &PayoffModel| -> Result<Game, String> {
        let mut g = Game::new_with(cfg, a.ranges, payoff, Kind::Fast, a.max_memory, Some(false))?;
        if let Some(b) = a.bunching {
            g.set_bunching(b.folded(), &|m| b.rho_mask(m))?;
        }
        g.algorithm = a.algorithm;
        Ok(g)
    };
    let mut g = build(cfg.clone(), a.payoff)?;
    let target = a.target_pct / 100.0 * pot;
    let mut checks: Vec<(u32, f64, Vec<Values>)> = Vec::new();
    while g.iterations < a.max_iterations {
        for _ in 0..a.check_every.max(1).min(a.max_iterations - g.iterations) {
            g.iterate();
        }
        let v = g.net_values();
        let gains: Vec<f64> = v.iter().enumerate().map(|(p, v)| (v.br_total - v.ev_total) * scale[p]).collect();
        let worst = theta_runtime::gains::worst_gain(&gains)?;
        checks.push((g.iterations, worst, v));
        if worst <= target {
            break;
        }
    }
    let (_, exploitability, last) = checks.last().ok_or("no iterations (max_iterations 0)")?;
    let half = checks.iter().min_by_key(|c| (2 * c.0 as i64 - g.iterations as i64).abs()).expect("a check");
    let mapped = |v: &[Values], f: fn(&Values) -> &Vec<f64>| v.iter().zip(&scale).map(|(v, s)| f(v).iter().map(|x| x * s).collect()).collect::<Vec<Vec<f64>>>();
    let totals = |v: &[Values]| v.iter().zip(&scale).map(|(v, s)| v.ev_total * s).collect::<Vec<f64>>();
    let mut nodes = Vec::new();
    let init = g.ctx.init.clone();
    g.street(&g.root, &init, "", &scale, &mut nodes);
    // Nobody can bet: one iteration's average is the check-down.
    let mut down = build(TreeConfig { menus: vec![std::array::from_fn(|_| StreetMenu::default()); n], cap: 0, ..cfg.clone() }, a.payoff)?;
    down.iterate();
    let down = down.net_values();
    // The solved strategies paid in chips: the same tree's ends with the chip values of the same table.
    let chip_ev = if chips {
        None
    } else {
        let model = PayoffModel::new(Arc::new(Chips(chip)), a.payoff.seat.clone(), a.payoff.behind.clone(), a.payoff.pot, a.payoff.rake, a.cfg.chip)?;
        let other = build(cfg, &model)?;
        let kind = g.ctx.kind;
        g.ctx.payoffs = other.ctx.payoffs;
        g.ctx.add_back = other.ctx.add_back;
        g.ctx.plan_routes(kind);
        Some(g.net_values().into_iter().map(|v| v.ev).collect())
    };
    Ok(FlopFull {
        device: FlopDevice::Cpu,
        gpu_refused: None,
        gpu_sums: None,
        with: SolvedWith {
            algorithm: format!("{:?}", g.algorithm).to_lowercase(),
            averaging: match g.algorithm {
                Algorithm::DcfrG3 => 3,
                Algorithm::DcfrG4 => 4,
                _ => 2,
            },
            storage: if g.packed { "16-bit" } else { "f32" }.into(),
            rounding: if g.packed { super::tree::rounding_name() } else { "none" }.into(),
            suits_reduced: g.is_reduced(),
            rivers_merged: false,
            bunching: a.bunching.map_or("none".into(), |b| format!("{:?}", b.method()).to_lowercase()),
        },
        combos: g.ctx.hands.iter().map(|h| h.iter().map(|&c| c as usize).collect()).collect(),
        ev: mapped(last, |v| &v.ev),
        checkdown: mapped(&down, |v| &v.ev),
        br: mapped(last, |v| &v.br),
        snap: mapped(&half.2, |v| &v.ev),
        snap_iteration: half.0,
        chip_ev,
        ev_total: totals(last),
        checkdown_total: totals(&down),
        exploitability: *exploitability,
        gains: last.iter().zip(&scale).map(|(v, s)| (v.br_total - v.ev_total) * s).collect(),
        curve: checks.iter().map(|c| (c.0, c.1)).collect(),
        iterations: g.iterations,
        converged: *exploitability <= target,
        lose,
        swing,
        nodes,
        tree_bytes: g.memory_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiway::tree::{Caps, UNIT};
    use crate::range::Range;

    /// The prizes of a table by Malmuth-Harville.
    struct Prizes(Vec<f64>);
    impl EndValue for Prizes {
        fn value(&self, end: &HandEnd) -> Result<Vec<f64>, String> {
            Ok(theta_payout::equity::icm_with_busted(&end.stacks.iter().map(|&s| s as f64).collect::<Vec<_>>(), &self.0))
        }
        fn chip_ev(&self) -> bool {
            false
        }
    }

    /// Three and four players with side pots, chips and prizes, a flop, a turn and a river: chips add up to the pot, checked
    /// down and played; the engine's own EVs and gains are the record's; every decision is reached from its parent and its
    /// actions average to the first player's EV; prizes come back as `v * swing / pot + lose`.
    #[test]
    #[cfg_attr(miri, ignore = "multiway solves")]
    fn three_and_four_players_keep_everything_a_pair_keeps() {
        let r = |s: &str| Range::parse(s).unwrap().0;
        let all = [r("AA,KK,AKs"), r("QQ,JJ,AQs"), r("TT,99,KQs"), r("88,77,JTs")];
        let (pot, stacks) = (9.0, [12.0, 30.0, 5.5, 20.0]);
        let unit = |x: f64| (x * UNIT as f64).round() as i64;
        let menu = StreetMenu { bet: vec![50.0], raise: vec![], allin: true };
        for (n, board, prizes) in [(3, "Ks7d2c", false), (3, "Ks7d2c5h9s", true), (4, "Ks7d2c5h9s", false), (4, "Ks7d2c5h9s", true), (3, "KsKd2c5h", true)] {
            let what = format!("{n} players on {board}, prizes {prizes}");
            let ranges = all[..n].to_vec();
            let behind: Vec<i64> = stacks.iter().map(|&s| unit(s)).collect();
            let value: Arc<dyn EndValue> = if prizes { Arc::new(Prizes(vec![50.0, 30.0, 20.0])) } else { Arc::new(Chips(UNIT as f64)) };
            let payoff = PayoffModel::new(value, (0..n).collect(), behind.clone(), unit(pot), None, UNIT).unwrap();
            let cfg = TreeConfig {
                board: crate::cards::parse_board(board).unwrap(),
                pot: unit(pot),
                stacks: behind[..n].to_vec(),
                menus: vec![[menu.clone(), StreetMenu { bet: vec![], ..menu.clone() }, StreetMenu { bet: vec![], ..menu.clone() }]; n],
                cap: 1,
                allin_threshold: 0.0,
                caps: Caps::default(),
                round_to: 1,
                chip: UNIT,
                sit_out: vec![false; n],
                iso_swaps: [true; 6],
            };
            let f = solve_full(&ManyAsk { cfg, ranges: &ranges, payoff: &payoff, bunching: None, algorithm: Algorithm::Dcfr, target_pct: 2.0, max_iterations: 60, check_every: 20, max_memory: 2 << 30 }).unwrap();
            assert_eq!((f.ev.len(), f.gains.len(), f.with.storage.as_str()), (n, n, "f32"), "{what}");
            if prizes {
                // Prize money of the players in the hand: never more than the pool, back through the record's own units.
                let money: f64 = (0..n).map(|p| f.ev_total[p] * f.swing[p] / pot + f.lose[p]).sum();
                assert!(money > 0.0 && money < 100.0, "{what}: {money}");
                assert!(f.chip_ev.as_ref().unwrap().iter().flatten().all(|x| x.is_finite()));
            } else {
                for t in [&f.ev_total, &f.checkdown_total] {
                    assert!((t.iter().sum::<f64>() - pot).abs() < 1e-3 * pot, "{what}: {t:?}");
                }
            }
            for p in 0..n {
                assert!(f.gains[p] > -1e-3 * pot && f.gains[p] <= f.exploitability + 1e-9, "{what}: {:?} {}", f.gains, f.exploitability);
                assert!(f.br[p].iter().zip(&f.ev[p]).all(|(b, e)| b > &(e - 1e-3 * pot)), "{what}");
                assert!(f.checkdown[p].iter().all(|x| *x > -1e-3 * pot && *x < pot * 1.001), "{what}: {:?}", f.checkdown[p]);
            }
            let lines: Vec<&str> = f.nodes.iter().map(|n| n.line.as_str()).collect();
            assert!(f.nodes.iter().any(|x| x.player == n - 1) && f.nodes.iter().all(|x| x.line.is_empty() || lines.contains(&x.line.rsplit_once(':').map_or("", |s| s.0))), "{what}: {lines:?}");
            let (root, nh) = (&f.nodes[0], f.combos[0].len());
            for h in 0..nh {
                let sum: f64 = (0..root.actions.len()).map(|k| root.strategy[k * nh + h] as f64 * root.action_ev[k * nh + h]).sum();
                assert!((sum - f.ev[0][h]).abs() < 2e-3 * pot, "{what}: {sum} vs {}", f.ev[0][h]);
            }
        }
    }
}
