//! A part of the tree (`nodes`) against the whole result: every node it returns is the whole
//! result's node, the nodes are those it names and no other, and the rest of the result is the
//! same. Monte Carlo hands (whole hands with and without postflop play, postflop calculations
//! shown on later cards) and the enumerated engine, through `nash` and `load`.

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) struct Random(pub u64);

impl Random {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn pick<T: Clone>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())].clone()
    }
}

fn join(path: &str, label: &str) -> String {
    if path == "[]" {
        format!("[{label}]")
    } else {
        format!("{}, {label}]", &path[..path.len() - 1])
    }
}

/// The nodes of a whole result by path, and the paths each decision's actions lead to.
pub(crate) struct Whole {
    pub by_path: BTreeMap<String, Value>,
    pub order: Vec<String>,
    pub decisions: Vec<String>,
}

impl Whole {
    pub fn of(result: &Value) -> Whole {
        let nodes = result["nodes"].as_array().unwrap();
        let order: Vec<String> = nodes.iter().map(|n| n["path"].as_str().unwrap().to_string()).collect();
        let decisions = nodes.iter().filter(|n| n["type"] == "decision").map(|n| n["path"].as_str().unwrap().to_string()).collect();
        let by_path = nodes.iter().map(|n| (n["path"].as_str().unwrap().to_string(), n.clone())).collect();
        Whole { by_path, order, decisions }
    }

    fn children(&self, path: &str) -> Vec<String> {
        let node = &self.by_path[path];
        match node["actions"].as_array() {
            Some(actions) => actions
                .iter()
                .map(|a| join(path, a["action"].as_str().unwrap()))
                .filter(|p| self.by_path.contains_key(p))
                .collect(),
            None => Vec::new(),
        }
    }

    /// The paths a selection should give, in the order of the whole result.
    pub fn expected(&self, open: &[String], selected: Option<&str>, depth: usize) -> Vec<String> {
        let mut want = BTreeSet::new();
        want.insert(self.decisions[0].clone());
        for start in open {
            let mut level = vec![start.clone()];
            for step in 0..=depth {
                let mut below = Vec::new();
                for path in &level {
                    want.insert(path.clone());
                    if step < depth {
                        below.extend(self.children(path));
                    }
                }
                level = below;
            }
        }
        if let Some(selected) = selected {
            want.insert(selected.to_string());
        }
        self.order.iter().filter(|p| want.contains(*p)).cloned().collect()
    }
}

/// Checks a part against the whole: same nodes for what it names, same everything else.
pub(crate) fn agrees(whole: &Value, part: &Value, open: &[String], selected: Option<&str>, depth: usize, what: &str) {
    let (mut whole, mut part) = (whole.clone(), part.clone());
    // (A live session beside a run from its file: only the session knows how far the strategies moved.)
    if whole.get("file_info").is_some() != part.get("file_info").is_some() {
        theta_runtime::quality::Quality::take_out(&mut whole);
        theta_runtime::quality::Quality::take_out(&mut part);
    }
    let (whole, part) = (&whole, &part);
    let w = Whole::of(whole);
    let expected = w.expected(open, selected, depth);
    let got: Vec<String> = part["nodes"].as_array().unwrap().iter().map(|n| n["path"].as_str().unwrap().to_string()).collect();
    assert_eq!(got, expected, "{what}: which nodes");
    for node in part["nodes"].as_array().unwrap() {
        let path = node["path"].as_str().unwrap();
        assert!(node == &w.by_path[path], "{what}: node {path} differs");
    }
    let selection = &part["selection"];
    assert_eq!(selection["root"], json!(w.decisions[0]), "{what}: root");
    assert_eq!(selection["decisions"], json!(w.decisions.len()), "{what}: decisions");
    assert_eq!(selection["missing"], json!([]), "{what}: missing");
    let mut rest_whole = whole.as_object().unwrap().clone();
    let mut rest_part = part.as_object().unwrap().clone();
    rest_whole.remove("nodes");
    rest_part.remove("nodes");
    rest_part.remove("selection");
    // (What a file says of itself, a live session has no file for.)
    if !(rest_whole.contains_key("file_info") && rest_part.contains_key("file_info")) {
        rest_whole.remove("file_info");
        rest_part.remove("file_info");
    }
    // (Nor does an .hrcz say that its EVs are of earlier strategies.)
    if !rest_whole.contains_key("stale") {
        rest_part.remove("stale");
    }
    // The lookup tables are the process's, loaded by whichever test needs them first.
    for rest in [&mut rest_whole, &mut rest_part] {
        if let Some(memory) = rest.get_mut("memory").and_then(Value::as_object_mut) {
            memory.remove("tables");
            memory.remove("total");
        }
    }
    let differing: Vec<&String> = rest_whole.keys().chain(rest_part.keys()).filter(|k| rest_whole.get(*k) != rest_part.get(*k)).collect();
    assert!(differing.is_empty(), "{what}: the summary differs in {differing:?}");
}

