//! The Sims Library on synthetic packs in both reference formats (a Range Library pack and a kk/1
//! tree) and a Theta library folder, all made here: no GTO Wizard, Octopi or Range Library data
//! is used in theta's tests (the repository is public). The numbers are a formula of the hand's
//! place in the chart.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use theta_library::sims::line::Kind;
use theta_library::sims::search::{self, parse_query, Filter};
use theta_library::sims::store::{self, Catalog};
use theta_library::sims::{grid_classes, AnteKind, Format, Source, State};

const AL: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

use theta_runtime::tempdir::TempDir as Temp;

/// A synthetic share (0..1, 2 % steps) of hand k for a decision seed.
fn share(k: usize, seed: usize) -> f64 {
    (((k * 7 + seed * 13) % 26) * 2) as f64 / 100.0
}
fn enc(seed: usize) -> String {
    (0..169)
        .map(|k| AL[(share(k, seed) * 50.0).round() as usize] as char)
        .collect()
}
fn pct_row(seed: usize) -> Vec<f64> {
    (0..169).map(|k| share(k, seed) * 100.0).collect()
}

/// The first-in decisions of an 8-max line up to the BTN, then the SB and BB against its open.
const LINES: [(&str, u64); 8] = [
    ("", 0),
    ("F", 1),
    ("F-F", 2),
    ("F-F-F", 3),
    ("F-F-F-F", 4),
    ("F-F-F-F-F", 5),
    ("F-F-F-F-F-R2", 6),
    ("F-F-F-F-F-R2-F", 7),
];

fn range_library_pack(depth: f64) -> Value {
    let nodes: Vec<Value> = LINES
        .iter()
        .enumerate()
        .map(|(i, (line, seat))| {
            if line.contains("R2") {
                json!([
                    line,
                    seat,
                    [
                        [format!("R{depth}"), 10.0, 1, depth],
                        ["R6", 5.0, 0, 6],
                        ["C", 30.0, 0, 2],
                        ["F", 55.0, 0, 0]
                    ],
                    [enc(i), enc(i + 1), enc(i + 2), ""],
                    enc(i + 3)
                ])
            } else {
                json!([
                    line,
                    seat,
                    [["R2", 20.0, 0, 2], ["F", 80.0, 0, 0]],
                    [enc(i), ""],
                    ""
                ])
            }
        })
        .collect();
    json!({"src": "GTOW", "depth": depth, "model": "chip EV", "ante": "1bb BB ante, from the stack", "anteEach": 0, "anteBB": 1, "note": "", "nodes": nodes})
}

fn kk1_tree(source: &str) -> Value {
    let gtow = ["UTG", "UTG+1", "LJ", "HJ", "CO", "BTN", "SB", "BB"];
    let mut nodes = serde_json::Map::new();
    for (i, (line, seat)) in LINES.iter().enumerate() {
        let actor = gtow[*seat as usize];
        let (actions, f) = if line.contains("R2") {
            (
                json!([{"code": "F", "size": 0, "allin": false, "freq": 50.0}, {"code": "C", "size": 2, "allin": false, "freq": 40.0}, {"code": "R25", "size": 25, "allin": true, "freq": 10.0}]),
                json!([Value::Null, pct_row(i), pct_row(i + 5)]),
            )
        } else {
            (
                json!([{"code": "R2", "size": 2, "allin": false, "freq": 22.0}, {"code": "F", "size": 0, "allin": false, "freq": 78.0}]),
                json!([pct_row(i), Value::Null]),
            )
        };
        nodes.insert(
            format!("{actor} @ {line}"),
            json!({"line": line, "actor": actor, "actions": actions, "f": f}),
        );
    }
    nodes.insert(
        "flop".into(),
        json!({"line": "x", "actor": "BB", "post": true, "actions": []}),
    );
    json!({"meta": {"source": source, "n": 8, "stacks": vec![25; 8], "ante": 0.125, "anteType": "REGULAR", "bbAnte": 0, "icm": false,
        "model": "chipev", "date": "2026-01-02", "format": "kk/1", "order": grid_classes()}, "nodes": nodes})
}

