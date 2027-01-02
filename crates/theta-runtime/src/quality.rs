//! How good an answer is, in one form for every answer that holds a strategy or an EV: `quality` in its JSON, a line of its text, a note on its screen
//! (docs/design/answer_quality_2027-01.md).
//!
//! Whoever answers says what was measured ([`Measured`]); [`Quality::of`] makes the verdict of it, and nothing else does. What was not measured is never
//! called good, and a number that is none counts as not measured.
//!
//! The limits below are measured, not chosen: results/answer_quality_2027-01-01 compares answers of every accuracy with far better ones.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// What a gain is held against: where it is good depends on where the solve begins. (% of the pot; up to [`ROUGH_GAIN_PCT`] it is rough.)
/// A sampled hand before the flop has limits of its own ([`Gain::of_all_seats`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    /// The first decisions of a flop go on moving long after the gain is small: at 0.2 % one range was still 40 points off, at 0.1 % 23, at 0.05 % 5
    /// (results/sims_settled_2026-12-20).
    Flop,
    /// How often a range takes an action is then 2 points off on average, 4 at worst, and up to 1.6 % of hands show a main action that is wrong. At 0.5 % it
    /// is 4 and 7 points.
    TurnOrRiver,
    /// Three players and more after the flop.
    Multiway,
    /// Before the flop, every deal counted: at most 3 points off.
    Counted,
}

impl Limit {
    pub fn good(self) -> f64 {
        match self {
            Limit::Flop => 0.05,
            Limit::TurnOrRiver | Limit::Counted => 0.2,
            Limit::Multiway => 0.3,
        }
    }

    /// Of a board with so many cards.
    pub fn of_a_board(cards: usize) -> Limit {
        if cards > 3 {
            Limit::TurnOrRiver
        } else {
            Limit::Flop
        }
    }
}

/// Up to here a solve is rough: 6 points off on average, 9 at worst, a wrong main action for up to 10 % of hands. Above it up to 14 points.
pub const ROUGH_GAIN_PCT: f64 = 2.0;
/// A sampled hand is rough up to this many times the gain of a settled one, and at most up to [`ROUGH_GAIN_PCT`] for each player. (From good to rough it was 4
/// times when both were measured, by the largest gain of a player.)
pub const ROUGH_TIMES_SETTLED: f64 = 4.0;
/// A sampled solve is rough while no common decision's frequencies moved more than this for the last doubling of the deals, points: then it is 3 points off on
/// average, 11 for 19 decisions of 20, 23 at worst. Above it up to 55.
pub const ROUGH_MOVED_PP: f64 = 10.0;
/// Two actions of a hand are about equal when their EVs are nearer than this many times what one player could gain. Beyond it the better one was the worse one in truth for at
/// most 2.5 % of hands; without such a band for up to 20 %.
pub const ABOUT_EQUAL_TIMES: f64 = 3.0;

/// From the best to the worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Good,
    /// A hand that is played on after the flop: what is solved before it is good, and how well the play after it is solved nobody measured.
    GoodBeforeTheFlop,
    /// Which hands do what, not how often.
    Rough,
    NotMeasured,
    NotConverged,
}

impl Verdict {
    /// Of a number that is good up to `good` and rough up to `rough`; one that is no number: not measured.
    fn within(number: f64, good: f64, rough: f64) -> Verdict {
        match number {
            number if !number.is_finite() => Verdict::NotMeasured,
            number if number <= good => Verdict::Good,
            number if number <= rough => Verdict::Rough,
            _ => Verdict::NotConverged,
        }
    }

    /// The word of the line people read.
    fn word(self) -> &'static str {
        match self {
            Verdict::Good => "good",
            Verdict::GoodBeforeTheFlop => "good before the flop",
            Verdict::Rough => "rough",
            Verdict::NotMeasured => "not measured",
            Verdict::NotConverged => "not converged",
        }
    }
}

/// What a gain is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GainOf {
    /// The whole hand: % of the pot it began with.
    Hand,
    /// What comes from this decision on: % of the pot there.
    Decision,
    /// The whole hand, all players together: % of the pot it began with.
    AllSeats,
    /// The same by playing otherwise before the flop only: the play after it stays as it is.
    AllSeatsBeforeTheFlop,
}

/// On which side of the truth a measured gain is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Bound {
    AtMost,
    AtLeast,
}

