//! Replays the hand-history samples in `tests/data/history/samples/` and checks the import against the
//! recorded results: HRC's own (`tests/data/history/hrc/`, written by `re/harness/history_fixtures.sh`),
//! or theta's (`tests/data/history/theta/`) for a sample HRC gets wrong, with the names of the
//! differences (docs/reference/hrc-differences.md) beside it.
//!
//! `GOLDEN_UPDATE=1` records theta's result for every sample that differs from its recording; the
//! test then fails until the new file's `differs` names why HRC is wrong there.
//!
//! Everything HRC extracts is compared: per hand the id, date, tournament,
//! blinds, seats in action order with stacks, bounties and hole cards, the
//! hero, every action and board, the text, and the values HRC derives (solver
//! setup, effective stack, push-or-fold filters); per file which parser took
//! each piece and which hands it rejected.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use theta_history::{self as history, Event, Hand, PlayerAction, Site, Tournament};
use theta_preflop::betting::ActionKind;

/// The fixtures; `re/harness/history_fuzz.py` points this at its own directory.
fn dir(name: &str) -> PathBuf {
    match std::env::var("THETA_HISTORY_FIXTURES") {
        Ok(other) => PathBuf::from(other).join(name),
        Err(_) => PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data/history")
            .join(name),
    }
}

/// The text as HRC read it: it lets ICU guess the character set, which the port does not
/// reproduce, so the test decodes with ICU's answer. `None` for a guess that is not handled.
fn decode_like_hrc(bytes: &[u8], charset: &str) -> Option<String> {
    match charset {
        "UTF-8" => Some(String::from_utf8_lossy(bytes).into_owned()),
        "ISO-8859-1" => Some(bytes.iter().map(|&b| b as char).collect()),
        _ => None,
    }
}

fn class_name(site: Site) -> String {
    // HRC's class `nI` is `C_nI_` in the decompiled sources: an underscore after each capital.
    let mut name = String::from("C_");
    for c in site.hrc_class().chars() {
        name.push(c);
        if c.is_ascii_uppercase() {
            name.push('_');
        }
    }
    name
}

fn action(a: &PlayerAction) -> Value {
    let kind = match a.kind {
        ActionKind::Fold => "F",
        ActionKind::Check => "X",
        ActionKind::Call => "C",
        ActionKind::Raise => "R",
    };
    json!({"street": a.street, "player": a.player, "type": kind, "amount": a.amount, "allIn": a.all_in})
}

fn tournament(t: &Option<Tournament>) -> Value {
    match t {
        None => Value::Null,
        Some(t) => json!({
            "id": t.id, "first": t.first_hand, "last": t.last_hand,
            "buyIn": t.buy_in, "fee": t.fee, "runners": t.entrants,
        }),
    }
}

/// `C_mU_.m1896_a` as the harness prints it: an array with one slot per bit of the set, filled with
/// the cards. Sets HRC builds from unreadable cards have bits that are no card; their slots stay null.
fn card_names(set: u64) -> Vec<Option<String>> {
    let mut names: Vec<Option<String>> = history::jtext::card_names(set)
        .into_iter()
        .map(Some)
        .collect();
    names.resize(set.count_ones() as usize, None);
    names
}

