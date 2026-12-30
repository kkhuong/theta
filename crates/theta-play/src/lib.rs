//! theta-play: Play vs theta, a human plays heads-up no-limit hold'em against theta (docs/reference/play.md).
//! A service crate (layer 3, docs/ARCHITECTURE.md; refactor phase 4 moved it out of theta-api): the rules,
//! sessions, the bot (blueprint, safe re-solving), tournaments and hand grading. It depends on the engines
//! and theta-runtime only, never on theta-api, so a website can use it alone; theta-api's operations
//! `play_*` name it, give the schemas and wrap its results.
//!
//! [`play_new`], [`play_act`], [`play_state`], [`play_review`], [`play_end`], [`play_structures`] take the operations'
//! arguments as JSON and return the JSON and text views ([`Output`]). A session is a
//! JSON blob: kept in `<play dir>/sessions/<id>.json` (`session` names it) or passed whole as
//! `state` (a stateless server: the result then carries the new `state`). theta's preflop
//! comes from a solved blueprint (`preflop.rs`); after the flop it re-solves each street
//! (`flop.rs` depth-limited, `exact.rs` turn and river) with ranges updated along the line.
//!
//! For study and sparring only: no site connectors, no live-play assistance.

pub mod exact;
pub mod flop;
pub mod hh;
pub mod preflop;
/// Hand grading (theta-preflop `grade`, shared with theta-study's My Hands).
pub use theta_preflop::grade as review;
pub mod rules;
pub mod session;
pub mod solve;
pub mod tournament;
pub mod tree;

use rules::Move;
use serde_json::{json, Value};
use session::{Session, Settings, HUMAN, THETA};
use theta_runtime::gains::Rule;
use std::sync::{Arc, Mutex, OnceLock};
use theta_runtime::registry::{self, Limits, Registry};

/// What a Play call returns: the JSON for programs and a rendering for people.
#[derive(Debug, Clone)]
pub struct Output {
    pub json: Value,
    pub text: String,
}

