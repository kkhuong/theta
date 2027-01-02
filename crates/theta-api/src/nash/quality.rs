//! How good the answers before the flop are (`theta_runtime::quality`): of the whole hand and of each decision, from what the engines measured.
//!
//! The enumerated engine counts what each player could still win. A sampled hand keeps what was measured of it on new deals, and how far its decisions
//! still moved (`theta_preflop::mc::Accuracy`), in memory and in its file.

use super::*;
use theta_preflop::betting::{ActionKind, Position};
use theta_preflop::mc::settled::{
    gain_limit_bb, value_of_chips, AllSeats, Farthest, Look, ERRORS_TO_BE_SURE, MIN_DEALS,
    SETTLED_MOVE_POINTS,
};
use theta_preflop::mc::{Accuracy, Gain as Won, Learnt, McSolver};
use theta_preflop::pot::PotScales;
use theta_runtime::error::Error;
use theta_runtime::quality::{
    self, Bounds, Gain, GainOf, Help, Known, Limit, Measured, NotGood, Problem, Quality, Settled,
    Still, StillBy, StopRule,
    ToDo, Verdict,
};
use theta_study::rare_words::{self, TooLittle};
use theta_study::rarespots::lines::Mark;

/// How many times the deals or iterations so far a rough answer takes to be good, and one that is not converged (results/answer_quality_2027-01-01:
/// ten times the deals bring a hand at 2 % of the pot under 0.1 %).
const MORE_WHEN_ROUGH: u64 = 2;
const MORE_WHEN_NOT_CONVERGED: u64 = 9;

/// What the pot the hand begins with is worth, and a big blind, in the unit of the EVs as they are shown.
pub(super) struct Pot {
    value: f64,
    big_blind: f64,
    /// The hand begins before the flop: only such a one is dealt until it has settled.
    before_the_flop: bool,
}

impl Pot {
    /// `start`: the players' equities before the hand, as the engine has them; `factor`: from there to the values shown. A chip of the pot is worth what
    /// the table's chips are worth on average. `root`: the line to the first decision, for a hand that begins after the flop.
    pub(super) fn of(
        setup: &HandSetup,
        start: &[f64],
        root: &str,
        factor: f64,
    ) -> Result<Pot, Error> {
        let pot = match strip(root) {
            "" => Position::new(setup).state.pot(),
            line => theta_preflop::table::Line::new(setup)
                .follow(line)?
                .at
                .state
                .pot(),
        };
        let worth = |chips| value_of_chips(setup, start, chips) * factor;
        Ok(Pot {
            value: worth(pot),
            big_blind: worth(setup.big_blind),
            before_the_flop: strip(root).is_empty(),
        })
    }

    fn pct(&self, shown: f64) -> f64 {
        100.0 * shown / self.value
    }
}

/// A hand of the sampling engine.
pub(super) struct Sampled<'a> {
    pub setup: &'a HandSetup,
    pub accuracy: Option<&'a Accuracy>,
    pub pot: Pot,
    pub factor: f64,
    pub stopped: bool,
    /// Not one deal came by.
    pub unsolved: bool,
    /// Where nothing is measured: how it comes to be.
    pub measured_when: &'static str,
}

/// What an entry of an answer's `nodes` says of its place.
#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "type")]
    kind: Kind,
    path: String,
    /// Of a rare decision ([`theta_study::rarespots::lines`]).
    mark: Option<Mark>,
    /// Deals can be aimed at it (`rare_spots`).
    #[serde(default)]
    solvable: bool,
}

/// A decision of a sampled hand that the hand hardly ever comes to: its mark says what its numbers are worth, and how far it moved is no question.
struct Rare {
    mark: Mark,
    solvable: bool,
}

impl Rare {
    /// What helps where the hand itself is good: deals of its own, for more deals of the whole hand do not come there.
    fn to_do(&self) -> Option<ToDo> {
        (self.mark == Mark::NotSolvedYet && self.solvable).then(|| ToDo {
            what: Help::SolveSpot,
            text: "Solve this spot with deals of its own (rare_spots)".into(),
            accuracy: None,
            iterations: None,
        })
    }
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Decision,
    #[serde(other)]
    Other,
}