fn theta_record(id: &str, depth: f64, line: &str, file: &str) -> Value {
    json!({"id": id, "file": file, "format": "chipev", "players": 8, "depth": depth, "line": line,
        "exploitability_pct": 0.04, "ante": {"type": "bb", "bb": 1, "on_top": false}, "tree": "Open 2bb · all-in",
        "version": "theta test", "state": "included",
        "grid": {"actions": [{"code": "F", "freq": 70.0, "allin": false, "size": 0, "shares": vec![0.7; 169]}, {"code": "R2", "freq": 30.0, "allin": false, "size": 2, "shares": vec![0.3; 169]}]}})
}

fn write(path: &Path, v: &Value) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, serde_json::to_string(v).unwrap()).unwrap();
}

fn setup(t: &Temp) -> (PathBuf, Vec<PathBuf>) {
    let lib = t.join("library");
    let refs = t.join("refs");
    write(
        &refs.join("library/gtow_25.json"),
        &range_library_pack(25.0),
    );
    write(
        &refs.join("library/gtow_40.json"),
        &range_library_pack(40.0),
    );
    write(
        &refs.join("octopi/octopi_cev_8max_25bb.json"),
        &kk1_tree("Octopi"),
    );
    write(
        &refs.join("gtow/full_8max_25bb_2026-01-01.json"),
        &kk1_tree("GTOW custom"),
    );
    write(&refs.join("gtow/catalog.json"), &json!({"spots": []}));
    std::fs::write(refs.join("gtow/broken.json"), "{not json").unwrap();
    write(&refs.join("_old/ignored.json"), &range_library_pack(10.0));
    std::fs::create_dir_all(&lib).unwrap();
    std::fs::write(lib.join("bb_vs_btn_25.json"), "{}").unwrap();
    store::upsert(
        &lib,
        &theta_record(
            "chipev-8max-25-bb-vs-btn",
            25.0,
            "F-F-F-F-F-R2-F",
            "bb_vs_btn_25.json",
        ),
    )
    .unwrap();
    store::upsert(
        &lib,
        &theta_record("chipev-8max-40-btn", 40.0, "F-F-F-F-F", "missing.theta"),
    )
    .unwrap();
    (
        lib,
        vec![refs.join("library"), refs.join("octopi"), refs.join("gtow")],
    )
}

