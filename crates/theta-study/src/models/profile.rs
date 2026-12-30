//! A player model as the program has it: every number by the name of its field, each with its evidence. Read from a call or a file by [`super::normalize`], which
//! says what is wrong with it in words, and written into files and answers by these structs, in the order the profile gives its entries.

use super::corrections::Table;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{json, Value};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub description: String,
    /// "preset", "vault", "custom" or what its writer calls it.
    pub kind: String,
    /// By position (`super::positions`, or a seat's name), then by spot (`super::SPOTS`).
    pub preflop: List<String, List<String, List<Act, Number>>>,
    /// By street (`super::STREETS`).
    pub postflop: List<String, List<Stat, Number>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated: Option<Value>,
    /// With `corrections`, which version 2 added; without them a profile is written as before (no version field).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrections: Option<List<String, List<String, Table>>>,
}

/// Things by their names, in the order they were written.
#[derive(Clone, Debug, PartialEq)]
pub struct List<K, T>(pub Vec<(K, T)>);

impl<K, T> Default for List<K, T> {
    fn default() -> Self {
        List(Vec::new())
    }
}

impl<K: Serialize, T: Serialize> Serialize for List<K, T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(k, x)| (k, x)))
    }
}

impl<K, T> List<K, T> {
    pub fn of<Q: ?Sized>(&self, name: &Q) -> Option<&T>
    where
        K: PartialEq<Q>,
    {
        self.0.iter().find(|x| x.0 == *name).map(|x| &x.1)
    }

    pub fn names(&self) -> impl Iterator<Item = &K> {
        self.0.iter().map(|x| &x.0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn push(&mut self, name: K, x: T) {
        self.0.push((name, x));
    }

    /// Puts `x` under a name, in the place of what was there.
    pub fn put(&mut self, name: K, x: T)
    where
        K: PartialEq,
    {
        match self.0.iter_mut().find(|at| at.0 == name) {
            Some(at) => at.1 = x,
            None => self.0.push((name, x)),
        }
    }

    /// What is under a name, put there where nothing is.
    pub fn at(&mut self, name: K) -> &mut T
    where
        K: PartialEq,
        T: Default,
    {
        let i = self.0.iter().position(|x| x.0 == name).unwrap_or_else(|| {
            self.0.push((name, T::default()));
            self.0.len() - 1
        });
        &mut self.0[i].1
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    /// Counted in hand histories.
    Measured,
    /// Typed in, a preset, or worked out from other numbers.
    Estimated,
}

/// One number of a profile.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Number {
    pub value: f64,
    pub evidence: Evidence,
    /// How many times the decision was seen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<u64>,
}

impl Number {
    pub fn estimated(value: f64) -> Number {
        Number { value, evidence: Evidence::Estimated, n: None }
    }

    pub fn measured(value: f64, n: u64) -> Number {
        Number { value, evidence: Evidence::Measured, n: Some(n) }
    }

    pub fn is_measured(&self) -> bool {
        self.evidence == Evidence::Measured
    }

    /// `v` at `what`, from 0 to `max`: a bare number is `estimated`; null: none.
    pub fn read(v: &Value, what: &str, max: f64) -> Result<Option<Number>, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Given {
            #[serde(default)]
            value: Option<f64>,
            #[serde(default)]
            evidence: Option<String>,
            #[serde(default)]
            n: Option<u64>,
        }
        let Given { value, evidence, n } = match v {
            Value::Number(x) => Given { value: x.as_f64(), evidence: None, n: None },
            Value::Object(_) => theta_runtime::words::part(v).map_err(|e| format!("{what}: {e}"))?,
            Value::Null => return Ok(None),
            _ => return Err(format!("{what}: a number or {{value, evidence, n}}")),
        };
        let value = value.ok_or(format!("{what}: value"))?;
        if !(value.is_finite() && (0.0..=max).contains(&value)) {
            return Err(format!("{what}: {value} is not between 0 and {max}"));
        }
        let evidence = match evidence {
            None => Evidence::Estimated,
            Some(e) => named(&e).ok_or_else(|| format!("{what}: evidence \"{e}\" (measured or estimated; leave a number out for equilibrium)"))?,
        };
        if evidence == Evidence::Measured && n.is_none() {
            return Err(format!("{what}: a measured number needs its sample size n"));
        }
        Ok(Some(Number { value, evidence, n }))
    }
}

/// What a spot's entry has a number for: how often each action, and the sizes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Fold,
    Call,
    Raise,
    Allin,
    RaiseToBb,
    RaiseX,
}

/// A postflop tendency (`super::STATS` says what each means). In the order of their names, as a profile made from counts lists them.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    BetSizePct,
    Cbet,
    FoldToBet,
    FoldToRaise,
    Lead,
    RaiseSizePct,
    RaiseVsBet,
    Reraise,
    Stab,
}

impl Stat {
    /// A size in % of the pot, not a share.
    pub fn is_size(self) -> bool {
        matches!(self, Stat::BetSizePct | Stat::RaiseSizePct)
    }
}

/// The one of `T` a file calls `name`.
pub fn named<T: DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_value(json!(name)).ok()
}

/// What a file calls `x`.
pub fn name_of<T: Serialize>(x: T) -> String {
    json!(x).as_str().map(String::from).unwrap_or_default()
}

/// The names of `list`, for an error.
pub fn names_of<T: Serialize>(list: impl IntoIterator<Item = T>) -> String {
    list.into_iter().map(name_of).collect::<Vec<_>>().join(", ")
}