/// The decisions among `nodes`.
fn decisions(nodes: &mut [Value]) -> impl Iterator<Item = (Entry, &mut Value)> {
    nodes.iter_mut().filter_map(|node| {
        Some((
            Entry::deserialize(&*node)
                .ok()
                .filter(|entry| entry.kind == Kind::Decision)?,
            node,
        ))
    })
}

/// A hand in memory: a look while it is sampled, or its nodelocks changed since.
const AT_THE_END: &str =
    "The end of a run measures it: let it finish, or solve on if the hand was changed since";
/// An `.hrcz`, which has no place for the measure, or a file saved without one, read lazily.
pub(super) const WHEN_OPENED_WHOLE: &str =
    "Open the whole hand (load without lazy): it is measured then";

/// Nothing is left but that too few new hands were dealt to know the gain: solving on does not deal more of those.
fn only_new_deals_would_tell(
    moved: &Option<quality::Moved>,
    gain: &Known,
    not_good: &[NotGood],
) -> bool {
    let settled = moved.as_ref().is_some_and(|moved| moved.still);
    settled && matches!(gain, Known::NotMeasured(_)) && not_good.is_empty()
}

/// Said of a hand that had fewer hands than a solve deals that stops by itself: good is not finished.
fn fewer_hands(measured: &Accuracy) -> Option<NotGood> {
    let text = format!(
        "{} hands were dealt, and a solve that stops by itself deals at least {}",
        rounded(measured.learnt_from),
        rounded(MIN_DEALS)
    );
    (measured.learnt_from < MIN_DEALS).then(|| NotGood::new(Problem::FewerHands, text))
}

/// What of the play was not tried otherwise when the gains were measured: nobody knows what it could still win.
fn what_the_gains_leave_out(measured: &Accuracy) -> impl Iterator<Item = NotGood> {
    let parts = [
        (
            measured.plays_on,
            Problem::LaterStreets,
            "how well the play after the flop is solved is not measured",
        ),
        (
            measured.holds_a_frequency,
            Problem::Unknown,
            "a decision is locked to a frequency: what its player could still win is not measured",
        ),
    ];
    let left_out = parts.into_iter().filter(|(is_so, ..)| *is_so);
    left_out.map(|(_, problem, text)| NotGood::new(problem, text))
}

/// What all seats together could still win, by what was measured, and the most that one could. `in_pct`: an amount in % of the pot; `big_blind`: one, in the
/// unit of the gains.
fn what_is_proven(
    measured: &Accuracy,
    in_pct: impl Fn(f64) -> f64,
    big_blind: f64,
) -> (Known, f64) {
    let (at_least, at_most) = 
        AllSeats::of(&measured.gains, big_blind).surely_between(ERRORS_TO_BE_SURE);
    let of = if measured.plays_on {
        GainOf::AllSeatsBeforeTheFlop
    } else {
        GainOf::AllSeats
    };
    let bounds = Bounds {
        of,
        at_least_bb: at_least,
        at_most_bb: at_most,
        settled_bb: gain_limit_bb(measured.plays_on),
        big_blind_pct: in_pct(big_blind),
        players: measured.gains.len(),
    };
    let gain = bounds.proven();
    let at_most = |gain: &Won| gain.at_most + ERRORS_TO_BE_SURE * gain.error;
    let one = measured.gains.iter().map(at_most).fold(0.0, f64::max);
    let known = gain.map_or_else(
        || {
            let why = "too few new hands were dealt to tell how much the players could still win";
            if measured.learnt_from < MIN_DEALS {
                Known::MeasuredBriefly(format!("the solve is short, and {why}"))
            } else {
                Known::NotMeasured(why.into())
            }
        },
        Known::Gain,
    );
    (known, in_pct(one))
}

