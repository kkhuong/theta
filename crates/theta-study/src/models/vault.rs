//! A player model from VAULT, the owner's hand database (`~/Code/hand-vault`; the SQLite file
//! `~/Library/Application Support/Hand Vault/hand-vault.db`, table `hands`: one row per hand with
//! the whole hand as JSON). Study only: no HUD, no overlay, no site connector.
//!
//! The database is opened **read-only** through the `sqlite3` program (`mode=ro`; when the file's
//! folder cannot take SQLite's lock files, `immutable=1`), with `query_only` on: nothing is ever
//! written. Each hand's actions are replayed: every decision of the chosen player (or of every
//! opponent: the population) is put in its spot (preflop `SPOTS` by position, postflop `STATS` by
//! street), and each number is the share of those decisions, measured, with its count as `n`.
//! Spots seen fewer than `min_n` times are left out (the model then falls back to equilibrium).

use super::corrections::{Cell, HandRow, Shares, Table};
use super::profile::{Act, List, Number, Profile, Stat};
use super::{evidence_counts, normalize, positions, Place};
use crate::Output;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub fn schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "properties": {
            "db": {"type": "string", "description": "VAULT's database (default: VAULT_DB, else ~/Library/Application Support/Hand Vault/hand-vault.db)."},
            "player": {"type": "string", "description": "One player's name as the site writes it. Leave out for the population."},
            "include_hero": {"type": "boolean", "default": false, "description": "Population: count the hero too."},
            "site": {"type": "string", "description": "acr, gg, ... (the hand's site)."},
            "format": {"type": "string", "description": "mtt or cash."},
            "tour_type": {"type": "string", "description": "NORMAL, SAT, PKO, MBPKO ... (VAULT's tournament type)."},
            "min_players": {"type": "integer", "description": "Players dealt, at least."},
            "max_players": {"type": "integer", "description": "Players dealt, at most."},
            "min_bb": {"type": "number", "description": "The player's stack at the start of the hand, at least this many big blinds."},
            "max_bb": {"type": "number", "description": "... at most this many."},
            "since": {"type": "string", "description": "Hands played on or after this date (YYYY-MM-DD)."},
            "until": {"type": "string", "description": "Hands played before this date."},
            "min_n": {"type": "integer", "default": 20, "description": "Leave out a number seen fewer times (equilibrium instead); raise-correction cells too."},
            "corrections": {"type": "boolean", "default": true, "description": "Count raise corrections (profile version 2): for each spot facing a raise, the shares by the raiser's position, the raise faced as % of the effective stack and the effective stack, and by hand group where the player's cards are always known (the hero's own hands)."},
            "save": {"type": "string", "description": "Save the profile as a model of this name."},
            "overwrite": {"type": "boolean", "default": false},
            "description": {"type": "string"},
            "dir": {"type": "string", "description": "The models folder."},
        }
    })
}

use theta_history::vault::{default_db, quote, query};
use theta_preflop::positions::group_of;

#[derive(Default)]
struct Counts {
    /// (position, spot) -> (group counts [fold, call, raise, allin], sizes)
    pre: BTreeMap<(String, String), ([u64; 4], Vec<f64>)>,
    /// (street, stat) -> (yes, total), and the sizes of bets and raises
    post: BTreeMap<(String, Stat), (u64, u64)>,
    post_sizes: BTreeMap<(String, Stat), Vec<f64>>,
    hands: u64,
    decisions: u64,
    /// Raise corrections: (position, spot, [raiser, size, stack] with `*`) -> [fold, call, raise, allin]
    corr: BTreeMap<(String, String, [String; 3]), [u64; 4]>,
    /// (position, spot, hand group) -> counts, from decisions whose cards are known (the hero's)
    hand_rows: BTreeMap<(String, String, String), [u64; 4]>,
    /// (position, spot) -> counts of the same decisions (the hand table's base)
    hand_base: BTreeMap<(String, String), [u64; 4]>,
    /// A counted decision facing a raise was not the hero's: a hand table would be biased
    /// (an opponent's cards show only at a showdown), so none is written.
    unknown_cards: bool,
}

