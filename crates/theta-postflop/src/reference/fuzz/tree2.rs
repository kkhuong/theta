//! The 2-way betting tree rebuilt from its documentation (`TreeConfig`, `StreetSizes`, `StreetCaps`,
//! docs/reference/solver.md), compared decision by decision with the tree the engine built: which bets are offered,
//! who acts, what is in the pot at the end. Written from the documented rules, not from `tree::Builder`. Runout rules
//! (`TreeConfig::runout`) are not modelled.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use super::super::game::{RNode, RefGame};
use crate::tree::TreeConfig;

#[derive(Clone)]
struct S {
    /// Chips in since the root, before this street, and on this street.
    before: [f64; 2],
    street: [f64; 2],
    cards: usize,
    to_act: usize,
    /// Bets and raises on this street.
    bets: u32,
    /// Size of the last bet or raise over the bet before it.
    step: f64,
    checked: bool,
    /// Who made the last bet or raise of the previous street / this street.
    prev: Option<usize>,
    last: Option<usize>,
}

const EPS: f64 = 1e-7;

/// Whole millionths: of a step, which bets are rounded from, and of a chip, which the all-in rules compare (docs/reference/solver.md).
fn units(x: f64) -> f64 {
    (x * 1e6).round()
}

/// The totals (this street, after the action) offered at `s`, ascending.
fn totals(cfg: &TreeConfig, s: &S) -> Vec<f64> {
    let (p, o) = (s.to_act, 1 - s.to_act);
    let stack = cfg.eff_stack - s.before[p];
    let mine = s.street[p];
    let theirs = s.street[o];
    let pot = cfg.pot + s.before[0] + s.before[1] + s.street[0] + s.street[1];
    let menu = &cfg.sizes[p][s.cards - 3];
    if s.bets >= cfg.cap || stack - mine <= EPS {
        return vec![];
    }
    let facing = theirs > mine + EPS;
    if facing && (theirs >= stack - EPS) {
        return vec![]; // facing an all-in: fold or call
    }
    let unit = if cfg.chip_unit > 0.0 {
        cfg.chip_unit
    } else {
        1.0
    };
    let mut wanted: Vec<f64> = vec![];
    if !facing {
        let donk = p == 0 && s.prev == Some(1);
        let sizes = match (&menu.donk, donk) {
            (Some(d), true) => d,
            _ => &menu.bet,
        };
        wanted.extend(sizes.iter().map(|x| x / 100.0 * pot));
    } else {
        // Raise level: 1 = raising the opening bet; deeper levels from `reraise`, the last list repeating.
        let level = s.bets as usize;
        let sizes = if level <= 1 || menu.reraise.is_empty() {
            &menu.raise
        } else {
            &menu.reraise[(level - 2).min(menu.reraise.len() - 1)]
        };
        let after_call = pot + (theirs - mine);
        wanted.extend(sizes.iter().map(|x| theirs + x / 100.0 * after_call));
    }
    // The all-in rules turn a size into the all-in only where the largest bet leaves the all-in legal.
    let caps = &cfg.caps;
    let shove_legal = caps.max_bet.is_none_or(|m| stack - theirs.max(mine) <= m + EPS)
        && caps.max_bet_total.is_none_or(|m| stack <= m + EPS);
    let near = |t: f64| shove_legal && units(stack - t) < units(cfg.allin_threshold * (pot + t - mine));
    // In whole steps; a raise that comes to no more than the call is none, or all-in where that leaves too little behind.
    let mut out: Vec<f64> = wanted
        .into_iter()
        .map(|w| ((units(w / unit) / 1e6 + 0.5).floor() * unit).max(mine + unit).min(stack))
        .map(|t| if t <= theirs + EPS && near(t) { stack } else { t })
        .filter(|&t| t > theirs + EPS)
        .collect();
    if menu.allin {
        out.push(stack);
    }
    if !caps.is_off() {
        // Raises allowed after the opening bet.
        if caps.max_raises.is_some_and(|m| s.bets > m) {
            return vec![];
        }
        // The smallest raise in whole increments, and the largest total: the limit's last whole step, then increment.
        let base = theirs.max(mine);
        let grid = caps.bet_increment.filter(|&x| x > 0.0).unwrap_or(unit);
        let floor = |x: f64, of: f64| (x / of + 1e-9).floor() * of;
        // (`min_bet` counts as the next whole step.)
        let smallest = (caps.min_bet.unwrap_or(0.0) / unit - 1e-9).ceil() * unit;
        let low = (base + s.step.max(unit).max(smallest)) / grid;
        let lo = (low - 1e-9).ceil() * grid;
        let limit = caps.max_bet.map_or(f64::INFINITY, |m| base + m).min(caps.max_bet_total.unwrap_or(f64::INFINITY));
        let hi = floor(if shove_legal { stack } else { floor(limit, unit) }, grid);
        out = out
            .into_iter()
            .filter_map(|x| match (lo > hi + EPS, shove_legal) {
                // Nothing between: all-in for less, where it is legal.
                (true, legal) => legal.then_some(stack),
                (_, true) if x >= stack - EPS => Some(stack),
                _ => Some(((x.min(limit) / grid + 0.5).floor() * grid).clamp(lo, hi)),
            })
            .collect();
    }
    // The size that is played leaves too little behind: all-in.
    for t in out.iter_mut().filter(|t| near(**t)) {
        *t = stack;
    }
    let share = cfg.allin_commit[s.cards - 3];
    if share > 0.0 && shove_legal {
        for t in out.iter_mut() {
            if units(*t - mine) >= units(share * (stack - mine)) {
                *t = stack;
            }
        }
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < EPS);
    out
}

