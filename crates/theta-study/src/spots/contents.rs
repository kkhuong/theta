//! What a file of a 2-way spot says of it beside its numbers: `settings` of a `.theta` file (docs/reference/theta-format.md), and what lies beside a `.cfr`.
//! The one place that knows those words.
//!
//! The open spot holds [`Kept`] as it is: saving writes it, opening puts it back. So a field a spot has to remember goes into [`Kept`] and is in every file
//! from then on; there is no list of fields to add it to, in saving or in opening. Every field has to be there, null where there is nothing. A name that is
//! not known here is a newer Theta's: passed over, and named to whoever opens the file (`file_notes::PARTS`, held to these structs by `ways_in_tests.rs`).

use super::aim::Aim;
use super::ladder_record::{self, Side};
use super::pace::Pace;
use crate::models::postflop::Fit;
use super::resolved::{named, Inputs, PotWorth};
use super::{said, Results, Rule, RunLimits, SolveArgs, Spot};
use serde::{de::Error as _, ser::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};
use std::sync::Arc;
use theta_postflop::{file_words::Caller, kernel::CfrVariant};
use crate::mode::Mode;
use theta_runtime::choice;

/// What an open spot remembers beside its numbers. (With those lie the nodelocks themselves, the bonuses, the trusted read, the method and the notes:
/// `theta_postflop::save`.)
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Kept {
    /// What was typed, to fill the form again and for how a solve runs. The game is `inputs`'.
    /// (None: as `inputs`.)
    #[serde(rename = "spot", deserialize_with = "named")]
    pub typed: Option<Box<SolveArgs>>,
    /// What it is built from (None: made by upi commands; no `.theta` file is without).
    #[serde(with = "listed")]
    pub inputs: Option<Arc<Inputs>>,
    pub iterations: u64,
    /// The decisions nodelocked by Theta's operations, and those of them that only keep earlier play as it was solved (`earlier`; the app groups them).
    #[serde(with = "lines")]
    pub locked: Vec<String>,
    #[serde(with = "lines")]
    pub held: Vec<String>,
    /// Why the strategies shown are not yet those of the spot as it is nodelocked now: set when nodelocks change and no iteration follows
    /// (`max_iterations` 0; a nodelock writes its rows into the strategy sums and an undo cannot take them back out), cleared by the next solve that
    /// iterates (`run_solver_with`). In every answer that shows strategies or results, so an old answer is never shown as current.
    #[serde(deserialize_with = "named")]
    pub stale: Option<String>,
    /// The player model on the spot (`as_model`).
    #[serde(rename = "played_as_model", deserialize_with = "named")]
    pub model: Option<PlayedAs>,
    /// Exploit ladders run on the spot (`postflop_ladder`).
    #[serde(with = "ladder_record")]
    pub ladders: Vec<ladder_record::Ladder>,
    pub target: Target,
}

/// What its last solve went to and how it ran: what a solve that goes on goes by.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Target {
    #[serde(flatten)]
    pub aim: Aim,
    /// What its solves hold their accuracy against, as asked ([`Spot::stops_by`]).
    #[serde(rename = "accuracy_of")]
    pub rule: Rule,
    #[serde(flatten)]
    pub pace: Pace,
}

/// The player whose decisions a player model holds, and how its numbers were fitted.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct PlayedAs {
    pub player: Side,
    pub fit: Fit,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
}

impl PlayedAs {
    /// What whoever opens a file is told of the model's nodelocks: they are held as they are saved, by whichever fit.
    pub fn note(&self) -> String {
        let how = match self.fit {
            Fit::Scale => "scaled, every hand by one factor (fit scale)",
            Fit::Ev => "fitted by the smallest EV loss (fit ev)",
            Fit::Folds => "fitted so that the hands that lose least by it fold first (fit folds)",
        };
        let model = if self.name == crate::models::IN_A_FILE { "a player model".into() } else { format!("the player model \"{}\"", self.name) };
        format!("{} plays as {model} here, its frequencies {how}: they are held as saved, also when the spot is solved on", self.player.name())
    }
}

