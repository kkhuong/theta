//! What a reader of fleet records does with a record that is wrong, new or not for it: nothing missing passes, nothing unknown
//! is read as something else, wrong labels are found from their own numbers, and private or trial records never leave.

mod datagen_common;

use datagen_common::*;
use serde_json::json;
use theta_api::datagen::{arrays, call};
use theta_api::datagen::hub::{DryRunStore, Store, StoreError};
use theta_api::datagen::form::Spot;
use theta_api::datagen::mixes::{self, Mix};
use theta_api::datagen::record::{self, validate_line, Expect, Record};
use theta_api::datagen::shard::{self, ShardName};
use theta_api::datagen::worker::{self, Options};
use theta_runtime::tempdir::TempDir;

const TRAIN: Expect = Expect { mix: None, block: None, slot: None, net: None, converged: true };

fn code(r: &Record) -> &'static str {
    refusal(r, &Expect::default())
}

/// Every field of a record taken out in turn, wherever it stands: each is missed.
#[test]
fn a_record_with_any_field_missing_is_refused() {
    fn paths(v: &serde_json::Value, at: String, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(m) => m.iter().for_each(|(k, x)| {
                out.push(format!("{at}/{k}"));
                paths(x, format!("{at}/{k}"), out);
            }),
            serde_json::Value::Array(a) => a.iter().enumerate().take(2).for_each(|(i, x)| paths(x, format!("{at}/{i}"), out)),
            _ => {}
        }
    }
    let r = good_record(2, 33);
    let v: serde_json::Value = serde_json::from_str(&line(&r)).unwrap();
    let mut all = Vec::new();
    paths(&v, String::new(), &mut all);
    // (What a draw noted is its own, compared whole against the spot drawn again; without `schema` a line is one from before.)
    // windows: a path in the JSON, no file
    all.retain(|p| !p.starts_with("/beside/draw/provenance/") && p != "/sha256" && p != "/schema" && !p.starts_with("/tags/payoff_detail/"));
    assert!(all.len() > 100, "{}", all.len());
    for p in all {
        let l = edited(&r, |v| {
            let (at, k) = p.rsplit_once('/').unwrap();
            v.pointer_mut(at).unwrap().as_object_mut().unwrap().shift_remove(k).unwrap();
        });
        let e = check_line(&l, &Expect::default()).map(|_| ()).expect_err(&p);
        assert_eq!(e.code(), "schema", "{p}: {e}");
    }
}

#[test]
fn a_field_more_is_left_alone_and_a_kind_unknown_is_passed_over() {
    let r = good_record(1, 33);
    let more = edited(&r, |v| {
        v["weather"] = json!("rain");
        v["outputs"]["players"][1]["variance"] = json!([1, 2]);
    });
    let v = check_line(&more, &Expect::default()).unwrap();
    assert_eq!(v.unknown_fields, ["outputs.players[1].variance", "weather"]);
    // Something that changes what the numbers mean is named in `requires`: not read, and no fault of the record.
    for l in [
        edited(&r, |v| v["requires"].as_array_mut().unwrap().push(json!("straddle"))),
        edited(&r, |v| v["requires"][2] = json!("payoff:shares")),
        edited(&r, |v| v["schema"] = json!(record::SCHEMA + 1)),
        edited(&r, |v| v["mix"] = json!(4_000_000)),
    ] {
        let e = check_line(&l, &Expect::default()).unwrap_err();
        assert!(e.passed_over(), "{e}");
    }
    // A record that leaves its words out does not get by.
    assert_eq!(check_line(&edited(&r, |v| v["requires"] = json!([])), &Expect::default()).unwrap_err().code(), "schema");

    // The two commands count them and go on.
    let dir = TempDir::new("datagen-unknown");
    let f = dir.path().join("x.jsonl");
    let odd = edited(&good_record(1, 34), |v| v["requires"].as_array_mut().unwrap().push(json!("straddle")));
    std::fs::write(&f, format!("{more}\n{odd}\n")).unwrap();
    let out = theta_api::datagen::cli::validate_cmd(std::slice::from_ref(&f), &Expect::default()).unwrap();
    assert_eq!((out.json["accepted"].as_u64(), out.json["passed_over"].as_object().unwrap().len(), out.json["unknown_fields"]["weather"].as_u64()), (Some(1), 1, Some(1)), "{}", out.text);
    let out = theta_api::datagen::cli::export_cmd(std::slice::from_ref(&f), &TRAIN, &dir.path().join("out.jsonl")).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("out.jsonl")).unwrap().lines().count(), 1, "{}", out.text);
    // Another poker game, a list of a later version, a setting of the game this build has no name for: passed over, never read as hold'em's.
    for (k, x) in [("poker_game", json!("plo4")), ("betting", json!("pot_limit")), ("version", json!(2)), ("bomb_pot", json!(true))] {
        let e = check_line(&edited(&r, |v| v["inputs"][k] = x), &Expect::default()).unwrap_err();
        assert!(e.passed_over(), "{k}: {e}");
    }
}

