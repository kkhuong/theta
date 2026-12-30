//! `my_hands`: review the hero's decisions in hand histories against theta's solves (after GTOpen's
//! My Hands; reimplemented).
//!
//! - Preflop: the push / call / overcall decisions of short stacks (`max_push_bb`) against the
//!   push/fold Nash ranges at the hand's stacks, blinds and antes (`review_hands`, HRC's Quick
//!   Analyze), with ICM when `payouts` are given, else chip EV. Deeper preflop decisions are
//!   counted in the stats but not graded (no full-tree solve per hand).
//! - Postflop, 2-way pots that reach the flop with both players behind: the flop is solved
//!   exactly (`postflop_solve` through the solve cache, a small tree, `accuracy` and
//!   `max_iterations` as the time budget) with ranges assumed from the preflop line (`ranges`:
//!   top shares by position and pot type, overridable), and the hero's line is followed through the
//!   tree (each bet mapped to the nearest size; the turn and river cards as dealt). Every hero
//!   decision is graded with Play's grading (`theta_preflop::grade`: the EV of the best action minus
//!   that of the action taken for the hero's exact combo; an action theta plays at least 10% of the
//!   time is part of its mix and counts 0). The walk stops where the line leaves the tree.
//! - Tournament hands under ICM (after GTOpen issue #216): with `payouts` (two prizes or more) the
//!   flop is solved with the payouts and the hand's stacks (`postflop_solve`'s `equity` and
//!   `table`; `postflop_icm`, on by default then, the owner 2026-12-16; `false` for chip EV), so the
//!   EVs and losses are prize money; `loss_bb` is the loss in big blinds at the pot's prize value
//!   per chip (`pot_value / pot`), and `loss` / `ev_loss` the prize amounts.
//!
//! - WHY at each graded postflop decision but a fold (`why`, on by default; GTOpen 1.49.0's idea): the hand's
//!   solve explains the hero's bet or raise, or after a check or call the bet the solve makes most there
//!   (`postflop_why` for the hero's combo, in bb).
//! - WHY against every other choice (`whys`; GTOpen 1.52.0's idea, e41e18efe): at each graded postflop decision,
//!   folds included, the hero's action against every other action the solve has there (a fold, or one the range
//!   takes at least 5 % of the time), each the exact split of the louder action's gain over the quieter one's
//!   (`postflop_why` with both actions; a call against a fold has the call parts), best first.
//! - ODDS (`odds`; GTOpen 1.53.0's idea, 532d02028): pot odds, the hero's equity, the call's EQR, MDF beside the
//!   solve's continue share, and for bets and raises that are bluffs with the hero's cards the folds a bluff needs
//!   beside how often the solve folds to it. Amounts are the hand's own, values the solve's; the call's sums close:
//!   (got - pot odds) x (pot + call) = EV(call) - EV(fold) exactly (docs/reference/my_hands_odds.md).
//! - A hand read twice (same site and number) is kept once (GTOpen 1.46.0's idea); `duplicates` counts the copies.
//! - Each replay ends with how the hand ended (`end`, GTOpen 1.48.0's idea; the text is read by
//!   `theta_history::ending`), and each postflop decision carries the hand's own sizes for Open in Postflop
//!   (`open.sizes`, GTOpen 1.47.0's idea). Ideas from GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0,
//!   commits 68f96874f, 204b6ce5a, 08da2c338, d48bed2f9, ba1d116a6); theta's own code (results/gtopen3_2026-12-17).
//!
//! The result: every graded decision, the mistakes worst first with their bb cost, leaks grouped
//! by street, spot and hand class, the hero's stats beside the solve's on the same decisions
//! (VPIP, PFR, 3-bet, c-bet, fold to a c-bet, ...), the loss by day, and each hand's replay data.

mod line;

use line::ROLES;
use theta_preflop::grade::grade;
use crate::Output;
use serde::Deserialize;
use theta_runtime::gains::Rule;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    payouts: Option<Vec<f64>>,
    #[serde(default)]
    max_push_bb: Option<f64>,
    #[serde(default)]
    postflop: Option<bool>,
    #[serde(default)]
    max_postflop: Option<usize>,
    #[serde(default)]
    accuracy: Option<f64>,
    #[serde(default)]
    accuracy_of: Option<Rule>,
    #[serde(default)]
    max_iterations: Option<u64>,
    #[serde(default)]
    ranges: Option<Map<String, Value>>,
    #[serde(default)]
    threads: Option<u64>,
    #[serde(default)]
    postflop_icm: Option<bool>,
    #[serde(default)]
    why: Option<bool>,
    /// "none": the postflop solves leave the folded players' cards random.
    #[serde(default)]
    bunching: Option<String>,
}

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "text": {"type": "string", "description": "Hand histories (any site import_hands reads). Give this or path."},
            "path": {"type": "string"},
            "payouts": {"type": "array", "items": {"type": "number"}, "description": "Prizes from first place down: preflop push/fold decisions are graded with ICM (loss in prize units, loss_bb in big blinds at what the hand's blinds and antes are worth in prizes, prizes_per_bb). Default chip EV."},
            "max_push_bb": {"type": "number", "default": 15, "description": "Grade preflop push/call decisions up to this effective stack (bb)."},
            "postflop": {"type": "boolean", "default": true, "description": "Solve 2-way flops and grade the hero's postflop decisions."},
            "max_postflop": {"type": "integer", "default": 12, "description": "At most this many postflop spots are solved (the most recent hands first)."},
            "accuracy_of": crate::accuracy::schema(),
            "accuracy": {"type": "number", "default": 1.5, "description": "Postflop solves: % of the pot."},
            "max_iterations": {"type": "integer", "default": 200, "description": "Postflop solves: iterations at most (the time budget)."},
            "ranges": {"type": "object", "description": "Assumed flop ranges, top shares of hands (0..1) by role: open_early, open_middle, open_late, open_sb, call_open, defend_bb, three_bet, call_three_bet, four_bet, limp; or a range text for any of them. Defaults: 0.15, 0.22, 0.42, 0.40, 0.14, 0.40, 0.08, 0.14, 0.03, 0.35. A player's last preflop action decides the role (an opener who calls a 3-bet has call_three_bet). Roles without a default, whose pots are graded only when you give the range: check_bb (big blind of a limped pot), raise_limpers, limp_call, limp_raise, call_four_bet, five_bet, call_five_bet."},
            "threads": {"type": "integer"},
            "bunching": {"type": "string", "enum": ["none"], "description": "none: solve the flops as if the folded players' cards were random. Left out: the hand says who folded, so their folds (theta's 8-max charts at the nearest depth: GTO Wizard ChipEV, BB ante 1bb) weight the solve (postflop_solve's bunching, method marginal), except where the charts have no such line: a limped pot (the blinds' aside), a player who folded after putting chips in, a dead small blind, an opener with more than 7 players behind. Seats that folded to a 3-bet folded nearly everything and are left out. postflop_bunching counts both."},
            "why": {"type": "boolean", "default": true, "description": "At each graded postflop decision but a fold, explain the bet (postflop_why on the hand's solve, for the hero's own combo): what the bet or raise gains over the check or call (value, bluff, denial, draw = called by better) and what it costs (pays, bloat, raised, lost), in bb, with the kinds of hand each part comes from. The hero's bet or raise is explained; after a check or call, the bet or raise the solve makes most there. Adds about one best-response walk per decision."},
            "postflop_icm": {"type": "boolean", "description": "Tournament hands: grade the postflop decisions under ICM too. Default: true when payouts (two prizes or more) are given, else false (true without payouts is refused); false grades postflop in chip EV. Each flop is solved with the payouts and the hand's stacks (the two players' chips behind, everyone else's stack at the table), so a mistake costs prize money: loss in prize units, and loss_bb its big-blind equivalent at what the pot's chips are worth in prizes (pot_value / pot)."},
        }
    })
}

const STREETS: [&str; 3] = ["flop", "turn", "river"];

/// Prize units to 6 decimals (payouts may be shares of 1).
fn r6(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1e6).round() / 1e6)
    } else {
        Value::Null
    }
}

fn r3(x: f64) -> Value {
    if x.is_finite() {
        json!((x * 1000.0).round() / 1000.0)
    } else {
        Value::Null
    }
}

/// A player's flop range text for a role: a range given, or the top share by theta's ranking. An error for a role with
/// neither: a pot is never graded against a range that does not fit its line.
fn role_range(a: &Args, role: &str) -> Result<String, String> {
    let given = a.ranges.as_ref().and_then(|m| m.get(role));
    if let Some(Value::String(t)) = given {
        return Ok(t.clone());
    }
    let share = given.and_then(Value::as_f64).or_else(|| ROLES.iter().find(|r| r.0 == role).and_then(|r| r.1)).ok_or_else(|| format!("no range for {role}"))?;
    let r = crate::host::call("range", &json!({"range": "", "fill": share}))?;
    r.json["notation"].as_str().map(str::to_string).ok_or_else(|| "range".into())
}

/// The class name ("AKs") of two cards "AhKd".
fn class_of(cards: &str) -> String {
    let c: Vec<char> = cards.chars().collect();
    if c.len() != 4 {
        return String::new();
    }
    const R: &str = "23456789TJQKA";
    let (a, b) = (R.find(c[0]).unwrap_or(0), R.find(c[2]).unwrap_or(0));
    let (hi, lo) = if a >= b { (c[0], c[2]) } else { (c[2], c[0]) };
    if a == b {
        format!("{hi}{lo}")
    } else {
        format!("{hi}{lo}{}", if c[1] == c[3] { 's' } else { 'o' })
    }
}

fn position_name(i: usize, n: usize, skip_sb: bool) -> &'static str {
    // Preflop action order: ..., BTN, SB, BB (no SB when it is dead).
    if n == 2 {
        return if i == 0 { "BTN" } else { "BB" };
    }
    let before_bb = n - 1 - i;
    match before_bb + usize::from(skip_sb && before_bb > 0) {
        0 => "BB",
        1 => "SB",
        2 => "BTN",
        3 => "CO",
        4 => "HJ",
        5 => "LJ",
        _ => "EP",
    }
}

/// What happened preflop, for the stats and the flop ranges.
#[derive(Default, Clone)]
struct Preflop {
    /// Chips each player has put in by the end of preflop (blinds included, antes not).
    invested: Vec<f64>,
    folded: Vec<bool>,
    raises: usize,
    last_raiser: Option<usize>,
    /// Per player: voluntarily put chips in, raised, 3-bet, had the chance to 3-bet.
    vpip: Vec<bool>,
    pfr: Vec<bool>,
    three_bet: Vec<bool>,
    three_bet_chance: Vec<bool>,
    /// Each player's role: what the last preflop action says about the range (`line::ROLES`).
    role: Vec<Option<&'static str>>,
}

/// The hand was played with a dead small blind.
fn dead_sb(h: &Value) -> bool {
    h["skip_sb"].as_bool().unwrap_or(false)
}

fn preflop(h: &Value) -> Preflop {
    let n = h["players"].as_array().map_or(0, |p| p.len());
    let bb = h["big_blind"].as_f64().unwrap_or(1.0);
    let sb = h["small_blind"].as_f64().unwrap_or(0.0);
    let mut p = Preflop { invested: vec![0.0; n], folded: vec![false; n], vpip: vec![false; n], pfr: vec![false; n], three_bet: vec![false; n], three_bet_chance: vec![false; n], role: vec![None; n], ..Default::default() };
    if n >= 2 {
        if !dead_sb(h) {
            p.invested[n - 2] = sb;
        }
        p.invested[n - 1] = bb;
    }
    let mut limped = false;
    for a in h["actions"].as_array().into_iter().flatten().filter(|a| a["street"] == 0) {
        let i = a["player"].as_u64().unwrap_or(0) as usize;
        if i >= n {
            continue;
        }
        let amount = a["amount"].as_f64().unwrap_or(0.0);
        if p.raises == 1 && p.last_raiser != Some(i) {
            p.three_bet_chance[i] = true;
        }
        match a["action"].as_str().unwrap_or("") {
            "fold" => p.folded[i] = true,
            "call" => {
                p.invested[i] += amount;
                p.vpip[i] = true;
                p.role[i] = Some(line::call_role(p.raises, p.role[i], position_name(i, n, dead_sb(h)) == "BB"));
                limped |= p.raises == 0;
            }
            "raise" | "bet" => {
                p.invested[i] = amount;
                p.vpip[i] = true;
                p.pfr[i] = true;
                if p.raises == 1 {
                    p.three_bet[i] = true;
                }
                p.role[i] = Some(line::raise_role(p.raises, p.role[i], limped, position_name(i, n, dead_sb(h))));
                p.raises += 1;
                p.last_raiser = Some(i);
            }
            _ => {}
        }
    }
    p
}