/// What a player could still win by playing otherwise while the others stay as they are, % of the pot: the largest of the players', or their sum.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gain {
    pub of: GainOf,
    pub pct: f64,
    /// Up to here it is good, and up to there rough.
    pub good_pct: f64,
    pub rough_pct: f64,
    /// The same gain in big blinds, of a sampled measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bb: Option<f64>,
    /// Of a sampled measure, which knows the gain by a bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<Bound>,
}

impl Gain {
    pub fn new(of: GainOf, limit: Limit, pct: f64) -> Gain {
        Gain {
            of,
            pct,
            good_pct: limit.good(),
            rough_pct: ROUGH_GAIN_PCT,
            bb: None,
            bound: None,
        }
    }

    fn in_words(&self) -> String {
        let (who, pot) = match self.of {
            GainOf::Hand => ("a player", "the pot"),
            GainOf::Decision => ("a player", "the pot here"),
            GainOf::AllSeats | GainOf::AllSeatsBeforeTheFlop => ("all players together", "the pot"),
        };
        let bound = match self.bound {
            Some(Bound::AtMost) => "at most ",
            Some(Bound::AtLeast) => "at least ",
            None => "",
        };
        let (bb, pct) = (
            self.bb.map(|bb| format!("{}bb, ", digits(bb))),
            pct(self.pct),
        );
        let bb = bb.unwrap_or_default();
        let when = match self.of {
            GainOf::AllSeatsBeforeTheFlop => " before the flop",
            _ => "",
        };
        format!("{who} could still win {bound}{bb}{pct} of {pot} by playing otherwise{when}")
    }
}

/// What was measured of a sampled hand, all its `players` together, in big blinds: a gain that is surely between two bounds.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub of: GainOf,
    pub at_least_bb: f64,
    pub at_most_bb: f64,
    /// The gain of a hand that is settled.
    pub settled_bb: f64,
    /// A big blind, % of the pot.
    pub big_blind_pct: f64,
    pub players: usize,
}

impl Bounds {
    /// The gain, where a bound proves something. None: the limits lie between the two, and more new deals would have to tell.
    pub fn proven(&self) -> Option<Gain> {
        let good_pct = self.settled_bb * self.big_blind_pct;
        // (A settled hand is never less than good: in a small pot its gain can be more than the ceiling.)
        let rough_pct = (ROUGH_TIMES_SETTLED * good_pct)
            .min(ROUGH_GAIN_PCT * self.players as f64)
            .max(good_pct);
        let gain = |bb: f64, bound| Gain {
            of: self.of,
            pct: bb * self.big_blind_pct,
            good_pct,
            rough_pct,
            bb: Some(bb),
            bound: Some(bound),
        };
        let at_most = gain(self.at_most_bb.max(0.0), Bound::AtMost);
        let at_least = gain(self.at_least_bb, Bound::AtLeast);
        if at_most.pct <= rough_pct && self.at_most_bb.is_finite() {
            Some(at_most)
        } else {
            Some(at_least).filter(|gain| gain.pct > rough_pct)
        }
    }
}

/// Why a gain is not known where no measure was taken.
pub const NOBODY_MEASURED: &str = "nobody has measured how much a player could still win";

/// Why it has no share of the pot: every place pays the same.
pub const POT_WORTH_NOTHING: &str =
    "the pot is worth nothing to the players here, so what they could still win is no share of it";

/// How much a player could still win: a number, or why there is none.
#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    Gain(Gain),
    NotMeasured(String),
    /// Measured after a short solve, and so briefly that nothing is proven: the solve is rough at best, by how far its frequencies moved.
    MeasuredBriefly(String),
}

impl Known {
    /// The largest gain of a player, % of the pot; None: nobody measured it.
    pub fn of(of: GainOf, limit: Limit, pct: Option<f64>) -> Known {
        let measured = pct.map(|pct| Known::Gain(Gain::new(of, limit, pct)));
        measured.unwrap_or_else(|| Known::NotMeasured(NOBODY_MEASURED.into()))
    }

    /// A number that is none (NaN, infinite) is no measure.
    fn gain(&self) -> Result<Gain, &str> {
        match self {
            Known::Gain(gain) if gain.pct.is_finite() => Ok(*gain),
            Known::Gain(_) => Err("what a player could still win came out as no number"),
            Known::NotMeasured(why) | Known::MeasuredBriefly(why) => Err(why),
        }
    }
}

