//! Every operation told to stop, in each of its golden cases: it says so, or gives what it gives when nobody stops it. Never a part as if it were all.

use super::{all_diffs, run_case_with, Answer, GpuNotes, Onlooker, Step};
use serde_json::{json, Value};
use std::ops::ControlFlow;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use theta_api::control::{call_with, Control};

/// Operations whose next answer depends on their last call (a hand that is played on, a list that grows, a spot that is changed): each is told to stop
/// in a run of its own, after the steps before it and when the case itself is over.
const GOES_ON: [&str; 15] = [
    "play_",
    "badugi_play_",
    "model_delete",
    "rename_hand",
    "saved_ranges",
    "library_edit",
    "structure",
    "library_mark",
    "postflop_lock",
    "postflop_solve_on",
    "postflop_trust",
    "postflop_play_as_model",
    "postflop_ladder",
    "postflop_load",
    "postflop_why",
];

/// The whole program's, and nothing is solved in the call.
const SHARED: [&str; 2] = ["postflop_close", "report_queue"];

/// When an operation is told to stop: before it begins, and when it first says how far it is.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Told {
    Never,
    Before,
    OnTheWay,
}

const TOLD: [Told; 2] = [Told::Before, Told::OnTheWay];

fn told_to_stop(step: &Step, when: Told) -> Answer {
    let mut control = Control::default();
    control
        .cancel
        .store(when == Told::Before, Ordering::Relaxed);
    let cancel = control.cancel.clone();
    control.progress = Some(Arc::new(move |_| {
        cancel.store(when != Told::Never, Ordering::Relaxed)
    }));
    call_with(step.op, &step.args, control)
}

/// A step is called more than once here: its file is there by then.
fn may_overwrite(step: &mut Step) {
    let mut operations = theta_api::operations().into_iter();
    let schema = operations
        .find(|o| o.name == step.op)
        .map(|o| o.input_schema);
    if step.is_plain_call && schema.is_some_and(|s| s["properties"].get("overwrite").is_some()) {
        step.args["overwrite"] = json!(true);
    }
}

/// A case is run as it is.
pub struct NotTold;

impl Onlooker for NotTold {
    fn before(&mut self, _: &mut Step, _: &dyn Fn(&Answer) -> Option<Value>) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
    fn after(&mut self, _: &Step, _: Option<Value>) {}
}

/// Where a step is told to stop.
enum Asked {
    /// Here, before it is called in earnest: what it gave then.
    Here(Vec<(Told, Value)>),
    /// In runs of its own ([`GOES_ON`]).
    Later,
}

/// Tells every step to stop, and keeps what it gave.
#[derive(Default)]
struct TellEach {
    asked: Option<Asked>,
    /// The step, its operation, its whole answer.
    steps: Vec<(usize, String, Value, Asked)>,
}

impl Onlooker for TellEach {
    fn before(
        &mut self,
        step: &mut Step,
        plain: &dyn Fn(&Answer) -> Option<Value>,
    ) -> ControlFlow<()> {
        may_overwrite(step);
        self.asked = match step.op {
            op if !step.is_plain_call || SHARED.contains(&op) => None,
            op if GOES_ON.iter().any(|o| op.starts_with(o)) => Some(Asked::Later),
            _ => {
                let answer = |when| Some((when, plain(&told_to_stop(step, when))?));
                Some(Asked::Here(TOLD.into_iter().filter_map(answer).collect()))
            }
        };
        ControlFlow::Continue(())
    }

    fn after(&mut self, step: &Step, plain: Option<Value>) {
        if let (Some(whole), Some(asked)) = (plain, self.asked.take()) {
            self.steps.push((step.index, step.op.into(), whole, asked));
        }
    }
}

/// Tells one step to stop, and ends the run there.
struct TellOne {
    step: usize,
    when: Told,
    answer: Option<Value>,
}

impl Onlooker for TellOne {
    fn before(
        &mut self,
        step: &mut Step,
        plain: &dyn Fn(&Answer) -> Option<Value>,
    ) -> ControlFlow<()> {
        may_overwrite(step);
        if step.index != self.step {
            return ControlFlow::Continue(());
        }
        self.answer = plain(&told_to_stop(step, self.when));
        ControlFlow::Break(())
    }
    fn after(&mut self, _: &Step, _: Option<Value>) {}
}

/// The steps of a case whose answer is another one when they are told to stop, and does not say so.
pub fn unsaid(name: &str, case: &Value) -> Vec<String> {
    let mut each = TellEach::default();
    run_case_with(name, case, &mut each);
    let mut unsaid = Vec::new();
    for (step, op, whole, asked) in each.steps {
        let alone = |when| {
            theta_api::call("postflop_close", &json!({"handle": "all"})).unwrap();
            let mut one = TellOne {
                step,
                when,
                answer: None,
            };
            run_case_with(name, case, &mut one);
            one.answer
        };
        // (A run of its own is held against one that nobody stops: the spots open before it are others than in the case's.)
        let (whole, answers) = match asked {
            Asked::Here(answers) => (Some(whole), answers),
            Asked::Later => (
                alone(Told::Never),
                TOLD.into_iter()
                    .filter_map(|when| Some((when, alone(when)?)))
                    .collect(),
            ),
        };
        let Some(whole) = whole else { continue };
        for (when, answer) in answers {
            let first = all_diffs(&answer, &whole, &GpuNotes::default())
                .into_iter()
                .next();
            unsaid.extend(
                first.map(|d| format!("{name} step {step}: {op}, told to stop {when:?}: {d}")),
            );
        }
    }
    unsaid
}