pub fn run(args: &Value) -> Result<Output, String> {
    let a: Args = crate::parse(args)?;
    if let Some(given) = &a.ranges {
        line::check_ranges(given)?;
    }
    let text = theta_history::view::source(a.text.clone(), a.path.as_deref())?;
    let imported = crate::host::call("import_hands", &json!({"text": text, "include_text": true}))?.json;
    let mut hands: Vec<Value> = imported["hands"].as_array().cloned().unwrap_or_default();
    // Graded postflop hands solved with the folded players' cards (""), and without, by reason.
    let mut bunched: BTreeMap<&'static str, usize> = BTreeMap::new();
    if hands.is_empty() {
        return Err("no hand could be read from the text (import_hands reads most sites)".into());
    }
    // A hand read twice (the same file dropped twice, or a newer export of the same tables) is kept once
    // (after GTOpen 1.46.0): the first copy stays, so no flop is solved twice.
    let duplicates = dedupe(&mut hands);
    // Preflop push/fold decisions (review_hands), chip EV unless payouts.
    let icm = a.payouts.as_ref().is_some_and(|p| p.len() > 1);
    if a.postflop_icm == Some(true) && !icm {
        return Err("postflop_icm needs payouts (at least two prizes)".into());
    }
    // The limits of a warning and a mistake are shares of the prizes; review_hands takes them in the unit of eq_diff.
    let prizes: f64 = a.payouts.as_ref().map_or(1.0, |p| p.iter().sum());
    let review = crate::host::call(
        "review_hands",
        &json!({"warning_percent": 0.1 * prizes, "mistake_percent": -0.2 * prizes, "text": text, "payouts": a.payouts.clone().unwrap_or(vec![1.0]), "max_effective_bb": a.max_push_bb.unwrap_or(15.0), "strict": false, "normalize": false}),
    )?
    .json;
    let reviewed: Vec<Value> = review["hands"].as_array().cloned().unwrap_or_default();
    let mut decisions: Vec<Value> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    if duplicates > 0 {
        notes.push(format!("{duplicates} hand{} read more than once, each kept once", if duplicates == 1 { " was" } else { "s were" }));
    }
    // Stats: hero's count and the solve's on the same graded decisions.
    let mut stats: BTreeMap<&str, (f64, f64)> = BTreeMap::new(); // name -> (hits, chances)
    let mut solve_stats: BTreeMap<&str, (f64, f64)> = BTreeMap::new();
    let bump = |m: &mut BTreeMap<&'static str, (f64, f64)>, k: &'static str, hit: f64| {
        let e = m.entry(k).or_insert((0.0, 0.0));
        e.0 += hit;
        e.1 += 1.0;
    };
    let mut replays = Vec::new();
    let mut postflop_done = 0usize;
    let max_post = a.max_postflop.unwrap_or(12);
    // Most recent first for the postflop budget.
    let mut order: Vec<usize> = (0..hands.len()).collect();
    order.sort_by(|&x, &y| hands[y]["date"].as_str().unwrap_or("").cmp(hands[x]["date"].as_str().unwrap_or("")));
    let mut post_ok = vec![false; hands.len()];
    // Short-stack preflop decisions that were no push and no call of one: reason -> hands.
    let mut not_push_fold: BTreeMap<&str, usize> = BTreeMap::new();
    for &k in &order {
        if a.postflop.unwrap_or(true) && postflop_done < max_post && two_way_flop(&hands[k]).is_some() {
            // A line without an assumed range is not graded (and uses none of the budget).
            if let Err(e) = flop_roles(&a, &hands[k]) {
                notes.push(format!("{}: postflop not graded: {e}", hands[k]["id"].as_str().unwrap_or("")));
                continue;
            }
            post_ok[k] = true;
            postflop_done += 1;
        }
    }
    for (k, h) in hands.iter().enumerate() {
        let Some(hero) = h["hero"].as_u64().map(|x| x as usize) else { continue };
        let n = h["players"].as_array().map_or(0, |p| p.len());
        let bb = h["big_blind"].as_f64().unwrap_or(1.0).max(crate::tolerances::NOT_ZERO);
        let id = h["id"].as_str().unwrap_or("").to_string();
        let date = h["date"].as_str().unwrap_or("").to_string();
        let cards = h["players"][hero]["cards"].as_str().unwrap_or("").to_string();
        let class = class_of(&cards);
        let pf = preflop(h);
        bump(&mut stats, "VPIP", pf.vpip[hero] as u8 as f64);
        bump(&mut stats, "PFR", pf.pfr[hero] as u8 as f64);
        if pf.three_bet_chance[hero] {
            bump(&mut stats, "3-bet", pf.three_bet[hero] as u8 as f64);
        }
        let mut hand_decisions = Vec::new();
        let mut not_graded: Option<&str> = None;
        // Preflop, push/fold.
        if let Some(r) = reviewed.iter().find(|r| r["id"].as_str() == Some(id.as_str())) {
            let push_fold = if ante_unsaid(h) { Err(ANTE_UNSAID) } else { line::push_fold_decision(h, hero, &antes(h)) };
            if let (Some(_), Err(reason)) = (r["eq_diff"].as_f64(), push_fold) {
                not_graded = Some(reason);
                *not_push_fold.entry(reason).or_default() += 1;
            } else if let Some(eq) = r["eq_diff"].as_f64() {
                // review_hands: eq_diff is what the play gained over the alternative, in prize units
                // (chip EV with payouts [1]: a share of all chips).
                let chips: f64 = h["players"].as_array().into_iter().flatten().map(|p| p["stack"].as_f64().unwrap_or(0.0)).sum();
                let loss_units = (-eq).max(0.0);
                // Under ICM the loss is prize money; in big blinds, what those chips are worth in the hand's own pot
                // (the rule of the postflop decisions).
                let per_bb = a.payouts.as_ref().filter(|_| icm).map(|p| {
                    let raiser = raisers(h).first().copied().filter(|&i| i != hero);
                    line::prizes_per_bb(h, p, hero, raiser.unwrap_or(if hero + 1 == n { n.saturating_sub(2) } else { n - 1 }), &posted(h)).unwrap_or(f64::NAN)
                });
                let loss_bb = per_bb.map_or(loss_units * chips / bb, |v| loss_units / v);
                let played = r["played"].as_bool().unwrap_or(false);
                let in_range = r["in_range"].as_bool().unwrap_or(false);
                let decision = r["decision"].as_str().unwrap_or("push");
                bump(&mut stats, if decision == "push" { "Push (short)" } else { "Call a push" }, played as u8 as f64);
                bump(&mut solve_stats, if decision == "push" { "Push (short)" } else { "Call a push" }, in_range as u8 as f64);
                hand_decisions.push(json!({
                    "hand": id, "date": date, "street": "preflop", "spot": if decision == "push" { "push or fold" } else { "call a push" },
                    "position": position_name(hero, n, dead_sb(h)), "cards": cards, "class": class,
                    "action": if played { decision } else { "fold" }, "best": if in_range { decision } else { "fold" },
                    "verdict": r["verdict"], "loss_bb": r3(loss_bb), "loss": if icm { r6(loss_units) } else { r3(loss_bb) }, "units": if icm { "prizes" } else { "bb" },
                    "prizes_per_bb": per_bb.map(r6),
                    "range": r["range"],
                    // For Practice (practice.rs): what the play gained over the other action in bb (negative: lost; chip EV
                    // only, null under ICM), and the hero's preflop action as the table had it (index in the hand).
                    "edge_bb": r3(if icm { f64::NAN } else { eq * chips / bb }),
                    "table": {"board": "", "at": h["actions"].as_array().and_then(|v| v.iter().position(|x| x["street"].as_u64() == Some(0) && x["player"].as_u64() == Some(hero as u64)))},
                }));
            }
        }
        // Postflop, 2-way.
        if post_ok[k] {
            match postflop_review(&a, h, hero, &pf, &mut stats, &mut solve_stats) {
                Ok((list, said)) => {
                    let why = match two_way_flop(h).map(|two| folded_charts(h, &pf, two)) {
                        _ if a.bunching.is_some() => "asked for",
                        Some(Err(why)) => why,
                        _ => "",
                    };
                    *bunched.entry(why).or_default() += 1;
                    hand_decisions.extend(list.into_iter().map(|mut d| {
                        d["hand"] = json!(id);
                        d["date"] = json!(date);
                        d["cards"] = json!(cards);
                        d["class"] = json!(class);
                        d
                    }));
                    notes.extend(said.into_iter().map(|n| format!("{id}: {n}")));
                }
                Err(e) => notes.push(format!("{id}: postflop not graded: {e}")),
            }
        }
        let loss: f64 = hand_decisions.iter().filter_map(|d| d["loss_bb"].as_f64()).sum();
        let positions: Vec<&str> = (0..n).map(|i| position_name(i, n, dead_sb(h))).collect();
        replays.push(json!({"hand": id, "date": date, "cards": cards, "class": class, "position": position_name(hero, n, dead_sb(h)),
                            "players": h["players"], "positions": positions, "hero": hero, "actions": replay_actions(h), "board": h["board"],
                            "big_blind": bb, "small_blind": h["small_blind"], "ante": h["ante"], "ante_type": h["ante_type"], "loss_bb": r3(loss),
                            "decisions": hand_decisions.len(), "preflop_not_graded": not_graded, "end": ending(h)}));
        decisions.extend(hand_decisions);
    }
    for (reason, hands) in &not_push_fold {
        notes.push(format!("preflop not graded in {hands} short-stack hand{}: {reason} (only pushes, and calls and folds facing one, are graded)", if *hands == 1 { "" } else { "s" }));
    }
    // Mistakes, worst first.
    let mut mistakes: Vec<Value> = decisions.iter().filter(|d| d["loss_bb"].as_f64().is_some_and(|x| x > crate::tolerances::LOSES) || d["verdict"] == "mistake").cloned().collect();
    mistakes.sort_by(|x, y| y["loss_bb"].as_f64().unwrap_or(0.0).total_cmp(&x["loss_bb"].as_f64().unwrap_or(0.0)));
    // Leaks: grouped by street, spot and hand class.
    let group = |key: &dyn Fn(&Value) -> String| -> Vec<Value> {
        let mut m: BTreeMap<String, (usize, usize, f64)> = BTreeMap::new();
        for d in &decisions {
            let e = m.entry(key(d)).or_default();
            e.0 += 1;
            let l = d["loss_bb"].as_f64().unwrap_or(0.0);
            if l > crate::tolerances::LOSES {
                e.1 += 1;
            }
            e.2 += l;
        }
        let mut v: Vec<Value> = m.into_iter().map(|(k, (n, bad, l))| json!({"key": k, "decisions": n, "mistakes": bad, "loss_bb": r3(l), "loss_per_decision": r3(l / n as f64)})).collect();
        v.sort_by(|x, y| y["loss_bb"].as_f64().unwrap_or(0.0).total_cmp(&x["loss_bb"].as_f64().unwrap_or(0.0)));
        v
    };
    let leaks = json!({
        "street": group(&|d| d["street"].as_str().unwrap_or("").to_string()),
        "spot": group(&|d| format!("{} {}", d["street"].as_str().unwrap_or(""), d["spot"].as_str().unwrap_or(""))),
        "line": group(&|d| d["line"].as_str().map(|l| format!("{} {l}", d["street"].as_str().unwrap_or(""))).unwrap_or_else(|| d["spot"].as_str().unwrap_or("").to_string())),
        "class": group(&|d| d["class"].as_str().unwrap_or("").to_string()),
        "position": group(&|d| d["position"].as_str().unwrap_or("").to_string()),
    });
    // Trend: loss per day, per 100 hands.
    let mut days: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    for r in &replays {
        let day = r["date"].as_str().unwrap_or("").get(..10).unwrap_or("").to_string();
        let e = days.entry(day).or_default();
        e.0 += 1;
        e.1 += r["loss_bb"].as_f64().unwrap_or(0.0);
    }
    let trend: Vec<Value> = days.into_iter().map(|(d, (n, l))| json!({"day": d, "hands": n, "loss_bb": r3(l), "loss_per_100": r3(l / n as f64 * 100.0)})).collect();
    let stat_rows: Vec<Value> = stats
        .iter()
        .map(|(k, (hit, n))| {
            let solve = solve_stats.get(k);
            json!({"stat": k, "you": r3(hit / n), "chances": n, "solve": solve.map(|(h2, n2)| r3(h2 / n2)), "solve_chances": solve.map(|x| x.1)})
        })
        .collect();
    let total_loss: f64 = decisions.iter().filter_map(|d| d["loss_bb"].as_f64()).sum::<f64>() + 0.0; // (nothing lost is 0, not -0)
    let mut text = format!(
        "{} hands, {} decisions graded ({} postflop spots solved), {} mistakes, {:.2} bb lost in all ({:.2} bb / 100 hands)\n",
        hands.len(),
        decisions.len(),
        postflop_done,
        mistakes.len(),
        total_loss,
        per_100(total_loss, &replays)
    );
    for m in mistakes.iter().take(10) {
        text.push_str(&format!(
            "  {:<14} {:<7} {:<5} {:<24} {} instead of {}: {:.2} bb\n",
            m["hand"].as_str().unwrap_or(""),
            m["street"].as_str().unwrap_or(""),
            m["class"].as_str().unwrap_or(""),
            m["spot"].as_str().unwrap_or(""),
            m["action"].as_str().unwrap_or(""),
            m["best"].as_str().unwrap_or(""),
            m["loss_bb"].as_f64().unwrap_or(0.0)
        ));
    }
    for s in &stat_rows {
        text.push_str(&format!("  {:<14} you {:>5.1}%  solve {}\n", s["stat"].as_str().unwrap_or(""), s["you"].as_f64().unwrap_or(0.0) * 100.0, s["solve"].as_f64().map(|x| format!("{:.1}%", x * 100.0)).unwrap_or("-".into())));
    }
    Ok(Output {
        json: json!({"hands": hands.len(), "duplicates": duplicates, "graded": decisions.len(), "postflop_solved": postflop_done, "loss_bb": r3(total_loss),
                     "loss_per_100": r3(per_100(total_loss, &replays)), "decisions": decisions, "mistakes": mistakes,
                     "leaks": leaks, "stats": stat_rows, "trend": trend, "replays": replays, "notes": notes,
                     "postflop_bunching": {"marginal": bunched.get("").copied().unwrap_or(0), "none": bunched.iter().filter(|(k, _)| !k.is_empty()).map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>()},
                     "ranges_note": "postflop ranges are assumed from the preflop line (ranges argument), not solved"}),
        text,
    })
}

