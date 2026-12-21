//! `postflop_lock` and `postflop_locks`: node locking on a solved spot (strategies held fixed by class, hand or
//! action frequency, optionally the whole line frozen), and the list of a spot's locked nodes. Moved out of
//! `spots.rs` unchanged (2026-12-20, check-arch's 3,000-line limit).

use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FrequencyLock {
    pub(super) action: String,
    pub(super) frequency: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LockArgs {
    pub(super) handle: String,
    pub(super) line: String,
    #[serde(default)]
    pub(super) strategy: Option<Map<String, Value>>,
    #[serde(default)]
    pub(super) ranges: Option<Map<String, Value>>,
    #[serde(default)]
    pub(super) frequency: Option<FrequencyLock>,
    #[serde(default)]
    pub(super) partial: bool,
    #[serde(default)]
    pub(super) unlock: bool,
    #[serde(default)]
    pub(super) accuracy: Option<f64>,
    #[serde(default)]
    pub(super) max_iterations: Option<u64>,
    #[serde(default)]
    pub(super) check_every: Option<u64>,
    #[serde(default)]
    pub(super) hands: bool,
    /// Also lock every decision on the way to this one at its current strategy (both players).
    #[serde(default)]
    pub(super) freeze_line: bool,
    /// How a frequency lock picks the hands that change: "ev" (default) or "scale".
    #[serde(default)]
    pub(super) fit: Option<String>,
}

pub fn lock_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle", "line"],
        "properties": {
            "handle": {"type": "string"},
            "line": {"type": "string", "description": "The decision to lock, as postflop_node's line."},
            "strategy": {"type": "object", "additionalProperties": {"type": "array", "items": {"type": "number"}},
                         "description": "Frequencies of the node's actions in postflop_node's order, per \"all\" (every hand), hand class (\"AKs\", \"AK\", \"QQ\") or hand (\"AhKh\"); the more specific wins and rows are normalised. Also \"combos\": 1326 x actions numbers (action-major, Pio's hand order) for every hand at once."},
            "ranges": {"type": "object", "additionalProperties": {"type": "string"},
                       "description": "A range per action (key: an action as in a line: \"check\", \"bet 33\", \"allin\", \"f\", or its token \"b33\"): the hands of each range take that action with the range's weight; a hand in several ranges is split in proportion. E.g. {\"bet 75\": \"AA,KK,AK,65s:0.5\", \"check\": \"QQ-22\"}."},
            "frequency": {"type": "object", "additionalProperties": false, "required": ["action", "frequency"],
                          "description": "Overall-frequency lock, filled by EV as GTO Wizard does: the hands with the highest EV of the action over their best alternative take it until the player's range takes it frequency of the time (0..1); the rest play the other actions as solved.",
                          "properties": {"action": {"type": "string"}, "frequency": {"type": "number"}}},
            "partial": {"type": "boolean", "default": false, "description": "Lock only the hands named (strategy/ranges); the others stay free and adapt (Pio's combo_lock_node). Default: the whole node is locked, unnamed hands at their solved strategy."},
            "unlock": {"type": "boolean", "default": false, "description": "Unlock the node instead."},
            "accuracy": {"type": "number", "default": 0.5, "description": "Solve again until exploitability is at most this % of the pot."},
            "max_iterations": {"type": "integer", "description": "Iterations of the new solve at most (0: lock only). Default: 2000 on a flop, 1200 on a turn or a river."},
            "check_every": {"type": "integer"},
            "hands": {"type": "boolean", "default": false},
            "freeze_line": {"type": "boolean", "default": false, "description": "Also lock every decision on the line to this one (both players) at its current strategy, unless it is locked already, so the ranges arrive as solved."},
            "fit": {"type": "string", "enum": ["ev", "scale", "exploit"], "default": "ev", "description": "How a frequency lock reaches its number: \"ev\" (least EV loss: the hands that lose least by switching switch, GTO Wizard's way), \"scale\" (every hand's frequency of the action scaled by one factor, its other actions in proportion; a hand that never took the action still does not when the frequency goes down) or \"exploit\" (least exploitable: the solve itself finds the way to the number that gives the other player least, a price per action tuned while solving (dual ascent on incentives), then the node is locked at the result; theta's kernel only)."},
        }
    })
}