#[test]
fn a_changed_line_and_a_changed_shard_are_found() {
    let r = good_record(1, 33);
    let l = line(&r);
    assert!(check_line(&l, &Expect::default()).is_ok());
    let at = l.find("\"iterations\":40").unwrap();
    let changed = format!("{}\"iterations\":60{}", &l[..at], &l[at + 15..]);
    assert_eq!(check_line(&changed, &Expect::default()).unwrap_err().code(), "checksum");
    assert_eq!(check_line(&l.replace(",\"sha256\"", ",\"sha\""), &Expect::default()).unwrap_err().code(), "checksum");
    // Two whole records in a shard that names the checksum of others, or another count.
    let name = ShardName { kind: mix(1).tags.path(), mix: 1, block: 0, slot: 0, of: 1, first: 33, last: 34, count: 2 };
    let lines = vec![l.clone(), line(&good_record(1, 34))];
    let sum = |ls: &[String]| mixes::sha256_hex(ls.iter().map(|l| format!("{l}\n")).collect::<String>().as_bytes());
    let h = record::shard_header(mix(1), &name, &sum(&lines));
    assert!(record::check_lines(Some(&h), &lines).is_ok());
    assert_eq!(record::check_lines(Some(&h), &lines[..1]).unwrap_err().code(), "checksum");
    assert_eq!(record::check_lines(Some(&h), &[lines[1].clone(), l]).unwrap_err().code(), "checksum");
}

#[test]
fn labels_of_another_solver_or_of_a_changed_checkout_are_refused() {
    let edit = |f: &dyn Fn(&mut Record)| {
        let mut r = good_record(1, 33);
        f(&mut r);
        r
    };
    assert_eq!(code(&edit(&|r| r.code.git += "-dirty")), "wrong_labels");
    assert_eq!(code(&edit(&|r| r.code.git.truncate(12))), "wrong_labels");
    assert_eq!(code(&edit(&|r| r.label_version = 2)), "wrong_labels");
    // Trials, of a changed checkout or of a solver on no list: they can be read, are never trained on, and never in an open mix.
    let mut v: serde_json::Value = serde_json::from_str(mixes::MIXES_JSON).unwrap();
    v["mixes"][0]["status"] = json!("open");
    let open = mixes::parse(&v.to_string()).unwrap();
    let trials: [&dyn Fn(&mut Record); 4] = [&|r| (r.code.clean, r.code.solver) = (false, "a".repeat(40)), &|r| r.code.clean = false, &|r| r.code.solver = "a".repeat(40), &|r| r.code.solver += "-dirty"];
    for f in trials {
        let trial = edit(f);
        assert!(check(&trial, &Expect::default()).is_ok());
        assert_eq!(refusal(&trial, &TRAIN), "wrong_labels");
        assert_eq!(validate_line(&line(&trial), &open, blocks(), &Expect::default()).unwrap_err().code(), "wrong_labels");
        assert_eq!(theta_api::datagen::export::trainer_line(&trial).unwrap()["trial"], true);
    }
    assert_eq!(theta_api::datagen::export::trainer_line(&good_record(1, 33)).unwrap()["trial"], false);
}