/// All of a file.
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Contents {
    #[serde(flatten)]
    pub kept: Kept,
    /// Measured on saving; compared with what is measured on opening.
    pub results: Worth,
    /// What each player has with the pot lost and won (null: chip EV). Not in the fingerprint, as the last bit differs between machines: said, and compared.
    #[serde(deserialize_with = "named")]
    pub pot_worth: Option<PotWorth>,
    /// Decisions locked otherwise than by Theta's nodelock (PioSolver's commands, a player model): their locks are in the records; the names, for
    /// whoever cannot use those.
    #[serde(rename = "locked_by_commands", with = "lines")]
    pub commands: Vec<String>,
}

/// (Null: no number.)
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub(super) struct Worth {
    pub ev: [Option<f64>; 2],
    pub mes: [Option<f64>; 2],
    #[serde(deserialize_with = "named")]
    pub exploitability: Option<f64>,
}

impl Kept {
    /// Of a spot built for the call `a`, nothing solved yet.
    pub fn new(a: &SolveArgs, inputs: Arc<Inputs>, pace: Pace) -> Kept {
        let target = Target { aim: Aim::none(&a.board), rule: a.accuracy_of.unwrap_or_default(), pace };
        Kept { typed: Some(a.typed()), inputs: Some(inputs), ..Kept::nothing(target) }
    }

    /// Of a tree that no call of ours described.
    pub fn nothing(target: Target) -> Kept {
        Kept { typed: None, inputs: None, iterations: 0, locked: vec![], held: vec![], stale: None, model: None, ladders: vec![], target }
    }
}

impl From<&Results> for Worth {
    fn from(r: &Results) -> Worth {
        let there = |x: f64| Some(x).filter(|x| x.is_finite());
        Worth { ev: r.ev.map(there), mes: r.mes.map(there), exploitability: there(r.exploitability) }
    }
}

impl Contents {
    /// Of an open spot, for a file others open: nothing of this machine in it, and everything named that is the program's to fill in.
    pub fn of(spot: &Spot) -> Result<Contents, String> {
        let mut kept = spot.kept.clone();
        if let Some(a) = &mut kept.typed {
            a.without_machine();
        }
        kept.target.pace = Pace::of(&kept.typed.as_deref().map(RunLimits::of).unwrap_or_default(), Some(&kept.target.pace), spot.last_iterate())?;
        kept.target.rule = spot.stops_by();
        let commands = spot.engine.locked_paths()?.into_iter().filter(|p| !kept.locked.contains(p)).collect();
        Ok(Contents { results: (&spot.results).into(), pot_worth: spot.payoffs.as_ref().map(|p| p.pot_worth(spot.pot)).transpose()?, commands, kept })
    }

    /// Of the file `path`, and what of it was passed over. `meta`: what the file says beside its settings.
    pub fn read(settings: &Value, meta: &Value, path: &str) -> Result<(Contents, Vec<String>), String> {
        let mut settings = settings.clone();
        choice::as_written::<CfrVariant>(&mut settings, "/spot/cfr_variant");
        choice::as_written::<Mode>(&mut settings, "/spot/mode");
        let (mut read, notes) = theta_runtime::file_notes::settings::<Contents>(&settings, meta, "spot").map_err(|e| unread(path, &String::from(e)))?;
        let target = &read.kept.target;
        target.aim.check().and_then(|()| target.pace.check()).map_err(|e| unread(path, &format!("settings.target.{e}")))?;
        for (i, l) in read.kept.ladders.iter().enumerate() {
            l.check().map_err(|e| unread(path, &format!("settings.ladders[{i}].{e}")))?;
        }
        if let Some(i) = &read.kept.inputs {
            i.check().map_err(|(k, e)| unread_with(path, &format!("settings.inputs.{k}"), e))?;
        }
        if let Some(a) = &mut read.kept.typed {
            board_as_kept(&a.board).map_err(|e| unread(path, &String::from(e)))?;
            own_sizes_as_kept(a).map_err(|e| unread(path, &String::from(e)))?;
            a.check_words().map_err(|e| unread(path, &format!("settings.spot.{e}")))?;
            a.without_machine();
        }
        Ok((read, notes))
    }

