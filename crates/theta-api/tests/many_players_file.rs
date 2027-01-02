//! A file of three or more players: built from its own list and nothing else, refused where this Theta would play another game, whole where it cannot.

use serde_json::{json, Value};
use theta_postflop::multiway::save::Index;
use theta_runtime::stored::mangled;

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

fn with(base: &Value, more: Value) -> Value {
    let mut a = base.clone();
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    a
}

/// A river of `n` players with uneven stacks.
fn river(n: usize) -> Value {
    let players: Vec<Value> = [("SB", 40.0, "KK,QQ"), ("BB", 90.0, "AA,KJ"), ("CO", 65.0, "TT,22"), ("BTN", 120.0, "77,A5s")][..n].iter().map(|(name, stack, range)| json!({"name": name, "stack": stack, "range": range})).collect();
    json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0, "players": players, "bets": {"bet": [50, "a"], "raise": []}, "cap": 2, "iterations": 20, "threads": 1, "device": "cpu"})
}

struct Files(theta_runtime::tempdir::TempDir);

impl Files {
    fn new(name: &str) -> Files {
        std::env::set_var("THETA_CACHE", "off");
        Files(theta_runtime::tempdir::TempDir::new(name))
    }
    fn at(&self, n: &str) -> String {
        self.0.join(n).to_string_lossy().into_owned()
    }
    fn solved(&self, n: &str, spot: &Value) -> String {
        let f = self.at(n);
        call("postflop_solve_multiway", &with(spot, json!({"save": f}))).unwrap_or_else(|e| panic!("{n}: {e}"));
        f
    }
    fn changed(&self, file: &str, change: impl FnOnce(&mut Value)) -> String {
        let to = self.at("changed.theta");
        std::fs::write(&to, mangled::meta(&std::fs::read(file).unwrap(), change)).unwrap();
        to
    }
}

fn open(file: &str, more: u64) -> Result<Value, String> {
    call("postflop_load_multiway", &json!({"file": file, "threads": 1, "device": "cpu", "hand_evs": true, "iterations": more}))
}

/// As a Theta that pays otherwise reads a file: the fingerprint is that of what the list says now. (With the file's own the change is refused, which is asked too.)
fn open_otherwise(file: &str, more: u64) -> Value {
    let e = open(file, more).unwrap_err();
    std::fs::write(file, mangled::mended(&std::fs::read(file).unwrap(), &e).unwrap_or_else(|| panic!("{e}"))).unwrap();
    open(file, more).unwrap()
}

fn answer(v: &Value) -> Value {
    json!([v["players"], v["iterations"], v["nodes"]])
}

/// Spots that leave things to the program: ICM with a bounty (its factor is not named), rake, folded hands, finer chips, a lock, four players with side pots.
fn spots() -> Vec<(&'static str, Value)> {
    let icm = json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 15, 5]}});
    let mut fine = river(3);
    (fine["pot"], fine["players"][0]["stack"], fine["players"][2]["stack"]) = (json!(30.375), json!(40.125), json!(40.0 + 1.0 / 7.0));
    let mut four = with(&river(4), json!({"equity": icm}));
    four["players"][0]["stack"] = json!(12);
    vec![
        ("plain", river(3)),
        ("rake", with(&river(3), json!({"rake": {"fraction": 0.05}}))),
        ("icm and a bounty", with(&river(3), json!({"equity": icm, "others": [70]}))),
        ("folded hands", with(&river(3), json!({"bunching": {"folded": [{"seat": "HJ", "range": "22+,A2s+"}]}}))),
        ("eighths and sevenths", fine),
        ("a lock", with(&river(3), json!({"locks": [{"line": "", "player": "SB", "strategy": {"x": "KK,QQ"}}]}))),
        ("four, side pots, icm", four),
        ("low memory", with(&river(3), json!({"low_memory": true}))),
        ("dcfr+", with(&river(3), json!({"algorithm": "dcfr+"}))),
    ]
}

/// What was typed decides nothing: the board, the pot, the hands, the payoffs and the method are the list's and the file's.
#[test]
fn a_file_is_the_game_of_its_list() {
    let d = Files::new("many-list");
    for (n, spot) in spots() {
        let file = d.solved("x.theta", &spot);
        let was = [open(&file, 0), open(&file, 20)].map(|v| answer(&v.unwrap_or_else(|e| panic!("{n}: {e}"))));
        let other = d.changed(&file, |m| {
            let s = m["settings"]["spot"].as_object_mut().unwrap();
            (s["board"], s["pot"]) = (json!("Ks Qd 7h 4s 3c"), json!(77));
            for k in ["equity", "rake", "others", "bunching", "algorithm", "low_memory", "bets", "cap"] {
                s[k] = Value::Null;
            }
            for p in s["players"].as_array_mut().unwrap() {
                (p["stack"], p["range"]) = (json!(5), json!("AA"));
            }
        });
        let now = [open(&other, 0), open(&other, 20)].map(|v| answer(&v.unwrap_or_else(|e| panic!("{n}, other words: {e}"))));
        assert_eq!(was, now, "{n}");
    }
}