/// Why a hand is not graded: its pot is not known.
const ANTE_UNSAID: &str = "the hand does not say who posted its ante";

fn ante_unsaid(h: &Value) -> bool {
    h["ante"].as_f64().is_some_and(|x| x > 0.0) && h["ante_type"].is_null() && !h["antes"].is_array()
}

/// The ante each player posted, none where the hand does not say who did ([`ante_unsaid`]): every player's, or the big blind's alone (`ante_type`), and no more than the stack; a big
/// blind who posts the blind first has the ante from what is left.
fn antes(h: &Value) -> Vec<f64> {
    let n = h["players"].as_array().map_or(0, |p| p.len());
    if let Some(posted) = h["antes"].as_array().filter(|a| a.len() == n) {
        return posted.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect();
    }
    let ante = h["ante"].as_f64().unwrap_or(0.0);
    let stack = |i: usize| h["players"][i]["stack"].as_f64().unwrap_or(0.0);
    let blind = h["big_blind"].as_f64().unwrap_or(0.0);
    (0..n)
        .map(|i| match h["ante_type"].as_str() {
            None => 0.0,
            Some("regular") => ante.min(stack(i)),
            Some(_) if i + 1 != n => 0.0,
            Some("bb_blind_first") => ante.min((stack(i) - blind).max(0.0)),
            Some(_) => ante.min(stack(i)),
        })
        .collect()
}

/// The two players who see the flop 2-way with chips behind, with the hero among them:
/// (oop, ip) in the hand's player indexes.
fn two_way_flop(h: &Value) -> Option<(usize, usize)> {
    let hero = h["hero"].as_u64()? as usize;
    let n = h["players"].as_array()?.len();
    let pf = preflop(h);
    let antes = antes(h);
    let live: Vec<usize> = (0..n).filter(|&i| !pf.folded[i]).collect();
    if live.len() != 2 || !live.contains(&hero) || ante_unsaid(h) {
        return None;
    }
    if h["board"].as_array().is_none_or(|b| b.is_empty()) {
        return None;
    }
    for &i in &live {
        let stack = h["players"][i]["stack"].as_f64().unwrap_or(0.0);
        if stack - antes[i] - pf.invested[i] <= theta_runtime::amount::CHIPS_APART {
            return None;
        }
    }
    let post = |i: usize| theta_preflop::betting::postflop_place(n, dead_sb(h), i);
    let (a, b) = (live[0], live[1]);
    Some(if post(a) < post(b) { (a, b) } else { (b, a) })
}

/// The flop's two players' roles (OOP, IP), an error naming the player whose line has no range.
fn flop_roles(a: &Args, h: &Value) -> Result<(&'static str, &'static str), String> {
    let (oop, ip) = two_way_flop(h).ok_or("not a 2-way flop")?;
    let n = h["players"].as_array().map_or(0, |p| p.len());
    let pf = preflop(h);
    let role = |i: usize| -> Result<&'static str, String> {
        // A player still in who never put chips in on purpose is the big blind of a limped pot.
        let (name, share, did) = *ROLES.iter().find(|r| r.0 == pf.role[i].unwrap_or("check_bb")).ok_or("unknown role")?;
        if share.is_none() && !a.ranges.as_ref().is_some_and(|m| m.contains_key(name)) {
            return Err(format!("no range for this line: the {} {did} (ranges.{name} gives one)", position_name(i, n, dead_sb(h))));
        }
        Ok(name)
    };
    Ok((role(oop)?, role(ip)?))
}

/// The folded players of a hand that saw the flop 2-way, as postflop_solve's `bunching`: theta's 8-max charts for the
/// hand's preflop line, at the depth of the shorter of the two left. An error says why the charts know none of the folds.
fn folded_charts(h: &Value, pf: &Preflop, two: (usize, usize)) -> Result<Value, &'static str> {
    if theta_preflop::compat::hrc() { Err("HRC mode") } else { charts_of_line(h, pf, two) }
}

/// The spot's `bunching` where [`folded_charts`] has none: off, with the reason (an opened spot must not read as if the user
/// had turned it off).
fn none_said(why: &str) -> Value {
    use crate::spots::bunching::{none_because, NOBODY};
    if why == NOBODY { json!(NOBODY) } else { none_because(why) }
}

/// [`folded_charts`] in every mode.
fn charts_of_line(h: &Value, pf: &Preflop, (oop, ip): (usize, usize)) -> Result<Value, &'static str> {
    let n = pf.folded.len();
    if n == 2 {
        return Err("nobody folded");
    }
    // Counted back from the BB, as the charts' seats; a dead small blind keeps its place, empty.
    let dead = dead_sb(h);
    let seat = |i: usize| {
        let back = n - 1 - i + usize::from(dead && i < n - 1);
        (back < 9).then(|| theta_postflop::bunching::SEATS_9MAX[8 - back])
    };
    let Some((a, b)) = seat(oop.min(ip)).zip(seat(oop.max(ip))) else {
        return Err("a player before the charts' first seat (U9)");
    };
    let stack = |i: usize| h["players"][i]["stack"].as_f64().unwrap_or(0.0) / h["big_blind"].as_f64().unwrap_or(1.0);
    let mut out = json!({"default": "8max", "players": n.min(9 - dead as usize), "in_pot": [a, b], "depth_bb": r3(stack(oop).min(stack(ip)))});
    if dead {
        out["dead_sb"] = json!(true);
    }
    // Who limped, raised first and 3-bet; who put chips in and folded (the charts do not know what those held).
    let raisers = raisers(h);
    let limped = h["actions"].as_array().into_iter().flatten().take_while(|x| x["street"] == 0 && !is_raise(x)).any(|x| x["action"] == "call");
    if limped {
        out["limped"] = json!(true);
    }
    for (k, i) in [("raiser", 0), ("three_bettor", 1)] {
        // (The same player twice: a 3-bet that was 4-bet by the opener has its own seat between.)
        if let Some(s) = raisers.get(i).and_then(|&p| seat(p)) {
            out[k] = json!(s);
        }
    }
    let left: Vec<&str> = (0..n).filter(|&i| pf.folded[i] && pf.vpip[i]).filter_map(seat).collect();
    if !left.is_empty() {
        out["left_out"] = json!(left);
    }
    if crate::spots::bunching::charts_know(&out) { Ok(out) } else { Err(crate::spots::bunching::ONLY_UNKNOWN) }
}

fn is_raise(action: &Value) -> bool {
    matches!(action["action"].as_str(), Some("raise" | "bet"))
}

/// The players who raised before the flop, in order, each once.
fn raisers(h: &Value) -> Vec<usize> {
    let mut out: Vec<usize> = vec![];
    for p in h["actions"].as_array().into_iter().flatten().filter(|a| a["street"] == 0 && is_raise(a)).filter_map(|a| a["player"].as_u64()) {
        if !out.contains(&(p as usize)) {
            out.push(p as usize);
        }
    }
    out
}

/// Ante and blind of each player, no more than the stack.
fn posted(h: &Value) -> Vec<f64> {
    let mut out = antes(h);
    let n = out.len();
    if n < 2 {
        return out;
    }
    let blinds = [(n - 1, h["big_blind"].as_f64().unwrap_or(0.0)), (n - 2, if dead_sb(h) { 0.0 } else { h["small_blind"].as_f64().unwrap_or(0.0) })];
    for (i, blind) in blinds {
        out[i] = (out[i] + blind).min(h["players"][i]["stack"].as_f64().unwrap_or(0.0));
    }
    out
}

