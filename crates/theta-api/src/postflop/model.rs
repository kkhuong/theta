//! Play as model: a player model's postflop tendencies locked onto every decision of one player
//! of a solved heads-up spot (theta's kernel), after GTOpen's "Play as model"
//! (github.com/MatthewPDingle/GTOpen, Apache-2.0; docs/using_gtopen.md; ideas only).
//!
//! Each decision of the player is put in its kind (`crate::models::STATS`):
//!
//! - nobody has bet on the street: `cbet` if he made the last raise of the street before (on the
//!   spot's first street: `aggressor`, the preflop raiser), `lead` if the player who did has not
//!   acted yet on this street, `stab` otherwise;
//! - facing one bet: `fold_to_bet`, `raise_vs_bet`; facing a raise: `fold_to_raise`, `reraise`.
//!
//! The model's numbers for the street (else its `any`) are fitted onto the solved strategy by
//! scaling (W23's "scale" fit): every hand's betting share is scaled by one factor until the
//! player's range bets the model's share (up: each hand's not-betting share by one factor), all
//! of it on the size nearest the model's usual size (% of the pot); then the fold share of what
//! does not raise likewise. A decision the model has no number for stays free (it adapts).
//! The hands of the solved strategy keep their order, and the locks are suit-symmetric.

use super::{get, results_json, run_solver};
use crate::models::{resolve, value};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// What is on each spot: handle -> the model lock.
fn registry() -> &'static Mutex<HashMap<String, Value>> {
    static R: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    R.get_or_init(Default::default)
}

/// The model chip of a spot for `postflop_locks` (null when none).
pub(crate) fn chip(handle: &str) -> Value {
    registry().lock().unwrap().get(handle).cloned().unwrap_or(Value::Null)
}

/// The player (0 OOP, 1 IP) a model is locked onto, if any.
pub(crate) fn player(handle: &str) -> Option<usize> {
    registry().lock().unwrap().get(handle).and_then(|v| v["player_index"].as_u64()).map(|p| p as usize)
}

pub(crate) fn forget(handle: &str) {
    registry().lock().unwrap().remove(handle);
}

pub(crate) fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["handle"],
        "properties": {
            "handle": {"type": "string", "description": "A spot from postflop_solve or postflop_load (theta's kernel)."},
            "model": {"type": ["string", "object"], "description": "A model name (model_list) or a profile."},
            "player": {"type": "string", "enum": ["oop", "ip"], "description": "Who plays as the model."},
            "aggressor": {"type": "string", "enum": ["oop", "ip", "none"], "default": "none",
                          "description": "Who made the last raise before the spot's first street (the preflop raiser): his first bet there is a c-bet, the other's a lead. none: every first bet is a stab."},
            "streets": {"type": "array", "items": {"type": "string", "enum": ["flop", "turn", "river"]}, "description": "Only these streets (default: all)."},
            "off": {"type": "boolean", "default": false, "description": "Remove the model's locks (the player's own node locks stay)."},
            "accuracy": {"type": "number", "default": 0.5, "description": "Solve again until exploitability is at most this % of the pot."},
            "max_iterations": {"type": "integer", "default": 1000, "description": "0: lock only, solve later (postflop_resolve)."},
            "check_every": {"type": "integer"},
            "dir": {"type": "string", "description": "The models folder."},
        }
    })
}

fn player_index(s: &str) -> Result<usize, String> {
    match s.to_ascii_lowercase().as_str() {
        "oop" | "0" => Ok(0),
        "ip" | "1" => Ok(1),
        _ => Err(format!("player \"{s}\": oop or ip")),
    }
}

/// The share of the pot a bet token puts in (`postflop_node`'s pct_pot), and whether it raises.
fn pct_of(tok: &str, player: usize, pot: f64, inv: [f64; 2]) -> f64 {
    let max = inv[0].max(inv[1]);
    let to_call = max - inv[player];
    let to: f64 = tok.trim_start_matches('b').parse().unwrap_or(0.0);
    let base = pot + inv[0] + inv[1] + to_call;
    if base > 0.0 { (to - max) / base * 100.0 } else { 0.0 }
}