fn sessions_dir() -> Result<std::path::PathBuf, String> {
    preflop::dir()
        .map(|d| d.join("sessions"))
        .ok_or_else(|| "no directory for sessions (set THETA_PLAY_DIR)".into())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn load(id: &str) -> Result<Session, String> {
    if !valid_id(id) {
        return Err("invalid session id".into());
    }
    let f = sessions_dir()?.join(format!("{id}.json"));
    let b = std::fs::read(&f).map_err(|_| theta_runtime::fault::said::match_gone().text(format!("no session \"{id}\"")))?;
    serde_json::from_slice(&b).map_err(|e| format!("session \"{id}\" cannot be read: {e}"))
}

fn save(s: &Session) -> Result<(), String> {
    let d = sessions_dir()?;
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let f = d.join(format!("{}.json", s.id));
    theta_runtime::files::write_whole(&f, serde_json::to_vec(s).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

type Locks = Registry<String, Arc<Mutex<()>>>;

/// The per-session locks (the resource manager's registry `play.locks`): one per session id, so that two
/// requests on a session do not interleave. A lock nobody holds expires after `THETA_PLAY_LOCK_IDLE_S`
/// seconds (default 600) without use; one that is held never does (it is shared with a request).
fn locks() -> &'static Locks {
    static R: OnceLock<&'static Locks> = OnceLock::new();
    R.get_or_init(|| {
        let idle = std::time::Duration::from_secs(registry::setting(&theta_runtime::environment::PLAY_LOCK_IDLE_S, 600));
        Registry::new(
            "play.locks",
            Limits {
                idle: Some(idle),
                ..Default::default()
            },
        )
        .in_use(|l| Arc::strong_count(l) > 1)
        .global()
    })
}

/// One lock per session id: two requests on a session do not interleave.
fn lock_for(id: &str) -> Arc<Mutex<()>> {
    locks().get_or_insert_with(id.to_string(), || (Arc::default(), 0))
}

/// Run `f` on the session named by `session` or given as `state`, and store the result.
fn with_session(
    args: &Value,
    f: impl FnOnce(&mut Session) -> Result<(), String>,
) -> Result<(Session, bool), String> {
    if let Some(state) = args.get("state").filter(|v| !v.is_null()) {
        let mut s: Session =
            serde_json::from_value(state.clone()).map_err(|e| format!("invalid state: {e}"))?;
        let l = lock_for(&s.id);
        let _g = l.lock().unwrap();
        f(&mut s)?;
        return Ok((s, true));
    }
    let id = args.get("session").and_then(Value::as_str).ok_or("invalid arguments: missing field `session` (a session id from play_new; or `state`, the whole session)")?;
    let l = lock_for(id);
    let _g = l.lock().unwrap();
    let mut s = load(id)?;
    f(&mut s)?;
    save(&s)?;
    Ok((s, false))
}

fn parse_move(s: &Session, args: &Value) -> Result<Move, String> {
    let h = s.current.as_ref().ok_or("no hand in progress")?;
    let l = h
        .table
        .legal()
        .ok_or("the hand is over: deal the next one")?;
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .ok_or("action is required")?
        .to_ascii_lowercase();
    let to = match (
        args.get("to").and_then(Value::as_f64),
        args.get("to_bb").and_then(Value::as_f64),
    ) {
        (Some(c), _) => Some(c.round() as i64),
        (None, Some(b)) => Some((b * h.table.structure.big_blind as f64).round() as i64),
        _ => None,
    };
    Ok(match action.as_str() {
        "fold" | "f" => Move::Fold,
        "check" | "x" => Move::Check,
        "call" | "c" => Move::Call,
        "allin" | "all-in" | "a" => Move::RaiseTo(l.raise.ok_or("you cannot raise here")?.1),
        "bet" | "raise" | "b" | "r" => Move::RaiseTo(
            to.ok_or("bet and raise need to (chips) or to_bb: the total for the street")?,
        ),
        _ => {
            return Err(format!(
                "unknown action \"{action}\": fold, check, call, bet, raise, allin or deal"
            ))
        }
    })
}

// ---------------------------------------------------------------- views

fn cards(c: &[u8]) -> Vec<String> {
    c.iter()
        .map(|&x| theta_postflop::cards::card_str(x))
        .collect()
}

/// Bet / raise presets for the human: fractions of the pot (bets) or of the pot after calling.
fn presets(t: &rules::Table) -> Vec<Value> {
    let Some(l) = t.legal() else { return vec![] };
    let Some((lo, hi)) = l.raise else {
        return vec![];
    };
    let pot = t.pot() as f64;
    let facing = (t.max_bet() - t.street_bet[l.seat]) as f64;
    let mut out: Vec<(String, i64)> = vec![];
    let big = t.structure.big_blind;
    let bb = |x: i64| x as f64 / big as f64;
    if t.street == 0 {
        let max = t.max_bet();
        if max <= big {
            out.push(("2x".into(), 2 * big));
            out.push(("2.5x".into(), 5 * big / 2));
            out.push(("3x".into(), 3 * big));
        } else {
            out.push(("2.5x".into(), max * 5 / 2));
            out.push(("3x".into(), max * 3));
        }
    } else if t.max_bet() == 0 {
        for (name, f) in [("33%", 0.33), ("50%", 0.5), ("75%", 0.75), ("Pot", 1.0)] {
            out.push((name.into(), (pot * f).round() as i64));
        }
    } else {
        for (name, f) in [("Min", 0.0), ("Pot", 1.0)] {
            let to = if f == 0.0 {
                lo
            } else {
                t.max_bet() + ((pot + facing) * f).round() as i64
            };
            out.push((name.into(), to));
        }
    }
    let mut seen = vec![];
    let mut v = vec![];
    for (name, to) in out {
        let to = to.clamp(lo, hi);
        if to < hi && !seen.contains(&to) {
            seen.push(to);
            v.push(json!({"label": name, "to": to, "to_bb": bb(to)}));
        }
    }
    v.push(json!({"label": "All-in", "to": hi, "to_bb": bb(hi)}));
    v
}

fn hand_view(s: &Session, h: &session::Hand) -> Value {
    let t = &h.table;
    let big = t.structure.big_blind as f64;
    let bb = |x: i64| x as f64 / big;
    let streets = ["preflop", "flop", "turn", "river"];
    let who = |p: usize| if p == HUMAN { "you" } else { "theta" };
    let legal = if h.finished {
        Value::Null
    } else {
        t.legal().filter(|l| l.seat == HUMAN).map_or(Value::Null, |l| {
            json!({
                "fold": l.fold, "check": l.check,
                "call": l.call, "call_bb": l.call.map(bb),
                "raise": l.raise.map(|(a, b)| json!({"min": a, "max": b, "min_bb": bb(a), "max_bb": bb(b), "is_bet": l.is_bet})),
                "presets": presets(t),
            })
        })
    };
    let show_theta = h.finished && t.showdown;
    let log: Vec<Value> = t
        .log
        .iter()
        .map(|a| json!({"who": who(a.seat), "street": streets[a.street], "kind": a.kind, "amount_bb": bb(a.amount), "to_bb": bb(a.to), "allin": a.allin}))
        .collect();
    let thinking: Vec<Value> = h
        .bot
        .iter()
        .map(|b| json!({"street": streets[b.street], "action": b.chosen, "ms": b.ms}))
        .collect();
    json!({
        "number": h.number,
        "button": who(t.button),
        "street": streets[t.street],
        "board": cards(t.board()),
        "your_cards": cards(&t.hole[HUMAN]),
        "theta_cards": if show_theta { json!(cards(&t.hole[THETA])) } else { Value::Null },
        "pot_bb": bb(t.pot()),
        "start_pot_bb": bb(t.dead + t.log.iter().filter(|a| matches!(a.kind, rules::Kind::SmallBlind | rules::Kind::BigBlind)).map(|a| a.amount).sum::<i64>()),
        "ante": if s.tournament.is_some() { format!("level {}: {}", h.level + 1, session::level_text(&t.structure)) } else { s.settings.ante_text() },
        "stacks_bb": {"you": bb(t.stacks[HUMAN]), "theta": bb(t.stacks[THETA])},
        "bets_bb": {"you": bb(t.street_bet[HUMAN]), "theta": bb(t.street_bet[THETA])},
        "to_act": t.to_act.map(who),
        "legal": legal,
        "log": log,
        "theta_decisions": thinking,
        "finished": h.finished,
        "result": h.result.as_ref().map(|r| json!({"net_bb": r.net_bb, "allin_ev_bb": r.allin_ev_bb, "allin_equity": r.allin_equity, "showdown": r.showdown})),
        "settings_structure": s.structure(),
        "big_blind": t.structure.big_blind,
        "blinds": session::blinds_text(t.structure.small_blind, t.structure.big_blind, t.structure.ante, t.structure.ante_type),
    })
}

fn mean_ci(x: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    if n == 0.0 {
        return (0.0, 0.0);
    }
    let m = x.iter().sum::<f64>() / n;
    if n < 2.0 {
        return (m, f64::NAN);
    }
    let var = x.iter().map(|v| (v - m) * (v - m)).sum::<f64>() / (n - 1.0);
    (m, 1.96 * (var / n).sqrt())
}

fn percentile(v: &mut [u64], p: f64) -> u64 {
    if v.is_empty() {
        return 0;
    }
    v.sort_unstable();
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// Session totals: results with 95% intervals, luck-adjusted results, the human's EV loss and
/// biggest mistakes, theta's thinking times.
pub fn stats(s: &Session) -> Value {
    let done: Vec<&session::Hand> = s
        .hands
        .iter()
        .chain(s.current.iter())
        .filter(|h| h.finished)
        .collect();
    let net: Vec<f64> = done
        .iter()
        .filter_map(|h| h.result.as_ref().map(|r| r.net_bb))
        .collect();
    let aiev: Vec<f64> = done
        .iter()
        .filter_map(|h| h.result.as_ref().map(|r| r.allin_ev_bb))
        .collect();
    let (m, ci) = mean_ci(&net);
    let (ma, cia) = mean_ci(&aiev);
    let all: Vec<&session::Hand> = s.hands.iter().chain(s.current.iter()).collect();
    let decisions: Vec<&session::Decision> = all.iter().flat_map(|h| h.human.iter()).collect();
    let loss: f64 = decisions.iter().map(|d| d.counted_loss_bb).sum();
    // `+ 0.0`: a sum of nothing (or of -0.0 terms) is -0.0, which JSON would show as "-0.0".
    let loss_chips: f64 = all
        .iter()
        .map(|h| h.human.iter().map(|d| d.counted_loss_bb).sum::<f64>() * h.big_blind() as f64)
        .sum::<f64>()
        + 0.0;
    let mut worst: Vec<&&session::Decision> = decisions
        .iter()
        .filter(|d| d.counted_loss_bb > 0.0)
        .collect();
    worst.sort_by(|a, b| b.counted_loss_bb.total_cmp(&a.counted_loss_bb));
    // theta's thinking: per street, every re-solve (the time a decision waits when a solve is
    // needed) and every answer to a move of the human (re-solves, theta's own moves, dealing).
    let mut lat = json!({});
    for (i, name) in ["preflop", "flop", "turn", "river"].iter().enumerate() {
        let mut v: Vec<u64> = all
            .iter()
            .flat_map(|h| h.solve_ms.iter())
            .filter(|x| x.0 == i)
            .map(|x| x.1)
            .collect();
        let mut w: Vec<u64> = all
            .iter()
            .flat_map(|h| h.wait_ms.iter())
            .filter(|x| x.0 == i)
            .map(|x| x.1)
            .collect();
        let mut it: Vec<u64> = all
            .iter()
            .flat_map(|h| h.solve_ms.iter())
            .filter(|x| x.0 == i)
            .map(|x| x.2 as u64)
            .collect();
        let mut ex: Vec<u64> = all
            .iter()
            .flat_map(|h| h.solve_ms.iter())
            .filter(|x| x.0 == i)
            .map(|x| (x.3 * 100.0) as u64)
            .collect();
        let (n, m) = (v.len(), w.len());
        lat[*name] = json!({"solves": n, "median_ms": percentile(&mut v, 0.5), "p95_ms": percentile(&mut v, 0.95),
            "median_iterations": percentile(&mut it, 0.5), "median_exploitability_pct": percentile(&mut ex, 0.5) as f64 / 100.0,
            "answers": m, "answer_median_ms": percentile(&mut w, 0.5), "answer_p95_ms": percentile(&mut w, 0.95)});
    }
    let hands = net.len();
    json!({
        "hands": hands,
        "net_bb": net.iter().sum::<f64>(),
        // Chips are summed hand by hand: a tournament's big blind changes, so chips are not net_bb x one big blind.
        "net_chips": done.iter().map(|h| h.table.net[HUMAN]).sum::<i64>(),
        "bb_per_100": m * 100.0,
        "bb_per_100_ci95": ci * 100.0,
        "allin_ev_bb": aiev.iter().sum::<f64>(),
        "allin_ev_bb_per_100": ma * 100.0,
        "allin_ev_bb_per_100_ci95": cia * 100.0,
        "decisions": decisions.len(),
        // Reviewed against a solve whose first decisions had not settled (theta_postflop::settle): not graded.
        "unsettled_decisions": decisions.iter().filter(|d| !d.settled).count(),
        "ev_loss_bb": loss,
        "ev_loss_chips": loss_chips,
        "ev_loss_bb_per_100": if hands > 0 { loss / hands as f64 * 100.0 } else { 0.0 },
        "biggest_mistakes": worst.iter().take(5).map(|d| json!({
            "hand": d.hand, "street": d.street, "combo": d.combo, "line": d.line,
            "chosen": d.chosen_label, "best": d.actions[d.best].action, "loss_bb": d.counted_loss_bb})).collect::<Vec<_>>(),
        "theta_thinking": lat,
        "tournament": tournament_stats(s),
        "note": "results are for the human: positive = the human won. All-in EV replaces the cards that came after an all-in with the human's equity.",
    })
}

/// A tournament's state for the table: level, blinds, ante, what is left of the level, stacks.
fn tournament_view(s: &Session) -> Value {
    let Some(m) = &s.tournament else {
        return Value::Null;
    };
    let mut m = m.clone();
    if !m.paused && m.winner.is_none() {
        m.tick(s.now_ms());
    }
    // The level the next hand will be played at.
    let mut next = m.clone();
    next.advance();
    let l = m.structure.level(next.level);
    let (hands, ms) = next.to_next();
    let cur_bb = s
        .current
        .as_ref()
        .map_or(l.bb, |h| h.table.structure.big_blind) as f64;
    json!({
        "name": m.structure.name,
        "level": next.level + 1,
        "levels": m.structure.levels.len(),
        "sb": l.sb, "bb": l.bb, "ante": l.ante, "ante_type": l.ante_type,
        "level_text": session::level_text(&rules::Structure { stack: 0, small_blind: l.sb, big_blind: l.bb, ante: l.ante, ante_type: l.ante_type }),
        "blinds": session::blinds_text(l.sb, l.bb, l.ante, l.ante_type),
        "next_blinds": (next.level + 1 < m.structure.levels.len()).then(|| {
            let n = m.structure.level(next.level + 1);
            session::blinds_text(n.sb, n.bb, n.ante, n.ante_type)
        }),
        "level_length_ms": if m.structure.level_hands.is_none() { m.structure.level_minutes.map(|x| (x * 60_000.0).round() as u64) } else { None },
        "hands_to_next_level": hands,
        "ms_to_next_level": ms,
        "level_hands": m.structure.level_hands,
        "level_minutes": m.structure.level_minutes,
        "count_thinking": m.structure.count_thinking,
        "starting_stack": m.structure.starting_stack,
        "stacks": {"you": m.stacks[HUMAN], "theta": m.stacks[THETA]},
        "stacks_bb": {"you": m.stacks[HUMAN] as f64 / cur_bb, "theta": m.stacks[THETA] as f64 / cur_bb},
        "paused": m.paused,
        "over": m.winner.is_some(),
        "winner": m.winner.map(|w| if w == HUMAN { "you" } else { "theta" }),
    })
}

/// Tournament results by level and by effective stack, with all-in adjusted results.
fn tournament_stats(s: &Session) -> Value {
    if s.tournament.is_none() {
        return Value::Null;
    }
    let done: Vec<&session::Hand> = s
        .hands
        .iter()
        .chain(s.current.iter())
        .filter(|h| h.finished && h.result.is_some())
        .collect();
    let row = |hs: &[&&session::Hand]| {
        let net_chips: i64 = hs.iter().map(|h| h.table.net[HUMAN]).sum();
        json!({
            "hands": hs.len(),
            "net_chips": net_chips,
            "net_bb": hs.iter().map(|h| h.result.as_ref().unwrap().net_bb).sum::<f64>(),
            "allin_ev_bb": hs.iter().map(|h| h.result.as_ref().unwrap().allin_ev_bb).sum::<f64>(),
            "ev_loss_bb": hs.iter().flat_map(|h| h.human.iter()).map(|d| d.counted_loss_bb).sum::<f64>(),
        })
    };
    let mut levels = vec![];
    let max_level = done.iter().map(|h| h.level).max().unwrap_or(0);
    for l in 0..=max_level {
        let hs: Vec<&&session::Hand> = done.iter().filter(|h| h.level == l).collect();
        if hs.is_empty() {
            continue;
        }
        let t = &hs[0].table.structure;
        let mut r = row(&hs);
        r["level"] = json!(l + 1);
        r["blinds"] = json!(session::level_text(t));
        r["level_blinds"] = json!(session::blinds_text(
            t.small_blind,
            t.big_blind,
            t.ante,
            t.ante_type
        ));
        levels.push(r);
    }
    let mut depths = vec![];
    for (lo, hi, name) in [
        (0.0, 10.0, "under 10bb"),
        (10.0, 20.0, "10-20bb"),
        (20.0, 40.0, "20-40bb"),
        (40.0, f64::INFINITY, "40bb and more"),
    ] {
        let hs: Vec<&&session::Hand> = done
            .iter()
            .filter(|h| h.eff_bb >= lo && h.eff_bb < hi)
            .collect();
        if hs.is_empty() {
            continue;
        }
        let mut r = row(&hs);
        r["depth"] = json!(name);
        depths.push(r);
    }
    json!({"by_level": levels, "by_depth": depths})
}

/// The settings as given, plus the ante actually played. ante_bb / ante_type are custom-only inputs, so a
/// preset ("online", "live") would otherwise echo them as 0 / "none" and read as "no ante".
fn settings_view(st: &session::Settings) -> Value {
    let mut v = json!(st);
    let (a, t, top) = st.ante_rule();
    v["ante_played"] = json!({"ante_bb": a as f64 / session::BB as f64, "ante_type": t, "on_top": top, "text": st.ante_text()});
    v
}

fn view(s: &Session, stateless: bool) -> Value {
    let mut v = json!({
        "session": s.id,
        "seed": s.seed,
        "settings": settings_view(&s.settings),
        "hand": s.current.as_ref().map(|h| hand_view(s, h)),
        "stats": stats(s),
        "ended": s.ended,
        "tournament": tournament_view(s),
    });
    if stateless {
        v["state"] = serde_json::to_value(s).unwrap();
    }
    v
}

/// The table as text for the terminal (`theta play`).
pub fn text(v: &Value) -> String {
    let Some(h) = v.get("hand").filter(|h| !h.is_null()) else {
        return format!("session {}", v["session"].as_str().unwrap_or(""));
    };
    let j = |x: &Value| {
        x.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default()
    };
    let mut o = String::new();
    o.push_str(&format!(
        "Hand {} ({} on the button), {}  pot {}bb\n",
        h["number"],
        h["button"].as_str().unwrap_or(""),
        h["street"].as_str().unwrap_or(""),
        h["pot_bb"]
    ));
    if let Some(t) = v.get("tournament").filter(|t| !t.is_null()) {
        let next = match (
            t["hands_to_next_level"].as_u64(),
            t["ms_to_next_level"].as_u64(),
        ) {
            (Some(n), _) => format!("next level in {n} hands"),
            (None, Some(ms)) => format!("next level in {}:{:02}", ms / 60_000, ms / 1000 % 60),
            _ => "last level".into(),
        };
        o.push_str(&format!(
            "{} · level {}/{}: {} · {next} · stacks you {} ({:.1}bb), theta {} ({:.1}bb){}{}\n",
            t["name"].as_str().unwrap_or(""),
            t["level"],
            t["levels"],
            t["level_text"].as_str().unwrap_or(""),
            t["stacks"]["you"],
            t["stacks_bb"]["you"].as_f64().unwrap_or(0.0),
            t["stacks"]["theta"],
            t["stacks_bb"]["theta"].as_f64().unwrap_or(0.0),
            if t["paused"].as_bool() == Some(true) {
                " · PAUSED (u to resume)"
            } else {
                ""
            },
            t["winner"].as_str().map_or(String::new(), |w| format!(
                " · MATCH OVER: {} won",
                if w == "you" { "you" } else { "theta" }
            )),
        ));
    }
    o.push_str(&format!(
        "Starting pot {}bb ({})\n",
        h["start_pot_bb"],
        h["ante"].as_str().unwrap_or("")
    ));
    o.push_str(&format!(
        "Board: {}\n",
        if j(&h["board"]).is_empty() {
            "-".into()
        } else {
            j(&h["board"])
        }
    ));
    o.push_str(&format!(
        "You: {}  stack {}bb  in {}bb   theta: {}  stack {}bb  in {}bb\n",
        j(&h["your_cards"]),
        h["stacks_bb"]["you"],
        h["bets_bb"]["you"],
        if h["theta_cards"].is_null() {
            "?? ??".into()
        } else {
            j(&h["theta_cards"])
        },
        h["stacks_bb"]["theta"],
        h["bets_bb"]["theta"]
    ));
    for d in h["theta_decisions"].as_array().into_iter().flatten() {
        let _ = d;
    }
    if let Some(r) = h.get("result").filter(|r| !r.is_null()) {
        o.push_str(&format!(
            "Hand over: you {:+.2}bb (all-in EV {:+.2}bb)\n",
            r["net_bb"].as_f64().unwrap_or(0.0),
            r["allin_ev_bb"].as_f64().unwrap_or(0.0)
        ));
    } else if let Some(l) = h.get("legal").filter(|l| !l.is_null()) {
        let mut opts = vec![];
        if l["fold"].as_bool() == Some(true) {
            opts.push("f(old)".to_string());
        }
        if l["check"].as_bool() == Some(true) {
            opts.push("x (check)".to_string());
        }
        if let Some(c) = l["call_bb"].as_f64() {
            opts.push(format!("c (call {c}bb)"));
        }
        if let Some(r) = l.get("raise").filter(|r| !r.is_null()) {
            opts.push(format!(
                "b <bb> ({} {}-{}bb)",
                if r["is_bet"].as_bool() == Some(true) {
                    "bet"
                } else {
                    "raise to"
                },
                r["min_bb"],
                r["max_bb"]
            ));
            opts.push("a (all-in)".into());
        }
        o.push_str(&format!("Your move: {}\n", opts.join(", ")));
    }
    let st = &v["stats"];
    o.push_str(&format!(
        "Session: {} hands, you {:+.1} bb/100 (+-{:.1}), all-in EV {:+.1} bb/100, your EV loss {:.2}bb\n",
        st["hands"], st["bb_per_100"].as_f64().unwrap_or(0.0), st["bb_per_100_ci95"].as_f64().unwrap_or(0.0),
        st["allin_ev_bb_per_100"].as_f64().unwrap_or(0.0), st["ev_loss_bb"].as_f64().unwrap_or(0.0)
    ));
    o
}

// ---------------------------------------------------------------- operations

pub fn play_new(args: &Value) -> Result<Output, String> {
    let mut a = args.as_object().cloned().unwrap_or_default();
    // A game is asked for explicitly: a stack (a cash-style session) or a tournament.
    if !a.contains_key("stack_bb") && !a.contains_key("tournament") {
        return Err("invalid arguments: missing field `stack_bb` (big blinds, 10 to 200; or `tournament` for a match)".into());
    }
    // Its ante is asked for too, never assumed.
    let given = |k: &str| a.get(k).is_some_and(|v| !v.is_null());
    if !given("tournament") {
        if !given("ante") {
            return Err("ante is not given: say none, online, live or custom (with ante_bb and ante_type)".into());
        }
        if a["ante"] == "custom" && !given("ante_bb") {
            return Err("ante_bb is not given: a custom ante needs its size in big blinds (0 for none)".into());
        }
    }
    let seed = a
        .remove("seed")
        .and_then(|v| v.as_u64())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64)
        });
    let stateless = a
        .remove("stateless")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    a.remove("threads");
    a.entry(Rule::KEY).or_insert_with(|| json!(Rule::default()));
    let settings: Settings =
        serde_json::from_value(Value::Object(a)).map_err(|e| format!("invalid arguments: {e}"))?;
    let mut s = Session::new(settings, seed)?;
    s.deal()?;
    if !stateless {
        save(&s)?;
    }
    let v = view(&s, stateless);
    Ok(Output {
        text: text(&v),
        json: v,
    })
}

