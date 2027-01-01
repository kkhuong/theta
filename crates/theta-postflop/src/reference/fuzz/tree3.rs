//! The multiway betting tree (2 to 4 players) rebuilt from its documentation (`multiway::tree`'s header, `Caps`,
//! docs/reference/multiway.md) and compared with the tree the engine built: the bets offered at every decision, who acts
//! next, when a street or the hand ends, and every terminal's investments and folds. Amounts in units (hundredths of
//! a chip).

use theta_runtime::error::Error;
use theta_runtime::err;
use super::super::multi::{RNode3, RefGame3};
use crate::multiway::tree::{Act, TreeConfig};

#[derive(Clone)]
struct S {
    before: Vec<i64>,
    street: Vec<i64>,
    folded: Vec<bool>,
    /// Still owes an action on this street.
    owes: Vec<bool>,
    acted: Vec<bool>,
    /// Has acted on this street.
    spoke: Vec<bool>,
    cards: usize,
    bets: u32,
    /// The largest raise increment of the street.
    step: i64,
    /// Who bet or raised last, on this street and on the one before.
    last: Option<usize>,
    prev: Option<usize>,
}

fn left(cfg: &TreeConfig, s: &S, p: usize) -> i64 {
    cfg.stacks[p] - s.before[p] - s.street[p]
}

/// The street totals offered to `p`, ascending.
fn totals(cfg: &TreeConfig, s: &S, p: usize) -> Vec<i64> {
    let n = cfg.stacks.len();
    let high = *s.street.iter().max().unwrap();
    let facing = high - s.street[p];
    let behind = left(cfg, s, p);
    let others: Vec<usize> = (0..n).filter(|&o| o != p && !s.folded[o]).collect();
    // The most any opponent still in can have on this street.
    let match_to = others
        .iter()
        .map(|&o| s.street[o] + left(cfg, s, o))
        .max()
        .unwrap_or(0);
    if behind <= facing
        || s.bets >= cfg.cap
        || match_to <= high
        || others.iter().all(|&o| left(cfg, s, o) == 0)
    {
        return vec![];
    }
    // TDA rule 49A: who has acted may raise again only when facing at least the last full raise (all-ins for less lift the
    // bet and not that size, so it is the largest increment of the street).
    // (`min_bet` counts as the next whole step.)
    let grid = cfg.round_to.max(1);
    let smallest = (cfg.caps.min_bet.unwrap_or(0) + grid - 1).div_euclid(grid) * grid;
    let full = s.step.max(smallest);
    if theta_runtime::rules::TDA_RAISES && s.spoke[p] && facing < full {
        return vec![];
    }
    let pot: i64 = cfg.pot + s.before.iter().sum::<i64>() + s.street.iter().sum::<i64>();
    let menu = &cfg.menus[p][s.cards - 3];
    let all_in = s.street[p] + behind;
    let top = all_in.min(match_to);
    // The smallest bet and raise: a step, the last raise, `min_bet`.
    let least = s.step.max(grid).max(smallest);
    let min_to = (high + least).min(all_in);
    let share = |pct: f64, of: i64| pct / 100.0 * of as f64;
    let wanted: Vec<f64> = if facing == 0 {
        // A donk bet: the last aggressor of the street before has chips and has not acted on this one.
        let donk = s.bets == 0 && s.prev.is_some_and(|q| q != p && !s.spoke[q] && left(cfg, s, q) > 0);
        let sizes = match &menu.donk {
            Some(sizes) if donk => sizes,
            _ => &menu.bet,
        };
        sizes
            .iter()
            .map(|&x| s.street[p] as f64 + share(x, pot))
            .collect()
    } else {
        // The opening bet is raised by `raise`, every later one by its own list, the last of them again and again.
        let sizes = match (s.bets as usize, menu.reraise.as_slice()) {
            (_, []) | (1, _) => &menu.raise,
            (bets, later) => later.get(bets - 2).unwrap_or(&later[later.len() - 1]),
        };
        sizes
            .iter()
            .map(|&x| high as f64 + share(x, pot + facing))
            .collect()
    };
    // The threshold turns a size into the all-in only where the largest bet leaves the all-in legal.
    let caps = &cfg.caps;
    let shove_legal =
        caps.max_bet.is_none_or(|m| top - high <= m) && caps.max_bet_total.is_none_or(|m| top <= m);
    let mut out: Vec<i64> = wanted
        .into_iter()
        .map(|w| {
            // (To a millionth of a step, then half a step upwards.)
            (((w / grid as f64 * 1e6).round() / 1e6 + 0.5).floor() as i64 * grid)
                .max(min_to)
                .min(top)
        })
        .collect();
    if menu.allin {
        out.push(top);
    }
    if !caps.is_off() && !out.is_empty() {
        if caps.max_raises.is_some_and(|m| s.bets > m) {
            return vec![];
        }
        // The largest total: what can be called where the limits as typed allow it, else their last whole step.
        let limit = [caps.max_bet.map(|m| high + m), caps.max_bet_total].into_iter().flatten().min();
        let most = if shove_legal { top } else { limit.unwrap().div_euclid(grid) * grid };
        let g = caps.bet_increment.unwrap_or(1).max(1);
        let lo = (high + least + g - 1).div_euclid(g) * g;
        let hi = most.div_euclid(g) * g;
        out = out
            .into_iter()
            .filter_map(|x| {
                if shove_legal && (x >= top || lo > hi) {
                    Some(top)
                } else if lo > hi {
                    None
                } else {
                    Some(((x.min(most) + g / 2).div_euclid(g) * g).clamp(lo, hi))
                }
            })
            .collect();
    }
    // The size that is played leaves too little of what can be called: all-in.
    if shove_legal {
        for t in out.iter_mut() {
            let pot_after = (pot + *t - s.street[p]) as f64;
            if top - *t < (cfg.allin_threshold * pot_after).round() as i64 {
                *t = top;
            }
        }
        // Or it puts in so much of what can be called.
        let share = cfg.allin_commit[s.cards - 3];
        for t in out.iter_mut().filter(|_| share > 0.0) {
            if *t - s.street[p] >= (share * (top - s.street[p]) as f64).round() as i64 {
                *t = top;
            }
        }
    }
    out.retain(|&t| t > high);
    out.sort_unstable();
    out.dedup();
    out
}