/// Whether the frequencies have settled.
#[derive(Clone, Debug, PartialEq)]
pub enum Settled {
    /// The gain says it: every deal was counted.
    ByTheGain,
    Moved(Moved),
    /// The strategies come from sampled deals, and nobody knows how far they still move.
    NotMeasured,
}

/// Whether a sampled solve before the flop has settled, by the rule it stops by itself with (theta-preflop's `mc::settled`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StopRule {
    /// Only where the hands have just doubled: between two doublings nobody knows how far the play moves over one (`missing` says so).
    pub settled: bool,
    /// The hands dealt so far.
    pub deals: u64,
    /// What all seats together can still gain by playing otherwise before the flop lies between these two (the upper one has a margin for the noise of the
    /// measure); big blinds. The play after the flop stays as it is: how good that is, this does not say.
    pub gain_at_least_bb: f64,
    pub gain_at_most_bb: f64,
    /// By which part of the rule the play stood still when the hands last doubled. None: it still moves, or nobody knows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub still: Option<Still>,
    /// What keeps it from being settled, each in a few words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// Why a sampled hand's play counts as standing still.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Still {
    pub by: StillBy,
    /// The same in words.
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StillBy {
    /// No common decision moved far.
    Frequencies,
    /// Some did, but the move is worth next to nothing there.
    Worth,
}

/// How far a sampled solve's frequencies moved the last time its deals doubled: the largest at a common decision. While some decision does not stand
/// still it is the largest of those: a move that is worth next to nothing does not count beside one that is worth something.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    /// Points of a range's frequency.
    pub pp: f64,
    /// Under this it stands still, whatever the move is worth.
    pub target_pp: f64,
    /// It counts as standing still: it moved less than that, or for next to nothing (the rule a sampled solve stops by itself with).
    #[serde(default)]
    pub still: bool,
    /// The decision.
    pub line: String,
    /// It moved while the hands doubled to so many: later ones are not in it. None: nobody knows (a file from before this was kept).
    #[serde(default)]
    pub doubled_at: Option<u64>,
}

impl Moved {
    /// Over which hands it moved (" from 17.5 to 35 million hands").
    fn over(&self) -> String {
        let Some(end) = self.doubled_at else { return String::new() };
        let digits = |hands: f64| format!("{}", (hands * 10.0).round() / 10.0);
        let (from, to) = (end as f64 / 2.0, end as f64);
        if to >= 2e6 {
            format!(" from {} to {} million hands", digits(from / 1e6), digits(to / 1e6))
        } else {
            format!(" from {:.0} to {to:.0} hands", from)
        }
    }

    /// `target_pp`: that of a settled hand.
    pub fn at(line: &str, pp: f64, target_pp: f64, still: bool, doubled_at: Option<u64>) -> Moved {
        Moved {
            pp,
            target_pp,
            still,
            line: line.into(),
            doubled_at,
        }
    }
}

/// What of an answer is not good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// All of it.
    Hand,
    /// One decision.
    Decision,
    /// Some hands at a decision.
    Hands,
    /// A decision that is solved, for ranges that hardly ever come there.
    RareLine,
    /// The EVs against a player model: nobody measured how far they are off.
    Model,
    /// The strategies are not those of the spot as it is now.
    Stale,
    /// It was stopped before it was as good as asked.
    Stopped,
    /// How well the play after the flop is solved, where only the gain before it was measured.
    LaterStreets,
    /// A sampled hand was solved and measured too briefly to prove how much the players could still win.
    MeasuredBriefly,
    /// A sampled hand that is good before the flop after fewer hands than a solve deals that stops by itself: it is not finished.
    FewerHands,
    /// Nobody can measure it there, and the text says why.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotGood {
    pub what: Problem,
    /// In words.
    pub text: String,
    /// The decision, as the answer names its lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// As a range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hands: Option<String>,
}

impl NotGood {
    pub fn new(what: Problem, text: impl Into<String>) -> NotGood {
        NotGood {
            what,
            text: text.into(),
            line: None,
            hands: None,
        }
    }

    /// Of a tree that was built and not solved.
    pub const NOT_SOLVED: &'static str =
        "nothing was solved yet: every hand takes every action equally often";

