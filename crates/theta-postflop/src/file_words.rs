//! What a postflop file (`save.rs`, `multiway/save.rs`) says at its top of the numbers behind it, and nothing else knows by which names: [`Words`],
//! written and read, for any number of players. What lies beside these words has readers of its own: `settings` (theta-study's `spots/contents.rs`,
//! theta-api's `postflop/multiway/saving.rs`), the notes on the solve (`theta_runtime::file_notes`), and `game`, which is for people and opens nothing.

use theta_runtime::error::{Context, Error};
use theta_runtime::err;
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use crate::method::{Algorithm, CfrVariant, KeptIn, Pio, SolvedBy};
use crate::support::{self, Solver};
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
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Words {
    pub format: Format,
    pub kind: Kind,
    /// In the pot, in the order they act after the flop.
    pub players: usize,
    pub precision: crate::save::Precision,
    pub decisions: usize,
    pub chunks: usize,
    pub planes: bool,
    pub isomorphic: bool,
    pub compressed: bool,
    pub iteration: u32,
    /// What the solve measured on the way: one that goes on judges a spike by it.
    pub checks: crate::convergence::Checks,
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
    /// Suit twins played alike during the solve (`tree::Twins`): a 3-way solve with suits reduced and without it could be far from
    /// equilibrium and report a small gain.
    pub suit_twins: Twins,
    pub layout: Layout,
    pub fingerprint: String,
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
fn read<T: DeserializeOwned + Serialize>(meta: &Value, possible: impl Fn(&T) -> Result<(), Error>) -> Result<T, Error> {
    // (The game in words is made and never read; a file without is not whole all the same.)
    let game = if meta["game"].is_object() { Ok(()) } else { Err("game: missing, or no object".into()) };
    let read = theta_runtime::words::read(meta).and_then(|(t, _)| game.and(possible(&t)).map(|()| t));
    read.map_err(|e| match e.fault() {
        Some(_) => e,
        None => e.context("the file does not say what it holds, or says it in a way this Theta cannot read").or_fault(|| said::file_unreadable("This file")),
    })
}

impl Words {
    pub fn read(meta: &Value) -> Result<Words, Error> {
        // (Until 2027-01-02, of two players. One of the three missing: a damaged file, named as that.)
        if meta["averages_restart"].is_boolean() && !["/players", "/suit_twins", "/method/random_state"].iter().any(|place| meta.pointer(place).is_some()) {
            return Err(said::earlier_theta("one list of words for every number of players", "solve the spot again"));
        }
        read(meta, |t: &Words| {
            if !t.planes {
                return Err("planes: false".into());
            }
            if t.compressed != (t.storage == KeptIn::Sixteen) && t.precision == crate::save::Precision::F32 && !t.written_as.starts_with("strategies alone") {
                return Err(err!("compressed: {} in storage {}", t.compressed, t.storage.name()));
            }
            if t.averaging.is_some_and(|g| g > 16) {
                return Err("averaging: no such weight".into());
            }
            if t.players < 2 || t.layout.hands.len() != t.players {
                return Err(err!("players: {}, with the hands of {}", t.players, t.layout.hands.len()));
            }
            t.drawn()?;
            t.checks.possible(t.iteration)?;
            if t.players == 2 { t.of_two() } else { t.of_many() }
        })
    }

    /// What only two players can have is possible.
    fn of_two(&self) -> Result<(), Error> {
        if let SolvedBy::Variant(v) = self.method.algorithm {
            support::named(Solver::Cpu, v)?;
        }
        match self.trusted_read {
            Trusted::By { hero, trust } if hero > 1 || !(0.0..=1.0).contains(&trust) => Err(err!("trusted_read: player {hero}, trust {trust}")),
            _ => Ok(()),
        }
    }

    /// Nothing that no solve of three and more players has.
    fn of_many(&self) -> Result<(), Error> {
        support::named(Solver::ManyCpu, self.variant()?)?;
        let sums = self.method.answer == Answer::Average;
        if self.checks.accuracy_of != theta_runtime::gains::Rule::Worst {
            return Err("checks.accuracy_of: three and more players are solved to the largest gain".into());
        }
        if self.storage != KeptIn::Sixteen && self.storage.has_sums() != sums {
            return Err(err!("storage: {}, and another method.answer", self.storage.name()));
        }
        let strange = [
            ("storage", !matches!(self.storage, KeptIn::F32 | KeptIn::LowMemory | KeptIn::Sixteen)),
            ("method.pruning", self.method.pruning),
            ("dead_rivers", self.dead_rivers),
            ("trusted_read", self.trusted_read != Trusted::No(Nobody::None)),
            ("incentives", !self.incentives.is_empty()),
        ];
        match strange.iter().find(|(_, is)| *is) {
            Some((word, _)) => Err(err!("{word}: no solve of three and more players has it")),
            None => Ok(()),
        }
    }

    /// The variant of CFR it was solved by; refused where one of Pio's algorithms did.
    pub fn variant(&self) -> Result<CfrVariant, Error> {
        match self.method.algorithm {
            SolvedBy::Variant(v) => Ok(v),
            SolvedBy::Pio(p) => Err(err!("method.algorithm: {} is for two players", p.name())),
        }
    }

    /// Whether the last iterate is the answer.
    pub fn last_iterate(&self) -> bool {
        self.method.answer == Answer::LastIterate
    }

    /// `method.random_state` (0: nothing drawn yet).
    pub fn drawn(&self) -> Result<u64, Error> {
        let Some(s) = &self.method.random_state else { return Ok(0) };
        let n = Some(s).filter(|s| s.len() == 16).and_then(|s| u64::from_str_radix(s, 16).ok()).filter(|n| *n != 0);
        n.ok_or("method.random_state: the state of the random numbers cannot be read".into())
    }
}

/// What the caller of a save says beside what goes into the file as `settings`: the payoffs and the table, which the game's words take, and the
/// parts of the summary only it knows. (Fixtures say none of it.)
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Caller {
    pub payoffs: Option<Value>,
    pub table: Option<Value>,
    pub summary: Option<theta_runtime::stored::SpotSummary>,
    /// What was typed.
    spot: Option<Typed>,
    pub inputs: Value,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Typed {
    players: Option<serde::de::IgnoredAny>,
    algorithm: Option<TypedAlgorithm>,
    equity: Option<Value>,
}

/// (The settings of two players' files and of others' come the same way.)
#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum TypedAlgorithm {
    Two(Algorithm),
    Many(#[allow(dead_code)] CfrVariant),
}

impl Caller {
    /// `kept`, what goes into the file, with these beside it, as a save takes them.
    pub fn beside(kept: &impl Serialize, payoffs: Option<Value>, table: Option<Value>, summary: impl Serialize) -> Value {
        let mut v = serde_json::json!(kept);
        if let Some(m) = v.as_object_mut() {
            let beside = [("payoffs", payoffs), ("table", table), ("summary", Some(serde_json::json!(summary)))];
            m.extend(beside.into_iter().filter_map(|(k, x)| Some((k.to_string(), x?))));
        }
        v
    }

    pub fn of(settings: &Value) -> Result<Caller, Error> {
        Caller::deserialize(settings).context("settings")
    }

    /// The words that do not go into the file as they are.
    pub fn taken_out(mut settings: Value) -> Value {
        if let Some(s) = settings.as_object_mut() {
            ["payoffs", "table", "summary"].iter().for_each(|k| drop(s.remove(*k)));
        }
        settings
    }

    /// The payoff model in words; None: the caller says nothing of it.
    pub fn paid(&self) -> Option<&Value> {
        self.payoffs.as_ref().or(self.spot.as_ref().and_then(|s| s.equity.as_ref())).filter(|p| p.is_object())
    }

    /// What was typed names its players in a list, as `postflop_solve_multiway` does.
    pub fn lists_players(&self) -> bool {
        self.spot.as_ref().is_some_and(|spot| spot.players.is_some())
    }

    /// The one of Pio's algorithms the settings name; None: theta's own.
    pub fn pio(&self) -> Option<Pio> {
        match self.spot.as_ref()?.algorithm? {
            TypedAlgorithm::Two(Algorithm::Pio(p)) => Some(p),
            TypedAlgorithm::Two(Algorithm::Theta) | TypedAlgorithm::Many(_) => None,
        }
    }
}
