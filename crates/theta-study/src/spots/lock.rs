//! `postflop_lock`: a decision of a solved spot nodelocked (strategies held fixed by class, hand or action frequency, optionally the whole line
//! frozen), and the spot solved on. Its parts: [`request`], [`earlier`], [`book`], [`worth`], [`play`], [`list`], [`bonus`].

use super::*;
use super::action::{Kind, Node, Taken};
use super::aim::Again;
use super::run::StoppedBy;
use super::by_frequency::{folds_go_by_the_call, give_out, Hand};
use super::call_value::CallValue;
use super::exploit::{Fit, Share};
use super::set_shares::{self, SetShare};
use super::rarely_played::Doubts;
use theta_runtime::error::Error;

mod bonus;
mod book;
mod earlier;
mod list;
mod play;
mod request;
mod worth;

pub use bonus::*;
pub(super) use book::*;
use earlier::*;
pub use list::*;
pub(super) use play::*;
pub use request::*;
pub(crate) use worth::*;

/// Cards on a board as `NodeKind` gives it ("Ks9d5c", spaces or not): one suit letter each.
fn board_cards(board: &str) -> usize {
    board.chars().filter(|c| matches!(c, 's' | 'h' | 'd' | 'c')).count()
}

pub(super) use theta_postflop::cards::is_card_name;

/// Pio's lock_line walk: the decisions with `path`'s action line under every card dealt on the way (the path's own
/// cards only say where the line goes). Every runout must reach a decision with as many actions as `path`'s, as Pio
/// requires ("the line doesn't exist on every runout").
fn runouts(spot: &mut Spot, path: &str) -> Result<Vec<String>, String> {
    let tokens: Vec<String> = path.split(':').skip(2).map(str::to_string).collect();
    let n_act = spot.children(path)?.len();
    let mut out = Vec::new();
    let mut stack = vec![("r:0".to_string(), 0usize)];
    while let Some((at, i)) = stack.pop() {
        if i == tokens.len() {
            match spot.node(&at)? {
                NodeKind::Decision { .. } if spot.children(&at)?.len() == n_act => out.push(at),
                _ => return Err(format!("the line doesn't exist on every runout ({at})")),
            }
            continue;
        }
        if is_card_name(&tokens[i]) {
            if !matches!(spot.node(&at)?, NodeKind::Chance { .. }) {
                return Err(format!("{at}: no card is dealt here"));
            }
            for card in spot.children(&at)?.into_iter().rev() {
                stack.push((format!("{at}:{card}"), i + 1));
            }
        } else {
            let next = format!("{at}:{}", tokens[i]);
            if !spot.children(&at)?.iter().any(|c| *c == tokens[i]) {
                return Err(format!("the line doesn't exist on every runout ({next})"));
            }
            stack.push((next, i + 1));
        }
    }
    Ok(out)
}

/// The strategy a nodelock would set at `path`, per hand of the range, and what there is to say of it; the spot stays as it is.
fn preview(spot: &mut Spot, path: &str, args: &LockArgs, labels: &[String]) -> Result<Output, Error> {
    let NodeKind::Decision { player, .. } = spot.node(path)? else { return Err(Error::new(format!("{path} is not a decision"))) };
    let (rows, _) = lock_rows(spot, path, args, labels, &mut 0, &mut None)?;
    let range = spot.range_at(path, player)?;
    let mix = |hand: usize| json!(rows.iter().map(|action| action[hand]).collect::<Vec<_>>());
    let mix_by_hand: Map<String, Value> = (0..NUM_COMBOS).filter(|&hand| range[hand] > 0.0).map(|hand| (spot.hands[hand].clone(), mix(hand))).collect();
    let mut text = format!("{} hands at {path}; nothing is nodelocked", mix_by_hand.len());
    let mut json = json!({"handle": args.handle, "path": path, "strategy": mix_by_hand});
    let mut doubts = Doubts::default();
    let asked = args.shares_asked(&spot.actions(path)?)?;
    doubts.look_at(spot, path, &asked)?;
    doubts.sentences().into_iter().for_each(|why| warn(&mut json, &mut text, why));
    Ok(Output { text, json })
}

