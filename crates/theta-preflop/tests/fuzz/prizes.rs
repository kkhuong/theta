//! What a hand's end is worth, from the definitions: Malmuth-Harville by drawing the finishing order from first place
//! down, busted players on the places below the survivors, bounties, milestone seats.

use std::collections::HashMap;
use theta_preflop::nash::{Bounty, EquityModel};

/// Malmuth-Harville: first place goes to a player with probability stack / chips, the next place among the others alike.
pub fn icm(stacks: &[f64], prizes: &[f64]) -> Vec<f64> {
    fn rest(left: u32, place: usize, stacks: &[f64], prizes: &[f64], memo: &mut HashMap<u32, Vec<f64>>) -> Vec<f64> {
        let n = stacks.len();
        if left == 0 || place >= prizes.len() {
            return vec![0.0; n];
        }
        if let Some(v) = memo.get(&left) {
            return v.clone();
        }
        let chips: f64 = (0..n).filter(|p| left >> p & 1 == 1).map(|p| stacks[p]).sum();
        let mut out = vec![0.0; n];
        for p in (0..n).filter(|p| left >> p & 1 == 1) {
            let chance = stacks[p] / chips;
            out[p] += chance * prizes[place];
            for (o, x) in out.iter_mut().zip(rest(left & !(1 << p), place + 1, stacks, prizes, memo)) {
                *o += chance * x;
            }
        }
        memo.insert(left, out.clone());
        out
    }
    rest((1u32 << stacks.len()) - 1, 0, stacks, prizes, &mut HashMap::new())
}

/// The prizes of the players who bust: below `above` others still in, the bigger stack before the hand higher, equal
/// stacks sharing.
fn busted(prizes: &[f64], start: &[i64], end: &[i64], elsewhere: usize) -> Vec<f64> {
    let n = end.len();
    let alive = elsewhere + end.iter().filter(|&&s| s > 0).count();
    let mut order: Vec<usize> = (0..n).filter(|&p| end[p] == 0).collect();
    order.sort_by_key(|&p| std::cmp::Reverse(start[p]));
    let mut out = vec![0.0; n];
    for (k, &p) in order.iter().enumerate() {
        let ties: Vec<usize> = order.iter().copied().filter(|&q| start[q] == start[p]).collect();
        out_add(&mut out, &ties, prizes.get(alive + k).copied().unwrap_or(0.0));
    }
    out
}

fn out_add(out: &mut [f64], who: &[usize], amount: f64) {
    for &p in who {
        out[p] += amount / who.len() as f64;
    }
}

/// Each player's worth once the hand is over. `None` for models without a definition here (FGS, continuation).
pub fn worth(model: &EquityModel, start: &[i64], end: &[i64], bust: &[Option<Vec<usize>>]) -> Option<Vec<f64>> {
    let n = end.len();
    let alive: Vec<usize> = (0..n).filter(|&p| end[p] > 0).collect();
    let chips: Vec<f64> = end.iter().map(|&s| s as f64 / 100.0).collect();
    let (prizes, others, bounty, elsewhere) = match model {
        EquityModel::ChipEv { .. } => return Some(chips),
        EquityModel::Icm { payouts, bounty } => (payouts.clone(), vec![], bounty.as_ref(), 0.0),
        EquityModel::MttIcm { payouts, other_stacks, bounty, other_bounty, .. } => {
            (payouts.clone(), other_stacks.clone(), bounty.as_ref(), *other_bounty)
        }
        EquityModel::Milestone { seats, seat_value, extra, target } => {
            let mut prizes = vec![*seat_value; *seats];
            prizes.extend(extra);
            let mut out = busted(&prizes, start, end, 0);
            // Seats go to the stacks at the target, the biggest first, equal stacks sharing what is left for them.
            let mut there: Vec<usize> = alive.iter().copied().filter(|&p| chips[p] >= *target).collect();
            there.sort_by_key(|&p| std::cmp::Reverse(end[p]));
            let mut seated = vec![false; n];
            let mut free = *seats;
            let mut k = 0;
            while k < there.len() && free > 0 {
                let same: Vec<usize> = there.iter().copied().filter(|&p| end[p] == end[there[k]]).collect();
                let given = same.len().min(free);
                out_add(&mut out, &same, *seat_value * given as f64);
                same.iter().for_each(|&p| seated[p] = true);
                free -= given;
                k += same.len();
            }
            let rest: Vec<usize> = alive.iter().copied().filter(|&p| !seated[p]).collect();
            let mut left = vec![*seat_value; free];
            left.extend(extra);
            for (&p, v) in rest.iter().zip(icm(&rest.iter().map(|&p| chips[p]).collect::<Vec<_>>(), &left)) {
                out[p] += v;
            }
            return Some(out);
        }
        _ => return None,
    };
    let mut out = busted(&prizes, start, end, others.len());
    let mut field: Vec<f64> = alive.iter().map(|&p| chips[p]).collect();
    field.extend(&others);
    for (&p, v) in alive.iter().zip(icm(&field, &prizes)) {
        out[p] += v;
    }
    if let Some(bounty) = bounty {
        let mut heads = match bounty {
            Bounty::Knockout(amount) => vec![*amount; n],
            Bounty::Progressive { bounties, .. } => bounties.clone(),
        };
        for (loser, winners) in bust.iter().enumerate() {
            let Some(winners) = winners else { continue };
            match bounty {
                Bounty::Knockout(amount) => out_add(&mut out, winners, *amount),
                Bounty::Progressive { bounties, factor } => {
                    out_add(&mut out, winners, bounties[loser] * factor);
                    out_add(&mut heads, winners, bounties[loser] * (1.0 - factor));
                }
            }
        }
        // The bounties still on heads, by chips over everyone left in the tournament.
        let away = if let Bounty::Knockout(amount) = bounty { *amount } else { elsewhere };
        let pool: f64 = alive.iter().map(|&p| heads[p]).sum::<f64>() + away * others.len() as f64;
        let total: f64 = field.iter().sum();
        for &p in &alive {
            out[p] += pool * chips[p] / total;
        }
    }
    Some(out)
}

/// All the money the players at a table of `n` can win between them, when nobody plays elsewhere.
pub fn purse(model: &EquityModel, start: &[i64], splash: i64) -> Option<f64> {
    let n = start.len();
    let top = |p: &[f64]| p.iter().take(n).sum::<f64>();
    let heads = |b: &Option<Bounty>| match b {
        None => 0.0,
        Some(Bounty::Knockout(a)) => a * n as f64,
        Some(Bounty::Progressive { bounties, .. }) => bounties.iter().sum(),
    };
    match model {
        EquityModel::ChipEv { rake: None } => Some((start.iter().sum::<i64>() + splash) as f64 / 100.0),
        EquityModel::Icm { payouts, bounty } | EquityModel::Fgs { payouts, bounty, .. } => Some(top(payouts) + heads(bounty)),
        _ => None,
    }
}