    /// EVs against the player model that `player` plays as (the seat: a model's name is the call's own, and no part of what was solved). Two solves that are both exact can differ by more than a tenth of the pot there: what a model does where the
    /// solution is indifferent is up to chance.
    pub fn model(player: &str) -> NotGood {
        NotGood::new(
            Problem::Model,
            format!("how far the EVs against the player model of {player} are off is not measured"),
        )
    }

    /// The best verdict an answer with it can have. (With [`Problem::LaterStreets`] and nothing else: [`Verdict::GoodBeforeTheFlop`].)
    fn at_best(&self) -> Verdict {
        match self.what {
            Problem::Hand | Problem::Decision => Verdict::NotConverged,
            Problem::Stale | Problem::Unknown | Problem::LaterStreets | Problem::Model => {
                Verdict::NotMeasured
            }
            Problem::Hands | Problem::RareLine | Problem::MeasuredBriefly => Verdict::Rough,
            Problem::Stopped | Problem::FewerHands => Verdict::Good,
        }
    }
}

/// What helps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Help {
    /// Go on with the solve.
    SolveOn,
    /// Solve from this decision on.
    SolveSpot,
    /// Solve: there is no measured one yet.
    Measure,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToDo {
    #[serde(rename = "do")]
    pub what: Help,
    pub text: String,
    /// After the flop: to this accuracy, % of the pot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<f64>,
    /// Before it: this many more deals or iterations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u64>,
}

impl ToDo {
    /// Solve the whole spot on to `accuracy`, % of the pot.
    pub fn solve_on_to(accuracy: f64) -> ToDo {
        ToDo {
            what: Help::SolveOn,
            text: format!("Solve on to {} of the pot", pct(accuracy)),
            accuracy: Some(accuracy),
            iterations: None,
        }
    }
}

/// What is known of an answer: all that [`Quality::of`] goes by.
#[derive(Clone, Debug)]
pub struct Measured {
    pub gain: Known,
    /// What one player could still win at most, % of the pot, where `gain` is of all together.
    pub one_player_pct: Option<f64>,
    pub settled: Settled,
    /// Of a whole hand that was sampled before the flop.
    pub stop_rule: Option<StopRule>,
    /// What the pot of the gain is worth in the unit of the EVs.
    pub pot_value: Option<f64>,
    /// How far the gap between two EVs of a hand can be off by the deals it had, in the unit of the EVs.
    pub ev_noise: Option<f64>,
    pub not_good: Vec<NotGood>,
    /// What would help, if it is not good.
    pub to_do: Option<ToDo>,
}

impl From<Known> for Measured {
    fn from(gain: Known) -> Measured {
        Measured {
            gain,
            one_player_pct: None,
            settled: Settled::ByTheGain,
            stop_rule: None,
            pot_value: None,
            ev_noise: None,
            not_good: vec![],
            to_do: None,
        }
    }
}

/// What an answer can say of a loss ([`Quality::tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It is there, or it is none.
    Sure,
    /// Within what the answer can tell apart.
    AboutEqual,
    /// Nobody knows how far the EVs are off.
    NotMeasured,
}

/// How good an answer is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Quality {
    pub verdict: Verdict,
    /// The line people read.
    pub text: String,
    pub gain: Option<Gain>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moved: Option<Moved>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled: Option<StopRule>,
    /// Two actions of a hand whose EVs are nearer than this are about equal; in the unit of the EVs. None: not measured, which is not "any two are".
    pub about_equal_ev: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_good: Vec<NotGood>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_do: Option<ToDo>,
}

/// Places behind the point at most: what is smaller than they show is as good as nothing.
const MOST_PLACES: f64 = 6.0;

/// How many places behind the point show two digits that count of `x`, which is not below 0.
pub fn places(number: f64) -> usize {
    (1.0 - number.log10().floor()).clamp(0.0, MOST_PLACES) as usize
}

/// A number with two digits that count, without zeros at its end.
fn digits(number: f64) -> String {
    let text = format!("{number:.*}", places(number));
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').into(),
        false => text,
    }
}

/// A measured share of the pot as people read it, in percent: two digits that count (the app's `potPct`, web/app/js/problem.js).
pub fn pct(number: f64) -> String {
    let number = number.max(0.0);
    if number < 0.001 {
        return if number == 0.0 {
            "0%".into()
        } else {
            "<0.001%".into()
        };
    }
    format!("{}%", digits(number))
}

