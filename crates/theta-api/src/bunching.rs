//! The `bunching` operation: the "Bunching" tab of HRC's node dialog
//! (`BunchingPanel`; `theta_preflop::mc::bunching`). For the line of actions that
//! leads to a node of a solved hand it samples which cards are left in the
//! deck once every player on the line has acted as the strategies say.

use theta_hrc::HrcSave;
use crate::Output;
use theta_preflop::betting::{Action, ActionKind};
use theta_preflop::mc::bunching::{baseline_density, baseline_remaining, Bunching};
use theta_preflop::mc::{Rng, Sampling};
use theta_library::jfmt::fixed;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Args {
    path: String,
    #[serde(default)]
    node: String,
    #[serde(default)]
    action: Option<usize>,
    #[serde(default = "default_samples")]
    samples: u64,
    #[serde(default = "default_seed")]
    seed: u64,
    #[serde(default)]
    rng_state: Option<[u64; 4]>,
    #[serde(default = "default_threads")]
    threads: usize,
}

fn default_threads() -> usize {
    1
}

fn default_samples() -> u64 {
    1_000_000
}
fn default_seed() -> u64 {
    1
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["path"],
        "properties": {
            "path": {"type": "string", "description": "A hand solved with the Monte Carlo engine: an .hrcz file, or a viewer save (.hrcv)."},
            "node": {"type": "string", "default": "",
                     "description": "A decision: its path (\"R250, C\") or its position among the decisions (\"3\"); empty for the first."},
            "action": {"type": "integer", "minimum": 0,
                       "description": "Index of an action of that decision: the line then ends with this action (HRC opens the panel on \
                                       an action). Without it the line ends where the decision is reached."},
            "samples": {"type": "integer", "default": 1000000, "minimum": 1,
                        "description": "Samples to draw (one press of HRC's button draws 9,999,999)."},
            "seed": {"type": "integer", "default": 1},
            "threads": {"type": "integer", "default": 1, "minimum": 0,
                        "description": "Threads that sample, each with its own random stream derived from the seed (sample i belongs \
                                        to stream i mod threads; the counters are summed). 0 uses every core; 1 is the run that \
                                        reproduces HRC's classes."},
            "rng_state": {"type": "array", "items": {"type": "integer"}, "minItems": 4, "maxItems": 4,
                          "description": "Exact xoshiro256** state, to reproduce a run of HRC's classes."}
        }
    })
}

/// `PlayerAction.m1799_a`.
fn action_label(action: &Action, big_blind: i64) -> String {
    match action.kind {
        ActionKind::Fold => "folds".into(),
        ActionKind::Check => "checks".into(),
        ActionKind::Call => "calls".into(),
        ActionKind::Raise => format!("raises {}bb", fixed(action.amount as f64 / big_blind as f64, 2, false)),
    }
}

/// The panel's line for a node of a viewer save (`BunchingPanel`'s
/// constructor on `SavedDecisionNode`s): the strategies come from the file's
/// records, which a viewer save has for its first street.
fn viewer_line(save: &theta_save::Save, a: &Args) -> Result<(Bunching, String), String> {
    use crate::nash::saved_line;
    use crate::nash::Selector;
    let text = a.node.trim();
    let selector = match text.parse::<usize>() {
        Ok(index) => Selector::Index(index),
        Err(_) if text.is_empty() => Selector::Index(0),
        Err(_) => Selector::Label(text.to_string()),
    };
    let decisions = saved_line::decisions(save);
    let decision = saved_line::find(&decisions, &selector)?;
    let mut path = decision.path.clone();
    let node = match a.action {
        None => decision.id,
        Some(action) => {
            let theta_save::Body::Decision { children, .. } = &save.nodes[decision.id].body else { unreachable!() };
            let child = children.get(action).ok_or_else(|| format!("action: the decision has actions 0 to {}", children.len().max(1) - 1))?;
            let child = child.ok_or("the viewer save leaves the nodes below this decision out")?;
            path.extend(&save.nodes[child].actions);
            child
        }
    };
    let line = saved_line::line_to(save, node)?;
    let Some(&(parent, _)) = line.last() else {
        return Err("select a node below the root: the panel shows the line of actions that leads to it".into());
    };
    if !matches!(&save.nodes[parent].body, theta_save::Body::Decision { street: 0, .. }) {
        return Err("bunching is shown for an action of a decision before the flop".into());
    }
    let mut steps = Vec::with_capacity(line.len());
    for (i, &(parent, action)) in line.iter().enumerate() {
        let theta_save::Body::Decision { player, .. } = &save.nodes[parent].body else { unreachable!() };
        let child = line.get(i + 1).map_or(node, |&(next, _)| next);
        let taken = *save.nodes[child].actions.first().ok_or("a node without an action")?;
        let strategy = saved_line::action_strategy(save, parent, action)?;
        if strategy.len() != theta_preflop::hands::NUM_CLASSES {
            return Err("a decision before the flop without hand classes".into());
        }
        let reach = saved_line::reach_classes(save, &line[..=i], usize::from(*player))?;
        steps.push((taken, strategy, reach));
    }
    let (setup, _) = theta_hrc::settings::hand_of(&save.settings)?;
    Ok((Bunching::from_line(setup.players(), steps, setup.compat), theta_preflop::betting::format_path(&path)))
}