/// The index of an action named as in a line ("check", "bet 33", "allin", "b33", "f").
pub(super) fn action_index(actions: &[Value], key: &str) -> Result<usize, String> {
    let k = key.trim().to_ascii_lowercase();
    let words: Vec<&str> = k.split_whitespace().collect();
    let find = |f: &dyn Fn(&Value) -> bool| actions.iter().position(|a| f(a));
    let found = if let Some(i) = find(&|a| a["token"].as_str() == Some(k.as_str())) {
        Some(i)
    } else {
        match words.first().copied().unwrap_or("") {
            "f" | "fold" => find(&|a| a["action"] == "fold"),
            "x" | "check" => find(&|a| a["action"] == "check"),
            "c" | "call" => find(&|a| a["action"] == "call" || a["action"] == "check"),
            "a" | "allin" | "all-in" | "jam" => find(&|a| a["allin"] == true),
            "bet" | "raise" | "b" | "r" => {
                let bets: Vec<usize> = (0..actions.len()).filter(|&i| actions[i]["to"].is_number()).collect();
                match words.get(1).and_then(|w| w.trim_end_matches('%').parse::<f64>().ok()) {
                    None if bets.len() == 1 => Some(bets[0]),
                    None => None,
                    Some(want) => bets.into_iter().min_by(|&x, &y| {
                        let d = |i: usize| (actions[i]["pct_pot"].as_f64().unwrap_or(0.0) - want).abs();
                        d(x).partial_cmp(&d(y)).unwrap()
                    }),
                }
            }
            _ => None,
        }
    };
    found.ok_or_else(|| {
        let names: Vec<&str> = actions.iter().filter_map(|a| a["label"].as_str()).collect();
        format!("no action \"{key}\" here; the actions are {}", names.join(", "))
    })
}

/// The hands a key names: "all", a class ("AKs", "AK", "QQ") or a hand ("AhKh").
fn hands_named(spot: &Spot, key: &str) -> (u8, Vec<usize>) {
    if key.eq_ignore_ascii_case("all") || key == "*" {
        return (0, (0..NUM_COMBOS).collect());
    }
    if key.len() == 4 {
        let k = key.to_ascii_lowercase();
        let i = spot.hands.iter().position(|h| {
            let h = h.to_ascii_lowercase();
            h == k || format!("{}{}", &h[2..], &h[..2]) == k
        });
        return (2, i.into_iter().collect());
    }
    (1, class_members(&spot.classes, key))
}