impl Quality {
    pub fn of(measured: Measured) -> Quality {
        let gain = measured.gain.gain();
        // (Why it is not measured is the first thing that is not good.)
        let (without, problem) = match &measured.gain {
            Known::MeasuredBriefly(_) => (Verdict::Rough, Problem::MeasuredBriefly),
            _ => (Verdict::NotMeasured, Problem::Unknown),
        };
        let why = gain.err().map(|why| NotGood::new(problem, why));
        let not_good: Vec<NotGood> = why.into_iter().chain(measured.not_good).collect();
        let of_gain = gain.map_or(without, |gain| {
            Verdict::within(gain.pct, gain.good_pct, gain.rough_pct)
        });
        let of_moved = match &measured.settled {
            Settled::ByTheGain => Verdict::Good,
            Settled::Moved(moved) if moved.still => Verdict::Good,
            Settled::Moved(moved) => Verdict::within(moved.pp, moved.target_pp, ROUGH_MOVED_PP).max(Verdict::Rough),
            Settled::NotMeasured => Verdict::NotMeasured,
        };
        let parts: Vec<Verdict> = not_good
            .iter()
            .map(NotGood::at_best)
            .chain([of_gain, of_moved])
            .collect();
        let not_later = not_good
            .iter()
            .filter(|problem| problem.what != Problem::LaterStreets);
        let of_the_rest = not_later.map(NotGood::at_best).chain([of_gain, of_moved]);
        let rest_is_good = of_the_rest.max() == Some(Verdict::Good);
        let verdict = match *parts.iter().max().expect("two at least") {
            Verdict::NotMeasured if rest_is_good => Verdict::GoodBeforeTheFlop,
            verdict => verdict,
        };
        let good = verdict == Verdict::Good;
        // Where anything is not measured, nobody knows which EVs are apart.
        let known = !parts.contains(&Verdict::NotMeasured);
        let times = gain
            .ok()
            .zip(measured.pot_value)
            .map(|(gain, pot)| (measured.one_player_pct.unwrap_or(gain.pct).max(0.0), pot))
            .map(|(gain, pot)| ABOUT_EQUAL_TIMES * gain / 100.0 * pot);
        let about_equal_ev = times
            .filter(|apart| known && apart.is_finite())
            .map(|apart| apart.max(measured.ev_noise.unwrap_or(0.0)));
        let mut not_good = if good { vec![] } else { not_good };
        // (Anywhere else the verdict says already that it is not finished.)
        not_good.retain(|problem| problem.what != Problem::FewerHands || rest_is_good);
        let to_do = measured.to_do.filter(|_| !rest_is_good);

        let mut said: Vec<String> = vec![];
        if let Ok(gain) = gain {
            said.push(gain.in_words());
        }
        match &measured.settled {
            Settled::ByTheGain => {}
            Settled::Moved(moved) => said.push(format!(
                "frequencies moved up to {:.0} points{}",
                moved.pp,
                moved.over()
            )),
            Settled::NotMeasured => {
                said.push("how far the frequencies still move is not measured".into())
            }
        }
        if let Some(rule) = measured.stop_rule.as_ref().filter(|rule| !rule.settled) {
            said.push(format!("not settled yet: {}", rule.missing.join(", ")));
        }
        if let Some(rule) = measured.stop_rule.as_ref().filter(|rule| rule.settled) {
            said.extend(rule.still.iter().filter(|still| still.by == StillBy::Worth).map(|still| format!("settled: {}", still.text)));
        }
        said.extend(not_good.iter().map(|problem| problem.text.clone()));
        let mut text = format!("quality: {}: {}", verdict.word(), said.join("; "));
        if let Some(help) = &to_do {
            text.push_str(&format!(". {}", help.text));
        }
        let moved = match measured.settled {
            Settled::Moved(moved) => Some(moved),
            _ => None,
        };
        Quality {
            verdict,
            text,
            gain: gain.ok(),
            moved,
            settled: measured.stop_rule,
            about_equal_ev,
            not_good,
            to_do,
        }
    }

    /// What an answer says of itself ([`Quality::put`]); None: nothing.
    pub fn said_by(answer: &Value) -> Option<Quality> {
        #[derive(Deserialize)]
        struct Said {
            quality: Option<Quality>,
        }
        Said::deserialize(answer).ok()?.quality
    }