/// The preflop line to a node of a solved hand (`path` a file or "live:<id>", `node` a decision,
/// `action` one of its actions): per action the player, what he did, how often each hand class
/// does it (`Step::strategy`, theta-preflop's class order), the players' seat names and the line as
/// text. For `postflop_solve`'s `bunching.from_preflop`: the folded players' ranges.
pub(crate) fn line_steps(path: &str, node: &str, action: Option<usize>) -> Result<(Bunching, Vec<String>, String), String> {
    let a = Args { path: path.to_string(), node: node.to_string(), action, samples: 1, seed: 1, rng_state: None, threads: 1 };
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    let (setup, _) = theta_hrc::settings::hand_of(&save.settings)?;
    let (bunching, line) = if save.is_complete() {
        let solver = crate::live::Solved::of(live.as_ref(), || {
            let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
            save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))
        })?;
        let decision = crate::nash::decision_named(&solver, &a.node)?;
        let node = match a.action {
            None => decision,
            Some(action) => {
                let children = &solver.nodes[decision].decision().expect("a decision").children;
                *children.get(action).ok_or_else(|| format!("action: the decision has actions 0 to {}", children.len() - 1))?
            }
        };
        (theta_preflop::mc::bunching::new(&solver, node)?, solver.nodes[node].path_string())
    } else {
        viewer_line(&save, &a)?
    };
    let n = setup.players();
    let names: Vec<String> = match theta_library::units::position_names(n, setup.skip_sb) {
        Some(names) => names.into_iter().map(str::to_string).collect(),
        None => (0..n).map(|p| format!("P{p}")).collect(),
    };
    Ok((bunching, names, line))
}

