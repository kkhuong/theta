//! How good the answers before the flop are (`theta_runtime::quality`): of the whole hand and of each decision, from what the engines measured.
//!
//! The enumerated engine counts what each player could still win. A sampled hand keeps what was measured of it on new deals, and how far its decisions
//! still moved (`theta_preflop::mc::Accuracy`), in memory and in its file.

use super::*;
use theta_preflop::betting::{ActionKind, Position};
use theta_preflop::mc::settled::{value_of_chips, Farthest, Look, MIN_DEALS, SETTLED_MOVE_POINTS};
use theta_preflop::mc::{Accuracy, Gain as Won, Learnt, McSolver};
use theta_preflop::rare::Mark;
use theta_runtime::error::Error;
use theta_runtime::quality::{
    self, Gain, GainOf, Help, Known, Limit, Measured, NotGood, Problem, Quality, Settled, Still, StillBy, StopRule,
    ToDo, Verdict,
};

/// How many times the deals or iterations so far a rough answer takes to be good, and one that is not converged (results/answer_quality_2027-01-01:
/// ten times the deals bring a hand at 2 % of the pot under 0.1 %).
const MORE_WHEN_ROUGH: u64 = 2;
const MORE_WHEN_NOT_CONVERGED: u64 = 9;

/// What the pot the hand begins with is worth, in the unit of the EVs as they are shown.
pub(super) struct Pot {
    value: f64,
    /// What a big blind is worth, in the same unit. None: the hand begins after the flop, where nothing goes by big blinds.
    big_blind: Option<f64>,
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
        Ok(Pot { value: worth(pot), big_blind: strip(root).is_empty().then(|| worth(setup.big_blind)) })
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
    mark: Option<serde::de::IgnoredAny>,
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
    nodes.iter_mut().filter_map(|n| {
        Some((
            Entry::deserialize(&*n)
                .ok()
                .filter(|e| e.kind == Kind::Decision)?,
            n,
        ))
    })
}

/// A hand in memory: a look while it is sampled, or its nodelocks changed since.
const AT_THE_END: &str =
    "The end of a run measures it: let it finish, or solve on if the hand was changed since";
/// A file from before the measure, read lazily.
pub(super) const WHEN_OPENED_WHOLE: &str =
    "Open the whole hand (load without lazy): it is measured then";

/// What the seat that could win most could still win, by what was measured; `pct`: in % of the pot.
///
/// Where the hand is played on after its first street the lower bound can be far too small. There only what a bound proves counts: the upper one where it is
/// within the limits, the lower one where it is beyond them. Between the two more new deals would have to tell, and nobody knows.
fn gain_of_the_worst_seat(measured: &Accuracy, pct: impl Fn(f64) -> f64) -> Known {
    let worst = |bound: fn(&Won) -> f64| {
        let largest = measured
            .gains
            .iter()
            .max_by(|a, b| bound(a).total_cmp(&bound(b)));
        *largest.expect("a hand has players")
    };
    let sampled =
        |won: &Won| Known::Gain(Gain::sampled(pct(won.at_least.max(0.0)), pct(won.error)));
    if !measured.plays_on {
        return sampled(&worst(|won| won.at_least + 2.0 * won.error));
    }
    let at_most = pct(worst(|won| won.at_most).at_most);
    if at_most <= quality::ROUGH_GAIN_PCT {
        return Known::Gain(Gain::sampled(at_most, 0.0));
    }
    let surely = worst(|won| won.at_least - 2.0 * won.error);
    if pct(surely.at_least - 2.0 * surely.error) > quality::ROUGH_GAIN_PCT {
        return sampled(&surely);
    }
    Known::NotMeasured("with play after the flop, too few hands were dealt to tell how much a player could still win".into())
}

