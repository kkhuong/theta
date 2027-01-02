//! The `upi` operation: PioSOLVER's commands, in a session of their own or on an open spot. (Moved out of `spots.rs`.)

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpiArgs {
    commands: Value,
    #[serde(default)]
    handle: Option<String>,
    #[serde(default)]
    keep: bool,
}

pub fn upi_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["commands"], "properties": {
        "commands": {"type": ["string", "array"], "items": {"type": "string"},
                     "description": "PioSOLVER UPI commands, one per line (or an array of lines): set_range, set_board, set_pot, set_eff_stack, set_bet_sizes, build_tree, go 100 steps, wait_for_solver, calc_results, show_strategy r:0, calc_ev OOP r:0:c, lock_node... (theta-upi's `help` lists them)."},
        "handle": {"type": "string", "description": "Run them in this open spot's session (a solved spot, or one kept by an earlier upi call)."},
        "keep": {"type": "boolean", "default": false, "description": "Without handle: keep the new session open and return its handle, for more commands and postflop_node."},
    }})
}

/// UPI commands that name a file in their first argument.
const FILE_COMMANDS: [&str; 9] =
    ["dump_tree", "load_tree", "file_checksum", "skip_if_done", "show_save_version", "convert_save_file", "load_edits", "dump_partial_tree", "load_script"];

fn guarded(line: &str) -> Result<String, String> {
    let Some(guard) = GUARD.get() else { return Ok(line.to_string()) };
    let mut words: Vec<String> = line.split_whitespace().map(String::from).collect();
    let Some(cmd) = words.first().cloned() else { return Ok(line.to_string()) };
    if matches!(cmd.as_str(), "load_script" | "load_script_silent" | "stdoutredi" | "stdoutredi_append" | "convert_saves" | "export_job") {
        return Err(format!("{cmd} is not available on this server (files are confined)"));
    }
    if FILE_COMMANDS.contains(&cmd.as_str()) && words.len() > 1 {
        words[1] = guard(&words[1])?.to_string_lossy().into_owned();
        return Ok(words.join(" "));
    }
    Ok(line.to_string())
}

/// The board, the pot, the stack and the tree's of the game that is there now: in the list's words where it is still the list's, else the game's own. Never
/// Pio's text, which has whole chips only (a pot of 10.5 is 10), and the pot of the next tree after a `set_pot`.
fn as_built(spot: &mut Spot) -> Result<(String, f64, f64, f64), String> {
    if let Some(list) = spot.kept.inputs.clone().filter(|i| i.still(&mut spot.engine).is_ok()) {
        let Some(a) = spot.kept.typed.as_deref().cloned() else { return Err("this spot has no settings".into()) };
        let (board, pot, stack) = list.typed(&a)?;
        let tree = tree_stack(&SolveArgs { stack, ..a });
        return Ok((board, pot, stack, tree));
    }
    spot.engine.with_game(|g| (g.cfg.board.iter().map(|&c| theta_postflop::cards::card_str(c)).collect(), g.cfg.pot, g.cfg.eff_stack, g.cfg.eff_stack))
}

/// What the ends of the game that is there pay: the list's prizes, or None, chips, also where Pio's command built a tree in the place of an ICM spot's.
fn paid_now(spot: &mut Spot) -> Result<Option<Arc<icm::Payoffs>>, String> {
    if !spot.engine.with_game(|g| g.payoff.is_some())? {
        return Ok(None);
    }
    match (&spot.payoffs, &spot.kept.inputs) {
        (None, Some(i)) => Ok(i.paid()?.map(Arc::new)),
        (p, _) => Ok(p.clone()),
    }
}

#[derive(Serialize)]
struct Reply {
    command: String,
    reply: String,
}

pub fn upi(args: &Value) -> Result<Output, String> {
    let a: UpiArgs = crate::parse(args)?;
    let lines: Vec<String> = match &a.commands {
        Value::String(s) => s.lines().map(String::from).collect(),
        Value::Array(items) => items.iter().map(|x| x.as_str().map(String::from).ok_or("commands: strings")).collect::<Result<_, _>>()?,
        _ => return Err("commands: a string or an array of strings".into()),
    };
    let run = |e: &mut Engine, thetas: bool| -> Vec<Reply> {
        let mut replies = Vec::new();
        for line in &lines {
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') {
                continue;
            }
            if t == "exit" {
                break;
            }
            let reply = guarded(t).and_then(|l| if thetas { e.raw_on_thetas(&l) } else { e.raw(&l) }).unwrap_or_else(|err| format!("ERROR: {err}\n"));
            replies.push(Reply { command: t.into(), reply });
        }
        replies
    };
    let (replies, handle) = match &a.handle {
        Some(h) => {
            let spot = get(h)?;
            let mut spot = spot.lock().unwrap();
            spot.upi_touched = true;
            let thetas = spot.fast;
            let r = run(&mut spot.engine, thetas);
            // The commands may have built, solved or loaded a tree: refresh what the node reports use.
            if let Ok(now) = as_built(&mut spot) {
                (spot.board, spot.pot, spot.stack, spot.tree_stack) = now;
                let paid = paid_now(&mut spot)?;
                spot.scale = paid.as_ref().map_or(Ok(spot.pot), |p| p.pot_value(spot.pot))?;
                (spot.general, spot.payoffs) = (paid.is_some(), paid);
            }
            // A tree built anew has none of Theta's nodelocks (one of Pio's may lie at the same decision).
            // (A spot of Pio's algorithms is nodelocked by Pio's own locks: there only the decisions tell.)
            if !spot.kept.locked.is_empty() {
                if thetas {
                    if !spot.engine.game(|g| theta_postflop::locks::has_nodelocks(g)).unwrap_or(false) {
                        super::lock::keep_nodelocks(&mut spot, |_| false);
                    }
                } else {
                    let there = spot.engine.locked_paths().unwrap_or_default();
                    super::lock::keep_nodelocks(&mut spot, |path| there.iter().any(|locked| locked == path));
                }
                if spot.kept.locked.is_empty() {
                    (spot.kept.held, spot.kept.stale, spot.kept.model, spot.nodelocks) = Default::default();
                }
            }
            // Theta's own numbers for its own kernel's spot: Pio's text counts chips, also under a tournament model or a trusted read.
            if let Ok(r) = spot_results(&mut spot) {
                spot.results = r;
            }
            spot.engine.release_pool();
            if let Ok(i) = spot.engine.iterations() {
                spot.kept.iterations = i;
            }
            (r, Some(h.clone()))
        }
        None => {
            let mut e = Engine::new();
            let r = run(&mut e, false);
            if a.keep {
                let (pot, stack, board) = read_params(&mut e).unwrap_or((0.0, 0.0, String::new()));
                let results = e.results().unwrap_or_default();
                let target = Target { aim: aim::Aim::none(&board), rule: Rule::Average, pace: pace::Pace::of(&RunLimits::default(), None, false)? };
                let kept = Kept { iterations: e.iterations().unwrap_or(0), ..Kept::nothing(target) };
                let spot = Spot { fast: false, results, ..Spot::new(e, kept, board, pot, stack)? };
                (r, Some(register(None, spot)))
            } else {
                (r, None)
            }
        }
    };
    let text: String = replies.iter().map(|r| r.reply.as_str()).collect();
    let errors = replies.iter().filter(|r| r.reply.lines().any(|l| l.starts_with("ERROR"))).count();
    Ok(Output { json: json!({"replies": replies, "handle": handle, "errors": errors}), text })
}