fn postflop_review(
    a: &Args,
    h: &Value,
    hero: usize,
    pf: &Preflop,
    stats: &mut BTreeMap<&'static str, (f64, f64)>,
    solve_stats: &mut BTreeMap<&'static str, (f64, f64)>,
) -> Result<(Vec<Value>, Vec<String>), String> {
    if let Some(reason) = h["not_solvable"].as_str() {
        return Err(reason.into());
    }
    let (oop, ip) = two_way_flop(h).ok_or("not a 2-way flop")?;
    let bb = h["big_blind"].as_f64().unwrap_or(1.0);
    let n = h["players"].as_array().map_or(0, |p| p.len());
    let antes = antes(h);
    let pot = antes.iter().sum::<f64>() + pf.invested.iter().sum::<f64>();
    let behind = |i: usize| h["players"][i]["stack"].as_f64().unwrap_or(0.0) - antes[i] - pf.invested[i];
    let stack = behind(oop).min(behind(ip));
    let (oop_role, ip_role) = flop_roles(a, h)?;
    let board: Vec<String> = h["board"].as_array().into_iter().flatten().filter_map(|b| b.as_str().map(str::to_string)).collect();
    let flop = board.first().cloned().ok_or("no flop")?;
    let hero_cards = h["players"][hero]["cards"].as_str().ok_or("the hero's cards are unknown")?.to_string();
    let mut oop_range = role_range(a, oop_role)?;
    let mut ip_range = role_range(a, ip_role)?;
    // The hero's own combo is in his range whatever the assumption.
    if hero == oop {
        oop_range = format!("{oop_range},{hero_cards}");
    } else {
        ip_range = format!("{ip_range},{hero_cards}");
    }
    let mut spot = json!({
        "board": flop, "pot": pot, "stack": stack, "oop_range": oop_range, "ip_range": ip_range,
        "bets": {"flop": {"bet": "50", "raise": "a"}, "turn": {"bet": "70", "raise": "a"}, "river": {"bet": "70", "raise": "a"}},
        "cap": 2, "accuracy": a.accuracy.unwrap_or(1.5), "accuracy_of": a.accuracy_of.unwrap_or_default(), "max_iterations": a.max_iterations.unwrap_or(200),
    });
    if let Some(bb) = h["big_blind"].as_f64().filter(|b| *b > 0.0) {
        (spot["small_blind"], spot["big_blind"]) = (h["small_blind"].clone(), json!(bb));
        if h["ante"].is_number() {
            spot["ante"] = h["ante"].clone();
            if h["ante"].as_f64().is_some_and(|x| x > 0.0) {
                spot["ante_type"] = h["ante_type"].clone();
            }
        }
    }
    spot["bunching"] = if a.bunching.as_deref() == Some("none") { json!("none") } else { folded_charts(h, pf, (oop, ip)).unwrap_or_else(none_said) };
    // Under ICM (`postflop_icm`): the payouts and the table as the flop starts: the two players'
    // chips behind, everyone else's stack less what they put in (antes, blinds).
    let icm = a.postflop_icm.unwrap_or(true) && a.payouts.as_ref().is_some_and(|p| p.len() > 1);
    if icm {
        let others: Vec<f64> = (0..n)
            .filter(|&i| i != oop && i != ip)
            .map(|i| (h["players"][i]["stack"].as_f64().unwrap_or(0.0) - antes[i] - pf.invested[i]).max(0.0))
            .filter(|&s| s > 0.0)
            .collect();
        spot["equity"] = json!({"model": "icm", "payouts": a.payouts.clone().unwrap_or_default()});
        // Its own handle names (closed below), so these solves leave the postflop handle numbers
        // (`pf1`, `pf2`, ...) of other calls as they were.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        spot["handle"] = json!(format!("my-hands-icm-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        spot["table"] = json!({"stacks": [behind(oop), behind(ip)], "other_stacks": others});
    }
    if let Some(t) = a.threads {
        spot["threads"] = json!(t);
    }
    // A deep spot with wide ranges can be over the memory limit: then a smaller tree (one flop size,
    // check or all-in on the turn and river), noted in the decisions.
    let mut said: Vec<String> = Vec::new();
    let mut tree_note: Option<&str> = None;
    let solved = match crate::host::call("postflop_solve", &spot) {
        Err(e) if e.contains("memory limit") => {
            spot["bets"] = json!({"flop": {"bet": "50", "raise": ""}, "turn": {"bet": "a", "raise": ""}, "river": {"bet": "a", "raise": ""}});
            spot["cap"] = json!(1);
            // Said with every decision of the hand and in the notes: its bets were graded in this smaller tree.
            tree_note = Some(SMALL_TREE);
            said.push(SMALL_TREE.to_string());
            crate::host::call("postflop_solve", &spot)?
        }
        other => other?,
    };
    if let Some(w) = solved.json["run"]["bunching"]["warning"].as_str() {
        said.push(w.to_string());
    }
    let handle = solved.json["handle"].as_str().ok_or("no handle")?.to_string();
    // The spot to open in Postflop, without the handle of this private solve.
    if let Some(o) = spot.as_object_mut() {
        o.remove("handle");
    }
    // Prize units per chip of this pot (1: chip EV, the EVs are chips).
    let rate = if icm { solved.json["pot_value"].as_f64().filter(|v| *v > 0.0).ok_or("the ICM solve gave no pot value")? / pot } else { 1.0 };
    let close = || {
        let _ = crate::host::call("postflop_close", &json!({"handle": handle}));
    };
    // The sizes the hand was played with, for "Open in Postflop" (its bet sizing: these and the common ones).
    let sizes = hand_sizes(h, pot);
    let mut out = Vec::new();
    let mut path = "r:0".to_string();
    let mut street = 1;
    let mut line_words: Vec<String> = Vec::new();
    // The postflop actions so far in Theta's names (b33 (1.9bb), r50 (6.8bb), Call 1.9bb), with the street, for Practice.
    let mut line_names: Vec<Value> = Vec::new();
    let hero_pos = if hero == oop { "OOP" } else { "IP" };
    let aggressor = pf.last_raiser;
    let mut facing_cbet = false;
    // Chips each player has put in on the current street (history raises are street totals).
    let mut street_inv: BTreeMap<usize, f64> = BTreeMap::new();
    // Chips each player has put in since the flop, and the street's last bet or raise (who, chips it put in, a
    // raise, the street total it made), for ODDS.
    let mut post_inv: BTreeMap<usize, f64> = BTreeMap::new();
    let mut last_bet: Option<(usize, f64, bool, f64)> = None;
    let result = (|| -> Result<(), String> {
        for (at, act) in h["actions"].as_array().into_iter().flatten().enumerate().filter(|(_, x)| x["street"].as_u64().unwrap_or(0) >= 1) {
            let st = act["street"].as_u64().unwrap_or(1) as usize;
            while street < st {
                let card = board.get(street).ok_or("missing card")?.clone();
                path = format!("{path}:{card}");
                line_words.push(card);
                street += 1;
                street_inv.clear();
                last_bet = None;
            }
            let p = act["player"].as_u64().unwrap_or(0) as usize;
            let node = crate::host::call("postflop_node", &json!({"handle": handle, "line": path, "hands": p == hero}))?.json;
            if node["type"] != "decision" {
                return Err(format!("the tree ends before the hand did at {path}"));
            }
            let actions = node["actions"].as_array().cloned().unwrap_or_default();
            let kind = act["action"].as_str().unwrap_or("");
            let amount = act["amount"].as_f64().unwrap_or(0.0);
            let added_now = match kind {
                "raise" => amount - street_inv.get(&p).copied().unwrap_or(0.0),
                "bet" | "call" => amount,
                _ => 0.0,
            };
            // The hand's own action, in bb, and the tree action it is graded as.
            let aggressive_before = street_inv.values().any(|&x| x > 0.0);
            let played = played_text(kind, aggressive_before, added_now, act["all_in"].as_bool().unwrap_or(false), bb);
            let pick = pick_action(kind, added_now, act["all_in"].as_bool().unwrap_or(false), &actions);
            let (inv_before, post_before, bet_before) = (street_inv.clone(), post_inv.clone(), last_bet);
            *street_inv.entry(p).or_default() += added_now;
            *post_inv.entry(p).or_default() += added_now;
            if matches!(kind, "bet" | "raise") {
                last_bet = Some((p, added_now, kind == "raise", street_inv[&p]));
            }
            let Some(i) = pick else {
                let sizes: Vec<String> = actions.iter().map(|x| label_bb(x, bb)).collect();
                return Err(format!(
                    "graded up to the {}: {} ({}) is not in the solved tree, which has {}",
                    STREETS[(street - 1).min(2)],
                    if p == hero { "your ".to_string() + &played.to_lowercase() } else { format!("the {} {}", if p == oop { "OOP" } else { "IP" }, played.to_lowercase()) },
                    fmt_chips(added_now),
                    sizes.join(", ")
                ));
            };
            if p == hero {
                // The hero's combo: its EV per action and theta's frequencies.
                let hand = node["hands"].as_array().into_iter().flatten().find(|x| {
                    let s = x["hand"].as_str().unwrap_or("");
                    s == hero_cards || (s.len() == 4 && format!("{}{}", &s[2..], &s[..2]) == hero_cards)
                });
                if let Some(x) = hand {
                    let mut evs: Vec<f64> = x["action_ev"].as_array().map(|v| v.iter().map(|e| e.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default();
                    // (An action the solve never plays: as in postflop_quiz. It was graded "best".)
                    if evs.iter().any(|e| e.is_nan()) {
                        evs = crate::spots::best_values(&handle, &path, x["hand"].as_str().unwrap_or(""))?;
                    }
                    let freqs: Vec<f64> = x["strategy"].as_array().map(|v| v.iter().map(|e| e.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default();
                    if evs.len() == actions.len() {
                        let g = grade(&evs, &freqs, i, 0.5 * bb * rate);
                        let to_call = node["to_call"].as_f64().unwrap_or(0.0);
                        let spot_name = match (to_call > 0.0, street) {
                            (false, 1) if Some(hero) == aggressor && first_flop_action_for(&line_words, hero == oop) => "c-bet or check",
                            (false, _) => "bet or check",
                            (true, _) if facing_cbet => "facing a c-bet",
                            (true, _) => "facing a bet",
                        };
                        // Stats on the same decisions: you and the solve (theta's frequency for the combo).
                        let aggressive = |j: usize| actions[j]["to"].is_number();
                        let solve_aggr: f64 = (0..actions.len()).filter(|&j| aggressive(j)).map(|j| freqs.get(j).copied().unwrap_or(0.0)).sum();
                        if spot_name == "c-bet or check" {
                            let e = stats.entry("C-bet flop").or_default();
                            e.0 += aggressive(i) as u8 as f64;
                            e.1 += 1.0;
                            let s = solve_stats.entry("C-bet flop").or_default();
                            s.0 += solve_aggr;
                            s.1 += 1.0;
                        }
                        if spot_name == "facing a c-bet" {
                            let fold_j = actions.iter().position(|x| x["action"] == "fold");
                            let e = stats.entry("Fold to c-bet").or_default();
                            e.0 += (Some(i) == fold_j) as u8 as f64;
                            e.1 += 1.0;
                            let s = solve_stats.entry("Fold to c-bet").or_default();
                            s.0 += fold_j.map_or(0.0, |j| freqs.get(j).copied().unwrap_or(0.0));
                            s.1 += 1.0;
                        }
                        // Labels in bb as the replay's stacks (2026-12-17 audit: "Bet 625 (50%)" beside stacks in bb);
                        // the solve's own chip labels stay beside them (`*_chips`, for a hover).
                        let label = |j: usize| label_bb(&actions[j], bb);
                        let chips = |j: usize| actions[j]["label"].as_str().unwrap_or("").to_string();
                        let mut d = json!({
                            "street": STREETS[(street - 1).min(2)], "spot": spot_name, "position": hero_pos,
                            "line": line_words.join(" "), "action": label(i), "best": label(g.best),
                            "action_chips": chips(i), "best_chips": chips(g.best), "played": played,
                            "verdict": g.verdict, "frequency": r3(freqs.get(i).copied().unwrap_or(0.0)),
                            "ev_loss_bb": r3(g.ev_loss / rate / bb), "loss_bb": r3(g.counted_loss / rate / bb), "units": "bb",
                            "mix": actions.iter().enumerate().map(|(j, x)| json!({"label": label(j), "name": theta_name(x, inv_before.get(&p).copied().unwrap_or(0.0), bb), "kind": kind_of_action(x), "label_chips": x["label"], "frequency": r3(freqs.get(j).copied().unwrap_or(0.0)), "ev": if icm { r6(evs[j]) } else { r3(evs[j]) }, "ev_bb": r3(evs[j] / rate / bb)})).collect::<Vec<_>>(),
                            "open": {"spot": spot, "line": path, "sizes": sizes, "oop": oop, "ip": ip},
                        });
                        // A size the tree does not have is graded as its nearest one: say so.
                        let tree_amount = actions[i]["amount"].as_f64().unwrap_or(0.0);
                        if actions[i]["to"].is_number() && (tree_amount - added_now).abs() > 0.1 * added_now.max(crate::tolerances::NOT_ZERO) {
                            d["mapped"] = json!(format!("graded as {}, the nearest size in the solved tree", label(i)));
                        }
                        // The averaging weight the flop was solved with (run.cfr_variant).
                        if let Some(v) = solved.json["run"].get("cfr_variant") {
                            d["cfr_variant"] = v.clone();
                        }
                        if let Some(t) = tree_note {
                            d["tree_note"] = json!(t);
                        }
                        // WHY against every other choice, then ODDS (which reads the kinds of bet off them).
                        let whys = if a.why != Some(false) {
                            let range_freq = |j: usize| node["actions"][j]["frequency"].as_f64().unwrap_or(0.0);
                            whys_for(&handle, &path, &actions, &evs, &freqs, i, g.best, &range_freq, &hero_cards, rate * bb, &label)
                        } else {
                            Vec::new()
                        };
                        let villain = other_of(hero, oop, ip);
                        let money = Money::at(Seat { pot, behind: behind(hero), street: &inv_before, post: &post_before }, hero, villain, behind(villain), bet_before);
                        let equity = x["equity"].as_f64().filter(|e| e.is_finite());
                        let odds = odds_for(&handle, &path, &actions, &evs, i, g.best, &freqs, &money, equity, &whys, &hero_cards, added_now, rate, bb, &label);
                        if !whys.is_empty() {
                            d["whys"] = json!(whys.iter().map(|w| w.2.clone()).collect::<Vec<_>>());
                        }
                        if let Some(o) = odds {
                            d["odds"] = o;
                        }
                        // The table as the hero faced it, for Practice (practice.rs): the board so far, the pot with every
                        // bet in it, what there is to call, the hero's chips behind, and the action's index in the hand.
                        d["table"] = json!({
                            "board": board[..street.min(board.len())].concat(), "pot_bb": r3(money.pot / bb), "to_call_bb": r3(money.call / bb),
                            "behind_bb": r3((behind(hero) - post_before.get(&hero).copied().unwrap_or(0.0)) / bb), "at": at, "line": line_names.clone(),
                        });
                        if a.why != Some(false) && kind != "fold" {
                            let target = actions[i]["to"].is_number().then(|| actions[i]["token"].clone());
                            if let Some(mut w) = why_for(&handle, &path, None, target, &hero_cards, rate * bb) {
                                // Its two actions in bb too (the solve's labels are chips).
                                for k in ["target", "base"] {
                                    if let Some(j) = actions.iter().position(|x| x["label"] == w[k]) {
                                        w[k] = json!(label(j));
                                    }
                                }
                                d["why"] = w;
                            }
                        }
                        if icm {
                            // Prize money, and loss_bb as its big blinds at this pot's prize value per chip.
                            d["units"] = json!("prizes");
                            d["loss"] = r6(g.counted_loss);
                            d["ev_loss"] = r6(g.ev_loss);
                            d["prizes_per_bb"] = r6(rate * bb);
                        }
                        out.push(d);
                    }
                }
            } else if street == 1 && Some(p) == aggressor && actions[i]["to"].is_number() && first_flop_action_for(&line_words, p == oop) {
                facing_cbet = true;
            }
            line_names.push(json!({"street": st, "player": p, "name": theta_name(&actions[i], inv_before.get(&p).copied().unwrap_or(0.0), bb)}));
            let tok = actions[i]["token"].as_str().unwrap_or("").to_string();
            line_words.push(if p == oop { format!("OOP {}", short(&actions[i], bb)) } else { format!("IP {}", short(&actions[i], bb)) });
            path = format!("{path}:{tok}");
        }
        Ok(())
    })();
    close();
    if let Err(e) = result {
        if out.is_empty() {
            return Err(e);
        }
        said.push(e);
    }
    Ok((out, said))
}

/// Whether the player is at his first flop decision (OOP first; IP after OOP's check).
fn first_flop_action_for(line: &[String], oop: bool) -> bool {
    if oop {
        line.is_empty()
    } else {
        line.len() == 1 && line[0] == "OOP check"
    }
}

fn short(a: &Value, bb: f64) -> String {
    match a["action"].as_str().unwrap_or("") {
        "bet" | "raise" => format!("{} {} bb", a["action"].as_str().unwrap_or(""), fmt_bb(a["amount"].as_f64().unwrap_or(0.0) / bb)),
        x => x.to_string(),
    }
}

/// What the smaller tree is, said with each decision it graded.
const SMALL_TREE: &str = "the full tree was over the memory limit: solved with one flop bet size (50%) and only check or all-in on the turn and river, so bets there are graded against those";

/// Big blinds as the app writes them: two decimals under 10 bb, one from 10 bb, trailing zeros dropped ("7.5", "3.13",
/// "34.3", "2").
fn fmt_bb(x: f64) -> String {
    // Halves away from zero, as the app's numbers (3.125 -> 3.13).
    let s = if x.abs() < 10.0 { format!("{:.2}", (x * 100.0).round() / 100.0) } else { format!("{:.1}", (x * 10.0).round() / 10.0) };
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// A tree action in Theta's own names, as the app writes them (simsmodel.js postflopLabel): "Fold", "Check",
/// "Call 1.9bb", "b33 (1.9bb)", "r50 (6.8bb)" (rNN: the raise as % of the pot after calling, Pio's convention, to
/// the street total shown), "All-in 36.8bb" (what it puts in now). `mine`: the player's chips on the street before it.
fn theta_name(a: &Value, mine: f64, bb: f64) -> String {
    let amount = a["amount"].as_f64().unwrap_or(0.0);
    let pct = a["pct_pot"].as_f64().unwrap_or(0.0).round();
    match a["action"].as_str().unwrap_or("") {
        "fold" => "Fold".into(),
        "check" => "Check".into(),
        "call" => format!("Call {}bb", fmt_bb(amount / bb)),
        _ if a["allin"] == json!(true) => format!("All-in {}bb", fmt_bb(amount / bb)),
        "bet" => format!("b{pct} ({}bb)", fmt_bb(amount / bb)),
        "raise" => format!("r{pct} ({}bb)", fmt_bb((mine + amount) / bb)),
        _ => a["label"].as_str().unwrap_or("").to_string(),
    }
}

/// An action's kind for ordering (most aggressive first): allin, raise, bet, call, check, fold.
fn kind_of_action(a: &Value) -> &'static str {
    if a["allin"] == json!(true) && a["action"] != "call" && a["action"] != "fold" && a["action"] != "check" {
        return "allin";
    }
    match a["action"].as_str().unwrap_or("") {
        "fold" => "fold",
        "check" => "check",
        "call" => "call",
        "raise" => "raise",
        _ => "bet",
    }
}

/// Chips as the hand history writes them ("1500", "62.5").
fn fmt_chips(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A tree action (postflop_node's `actions`, in the solve's chips) in big blinds: "Fold", "Check", "Call 3.13 bb",
/// "Bet 3.13 bb (50%)", "Raise 9.38 bb (60%)", "All-in 34.3 bb" (the amount is what the action puts in now, as the
/// tree's own labels).
fn label_bb(a: &Value, bb: f64) -> String {
    let amount = fmt_bb(a["amount"].as_f64().unwrap_or(0.0) / bb);
    match a["action"].as_str().unwrap_or("") {
        "fold" => "Fold".into(),
        "check" => "Check".into(),
        "call" => format!("Call {amount} bb"),
        _ if a["allin"] == json!(true) => format!("All-in {amount} bb"),
        "bet" => format!("Bet {amount} bb ({:.0}%)", a["pct_pot"].as_f64().unwrap_or(0.0)),
        "raise" => format!("Raise {amount} bb ({:.0}%)", a["pct_pot"].as_f64().unwrap_or(0.0)),
        _ => a["label"].as_str().unwrap_or("").to_string(),
    }
}

/// The hand's own postflop action in bb, as the tree's labels count it (what it puts in now): "Bet 7.5 bb", "Raise
/// 6 bb", "Call 2 bb", "All-in 34.3 bb", "Check", "Fold". A hand history's "raise" is a bet when nobody has bet on
/// the street yet.
fn played_text(kind: &str, bet_before: bool, added: f64, all_in: bool, bb: f64) -> String {
    let amount = fmt_bb(added / bb);
    match kind {
        "fold" => "Fold".into(),
        "check" => "Check".into(),
        "call" => format!("Call {amount} bb"),
        _ if all_in => format!("All-in {amount} bb"),
        _ if bet_before => format!("Raise {amount} bb"),
        _ => format!("Bet {amount} bb"),
    }
}

/// The tree action a hand-history action is graded as (the solve has its own sizes). Fold, check and call map to
/// themselves. A bet or raise maps to the tree's nearest size by the chips it puts in now, except that a bet that is
/// not all-in is read as the tree's all-in only when it puts in at least half of it (2026-12-17 audit: a 7.5 bb river
/// bet, 34 bb behind, was graded as "All-in 6850" in the smaller tree, whose river has check and all-in only); with
/// no other size the line has left the tree (None). An all-in maps to the tree's all-in.
fn pick_action(kind: &str, added: f64, all_in: bool, actions: &[Value]) -> Option<usize> {
    match kind {
        "fold" | "check" | "call" => return actions.iter().position(|x| x["action"] == kind),
        _ => {}
    }
    let sized: Vec<usize> = (0..actions.len()).filter(|&i| actions[i]["to"].is_number()).collect();
    let is_allin = |i: usize| actions[i]["allin"] == json!(true);
    let nearest = |list: &mut dyn Iterator<Item = usize>| {
        list.min_by(|&x, &y| {
            let d = |i: usize| (actions[i]["amount"].as_f64().unwrap_or(0.0) - added).abs();
            d(x).total_cmp(&d(y))
        })
    };
    let jam = sized.iter().copied().find(|&i| is_allin(i));
    if all_in {
        return jam.or_else(|| nearest(&mut sized.iter().copied()));
    }
    match jam {
        Some(j) if added < 0.5 * actions[j]["amount"].as_f64().unwrap_or(0.0) => nearest(&mut sized.iter().copied().filter(|&i| !is_allin(i))),
        _ => nearest(&mut sized.iter().copied()),
    }
}

/// The hand's actions for the replay, each with its poker words (2026-12-17 audit: a flop bet read "raise"): `verb`
/// (fold, check, call, bet or raise: a hand history's "raise" is a bet when nobody has bet on the street; preflop the
/// big blind is the first bet), `text` in bb ("bets 2 bb", "raises to 7.5 bb", "calls 1.5 bb", "(all-in)") and
/// `chips`, the same in the hand's chips.
fn replay_actions(h: &Value) -> Value {
    let bb = h["big_blind"].as_f64().unwrap_or(1.0).max(crate::tolerances::NOT_ZERO);
    let mut at = u64::MAX;
    let mut bet = false;
    let list: Vec<Value> = h["actions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|a| {
            let st = a["street"].as_u64().unwrap_or(0);
            if st != at {
                at = st;
                bet = st == 0;
            }
            let amount = a["amount"].as_f64().unwrap_or(0.0);
            let kind = a["action"].as_str().unwrap_or("");
            let verb = match kind {
                "raise" | "bet" if !bet => "bet",
                "raise" | "bet" => "raise",
                k => k,
            };
            if matches!(kind, "raise" | "bet") {
                bet = true;
            }
            let all_in = if a["all_in"] == json!(true) { " (all-in)" } else { "" };
            let words = |x: String| match verb {
                "fold" => "folds".to_string(),
                "check" => "checks".to_string(),
                "call" => format!("calls {x}{all_in}"),
                "bet" => format!("bets {x}{all_in}"),
                "raise" => format!("raises to {x}{all_in}"),
                other => format!("{other} {x}"),
            };
            let mut v = a.clone();
            v["verb"] = json!(verb);
            v["text"] = json!(words(format!("{} bb", fmt_bb(amount / bb))));
            v["chips"] = json!(words(fmt_chips(amount)));
            v
        })
        .collect();
    json!(list)
}

/// Keeps the first copy of each hand (by site and hand number); returns how many copies were dropped. Hands
/// without a number are all kept.
fn dedupe(hands: &mut Vec<Value>) -> usize {
    let before = hands.len();
    let mut seen = std::collections::HashSet::new();
    hands.retain(|h| match h["id"].as_str() {
        Some(id) if !id.is_empty() => seen.insert(format!("{}|{id}", h["site"].as_str().unwrap_or(""))),
        _ => true,
    });
    before - hands.len()
}

/// Chips each player put in over the whole hand (antes, blinds, every street; before anything came back), and
/// who folded.
fn put_in(h: &Value) -> (Vec<f64>, Vec<bool>) {
    let n = h["players"].as_array().map_or(0, |p| p.len());
    let mut total = antes(h);
    let mut street = vec![0.0; n];
    if n >= 2 {
        if !dead_sb(h) {
            street[n - 2] = h["small_blind"].as_f64().unwrap_or(0.0);
        }
        street[n - 1] = h["big_blind"].as_f64().unwrap_or(0.0);
    }
    let mut folded = vec![false; n];
    let mut at = 0;
    for act in h["actions"].as_array().into_iter().flatten() {
        let st = act["street"].as_u64().unwrap_or(0);
        if st != at {
            for i in 0..n {
                total[i] += street[i];
                street[i] = 0.0;
            }
            at = st;
        }
        let i = act["player"].as_u64().unwrap_or(0) as usize;
        if i >= n {
            continue;
        }
        let amount = act["amount"].as_f64().unwrap_or(0.0);
        match act["action"].as_str().unwrap_or("") {
            "fold" => folded[i] = true,
            "call" => street[i] += amount,
            "raise" | "bet" => street[i] = amount,
            _ => {}
        }
    }
    for i in 0..n {
        total[i] += street[i];
    }
    (total, folded)
}

/// How the hand ended, for the replay's last step (after GTOpen 1.48.0; theta's own reading,
/// `theta_history::ending`): `how` (showdown or fold), the pot, what each player took (`won`, null when the text
/// does not say and a showdown decided it), what came back uncalled, the cards turned over and the site's words for
/// them, the hero's net in chips, and `rake`: the pot less what was paid out, only where it can be rake (more
/// than nothing, at most 15 % of the pot or 1 bb); a larger gap is `unexplained`. Chips as the hand's.
fn ending(h: &Value) -> Value {
    let n = h["players"].as_array().map_or(0, |p| p.len());
    let bb = h["big_blind"].as_f64().unwrap_or(1.0).max(crate::tolerances::NOT_ZERO);
    let (total, folded) = put_in(h);
    let names: Vec<&str> = (0..n).map(|i| h["players"][i]["name"].as_str().unwrap_or("")).collect();
    let said = theta_history::ending::Ending::read_text(h["text"].as_str().unwrap_or(""), &names);
    let live: Vec<bool> = folded.iter().map(|f| !f).collect();
    let in_hand = live.iter().filter(|x| **x).count();
    // The part of the largest bet nobody matched goes back (the text's own number where it gives one).
    let returned: Vec<f64> = match &said {
        Some(e) if e.returned.iter().any(|x| *x > 0.0) => e.returned.clone(),
        _ => {
            let mut sorted = total.clone();
            sorted.sort_by(|x, y| y.total_cmp(x));
            let cap = sorted.get(1).copied().unwrap_or(0.0);
            total.iter().map(|x| (x - cap).max(0.0)).collect()
        }
    };
    let pot: f64 = total.iter().sum::<f64>() - returned.iter().sum::<f64>();
    let paid = said.as_ref().is_some_and(|e| e.won.iter().any(|x| *x > 0.0));
    let showdown = in_hand >= 2 || said.as_ref().is_some_and(|e| e.showdown);
    let won: Option<Vec<f64>> = if paid {
        said.as_ref().map(|e| e.won.clone())
    } else if in_hand == 1 {
        Some(live.iter().map(|&l| if l { pot } else { 0.0 }).collect())
    } else {
        None
    };
    let (mut rake, mut unexplained) = (Value::Null, Value::Null);
    if paid {
        let gap = pot - won.as_ref().map_or(0.0, |w| w.iter().sum());
        if gap > 0.005 * bb && gap <= (0.15 * pot).max(bb) {
            rake = r3(gap);
        } else if gap.abs() > 0.005 * bb {
            unexplained = r3(gap);
        }
    }
    let hero = h["hero"].as_u64().map(|x| x as usize);
    let net = match (&won, hero) {
        (Some(w), Some(p)) if p < n => r3(w[p] + returned[p] - total[p]),
        _ => Value::Null,
    };
    let shown: Vec<Value> = (0..n).map(|i| said.as_ref().and_then(|e| e.shown[i].clone()).map_or(Value::Null, Value::from)).collect();
    let rank: Vec<Value> = (0..n).map(|i| said.as_ref().and_then(|e| e.rank[i].clone()).map_or(Value::Null, Value::from)).collect();
    json!({
        "how": if showdown { "showdown" } else { "fold" },
        "pot": r3(pot), "put_in": total.iter().map(|x| r3(*x)).collect::<Vec<_>>(),
        "returned": returned.iter().map(|x| r3(*x)).collect::<Vec<_>>(),
        "won": won.map(|w| w.iter().map(|x| r3(*x)).collect::<Vec<_>>()),
        "live": live, "shown": shown, "rank": rank, "hero_net": net, "rake": rake, "unexplained": unexplained,
        "from_text": paid,
    })
}

/// The bet and raise sizes of the hand after the flop, by street, as postflop_solve's bets take them: a bet in %
/// of the pot, a raise in % of the pot after calling, an all-in as "a" (after GTOpen 1.47.0's Open in Browse).
fn hand_sizes(h: &Value, flop_pot: f64) -> Value {
    let mut out = Map::new();
    let mut pot = flop_pot;
    let mut street: BTreeMap<usize, f64> = BTreeMap::new();
    let mut at = 1;
    let add = |st: usize, kind: &str, v: Value, out: &mut Map<String, Value>| {
        let e = out.entry(STREETS[(st - 1).min(2)]).or_insert_with(|| json!({"bet": [], "raise": []}));
        let list = e[kind].as_array_mut().expect("list");
        if !list.contains(&v) {
            list.push(v);
        }
    };
    for act in h["actions"].as_array().into_iter().flatten().filter(|x| x["street"].as_u64().unwrap_or(0) >= 1) {
        let st = act["street"].as_u64().unwrap_or(1) as usize;
        if st != at {
            street.clear();
            at = st;
        }
        let p = act["player"].as_u64().unwrap_or(0) as usize;
        let amount = act["amount"].as_f64().unwrap_or(0.0);
        let mine = street.get(&p).copied().unwrap_or(0.0);
        let top = street.values().copied().fold(0.0, f64::max);
        match act["action"].as_str().unwrap_or("") {
            "call" => {
                pot += amount;
                *street.entry(p).or_default() += amount;
            }
            "raise" | "bet" => {
                let all_in = act["all_in"].as_bool().unwrap_or(false);
                let (kind, pct) = if top <= 0.0 {
                    ("bet", amount / pot.max(crate::tolerances::NOT_ZERO) * 100.0)
                } else {
                    ("raise", (amount - top) / (pot + top - mine).max(crate::tolerances::NOT_ZERO) * 100.0)
                };
                let v = if all_in { json!("a") } else { json!(pct.round().max(1.0)) };
                add(st, kind, v, &mut out);
                pot += amount - mine;
                street.insert(p, amount);
            }
            _ => {}
        }
    }
    Value::Object(out)
}

/// WHY at a graded decision (postflop_why on the hand's solve, for the hero's own combo; after GTOpen 1.49.0):
/// the bet or raise `target` (default: the one the range uses most) against the check or call, its gain split
/// into parts, in bb (`per_bb`: the EV units of one big blind). None where the spot has no bet to explain or the
/// hero's combo is not in the split.
fn why_for(handle: &str, path: &str, base: Option<Value>, target: Option<Value>, hero_cards: &str, per_bb: f64) -> Option<Value> {
    let mut args = json!({"handle": handle, "line": path, "hands": true, "aside": false});
    if let Some(b) = base.filter(|t| t.as_str().is_some_and(|s| !s.is_empty())) {
        args["base"] = b;
    }
    if let Some(t) = target.filter(|t| t.as_str().is_some_and(|s| !s.is_empty())) {
        args["target"] = t;
    }
    let w = crate::host::call("postflop_why", &args).ok()?.json;
    let row = w["hands"].as_array()?.iter().find(|x| same_combo(x["hand"].as_str().unwrap_or(""), hero_cards))?.clone();
    let bb = |x: &Value| r3(x.as_f64().unwrap_or(0.0) / per_bb);
    let parts: Map<String, Value> = row["parts"].as_object()?.iter().map(|(k, v)| (k.clone(), bb(v))).collect();
    let who: Map<String, Value> = row["who"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(k, list)| (k.clone(), json!(list.as_array().into_iter().flatten().filter(|o| (o["amount"].as_f64().unwrap_or(0.0) / per_bb).abs() >= 5e-4).map(|o| json!({"kind": o["kind"], "amount": bb(&o["amount"])})).collect::<Vec<_>>())))
                .collect()
        })
        .unwrap_or_default();
    let mut out = json!({
        "target": w["target"]["label"], "base": w["base"]["label"],
        "solved": w["target"]["solved"].as_bool().unwrap_or(true) && w["base"]["solved"].as_bool().unwrap_or(true),
        "gain_bb": bb(&row["gain"]), "kind": row["kind"], "bet": row["bet"], "frequency": row["frequency"],
        "parts": parts, "who": who, "notes": w["notes"], "units": "bb",
    });
    // A call against the fold: the call's four parts (value = favourite, draw = underdog that gains, pays = underdog
    // that loses, bloat = favourite that loses) and a kind of call in `bet`.
    if w["closes"] == true {
        out["closes"] = json!(true);
    }
    Some(out)
}

/// How loud a tree action is (`theta_postflop::solver::why::loudness`): fold 0, check or call 1, a bet or raise 2 +
/// its street total. WHY explains the louder of two actions against the quieter.
fn loudness(a: &Value) -> f64 {
    match a["action"].as_str() {
        Some("fold") => 0.0,
        Some("check" | "call") => 1.0,
        _ => 2.0 + a["to"].as_f64().unwrap_or(0.0),
    }
}

/// The other player of a 2-way pot.
fn other_of(hero: usize, oop: usize, ip: usize) -> usize {
    if hero == oop { ip } else { oop }
}

/// WHY against every other choice (GTOpen 1.52.0's idea, re-implemented): the hero's action `i` against every other
/// action `j` the solve has at the decision that is solved (a fold, or one the range takes at least `PLAYED` of
/// the time), each the split of the louder action's gain over the quieter one's for the hero's combo (`why_for`
/// with both), with the indices of the louder and the quieter action. `yours`: which of the two the hero played; `edge_bb`: EV(yours) - EV(other) for the combo, in bb.
/// Order: where the hero's action is not the best, the best first (`best`); then by how often the solve plays each
/// with the combo, most first.
#[allow(clippy::too_many_arguments)]
fn whys_for(
    handle: &str,
    path: &str,
    actions: &[Value],
    evs: &[f64],
    freqs: &[f64],
    i: usize,
    best: usize,
    range_freq: &dyn Fn(usize) -> f64,
    hero_cards: &str,
    per_bb: f64,
    label: &dyn Fn(usize) -> String,
) -> Vec<(usize, usize, Value)> {
    let played = theta_postflop::solver::why::PLAYED;
    let mut others: Vec<usize> = (0..actions.len()).filter(|&j| j != i && (actions[j]["action"] == "fold" || range_freq(j) >= played)).collect();
    others.sort_by(|&x, &y| {
        let b = |j: usize| (j == best && best != i) as u8;
        b(y).cmp(&b(x)).then(freqs.get(y).copied().unwrap_or(0.0).total_cmp(&freqs.get(x).copied().unwrap_or(0.0))).then(x.cmp(&y))
    });
    let mut out = Vec::new();
    for j in others {
        let (quiet, loud) = if loudness(&actions[i]) < loudness(&actions[j]) { (i, j) } else { (j, i) };
        let Some(mut w) = why_for(handle, path, Some(actions[quiet]["token"].clone()), Some(actions[loud]["token"].clone()), hero_cards, per_bb) else {
            continue;
        };
        w["target"] = json!(label(loud));
        w["base"] = json!(label(quiet));
        let m = w.as_object_mut().expect("an object");
        m.insert("other".into(), json!(label(j)));
        m.insert("yours".into(), json!(if loud == i { "target" } else { "base" }));
        m.insert("edge_bb".into(), r3((evs[i] - evs[j]) / per_bb));
        m.insert("best".into(), json!(j == best && best != i));
        out.push((loud, quiet, w));
    }
    out
}

/// The chips at the table as one player is about to act (all in the hand's chips): the pot when the flop came,
/// the player's chips behind then, and what everyone has put in on this street and since the flop.
struct Seat<'a> {
    pot: f64,
    behind: f64,
    street: &'a BTreeMap<usize, f64>,
    post: &'a BTreeMap<usize, f64>,
}

/// The money at one of the hero's decisions as the hand was played (GTOpen 1.53.0's `moneyAt`, re-implemented),
/// in chips: a bet bigger than the hero can call counts as far as he can call it (the rest goes back whatever he
/// does).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Money {
    /// Everything in the middle and in front of the players.
    pot: f64,
    /// What there is to call (0: nothing faced).
    call: f64,
    /// The chips the other player put in with the bet or raise faced, and the pot before it.
    bet: f64,
    before: f64,
    raise: bool,
    /// The street total the raise made.
    to: f64,
    /// The hero's chips on this street, and the most he can put in on top and still be called.
    mine: f64,
    room: f64,
}

