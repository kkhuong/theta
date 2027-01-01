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

use theta_runtime::quality::Quality;
use crate::equity::AnteKind;
use crate::myhands::answer::{Decision, MixKind, Replay, Review, Street, Verb};
use crate::Output;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};

const BYS: [&str; 5] = ["spot", "class", "position", "street", "line"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RoundArgs {
    review: Review,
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
    /// [`Item`].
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
    answers: Vec<Graded>,
}

pub fn score_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false, "required": ["answers"],
        "properties": {
            "answers": {"type": "array", "items": {"type": "object"}, "description": "practice_grade results of a round (the first answer of each hand)."},
        }
    })
}

/// A hand to practise: the table as it was faced, the choices, and Theta's answer (for `practice_grade`).
#[derive(Serialize, Deserialize, Clone)]
struct Item {
    id: String,
    hand: String,
    date: String,
    street: Street,
    spot: String,
    spot_label: String,
    seat: String,
    /// The other player's seat ("": nobody known).
    villain: String,
    cards: String,
    class: String,
    board: String,
    pot_bb: Option<f64>,
    to_call_bb: Option<f64>,
    behind_bb: Option<f64>,
    big_blind: f64,
    ante: Option<f64>,
    ante_type: Option<AnteKind>,
    small_blind: Option<f64>,
    players: usize,
    line: Vec<Said>,
    choices: Vec<Choice>,
    /// What was played there.
    table: Played,
    open: Value,
    answer: Answer,
    /// The leak it is of, in the grouping asked for.
    key: String,
    /// How good the solve behind the answer is.
    #[serde(default = "not_measured")]
    quality: Quality,
}

fn not_measured() -> Quality {
    Quality::not_measured("the hand was reviewed by a Theta that did not say it")
}

