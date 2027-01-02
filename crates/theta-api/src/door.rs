//! The door of every operation: a call is held to the operation's own schema before anything is read, solved or written.
//!
//! The schema is the one place that says what a value may be: its kind, its words, its least and its most. The ranges of numbers, which
//! the same fields have in many operations, are written into the schemas from one table ([`numbers`]). No operation has a check of its own for
//! what a schema can say; what one field means for another (a stack shorter than the blinds) stays with the operation.
//!
//! A file is written over only when the call says so, by one rule too ([`files`]).
//!
//! A path that begins with `~/` is in the home folder, as in a shell.
//!
//! A field that is `null` counts as left out, in every operation ([`NULL`]), but where its schema has null as a value of its own (a raise size
//! that is the one of another setting).
//!
//! Not said here: an unknown name and a missing field. The types the operations read into say those, with the names there are.

mod files;
mod numbers;
mod schema;
pub(crate) use files::{ask_to_save, replace_all};

use schema::{alternatives, choices, constant, entries, forms, kinds, properties, Kind, OBJECT};
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;
use theta_runtime::error::Error;
use theta_runtime::fault::{said, Fault};
use theta_runtime::number_text::{advice, Asked};

/// On a list of prizes: from first place down, none larger than the one before it.
const PRIZES: &str = "x-prizes";

/// Said in every schema.
const NULL: &str = "A field that is null counts as left out, where null is not one of its values.";

/// Writes into the schemas what is the same in all of them: the numbers' ranges, and what null means.
pub(crate) fn document(list: &mut [crate::Operation]) {
    for op in list {
        files::document(op.name, &mut op.input_schema);
        numbers::write(&mut op.input_schema);
        if let Some(schema) = op.input_schema.as_object_mut() {
            schema.entry("description").or_insert_with(|| NULL.into());
        }
    }
}

/// Arguments of another operation inside an operation's own: what they are in, and whose they are. They are held to that one's schema.
const INSIDE: &[(&str, &str, &str)] = &[
    ("postflop_report", "spot", "postflop_solve"),
    ("postflop_best_size", "spot", "postflop_solve"),
    ("postflop_auto_sizing", "spot", "postflop_solve"),
    ("postflop_patterns", "spot", "postflop_solve"),
    ("report_queue", "args", "postflop_report"),
    ("preflop_trust", "hand", "nash"),
    ("preflop_memory", "nash", "nash"),
    ("tree_preview", "nash", "nash"),
    ("hand_config", "nash", "nash"),
];

fn schema_of(operation: &str) -> Option<&'static Value> {
    static SCHEMAS: OnceLock<HashMap<&'static str, Value>> = OnceLock::new();
    SCHEMAS.get_or_init(|| crate::operations().into_iter().map(|o| (o.name, o.input_schema)).collect()).get(operation)
}

/// `args` as the operation reads them, or why it does not take them. (An operation nobody knows is refused where it is looked up.)
pub(crate) fn enter<'a>(operation: &str, args: &'a Value) -> Result<Cow<'a, Value>, Error> {
    enter_at(operation, args, &Place::root())
}

fn enter_at<'a>(operation: &str, args: &'a Value, place: &Place) -> Result<Cow<'a, Value>, Error> {
    let Some(schema) = schema_of(operation) else { return Ok(Cow::Borrowed(args)) };
    let mut args = if has_null(args, schema) { Cow::Owned(without_null(args, schema)) } else { Cow::Borrowed(args) };
    if names_home(&args) {
        args = Cow::Owned(with_home(&args));
    }
    hold(&args, schema, place).map_err(|r| r.said())?;
    for &(_, field, whose) in INSIDE.iter().filter(|i| i.0 == operation) {
        let Some(inner) = args.get(field) else { continue };
        if let Cow::Owned(read) = enter_at(whose, inner, &place.at(field))? {
            args.to_mut()[field] = read;
        }
    }
    files::ask(operation, &args)?;
    Ok(if files::has_overwrite(operation, &args) { Cow::Owned(files::without_overwrite(operation, args.into_owned())) } else { args })
}

// ---------------------------------------------------------------- null

/// The schemas of an object's named fields, in every form the schema allows.
fn named<'a>(schema: &'a Value, name: &'a str) -> impl Iterator<Item = &'a Value> {
    forms(schema).filter_map(move |s| properties(s)?.get(name))
}