#[test]
fn another_game_is_refused_and_other_prizes_are_said() {
    let d = Files::new("many-other");
    let file = d.solved("x.theta", &spots().remove(6).1);
    let refused = |what: &str, change: &dyn Fn(&mut Value), word: &str| {
        let e = open(&d.changed(&file, |m| change(m)), 0).err().unwrap_or_else(|| panic!("{what}: opened"));
        assert!(e.contains(word), "{what}: {e}");
    };
    refused("another board", &|m| m["settings"]["inputs"]["tree"]["board"] = json!("KcQd7h4s3c"), "another game");
    refused("another weight", &|m| m["settings"]["inputs"]["hands"][1][0][0] = json!(0.5), "another game");
    refused("hands in another order", &|m| m["layout"]["hands"][0] = json!(m["layout"]["hands"][0].as_str().unwrap().split(' ').rev().collect::<Vec<_>>().join(" ")), "another order");
    // A name this Theta does not know, at every depth; and one that is missing.
    for place in ["", "/tree", "/tree/bets/0/2", "/tree/caps", "/payoffs", "/payoffs/model", "/payoffs/model/bounty"] {
        refused(place, &|m| m["settings"]["inputs"].pointer_mut(place).unwrap()["of_later"] = json!(1), "of_later");
    }
    for k in ["tree", "hands", "rake", "payoffs", "bunching"] {
        refused(k, &|m| drop(m["settings"]["inputs"].as_object_mut().unwrap().remove(k)), k);
    }
    for k in ["contents", "compressed", "isomorphic", "iteration", "method", "fingerprint", "layout"] {
        refused(k, &|m| drop(m.as_object_mut().unwrap().remove(k)), k);
    }
    refused("a later list", &|m| m["settings"]["inputs"]["version"] = json!(2), "update Theta");
    let said = open_otherwise(&d.changed(&file, |m| m["settings"]["inputs"]["payoffs"]["model"]["payouts"] = json!([70, 20, 10])), 0);
    assert!(said["file_info"]["notes"].to_string().contains("pays the ends otherwise"), "{}", said["file_info"]);
    assert!(!open(&file, 0).unwrap()["file_info"].to_string().contains("otherwise"));
}

/// Files of 5 to 10 players: no Theta makes one yet. This one reads what they are and refuses to solve them, in plain words and not as damaged.
#[test]
fn a_file_of_more_players_than_this_theta_solves_is_whole() {
    let d = Files::new("many-more");
    let file = d.solved("four.theta", &river(4));
    for n in 5..=10usize {
        let longer = |v: &mut Value| {
            let l = v.as_array_mut().unwrap();
            while l.len() < n {
                l.push(l[l.len() - 1].clone());
            }
        };
        let many = d.changed(&file, |m| {
            m["players"] = json!(n);
            let i = &mut m["settings"]["inputs"];
            ["/tree/stacks", "/tree/bets", "/tree/sits_out", "/hands", "/seats"].iter().for_each(|k| longer(i.pointer_mut(k).unwrap()));
            i["dealt_in"] = json!(n);
            longer(&mut m["layout"]["hands"]);
        });
        let meta = Index::read_file(&many).unwrap().meta;
        assert_eq!((meta["players"].as_u64(), meta["layout"]["hands"].as_array().map(Vec::len)), (Some(n as u64), Some(n)));
        assert_eq!(call("file_kind", &json!({"path": many})).unwrap()["kind"], "multiway");
        let e = open(&many, 0).unwrap_err();
        let plain = theta_runtime::fault::of(&e).map(|f| f.plain).unwrap_or_default();
        assert!(e.contains(&format!("this Theta does not solve {n} players")) && !e.contains("damaged") && plain.contains("newer"), "{e} / {plain}");
    }
}

