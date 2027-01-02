//! The one error of Theta: a value that knows what went wrong, from where it is made to the edge (command line, website, MCP, app,
//! saved answer).
//!
//! **What it carries.** Its text, for whoever called (it may name arguments and files); the [`Fault`] of an error a person meets at the app
//! (the stable [`Code`], the field, a plain sentence, the way out); the contexts it passed through (which file, flop, player), each with
//! its place in the program; the foreign error behind it; and where it was made. It is one box: a `Result<(), Error>` is a pointer.
//!
//! **A topic with cases has a type of its own**: an enum whose variants hold the values of the case, each with its text beside it, that implements
//! [`Case`] (`stored::FileError`; theta-postflop's `NoDeal`, `TreeError`, `NoNode`, `NoLine`, `LockError`, `OtherGame`; theta-play's `NotAllowed`). The
//! signature then says what can go wrong, and a new case is one variant and one text. A function that can fail in several topics returns
//! [`Error`], which any of them becomes by `?`; [`Error::case`] gives the case back. No enum repeats [`Code`], and none only wraps a text,
//! but for `gpu_fault::DeviceError`: its three cases are what the caller does next (another device, a stop), whatever the driver said.
//! **An error that stands alone** is `err!("gpu_share {s}: between 0 and 1")`, or `said::gpu().error(text)` where a person needs a sentence. A
//! text says WHAT was wrong, WHERE (the argument, file, player, flop), the value found and what was expected.
//! **Context** is added one way, everywhere: `.context(path.display())?` on the `Result` ([`Context`]). It stands before the text with ": ", and
//! is only written out when there is an error.
//! **A foreign error** (io, serde, zip) becomes the cause and lends its text: `?` and `.context(..)` do that for io and JSON,
//! [`Error::from_cause`] for any other, and `err!(..).caused_by(e)` where the text is ours; in a variant it is the `source`.
//! A `Deserialize` of ours gives its error to [`for_serde`], and who reads by it asks [`through_serde`] (`words` does).
//! **A decision** is a `match` on the topic's type, or asks [`Error::is`] or [`Error::case`]; never the text.
//!
//! **Printing.** `{e}`: the contexts and the text, as a user reads them. [`Error::json`]: `error`, and `code`, `field`, `plain`, `fix` of the
//! fault. `{e:?}` and [`Error::log`] (stderr, with `THETA_DEBUG`): the whole chain with file and line. The chain never goes into an answer.
//!
//! **Why types by topic under one struct, and not an enum for each crate that wraps those below it** (thiserror's usual way):
//! 1. A crate's enum names crates, not what went wrong; most of ours fail in several topics at once (a file, its tree, its deals).
//! 2. With wrapping, a new case is a variant and a conversion in every crate above; here nothing between the source and the edge changes.
//! 3. Contexts, causes, places and the answer's fields would be written again in each enum; here they are written once.
//! 4. Most of about 2,700 places are one sentence nobody tells apart: a variant for each would be a list nobody reads.
//! 5. `anyhow` has no code, field or plain sentence for the app, and `thiserror` writes only the `Display` of an enum: both would stand beside this.
//! 6. Where cases belong together, the `match` the compiler holds complete is worth its lines: there is the topic's type.
//!
//! **The way across.** Crates that still answer `Result<_, String>` go through [`bridge`], and only there. A text holds no value: an error
//! that crossed such a crate has its code again where it has one, but its case is gone ([`Error::case`] is None), and without a code its cause too. So
//! nothing decides by a case beyond a crate with texts. The bridge goes away with the last of them
//! (scripts/check-repeats.sh counts what is left, `string-error`).

pub mod bridge;

use crate::fault::{Code, Fault};
use crate::number_text::{no_number, Asked};
use serde_json::{json, Value};
use std::any::Any;
use std::fmt::{self, Display};
use std::panic::Location;
use std::sync::Arc;

/// See the module.
#[derive(Clone)]
pub struct Error(Box<Inner>);

type Cause = Arc<dyn std::error::Error + Send + Sync>;