/// Whether the field `name`, which is null, is as good as not there.
fn is_left_out(schema: &Value, name: &str) -> bool {
    let mut known = named(schema, name).peekable();
    known.peek().is_some() && !known.any(|s| forms(s).any(|form| kinds(form).contains(&Kind::Null)))
}

/// Only names the schema knows: what an operation is handed back from an answer (a game, a round) is its own.
fn has_null(v: &Value, schema: &Value) -> bool {
    match v {
        Value::Object(m) => m.iter().any(|(k, x)| if x.is_null() { is_left_out(schema, k) } else { named(schema, k).any(|s| has_null(x, s)) }),
        Value::Array(l) => forms(schema).filter_map(entries).any(|s| l.iter().any(|x| has_null(x, s))),
        _ => false,
    }
}

fn without_null(v: &Value, schema: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let kept = m.iter().filter(|(k, x)| !(x.is_null() && is_left_out(schema, k)));
            // (Of several forms with the name, the first that has more to say of it.)
            let inside = |k: &'_ str, x: &Value| named(schema, k).find(|s| has_null(x, s)).map_or_else(|| x.clone(), |s| without_null(x, s));
            Value::Object(kept.map(|(k, x)| (k.clone(), inside(k, x))).collect::<Map<_, _>>())
        }
        Value::Array(l) => match forms(schema).filter_map(entries).find(|s| l.iter().any(|x| has_null(x, s))) {
            Some(s) => l.iter().map(|x| without_null(x, s)).collect(),
            None => v.clone(),
        },
        _ => v.clone(),
    }
}

// ---------------------------------------------------------------- the home folder

/// Whether a text begins with `~/`: a path as a shell writes it, and nothing else that an operation takes.
fn names_home(v: &Value) -> bool {
    match v {
        Value::String(s) => s.starts_with("~/"),
        Value::Array(l) => l.iter().any(names_home),
        Value::Object(m) => m.values().any(names_home),
        _ => false,
    }
}

fn with_home(v: &Value) -> Value {
    match v {
        Value::String(s) => theta_runtime::files::in_home(s).map_or_else(|| v.clone(), Value::String),
        Value::Array(l) => l.iter().map(with_home).collect(),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), with_home(x))).collect()),
        _ => v.clone(),
    }
}

// ---------------------------------------------------------------- the check

/// Where in the arguments: names and positions in lists.
struct Place<'a> {
    above: Option<&'a Place<'a>>,
    name: Cow<'a, str>,
}

impl<'a> Place<'a> {
    fn root() -> Self {
        Place { above: None, name: Cow::Borrowed("") }
    }

    fn at(&'a self, name: impl Into<Cow<'a, str>>) -> Place<'a> {
        Place { above: Some(self), name: name.into() }
    }

    /// As faults name fields: `players.1.range`.
    fn field(&self) -> String {
        match self.above {
            None => String::new(),
            Some(above) if above.above.is_none() => self.name.to_string(),
            Some(above) => format!("{}.{}", above.field(), self.name),
        }
    }

    /// The field it belongs to, without positions in its list.
    fn leaf(&self) -> String {
        match self.above {
            Some(above) if self.name.bytes().all(|b| b.is_ascii_digit()) => above.leaf(),
            _ => self.field(),
        }
    }
}

/// What a value is not.
struct Refusal {
    field: String,
    /// The field without positions in lists at its end.
    leaf: String,
    /// "must be at least 0, not -1".
    what: String,
    /// It is a text where a number belongs; how to write the number that was meant (": write 1.5, without quotes"), empty where nobody can tell.
    text_for_a_number: Option<String>,
}

impl Refusal {
    fn new(place: &Place, what: String) -> Self {
        Refusal { field: place.field(), leaf: place.leaf(), what, text_for_a_number: None }
    }

    /// A value of another kind than `kinds`.
    fn kind(place: &Place, v: &Value, kinds: String) -> Self {
        // (A list where an object belongs: the sentence every reader of Theta has for it.)
        let what = if v.is_array() && kinds.starts_with(OBJECT) { format!("is no object: {}", theta_runtime::objects::refusal(v)) } else { format!("must be {kinds}, not {}", shown(v)) };
        let asked = if kinds.contains(Kind::Integer.word()) { Asked::Whole } else { Asked::Any };
        let text_for_a_number = v.as_str().filter(|_| kinds.contains("number")).map(|text| advice(text, asked).map_or_else(String::new, |number| format!(": write {number}, without quotes")));
        Refusal { text_for_a_number, ..Refusal::new(place, what) }
    }