fn hand(h: &Hand) -> Value {
    let seats: Vec<Value> = h
        .seats
        .iter()
        .map(|s| {
            json!({
                "name": s.name, "seat": s.seat, "stack": s.stack, "bounty": s.bounty,
                "cards": (s.cards as i64).to_string(), "cardNames": card_names(s.cards),
                "handClass": s.hand_class().map_or(-1, |c| c as i64),
            })
        })
        .collect();
    let events: Vec<Value> = h
        .events
        .iter()
        .map(|e| match e {
            Event::Action(a) => action(a),
            Event::Board { street, cards } => json!({
                "board": street, "cards": (*cards as i64).to_string(),
                "cardNames": card_names(*cards),
            }),
        })
        .collect();
    let setup = h.setup();
    let actions = |list: Vec<PlayerAction>| -> Value { list.iter().map(action).collect() };
    json!({
        "id": h.id,
        "date": h.date,
        "tournament": tournament(&h.tournament),
        "blinds": h.blind_chips,
        "skipSb": h.skip_sb,
        "movingBu": h.moving_button,
        "hero": h.hero.map_or(-1, |x| x as i64),
        "seats": seats,
        "events": events,
        "text": h.text,
        "derived": {
            "players": h.seats.len(),
            "stacks": h.stacks(),
            "blinds": h.blinds(),
            "hasBounties": h.has_bounties(),
            "setup": {
                "stacks": setup.stacks,
                "blinds": [setup.big_blind, setup.small_blind, setup.ante],
                "skipSb": setup.skip_sb,
                "movingBu": setup.moving_button,
                "bounties": h.bounties(),
                "anteType": 0,
                "straddleType": 0,
            },
            "heroClass": h.hero_seat().map(|s| s.hand_class().map_or(-1, |c| c as i64)),
            "heroActions": actions(h.hero_actions()),
            "streets": (0..4).map(|s| actions(h.street_actions(s))).collect::<Vec<_>>(),
            "effectiveStack": h.effective_stack(),
            "pushFold": h.is_push_fold(false),
            "pushFoldStrict": h.is_push_fold(true),
        },
    })
}

