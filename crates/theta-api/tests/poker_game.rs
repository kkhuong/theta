//! Which poker game a file is of: in the list, the summary and the fingerprint of every kind. Another game is refused by its name, and is not damaged.

use serde_json::{json, Value};
use sha2::Digest;
use theta_runtime::stored::{mangled, read_summary};

fn call(op: &str, args: &Value) -> Result<Value, String> {
    theta_api::call(op, args).map(|o| o.json)
}

fn meta(file: &str) -> Value {
    let mut out = Value::Null;
    mangled::meta(&std::fs::read(file).unwrap(), |m| out = m.clone());
    out
}

#[test]
fn every_file_names_its_game() {
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("poker-game");
    let at = |n: &str| d.join(n).to_string_lossy().into_owned();
    let river = json!({"board": "Ks7d2c5h9s", "pot": 100, "stack": 200, "ante": 0, "oop_range": "QQ+,AKs", "ip_range": "QQ+,AKs", "bets": {"river": {"bet": "66"}}, "max_iterations": 5, "threads": 1, "device": "cpu"});
    let three = json!({"board": "Ks7d2c5h9s", "pot": 30, "ante": 0, "players": [{"name": "SB", "stack": 60, "range": "KK"}, {"name": "BB", "stack": 60, "range": "AA"}, {"name": "CO", "stack": 60, "range": "77"}], "bets": {"bet": [50], "raise": []}, "iterations": 5, "threads": 1, "device": "cpu"});
    let hand = json!({"stacks": [1000, 1000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "iterations": 100, "threads": 1});
    for (solve, open, key, mut args) in [("postflop_solve", "postflop_load", "file", river), ("postflop_solve_multiway", "postflop_load_multiway", "file", three), ("nash", "load", "path", hand)] {
        let (file, other) = (at("x.theta"), at("other.theta"));
        args["save"] = json!(file);
        call(solve, &args).unwrap_or_else(|e| panic!("{solve}: {e}"));
        let summary = |f: &str| read_summary(&mut std::fs::File::open(f).unwrap()).unwrap();
        for said in [&meta(&file)["settings"]["inputs"], &summary(&file)] {
            assert_eq!((&said["poker_game"], &said["betting"]), (&json!("holdem"), &json!("no_limit")), "{solve}");
        }
        call(open, &json!({key: file})).unwrap();
        let refused = |change: &dyn Fn(&mut Value)| {
            std::fs::write(&other, mangled::meta(&std::fs::read(&file).unwrap(), |m| change(&mut m["settings"]["inputs"]))).unwrap();
            // (What a list shows of it is read all the same.)
            assert_eq!(summary(&other)["kind"], summary(&file)["kind"]);
            call(open, &json!({key: other})).err().unwrap_or_else(|| panic!("{open}: opened"))
        };
        // Also where the list has what this Theta has no name for.
        for (game, betting, name) in [("plo4", "pot_limit", "PLO4"), ("holdem", "limit", "limit hold'em"), ("badugi", "limit", "limit badugi")] {
            let e = refused(&|i| (i["poker_game"], i["betting"], i["draws"]) = (json!(game), json!(betting), json!(3)));
            assert!(e.contains(&format!("This Theta does not solve {name}.")) && !e.contains("damaged") && !e.contains("draws"), "{open}: {e}");
            assert_eq!(theta_runtime::fault::of(&e).unwrap().json()["code"], "file_version", "{e}");
        }
        // Also where the rest of the file is of a kind this Theta has no name for: another version of the list, another method, another setting beside the
        // list, a need, and hands, decisions or actions it cannot read. One of the two names is enough.
        for (what, change) in [
            ("version", (|m| m["settings"]["inputs"]["version"] = json!(2)) as fn(&mut Value)),
            ("contents", |m| m["contents"] = json!({"rows": "by draw"})),
            ("method", |m| m["method"] = json!(["by draw"])),
            ("settings.method", |m| m["settings"]["method"] = json!(["by draw"])),
            ("isomorphic", |m| m["isomorphic"] = json!("suits")),
            ("layout", |m| drop(m.as_object_mut().unwrap().remove("layout"))),
            ("a setting", |m| m["settings"]["draws"] = json!(3)),
            ("needs", |m| m["needs"] = json!(["draw rounds"])),
            ("no betting", |m| drop(m["settings"]["inputs"].as_object_mut().unwrap().remove("betting"))),
            ("the directory", |_| ()),
        ] {
            let of = |m: &mut Value| {
                (m["settings"]["inputs"]["poker_game"], m["settings"]["inputs"]["draws"]) = (json!("badugi"), json!(3));
                change(m);
            };
            // (Before the flop the actions of the tree lie there: codes this Theta does not know.)
            let garbage = |b: &mut [u8]| if what == "the directory" { b.fill(0x77) };
            std::fs::write(&other, mangled::directory(&std::fs::read(&file).unwrap(), of, garbage)).unwrap();
            let e = call(open, &json!({key: other})).err().unwrap_or_else(|| panic!("{open}, {what}: opened"));
            assert!(e.contains("This Theta does not solve badugi.") && !e.contains("damaged"), "{open}, {what}: {e}");
        }
        for k in ["poker_game", "betting"] {
            let e = refused(&|i| drop(i.as_object_mut().unwrap().remove(k)));
            assert!(e.contains(&format!("missing field `{k}`")), "{open}: {e}");
        }
    }
}

/// The fingerprint of a spot after the flop, computed from the file's own words as docs/reference/theta-format.md and saves.md say it: with the game in it.
#[test]
fn the_fingerprint_is_what_the_format_says() {
    std::env::set_var("THETA_CACHE", "off");
    let d = theta_runtime::tempdir::TempDir::new("poker-print");
    let file = d.join("x.theta").to_string_lossy().into_owned();
    // Checked down: two decisions for two players, three for three.
    let two = json!({"board": "Ks7d2c5h9s", "pot": 10, "ante": 0, "stack": 20, "cap": 0, "oop_range": "QQ:0.5", "ip_range": "AKs", "bets": {"river": {"bet": "66"}}, "max_iterations": 5, "threads": 1, "device": "cpu"});
    let three = json!({"board": "Ks7d2c5h9s", "pot": 10, "ante": 0, "cap": 0, "players": [{"name": "SB", "stack": 20, "range": "QQ:0.5"}, {"name": "BB", "stack": 20, "range": "AKs"}, {"name": "CO", "stack": 20, "range": "77"}], "bets": {"bet": [50], "raise": []}, "iterations": 5, "threads": 1, "device": "cpu"});
    for (op, mut args, weights) in [("postflop_solve", two, vec![0.5f32, 1.0]), ("postflop_solve_multiway", three, vec![0.5, 1.0, 1.0])] {
        args["save"] = json!(file);
        call(op, &args).unwrap();
        let m = meta(&file);
        let print = |game: &str| {
            let mut h = sha2::Sha256::new();
            h.update(game);
            h.update("Ks7d2c5h9s\0");
            for (hands, w) in m["layout"]["hands"].as_array().unwrap().iter().zip(&weights) {
                for name in hands.as_str().unwrap().split(' ') {
                    h.update(name);
                    h.update(w.to_le_bytes());
                }
                h.update([0]);
            }
            h.update([0; 17]);
            if weights.len() > 2 {
                // The pot, each stack, and the parts of a chip.
                h.update(10_000_000i64.to_le_bytes());
                (0..weights.len()).for_each(|_| h.update(20_000_000i64.to_le_bytes()));
                h.update(m["settings"]["inputs"]["tree"]["parts_of_a_chip"].as_i64().unwrap().to_le_bytes());
            }
            let mut line = String::new();
            for p in 0..weights.len() {
                h.update(&line);
                h.update([0, p as u8]);
                h.update(10_000_000i64.to_le_bytes());
                if weights.len() == 2 {
                    h.update([0; 16]);
                }
                h.update(if weights.len() == 2 { "c\0" } else { "x\0" });
                line += if p == 0 { "x" } else { "-x" };
            }
            // The game's own in hex, then what the list says beside: here its tree alone (chip EV, nobody known to have folded).
            let own = h.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
            // (The bet settings: theta_runtime::answers says them in bytes, saves.md how.)
            let list = theta_runtime::answers::of_a_list(&json!({"tree": m["settings"]["inputs"]["tree"]}));
            sha2::Sha256::digest([own.as_bytes(), &list].concat()).iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        assert_eq!(m["fingerprint"], print("holdem\0no_limit\0"), "{op}");
        assert_ne!(print("holdem\0no_limit\0"), print("plo4\0pot_limit\0"));
    }
}
