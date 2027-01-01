//! What an error means to the person who meets it, beside its text: a stable [`Code`], the argument at fault (`field`), one plain sentence and one
//! on what to do. An [`Error`](crate::error::Error) carries it from where it is made ([`Fault::error`]); the sentences are in [`said`].

pub mod said;

// (For the crates whose errors are texts.)
pub use crate::error::bridge::{annotate, has_error, of, or, within, Told};

use serde_json::{json, Value};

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

#[cfg(test)]
mod tests {
    use super::*;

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
