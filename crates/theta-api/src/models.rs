//! Player models' operations (`model_*`, `model_from_vault`, `preflop_trust`, `postflop_play_as_model`): the
//! schemas, and preflop trust the read, which drives the nash operation's solver. The models themselves
//! (profiles, presets, corrections, the VAULT builder, models on preflop seats, play as model) are
//! theta-study's (`theta_study::models`, refactor phase 4).

pub use theta_study::models::*;

use theta_runtime::quality::Quality;
use crate::{Operation, Output};
use serde::Deserialize;
use serde_json::{json, Value};

pub(crate) fn operations() -> Vec<Operation> {
    let dir_prop = json!({"type": "string", "description": "The models folder (default: THETA_MODELS_DIR, else models/ in theta's user data dir)."});
    vec![
        Operation {
            name: "model_list",
            description: "Player models: list the presets (station, nit, maniac, reg) and the saved profiles, each with its kind \
                          (preset, custom, vault), description and how many of its numbers are measured (with their sample sizes) \
                          or estimated.",
            input_schema: json!({"type": "object", "additionalProperties": false, "properties": {"dir": dir_prop}}),
        },
        Operation {
            name: "model_get",
            description: "Player models: one profile (a preset or a saved one) with every number and its evidence (measured with \
                          its sample size n, estimated, or missing: the seat plays theta's equilibrium there), and the lists of \
                          positions, spots, actions and postflop tendencies a profile can hold.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name"],
                "properties": {"name": {"type": "string"}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_save",
            description: "Player models: create or edit a profile (JSON in the models folder). profile: {description, preflop: \
                          {position: {spot: {fold, call, raise, allin, raise_to_bb, raise_x}}}, postflop: {street: {cbet, lead, \
                          stab, fold_to_bet, raise_vs_bet, fold_to_raise, reraise, bet_size_pct, raise_size_pct}}}; a number is \
                          a frequency 0..1 (sizes in bb, x or % of the pot) or {value, evidence: measured|estimated, n}. A bare \
                          number is estimated. A preset's name cannot be used; copy it (model_copy) to edit.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name", "profile"],
                "properties": {"name": {"type": "string"}, "profile": {"type": "object"},
                               "overwrite": {"type": "boolean", "default": false, "description": "Replace a saved profile of that name (edit)."},
                               "dir": dir_prop}}),
        },
        Operation {
            name: "model_copy",
            description: "Player models: copy a profile (a preset too) under a new name, to edit it.",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["from", "to"],
                "properties": {"from": {"type": "string"}, "to": {"type": "string"}, "overwrite": {"type": "boolean", "default": false}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_delete",
            description: "Player models: delete a saved profile (presets cannot be deleted).",
            input_schema: json!({"type": "object", "additionalProperties": false, "required": ["name"],
                "properties": {"name": {"type": "string"}, "dir": dir_prop}}),
        },
        Operation {
            name: "model_from_vault",
            description: "Player models: build a profile from VAULT (the owner's hand database, hand-vault; opened read-only, never \
                          written) for one player or a population (every opponent), optionally by site, format, tournament \
                          type, table size, stack depth and date: preflop frequencies by position and spot and postflop \
                          tendencies by street, each measured with its sample size n (numbers seen fewer than min_n times are \
                          left out: equilibrium). Study only: no HUD, no live use. save stores it as a model.",
            input_schema: theta_study::models::vault::schema(),
        },
        Operation {
            name: "preflop_trust",
            description: "Trust the read before the flop (restricted Nash response, after GTOpen's preflop hero mode): solve a \
                          hand of the enumerated engine (nash arguments under hand, with models on seats) where each modelled \
                          seat other than the hero plays its model with probability trust and otherwise adapts freely. sweep \
                          solves the levels 1, .9, .8, .7, .5, .25, 0 (or a list), each warm-started from the last, and gives \
                          the hero's EV against the reads, the mixture and adapting seats (and the worst case heads-up in chip \
                          EV) at each. Returns the points and the last level's solve as nash returns it. Run it as a job.",
            input_schema: trust_schema(),
        },
        Operation {
            name: "postflop_play_as_model",
            description: "Play as model on a solved 2-way postflop spot (theta's kernel): lock a player model's postflop \
                          tendencies (c-bet, lead, stab, fold / raise facing a bet, fold / re-raise facing a raise, usual size) \
                          onto every decision of one player, each node fitted from the solved strategy (the hands that \
                          lose least by it fold first, bets scaled to the model's number on the size nearest its usual size; on the river a hand nothing in the other range beats never folds), then \
                          solve again. The model is one entry in \
                          postflop_locks (model) and is the read of postflop_trust. off removes it.",
            input_schema: crate::postflop::as_model::schema(),
        },
    ]
}