    /// With the words the writer of a `.theta` file takes out again (`theta_postflop::save`: `game`, the summary).
    pub fn for_the_writer(&self, spot: &Spot) -> Value {
        let paid = spot.payoffs.as_ref();
        Caller::beside(self, paid.map(|p| p.in_words()), paid.map(|p| p.table_in_words()), super::summary::of_spot(spot))
    }
}

/// What the reader of `at` has against it, whose words may have a fault of their own.
fn unread_with(path: &str, at: &str, e: String) -> String {
    match theta_runtime::fault::of(&e) {
        Some(_) => format!("{path}: {at}: {e}"),
        None => unread(path, &format!("{at}: {e}")),
    }
}

/// Refuses a file whose board was typed with commas, which Theta itself never writes.
pub fn board_as_kept(board: &str) -> Result<(), theta_runtime::error::Error> {
    if board.contains(',') {
        return Err(said::earlier_theta("the board in Theta's own form (Kh7d2c)", "solve the spot again"));
    }
    Ok(())
}

/// Refuses a file that says its seats and has a player's own sizes as `oop` and `ip` all the same, as until 2027-01-01.
fn own_sizes_as_kept(a: &SolveArgs) -> Result<(), theta_runtime::error::Error> {
    use super::bets::{two_players, IN_POSITION, OUT_OF_POSITION};
    let old = |v: &Value| v.as_object().is_some_and(|m| m.contains_key(OUT_OF_POSITION) || m.contains_key(IN_POSITION));
    let rules = a.runout_bets.as_ref().and_then(|r| super::runout::rules_json(r).ok()).unwrap_or_default();
    if two_players(a.seats.as_ref(), a.at_the_table())[0] != OUT_OF_POSITION && (a.bets.as_ref().is_some_and(old) || rules.iter().any(old)) {
        return Err(said::earlier_theta("one player's own bet sizes under the player's seat", "solve the spot again"));
    }
    Ok(())
}

/// What a file's words lack, `e` of serde: the name of the field is in it.
pub fn unread(path: &str, e: &str) -> String {
    // (What the list of what the spot is built from has against it is said in its own words.)
    match theta_runtime::fault::of(e) {
        Some(_) => format!("{path}: {e}"),
        None => said::file_unreadable(path).text(format!("{path}: the file does not say all of its spot, or in a way this Theta cannot read: {e}")),
    }
}

// ---------------------------------------------------------------- the words of a file and the program's

fn one_line<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(crate::models::name_in_a_file(&json!(String::deserialize(d)?)))
}

mod listed {
    use super::*;

    pub fn serialize<S: Serializer>(list: &Option<Arc<Inputs>>, s: S) -> Result<S::Ok, S::Error> {
        list.as_deref().serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Arc<Inputs>>, D::Error> {
        match Value::deserialize(d)? {
            Value::Null => Ok(None),
            v => Inputs::parse(&v).map(|i| Some(Arc::new(i))).map_err(D::Error::custom),
        }
    }
}

/// Lines of play, as every file writes them (`theta_postflop::line`), by the program's names for them.
mod lines {
    use super::*;

    pub fn serialize<S: Serializer>(list: &[String], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(list.iter().map(|p| theta_postflop::line::to_file(p)).collect::<Result<Vec<_>, _>>().map_err(S::Error::custom)?)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
        Vec::<String>::deserialize(d)?.iter().map(|l| theta_postflop::save::own_name(l)).collect::<Result<_, _>>().map_err(D::Error::custom)
    }
}
