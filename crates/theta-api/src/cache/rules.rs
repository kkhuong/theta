//! Which kept answers serve a call by its `accuracy_of`: the rule a solve stops by is part of the key, and beside its own entry a call is answered from the
//! other rule's where that answer is as exact as asked. Every player's mistake within the accuracy puts the average within it, so an answer by the largest
//! gain always serves a call by the mean; the other way round only where the larger gain happened to be within the accuracy too.

use super::{Cache, Plan, FORMAT};
use crate::Output;
use serde_json::{json, Map, Value};
use theta_runtime::gains::Rule;

/// Where the call says its rule: in the spot of a report, else in the call. None: an operation without the setting.
fn spot_of<'a>(name: &str, args: &'a Value) -> Option<&'a Value> {
    match name {
        "postflop_solve" => Some(args),
        "postflop_report" | "postflop_patterns" => Some(&args["spot"]).filter(|s| s.is_object()),
        _ => None,
    }
}

/// The rule of a call; None: an operation without the setting, or a word nobody knows (the operation says so).
pub(super) fn asked(name: &str, args: &Value) -> Option<Rule> {
    Rule::named(spot_of(name, args)?).ok().map(Option::unwrap_or_default)
}

/// The same call by `rule`.
pub(super) fn by(name: &str, args: &Value, rule: Rule) -> Value {
    let mut a = args.clone();
    match name {
        "postflop_solve" => a[Rule::KEY] = json!(rule),
        _ => a["spot"][Rule::KEY] = json!(rule),
    }
    a
}

pub(super) fn other(rule: Rule) -> Rule {
    match rule {
        Rule::Average => Rule::Worst,
        Rule::Worst => Rule::Average,
    }
}

/// Whether an answer of the other rule than `asked` is as exact as the call wants. A number the answer does not have is no.
pub(super) fn serves(asked: Rule, answer: &Value) -> bool {
    if asked == Rule::Average {
        return true;
    }
    let within = |row: &Value, target: &Value| row["worst_gain"]["gain_pct"].as_f64().zip(target.as_f64()).is_some_and(|(gain, target)| gain <= target);
    let run = &answer["run"]["target_exploitability_pct"];
    if run.is_number() {
        return within(answer, run);
    }
    // A report: every flop, and against a player model the solve against it too (`least_exact`).
    let target = [&answer["spot"], &answer["report"]["spot"]].into_iter().map(|s| &s["accuracy"]).find(|x| x.is_number()).unwrap_or(&Value::Null);
    let rows = answer["flops"].as_array().filter(|r| !r.is_empty());
    rows.is_some_and(|rows| rows.iter().all(|r| within(r, target))) && within(&answer["least_exact"], target)
}

/// The rule a report's spot stops by, by its name: left out and the default are one question. (The other operations' is a default of their schema.)
pub(super) fn name_the_default(name: &str, args: &mut Map<String, Value>) {
    if ["postflop_report", "postflop_patterns"].contains(&name) {
        if let Some(s) = args.get_mut("spot").and_then(Value::as_object_mut) {
            s.entry(Rule::KEY).or_insert_with(|| json!(Rule::default()));
        }
    }
}

/// The arguments without the rule in a report's spot: it is no part of the game (`NOT_THE_SPOT` has the other operations').
pub(super) fn without_the_rule(mut args: Value) -> Value {
    if let Some(s) = args.get_mut("spot").and_then(Value::as_object_mut) {
        s.shift_remove(Rule::KEY);
    }
    args
}

impl Cache {
    /// Whether the cache has a current answer to a call (same version, build and mode), without reading it.
    pub fn has(&self, name: &str, args: &Value) -> bool {
        Plan::of(name, args).is_some_and(|plan| self.kept_under(name, &plan).is_some())
    }

    /// Pins the answer the cache has to a call for `pack`, without solving. An error where it has none.
    pub fn pin(&self, name: &str, args: &Value, pack: &str) -> Result<(), String> {
        let key = Plan::of(name, args).and_then(|plan| self.kept_under(name, &plan)).ok_or("the solve cache has no answer to this call")?;
        self.keep_for(&key, pack)
    }

    /// The answer kept under `key`, or one of the other rule that is as exact as asked ([`serves`]), and the key it is kept under.
    pub(super) fn find(&self, name: &str, key: &str, plan: &Plan) -> Option<(Output, String)> {
        if let Some(hit) = self.lookup(name, key, plan, None) {
            return Some((hit, key.to_string()));
        }
        let asked = asked(name, &plan.args)?;
        let other = self.key(name, &by(name, &plan.args, other(asked)));
        Some((self.lookup(name, &other, plan, Some(asked))?, other))
    }

    /// The key of the entry a call is answered from, without reopening its spot.
    pub(super) fn kept_under(&self, name: &str, plan: &Plan) -> Option<String> {
        let current = |key: &str, asked: Option<Rule>| {
            let entry: Value = serde_json::from_slice(&std::fs::read(self.entry(key)).ok()?).ok()?;
            let answers = || entry["body"].as_str().and_then(|b| serde_json::from_str::<Value>(b).ok()).is_some_and(|b| asked.is_none_or(|r| serves(r, &b["json"])));
            (entry["format"] == FORMAT
                && entry["version"] == self.version.as_str()
                && entry["build"] == self.build.as_str()
                && entry["compat"] == theta_preflop::compat::name()
                && entry["artifact"].as_str().is_none_or(|ext| self.artifact(key, ext).is_file())
                && (asked.is_none() || answers()))
            .then(|| key.to_string())
        };
        current(&self.key(name, &plan.args), None).or_else(|| {
            let asked = asked(name, &plan.args)?;
            current(&self.key(name, &by(name, &plan.args, other(asked))), Some(asked))
        })
    }
}
