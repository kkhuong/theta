//! The way across for crates whose errors are still texts (`Result<_, String>`): an [`Error`] becomes its text and is found again by it.
//! Everything that looks an error up by its text is in this file. It goes away with the last such crate: delete it, and what does not
//! compile then still leans on it. Converted crates use nothing here but the two `From`, without naming them.
//!
//! The errors with a fault made last are kept ([`KEPT`]). The texts are whole sentences with the names and numbers of their case: the same text
//! is the same fault, whichever request made it. One no longer kept goes on with its text alone.

use super::Error;
use crate::fault::{said, Fault};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

/// Errors kept at most: many times what is made between an error and its answer.
const KEPT: usize = 256;

static KEEP: Mutex<VecDeque<(String, Error)>> = Mutex::new(VecDeque::new());

/// How the error of arguments an operation cannot read begins, and that of a panic: made in several crates.
const BAD_ARGUMENTS: &str = "invalid arguments: ";
const INTERNAL: &str = "internal error";

/// Keeps `error`, if it has a fault, for whoever will have its text only.
pub(super) fn remember(error: &Error) {
    if error.fault().is_none() {
        return;
    }
    let text = error.to_string();
    let mut kept = KEEP.lock().unwrap_or_else(PoisonError::into_inner);
    kept.retain(|(t, _)| *t != text);
    if kept.len() >= KEPT {
        kept.pop_front();
    }
    kept.push_back((text, error.clone()));
}

/// Whether `text` stands in `error` as a sentence of its own: at its start, or behind a context ("Kh7d2c: "). A short text
/// can be a piece of another error ("stacks must be positive" in "other_stacks must be positive numbers").
fn says(error: &str, text: &str) -> bool {
    error.match_indices(text).any(|(at, _)| at == 0 || error[..at].ends_with(": "))
}

/// The kept error whose text is in `error`, the longest first (the most said), then the latest.
fn kept(error: &str) -> Option<(String, Error)> {
    let kept = KEEP.lock().unwrap_or_else(PoisonError::into_inner);
    kept.iter().filter(|(t, _)| !t.is_empty() && says(error, t)).max_by_key(|(t, _)| t.len()).cloned()
}

/// The fault of a text nobody kept: what the fixed texts say.
fn fixed(error: &str) -> Option<Fault> {
    if error.contains(crate::interrupt::STOPPED) {
        Some(said::stopped())
    } else if says(error, BAD_ARGUMENTS) {
        Some(said::bad_request())
    } else if error.contains(INTERNAL) {
        Some(said::internal())
    } else {
        None
    }
}

/// The fault of an error text.
pub fn of(error: &str) -> Option<Fault> {
    kept(error).and_then(|(_, e)| e.fault().cloned()).or_else(|| fixed(error))
}

impl From<String> for Error {
    /// The error that became this text, with what stands before it as a context; or a new one.
    #[track_caller]
    fn from(text: String) -> Error {
        if let Some((t, e)) = kept(&text) {
            match text.strip_suffix(&t) {
                Some("") => return e,
                Some(before) if before.ends_with(": ") => return e.context(&before[..before.len() - 2]),
                _ => (),
            }
        }
        let fault = of(&text);
        let mut e = Error::new(text);
        e.0.fault = fault;
        e
    }
}

impl From<Error> for String {
    /// The text. (The chain ends here: it is logged.)
    fn from(e: Error) -> String {
        e.log();
        remember(&e);
        e.to_string()
    }
}

impl From<String> for crate::gpu_fault::DeviceError {
    #[track_caller]
    fn from(e: String) -> crate::gpu_fault::DeviceError {
        Error::from(e).into()
    }
}

/// For a topic's error type that a crate with texts meets: `?` takes it there too.
#[macro_export]
macro_rules! as_text {
    ($($case:ty),+) => { $(
        impl From<$case> for String {
            fn from(e: $case) -> String {
                $crate::error::Error::from(e).into()
            }
        }
    )+ };
}

crate::as_text!(crate::stored::FileError);

impl From<crate::gpu_fault::DeviceError> for String {
    fn from(e: crate::gpu_fault::DeviceError) -> String {
        Error::from(e).into()
    }
}

impl Fault {
    /// As [`Fault::error`], for an error that is a text.
    #[track_caller]
    pub fn text(self, text: impl Into<String>) -> String {
        self.error(text).to_string()
    }
}

/// [`Error::within`] for a text.
#[track_caller]
pub fn within(context: &str, error: &str) -> String {
    Error::from(error.to_string()).within(context).to_string()
}

