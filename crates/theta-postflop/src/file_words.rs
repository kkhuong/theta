//! What a postflop file (`save.rs`, `multiway/save.rs`) says at its top of the numbers behind it, and nothing else knows by which names: [`TwoPlayers`] and
//! [`Many`], written and read. What lies beside these words has readers of its own: `settings` (theta-study's `spots/contents.rs`, theta-api's
//! `postflop/multiway/saving.rs`), the notes on the solve (`theta_runtime::file_notes`), and `game`, which is for people and opens nothing.

use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use crate::method::{Algorithm, KeptIn, Pio, SolvedBy};
use serde_json::Value;
use theta_runtime::fault::said;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Format {
    #[serde(rename = "theta-save")]
    Save,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Postflop,
    Multiway,
}

/// A two-player file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct TwoPlayers {
    pub format: Format,
    pub kind: Kind,
    pub precision: crate::save::Precision,
    pub decisions: usize,
    pub chunks: usize,
    pub planes: bool,
    pub isomorphic: bool,
    pub compressed: bool,
    pub iteration: u32,
    pub writer: String,
    /// The storage it was solved in.
    pub storage: KeptIn,
    pub written_as: String,
    pub dead_rivers: bool,
    /// The averaging weight's exponent the averages were built with (`solver::averaging`). None: no averages (nothing solved yet, or a last iterate), or
    /// averages of no power of t (Pio's algorithms, the predictive variants).
    #[serde(deserialize_with = "named")]
    pub averaging: Option<u8>,
    /// Without it a nodelock nobody solved yet went on, opened again, on averages of the game before it.
    pub averages_restart: bool,
    pub trusted_read: Trusted,
    pub incentives: Vec<Bonus>,
    pub method: Method,
    pub layout: Layout,
    pub fingerprint: String,
}

/// A file of three and more players.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Many {
    pub format: Format,
    pub kind: Kind,
    pub precision: crate::multiway::save::Precision,
    pub decisions: usize,
    pub chunks: usize,
    pub planes: bool,
    pub players: usize,
    pub isomorphic: bool,
    pub compressed: bool,
    pub iteration: u32,
    pub writer: String,
    pub storage: ManyStorage,
    /// Whether it has strategy sums: false, the last iterate is the answer.
    pub sums: bool,
    pub method: ManyMethod,
    /// Suit twins played alike during the solve (`tree::Twins`, since 2026-12-24): a 3-way solve with suits reduced and without it could be far from
    /// equilibrium and report a small gain.
    pub suit_twins: Twins,
    pub layout: Layout,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum ManyStorage {
    #[serde(rename = "f32")]
    F32,
    #[serde(rename = "16bit")]
    Sixteen,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Twins {
    Equal,
}

/// Which strategy is the answer.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    #[serde(rename = "average")]
    Average,
    #[serde(rename = "last iterate")]
    LastIterate,
}

/// How it is solved, what a solve that goes on goes by: the variant of CFR or Pio's algorithm by the name a call gives it, whether regrets far below 0 are
/// left out.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Method {
    pub algorithm: SolvedBy,
    pub pruning: bool,
    pub answer: Answer,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ManyMethod {
    pub algorithm: crate::multiway::solver::Algorithm,
    pub pruning: bool,
    pub answer: Answer,
    /// Where the random numbers of mccfr stand, 16 hex digits.
    #[serde(deserialize_with = "named")]
    pub random_state: Option<String>,
}

/// The trusted read a game was solved with: the player who trusts it (0 OOP, 1 IP) and how much.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(untagged, expecting = "\"none\", or {hero, trust}")]
pub enum Trusted {
    No(Nobody),
    By { hero: usize, trust: f64 },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Nobody {
    None,
}

/// Bonuses on the actions of the decision at `line`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bonus {
    pub line: String,
    pub per_action: Vec<f32>,
}

/// How the records lie in the file, in words for another program; read here is the order of the hands alone.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Layout {
    pub chunks: Value,
    pub directory: Value,
    pub record: Value,
    pub numbers: Value,
    pub after_the_numbers: Value,
    pub order: Value,
    pub answer: Value,
    pub paths: Value,
    pub players: Value,
    pub hands: Vec<String>,
}

/// Null is an answer, a missing name is none.
fn named<'de, T: Deserialize<'de>, D: Deserializer<'de>>(d: D) -> Result<Option<T>, D::Error> {
    Option::deserialize(d)
}

/// The words of a file: every one there, and a possible one.
fn read<T: DeserializeOwned + Serialize>(meta: &Value, possible: impl Fn(&T) -> Result<(), String>) -> Result<T, String> {
    // (The game in words is made and never read; a file without is not whole all the same.)
    let game = if meta["game"].is_object() { Ok(()) } else { Err("game: missing, or no object".to_string()) };
    let read = theta_runtime::words::read(meta).map_err(String::from).and_then(|(t, _)| game.and(possible(&t)).map(|()| t));
    read.map_err(|e| match theta_runtime::fault::of(&e) {
        Some(_) => e,
        None => said::file_unreadable("This file").text(format!("the file does not say what it holds, or says it in a way this Theta cannot read: {e}")),
    })
}

