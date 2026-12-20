//! EV, EQ and EQR of the hand classes of a preflop decision (GTO Wizard's numbers; the postflop
//! counterpart is theta-postflop's `eqr`).
//!
//! - **EQ**: a hand class's all-in equity before the flop against the ranges of every other player
//!   still in the hand at the decision (each weighted by how often he arrives there with each class,
//!   card removal included): the exact two-way table ([`crate::preflop`]) heads-up, the three-way
//!   table ([`crate::preflop3`]) with two opponents; not computed with three or more opponents.
//! - **EV as a share of the pot**: under chip EV the EV of folding is the stack behind, so a class's
//!   EV against folding (the solver's EV of each action minus that of the first action, a fold) mixed
//!   by its strategy is its expected final stack minus the stack behind: its share of the pot minus
//!   what it still puts in, GTO Wizard's EV.
//! - **EQR** = pot-share EV / (EQ x pot), the pot being every chip in the middle at the decision
//!   (blinds, antes, bets). Not defined where EQ is 0 or the class does not reach the decision, nor
//!   under a tournament model (the EVs are prize money, which has no pot share) or at a decision
//!   without a fold (no EV of folding to measure from).
//!
//! Range values average the classes with weights reach x matchups (how many ways the class is dealt
//! against the opponents' ranges), as the postflop ones do.

use crate::betting::{BettingState, Compat, HandSetup};
use crate::hands::NUM_CLASSES;
use crate::preflop;
use crate::preflop3;
use crate::range::Range;

/// EQ (and EQR where defined) of the acting player's classes at one decision.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeEq {
    /// The other players still in the hand (seats).
    pub opponents: Vec<usize>,
    /// Chips in the middle at the decision.
    pub pot: f64,
    /// Per class: EQ against the opponents' ranges (`None`: cannot be dealt against them).
    pub eq: Vec<Option<f64>>,
    /// Per class: the matchup weight (ways to deal the class against the ranges, weighted by them).
    pub weight: Vec<f64>,
    /// Per class: EV as a share of the pot, in chips (chip EV and a fold first only).
    pub ev_share: Option<Vec<Option<f64>>>,
    /// Per class: EQR (where `ev_share` is known).
    pub eqr: Option<Vec<Option<f64>>>,
    /// Over the acting player's range (weights reach x matchups).
    pub range_eq: Option<f64>,
    pub range_ev_share: Option<f64>,
    pub range_eqr: Option<f64>,
    /// Why EQ or EQR is missing, when it is.
    pub note: Option<String>,
}

/// The chips after the actions of a path.
fn state_at(setup: &HandSetup, path: &[crate::betting::Action]) -> BettingState {
    let mut state = BettingState::new(setup);
    for action in path {
        while action.street > state.street {
            state = state.next_street();
        }
        state = state.apply(*action);
    }
    state
}

fn as_range(r: &[f64]) -> Range {
    let mut out = [0f32; NUM_CLASSES];
    for (o, &x) in out.iter_mut().zip(r) {
        *o = x as f32;
    }
    out
}

/// Each class's (EQ, matchup weight) against one range (exact two-way table).
fn against_one(villain: &Range, compat: Compat) -> Vec<(Option<f64>, f64)> {
    (0..NUM_CLASSES)
        .map(|h| {
            let (mut num, mut den) = (0.0, 0.0);
            for (v, &w) in villain.iter().enumerate() {
                if w != 0.0 {
                    let m = preflop::matchup(h, v, compat);
                    num += w as f64 * (m.win + 0.5 * m.tie);
                    den += w as f64 * m.frequency();
                }
            }
            ((den > 0.0).then(|| num / den), den)
        })
        .collect()
}

/// The same against two ranges at once (exact three-way table): the first player's share of each
/// outcome, as `rangetools::class_equity` adds them up.
fn against_two(a: &Range, b: &Range, compat: Compat) -> Result<Vec<(Option<f64>, f64)>, String> {
    let table = preflop3::table(compat)?;
    let first: Vec<usize> = (0..NUM_CLASSES).filter(|&y| a[y] > 0.0).collect();
    let second: Vec<usize> = (0..NUM_CLASSES).filter(|&z| b[z] > 0.0).collect();
    Ok((0..NUM_CLASSES)
        .map(|h| {
            let mut out = [0.0f64; 13];
            for &y in &first {
                for &z in &second {
                    table.add_results(h, y, z, &mut out, (a[y] * b[z]) as f64);
                }
            }
            let den: f64 = out.iter().sum();
            let num: f64 = out.iter().zip(crate::rangetools::FIRST_SHARE_3.iter()).map(|(o, &s)| o * s as f64).sum();
            ((den > 0.0).then(|| num / den), den)
        })
        .collect())
}