fn street_name(board_len: usize) -> &'static str {
    match board_len {
        3 => "flop",
        4 => "turn",
        _ => "river",
    }
}

/// The kind of a decision (`STATS`) from the line before it.
fn kind_of(player: usize, board_len: usize, line: &[(usize, String, usize)], first_street: usize, aggressor: Option<usize>) -> &'static str {
    // The last raiser of the street before this one.
    let before = if board_len == first_street {
        aggressor
    } else {
        let prev: Vec<&(usize, String, usize)> = line.iter().filter(|x| x.2 == board_len - 1).collect();
        prev.iter().rev().find(|x| x.1.starts_with('b')).map(|x| x.0)
    };
    let here: Vec<&(usize, String, usize)> = line.iter().filter(|x| x.2 == board_len).collect();
    let bets = here.iter().filter(|x| x.1.starts_with('b')).count();
    match bets {
        0 => match before {
            Some(q) if q == player => "cbet",
            Some(q) if !here.iter().any(|x| x.0 == q) => "lead",
            _ => "stab",
        },
        1 => "vs_bet",
        _ => "vs_raise",
    }
}

/// `x`'s share moved toward `target` by one factor (W23's scale fit): from `now` (the range's share).
fn scale(x: f64, now: f64, target: f64) -> f64 {
    if target <= now {
        if now > 0.0 { x * target / now } else { 0.0 }
    } else {
        1.0 - (1.0 - x) * (1.0 - target) / (1.0 - now).max(1e-12)
    }
}

/// The locked rows of one decision: `groups[i]` 0 bet/raise, 1 check/call, 2 fold.
fn fit(avg: &[f32], reach: &[f32], nh: usize, groups: &[u8], t_agg: Option<f64>, t_fold: Option<f64>, size: Option<usize>) -> Vec<f32> {
    let k = groups.len();
    let w: Vec<f64> = {
        let w: Vec<f64> = reach.iter().map(|&x| x.max(0.0) as f64).collect();
        if w.iter().sum::<f64>() > 0.0 { w } else { vec![1.0; nh] }
    };
    let total: f64 = w.iter().sum();
    let s = |i: usize, h: usize| avg[i * nh + h].max(0.0) as f64;
    let agg = |h: usize| (0..k).filter(|&i| groups[i] == 0).map(|i| s(i, h)).sum::<f64>();
    let now_agg = (0..nh).map(|h| w[h] * agg(h)).sum::<f64>() / total;
    let new_agg: Vec<f64> = (0..nh).map(|h| match t_agg { Some(t) if (0..k).any(|i| groups[i] == 0) => scale(agg(h), now_agg, t).clamp(0.0, 1.0), _ => agg(h) }).collect();
    let mut out = vec![0f32; k * nh];
    let has_fold = (0..k).any(|i| groups[i] == 2);
    // The fold share of what does not bet or raise.
    let phi = |h: usize| {
        let f: f64 = (0..k).filter(|&i| groups[i] == 2).map(|i| s(i, h)).sum();
        let c: f64 = (0..k).filter(|&i| groups[i] == 1).map(|i| s(i, h)).sum();
        if !has_fold { 0.0 } else if f + c > 0.0 { f / (f + c) } else { 0.5 }
    };
    let rest: Vec<f64> = (0..nh).map(|h| 1.0 - new_agg[h]).collect();
    let mut fold_share: Vec<f64> = (0..nh).map(phi).collect();
    if let (Some(f), true) = (t_fold, has_fold) {
        let room: f64 = (0..nh).map(|h| w[h] * rest[h]).sum::<f64>();
        let now: f64 = (0..nh).map(|h| w[h] * rest[h] * fold_share[h]).sum::<f64>();
        let want = (f * total).min(room);
        if want <= now {
            let c = if now > 0.0 { want / now } else { 0.0 };
            fold_share.iter_mut().for_each(|x| *x *= c);
        } else {
            let not: f64 = (0..nh).map(|h| w[h] * rest[h] * (1.0 - fold_share[h])).sum::<f64>();
            let c = if not > 0.0 { (room - want) / not } else { 0.0 };
            fold_share.iter_mut().for_each(|x| *x = 1.0 - (1.0 - *x) * c);
        }
    }
    for h in 0..nh {
        // Bets and raises: on the model's size, else as the solve spread them.
        let a = agg(h);
        let aggs: Vec<usize> = (0..k).filter(|&i| groups[i] == 0).collect();
        for &i in &aggs {
            let part = match size {
                Some(p) => if i == p { 1.0 } else { 0.0 },
                None if a > 0.0 => s(i, h) / a,
                None => if i == aggs[0] { 1.0 } else { 0.0 },
            };
            out[i * nh + h] = (new_agg[h] * part) as f32;
        }
        let calls: Vec<usize> = (0..k).filter(|&i| groups[i] == 1).collect();
        let folds: Vec<usize> = (0..k).filter(|&i| groups[i] == 2).collect();
        let fold_mass = rest[h] * fold_share[h].clamp(0.0, 1.0);
        let call_mass = rest[h] - fold_mass;
        if let Some(&f) = folds.first() {
            out[f * nh + h] = fold_mass as f32;
        }
        if let Some(&c) = calls.first() {
            out[c * nh + h] += call_mass as f32;
        } else if let Some(&f) = folds.first() {
            out[f * nh + h] += call_mass as f32;
        }
    }
    out
}

