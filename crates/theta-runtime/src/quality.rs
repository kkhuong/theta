//! How good an answer is, in one form for every answer that holds a strategy or an EV: `quality` in its JSON, a line of its text, a note on its screen
//! (docs/design/answer_quality_2027-01.md).
//!
//! Whoever answers says what was measured ([`Measured`]); [`Quality::of`] makes the verdict of it, and nothing else does. What was not measured is never
//! called good, and a number that is none counts as not measured.
//!
//! The limits below are measured, not chosen: results/answer_quality_2027-01-01 compares answers of every accuracy with far better ones.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// A solve is good when no player can win more than this by playing otherwise, % of the pot. How often a range takes an action is then 2 points off on
/// average, 4 at worst, and up to 1.6 % of hands show a main action that is wrong. It takes 1.1 to 2 times as long as 0.5 %, where it is 4 and 7 points.
pub const GOOD_GAIN_PCT: f64 = 0.2;
/// The same for a gain that was sampled. Before the flop how far the frequencies moved ([`GOOD_MOVED_PP`]) says what they are worth, and the error alone of a gain
/// with betting after the flop is over [`GOOD_GAIN_PCT`].
pub const GOOD_SAMPLED_GAIN_PCT: f64 = 0.5;
/// Up to here it is rough: 6 points off on average, 9 at worst, a wrong main action for up to 10 % of hands. Above it up to 14 points.
pub const ROUGH_GAIN_PCT: f64 = 2.0;
/// A sampled solve is good when no common decision's frequencies moved more than this for the last doubling of the deals, points: they were then at most 5 off.
/// Before the flop the gain alone says too little: many plays are worth nearly the same there, and a solve nobody can win 0.1 % against was 40 points off.
pub const GOOD_MOVED_PP: f64 = 5.0;
/// Up to here it is rough: at most 12 points off. Above it up to 33.
pub const ROUGH_MOVED_PP: f64 = 10.0;
/// Two actions of a hand are about equal when their EVs are nearer than this many times the gain. Beyond it the better one was the worse one in truth for at
/// most 2.5 % of hands; without such a band for up to 20 %.
pub const ABOUT_EQUAL_TIMES: f64 = 3.0;

/// How far an EV against a player model moves with which of many equally good strategies the model was fitted to, % of the pot.
pub const MODEL_EV_PCT: f64 = 3.0;

/// From the best to the worst.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Good,
    /// Which hands do what, not how often.
    Rough,
    NotMeasured,
    NotConverged,
}

impl Verdict {
    /// Of a number that is good up to `good` and rough up to `rough`; none, or none that is a number: not measured.
    fn within(x: Option<f64>, good: f64, rough: f64) -> Verdict {
        match x.filter(|x| x.is_finite()) {
            None => Verdict::NotMeasured,
            Some(x) if x <= good => Verdict::Good,
            Some(x) if x <= rough => Verdict::Rough,
            Some(_) => Verdict::NotConverged,
        }
    }

    /// The word of the line people read.
    fn word(self) -> &'static str {
        match self {
            Verdict::Good => "good",
            Verdict::Rough => "rough",
            Verdict::NotMeasured => "not measured",
            Verdict::NotConverged => "not converged",
        }
    }
}

/// What a gain is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Of {
    /// The whole hand: % of the pot it began with.
    Hand,
    /// What comes from this decision on: % of the pot there.
    Decision,
}

/// What a player could still win by playing otherwise while the others stay as they are: the largest of the players', % of the pot.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gain {
    pub of: Of,
    pub pct: f64,
    /// Of a sampled measure: its standard error. The verdict goes by two of them more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_pct: Option<f64>,
    /// What the solve was to reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_pct: Option<f64>,
}

impl Gain {
    pub fn counted(of: Of, pct: f64) -> Gain {
        Gain { of, pct, error_pct: None, target_pct: None }
    }

    /// The number the limits are for.
    fn held(&self) -> f64 {
        self.pct + 2.0 * self.error_pct.unwrap_or(0.0)
    }
}

/// How far a sampled solve's frequencies still moved over the second half of its deals: the largest at a common decision.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    /// Points of a range's frequency.
    pub pp: f64,
    /// Up to here it is good ([`GOOD_MOVED_PP`]).
    pub target_pp: f64,
    /// The decision.
    pub line: String,
}