    fn said(self) -> Error {
        let name = if self.field.is_empty() { "the arguments" } else { &self.field };
        let text = format!("{name} {}{}", self.what, self.text_for_a_number.as_deref().unwrap_or_default());
        self.fault().field(self.field).error(text)
    }

    /// A field a person knows by another sentence has that one.
    fn fault(&self) -> Fault {
        type Sentence = fn(&str) -> Fault;
        const KNOWN: &[(&[&str], Sentence)] = &[
            (&["pot"], |_| said::pot()),
            (&["stack", "stack_bb"], |_| said::stack()),
            (&["stacks"], |_| said::seat_stacks()),
            (&["small_blind", "big_blind"], |field| said::blinds(field)),
            (&["ante"], |field| said::ante(field)),
            (&["payouts", "prizes"], |field| said::payouts(field)),
            (&["fraction"], |_| said::rake()),
            (&["equity.depth"], |_| said::fgs_depth()),
        ];
        let is = |name: &&str| self.leaf.strip_suffix(*name).is_some_and(|above| above.is_empty() || above.ends_with('.'));
        let name = self.leaf.rsplit('.').next().unwrap_or(&self.leaf);
        if let Some(advice) = &self.text_for_a_number {
            return said::value(name, &self.what, advice); // (That the pot is above 0 is no answer to "1,5".)
        }
        KNOWN.iter().find(|k| k.0.iter().any(is)).map_or_else(|| said::value(name, &self.what, ""), |k| k.1(&self.field))
    }
}

