//! How good the answers before the flop are (`theta_runtime::quality`): of the whole hand and of each decision, from what the engines measured.
//!
//! The enumerated engine counts what each player could still win. A sampled hand keeps what was measured of it on new deals, and how far its decisions
//! still moved (`theta_preflop::mc::Accuracy`), in memory and in its file.

use super::*;
use theta_preflop::betting::{ActionKind, Position};
use theta_preflop::mc::settled::{value_of_chips, Look, MIN_DEALS};
use theta_preflop::mc::{Accuracy, Learnt, McSolver};
use theta_preflop::rare::Mark;
use theta_runtime::quality::{self, Do, Gain, Measured, NotGood, Of, Quality, Settled, ToDo, Verdict, What};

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
    pub(super) fn of(setup: &HandSetup, start: &[f64], root: &str, factor: f64) -> Result<Pot, String> {
        let pot = match strip(root) {
            "" => Position::new(setup).state.pot(),
            line => theta_preflop::table::Line::new(setup).follow(line)?.at.state.pot(),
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
    nodes.iter_mut().filter_map(|n| Some((Entry::deserialize(&*n).ok().filter(|e| e.kind == Kind::Decision)?, n)))
}

/// A hand in memory: a look while it is sampled, or its nodelocks changed since.
const AT_THE_END: &str = "The end of a run measures it: let it finish, or solve on if the hand was changed since";
/// A file from before the measure, read lazily.
pub(super) const WHEN_OPENED_WHOLE: &str = "Open the whole hand (load without lazy): it is measured then";

impl Sampled<'_> {
    /// The largest gain of a player.
    fn gain(&self) -> Option<Gain> {
        let worst = self.accuracy?.gains.iter().max_by(|a, b| (a.at_least + 2.0 * a.error).total_cmp(&(b.at_least + 2.0 * b.error)))?;
        let pct = |x: f64| self.pot.pct(x * self.factor);
        Some(Gain { error_pct: Some(pct(worst.error)), ..Gain::counted(Of::Hand, pct(worst.at_least.max(0.0))) })
    }

    fn of(&self, decision: Option<&Learnt>, moved: Option<quality::Moved>, settled: Option<Settled>, not_good: Vec<NotGood>) -> Quality {
        let noise = decision.and_then(|d| d.moved?.ev_noise).map(|x| x * self.factor);
        let of = |to_do| Quality::of(Measured { gain: self.gain(), sampled: Some(moved.clone()), pot_value: Some(self.pot.value), ev_noise: noise, settled: settled.clone(), not_good: not_good.clone(), to_do });
        let times = if of(None).verdict == Verdict::NotConverged { MORE_WHEN_NOT_CONVERGED } else { MORE_WHEN_ROUGH };
        of(Some(match self.accuracy {
            Some(a) => more(a.learnt_from * times, "deals"),
            None => ToDo { what: Do::Measure, text: self.measured_when.into(), accuracy: None, iterations: None },
        }))
    }

    /// By the rule a solve stops by itself with.
    fn settled(&self) -> Option<Settled> {
        let look = Look::of(self.accuracy?, self.pot.big_blind? / self.factor);
        Some(Settled { settled: look.settled(), deals: look.deals, gain_at_least_bb: look.gain.at_least.max(0.0), gain_at_most_bb: look.gain.at_most, missing: missing(&look, self.setup) })
    }

    /// Of the whole hand.
    pub(super) fn hand(&self) -> Quality {
        let common = || self.accuracy.iter().flat_map(|a| a.common());
        let moved = self.accuracy.and_then(Accuracy::farthest).map(|(d, pp)| quality::Moved::at(&d.line, pp));
        let few: Vec<&Learnt> = common().filter(|d| !d.visited_enough).collect();
        let mut not_good = vec![];
        if let Some(first) = few.first() {
            let more = if few.len() > 1 { format!(" and {} more", few.len() - 1) } else { String::new() };
            not_good.push(NotGood { line: Some(first.line.clone()), ..NotGood::new(What::Decision, format!("too few deals came by at {}{more}", named(&first.line))) });
        }
        if self.stopped {
            not_good.push(stopped());
        }
        if self.unsolved {
            not_good.push(NotGood::not_solved());
        }
        self.of(common().next(), moved, self.settled(), not_good)
    }

    /// Of one decision on the hand's first street; `solved`: enough deals came by. Without a measure of it (it is a rare one) the mark of the rare spots says it.
    fn decision(&self, line: &str, solved: bool) -> Quality {
        let here = self.accuracy.and_then(|a| a.decisions.iter().find(|d| d.line == line));
        let mut not_good = vec![];
        let moved = match here {
            Some(d) => d.moved.map(|m| quality::Moved::at(line, m.points)),
            None if self.accuracy.is_some() => {
                let (mark, text) = if solved { (Mark::RareLine, "the hand hardly ever comes here: solved for ranges that are no more than a guess") } else { (Mark::NotSolvedYet, "the hand hardly ever comes here, and too few deals did") };
                not_good.push(marked(mark, text, line));
                None
            }
            None => None,
        };
        if here.is_some_and(|d| !d.visited_enough) {
            not_good.push(NotGood { line: Some(line.into()), ..NotGood::new(What::Decision, "too few deals came by here") });
        }
        self.of(here, moved, None, not_good)
    }

    /// Into the entries of decisions. `solved`: whether enough deals came by at one, by its path; None: it is not on the hand's first street.
    pub(super) fn put(&self, nodes: &mut [Value], solved: impl Fn(&str) -> Option<bool>) {
        for (entry, node) in decisions(nodes) {
            let quality = match solved(&entry.path) {
                Some(solved) => self.decision(&entry.path, solved),
                None => self.of(None, None, None, vec![NotGood::new(What::Decision, "play on a later street is not measured")]),
            };
            node["quality"] = json!(quality);
        }
    }
}

