//! Play as model (the fitting; theta-api's `postflop_play_as_model` runs it on an open spot): a player model's postflop tendencies locked onto every decision of one player
//! of a solved 2-way spot (theta's kernel), after GTOpen's "Play as model"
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
//! The hands of the solved strategy keep their order, and the locks are suit-symmetric. On the river a hand that nothing the
//! other player holds beats never folds, whatever the model's number (`theta_postflop::unbeaten`): the others make up for it, and
//! where they cannot, `never_folds` in the answer says what was asked and what was reached.

use super::value;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use theta_postflop::Game;

/// "oop" -> 0, "ip" -> 1.
pub fn player_index(s: &str) -> Result<usize, String> {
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

/// What the fit did at a decision where the model says how often the player bets (or raises) but not how big, and the solve had
/// it more rarely: every hand's bets are scaled up on the sizes the solve happened to give them.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeGuess {
    /// How often the range bets or raises here in the solve.
    pub solved: f64,
    /// The share of the player's range that gets here, playing as the model.
    pub reach: f64,
    /// Each betting action (index in the decision's actions): how often the range takes it in the solve, and in the fit.
    pub sizes: Vec<(usize, f64, f64)>,
}

/// Sizes the range takes less often than this in the solve are solver noise: two solves of one spot by different algorithms
/// give them fitted shares more than 2x apart in 35 to 69 % of the turn decisions, 25 % at 3 to 5 %, 8 % at 5 to 7.5 %
/// (results/report_model_fit_2026-12-24, "Sizes from noise").
pub const THIN_SHARE: f64 = 0.03;

/// They matter where the fit puts this much of the spot's pot (%) in with them, at a decision of its first street or on all the
/// later streets together (each decision by the player's own reach and its share of the runouts). All 9 spots of 47 whose EV
/// hung on such sizes by more than 2.4 % of the pot are over one of the two (the same results).
pub const THIN_STAKE_PCT: f64 = 5.0;
pub const THIN_LATER_STAKE_PCT: f64 = 50.0;

impl SizeGuess {
    /// The actions whose share the fit scaled up from noise, and how much of the pot (%) it puts in with them (`pct(i)`: action
    /// i's chips, % of the spot's pot).
    pub fn from_noise(&self, pct: impl Fn(usize) -> f64) -> (Vec<usize>, f64) {
        let thin: Vec<&(usize, f64, f64)> = self.sizes.iter().filter(|x| x.1 < THIN_SHARE && x.2 > x.1).collect();
        (thin.iter().map(|x| x.0).collect(), thin.iter().map(|x| self.reach * x.2 * pct(x.0)).sum())
    }
}

/// The [`SizeGuess`] of a decision fitted to `rows` from the solved `avg` without a size; None with one size or none to choose
/// from, or where the model (`told`) bets no more than the solve does. `range`: the player's hands at the root, by weight.
pub fn size_guess(avg: &[f32], rows: &[f32], reach: &[f32], range: f64, groups: &[u8], told: f64) -> Option<SizeGuess> {
    let bets: Vec<usize> = (0..groups.len()).filter(|&i| groups[i] == 0).collect();
    let n = reach.len();
    let total: f64 = reach.iter().map(|&x| x.max(0.0) as f64).sum();
    if bets.len() < 2 || total <= 0.0 {
        return None;
    }
    let share = |rows: &[f32], i: usize| (0..n).map(|h| reach[h].max(0.0) as f64 * rows[i * n + h].max(0.0) as f64).sum::<f64>() / total;
    let sizes: Vec<(usize, f64, f64)> = bets.iter().map(|&i| (i, share(avg, i), share(rows, i))).collect();
    let solved: f64 = sizes.iter().map(|x| x.1).sum();
    (told > solved).then_some(SizeGuess { solved, reach: total / range, sizes })
}