/// The new strategy rows of a lock and which hands it names.
fn lock_rows(spot: &mut Spot, path: &str, a: &LockArgs, labels: &[String]) -> Result<(Vec<Vec<f64>>, Vec<bool>), String> {
    let mut strat = spot.strategy(path)?;
    let n = strat.len();
    let mut named = vec![false; NUM_COMBOS];
    let report = node_report(spot, path, labels.to_vec(), true)?;
    let actions: Vec<Value> = report["actions"].as_array().cloned().unwrap_or_default();
    let ways = [a.strategy.is_some(), a.ranges.is_some(), a.frequency.is_some()].iter().filter(|x| **x).count();
    if ways > 1 {
        return Err("give one of strategy, ranges, frequency".into());
    }
    if let Some(spec) = &a.strategy {
        if let Some(all) = spec.get("combos") {
            let v: Vec<f64> = serde_json::from_value(all.clone()).map_err(|_| "strategy combos: numbers".to_string())?;
            if v.len() != n * NUM_COMBOS {
                return Err(format!("strategy combos: {} numbers, not {} ({n} actions x 1326)", v.len(), n * NUM_COMBOS));
            }
            for k in 0..n {
                strat[k].copy_from_slice(&v[k * NUM_COMBOS..(k + 1) * NUM_COMBOS]);
            }
            named = vec![true; NUM_COMBOS];
        }
        let mut set: Vec<Option<(u8, Vec<f64>)>> = vec![None; NUM_COMBOS];
        for (key, v) in spec.iter().filter(|(k, _)| k.as_str() != "combos") {
            let freqs: Vec<f64> = serde_json::from_value(v.clone()).map_err(|_| format!("strategy \"{key}\": an array of numbers"))?;
            if freqs.len() != n {
                return Err(format!("strategy \"{key}\": {} frequencies for {n} actions", freqs.len()));
            }
            let total: f64 = freqs.iter().sum();
            if !(total > 0.0) || freqs.iter().any(|f| *f < 0.0 || !f.is_finite()) {
                return Err(format!("strategy \"{key}\": frequencies must be at least 0 and not all 0"));
            }
            let freqs: Vec<f64> = freqs.iter().map(|f| f / total).collect();
            let (level, matches) = hands_named(spot, key);
            if matches.is_empty() {
                return Err(format!("strategy: \"{key}\" is not \"all\", a hand class or a hand"));
            }
            for i in matches {
                if set[i].as_ref().is_none_or(|(l, _)| *l <= level) {
                    set[i] = Some((level, freqs.clone()));
                }
            }
        }
        for (i, s) in set.iter().enumerate() {
            if let Some((_, f)) = s {
                for k in 0..n {
                    strat[k][i] = f[k];
                }
                named[i] = true;
            }
        }
    }
    if let Some(ranges) = &a.ranges {
        let mut w = vec![vec![0.0f64; NUM_COMBOS]; n];
        for (key, text) in ranges {
            let k = action_index(&actions, key)?;
            let text = text.as_str().ok_or(format!("ranges \"{key}\": a range string"))?;
            let combos = crate::gtow::weights(&crate::gtow::Source { text: Some(text.to_string()), combos: None, file: None, line: None, actor: None })
                .map_err(|e| format!("ranges \"{key}\": {e}"))?;
            for i in 0..NUM_COMBOS {
                w[k][i] += combos[i];
            }
        }
        for i in 0..NUM_COMBOS {
            let total: f64 = (0..n).map(|k| w[k][i]).sum();
            if total > 0.0 {
                for k in 0..n {
                    strat[k][i] = w[k][i] / total;
                }
                named[i] = true;
            }
        }
    }
    if let Some(fl) = &a.frequency {
        if !(0.0..=1.0).contains(&fl.frequency) {
            return Err("frequency: between 0 and 1".into());
        }
        let k = action_index(&actions, &fl.action)?;
        if a.fit.as_deref() == Some("scale") {
            // One factor for every hand: the action's share scaled toward the target from below,
            // the rest's share from above; the other actions keep their proportions.
            let range = row(&spot.range(if report["player"] == "OOP" { 0 } else { 1 }, path), 0).unwrap_or_default();
            let total: f64 = range.iter().sum();
            let now: f64 = (0..NUM_COMBOS).map(|i| range.get(i).copied().unwrap_or(0.0) * strat[k][i].max(0.0)).sum::<f64>() / total.max(1e-12);
            for i in 0..NUM_COMBOS {
                if !(range.get(i).copied().unwrap_or(0.0) > 0.0) {
                    continue;
                }
                let old = strat[k][i].clamp(0.0, 1.0);
                let new = if fl.frequency <= now { if now > 0.0 { old * fl.frequency / now } else { 0.0 } } else { 1.0 - (1.0 - old) * (1.0 - fl.frequency) / (1.0 - now).max(1e-12) };
                let others: f64 = (0..n).filter(|&j| j != k).map(|j| strat[j][i].max(0.0)).sum();
                for j in 0..n {
                    strat[j][i] = if j == k { new } else if others > 0.0 { (1.0 - new) * strat[j][i].max(0.0) / others } else { (1.0 - new) / (n - 1).max(1) as f64 };
                }
                named[i] = true;
            }
            return Ok((strat, named));
        }
        // Per hand: weight, and the EV of the action over the best other one.
        let hands = report["hands"].as_array().cloned().unwrap_or_default();
        let mut order: Vec<(usize, f64, f64)> = Vec::new();
        for h in &hands {
            let name = h["hand"].as_str().unwrap_or("");
            let Some(i) = spot.hands.iter().position(|x| x == name) else { continue };
            let weight = h["weight"].as_f64().unwrap_or(0.0);
            let aev: Vec<Option<f64>> = h["action_ev"].as_array().map(|a| a.iter().map(Value::as_f64).collect()).unwrap_or_default();
            let mine = aev.get(k).copied().flatten().unwrap_or(f64::NEG_INFINITY);
            let other = (0..n).filter(|&j| j != k).filter_map(|j| aev.get(j).copied().flatten()).fold(f64::NEG_INFINITY, f64::max);
            order.push((i, weight, mine - other));
        }
        order.sort_by(|x, y| y.2.partial_cmp(&x.2).unwrap_or(std::cmp::Ordering::Equal));
        let total: f64 = order.iter().map(|o| o.1).sum();
        let mut left = fl.frequency * total;
        for &(i, weight, _) in &order {
            let share = if weight <= 0.0 { 0.0 } else { (left / weight).clamp(0.0, 1.0) };
            left -= share * weight;
            // The rest of the hand plays the other actions as solved (or the best of them).
            let others: f64 = (0..n).filter(|&j| j != k).map(|j| strat[j][i].max(0.0)).sum();
            for j in 0..n {
                strat[j][i] = if j == k {
                    share
                } else if others > 0.0 {
                    (1.0 - share) * strat[j][i].max(0.0) / others
                } else {
                    (1.0 - share) / (n - 1).max(1) as f64
                };
            }
            named[i] = true;
        }
    }
    Ok((strat, named))
}