/// The human's move by a test policy.
pub fn auto_move(s: &mut Session, policy: &str) -> Result<Move, String> {
    let h = s.current.as_ref().ok_or("no hand")?;
    let t = h.table.clone();
    let l = t.legal().ok_or("hand over")?;
    match policy {
        "call" => Ok(if l.check { Move::Check } else { Move::Call }),
        "raise_pot" => Ok(match l.raise {
            Some((lo, hi)) => {
                let facing = t.max_bet() - t.street_bet[l.seat];
                Move::RaiseTo((t.max_bet() + t.pot() + facing).clamp(lo, hi))
            }
            None => Move::Call,
        }),
        // Off-tree sizes: bet 52% of the pot (no menu has it) whenever nobody has bet, else call.
        "odd_size" => Ok(match l.raise {
            Some((lo, hi)) if t.max_bet() == 0 || t.street == 0 => {
                let to = if t.street == 0 {
                    t.max_bet() * 27 / 10
                } else {
                    (t.pot() as f64 * 0.52).round() as i64
                };
                Move::RaiseTo(to.clamp(lo, hi))
            }
            _ => {
                if l.check {
                    Move::Check
                } else {
                    Move::Call
                }
            }
        }),
        "theta" => {
            let probe = if l.check { Move::Check } else { Move::Call };
            let d = s.review_human(probe)?;
            let total: f64 = d.actions.iter().map(|a| a.frequency).sum();
            let h = s.current.as_ref().unwrap();
            let u = session::uniform(s.seed, 3, h.number * 1024 + h.human.len() as u64) * total;
            let mut acc = 0.0;
            for (i, a) in d.actions.iter().enumerate() {
                acc += a.frequency;
                if u < acc && t.clone().apply(d.moves[i]).is_ok() {
                    return Ok(d.moves[i]);
                }
            }
            Ok(probe)
        }
        _ => Err("auto is theta, call, raise_pot or odd_size".into()),
    }
}