/// [`Error::or_fault`] for a text.
pub fn or(error: String, fault: impl FnOnce() -> Fault) -> String {
    match of(&error) {
        Some(_) => error,
        None => fault().text(error),
    }
}

/// An error kept to be read later (a failed job, a live session, a finished report).
pub type Told = Error;

impl Error {
    /// The text, to be returned as an error again.
    pub fn again(&self) -> String {
        self.clone().into()
    }
}

/// Puts the fault's fields beside an answer's `"error"` text, which stays as it is. A job or a session (they have a
/// `"state"`) says its own ([`Error::join`]).
pub fn annotate(answer: &mut Value) {
    if !has_error(answer) {
        return;
    }
    let Some(fault) = answer["error"].as_str().and_then(of) else {
        return;
    };
    if let (Some(o), Value::Object(fields)) = (answer.as_object_mut(), fault.json()) {
        for (k, x) in fields {
            o.entry(k).or_insert(x);
        }
    }
}

/// Whether [`annotate`] has anything to look at: a big answer without an error is not copied for it.
pub fn has_error(answer: &Value) -> bool {
    answer.get("error").is_some_and(Value::is_string) && answer.get("state").is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::Code;
    use serde_json::json;

    #[test]
    fn the_text_stays_and_the_fault_is_found() {
        let e = Fault::new(Code::RangeEmpty, "Hero's range is empty.")
            .field("oop_range")
            .fix("Add a hand.")
            .text("test 1: the OOP range is empty");
        assert_eq!(e, "test 1: the OOP range is empty");
        let f = of(&format!("Kh7d2c: {e}")).unwrap();
        assert_eq!(
            (f.code, f.field.as_deref()),
            (Code::RangeEmpty, Some("oop_range"))
        );
        assert_eq!(of("test 1: something else"), None);
        let w = within("Kh7d2c", &e);
        assert_eq!(w, "Kh7d2c: test 1: the OOP range is empty");
        assert_eq!(of(&w).unwrap().plain, "Kh7d2c: Hero's range is empty.");
        assert_eq!(
            or(w, || unreachable!()),
            "Kh7d2c: test 1: the OOP range is empty"
        );
        assert_eq!(
            of("equity: invalid arguments: missing field `x`")
                .unwrap()
                .code,
            Code::BadRequest
        );
        assert_eq!(
            of("the session failed: internal error: index 7")
                .unwrap()
                .code,
            Code::Internal
        );
        assert_eq!(of(crate::interrupt::STOPPED).unwrap().code, Code::Stopped);
        assert_eq!(
            within("Kh7d2c", "test 1, no fault"),
            "Kh7d2c: test 1, no fault"
        );
    }

    #[test]
    fn answers_get_the_fields_beside_the_text() {
        let e = Fault::new(Code::Memory, "Too big.")
            .fix("Fewer sizes.")
            .text("test 2: needs 99 MB");
        let mut v = json!({"error": e});
        annotate(&mut v);
        assert_eq!(
            v,
            json!({"error": "test 2: needs 99 MB", "code": "memory", "plain": "Too big.", "fix": "Fewer sizes."})
        );
        // Kept for later: with its fault, whatever is said with the same text meanwhile.
        let told = Told::from(e.clone());
        Fault::new(Code::Rake, "Another.").text(e.clone());
        let mut job = json!({"state": "failed"});
        told.join(&mut job);
        assert_eq!((&job["error"], &job["code"]), (&json!(e), &json!("memory")));
        let same = job.clone();
        annotate(&mut job);
        assert_eq!(job, same);
        assert_eq!(of(&told.again()).unwrap().code, Code::Memory);
        assert_eq!(
            Told::from("test 2, no fault".to_string()).json(),
            json!({"error": "test 2, no fault"})
        );
        assert!(!has_error(&json!({"error": null})));
        let mut v = json!({"error": "test 2, an error nobody described"});
        annotate(&mut v);
        assert_eq!(v, json!({"error": "test 2, an error nobody described"}));
    }

    /// A fault made earlier for another error, whose text is a piece of this one, is not this error's.
    #[test]
    fn a_piece_of_another_error_is_not_its_fault() {
        let e = Fault::new(Code::Stacks, "Every seat.").text("test 3 stacks must be positive");
        assert!(of(&format!("Kh7d2c: {e}")).is_some());
        assert_eq!(of(&format!("other_{e} numbers")), None);
    }
}