pub fn run(a: Args) -> Result<Output, String> {
    if a.samples == 0 {
        return Err("samples: at least 1".into());
    }
    // "live:<id>": the hand of a live session, read where it is.
    let held = crate::live::live_hand(&a.path)?;
    let live = held.as_ref().map(|h| h.read()).transpose()?;
    let save = match &live {
        Some(hand) => hand.header(),
        None => theta_save::Save::read_file(&a.path)?,
    };
    let (setup, _) = theta_hrc::settings::hand_of(&save.settings)?;
    let (mut bunching, path) = if save.is_complete() {
        let solver = crate::live::Solved::of(live.as_ref(), || {
            let (abstraction, _) = crate::nash::abstraction_of(&save.settings)?;
            save.solver(abstraction, Sampling::default(), Rng::new([1, 2, 3, 4]))
        })?;
        let decision = crate::nash::decision_named(&solver, &a.node)?;
        let node = match a.action {
            None => decision,
            Some(action) => {
                let children = &solver.nodes[decision].decision().expect("a decision").children;
                *children.get(action).ok_or_else(|| format!("action: the decision has actions 0 to {}", children.len() - 1))?
            }
        };
        (theta_preflop::mc::bunching::new(&solver, node)?, solver.nodes[node].path_string())
    } else {
        // A viewer save: HRC's dialog has the tab there too, read from the file's records.
        viewer_line(&save, &a)?
    };
    let threads = theta_study::linestats::thread_count(a.threads);
    if a.rng_state.is_some() && threads != 1 {
        return Err("rng_state needs threads = 1".into());
    }
    let mut rngs: Vec<Rng> = (0..threads as u64).map(|t| Rng::for_worker(a.seed, t)).collect();
    if let Some(state) = a.rng_state {
        rngs[0] = Rng::new(state);
    }
  let render = |bunching: &Bunching| -> (Value, String) {
    let n = setup.players();
    let names: Vec<String> = match theta_library::units::position_names(n, setup.skip_sb) {
        Some(names) => names.into_iter().map(str::to_string).collect(),
        None => (0..n).map(|p| format!("P{p}")).collect(),
    };
    let total = bunching.samples;
    // The table of the panel (`BunchingLabelProvider`), tab-separated.
    let mut text = String::from("Player\tAction\tRange\tMatched\tPassed of Total\tSamples Passed\tUnknown Cards\n");
    text += &format!("\tStart of Hand\t\t\t\t{total}\t52\n");
    let mut rows = Vec::new();
    for step in &bunching.steps {
        let label = action_label(&step.action, setup.big_blind);
        let name = &names[usize::from(step.action.player)];
        let matched = if step.tested == 0 { String::new() } else { format!("{}%", fixed(step.passed as f64 * 100.0 / step.tested as f64, 1, false)) };
        text += &format!(
            "{name}\t{label}\t{}%\t{matched}\t{}%\t{}\t{}\n",
            fixed(100.0 * f64::from(step.range), 1, false),
            fixed(step.passed as f64 * 100.0 / total as f64, 2, false),
            step.passed,
            step.unknown_cards
        );
        rows.push(json!({
            "player": step.action.player,
            "seat": name,
            "action": label,
            "range": step.range,
            "tested": step.tested,
            "passed": step.passed,
            "unknown_cards": step.unknown_cards,
            "remaining": step.remaining(),
            "density": step.density(),
            "baseline_remaining": baseline_remaining(step.unknown_cards),
            "baseline_density": baseline_density(step.unknown_cards),
        }));
    }
    if let Some(last) = bunching.steps.last() {
        text += &format!("\nUnknown cards per rank after {} {}", names[usize::from(last.action.player)], action_label(&last.action, setup.big_blind));
        text += &format!(" (a deck without bunching: {}):\n", fixed(baseline_remaining(last.unknown_cards), 3, false));
        let remaining = last.remaining();
        for (rank, name) in "23456789TJQKA".char_indices().rev() {
            text += &format!("{name} {}  ", fixed(remaining[rank], 3, false));
        }
    }
    let value = json!({
        "node": path,
        "seats": names,
        "samples": total,
        "threads": threads,
        "ranks": "23456789TJQKA",
        "steps": rows,
        "text": text.trim_end(),
    });
    (value, text.trim_end().to_string())
  };

    // In parts, so that a job can show the counts so far and be stopped; the draws are those of
    // one press of HRC's button, and so is its counter (in HRC mode one above the samples drawn).
    let control = crate::control::current();
    let started = std::time::Instant::now();
    let mut reported = started;
    let mut done = 0;
    let mut cancelled = false;
    // Samples of a part, per thread.
    let mut per_thread = 20_000u64;
    while done < a.samples {
        let part = (a.samples - done).min(per_thread * threads as u64);
        let began = std::time::Instant::now();
        bunching.sample_parallel(&mut rngs, part);
        if part == per_thread * threads as u64 {
            per_thread = theta_study::linestats::next_part(per_thread, began.elapsed().as_secs_f64(), 20_000, threads);
        }
        done += part;
        bunching.samples = done + u64::from(theta_preflop::compat::hrc());
        let Some(control) = &control else { continue };
        if done < a.samples && control.cancel.load(std::sync::atomic::Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        if let Some(progress) = control.progress.as_ref().filter(|_| done < a.samples && reported.elapsed().as_millis() >= 400) {
            reported = std::time::Instant::now();
            let seconds = started.elapsed().as_secs_f64();
            progress(&json!({
                "phase": "bunching", "deals": done, "total": a.samples, "fraction": done as f64 / a.samples as f64,
                "elapsed_ms": started.elapsed().as_millis() as u64, "deals_per_second": if seconds > 0.0 { done as f64 / seconds } else { 0.0 },
                "status": format!("{done} / {} samples", a.samples), "partial": render(&bunching).0,
            }));
        }
    }
    let (mut value, text) = render(&bunching);
    if cancelled {
        value["cancelled"] = json!(true);
    }
    Ok(Output { json: value, text })
}
