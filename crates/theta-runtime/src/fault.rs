//! What an error means to the person who meets it, beside its text.
//!
//! Every operation answers an error with a text (`Result<_, String>`), written for whoever called it: it may name
//! arguments, storages or files. The command line, MCP and saved answers keep that text as it is. A [`Fault`] says the
//! same for a person at the app: a stable [`Code`], the argument at fault (`field`), one plain sentence and one on what
//! to do. It is made where the error is ([`Fault::text`], which gives the text back) and joined to the answer at the
//! server's edge ([`annotate`]), or where an error is kept to be read later ([`Told`]), so nothing in between has to carry it: an error passes through many layers that only
//! know texts, some of which put a context in front of it (a flop of a report).
//!
//! The faults made last are kept by their text ([`KEPT`]). [`of`] finds the one whose text is in an answer's error. The
//! texts are whole sentences with the names and numbers of their case: the same text is the same fault, whichever request
//! made it. A fault no longer kept, or an error without one, is answered with its text alone, as before.

pub mod said;

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

/// Faults kept at most: many times what is made between an error and its answer.
const KEPT: usize = 256;

macro_rules! codes {
    ($($(#[$doc:meta])* $name:ident = $text:literal,)*) => {
        /// The kinds of errors the app tells apart. Their names (`as_str`) are part of the API: they are never renamed.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Code { $($(#[$doc])* $name,)* }

        impl Code {
            /// Every code, for the docs and the tests.
            pub const ALL: &'static [Code] = &[$(Code::$name,)*];

            pub fn as_str(self) -> &'static str {
                match self { $(Code::$name => $text,)* }
            }
        }
    };
}

codes! {
    /// A range with no hands in it.
    RangeEmpty = "range_empty",
    /// A range text that cannot be read.
    RangeText = "range_text",
    /// Every hand of a range uses a card of the board.
    RangeOffBoard = "range_off_board",
    /// The players cannot all hold a hand of their range at once.
    NoDeal = "no_deal",
    /// The board: too few or too many cards, a card twice, a card that is none.
    Board = "board",
    /// The pot or a stack is not above 0, or the stacks do not fit together.
    Stacks = "stacks",
    /// The blinds or antes.
    Blinds = "blinds",
    /// A bet size that cannot be read or used.
    BetSize = "bet_size",
    /// The rake.
    Rake = "rake",
    /// The prizes of a tournament model.
    Payouts = "payouts",
    /// A tournament model (FGS) that needs to know who sits where.
    Seating = "seating",
    /// The number of future hands of FGS.
    FgsDepth = "fgs_depth",
    /// The folded players' ranges (bunching).
    Bunching = "bunching",
    /// The solve needs more memory than there is, or than was allowed.
    Memory = "memory",
    /// A GPU was asked for and cannot be used.
    Gpu = "gpu",
    /// The solve's storage cannot take a nodelock or a player model.
    StorageLock = "storage_lock",
    /// A file that holds the strategies only, where a solve would go on from it.
    StrategyOnly = "strategy_only",
    /// A nodelock that cannot be made as asked.
    Nodelock = "nodelock",
    /// A player model that does not exist or cannot be used or changed.
    Model = "model",
    /// A solved spot, a hand or a match the server no longer has.
    Gone = "gone",
    /// A file that is not there.
    FileMissing = "file_missing",
    /// A file theta cannot read: damaged, or not one of its kinds.
    FileUnreadable = "file_unreadable",
    /// A file another page or operation opens.
    FileKind = "file_kind",
    /// A file another version of theta wrote.
    FileVersion = "file_version",
    /// A .cfr file or a report, which theta neither opens nor saves for now.
    FileParked = "file_parked",
    /// A .cfr without the settings theta writes beside it: theta needs them to open it.
    FileSettings = "file_settings",
    /// A solve whose tree is not the one its settings give in this version of theta: solve it again.
    FileTree = "file_tree",
    /// A file outside the folder the server may use.
    FileOutside = "file_outside",
    /// Stopped before there was anything to show. Not a failure.
    Stopped = "stopped",
    /// Arguments the operation does not take: a program's mistake, not the user's.
    BadRequest = "bad_request",
    /// A file is there already, and the call does not say that it may be written over.
    FileThere = "file_there",
    /// A value its field does not take.
    Value = "value",
    /// The solve gave values that are not numbers.
    BrokeDown = "broke_down",
    /// A bug in theta.
    Internal = "internal",
}

/// An error as a person needs it. `plain`: one sentence on what is wrong; `fix`: one on what to do; `field`: the
/// argument at fault, as the operation names it (`"oop_range"`, `"bets.river"`, `"players.1.range"`).
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub code: Code,
    pub field: Option<String>,
    pub plain: String,
    pub fix: Option<String>,
}