/// Compares two JSON values, numbers by value (Gson writes `150.0`, serde `150`).
fn diff(path: &str, ours: &Value, theirs: &Value, out: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Number(a), Value::Number(b)) => {
            if a.as_f64() != b.as_f64() {
                out.push(format!("{path}: {a} (theta) != {b} (recorded)"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!(
                    "{path}: {} entries (theta) != {} (recorded)",
                    a.len(),
                    b.len()
                ));
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                diff(&format!("{path}[{i}]"), x, y, out);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for key in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                diff(
                    &format!("{path}.{key}"),
                    a.get(key).unwrap_or(&Value::Null),
                    b.get(key).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        _ => {
            if ours != theirs {
                let short = |v: &Value| v.to_string().chars().take(120).collect::<String>();
                out.push(format!(
                    "{path}: {} (theta) != {} (recorded)",
                    short(ours),
                    short(theirs)
                ));
            }
        }
    }
}

fn samples() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir("samples"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> Value {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap()
}

/// The recorded result of a sample: theta's where HRC is wrong, else HRC's.
fn recorded(name: &str) -> Value {
    let (theirs, own) = (dir("hrc").join(name), dir("theta").join(name));
    if !own.exists() {
        return read(&theirs);
    }
    assert!(!theirs.exists(), "{name}: recorded twice");
    let recording = read(&own);
    let differences = include_str!("../../../docs/reference/hrc-differences.md");
    let named = recording["differs"].as_array().unwrap();
    assert!(
        !named.is_empty(),
        "{name}: why HRC is wrong here is not named"
    );
    for entry in named {
        let entry = entry.as_str().unwrap();
        assert!(
            differences.contains(&format!("**{entry}**")),
            "{name}: no entry \"{entry}\" in hrc-differences.md"
        );
    }
    recording["result"].clone()
}

/// Compares the results by the name of their recording. With `GOLDEN_UPDATE=1` those that differ are recorded.
fn check(results: &[(String, Value)], compare: impl Fn(&Value, Value, &mut Vec<String>)) {
    let update = std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1");
    let mut problems = Vec::new();
    for (name, ours) in results {
        let mut out = Vec::new();
        compare(ours, recorded(name), &mut out);
        if update && !out.is_empty() {
            let own = dir("theta").join(name);
            let differs = if own.exists() {
                read(&own)["differs"].clone()
            } else {
                json!([])
            };
            std::fs::write(
                &own,
                format!("{}\n", json!({"differs": differs, "result": ours})),
            )
            .unwrap();
            let _ = std::fs::remove_file(dir("hrc").join(name));
        }
        problems.extend(out.into_iter().map(|p| format!("{name}: {p}")));
    }
    assert!(
        problems.is_empty(),
        "{} differences:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// 888 hands without a date get the time of the import in HRC and no date here.
fn undated(hand: &Value) -> bool {
    hand["date"].is_null()
        && hand["tournament"]["first"].is_null()
        && hand["text"]
            .as_str()
            .is_some_and(|t| t.contains("Blinds No Limit Holdem"))
}

fn without_date(hand: &mut Value) {
    hand["date"] = Value::Null;
    hand["tournament"]["first"] = Value::Null;
    hand["tournament"]["last"] = Value::Null;
}

/// An import as HRC's is recorded.
fn result(mut import: history::Import) -> Value {
    let hands: Vec<Value> = import.hands.iter().map(hand).collect();
    let chunks: Vec<Value> = import
        .chunks
        .iter()
        .map(|c| match c.site {
            None => json!({"length": c.length, "parser": null}),
            Some(site) => json!({
                "length": c.length, "parser": class_name(site),
                "items": c.rejected.iter().map(Option::is_none).collect::<Vec<_>>(),
            }),
        })
        .collect();
    let sorted = import.newest_first();
    import.merge_tournaments();
    let merged: Vec<Value> = import
        .hands
        .iter()
        .map(|h| tournament(&h.tournament))
        .collect();
    json!({"hands": hands, "chunks": chunks, "sorted": sorted, "merged": merged})
}

#[test]
fn imports_are_as_recorded() {
    let mut per_site = std::collections::BTreeMap::<&str, usize>::new();
    let mut results = Vec::new();
    for sample in samples() {
        let name = format!("{sample}.json");
        // What ICU took the file for is said by HRC's recording; theirs that are recorded as theta's are plain UTF-8.
        let theirs = dir("hrc").join(&name);
        let charset = if theirs.exists() {
            read(&theirs)[0]["charset"].clone()
        } else {
            json!("UTF-8")
        };
        let bytes = std::fs::read(dir("samples").join(&sample)).unwrap();
        let text = decode_like_hrc(&bytes, charset.as_str().unwrap_or(""))
            .unwrap_or_else(|| panic!("{sample}: ICU read it as {charset}"));
        let import = history::import(&text).unwrap_or_else(|e| panic!("{sample}: {}", e.0));
        for h in &import.hands {
            *per_site.entry(h.site.id()).or_default() += 1;
        }
        results.push((name, result(import)));
    }
    check(&results, |ours, mut recorded, out| {
        // HRC's recording is a list of one file.
        let mut theirs = if recorded.is_array() {
            recorded[0].take()
        } else {
            recorded
        };
        let mut any_undated = false;
        for (o, t) in ours["hands"]
            .as_array()
            .unwrap()
            .iter()
            .zip(theirs["hands"].as_array_mut().into_iter().flatten())
        {
            if undated(o) {
                any_undated = true;
                without_date(t);
            }
        }
        diff("hands", &ours["hands"], &theirs["hands"], out);
        diff("chunks", &ours["chunks"], &theirs["chunks"], out);
        // With an undated hand in the file, HRC's order by date and the tournament's span differ too.
        if !any_undated {
            diff("sorted", &ours["sorted"], &theirs["sorted"], out);
            diff("merged", &ours["merged"], &theirs["merged"], out);
        }
    });
    if std::env::var("THETA_HISTORY_FIXTURES").is_ok() {
        return;
    }
    // Every format is covered by at least three hands.
    for site in Site::ALL {
        assert!(
            per_site.get(site.id()).copied().unwrap_or(0) >= 3,
            "too few hands for {}",
            site.id()
        );
    }
}

/// `tests/data/history/dates.json` holds date texts per format, `dates_hrc.json` what the JDK's
/// `SimpleDateFormat` and `DateTimeFormatter` make of them (`re/harness/history.sh dates`).
#[test]
fn dates_match_java() {
    use theta_history::jdate::{format, SimpleDateFormat, StrictFormat, ZoneMemory};
    let read = |name: &str| -> Value {
        serde_json::from_str(&std::fs::read_to_string(dir(name)).unwrap()).unwrap()
    };
    // `zone_dates*.json`: dates with a zone name at random moments of 1900 to 2100, many near the
    // hours at which clocks change, and some of 1600 to 2400 (`re/harness/compare_zones.py --save`).
    let lists = |name: &str| read(name).as_array().unwrap().clone();
    let cases = [lists("dates.json"), lists("zone_dates.json")].concat();
    let expected = [lists("dates_hrc.json"), lists("zone_dates_hrc.json")].concat();
    let mut problems = Vec::new();
    let mut checked = 0;
    for (case, results) in cases.iter().zip(&expected) {
        let pattern = case["pattern"].as_str().unwrap();
        // One formatter per list: a zone name it parsed is remembered for the next text.
        let mut memory = ZoneMemory::default();
        for (text, theirs) in case["texts"]
            .as_array()
            .unwrap()
            .iter()
            .zip(results.as_array().unwrap())
        {
            let text = text.as_str().unwrap();
            let ours = if case["kind"] == "sdf" {
                SimpleDateFormat::new(pattern).parse(text, &mut memory)
            } else {
                match pattern {
                    "yyyy/MM/dd H:mm:ss" => StrictFormat::SlashedHour1,
                    "yyyy/MM/dd HH:mm:ss" => StrictFormat::SlashedHour2,
                    _ => StrictFormat::JavaDate,
                }
                .parse(text)
            };
            checked += 1;
            if ours != theirs.as_i64() {
                let show = |v: Option<i64>| v.map_or("rejected".to_string(), format);
                problems.push(format!(
                    "{pattern} {text:?}: {} (theta) != {} (Java)",
                    show(ours),
                    show(theirs.as_i64())
                ));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "{} of {checked} dates differ:\n{}",
        problems.len(),
        problems.join("\n")
    );
}

/// The clipboard import (`C_pV_.m2191_a`): the first hand of the first format that finds one.
#[test]
fn first_hands_are_as_recorded() {
    if std::env::var("THETA_HISTORY_FIXTURES").is_ok() {
        return;
    }
    let results: Vec<(String, Value)> = samples()
        .into_iter()
        .map(|sample| {
            // The harness reads the file as UTF-8 for this mode.
            let text =
                String::from_utf8(std::fs::read(dir("samples").join(&sample)).unwrap()).unwrap();
            let first = history::first_hand(&text).unwrap_or_else(|e| panic!("{sample}: {}", e.0));
            let first = first
                .and_then(Result::ok)
                .as_ref()
                .map_or(Value::Null, hand);
            (format!("{sample}.clipboard.json"), json!({"hand": first}))
        })
        .collect();
    check(&results, |ours, mut theirs, out| {
        if undated(&ours["hand"]) {
            without_date(&mut theirs["hand"]);
        }
        diff("hand", &ours["hand"], &theirs["hand"], out);
    });
}

/// Cut every sample short at many places and swap in other formats' recognizers: whatever comes
/// out, nothing may panic. (That the results equal HRC's is `re/harness/history_fuzz.py`'s job.)
#[test]
fn damaged_input_does_not_panic() {
    if std::env::var("THETA_HISTORY_FIXTURES").is_ok() {
        return;
    }
    let mut imports = 0;
    for sample in samples().into_iter().filter(|s| !s.starts_with("damaged_")) {
        let text = String::from_utf8(std::fs::read(dir("samples").join(&sample)).unwrap()).unwrap();
        let cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).step_by(23).collect();
        for cut in cuts {
            let _ = history::import(&text[..cut]);
            let _ = history::import(&text[cut..]);
            imports += 2;
        }
        // Every parser on every sample, also the wrong ones.
        for site in Site::ALL {
            let _ = history::parse_with(site, &text, &mut history::State::default());
            let _ = history::recognizes(site, &text);
        }
        let _ = history::first_hand(&text.replace('\n', "\r\n"));
        let _ = history::import(&text.replace("\n", "\n\n"));
    }
    assert!(imports > 5000);
}