pub(crate) fn run(args: &Value) -> Result<Output, String> {
    crate::models::only(args, &["handle", "model", "player", "aggressor", "streets", "off", "accuracy", "max_iterations", "check_every", "dir"])?;
    let handle = args["handle"].as_str().ok_or("missing field `handle`")?.to_string();
    let spot = get(&handle)?;
    let mut spot = spot.lock().unwrap();
    if !spot.fast {
        return Err("play as model needs a spot solved with theta's kernel (algorithm \"theta\", the default)".into());
    }
    let max_iterations = args.get("max_iterations").and_then(Value::as_u64).unwrap_or(1000);
    let accuracy = args.get("accuracy").and_then(Value::as_f64).unwrap_or(0.5);
    let check_every = args.get("check_every").and_then(Value::as_u64);
    let user_locks = spot.locked.clone();
    if args.get("off").and_then(Value::as_bool).unwrap_or(false) {
        let p = match args.get("player").and_then(Value::as_str) {
            Some(s) => player_index(s)?,
            None => player(&handle).ok_or("no model is on this spot")?,
        };
        let removed = spot.engine.with_game(|g| g.unlock_player(p, &|path: &str| user_locks.iter().any(|l| l == path)))?;
        forget(&handle);
        let run = run_solver(&mut spot, accuracy, max_iterations, check_every, Some(&handle))?;
        return Ok(Output { text: format!("model off: {removed} decisions unlocked"), json: json!({"handle": handle, "removed": removed, "run": run, "results": results_json(&spot)}) });
    }
    let profile = resolve(args.get("model").ok_or("model: a name or a profile")?, args.get("dir").and_then(Value::as_str))?;
    let p = player_index(args.get("player").and_then(Value::as_str).ok_or("player: oop or ip")?)?;
    let aggressor = match args.get("aggressor").and_then(Value::as_str).unwrap_or("none") {
        "none" => None,
        s => Some(player_index(s)?),
    };
    let streets: Option<Vec<String>> = args.get("streets").and_then(|v| serde_json::from_value(v.clone()).ok());
    if let Some(old) = player(&handle) {
        spot.engine.with_game(|g| g.unlock_player(old, &|path: &str| user_locks.iter().any(|l| l == path)))?;
    }
    let first_street = spot.board.len() / 2;
    let post = profile["postflop"].clone();
    let mut by_kind: HashMap<&'static str, usize> = HashMap::new();
    let mut free = 0usize;
    let mut evidence: Map<String, Value> = Map::new();
    let locked = {
        let mut f = |n: &theta_postflop::solver::model_lock::ModelNode, avg: &[f32], reach: &[f32]| -> Option<Vec<f32>> {
            let street = street_name(n.board_len);
            if streets.as_ref().is_some_and(|s| !s.iter().any(|x| x == street)) {
                return None;
            }
            let kind = kind_of(n.player, n.board_len, n.line, first_street, aggressor);
            let stat = |name: &str| post.get(street).and_then(|s| s.get(name)).or_else(|| post.get("any").and_then(|s| s.get(name))).and_then(value);
            let (agg_key, fold_key, size_key) = match kind {
                "vs_bet" => ("raise_vs_bet", Some("fold_to_bet"), "raise_size_pct"),
                "vs_raise" => ("reraise", Some("fold_to_raise"), "raise_size_pct"),
                k => (k, None, "bet_size_pct"),
            };
            let t_agg = stat(agg_key);
            let t_fold = fold_key.and_then(stat);
            if t_agg.is_none() && t_fold.is_none() {
                free += 1;
                return None;
            }
            for (k, x) in [(agg_key, &t_agg), (fold_key.unwrap_or(""), &t_fold)] {
                if let Some((v, e, n)) = x {
                    evidence.entry(format!("{street}.{k}")).or_insert(json!({"value": v, "evidence": e, "n": n}));
                }
            }
            let nh = reach.len();
            let groups: Vec<u8> = n.tokens.iter().map(|t| if t == "f" { 2 } else if t == "c" { 1 } else { 0 }).collect();
            let size = stat(size_key).or_else(|| stat("bet_size_pct")).map(|x| x.0).and_then(|want| {
                (0..groups.len()).filter(|&i| groups[i] == 0).min_by(|&a, &b| {
                    // All-in only when it is the nearest size: a size beyond the stack is all-in's own.
                    let pa = pct_of(&n.tokens[a], n.player, n.pot, n.invested);
                    let pb = pct_of(&n.tokens[b], n.player, n.pot, n.invested);
                    (pa - want).abs().total_cmp(&(pb - want).abs())
                })
            });
            *by_kind.entry(match kind { "vs_bet" => "facing a bet", "vs_raise" => "facing a raise", k => k }).or_default() += 1;
            Some(fit(avg, reach, nh, &groups, t_agg.map(|x| x.0), t_fold.map(|x| x.0), size))
        };
        spot.engine.with_game(|g| g.lock_player_with(p, &|path: &str| user_locks.iter().any(|l| l == path), &mut f))??
    };
    let who = if p == 0 { "OOP" } else { "IP" };
    let info = json!({"player": who, "player_index": p, "model": profile["name"], "kind": profile["kind"], "decisions": locked.len(), "free": free,
                      "aggressor": aggressor.map(|a| if a == 0 { "OOP" } else { "IP" }), "by_kind": by_kind, "evidence": evidence});
    registry().lock().unwrap().insert(handle.clone(), info.clone());
    let run = if max_iterations > 0 { run_solver(&mut spot, accuracy, max_iterations, check_every, Some(&handle))? } else { Value::Null };
    let text = format!("{who} plays as {}: {} decisions locked, {} left free (no number){}", profile["name"].as_str().unwrap_or("model"), locked.len(), free,
                       if max_iterations > 0 { "; solved again" } else { "; not solved yet (postflop_resolve)" });
    Ok(Output { json: json!({"handle": handle, "model": info, "run": run, "results": results_json(&spot)}), text })
}

