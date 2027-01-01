//! Live sessions over HTTP (`/api/live`): hands of the enumerated engine that the server keeps
//! in memory ([`theta_api::live`]), so that a run can be looked into while it goes and a lock or a
//! best response is one step on the solved hand instead of a calculation from the start.
//!
//! * `POST /api/live` with the arguments of `nash` (enumerated engine) starts one:
//!   `{"session": id}` at once (202). The tree is built, `iterations` are run and `steps` done in
//!   the background.
//! * `GET /api/live/<id>` says where it stands: `{"session", "state": "building" | "running" |
//!   "idle" | "failed", "revision", "iterations", "progress", "last", "error", "bytes",
//!   "idle_ms"}`. `progress` is that of a `nash` job (`"status": "Iteration n/N"`,
//!   `"max_exploit"`); `last` tells how the latest steps went (`applied`, `of`, `cancelled`,
//!   `partial`, `error`). `GET /api/live/<id>/wait` answers the same once the session is
//!   neither building nor running.
//! * `POST /api/live/<id>/steps` with `{"steps": [..]}` (as `steps` of `nash`) does them to the
//!   hand as it is: 202 and the status; 409 while the session is calculating. With `"wait":
//!   true` the answer comes when they are done: 200 and the status, or 400 with `"error"` and
//!   `"status"` if a step was refused; with `"view": {..}` as well, the result is added as by
//!   the next route.
//! * `POST /api/live/<id>/result` with `{"detail", "display", "plots", "full", "export",
//!   "pio_export", "json_export"}` (or nothing: as the session was created) answers what `nash`
//!   would for the hand as it is, `{"result", "text"}`, with `"state"`, `"revision"`,
//!   `"iterations"` and `"progress"` of the same moment. During a run that is the hand between
//!   two iterations.
//! * `POST /api/live/<id>/cancel` ends the run of iterations in progress, keeping those done.
//! * `GET /api/live/<id>/arguments` says what it was made with: `{"operation", "arguments"}`.
//! * `DELETE /api/live/<id>` forgets the session.
//! * `GET /api/live` lists the sessions, their memory and the limits.
//!
//! Hands of the Monte Carlo engine (`POST /api/live` with `{"path": file}`, or the arguments of
//! `nash` with `"engine": "monte_carlo"`; both with `"work"`, the working file, and
//! `"autosave_seconds"`) take instead of steps:
//!
//! * `POST /api/live/<id>/run` with the arguments of `load` without `path` and `save`, and
//!   `"wait"`: what `load` with `"save"` does to the working file, done to the hand in memory.
//!   202 and the status; with `"wait": true` 200 and the status with `result` and `text` (what
//!   `load` returned), or 400 with `error` and `status`. 409 while the session calculates or an
//!   operation reads the hand.
//! * `POST /api/live/<id>/result` with `load`'s arguments that change nothing (and
//!   `check_branch`): what `load` shows; during a run, the hand between two chunks of deals.
//! * `POST /api/live/<id>/save` with `{"path", "overwrite", "viewer"}` (default: the working file; a hand of the enumerated engine has none and needs a `.theta` path) writes it.
//!
//! Other operations take `"path": "live:<id>"` for the hand of such a session.
//!
//! An unknown id answers 404: the session was closed, has expired or belonged to a server that
//! was restarted. Whoever keeps the steps of a session can then start a new one with them (a
//! Monte Carlo hand: from its working file).

use serde_json::{json, Value};
use theta_api::live::{self, Error};

pub enum Answer {
    Json(u16, Value),
    MethodNotAllowed(&'static str),
}

fn failure(error: Error) -> Answer {
    let status = match error {
        Error::Unknown => 404,
        Error::Busy | Error::Failed(_) => 409,
        Error::Rejected(_) => 400,
    };
    Answer::Json(status, json!({"error": error.to_string()}))
}

/// The JSON of a request body; nothing is `null`. Files it names must be inside the root
/// ([`crate::files::confine_request`]), and are given as resolved there.
fn body_json(body: &[u8]) -> Result<Value, Answer> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    let value: Value = serde_json::from_slice(body).map_err(|e| Answer::Json(400, theta_runtime::error::Error::from(e).context("the request body is not valid JSON").json()))?;
    // 400 as the same check gives `POST /api/<operation>` (it was 403 here and for jobs: one refusal, two codes).
    crate::files::confine_request(value)
        .map_err(|e| Answer::Json(400, e.json()))
}