pub(crate) fn call(name: &str, args: &Value) -> Option<Result<Output, String>> {
    Some(match name {
        "model_list" => list_op(args).map(Output::from),
        "model_get" => get_op(args).map(Output::from),
        "model_save" => save_op(args).map(Output::from),
        "model_copy" => copy_op(args).map(Output::from),
        "model_delete" => delete_op(args).map(Output::from),
        "model_from_vault" => vault::run(args).map(Output::from),
        "preflop_trust" => trust_op(args),
        "postflop_play_as_model" => crate::postflop::as_model::run(args).map(Output::from),
        _ => return None,
    })
}

// ---------------------------------------------------------------- preflop_trust

fn trust_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["hand"],
        "properties": {
            "hand": {"type": "object", "description": "nash's arguments (enumerated engine) with models: {seats: {seat: model}, hero: seat}."},
            "trust": {"type": "number", "minimum": 0, "maximum": 1, "description": "One level (default: hand.models.trust, else 1)."},
            "sweep": {"description": "true: the levels 1, .9, .8, .7, .5, .25, 0; or a list of levels. Each is warm-started from the last.", "type": ["boolean", "array"], "minItems": 1, "items": {"type": "number", "minimum": 0, "maximum": 1}},
        }
    })
}

const SWEEP: [f64; 7] = [1.0, 0.9, 0.8, 0.7, 0.5, 0.25, 0.0];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustArgs {
    hand: Option<Value>,
    trust: Option<f64>,
    sweep: Option<Sweep>,
    /// Every operation's: the pool it runs in (`crate::call_uncached`).
    #[serde(rename = "threads")]
    _threads: Option<usize>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "true or a list of levels")]
enum Sweep {
    Usual(bool),
    Levels(Vec<f64>),
}

/// What is asked here of the hand's `models`; nash reads the rest.
#[derive(Deserialize, Default)]
struct Exploited {
    hero: Option<String>,
    trust: Option<f64>,
}

/// A row of the table: what a level of trust is worth to the hero.
#[derive(Deserialize)]
struct Readout {
    trust: f64,
    ev_vs_read: f64,
    ev_vs_mix: f64,
    ev_vs_adapting: f64,
    worst_case: Option<f64>,
}