use crate::Output;

/// For the reports' `villain_model` ({model, player, aggressor, trust, dir}): the model on the
/// flop's solved spot, solved again, and at trust below 1 trust the read for the other player.
pub(crate) fn for_report(handle: &str, v: &Value, accuracy: f64, max_iterations: u64) -> Result<Value, String> {
    let mut a = json!({"handle": handle, "model": v.get("model").cloned().ok_or("villain_model.model")?,
                       "player": v.get("player").cloned().unwrap_or(json!("ip")), "aggressor": v.get("aggressor").cloned().unwrap_or(json!("none")),
                       "accuracy": accuracy, "max_iterations": max_iterations});
    if let Some(d) = v.get("dir") {
        a["dir"] = d.clone();
    }
    let r = run(&a)?.json;
    let mut out = json!({"model": r["model"]});
    if let Some(t) = v.get("trust").and_then(Value::as_f64).filter(|t| *t < 1.0) {
        let hero = if r["model"]["player_index"] == 0 { "ip" } else { "oop" };
        let tr = crate::call("postflop_trust", &json!({"handle": handle, "trust": t, "hero": hero, "accuracy": accuracy, "max_iterations": max_iterations}))?.json;
        out["trust"] = tr["points"].get(0).cloned().unwrap_or(Value::Null);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_of_decisions() {
        let l = |v: &[(usize, &str, usize)]| v.iter().map(|x| (x.0, x.1.to_string(), x.2)).collect::<Vec<_>>();
        // Flop, IP raised preflop: OOP's first decision is a lead spot, IP's after a check a c-bet.
        assert_eq!(kind_of(0, 3, &l(&[]), 3, Some(1)), "lead");
        assert_eq!(kind_of(1, 3, &l(&[(0, "c", 3)]), 3, Some(1)), "cbet");
        assert_eq!(kind_of(0, 3, &l(&[(0, "c", 3), (1, "b10", 3)]), 3, Some(1)), "vs_bet");
        assert_eq!(kind_of(1, 3, &l(&[(0, "c", 3), (1, "b10", 3), (0, "b30", 3)]), 3, Some(1)), "vs_raise");
        // Turn after IP bet and OOP called: IP again the aggressor; OOP leads.
        let flop = [(0, "c", 3), (1, "b10", 3), (0, "c", 3)];
        assert_eq!(kind_of(0, 4, &l(&flop), 3, Some(1)), "lead");
        // Turn after the flop checked through: no aggressor, both stab.
        let checked = [(0, "c", 3), (1, "c", 3)];
        assert_eq!(kind_of(0, 4, &l(&checked), 3, Some(1)), "stab");
        assert_eq!(kind_of(1, 4, &l(&[(0, "c", 3), (1, "c", 3), (0, "c", 4)]), 3, Some(1)), "stab");
    }

    #[test]
    fn fit_hits_the_numbers() {
        // Three hands, check / bet 33 / bet 75.
        let nh = 3;
        let avg = vec![0.5, 0.9, 0.2, /* b33 */ 0.3, 0.1, 0.0, /* b75 */ 0.2, 0.0, 0.8];
        let reach = vec![1.0, 2.0, 1.0];
        let out = fit(&avg, &reach, nh, &[1, 0, 0], Some(0.7), None, Some(2));
        let bet: f64 = (0..nh).map(|h| reach[h] as f64 * (out[nh + h] + out[2 * nh + h]) as f64).sum::<f64>() / 4.0;
        assert!((bet - 0.7).abs() < 1e-5, "{bet}");
        assert!((0..nh).all(|h| out[nh + h] == 0.0), "all on the nearest size");
        // Facing a bet: fold / call / raise.
        let avg = vec![0.6, 0.1, 0.3, 0.3, 0.8, 0.3, 0.1, 0.1, 0.4];
        let out = fit(&avg, &reach, nh, &[2, 1, 0], Some(0.05), Some(0.6), None);
        let share = |i: usize| (0..nh).map(|h| reach[h] as f64 * out[i * nh + h] as f64).sum::<f64>() / 4.0;
        assert!((share(2) - 0.05).abs() < 1e-5 && (share(0) - 0.6).abs() < 1e-5, "{} {}", share(0), share(2));
        for h in 0..nh {
            assert!(((0..3).map(|i| out[i * nh + h]).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }

    #[test]
    fn report_against_a_player_model() {
        let spot = json!({"pot": 10, "stack": 10, "oop_range": "AA,KK,76s", "ip_range": "QQ,JJ,AK",
                          "bets": {"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "", "raise": ""}, "river": {"bet": "", "raise": ""}},
                          "accuracy": 5, "max_iterations": 60, "threads": 2});
        let model = json!({"name": "always bets", "postflop": {"any": {"stab": 1.0, "cbet": 1.0, "lead": 1.0}}});
        let plain = crate::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c"]})).unwrap().json;
        let r = crate::call("postflop_report", &json!({"spot": spot, "flops": ["Kh7d2c"], "villain_model": {"model": model, "player": "ip"}})).unwrap().json;
        let row = &r["flops"][0];
        assert_eq!(row["villain_model"]["model"]["player"], "IP");
        let bet = |row: &Value| row["ip"]["actions_after_check"].as_array().unwrap().iter().filter(|a| a["key"].as_str().unwrap().starts_with("bet") || a["key"] == "allin").map(|a| a["frequency"].as_f64().unwrap()).sum::<f64>();
        assert!((bet(row) - 1.0).abs() < 1e-3, "IP bets always after a check: {}", row["ip"]);
        assert!(bet(&plain["flops"][0]) < 0.999, "the plain report is not the model");
        assert_eq!(r["villain_model"]["player"], "ip");
    }

    fn river_spot(handle: &str) {
        crate::call("postflop_solve", &json!({
            "handle": handle, "board": "Ks9d5c2h2d", "pot": 20, "stack": 40,
            "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9,98", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s",
            "bets": {"river": {"bet": "50,100", "raise": "100"}}, "cap": 2, "accuracy": 0.2, "max_iterations": 400,
        })).unwrap();
    }

    #[test]
    fn play_as_model_locks_and_trust_reads_it() {
        let h = "model-test-river";
        river_spot(h);
        let profile = json!({"postflop": {"any": {"stab": 0.9, "cbet": 0.9, "lead": 0.9, "fold_to_bet": 0.2, "raise_vs_bet": 0.0, "bet_size_pct": 100}}});
        let r = crate::call("postflop_play_as_model", &json!({"handle": h, "model": profile, "player": "ip", "max_iterations": 400, "accuracy": 0.2})).unwrap().json;
        assert!(r["model"]["decisions"].as_u64().unwrap() >= 2, "{r}");
        // IP's decision after a check: bets 90 % of his range, all on the pot-size bet.
        let n = crate::call("postflop_node", &json!({"handle": h, "line": "c"})).unwrap().json;
        let freq = |label: &str| n["actions"].as_array().unwrap().iter().find(|a| a["label"].as_str().unwrap().starts_with(label)).map(|a| a["frequency"].as_f64().unwrap()).unwrap_or(0.0);
        assert!((freq("Bet 20") - 0.9).abs() < 0.01, "{n}");
        assert!(freq("Bet 10") < 1e-6);
        // The locks list carries the model; trust the read takes it as the read.
        let l = crate::call("postflop_locks", &json!({"handle": h})).unwrap().json;
        assert_eq!(l["model"]["player"], "IP");
        let locked_ev = r["results"]["game_value"]["oop"].as_f64().unwrap();
        let t1 = crate::call("postflop_trust", &json!({"handle": h, "trust": 1.0, "max_iterations": 400, "accuracy": 0.2})).unwrap().json;
        assert_eq!(t1["hero"], "OOP");
        let p1 = &t1["points"][0];
        assert!((p1["ev_vs_read"].as_f64().unwrap() - locked_ev).abs() < 0.05, "trust 1 = the locked solve: {p1} vs {locked_ev}");
        // Off: the spot is free again.
        crate::call("postflop_play_as_model", &json!({"handle": h, "off": true, "max_iterations": 0})).unwrap();
        assert!(crate::call("postflop_locks", &json!({"handle": h})).unwrap().json["model"].is_null());
        crate::call("postflop_close", &json!({"handle": h})).unwrap();
    }
}