pub fn lock(args: &Value) -> Result<Output, String> {
    let request: LockArgs = crate::parse(args)?;
    let earlier = Earlier::of(&request)?;
    if request.preview && (request.unlock || request.unlock_all || request.undo || request.undo_all || request.fit.as_deref() == Some("exploit")) {
        return Err("preview: only of a strategy, ranges, frequency or frequencies, with fit \"ev\" or \"scale\" (\"exploit\" has to solve); it changes nothing".into());
    }
    let spot = get(&request.handle)?;
    let mut spot = spot.lock().unwrap();
    // Before a nodelock is changed, not after it.
    if !request.preview {
        may_solve_on(&spot, spot.goal(request.accuracy, request.max_iterations).max)?;
    }
    if spot.fast && !request.preview && !(request.unlock && request.line.is_some()) {
        spot.engine.may_edit_locks()?;
    }
    if request.unlock_all || request.undo || request.undo_all {
        return book_edit(&mut spot, &request);
    }
    let Some(line) = request.line.as_deref() else {
        return Err("line: the decision to nodelock (only unlock_all, undo_all and undo can go without one)".into());
    };
    let (path, labels) = resolve(&mut spot, line)?;
    let NodeKind::Decision { .. } = spot.node(&path)? else {
        return Err(format!("{path} is not a decision"));
    };
    if request.all_runouts && request.fit.as_deref() == Some("exploit") {
        return Err("fit \"exploit\" nodelocks one decision: drop all_runouts or choose fit \"ev\" or \"scale\"".into());
    }
    if request.fit.as_deref() == Some("exploit") && !request.unlock && !spot.fast {
        return Err("fit \"exploit\" needs a spot solved with theta's kernel (algorithm \"theta\", the default), not one of Pio's algorithms: choose fit \"ev\" or \"scale\"".into());
    }
    let mut targets = if request.all_runouts { runouts(&mut spot, &path)? } else { vec![path.clone()] };
    if request.preview {
        return Ok(preview(&mut spot, &path, &request, &labels)?);
    }
    // Of a lock of Pio's commands only one thing: `unlock` takes away just that lock.
    let raw = spot.fast && request.unlock && spot.engine.may_edit_locks().is_err();
    if raw {
        for target in &targets {
            if !spot.engine.has_pios_lock(target)? {
                spot.engine.may_edit_locks()?;
            }
        }
    }
    if !spot.fast && (path.split(':').any(is_card_name) || earlier == Earlier::Streets) {
        spot.engine.tell_twin_cards_apart();
    }
    let (before, value_before) = (results_json(&spot), spot.results.ev);
    let node_before = read_node(&mut spot, &path, labels.clone(), false)?;
    let mut frozen = Vec::new();
    let mut blind = 0;
    let mut kind = "all";
    let mut fit = None;
    let mut short = None;
    let mut doubts = Doubts::default();
    let mut edit = Edit::new();
    let mut left_out = Vec::new();
    // Every target or none: an error part way (a hand blocked on one runout, a fit that fails) puts back the decisions
    // changed so far, so no nodelock is left that the edit book (and so undo) does not know of.
    let applied = (|| -> Result<(), String> {
        for target in &targets {
            if raw {
                // (No edit for undo: it knows Theta's nodelocks.)
                spot.engine.unlock_raw(target)?;
                forget(&mut spot, target);
                continue;
            }
            let actions = spot.actions(target)?;
            let asked = if request.unlock { Vec::new() } else { request.shares_asked(&actions)? };
            if !request.unlock {
                doubts.look_at(&mut spot, target, &asked)?;
            }
            edit.remember(&spot, target)?;
            if request.unlock {
                if spot.fast {
                    spot.engine.fast_unlock(target)?;
                } else {
                    spot.engine.cmd(&format!("unlock_node {target}"))?;
                }
                forget(&mut spot, target);
                continue;
            }
            // A runout on which the player has no hand left has no share to set.
            if (request.frequency.is_some() || request.frequencies.is_some()) && targets.len() > 1 && !exploit::some_hand_gets_to(&mut spot, target)? {
                left_out.push(target.clone());
                continue;
            }
            let (strategy, named) = if request.fit.as_deref() == Some("exploit") && spot.fast {
                let (strategy, named, how) = exploit::least_exploitable(&mut spot, target, &request, &labels)?;
                fit = Some(how);
                (strategy, named)
            } else {
                lock_rows(&mut spot, target, &request, &labels, &mut blind, &mut short)?
            };
            if request.partial && !named.iter().any(|x| *x) {
                // Every hand named is blocked by this runout's card (all_runouts): nothing to nodelock here.
                if request.all_runouts && targets.len() > 1 {
                    continue;
                }
                return Err("partial: name the hands to lock (strategy or ranges)".into());
            }
            let NodeKind::Decision { player, .. } = spot.node(target)? else { return Err(format!("{target} is not a decision")) };
            let shares = set_shares::set(&mut spot, target, player, &actions, &asked, &strategy)?;
            frozen.extend(hold_earlier(&mut spot, target, earlier, &mut edit)?);
            if spot.fast {
                spot.engine.fast_lock(target, &strategy, if request.partial { Some(&named) } else { None })?;
            } else {
                let numbers: Vec<String> = strategy.iter().flat_map(|r| r.iter().map(|x| if x.is_finite() { format!("{x}") } else { "0".into() })).collect();
                spot.engine.cmd(&format!("set_strategy {target} {}", numbers.join(" ")))?;
                if request.partial {
                    let mask: Vec<&str> = named.iter().map(|x| if *x { "1" } else { "0" }).collect();
                    spot.engine.cmd(&format!("combo_lock_node {target} {}", mask.join(" ")))?;
                } else {
                    spot.engine.cmd(&format!("lock_node {target}"))?;
                }
            }
            if request.partial {
                kind = "partial";
            }
            // (A nodelock of some hands frees the others, so those it named before too; the first one of a decision starts anew.)
            let goes_on = !request.partial && spot.kept.locked.iter().any(|locked| locked == target) && !spot.kept.held.iter().any(|held| held == target);
            set_listed(&mut spot.kept.locked, target, true);
            let set = spot.nodelocks.set.entry(target.clone()).or_insert_with(|| SetOnPurpose { named: vec![false; NUM_COMBOS], shares: Vec::new() });
            set.named.iter_mut().zip(&named).for_each(|(name, now)| *name = *now || (*name && goes_on));
            set.shares = shares;
            // Set on purpose now: no longer only earlier play kept as solved.
            set_listed(&mut spot.kept.held, target, false);
        }
        if left_out.len() == targets.len() { Err(exploit::no_hand_gets_to(&path)) } else { Ok(()) }
    })();
    if let Err(error) = applied {
        for prior in edit.nodes.iter().rev() {
            let _ = restore(&mut spot, prior);
        }
        return Err(error);
    }
    edit.commit(&mut spot);
    targets.retain(|target| !left_out.contains(target));
    let again = Again { accuracy: request.accuracy, accuracy_of: request.accuracy_of, max: request.max_iterations };
    let run = spot.solve_again(again, |s, to| run_solver(s, to.accuracy, to.max, request.check_every, Some(&request.handle)))?;
    if request.max_iterations == Some(0) {
        spot.kept.stale = Some("nodelocks changed without a solve (max_iterations 0): solve again".into());
    }
    let node = read_node(&mut spot, &path, labels, request.hands)?;
    let (after, value) = (results_json(&spot), spot.results.ev);
    let compare = compare_nodes(&node_before, &node, value_before, value);
    let shown = |x: f64| if x.is_finite() { x } else { 0.0 };
    let mut text = format!(
        "{} {path}{}; solved again: EV OOP {:.3} -> {:.3}, IP {:.3} -> {:.3}\n\n{}",
        if request.unlock { "unlocked" } else { "nodelocked" },
        if targets.len() > 1 { format!(" on {} runouts", targets.len()) } else { String::new() },
        shown(value_before[0]), shown(value[0]), shown(value_before[1]), shown(value[1]),
        node.text
    );
    crate::accuracy::went_to(&run).into_iter().for_each(|l| text.push_str(&format!("\n{l}")));
    if let Some(line) = crate::spike_guard::run_text(&run) {
        text.push_str(&format!("\n{line}"));
    }
    if let Some(w) = &run.settle_warning {
        text.push_str(&format!("\n{}", w.text()));
    }
    if !left_out.is_empty() {
        text.push_str(&format!("\n{} more runout(s) have no hand of the player to act: nothing to nodelock there", left_out.len()));
    }
    if blind > 0 {
        text.push_str(&format!("\n{blind} hand(s) never took another action and none of the others has an EV here: they share the rest equally"));
    }
    let mut out = json!({"handle": request.handle, "path": path, "paths": targets, "lock": if request.unlock { "none" } else { kind }, "locked": spot.kept.locked,
                         "frozen": frozen, "held": spot.kept.held, "edits": spot.nodelocks.edits.len(),
                         "before": before, "after": after, "compare": compare, "node": node.json});
    if blind > 0 {
        out["rest_without_ev"] = json!(blind);
    }
    if !left_out.is_empty() {
        out["runouts_without_hands"] = json!(left_out);
    }
    let missed = fit.or(short).is_some_and(|fit| fit.say(&mut out, &mut text));
    out["run"] = json!(run);
    if missed {
        // (It is no answer to what was asked: nothing goes on as if it had arrived.)
        out["run"]["converged"] = json!(false);
        out["run"]["stopped_by"] = json!(StoppedBy::Iterations);
    }
    doubts.sentences().into_iter().for_each(|why| warn(&mut out, &mut text, why));
    Ok(Output { json: out, text })
}