/// An error type of one topic (reading a file, dealing hands, a nodelock): an enum whose variants hold the values of their case, with the text of
/// each in its `Display`. A foreign error in a variant is its `source`. `?` and `.context(..)` make an [`Error`] of it, which keeps the case
/// ([`Error::case`]): context, printing and the answer's fields are written once, here.
pub trait Case: std::error::Error + Any + Send + Sync {
    /// What it means to a person; None: its text is all there is.
    fn fault(&self) -> Option<Fault> {
        None
    }
}
type Place = &'static Location<'static>;

#[derive(Clone)]
struct Inner {
    text: String,
    fault: Option<Fault>,
    made: Place,
    /// From the inside out.
    passed: Vec<(String, Place)>,
    /// The first of `passed` that the text says already ([`Error::reworded`]).
    reworded: usize,
    cause: Option<Cause>,
    case: Option<Arc<dyn Case>>,
}

/// An [`Error`] with a text made as by `format!`.
#[macro_export]
macro_rules! err {
    ($($text:tt)*) => { $crate::error::Error::new(format!($($text)*)) };
}

impl Error {
    #[track_caller]
    pub fn new(text: impl Into<String>) -> Error {
        Error(Box::new(Inner { text: text.into(), fault: None, made: Location::caller(), passed: vec![], reworded: 0, cause: None, case: None }))
    }

    /// The error `cause` of another library, with its text.
    #[track_caller]
    pub fn from_cause(cause: impl std::error::Error + Send + Sync + 'static) -> Error {
        Error::new(cause.to_string()).caused_by(cause)
    }

    pub fn caused_by(mut self, cause: impl std::error::Error + Send + Sync + 'static) -> Error {
        self.0.cause = Some(Arc::new(cause));
        self
    }

    /// What it passed through on its way: `"{context}: {error}"`. On a `Result`: [`Context::context`].
    #[track_caller]
    pub fn context(mut self, context: impl Display) -> Error {
        self.0.passed.push((context.to_string(), Location::caller()));
        self
    }

    /// As [`Error::context`], said in the plain sentence too: for what the person must know to find the fault (which flop of a report).
    #[track_caller]
    pub fn within(mut self, context: impl Display) -> Error {
        if let Some(f) = &mut self.0.fault {
            f.plain = format!("{context}: {}", f.plain);
        }
        self.context(context).known()
    }

    /// With other words for all it says so far, where a context cannot say it (words behind it, a sentence around it).
    pub fn reworded(mut self, words: impl FnOnce(&str) -> String) -> Error {
        self.0.text = words(&self.to_string());
        self.0.reworded = self.0.passed.len();
        self.known()
    }

    /// With `fault`, unless it has one already: what is said nearer to the source is the more exact.
    pub fn or_fault(mut self, fault: impl FnOnce() -> Fault) -> Error {
        if self.0.fault.is_none() {
            self.0.fault = Some(fault());
        }
        self.known()
    }

    /// Crates that hand on a text find the fault again by it.
    fn known(self) -> Error {
        bridge::remember(&self);
        self
    }

    pub fn fault(&self) -> Option<&Fault> {
        self.0.fault.as_ref()
    }

    pub fn is(&self, code: Code) -> bool {
        self.fault().is_some_and(|f| f.code == code)
    }

    /// The case of the topic's own type it was made from, if it was one of `C`: for a caller that goes on by more than the code.
    pub fn case<C: Case>(&self) -> Option<&C> {
        let case: &dyn Any = self.0.case.as_deref()?;
        case.downcast_ref()
    }

    /// The foreign error behind it: its own, or the one its case holds.
    fn behind(&self) -> Option<&(dyn std::error::Error + 'static)> {
        let own = self.0.cause.as_deref().map(|c| c as &dyn std::error::Error);
        own.or_else(|| self.0.case.as_deref()?.source())
    }

    /// `"error"`, and the fault's fields beside it.
    pub fn json(&self) -> Value {
        let mut out = json!({});
        self.join(&mut out);
        out
    }