impl TwoPlayers {
    pub fn read(meta: &Value) -> Result<TwoPlayers, String> {
        read(meta, |t: &TwoPlayers| {
            kind(t.kind, Kind::Postflop, t.planes)?;
            if t.compressed != (t.storage == KeptIn::Sixteen) && t.precision == crate::save::Precision::F32 && !t.written_as.starts_with("strategies alone") {
                return Err(format!("compressed: {} in storage {}", t.compressed, t.storage.name()));
            }
            if t.averaging.is_some_and(|g| g > 16) {
                return Err("averaging: no such weight".into());
            }
            match t.trusted_read {
                Trusted::By { hero, trust } if hero > 1 || !(0.0..=1.0).contains(&trust) => Err(format!("trusted_read: player {hero}, trust {trust}")),
                _ => Ok(()),
            }
        })
    }
}

impl Many {
    pub fn read(meta: &Value) -> Result<Many, String> {
        if meta["method"]["algorithm"] == "mccfr" && meta["method"].get("random_state").is_none() {
            return Err(said::earlier_theta("where the random numbers of mccfr stand (method.random_state)", "solve the spot again").into());
        }
        if meta["suit_twins"] != "equal" {
            return Err(said::file_version(Some(false)).text("saved by a theta from before 2026-12-24 (suit_twins), whose 3-way solves with suits reduced could be wrong: solve the spot again"));
        }
        read(meta, |t: &Many| {
            kind(t.kind, Kind::Multiway, t.planes)?;
            if t.compressed != (t.storage == ManyStorage::Sixteen) {
                return Err(format!("compressed: {}, and another storage", t.compressed));
            }
            if t.sums != (t.method.answer == Answer::Average) {
                return Err(format!("sums: {}, and another method.answer", t.sums));
            }
            if t.method.pruning {
                return Err("method.pruning: no solve of three and more players leaves regrets out".into());
            }
            if t.layout.hands.len() != t.players {
                return Err(format!("players: {}, with the hands of {}", t.players, t.layout.hands.len()));
            }
            t.drawn().map(drop)
        })
    }

    /// `method.random_state` (0: nothing drawn yet).
    pub fn drawn(&self) -> Result<u64, String> {
        let Some(s) = &self.method.random_state else { return Ok(0) };
        let n = Some(s).filter(|s| s.len() == 16).and_then(|s| u64::from_str_radix(s, 16).ok()).filter(|n| *n != 0);
        n.ok_or("method.random_state: the state of the random numbers cannot be read".into())
    }
}

fn kind(is: Kind, wanted: Kind, planes: bool) -> Result<(), String> {
    if is != wanted {
        return Err(format!("kind: {is:?}, in a file of another kind"));
    }
    if planes { Ok(()) } else { Err("planes: false".into()) }
}

/// What the caller of a save says beside what goes into the file as `settings`: the payoffs, the table and the mode, which the game's words take, and the
/// parts of the summary only it knows. (Fixtures say none of it.)
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Caller {
    pub payoffs: Option<Value>,
    pub table: Option<Value>,
    pub mode: Value,
    pub summary: Option<theta_runtime::stored::OfTheSpot>,
    /// What was typed.
    spot: Option<Typed>,
    pub inputs: Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Typed {
    algorithm: Option<TypedAlgorithm>,
    equity: Option<Value>,
}

/// (The settings of two players' files and of others' come the same way.)
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum TypedAlgorithm {
    Two(Algorithm),
    Many(#[allow(dead_code)] crate::multiway::solver::Algorithm),
}

impl Caller {
    /// `kept`, what goes into the file, with these beside it, as a save takes them.
    pub fn beside(kept: &impl Serialize, payoffs: Option<Value>, table: Option<Value>, mode: &str, summary: impl Serialize) -> Value {
        let mut v = serde_json::json!(kept);
        if let Some(m) = v.as_object_mut() {
            let beside = [("payoffs", payoffs), ("table", table), ("mode", Some(mode.into())), ("summary", Some(serde_json::json!(summary)))];
            m.extend(beside.into_iter().filter_map(|(k, x)| Some((k.to_string(), x?))));
        }
        v
    }

    pub fn of(settings: &Value) -> Result<Caller, String> {
        Caller::deserialize(settings).map_err(|e| format!("settings: {e}"))
    }

    /// The words that do not go into the file as they are.
    pub fn taken_out(mut settings: Value) -> Value {
        if let Some(s) = settings.as_object_mut() {
            ["payoffs", "table", "mode", "summary"].iter().for_each(|k| drop(s.remove(*k)));
        }
        settings
    }

    /// The payoff model in words; None: the caller says nothing of it.
    pub fn paid(&self) -> Option<&Value> {
        self.payoffs.as_ref().or(self.spot.as_ref().and_then(|s| s.equity.as_ref())).filter(|p| p.is_object())
    }

    /// The one of Pio's algorithms the settings name; None: theta's own.
    pub fn pio(&self) -> Option<Pio> {
        match self.spot.as_ref()?.algorithm? {
            TypedAlgorithm::Two(Algorithm::Pio(p)) => Some(p),
            TypedAlgorithm::Two(Algorithm::Theta) | TypedAlgorithm::Many(_) => None,
        }
    }
}