pub fn lock(args: &Value) -> Result<Output, String> {
    let a: LockArgs = crate::parse(args)?;
    let spot = get(&a.handle)?;
    let mut spot = spot.lock().unwrap();
    let (path, labels) = resolve(&mut spot, &a.line)?;
    let NodeKind::Decision { .. } = spot.node(&path)? else {
        return Err(format!("{path} is not a decision"));
    };
    let before = results_json(&spot);
    let node_before = node_report(&mut spot, &path, labels.clone(), false)?;
    let mut frozen = Vec::new();
    let mut kind = "all";
    if a.unlock {
        if spot.fast {
            spot.engine.fast_unlock(&path)?;
        } else {
            spot.engine.cmd(&format!("unlock_node {path}"))?;
        }
        spot.locked.retain(|l| l != &path);
    } else if spot.fast {
        let (strat, named) = if a.fit.as_deref() == Some("exploit") {
            exploit::least_exploitable(&mut spot, &path, &a, &labels)?
        } else {
            lock_rows(&mut spot, &path, &a, &labels)?
        };
        if a.freeze_line {
            frozen = freeze_line(&mut spot, &path)?;
        }
        if a.partial && !named.iter().any(|x| *x) {
            return Err("partial: name the hands to lock (strategy or ranges)".into());
        }
        spot.engine.fast_lock(&path, &strat, if a.partial { Some(&named) } else { None })?;
        if a.partial {
            kind = "partial";
        }
        if !spot.locked.contains(&path) {
            spot.locked.push(path.clone());
        }
    } else {
        let (strat, named) = lock_rows(&mut spot, &path, &a, &labels)?;
        if a.freeze_line {
            frozen = freeze_line(&mut spot, &path)?;
        }
        let numbers: Vec<String> = strat.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
        spot.engine.cmd(&format!("set_strategy {path} {}", numbers.join(" ")))?;
        if a.partial {
            if !named.iter().any(|x| *x) {
                return Err("partial: name the hands to lock (strategy or ranges)".into());
            }
            let mask: Vec<&str> = named.iter().map(|x| if *x { "1" } else { "0" }).collect();
            spot.engine.cmd(&format!("combo_lock_node {path} {}", mask.join(" ")))?;
            kind = "partial";
        } else {
            spot.engine.cmd(&format!("lock_node {path}"))?;
        }
        if !spot.locked.contains(&path) {
            spot.locked.push(path.clone());
        }
    }
    let max_iterations = a.max_iterations.unwrap_or_else(|| spot.default_max_iterations());
    let run = run_solver(&mut spot, a.accuracy.unwrap_or(0.5), max_iterations, a.check_every, Some(&a.handle))?;
    let node = node_report(&mut spot, &path, labels, a.hands)?;
    let after = results_json(&spot);
    let compare = compare_nodes(&node_before, &node, &before, &after);
    let mut text = format!(
        "{} {path}; solved again: EV OOP {:.3} -> {:.3}, IP {:.3} -> {:.3}\n\n{}",
        if a.unlock { "unlocked" } else { "locked" },
        before["game_value"]["oop"].as_f64().unwrap_or(0.0),
        after["game_value"]["oop"].as_f64().unwrap_or(0.0),
        before["game_value"]["ip"].as_f64().unwrap_or(0.0),
        after["game_value"]["ip"].as_f64().unwrap_or(0.0),
        node_text(&node)
    );
    if let Some(line) = crate::spike_guard::run_text(&run) {
        text.push_str(&format!("\n{line}"));
    }
    if let Some(line) = crate::settle::run_text(&run) {
        text.push_str(&format!("\n{line}"));
    }
    Ok(Output {
        json: json!({"handle": a.handle, "path": path, "lock": if a.unlock { "none" } else { kind }, "locked": spot.locked, "frozen": frozen,
                     "before": before, "after": after, "compare": compare, "run": run, "node": node}),
        text,
    })
}

