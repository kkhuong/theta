//! How good the answers from an open 2-way spot are (`theta_runtime::quality`). Every operation that shows one gets it here ([`add`]), after it has
//! answered: the solve's own, or at a decision what can still be won from there on, which the whole hand's number does not say
//! (docs/design/answer_quality_2027-01.md).

use super::from_here::{exactness, of_one_solve, past_the_flop, HARDLY_WORKED_ON};
use super::*;
use theta_preflop::rare::Mark;
use theta_runtime::error::Error;
use theta_runtime::quality::{
    pct, Gain, GainOf, Help, Known, Limit, Measured, NotGood, Problem, Quality, ToDo,
};

/// What an operation's answer shows of its spot.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Hand,
    /// The decision its answer's `path` names.
    Decision,
}

/// Every operation that answers with strategies or EVs of an open spot.
const SHOWN: [(&str, Shows); 16] = [
    ("postflop_solve", Shows::Hand),
    ("postflop_load", Shows::Hand),
    ("postflop_resolve", Shows::Hand),
    ("postflop_incentives", Shows::Hand),
    ("postflop_trust", Shows::Hand),
    ("postflop_play_as_model", Shows::Hand),
    ("postflop_turn_cards", Shows::Hand),
    ("postflop_auto_sizing", Shows::Hand),
    ("postflop_lock", Shows::Decision),
    ("postflop_node", Shows::Decision),
    ("postflop_accuracy_at", Shows::Decision),
    ("postflop_study", Shows::Decision),
    ("postflop_quiz", Shows::Decision),
    ("postflop_why", Shows::Decision),
    ("postflop_exploit", Shows::Decision),
    ("postflop_solve_on", Shows::Decision),
];

/// Where an answer, or else its call, says which spot it is of.
#[derive(Deserialize, Default)]
struct Place {
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    file: Option<String>,
    #[serde(default)]
    path: Option<String>,
}

/// Puts `quality` into the answer of operation `name`, if it shows an open spot and has none yet.
pub fn add(name: &str, args: &Value, out: &mut Output) {
    let Some((_, shows)) = SHOWN.iter().find(|(op, _)| *op == name) else {
        return;
    };
    if Quality::said_by(&out.json).is_some() {
        return;
    }
    let of = |v: &Value| Place::deserialize(v).unwrap_or_default();
    let (said, asked) = (of(&out.json), of(args));
    let Ok((_, spot)) = spot_for(&said.handle.or(asked.handle), &asked.file) else {
        return;
    };
    let mut spot = spot.lock().unwrap();
    let here = said.path.filter(|_| *shows == Shows::Decision);
    let quality = match here {
        Some(path) => at(&mut spot, &path),
        None => of_hand(&spot),
    };
    quality.put(&mut out.json, &mut out.text);
}

/// At the decision `path` of an open spot: what stands beside every answer about it, and says which losses there are about equal ([`Quality::too_close`]).
pub fn at_decision(handle: &str, path: &str) -> Result<Quality, Error> {
    Ok(at(&mut get(handle)?.lock().unwrap(), path))
}

fn measured(spot: &Spot, gain: Known, pot_value: f64) -> Measured {
    let not_good = spot
        .kept
        .model
        .iter()
        .map(|m| NotGood::model(&m.name))
        .collect();
    Measured {
        pot_value: Some(pot_value),
        not_good,
        ..gain.into()
    }
}

/// Strategies that are not those of the spot as it stands: nothing that was measured holds.
fn stale(why: &str) -> Quality {
    let not_good = vec![NotGood::new(Problem::Stale, "solve it again")];
    Quality::of(Measured {
        not_good,
        ..Known::NotMeasured(format!(
            "the strategies are not those of the spot as it stands: {why}"
        ))
        .into()
    })
}

/// What a solve of the spot is held against.
pub(super) fn limit_of(spot: &Spot) -> Limit {
    Limit::of_a_board(crate::mode::board_cards(&spot.board))
}

/// Of the whole hand as it was solved.
pub(super) fn of_hand(spot: &Spot) -> Quality {
    if let Some(why) = &spot.kept.stale {
        return stale(why);
    }
    let limit = limit_of(spot);
    let gain = match spot.sides().worst_gain {
        _ if spot.kept.iterations == 0 => Known::NotMeasured(NotGood::NOT_SOLVED.into()),
        _ if spot.fast && spot.engine.may_edit_locks().is_err() => Known::NotMeasured("the nodelocks are PioSolver's: what a player could still win counts what the locked hands could".into()),
        Some(worst) => Known::Gain(Gain::new(GainOf::Hand, limit, worst.gain_pct)),
        None => Known::NotMeasured("nobody has measured how much a player could still win".into()),
    };
    Quality::of(Measured {
        to_do: Some(ToDo::solve_on_to(limit.good())),
        ..measured(spot, gain, spot.scale)
    })
}

/// Of a decision; of the whole hand at its first one, and where the line leads to none.
pub(super) fn at(spot: &mut Spot, path: &str) -> Quality {
    if path == "r:0"
        || spot.kept.iterations == 0
        || spot.kept.stale.is_some()
        || !matches!(spot.node(path), Ok(NodeKind::Decision { .. }))
    {
        return of_hand(spot);
    }
    let here = of_one_solve(spot).and_then(|()| exactness(spot, path));
    spot.engine.release_pool();
    let later = past_the_flop(spot, path);
    let limit = if later {
        Limit::TurnOrRiver
    } else {
        Limit::Flop
    };
    let mut m = match &here {
        Ok(here) => measured(
            spot,
            Known::Gain(Gain::new(GainOf::Decision, limit, here.largest_pct())),
            here.pot_value,
        ),
        Err(why) => measured(spot, Known::NotMeasured(why.to_string()), spot.scale),
    };
    m.not_good
        .extend(here.ok().and_then(|h| h.mark).map(|mark| {
            let what = match mark {
                Mark::NotSolvedYet => Problem::Decision,
                Mark::RareLine => Problem::RareLine,
            };
            NotGood {
                line: Some(path.into()),
                ..NotGood::new(what, mark.says(HARDLY_WORKED_ON))
            }
        }));
    let accuracy = from_here::DEFAULT_ACCURACY_PCT;
    m.to_do = Some(match later {
        true => ToDo {
            what: Help::SolveSpot,
            text: format!(
                "Solve on from this decision, to {} of the pot here",
                pct(accuracy)
            ),
            accuracy: Some(accuracy),
            iterations: None,
        },
        // (A decision on the flop is nearly the whole hand.)
        false => ToDo::solve_on_to(limit.good()),
    });
    Quality::of(m)
}