fn trust_op(args: &Value) -> Result<Output, String> {
    let TrustArgs { hand, trust, sweep, .. } = theta_runtime::words::arguments(args)?;
    let mut hand = hand.ok_or("missing field `hand` (nash's arguments)")?;
    let models: Option<Exploited> = theta_runtime::words::part(&hand["models"]).map_err(|e| format!("hand.models.{e}"))?;
    let Exploited { hero, trust: of_the_hand } = models.unwrap_or_default();
    let levels = match sweep {
        None | Some(Sweep::Usual(false)) => vec![trust.or(of_the_hand).unwrap_or(1.0)],
        Some(Sweep::Usual(true)) => SWEEP.to_vec(),
        Some(Sweep::Levels(levels)) => levels,
    };
    let hero = hero.ok_or("hand.models needs seats and a hero (the seat that exploits the models)")?;
    hand["models"]["trust"] = json!(levels[0]);
    let a: crate::nash::NashArgs = crate::parse(&hand)?;
    let crate::nash::Prepared::Enumerated(mut prepared) = crate::nash::prepare(a)? else {
        return Err("preflop_trust needs the enumerated engine".into());
    };
    let iterations = prepared.first + prepared.traced;
    let control = crate::control::current();
    let started = std::time::Instant::now();
    let (mut points, mut rows) = (Vec::new(), Vec::new());
    let mut last = Value::Null;
    let mut quality = None;
    let mut cancelled = false;
    // The level of `last` (the result returned): counted by levels run, not by readouts (a level without a trust
    // readout made `points` shorter and "trust" name an earlier level than the result's).
    let mut last_level = None;
    for (i, &p) in levels.iter().enumerate() {
        if i > 0 {
            theta_study::models::preflop::trust_again(&mut prepared.solver, p)?;
        }
        let t0 = std::time::Instant::now();
        let mut pace = theta_runtime::control::Pace::default();
        let mut done = 0;
        while done < iterations {
            if theta_runtime::control::cancelled() {
                cancelled = true;
                break;
            }
            // Until the first iteration there is nothing to show: a cancel gives it up where it is.
            let _first = (prepared.solver.iterations == 0).then(crate::control::building);
            let n = (pace.stretch() as usize).min(iterations - done);
            let began = std::time::Instant::now();
            prepared.solver.iterate(n)?;
            pace.took(n as u64, began.elapsed());
            done += n;
            if let Some(f) = control.as_ref().and_then(|c| c.progress.clone()) {
                f(&json!({"status": format!("Trust {:.0}% ({} of {}): iteration {done}/{iterations}", p * 100.0, i + 1, levels.len()),
                          "fraction": (i as f64 + done as f64 / iterations as f64) / levels.len() as f64, "trust": p, "level": i, "levels": levels.len(),
                          "elapsed_ms": started.elapsed().as_millis() as u64, "points": points.clone()}));
            }
        }
        if done == 0 && cancelled {
            // Stopped before this level began: the answer is that of the levels before it.
            break;
        }
        let out = crate::nash::report(&mut prepared.solver, &prepared.view, &prepared.trace, &prepared.json_settings, cancelled)?;
        let before = prepared.solver.iterations - done;
        crate::nash::exact::note(&mut prepared.solver, before, t0.elapsed().as_secs_f64());
        let mut pt = out.json["models"]["trust_readout"].clone();
        if pt.is_object() {
            rows.push(theta_runtime::words::part::<Readout>(&pt).map_err(|e| format!("trust_readout: {e}"))?);
            pt["iterations"] = json!(done);
            pt["seconds"] = json!((t0.elapsed().as_secs_f64() * 10.0).round() / 10.0);
            points.push(pt);
        }
        quality = Quality::said_by(&out.json);
        last = out.json;
        last_level = Some(p);
        if cancelled {
            break;
        }
    }
    if last_level.is_none() {
        return Err(theta_runtime::interrupt::stop_error().into());
    }
    // (The hand at the last level: the result's.)
    if let Some(Err(e)) = prepared.save.as_ref().map(|path| crate::nash::exact::write(&mut prepared.solver, &prepared.json_settings, path)) {
        let said = last.as_object_mut().map(|m| theta_runtime::unsaved::mark(m, &e, "", |w| json!({"kind": "not_saved", "message": w})));
        eprintln!("warning: {}", said.unwrap_or(e));
    }
    let mut text = format!("preflop trust the read: {hero} exploits the models\n  trust  vs read  vs mix  vs adapting  worst case\n");
    for Readout { trust, ev_vs_read, ev_vs_mix, ev_vs_adapting, worst_case } in &rows {
        text.push_str(&format!(
            "  {:>4.0}%  {:>7.4}  {:>7.4}  {:>11.4}  {:>10}\n",
            trust * 100.0,
            ev_vs_read,
            ev_vs_mix,
            ev_vs_adapting,
            worst_case.map_or("-".into(), |x| format!("{x:.4}"))
        ));
    }
    let mut out = Output {
        json: json!({"hero": hero, "points": points, "trust": last_level, "cancelled": cancelled,
                     "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0, "result": last,
                     "unit": last["unit"].clone(),
                     "note": "EVs are the hero's in the result's unit (ev, start equity included); the last level's solve is under result"}),
        text: text.trim_end().into(),
    };
    quality.unwrap_or_else(|| Quality::not_measured("it was stopped before it began")).put(&mut out.json, &mut out.text);
    Ok(out)
}
