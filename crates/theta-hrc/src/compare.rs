//! What an opened `.theta` hand is worth here against what its file says: the players' starting values and the values where the hand ends. A file holds them
//! as its solve had them, and they stay; a Theta that would value the hand otherwise (a setting lost on the way, a model computed otherwise since) says so
//! with both numbers. The ends show what the starting values cannot: with chip EV those are the stacks, whatever the rake.

use theta_preflop::mc::{End, McSolver};
use theta_preflop::positions::seat_names;
use theta_preflop::nash::EquityModel;
use theta_runtime::error::Error;

/// Of the largest value beside it. (The file's ends are in single precision, about 6e-8.)
const SAME: f64 = 1e-6;

fn differ(a: f64, b: f64, scale: f64) -> bool {
    !((a - b).abs() <= SAME * scale.max(f64::MIN_POSITIVE))
}

/// A value as answers show it: in the user's chips with chip EV, else in the unit of the prizes.
fn shown(solver: &McSolver, v: f64) -> f64 {
    match solver.valuation.model {
        EquityModel::ChipEv { .. } => solver.setup.grain.value(v),
        _ => v,
    }
}

const WHY: &str = "The strategies were solved with the file's values, which stay; to solve with this Theta's, solve the hand again.";

pub(crate) fn starts(solver: &McSolver, said: &[f64]) -> Result<Option<String>, Error> {
    let here = solver.start_equity()?;
    let scale = here.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let far = |(a, b): (&f64, &f64)| differ(*a, *b, scale);
    if said.len() == here.len() && !said.iter().zip(&here).any(far) {
        return Ok(None);
    }
    let seats = seat_names(solver.setup.players(), solver.setup.skip_sb);
    let one = |(i, b): (usize, &f64)| format!("{} {} in the file, {} here", seats[i], said.get(i).map_or("nothing".into(), |a| shown(solver, *a).to_string()), shown(solver, *b));
    let list: Vec<String> = here.iter().enumerate().filter(|(i, b)| said.get(*i).is_none_or(|a| differ(*a, **b, scale))).map(one).collect();
    Ok(Some(format!("This Theta values the players' stacks before the hand otherwise than the file: {}. {WHY}", list.join("; "))))
}

/// The ends met so far that are worth something else here, and the one that differs most.
#[derive(Default)]
pub(crate) struct Ends {
    all: usize,
    other: usize,
    /// How far, the path, the player, the file's value, the one here.
    most: Option<(f64, String, usize, f64, f64)>,
}

impl Ends {
    /// `end` as this Theta built it, before it takes the file's `values`.
    pub fn see(&mut self, path: &str, end: &End, values: &[f64]) {
        self.all += 1;
        let mut met = false;
        for (o, said) in values.chunks_exact(values.len().checked_div(end.outcome_count()).unwrap_or(0).max(1)).enumerate().take(end.outcome_count()) {
            let here = end.equity(o);
            let scale = here.iter().chain(said).fold(0.0f64, |m, v| m.max(v.abs()));
            for (p, (&a, &b)) in said.iter().zip(here).enumerate().filter(|(_, (a, b))| differ(**a, **b, scale)) {
                met = true;
                if self.most.as_ref().is_none_or(|m| (a - b).abs() > m.0) {
                    self.most = Some(((a - b).abs(), path.to_string(), p, a, b));
                }
            }
        }
        self.other += usize::from(met);
    }

    pub fn told(self, solver: &McSolver) -> Option<String> {
        let (_, path, player, said, here) = self.most?;
        let seats = seat_names(solver.setup.players(), solver.setup.skip_sb);
        Some(format!(
            "This Theta values {} of the hand's {} ends otherwise than the file; most after {path}: {} {} in the file, {} here. {WHY}",
            self.other, self.all, seats[player], shown(solver, said), shown(solver, here)
        ))
    }
}