/// A file's list goes to the solve inside the program: a call that names `inputs` or `folds` is no way to solve another game than the one it types.
#[test]
fn a_call_cannot_bring_a_list_of_its_own() {
    let d = Files::new("typed-list");
    let file = d.solved("x.theta", &river(3));
    let list = Index::read_file(&file).unwrap().meta["settings"]["inputs"].clone();
    assert!(list["tree"]["pot"].is_number());
    let mut other = river(3);
    other["pot"] = json!(77);
    let plain = call("postflop_solve_multiway", &other).unwrap();
    for (k, v) in [("inputs", list), ("folds", json!({"folded": [{"seat": "CO", "range": "AA"}], "method": "marginal"}))] {
        let mut a = other.clone();
        a[k] = v;
        if let Ok(o) = call("postflop_solve_multiway", &a) {
            assert_eq!(answer(&o), answer(&plain), "{k}");
        }
    }
}

/// Prizes and folded hands are not in the fingerprint: what the file says it is worth (`settings.results`) shows another count of them, read alone and solved on.
#[test]
fn what_a_file_is_worth_is_compared() {
    let d = Files::new("many-worth");
    let all = spots();
    // (Hands that who folded makes rarer: sets and top pairs against them.)
    let mut folded = with(&river(3), json!({"bunching": {"folded": [{"seat": "HJ", "range": "KK,QQ,AQ,77"}, {"seat": "LJ", "range": "KK,AA,AK"}]}}));
    for (p, range) in ["KQ,JTs,99", "QQ,A5s,KJ", "77,44,AQ,AK"].iter().enumerate() {
        folded["players"][p]["range"] = json!(range);
    }
    let icm = all.iter().find(|s| s.0 == "icm and a bounty").unwrap().1.clone();
    let note = |file: &str, more: u64| open(file, more).unwrap()["file_info"]["notes"].to_string();
    for (n, spot, change) in [
        ("icm and a bounty", icm, (&|m: &mut Value| m["settings"]["inputs"]["payoffs"]["model"]["bounty"]["factor"] = json!(1.0)) as &dyn Fn(&mut Value)),
        ("folded hands", folded, &|m: &mut Value| m["settings"]["inputs"]["bunching"] = Value::Null),
    ] {
        let file = d.solved("x.theta", &spot);
        for more in [0, 5] {
            assert!(!note(&file, more).contains("other"), "{n}: {}", note(&file, more));
            let said = open_otherwise(&d.changed(&file, change), more)["file_info"]["notes"].to_string();
            assert!(said.contains("otherwise") || said.contains("other values"), "{n}, {more} more iterations: nothing said");
        }
    }
    // Another note does not take its place.
    let file = d.solved("x.theta", &with(&river(3), json!({"iterations": 30})));
    let newer = d.changed(&file, |m| (m["writer"], m["settings"]["results"]["ev"][0]) = (json!("theta multiway 99.1.0"), json!(1)));
    assert!(["newer Theta", "other values"].iter().all(|w| note(&newer, 0).contains(w)), "{}", note(&newer, 0));
    // Every spot, and each storage, reads what it wrote.
    for (n, spot) in all {
        for more in [json!({}), json!({"compress": false})] {
            let file = d.solved("x.theta", &with(&spot, more));
            assert!([0, 5].iter().all(|k| !note(&file, *k).contains("other values")), "{n}: {}", note(&file, 0));
        }
    }
    let e = open(&d.changed(&d.solved("x.theta", &river(3)), |m| drop(m["settings"].as_object_mut().unwrap().remove("results"))), 0).unwrap_err();
    assert!(e.contains("results"), "{e}");
}

