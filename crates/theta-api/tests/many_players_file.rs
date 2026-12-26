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
    json!({"board": "Kc Qd 7h 4s 2c", "pot": 30, "players": players, "bets": {"bet": [50], "allin": true}, "cap": 2, "iterations": 20, "threads": 1, "device": "cpu"})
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
                s.remove(k);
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
    for k in ["rules", "tree", "hands", "rake", "payoffs", "bunching"] {
        refused(k, &|m| drop(m["settings"]["inputs"].as_object_mut().unwrap().remove(k)), k);
    }
    for k in ["contents", "compressed", "isomorphic", "iteration", "method", "fingerprint", "layout"] {
        refused(k, &|m| drop(m.as_object_mut().unwrap().remove(k)), k);
    }
    refused("a later list", &|m| m["settings"]["inputs"]["version"] = json!(2), "update Theta");
    let said = open(&d.changed(&file, |m| m["settings"]["inputs"]["payoffs"]["model"]["payouts"] = json!([70, 20, 10])), 0).unwrap();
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
            ["/tree/stacks", "/tree/bets", "/tree/sits_out", "/hands"].iter().for_each(|k| longer(i.pointer_mut(k).unwrap()));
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