impl Sampled<'_> {
    /// What all seats together could still win, and the most that one could.
    fn gain(&self) -> (Known, Option<f64>) {
        if self.unsolved {
            return (Known::NotMeasured(NotGood::NOT_SOLVED.into()), None);
        }
        let Some(measured) = self.accuracy else {
            return (Known::NotMeasured(quality::NOBODY_MEASURED.into()), None);
        };
        let in_pct = |won: f64| self.pot.pct(won * self.factor);
        let (known, one) = what_is_proven(measured, in_pct, self.big_blind());
        (known, Some(one))
    }

    fn of(
        &self,
        decision: Option<&Learnt>,
        moved: Option<quality::Moved>,
        stop_rule: Option<StopRule>,
        rare: Option<Rare>,
        not_good: Vec<NotGood>,
    ) -> Quality {
        let noise = decision
            .and_then(|learnt| learnt.moved?.ev_noise)
            .map(|noise| noise * self.factor);
        let (gain, one_player_pct) = self.gain();
        let only_new_deals_would_tell = only_new_deals_would_tell(&moved, &gain, &not_good);
        let solving_on_is_no_help = only_new_deals_would_tell
            || self
                .accuracy
                .is_some_and(|accuracy| accuracy.holds_a_frequency);
        let hand_is_good = matches!(&gain, Known::Gain(gain) if gain.pct <= gain.good_pct);
        let mut not_good = not_good;
        not_good.extend(self.accuracy.into_iter().flat_map(what_the_gains_leave_out));
        not_good.extend(self.accuracy.and_then(fewer_hands));
        let known = Measured {
            stop_rule,
            gain,
            one_player_pct,
            settled: match (&rare, moved) {
                (Some(_), _) => Settled::ByTheGain,
                (None, Some(moved)) => Settled::Moved(moved),
                (None, None) => Settled::NotMeasured,
            },
            pot_value: Some(self.pot.value),
            ev_noise: noise,
            not_good,
            to_do: None,
        };
        let times = if Quality::of(known.clone()).verdict == Verdict::NotConverged {
            MORE_WHEN_NOT_CONVERGED
        } else {
            MORE_WHEN_ROUGH
        };
        let to_do = match self.accuracy {
            Some(accuracy) => more(accuracy.learnt_from * times, "deals"),
            None => ToDo {
                what: Help::Measure,
                text: self.measured_when.into(),
                accuracy: None,
                iterations: None,
            },
        };
        let to_do = match rare {
            Some(rare) if hand_is_good => rare.to_do(),
            _ => (!solving_on_is_no_help).then_some(to_do),
        };
        Quality::of(Measured { to_do, ..known })
    }

    /// One, in the unit of the engine's EVs.
    fn big_blind(&self) -> f64 {
        self.pot.big_blind / self.factor
    }

    /// By the rule a solve stops by itself with.
    fn stop_rule(&self) -> Option<StopRule> {
        let look = Look::of(self.accuracy.filter(|_| self.pot.before_the_flop)?, self.big_blind());
        Some(StopRule { settled: look.settled(), deals: look.deals, gain_at_least_bb: look.gain.at_least.max(0.0), gain_at_most_bb: look.gain.surely_at_most(), still: still(&look, self.setup), missing: missing(&look, self.setup) })
    }

    /// Of the whole hand.
    pub(super) fn hand(&self) -> Quality {
        let common = || self.accuracy.iter().flat_map(|accuracy| accuracy.common());
        let moved = self
            .accuracy
            .and_then(|accuracy| Some(told_of(Look::of(accuracy, self.big_blind()).farthest?, accuracy)));
        let few: Vec<&Learnt> = common().filter(|learnt| !learnt.visited_enough).collect();
        let mut not_good = vec![];
        if let Some(first) = few.first() {
            let more = if few.len() > 1 {
                format!(" and {} more", few.len() - 1)
            } else {
                String::new()
            };
            not_good.push(NotGood {
                line: Some(first.line.clone()),
                ..NotGood::new(
                    Problem::Decision,
                    format!("too few deals came by at {}{more}", named(&first.line)),
                )
            });
        }
        if self.stopped {
            not_good.push(stopped());
        }
        self.of(common().next(), moved, self.stop_rule(), None, not_good)
    }

    /// Of one decision on the hand's first street; `solved`: enough deals came by. Without a measure of it (it is a rare one) the mark of the rare spots says it.
    fn decision(&self, entry: &Entry, solved: bool) -> Quality {
        let line = entry.path.as_str();
        let here = self
            .accuracy
            .and_then(|accuracy| accuracy.decisions.iter().find(|learnt| learnt.line == line));
        let (mut not_good, mut rare) = (vec![], None);
        let moved = match here {
            Some(learnt) => self.accuracy.and_then(|accuracy| Some(told_of(Farthest::at(learnt, self.big_blind())?, accuracy))),
            None if self.accuracy.is_some() => {
                let by_its_deals = if solved {
                    Mark::RareLine
                } else {
                    Mark::NotSolvedYet
                };
                let mark = entry.mark.unwrap_or(by_its_deals);
                not_good.push(rare_words::not_good(mark, TooLittle::Deals, line));
                rare = Some(Rare {
                    mark,
                    solvable: entry.solvable,
                });
                None
            }
            None => None,
        };
        if here.is_some_and(|learnt| !learnt.visited_enough) {
            not_good.push(NotGood {
                line: Some(line.into()),
                ..NotGood::new(Problem::Decision, "too few deals came by here")
            });
        }
        self.of(here, moved, None, rare, not_good)
    }

    /// Into the entries of decisions. `solved`: whether enough deals came by at one, by its path; None: it is not on the hand's first street.
    pub(super) fn put(&self, nodes: &mut [Value], solved: impl Fn(&str) -> Option<bool>) {
        for (entry, node) in decisions(nodes) {
            let quality = match solved(&entry.path) {
                Some(solved) => self.decision(&entry, solved),
                None => self.of(
                    None,
                    None,
                    None,
                    None,
                    vec![NotGood::new(
                        Problem::Decision,
                        "play on a later street is not measured",
                    )],
                ),
            };
            node["quality"] = json!(quality);
        }
    }
}