#[test]
fn reads_every_source_and_labels_it() {
    let t = Temp::new("sources");
    let (lib, refs) = setup(&t);
    let c = Catalog::load(Some(&lib), &refs);
    assert_eq!(c.problems.len(), 1, "the broken file: {:?}", c.problems);
    assert!(c.problems[0].0.ends_with("broken.json"));
    let count = |s: Source| c.entries.iter().filter(|e| e.source == s).count();
    // 8 decisions per pack; the 40bb Range Library pack too; the _old folder is skipped.
    assert_eq!(
        (
            count(Source::Theta),
            count(Source::RangeLibrary),
            count(Source::OctopiPack),
            count(Source::GtowPack)
        ),
        (2, 16, 8, 8)
    );
    let theta = c.find("theta:chipev-8max-25-bb-vs-btn").unwrap();
    assert_eq!(
        (theta.title.as_str(), theta.sub.as_str(), theta.state),
        ("BTN vs BB", "BTN open to 2bb", State::Included)
    );
    assert_eq!(theta.expl_text(), "0.04% pot");
    assert_eq!(theta.ante.text(), "BB ante 1bb · from stack");
    assert_eq!(
        c.find("theta:chipev-8max-40-btn").unwrap().state,
        State::Remote,
        "its file is missing"
    );

    let oct = c
        .entries
        .iter()
        .find(|e| e.source == Source::OctopiPack && e.line == "F-F-F-F-F-R2-F")
        .unwrap();
    assert_eq!(oct.ante.kind, AnteKind::Each);
    assert_eq!(
        oct.ante.text(),
        "0.125bb each · on top",
        "Octopi puts the ante on top"
    );
    assert_eq!(
        (oct.expl_text().as_str(), oct.state, oct.read_only()),
        ("—", State::Local, true)
    );
    assert_eq!(oct.version, "2026-01-02");
    // Ids name the pack by its path inside the reference folder, never an absolute OS path.
    assert_eq!(oct.id, "ref:octopi_cev_8max_25bb.json#F-F-F-F-F-R2-F");
    assert_eq!(
        c.find(&format!(
            "ref:{}#F-F-F-F-F-R2-F",
            refs[1].join("octopi_cev_8max_25bb.json").display()
        ))
        .map(|e| &e.id),
        Some(&oct.id),
        "an absolute id still finds it"
    );
    let parent = Catalog::load(None, &[refs[0].parent().unwrap().to_path_buf()]);
    let nested = parent
        .find(r"ref:octopi\octopi_cev_8max_25bb.json#F-F-F-F-F-R2-F")
        .expect("`\\` read as `/`");
    assert_eq!(
        nested.id,
        "ref:octopi/octopi_cev_8max_25bb.json#F-F-F-F-F-R2-F"
    );
    // Chart order: all-in first, then the call, the fold last; the fold row is what the others leave.
    let g = oct.grid.as_ref().unwrap();
    assert_eq!(
        g.actions.iter().map(|a| a.label()).collect::<Vec<_>>(),
        ["All-in 25bb", "Call", "Fold"]
    );
    for k in 0..169 {
        let sum: f32 = g.shares.iter().map(|r| r[k]).sum();
        assert!(
            (sum - 1.0).abs() < 1e-5 || sum < 1.0 + 1e-5,
            "hand {k}: {sum}"
        );
    }
    let gtow = c
        .entries
        .iter()
        .find(|e| e.source == Source::GtowPack && e.line == "F-F-F-F-F-R2-F")
        .unwrap();
    assert_eq!(gtow.ante.text(), "0.125bb each · from stack");
    let rl = c
        .entries
        .iter()
        .find(|e| e.source == Source::RangeLibrary && e.line == "F-F-F-F-F-R2-F" && e.depth == 25.0)
        .unwrap();
    assert_eq!(rl.pack, "Range Library · GTOW");
    assert_eq!(rl.tree, "Open 2bb · 3-bet 6bb · all-in");
    let labels: Vec<String> = rl
        .grid
        .as_ref()
        .unwrap()
        .actions
        .iter()
        .map(|a| a.label())
        .collect();
    assert_eq!(
        labels,
        ["All-in 25bb", "Raise to 6bb", "Call", "Fold"],
        "most aggressive first"
    );
}

#[test]
fn token_search_and_near_spots() {
    let t = Temp::new("search");
    let (lib, refs) = setup(&t);
    let c = Catalog::load(Some(&lib), &refs);
    let fav = |_: &theta_library::sims::Entry| false;
    let (q, _) = parse_query("BTN vs BB 25bb");
    let hits: Vec<_> = c.entries.iter().filter(|e| q.matches(e, false)).collect();
    let mut sources: Vec<Source> = hits.iter().map(|e| e.source).collect();
    sources.sort();
    assert_eq!(
        sources,
        [
            Source::Theta,
            Source::RangeLibrary,
            Source::GtowPack,
            Source::OctopiPack
        ],
        "the same spot from every source"
    );
    assert!(hits
        .iter()
        .all(|e| e.kind == Kind::VsOpen && e.hero == "BB"));

    // Nothing at 30bb: the near spots at other depths, nearest first.
    let (q, _) = parse_query("BTN vs BB 30bb chipev");
    assert!(!c.entries.iter().any(|e| q.matches(e, false)));
    let near = search::near(&c.entries, &q, &fav, 20);
    let (group, list) = &near[0];
    assert_eq!(*group, "other_depths");
    assert_eq!(list[0].depth, 25.0, "25bb is nearer to 30 than 40");
    assert!(list.iter().any(|e| e.depth == 40.0));
    // An ICM search finds the chip EV spots as other formats.
    let (q, _) = parse_query("BTN vs BB 25bb ICM bubble");
    let near = search::near(&c.entries, &q, &fav, 20);
    assert!(near
        .iter()
        .any(|(g, l)| *g == "other_formats" && !l.is_empty()));

    // The tree: Format › players › depth for chip EV.
    let all: Vec<_> = c.entries.iter().collect();
    let tree = search::tree(&all);
    let chip = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "chipev")
        .unwrap();
    assert_eq!(chip["count"], 34);
    assert_eq!(chip["children"][0]["label"], "8-max");
    let depths: Vec<&str> = chip["children"][0]["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["label"].as_str().unwrap())
        .collect();
    assert_eq!(depths, ["25bb", "40bb"]);

    // Filters: source switches and on-disk only.
    let f = Filter {
        sources: vec![Source::Theta],
        on_disk_only: true,
        ..Filter::default()
    };
    assert_eq!(c.entries.iter().filter(|e| f.matches(e, false)).count(), 1);
    let same = search::same_spot(
        &c.entries,
        c.find("theta:chipev-8max-25-bb-vs-btn").unwrap(),
    );
    assert_eq!(same.len(), 3);
    assert!(same.iter().all(|e| e.format == Format::ChipEv));
}

