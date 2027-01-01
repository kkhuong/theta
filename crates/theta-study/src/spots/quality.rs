//! How good the answers from an open 2-way spot are (`theta_runtime::quality`). Every operation that shows one gets it here ([`add`]), after it has
//! answered: the solve's own, or at a decision what can still be won from there on, which the whole hand's number does not say
//! (docs/design/answer_quality_2027-01.md).

use super::from_here::{exactness, of_one_solve};
use super::*;
use theta_preflop::rare::Mark;
use theta_runtime::quality::{pct, Do, Gain, Measured, NotGood, Of, Quality, ToDo, What, GOOD_GAIN_PCT, MODEL_EV_PCT};

/// What an operation's answer shows of its spot.
#[derive(Clone, Copy, PartialEq)]
enum Shows {
    Hand,
    /// The decision its answer's `path` names.
    Decision,
}

/// Every operation that answers with strategies or EVs of an open spot.
const SHOWN: [(&str, Shows); 17] = [
    ("postflop_solve", Shows::Hand),
    ("postflop_load", Shows::Hand),
    ("postflop_resolve", Shows::Hand),
    ("postflop_incentives", Shows::Hand),
    ("postflop_trust", Shows::Hand),
    ("postflop_play_as_model", Shows::Hand),
    ("postflop_ladder", Shows::Hand),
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
    let Some((_, shows)) = SHOWN.iter().find(|(op, _)| *op == name) else { return };
    if Quality::said_by(&out.json).is_some() {
        return;
    }
    let of = |v: &Value| Place::deserialize(v).unwrap_or_default();
    let (said, asked) = (of(&out.json), of(args));
    let Ok((_, spot)) = spot_for(&said.handle.or(asked.handle), &asked.file) else { return };
    let mut spot = spot.lock().unwrap();
    let here = said.path.filter(|_| *shows == Shows::Decision);
    let quality = match here {
        Some(path) => at(&mut spot, &path),
        None => of_hand(&spot),
    };
    quality.put(&mut out.json, &mut out.text);
}

/// At the decision `path` of an open spot: what stands beside every answer about it, and says which losses there are about equal ([`Quality::too_close`]).
pub fn at_decision(handle: &str, path: &str) -> Result<Quality, String> {
    Ok(at(&mut get(handle)?.lock().unwrap(), path))
}

/// What is not good whatever was measured.
fn of_any(spot: &Spot) -> Vec<NotGood> {
    let model = spot.kept.model.as_ref().map(|m| {
        NotGood::new(What::Model, format!("the EVs against {} are good to about {} of the pot: which of many equally good strategies the model was fitted to moves them so far", m.name, pct(MODEL_EV_PCT)))
    });
    let stale = spot.kept.stale.as_ref().map(|why| NotGood::new(What::Stale, format!("the strategies are not those of the spot as it stands: {why}")));
    stale.into_iter().chain(model).collect()
}

fn measured(spot: &Spot, gain: Option<Gain>, pot_value: f64) -> Measured {
    let noise = spot.kept.model.as_ref().map(|_| MODEL_EV_PCT / 100.0 * pot_value);
    Measured { gain, pot_value: Some(pot_value), ev_noise: noise, not_good: of_any(spot), ..Measured::default() }
}

/// Of the whole hand as it was solved.
fn of_hand(spot: &Spot) -> Quality {
    // (Around a lock of Pio's commands the gains count what the locked hands could win: no measure of how good the solve is.)
    let counts = spot.kept.iterations > 0 && !(spot.fast && spot.engine.may_edit_locks().is_err());
    let largest = spot.sides().worst_gain.filter(|_| counts).map(|w| w.gain_pct);
    let target = Some(spot.kept.target.aim.accuracy).filter(|t| *t > 0.0);
    let mut m = measured(spot, largest.map(|x| Gain { target_pct: target, ..Gain::counted(Of::Hand, x) }), spot.scale);
    if spot.kept.iterations == 0 {
        m.not_good.push(NotGood::not_solved());
    }
    if let Some((_, target)) = largest.zip(target).filter(|(x, target)| x > target) {
        m.not_good.push(NotGood::new(What::Stopped, format!("it was to get to {}, and ended before", pct(target))));
    }
    m.to_do = Some(ToDo { what: Do::SolveOn, text: format!("Solve on to {} of the pot", pct(GOOD_GAIN_PCT)), accuracy: Some(GOOD_GAIN_PCT), iterations: None });
    Quality::of(m)
}

/// Of a decision; of the whole hand at its first one, and where the line leads to none.
pub(super) fn at(spot: &mut Spot, path: &str) -> Quality {
    let first = path == "r:0";
    if first || spot.kept.iterations == 0 || !matches!(spot.node(path), Ok(NodeKind::Decision { .. })) {
        return of_hand(spot);
    }
    let here = of_one_solve(spot).and_then(|()| exactness(spot, path));
    spot.engine.release_pool();
    let mut m = match &here {
        Ok(here) => measured(spot, Some(Gain::counted(Of::Decision, here.largest_pct())), here.pot_value),
        Err(why) => {
            let mut m = measured(spot, None, spot.scale);
            m.not_good.push(NotGood::new(What::Unknown, why.clone()));
            m
        }
    };
    let rare = match here.as_ref().ok().and_then(|h| h.mark) {
        None => None,
        Some(Mark::NotSolvedYet) => Some((What::Decision, "hardly any hand comes here, so the solver hardly worked on it")),
        Some(Mark::RareLine) => Some((What::RareLine, "hardly any hand comes here: solved for ranges that are no more than a guess")),
    };
    m.not_good.extend(rare.map(|(what, text)| NotGood { line: Some(path.into()), ..NotGood::new(what, text) }));
    let later_street = crate::mode::board_cards(&spot.board) > 3 || path.split(':').any(lock::is_card);
    m.to_do = Some(match later_street {
        true => ToDo { what: Do::SolveSpot, text: format!("Solve on from this decision, to {} of the pot here", pct(from_here::DEFAULT_ACCURACY_PCT)), accuracy: Some(from_here::DEFAULT_ACCURACY_PCT), iterations: None },
        // (A decision on the flop is nearly the whole hand.)
        false => ToDo { what: Do::SolveOn, text: format!("Solve the hand on to {} of the pot", pct(from_here::DEFAULT_ACCURACY_PCT)), accuracy: Some(from_here::DEFAULT_ACCURACY_PCT), iterations: None },
    });
    Quality::of(m)
}
