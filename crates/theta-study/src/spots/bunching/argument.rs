//! What a `bunching` argument says, field by field: how the folded players count ([`How`]) and who they are ([`Who`]). The argument itself stays as it was
//! typed, in calls, files and cache keys alike; whoever asks something of it reads it here. Its names are those of [`super::schema`] (`super::known` refuses others,
//! and a test holds the two lists together). Beside them, what the answer says of it: [`Note`], [`Info`], [`Used`], [`Doubt`].

use super::{NOBODY, SOURCES};
use serde::de::Deserializer;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use theta_postflop::bunching::BunchingMethod;
use theta_runtime::err;
use theta_runtime::error::Error;

/// Whether the folded players count, and how. Of an argument that is off as well.
#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct How {
    pub method: Option<Named>,
    pub counting: Option<Counted>,
    #[serde(deserialize_with = "by_default")]
    pub by_default: bool,
    /// Why it is off, where that was not the user's choice.
    #[serde(deserialize_with = "reason")]
    pub reason: Option<String>,
}

/// The word under `method`.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Named {
    Off,
    By(BunchingMethod),
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub(super) enum Counted {
    By(Word),
    Groups { groups: Value },
    Samples { samples: Value },
    /// Refused by whoever counts (`super::counting`), which a method alone does not.
    Unread(Value),
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Word {
    Auto,
    Exact,
}

/// The reason of a `bunching` that is off because nobody folded ([`NOBODY`]).
pub(super) const NOBODY_FOLDED: &str = "nobody folded before the flop";

impl How {
    pub fn of(v: &Value) -> Result<How, String> {
        let off = |reason: Option<&str>| How { method: Some(Named::Off), reason: reason.map(String::from), ..How::default() };
        match v {
            Value::Null => Ok(off(None)),
            Value::String(s) if s == NOBODY => Ok(off(Some(NOBODY_FOLDED))),
            Value::String(s) if matches!(s.as_str(), "none" | "off") => Ok(off(None)),
            Value::Object(_) => How::deserialize(v).map_err(|e| e.to_string()),
            _ => Err("bunching: \"none\", or an object naming the folded players (folded, default, from_gtow or from_preflop)".into()),
        }
    }

    /// None: off. `marginal` where none is named.
    pub fn method(&self) -> Option<BunchingMethod> {
        match self.method {
            None => Some(BunchingMethod::default()),
            Some(Named::Off) => None,
            Some(Named::By(m)) => Some(m),
        }
    }

    pub fn is(&self, m: BunchingMethod) -> bool {
        self.method() == Some(m)
    }
}

impl Counted {
    /// How many deals are sampled, where the call says a number.
    pub fn deals(&self) -> Option<u64> {
        match self {
            Counted::Samples { samples } => samples.as_u64(),
            _ => None,
        }
    }
}

impl<'de> Deserialize<'de> for Named {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Named, D::Error> {
        let word: String = in_words(d, "bunching.method: marginal, separable, exact or none")?;
        if word == "none" { Ok(Named::Off) } else { BunchingMethod::parse(&word).map(Named::By).map_err(serde::de::Error::custom) }
    }
}

fn by_default<'de, D: Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    in_words(d, "bunching.by_default: true or false").map(|b: Option<bool>| b.unwrap_or(false))
}

fn reason<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    in_words(d, "bunching.reason: a text")
}

/// The players who folded, by one of [`SOURCES`], and the line of the charts.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Who {
    #[serde(deserialize_with = "folded")]
    pub folded: Option<Vec<OneFold>>,
    #[serde(deserialize_with = "table")]
    pub default: Option<String>,
    #[serde(deserialize_with = "there")]
    pub in_pot: Option<Vec<String>>,
    pub depth_bb: Option<f64>,
    pub players: Option<usize>,
    #[serde(deserialize_with = "seat")]
    pub raiser: Option<String>,
    #[serde(deserialize_with = "seats")]
    pub left_out: Option<Vec<String>>,
    pub dead_sb: Option<bool>,
    pub limped: Option<bool>,
    #[serde(deserialize_with = "seat")]
    pub three_bettor: Option<String>,
    #[serde(deserialize_with = "theta_runtime::objects::maybe")]
    pub from_gtow: Option<Line>,
    #[serde(deserialize_with = "theta_runtime::objects::maybe")]
    pub from_preflop: Option<Hand>,
    /// Where `folded` was read from (`super::resolve`); none: the user listed it.
    pub read_from: Option<Note>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct OneFold {
    #[serde(default, deserialize_with = "name")]
    pub seat: Option<String>,
    /// `super::range`.
    #[serde(default)]
    pub range: Option<Value>,
}

/// A line of a saved GTO Wizard tree.
#[derive(Serialize, Deserialize)]
pub(super) struct Line {
    pub file: Option<String>,
    pub line: Option<String>,
}

/// A decision of a solved preflop hand, and the action taken there.
#[derive(Serialize, Deserialize)]
pub(super) struct Hand {
    pub file: Option<String>,
    /// A number or a line.
    #[serde(default)]
    pub node: Option<Value>,
    #[serde(default, deserialize_with = "action")]
    pub action: Option<usize>,
}

impl Who {
    pub fn read(v: &Value) -> Result<Who, String> {
        theta_runtime::words::part(v).map_err(|e| format!("bunching.{e}"))
    }

    /// As an argument: only what is there.
    pub fn argument(&self) -> Value {
        let mut v = json!(self);
        v.as_object_mut().into_iter().for_each(|m| m.retain(|_, x| !x.is_null()));
        v
    }

