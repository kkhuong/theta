//! A setting that is one of a few words, as a type: what a call or a file says is read into the enum where it comes in, and a word nobody knows is an
//! error there. (The owner, 2026-12-29: "settings should not be looked up by text anymore. typo or missing item should error".)
//!
//! An enum says its words once ([`Choice`]); its serde is [`take`] and [`write`]. "auto" is a value of what is asked ([`Asked`]) and of no enum a
//! solver works by, so that it cannot get as far as one.

use crate::error::Error;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;

pub trait Choice: Copy + PartialEq + 'static {
    /// Every value.
    const ALL: &'static [Self];
    /// Words taken beside the names.
    const ALSO: &'static [(&'static str, Self)] = &[];

    /// The word written for it, everywhere.
    fn name(self) -> &'static str;

    /// What is said of a `word` that is none of these; it lists those there are.
    fn unknown(word: &str) -> String;

    /// Every name, for menus and tests.
    fn names() -> Vec<&'static str> {
        Self::ALL.iter().map(|c| c.name()).collect()
    }

    /// `word` as it is looked for (capitals, blanks).
    fn tidy(word: &str) -> Cow<'_, str> {
        word.into()
    }

    fn read(word: &str) -> Result<Self, Error> {
        let w = Self::tidy(word);
        let named = Self::ALL.iter().copied().find(|c| c.name() == w);
        named.or_else(|| Self::ALSO.iter().find(|(also, _)| *also == w).map(|(_, c)| *c)).ok_or_else(|| Error::new(Self::unknown(word)))
    }
}

/// `Deserialize` of a [`Choice`].
pub fn take<'de, T: Choice, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    T::read(&String::deserialize(d)?).map_err(D::Error::custom)
}

/// `Serialize` of a [`Choice`].
pub fn write<T: Choice, S: Serializer>(c: &T, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(c.name())
}

/// What a call names, or leaves to Theta.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked<T> {
    Auto,
    Named(T),
}

impl<T: Choice> Asked<T> {
    pub fn read(word: &str) -> Result<Asked<T>, Error> {
        if word == "auto" { Ok(Asked::Auto) } else { T::read(word).map(Asked::Named) }
    }

    pub fn name(self) -> &'static str {
        match self {
            Asked::Auto => "auto",
            Asked::Named(c) => c.name(),
        }
    }
}

/// The value a call names; None: Theta's to choose, by "auto" or because nothing is said.
pub fn named<T>(asked: Option<Asked<T>>) -> Option<T> {
    match asked {
        Some(Asked::Named(c)) => Some(c),
        Some(Asked::Auto) | None => None,
    }
}

impl<'de, T: Choice> Deserialize<'de> for Asked<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Asked::read(&String::deserialize(d)?).map_err(D::Error::custom)
    }
}

impl<T: Choice> Serialize for Asked<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

/// The word at `at` ("/spot/mode") in a file's words as `T` writes it, where it is another one `T` takes: what was typed was kept so until 2026-12-29.
pub fn as_written<T: Choice>(words: &mut serde_json::Value, at: &str) {
    let Some(v) = words.pointer_mut(at) else { return };
    if let Some(c) = v.as_str().and_then(|w| T::read(w).ok()) {
        *v = c.name().into();
    }
}

/// Every name and every other word of `T` is read as what it stands for, by itself and out of JSON, and is written by its name; no two values share
/// one; a word of none is refused with `T::unknown`. `more`: what [`Choice::tidy`] makes of other spellings. For the test of each choice.
pub fn check_words<T: Choice + std::fmt::Debug + Serialize + serde::de::DeserializeOwned>(more: &[(&str, T)]) {
    let names = T::ALL.iter().map(|c| (c.name(), *c));
    for (word, c) in names.chain(T::ALSO.iter().copied()).chain(more.iter().copied()) {
        let json = serde_json::from_value::<T>(word.into());
        assert_eq!((T::read(word), json.ok()), (Ok(c), Some(c)), "{word}");
        assert_eq!(serde_json::to_value(c).ok(), Some(c.name().into()), "{word}");
    }
    for word in ["", "autoo", "f33", "\u{1}"] {
        assert_eq!(serde_json::from_value::<T>(word.into()).unwrap_err().to_string(), T::unknown(word));
    }
}