/// One more of a nodelock's warnings, in the answer's `warnings` and in its text.
pub(super) fn warn(out: &mut Value, text: &mut String, why: String) {
    text.push_str(&format!("\nwarning: {why}"));
    let warnings = out.as_object_mut().map(|answer| answer.entry("warnings").or_insert_with(|| json!([])));
    warnings.and_then(Value::as_array_mut).into_iter().for_each(|warnings| warnings.push(json!(why)));
}

/// Before and after a lock: game values, and at the node each action's frequency and EV, and
/// each player's EV there.
fn compare_nodes(nb: &Node, na: &Node, vb: [f64; 2], va: [f64; 2]) -> Value {
    let change = |before: Option<f64>, after: Option<f64>| json!({"before": before, "after": after, "change": before.zip(after).map(|(b, a)| a - b)});
    let shown = |x: f64| Some(x).filter(|x| x.is_finite());
    let actions: Vec<Value> = na.actions.iter().zip(&nb.actions)
        .map(|(a, b)| json!({"label": a.action.label, "frequency": change(b.frequency, a.frequency), "ev": change(b.ev.flatten(), a.ev.flatten())}))
        .collect();
    let value = |p: usize| change(shown(vb[p]), shown(va[p]));
    let node_ev = |p: usize| json!({"before": nb.values[p].ev, "after": na.values[p].ev});
    json!({"game_value": {"oop": value(0), "ip": value(1)}, "node_ev": {"oop": node_ev(0), "ip": node_ev(1)}, "actions": actions})
}