impl Moved {
    pub fn at(line: &str, pp: f64) -> Moved {
        Moved { pp, target_pp: GOOD_MOVED_PP, line: line.into() }
    }
}

/// Whether a sampled solve before the flop has settled, by the rule it stops by itself with (theta-preflop's `mc::settled`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settled {
    pub settled: bool,
    /// The hands dealt so far.
    pub deals: u64,
    /// What all seats together can still gain lies between these two, but for the noise of the measure; big blinds.
    pub gain_at_least_bb: f64,
    pub gain_at_most_bb: f64,
    /// What keeps it from being settled, each in a few words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// What of an answer is not good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// All of it.
    Hand,
    /// One decision.
    Decision,
    /// Some hands at a decision.
    Hands,
    /// A decision that is solved, for ranges that hardly ever come there.
    RareLine,
    /// The EVs against a player model.
    Model,
    /// The strategies are not those of the spot as it is now.
    Stale,
    /// It was stopped before it was as good as asked.
    Stopped,
    /// Nobody can measure it there, and the text says why.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NotGood {
    pub what: What,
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
    pub fn new(what: What, text: impl Into<String>) -> NotGood {
        NotGood { what, text: text.into(), line: None, hands: None }
    }

    /// A tree that was built and not solved.
    pub fn not_solved() -> NotGood {
        NotGood::new(What::Unknown, "nothing was solved yet: every hand takes every action equally often")
    }

    /// The best verdict an answer with it can have.
    fn at_best(&self) -> Verdict {
        match self.what {
            What::Hand | What::Decision => Verdict::NotConverged,
            What::Stale | What::Unknown => Verdict::NotMeasured,
            What::Hands | What::RareLine | What::Model => Verdict::Rough,
            What::Stopped => Verdict::Good,
        }
    }
}

/// What helps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Do {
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
    pub what: Do,
    pub text: String,
    /// After the flop: to this accuracy, % of the pot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accuracy: Option<f64>,
    /// Before it: this many more deals or iterations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<u64>,
}

/// What is known of an answer: all that [`Quality::of`] goes by.
#[derive(Clone, Debug, Default)]
pub struct Measured {
    pub gain: Option<Gain>,
    /// Some where the strategies come from sampled deals, which need it: None in it where it was not measured.
    pub sampled: Option<Option<Moved>>,
    /// What the pot of the gain is worth in the unit of the EVs.
    pub pot_value: Option<f64>,
    /// An EV noise that is known otherwise than by the gain, in the unit of the EVs.
    pub ev_noise: Option<f64>,
    /// Of a whole hand that was sampled before the flop.
    pub settled: Option<Settled>,
    pub not_good: Vec<NotGood>,
    /// What would help, if it is not good.
    pub to_do: Option<ToDo>,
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
    pub settled: Option<Settled>,
    /// Two actions of a hand whose EVs are nearer than this are about equal; in the unit of the EVs.
    pub about_equal_ev: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_good: Vec<NotGood>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_do: Option<ToDo>,
}

/// Percent as people read it: two digits that count.
pub fn pct(x: f64) -> String {
    match x.abs() {
        a if a >= 10.0 => format!("{x:.0} %"),
        a if a >= 1.0 => format!("{x:.1} %"),
        a if a >= 0.01 || a == 0.0 => format!("{x:.2} %"),
        _ => "under 0.01 %".into(),
    }
}

