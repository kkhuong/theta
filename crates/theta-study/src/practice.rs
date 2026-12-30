//! Practice: replay your own leaks (after GTOpen 1.60.0's Practice tab, github.com/MatthewPDingle/GTOpen,
//! Apache-2.0, commit 52f432edd; reimplemented in Theta's design, no code copied).
//!
//! Everything comes from a My Hands review (`my_hands`' result): its decisions are already graded against Theta's
//! solves, so nothing is solved here.
//!
//! - `practice_round`: the leaks (the decisions grouped by spot, hand class, position, street or line, worst EV lost
//!   first) and a round of hands from one leak, or from all of them: the misses, mixed with decisions played right
//!   (one for every two misses, so the spot alone does not give the answer away), shuffled by `seed`. `only` deals
//!   given hands again (Repeat my misses). Each hand comes with the table as it was faced (seat, cards, board, pot,
//!   what there is to call, chips behind, the line so far in Theta's names) and the choices, most aggressive first.
//!   Its `answer` (Theta's mix and each action's EV) is for `practice_grade`; a page shows it only after a pick.
//! - `practice_grade`: grade a pick with My Hands' own grading (`theta_preflop::grade`: Theta's best action, or one
//!   it takes at least 10% of the time, plays as Theta and costs 0), with Theta's mix, each action's cost, the hand's
//!   EV with the mix, EQ, EQR and pot odds (a call faced), and what was played at the table.
//! - `practice_score`: a round's score from its graded picks: hands played as Theta, EV lost beside what the same
//!   decisions cost at the table, and the misses to deal again.
//!
//! EVs are in big blinds against folding now (My Hands' `ev_bb`). Preflop push / call decisions under ICM have no
//! bb EVs (My Hands grades them in prizes): they are graded by Theta's action alone.

use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

const BYS: [&str; 5] = ["spot", "class", "position", "street", "line"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoundArgs {
    review: Value,
    #[serde(default)]
    by: Option<String>,
    #[serde(default)]
    leak: Option<String>,
    #[serde(default)]
    hands: Option<usize>,
    #[serde(default)]
    mix_right: Option<bool>,
    #[serde(default)]
    close_only: Option<bool>,
    #[serde(default)]
    close_bb: Option<f64>,
    #[serde(default)]
    only: Option<Vec<String>>,
    #[serde(default)]
    seed: Option<u64>,
}

pub fn round_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["review"],
        "properties": {
            "review": {"type": "object", "description": "A my_hands result (its decisions and replays are read)."},
            "by": {"type": "string", "enum": BYS, "description": "Group the leaks by spot (street and decision; default), hand class, position, street or line."},
            "leak": {"type": "string", "description": "The leak to drill: a key of `leaks` in the same grouping. None: every leak (Mix all)."},
            "hands": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Hands in the round (default 12)."},
            "mix_right": {"type": "boolean", "description": "Mix in decisions played right, one for every two misses (default true)."},
            "close_only": {"type": "boolean", "description": "Only decisions whose two best actions are within close_bb of each other (default false)."},
            "close_bb": {"type": "number", "exclusiveMinimum": 0, "description": "The EV gap in bb that counts as close (default 0.3)."},
            "only": {"type": "array", "items": {"type": "string"}, "description": "Deal exactly these hands (item ids), e.g. a round's misses."},
            "seed": {"type": "integer", "minimum": 0, "description": "Seed of the shuffle (repeatable; default 1)."},
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GradeArgs {
    item: Value,
    choice: Value,
}

pub fn grade_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["item", "choice"],
        "properties": {
            "item": {"type": "object", "description": "A hand of practice_round's items, its answer included."},
            "choice": {"description": "The action picked: its index in the item's choices, or its name (\"Call 1.9bb\")."},
        }
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScoreArgs {
    answers: Vec<Value>,
}

pub fn score_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["answers"],
        "properties": {
            "answers": {"type": "array", "items": {"type": "object"}, "description": "practice_grade results of a round (the first answer of each hand)."},
        }
    })
}

fn r3(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1000.0).round() / 1000.0)
    } else {
        Value::Null
    }
}