/// How far a decision moved, for the verdict: what stands still is the stop rule's to say.
fn told_of(farthest: Farthest, accuracy: &Accuracy) -> quality::Moved {
    quality::Moved::at(&farthest.line, farthest.points, SETTLED_MOVE_POINTS, farthest.stands_still(), accuracy.doubled_at)
}

/// How far the decision moved that is farthest from standing still, and for how much, in words.
fn moved(farthest: &Farthest, setup: &HandSetup) -> String {
    let worth = match farthest.worth_bb {
        _ if farthest.points < SETTLED_MOVE_POINTS => String::new(),
        Some(worth) if farthest.only_its_worth_is_small() => format!(", worth only {}bb there", two_digits(worth)),
        Some(worth) => format!(", worth {}bb there", two_digits(worth)),
        None => String::new(),
    };
    format!("{} moved {:.1} points{worth}", spot_in_words(&farthest.line, setup), farthest.points)
}

/// By which part of the rule the play stands still.
fn still(look: &Look, setup: &HandSetup) -> Option<Still> {
    let farthest = look.farthest.as_ref().filter(|farthest| farthest.stands_still())?;
    let by = if farthest.only_its_worth_is_small() { StillBy::Worth } else { StillBy::Frequencies };
    Some(Still { by, text: moved(farthest, setup) })
}

/// Between two looks: when the hands last doubled. What is known of how far the play moves is of then. (With fewer hands than the first look they are too few.)
fn between_looks(look: &Look) -> Option<u64> {
    look.doubled_at.filter(|_| look.enough_deals() && !look.just_doubled())
}

/// What keeps a hand from being settled, in words.
fn missing(look: &Look, setup: &HandSetup) -> Vec<String> {
    let too_few = || format!("fewer than {} hands", rounded(MIN_DEALS));
    let to_gain = || {
        let (least, most) = (two_digits(look.gain.at_least.max(0.0)), two_digits(look.gain.surely_at_most()));
        format!("all seats together can still gain {least} to {most}bb{}", if look.plays_on { " before the flop" } else { "" })
    };
    let moves = || match &look.farthest {
        Some(farthest) => moved(farthest, setup),
        None => "nobody knows yet how far the play still moves".into(),
    };
    let wait = |at: u64| format!("how far the play moves is known only up to {} hands, where they last doubled", rounded(at));
    [(!look.enough_deals()).then(too_few), (!look.gain_is_small()).then(to_gain), (!look.stands_still()).then(moves), between_looks(look).map(wait)].into_iter().flatten().collect()
}