/// What the solve ran with is compared with what the recipe asks for.
#[test]
fn a_solve_with_other_settings_is_refused() {
    type Edit = fn(&mut theta_api::datagen::solve::SolvedWith);
    let edits: [(&str, Edit); 6] = [
        ("averaging", |w| w.averaging = 4),
        ("storage", |w| w.storage = "f32".into()),
        ("rounding", |w| w.rounding = "none".into()),
        ("algorithm", |w| w.algorithm = "cfr".into()),
        ("bunching", |w| w.bunching = "marginal".into()),
        ("merged", |w| w.rivers_merged = true),
    ];
    for (what, f) in edits {
        let mut r = good_record(1, 33);
        f(&mut r.outputs.as_mut().unwrap().solved_with);
        match check(&r, &Expect::default()) {
            Err(e) => assert_eq!(e.code(), "settings", "{what}: {e}"),
            // Whether river cards were solved once for several is the solver's to choose; the record says it.
            Ok(_) => assert_eq!(what, "merged"),
        }
    }
}

/// A number whose spot has two suits that nothing tells apart: a flop of three suits leaves none, two of a suit leave one pair.
fn symmetric(m: u32) -> u64 {
    (0..500).find(|&n| {
        let b = draw_board(m, n);
        let suits: std::collections::BTreeSet<char> = b.chars().skip(1).step_by(2).collect();
        suits.len() == 2
    }).expect("a two-tone flop")
}

fn draw_board(m: u32, n: u64) -> String {
    mix(m).draw.drawn(n).unwrap().board
}

#[test]
fn twins_with_unequal_values_are_found_where_the_ranges_are_symmetric() {
    let n = symmetric(1);
    let mut r = good_record(1, n);
    r.outputs.as_mut().unwrap().solved_with.suits_reduced = true;
    assert!(check(&r, &Expect::default()).is_ok());
    // Two suits the board has not: AcKc-like hands in them are twins. One of a pair gets another value, its best response with it.
    let order = arrays::unblocked_combos(&arrays::board_cards(&r.spot.view().unwrap().board).unwrap());
    let used: Vec<char> = r.spot.view().unwrap().board.chars().skip(1).step_by(2).collect();
    let free = ["c", "d", "h", "s"].into_iter().find(|s| !used.contains(&s.chars().next().unwrap())).unwrap();
    let k = order.iter().position(|&c| arrays::combo_name(c).matches(free).count() == 2).unwrap();
    let o = r.outputs.as_mut().unwrap();
    let q = &mut o.players[0];
    for a in [&mut q.ev, q.br.as_mut().unwrap(), &mut o.decisions[0].action_ev] {
        let mut v = arrays::to_f32s(a).unwrap();
        v[k] += 0.05;
        *a = arrays::f32s(&v);
    }
    let e = check(&r, &Expect::default()).unwrap_err();
    assert_eq!(e.code(), "twins", "{e}");
    // Frequencies of a reduced solve too.
    let mut r = good_record(1, n);
    let o = r.outputs.as_mut().unwrap();
    o.solved_with.suits_reduced = true;
    let d = &mut o.decisions[0];
    d.actions = vec!["c".into(), "f".into()];
    let mut s = arrays::to_u16s(&d.strategy).unwrap();
    s.extend(vec![0u16; order.len()]);
    (s[k], s[order.len() + k]) = (45_535, 20_000);
    d.strategy = arrays::u16s(&s);
    let ev = arrays::to_f32s(&d.action_ev).unwrap();
    d.action_ev = arrays::f32s(&[ev.clone(), ev].concat());
    let e = check(&r, &Expect::default()).unwrap_err();
    assert_eq!(e.code(), "twins", "{e}");
}