/// EQ / EQR at the decision reached by `path` where `actor` acts. `reach(seat)`: that seat's reach
/// per class at the decision; `strategy[a][class]`; `ev_vs_first[a][class]`: each action's EV
/// minus the first action's, in chips (`None` when the solver has none); `first_is_fold`; `chip_ev`:
/// the hand is valued in chips.
#[allow(clippy::too_many_arguments)]
pub fn node_eq(
    setup: &HandSetup,
    path: &[crate::betting::Action],
    actor: usize,
    reach: &dyn Fn(usize) -> Result<Vec<f64>, String>,
    strategy: &[Vec<f64>],
    ev_vs_first: Option<&[Vec<f64>]>,
    first_is_fold: bool,
    chip_ev: bool,
) -> Result<NodeEq, String> {
    let state = state_at(setup, path);
    let n = setup.players();
    let pot = (0..n).map(|p| (setup.stacks[p] - state.stacks[p]) as f64).sum::<f64>() / 100.0;
    let opponents: Vec<usize> = (0..n).filter(|&p| p != actor && !state.is_folded(p)).collect();
    let mine = reach(actor)?;
    let mut out = NodeEq {
        opponents: opponents.clone(),
        pot,
        eq: vec![None; NUM_CLASSES],
        weight: vec![0.0; NUM_CLASSES],
        ev_share: None,
        eqr: None,
        range_eq: None,
        range_ev_share: None,
        range_eqr: None,
        note: None,
    };
    let per_class = match opponents.len() {
        1 => against_one(&as_range(&reach(opponents[0])?), setup.compat),
        2 => match against_two(&as_range(&reach(opponents[0])?), &as_range(&reach(opponents[1])?), setup.compat) {
            Ok(x) => x,
            Err(e) => {
                out.note = Some(format!("EQ against two players needs the three-way table: {e}"));
                return Ok(out);
            }
        },
        0 => {
            out.note = Some("nobody else is in the hand here".into());
            return Ok(out);
        }
        k => {
            out.note = Some(format!("EQ is computed against one or two other players; {k} are still in the hand here"));
            return Ok(out);
        }
    };
    for (h, (eq, w)) in per_class.into_iter().enumerate() {
        out.eq[h] = eq;
        out.weight[h] = w;
    }
    let mean = |v: &dyn Fn(usize) -> Option<f64>| -> Option<f64> {
        let (mut s, mut d) = (0.0, 0.0);
        for h in 0..NUM_CLASSES {
            let w = mine[h] * out.weight[h];
            if let (true, Some(x)) = (w > 0.0, v(h)) {
                if x.is_finite() {
                    s += w * x;
                    d += w;
                }
            }
        }
        (d > 0.0).then(|| s / d)
    };
    out.range_eq = mean(&|h| out.eq[h]);
    let why_not = if !chip_ev {
        Some("EQR needs chip EV: under a tournament model the EVs are prize money, which has no share of the pot")
    } else if !first_is_fold {
        Some("EQR is measured from the EV of folding: this decision has no fold")
    } else if ev_vs_first.is_none() {
        Some("the solver has no EVs at this decision")
    } else {
        None
    };
    if let Some(why) = why_not {
        out.note = Some(why.into());
        return Ok(out);
    }
    let evs = ev_vs_first.unwrap();
    let share: Vec<Option<f64>> = (0..NUM_CLASSES)
        .map(|h| {
            if !(mine[h] > 0.0) {
                return None;
            }
            let mut v = 0.0;
            for (a, row) in strategy.iter().enumerate() {
                let s = row[h];
                if s > 0.0 {
                    let e = evs.get(a).map_or(f64::NAN, |r| r[h]);
                    if !e.is_finite() {
                        return None;
                    }
                    v += s * e;
                }
            }
            Some(v)
        })
        .collect();
    let eqr: Vec<Option<f64>> = (0..NUM_CLASSES)
        .map(|h| match (share[h], out.eq[h]) {
            (Some(v), Some(q)) if q > 0.0 && pot > 0.0 => Some(v / (q * pot)),
            _ => None,
        })
        .collect();
    // The range: pot-share EV over (EQ x pot), both over the classes that have both.
    let both = |h: usize| share[h].is_some() && out.eq[h].is_some();
    let ev_r = mean(&|h| if both(h) { share[h] } else { None });
    let eq_r = mean(&|h| if both(h) { out.eq[h] } else { None });
    out.range_ev_share = mean(&|h| share[h]);
    out.range_eqr = match (ev_r, eq_r) {
        (Some(v), Some(q)) if q > 0.0 && pot > 0.0 => Some(v / (q * pot)),
        _ => None,
    };
    out.ev_share = Some(share);
    out.eqr = Some(eqr);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;
    use crate::range::parse_range;

    #[test]
    fn heads_up_eq_is_the_two_way_table() {
        let villain = parse_range("AA-TT,AK,AQs", Compat::Hrc).unwrap();
        let mine = against_one(&villain, Compat::Hrc);
        let table = preflop::class_equities(&villain, Compat::Hrc);
        for h in 0..NUM_CLASSES {
            match (mine[h].0, table[h]) {
                (Some(a), Some(b)) => assert!((a - b).abs() < 1e-12, "{h}: {a} {b}"),
                (a, b) => assert_eq!(a, b),
            }
        }
        // Card removal: AA is dealt less often against a range full of aces than KK is.
        let (aa, kk) = (class_index("AA").unwrap(), class_index("KK").unwrap());
        assert!(mine[aa].1 < mine[kk].1, "{} {}", mine[aa].1, mine[kk].1);
    }

    #[test]
    fn three_way_eq_is_the_three_way_table() {
        let (a, b) = (parse_range("22+,A2s+,KTs+,ATo+", Compat::Hrc).unwrap(), parse_range("TT+,AQ+", Compat::Hrc).unwrap());
        let Ok(mine) = against_two(&a, &b, Compat::Hrc) else { return }; // no three-way table in this build
        for name in ["AA", "72o", "T9s", "AKo"] {
            let h = class_index(name).unwrap();
            let want = crate::rangetools::class_equity(h, &a, Some(&b), Compat::Hrc).unwrap().unwrap();
            assert!((mine[h].0.unwrap() - want).abs() < 1e-9, "{name}: {:?} {want}", mine[h].0);
        }
    }
}