/// Where a solve that goes on until its hand has settled stands: how many hands, what its last look missed, and about how long it will take.
pub(super) fn settling(p: &theta_preflop::mc::Progress, learnt_before: u64, setup: &HandSetup) -> String {
    let mut said = vec![format!("{} hands", rounded(learnt_before + p.deals))];
    let settled = p.look.as_ref().is_some_and(Look::settled);
    said.extend(p.look.as_ref().filter(|look| !look.settled()).map(|look| format!("At the look at {}: {}", rounded(look.deals), missing(look, setup).join("; "))));
    match p.time_left_ms {
        _ if p.measuring => said.push("Measuring what can still be gained".into()),
        _ if settled => said.push("Settled".into()),
        _ if p.cancelled => said.push("Stopped before it had settled".into()),
        Some(ms) => {
            // (The first look is the earliest end there is; a later one is an estimate from how far the play still moves.)
            let how = if p.look.is_some() { "About" } else { "At least" };
            said.push(format!("{how} {} more", theta_study::report_queue::duration(ms as f64 / 1000.0)));
        }
        None => {}
    }
    said.join(". ")
}

/// A small number with the two digits that count; next to nothing is 0.
fn two_digits(x: f64) -> String {
    if x.abs() < 1e-5 {
        return "0".into();
    }
    let places = (1.0 - x.abs().max(1e-9).log10().floor()).max(0.0) as usize;
    format!("{x:.places$}")
}

/// A decision before the flop as people name it: who acts after what ("BB after BTN open to 2.3bb").
fn spot_in_words(line: &str, setup: &HandSetup) -> String {
    use theta_library::sims::line::{name_of, Act};
    let words = || -> Option<String> {
        let at = theta_preflop::table::Line::new(setup).follow(strip(line)).ok()?.at;
        let big_blinds = |amount: i64| amount as f64 / setup.big_blind as f64;
        let acts: Vec<(usize, Act)> = at.actions.iter().map(|action| (usize::from(action.player), match action.kind {
            ActionKind::Fold => Act::Fold,
            ActionKind::Check => Act::Check,
            ActionKind::Call => Act::Call,
            ActionKind::Raise if action.all_in => Act::AllIn(big_blinds(action.amount)),
            ActionKind::Raise => Act::Raise(big_blinds(action.amount)),
        })).collect();
        let spot = name_of(&acts, setup.players(), at.actor?);
        Some(if acts.iter().all(|(_, act)| *act == Act::Fold) { spot.sub } else { format!("{} after {}", spot.hero, spot.sub) })
    };
    words().unwrap_or_else(|| named(line).into())
}

fn named(line: &str) -> &str {
    if strip(line).is_empty() {
        "the first decision"
    } else {
        line
    }
}

fn stopped() -> NotGood {
    NotGood::new(Problem::Stopped, "it was stopped")
}

fn more(iterations: u64, unit: &str) -> ToDo {
    ToDo {
        what: Help::SolveOn,
        text: format!("Solve on: about {} more {unit}", rounded(iterations)),
        accuracy: None,
        iterations: Some(iterations),
    }
}

/// A count as people say it: two digits that count.
fn rounded(count: u64) -> String {
    let step = 10u64.pow(count.max(1).ilog10().saturating_sub(1));
    match count.div_ceil(step) * step {
        count if count >= 1_000_000 => format!("{} million", count as f64 / 1e6),
        count => count.to_string(),
    }
}

/// Of a sampled hand in memory, and of the decisions among `nodes`.
pub(super) fn of_mc(
    solver: &McSolver,
    pot: Pot,
    factor: f64,
    stopped: bool,
    nodes: &mut [Value],
) -> Quality {
    let hand = Sampled {
        setup: &solver.setup,
        accuracy: solver.accuracy.as_ref(),
        pot,
        factor,
        stopped,
        unsolved: solver.nodes[0]
            .decision()
            .is_some_and(|first| first.visits() == 0),
        measured_when: AT_THE_END,
    };
    let street = solver.nodes[0].decision().map_or(0, |first| first.street);
    let by_path: std::collections::HashMap<String, bool> = solver
        .nodes
        .iter()
        .filter_map(|node| {
            Some((
                node.path_string(),
                node.decision()
                    .filter(|decision| decision.street == street)?
                    .visited_enough(),
            ))
        })
        .collect();
    hand.put(nodes, |line| by_path.get(line).copied());
    hand.hand()
}