/// A random selection of a whole result's decisions: (open paths, as given; selected; depth;
/// the `nodes` argument). Some are named by position or without brackets.
pub(crate) fn random_selection(rng: &mut Random, whole: &Value) -> (Vec<String>, Option<String>, usize, Value) {
    let w = Whole::of(whole);
    let n = w.decisions.len();
    let mut open = Vec::new();
    let mut names = Vec::new();
    for _ in 0..rng.below(4) {
        let i = rng.below(n);
        open.push(w.decisions[i].clone());
        names.push(match rng.below(3) {
            0 => json!(i),
            1 => json!(w.decisions[i].trim_start_matches('[').trim_end_matches(']')),
            _ => json!(w.decisions[i]),
        });
    }
    let selected = (rng.below(3) > 0).then(|| rng.below(n));
    let depth = rng.pick(&[0, 1, 1, 2]);
    let mut arg = json!({"open": names});
    if depth != 1 {
        arg["depth"] = json!(depth);
    }
    if let Some(s) = selected {
        arg["selected"] = json!(w.decisions[s]);
    }
    (open, selected.map(|s| w.decisions[s].clone()), depth, arg)
}

fn call(op: &str, args: &Value) -> Value {
    crate::call(op, args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

fn with(base: &Value, key: &str, value: Value) -> Value {
    let mut args = base.clone();
    args[key] = value;
    args
}

fn scratch(dir: &theta_runtime::tempdir::TempDir, name: &str) -> String {
    dir.join(name).to_string_lossy().into_owned()
}

fn hands() -> Vec<Value> {
    let rng = |s: u64| json!([s, s + 1, s + 2, s + 3]);
    vec![
        json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
               "iterations": 4000, "rng_state": rng(11), "equity": {"model": "icm", "payouts": [50, 30, 20]},
               "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1]}}),
        json!({"stacks": [2000, 1600, 1100], "big_blind": 100, "small_blind": 50, "ante": 10, "ante_type": "regular", "engine": "monte_carlo", "threads": 1,
               "iterations": 3000, "rng_state": rng(21), "tree": {"type": "simple", "preflop_sizes": ["2.2bb", "all-in"]},
               "postflop": {"type": "basic"}, "abstraction": "classes"}),
        json!({"stacks": [2500, 2500], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
               "iterations": 3000, "rng_state": rng(31), "postflop": {"type": "basic"}, "abstraction": "balanced",
               "subtree": {"board": "Ks8d3c", "start": "R250, C", "ranges": ["22+, A2s+, KTo+, QJs", "22+, A2+, K2+, Q9+, JTs"]}}),
    ]
}

/// One hand of [`hands`] per test (they run side by side under nextest; as one test it was among the suite's slowest
/// and its largest, up to 3.6 GB). Hand 0 draws the selections the single test drew; the others from seeds of their own.
fn monte_carlo_parts_equal_the_whole(h: usize) {
    let td = theta_runtime::tempdir::TempDir::new("selection");
    let mut rng = Random(0x5eed_1234_9876 ^ (h as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let hand = hands().swap_remove(h);
    let file = scratch(&td, &format!("hand{h}.hrcz"));
    let detail = json!(["evs", "reach", "locks"]);
    // nash: the result of the run that built the hand.
    let built = with(&with(&hand, "save", json!(file)), "detail", detail.clone());
    let whole = call("nash", &built);
    for round in 0..3 {
        let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
        let part = call("nash", &with(&with(&hand, "detail", detail.clone()), "nodes", arg));
        agrees(&whole, &part, &open, selected.as_deref(), depth, &format!("hand {h} nash {round}"));
    }
    // load, with and without detail, full, a display unit and a runout.
    let views = [
        json!({"detail": detail, "display": "table_equity"}),
        json!({"full": true}),
        json!({"detail": ["reach"], "runout": "2d"}),
        json!({}),
    ];
    for (v, view) in views.iter().enumerate() {
        if view.get("runout").is_some() && hand.get("subtree").is_none() {
            continue;
        }
        let base = with(view, "path", json!(file));
        let whole = call("load", &base);
        for round in 0..4 {
            let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
            let part = call("load", &with(&base, "nodes", arg));
            agrees(&whole, &part, &open, selected.as_deref(), depth, &format!("hand {h} load view {v} round {round}"));
        }
    }
}

#[test]
fn monte_carlo_parts_equal_the_whole_0() {
    monte_carlo_parts_equal_the_whole(0);
}

#[test]
fn monte_carlo_parts_equal_the_whole_1() {
    monte_carlo_parts_equal_the_whole(1);
}

#[test]
fn monte_carlo_parts_equal_the_whole_2() {
    monte_carlo_parts_equal_the_whole(2);
}

#[test]
fn enumerated_parts_equal_the_whole() {
    let mut rng = Random(0xabc_def0_1357);
    let hand = json!({"stacks": [1500, 1200, 900], "big_blind": 100, "small_blind": 50, "ante": 0, "iterations": 60,
                      "equity": {"model": "icm", "payouts": [50, 30, 20]},
                      "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1]},
                      "detail": ["evs", "reach", "locks"], "display": "table_equity"});
    for full in [false, true] {
        let base = with(&hand, "full", json!(full));
        let whole = call("nash", &base);
        for round in 0..6 {
            let (open, selected, depth, arg) = random_selection(&mut rng, &whole);
            let part = call("nash", &with(&base, "nodes", arg));
            agrees(&whole, &part, &open, selected.as_deref(), depth, &format!("enumerated full {full} round {round}"));
        }
    }
}

#[test]
fn names_that_reach_no_decision_are_reported() {
    let hand = &hands()[0];
    let part = call("nash", &with(hand, "nodes", json!({"open": ["[R12345]", 99999, "[]"], "selected": "F, F, nonsense"})));
    assert_eq!(part["selection"]["missing"], json!(["[R12345]", 99999, "F, F, nonsense"]));
    // The first decision and the decisions below it.
    let whole = call("nash", hand);
    agrees(&whole, &{
        let mut p = part.clone();
        p["selection"]["missing"] = json!([]);
        p
    }, &["[]".to_string()], None, 1, "missing");
    // Not a selection.
    assert!(crate::call("nash", &with(hand, "nodes", json!({"open": "[]"}))).is_err());
    assert!(crate::call("nash", &with(hand, "nodes", json!({"opened": []}))).is_err());
}

/// `load` with `lazy`: the decisions read one by one through the file's index are what loading
/// the whole hand shows, and so is a range export on a board after the flop.
#[test]
fn lazy_load_equals_load() {
    // (An .hrcz does not say how good the hand is: loaded whole it is measured, read lazily it is not.)
    let numbers = |mut answer: Value| {
        theta_runtime::quality::Quality::take_out(&mut answer);
        if let Some(content) = answer["export"]["content"].as_str() {
            answer["export"]["content"] = json!(content.lines().filter(|l| !l.starts_with("# quality")).collect::<Vec<_>>());
        }
        answer
    };
    let td = theta_runtime::tempdir::TempDir::new("selection");
    let mut rng = Random(0x1a2b_0ad5);
    for (h, hand) in hands().into_iter().enumerate() {
        let file = scratch(&td, &format!("lazy{h}.hrcz"));
        call("nash", &with(&hand, "save", json!(file)));
        if hand.get("subtree").is_some() {
            // A postflop calculation is shown through its solver.
            let error = crate::call("load", &json!({"path": file, "lazy": true, "nodes": {"open": []}})).err().unwrap();
            assert!(error.starts_with("lazy:"), "{error}");
            continue;
        }
        let views = [json!({"detail": ["evs", "reach", "locks"], "display": "table_equity"}), json!({"detail": ["evs", "reach"]}), json!({})];
        for (v, view) in views.iter().enumerate() {
            let base = with(view, "path", json!(file));
            let whole = call("load", &base);
            let decisions = Whole::of(&whole).decisions;
            for round in 0..5 {
                let (_, _, _, mut arg) = random_selection(&mut rng, &whole);
                // Lazily, decisions are named by path.
                for name in arg["open"].as_array_mut().unwrap() {
                    if let Some(i) = name.as_u64() {
                        *name = json!(decisions[i as usize]);
                    }
                }
                let part = numbers(call("load", &with(&base, "nodes", arg.clone())));
                let lazy = numbers(call("load", &with(&with(&base, "nodes", arg), "lazy", json!(true))));
                let what = format!("hand {h} view {v} round {round}");
                assert_eq!(lazy["nodes"], part["nodes"], "{what}: nodes");
                assert_eq!(lazy["selection"]["root"], part["selection"]["root"], "{what}: root");
                assert_eq!(lazy["selection"]["missing"], part["selection"]["missing"], "{what}: missing");
                assert_eq!(lazy["lazy"], json!(true));
                assert_eq!(lazy["deals"], whole["nodes"][0]["visits"], "{what}: deals");
                for key in ["seats", "start_equity", "ev", "engine", "iterations", "unit", "stack_info", "settings"] {
                    assert_eq!(lazy.get(key), part.get(key), "{what}: {key}");
                }
            }
            // A board export on a decision after the flop.
            let flop = whole["nodes"].as_array().unwrap().iter().find(|n| n["type"] == "decision" && n["street"] == 1);
            if let Some(flop) = flop {
                for action in 0..flop["actions"].as_array().unwrap().len() {
                    let export = json!({"format": "csv", "node": flop["path"], "action": action, "board": "Kh7d2c"});
                    let args = with(&with(&base, "export", export), "nodes", json!({"open": []}));
                    assert_eq!(numbers(call("load", &with(&args, "lazy", json!(true))))["export"], numbers(call("load", &args))["export"], "hand {h}: export");
                }
            }
        }
    }
    // Only for showing: sampling needs the whole hand.
    let file = scratch(&td, "lazy0.hrcz");
    let error = crate::call("load", &json!({"path": file, "lazy": true, "iterations": 10, "nodes": {"open": []}})).err().unwrap();
    assert!(error.starts_with("lazy:"), "{error}");
}