#[test]
fn sums_gains_and_targets_are_worked_out_again() {
    let edit = |f: &dyn Fn(&mut theta_api::datagen::solve::Outputs)| {
        let mut r = good_record(1, 33);
        f(r.outputs.as_mut().unwrap());
        r
    };
    let add = |a: &mut String, x: f32| *a = arrays::f32s(&arrays::to_f32s(a).unwrap().iter().map(|v| v + x).collect::<Vec<_>>());
    // Both players' EVs a little too high, everything else following: only the pot says so.
    let r = edit(&|o| {
        for p in 0..2 {
            let q = &mut o.players[p];
            add(&mut q.ev, 0.05);
            add(q.br.as_mut().unwrap(), 0.05);
            q.ev_total += 0.05;
            add(&mut o.decisions[p].action_ev, 0.05);
        }
    });
    let e = check(&r, &Expect::default()).unwrap_err();
    assert!(e.code() == "invariant" && e.to_string().contains("add up"), "{e}");
    assert_eq!(code(&edit(&|o| o.players[1].checkdown_total += 0.05)), "invariant");
    // A gain, or an exploitability, that its own combos do not give.
    assert_eq!(code(&edit(&|o| o.players[0].gain *= 0.5)), "invariant");
    assert_eq!(code(&edit(&|o| (o.exploitability_pct, o.curve[1].1) = (0.01, 0.01))), "invariant");
    // Best responses that leave the solve above its target, with a target it says it reached.
    let r = edit(&|o| {
        for q in &mut o.players {
            add(q.br.as_mut().unwrap(), 1.0);
            q.gain += 1.0;
        }
    });
    assert!(["above_target", "invariant"].contains(&code(&r)));
    // A solve that stopped above its target is kept and marked, and is not trained on.
    let mut r = good_record(1, 33);
    r.outputs = Some(fake_outputs(&r.spot, 0.0, false));
    assert!(check(&r, &Expect::default()).unwrap().unconverged);
    assert_eq!(refusal(&r, &TRAIN), "above_target");
    assert_eq!(code(&edit(&|o| o.decisions.truncate(1))), "schema");
}