fn hold(v: &Value, schema: &Value, place: &Place) -> Result<(), Refusal> {
    // (What stands beside the forms counts too: an operation that needs one of two fields has all its fields there.)
    if let Some(forms) = alternatives(schema) {
        one_of(v, forms, place)?;
    }
    if let Some(only) = constant(schema).filter(|c| *c != v) {
        return Err(Refusal::new(place, format!("must be {}, not {}", word(only), shown(v))));
    }
    if let Some(words) = choices(schema).filter(|words| !words.contains(v)) {
        return Err(Refusal::new(place, format!("must be {}, not {}", list_of(words.iter().map(word)), shown(v))));
    }
    if !is_kind(v, schema) {
        return Err(Refusal::kind(place, v, kinds_said(schema)));
    }
    match v {
        Value::Number(n) => in_range(n.as_f64().unwrap_or(f64::NAN), v, schema, place),
        Value::Array(l) => list(l, schema, place),
        Value::Object(m) => {
            for (k, x) in m {
                if let Some(of) = schema::field(schema, k) {
                    hold(x, of, &place.at(k.as_str()))?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// One of several forms. The refusal of the only form that is of the value's kind says more than the list of all.
fn one_of(v: &Value, forms: &[Value], place: &Place) -> Result<(), Refusal> {
    let mut meant: Vec<&Value> = forms.iter().filter(|s| is_kind(v, s) && names_it(v, s)).collect();
    // An object is meant for the form that has all its names, where one has. (Else its names are for the operation to refuse.)
    if meant.iter().any(|s| has_names(v, s)) {
        meant.retain(|s| has_names(v, s));
    }
    let mut refused = None;
    for form in &meant {
        match hold(v, form, place) {
            Ok(()) => return Ok(()),
            Err(r) => refused = Some(r),
        }
    }
    match refused {
        Some(r) if meant.len() == 1 => Err(r),
        _ if forms.iter().all(|s| kinds(s) == [Kind::Object]) => Err(Refusal::kind(place, v, list_of(words_of(forms)))),
        _ => Err(Refusal::new(place, format!("must be {}, not {}", list_of(words_of(forms)), shown(v)))),
    }
}

/// Whether an object calls itself what the form is for (`"type": "icm"`).
fn names_it(v: &Value, form: &Value) -> bool {
    let Some(fields) = properties(form) else { return true };
    fields.iter().all(|(k, s)| match (constant(s), v.get(k)) {
        (Some(c), Some(x)) => c == x,
        _ => true,
    })
}

/// Whether the form knows every name of the object.
fn has_names(v: &Value, form: &Value) -> bool {
    let Some(named) = v.as_object() else { return true };
    properties(form).is_none_or(|known| named.keys().all(|k| known.contains_key(k)))
}

/// The forms by their own names where they have them (`model icm`), else by kind.
fn words_of(forms: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for form in forms {
        let called = properties(form).and_then(|p| p.iter().find_map(|(k, s)| constant(s).map(|c| format!("{OBJECT} ({k}: {})", word(c)))));
        let words = called.unwrap_or_else(|| match (constant(form), choices(form)) {
            (Some(c), _) => word(c),
            (_, Some(words)) => list_of(words.iter().map(word)),
            _ => kinds_said(form),
        });
        if !out.contains(&words) {
            out.push(words);
        }
    }
    out
}

fn list(l: &[Value], schema: &Value, place: &Place) -> Result<(), Refusal> {
    let bound = |name: &str| schema[name].as_u64().map(|n| n as usize);
    let counted = |n: usize| if n == 1 { "1 entry".to_string() } else { format!("{n} entries") };
    if let Some(least) = bound("minItems").filter(|&n| l.len() < n) {
        return Err(Refusal::new(place, format!("must have at least {}, not {}", counted(least), l.len())));
    }
    if let Some(most) = bound("maxItems").filter(|&n| l.len() > n) {
        return Err(Refusal::new(place, format!("must have at most {}, not {}", counted(most), l.len())));
    }
    if let Some(of) = entries(schema) {
        for (i, x) in l.iter().enumerate() {
            hold(x, of, &place.at(i.to_string()))?;
        }
    }
    if schema[PRIZES] == true {
        let prizes: Vec<f64> = l.iter().filter_map(Value::as_f64).collect();
        if let Some(rises) = theta_library::structure::prize_that_rises(&prizes) {
            return Err(Refusal::new(place, format!("must fall from first place down: {rises}")));
        }
    }
    Ok(())
}

fn in_range(x: f64, v: &Value, schema: &Value, place: &Place) -> Result<(), Refusal> {
    let bound = |name: &str| schema[name].as_f64();
    type Holds = fn(&f64, &f64) -> bool;
    const BOUNDS: [(&str, &str, Holds); 4] = [
        ("exclusiveMinimum", "above", f64::gt), ("minimum", "at least", f64::ge), ("exclusiveMaximum", "below", f64::lt), ("maximum", "at most", f64::le),
    ];
    let bounds = || BOUNDS.iter().filter_map(|(name, words, holds)| Some((words, bound(name)?, holds)));
    if bounds().all(|(_, end, holds)| holds(&x, &end)) {
        return Ok(());
    }
    let words: Vec<String> = bounds().map(|(words, end, _)| format!("{words} {end}")).collect();
    Err(Refusal::new(place, format!("must be {}, not {v}", words.join(" and "))))
}

// ---------------------------------------------------------------- words

/// Whether the value is of a kind the schema takes (one that names none takes all).
fn is_kind(v: &Value, schema: &Value) -> bool {
    let kinds = kinds(schema);
    kinds.is_empty() && alternatives(schema).is_none_or(|forms| forms.iter().any(|s| is_kind(v, s))) || kinds.iter().any(|k| k.is_of(v))
}

fn kinds_said(schema: &Value) -> String {
    list_of(kinds(schema).into_iter().map(|k| k.word().to_string()))
}

fn word(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), String::from)
}

/// The value, for a person: what kind it is where that is not plain to see.
fn shown(v: &Value) -> String {
    const LONG: usize = 60;
    let text: String = v.to_string().chars().take(LONG).collect();
    match v {
        Value::String(_) => format!("the text {text}"),
        Value::Array(_) => format!("the list {text}"),
        _ => text,
    }
}

/// "ev, scale or exploit".
fn list_of(words: impl IntoIterator<Item = impl Into<String>>) -> String {
    let mut words: Vec<String> = words.into_iter().map(Into::into).collect();
    match words.pop() {
        Some(last) if !words.is_empty() => format!("{} or {last}", words.join(", ")),
        last => last.unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests;
