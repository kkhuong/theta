//! A bet or a raise that the solve hardly ever makes, nodelocked up to a frequency: the answer says how little there is to go by. Which hands
//! make it, and the EV against it, then depend on how the solve happened to end, and no rule is known that mends it (folds have one:
//! `call_value`).

use super::action::{Action, Kind, Taken};
use super::call_value::{nodelocked_by_a_file, CallValue};
use super::lock::played_by_the_solve;
use super::{NodeKind, Spot};
use theta_runtime::error::Error;

/// A bet or raise made less often than this in the solve, a share of the time (0.03: 3 % of the time).
///
/// Measured on 60 rivers and 12 turns, each solved twice, by DCFR and DCFR+ (results/lock_frequency_2027-01-01): a size locked up to half the
/// time, where the two solves' EVs are then over 1 % of the pot apart.
///
/// | In the solve he bets it | Nodelocks | Apart | Worst, % of the pot |
/// |-------------------------|-----------|-------|---------------------|
/// | 3 to 40 % of the time   | 33        | 4     | 3.9                 |
/// | under 3 %               | 31        | 9     | 12.3                |
const HARDLY_MADE: f64 = 0.03;

/// Less than this is no change of a frequency: half a point.
const SAME_FREQUENCY: f64 = 0.005;

/// A bet or raise of the solve that a nodelock raises from nearly nothing.
#[derive(Clone, Debug)]
pub(super) struct RarelyPlayed {
    action: Action,
    /// How often the solve makes it, a share of the time.
    in_the_solve: f64,
}

impl RarelyPlayed {
    /// The rarest one of a decision's actions, as the solve takes them, that a nodelock asks more of. `asked`: per action its share of the
    /// range, None where the nodelock asks for none.
    pub(super) fn of(solved: &[Taken], asked: &[Option<f64>]) -> Option<RarelyPlayed> {
        solved
            .iter()
            .zip(asked)
            .filter(|(taken, _)| matches!(taken.action.action, Kind::Bet | Kind::Raise))
            .filter_map(|(taken, asked)| {
                let (asked, in_the_solve) = ((*asked)?, taken.frequency?);
                let raised = in_the_solve < HARDLY_MADE && asked > in_the_solve + SAME_FREQUENCY;
                raised.then(|| RarelyPlayed {
                    action: taken.action.clone(),
                    in_the_solve,
                })
            })
            .min_by(|x, y| x.in_the_solve.total_cmp(&y.in_the_solve))
    }

    /// Of two runouts' the rarer one.
    pub(super) fn rarer(self, other: Option<RarelyPlayed>) -> RarelyPlayed {
        other
            .filter(|other| other.in_the_solve < self.in_the_solve)
            .unwrap_or(self)
    }

    /// The one sentence, for the command line, the API and the app.
    pub(super) fn sentence(&self) -> String {
        let percent = self.in_the_solve * 100.0;
        let how_often = if percent < 0.01 {
            "less than 0.01".to_string()
        } else {
            format!("{percent:.2}")
        };
        format!(
            "{}: the solve makes this play only {how_often} % of the time, so which hands make it now, and the EV against it, depend on how the solve happened to end; better nodelock its range by hand",
            self.action.label
        )
    }
}

/// Said of any frequency set where the player could also raise, against a bet the solve hardly ever makes (`call_value::BETS_AT_LEAST`): 9 of 21 calls
/// set so took wrong hands (results/lock_folds_2027-01-01, "Open").
const FACING_A_RARE_BET: &str = "the solve makes the bet faced here less than 1 % of the time: who folds goes by what the call is worth, but which hands call and which raise, and the EVs after that, depend on how the solve happened to end; better nodelock the range by hand";

/// Said where a file's nodelock made the bet rare (`call_value::nodelocked_by_a_file`).
const NODELOCKED_BY_A_FILE: &str = "the bet faced here is nodelocked to less than 1 % of the time, and the file does not say which hands that nodelock named: all of them are taken as set; nodelock the bet again if it was only some";

/// What is to be said of frequencies that are set, over all the decisions they are set at.
#[derive(Default)]
pub(super) struct Doubts {
    rare: Option<RarelyPlayed>,
    facing_a_rare_bet: bool,
    nodelocked_by_a_file: bool,
}

impl Doubts {
    /// Of the decision `path`, where `asked` of its actions is set (per action its share; None: not set).
    pub(super) fn look_at(
        &mut self,
        spot: &mut Spot,
        path: &str,
        asked: &[Option<f64>],
    ) -> Result<(), Error> {
        let NodeKind::Decision { player, .. } = spot.node(path)? else {
            return Ok(());
        };
        if asked.iter().all(Option::is_none) {
            return Ok(());
        }
        let played = played_by_the_solve(spot, path)?.unwrap_or_default();
        if let Some(found) = RarelyPlayed::of(&played, asked) {
            self.rare = Some(found.rarer(self.rare.take()));
        }
        let actions = spot.actions(path)?;
        let could_raise = actions.iter().any(|action| action.action == Kind::Raise);
        self.facing_a_rare_bet |=
            could_raise && CallValue::at(spot, path, player, &actions)?.is_some();
        self.nodelocked_by_a_file |= nodelocked_by_a_file(spot, path)?;
        Ok(())
    }

    pub(super) fn sentences(&self) -> Vec<String> {
        let rare = self.rare.as_ref().map(RarelyPlayed::sentence);
        let facing = self
            .facing_a_rare_bet
            .then(|| FACING_A_RARE_BET.to_string());
        let file = self
            .nodelocked_by_a_file
            .then(|| NODELOCKED_BY_A_FILE.to_string());
        rare.into_iter().chain(facing).chain(file).collect()
    }
}
