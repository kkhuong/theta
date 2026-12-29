//! What a file of a 2-way spot says of it beside its numbers: `settings` of a `.theta` file (docs/reference/theta-format.md), and what lies beside a `.cfr`.
//! The one place that knows those words.
//!
//! The open spot holds [`Kept`] as it is: saving writes it, opening puts it back. So a field a spot has to remember goes into [`Kept`] and is in every file
//! from then on; there is no list of fields to add it to, in saving or in opening. Every field has to be there, null where there is nothing. A name that is
//! not known here is a newer Theta's: passed over, and named to whoever opens the file (`file_notes::PARTS`, held to these structs by `ways_in_tests.rs`).

use super::aim::Aim;
use super::pace::Pace;
use super::resolved::{named, Inputs};
use super::{said, Results, Rule, SolveArgs, Spot};
use serde::{de::Error as _, ser::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{json, Value};
use std::sync::Arc;

/// What an open spot remembers beside its numbers. (With those lie the nodelocks themselves, the bonuses, the trusted read, the method and the notes:
/// `theta_postflop::save`.)
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Kept {
    /// What was typed, to fill the form again and for how a solve runs. The game is `inputs`'.
    #[serde(rename = "spot")]
    pub spec: Value,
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
    /// Exploit ladders run on the spot (`postflop_ladder`), as it answers them.
    #[serde(with = "ladders")]
    pub ladders: Vec<Value>,
    #[serde(deserialize_with = "target")]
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
pub(super) struct PlayedAs {
    /// "OOP" or "IP".
    pub player: String,
    /// `models::postflop::Fit` by name.
    pub fit: String,
    #[serde(deserialize_with = "one_line")]
    pub name: String,
}

impl PlayedAs {
    /// What whoever opens a file is told of the model's nodelocks: they are held as they are saved, by whichever fit.
    pub fn note(&self) -> String {
        let how = match self.fit.as_str() {
            "scale" => "scaled, every hand by one factor (fit scale)",
            "ev" => "fitted by the smallest EV loss (fit ev)",
            _ => "fitted so that the hands that lose least by it fold first (fit folds)",
        };
        let model = if self.name == crate::models::IN_A_FILE { "a player model".into() } else { format!("the player model \"{}\"", self.name) };
        format!("{} plays as {model} here, its frequencies {how}: they are held as saved, also when the spot is solved on", self.player)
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
    pub pot_worth: Value,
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
        Kept { inputs: Some(inputs), ..Kept::nothing(super::spec_of(a), target) }
    }

    /// Of a tree that no call of ours described.
    pub fn nothing(spec: Value, target: Target) -> Kept {
        Kept { spec, inputs: None, iterations: 0, locked: vec![], held: vec![], stale: None, model: None, ladders: vec![], target }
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
        without_machine(&mut kept.spec);
        crate::inputs::without_paths(&mut kept.spec);
        kept.target.pace = Pace::of(&kept.spec, Some(&kept.target.pace), spot.last_iterate())?;
        kept.target.rule = spot.stops_by();
        let commands = spot.engine.locked_paths()?.into_iter().filter(|p| !kept.locked.contains(p)).collect();
        Ok(Contents { results: (&spot.results).into(), pot_worth: spot.payoffs.as_ref().map(|p| p.pot_worth(spot.pot)).transpose()?.unwrap_or_default(), commands, kept })
    }

    /// Of the file `path`.
    pub fn read(settings: &Value, path: &str) -> Result<Contents, String> {
        Contents::deserialize(settings).map_err(|e| match Contents::unreadable(settings) {
            Some(k) if !e.to_string().contains(k) => unread(path, &format!("{k}: {e}")),
            _ => unread(path, &e.to_string()),
        })
    }

    /// The field of `settings` that is there and cannot be read: serde names those that are missing only.
    fn unreadable(settings: &Value) -> Option<&str> {
        let target = Target { aim: Aim::none(""), rule: Rule::default(), pace: Pace::of(&Value::Null, None, false).ok()? };
        let nothing = json!(Contents { kept: Kept::nothing(Value::Null, target), results: Worth::default(), pot_worth: Value::Null, commands: vec![] });
        let bad = |k: &str, v: &Value| {
            let mut one = nothing.clone();
            one[k] = v.clone();
            Contents::deserialize(one).is_err()
        };
        settings.as_object()?.iter().find(|(k, v)| nothing.get(k).is_some() && bad(k, v)).map(|(k, _)| k.as_str())
    }

    /// With the words the writer of a `.theta` file takes out again (`theta_postflop::save`: `game`, the summary).
    pub fn for_the_writer(&self, spot: &Spot) -> Value {
        let mut v = json!(self);
        // (A file opened from a program with the other rules keeps its own.)
        v["mode"] = json!(self.kept.inputs.as_ref().map_or(theta_runtime::compat::name(), |i| i.rules()));
        if let Some(p) = &spot.payoffs {
            (v["payoffs"], v["table"]) = (p.in_words(), p.table_in_words());
        }
        v["summary"] = super::summary::of_spot(spot, &self.kept.spec);
        v
    }
}

/// What a file's words lack, `e` of serde: the name of the field is in it.
pub fn unread(path: &str, e: &str) -> String {
    // (What the list of what the spot is built from has against it is said in its own words.)
    match theta_runtime::fault::of(e) {
        Some(_) => format!("{path}: {e}"),
        None => said::file_unreadable(path).text(format!("{path}: the file does not say all of its spot, or in a way this Theta cannot read: {e}")),
    }
}

/// Settings of a spot that belong to the machine it was solved on, not to the spot.
const MACHINE: [&str; 4] = ["device", "gpu_share", "threads", "memory_mb"];

/// Takes [`MACHINE`]'s settings out: of a file being written, and of one being opened (it may be another person's).
pub(super) fn without_machine(spec: &mut Value) {
    if let Some(m) = spec.as_object_mut() {
        MACHINE.iter().for_each(|k| drop(m.shift_remove(*k)));
    }
}

// ---------------------------------------------------------------- the words of a file and the program's

fn one_line<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(crate::models::name_in_a_file(&json!(String::deserialize(d)?)))
}

fn target<'de, D: Deserializer<'de>>(d: D) -> Result<Target, D::Error> {
    serde_json::from_value(Value::deserialize(d)?).map_err(|e| D::Error::custom(format!("settings.target: {e}")))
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

/// Ladders: in a file without the folder and the files of their steps' trees, with the day they were made, the lines as every file writes them and the two
/// players' values as a list.
mod ladders {
    use super::*;

    pub fn serialize<S: Serializer>(list: &[Value], s: S) -> Result<S::Ok, S::Error> {
        let mut list: Value = list.iter().cloned().map(of_a_file).collect();
        by_line(&mut list, &theta_postflop::line::to_file).map_err(S::Error::custom)?;
        by_player(&mut list, true);
        list.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Value>, D::Error> {
        let mut list = Vec::<Value>::deserialize(d)?;
        for l in &mut list {
            by_line(l, &theta_postflop::save::own_name).map_err(D::Error::custom)?;
            by_player(l, false);
        }
        Ok(list.into_iter().map(of_a_file).collect())
    }

    /// Every line a ladder names, by `f`: its own, the decisions nodelocked on the way, the replies measured.
    fn by_line(l: &mut Value, f: &dyn Fn(&str) -> Result<String, String>) -> Result<(), String> {
        match l {
            Value::Object(m) => {
                for (k, v) in m.iter_mut() {
                    match v {
                        Value::String(s) if k == "path" => *s = f(s)?,
                        Value::Array(a) if k == "earlier_locked" => a.iter_mut().filter_map(|x| match x { Value::String(s) => Some(s), _ => None }).try_for_each(|s| f(s).map(|n| *s = n))?,
                        _ => by_line(v, f)?,
                    }
                }
                Ok(())
            }
            Value::Array(a) => a.iter_mut().try_for_each(|x| by_line(x, f)),
            _ => Ok(()),
        }
    }

    /// The two players' values of a ladder: a list by player in a file, as every value there; by "oop" and "ip" in the operations' answers.
    fn by_player(l: &mut Value, in_a_file: bool) {
        const TWO: [&str; 2] = ["oop", "ip"];
        match l {
            Value::Object(m) => {
                for (k, v) in m.iter_mut() {
                    // (An action's own "change" is one number.)
                    let of_players = ["game_value", "change", "node_ev", "node_ev_change"].contains(&k.as_str());
                    if of_players && in_a_file && v.is_object() {
                        *v = TWO.iter().map(|p| v[*p].clone()).collect();
                    } else if of_players && !in_a_file && v.is_array() {
                        *v = json!({TWO[0]: v[0], TWO[1]: v[1]});
                    } else {
                        by_player(v, in_a_file);
                    }
                }
            }
            Value::Array(a) => a.iter_mut().for_each(|x| by_player(x, in_a_file)),
            _ => (),
        }
    }

    fn of_a_file(mut l: Value) -> Value {
        if let Some(m) = l.as_object_mut() {
            m.shift_remove("save_to");
            if let Some(t) = m.get("created").and_then(Value::as_u64) {
                m.insert("created".into(), json!(t / 86_400 * 86_400));
            }
        }
        for row in l.get_mut("rows").and_then(Value::as_array_mut).into_iter().flatten().filter(|r| r.is_object()) {
            row["file"] = Value::Null;
        }
        l
    }
}
