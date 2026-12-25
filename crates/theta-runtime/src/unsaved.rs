//! A solve whose file could not be written after all (a full disk).
//!
//! The solve is answered: its numbers are worth more than the file. But then the answer is no longer "it is in the file", and whoever goes on
//! to read, keep, copy or announce that file has to ask first, with [`why`]: another spot's file may lie at the same path. Every operation
//! that solves and saves marks its answer with [`mark`], the one place where the mark is made. A call that solved nothing and was only to
//! write a file ("Save as", a viewer file, `postflop_save`) is an error instead: nothing is lost with it.
//!
//! Who asks (2026-12-25): the solve cache (keeps neither the answer nor a file), live sessions (the hand they open is the file), `theta`
//! (status 1), the app (`written` in `js/problem.js`: every call of a page). MCP and the server hand the answer on with its warning.

use serde_json::{json, Map, Value};

const KEY: &str = "save_error";

/// Marks an answer: its file was not written, because of `error`. `warning` goes beside the answer's other ones (`warnings`, in the form
/// this operation has them); the text of it comes back, for the answer's text.
pub fn mark(answer: &mut Map<String, Value>, error: &str, then: &str, in_words: impl Fn(&str) -> Value) -> String {
    let text = format!("not saved: {error}{}{then}", if then.is_empty() { "" } else { ". " });
    answer.insert(KEY.into(), json!(error));
    match answer.get_mut("warnings").and_then(Value::as_array_mut) {
        Some(list) => list.push(in_words(&text)),
        None => drop(answer.insert("warnings".into(), json!([in_words(&text)]))),
    }
    text
}

/// Why the file an operation was to write is not there or not its answer's. None: it was written, or none was asked for.
pub fn why(answer: &Value) -> Option<&str> {
    answer[KEY].as_str()
}

/// The answer without the mark and its warning: for a file the caller did not ask for (the solve cache's own).
pub fn forget(answer: &mut Value, text: &mut String) {
    let Some(m) = answer.as_object_mut() else { return };
    if m.remove(KEY).is_none() {
        return;
    }
    let ours = |w: &Value| w.as_str().or(w["message"].as_str()).is_some_and(|w| w.starts_with("not saved: "));
    if let Some(list) = m.get_mut("warnings").and_then(Value::as_array_mut) {
        list.retain(|w| !ours(w));
        if list.is_empty() {
            m.remove("warnings");
        }
    }
    *text = text.lines().filter(|l| !l.starts_with("warning: not saved: ")).collect::<Vec<_>>().join("\n");
}