#[test]
fn ranges_along_the_line_and_favourites() {
    let t = Temp::new("ranges");
    let (lib, refs) = setup(&t);
    let c = Catalog::load(Some(&lib), &refs);
    let e = c
        .entries
        .iter()
        .find(|e| e.source == Source::OctopiPack && e.line == "F-F-F-F-F-R2-F")
        .unwrap();
    let pack = c.pack_of(e).unwrap();
    // The BTN opened: its range is the share of R2 at its decision (seed 5), the SB folded, the BB
    // has its whole range (it has not acted).
    let btn = pack.range(5, &e.line).unwrap();
    assert_eq!(btn.len(), 169);
    for (k, w) in btn.iter().enumerate() {
        assert!((*w as f64 - share(k, 5)).abs() < 1e-5);
    }
    assert!(pack.range(7, &e.line).unwrap().iter().all(|x| *x == 1.0));
    assert!(
        pack.range(5, "F-F-F-F-F-R3-F").is_none(),
        "a decision the pack does not have"
    );

    assert!(store::favourites(&lib).ids.is_empty());
    store::set_favourite(&lib, &e.id, true).unwrap();
    let ids = store::set_favourite(&lib, "theta:chipev-8max-40-btn", true).unwrap().ids;
    assert_eq!(
        ids,
        ["theta:chipev-8max-40-btn", e.id.as_str()],
        "newest first"
    );
    let ids = store::set_favourite(&lib, &e.id, false).unwrap().ids;
    assert_eq!(ids, ["theta:chipev-8max-40-btn"]);
    assert!(Catalog::load(Some(&lib), &refs).is_favourite("theta:chipev-8max-40-btn"));
    // The reference folders were not written.
    assert!(!refs[1].join(store::FAVOURITES).exists());
}

#[test]
fn index_entries_are_checked() {
    let t = Temp::new("index");
    let lib = t.join("library");
    let mut bad = theta_record("x", 25.0, "F-Q", "x.theta");
    assert!(store::upsert(&lib, &bad).is_err(), "a bad line");
    bad = theta_record("x", 25.0, "", "x.theta");
    bad["format"] = json!("poker");
    assert!(store::upsert(&lib, &bad).is_err(), "a bad format");
    bad = theta_record("x", 25.0, "", "x.theta");
    bad["ante"] = json!({"type": "each", "bb": 0});
    assert!(store::upsert(&lib, &bad).is_err(), "an ante of 0");
    // A misspelled name, a value of another kind and a row without its shares are said, not taken for what is left out.
    for name in ["exploitability", "stag"] {
        let mut bad = theta_record("x", 25.0, "", "x.theta");
        bad[name] = json!(1);
        assert!(store::upsert(&lib, &bad).unwrap_err().to_string().starts_with(&format!("entry x: {name}: unknown field")));
    }
    let mut bad = theta_record("x", 25.0, "", "x.theta");
    bad["players"] = json!("8");
    assert!(store::upsert(&lib, &bad).unwrap_err().to_string().contains("players: \"8\" is no whole number: write 8"));
    let mut bad = theta_record("x", 25.0, "", "x.theta");
    bad["grid"]["actions"][1].as_object_mut().unwrap().remove("shares");
    assert!(store::upsert(&lib, &bad).unwrap_err().to_string().contains("missing field `shares`"));
    store::upsert(&lib, &theta_record("x", 25.0, "", "x.theta")).unwrap();
    store::upsert(&lib, &theta_record("x", 30.0, "", "x.theta")).unwrap();
    let (list, problems) = store::read_index(&lib).unwrap();
    assert!(problems.is_empty());
    assert_eq!(list.len(), 1, "the same id is replaced");
    assert_eq!((list[0].depth, list[0].title.as_str()), (30.0, "U8 open"));
}