/// The decision of `player` on the street of `board_len` cards after `line` ((token, cards on the board) each) in words, for a
/// warning: "IP after check", "OOP after check, check on the turn".
fn decision_name(player: usize, line: &[(&str, usize)], board_len: usize) -> String {
    let who = if player == 0 { "OOP" } else { "IP" };
    if line.is_empty() {
        return format!("{who}'s first decision");
    }
    let (mut words, mut street, mut bet) = (Vec::new(), line[0].1, false);
    for &(token, cards) in line {
        let new = cards != street;
        if new {
            (street, bet) = (cards, false);
        }
        let word = match token.strip_prefix('b') {
            Some(to) => format!("{} {to}", if std::mem::replace(&mut bet, true) { "raise to" } else { "bet" }),
            None if bet => "call".into(),
            None => "check".into(),
        };
        words.push(if new { format!("{} {word}", street_name(cards)) } else { word });
    }
    let on = if board_len != street { format!(" on the {}", street_name(board_len)) } else { String::new() };
    format!("{who} after {}{on}", words.join(", "))
}

/// The actions of a path (`r:0:c:b75:c:2c:...`) as [`decision_name`]'s line, and the board's cards at its end.
fn line_of(path: &str, first_street: usize) -> (Vec<(&str, usize)>, usize) {
    let mut cards = first_street;
    let mut line = Vec::new();
    for t in path.split(':').skip(2) {
        // A dealt card is a rank and a suit ("2c"); actions are "c", "f" or "b" and an amount.
        if t.len() == 2 && t.ends_with(['c', 'd', 'h', 's']) {
            cards += 1;
        } else {
            line.push((t, cards));
        }
    }
    (line, cards)
}

/// Rare sizes on a later street, over every runout of one line: what [`Tally::Locked`] keeps of each decision.
#[derive(Clone, Copy, Default)]
struct Later {
    /// The pot (%) the fit puts in with them.
    stake: f32,
    /// How much of the player's play gets there, and how often the range takes those sizes there in the solve and in the fit.
    weight: f32,
    solved: f32,
    fitted: f32,
}