struct Filter {
    corrections: bool,
    player: Option<String>,
    include_hero: bool,
    min_bb: Option<f64>,
    max_bb: Option<f64>,
}

fn spot_of(raises: usize, limpers: usize, own: Option<(&str, usize)>) -> &'static str {
    match own {
        None if raises == 0 && limpers == 0 => "rfi",
        None if raises == 0 => "vs_limp",
        None if raises == 1 => "vs_open",
        None => "cold_vs_3bet",
        Some(("raise", 0)) => "vs_3bet",
        Some(("raise", _)) => "vs_4bet",
        Some((_, 0)) => "limp_vs_raise",
        Some(_) => "call_vs_raise",
    }
}

fn add_post(c: &mut Counts, street: &str, stat: Stat, yes: bool) {
    for s in [street, "any"] {
        let e = c.post.entry((s.to_string(), stat)).or_default();
        e.1 += 1;
        if yes {
            e.0 += 1;
        }
    }
}

fn add_size(c: &mut Counts, street: &str, stat: Stat, x: f64) {
    if x.is_finite() && x > 0.0 {
        for s in [street, "any"] {
            c.post_sizes.entry((s.to_string(), stat)).or_default().push(x);
        }
    }
}

/// A row of VAULT's `hands.data`, as far as it is counted.
#[derive(Deserialize)]
struct Row {
    hand: VaultHand,
}

#[derive(Deserialize)]
struct VaultHand {
    level: Option<Level>,
    players: Vec<Player>,
    streets: Vec<Street>,
}

#[derive(Deserialize)]
struct Level {
    bb: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Player {
    seat: i64,
    name: Option<String>,
    stack_start: f64,
    position: Option<String>,
    is_hero: Option<bool>,
    /// Null or a gap: not known.
    hole_cards: Option<Vec<Option<String>>>,
}

#[derive(Deserialize)]
struct Street {
    street: String,
    actions: Vec<Action>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Action {
    seat: i64,
    #[serde(rename = "type")]
    kind: String,
    to_amount: Option<f64>,
    pot_before: Option<f64>,
    is_all_in: Option<bool>,
}

impl Player {
    fn hero(&self) -> bool {
        self.is_hero == Some(true)
    }