impl Money {
    fn at(s: Seat, hero: usize, villain: usize, villain_behind: f64, last_bet: Option<(usize, f64, bool, f64)>) -> Money {
        let get = |m: &BTreeMap<usize, f64>, p: usize| m.get(&p).copied().unwrap_or(0.0);
        let mine = get(s.street, hero);
        let top = s.street.values().copied().fold(0.0, f64::max);
        let left = s.behind - get(s.post, hero);
        let call = (top - mine).min(left).max(0.0);
        let over = (top - mine - call).max(0.0);
        let pot = s.pot + s.post.values().sum::<f64>() - over;
        let (bet, raise, to) = match last_bet {
            Some((who, added, raise, to)) if who != hero && call > 0.0 => (added - over, raise, to - over),
            _ => (0.0, false, 0.0),
        };
        let villain_total = get(s.street, villain) + villain_behind - get(s.post, villain);
        let room = left.min(villain_total - mine).max(0.0);
        Money { pot, call, bet, before: pot - bet, raise, to, mine, room }
    }
}

/// Under this equity a hand with no made hand that bets is a bluff when no WHY split says what kind of bet it is.
const WEAK: f64 = 0.5;

/// A share of the solve's mix for the combo from which a bet it makes counts as one it plays (GTOpen's `MIXED`).
const MIXED: f64 = 0.05;