#[cfg(test)]
mod rest_tests {
    use super::share_rest;

    /// Three actions, one hand; the first is nodelocked at `share`.
    fn rest(before: [f64; 3], share: f64, evs: &[Option<f64>]) -> (Vec<f64>, bool) {
        let mut strat: Vec<Vec<f64>> = before.iter().map(|&x| vec![x]).collect();
        let blind = share_rest(&mut strat, 0, &[Some(share), None, None], evs);
        (strat.iter().map(|r| (r[0] * 1e9).round() / 1e9).collect(), blind)
    }

    /// The rest goes where the hand went in the solve; a hand that never went there, to the best other action by EV (half each until
    /// 2026-12-26), and only without any EV to equal shares, which is said.
    #[test]
    fn the_rest_goes_to_the_best_other_action() {
        let evs = [Some(5.0), Some(1.0), Some(3.0)];
        assert_eq!(rest([0.2, 0.6, 0.2], 0.6, &evs), (vec![0.6, 0.3, 0.1], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &evs), (vec![0.6, 0.0, 0.4], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &[Some(5.0), Some(-1.0), None]), (vec![0.6, 0.4, 0.0], false));
        assert_eq!(rest([1.0, 0.0, 0.0], 0.6, &[Some(5.0), None, None]), (vec![0.6, 0.2, 0.2], true));
        assert_eq!(rest([1.0, 0.0, 0.0], 1.0, &[None, None, None]), (vec![1.0, 0.0, 0.0], false));
        // What an average keeps of the first iterations is no play (it was raised 38 % of the time and folded 2 %); a real one is.
        let raise_or_fold = [Some(90.0), Some(-7.0), Some(0.0)];
        assert_eq!(rest([0.99998, 0.000019, 0.000001], 0.6, &raise_or_fold), (vec![0.6, 0.0, 0.4], false));
        assert_eq!(rest([0.98, 0.015, 0.005], 0.6, &raise_or_fold), (vec![0.6, 0.3, 0.1], false));
        assert_eq!(rest([0.9999, 0.0001, 0.0], 0.6, &[None, None, None]), (vec![0.6, 0.4, 0.0], false));
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    /// OOP holds a set of deuces (ahead of all IP has) and kings facing a bet IP makes with every hand (three bluffs and AQ): both always call, and kings lose least by a fold.
    fn bluffed(more: &Value) -> String {
        let mut v = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 100, "oop_range": "2h2d,KhKd", "ip_range": "JcTc,JdTd,JhTh,AcQd",
            "bets": {"oop": {"river": {"bet": [], "raise": []}}, "ip": {"river": {"bet": "100"}}}, "bunching": "none", "device": "cpu", "threads": 1,
            "accuracy": 0.01, "max_iterations": 500, "settle": false, "spike_guard": false});
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
        lock(&json!({"handle": h, "line": "check", "strategy": {"all": [0, 1]}, "max_iterations": 500, "accuracy": 0})).unwrap();
        h
    }

    fn folds(h: &str) -> [f64; 2] {
        let spot = get(h).unwrap();
        let mut spot = spot.lock().unwrap();
        let rows = spot.strategy("r:0:c:b100").unwrap();
        ["2h2d", "KhKd"].map(|k| rows[0][hands_named(&spot, k).1[0]])
    }

    /// Who folds first where nobody folded: the hand that loses least, though the fold (or the call) was never played and has no EV of its own.
    #[test]
    fn a_frequency_goes_to_the_hands_that_lose_least_where_an_action_was_never_played() {
        let icm = json!({"equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}});
        let mut icm_low = icm.clone();
        icm_low["low_memory"] = json!(true);
        for more in [json!({}), json!({"low_memory": true}), json!({"cfr_variant": "dcfr+"}), icm, icm_low, json!({"low_memory": true, "rake": {"fraction": 0.05, "cap": 5}})] {
            let h = bluffed(&more);
            let before = folds(&h);
            assert!(before.iter().all(|&x| x < 0.01), "{more}: {before:?}");
            let fold = |f: f64| lock(&json!({"handle": h, "line": "check, bet 100", "frequency": {"action": "fold", "frequency": f}, "max_iterations": 0})).map(|_| folds(&h)).unwrap();
            let half = fold(0.5);
            assert!(half[0] < 1e-6 && half[1] > 1.0 - 1e-6, "{more}: a set of deuces folds {}, kings {}", half[0], half[1]);
            // And back: the calls return to the hand that wins most by them.
            let all = fold(1.0);
            // (Not of the deuces: nothing IP holds beats them, and such a hand never folds.)
            assert!(all[0] == 0.0 && all[1] > 1.0 - 1e-6, "{more}: {all:?}");
            let back = fold(0.5);
            assert!(back[0] < 1e-6 && back[1] > 1.0 - 1e-6, "{more}, from always folding: {back:?}");
            spots().remove(&h);
        }
    }

    /// The check nodelocked down with "scale" in the default storage, whose averages are never exactly 0: a hand that all but always checked bets
    /// the size that is best for it, not what the first iterations happened to try (19 of 64 such hands bet the pot too, 5 to 8 chips worse).
    #[test]
    fn the_rest_of_a_hand_that_only_checked_goes_to_its_best_bet() {
        let v = json!({"board": "As7d2c9h4s", "pot": 100, "ante": 0, "stack": 300,
            "oop_range": "AA-22,AKs-A2s,KQs-K8s,QJs-Q9s,JTs,J9s,T9s,98s,87s,AKo-ATo,KQo,KJo,QJo", "ip_range": "AA-22,AKs-A2s,KQs-K9s,QJs-Q9s,JTs,T9s,98s,87s,76s,AKo-ATo,KQo,KJo",
            "bets": {"river": {"bet": "33,100", "raise": "60"}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.05, "max_iterations": 3000, "settle": false});
        let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
        let read = || node_report(&mut get(&h).unwrap().lock().unwrap(), "r:0", vec![], true).unwrap();
        let before = read();
        let checks = before["actions"][0]["frequency"].as_f64().unwrap();
        lock(&json!({"handle": h, "line": "", "frequency": {"action": "check", "frequency": checks * 0.7}, "fit": "scale", "max_iterations": 0})).unwrap();
        let after = read();
        let nums = |v: &Value| -> Vec<f64> { v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect() };
        let (mut seen, mut wrong) = (0, vec![]);
        for (b, a) in before["hands"].as_array().unwrap().iter().zip(after["hands"].as_array().unwrap()) {
            let (was, is, ev) = (nums(&b["strategy"]), nums(&a["strategy"]), nums(&b["action_ev"]));
            if b["weight"].as_f64().unwrap() <= 0.0 || was[1] + was[2] > HARDLY || ev.iter().any(|x| x.is_nan()) {
                continue;
            }
            seen += 1;
            let best = if ev[1] >= ev[2] { 1 } else { 2 };
            if (is[best] - (1.0 - is[0])).abs() > 1e-6 || (is[0] - 0.7).abs() > 1e-3 {
                wrong.push(format!("{}: {was:?} -> {is:?}, worth {ev:?}", b["hand"]));
            }
        }
        spots().remove(&h);
        assert!(seen > 20 && wrong.is_empty(), "{} of {seen}: {}", wrong.len(), wrong[..wrong.len().min(3)].join("; "));
    }

    /// A quiz: folding the set, which the solve never does and so has no EV for, is a mistake of what the call wins. It was "close", at no loss.
    #[test]
    fn a_quiz_grades_an_action_that_was_never_played() {
        for more in [json!({"low_memory": true}), json!({"low_memory": true, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [100, 100], "other_stacks": [100]}})] {
            let h = bluffed(&more);
            let ask = |hand: &str, action: &str| crate::postflop::quiz(&json!({"handle": h, "line": "check, bet 100", "hand": hand, "action": action})).unwrap().json;
            let worth = get(&h).unwrap().lock().unwrap().scale / 100.0;
            for (hand, least) in [("2h2d", 150.0), ("KhKd", 50.0)] {
                let g = ask(hand, "fold")["grade"].clone();
                assert!(g["verdict"] == "mistake" && g["ev_loss"].as_f64().unwrap() > least * worth, "{more} {hand}: {g}");
                let g = ask(hand, "call")["grade"].clone();
                assert!(g["verdict"] == "best" && g["ev_loss"] == 0.0, "{more} {hand}: {g}");
            }
            spots().remove(&h);
        }
    }

    /// A ladder's overfold is in the same order, and there is one: with the fold's EV missing no hand could leak at all.
    #[test]
    fn a_ladder_leaks_where_an_action_was_never_played() {
        let d = theta_runtime::tempdir::TempDir::new("ladder-unplayed");
        for more in [json!({}), json!({"low_memory": true})] {
            let h = bluffed(&more);
            let r = super::super::ladder::call("postflop_ladder", &json!({"handle": h, "line": "check, bet 100", "leak": "overfold", "steps": [25, 50], "save_to": d.join("x").to_string_lossy(), "max_iterations": 50})).unwrap().unwrap().json;
            for (row, want) in r["rows"].as_array().unwrap().iter().zip([25.0, 50.0]) {
                assert!((row["applied"].as_f64().unwrap() - want).abs() < 1.0, "{more}: {row}");
            }
            spots().remove(&h);
        }
    }

    /// A bonus and a fit "exploit" in every storage and variant: the bonus moves the play, the fit comes to its number, and one that does not says so.
    #[test]
    fn a_bonus_and_a_fit_work_in_every_storage_and_variant() {
        let base = json!({"board": "Kh9h5d2d3c", "pot": 100, "ante": 0, "stack": 300, "oop_range": "AA,KK:0.5,QJs,T9s,A5s", "ip_range": "QQ,JJ,AKs,KQs,T8s,65s:0.7",
            "bets": {"river": {"bet": "50", "raise": "a"}}, "bunching": "none", "device": "cpu", "threads": 1, "accuracy": 0.05, "max_iterations": 2000, "settle": false});
        let mut wrong = vec![];
        for more in [json!({}), json!({"low_memory": true}), json!({"storage": "compact_avg"}), json!({"storage": "16bit"}), json!({"cfr_variant": "dcfr+"}), json!({"cfr_variant": "pcfr+"}), json!({"cfr_variant": "sapcfr+"}),
                     json!({"cfr_variant": "linear"}), json!({"cfr_variant": "dcfr-pf"}), json!({"cfr_variant": "iro-prm+"}), json!({"prune": true}),
                     json!({"low_memory": true, "equity": {"model": "icm", "payouts": [50, 30, 20]}, "table": {"stacks": [300, 300], "other_stacks": [150]}})] {
            let mut v = base.clone();
            v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let h = register(None, build_and_solve(&crate::parse(&v).unwrap(), None).unwrap().0);
            let often = |action: usize, line: &str| {
                let spot = get(&h).unwrap();
                let mut spot = spot.lock().unwrap();
                node_report(&mut spot, line, vec![], false).unwrap()["actions"][action]["frequency"].as_f64().unwrap()
            };
            let (free, worth) = (often(0, "r:0:c:b50"), get(&h).unwrap().lock().unwrap().scale / 100.0);
            incentives(&json!({"handle": h, "line": "check, bet 50", "incentives": {"fold": 200.0 * worth}})).unwrap();
            run_solver(&mut get(&h).unwrap().lock().unwrap(), 0.0, 400, None, None).unwrap();
            let bonus = often(0, "r:0:c:b50");
            if bonus < free + 0.2 {
                wrong.push(format!("{more}: folds {free:.3}, {bonus:.3} with a bonus for it"));
            }
            incentives(&json!({"handle": h, "clear": true})).unwrap();
            if more["storage"] == "compact_avg" || more["storage"] == "16bit" {
                // No nodelock there: said before the fit has changed anything.
                let at = |h: &str| get(h).unwrap().lock().unwrap().engine.iteration().unwrap();
                let before = (at(&h), often(0, "r:0:c:b50"));
                let e = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": 0.5}, "fit": "exploit"})).unwrap_err();
                assert!(e.contains("lock") && (at(&h), often(0, "r:0:c:b50")) == before, "{more}: {e}");
            } else {
                for want in [0.75, 0.2] {
                    lock(&json!({"handle": h, "unlock_all": true, "max_iterations": 400, "accuracy": 0})).unwrap();
                    let r = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": want}, "fit": "exploit", "max_iterations": 2000, "accuracy": 0.3})).unwrap().json;
                    // (An average over thousands of iterations moves slowly, a linear one most: near the number, or the answer says that it is not there.)
                    // (Kings here are beaten by nothing: where they leave less than the number, that is the number.)
                    let nearest = r["fit"]["nearest"].as_f64().unwrap_or(want);
                    let off = (r["fit"]["reached"].as_f64().unwrap() - nearest).abs();
                    // (Linear: 0.31 short since the kings, which used to fold for part of it, never do.)
                    let near = if more["cfr_variant"] == "linear" { 0.35 } else { 0.03 };
                    let there = r["fit"]["met"] == true || nearest != want && r["fit"]["why"].is_string() && off < 0.006;
                    if off > near || there != (off < 0.006) || !there && r["run"]["converged"] != false {
                        wrong.push(format!("{more}: {} (converged {})", r["fit"], r["run"]["converged"]));
                    }
                }
                lock(&json!({"handle": h, "unlock_all": true, "max_iterations": 400, "accuracy": 0})).unwrap();
                let r = lock(&json!({"handle": h, "line": "check, bet 50", "frequency": {"action": "fold", "frequency": 0.97}, "fit": "exploit", "max_iterations": 50, "accuracy": 100})).unwrap();
                let said = r.json["warnings"][0].as_str().is_some_and(|w| w.contains("not the 97.0 %")) && r.text.contains("warning: fit");
                // As far as the kings leave it, and said so: nothing was missed.
                let there = r.json["fit"]["nearest"].as_f64().is_some_and(|x| (x - r.json["fit"]["reached"].as_f64().unwrap()).abs() < 0.006) && r.text.contains("never folds");
                if r.json["fit"]["met"] != true && !there && (r.json["run"]["converged"] != false || !said) {
                    wrong.push(format!("{more}: a fit that missed says {} {}", r.json["run"]["converged"], r.json["warnings"]));
                }
            }
            spots().remove(&h);
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