pub fn check(cfg: &TreeConfig, rg: &RefGame) -> Result<(), Error> {
    let s = S {
        before: [0.0; 2],
        street: [0.0; 2],
        cards: cfg.board.len(),
        to_act: 0,
        bets: 0,
        step: 0.0,
        checked: false,
        prev: None,
        last: None,
    };
    act(cfg, rg, 0, s)
}

fn act(cfg: &TreeConfig, rg: &RefGame, ni: usize, s: S) -> Result<(), Error> {
    let path = &rg.paths[ni];
    let RNode::Act { player, kids, .. } = &rg.nodes[ni] else {
        return Err(err!("{path}: a decision expected"));
    };
    let (p, o) = (s.to_act, 1 - s.to_act);
    if *player != p {
        return Err(err!("{path}: player {player} acts, expected {p}"));
    }
    let facing = s.street[o] > s.street[p] + EPS;
    let want = totals(cfg, &s);
    // The last token of a child's path: `f`, `c`, `b<chips the bettor has in since the root>`.
    let mut bets: Vec<(f64, usize)> = vec![];
    let (mut fold, mut call) = (None, None);
    for &k in kids {
        let t = rg.paths[k].rsplit(':').next().unwrap();
        match t {
            "f" => fold = Some(k),
            "c" => call = Some(k),
            b => bets.push((
                b[1..].parse::<f64>().map_err(Error::from_cause).context(path)? - s.before[p],
                k,
            )),
        }
    }
    bets.sort_by(|a, b| a.0.total_cmp(&b.0));
    if fold.is_some() != facing || call.is_none() {
        return Err(err!(
            "{path}: fold offered {}, facing a bet {facing}, check/call offered {}",
            fold.is_some(),
            call.is_some()
        ));
    }
    // Paths name chips to 0.01.
    if bets.len() != want.len()
        || bets
            .iter()
            .zip(&want)
            .any(|(a, b)| (a.0 - b).abs() > 0.0051)
    {
        return Err(err!(
            "{path}: bets offered {:?}, the documented rules give {want:?}",
            bets.iter().map(|b| b.0).collect::<Vec<_>>()
        ));
    }
    if let Some(k) = fold {
        let inv = [s.before[0] + s.street[0], s.before[1] + s.street[1]];
        match &rg.nodes[k] {
            RNode::Fold {
                folder,
                pot,
                inv: i,
            } if *folder == p && *pot == cfg.pot && close(i, &inv) => {}
            _ => {
                return Err(err!(
                    "{path}:f: not the fold of player {p} with {inv:?} in"
                ))
            }
        }
    }
    let k = call.unwrap();
    if !facing && !s.checked && p == 0 {
        let mut n = s.clone();
        n.checked = true;
        n.to_act = o;
        act(cfg, rg, k, n)?;
    } else {
        let mut n = s.clone();
        n.street[p] = n.street[p].max(n.street[o]);
        street_end(cfg, rg, k, n)?;
    }
    for ((_, k), &t) in bets.iter().zip(&want) {
        let mut n = s.clone();
        n.street[p] = t;
        n.bets += 1;
        n.step = t - s.street[o];
        n.last = Some(p);
        n.to_act = o;
        act(cfg, rg, *k, n)?;
    }
    Ok(())
}

fn close(a: &[f64; 2], b: &[f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

fn street_end(cfg: &TreeConfig, rg: &RefGame, ni: usize, s: S) -> Result<(), Error> {
    let inv = [s.before[0] + s.street[0], s.before[1] + s.street[1]];
    let path = &rg.paths[ni];
    if s.cards == 5 {
        return match &rg.nodes[ni] {
            RNode::Show { pot, inv: i } if *pot == cfg.pot && close(i, &inv) => Ok(()),
            _ => Err(err!("{path}: not the showdown with {inv:?} in")),
        };
    }
    let RNode::Chance { cards } = &rg.nodes[ni] else {
        return Err(err!("{path}: a deal expected"));
    };
    if cards.len() != 52 - s.cards {
        return Err(err!(
            "{path}: {} cards dealt of {}",
            cards.len(),
            52 - s.cards
        ));
    }
    let done = inv[0] >= cfg.eff_stack - EPS;
    for &(_, k) in cards {
        let n = S {
            before: inv,
            street: [0.0; 2],
            cards: s.cards + 1,
            to_act: 0,
            bets: 0,
            step: 0.0,
            checked: false,
            prev: s.last,
            last: None,
        };
        if done {
            street_end(cfg, rg, k, n)?;
        } else {
            act(cfg, rg, k, n)?;
        }
    }
    Ok(())
}