    /// Takes what an answer and its parts say of themselves out of it, to hold it against one that knows more or less of how it was solved: how far the
    /// strategies moved a session knows and a run from a file does not, and an `.hrcz` has no place for what was measured.
    pub fn take_out(answer: &mut Value) {
        match answer {
            Value::Object(fields) => {
                fields.remove("quality");
                fields.remove("quality.json");
                fields.values_mut().for_each(Quality::take_out);
            }
            Value::Array(list) => list.iter_mut().for_each(Quality::take_out),
            _ => {}
        }
    }

    /// Of an answer nobody measured; `why` in words.
    pub fn not_measured(why: &str) -> Quality {
        Quality::of(Known::NotMeasured(why.into()).into())
    }

    /// Of the larger gain of a solve that somebody else measured, % of the pot; None: nobody did.
    pub fn of_gain(limit: Limit, pct: Option<f64>) -> Quality {
        Quality::of(Known::of(GainOf::Hand, limit, pct).into())
    }

    /// Of an answer made of several, each with its name: the worst of them, which is named. Not measured where there is none.
    pub fn worst_of(parts: impl IntoIterator<Item = (String, Quality)>) -> Quality {
        let held = |quality: &Quality| quality.gain.map_or(f64::INFINITY, |gain| gain.pct);
        let Some((name, mut worst)) = parts.into_iter().max_by(|(_, one), (_, other)| {
            one.verdict
                .cmp(&other.verdict)
                .then(held(one).total_cmp(&held(other)))
        }) else {
            return Quality::not_measured("there is no solve to measure");
        };
        worst.text = worst.text.replacen(
            "quality: ",
            &format!("quality (the least good: {name}): "),
            1,
        );
        worst
    }

    /// With its EVs in another unit, `times` as large.
    pub fn in_units(mut self, times: f64) -> Quality {
        self.about_equal_ev = self
            .about_equal_ev
            .map(|apart| apart * times)
            .filter(|apart| apart.is_finite());
        self
    }

    /// What can be said of a loss this large, in the unit of the EVs: the one rule of what is about equal. My hands, Practice and every grade go by it.
    pub fn tell(&self, loss: f64) -> Told {
        match self.about_equal_ev {
            _ if loss <= 0.0 => Told::Sure,
            _ if loss.is_nan() => Told::NotMeasured,
            None => Told::NotMeasured,
            Some(apart) if loss <= apart => Told::AboutEqual,
            Some(_) => Told::Sure,
        }
    }

    /// Whether the answer says that a loss this large is about equal. (Never where nothing was measured: [`Quality::tell`].)
    pub fn too_close(&self, loss: f64) -> bool {
        self.tell(loss) == Told::AboutEqual
    }

    /// Into an answer: `quality` in its JSON, its line in the text, first where it is not good and last where it is.
    pub fn put(&self, answer: &mut Value, text: &mut String) {
        answer["quality"] = json!(self);
        self.say(text);
    }

