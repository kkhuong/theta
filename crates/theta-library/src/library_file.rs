//! Reading the JSON of a library file (ranges, or structures) as Gson reads it into HRC's classes, and why one is not read.

use serde_json::{Map, Value};
use std::fmt;
use theta_history::jtext;
use theta_runtime::error::Case;
use theta_runtime::fault::Fault;

#[derive(Debug)]
pub enum LibraryFileError {
    NotJson(serde_json::Error),
    /// The file is JSON, but no object.
    NoObject,
    /// `what`: "a range folder".
    PartNoObject {
        what: &'static str,
    },
    /// `name` holds another kind of value than `expected` ("a number").
    OtherKind {
        name: &'static str,
        expected: &'static str,
    },
    NoNumber {
        name: &'static str,
        given: String,
    },
    NoPlace(String),
    NoPrize,
    PlaceTwice(i32),
    /// A tournament of SharkScope without a name: HRC fails on it.
    UnnamedTournament,
}

impl fmt::Display for LibraryFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use LibraryFileError::*;
        match self {
            NotJson(why) => write!(f, "not JSON: {why}"),
            NoObject => f.write_str("expected a JSON object"),
            PartNoObject { what } => write!(f, "{what} must be a JSON object"),
            OtherKind { name, expected } => write!(f, "{name}: expected {expected}"),
            NoNumber { name, given } => write!(f, "{name}: \"{given}\" is not a number"),
            NoPlace(given) => write!(f, "prizes: \"{given}\" is not a place"),
            NoPrize => f.write_str("prizes: a prize is null"),
            PlaceTwice(place) => write!(f, "prizes: duplicate place {place}"),
            UnnamedTournament => f.write_str("the tournament has no @name"),
        }
    }
}

impl std::error::Error for LibraryFileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LibraryFileError::NotJson(why) => Some(why),
            _ => None,
        }
    }
}

impl Case for LibraryFileError {
    fn fault(&self) -> Option<Fault> {
        None
    }
}

pub(crate) fn json(text: &str) -> Result<Value, LibraryFileError> {
    serde_json::from_str(text).map_err(LibraryFileError::NotJson)
}

/// `what`: what the object is, for the refusal ("a saved range").
pub(crate) fn object<'a>(
    value: &'a Value,
    what: &'static str,
) -> Result<&'a Map<String, Value>, LibraryFileError> {
    value
        .as_object()
        .ok_or(LibraryFileError::PartNoObject { what })
}

/// The list `name` of an object: empty where there is none, or null.
pub(crate) fn list<'a>(
    object: &'a Map<String, Value>,
    name: &'static str,
) -> Result<&'a [Value], LibraryFileError> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(list)) => Ok(list),
        Some(_) => Err(LibraryFileError::OtherKind {
            name,
            expected: "an array",
        }),
    }
}

/// What Gson's `Double` adapter accepts: a number or a string holding one.
pub(crate) fn number(value: &Value, name: &'static str) -> Result<Option<f64>, LibraryFileError> {
    let other = LibraryFileError::OtherKind {
        name,
        expected: "a number",
    };
    match value {
        Value::Null => Ok(None),
        Value::Number(number) => number.as_f64().map(Some).ok_or(other),
        Value::String(text) => match jtext::parse_double(Some(text)) {
            Ok(number) => Ok(Some(number)),
            Err(_) => Err(LibraryFileError::NoNumber {
                name,
                given: text.clone(),
            }),
        },
        _ => Err(other),
    }
}

/// What Gson's `String` adapter accepts: a string, a number or a boolean.
pub(crate) fn text(value: &Value, name: &'static str) -> Result<Option<String>, LibraryFileError> {
    match value {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(text.clone())),
        Value::Number(number) => Ok(Some(number.to_string())),
        Value::Bool(yes) => Ok(Some(yes.to_string())),
        _ => Err(LibraryFileError::OtherKind {
            name,
            expected: "a string",
        }),
    }
}