/// Answers a request below `/api/live`; `rest` is the path after it, without the leading slash.
pub fn handle(method: &str, rest: &str, body: &[u8]) -> Answer {
    let reading = method == "GET" || method == "HEAD";
    let unknown = || failure(Error::Unknown);
    let (id, action) = rest
        .split_once('/')
        .map_or((rest, None), |(id, action)| (id, Some(action)));
    if id.is_empty() {
        return match method {
            _ if action.is_some() => Answer::Json(404, json!({"error": "nothing there"})),
            "GET" | "HEAD" => Answer::Json(200, live::summary()),
            "POST" => match body_json(body) {
                Err(answer) => answer,
                Ok(args) => match live::create(&if args.is_null() { json!({}) } else { args }) {
                    Ok(id) => Answer::Json(202, json!({"session": id})),
                    Err(message) => Answer::Json(400, json!({"error": message})),
                },
            },
            _ => Answer::MethodNotAllowed("GET, HEAD, POST"),
        };
    }
    match action {
        None if reading => {
            live::status(id).map_or_else(unknown, |status| Answer::Json(200, status))
        }
        None if method == "DELETE" => {
            if live::close(id) {
                Answer::Json(200, json!({"session": id}))
            } else {
                unknown()
            }
        }
        None => Answer::MethodNotAllowed("GET, HEAD, DELETE"),
        Some("wait") if reading => {
            live::wait(id).map_or_else(unknown, |status| Answer::Json(200, status))
        }
        Some("arguments") if reading => live::arguments(id).map_or_else(unknown, |asked| Answer::Json(200, json!(asked))),
        Some("wait" | "arguments") => Answer::MethodNotAllowed("GET, HEAD"),
        Some("cancel" | "steps" | "result" | "run" | "save") if method != "POST" => {
            Answer::MethodNotAllowed("POST")
        }
        Some("cancel") => {
            if live::cancel(id) {
                Answer::Json(200, json!({"session": id, "cancelling": true}))
            } else {
                unknown()
            }
        }
        Some("result") => match body_json(body) {
            Err(answer) => answer,
            Ok(view) => match live::result(id, (!view.is_null()).then_some(&view)) {
                Ok(answer) => Answer::Json(200, answer),
                Err(error) => failure(error),
            },
        },
        Some("steps") => match body_json(body) {
            Err(answer) => answer,
            Ok(request) => steps(id, &request),
        },
        Some("run") => match body_json(body) {
            Err(answer) => answer,
            Ok(request) => run(id, request),
        },
        Some("save") => match body_json(body) {
            Err(answer) => answer,
            Ok(request) => match live::save(id, &request) {
                Ok(answer) => Answer::Json(200, answer),
                Err(error) => failure(error),
            },
        },
        Some(_) => Answer::Json(404, json!({"error": "nothing there"})),
    }
}

/// A run on a Monte Carlo hand.
fn run(id: &str, mut request: Value) -> Answer {
    let wait = match request.as_object_mut().and_then(|o| o.remove("wait")) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(wait)) => wait,
        Some(_) => return Answer::Json(400, json!({"error": "wait is true or false"})),
    };
    match live::run(id, &request, wait) {
        Err(error @ live::Error::Rejected(_)) if wait => {
            let status = live::status(id).unwrap_or(Value::Null);
            Answer::Json(400, json!({"error": error.to_string(), "status": status}))
        }
        Err(error) => failure(error),
        Ok(None) => live::status(id).map_or_else(
            || failure(Error::Unknown),
            |status| Answer::Json(202, status),
        ),
        Ok(Some(answer)) => {
            let mut status = live::status(id).unwrap_or_else(|| json!({}));
            put(&mut status, answer);
            Answer::Json(200, status)
        }
    }
}

/// The result and its text beside where the session stands.
fn put(status: &mut Value, answer: Value) {
    if let (Some(status), Value::Object(answer)) = (status.as_object_mut(), answer) {
        status.extend(answer);
    }
}

/// How the steps went, of a session's status.
#[derive(serde::Deserialize)]
struct Settled {
    /// Why the session failed.
    error: Option<String>,
    last: Option<Last>,
}

#[derive(serde::Deserialize)]
struct Last {
    error: Option<String>,
}

fn no_steps() -> Value {
    json!([])
}

fn steps(id: &str, request: &Value) -> Answer {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Steps {
        /// Left out: none. (Null is no list of steps.)
        #[serde(default = "no_steps")]
        steps: Value,
        #[serde(default)]
        wait: bool,
        view: Option<Value>,
    }
    let Steps { steps, wait, view } = match theta_runtime::words::part(request) {
        Ok(asked) => asked,
        Err(e) => return Answer::Json(400, e.context("expected {\"steps\": [..], \"wait\": false, \"view\": {..}}").json()),
    };
    let view = view.as_ref();
    if view.is_some() && !wait {
        return Answer::Json(
            400,
            json!({"error": "view needs wait: the result is that of the hand after the steps"}),
        );
    }
    // A view that cannot be shown refuses the request before the steps change the hand.
    if let Some(Err(error)) = view.map(live::check_view) {
        return failure(error);
    }
    if let Err(error) = live::apply(id, &steps) {
        return failure(error);
    }
    if !wait {
        return live::status(id).map_or_else(
            || failure(Error::Unknown),
            |status| Answer::Json(202, status),
        );
    }
    let Some(mut status) = live::wait(id) else {
        return failure(Error::Unknown);
    };
    let Settled { error, last } = match theta_runtime::words::part(&status) {
        Ok(settled) => settled,
        Err(e) => return failure(Error::Failed(e.into())),
    };
    if let Some(why) = error {
        return failure(Error::Failed(why));
    }
    if let Some(error) = last.and_then(|l| l.error) {
        return Answer::Json(400, json!({"error": error, "status": status}));
    }
    if let Some(view) = view {
        match live::result(id, Some(view)) {
            Ok(answer) => put(&mut status, answer),
            Err(error) => return failure(error),
        }
    }
    Answer::Json(200, status)
}