pub fn play_act(args: &Value) -> Result<Output, String> {
    let (s, stateless) = with_session(args, |s| {
        if s.ended {
            return Err("the session has ended".into());
        }
        let action = args.get("action").and_then(Value::as_str).unwrap_or("");
        match action {
            "deal" => return s.deal(),
            "pause" => return s.pause(true),
            "resume" => return s.pause(false),
            _ => {}
        }
        let mv = match args.get("auto").and_then(Value::as_str) {
            Some(p) => auto_move(s, p)?,
            None => parse_move(s, args)?,
        };
        s.act(mv)
    })?;
    let v = view(&s, stateless);
    Ok(Output {
        text: text(&v),
        json: v,
    })
}

pub fn play_state(args: &Value) -> Result<Output, String> {
    let (s, stateless) = with_session(args, |_| Ok(()))?;
    let v = view(&s, stateless);
    Ok(Output {
        text: text(&v),
        json: v,
    })
}

pub fn play_review(args: &Value) -> Result<Output, String> {
    let (s, _) = with_session(args, |_| Ok(()))?;
    let all: Vec<&session::Hand> = s.hands.iter().chain(s.current.iter()).collect();
    if let Some(n) = args.get("hand").and_then(Value::as_u64) {
        let h = all
            .iter()
            .find(|h| h.number == n)
            .ok_or(format!("no hand {n}"))?;
        let r = h.result.as_ref();
        let v = json!({
            "session": s.id,
            "hand": n,
            "ante": if s.tournament.is_some() { format!("level {}: {}", h.level + 1, session::level_text(&h.table.structure)) } else { s.settings.ante_text() },
            "level": h.level + 1,
            // The chips of a big blind when this hand was played: what every *_bb of the hand is counted in.
            "big_blind": h.big_blind(),
            "finished": h.finished,
            "your_cards": cards(&h.table.hole[HUMAN]),
            "theta_cards": if h.finished { json!(cards(&h.table.hole[THETA])) } else { Value::Null },
            "board": cards(if h.finished { &h.table.runout[..] } else { h.table.board() }),
            "result": r.map(|r| json!({"net_bb": r.net_bb, "allin_ev_bb": r.allin_ev_bb, "allin_equity": r.allin_equity, "showdown": r.showdown})),
            "decisions": h.human,
            // theta's strategies for its hand would reveal it: only once the hand is over.
            "theta_decisions": if h.finished {
                json!(h.bot.iter().map(|b| json!({"street": b.street, "actions": b.actions, "strategy": b.strategy, "chosen": b.chosen, "ms": b.ms})).collect::<Vec<_>>())
            } else {
                Value::Null
            },
            "history": r.map(|r| r.history.clone()),
        });
        let mut t = format!("Hand {n} ({})\n", s.settings.ante_text());
        for d in &h.human {
            let grade = if d.settled {
                format!("{}; EV loss {:.2}bb", d.verdict, d.counted_loss_bb)
            } else {
                "unsettled solve: not graded".to_string()
            };
            t.push_str(&format!(
                "  {} {} [{}]: you {} ({grade})\n",
                ["preflop", "flop", "turn", "river"][d.street],
                d.combo,
                d.line,
                d.chosen_label
            ));
            for a in &d.actions {
                t.push_str(&format!(
                    "      {:<18} theta {:>5.1}%  EV {:+.2}bb\n",
                    a.action,
                    a.frequency * 100.0,
                    a.ev_bb
                ));
            }
        }
        if let Some(r) = r {
            t.push_str(&format!(
                "  result {:+.2}bb, all-in EV {:+.2}bb\n\n{}",
                r.net_bb, r.allin_ev_bb, r.history
            ));
        }
        return Ok(Output { text: t, json: v });
    }
    let st = stats(&s);
    let hist: String = all
        .iter()
        .filter_map(|h| h.result.as_ref().map(|r| r.history.clone()))
        .collect::<Vec<_>>()
        .join("\n");
    let ante = match &s.tournament {
        Some(m) => format!("tournament: {}", m.structure.name),
        None => s.settings.ante_text(),
    };
    let v = json!({"session": s.id, "ante": ante, "stats": st, "hands": all.iter().filter(|h| h.finished).map(|h| json!({
        "hand": h.number, "big_blind": h.big_blind(), "net_bb": h.result.as_ref().map(|r| r.net_bb), "allin_ev_bb": h.result.as_ref().map(|r| r.allin_ev_bb),
        "ev_loss_bb": h.human.iter().map(|d| d.counted_loss_bb).sum::<f64>(), "your_cards": cards(&h.table.hole[HUMAN])})).collect::<Vec<_>>(),
        "history": hist});
    let t = format!("{}\n{}", serde_json::to_string_pretty(&st).unwrap(), "");
    Ok(Output { text: t, json: v })
}