/// Of a sampled hand in memory, its EVs in the engine's own unit.
pub(crate) fn of_solver(solver: &McSolver) -> Result<Quality, Error> {
    let pot = Pot::of(
        &solver.setup,
        &solver.start_equity()?,
        &solver.nodes[0].path_string(),
        1.0,
    )?;
    Ok(of_mc(solver, pot, 1.0, false, &mut []))
}

/// Of a sampled hand by what its file says.
pub(crate) fn of_save(save: &theta_save::Save) -> Result<Quality, Error> {
    let accuracy = theta_save::inputs::accuracy(&save.settings)?;
    let (setup, _) = theta_hrc::settings::hand_of(&save.settings)?;
    let root = save
        .nodes
        .first()
        .map(|node| format_path(&node.actions))
        .unwrap_or_default();
    Ok(Sampled {
        setup: &setup,
        accuracy: accuracy.as_ref(),
        pot: Pot::of(&setup, &save.before(), &root, 1.0)?,
        factor: 1.0,
        stopped: false,
        unsolved: false,
        measured_when: WHEN_OPENED_WHOLE,
    }
    .hand())
}

/// Of a hand of the enumerated engine, its EVs in the engine's own unit.
pub(crate) fn of_exact(solver: &Solver) -> Result<Quality, Error> {
    let pots = detail::pot_swings_at_the_start(&solver.valuation.model, &solver.setup)?;
    let gains = (0..solver.setup.players())
        .map(|p| solver.exploitability(p))
        .collect::<Result<Vec<f64>, _>>()?;
    Ok(of_enumerated(
        solver,
        &gains,
        &at_stake(pots, &solver.start_equity()?),
        false,
        &mut [],
    ))
}

/// `pots`: what the pot before the first action is worth to each player, `start`: his equity, as shown.
pub(super) fn at_stake(pots: Vec<Option<f64>>, start: &[f64]) -> PotScales {
    let held = start
        .iter()
        .fold(0.0f64, |most, equity| most.max(equity.abs()));
    PotScales { pots, held }
}