/// `freeze_line`: lock every decision before `path` on its line at its current strategy (unless
/// locked already). Returns the paths it locked.
fn freeze_line(spot: &mut Spot, path: &str) -> Result<Vec<String>, String> {
    let tokens: Vec<&str> = path.split(':').collect();
    let mut out = Vec::new();
    for end in 2..tokens.len() {
        let prefix = tokens[..end].join(":");
        if spot.locked.contains(&prefix) {
            continue;
        }
        if !matches!(spot.node(&prefix)?, NodeKind::Decision { .. }) {
            continue;
        }
        let strat = spot.strategy(&prefix)?;
        if spot.fast {
            spot.engine.fast_lock(&prefix, &strat, None)?;
        } else {
            let numbers: Vec<String> = strat.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
            spot.engine.cmd(&format!("set_strategy {prefix} {}", numbers.join(" ")))?;
            spot.engine.cmd(&format!("lock_node {prefix}"))?;
        }
        spot.locked.push(prefix.clone());
        out.push(prefix);
    }
    Ok(out)
}

/// Before and after a lock: game values, and at the node each action's frequency and EV, and
/// each player's EV there.
fn compare_nodes(nb: &Value, na: &Value, rb: &Value, ra: &Value) -> Value {
    let d = |x: &Value, y: &Value| match (x.as_f64(), y.as_f64()) {
        (Some(x), Some(y)) => json!(y - x),
        _ => Value::Null,
    };
    let actions: Vec<Value> = na["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .zip(nb["actions"].as_array().into_iter().flatten())
        .map(|(a, b)| {
            json!({"label": a["label"], "frequency": {"before": b["frequency"], "after": a["frequency"], "change": d(&b["frequency"], &a["frequency"])},
                   "ev": {"before": b["ev"], "after": a["ev"], "change": d(&b["ev"], &a["ev"])}})
        })
        .collect();
    json!({
        "game_value": {
            "oop": {"before": rb["game_value"]["oop"], "after": ra["game_value"]["oop"], "change": d(&rb["game_value"]["oop"], &ra["game_value"]["oop"])},
            "ip": {"before": rb["game_value"]["ip"], "after": ra["game_value"]["ip"], "change": d(&rb["game_value"]["ip"], &ra["game_value"]["ip"])},
        },
        "node_ev": {
            "oop": {"before": nb["players"]["oop"]["ev"], "after": na["players"]["oop"]["ev"]},
            "ip": {"before": nb["players"]["ip"]["ev"], "after": na["players"]["ip"]["ev"]},
        },
        "actions": actions,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LocksArgs {
    handle: String,
}

pub fn locks_schema() -> Value {
    json!({"type": "object", "additionalProperties": false, "required": ["handle"], "properties": {"handle": {"type": "string"}}})
}

pub fn locks(args: &Value) -> Result<Output, String> {
    let a: LocksArgs = crate::parse(args)?;
    let spot = get(&a.handle)?;
    let spot = spot.lock().unwrap();
    let mut spot = spot;
    let list = spot.locked.clone();
    // What each lock is: who, where (the line in words) and the locked mix of the range.
    let mut details = Vec::new();
    for path in &list {
        let Ok(NodeKind::Decision { player, board, pot, invested }) = spot.node(path) else { continue };
        let children = spot.children(path).unwrap_or_default();
        let range = row(&spot.range(player, path), 0).unwrap_or_default();
        let strat = spot.strategy(path).unwrap_or_default();
        let all: Vec<usize> = (0..NUM_COMBOS).collect();
        let actions: Vec<Value> = children
            .iter()
            .enumerate()
            .map(|(k, c)| {
                let mut d = describe_action(c, player, pot, invested, spot.tree_stack);
                d["frequency"] = strat.get(k).and_then(|r| mean(r, &range, &all)).map(finite).unwrap_or(Value::Null);
                d
            })
            .collect();
        details.push(json!({"path": path, "player": if player == 0 { "OOP" } else { "IP" }, "board": board, "actions": actions}));
    }
    let trust = if spot.fast { spot.engine.trust().ok().flatten().map(|(h, p)| json!({"hero": if h == 0 { "OOP" } else { "IP" }, "trust": p})) } else { None };
    Ok(Output { text: if list.is_empty() { "no locked nodes".into() } else { list.join("\n") }, json: json!({"handle": a.handle, "locked": list, "details": details, "trust": trust, "model": as_model::chip(&a.handle)}) })
}