/// The tournament presets (`play_structures`): each preset's name, starting stack, level length and levels, with
/// the blinds in the compact form and the stack in big blinds at each level, for a setup form to show before
/// `play_new`.
pub fn play_structures(_args: &Value) -> Result<Output, String> {
    let presets: Vec<Value> = ["turbo", "hyper", "live"]
        .iter()
        .map(|id| {
            let p = tournament::preset(id).expect("a preset");
            json!({
                "id": id, "name": p.name, "starting_stack": p.starting_stack, "level_minutes": p.level_minutes,
                "level_hands": p.level_hands, "count_thinking": p.count_thinking,
                "levels": p.levels.iter().map(|l| json!({
                    "sb": l.sb, "bb": l.bb, "ante": l.ante, "ante_type": l.ante_type,
                    "blinds": session::blinds_text(l.sb, l.bb, l.ante, l.ante_type),
                    "stack_bb": p.starting_stack as f64 / l.bb as f64,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let text = presets
        .iter()
        .map(|p| {
            format!(
                "{}: {} ({} chips, {} levels, {}-minute levels)",
                p["id"].as_str().unwrap_or(""),
                p["name"].as_str().unwrap_or(""),
                p["starting_stack"],
                p["levels"].as_array().map_or(0, Vec::len),
                p["level_minutes"]
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Output {
        json: json!({"presets": presets, "max_starting_stack": 32_767}),
        text,
    })
}

pub fn play_end(args: &Value) -> Result<Output, String> {
    let delete = args.get("delete").and_then(Value::as_bool).unwrap_or(false);
    let (s, stateless) = with_session(args, |s| {
        s.ended = true;
        session::forget(&s.id);
        Ok(())
    })?;
    if delete && !stateless {
        let _ = std::fs::remove_file(sessions_dir()?.join(format!("{}.json", s.id)));
    }
    let v = json!({"session": s.id, "ended": true, "stats": stats(&s), "deleted": delete && !stateless});
    Ok(Output {
        text: serde_json::to_string_pretty(&v["stats"]).unwrap(),
        json: v,
    })
}