/// ODDS of one of the hero's postflop decisions (GTOpen 1.53.0 / 1.54.0's idea, re-implemented; formulas in
/// docs/reference/my_hands_odds.md), amounts in bb, or None when there is nothing to show. `m`: the money in chips;
/// `evs` in the solve's units, `rate` of them per chip (1 under chip EV), `bb` chips per big blind.
/// - facing a bet (`call`): `pot_odds` = call / (pot + call); `equity`, the combo's equity against the range the other
///   player brings (no more betting); `gain` = EV(call) - EV(fold) for the combo; `got` = (gain + call) / (pot +
///   call), the share of the pot with the call in it that calling brings back; `eqr` = got / equity, the share of
///   the equity the call realises; `net` = got - pot_odds, so that net x (pot + call) = gain exactly.
///   `mdf` = before / (before + bet) beside `defends` (`calls` + `raises`), the share of the hero's range the solve
///   continues with.
/// - `bluffs`: the hero's own bet or raise and the ones the solve makes with the combo (its best, or 5 % of its mix
///   and more), when their WHY split against a quieter action makes them a bluff or a semi-bluff (no split: equity
///   under `WEAK` and no made hand): `needs` = risk / (risk + pot), beside `folds`, how often the solve's other
///   player folds to it as the solve answers the hero's two cards (`spots::exploit::odds_reads`). Two at most, the
///   hero's own first.
#[allow(clippy::too_many_arguments)]
fn odds_for(
    handle: &str,
    path: &str,
    actions: &[Value],
    evs: &[f64],
    i: usize,
    best: usize,
    freqs: &[f64],
    m: &Money,
    equity: Option<f64>,
    whys: &[(usize, usize, Value)],
    hero_cards: &str,
    did: f64,
    rate: f64,
    bb: f64,
    label: &dyn Fn(usize) -> String,
) -> Option<Value> {
    if actions.len() < 2 {
        return None;
    }
    let played = theta_postflop::solver::why::PLAYED;
    let range_freq = |j: usize| actions[j]["frequency"].as_f64().unwrap_or(0.0);
    let solved = |j: usize| j == i || actions[j]["action"] == "fold" || range_freq(j) >= played;
    let b = |chips: f64| chips / bb;
    let mut o = Map::new();
    let call_at = actions.iter().position(|x| x["action"] == "call");
    let fold_at = actions.iter().position(|x| x["action"] == "fold");
    if let (true, Some(c)) = (m.call > 0.0, call_at) {
        let total = m.pot + m.call;
        let odds = m.call / total;
        let mut call = json!({"pot": r3(b(m.pot)), "call": r3(b(m.call)), "bet": r3(b(m.bet)), "before": r3(b(m.before)), "raise": m.raise,
                              "pot_odds": r6(odds), "equity": equity.map_or(Value::Null, r6)});
        if m.raise {
            call["to"] = r3(b(m.to));
        }
        if let (Some(f), true) = (fold_at, solved(c)) {
            // In chips: the units of the EVs over their rate.
            let gain = (evs[c] - evs[f]) / rate;
            if gain.is_finite() {
                let got = (gain + m.call) / total;
                call["gain"] = r6(b(gain));
                call["got"] = r6(got);
                call["net"] = r6(got - odds);
                if let Some(e) = equity.filter(|e| *e > 0.005) {
                    call["eqr"] = r6(got / e);
                }
            }
        }
        o.insert("call".into(), call);
        if m.bet > 0.0 && m.before > 0.0 {
            let share = |kinds: &[&str]| (0..actions.len()).filter(|&j| kinds.contains(&actions[j]["action"].as_str().unwrap_or(""))).map(range_freq).sum::<f64>();
            let (calls, raises) = (share(&["call"]), share(&["raise", "bet"]));
            o.insert("mdf".into(), json!({"mdf": r6(m.before / (m.before + m.bet)), "defends": r6(calls + raises), "calls": r6(calls), "raises": r6(raises),
                                          "bet": r3(b(m.bet)), "before": r3(b(m.before))}));
        }
    }
    // Bluffs: which bets the WHY splits call a bluff or a semi-bluff (against a quieter action that is no bet).
    let loud = |j: usize| matches!(actions[j]["action"].as_str(), Some("bet" | "raise"));
    let kind_of = |j: usize| -> Option<(bool, bool)> {
        let mine: Vec<&(usize, usize, Value)> = whys.iter().filter(|w| w.0 == j && !loud(w.1)).collect();
        // The check or call it is compared with says most; a fold will do.
        let w = mine.iter().find(|w| actions[w.1]["action"] != "fold").or(mine.first())?;
        let bet = w.2["bet"].as_str().unwrap_or("");
        Some((bet == "bluff" || bet == "semi-bluff", bet == "semi-bluff"))
    };
    let has_split = whys.iter().any(|w| loud(w.0) && !loud(w.1));
    let reads_wanted: Vec<usize> = (0..actions.len()).filter(|&j| loud(j) && solved(j) && (j == i || j == best || freqs.get(j).copied().unwrap_or(0.0) >= MIXED)).collect();
    if reads_wanted.is_empty() || !(m.pot > 0.0) {
        return if o.is_empty() { None } else { Some(Value::Object(o)) };
    }
    let (hand_kind, has_draw, folds) = match crate::spots::exploit::odds_reads(handle, path, hero_cards, &reads_wanted) {
        Ok(x) => x,
        Err(_) => return if o.is_empty() { None } else { Some(Value::Object(o)) },
    };
    let own_kind = if loud(i) { kind_of(i) } else { None };
    // No split to read the kind from: a bet with no made hand that is behind the range is a bluff (a draw's a
    // semi-bluff before the river).
    let plain = || -> Option<(bool, bool)> {
        let weak = equity.is_some_and(|e| e < WEAK) && hand_kind > 14;
        weak.then_some((true, has_draw || theta_postflop::exploit::is_draw_kind(hand_kind)))
    };
    let mut bluffs: Vec<(usize, Value)> = Vec::new();
    for (k, &j) in reads_wanted.iter().enumerate() {
        let kind = kind_of(j).or(own_kind).or_else(|| if has_split { None } else { plain() });
        let Some((true, semi)) = kind else { continue };
        let mine = j == i;
        let amount = actions[j]["amount"].as_f64().unwrap_or(0.0);
        let risk = (if mine && did > 0.0 { did } else { amount }).min(m.room);
        if !(risk > 0.0) {
            continue;
        }
        bluffs.push((j, json!({
            "action": label(j), "mine": mine, "best": j == best, "risk": r3(b(risk)), "pot": r3(b(m.pot)),
            "needs": r6(risk / (risk + m.pot)), "folds": folds.get(k).copied().flatten().map_or(Value::Null, r6), "semi": semi,
        })));
    }
    bluffs.sort_by(|x, y| {
        let key = |j: usize| ((j == i) as u8, (j == best) as u8);
        key(y.0).cmp(&key(x.0)).then(freqs.get(y.0).copied().unwrap_or(0.0).total_cmp(&freqs.get(x.0).copied().unwrap_or(0.0)))
    });
    bluffs.truncate(2);
    if !bluffs.is_empty() {
        o.insert("bluffs".into(), json!(bluffs.into_iter().map(|x| x.1).collect::<Vec<_>>()));
    }
    if o.is_empty() { None } else { Some(Value::Object(o)) }
}