/// What a pack does not say of its ante stays open; a cash pack without one has none.
#[test]
fn an_ante_a_pack_does_not_state() {
    let of = |meta: &[(&str, Value)]| {
        let mut v = kk1_tree("octopi");
        let m = v["meta"].as_object_mut().unwrap();
        ["ante", "anteType", "bbAnte"].iter().for_each(|k| drop(m.shift_remove(*k)));
        m.extend(meta.iter().map(|(k, x)| (k.to_string(), x.clone())));
        let a = theta_library::sims::pack::Pack::from_json(&v, std::path::Path::new("octopi_cev_8max_25bb.json")).unwrap().unwrap().ante;
        (a.kind, a.bb)
    };
    assert_eq!(of(&[]), (AnteKind::NotStated, 0.0));
    assert_eq!(of(&[("model", json!("cash"))]), (AnteKind::None, 0.0));
    assert_eq!(of(&[("ante", json!(0))]), (AnteKind::None, 0.0));
    assert_eq!(of(&[("ante", json!(0.125))]), (AnteKind::NotStated, 0.125));
    assert_eq!(of(&[("ante", json!(0.125)), ("anteType", json!("REGULAR"))]), (AnteKind::Each, 0.125));
    assert_eq!(of(&[("bbAnte", json!(1)), ("model", json!("cash"))]), (AnteKind::BigBlind, 1.0));
}

/// A favourite that is no text loses itself alone, and a file that says nothing is put aside: marking one spot wiped the list.
#[test]
fn a_damaged_favourites_file_loses_nothing() {
    let t = Temp::new("favourites");
    let (lib, refs) = setup(&t);
    let file = lib.join(store::FAVOURITES);
    std::fs::write(&file, r#"{"ids": ["theta:a", 7, "theta:b"]}"#).unwrap();
    let c = Catalog::load(Some(&lib), &refs);
    assert_eq!(c.favourites, ["theta:a", "theta:b"]);
    assert!(c.problems.iter().any(|(path, e)| path.ends_with(store::FAVOURITES) && e.contains("1 of 3 ids")), "{:?}", c.problems);
    let marked = store::set_favourite(&lib, "theta:new", true).unwrap();
    assert_eq!(marked.ids, ["theta:new", "theta:a", "theta:b"]);
    assert!(marked.problem.unwrap().contains("1 of 3 ids"));
    assert!(store::favourites(&lib).problem.is_none());
    for (n, damaged) in ["{not json", r#"{"idss": ["theta:a"]}"#].into_iter().enumerate() {
        std::fs::write(&file, damaged).unwrap();
        let marked = store::set_favourite(&lib, "theta:new", true).unwrap();
        let aside = lib.join(format!("favourites.unreadable-{}.json", n + 1));
        assert_eq!((marked.ids, std::fs::read_to_string(&aside).unwrap().as_str()), (vec!["theta:new".to_string()], damaged));
        assert!(marked.problem.unwrap().contains(aside.to_str().unwrap()));
    }
}

/// A name nobody knows beside the entries is told, and the spots stay; an entry added keeps it.
#[test]
fn an_unknown_name_in_the_index_hides_no_spot() {
    let t = Temp::new("index-names");
    let (lib, _) = setup(&t);
    let file = lib.join(store::INDEX);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    let before = store::read_index(&lib).unwrap();
    v["made_with"] = json!("a newer Theta");
    write(&file, &v);
    let (entries, problems) = store::read_index(&lib).unwrap();
    assert_eq!((entries.len(), before.1.len()), (before.0.len(), 0));
    assert!(problems.len() == 1 && problems[0].contains("made_with"), "{problems:?}");
    store::upsert(&lib, &theta_record("another", 25.0, "", "x.theta")).unwrap();
    assert!(std::fs::read_to_string(&file).unwrap().contains("a newer Theta"));
}
