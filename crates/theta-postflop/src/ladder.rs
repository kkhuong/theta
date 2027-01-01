//! The lock of one exploit-ladder step (`postflop_ladder`, theta-study's `spots::ladder`): a decision's solved strategy
//! with a leak put in, after the node-locking method of the owner's coaching notes (poker-coach/tools/NODELOCK.md, GTO
//! Wizard's nodelocking as coaches teach it):
//!
//! - the **whole node** is locked: every hand the leak does not move keeps its solved mix, so the rest of the range
//!   cannot make up for the leak;
//! - the leak is a **composition**, not only a frequency: `points` of the player's range (by reach) move from one kind
//!   of action to another, in an order that says which hands leak first (an over-folder folds his worst calls first:
//!   lowest call EV over the fold);
//! - each step is measured in points of the whole range (+5 = 5 % of the range that reaches the decision).
//!
//! Pure maths on strategy rows (actions x combos); the service locks and solves.

use theta_runtime::error::Error;
use theta_runtime::err;

/// What an action is, for the leaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Fold,
    /// A check or a call.
    Passive,
    /// A bet, raise or all-in.
    Aggressive,
}

/// The leaks a ladder can put in.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Leak {
    /// Calls become folds, the lowest call EV (over the fold) first.
    Overfold,
    /// Folds become calls, the highest call EV (over the fold) first.
    Overcall,
    /// Bets and raises with the least equity become checks (or folds facing a bet): fewer bluffs.
    Underbluff,
    /// Bets and raises become checks or calls, the smallest EV gain of the bet first ("never raises" at 100 points).
    Passive,
}

impl Leak {
    pub const ALL: [Leak; 4] = [Leak::Overfold, Leak::Overcall, Leak::Underbluff, Leak::Passive];

    pub fn name(self) -> &'static str {
        match self {
            Leak::Overfold => "overfold",
            Leak::Overcall => "overcall",
            Leak::Underbluff => "underbluff",
            Leak::Passive => "passive",
        }
    }

    pub fn parse(s: &str) -> Result<Leak, Error> {
        let k = s.trim().to_ascii_lowercase().replace(['-', '_', ' '], "");
        Ok(match k.as_str() {
            "overfold" | "overfolds" => Leak::Overfold,
            "overcall" | "overcalls" | "underfold" => Leak::Overcall,
            "underbluff" | "underbluffs" => Leak::Underbluff,
            "passive" | "neverraises" | "underraise" | "underbet" => Leak::Passive,
            _ => return Err(err!("leak \"{s}\": overfold, overcall, underbluff or passive")),
        })
    }

    /// The actions the leak takes hands from, and the one it gives them to.
    pub fn moves(self, kinds: &[Kind]) -> Result<(Vec<usize>, usize), Error> {
        let of = |k: Kind| -> Vec<usize> { (0..kinds.len()).filter(|&i| kinds[i] == k).collect() };
        let (fold, passive, aggressive) = (of(Kind::Fold), of(Kind::Passive), of(Kind::Aggressive));
        let need = |v: &[usize], what: &str| -> Result<usize, Error> {
            v.first().copied().ok_or_else(|| err!("{}: this decision has no {what}", self.name()))
        };
        match self {
            Leak::Overfold => {
                need(&passive, "call")?;
                Ok((passive, need(&fold, "fold (the player is not facing a bet)")?))
            }
            Leak::Overcall => Ok((vec![need(&fold, "fold (the player is not facing a bet)")?], need(&passive, "call")?)),
            Leak::Underbluff => {
                need(&aggressive, "bet or raise")?;
                // A check where there is one; facing a bet, a bluff given up is a fold.
                let to = if fold.is_empty() { need(&passive, "check")? } else { fold[0] };
                Ok((aggressive, to))
            }
            Leak::Passive => {
                need(&aggressive, "bet or raise")?;
                Ok((aggressive, need(&passive, "check or call")?))
            }
        }
    }
}

/// A step's new rows and what moved.
#[derive(Clone, Debug)]
pub struct Step {
    /// actions x combos, every row of the node (the whole node is locked).
    pub rows: Vec<Vec<f64>>,
    /// Points of the range moved (`points`, or less when the range had less to move).
    pub applied: f64,
    /// Points the range had in the actions the leak takes from, before.
    pub available: f64,
}