/// A list of real situations: drawn from a file the recipe pins, private by a mark no upload passes, readable without the file.
#[test]
fn a_private_list_is_solved_here_and_never_uploaded() {
    let dir = TempDir::new("datagen-list");
    let payoff = json!({"kind": "icm", "ladder": [2.0, 2.0, 2.0, 0.5], "players_left": 5, "stacks_bb": [20.0, 31.5, 8.0, 14.0, 60.0], "model": null});
    let spot = |board: &str| json!({"board": board, "pot_bb": 5.5, "players": [{"seat": "BB", "behind_bb": 20.0, "range": "22+,A2+,K9s+"}, {"seat": "BTN", "behind_bb": 31.5, "range": "55+,ATs+,KQo"}],
        "table": {"seats": 5, "ante": {"kind": "bb", "bb": 1.0}, "blinds": {"sb": 0.5, "bb": 1.0, "dead_sb": false, "straddle": null, "other_dead_bb": 0.0}, "stacks_bb": null, "places": null, "moving_button": false},
        "payoff": payoff});
    let text = format!("{}\n{}\n", spot("Ks7d2c"), spot("Qh8h3d"));
    let sum = mixes::sha256_hex(text.as_bytes());
    // The recipe: a trial kind's, its draw the list.
    let kinds: serde_json::Value = serde_json::from_str(include_str!("../../../datagen/fixtures/kinds.json")).unwrap();
    let mut m = kinds["mixes"].as_array().unwrap().iter().find(|m| m["recipe"]["tags"]["payoff"] == "icm" && m["recipe"]["tags"]["pot_players"] == 2).unwrap().clone();
    m["id"] = json!(9101);
    m["recipe"]["draw"] = json!({"version": "list-v1", "file_sha256": sum, "count": 2, "block": 1, "visibility": "private"});
    let t = &mut m["recipe"]["tags"];
    (t["source"], t["visibility"], t["players_left"], t["table_size"]) = (json!("live"), json!("private"), json!([5, 5]), json!("5"));
    m["sha256"] = json!(mixes::recipe_sha(&m["recipe"]));
    let ms: Vec<Mix> = mixes::parse(&json!({"mixes": [m]}).to_string()).unwrap();
    let mx = &ms[0];
    assert_eq!(theta_api::datagen::draw_list::BLOCK_SIZE, blocks().block_size);
    // Without the file: no spot, but its records can be read.
    std::fs::write(dir.path().join(format!("{sum}.jsonl")), &text).unwrap();
    let first = blocks().range(1).0;
    assert!(Spot::new(mx, first).unwrap_err().contains("not here"));
    std::env::set_var("THETA_DATAGEN_LISTS", dir.path());
    let i = Spot::new(mx, first).unwrap();
    assert_eq!((i.beside.source.kind.as_str(), i.beside.source.visibility.as_str(), i.view().unwrap().payouts[3]), ("live", "private", 0.5));
    let work = TempDir::new("datagen-listw");
    let mut o = Options::new(9101, 1, 0, 1, work.path().to_path_buf(), built());
    (o.allow_proposed, o.status_upload_seconds) = (true, 1e9);
    let hub = TempDir::new("datagen-listh");
    let store = DryRunStore { root: hub.path().to_path_buf() };
    let solve = |i: &Spot| Ok(fake_solved(i, 0.0, true));
    let s = worker::run(&o, &ms, blocks(), &store, &solve, "cpu").unwrap();
    assert_eq!(s.made, 2, "the list ends: {}", s.state);
    let f = store.list("data").unwrap().pop().unwrap();
    let lines = shard::read_lines(&hub.path().join(&f.path)).unwrap();
    assert!(lines.iter().all(|l| validate_line(l, &ms, blocks(), &Expect::default()).unwrap().redrawn));
    assert!(lines.iter().all(|l| l.contains("\"requires\":[\"start:")));
    // A store that is not this machine's: refused before anything is solved, and again by the store itself.
    struct Away(DryRunStore);
    impl Store for Away {
        fn list(&self, p: &str) -> Result<Vec<theta_api::datagen::hub::RemoteFile>, StoreError> { self.0.list(p) }
        fn fetch(&self, p: &str, to: &std::path::Path) -> Result<(), StoreError> { self.0.fetch(p, to) }
        fn commit(&self, f: &[(String, std::path::PathBuf)], m: &str) -> Result<(), StoreError> { self.0.commit(f, m) }
        fn describe(&self) -> String { "another machine".into() }
    }
    let e = worker::run(&o, &ms, blocks(), &Away(DryRunStore { root: hub.path().to_path_buf() }), &solve, "cpu").unwrap_err();
    assert!(e.to_string().contains("private"), "{e}");
    // In another block the same situations would come again under other numbers: no such spot, no such worker, no such record.
    for n in [0, first + 2, blocks().range(2).0] {
        assert!(!mx.draw.has(n) && Spot::new(mx, n).unwrap_err().contains("not of this list"), "{n}");
    }
    let again = TempDir::new("datagen-lista");
    let mut o = Options::new(9101, 2, 0, 1, again.path().to_path_buf(), built());
    o.allow_proposed = true;
    let e = worker::run(&o, &ms, blocks(), &store, &solve, "cpu").unwrap_err();
    assert!(e.to_string().contains("in block 1 only"), "{e}");
    let mut copy = record_of(mx, first, i);
    (copy.n, copy.block) = (blocks().range(2).0, 2);
    assert_eq!(record::validate(&copy, &ms, blocks(), &Expect::default()).unwrap_err().code(), "redraw_mismatch");
    // Nor may the file hold a situation twice.
    let twice = format!("{}\n{}\n", spot("Ks7d2c"), spot("Ks7d2c"));
    let sum = mixes::sha256_hex(twice.as_bytes());
    std::fs::write(dir.path().join(format!("{sum}.jsonl")), &twice).unwrap();
    m["recipe"]["draw"]["file_sha256"] = json!(sum);
    m["sha256"] = json!(mixes::recipe_sha(&m["recipe"]));
    let e = Spot::new(&mixes::parse(&json!({"mixes": [m]}).to_string()).unwrap()[0], first).unwrap_err();
    assert!(e.contains("line 2 is the situation of line 1 again"), "{e}");
    // However it is written; and what makes another situation is another one.
    let mut of = |a: &serde_json::Value, b: &serde_json::Value| {
        let text = format!("{a}\n{b}\n");
        let sum = mixes::sha256_hex(text.as_bytes());
        std::fs::write(dir.path().join(format!("{sum}.jsonl")), &text).unwrap();
        m["recipe"]["draw"]["file_sha256"] = json!(sum);
        m["sha256"] = json!(mixes::recipe_sha(&m["recipe"]));
        Spot::new(&mixes::parse(&json!({"mixes": [m]}).to_string()).unwrap()[0], first).map(|_| ())
    };
    let a = spot("Ks7d2c");
    let with = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut b = a.clone();
        f(&mut b);
        b
    };
    let same: [(&str, &dyn Fn(&mut serde_json::Value)); 9] = [
        ("20 for 20.0", &|b| (b["players"][0]["behind_bb"], b["payoff"]["stacks_bb"][0], b["payoff"]["ladder"][0]) = (json!(20), json!(20), json!(2))),
        ("the range in another order", &|b| b["players"][0]["range"] = json!("K9s+,A2+,22+")),
        ("a hand the board blocks", &|b| b["players"][1]["range"] = json!("55+,ATs+,KQo,Ks2h")),
        ("the flop in another order", &|b| b["board"] = json!("7dKs2c")),
        ("nobody folded, written out", &|b| b["folded"] = json!([])),
        ("no rake, written out", &|b| b["rake"] = json!(null)),
        ("a null left out", &|b| drop(b["payoff"].as_object_mut().unwrap().remove("model"))),
        ("another seat", &|b| b["players"][1]["seat"] = json!("CO")),
        ("other suits", &|b| b["board"] = json!("Kh7c2s")),
    ];
    for (what, f) in same {
        let e = of(&a, &with(f)).expect_err(what);
        assert!(e.contains("line 2 is the situation of line 1 again"), "{what}: {e}");
    }
    let suits = |board: &str, hand: &str| with(&|b| (b["board"], b["players"][0]["range"]) = (json!(board), json!(format!("QQ,{hand}"))));
    assert!(of(&suits("Ks7d2c", "AsQs"), &suits("Kh7c2s", "AhQh")).unwrap_err().contains("again"), "suits swapped in board and ranges");
    of(&suits("Ks7d2c", "AsQs"), &suits("Kh7c2s", "AsQs")).unwrap();
    of(&suits("Ks7s2c", "AsQs"), &suits("Ks7d2c", "AsQs")).unwrap();
    let other: [&dyn Fn(&mut serde_json::Value); 5] = [
        &|b| (b["players"][0]["behind_bb"], b["payoff"]["stacks_bb"][0]) = (json!(20.5), json!(20.5)),
        &|b| b["players"][0]["range"] = json!("22+,A2+"),
        &|b| b["pot_bb"] = json!(6),
        &|b| b["folded"] = json!([{"seat": "SB", "range": "72o"}]),
        &|b| {
            // The same two the other way round: who acts first counts.
            let p = b["players"].as_array_mut().unwrap();
            p.swap(0, 1);
            b["payoff"]["stacks_bb"].as_array_mut().unwrap().swap(0, 1);
        },
    ];
    for (k, f) in other.into_iter().enumerate() {
        of(&a, &with(f)).unwrap_or_else(|e| panic!("{k}: {e}"));
    }
    // More seats than players left, and a line that is no spot: found when the list is read, by its number.
    let e = of(&a, &with(&|b| b["table"]["seats"] = json!(6))).unwrap_err();
    assert!(e.contains("line 2: table.seats Some(6) with 5 players left"), "{e}");
    let e = of(&a, &with(&|b| b["players"][0]["range"] = json!("22+,XX"))).unwrap_err();
    assert!(e.contains("line 2: "), "{e}");
    // Nor may two recipes read one list.
    let mut second = m.clone();
    second["id"] = json!(9102);
    let e = mixes::parse(&json!({"mixes": [m, second]}).to_string()).unwrap_err();
    assert!(e.to_string().contains("mix 9102") && e.to_string().contains("is mix 9101's"), "{e}");
}