/// What keeps a hand from being settled, in words.
fn missing(look: &Look, setup: &HandSetup) -> Vec<String> {
    let too_few = || format!("fewer than {} hands", rounded(MIN_DEALS));
    let to_gain = || {
        let (least, most) = (two_digits(look.gain.at_least.max(0.0)), two_digits(look.gain.at_most));
        format!("all seats together can still gain {least} to {most}bb")
    };
    let moved = || match &look.farthest {
        Some(f) => format!("{} moved {:.1} points", spot_in_words(&f.line, setup), f.points),
        None => "nobody knows yet how far the play still moves".into(),
    };
    [(!look.enough_deals()).then(too_few), (!look.gain.is_small()).then(to_gain), (!look.stands_still()).then(moved)].into_iter().flatten().collect()
}

/// Where a solve that goes on until its hand has settled stands: how many hands, what its last look missed, and about how long it will take.
pub(super) fn settling(p: &theta_preflop::mc::Progress, learnt_before: u64, setup: &HandSetup) -> String {
    let mut said = vec![format!("{} hands", rounded(learnt_before + p.deals))];
    let settled = p.look.as_ref().is_some_and(Look::settled);
    said.extend(p.look.as_ref().filter(|l| !l.settled()).map(|l| format!("At the look at {}: {}", rounded(l.deals), missing(l, setup).join("; "))));
    match p.time_left_ms {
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

/// A small number with the two digits that count.
fn two_digits(x: f64) -> String {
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
    if strip(line).is_empty() { "the first decision" } else { line }
}

fn stopped() -> NotGood {
    NotGood::new(What::Stopped, "it was stopped")
}

fn marked(mark: Mark, text: &str, line: &str) -> NotGood {
    let what = match mark {
        Mark::NotSolvedYet => What::Decision,
        Mark::RareLine => What::RareLine,
    };
    NotGood { line: Some(line.into()), ..NotGood::new(what, text) }
}

fn more(iterations: u64, unit: &str) -> ToDo {
    ToDo { what: Do::SolveOn, text: format!("Solve on: about {} more {unit}", rounded(iterations)), accuracy: None, iterations: Some(iterations) }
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
pub(super) fn of_mc(solver: &McSolver, pot: Pot, factor: f64, stopped: bool, nodes: &mut [Value]) -> Quality {
    let hand = Sampled { setup: &solver.setup, accuracy: solver.accuracy.as_ref(), pot, factor, stopped, unsolved: solver.nodes[0].decision().is_some_and(|d| d.visits() == 0), measured_when: AT_THE_END };
    let street = solver.nodes[0].decision().map_or(0, |d| d.street);
    let by_path: std::collections::HashMap<String, bool> =
        solver.nodes.iter().filter_map(|n| Some((n.path_string(), n.decision().filter(|d| d.street == street)?.visited_enough()))).collect();
    hand.put(nodes, |line| by_path.get(line).copied());
    hand.hand()
}

/// Of a sampled hand in memory, its EVs in the engine's own unit.
pub(crate) fn of_solver(solver: &McSolver) -> Result<Quality, String> {
    let pot = Pot::of(&solver.setup, &solver.start_equity()?, &solver.nodes[0].path_string(), 1.0)?;
    Ok(of_mc(solver, pot, 1.0, false, &mut []))
}

/// Of a sampled hand by what its file says.
pub(crate) fn of_save(save: &theta_save::Save) -> Result<Quality, String> {
    let accuracy = theta_save::inputs::accuracy(&save.settings)?;
    let (setup, _) = theta_hrc::settings::hand_of(&save.settings)?;
    let root = save.nodes.first().map(|n| format_path(&n.actions)).unwrap_or_default();
    Ok(Sampled { setup: &setup, accuracy: accuracy.as_ref(), pot: Pot::of(&setup, &save.before(), &root, 1.0)?, factor: 1.0, stopped: false, unsolved: false, measured_when: WHEN_OPENED_WHOLE }.hand())
}

/// Of a hand of the enumerated engine, its EVs in the engine's own unit.
pub(crate) fn of_exact(solver: &Solver) -> Result<Quality, String> {
    let gains = (0..solver.setup.players()).map(|p| solver.exploitability(p)).collect::<Result<Vec<f64>, String>>()?;
    Ok(of_enumerated(&gains, &Pot::of(&solver.setup, &solver.start_equity()?, "", 1.0)?, solver.iterations, false, &mut []))
}

/// Of a hand of the enumerated engine, and of the decisions among `nodes`, whose rare lines are marked already. `gains`: each player's, as shown.
pub(super) fn of_enumerated(gains: &[f64], pot: &Pot, iterations: usize, cancelled: bool, nodes: &mut [Value]) -> Quality {
    // (A gain of a player just below 0 is rounding.)
    let largest = gains.iter().copied().fold(0.0, theta_runtime::gains::max64);
    let of = |not_good: Vec<NotGood>| {
        let of = |to_do| Quality::of(Measured { gain: Some(Gain::counted(Of::Hand, pot.pct(largest))), pot_value: Some(pot.value), not_good: not_good.clone(), to_do, ..Measured::default() });
        // (The gain falls about as the iterations grow.)
        let times = (pot.pct(largest) / quality::GOOD_GAIN_PCT).ceil().clamp(MORE_WHEN_ROUGH as f64, MORE_WHEN_NOT_CONVERGED as f64) as u64;
        of(Some(more(iterations.max(1) as u64 * times, "iterations")))
    };
    for (entry, node) in decisions(nodes) {
        let text = "the hand hardly ever comes here: solved for ranges that are no more than a guess";
        node["quality"] = json!(of(entry.mark.map(|_| marked(Mark::RareLine, text, &entry.path)).into_iter().collect()));
    }
    of(cancelled.then(stopped).into_iter().chain((iterations == 0).then(NotGood::not_solved)).collect())
}