/// Of a hand of the enumerated engine, and of the decisions among `nodes`, whose rare lines are marked already. `gains`: each player's, as shown.
pub(super) fn of_enumerated(
    solver: &Solver,
    gains: &[f64],
    at_stake: &PotScales,
    cancelled: bool,
    nodes: &mut [Value],
) -> Quality {
    // A seat that plays a model learns nothing: what it could win by leaving the model is no fault of the solve.
    let models = theta_study::models::preflop::modelled(solver);
    let learns = |seat: &usize| models.iter().all(|(modelled, _)| modelled != seat);
    // (A gain of a player just below 0 is rounding.)
    let gains: Vec<f64> = gains
        .iter()
        .enumerate()
        .map(|(seat, gain)| {
            if learns(&seat) {
                theta_runtime::gains::max64(0.0, *gain)
            } else {
                0.0
            }
        })
        .collect();
    let share = at_stake.largest_share(&gains);
    let iterations = solver.iterations;
    let of = |more_of_it: Vec<NotGood>| {
        let not_good = more_of_it
            .into_iter()
            .chain(models.iter().map(|(_, seat)| NotGood::model(seat)))
            .collect();
        let gain = share.map(|(pct, _)| Gain::new(GainOf::Hand, Limit::Counted, pct));
        // (The gain falls about as the iterations grow.)
        let times = |gain: Gain| {
            (gain.pct / gain.good_pct)
                .ceil()
                .clamp(MORE_WHEN_ROUGH as f64, MORE_WHEN_NOT_CONVERGED as f64) as u64
        };
        // (Against a model more iterations help only where the gain itself is not good.)
        let to_do = gain
            .filter(|gain| gain.pct > gain.good_pct)
            .map(|gain| more(iterations.max(1) as u64 * times(gain), "iterations"));
        let known = match gain {
            _ if iterations == 0 => Known::NotMeasured(NotGood::NOT_SOLVED.into()),
            Some(gain) => Known::of(gain.of, Limit::Counted, Some(gain.pct)),
            None => Known::NotMeasured(quality::POT_WORTH_NOTHING.into()),
        };
        Quality::of(Measured {
            pot_value: share.and_then(|(_, pot)| pot),
            not_good,
            to_do,
            ..known.into()
        })
    };
    for (entry, node) in decisions(nodes) {
        node["quality"] = json!(of(entry
            .mark
            .map(|mark| rare_words::not_good(mark, TooLittle::Work, &entry.path))
            .into_iter()
            .collect()));
    }
    of(cancelled.then(stopped).into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_runtime::quality::Bound::{AtLeast, AtMost};

    #[test]
    fn a_small_number_shows_the_digits_that_count() {
        assert_eq!([0.0, 0.00212, 0.057, 3.41].map(two_digits), ["0", "0.0021", "0.057", "3.4"]);
    }

    /// The decision that lets a hand settle, or keeps it from it, is named with what its move is worth.
    #[test]
    fn the_answer_says_which_part_of_the_rule_it_stands_still_by() {
        let setup = HandSetup::new(vec![100_000, 100_000], 10_000, 5_000, 0);
        let look = |points: f64, worth_bb: f64| Look {
            deals: MIN_DEALS,
            doubled_at: Some(MIN_DEALS),
            gain: theta_preflop::mc::settled::AllSeats { at_least: 0.0, error: 0.0, at_most: 0.0 },
            plays_on: false,
            farthest: Some(Farthest { line: "[]".into(), points, worth_bb: Some(worth_bb) }),
        };
        let by = |look: &Look| still(look, &setup).map(|s| (s.by, s.text));
        let (by_points, text) = by(&look(1.0, 1.0)).unwrap();
        assert!(by_points == StillBy::Frequencies && text.ends_with("moved 1.0 points"), "{text}");
        let (by_worth, text) = by(&look(5.3, 0.006)).unwrap();
        assert!(by_worth == StillBy::Worth && text.ends_with("moved 5.3 points, worth only 0.0060bb there"), "{text}");
        let moves = look(5.3, 0.06);
        assert!(by(&moves).is_none() && missing(&moves, &setup)[0].ends_with("moved 5.3 points, worth 0.060bb there"));
        let between = Look { deals: 2 * MIN_DEALS - 1, ..look(1.0, 1.0) };
        assert_eq!(missing(&between, &setup), ["how far the play moves is known only up to 35 million hands, where they last doubled"]);
        // (A short stack's all-in is called one, whatever the others have.)
        let unequal = HandSetup::new(vec![100_000, 30_000, 100_000, 100_000], 10_000, 5_000, 0);
        assert_eq!(spot_in_words("F, R300", &unequal), "SB after BTN open all-in 3bb");
    }

    /// What lets a solve stop does not make its answer rough: a decision that moved far for next to nothing is good, of the hand and at the decision.
    #[test]
    fn a_move_that_is_worth_next_to_nothing_is_no_fault() {
        let setup = HandSetup::new(vec![1_000, 1_000], 100, 50, 0);
        let told = |worth_bb: f64| {
            let gain = Won { at_least: 1e-4, error: 0.0, at_most: 1e-4 };
            let decision = Learnt {
                line: "[F]".into(),
                reached: 1.0,
                visited_enough: true,
                moved: Some(theta_preflop::mc::Moved { points: 5.3, worth: Some(worth_bb), ev_noise: None }),
            };
            let measured = Accuracy {
                learnt_from: MIN_DEALS,
                deals_each: 1,
                doubled_at: Some(MIN_DEALS),
                plays_on: false,
                holds_a_frequency: false,
                gains: vec![gain, gain],
                decisions: vec![decision],
            };
            let hand = Sampled {
                setup: &setup,
                accuracy: Some(&measured),
                pot: Pot { value: 1.5, big_blind: 1.0, before_the_flop: true },
                factor: 1.0,
                stopped: false,
                unsolved: false,
                measured_when: AT_THE_END,
            };
            let entry = Entry { kind: Kind::Decision, path: "[F]".into(), mark: None, solvable: false };
            [hand.hand(), hand.decision(&entry, true)].map(|q| (q.verdict, q.to_do.is_some(), q.moved.unwrap().pp))
        };
        assert_eq!(told(0.006), [(Verdict::Good, false, 5.3); 2], "the points are still shown");
        assert_eq!(told(0.06), [(Verdict::Rough, true, 5.3); 2]);
    }

    /// At a rare decision of a good hand the mark says it all: a solved one is as good as its ranges and nothing helps, one that is not solved takes deals of
    /// its own where somebody gets there. More deals of the whole hand help where that is not good.
    #[test]
    fn a_rare_decision_goes_by_its_mark() {
        let told = |could_win: f64, mark, solvable| {
            let gain = Won {
                at_least: could_win,
                error: 0.0,
                at_most: could_win,
            };
            let measured = Accuracy {
                learnt_from: MIN_DEALS,
                deals_each: 1,
                doubled_at: Some(MIN_DEALS),
                plays_on: false,
                holds_a_frequency: false,
                gains: vec![gain, gain],
                decisions: vec![],
            };
            let setup = HandSetup::new(vec![1_000, 1_000], 100, 50, 0);
            let hand = Sampled {
                setup: &setup,
                accuracy: Some(&measured),
                pot: Pot {
                    value: 1.5,
                    big_blind: 1.0,
                    before_the_flop: true,
                },
                factor: 1.0,
                stopped: false,
                unsolved: false,
                measured_when: AT_THE_END,
            };
            let entry = Entry {
                kind: Kind::Decision,
                path: "[F]".into(),
                mark: Some(mark),
                solvable,
            };
            let quality = hand.decision(&entry, mark == Mark::RareLine);
            (quality.verdict, quality.to_do.map(|t| t.what))
        };
        use Help::{SolveOn, SolveSpot};
        use Mark::{NotSolvedYet, RareLine};
        use Verdict::{NotConverged, Rough};
        assert_eq!(told(1e-4, RareLine, false), (Rough, None));
        assert_eq!(
            told(1e-4, NotSolvedYet, true),
            (NotConverged, Some(SolveSpot))
        );
        assert_eq!(told(1e-4, NotSolvedYet, false), (NotConverged, None));
        assert_eq!(told(0.5, RareLine, false), (NotConverged, Some(SolveOn)));
    }

    /// The gain of a hand of two whose second player could win so much, % of the pot. A big blind is 40 % of it: settled is 4 % with play after the flop and
    /// 0.4 % without; rough is 4 % and 1.6 %, for it is at most 2 % for each of them.
    fn told(
        plays_on: bool,
        at_least: f64,
        error: f64,
        at_most: f64,
    ) -> Option<(f64, quality::Bound)> {
        let won = |at_least, error, at_most| Won {
            at_least,
            error,
            at_most,
        };
        let gains = vec![won(0.0, 0.0, 0.0), won(at_least, error, at_most)];
        let measured = Accuracy {
            learnt_from: 1,
            deals_each: 1,
            doubled_at: None,
            plays_on,
            holds_a_frequency: false,
            gains,
            decisions: vec![],
        };
        match what_is_proven(&measured, |won| won, 40.0).0 {
            Known::Gain(g) => Some(((g.pct * 1e6).round() / 1e6, g.bound?)),
            Known::NotMeasured(_) | Known::MeasuredBriefly(_) => None,
        }
    }

    #[test]
    fn only_what_a_bound_proves_counts() {
        // With play after the flop, from few new deals and from many.
        assert_eq!(told(true, 0.9, 0.5, 100.6), None);
        assert_eq!(told(true, 2.2, 0.03, 2.9), Some((2.96, AtMost)));
        assert_eq!(told(true, 20.0, 1.0, 90.0), Some((18.0, AtLeast)));
        assert_eq!(told(false, 0.2, 0.02, 0.3), Some((0.34, AtMost)));
        // The lower bound alone never says that a hand is good, however small its error.
        assert_eq!(told(false, 0.2, 0.0, 2.3), None);
        assert_eq!(told(false, 9.2, 0.03, 9.9), Some((9.14, AtLeast)));
    }
}