/// Everyone dealt in is still in the tournament, and the kinds of prizes are thresholds in order: a recipe, and a record, that
/// says otherwise is refused.
#[test]
fn a_table_has_no_more_seats_than_players_left_and_prize_kinds_are_in_order() {
    let kinds: serde_json::Value = serde_json::from_str(include_str!("../../../datagen/fixtures/kinds.json")).unwrap();
    let m = kinds["mixes"].as_array().unwrap().iter().find(|m| m["id"] == 9002).unwrap().clone();
    let parsed = |f: &dyn Fn(&mut serde_json::Value)| {
        let mut m = m.clone();
        f(&mut m["recipe"]);
        m["sha256"] = json!(mixes::recipe_sha(&m["recipe"]));
        mixes::parse(&json!({"mixes": [m]}).to_string())
    };
    let ms = parsed(&|_| {}).unwrap();
    let e = parsed(&|r| (r["draw"]["table"]["seats"], r["tags"]["table_size"]) = (json!(6), json!("6"))).unwrap_err();
    assert!(e.to_string().contains("6 are dealt in"), "{e}");
    for k in [json!([800, 500, 1000]), json!([500, 1000, 900]), json!([500, 1000, 1001])] {
        let e = parsed(&|r| r["draw"]["payoff"]["tournament"]["kind_permille"] = k.clone()).unwrap_err();
        assert!(e.to_string().contains("thresholds"), "{e}");
    }
    let mut spot = Spot::new(&ms[0], 0).unwrap();
    let v = spot.view().unwrap();
    spot.beside.seats = Some((v.behind.len() + v.others.len()) as u32);
    spot.check().unwrap();
    spot.beside.seats = spot.beside.seats.map(|s| s + 1);
    assert!(spot.check().unwrap_err().contains("still in the tournament"));
}