    /// With somebody named, one way.
    pub fn of(v: &Value) -> Result<Who, Error> {
        if !v.is_object() {
            return Err(err!("bunching: an object"));
        }
        let who = Who::read(v)?;
        let ways = [who.folded.is_some(), who.default.is_some(), who.from_gtow.is_some(), who.from_preflop.is_some()];
        match ways.iter().filter(|w| **w).count() {
            1 => Ok(who),
            0 => Err(err!("bunching: who folded is not known from the two ranges; name the folded players: exactly one of {}", SOURCES.join(", "))),
            _ => Err(err!("bunching: give exactly one of {}", SOURCES.join(", "))),
        }
    }
}

/// `T`, or `words` and what is there instead.
fn in_words<'de, T: serde::de::DeserializeOwned, D: Deserializer<'de>>(d: D, words: &str) -> Result<T, D::Error> {
    T::deserialize(Value::deserialize(d)?).map_err(|_| serde::de::Error::custom(words))
}

fn not<'de, T: serde::de::DeserializeOwned, D: Deserializer<'de>>(d: D, words: &str) -> Result<T, D::Error> {
    let v = Value::deserialize(d)?;
    T::deserialize(&v).map_err(|_| serde::de::Error::custom(format!("{words}, not {v}")))
}

/// (Null is no table, no list: the name was written.)
fn there<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

fn table<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    in_words(d, "\"8max\"").map(Some)
}

fn folded<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<OneFold>>, D::Error> {
    match Value::deserialize(d)? {
        Value::Array(l) => l.iter().map(OneFold::deserialize).collect::<Result<_, _>>().map(Some).map_err(serde::de::Error::custom),
        _ => Err(serde::de::Error::custom("an array")),
    }
}

fn seat<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    in_words(d, "a seat")
}

fn seats<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    in_words(d, "a list of seats")
}

fn name<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    not(d, "a name")
}

fn action<'de, D: Deserializer<'de>>(d: D) -> Result<Option<usize>, D::Error> {
    not(d, "a number of the decision's actions")
}

// ---------------------------------------------------------------- what an answer says of it

/// Where the folded ranges came from.
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Note {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    /// Of `from_preflop`: which solve (`super::the_hand`; null: a hand that is not saved as .theta).
    #[serde(deserialize_with = "there", skip_serializing_if = "Option::is_none")]
    pub hand: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth_bb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Seats whose folds the charts do not know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<Vec<String>>,
}

impl Note {
    pub fn of(source: &str) -> Note {
        Note { source: Some(source.into()), ..Note::default() }
    }
}

/// The tables a solve weighs its deals with (`super::build`).
#[derive(Serialize)]
pub struct Info {
    #[serde(flatten)]
    pub note: Note,
    pub folded: Vec<String>,
    pub method: String,
    pub counting: String,
    pub tables_bytes: u64,
    pub build_seconds: f64,
}

/// The run report's `bunching`.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct Used {
    pub method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folded: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// As counted; of a set of solves as asked for, null where nothing was.
    #[serde(default, deserialize_with = "there", skip_serializing_if = "Option::is_none")]
    pub counting: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth_bb: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_out: Option<Vec<String>>,
    #[serde(flatten)]
    pub doubt: Doubt,
    /// Why it took exact by itself.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_exact: Option<String>,
}

impl Used {
    pub fn of(note: Note, folded: Vec<String>, method: String, counting: Value) -> Used {
        let Note { source, line, depth_bb, left_out, .. } = note;
        Used { method, folded: Some(folded), source, counting: Some(counting), line, depth_bb, left_out, ..Used::default() }
    }

    /// One line of a text answer.
    pub fn text(&self) -> String {
        if self.method == "none" {
            return format!("bunching: none, {}", self.reason.as_deref().unwrap_or(""));
        }
        let list = |l: &Option<Vec<String>>| l.as_ref().map(|l| l.join(" ")).unwrap_or_default();
        let out = self.left_out.as_ref().map(|_| format!(" (random cards: {})", list(&self.left_out))).unwrap_or_default();
        format!("bunching: {}, folded {}{out}", self.method, list(&self.folded))
    }
}

/// How far the marginal method can be trusted with these folds (`super::Narrow`).
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Doubt {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub misdealt_share: Option<f64>,
    /// Exact by itself was to run and could not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why_not_exact: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exploitability: Option<String>,
}

// ---------------------------------------------------------------- the spot around it

/// What of a spot's arguments says who folded, where no `bunching` does. (A value of another kind is refused by the spot's own reader, `SolveArgs` or the
/// multiway call's, which has every name.)
#[derive(Deserialize)]
pub(super) struct Around {
    pub algorithm: Option<String>,
    pub pot: Option<f64>,
    pub stack: Option<f64>,
    /// Three players and more.
    pub players: Option<Vec<InPot>>,
    pub oop_range: Option<Value>,
    pub ip_range: Option<Value>,
    /// [`super::Seats`].
    #[serde(default)]
    pub seats: Value,
    pub table: Option<Tournament>,
    pub table_stacks: Option<Vec<Value>>,
    pub others: Option<Vec<Value>>,
}

#[derive(Deserialize)]
pub(super) struct InPot {
    pub name: Option<String>,
    pub stack: Option<f64>,
    pub seat: Option<usize>,
    pub range: Option<Value>,
}

#[derive(Deserialize)]
pub(super) struct Tournament {
    pub table_stacks: Option<Vec<Value>>,
    pub other_stacks: Option<Vec<Value>>,
    pub seats: Option<Vec<usize>>,
}

/// A range that names its place in a GTO Wizard tree.
#[derive(Deserialize)]
pub(super) struct InATree {
    pub gtow: crate::gtow::Source,
}