    /// Its line into the text of an answer. A text that is JSON stays JSON: it has `quality` first.
    pub fn say(&self, text: &mut String) {
        if let Some(rest) = text
            .strip_prefix("{\n")
            .filter(|_| serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok())
        {
            // (Put in as text: read and written again, a number could change in its last digit.)
            let own = serde_json::to_string_pretty(self)
                .expect("a plain struct")
                .replace('\n', "\n  ");
            *text = format!("{{\n  \"quality\": {own},\n{rest}");
            return;
        }
        *text = match (self.verdict, text.is_empty()) {
            (_, true) => self.text.clone(),
            (Verdict::Good, _) => format!("{text}\n{}", self.text),
            _ => format!("{}\n{text}", self.text),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measured(pct: f64) -> Measured {
        Measured {
            pot_value: Some(10.0),
            ..Known::Gain(Gain::new(GainOf::Hand, Limit::TurnOrRiver, pct)).into()
        }
    }

    fn of_gain(pct: f64) -> Quality {
        Quality::of(measured(pct))
    }

    /// A text that is JSON can still be read as JSON, its numbers untouched.
    #[test]
    fn a_json_text_stays_json() {
        let mut text = serde_json::to_string_pretty(&json!({"ev": 0.1, "n": [1, 2]})).unwrap();
        let rest = text[1..].to_string();
        of_gain(3.0).say(&mut text);
        assert!(
            text.ends_with(&rest) && text.starts_with("{\n  \"quality\": {"),
            "{text}"
        );
        assert_eq!(
            Quality::said_by(&serde_json::from_str(&text).unwrap()),
            Some(of_gain(3.0))
        );
    }

    #[test]
    fn a_gain_gives_the_verdict() {
        for (pct, verdict) in [
            (0.0, Verdict::Good),
            (0.2, Verdict::Good),
            (0.21, Verdict::Rough),
            (ROUGH_GAIN_PCT, Verdict::Rough),
            (2.01, Verdict::NotConverged),
        ] {
            assert_eq!(of_gain(pct).verdict, verdict, "{pct}");
        }
        assert!((of_gain(0.4).about_equal_ev.unwrap() - 0.12).abs() < 1e-12);
        assert_eq!(
            of_gain(1.0).text,
            "quality: rough: a player could still win 1% of the pot by playing otherwise"
        );
    }

    /// The one rule that must not break: what nobody measured, and what is no number, is not good.
    #[test]
    fn what_was_measured_briefly_is_rough_at_best() {
        let said = |settled| {
            Quality::of(Measured {
                gain: Known::MeasuredBriefly("too few".into()),
                one_player_pct: None,
                settled,
                pot_value: None,
                ev_noise: None,
                not_good: vec![],
                to_do: None,
                stop_rule: None,
            })
            .verdict
        };
        let moved = |pp: f64| Settled::Moved(Moved::at("", pp, 1.5, pp <= 1.5, None));
        assert_eq!(said(moved(1.0)), Verdict::Rough);
        assert_eq!(said(moved(2.0 * ROUGH_MOVED_PP)), Verdict::NotConverged);
        assert_eq!(said(Settled::NotMeasured), Verdict::NotMeasured);
    }

    #[test]
    fn what_was_not_measured_is_never_good() {
        let unknown = Quality::not_measured("nobody did");
        assert_eq!(
            (unknown.verdict, unknown.text.as_str()),
            (Verdict::NotMeasured, "quality: not measured: nobody did")
        );
        for bad in [f64::NAN, f64::INFINITY] {
            let q = of_gain(bad);
            assert_eq!(
                (q.verdict, q.gain, q.about_equal_ev),
                (Verdict::NotMeasured, None, None)
            );
        }
        let sampled = |moved: Option<f64>| {
            let settled = moved.map_or(Settled::NotMeasured, |pp| {
                Settled::Moved(Moved::at("", pp, 3.0, pp <= 3.0, None))
            });
            Quality::of(Measured {
                settled,
                ..measured(0.01)
            })
            .verdict
        };
        assert_eq!(
            [Some(3.0), Some(9.0), Some(20.0), None, Some(f64::NAN)].map(sampled),
            [
                Verdict::Good,
                Verdict::Rough,
                Verdict::NotConverged,
                Verdict::NotMeasured,
                Verdict::NotMeasured
            ]
        );
    }

    /// What a loss is called: about equal is something an answer says, never what it does not know.
    #[test]
    fn a_loss_nobody_can_judge_is_not_about_equal() {
        let solved = of_gain(1.0);
        assert_eq!(
            [0.0, 0.2, 0.4, f64::NAN].map(|x| solved.tell(x)),
            [Told::Sure, Told::AboutEqual, Told::Sure, Told::NotMeasured]
        );
        let unknown = Quality::not_measured("nobody did");
        assert!(unknown.tell(0.2) == Told::NotMeasured && !unknown.too_close(0.2));
        // A gain of 0 against a model says nothing of the EVs.
        let model = Quality::of(Measured {
            not_good: vec![NotGood::model("SB")],
            ..measured(0.0)
        });
        assert_eq!(
            (model.verdict, model.about_equal_ev, model.tell(0.2)),
            (Verdict::NotMeasured, None, Told::NotMeasured)
        );
    }

    #[test]
    fn a_share_of_the_pot_has_two_digits_that_count() {
        assert_eq!(
            [0.0, 1e-300, 0.0349, 12.0].map(digits),
            ["0", "0", "0.035", "12"]
        );
        assert_eq!(
            [0.0, 0.0004, 0.025, 0.2, 1.24, 9.96, 37.5].map(pct),
            ["0%", "<0.001%", "0.025%", "0.2%", "1.2%", "10%", "38%"]
        );
    }

    #[test]
    fn a_sampled_gain_counts_where_a_bound_proves_it() {
        // (A pot of a big blind: % of it are hundredths of one.)
        let bounds = |at_least: f64, at_most: f64, settled: f64, players| Bounds {
            of: GainOf::AllSeats,
            at_least_bb: at_least / 100.0,
            at_most_bb: at_most / 100.0,
            settled_bb: settled / 100.0,
            big_blind_pct: 100.0,
            players,
        };
        let of = |at_least, at_most| {
            let gain = bounds(at_least, at_most, 0.4, 2).proven()?;
            Some(Quality::of(Known::Gain(gain).into()))
        };
        let verdict = |at_least, at_most| of(at_least, at_most).map(|q| q.verdict);
        assert_eq!(verdict(0.1, 0.4), Some(Verdict::Good));
        assert_eq!(verdict(0.1, 1.6), Some(Verdict::Rough));
        assert_eq!(verdict(1.7, 9.0), Some(Verdict::NotConverged));
        assert_eq!(
            (verdict(0.1, 1.7), verdict(f64::NAN, f64::NAN)),
            (None, None)
        );
        // In a small pot 4 times the settled gain would be 27 %.
        let in_a_small_pot = bounds(7.0, 9.0, 6.7, 3).proven().unwrap();
        assert_eq!(
            (in_a_small_pot.rough_pct, in_a_small_pot.bound),
            (6.7, Some(Bound::AtLeast))
        );
        let text = of(1.7, 9.0).unwrap().text;
        assert!(
            text.contains("all players together could still win at least 0.017bb, 1.7% of the pot"),
            "{text}"
        );
    }

    #[test]
    fn what_is_not_good_caps_the_verdict_and_is_said() {
        let with = |what| {
            Quality::of(Measured {
                not_good: vec![NotGood::new(what, "so it is")],
                to_do: Some(ToDo::solve_on_to(0.2)),
                ..measured(0.1)
            })
        };
        assert_eq!(
            [Problem::Hand, Problem::Stale, Problem::Model].map(|w| with(w).verdict),
            [
                Verdict::NotConverged,
                Verdict::NotMeasured,
                Verdict::NotMeasured
            ]
        );
        assert!(with(Problem::Hands)
            .text
            .ends_with("; so it is. Solve on to 0.2% of the pot"));
        // Stopped, and as good as anybody needs: nothing to say, nothing to do.
        let stopped = with(Problem::Stopped);
        assert_eq!(
            (stopped.verdict, stopped.not_good.len(), stopped.to_do),
            (Verdict::Good, 0, None)
        );
    }

    #[test]
    fn it_stands_first_when_it_is_not_good() {
        let put = |pct: f64| {
            let (mut json, mut text) = (json!({"ev": 1}), "ev 1".to_string());
            of_gain(pct).put(&mut json, &mut text);
            assert!(json["quality"]["verdict"].is_string());
            text
        };
        assert!(
            put(5.0).starts_with("quality: not converged")
                && put(0.1).starts_with("ev 1\nquality: good")
        );
    }

    /// A hand that is played on and good before the flop is neither good nor unknown; where anything else is not good it is not measured.
    #[test]
    fn good_before_the_flop_is_a_verdict_of_its_own() {
        let played_on = |gain: f64, moved: f64| {
            Quality::of(Measured {
                settled: Settled::Moved(Moved::at("", moved, 1.5, moved <= 1.5, None)),
                not_good: vec![NotGood::new(Problem::LaterStreets, "so it is")],
                to_do: Some(ToDo::solve_on_to(0.2)),
                ..measured(gain)
            })
        };
        let settled = played_on(0.1, 1.0);
        assert_eq!(settled.verdict, Verdict::GoodBeforeTheFlop);
        assert_eq!((settled.about_equal_ev, settled.to_do), (None, None));
        assert_eq!(played_on(0.1, 2.0).verdict, Verdict::NotMeasured);
        assert_eq!(played_on(1.0, 1.0).verdict, Verdict::NotMeasured);
        assert_eq!(played_on(3.0, 1.0).verdict, Verdict::NotConverged);
    }
}
