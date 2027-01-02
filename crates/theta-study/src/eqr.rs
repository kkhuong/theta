//! EV, EQ and EQR of the hand classes of a preflop decision (GTO Wizard's numbers; the postflop
//! counterpart is theta-postflop's `eqr`).
//!
//! - **EQ**: a hand class's all-in equity before the flop against the ranges of every other player
//!   still in the hand at the decision (each weighted by how often he arrives there with each class,
//!   card removal included): the exact two-way table ([`theta_preflop::preflop`]) heads-up, the three-way
//!   table ([`theta_preflop::preflop3`]) with two opponents; not computed with three or more opponents.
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

use theta_runtime::error::Error;
use theta_preflop::betting::{BettingState, HandSetup};
use theta_preflop::hands::NUM_CLASSES;
use theta_preflop::preflop;
use theta_preflop::preflop3;
use theta_preflop::range::Range;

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

fn as_range(r: &[f64]) -> Range {
    let mut out = [0f32; NUM_CLASSES];
    for (o, &x) in out.iter_mut().zip(r) {
        *o = x as f32;
    }
    out
}

/// Each class's (EQ, matchup weight) against one range (exact two-way table).
fn against_one(villain: &Range) -> Equities {
    (0..NUM_CLASSES)
        .map(|h| {
            let (mut num, mut den) = (0.0, 0.0);
            for (v, &w) in villain.iter().enumerate() {
                if w != 0.0 {
                    let m = preflop::matchup(h, v);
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
fn against_two(a: &Range, b: &Range) -> Result<Equities, String> {
    let table = preflop3::table()?;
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

/// A solved decision before the flop, for [`node_eq`].
pub struct Decision<'a> {
    pub setup: &'a HandSetup,
    /// The actions before it.
    pub path: &'a [theta_preflop::betting::Action],
    pub actor: usize,
    /// A seat's reach per class.
    pub reach: &'a dyn Fn(usize) -> Result<Vec<f64>, Error>,
    /// `[action][class]`.
    pub strategy: &'a [Vec<f64>],
    /// Each action's EV minus the first action's, in chips, `[action][class]`; `None` when the solver has none.
    pub ev_vs_first: Option<&'a [Vec<f64>]>,
    pub first_is_fold: bool,
    /// The hand is valued in chips.
    pub chip_ev: bool,
}

/// The equity of each class and the weight it has.
type Equities = Vec<(Option<f64>, f64)>;

/// Why there is no equity at a decision.
enum NoEquity {
    /// It is not worked out for such a decision: said beside the rest of the answer.
    NotHere(String),
    /// A player's reach cannot be read: no answer at all.
    NoReach(Error),
}

impl Decision<'_> {
    /// The equity of every class against those still in the hand, and the weight it has there; else why there is none.
    fn equities(&self, opponents: &[usize]) -> Result<Equities, NoEquity> {
        let range = |seat: usize| (self.reach)(seat).map(|reach| as_range(&reach)).map_err(NoEquity::NoReach);
        match *opponents {
            [] => Err(NoEquity::NotHere("nobody else is in the hand here".into())),
            [one] => Ok(against_one(&range(one)?)),
            [one, two] => against_two(&range(one)?, &range(two)?).map_err(|e| NoEquity::NotHere(format!("EQ against two players needs the three-way table: {e}"))),
            _ => Err(NoEquity::NotHere(format!("EQ is computed against one or two other players; {} are still in the hand here", opponents.len()))),
        }
    }

    /// The EVs an EQR is measured from; else why there is none.
    fn evs_over_folding(&self) -> Result<&[Vec<f64>], &'static str> {
        if !self.chip_ev {
            return Err("EQR needs chip EV: under a tournament model the EVs are prize money, which has no share of the pot");
        }
        if !self.first_is_fold {
            return Err("EQR is measured from the EV of folding: this decision has no fold");
        }
        self.ev_vs_first.ok_or("the solver has no EVs at this decision")
    }

    /// What a class earns with its own mix of actions, over folding.
    fn ev_of_class(&self, evs: &[Vec<f64>], h: usize) -> Option<f64> {
        let mut v = 0.0;
        for (a, row) in self.strategy.iter().enumerate() {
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
    }
}

/// The mean of `value` over the classes that have one, by `weight`.
fn mean(weight: &[f64], value: impl Fn(usize) -> Option<f64>) -> Option<f64> {
    let values: Vec<f64> = (0..weight.len()).map(|h| value(h).unwrap_or(f64::NAN)).collect();
    crate::spots::mean(&values, weight, &(0..weight.len()).collect::<Vec<_>>())
}

/// EQ and EQR at a decision.
pub fn node_eq(at: &Decision) -> Result<NodeEq, Error> {
    let setup = at.setup;
    let state = BettingState::after(setup, at.path);
    let n = setup.players();
    let pot = (0..n).map(|p| (setup.stacks[p] - state.stacks[p]) as f64).sum::<f64>() / 100.0;
    let opponents: Vec<usize> = (0..n).filter(|&p| p != at.actor && !state.is_folded(p)).collect();
    let mine = (at.reach)(at.actor)?;
    let equities = at.equities(&opponents);
    let mut out = NodeEq {
        opponents,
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
    match equities {
        Ok(equities) => (out.eq, out.weight) = equities.into_iter().unzip(),
        Err(NoEquity::NoReach(why)) => return Err(why),
        Err(NoEquity::NotHere(why)) => {
            out.note = Some(why);
            return Ok(out);
        }
    }
    let weight: Vec<f64> = mine.iter().zip(&out.weight).map(|(m, w)| m * w).collect();
    out.range_eq = mean(&weight, |h| out.eq[h]);
    let evs = match at.evs_over_folding() {
        Ok(evs) => evs,
        Err(why) => {
            out.note = Some(why.into());
            return Ok(out);
        }
    };
    let share: Vec<Option<f64>> = (0..NUM_CLASSES).map(|h| if mine[h] > 0.0 { at.ev_of_class(evs, h) } else { None }).collect();
    // The EV over the share of the pot the equity stands for.
    let realised = |ev: Option<f64>, eq: Option<f64>| match (ev, eq) {
        (Some(v), Some(q)) if q > 0.0 && pot > 0.0 => Some(v / (q * pot)),
        _ => None,
    };
    out.eqr = Some((0..NUM_CLASSES).map(|h| realised(share[h], out.eq[h])).collect());
    // The range: over the classes that have both.
    let both = |h: usize| share[h].is_some() && out.eq[h].is_some();
    out.range_ev_share = mean(&weight, |h| share[h]);
    out.range_eqr = realised(mean(&weight, |h| share[h].filter(|_| both(h))), mean(&weight, |h| out.eq[h].filter(|_| both(h))));
    out.ev_share = Some(share);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_preflop::hands::class_index;
    use theta_preflop::range::parse_range;

    #[test]
    fn heads_up_eq_is_the_two_way_table() {
        let villain = parse_range("AA-TT,AK,AQs").unwrap();
        let mine = against_one(&villain);
        let table = preflop::class_equities(&villain);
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
        let (a, b) = (parse_range("22+,A2s+,KTs+,ATo+").unwrap(), parse_range("TT+,AQ+").unwrap());
        let Ok(mine) = against_two(&a, &b) else { return }; // no three-way table in this build
        for name in ["AA", "72o", "T9s", "AKo"] {
            let h = class_index(name).unwrap();
            let want = crate::rangetools::class_equity(h, &a, Some(&b)).unwrap().unwrap();
            assert!((mine[h].0.unwrap() - want).abs() < 1e-9, "{name}: {:?} {want}", mine[h].0);
        }
    }
}