    /// Puts the fields of [`Error::json`] into an answer.
    pub fn join(&self, answer: &mut Value) {
        answer["error"] = json!(self.to_string());
        if let Some(Value::Object(fields)) = self.fault().map(Fault::json) {
            for (k, v) in fields {
                answer[k] = v;
            }
        }
    }

    /// Prints the whole chain where `THETA_DEBUG` is set. Every edge does it for the errors it answers with.
    pub fn log(&self) {
        if crate::environment::DEBUG.on() {
            eprintln!("{self:?}");
        }
    }
}

/// Says the same: for `assert_eq!`. (A decision asks [`Error::is`].)
impl PartialEq for Error {
    fn eq(&self, other: &Error) -> bool {
        self.fault() == other.fault() && self.to_string() == other.to_string()
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (context, _) in self.0.passed[self.0.reworded..].iter().rev() {
            write!(f, "{context}: ")?;
        }
        f.write_str(&self.0.text)
    }
}

/// For a developer: the text, then a line for each step with its place, the source last.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")?;
        if let Some(fault) = self.fault() {
            write!(f, "\n  code {}", fault.code.as_str())?;
            if let Some(field) = &fault.field {
                write!(f, ", field {field}")?;
            }
        }
        for (context, at) in self.0.passed.iter().rev() {
            write!(f, "\n  {at}: in {context}")?;
        }
        write!(f, "\n  {}: made here: {}", self.0.made, self.0.text)?;
        let mut cause = self.behind();
        while let Some(c) = cause {
            if let Some(ours) = c.downcast_ref::<Error>() {
                return write!(f, "\n  because: {ours:?}");
            }
            write!(f, "\n  because: {c}")?;
            cause = c.source();
        }
        Ok(())
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.behind()
    }
}

impl<C: Case> From<C> for Error {
    #[track_caller]
    fn from(case: C) -> Error {
        let mut e = Error::new(case.to_string());
        e.0.fault = case.fault();
        e.0.case = Some(Arc::new(case));
        e.known()
    }
}

thread_local! {
    /// The error on its way through serde, which carries a text only.
    static IN_SERDE: std::cell::Cell<Option<Error>> = const { std::cell::Cell::new(None) };
}

/// `e` as an error of a `Deserialize`: [`through_serde`] gives it back whole.
pub fn for_serde<E: serde::de::Error>(e: Error) -> E {
    let text = E::custom(&e);
    IN_SERDE.set(Some(e));
    text
}

/// What `read` reads by serde; its error with the fault of the one a `Deserialize` gave to [`for_serde`].
#[track_caller]
pub fn through_serde<T>(read: impl FnOnce() -> Result<T, serde_json::Error>) -> Result<T, Error> {
    IN_SERDE.set(None);
    let e = match read() {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    let mut told = Error::from(e);
    // (An untagged enum tries one form after the other, and then speaks for itself.)
    if let Some(ours) = IN_SERDE.take().filter(|ours| told.0.text.starts_with(&ours.to_string())) {
        told.0.fault = ours.0.fault.clone();
        told.0.cause = Some(Arc::new(ours));
    }
    Err(told)
}

impl From<&'static str> for Error {
    #[track_caller]
    fn from(text: &'static str) -> Error {
        Error::new(text)
    }
}

impl From<std::io::Error> for Error {
    #[track_caller]
    fn from(e: std::io::Error) -> Error {
        Error::from_cause(e)
    }
}

impl From<serde_json::Error> for Error {
    #[track_caller]
    fn from(e: serde_json::Error) -> Error {
        Error::from_cause(e)
    }
}

impl Fault {
    /// An error with this fault; `text`: its own, for whoever called.
    #[track_caller]
    pub fn error(self, text: impl Into<String>) -> Error {
        let mut e = Error::new(text);
        e.0.fault = Some(self);
        e.known()
    }
}

/// Arguments an operation does not take, and why.
#[track_caller]
pub fn invalid_arguments(why: impl Into<Error>) -> Error {
    in_plain_words(why.into()).context("invalid arguments").or_fault(crate::fault::said::bad_request)
}

/// What serde says of a value, in words a player understands where it has words of its own.
pub(crate) fn in_plain_words(why: Error) -> Error {
    match a_text_for_a_number(&why.to_string()) {
        Some(plain) => why.reworded(|_| plain),
        None => why,
    }
}