impl Quality {
    pub fn of(m: Measured) -> Quality {
        // (A number that is none is no measure.)
        let gain = m.gain.filter(|g| g.held().is_finite());
        let good = if gain.is_some_and(|g| g.error_pct.is_some()) { GOOD_SAMPLED_GAIN_PCT } else { GOOD_GAIN_PCT };
        let of_gain = Verdict::within(gain.map(|g| g.held()), good, ROUGH_GAIN_PCT);
        let of_moved = m.sampled.as_ref().map_or(Verdict::Good, |moved| Verdict::within(moved.as_ref().map(|x| x.pp), GOOD_MOVED_PP, ROUGH_MOVED_PP));
        let verdict = m.not_good.iter().map(NotGood::at_best).chain([of_gain, of_moved]).max().expect("two at least");
        let good = verdict == Verdict::Good;
        let moved = m.sampled.flatten();
        let times = gain.zip(m.pot_value).map(|(g, pot)| ABOUT_EQUAL_TIMES * g.held().max(0.0) / 100.0 * pot);
        let about_equal_ev = [times, m.ev_noise].into_iter().flatten().filter(|x| x.is_finite()).reduce(f64::max);
        let not_good = if good { vec![] } else { m.not_good };
        let to_do = m.to_do.filter(|_| !good);

        let mut said: Vec<String> = vec![];
        match &gain {
            Some(g) => {
                let pot = match g.of {
                    Of::Hand => "the pot",
                    Of::Decision => "the pot here",
                };
                let about = g.error_pct.map_or("", |_| "about ");
                said.push(format!("a player could still win {about}{} of {pot} by playing otherwise", pct(g.held())));
            }
            None => said.push("nobody has measured how much a player could still win".into()),
        }
        match (&moved, of_moved) {
            (Some(x), _) => said.push(format!("frequencies moved up to {:.0} points over the second half of the deals", x.pp)),
            (None, Verdict::NotMeasured) => said.push("how far the frequencies still move is not measured".into()),
            _ => {}
        }
        if let Some(s) = m.settled.as_ref().filter(|s| !s.settled) {
            said.push(format!("not settled yet: {}", s.missing.join(", ")));
        }
        said.extend(not_good.iter().map(|n| n.text.clone()));
        let mut text = format!("quality: {}: {}", verdict.word(), said.join("; "));
        if let Some(t) = &to_do {
            text.push_str(&format!(". {}", t.text));
        }
        Quality { verdict, text, gain, moved, settled: m.settled, about_equal_ev, not_good, to_do }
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
            Value::Object(m) => {
                m.remove("quality");
                m.remove("quality.json");
                m.values_mut().for_each(Quality::take_out);
            }
            Value::Array(list) => list.iter_mut().for_each(Quality::take_out),
            _ => {}
        }
    }

    /// Of one number somebody else measured, % of the pot.
    pub fn of_pct(pct: Option<f64>) -> Quality {
        Quality::of(Measured { gain: pct.map(|x| Gain::counted(Of::Hand, x)), ..Measured::default() })
    }

    /// The same with the pot it is of, in the unit of the EVs.
    pub fn of_a_pot(pct: Option<f64>, pot: f64) -> Quality {
        Quality::of(Measured { gain: pct.map(|x| Gain::counted(Of::Hand, x)), pot_value: Some(pot), ..Measured::default() })
    }

    /// Of an answer made of several, each with its name: the worst of them, which is named. Not measured where there is none.
    pub fn worst_of(parts: impl IntoIterator<Item = (String, Quality)>) -> Quality {
        let held = |q: &Quality| q.gain.map_or(f64::INFINITY, |g| g.held());
        let Some((name, mut worst)) = parts.into_iter().max_by(|(_, a), (_, b)| a.verdict.cmp(&b.verdict).then(held(a).total_cmp(&held(b)))) else { return Quality::of_pct(None) };
        worst.text = worst.text.replacen("quality: ", &format!("quality (the least good: {name}): "), 1);
        worst
    }

    /// With its EVs in another unit, `times` as large.
    pub fn in_units(mut self, times: f64) -> Quality {
        self.about_equal_ev = self.about_equal_ev.map(|x| x * times).filter(|x| x.is_finite());
        self
    }

    /// The one rule of what is about equal: whether a loss this large, if there is one, is within what the answer can tell apart (`about_equal_ev`), in the
    /// unit of its EVs. My hands, Practice and every grade go by it.
    pub fn too_close(&self, loss: f64) -> bool {
        loss > 0.0 && self.about_equal_ev.is_none_or(|x| loss <= x)
    }

    /// Into an answer: `quality` in its JSON, its line in the text, first where it is not good and last where it is.
    pub fn put(&self, answer: &mut Value, text: &mut String) {
        answer["quality"] = json!(self);
        self.say(text);
    }

    /// Its line into the text of an answer. A text that is JSON stays JSON: it has `quality` first.
    pub fn say(&self, text: &mut String) {
        if let Some(rest) = text.strip_prefix("{\n").filter(|_| serde_json::from_str::<serde::de::IgnoredAny>(text).is_ok()) {
            // (Put in as text: read and written again, a number could change in its last digit.)
            let own = serde_json::to_string_pretty(self).expect("a plain struct").replace('\n', "\n  ");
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

    fn of_gain(pct: f64) -> Quality {
        Quality::of(Measured { gain: Some(Gain::counted(Of::Hand, pct)), pot_value: Some(10.0), ..Measured::default() })
    }

    /// A text that is JSON can still be read as JSON, its numbers untouched.
    #[test]
    fn a_json_text_stays_json() {
        let mut text = serde_json::to_string_pretty(&json!({"ev": 0.1, "n": [1, 2]})).unwrap();
        let rest = text[1..].to_string();
        of_gain(3.0).say(&mut text);
        assert!(text.ends_with(&rest) && text.starts_with("{\n  \"quality\": {"), "{text}");
        assert_eq!(Quality::said_by(&serde_json::from_str(&text).unwrap()), Some(of_gain(3.0)));
    }

    #[test]
    fn a_gain_gives_the_verdict() {
        for (pct, verdict) in [(0.0, Verdict::Good), (GOOD_GAIN_PCT, Verdict::Good), (0.21, Verdict::Rough), (ROUGH_GAIN_PCT, Verdict::Rough), (2.01, Verdict::NotConverged)] {
            assert_eq!(of_gain(pct).verdict, verdict, "{pct}");
        }
        assert!((of_gain(0.4).about_equal_ev.unwrap() - 0.12).abs() < 1e-12);
        assert_eq!(of_gain(1.0).text, "quality: rough: a player could still win 1.0 % of the pot by playing otherwise");
    }

    /// The one rule that must not break: what nobody measured, and what is no number, is not good.
    #[test]
    fn what_was_not_measured_is_never_good() {
        assert_eq!(Quality::of(Measured::default()).verdict, Verdict::NotMeasured);
        for bad in [f64::NAN, f64::INFINITY] {
            let q = of_gain(bad);
            assert_eq!((q.verdict, q.gain, q.about_equal_ev), (Verdict::NotMeasured, None, None));
        }
        let sampled = |moved: Option<f64>| {
            let moved = moved.map(|pp| Moved::at("", pp));
            Quality::of(Measured { gain: Some(Gain::counted(Of::Hand, 0.01)), sampled: Some(moved), ..Measured::default() }).verdict
        };
        assert_eq!([Some(5.0), Some(9.0), Some(20.0), None, Some(f64::NAN)].map(sampled), [Verdict::Good, Verdict::Rough, Verdict::NotConverged, Verdict::NotMeasured, Verdict::NotMeasured]);
    }

    #[test]
    fn a_sampled_gain_is_held_with_its_error() {
        let gain = Gain { error_pct: Some(0.15), ..Gain::counted(Of::Hand, 0.3) };
        assert_eq!(Quality::of(Measured { gain: Some(gain), ..Measured::default() }).verdict, Verdict::Rough);
    }

    #[test]
    fn what_is_not_good_caps_the_verdict_and_is_said() {
        let with = |what| {
            let help = ToDo { what: Do::SolveOn, text: "Solve on.".into(), accuracy: Some(0.5), iterations: None };
            Quality::of(Measured { gain: Some(Gain::counted(Of::Hand, 0.1)), not_good: vec![NotGood::new(what, "so it is")], to_do: Some(help), ..Measured::default() })
        };
        assert_eq!([What::Hand, What::Stale, What::Model].map(|w| with(w).verdict), [Verdict::NotConverged, Verdict::NotMeasured, Verdict::Rough]);
        assert!(with(What::Hands).text.ends_with("; so it is. Solve on."));
        // Stopped, and as good as anybody needs: nothing to say, nothing to do.
        let stopped = with(What::Stopped);
        assert_eq!((stopped.verdict, stopped.not_good.len(), stopped.to_do), (Verdict::Good, 0, None));
    }

    #[test]
    fn it_stands_first_when_it_is_not_good() {
        let put = |pct: f64| {
            let (mut json, mut text) = (json!({"ev": 1}), "ev 1".to_string());
            of_gain(pct).put(&mut json, &mut text);
            assert!(json["quality"]["verdict"].is_string());
            text
        };
        assert!(put(5.0).starts_with("quality: not converged") && put(0.1).starts_with("ev 1\nquality: good"));
    }
}