/// Records of any table size read: the lists are as long as the pot has players.
#[test]
fn up_to_ten_players_read() {
    let r = good_record(1, 33);
    let two = r.spot.inputs.json();
    for n in 3..=10usize {
        let mut s = r.spot.clone();
        let mut l = two.clone();
        let t = &mut l["tree"];
        let menu = json!({"bet": [33.0], "raise": [], "reraise": [], "donk": null, "allin": true});
        *t = json!({"board": t["board"], "pot": t["pot"], "stacks": vec![t["stacks"][0].clone(); n], "bets": vec![vec![menu; 3]; n], "bets_and_raises_per_street": 1, "allin_threshold": 0.0, "allin_commit": [0.0, 0.0, 0.0],
            "chip_unit": 0.01, "caps": {"max_bet": null, "max_bet_total": null, "max_raises": null, "bet_increment": null, "min_bet": 1.0}, "runout_rules": [], "sits_out": vec![false; n], "parts_of_a_chip": 100});
        l["hands"] = (0..n).map(|p| two["hands"][p % 2].clone()).collect();
        s.inputs = theta_api::datagen::form::List::parse(&l).unwrap();
        s.beside.players = (0..n).map(|p| theta_api::datagen::form::Person { seat: format!("S{p}"), ..s.beside.players[p % 2].clone() }).collect();
        s.beside.seats = Some(10);
        s.run.target.accuracy_of = theta_api::datagen::form::ACCURACY_OF.name().into();
        s.check().unwrap();
        let rec = record_of(mix(1), 33, s);
        assert!(rec.requires.contains(&format!("players:{n}")));
        let (back, unknown) = record::read_line(&line(&rec)).unwrap();
        assert!(unknown.is_empty() && back.spot.beside.players.len() == n && back.spot == rec.spot);
        theta_api::datagen::facts::check_outputs(&back.spot, back.outputs.as_ref().unwrap()).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert!(rec.spot.solvable().is_err(), "{n} players at 16 bits");
    }
}

/// Every trial kind and every recipe is a call its operation takes by the rules the data is made with, with every name spelled as the
/// operation spells it, and nothing left for the program to fill in. (Here, not beside `call`: the rules are the whole process's.)
#[test]
fn every_kind_is_a_call_the_operations_take() {
    let kinds = mixes::parse(include_str!("../../../datagen/fixtures/kinds.json")).unwrap();
    for m in kinds.iter().chain(mixes::builtin()) {
        let (s, e) = (&m.solve, &m.engine);
        let d = m.draw.drawn(3).unwrap();
        let (op, mut a) = call::call(&d, s, e).unwrap_or_else(|x| panic!("mix {}: {x}", m.id()));
        a.as_object_mut().unwrap().extend(call::run(d.players.len(), s, e, 40).unwrap().as_object().unwrap().clone());
        // (The multiway operation takes a cache switch and no estimate alone; its reader is the whole check.)
        let read = if op == "postflop_solve" {
            a["estimate_only"] = json!(true);
            theta_api::call(op, &a).map(|_| ())
        } else {
            theta_api::postflop::multiway::parse(&a).map(|_| ())
        };
        read.unwrap_or_else(|x| panic!("mix {} ({}): {x}", m.id(), m.entry.name));
    }
}