impl Sampled<'_> {
    /// The largest gain of a player.
    fn gain(&self) -> Known {
        if self.unsolved {
            return Known::NotMeasured(NotGood::NOT_SOLVED.into());
        }
        match self.accuracy.filter(|a| !a.gains.is_empty()) {
            Some(a) => gain_of_the_worst_seat(a, |won| self.pot.pct(won * self.factor)),
            None => {
                Known::NotMeasured("nobody has measured how much a player could still win".into())
            }
        }
    }

    /// Nothing is left but that nobody knows the gain of a hand with play after the flop: more deals don't tell it.
    fn more_deals_are_no_help(&self, known: &Measured) -> bool {
        let plays_on = self.accuracy.is_some_and(|a| a.plays_on);
        let settled = matches!(&known.settled, Settled::Moved(x) if x.pp <= x.target_pp);
        plays_on
            && settled
            && matches!(known.gain, Known::NotMeasured(_))
            && known.not_good.is_empty()
    }

    fn of(
        &self,
        decision: Option<&Learnt>,
        moved: Option<quality::Moved>,
        stop_rule: Option<StopRule>,
        not_good: Vec<NotGood>,
    ) -> Quality {
        let noise = decision
            .and_then(|d| d.moved?.ev_noise)
            .map(|x| x * self.factor);
        let known = Measured {
            gain: self.gain(),
            settled: moved.map_or(Settled::NotMeasured, Settled::Moved),
            stop_rule,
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
            Some(a) => more(a.learnt_from * times, "deals"),
            None => ToDo {
                what: Help::Measure,
                text: self.measured_when.into(),
                accuracy: None,
                iterations: None,
            },
        };
        Quality::of(Measured {
            to_do: (!self.more_deals_are_no_help(&known)).then_some(to_do),
            ..known
        })
    }

    /// By the rule a solve stops by itself with.
    fn stop_rule(&self) -> Option<StopRule> {
        let look = Look::of(self.accuracy?, self.pot.big_blind? / self.factor);
        Some(StopRule { settled: look.settled(), deals: look.deals, gain_at_least_bb: look.gain.at_least.max(0.0), gain_at_most_bb: look.gain.surely_at_most(), still: still(&look, self.setup), missing: missing(&look, self.setup) })
    }

    /// Of the whole hand.
    pub(super) fn hand(&self) -> Quality {
        let common = || self.accuracy.iter().flat_map(|a| a.common());
        let moved = self
            .accuracy
            .and_then(Accuracy::farthest)
            .map(|(d, pp)| quality::Moved::at(&d.line, pp));
        let few: Vec<&Learnt> = common().filter(|d| !d.visited_enough).collect();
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
        self.of(common().next(), moved, self.stop_rule(), not_good)
    }

    /// Of one decision on the hand's first street; `solved`: enough deals came by. Without a measure of it (it is a rare one) the mark of the rare spots says it.
    fn decision(&self, line: &str, solved: bool) -> Quality {
        let here = self
            .accuracy
            .and_then(|a| a.decisions.iter().find(|d| d.line == line));
        let mut not_good = vec![];
        let moved = match here {
            Some(d) => d.moved.map(|m| quality::Moved::at(line, m.points)),
            None if self.accuracy.is_some() => {
                not_good.push(marked(
                    if solved {
                        Mark::RareLine
                    } else {
                        Mark::NotSolvedYet
                    },
                    line,
                ));
                None
            }
            None => None,
        };
        if here.is_some_and(|d| !d.visited_enough) {
            not_good.push(NotGood {
                line: Some(line.into()),
                ..NotGood::new(Problem::Decision, "too few deals came by here")
            });
        }
        self.of(here, moved, None, not_good)
    }

    /// Into the entries of decisions. `solved`: whether enough deals came by at one, by its path; None: it is not on the hand's first street.
    pub(super) fn put(&self, nodes: &mut [Value], solved: impl Fn(&str) -> Option<bool>) {
        for (entry, node) in decisions(nodes) {
            let quality = match solved(&entry.path) {
                Some(solved) => self.decision(&entry.path, solved),
                None => self.of(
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

/// How far the decision moved that is farthest from standing still, and for how much, in words.
fn moved(f: &Farthest, setup: &HandSetup) -> String {
    let worth = match f.worth_bb {
        _ if f.points < SETTLED_MOVE_POINTS => String::new(),
        Some(worth) if f.only_its_worth_is_small() => format!(", worth only {}bb there", two_digits(worth)),
        Some(worth) => format!(", worth {}bb there", two_digits(worth)),
        None => String::new(),
    };
    format!("{} moved {:.1} points{worth}", spot_in_words(&f.line, setup), f.points)
}

/// By which part of the rule the play stands still.
fn still(look: &Look, setup: &HandSetup) -> Option<Still> {
    let farthest = look.farthest.as_ref().filter(|f| f.stands_still())?;
    let by = if farthest.only_its_worth_is_small() { StillBy::Worth } else { StillBy::Frequencies };
    Some(Still { by, text: moved(farthest, setup) })
}

/// What keeps a hand from being settled, in words.
fn missing(look: &Look, setup: &HandSetup) -> Vec<String> {
    let too_few = || format!("fewer than {} hands", rounded(MIN_DEALS));
    let to_gain = || {
        let (least, most) = (two_digits(look.gain.at_least.max(0.0)), two_digits(look.gain.surely_at_most()));
        format!("all seats together can still gain {least} to {most}bb{}", if look.plays_on { " before the flop" } else { "" })
    };
    let moves = || match &look.farthest {
        Some(f) => moved(f, setup),
        None => "nobody knows yet how far the play still moves".into(),
    };
    [(!look.enough_deals()).then(too_few), (!look.gain_is_small()).then(to_gain), (!look.stands_still()).then(moves)].into_iter().flatten().collect()
}

/// Where a solve that goes on until its hand has settled stands: how many hands, what its last look missed, and about how long it will take.
pub(super) fn settling(p: &theta_preflop::mc::Progress, learnt_before: u64, setup: &HandSetup) -> String {
    let mut said = vec![format!("{} hands", rounded(learnt_before + p.deals))];
    let settled = p.look.as_ref().is_some_and(Look::settled);
    said.extend(p.look.as_ref().filter(|l| !l.settled()).map(|l| format!("At the look at {}: {}", rounded(l.deals), missing(l, setup).join("; "))));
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
    use theta_library::sims::line::{name, Act};
    let words = || -> Option<String> {
        let at = theta_preflop::table::Line::new(setup).follow(strip(line)).ok()?.at;
        let big_blinds = |amount: i64| amount as f64 / setup.big_blind as f64;
        let acts: Vec<Act> = at.actions.iter().map(|a| match a.kind {
            ActionKind::Fold => Act::Fold,
            ActionKind::Check => Act::Check,
            ActionKind::Call => Act::Call,
            ActionKind::Raise => Act::Raise(big_blinds(a.amount)),
        }).collect();
        let deepest = setup.stacks.iter().copied().max()?;
        let spot = name(&acts, setup.players(), big_blinds(deepest), at.actor?).ok()?;
        Some(if acts.iter().all(|a| *a == Act::Fold) { spot.sub } else { format!("{} after {}", spot.hero, spot.sub) })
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

fn marked(mark: Mark, line: &str) -> NotGood {
    let what = match mark {
        Mark::NotSolvedYet => Problem::Decision,
        Mark::RareLine => Problem::RareLine,
    };
    NotGood {
        line: Some(line.into()),
        ..NotGood::new(what, mark.says("too few deals did"))
    }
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
fn rounded(n: u64) -> String {
    let step = 10u64.pow(n.max(1).ilog10().saturating_sub(1));
    match n.div_ceil(step) * step {
        n if n >= 1_000_000 => format!("{} million", n as f64 / 1e6),
        n => n.to_string(),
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
        unsolved: solver.nodes[0].decision().is_some_and(|d| d.visits() == 0),
        measured_when: AT_THE_END,
    };
    let street = solver.nodes[0].decision().map_or(0, |d| d.street);
    let by_path: std::collections::HashMap<String, bool> = solver
        .nodes
        .iter()
        .filter_map(|n| {
            Some((
                n.path_string(),
                n.decision()
                    .filter(|d| d.street == street)?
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
        .map(|n| format_path(&n.actions))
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
    let gains = (0..solver.setup.players())
        .map(|p| solver.exploitability(p))
        .collect::<Result<Vec<f64>, _>>()?;
    Ok(of_enumerated(
        solver,
        &gains,
        &Pot::of(&solver.setup, &solver.start_equity()?, "", 1.0)?,
        false,
        &mut [],
    ))
}

/// Of a hand of the enumerated engine, and of the decisions among `nodes`, whose rare lines are marked already. `gains`: each player's, as shown.
pub(super) fn of_enumerated(
    solver: &Solver,
    gains: &[f64],
    pot: &Pot,
    cancelled: bool,
    nodes: &mut [Value],
) -> Quality {
    // A seat that plays a model learns nothing: what it could win by leaving the model is no fault of the solve.
    let models = theta_study::models::preflop::modelled(solver);
    let learns = |seat: &usize| models.iter().all(|(m, _)| m != seat);
    // (A gain of a player just below 0 is rounding.)
    let largest = gains
        .iter()
        .enumerate()
        .filter(|(seat, _)| learns(seat))
        .map(|(_, g)| *g)
        .fold(0.0, theta_runtime::gains::max64);
    let iterations = solver.iterations;
    let of = |more_of_it: Vec<NotGood>| {
        let not_good = more_of_it
            .into_iter()
            .chain(models.iter().map(|(_, name)| NotGood::model(name)))
            .collect();
        let gain = Gain::new(GainOf::Hand, Limit::Counted, pot.pct(largest));
        // (The gain falls about as the iterations grow.)
        let times = (gain.pct / gain.good_pct)
            .ceil()
            .clamp(MORE_WHEN_ROUGH as f64, MORE_WHEN_NOT_CONVERGED as f64)
            as u64;
        // (Against a model more iterations help only where the gain itself is not good.)
        let to_do = (gain.pct > gain.good_pct)
            .then(|| more(iterations.max(1) as u64 * times, "iterations"));
        let known = if iterations == 0 {
            Known::NotMeasured(NotGood::NOT_SOLVED.into())
        } else {
            Known::Gain(gain)
        };
        Quality::of(Measured {
            pot_value: Some(pot.value),
            not_good,
            to_do,
            ..known.into()
        })
    };
    for (entry, node) in decisions(nodes) {
        node["quality"] = json!(of(entry
            .mark
            .map(|_| marked(Mark::RareLine, &entry.path))
            .into_iter()
            .collect()));
    }
    of(cancelled.then(stopped).into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    fn told(plays_on: bool, at_least: f64, error: f64, at_most: f64) -> Known {
        let worst = Won {
            at_least,
            error,
            at_most,
        };
        let other = Won {
            at_least: 0.0,
            error: 0.0,
            at_most: 0.0,
        };
        let measured = Accuracy {
            learnt_from: 1,
            deals_each: 1,
            plays_on,
            gains: vec![other, worst],
            decisions: vec![],
        };
        gain_of_the_worst_seat(&measured, |won| won)
    }

    /// With play after the flop a gain is what a bound proves; the numbers are those of eight players after 20,000 and 10 million new deals.
    #[test]
    fn with_play_after_the_flop_only_what_is_proven_counts() {
        let pct = |known: Known| match known {
            Known::Gain(g) => Some(g.pct),
            Known::NotMeasured(_) => None,
        };
        assert_eq!(pct(told(true, 0.6, 0.2, 17.4)), None);
        assert_eq!(pct(told(true, 2.0, 0.01, 2.3)), None);
        assert_eq!(pct(told(true, 0.3, 0.01, 0.4)), Some(0.4));
        assert_eq!(pct(told(true, 4.8, 0.5, 43.0)), Some(4.8));
        assert_eq!(pct(told(false, 0.6, 0.2, 17.4)), Some(0.6));
    }
}