/// The locked rows of one decision: `groups[i]` 0 bet/raise, 1 check/call, 2 fold; `avg` the solved strategy (actions x
/// hands), `t_agg` and `t_fold` the model's shares, `size` the action all bets go on (None: as the solve spread them);
/// `kept`: the hands that never fold (empty: none).
#[allow(clippy::too_many_arguments)]
pub fn fit(avg: &[f32], reach: &[f32], nh: usize, groups: &[u8], t_agg: Option<f64>, t_fold: Option<f64>, size: Option<usize>, kept: &[bool]) -> Vec<f32> {
    let kept = |h: usize| kept.get(h).copied().unwrap_or(false);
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
    let mut fold_share: Vec<f64> = (0..nh).map(|h| if kept(h) { 0.0 } else { phi(h) }).collect();
    if let (Some(f), true) = (t_fold, has_fold) {
        let room: f64 = (0..nh).filter(|&h| !kept(h)).map(|h| w[h] * rest[h]).sum::<f64>();
        let now: f64 = (0..nh).map(|h| w[h] * rest[h] * fold_share[h]).sum::<f64>();
        let want = (f * total).min(room);
        if want <= now {
            let c = if now > 0.0 { want / now } else { 0.0 };
            fold_share.iter_mut().for_each(|x| *x *= c);
        } else {
            let not: f64 = (0..nh).filter(|&h| !kept(h)).map(|h| w[h] * rest[h] * (1.0 - fold_share[h])).sum::<f64>();
            let c = if not > 0.0 { (room - want) / not } else { 0.0 };
            fold_share.iter_mut().enumerate().filter(|(h, _)| !kept(*h)).for_each(|(_, x)| *x = 1.0 - (1.0 - *x) * c);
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

/// Why a number of folds was not reached (every tool's answer that aims at one).
pub const NEVER_FOLDS: &str = "on the river a hand that nothing in the other player's range beats never folds";

/// Locks `profile`'s postflop tendencies onto every decision of player `p` (0 OOP, 1 IP) of `game` (theta's
/// kernel), each node fitted from the solved strategy, except the paths `keep` names (the user's own locks).
/// `aggressor`: who made the last raise before the spot's first street (`first_street`: the board's cards
/// at the root); `streets`: only these. Returns the model's description (`postflop_locks`' `model`).
pub fn lock_model(
    game: &mut Game,
    p: usize,
    profile: &Value,
    aggressor: Option<usize>,
    streets: Option<&[String]>,
    first_street: usize,
    keep: &(dyn Fn(&str) -> bool + Sync),
) -> Result<Value, String> {
    let post = profile["postflop"].clone();
    let stat = |street: &str, name: &str| post.get(street).and_then(|s| s.get(name)).or_else(|| post.get("any").and_then(|s| s.get(name))).and_then(value);
    let root_pot = game.cfg.pot;
    let hands = [game.t.hands[p].clone(), game.t.hands[1 - p].clone()];
    let range: f64 = game.t.weights[p].iter().map(|&x| x.max(0.0) as f64).sum();
    // The fit of one decision, on many threads at once (theta-postflop walks the deals in parallel): it keeps no
    // counters, its tally goes in the note and is counted below in walk order.
    let f = |n: &theta_postflop::solver::model_lock::ModelNode, avg: &[f32], reach: &[f32]| -> (Option<Vec<f32>>, Tally) {
        let street = street_name(n.board_len);
        if streets.is_some_and(|s| !s.iter().any(|x| x == street)) {
            return (None, Tally::Skipped);
        }
        let kind = kind_of(n.player, n.board_len, n.line, first_street, aggressor);
        let (agg_key, fold_key, size_key) = keys_of(kind);
        let t_agg = stat(street, agg_key);
        let t_fold = fold_key.and_then(|k| stat(street, k));
        if t_agg.is_none() && t_fold.is_none() {
            return (None, Tally::Free);
        }
        let nh = reach.len();
        let groups: Vec<u8> = n.tokens.iter().map(|t| if t == "f" { 2 } else if t == "c" { 1 } else { 0 }).collect();
        let size = stat(street, size_key).or_else(|| stat(street, "bet_size_pct")).map(|x| x.0).and_then(|want| {
            (0..groups.len()).filter(|&i| groups[i] == 0).min_by(|&a, &b| {
                // All-in only when it is the nearest size: a size beyond the stack is all-in's own.
                let pa = pct_of(&n.tokens[a], n.player, n.pot, n.invested);
                let pb = pct_of(&n.tokens[b], n.player, n.pot, n.invested);
                (pa - want).abs().total_cmp(&(pb - want).abs())
            })
        });
        let kept = if n.board_len == 5 && groups.contains(&2) {
            theta_postflop::unbeaten::unbeaten(n.board, &hands[0], hands[1].iter().zip(n.other).map(|(&h, &w)| (h, w as f64)))
        } else {
            Vec::new()
        };
        let rows = fit(avg, reach, nh, &groups, t_agg.as_ref().map(|x| x.0), t_fold.as_ref().map(|x| x.0), size, &kept);
        // How far short of the model's folds they leave it.
        let short = match &t_fold {
            Some(t) if (0..nh).any(|h| kept.get(h) == Some(&true) && reach[h] > 0.0) => {
                let fold = groups.iter().position(|&g| g == 2).expect("a fold");
                let total: f64 = reach.iter().map(|&x| x as f64).sum();
                (t.0 - (0..nh).map(|h| reach[h] as f64 * rows[fold * nh + h] as f64).sum::<f64>() / total) as f32
            }
            _ => 0.0,
        };
        // No size told, and sizes the solve hardly took scaled up: said, not guessed over.
        let (mut named, mut later) = (None, Later::default());
        if let (None, Some(t)) = (size, &t_agg) {
            if let Some(g) = size_guess(avg, &rows, reach, range, &groups, t.0) {
                // In % of the spot's pot; the later streets' by the share of the runouts too.
                let max = n.invested[0].max(n.invested[1]);
                let chips = |i: usize| (n.tokens[i][1..].parse::<f64>().unwrap_or(0.0) - max) / root_pot * 100.0;
                let (noise, stake) = g.from_noise(chips);
                let of = |x: f64| (x * 1e4).round() / 1e2;
                if n.board_len == first_street && stake >= THIN_STAKE_PCT {
                    let sizes: Vec<Value> = g.sizes.iter()
                        .map(|&(i, a, b)| json!({"pct_pot": pct_of(&n.tokens[i], n.player, n.pot, n.invested).round(), "solved_pct": of(a), "model_pct": of(b), "from_noise": noise.contains(&i)}))
                        .collect();
                    let line: Vec<(&str, usize)> = n.line.iter().map(|x| (x.1.as_str(), x.2)).collect();
                    named = Some(Box::new(json!({"decision": decision_name(n.player, &line, n.board_len), "action": if kind.starts_with("vs_") { "raises" } else { "bets" },
                                                 "solved_pct": of(g.solved), "told_pct": of(t.0), "reach": (g.reach * 1e3).round() / 1e3, "sizes": sizes, "set": size_key})));
                } else if n.board_len > first_street && !noise.is_empty() {
                    let sum = |f: fn(&(usize, f64, f64)) -> f64| g.sizes.iter().filter(|x| noise.contains(&x.0)).map(f).sum::<f64>();
                    later = Later { stake: (stake * n.runouts) as f32, weight: (g.reach * n.runouts) as f32, solved: sum(|x| x.1) as f32, fitted: sum(|x| x.2) as f32 };
                }
            }
        }
        (Some(rows), Tally::Locked { kind, street, named, later, short })
    };
    let notes = game.lock_player_with(p, keep, &f)?;
    // Sorted: the JSON lists the kinds in one order on every run (a HashMap's order changed from process to process).
    let mut by_kind: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut free = 0usize;
    // The model's numbers used (value, evidence, hands they came from), in the order the walk met them.
    let mut evidence: Map<String, Value> = Map::new();
    let mut met: Vec<(&str, &str)> = Vec::new();
    // Sizes from solver noise: each decision of the first street, each line of the later ones.
    let mut named = Vec::<Value>::new();
    let mut later: BTreeMap<(String, &str), [f64; 4]> = BTreeMap::new();
    let mut paths = notes.locked.iter();
    // Decisions where the folds asked for were out of reach: how many, and the worst (by how much, where, asked).
    let mut short = (0usize, 0f32, String::new(), 0f64);
    for note in notes.notes {
        match note {
            Tally::Skipped => {}
            Tally::Free => free += 1,
            Tally::Locked { kind, street, named: at, later: x, short: s } => {
                named.extend(at.map(|at| *at));
                let path = paths.next().expect("one path a locked decision");
                if s > 0.005 {
                    short.0 += 1;
                    if s > short.1 {
                        short.1 = s;
                        short.2 = path.clone();
                        short.3 = keys_of(kind).1.and_then(|k| stat(street, k)).map_or(0.0, |x| x.0);
                    }
                }
                if x.stake > 0.0 {
                    // One entry a line, over its runouts.
                    let (line, cards) = line_of(path, first_street);
                    let set = keys_of(kind).2;
                    let e = later.entry((decision_name(p, &line, cards), set)).or_insert([0.0f64; 4]);
                    for (e, x) in e.iter_mut().zip([x.stake, x.weight, x.solved * x.weight, x.fitted * x.weight]) {
                        *e += x as f64;
                    }
                }
                if !met.contains(&(street, kind)) {
                    met.push((street, kind));
                    let (agg_key, fold_key, _) = keys_of(kind);
                    for k in [Some(agg_key), fold_key].into_iter().flatten() {
                        if let Some((v, e, n)) = stat(street, k) {
                            evidence.entry(format!("{street}.{k}")).or_insert(json!({"value": v, "evidence": e, "n": n}));
                        }
                    }
                }
                let label = match kind {
                    "vs_bet" => "facing a bet",
                    "vs_raise" => "facing a raise",
                    k => k,
                };
                *by_kind.entry(label).or_default() += 1;
            }
        }
    }
    let who = if p == 0 { "OOP" } else { "IP" };
    let mut info = json!({"player": who, "player_index": p, "model": profile["name"], "kind": profile["kind"], "decisions": notes.locked.len(), "free": free,
                      "aggressor": aggressor.map(|a| if a == 0 { "OOP" } else { "IP" }), "by_kind": by_kind, "evidence": evidence});
    let stake: f64 = later.values().map(|x| x[0]).sum();
    if !named.is_empty() || stake >= THIN_LATER_STAKE_PCT {
        let mut noise = json!({"decisions": named});
        // The line that puts the most in with such sizes stands for the rest.
        let most = later.into_iter().max_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        if let Some(((decision, set), [_, weight, solved, fitted])) = most.filter(|_| stake >= THIN_LATER_STAKE_PCT) {
            let of = |x: f64| (x / weight * 1e4).round() / 1e2;
            noise["later_streets"] = json!({"pct_pot_in": stake.round(), "most_at": decision, "solved_pct": of(solved), "model_pct": of(fitted), "set": set});
        }
        info["size_warning"] = json!(size_warning(&noise));
        info["sizes_from_noise"] = noise;
    }
    if short.0 > 0 {
        let of = |x: f64| (x * 1e4).round() / 1e4;
        info["never_folds"] = json!({"decisions": short.0, "at": short.2, "asked": of(short.3), "reached": of(short.3 - short.1 as f64), "why": NEVER_FOLDS});
    }
    Ok(info)
}

/// The warning of `sizes_from_noise` (`lock_model`): where the fit scaled sizes up from solver noise, how little the solve took
/// them there, and what to give the model.
pub fn size_warning(noise: &Value) -> String {
    let x = |v: &Value| v.as_f64().unwrap_or(0.0);
    let mut set: Vec<&str> = Vec::new();
    let mut said: Vec<String> = Vec::new();
    for d in noise["decisions"].as_array().into_iter().flatten() {
        let sizes: Vec<String> = d["sizes"].as_array().into_iter().flatten().filter(|s| s["from_noise"] == true)
            .map(|s| format!("{}% of the pot {}% of the time in the solve, {}% as the model", x(&s["pct_pot"]), x(&s["solved_pct"]), x(&s["model_pct"]))).collect();
        said.push(format!("{} {} {}% of the time in the solve and {}% as the model, which has no size: {}, scaled up from solver noise", d["decision"].as_str().unwrap_or(""),
                          d["action"].as_str().unwrap_or(""), x(&d["solved_pct"]), x(&d["told_pct"]), sizes.join("; ")));
        set.extend(d["set"].as_str());
    }
    let later = &noise["later_streets"];
    if later.is_object() {
        said.push(format!("On later streets sizes taken under {}% of the time in the solve are scaled up from solver noise and put {}% of the pot in, most of it {} ({}% of the time in the solve, {}% as the model)",
                          THIN_SHARE * 100.0, x(&later["pct_pot_in"]), later["most_at"].as_str().unwrap_or(""), x(&later["solved_pct"]), x(&later["model_pct"])));
        set.extend(later["set"].as_str());
    }
    set.sort_unstable();
    set.dedup();
    format!("{}. The EVs depend on it: give the model a {}", said.join(". "), set.join(" and a "))
}

/// What the fit did at one decision (`lock_model`'s note): outside the streets asked for, no number for it (left
/// free), or locked. One is kept for every decision until the walk ends: small (no text; the memory plan counts it,
/// theta-postflop `estimate::model_lock_bytes`).
enum Tally {
    Skipped,
    Free,
    /// Sizes from solver noise ([`SizeGuess::from_noise`]): `named` on the spot's first street, `later` after it.
    Locked { kind: &'static str, street: &'static str, named: Option<Box<Value>>, later: Later,
             /// By how much of the range the hands that never fold keep it under the model's folds.
             short: f32 },
}

/// The profile's keys for a kind of decision: how often the player bets or raises, folds, and how big.
fn keys_of(kind: &'static str) -> (&'static str, Option<&'static str>, &'static str) {
    match kind {
        "vs_bet" => ("raise_vs_bet", Some("fold_to_bet"), "raise_size_pct"),
        "vs_raise" => ("reraise", Some("fold_to_raise"), "raise_size_pct"),
        k => (k, None, "bet_size_pct"),
    }
}

/// Removes the model's locks of player `p` (the paths `keep` names stay); how many decisions were unlocked.
pub fn unlock_model(game: &mut Game, p: usize, keep: &dyn Fn(&str) -> bool) -> usize {
    game.unlock_player(p, keep)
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
    fn decisions_in_words() {
        let at = |path: &str, first: usize, player: usize| {
            let (line, cards) = line_of(path, first);
            decision_name(player, &line, cards)
        };
        assert_eq!(at("r:0", 3, 0), "OOP's first decision");
        assert_eq!(at("r:0:c", 3, 1), "IP after check");
        assert_eq!(at("r:0:c:b75", 3, 0), "OOP after check, bet 75");
        assert_eq!(at("r:0:c:c:2c", 3, 0), "OOP after check, check on the turn");
        assert_eq!(at("r:0:b33:b99:c:Th:c", 3, 1), "IP after bet 33, raise to 99, call, turn check");
        assert_eq!(at("r:0:c:c:2c:c:b10:c:As", 3, 0), "OOP after check, check, turn check, bet 10, call on the river");
    }

    /// The share the fit started from and the sizes it gave: only where there is a choice of sizes and the model bets more.
    #[test]
    fn size_guesses() {
        // Two hands, check / bet 33 / bet 75: the first bets 1 % on the big size, the second never.
        let avg = vec![0.99, 1.0, /* b33 */ 0.0, 0.0, /* b75 */ 0.01, 0.0];
        let (reach, groups) = ([1.0, 1.0], [1, 0, 0]);
        let rows = fit(&avg, &reach, 2, &groups, Some(0.5), None, None, &[]);
        let g = size_guess(&avg, &rows, &reach, 4.0, &groups, 0.5).unwrap();
        assert!((g.solved - 0.005).abs() < 1e-6 && g.reach == 0.5, "{g:?}");
        // The hand that never bets goes on the first size, the other stays on its own.
        assert!(g.sizes[0].0 == 1 && (g.sizes[0].2 - 0.2487).abs() < 1e-3 && (g.sizes[1].2 - 0.2513).abs() < 1e-3, "{g:?}");
        let (noise, stake) = g.from_noise(|i| [0.0, 33.0, 75.0][i]);
        assert!(noise == [1, 2] && (stake - 0.5 * (0.2487 * 33.0 + 0.2513 * 75.0)).abs() < 0.1, "{noise:?} {stake}");
        // A size taken often enough is not noise, whatever the other one is.
        let often = SizeGuess { solved: 0.13, reach: 1.0, sizes: vec![(1, 0.1299, 0.55), (2, 0.0001, 0.05)] };
        let (noise, stake) = often.from_noise(|i| [0.0, 75.0, 1091.0][i]);
        assert!(noise == [2] && (stake - 54.55).abs() < 1e-9);
        assert_eq!(size_guess(&avg, &rows, &reach, 4.0, &groups, 0.001), None, "the solve bets more");
        assert_eq!(size_guess(&avg[..4], &rows[..4], &reach, 4.0, &groups[..2], 0.5), None, "one size");
        assert_eq!(size_guess(&avg, &rows, &[0.0; 2], 4.0, &groups, 0.5), None, "never there");
    }

    #[test]
    fn fit_hits_the_numbers() {
        // Three hands, check / bet 33 / bet 75.
        let nh = 3;
        let avg = vec![0.5, 0.9, 0.2, /* b33 */ 0.3, 0.1, 0.0, /* b75 */ 0.2, 0.0, 0.8];
        let reach = vec![1.0, 2.0, 1.0];
        let out = fit(&avg, &reach, nh, &[1, 0, 0], Some(0.7), None, Some(2), &[]);
        let bet: f64 = (0..nh).map(|h| reach[h] as f64 * (out[nh + h] + out[2 * nh + h]) as f64).sum::<f64>() / 4.0;
        assert!((bet - 0.7).abs() < 1e-5, "{bet}");
        assert!((0..nh).all(|h| out[nh + h] == 0.0), "all on the nearest size");
        // Facing a bet: fold / call / raise.
        let avg = vec![0.6, 0.1, 0.3, 0.3, 0.8, 0.3, 0.1, 0.1, 0.4];
        let out = fit(&avg, &reach, nh, &[2, 1, 0], Some(0.05), Some(0.6), None, &[]);
        let share = |i: usize| (0..nh).map(|h| reach[h] as f64 * out[i * nh + h] as f64).sum::<f64>() / 4.0;
        assert!((share(2) - 0.05).abs() < 1e-5 && (share(0) - 0.6).abs() < 1e-5, "{} {}", share(0), share(2));
        for h in 0..nh {
            assert!(((0..3).map(|i| out[i * nh + h]).sum::<f32>() - 1.0).abs() < 1e-5);
        }
    }
}