/// serde's `invalid type: string "1,5", expected f64` in words a player understands. (Read from serde's own sentence: the arguments go to a hundred structs, and
/// only it knows at which field of which one it stopped. Another wording of serde's loses these words, not the refusal, and typed_numbers.rs of theta-api fails.)
fn a_text_for_a_number(why: &str) -> Option<String> {
    let (before, rest) = why.split_once("invalid type: string \"")?;
    let (text, expected) = rest.split_once("\", expected ")?;
    let (kind, behind) = expected.split_once(' ').map_or((expected, ""), |(kind, _)| (kind, &expected[kind.len()..]));
    /// The numbers serde names, with what is asked for.
    const NUMBERS: [(&[&str], Asked); 2] = [(&["f64", "f32"], Asked::Any), (&["usize", "u64", "u32", "u16", "u8", "i64", "i32"], Asked::Whole)];
    let asked = NUMBERS.iter().find(|(kinds, _)| kinds.contains(&kind))?.1;
    Some(format!("{before}{}, without quotes{behind}", no_number(text, asked)))
}

/// Adds the context to the error of a `Result`.
pub trait Context<T> {
    /// `context` may be a `format_args!(..)`: nothing is written out unless there is an error.
    fn context(self, context: impl Display) -> Result<T, Error>;
}