/// `strat`: actions x combos (the solved strategy); `weight`: each combo's reach at the decision; `key`: the order
/// in which hands leak (lowest first; a NaN or a combo without weight never moves); `points`: 0..=100 of the range.
/// Every combo that does not move keeps its row exactly; a combo that moves gives the same share of each `from`
/// action to `to`; at most one combo moves in part (the last one reached).
pub fn step(strat: &[Vec<f64>], weight: &[f64], key: &[f64], from: &[usize], to: usize, points: f64) -> Result<Step, Error> {
    let n = weight.len();
    if strat.iter().any(|r| r.len() != n) || key.len() != n {
        return Err("ladder: rows, weights and keys differ in length".into());
    }
    if !(0.0..=100.0).contains(&points) || !points.is_finite() {
        return Err(err!("ladder: a step is 0 to 100 points, not {points}"));
    }
    if from.contains(&to) || from.iter().chain([&to]).any(|&a| a >= strat.len()) {
        return Err("ladder: bad actions".into());
    }
    let w = |i: usize| if weight[i].is_finite() && weight[i] > 0.0 { weight[i] } else { 0.0 };
    let total: f64 = (0..n).map(w).sum();
    if !(total > 0.0) {
        return Err("ladder: no hand reaches this decision".into());
    }
    let share = |i: usize| -> f64 { from.iter().map(|&a| strat[a][i].max(0.0)).sum::<f64>().min(1.0) };
    let available: f64 = (0..n).map(|i| w(i) * share(i)).sum::<f64>() / total * 100.0;
    let mut order: Vec<usize> = (0..n).filter(|&i| w(i) > 0.0 && key[i].is_finite() && share(i) > 0.0).collect();
    order.sort_by(|&x, &y| key[x].total_cmp(&key[y]).then(x.cmp(&y)));
    let mut rows: Vec<Vec<f64>> = strat.to_vec();
    let mut left = points / 100.0 * total;
    for i in order {
        if left <= 0.0 {
            break;
        }
        let have = w(i) * share(i);
        let f = (left / have).min(1.0);
        let mut moved = 0.0;
        for &a in from {
            let m = rows[a][i].max(0.0) * f;
            rows[a][i] -= m;
            moved += m;
        }
        rows[to][i] += moved;
        left -= have * f;
    }
    let applied = points - left.max(0.0) / total * 100.0;
    Ok(Step { rows, applied: applied.clamp(0.0, points), available })
}

#[cfg(test)]
mod tests {
    use super::*;

    // 4 combos facing a bet: fold, call, raise.
    fn spot() -> (Vec<Vec<f64>>, Vec<f64>) {
        let strat = vec![
            vec![0.0, 0.2, 0.5, 1.0], // fold
            vec![0.8, 0.8, 0.5, 0.0], // call
            vec![0.2, 0.0, 0.0, 0.0], // raise
        ];
        (strat, vec![1.0, 1.0, 2.0, 1.0])
    }

    #[test]
    fn overfold_moves_the_worst_calls_first_and_keeps_the_rest() {
        let (strat, w) = spot();
        let kinds = [Kind::Fold, Kind::Passive, Kind::Aggressive];
        let (from, to) = Leak::Overfold.moves(&kinds).unwrap();
        assert_eq!((from.clone(), to), (vec![1], 0));
        // Call EV over the fold: combo 2 worst, then 1, then 0.
        let key = [3.0, 2.0, 1.0, 0.0];
        // Range weight 5; 10 points = 0.5 combos: half of combo 2's call (2 x 0.5 = 1 combo calling).
        let s = step(&strat, &w, &key, &from, to, 10.0).unwrap();
        assert!((s.applied - 10.0).abs() < 1e-12);
        assert!((s.rows[1][2] - 0.25).abs() < 1e-12 && (s.rows[0][2] - 0.75).abs() < 1e-12);
        for i in [0, 1, 3] {
            for a in 0..3 {
                assert_eq!(s.rows[a][i], strat[a][i], "combo {i} action {a} must stay as solved");
            }
        }
        // Every row still sums to 1.
        for i in 0..4 {
            assert!(((0..3).map(|a| s.rows[a][i]).sum::<f64>() - 1.0).abs() < 1e-12);
        }
        // The call frequency fell by exactly the points.
        let freq = |rows: &[Vec<f64>], a: usize| (0..4).map(|i| w[i] * rows[a][i]).sum::<f64>() / 5.0 * 100.0;
        assert!((freq(&strat, 1) - freq(&s.rows, 1) - 10.0).abs() < 1e-9);
        // The raise is untouched (composition: only calls fold).
        assert_eq!(s.rows[2], strat[2]);
    }

    #[test]
    fn a_step_larger_than_the_range_has_is_capped() {
        let (strat, w) = spot();
        let s = step(&strat, &w, &[0.0, 1.0, 2.0, 3.0], &[1], 0, 90.0).unwrap();
        // Calls: 0.8 + 0.8 + 1.0 = 2.6 combos of 5 = 52 points.
        assert!((s.available - 52.0).abs() < 1e-9 && (s.applied - 52.0).abs() < 1e-9);
        assert!(s.rows[1].iter().all(|&x| x.abs() < 1e-12));
    }

    #[test]
    fn leaks_need_their_actions() {
        let check_bet = [Kind::Passive, Kind::Aggressive];
        assert!(Leak::Overfold.moves(&check_bet).is_err());
        assert_eq!(Leak::Underbluff.moves(&check_bet).unwrap(), (vec![1], 0));
        let facing = [Kind::Fold, Kind::Passive, Kind::Aggressive, Kind::Aggressive];
        assert_eq!(Leak::Underbluff.moves(&facing).unwrap(), (vec![2, 3], 0));
        assert_eq!(Leak::Passive.moves(&facing).unwrap(), (vec![2, 3], 1));
        assert_eq!(Leak::Overcall.moves(&facing).unwrap(), (vec![0], 1));
        assert_eq!(Leak::parse("never raises").unwrap(), Leak::Passive);
        assert!(Leak::parse("tilt").is_err());
    }

    #[test]
    fn zero_points_is_theory() {
        let (strat, w) = spot();
        let s = step(&strat, &w, &[0.0; 4], &[1], 0, 0.0).unwrap();
        assert_eq!(s.rows, strat);
        assert_eq!(s.applied, 0.0);
    }
}
