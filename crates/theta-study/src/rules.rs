//! The rules a hand was solved by, "fixed" or "hrc" (HRC's own bugs reproduced, `theta_runtime::compat`), where a file's settings are solved as a new call.
//! A program solves by its own ones (`THETA_COMPAT`), so settings of a file of other rules name them (`rules`, [`of_a_file`]), and a call that names
//! rules is refused by a program of others ([`held_to`]): never another game without a word. Opening a file needs none of this: it is played by its rules.

use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use theta_preflop::grain::Grain;
use theta_runtime::compat;

/// `rules` of a call: nothing to keep, as it is this program's, or an error (`#[serde(default, deserialize_with = "..")]`).
pub fn held_to<'de, D: Deserializer<'de>>(d: D) -> Result<(), D::Error> {
    let Some(asked) = Option::<String>::deserialize(d)? else { return Ok(()) };
    let here = compat::name();
    if asked == here {
        return Ok(());
    }
    Err(serde::de::Error::custom(match asked.as_str() {
        "hrc" => format!("rules: this is to be solved by the rules \"hrc\" (HRC's own bugs reproduced), as its file was, and this Theta solves by \"{here}\": another game. Start Theta with THETA_COMPAT=hrc (theta-website http --compat hrc), or set the spot up anew, without rules, to solve it by \"{here}\""),
        "fixed" => format!("rules: this is to be solved by the rules \"fixed\", as its file was, and this Theta solves by \"{here}\" (HRC's own bugs reproduced): another game. Start Theta without THETA_COMPAT=hrc (and without --compat hrc), or set the spot up anew, without rules, to solve it by \"{here}\""),
        other => format!("rules \"{other}\": fixed or hrc"),
    }))
}

/// What the settings a file gives back say as `rules`: nothing where this program solves by the file's.
pub fn of_a_file(rules: &str) -> Option<Value> {
    (rules != compat::name()).then(|| json!(rules))
}

/// Into the settings of a spot that a file gives back: how it was solved where a new call of them would be solved otherwise, its rules and how finely it
/// was counted (`solved`; `new`: a new call's). Under chip EV between two players there is neither.
pub fn put_back(settings: &mut Value, rules: Option<&str>, solved: Option<Grain>, new: impl Fn(&Value) -> Grain) {
    let parts = solved.and_then(|g| crate::equity::parts_of_a_file(g, new(settings)));
    let said = [("rules", rules.and_then(of_a_file)), ("parts_of_a_chip", parts)];
    if let Some(m) = settings.as_object_mut() {
        m.extend(said.into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))));
    }
}

pub fn schema() -> Value {
    json!({"type": "string", "enum": ["fixed", "hrc"], "description": "The rules it has to be solved by (hrc: HRC's own bugs reproduced). This Theta solves by those it was started with (THETA_COMPAT), and refuses a call that names the others. The settings of a file solved by others name them. Left out: this Theta's."})
}