impl Fault {
    pub fn new(code: Code, plain: impl Into<String>) -> Fault {
        Fault {
            code,
            field: None,
            plain: plain.into(),
            fix: None,
        }
    }

    pub fn field(mut self, field: impl Into<String>) -> Fault {
        self.field = Some(field.into());
        self
    }

    pub fn fix(mut self, fix: impl Into<String>) -> Fault {
        self.fix = Some(fix.into());
        self
    }

    /// The error's own text, for `Err(..)`; the fault is kept beside it.
    pub fn text(self, text: impl Into<String>) -> String {
        let text = text.into();
        let mut kept = KEEP.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(t, _)| *t != text);
        if kept.len() >= KEPT {
            kept.pop_front();
        }
        kept.push_back((text.clone(), self));
        text
    }

    /// `"code"`, `"field"`, `"plain"` and `"fix"` (what is not known is left out).
    pub fn json(&self) -> Value {
        let mut out = json!({"code": self.code.as_str(), "plain": self.plain});
        if let Some(f) = &self.field {
            out["field"] = json!(f);
        }
        if let Some(f) = &self.fix {
            out["fix"] = json!(f);
        }
        out
    }
}

static KEEP: Mutex<VecDeque<(String, Fault)>> = Mutex::new(VecDeque::new());

/// How the error of arguments an operation cannot read begins, and that of a panic: made in several crates.
pub const BAD_ARGUMENTS: &str = "invalid arguments: ";
pub const INTERNAL: &str = "internal error";

/// Whether `text` stands in `error` as a sentence of its own: at its start, or behind a context ("Kh7d2c: "). A short text
/// can be a piece of another error ("stacks must be positive" in "other_stacks must be positive numbers").
fn says(error: &str, text: &str) -> bool {
    error
        .match_indices(text)
        .any(|(at, _)| at == 0 || error[..at].ends_with(": "))
}

/// The fault of an error text: the kept one whose text is in it, the longest first (the most said), then the latest;
/// else what the fixed texts of this crate say.
pub fn of(error: &str) -> Option<Fault> {
    let kept = KEEP.lock().unwrap_or_else(PoisonError::into_inner);
    let made = kept
        .iter()
        .filter(|(t, _)| !t.is_empty() && says(error, t))
        .max_by_key(|(t, _)| t.len())
        .map(|(_, f)| f.clone());
    drop(kept);
    made.or_else(|| {
        if error.contains(crate::interrupt::STOPPED) {
            Some(said::stopped())
        } else if says(error, BAD_ARGUMENTS) {
            Some(said::bad_request())
        } else if error.contains(INTERNAL) {
            Some(said::internal())
        } else {
            None
        }
    })
}

/// `"{context}: {error}"`, the plain sentence with the context in front too.
pub fn within(context: &str, error: &str) -> String {
    let text = format!("{context}: {error}");
    match of(error) {
        Some(f) => Fault {
            plain: format!("{context}: {}", f.plain),
            ..f
        }
        .text(text),
        None => text,
    }
}

/// `error` with a fault, unless it has one already.
pub fn or(error: String, fault: impl FnOnce() -> Fault) -> String {
    if of(&error).is_some() {
        error
    } else {
        fault().text(error)
    }
}

/// An error kept to be read later (a failed job, a live session, a finished report), with its fault, found when it is made:
/// read again much later, other errors with the same text may have been made, and the faults kept then are gone.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    text: String,
    fault: Option<Fault>,
}

impl From<String> for Told {
    fn from(text: String) -> Told {
        let fault = of(&text);
        Told { text, fault }
    }
}

impl Told {
    /// `{"error"}` with the fault's fields beside it.
    pub fn json(&self) -> Value {
        let mut out = json!({"error": self.text});
        self.join(&mut out);
        out
    }

    /// Puts the error and its fault's fields into an answer.
    pub fn join(&self, answer: &mut Value) {
        answer["error"] = json!(self.text);
        if let Some(Value::Object(fields)) = self.fault.as_ref().map(Fault::json) {
            for (k, v) in fields {
                answer[k] = v;
            }
        }
    }

    /// The text, to be returned as an error again: its fault is the one kept for it from here on.
    pub fn again(&self) -> String {
        match &self.fault {
            Some(f) => f.clone().text(self.text.clone()),
            None => self.text.clone(),
        }
    }
}

/// Puts the fault's fields beside an answer's `"error"` text, which stays as it is. A job or a session (they have a
/// `"state"`) says its own ([`Told`]).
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

    #[test]
    fn codes_are_words_of_their_own() {
        let mut names: Vec<&str> = Code::ALL.iter().map(|c| c.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Code::ALL.len());
        assert!(names
            .iter()
            .all(|n| n.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')));
    }
}