/// "AhKd" and "KdAh" are one combo.
fn same_combo(a: &str, b: &str) -> bool {
    a == b || (a.len() == 4 && b.len() == 4 && a[..2] == b[2..] && a[2..] == b[..2])
}

/// Loss per 100 hands over the hands with a hero (the replays): a hand without one has no decision to grade, and the
/// trend counts the same hands, so the total and the trend agree.
fn per_100(loss: f64, replays: &[Value]) -> f64 {
    loss / replays.len().max(1) as f64 * 100.0
}

#[cfg(test)]
mod tests {
    #[test]
    fn loss_per_100_counts_hero_hands_like_the_trend() {
        // Two hero hands (2 bb lost) among four hands read: 100 bb / 100, not 50.
        let replays = vec![serde_json::json!({"loss_bb": 2.0}), serde_json::json!({"loss_bb": 0.0})];
        assert_eq!(super::per_100(2.0, &replays), 100.0);
        assert_eq!(super::per_100(0.0, &[]), 0.0);
    }

    use super::*;

    /// Which charts a hand's folds come from: the open, a 3-bet pot (the seats behind the 3-bettor folded to two raises: left
    /// out), the blinds' own pot limped and raised, and the lines the charts do not have.
    #[test]
    fn a_hands_folds_come_from_the_charts_that_have_its_line() {
        let folds = |n: usize, line: &[(usize, &str, f64)]| {
            let players: Vec<Value> = (0..n).map(|_| json!({"stack": 4000.0})).collect();
            let actions: Vec<Value> = line.iter().map(|&(p, a, x)| json!({"street": 0, "player": p, "action": a, "amount": x})).collect();
            let h = json!({"players": players, "big_blind": 100.0, "small_blind": 50.0, "actions": actions});
            let pf = preflop(&h);
            let live: Vec<usize> = (0..n).filter(|&i| !pf.folded[i]).collect();
            charts_of_line(&h, &pf, (live[0], live[1]))
        };
        let (f, c, r) = ("fold", "call", "raise");
        let open = folds(6, &[(0, f, 0.0), (1, f, 0.0), (2, r, 220.0), (3, f, 0.0), (4, f, 0.0), (5, c, 120.0)]).unwrap();
        assert_eq!((&open["in_pot"], &open["raiser"], open.get("three_bettor"), open.get("left_out")), (&json!(["CO", "BB"]), &json!("CO"), None, None), "{open}");
        let known = |v: &Value| crate::spots::bunching::used_by(&json!({"bunching": v.clone()}));
        assert_eq!(known(&open)["folded"], json!(["LJ", "HJ", "BTN", "SB"]));
        let three = folds(6, &[(0, f, 0.0), (1, f, 0.0), (2, r, 220.0), (3, r, 700.0), (4, f, 0.0), (5, f, 0.0), (2, c, 480.0)]).unwrap();
        assert_eq!((&three["three_bettor"], &known(&three)["folded"], &known(&three)["left_out"]), (&json!("BTN"), &json!(["LJ", "HJ"]), &json!(["SB", "BB"])), "{three}");
        // The BB 3-bets: everyone folded to the open.
        let bb = folds(6, &[(0, f, 0.0), (1, f, 0.0), (2, r, 220.0), (3, f, 0.0), (4, f, 0.0), (5, r, 900.0), (2, c, 680.0)]).unwrap();
        assert_eq!(known(&bb)["folded"], json!(["LJ", "HJ", "BTN", "SB"]), "{bb}");
        // The blinds' own pot, limped, limped and raised: everyone folded to an unopened pot.
        for line in [vec![(0, f, 0.0), (1, c, 50.0), (2, "check", 0.0)], vec![(0, f, 0.0), (1, c, 50.0), (2, r, 300.0), (1, c, 200.0)]] {
            let v = folds(3, &line).unwrap();
            assert_eq!((&v["in_pot"], &known(&v)["folded"]), (&json!(["SB", "BB"]), &json!(["BTN"])));
        }
        // A limped pot: nobody raised.
        let limp = folds(6, &[(0, f, 0.0), (1, f, 0.0), (2, c, 100.0), (3, f, 0.0), (4, f, 0.0), (5, "check", 0.0)]).unwrap();
        assert_eq!((&limp["limped"], limp.get("raiser"), &known(&limp)["folded"]), (&json!(true), None, &json!(["LJ", "HJ", "BTN", "SB"])), "{limp}");
        // The opener folds to a squeeze: that seat stays random, the others are known.
        let squeeze = folds(6, &[(0, f, 0.0), (1, r, 220.0), (2, c, 220.0), (3, f, 0.0), (4, f, 0.0), (5, r, 1100.0), (1, f, 0.0), (2, c, 880.0)]).unwrap();
        assert_eq!((&squeeze["raiser"], &known(&squeeze)["folded"], &known(&squeeze)["left_out"]), (&json!("HJ"), &json!(["LJ", "BTN", "SB"]), &json!(["HJ"])), "{squeeze}");
        // Nine players, U9 opens; ten: the first is before the charts.
        let nine = |n: usize| (0..n).map(|i| if i == 0 { (0, r, 220.0) } else if i < n - 1 { (i, f, 0.0) } else { (i, c, 120.0) }).collect::<Vec<_>>();
        assert_eq!(known(&folds(9, &nine(9)).unwrap())["folded"].as_array().unwrap().len(), 7);
        assert_eq!(folds(10, &nine(10)), Err("a player before the charts' first seat (U9)"));
        assert_eq!(folds(3, &[(0, r, 220.0), (1, r, 900.0), (2, f, 0.0), (0, c, 680.0)]), Err(crate::spots::bunching::ONLY_UNKNOWN));
        assert_eq!(folds(2, &[(0, c, 50.0), (1, "check", 0.0)]), Err("nobody folded"));
    }

    /// The first fixture hand of the golden tests (crates/theta-api/tests/data/my_hands.txt) as import_hands
    /// gives it: antes 25, blinds 100/200, CO opens to 500, the hero (BB) calls; flop 400 called, turn checked,
    /// the hero bets 1500 on the river and is not called.
    fn hand() -> Value {
        let players: Vec<Value> = ["alpha", "bravo", "charlie", "delta", "echo", "Hero"].iter().map(|n| json!({"name": n, "stack": 8000.0})).collect();
        json!({
            "site": "pokerstars", "id": "1", "players": players, "hero": 5, "big_blind": 200.0, "small_blind": 100.0, "ante": 25.0, "ante_type": "regular",
            "actions": [
                {"street": 0, "player": 0, "action": "fold"}, {"street": 0, "player": 1, "action": "fold"},
                {"street": 0, "player": 2, "action": "raise", "amount": 500.0, "all_in": false},
                {"street": 0, "player": 3, "action": "fold"}, {"street": 0, "player": 4, "action": "fold"},
                {"street": 0, "player": 5, "action": "call", "amount": 300.0, "all_in": false},
                {"street": 1, "player": 5, "action": "check"}, {"street": 1, "player": 2, "action": "raise", "amount": 400.0, "all_in": false},
                {"street": 1, "player": 5, "action": "call", "amount": 400.0, "all_in": false},
                {"street": 2, "player": 5, "action": "check"}, {"street": 2, "player": 2, "action": "check"},
                {"street": 3, "player": 5, "action": "raise", "amount": 1500.0, "all_in": false}, {"street": 3, "player": 2, "action": "fold"},
            ],
            "text": "Hero: bets 1500\ncharlie: folds\nUncalled bet (1500) returned to Hero\nHero collected 2000 from pot\n*** SUMMARY ***\n",
        })
    }