fn f(v: &Value) -> Option<f64> {
    v.as_f64().filter(|x| x.is_finite())
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// "flop" -> "Flop".
fn cap(x: &str) -> String {
    let mut c = x.chars();
    c.next().map(|h| h.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Most aggressive first (the owner's rule for every list): all-in, raises and bets biggest first, call or check,
/// fold.
fn rank(kind: &str) -> u8 {
    match kind {
        "allin" => 0,
        "raise" | "bet" => 1,
        "call" | "check" => 3,
        _ => 4,
    }
}

/// The chips an action name puts in, for ordering bets of one kind ("b33 (1.9bb)" -> 1.9).
fn size_of(name: &str) -> f64 {
    let inner = name.rsplit_once('(').map(|x| x.1).unwrap_or(name);
    inner.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or(0.0)
}

fn kind_from_name(name: &str) -> &'static str {
    let n = name.to_lowercase();
    if n.starts_with("all-in") || n.starts_with("push") {
        "allin"
    } else if n.starts_with('r') && n.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) || n.starts_with("raise") {
        "raise"
    } else if n.starts_with('b') && n.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) || n.starts_with("bet") {
        "bet"
    } else if n.starts_with("call") {
        "call"
    } else if n.starts_with("check") {
        "check"
    } else {
        "fold"
    }
}

/// SplitMix64: a small repeatable generator for the shuffle.
struct Mix(u64);
impl Mix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

/// One decision of the review as a practice hand, or None when it cannot be dealt (no mix to grade against).
fn item_of(d: &Value, id: String, replay: Option<&Value>) -> Option<Value> {
    let street = s(&d["street"]);
    let bb = replay.and_then(|r| f(&r["big_blind"])).filter(|b| *b > 0.0).unwrap_or(1.0);
    let positions: Vec<String> = replay.and_then(|r| r["positions"].as_array()).map(|v| v.iter().map(|x| s(x).to_string()).collect()).unwrap_or_default();
    let hero = replay.and_then(|r| r["hero"].as_u64()).map(|x| x as usize);
    let seat_of = |p: usize| positions.get(p).cloned().unwrap_or_default();
    let seat = hero.map(seat_of).unwrap_or_else(|| s(&d["position"]).to_string());
    let at = d["table"]["at"].as_u64().map(|x| x as usize);
    // Preflop actions up to the decision (all of them for a postflop one), in the app's words: "to 2.2bb".
    let mut line: Vec<Value> = Vec::new();
    if let Some(acts) = replay.and_then(|r| r["actions"].as_array()) {
        for (k, a) in acts.iter().enumerate() {
            if a["street"].as_u64().unwrap_or(0) != 0 || at.is_some_and(|x| street == "preflop" && k >= x) {
                continue;
            }
            let amount = f(&a["amount"]).unwrap_or(0.0) / bb;
            let text = match s(&a["verb"]) {
                "fold" => "fold".to_string(),
                "check" => "check".to_string(),
                "call" => format!("call {}bb", fmt_bb(amount)),
                _ if a["all_in"] == json!(true) => format!("all-in {}bb", fmt_bb(amount)),
                _ => format!("to {}bb", fmt_bb(amount)),
            };
            line.push(json!({"street": 0, "seat": seat_of(a["player"].as_u64().unwrap_or(0) as usize), "text": text}));
        }
    }
    let mut villain = String::new();
    for a in d["table"]["line"].as_array().into_iter().flatten() {
        let p = a["player"].as_u64().unwrap_or(0) as usize;
        if Some(p) != hero && villain.is_empty() {
            villain = seat_of(p);
        }
        line.push(json!({"street": a["street"], "seat": seat_of(p), "text": a["name"]}));
    }
    if villain.is_empty() && street != "preflop" {
        // The other player in the pot: the last one who acted preflop and is not the hero.
        villain = line.iter().rev().filter(|l| l["street"] == 0 && s(&l["seat"]) != seat && s(&l["text"]) != "fold").map(|l| s(&l["seat"]).to_string()).next().unwrap_or_default();
    }

    // The choices and Theta's answer, most aggressive first.
    let mut mix: Vec<(String, &'static str, f64, Option<f64>, String)> = Vec::new(); // name, kind, frequency, ev_bb, My Hands label
    if street == "preflop" {
        let act = s(&d["action"]);
        let best = s(&d["best"]);
        let other = if act != "fold" { act } else if best != "fold" { best } else { "push" };
        let stack = replay.and_then(|r| hero.and_then(|h| f(&r["players"][h]["stack"]))).unwrap_or(0.0) / bb;
        let name = if other == "call" { "Call all-in".to_string() } else { format!("All-in {}bb", fmt_bb(stack)) };
        let edge = f(&d["edge_bb"]);
        let ev_other = edge.map(|e| if act == "fold" { -e } else { e });
        let bf = if best == "fold" { 0.0 } else { 1.0 };
        mix.push((name, if other == "call" { "call" } else { "allin" }, bf, ev_other, other.to_string()));
        mix.push(("Fold".into(), "fold", 1.0 - bf, edge.map(|_| 0.0), "fold".into()));
    } else {
        for m in d["mix"].as_array()? {
            let label = s(&m["label"]).to_string();
            let name = m["name"].as_str().map(str::to_string).unwrap_or_else(|| label.clone());
            let kind = match s(&m["kind"]) {
                "allin" => "allin",
                "raise" => "raise",
                "bet" => "bet",
                "call" => "call",
                "check" => "check",
                "fold" => "fold",
                _ => kind_from_name(&name),
            };
            mix.push((name, kind, f(&m["frequency"]).unwrap_or(0.0), f(&m["ev_bb"]), label));
        }
    }
    if mix.len() < 2 {
        return None;
    }
    mix.sort_by(|x, y| rank(x.1).cmp(&rank(y.1)).then(size_of(&y.0).total_cmp(&size_of(&x.0))));
    let table_action = mix.iter().find(|m| m.4 == s(&d["action"])).map(|m| m.0.clone()).unwrap_or_else(|| s(&d["action"]).to_string());
    let call = &d["odds"]["call"];
    let pot = f(&d["table"]["pot_bb"]);
    let to_call = f(&d["table"]["to_call_bb"]);
    let pot_odds = match (f(&call["pot_odds"]), pot, to_call) {
        (Some(x), _, _) => Some(x),
        (None, Some(p), Some(c)) if c > 0.0 => Some(c / (p + c)),
        _ => None,
    };
    let spot_label = if street == "preflop" { format!("Preflop · {}", s(&d["spot"])) } else { format!("{} · {}", cap(street), s(&d["spot"])) };
    Some(json!({
        "id": id, "hand": d["hand"], "date": d["date"], "street": street, "spot": d["spot"], "spot_label": spot_label,
        "seat": seat, "villain": villain, "cards": d["cards"], "class": d["class"],
        "board": d["table"]["board"].as_str().unwrap_or(""),
        "pot_bb": pot.map_or(Value::Null, r3), "to_call_bb": to_call.map_or(Value::Null, r3), "behind_bb": f(&d["table"]["behind_bb"]).map_or(Value::Null, r3),
        "big_blind": bb, "ante": replay.map_or(Value::Null, |r| r["ante"].clone()), "ante_type": replay.map_or(Value::Null, |r| r["ante_type"].clone()), "small_blind": replay.map_or(Value::Null, |r| r["small_blind"].clone()),
        "players": positions.len(),
        "line": line,
        "choices": mix.iter().map(|m| json!({"name": m.0, "kind": m.1})).collect::<Vec<_>>(),
        "table": {"action": table_action, "loss_bb": d["loss_bb"], "verdict": d["verdict"]},
        "open": d["open"],
        "answer": {
            "mix": mix.iter().map(|m| json!({"name": m.0, "kind": m.1, "frequency": r3(m.2), "ev_bb": m.3.map_or(Value::Null, r3)})).collect::<Vec<_>>(),
            "equity": call["equity"], "eqr": call["eqr"], "pot_odds": pot_odds.map_or(Value::Null, |x| json!((x * 1e6).round() / 1e6)),
            "units": if street == "preflop" && f(&d["edge_bb"]).is_none() { "prizes" } else { "bb" },
        },
    }))
}

/// Big blinds as the app writes them: two decimals under 10, one from 10, trailing zeros dropped.
fn fmt_bb(x: f64) -> String {
    let t = if x.abs() < 10.0 { format!("{:.2}", (x * 100.0).round() / 100.0) } else { format!("{:.1}", (x * 10.0).round() / 10.0) };
    if t.contains('.') {
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        t
    }
}

/// A decision's leak key in a grouping (My Hands' own keys for spot, class, street and line; position as the seats).
fn key_of(by: &str, d: &Value, item: &Value) -> String {
    match by {
        "class" => s(&d["class"]).to_string(),
        "street" => cap(s(&d["street"])),
        "line" => d["line"].as_str().map(|l| format!("{} {l}", cap(s(&d["street"])))).unwrap_or_else(|| s(&item["spot_label"]).to_string()),
        "position" => {
            let v = s(&item["villain"]);
            if v.is_empty() { s(&item["seat"]).to_string() } else { format!("{} vs {v}", s(&item["seat"])) }
        }
        _ => s(&item["spot_label"]).to_string(),
    }
}

/// The two best EVs within `close` bb of each other.
fn is_close(item: &Value, close: f64) -> bool {
    let mut evs: Vec<f64> = item["answer"]["mix"].as_array().into_iter().flatten().filter_map(|m| f(&m["ev_bb"])).collect();
    evs.sort_by(|a, b| b.total_cmp(a));
    evs.len() >= 2 && evs[0] - evs[1] <= close
}

fn missed(d: &Value) -> bool {
    f(&d["loss_bb"]).is_some_and(|x| x > crate::tolerances::LOSES) || d["verdict"] == "mistake"
}

pub fn round(args: &Value) -> Result<Output, String> {
    let a: RoundArgs = crate::parse(args)?;
    let by = a.by.as_deref().unwrap_or("spot");
    if !BYS.contains(&by) {
        return Err(format!("by: one of {}", BYS.join(", ")));
    }
    let n = a.hands.unwrap_or(12).clamp(1, 200);
    let close = a.close_bb.unwrap_or(0.3);
    let decisions = a.review["decisions"].as_array().ok_or("review: a my_hands result (no decisions)")?;
    let replays: HashMap<&str, &Value> = a.review["replays"].as_array().into_iter().flatten().filter_map(|r| r["hand"].as_str().map(|h| (h, r))).collect();
    // Every drillable decision, with its key and whether it was a miss at the table.
    let mut per_hand: HashMap<String, usize> = HashMap::new();
    let mut all: Vec<(String, bool, Value)> = Vec::new();
    let mut skipped = 0;
    for d in decisions {
        let hand = s(&d["hand"]).to_string();
        let k = per_hand.entry(hand.clone()).or_default();
        let id = format!("{hand}:{k}");
        *k += 1;
        match item_of(d, id, replays.get(hand.as_str()).copied()) {
            Some(mut item) => {
                let key = key_of(by, d, &item);
                item["key"] = json!(key);
                all.push((key, missed(d), item));
            }
            None => skipped += 1,
        }
    }
    // The leaks: decisions, misses and EV lost by key, worst first.
    let mut groups: BTreeMap<String, (usize, usize, f64)> = BTreeMap::new();
    for (key, miss, item) in &all {
        let e = groups.entry(key.clone()).or_default();
        e.0 += 1;
        e.1 += *miss as usize;
        e.2 += f(&item["table"]["loss_bb"]).unwrap_or(0.0);
    }
    let mut leaks: Vec<Value> = groups
        .into_iter()
        .map(|(k, (dn, mn, l))| json!({"key": k, "decisions": dn, "misses": mn, "loss_bb": r3(l), "loss_per_decision": r3(l / dn as f64)}))
        .collect();
    leaks.sort_by(|x, y| f(&y["loss_bb"]).unwrap_or(0.0).total_cmp(&f(&x["loss_bb"]).unwrap_or(0.0)).then(y["misses"].as_u64().cmp(&x["misses"].as_u64())));

    let mut rng = Mix(a.seed.unwrap_or(1));
    let mut items: Vec<Value> = if let Some(only) = &a.only {
        let mut v: Vec<Value> = only.iter().filter_map(|id| all.iter().find(|x| s(&x.2["id"]) == id).map(|x| x.2.clone())).collect();
        rng.shuffle(&mut v);
        v
    } else {
        let pool: Vec<&(String, bool, Value)> = all
            .iter()
            .filter(|x| a.leak.as_deref().is_none_or(|l| x.0 == l))
            .filter(|x| !a.close_only.unwrap_or(false) || is_close(&x.2, close))
            .collect();
        let mut misses: Vec<&Value> = pool.iter().filter(|x| x.1).map(|x| &x.2).collect();
        let mut right: Vec<&Value> = pool.iter().filter(|x| !x.1).map(|x| &x.2).collect();
        // Worst misses first when there are more than fit, then shuffled.
        misses.sort_by(|x, y| f(&y["table"]["loss_bb"]).unwrap_or(0.0).total_cmp(&f(&x["table"]["loss_bb"]).unwrap_or(0.0)));
        rng.shuffle(&mut right);
        let mix_right = a.mix_right.unwrap_or(true);
        let want_misses = if mix_right { n - n / 3 } else { n };
        let take_m = want_misses.min(misses.len());
        let take_r = (n - take_m).min(if mix_right { right.len() } else { 0 });
        let take_m = (n - take_r).min(misses.len());
        let mut v: Vec<Value> = misses[..take_m].iter().chain(right[..take_r].iter()).map(|x| (*x).clone()).collect();
        rng.shuffle(&mut v);
        v
    };
    items.truncate(n.max(a.only.as_ref().map_or(0, Vec::len)));
    let text = format!(
        "{} leaks by {by}; {} hands dealt{}\n{}",
        leaks.len(),
        items.len(),
        a.leak.as_deref().map(|l| format!(" from {l}")).unwrap_or_default(),
        leaks.iter().take(10).map(|l| format!("  {:<36} {:>3}/{:<4} {:>8} bb\n", s(&l["key"]), l["misses"], l["decisions"], l["loss_bb"])).collect::<String>()
    );
    Ok(Output { json: json!({"by": by, "leaks": leaks, "items": items, "drillable": all.len(), "skipped": skipped}), text })
}

pub fn grade(args: &Value) -> Result<Output, String> {
    let a: GradeArgs = crate::parse(args)?;
    let mix = a.item["answer"]["mix"].as_array().ok_or("item: a practice_round item with its answer")?;
    let pick = match &a.choice {
        Value::Number(x) => x.as_u64().map(|i| i as usize).filter(|&i| i < mix.len()).ok_or_else(|| format!("choice: 0 to {}", mix.len().saturating_sub(1)))?,
        Value::String(t) => mix.iter().position(|m| s(&m["name"]).eq_ignore_ascii_case(t.trim())).ok_or_else(|| {
            format!("no choice \"{t}\"; the choices: {}", mix.iter().map(|m| s(&m["name"])).collect::<Vec<_>>().join(", "))
        })?,
        _ => return Err("choice: an index or a name".into()),
    };
    let freqs: Vec<f64> = mix.iter().map(|m| f(&m["frequency"]).unwrap_or(0.0)).collect();
    let evs: Vec<f64> = mix.iter().map(|m| f(&m["ev_bb"]).unwrap_or(f64::NAN)).collect();
    let has_ev = evs.iter().all(|e| e.is_finite());
    let (best, loss, counted, verdict) = if has_ev {
        // My Hands' grading: in bb, a loss under 0.5bb is a small mistake.
        let g = theta_preflop::grade::grade(&evs, &freqs, pick, 0.5);
        (g.best, Some(g.ev_loss), Some(g.counted_loss), g.verdict)
    } else {
        // No EVs (preflop under ICM): Theta's most frequent action.
        let best = (0..freqs.len()).max_by(|&x, &y| freqs[x].total_cmp(&freqs[y])).unwrap_or(0);
        (best, None, None, if pick == best { "best" } else { "mistake" })
    };
    let as_theta = counted.map_or(pick == best, |c| c <= 0.0);
    let hand_ev: Option<f64> = has_ev.then(|| freqs.iter().zip(&evs).map(|(p, e)| p * e).sum());
    let out_mix: Vec<Value> = mix
        .iter()
        .enumerate()
        .map(|(j, m)| {
            let cost = if has_ev { r3((evs[best] - evs[j]).max(0.0)) } else { Value::Null };
            json!({"name": m["name"], "kind": m["kind"], "frequency": m["frequency"], "ev_bb": m["ev_bb"], "cost_bb": cost, "best": j == best, "picked": j == pick})
        })
        .collect();
    // In words: what Theta does, most aggressive first ("raises r50 27.6% of the time, calls 72.4% of the time").
    let does: Vec<String> = mix
        .iter()
        .filter(|m| f(&m["frequency"]).unwrap_or(0.0) >= crate::tolerances::WORTH_SAYING)
        .map(|m| format!("{} {:.1}% of the time", s(&m["name"]), f(&m["frequency"]).unwrap_or(0.0) * 100.0))
        .collect();
    let item = &a.item;
    let json = json!({
        "id": item["id"], "pick": pick, "picked": mix[pick]["name"], "best": best, "best_name": mix[best]["name"],
        "verdict": verdict, "as_theta": as_theta, "loss_bb": counted.map_or(Value::Null, r3), "ev_loss_bb": loss.map_or(Value::Null, r3),
        "frequency": mix[pick]["frequency"], "mix": out_mix, "theta_does": does,
        "ev_bb": hand_ev.map_or(Value::Null, r3), "equity": item["answer"]["equity"], "eqr": item["answer"]["eqr"], "pot_odds": item["answer"]["pot_odds"],
        "table": item["table"], "spot_label": item["spot_label"], "cards": item["cards"],
    });
    let text = format!(
        "{}: {} ({}) · Theta: {}{}\n",
        s(&item["cards"]),
        s(&mix[pick]["name"]),
        if as_theta { "as Theta".to_string() } else { format!("miss{}", counted.map(|c| format!(", {:.2} bb", c)).unwrap_or_default()) },
        does.join(", "),
        hand_ev.map(|e| format!(" · EV {e:+.2} bb")).unwrap_or_default()
    );
    Ok(Output { json, text })
}

pub fn score(args: &Value) -> Result<Output, String> {
    let a: ScoreArgs = crate::parse(args)?;
    // The first answer of each hand counts (trying again does not).
    let mut seen = std::collections::HashSet::new();
    let first: Vec<&Value> = a.answers.iter().filter(|x| seen.insert(x["id"].to_string())).collect();
    let done = first.len();
    let right = first.iter().filter(|x| x["as_theta"] == json!(true)).count();
    let loss: f64 = first.iter().filter_map(|x| f(&x["loss_bb"])).sum();
    let table: f64 = first.iter().filter_map(|x| f(&x["table"]["loss_bb"])).sum();
    let misses: Vec<Value> = first.iter().filter(|x| x["as_theta"] != json!(true)).map(|x| x["id"].clone()).collect();
    let mut by_spot: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for x in &first {
        let e = by_spot.entry(s(&x["spot_label"]).to_string()).or_default();
        e.0 += 1;
        e.1 += (x["as_theta"] == json!(true)) as usize;
    }
    let mut json = Map::new();
    json.insert("done".into(), json!(done));
    json.insert("as_theta".into(), json!(right));
    json.insert("misses".into(), json!(done - right));
    json.insert("share".into(), if done > 0 { r3(right as f64 / done as f64) } else { Value::Null });
    json.insert("loss_bb".into(), r3(loss));
    json.insert("table_loss_bb".into(), r3(table));
    json.insert("miss_ids".into(), json!(misses));
    json.insert("by_spot".into(), json!(by_spot.into_iter().map(|(k, (n, r))| json!({"spot": k, "done": n, "as_theta": r})).collect::<Vec<_>>()));
    let text = format!("{right} of {done} as Theta · {loss:.2} bb lost · {table:.2} bb at the table\n");
    Ok(Output { json: Value::Object(json), text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up review: two postflop decisions (one miss, one right) and a preflop push fold.
    fn review() -> Value {
        let mix = |fold: f64, call: f64, raise: f64| {
            json!([
                {"label": "Fold", "name": "Fold", "kind": "fold", "frequency": 0.0, "ev_bb": fold},
                {"label": "Call 1.95 bb", "name": "Call 1.95bb", "kind": "call", "frequency": 0.724, "ev_bb": call},
                {"label": "Raise 6.8 bb (50%)", "name": "r50 (6.8bb)", "kind": "raise", "frequency": 0.276, "ev_bb": raise},
                {"label": "All-in 36.8 bb", "name": "All-in 36.8bb", "kind": "allin", "frequency": 0.0, "ev_bb": -6.31},
            ])
        };
        let table = json!({"board": "Ks7d2c", "pot_bb": 7.85, "to_call_bb": 1.95, "behind_bb": 36.8, "at": 4,
                           "line": [{"street": 1, "player": 1, "name": "Check"}, {"street": 1, "player": 0, "name": "b33 (1.95bb)"}]});
        json!({
            "decisions": [
                {"hand": "h1", "date": "2026-12-14", "street": "flop", "spot": "facing a c-bet", "position": "OOP", "cards": "As4s", "class": "A4s",
                 "action": "Fold", "best": "Call 1.95 bb", "verdict": "mistake", "loss_bb": 0.99, "mix": mix(0.0, 0.99, 0.95), "table": table,
                 "odds": {"call": {"pot": 7.85, "call": 1.95, "pot_odds": 0.198980, "equity": 0.346, "eqr": 0.86}}},
                {"hand": "h2", "date": "2026-12-14", "street": "flop", "spot": "facing a c-bet", "position": "OOP", "cards": "Jd8d", "class": "J8s",
                 "action": "Call 1.95 bb", "best": "Call 1.95 bb", "verdict": "best", "loss_bb": 0.0, "mix": mix(0.0, 1.2, 1.1), "table": table},
                {"hand": "h3", "date": "2026-12-15", "street": "preflop", "spot": "push or fold", "position": "BTN", "cards": "KdJc", "class": "KJo",
                 "action": "fold", "best": "push", "verdict": "mistake", "loss_bb": 0.42, "edge_bb": -0.42, "table": {"board": "", "at": 2}},
            ],
            "replays": [
                {"hand": "h1", "hero": 1, "positions": ["BTN", "BB"], "big_blind": 100.0, "players": [{"stack": 4000.0}, {"stack": 4000.0}],
                 "actions": [{"street": 0, "player": 0, "verb": "raise", "amount": 220.0}, {"street": 0, "player": 1, "verb": "call", "amount": 120.0}]},
                {"hand": "h2", "hero": 1, "positions": ["BTN", "BB"], "big_blind": 100.0, "players": [{"stack": 4000.0}, {"stack": 4000.0}],
                 "actions": [{"street": 0, "player": 0, "verb": "raise", "amount": 220.0}, {"street": 0, "player": 1, "verb": "call", "amount": 120.0}]},
                {"hand": "h3", "hero": 2, "positions": ["CO", "U9", "BTN", "SB", "BB"], "big_blind": 100.0, "players": [{}, {}, {"stack": 700.0}, {}, {}],
                 "actions": [{"street": 0, "player": 0, "verb": "fold"}, {"street": 0, "player": 1, "verb": "fold"}, {"street": 0, "player": 2, "verb": "fold"}]},
            ],
        })
    }

    #[test]
    fn leaks_are_grouped_and_worst_first() {
        let r = round(&json!({"review": review()})).unwrap().json;
        let leaks = r["leaks"].as_array().unwrap();
        assert_eq!(leaks[0]["key"], "Flop · facing a c-bet");
        assert_eq!(leaks[0]["decisions"], 2);
        assert_eq!(leaks[0]["misses"], 1);
        assert_eq!(leaks[0]["loss_bb"], 0.99);
        assert_eq!(leaks[1]["key"], "Preflop · push or fold");
        let by_pos = round(&json!({"review": review(), "by": "position"})).unwrap().json;
        assert!(by_pos["leaks"].as_array().unwrap().iter().any(|l| l["key"] == "BB vs BTN"), "{by_pos}");
    }

    #[test]
    fn items_show_the_table_and_order_choices_most_aggressive_first() {
        let r = round(&json!({"review": review(), "leak": "Flop · facing a c-bet"})).unwrap().json;
        let items = r["items"].as_array().unwrap();
        assert_eq!(items.len(), 2);
        let it = items.iter().find(|x| x["id"] == "h1:0").unwrap();
        let names: Vec<&str> = it["choices"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["All-in 36.8bb", "r50 (6.8bb)", "Call 1.95bb", "Fold"]);
        assert_eq!(it["seat"], "BB");
        assert_eq!(it["villain"], "BTN");
        assert_eq!(it["board"], "Ks7d2c");
        assert_eq!(it["table"]["action"], "Fold");
        let line: Vec<String> = it["line"].as_array().unwrap().iter().map(|l| format!("{} {}", l["seat"].as_str().unwrap(), l["text"].as_str().unwrap())).collect();
        assert_eq!(line, ["BTN to 2.2bb", "BB call 1.2bb", "BB Check", "BTN b33 (1.95bb)"]);
    }

    #[test]
    fn a_fold_against_a_call_is_a_miss_and_a_raise_in_the_mix_is_not() {
        let r = round(&json!({"review": review(), "leak": "Flop · facing a c-bet"})).unwrap().json;
        let it = r["items"].as_array().unwrap().iter().find(|x| x["id"] == "h1:0").unwrap().clone();
        let g = grade(&json!({"item": it, "choice": "Fold"})).unwrap().json;
        assert_eq!(g["as_theta"], false);
        assert_eq!(g["loss_bb"], 0.99);
        assert_eq!(g["best_name"], "Call 1.95bb");
        // The hand's EV with Theta's mix: 0.724 x 0.99 + 0.276 x 0.95.
        assert!((g["ev_bb"].as_f64().unwrap() - (0.724 * 0.99 + 0.276 * 0.95)).abs() < 1e-3, "{g}");
        assert_eq!(g["theta_does"][0], "r50 (6.8bb) 27.6% of the time");
        let g = grade(&json!({"item": it, "choice": 1})).unwrap().json;
        assert_eq!(g["picked"], "r50 (6.8bb)");
        assert_eq!(g["as_theta"], true, "{g}");
        assert_eq!(g["loss_bb"], 0.0);
        assert_eq!(g["mix"][1]["cost_bb"], 0.04);
        assert!(grade(&json!({"item": it, "choice": 9})).is_err());
        assert!(grade(&json!({"item": it, "choice": "Limp"})).is_err());
    }

    #[test]
    fn preflop_push_fold_is_graded_by_its_edge() {
        let r = round(&json!({"review": review(), "leak": "Preflop · push or fold"})).unwrap().json;
        let it = &r["items"][0];
        assert_eq!(it["choices"][0]["name"], "All-in 7bb");
        assert_eq!(it["choices"][1]["name"], "Fold");
        // Earlier preflop actions only: the hero's own fold is the decision.
        assert_eq!(it["line"].as_array().unwrap().len(), 2);
        let g = grade(&json!({"item": it, "choice": "Fold"})).unwrap().json;
        assert_eq!(g["loss_bb"], 0.42);
        assert_eq!(g["as_theta"], false);
        let g = grade(&json!({"item": it, "choice": 0})).unwrap().json;
        assert_eq!(g["as_theta"], true);
    }

    #[test]
    fn rounds_mix_in_right_hands_repeat_misses_and_repeat_by_seed() {
        let a = round(&json!({"review": review(), "hands": 3, "seed": 7})).unwrap().json;
        let b = round(&json!({"review": review(), "hands": 3, "seed": 7})).unwrap().json;
        assert_eq!(a["items"], b["items"]);
        assert_eq!(a["items"].as_array().unwrap().len(), 3);
        let no_right = round(&json!({"review": review(), "mix_right": false})).unwrap().json;
        assert_eq!(no_right["items"].as_array().unwrap().len(), 2, "only the two misses");
        let again = round(&json!({"review": review(), "only": ["h3:0"]})).unwrap().json;
        assert_eq!(again["items"].as_array().unwrap().len(), 1);
        assert_eq!(again["items"][0]["id"], "h3:0");
        // Close ones: h2's two best EVs are 0.1 bb apart, h1's 0.04; the preflop push has one EV only to compare with 0.
        let close = round(&json!({"review": review(), "close_only": true, "close_bb": 0.05, "mix_right": true})).unwrap().json;
        let ids: Vec<&str> = close["items"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["h1:0"]);
    }

    #[test]
    fn the_score_counts_first_answers_and_lists_misses() {
        let r = round(&json!({"review": review(), "leak": "Flop · facing a c-bet"})).unwrap().json;
        let items = r["items"].as_array().unwrap();
        let h1 = items.iter().find(|x| x["id"] == "h1:0").unwrap();
        let h2 = items.iter().find(|x| x["id"] == "h2:0").unwrap();
        let a1 = grade(&json!({"item": h1, "choice": "Fold"})).unwrap().json;
        let a1b = grade(&json!({"item": h1, "choice": "Call 1.95bb"})).unwrap().json;
        let a2 = grade(&json!({"item": h2, "choice": "Call 1.95bb"})).unwrap().json;
        let sc = score(&json!({"answers": [a1, a1b, a2]})).unwrap().json;
        assert_eq!(sc["done"], 2);
        assert_eq!(sc["as_theta"], 1);
        assert_eq!(sc["loss_bb"], 0.99);
        assert_eq!(sc["table_loss_bb"], 0.99);
        assert_eq!(sc["miss_ids"], json!(["h1:0"]));
    }
}