    fn group(&self) -> String {
        group_of(self.position.as_deref().unwrap_or("")).to_string()
    }
}

fn count_hand(c: &mut Counts, h: &VaultHand, bb: f64, f: &Filter) {
    let mut targets: BTreeMap<i64, String> = BTreeMap::new();
    // Every seat's stack (bb, before blinds and antes), position group, and the hero's cards.
    let mut seat_info: BTreeMap<i64, (f64, String, Option<&'static str>, bool)> = BTreeMap::new();
    for p in &h.players {
        let cards: Vec<&str> = p.hole_cards.iter().flatten().flatten().map(String::as_str).collect();
        let known = if p.hero() { super::corrections::cards_group(&cards) } else { None };
        seat_info.insert(p.seat, (p.stack_start / bb, p.group(), known, p.hero()));
        let ok = match &f.player {
            Some(want) => p.name.as_ref() == Some(want),
            None => f.include_hero || !p.hero(),
        };
        let stack_bb = p.stack_start / bb;
        let deep_ok = f.min_bb.is_none_or(|m| stack_bb >= m) && f.max_bb.is_none_or(|m| stack_bb <= m);
        if ok && deep_ok {
            targets.insert(p.seat, p.group());
        }
    }
    if targets.is_empty() {
        return;
    }
    c.hands += 1;
    let mut aggressor: Option<i64> = None;
    for Street { street, actions } in &h.streets {
        if street == "preflop" {
            let (mut raises, mut limpers) = (0usize, 0usize);
            let mut own: BTreeMap<i64, (String, usize)> = BTreeMap::new();
            let mut last_to = bb;
            let mut last_raiser: Option<i64> = None;
            let mut folded: Vec<i64> = Vec::new();
            for a in actions {
                let seat = a.seat;
                let mut t = a.kind.clone();
                let to = a.to_amount.unwrap_or(0.0);
                if t == "allin" {
                    t = if to > last_to + theta_runtime::amount::CHIPS_APART { "raise".into() } else { "call".into() };
                }
                if t == "bet" {
                    t = "raise".into();
                }
                let all_in = a.is_all_in.unwrap_or(false);
                if let Some(pos) = targets.get(&seat) {
                    let spot = spot_of(raises, limpers, own.get(&seat).map(|(k, r)| (k.as_str(), *r)));
                    let g = match t.as_str() {
                        "fold" => Some(0),
                        "call" | "check" => Some(1),
                        "raise" if all_in => Some(3),
                        "raise" => Some(2),
                        _ => None,
                    };
                    if let Some(g) = g {
                        c.decisions += 1;
                        let size = if t == "raise" {
                            if raises == 0 { Some(to / bb) } else { Some(to / last_to.max(crate::tolerances::NOT_ZERO)) }
                        } else {
                            None
                        };
                        for p in [pos.as_str(), "any"] {
                            let e = c.pre.entry((p.to_string(), spot.to_string())).or_default();
                            e.0[g] += 1;
                            if let Some(x) = size.filter(|_| !all_in) {
                                e.1.push(x);
                            }
                        }
                        if f.corrections && super::corrections::RAISE_SPOTS.contains(&spot) {
                            if let (Some(r), Some(me)) = (last_raiser, seat_info.get(&seat)) {
                                let own = me.0;
                                let other = seat_info.iter().filter(|(s, _)| **s != seat && !folded.contains(s)).map(|(_, x)| x.0).fold(0.0, f64::max);
                                let sit = super::corrections::Situation {
                                    raiser: seat_info.get(&r).map(|x| x.1.clone()).unwrap_or_default(),
                                    faced_bb: (last_to / bb).min(own),
                                    effective_bb: own.min(other),
                                };
                                for p in [pos.as_str(), "any"] {
                                    for pat in super::corrections::PATTERNS {
                                        c.corr.entry((p.to_string(), spot.to_string(), sit.keys(pat))).or_default()[g] += 1;
                                    }
                                    match me.2 {
                                        Some(hg) => {
                                            c.hand_rows.entry((p.to_string(), spot.to_string(), hg.to_string())).or_default()[g] += 1;
                                            c.hand_base.entry((p.to_string(), spot.to_string())).or_default()[g] += 1;
                                        }
                                        // The hero's cards missing from a hand say nothing about his action: skip it.
                                        None if me.3 => {}
                                        None => c.unknown_cards = true,
                                    }
                                }
                            }
                        }
                    }
                }
                if t == "raise" || t == "call" || t == "check" {
                    own.insert(seat, (t.clone(), raises));
                }
                if t == "fold" {
                    folded.push(seat);
                }
                match t.as_str() {
                    "raise" => {
                        raises += 1;
                        last_to = to;
                        last_raiser = Some(seat);
                        aggressor = Some(seat);
                    }
                    "call" if raises == 0 => limpers += 1,
                    _ => {}
                }
            }
            continue;
        }
        // Postflop.
        let mut bets = 0usize;
        let mut acted: Vec<i64> = Vec::new();
        let mut committed: BTreeMap<i64, f64> = BTreeMap::new();
        let mut faced = 0.0f64;
        let mut street_aggressor: Option<i64> = None;
        for a in actions {
            let seat = a.seat;
            let mut t = a.kind.clone();
            let to = a.to_amount.unwrap_or(0.0);
            let pot = a.pot_before.unwrap_or(0.0);
            if t == "allin" {
                t = if bets == 0 { "bet".into() } else if to > faced + theta_runtime::amount::CHIPS_APART { "raise".into() } else { "call".into() };
            }
            let aggressive = t == "bet" || t == "raise";
            if targets.contains_key(&seat) && (aggressive || t == "check" || t == "call" || t == "fold") {
                c.decisions += 1;
                if bets == 0 {
                    let stat = match aggressor {
                        Some(q) if q == seat => Stat::Cbet,
                        Some(q) if !acted.contains(&q) => Stat::Lead,
                        _ => Stat::Stab,
                    };
                    add_post(c, street, stat, aggressive);
                    if aggressive {
                        add_size(c, street, Stat::BetSizePct, 100.0 * to / pot.max(crate::tolerances::NOT_ZERO));
                    }
                } else {
                    let (fold_stat, raise_stat) = if bets == 1 { (Stat::FoldToBet, Stat::RaiseVsBet) } else { (Stat::FoldToRaise, Stat::Reraise) };
                    add_post(c, street, fold_stat, t == "fold");
                    add_post(c, street, raise_stat, aggressive);
                    if aggressive {
                        let mine = committed.get(&seat).copied().unwrap_or(0.0);
                        let after_call = pot + (faced - mine);
                        add_size(c, street, Stat::RaiseSizePct, 100.0 * (to - faced) / after_call.max(crate::tolerances::NOT_ZERO));
                    }
                }
            }
            if aggressive {
                bets += 1;
                faced = to;
                street_aggressor = Some(seat);
            }
            if t == "call" || aggressive {
                committed.insert(seat, to);
            }
            acted.push(seat);
        }
        aggressor = street_aggressor;
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 }
}

fn round4(x: f64) -> f64 {
    (x * 1e4).round() / 1e4
}

/// The numbers of a profile: by position, by street and the raise corrections.
struct Numbers {
    preflop: List<String, List<String, List<Act, Number>>>,
    postflop: List<String, List<Stat, Number>>,
    corrections: List<String, List<String, Table>>,
}

/// The profile's numbers from the counts.
fn numbers_of(c: &mut Counts, min_n: u64) -> Numbers {
    let mut pre: List<String, List<String, List<Act, Number>>> = List::default();
    // (A size needs fewer: every one is the player's own.)
    let few = min_n.min(10).max(1);
    for ((pos, spot), (g, sizes)) in c.pre.iter_mut().filter(|x| x.1.0.iter().sum::<u64>() >= min_n) {
        let mut entry = List(super::ACTIONS.into_iter().zip(numbers(g)).collect());
        if sizes.len() as u64 >= few {
            let size = if spot == "rfi" || spot == "vs_limp" { Act::RaiseToBb } else { Act::RaiseX };
            let m = median(sizes);
            entry.push(size, Number::measured((m * 100.0).round() / 100.0, sizes.len() as u64));
        }
        pre.at(pos.clone()).push(spot.clone(), entry);
    }
    let mut postflop: List<String, List<Stat, Number>> = List::default();
    for ((street, stat), (yes, total)) in c.post.iter().filter(|x| x.1.1 >= min_n) {
        postflop.at(street.clone()).push(*stat, Number::measured(round4(*yes as f64 / *total as f64), *total));
    }
    for ((street, stat), sizes) in c.post_sizes.iter_mut().filter(|x| x.1.len() as u64 >= few) {
        let m = median(sizes).min(1000.0);
        postflop.at(street.clone()).push(*stat, Number::measured(m.round(), sizes.len() as u64));
    }
    // Keep the positions in table order.
    let place = |p: &str| positions().iter().position(|x| *x == p);
    pre.0.retain(|x| place(&x.0).is_some());
    pre.0.sort_by_key(|x| place(&x.0));
    Numbers { preflop: pre, postflop, corrections: corrections_of(c, min_n) }
}

/// The share of each of [fold, call, raise, allin].
fn numbers(g: &[u64; 4]) -> [Number; 4] {
    let n: u64 = g.iter().sum();
    g.map(|x| Number::measured(round4(x as f64 / n.max(1) as f64), n))
}

fn shares(g: &[u64; 4]) -> Shares {
    let [fold, call, raise, allin] = numbers(g).map(Some);
    Shares { fold, call, raise, allin }
}

/// The raise-correction tables: for every counted entry facing a raise, the cells seen at least
/// `min_n` times (most specific patterns first) and, when every counted decision's cards were
/// known, the hand rows.
fn corrections_of(c: &Counts, min_n: u64) -> List<String, List<String, Table>> {
    use super::corrections::{HANDS, PATTERNS};
    let mut out: List<String, List<String, Table>> = List::default();
    for ((pos, spot), (g, _)) in &c.pre {
        let n: u64 = g.iter().sum();
        if n < min_n || !super::corrections::RAISE_SPOTS.contains(&spot.as_str()) {
            continue;
        }
        let mut cells = Vec::new();
        for pat in &PATTERNS[..] {
            for ((p, s, keys), counts) in &c.corr {
                let shape = [keys[0] != "*", keys[1] != "*", keys[2] != "*"];
                if p != pos || s != spot || shape != *pat || counts.iter().sum::<u64>() < min_n {
                    continue;
                }
                let [raiser, size, stack] = keys.clone();
                cells.push(Cell { shares: shares(counts), raiser, size, stack });
            }
        }
        let mut table = Table { base: shares(g), cells, hands: None, hands_base: None };
        if let Some(hb) = c.hand_base.get(&(pos.clone(), spot.clone())).filter(|_| !c.unknown_cards) {
            let rows: Vec<HandRow> = HANDS.iter().filter_map(|(h, _)| {
                let r = c.hand_rows.get(&(pos.clone(), spot.clone(), h.to_string()))?;
                (r.iter().sum::<u64>() >= min_n).then(|| HandRow { shares: shares(r), hand: h.to_string() })
            }).collect();
            if !rows.is_empty() {
                (table.hands, table.hands_base) = (Some(rows), Some(shares(hb)));
            }
        }
        if !table.cells.is_empty() || table.hands.is_some() {
            out.at(pos.clone()).push(spot.clone(), table);
        }
    }
    out
}

#[derive(Deserialize)]
struct Args {
    db: Option<String>,
    player: Option<String>,
    include_hero: Option<bool>,
    site: Option<String>,
    format: Option<String>,
    tour_type: Option<String>,
    min_players: Option<u64>,
    max_players: Option<u64>,
    min_bb: Option<f64>,
    max_bb: Option<f64>,
    since: Option<String>,
    until: Option<String>,
    min_n: Option<u64>,
    corrections: Option<bool>,
    save: Option<String>,
    overwrite: Option<bool>,
    description: Option<String>,
    dir: Option<String>,
}

pub fn run(args: &Value) -> Result<Output, String> {
    let keys = ["db", "player", "include_hero", "site", "format", "tour_type", "min_players", "max_players", "min_bb", "max_bb", "since", "until", "min_n", "corrections", "save", "overwrite", "description", "dir"];
    super::only(args, &keys)?;
    let a: Args = crate::parse(args)?;
    let db = a.db.map(PathBuf::from).or_else(default_db).ok_or("no VAULT database: give db")?;
    let is = |what: &str, x: &Option<String>| x.as_ref().map(|x| format!("{what} {}", quote(x)));
    // (Of the player a first cut in SQL; the replay checks the name exactly.)
    let named = a.player.as_ref().map(|p| format!("instr(data, {}) > 0", quote(&format!("\"name\":{}", serde_json::to_string(p).unwrap_or_default()))));
    let wh: Vec<String> = [
        Some("1=1".to_string()), is("json_extract(data,'$.hand.site') =", &a.site), is("format =", &a.format), is("tour_type =", &a.tour_type),
        a.min_players.map(|x| format!("players_dealt >= {x}")), a.max_players.map(|x| format!("players_dealt <= {x}")),
        is("played_at >=", &a.since), is("played_at <", &a.until), named,
    ].into_iter().flatten().collect();
    let player = a.player;
    let sql = format!("SELECT big_blind, data FROM hands WHERE {} ORDER BY played_at", wh.join(" AND "));
    let rows = query(&db, &sql)?;
    let filter = Filter { corrections: a.corrections.unwrap_or(true), player: player.clone(), include_hero: a.include_hero.unwrap_or(false), min_bb: a.min_bb, max_bb: a.max_bb };
    let mut c = Counts::default();
    let mut unreadable = 0;
    for line in &rows {
        let Some((bb, data)) = line.split_once('\t') else { unreadable += 1; continue };
        let Ok(Row { hand }) = serde_json::from_str::<Row>(data) else { unreadable += 1; continue };
        let bb = bb.parse::<f64>().ok().filter(|b| *b > 0.0).or_else(|| hand.level.as_ref()?.bb).unwrap_or(0.0);
        if bb <= 0.0 {
            unreadable += 1;
            continue;
        }
        count_hand(&mut c, &hand, bb, &filter);
    }
    if c.hands == 0 {
        return Err(format!("no hand in VAULT matches ({} hands read){}", rows.len(), player.map(|p| format!(" for player \"{p}\"")).unwrap_or_default()));
    }
    let min_n = a.min_n.unwrap_or(20);
    let Numbers { preflop, postflop, corrections } = numbers_of(&mut c, min_n);
    let who = player.clone().unwrap_or_else(|| "population".into());
    let mut filters = Map::new();
    for k in ["site", "format", "tour_type", "min_players", "max_players", "min_bb", "max_bb", "since", "until", "include_hero"] {
        if let Some(v) = args.get(k) {
            filters.insert(k.into(), v.clone());
        }
    }
    let p = Profile {
        name: a.save.clone().unwrap_or_else(|| format!("vault {who}")),
        description: a.description.unwrap_or_else(|| format!("VAULT, {who}: {} hands, {} decisions", c.hands, c.decisions)),
        kind: "vault".into(),
        preflop,
        postflop,
        source: Some(json!({"vault": {"db": db, "who": who, "filters": filters, "hands": c.hands, "decisions": c.decisions, "min_n": min_n, "read": "read-only (sqlite3 mode=ro, query_only)"}})),
        created: None,
        updated: None,
        version: (!corrections.is_empty()).then_some(super::PROFILE_VERSION),
        corrections: Some(corrections).filter(|c| !c.is_empty()),
    };
    // (As a file with it is read: a count that no profile can hold is no profile.)
    let p = normalize(&json!(p), &p.name)?;
    let evidence = evidence_counts(&p);
    let mut text = format!("VAULT {who}: {} hands, {} decisions; {} numbers measured (min n {min_n})", c.hands, c.decisions, evidence.measured);
    let mut out = json!({"profile": p, "evidence": evidence, "hands": c.hands, "decisions": c.decisions, "unreadable": unreadable});
    if let Some(k) = super::corrections_of(&p) {
        out["corrections"] = json!(k);
        text.push_str(&format!("; raise corrections: {} situations, {} cells, {} hand rows", k.tables, k.cells, k.hand_rows));
    }
    if c.unknown_cards && !c.corr.is_empty() {
        out["hand_corrections"] = json!("not counted: opponents' cards are known only at a showdown (no folds), so a hand table would be biased; build a model of the hero (player = the hero's name) for one");
    }
    if let Some(name) = &a.save {
        let place = Place::of(name, a.overwrite.unwrap_or(false), a.dir.as_deref())?;
        out["saved"] = json!(name);
        out["path"] = json!(place.path);
        out["profile"] = place.write(p)?;
        text.push_str(&format!("\nsaved as {name} ({})", place.path.display()));
    }
    Ok(Output { json: out, text })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The population's first-in frequencies on the button, from the JSON replay, against a direct
    /// count on VAULT's own `actions` table. Runs only where VAULT's database is (the owner's Mac).
    #[test]
    fn vault_model_matches_a_direct_count() {
        let Some(db) = default_db().filter(|d| d.is_file()) else {
            eprintln!("no VAULT database here: skipped");
            return;
        };
        let modified = std::fs::metadata(&db).and_then(|m| m.modified()).ok();
        let r = run(&json!({"db": db, "min_n": 1})).unwrap().json;
        let rfi = &r["profile"]["preflop"]["BTN"]["rfi"];
        let n = rfi["raise"]["n"].as_u64().unwrap();
        let raise = rfi["raise"]["value"].as_f64().unwrap() + rfi["allin"]["value"].as_f64().unwrap();
        let fold = rfi["fold"]["value"].as_f64().unwrap();
        let rows = query(
            &db,
            "SELECT count(*), sum(type='raise' OR type='allin'), sum(type='fold') FROM actions a WHERE street='preflop' AND position='BTN' AND is_hero=0 \
             AND NOT EXISTS (SELECT 1 FROM actions b WHERE b.hand_id=a.hand_id AND b.street='preflop' AND b.seq<a.seq AND b.type<>'fold')",
        )
        .unwrap();
        let cols: Vec<f64> = rows[0].split('\t').map(|x| x.parse().unwrap()).collect();
        assert_eq!(n as f64, cols[0], "same decisions counted");
        assert!((raise - cols[1] / cols[0]).abs() < 1e-3, "raise {raise} vs {}", cols[1] / cols[0]);
        assert!((fold - cols[2] / cols[0]).abs() < 1e-3, "fold {fold} vs {}", cols[2] / cols[0]);
        // Postflop: the population's fold to a flop bet against the actions table (bets are the first aggression of the street).
        let ftb = &r["profile"]["postflop"]["flop"]["fold_to_bet"];
        let rows = query(
            &db,
            "SELECT count(*), sum(type='fold') FROM actions a WHERE street='flop' AND is_hero=0 AND type IN ('fold','call','raise','allin') \
             AND (SELECT count(*) FROM actions b WHERE b.hand_id=a.hand_id AND b.street='flop' AND b.seq<a.seq AND b.type IN ('bet','raise','allin')) = 1",
        )
        .unwrap();
        let cols: Vec<f64> = rows[0].split('\t').map(|x| x.parse().unwrap()).collect();
        assert_eq!(ftb["n"].as_u64().unwrap() as f64, cols[0], "facing exactly one flop bet");
        assert!((ftb["value"].as_f64().unwrap() - cols[1] / cols[0]).abs() < 1e-3);
        // Read-only: the file is untouched.
        assert_eq!(modified, std::fs::metadata(&db).and_then(|m| m.modified()).ok());
    }

    /// One hand replayed: the context of a decision facing a raise and the hero's hand group.
    #[test]
    fn counts_the_context_and_the_heros_hand() {
        let read = |v: &Value| serde_json::from_value::<Row>(v.clone()).unwrap().hand;
        let p = |seat: i64, name: &str, stack: f64, pos: &str, hero: bool, cards: Value| {
            json!({"seat": seat, "name": name, "stackStart": stack, "position": pos, "isHero": hero, "holeCards": cards})
        };
        let a = |seat: i64, t: &str, to: f64| json!({"seat": seat, "type": t, "toAmount": to, "potBefore": 0, "isAllIn": false});
        let hand = json!({"hand": {"players": [p(1, "co", 3000.0, "CO", false, Value::Null), p(2, "me", 2400.0, "BB", true, json!(["Ad", "5d"])),
                                               p(3, "sb", 5000.0, "SB", false, Value::Null)],
                                   "streets": [{"street": "preflop", "actions": [a(1, "raise", 250.0), a(3, "fold", 0.0), a(2, "call", 250.0)]}]}});
        let mut c = Counts::default();
        let f = Filter { corrections: true, player: Some("me".into()), include_hero: false, min_bb: None, max_bb: None };
        count_hand(&mut c, &read(&hand), 100.0, &f);
        assert!(!c.unknown_cards);
        // CO raised to 2.5bb; effective stack min(24, 30) = 24bb (the SB folded): 10.4 % of it.
        let key = ("BB".to_string(), "vs_open".to_string(), ["CO".to_string(), "10-20%".to_string(), "20-35bb".to_string()]);
        assert_eq!(c.corr.get(&key), Some(&[0, 1, 0, 0]));
        assert_eq!(c.hand_rows.get(&("BB".to_string(), "vs_open".to_string(), "suited_ace".to_string())), Some(&[0, 1, 0, 0]));
        // The population (opponents only) would not know the cards.
        let mut c = Counts::default();
        let f = Filter { corrections: true, player: None, include_hero: true, min_bb: None, max_bb: None };
        let mut h2 = hand.clone();
        h2["hand"]["players"][1]["isHero"] = json!(false);
        count_hand(&mut c, &read(&h2), 100.0, &f);
        // A row whose names are others is no hand of nobody: it does not read.
        let mut h3 = hand.clone();
        let players = h3["hand"].as_object_mut().unwrap().remove("players").unwrap();
        h3["hand"]["playrs"] = players;
        assert!(serde_json::from_value::<Row>(h3).is_err());
        assert!(c.unknown_cards && c.hand_rows.is_empty());
    }

    /// Raise corrections: the population's big blind facing one raise, split by the raiser's
    /// position, against a direct count on VAULT's `actions` table (the last raise before the
    /// BB's first action; U7-U9 are EP). Runs only where VAULT's database is (the owner's Mac).
    #[test]
    fn correction_counts_match_a_direct_sql_count() {
        let Some(db) = default_db().filter(|d| d.is_file()) else {
            eprintln!("no VAULT database here: skipped");
            return;
        };
        let modified = std::fs::metadata(&db).and_then(|m| m.modified()).ok();
        let r = run(&json!({"db": db, "min_n": 1})).unwrap().json;
        let table = &r["profile"]["corrections"]["BB"]["vs_open"];
        assert!(table["cells"].as_array().is_some_and(|c| !c.is_empty()), "{table}");
        let rows = query(
            &db,
            "SELECT CASE r.position WHEN 'BTN' THEN 'BTN' WHEN 'CO' THEN 'CO' WHEN 'HJ' THEN 'HJ' WHEN 'LJ' THEN 'LJ' WHEN 'SB' THEN 'SB' WHEN 'BB' THEN 'BB' ELSE 'EP' END AS rp, \
             count(*), sum(a.type='fold'), sum(a.type IN ('call','check')), sum(a.type IN ('raise','allin') AND a.is_allin=1) \
             FROM actions a JOIN actions r ON r.hand_id = a.hand_id AND r.street = 'preflop' \
               AND r.seq = (SELECT max(x.seq) FROM actions x WHERE x.hand_id = a.hand_id AND x.street = 'preflop' AND x.seq < a.seq AND x.type IN ('raise','allin')) \
             WHERE a.street = 'preflop' AND a.position = 'BB' AND a.is_hero = 0 \
               AND (SELECT count(*) FROM actions x WHERE x.hand_id = a.hand_id AND x.street = 'preflop' AND x.seq < a.seq AND x.type IN ('raise','allin')) = 1 \
               AND NOT EXISTS (SELECT 1 FROM actions y WHERE y.hand_id = a.hand_id AND y.street = 'preflop' AND y.seq < a.seq AND y.seat = a.seat) \
             GROUP BY rp",
        )
        .unwrap();
        assert!(!rows.is_empty());
        let mut total = 0.0;
        for row in &rows {
            let c: Vec<&str> = row.split('\t').collect();
            let x: Vec<f64> = c[1..].iter().map(|v| v.parse().unwrap()).collect();
            total += x[0];
            let cell = table["cells"].as_array().unwrap().iter().find(|k| k["raiser"] == c[0] && k["size"] == "*" && k["stack"] == "*")
                .unwrap_or_else(|| panic!("no cell for raiser {}", c[0]));
            assert_eq!(cell["fold"]["n"].as_u64().unwrap() as f64, x[0], "raiser {}: decisions", c[0]);
            for (a, k) in [("fold", 1), ("call", 2), ("allin", 3)] {
                assert!((cell[a]["value"].as_f64().unwrap() - x[k] / x[0]).abs() < 1e-3, "raiser {} {a}: {} vs {}", c[0], cell[a]["value"], x[k] / x[0]);
            }
        }
        assert_eq!(table["base"]["fold"]["n"].as_u64().unwrap() as f64, total, "the cells add up to the base");
        // Population: opponents' cards show only at a showdown, so no hand rows.
        assert!(table.get("hands").is_none());
        assert_eq!(modified, std::fs::metadata(&db).and_then(|m| m.modified()).ok());
    }
}