/// An action before the decision, in the app's words.
#[derive(Serialize, Deserialize, Clone)]
struct Said {
    street: usize,
    seat: String,
    text: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Choice {
    name: String,
    kind: MixKind,
}

#[derive(Serialize, Deserialize, Clone)]
struct Played {
    action: String,
    #[serde(deserialize_with = "Option::deserialize")]
    loss_bb: Option<f64>,
    verdict: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Answer {
    /// Most aggressive first.
    mix: Vec<Mixed>,
    equity: Option<f64>,
    eqr: Option<f64>,
    pot_odds: Option<f64>,
    units: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct Mixed {
    name: String,
    kind: MixKind,
    #[serde(deserialize_with = "Option::deserialize")]
    frequency: Option<f64>,
    #[serde(deserialize_with = "Option::deserialize")]
    ev_bb: Option<f64>,
}

/// The answer of `practice_grade`.
#[derive(Serialize, Deserialize)]
struct Graded {
    id: String,
    pick: usize,
    picked: String,
    best: usize,
    best_name: String,
    verdict: String,
    as_theta: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    loss_bb: Option<f64>,
    ev_loss_bb: Option<f64>,
    frequency: Option<f64>,
    mix: Vec<Cost>,
    theta_does: Vec<String>,
    ev_bb: Option<f64>,
    equity: Option<f64>,
    eqr: Option<f64>,
    pot_odds: Option<f64>,
    table: Played,
    spot_label: String,
    cards: String,
    /// The loss is within what the solve can tell apart.
    #[serde(default)]
    too_close: bool,
}

#[derive(Serialize, Deserialize)]
struct Cost {
    #[serde(flatten)]
    of: Mixed,
    cost_bb: Option<f64>,
    best: bool,
    picked: bool,
}

fn r3(x: f64) -> Option<f64> {
    x.is_finite().then(|| (x * 1000.0).round() / 1000.0)
}

/// "flop" -> "Flop".
fn cap(x: &str) -> String {
    let mut c = x.chars();
    c.next().map(|h| h.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// Most aggressive first (the owner's rule for every list): all-in, raises and bets biggest first, call or check,
/// fold.
fn rank(kind: MixKind) -> u8 {
    match kind {
        MixKind::Allin => 0,
        MixKind::Raise | MixKind::Bet => 1,
        MixKind::Call | MixKind::Check => 3,
        MixKind::Fold => 4,
    }
}

/// The chips an action name puts in, for ordering bets of one kind ("b33 (1.9bb)" -> 1.9).
fn size_of(name: &str) -> f64 {
    let inner = name.rsplit_once('(').map(|x| x.1).unwrap_or(name);
    inner.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect::<String>().parse().unwrap_or(0.0)
}

/// (Of a review from before its mix said the kinds.)
fn kind_from_name(name: &str) -> MixKind {
    let n = name.to_lowercase();
    if n.starts_with("all-in") || n.starts_with("push") {
        MixKind::Allin
    } else if n.starts_with('r') && n.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) || n.starts_with("raise") {
        MixKind::Raise
    } else if n.starts_with('b') && n.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) || n.starts_with("bet") {
        MixKind::Bet
    } else if n.starts_with("call") {
        MixKind::Call
    } else if n.starts_with("check") {
        MixKind::Check
    } else {
        MixKind::Fold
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
fn item_of(decision: &Decision, id: String, replay: Option<&Replay>) -> Option<Item> {
    let d = decision.common();
    let before_the_flop = d.street == Street::Preflop;
    let bb = replay.map(|r| r.big_blind).filter(|b| *b > 0.0).unwrap_or(1.0);
    let hero = replay.map(|r| r.hero);
    let seat_of = |p: usize| replay.and_then(|r| r.positions.get(p)).cloned().unwrap_or_default();
    let seat = hero.map_or_else(|| d.position.to_string(), seat_of);
    // Preflop actions up to the decision (all of them for a postflop one), in the app's words: "to 2.2bb".
    let mut line: Vec<Said> = Vec::new();
    for (k, a) in replay.iter().flat_map(|r| r.actions.iter().enumerate()) {
        if a.act.street != 0 || d.table.at.is_some_and(|x| before_the_flop && k >= x) {
            continue;
        }
        let amount = fmt_bb(a.act.chips() / bb);
        let text = match a.verb {
            Verb::Fold => "fold".to_string(),
            Verb::Check => "check".to_string(),
            Verb::Call => format!("call {amount}bb"),
            _ if a.act.is_all_in() => format!("all-in {amount}bb"),
            _ => format!("to {amount}bb"),
        };
        line.push(Said { street: 0, seat: seat_of(a.act.player), text });
    }
    let mut villain = String::new();
    for a in d.table.line.iter().flatten() {
        if Some(a.player) != hero && villain.is_empty() {
            villain = seat_of(a.player);
        }
        line.push(Said { street: a.street, seat: seat_of(a.player), text: a.name.clone() });
    }
    if villain.is_empty() && !before_the_flop {
        // The other player in the pot: the last one who acted preflop and is not the hero.
        villain = line.iter().rev().find(|l| l.street == 0 && l.seat != seat && l.text != "fold").map(|l| l.seat.clone()).unwrap_or_default();
    }

    // The choices and Theta's answer, most aggressive first, each with My Hands' label.
    let of = |name: String, kind, frequency, ev_bb: Option<f64>| Mixed { name, kind, frequency: r3(frequency), ev_bb: ev_bb.and_then(r3) };
    let (mut mix, call, open, edge): (Vec<(Mixed, String)>, _, _, _) = match decision {
        Decision::Preflop(p) => {
            let other = [d.action, d.best].into_iter().find(|x| *x != "fold").unwrap_or("push");
            let stack = replay.and_then(|r| r.players.get(r.hero)).map_or(0.0, |p| p.stack) / bb;
            let (name, kind) = if other == "call" { ("Call all-in".to_string(), MixKind::Call) } else { (format!("All-in {}bb", fmt_bb(stack)), MixKind::Allin) };
            let ev_other = p.edge_bb.map(|e| if d.action == "fold" { -e } else { e });
            let bf = if d.best == "fold" { 0.0 } else { 1.0 };
            let mix = vec![(of(name, kind, bf, ev_other), other.to_string()), (of("Fold".into(), MixKind::Fold, 1.0 - bf, p.edge_bb.map(|_| 0.0)), "fold".into())];
            (mix, None, Value::Null, p.edge_bb)
        }
        Decision::Postflop(p) => {
            let mix = p.mix.iter().map(|m| {
                let name = m.name.clone().unwrap_or_else(|| m.label.clone());
                let kind = m.kind.unwrap_or_else(|| kind_from_name(&name));
                (of(name, kind, m.frequency.unwrap_or(0.0), m.ev_bb), m.label.clone())
            }).collect();
            (mix, p.odds.as_ref().and_then(|o| o.call.as_ref()), p.open.clone(), None)
        }
    };
    if mix.len() < 2 {
        return None;
    }
    mix.sort_by(|(x, _), (y, _)| rank(x.kind).cmp(&rank(y.kind)).then(size_of(&y.name).total_cmp(&size_of(&x.name))));
    let table_action = mix.iter().find(|m| m.1 == d.action).map_or_else(|| d.action.to_string(), |m| m.0.name.clone());
    let mix: Vec<Mixed> = mix.into_iter().map(|m| m.0).collect();
    let pot_odds = call.and_then(|c| c.pot_odds).or_else(|| {
        let (pot, call) = (d.table.pot_bb?, d.table.to_call_bb.filter(|c| *c > 0.0)?);
        Some(call / (pot + call))
    });
    let spot_label = format!("{} · {}", cap(d.street.name()), d.spot);
    let cut = |x: Option<f64>| x.and_then(r3);
    Some(Item {
        id, hand: d.hand.into(), date: d.date.into(), street: d.street, spot: d.spot.into(), spot_label, seat, villain, cards: d.cards.into(), class: d.class.into(),
        board: d.table.board.clone(), pot_bb: cut(d.table.pot_bb), to_call_bb: cut(d.table.to_call_bb), behind_bb: cut(d.table.behind_bb),
        big_blind: bb, ante: replay.and_then(|r| r.ante), ante_type: replay.and_then(|r| r.ante_type), small_blind: replay.and_then(|r| r.small_blind),
        players: replay.map_or(0, |r| r.positions.len()), line,
        choices: mix.iter().map(|m| Choice { name: m.name.clone(), kind: m.kind }).collect(),
        table: Played { action: table_action, loss_bb: d.loss_bb, verdict: d.verdict.into() }, open,
        answer: Answer {
            mix, equity: call.and_then(|c| c.equity), eqr: call.and_then(|c| c.eqr), pot_odds: pot_odds.map(|x| (x * 1e6).round() / 1e6),
            units: if before_the_flop && edge.is_none() { "prizes" } else { "bb" }.into(),
        },
        key: String::new(),
        quality: decision.quality(),
    })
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
fn key_of(by: &str, d: &Decision, item: &Item) -> String {
    match (by, d.common().line) {
        ("class", _) => item.class.clone(),
        ("street", _) => cap(item.street.name()),
        ("line", Some(line)) => format!("{} {line}", cap(item.street.name())),
        ("position", _) if item.villain.is_empty() => item.seat.clone(),
        ("position", _) => format!("{} vs {}", item.seat, item.villain),
        _ => item.spot_label.clone(),
    }
}

/// The two best EVs within `close` bb of each other.
fn is_close(item: &Item, close: f64) -> bool {
    let mut evs: Vec<f64> = item.answer.mix.iter().filter_map(|m| m.ev_bb).collect();
    evs.sort_by(|a, b| b.total_cmp(a));
    evs.len() >= 2 && evs[0] - evs[1] <= close
}

/// Decisions of one kind, by what they cost.
#[derive(Serialize)]
struct Leak {
    key: String,
    decisions: usize,
    misses: usize,
    loss_bb: Option<f64>,
    loss_per_decision: Option<f64>,
}

pub fn round(args: &Value) -> Result<Output, String> {
    let a: RoundArgs = crate::parse(args)?;
    let by = a.by.as_deref().unwrap_or("spot");
    if !BYS.contains(&by) {
        return Err(format!("by: one of {}", BYS.join(", ")));
    }
    let n = a.hands.unwrap_or(12).clamp(1, 200);
    let close = a.close_bb.unwrap_or(0.3);
    let decisions = a.review.decisions()?;
    let replays: HashMap<&str, &Replay> = a.review.replays.iter().map(|r| (r.hand.as_str(), r)).collect();
    // Every drillable decision, with its key and whether it was a miss at the table.
    let mut per_hand: HashMap<String, usize> = HashMap::new();
    let mut all: Vec<(bool, Item)> = Vec::new();
    let mut skipped = 0;
    for d in &decisions {
        let hand = d.common().hand;
        let k = per_hand.entry(hand.to_string()).or_default();
        let id = format!("{hand}:{k}");
        *k += 1;
        match item_of(d, id, replays.get(hand).copied()) {
            Some(mut item) => {
                item.key = key_of(by, d, &item);
                all.push((d.missed(), item));
            }
            None => skipped += 1,
        }
    }
    // The leaks: decisions, misses and EV lost by key, worst first.
    let mut groups: BTreeMap<String, (usize, usize, f64)> = BTreeMap::new();
    let lost = |x: &Item| x.table.loss_bb.unwrap_or(0.0);
    for (miss, item) in &all {
        let e = groups.entry(item.key.clone()).or_default();
        e.0 += 1;
        e.1 += *miss as usize;
        e.2 += lost(item);
    }
    let mut leaks: Vec<Leak> = groups.into_iter().map(|(key, (n, misses, l))| Leak { key, decisions: n, misses, loss_bb: r3(l), loss_per_decision: r3(l / n as f64) }).collect();
    leaks.sort_by(|x, y| y.loss_bb.unwrap_or(0.0).total_cmp(&x.loss_bb.unwrap_or(0.0)).then(y.misses.cmp(&x.misses)));

    let mut rng = Mix(a.seed.unwrap_or(1));
    let mut items: Vec<&Item> = if let Some(only) = &a.only {
        let mut v: Vec<&Item> = only.iter().filter_map(|id| all.iter().map(|x| &x.1).find(|x| x.id == *id)).collect();
        rng.shuffle(&mut v);
        v
    } else {
        let pool = || all.iter().filter(|x| a.leak.as_deref().is_none_or(|l| x.1.key == l)).filter(|x| !a.close_only.unwrap_or(false) || is_close(&x.1, close));
        let mut misses: Vec<&Item> = pool().filter(|x| x.0).map(|x| &x.1).collect();
        let mut right: Vec<&Item> = pool().filter(|x| !x.0).map(|x| &x.1).collect();
        // Worst misses first when there are more than fit, then shuffled.
        misses.sort_by(|x, y| lost(y).total_cmp(&lost(x)));
        rng.shuffle(&mut right);
        let mix_right = a.mix_right.unwrap_or(true);
        let want_misses = if mix_right { n - n / 3 } else { n };
        let take_m = want_misses.min(misses.len());
        let take_r = (n - take_m).min(if mix_right { right.len() } else { 0 });
        let take_m = (n - take_r).min(misses.len());
        let mut v: Vec<&Item> = misses[..take_m].iter().chain(&right[..take_r]).copied().collect();
        rng.shuffle(&mut v);
        v
    };
    items.truncate(n.max(a.only.as_ref().map_or(0, Vec::len)));
    let text = format!(
        "{} leaks by {by}; {} hands dealt{}\n{}",
        leaks.len(),
        items.len(),
        a.leak.as_deref().map(|l| format!(" from {l}")).unwrap_or_default(),
        leaks.iter().take(10).map(|l| format!("  {:<36} {}/{} {} bb\n", l.key, l.misses, l.decisions, json!(l.loss_bb))).collect::<String>()
    );
    let mut out = Output { json: json!({"by": by, "leaks": leaks, "items": items, "drillable": all.len(), "skipped": skipped}), text };
    Quality::worst_of(items.iter().map(|i| (i.id.clone(), i.quality.clone()))).put(&mut out.json, &mut out.text);
    Ok(out)
}

pub fn grade(args: &Value) -> Result<Output, String> {
    let a: GradeArgs = crate::parse(args)?;
    let mut item: Item = theta_runtime::words::part(&a.item).map_err(|e| format!("item: a practice_round item with its answer ({e})"))?;
    let mix = std::mem::take(&mut item.answer.mix);
    let pick = match &a.choice {
        Value::Number(x) => x.as_u64().map(|i| i as usize).filter(|&i| i < mix.len()).ok_or_else(|| format!("choice: 0 to {}", mix.len().saturating_sub(1)))?,
        Value::String(t) => mix.iter().position(|m| m.name.eq_ignore_ascii_case(t.trim())).ok_or_else(|| {
            format!("no choice \"{t}\"; the choices: {}", mix.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join(", "))
        })?,
        _ => return Err("choice: an index or a name".into()),
    };
    let freqs: Vec<f64> = mix.iter().map(|m| m.frequency.unwrap_or(0.0)).collect();
    let evs: Vec<f64> = mix.iter().map(|m| m.ev_bb.unwrap_or(f64::NAN)).collect();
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
    // In words: what Theta does, most aggressive first ("raises r50 27.6% of the time, calls 72.4% of the time").
    let theta_does: Vec<String> = mix.iter().zip(&freqs).filter(|x| *x.1 >= crate::tolerances::WORTH_SAYING).map(|(m, x)| format!("{} {:.1}% of the time", m.name, x * 100.0)).collect();
    let text = format!(
        "{}: {} ({}) · Theta: {}{}\n",
        item.cards,
        mix[pick].name,
        if as_theta { "as Theta".to_string() } else { format!("miss{}", counted.map(|c| format!(", {:.2} bb", c)).unwrap_or_default()) },
        theta_does.join(", "),
        hand_ev.map(|e| format!(" · EV {e:+.2} bb")).unwrap_or_default()
    );
    let graded = Graded {
        id: item.id, pick, picked: mix[pick].name.clone(), best, best_name: mix[best].name.clone(), verdict: verdict.into(), as_theta,
        loss_bb: counted.and_then(r3), ev_loss_bb: loss.and_then(r3), frequency: mix[pick].frequency,
        mix: mix.into_iter().enumerate().map(|(j, of)| Cost { of, cost_bb: if has_ev { r3((evs[best] - evs[j]).max(0.0)) } else { None }, best: j == best, picked: j == pick }).collect(),
        theta_does, ev_bb: hand_ev.and_then(r3), equity: item.answer.equity, eqr: item.answer.eqr, pot_odds: item.answer.pot_odds,
        table: item.table, spot_label: item.spot_label, cards: item.cards, too_close: counted.is_some_and(|c| item.quality.too_close(c)),
    };
    let mut out = Output { json: json!(graded), text };
    item.quality.put(&mut out.json, &mut out.text);
    Ok(out)
}

pub fn score(args: &Value) -> Result<Output, String> {
    let a: ScoreArgs = crate::parse(args)?;
    // The first answer of each hand counts (trying again does not).
    let mut seen = std::collections::HashSet::new();
    let first: Vec<&Graded> = a.answers.iter().filter(|x| seen.insert(x.id.as_str())).collect();
    let done = first.len();
    let right = first.iter().filter(|x| x.as_theta).count();
    let loss: f64 = first.iter().filter_map(|x| x.loss_bb).sum();
    let table: f64 = first.iter().filter_map(|x| x.table.loss_bb).sum();
    let misses: Vec<&str> = first.iter().filter(|x| !x.as_theta).map(|x| x.id.as_str()).collect();
    let mut by_spot: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for x in &first {
        let e = by_spot.entry(x.spot_label.clone()).or_default();
        e.0 += 1;
        e.1 += x.as_theta as usize;
    }
    let by_spot: Vec<Value> = by_spot.into_iter().map(|(k, (n, r))| json!({"spot": k, "done": n, "as_theta": r})).collect();
    let share = if done > 0 { r3(right as f64 / done as f64) } else { None };
    let json = json!({"done": done, "as_theta": right, "misses": done - right, "share": share, "loss_bb": r3(loss), "table_loss_bb": r3(table), "miss_ids": misses, "by_spot": by_spot});
    let text = format!("{right} of {done} as Theta · {loss:.2} bb lost · {table:.2} bb at the table\n");
    Ok(Output { json, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up review: two postflop decisions (one miss, one right) and a preflop push fold.
    fn review() -> Value {
        let seats = |stacks: &[f64]| stacks.iter().enumerate().map(|(i, x)| json!({"name": "", "seat": i, "stack": x})).collect::<Vec<_>>();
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
                {"hand": "h1", "hero": 1, "positions": ["BTN", "BB"], "big_blind": 100.0, "players": seats(&[4000.0, 4000.0]),
                 "actions": [{"street": 0, "player": 0, "action": "raise", "verb": "raise", "amount": 220.0}, {"street": 0, "player": 1, "action": "call", "verb": "call", "amount": 120.0}]},
                {"hand": "h2", "hero": 1, "positions": ["BTN", "BB"], "big_blind": 100.0, "players": seats(&[4000.0, 4000.0]),
                 "actions": [{"street": 0, "player": 0, "action": "raise", "verb": "raise", "amount": 220.0}, {"street": 0, "player": 1, "action": "call", "verb": "call", "amount": 120.0}]},
                {"hand": "h3", "hero": 2, "positions": ["CO", "U9", "BTN", "SB", "BB"], "big_blind": 100.0, "players": seats(&[0.0, 0.0, 700.0, 0.0, 0.0]),
                 "actions": [{"street": 0, "player": 0, "action": "fold", "verb": "fold"}, {"street": 0, "player": 1, "action": "fold", "verb": "fold"}, {"street": 0, "player": 2, "action": "fold", "verb": "fold"}]},
            ],
        })
    }

    /// A review comes from outside: a decision without a name Practice needs, or with it misspelled, is refused with its place, not dealt with nothing there.
    #[test]
    fn a_missing_or_misspelled_name_is_refused() {
        for (i, names) in [(0, vec!["street", "spot", "action", "best", "mix", "loss_bb", "verdict", "table", "cards"]), (2, vec!["street", "action", "best", "verdict", "table"])] {
            for name in names {
                for misspelled in [false, true] {
                    let mut r = review();
                    let d = r["decisions"][i].as_object_mut().unwrap();
                    let x = d.remove(name).unwrap();
                    if misspelled {
                        d.insert(format!("{name}x"), x);
                    }
                    let refused = round(&json!({"review": r})).err();
                    assert!(refused.as_ref().is_some_and(|e| e.starts_with(&format!("review.decisions[{i}]: missing field `{name}`"))), "{i} {name}: {refused:?}");
                }
            }
        }
        assert_eq!(round(&json!({"review": {}})).unwrap_err(), "review: a my_hands result (no decisions)");
        let mut item = round(&json!({"review": review()})).unwrap().json["items"][0].clone();
        item["answer"].as_object_mut().unwrap().remove("mix");
        assert_eq!(grade(&json!({"item": item, "choice": 0})).unwrap_err(), "item: a practice_round item with its answer (answer: missing field `mix`)");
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