/// Solved on, a file goes by what its solve ran with, typed or not; what the call names wins, and stays in the file it writes.
#[test]
fn a_file_goes_on_as_its_solve_ran() {
    let d = Files::new("many-target");
    let target = |f: &str| Index::read_file(f).unwrap().meta["settings"]["target"].clone();
    let file = d.solved("x.theta", &river(3));
    assert_eq!(target(&file), json!({"accuracy_pct": 0.3, "accuracy_of": "largest gain", "max_iterations": 20, "check_every": 25, "mccfr_samples": 10000, "spike_guard": false, "spike_grace": 0.25, "evaluator": "fast"}));
    // As if the program had filled in others: nothing was typed.
    let other = d.changed(&file, |m| {
        let t = &mut m["settings"]["target"];
        (t["accuracy_pct"], t["check_every"], t["spike_grace"], t["evaluator"]) = (json!(1e-9), json!(7), json!(0.5), json!("general"));
    });
    let on = |more: Value| {
        let to = d.at("on.theta");
        let o = call("postflop_load_multiway", &with(&json!({"file": other, "threads": 1, "device": "cpu", "iterations": 30, "save": to}), more)).unwrap();
        (o["convergence"].as_array().unwrap().iter().map(|c| c["iteration"].as_u64().unwrap()).collect::<Vec<_>>(), o["evaluator"].clone(), target(&to))
    };
    let (checks, evaluator, t) = on(json!({}));
    assert_eq!((checks, evaluator), (vec![21, 28, 35, 42, 49, 50], json!("general")));
    assert_eq!((&t["check_every"], &t["spike_grace"], &t["max_iterations"], &t["accuracy_pct"]), (&json!(7), &json!(0.5), &json!(50), &json!(1e-9)));
    let (checks, _, t) = on(json!({"check_every": 10}));
    assert_eq!((checks, &t["check_every"]), (vec![30, 40, 50], &json!(10)));
    // Opened and written again with nothing solved: as it was. MCCFR's deals: of the file too.
    call("postflop_load_multiway", &json!({"file": other, "threads": 1, "save": d.at("again.theta")})).unwrap();
    assert_eq!(target(&d.at("again.theta")), target(&other));
    let sampled = with(&river(3), json!({"algorithm": "mccfr", "compress": false, "iterations": 4}));
    let few = d.solved("few.theta", &with(&sampled, json!({"mccfr_samples": 50})));
    let unsaid = d.changed(&few, |m| m["settings"]["spot"]["mccfr_samples"] = Value::Null);
    assert_eq!(answer(&open(&few, 4).unwrap()), answer(&open(&unsaid, 4).unwrap()));
    for k in ["accuracy_pct", "check_every", "mccfr_samples", "spike_guard", "spike_grace", "evaluator"] {
        let e = open(&d.changed(&file, |m| drop(m["settings"]["target"].as_object_mut().unwrap().remove(k))), 0).unwrap_err();
        assert!(e.contains(k), "{e}");
    }
}

/// One game has one fingerprint: without a cap in whatever parts of a chip it is counted, without a rake whatever is typed of its cap. And two caps have two.
#[test]
fn a_rake_without_a_cap_is_one_rake() {
    let d = Files::new("many-rake");
    let print = |more: Value| Index::read_file(&d.solved("x.theta", &with(&river(3), more))).unwrap().meta["fingerprint"].clone();
    let uncapped = json!({"rake": {"fraction": 0.05}, "others": [50]});
    // (An eighth-thousandth on a seat that is not in the pot makes the parts of a chip finer, and the file says so.)
    for others in [50.0, 50.000125] {
        assert_eq!(print(with(&uncapped, json!({"others": [others]}))), print(json!({"rake": {"fraction": 0.05, "cap": 2e9}, "others": [others]})), "{others}");
    }
    assert_ne!(print(uncapped), print(json!({"rake": {"fraction": 0.05, "cap": 3}})));
    assert_eq!(print(json!({})), print(json!({"rake": {"fraction": 0, "cap": 3}})));
}

/// Made-up files: raises without end, more chips than can be counted, a method no solve of three has. Refused, with the program still there.
#[test]
fn what_cannot_be_built_is_refused() {
    let d = Files::new("many-made-up");
    let folded = d.solved("folded.theta", &spots()[3].1);
    let e = open(&d.changed(&folded, |m| m["settings"]["inputs"]["bunching"]["method"] = json!("exact")), 0).unwrap_err();
    assert!(e.contains("marginal"), "{e}");
    let file = d.solved("x.theta", &river(3));
    let endless = |m: &mut Value| {
        let t = &mut m["settings"]["inputs"]["tree"];
        t["stacks"] = json!([1e6, 1e6, 1e6]);
        t["bets_and_raises_per_street"] = json!(4_000_000_000u32);
        t["bets"].as_array_mut().unwrap().iter_mut().flat_map(|p| p.as_array_mut().unwrap()).for_each(|m| (m["bet"], m["raise"]) = (json!([0.001]), json!([0.001])));
    };
    let e = open(&d.changed(&file, endless), 0).unwrap_err();
    assert!(e.contains("without a limit"), "{e}");
    let e = open(&d.changed(&file, |m| m["settings"]["inputs"]["tree"]["stacks"] = json!([9e13, 9e13, 9e13])), 0).unwrap_err();
    assert!(e.contains("can be counted"), "{e}");
    // Two players, typed.
    let two = json!({"board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0, "stack": 100000, "chip_unit": 0.0001, "cap": 4_000_000_000u32, "max_iterations": 1, "threads": 1, "bets": {"river": {"bet": "1", "raise": "0.001"}}, "oop_range": "AA", "ip_range": "KK", "bunching": "none"});
    for more in [json!({}), json!({"estimate_only": true})] {
        let e = call("postflop_solve", &with(&two, more)).unwrap_err();
        assert!(e.contains("without a limit"), "{e}");
    }
    call("postflop_solve", &with(&two, json!({"bets": {"river": {"bet": "33", "raise": "50"}}}))).unwrap();
}