pub fn check(cfg: &TreeConfig, rg: &RefGame3) -> Result<(), Error> {
    let n = cfg.stacks.len();
    street(
        cfg,
        rg,
        0,
        S {
            before: vec![0; n],
            street: vec![0; n],
            folded: vec![false; n],
            owes: vec![false; n],
            acted: vec![false; n],
            spoke: vec![false; n],
            cards: cfg.board.len(),
            bets: 0,
            step: 0,
            last: None,
            prev: None,
        },
        "",
    )
}

fn terminal(rg: &RefGame3, ni: usize, s: &S, line: &str) -> Result<(), Error> {
    let inv: Vec<i64> = s.before.iter().zip(&s.street).map(|(a, b)| a + b).collect();
    match &rg.nodes[ni] {
        RNode3::Term { key } if key.invested == inv && key.folded == s.folded => Ok(()),
        RNode3::Term { key } => Err(err!(
            "line '{line}': the hand ends with {:?} in, folds {:?}; expected {inv:?}, {:?}",
            key.invested, key.folded, s.folded
        )),
        _ => Err(err!("line '{line}': the hand should end")),
    }
}

fn deal(cfg: &TreeConfig, rg: &RefGame3, ni: usize, s: S, line: &str) -> Result<(), Error> {
    if s.cards == 5 {
        return terminal(rg, ni, &s, line);
    }
    let RNode3::Chance { cards } = &rg.nodes[ni] else {
        return Err(err!("line '{line}': a card should come"));
    };
    if cards.len() != 52 - s.cards {
        return Err(err!(
            "line '{line}': {} cards can come, expected {}",
            cards.len(),
            52 - s.cards
        ));
    }
    for &(c, k) in cards {
        let mut t = s.clone();
        for (b, x) in t.before.iter_mut().zip(t.street.iter_mut()) {
            *b += *x;
            *x = 0;
        }
        t.cards += 1;
        (t.prev, t.last) = (s.last, None);
        street(
            cfg,
            rg,
            k,
            t,
            &format!("{line}-/{}", crate::cards::card_str(c)),
        )?;
    }
    Ok(())
}

/// A street starts (nothing bet on it yet).
fn street(cfg: &TreeConfig, rg: &RefGame3, ni: usize, mut s: S, line: &str) -> Result<(), Error> {
    let n = cfg.stacks.len();
    let able: Vec<bool> = (0..n)
        .map(|p| !s.folded[p] && left(cfg, &s, p) > 0)
        .collect();
    s.bets = 0;
    s.step = 0;
    s.spoke = vec![false; n];
    if able.iter().filter(|x| **x).count() <= 1 {
        return deal(cfg, rg, ni, s, line);
    }
    s.owes = able;
    let first = s.owes.iter().position(|x| *x).unwrap();
    act(cfg, rg, ni, s, first, line)
}

fn act(
    cfg: &TreeConfig,
    rg: &RefGame3,
    ni: usize,
    s: S,
    p: usize,
    line: &str,
) -> Result<(), Error> {
    let n = cfg.stacks.len();
    let RNode3::Act { player, kids, .. } = &rg.nodes[ni] else {
        return Err(err!("line '{line}': player {p} should act"));
    };
    if *player != p {
        return Err(err!("line '{line}': player {player} acts, expected {p}"));
    }
    let high = *s.street.iter().max().unwrap();
    let mut want: Vec<Act> = vec![];
    if cfg.sit_out[p] && !s.acted[p] {
        want.push(Act::Fold);
    } else {
        if s.street[p] < high {
            want.extend([Act::Fold, Act::Call]);
        } else {
            want.push(Act::Check);
        }
        want.extend(totals(cfg, &s, p).into_iter().map(Act::Bet));
    }
    if rg.actions[ni] != want {
        return Err(err!(
            "line '{line}': player {p} is offered {:?}, the documented rules give {want:?}",
            rg.actions[ni]
        ));
    }
    for (a, &k) in want.iter().zip(kids) {
        let mut t = s.clone();
        t.owes[p] = false;
        t.acted[p] = true;
        t.spoke[p] = true;
        match a {
            Act::Fold => t.folded[p] = true,
            Act::Check => {}
            Act::Call => t.street[p] = high.min(s.street[p] + left(cfg, &s, p)),
            Act::Bet(x) => {
                t.street[p] = *x;
                t.bets += 1;
                t.step = t.step.max(x - high);
                t.last = Some(p);
                for o in 0..n {
                    t.owes[o] = o != p && !t.folded[o] && left(cfg, &t, o) > 0;
                }
            }
        }
        let l = format!("{line}-{}", a.token(cfg.chip));
        let live = t.folded.iter().filter(|x| !**x).count();
        if live == 1 {
            terminal(rg, k, &t, &l)?;
        } else if let Some(q) = (1..=n).map(|i| (p + i) % n).find(|&q| t.owes[q]) {
            act(cfg, rg, k, t, q, &l)?;
        } else {
            deal(cfg, rg, k, t, &l)?;
        }
    }
    Ok(())
}