    /// Who is out of position on the flop, and the positions' names, with a small blind, heads-up and with a dead
    /// small blind (seats in preflop order, the big blind last).
    #[test]
    fn the_flop_order_and_the_names_know_a_dead_small_blind() {
        let hand = |n: usize, skip_sb: bool, a: usize, b: usize| {
            let actions: Vec<Value> = (0..n).filter(|&i| i != a && i != b).map(|i| json!({"street": 0, "player": i, "action": "fold"})).collect();
            json!({"hero": a, "players": vec![json!({"stack": 4000}); n], "big_blind": 100, "small_blind": 50, "ante": 0,
                   "skip_sb": skip_sb, "board": ["Ks7d2c"], "actions": actions})
        };
        // Four players with a small blind: CO, BTN, SB, BB.
        assert_eq!(two_way_flop(&hand(4, false, 1, 3)), Some((3, 1)), "BB before BTN");
        assert_eq!(two_way_flop(&hand(4, false, 2, 3)), Some((2, 3)), "SB before BB");
        assert_eq!(two_way_flop(&hand(4, false, 0, 1)), Some((0, 1)), "CO before BTN");
        assert_eq!(two_way_flop(&hand(2, false, 0, 1)), Some((1, 0)), "heads-up the BB is out of position");
        // Without one: HJ, CO, BTN, BB.
        assert_eq!(two_way_flop(&hand(4, true, 2, 3)), Some((3, 2)), "BB before BTN");
        assert_eq!(two_way_flop(&hand(4, true, 1, 2)), Some((1, 2)), "CO before BTN");
        assert_eq!(two_way_flop(&hand(4, true, 0, 3)), Some((3, 0)), "BB before HJ");
        let names = |n, skip| (0..n).map(|i| position_name(i, n, skip)).collect::<Vec<_>>();
        assert_eq!(names(4, false), ["CO", "BTN", "SB", "BB"]);
        assert_eq!(names(4, true), ["HJ", "CO", "BTN", "BB"]);
        assert_eq!(names(2, false), ["BTN", "BB"]);
    }

    /// A big blind ante is one player's: nine players and one of 100 put 100 in, not 900. One that nobody is said to have posted is no guess: not graded.
    #[test]
    fn who_posts_the_ante_is_asked_of_the_hand() {
        let hand = |kind: Value, last: f64| {
            let stacks: Vec<Value> = (0..9).map(|i| json!({"stack": if i == 8 { last } else { 3000.0 }})).collect();
            json!({"hero": 0, "players": stacks, "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": kind, "actions": [], "board": []})
        };
        let sum = |h: &Value| (antes(h).iter().sum::<f64>(), posted(h).iter().sum::<f64>());
        assert_eq!(sum(&hand(json!("regular"), 3000.0)), (900.0, 1050.0));
        assert_eq!(sum(&hand(json!("bb_blind_first"), 3000.0)), (100.0, 250.0));
        assert_eq!(sum(&hand(json!("bb_ante_first"), 3000.0)), (100.0, 250.0));
        // Short of both: what is left after the blind.
        assert_eq!(sum(&hand(json!("bb_blind_first"), 130.0)), (30.0, 180.0));
        let unsaid = hand(Value::Null, 3000.0);
        assert!(ante_unsaid(&unsaid) && !ante_unsaid(&hand(json!("regular"), 3000.0)));
        // Prizes a big blind is worth, by the pot of the hand.
        let worth = |kind: &str| {
            let h = hand(json!(kind), 3000.0);
            line::prizes_per_bb(&h, &[50.0, 30.0, 20.0], 0, 8, &posted(&h)).unwrap()
        };
        assert!((worth("regular") - worth("bb_blind_first")).abs() > 1e-4, "{} {}", worth("regular"), worth("bb_blind_first"));
    }

    #[test]
    fn the_ending_pays_the_pot_and_calls_a_small_gap_rake() {
        let e = ending(&hand());
        assert_eq!(e["how"], "fold");
        assert_eq!(e["pot"], json!(2050.0));
        // 50 of 2050 not paid out: within what rake can be.
        assert_eq!(e["rake"], json!(50.0));
        assert_eq!(e["hero_net"], json!(2000.0 + 1500.0 - 2425.0));
        // Half the pot missing is not rake.
        let mut h = hand();
        h["text"] = json!("Hero collected 1000 from pot\n");
        let e = ending(&h);
        assert_eq!(e["rake"], Value::Null);
        assert_eq!(e["unexplained"], json!(1050.0));
        // Nothing in the text: the one player left takes the pot, the rake is unknown.
        h["text"] = json!("");
        let e = ending(&h);
        assert_eq!(e["won"][5], json!(2050.0));
        assert_eq!(e["from_text"], false);
        assert_eq!(e["rake"], Value::Null);
    }

    /// ODDS' money as the hand was played (GTOpen's `moneyAt`): a bet faced, a raise faced, a bet bigger than the
    /// hero can call, and nothing faced.
    #[test]
    fn the_money_at_a_decision() {
        let m = |v: &[(usize, f64)]| v.iter().copied().collect::<BTreeMap<usize, f64>>();
        // Flop pot 1250, both 7500 behind; on the flop the other player bets 400.
        let (street, post) = (m(&[(1, 400.0)]), m(&[(1, 400.0)]));
        let x = Money::at(Seat { pot: 1250.0, behind: 7500.0, street: &street, post: &post }, 0, 1, 7500.0, Some((1, 400.0, false, 400.0)));
        assert_eq!((x.pot, x.call, x.bet, x.before, x.raise), (1650.0, 400.0, 400.0, 1250.0, false));
        assert_eq!(x.room, 7500.0);
        // The hero bet 400 earlier on the turn (post 400 on the flop each, then 400 more for the hero), the other
        // player raises to 1200: 800 to call, the raise put in 1200, the pot before it 1250 + 800 + 400.
        let (street, post) = (m(&[(0, 400.0), (1, 1200.0)]), m(&[(0, 800.0), (1, 1600.0)]));
        let x = Money::at(Seat { pot: 1250.0, behind: 7500.0, street: &street, post: &post }, 0, 1, 7500.0, Some((1, 1200.0, true, 1200.0)));
        assert_eq!((x.pot, x.call, x.bet, x.before, x.raise, x.to), (3650.0, 800.0, 1200.0, 2450.0, true, 1200.0));
        // A shove of 3000 into a hero with 1000 left: 1000 to call, the 2000 over comes back.
        let (street, post) = (m(&[(1, 3000.0)]), m(&[(1, 3000.0)]));
        let x = Money::at(Seat { pot: 1250.0, behind: 1000.0, street: &street, post: &post }, 0, 1, 7500.0, Some((1, 3000.0, false, 3000.0)));
        assert_eq!((x.pot, x.call, x.bet, x.before), (2250.0, 1000.0, 1000.0, 1250.0));
        assert_eq!(x.room, 1000.0);
        // Nothing faced: no call, no bet.
        let (street, post) = (m(&[]), m(&[(0, 400.0), (1, 400.0)]));
        let x = Money::at(Seat { pot: 1250.0, behind: 7500.0, street: &street, post: &post }, 0, 1, 7500.0, None);
        assert_eq!((x.pot, x.call, x.bet), (2050.0, 0.0, 0.0));
        assert_eq!(x.room, 7100.0);
    }

    #[test]
    fn the_sizes_are_in_percent_of_the_pot() {
        // Flop pot 1250: a 400 bet is 32 %; the river pot 2050: 1500 is 73 %.
        let s = hand_sizes(&hand(), 1250.0);
        assert_eq!(s["flop"]["bet"], json!([32.0]));
        assert_eq!(s["river"]["bet"], json!([73.0]));
        assert!(s.get("turn").is_none());
    }

    /// postflop_node's actions as describe_action writes them (chips of the fixture hand: 200 a big blind).
    fn tree(sizes: &[(f64, bool)]) -> Vec<Value> {
        let mut v = vec![json!({"token": "c", "action": "check", "label": "Check"})];
        for &(amount, allin) in sizes {
            v.push(json!({"token": format!("b{amount}"), "action": "bet", "allin": allin, "amount": amount, "to": 625.0 + amount,
                          "pct_pot": amount / 2500.0 * 100.0, "label": if allin { format!("All-in {amount}") } else { format!("Bet {amount} ({:.0}%)", amount / 25.0) }}));
        }
        v
    }

    #[test]
    fn a_bet_maps_to_the_all_in_only_when_it_is_one_or_near_it() {
        // The fixture hand's river: the hero bets 1500 (7.5 bb) with 6850 behind in the tree. The smaller tree
        // (over the memory limit) has check and all-in only: the bet is not in it (it used to be graded as the all-in).
        let small = tree(&[(6850.0, true)]);
        assert_eq!(pick_action("raise", 1500.0, false, &small), None);
        // The full tree has a 70% bet: that one.
        let full = tree(&[(1750.0, false), (6850.0, true)]);
        assert_eq!(pick_action("raise", 1500.0, false, &full), Some(1));
        // An all-in is the all-in; a bet of at least half the all-in may be read as it; check, call and fold map.
        assert_eq!(pick_action("raise", 6850.0, true, &full), Some(2));
        assert_eq!(pick_action("raise", 5000.0, false, &small), Some(1));
        assert_eq!(pick_action("raise", 5000.0, false, &full), Some(2));
        assert_eq!(pick_action("check", 0.0, false, &full), Some(0));
        assert_eq!(pick_action("call", 625.0, false, &full), None, "no call at a check / bet node");
        // The golden hand: 4000 into 4750 with 5775 behind maps to the 50% bet (2375), as before.
        let flop = vec![json!({"token": "c", "action": "check", "label": "Check"}),
                        json!({"action": "bet", "allin": false, "amount": 2375.0, "to": 2375.0, "pct_pot": 50.0, "label": "Bet 2375 (50%)"}),
                        json!({"action": "bet", "allin": true, "amount": 5775.0, "to": 5775.0, "pct_pot": 121.6, "label": "All-in 5775"})];
        assert_eq!(pick_action("raise", 4000.0, false, &flop), Some(1));
    }

    #[test]
    fn labels_are_in_big_blinds() {
        let full = tree(&[(1750.0, false), (6850.0, true)]);
        assert_eq!(label_bb(&full[0], 200.0), "Check");
        assert_eq!(label_bb(&full[1], 200.0), "Bet 8.75 bb (70%)");
        assert_eq!(label_bb(&full[2], 200.0), "All-in 34.3 bb");
        assert_eq!(label_bb(&json!({"action": "call", "amount": 625.0, "label": "Call 625"}), 200.0), "Call 3.13 bb");
        assert_eq!(label_bb(&json!({"action": "fold", "label": "Fold"}), 200.0), "Fold");
        assert_eq!(played_text("raise", false, 1500.0, false, 200.0), "Bet 7.5 bb");
        assert_eq!(played_text("raise", true, 1200.0, false, 200.0), "Raise 6 bb");
        assert_eq!(played_text("call", true, 400.0, false, 200.0), "Call 2 bb");
        assert_eq!(fmt_bb(11.875), "11.9");
        assert_eq!(fmt_bb(2.0), "2");
    }

    #[test]
    fn the_replay_says_bet_or_raise_in_big_blinds() {
        let r = replay_actions(&hand());
        let at = |k: usize| (r[k]["verb"].as_str().unwrap().to_string(), r[k]["text"].as_str().unwrap_or("").to_string(), r[k]["chips"].as_str().unwrap_or("").to_string());
        // Preflop the big blind is the first bet: the open is a raise (to 2.5 bb).
        assert_eq!(at(2), ("raise".into(), "raises to 2.5 bb".into(), "raises to 500".into()));
        assert_eq!(at(5), ("call".into(), "calls 1.5 bb".into(), "calls 300".into()));
        // Flop: charlie's "raise 400" is the street's first bet (the audit's "charlie raise 2.0 bb").
        assert_eq!(at(7), ("bet".into(), "bets 2 bb".into(), "bets 400".into()));
        assert_eq!(at(8), ("call".into(), "calls 2 bb".into(), "calls 400".into()));
        assert_eq!(at(9).1, "checks");
        // River: the hero bets 7.5 bb ("You raise 7.5 bb" before).
        assert_eq!(at(11), ("bet".into(), "bets 7.5 bb".into(), "bets 1500".into()));
        assert_eq!(at(12).1, "folds");
        // The import's own fields stay.
        assert_eq!(r[11]["action"], "raise");
        assert_eq!(r[11]["amount"], json!(1500.0));
    }

    #[test]
    fn a_hand_read_twice_is_kept_once() {
        let mut v = vec![hand(), hand(), json!({"site": "gg", "id": "1"}), json!({"id": null}), json!({"id": null})];
        assert_eq!(dedupe(&mut v), 1);
        assert_eq!(v.len(), 4);
    }
}