impl<T, E: Into<Error>> Context<T> for Result<T, E> {
    #[track_caller]
    fn context(self, context: impl Display) -> Result<T, Error> {
        match self {
            Ok(v) => Ok(v),
            Err(e) => Err(e.into().context(context)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::said;

    fn read(path: &str) -> Result<String, Error> {
        std::fs::read_to_string(path).context(path)
    }

    fn report(path: &str) -> Result<String, Error> {
        let text = read(path).context(format_args!("flop {}", "Kh7d2c"))?;
        Ok(text)
    }

    #[test]
    fn a_result_stays_small() {
        assert_eq!(size_of::<Result<(), Error>>(), size_of::<usize>());
    }

    #[test]
    fn the_chain_says_each_step_its_place_and_the_cause() {
        let e = report("not-there").unwrap_err();
        let io = std::io::Error::from_raw_os_error(2).to_string();
        assert_eq!(e.to_string(), format!("flop Kh7d2c: not-there: {io}"));
        let chain = format!("{e:?}");
        let lines: Vec<&str> = chain.lines().map(str::trim).collect();
        assert_eq!(lines.len(), 5, "{chain}");
        assert_eq!(lines[0], e.to_string());
        for (line, end) in [(1, "in flop Kh7d2c"), (2, "in not-there"), (3, &format!("made here: {io}"))] {
            assert!(lines[line].contains("error.rs:") && lines[line].ends_with(end), "{chain}");
        }
        assert_eq!(lines[4], format!("because: {io}"));
        let cause = std::error::Error::source(&e).unwrap().downcast_ref::<std::io::Error>();
        assert_eq!(cause.unwrap().kind(), std::io::ErrorKind::NotFound);
    }

    /// `?` names the line it stands on, not one of the standard library.
    #[test]
    fn a_question_mark_is_a_place() {
        let number = || -> Result<i32, Error> { Ok(serde_json::from_str("x")?) };
        assert!(format!("{:?}", number().unwrap_err()).contains("error.rs:"));
        let fixed = || -> Result<i32, Error> { Ok(None.ok_or("nothing there")?) };
        assert!(format!("{:?}", fixed().unwrap_err()).contains("error.rs:"));
    }

    /// serde knows texts only: the fault goes by its side, and only with its own error.
    #[test]
    fn the_fault_goes_through_serde() {
        #[derive(Debug)]
        struct Pot;
        impl<'de> serde::Deserialize<'de> for Pot {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Pot, D::Error> {
                f64::deserialize(d)?;
                Err(for_serde(said::pot().error("test 4: no pot")))
            }
        }
        #[derive(serde::Deserialize, Debug)]
        #[serde(untagged)]
        enum Either {
            Pot(#[allow(dead_code)] Pot),
            Word(#[allow(dead_code)] String),
        }
        let e = through_serde(|| serde_json::from_str::<Pot>("1")).unwrap_err();
        assert!(e.is(Code::Stacks) && e.to_string().starts_with("test 4: no pot"), "{e:?}");
        assert_eq!(through_serde(|| serde_json::from_str::<Pot>("true")).unwrap_err().fault(), None);
        assert_eq!(through_serde(|| serde_json::from_str::<Either>("1")).unwrap_err().fault(), None);
        assert!(matches!(through_serde(|| serde_json::from_str::<Either>("\"x\"")), Ok(Either::Word(_))));
    }

    #[derive(Debug)]
    enum Reading {
        Gone { path: String, why: std::io::Error },
        Short { bytes: usize },
    }

    impl Display for Reading {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                Reading::Gone { path, why } => write!(f, "test 7: {path}: {why}"),
                Reading::Short { bytes } => write!(f, "test 7: {bytes} bytes"),
            }
        }
    }

    impl std::error::Error for Reading {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            match self {
                Reading::Gone { why, .. } => Some(why),
                Reading::Short { .. } => None,
            }
        }
    }

    impl Case for Reading {
        fn fault(&self) -> Option<Fault> {
            matches!(self, Reading::Short { .. }).then(|| said::file_unreadable("a.theta"))
        }
    }

    /// A topic's own type goes up as any other error, and whoever needs the case has it back with its values.
    #[test]
    fn a_topics_case_stays_in_the_error() {
        let up = |case: Reading| -> Result<(), Error> { Err(case).context("a report") };
        let short = up(Reading::Short { bytes: 7 }).unwrap_err();
        assert_eq!((short.to_string().as_str(), short.is(Code::FileUnreadable)), ("a report: test 7: 7 bytes", true));
        assert!(matches!(short.case(), Some(Reading::Short { bytes: 7 })));
        let gone = up(Reading::Gone { path: "b".into(), why: std::io::ErrorKind::NotFound.into() }).unwrap_err();
        assert!(gone.fault().is_none() && std::error::Error::source(&gone).unwrap().is::<std::io::Error>());
        assert!(format!("{gone:?}").contains("because: "), "{gone:?}");
        assert!(err!("test 7").case::<Reading>().is_none());
    }

    #[test]
    fn the_fault_stays_through_every_context() {
        let e = said::pot().error("test 5: pot -3").context("a.theta").reworded(|e| format!("{e} (player 2)"));
        assert_eq!(e.to_string(), "a.theta: test 5: pot -3 (player 2)");
        assert!(e.is(Code::Stacks) && !e.is(Code::Rake));
        let plain = said::pot().plain;
        assert_eq!(e.json()["plain"], json!(plain));
        assert_eq!(e.clone().or_fault(said::rake).fault(), e.fault());
        assert_eq!(e.within("Kh7d2c").fault().unwrap().plain, format!("Kh7d2c: {plain}"));
        assert_eq!(err!("test 5, no fault").json(), json!({"error": "test 5, no fault"}));
        assert!(err!("test 5").or_fault(said::rake).is(Code::Rake));
        let e = invalid_arguments("missing field `x`");
        assert_eq!((e.to_string().as_str(), e.is(Code::BadRequest)), ("invalid arguments: missing field `x`", true));
        assert!(invalid_arguments(said::rake().error("test 5: rake 2")).is(Code::Rake));
        let plain = |why: &'static str| invalid_arguments(why).to_string();
        assert_eq!(plain("invalid type: string \"1,5\", expected f64"), "invalid arguments: \"1,5\" is no number: write 1.5, without quotes");
        assert_eq!(plain("trust: invalid type: string \"100\", expected u32 at line 1 column 9"), "invalid arguments: trust: \"100\" is no whole number: write 100, without quotes at line 1 column 9");
        for other in ["invalid type: string \"1,5\", expected a sequence", "invalid type: null, expected f64"] {
            assert_eq!(plain(other), format!("invalid arguments: {other}"));
        }
    }
}
