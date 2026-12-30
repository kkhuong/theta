//! Range and card-text golden (refactor phase 1, docs/REFACTOR_2026-12.md): every range string found in the
//! repository's fixtures, test inputs and range libraries is parsed and printed by each range parser theta has
//! (HRC's 169-class syntax in HRC mode and fixed, HRC's 1326-combo syntax, the Pio / hiros combo syntax), and the
//! card parsers are run on a list of edge cases. The outputs were recorded on the code before the foundation
//! crates (theta-cards) existed; they must stay identical.
//!
//! Record: GOLDEN_UPDATE=1 cargo test --release -p theta-api --test golden_ranges (only for a deliberate change
//! the owner agreed to; docs/agents.md, "Golden tests and the refactor safety net").

use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn hash(s: &str) -> String {
    let d = Sha256::digest(s.as_bytes());
    d.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Every string value of a JSON document.
fn strings(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    match v {
        serde_json::Value::String(s) => {
            if (2..=20_000).contains(&s.len()) {
                out.insert(s.clone());
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        serde_json::Value::Object(o) => o.iter().for_each(|(k, x)| {
            if (2..=20_000).contains(&k.len()) {
                out.insert(k.clone());
            }
            strings(x, out)
        }),
        _ => {}
    }
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        if p.is_dir() {
            if name.starts_with("target") || name == "node_modules" || name == "expected" {
                continue;
            }
            walk(&p, files);
        } else {
            files.push(p);
        }
    }
}

/// The range texts: JSON strings of the fixtures, the crates' test inputs and the range libraries, every
/// `.range` file and each of its lines.
fn inputs() -> BTreeSet<String> {
    let root = root();
    let mut files = Vec::new();
    walk(&root.join("fixtures"), &mut files);
    for c in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        walk(&c.path().join("tests"), &mut files);
        walk(&c.path().join("data"), &mut files);
    }
    let mut out = BTreeSet::new();
    for f in files {
        let name = f.to_string_lossy().to_string();
        if name.ends_with(".range") {
            let text = std::fs::read_to_string(&f).unwrap();
            out.insert(text.clone());
            out.extend(text.lines().filter(|l| l.len() >= 2).map(str::to_string));
        } else if name.ends_with(".json") && std::fs::metadata(&f).map(|m| m.len() < 8_000_000).unwrap_or(false) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&f).unwrap_or_default()) {
                strings(&v, &mut out);
            }
        }
    }
    out
}

fn f32_bits(w: &[f32]) -> String {
    hash(&w.iter().map(|x| x.to_bits().to_string()).collect::<Vec<_>>().join(","))
}

fn f64_bits(w: &[f64]) -> String {
    hash(&w.iter().map(|x| x.to_bits().to_string()).collect::<Vec<_>>().join(","))
}

/// Everything each parser makes of each text, as one text per input; `None` when no parser accepts it.
///
/// The texts are split over every core. HRC's parsers read the process-wide compat mode, so it is set once per
/// phase (HRC, fixed, then HRC again for the Pio parsers), before that phase's threads start, and no thread changes
/// it: each text's output is the same as one thread made (the golden file is unchanged). As one thread this test
/// was minutes of the suite's slowest tail on a busy Mac.
fn all_outputs(texts: &[String]) -> Vec<Option<String>> {
    use theta_preflop::compat::{set, Compat};
    let mut parts: Vec<(String, bool)> = vec![(String::new(), false); texts.len()];
    for mode in [Compat::Hrc, Compat::Fixed] {
        set(mode);
        on_every_core(texts, &mut parts, mode_part);
    }
    set(Compat::Hrc);
    on_every_core(texts, &mut parts, pio_part);
    parts.into_iter().map(|(o, any)| any.then_some(o)).collect()
}

/// `f(text, part)` for each text and its part, the texts in contiguous chunks, one per core.
fn on_every_core(texts: &[String], parts: &mut [(String, bool)], f: fn(&str, &mut (String, bool))) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let chunk = texts.len().div_ceil(cores).max(1);
    std::thread::scope(|scope| {
        for (ts, ps) in texts.chunks(chunk).zip(parts.chunks_mut(chunk)) {
            scope.spawn(move || ts.iter().zip(ps.iter_mut()).for_each(|(t, p)| f(t, p)));
        }
    });
}

/// HRC's two range syntaxes in the process's current compat mode.
fn mode_part(s: &str, (o, any): &mut (String, bool)) {
    use theta_preflop::range::{format_combo_range, format_range, parse_combo_range_checked, parse_range};
    match parse_range(s, theta_preflop::compat::mode()) {
        Some(r) => {
            *any = true;
            let text = format_range(&r);
            let back = parse_range(&text, theta_preflop::compat::mode()).map(|b| f32_bits(&b));
            let _ = write!(o, "hrc[{}]={}|{}|{:?};", theta_preflop::compat::name(), f32_bits(&r), text, back == Some(f32_bits(&r)));
        }
        None => o.push_str("hrc=none;"),
    }
    let _ = write!(o, "warn={:?};", theta_preflop::range_warn::warnings(s, theta_preflop::compat::mode()));
    match parse_combo_range_checked(s) {
        Ok(Some(w)) => {
            *any = true;
            let text = format_combo_range(&w, 4);
            let back = parse_combo_range_checked(&text).ok().flatten().map(|b| f64_bits(&b));
            let _ = write!(o, "combo={}|{}|{};", f64_bits(&w), hash(&text), back == Some(f64_bits(&w)));
        }
        Ok(None) => o.push_str("combo=none;"),
        Err(e) => {
            let _ = write!(o, "combo=err {e};");
        }
    }
}

/// The Pio / hiros combo syntax (postflop and multiway parse the same way; both are recorded).
fn pio_part(s: &str, (o, any): &mut (String, bool)) {
    match theta_postflop::range::Range::parse(s) {
        Ok(r) => {
            *any = true;
            let text = r.to_text();
            let back = theta_postflop::range::Range::parse(&text).map(|b| f32_bits(&b.0)).ok();
            let _ = write!(o, "pio={}|{}|{}|{};", f32_bits(&r.0), hash(&text), r.combos(), back == Some(f32_bits(&r.0)));
        }
        Err(e) => {
            let _ = write!(o, "pio=err {e};");
        }
    }
    match theta_postflop::range::Range::parse(s) {
        Ok(r) => {
            let _ = write!(o, "mw={}|{};", f32_bits(&r.0), hash(&r.to_text()));
        }
        Err(e) => {
            let _ = write!(o, "mw=err {e};");
        }
    }
}

fn escape(s: &str) -> String {
    let short: String = s.chars().take(60).collect();
    short.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
}

fn check(name: &str, got: &str) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name);
    if std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1") {
        std::fs::write(&path, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("{} not recorded (GOLDEN_UPDATE=1)", path.display()));
    if want != got {
        let diff: Vec<String> = want
            .lines()
            .zip(got.lines())
            .filter(|(a, b)| a != b)
            .take(10)
            .map(|(a, b)| format!("  want {a}\n  got  {b}"))
            .collect();
        panic!("{name} changed ({} vs {} lines):\n{}", want.lines().count(), got.lines().count(), diff.join("\n"));
    }
}

#[test]
fn range_texts_parse_and_print_as_before() {
    std::env::remove_var("THETA_COMPAT");
    // The inputs are scanned when recording and read back from the recorded list otherwise, so new files in the
    // repository do not change the test.
    let list = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/ranges_inputs.json");
    let texts: Vec<String> = if std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1") {
        let all: Vec<String> = inputs().into_iter().collect();
        let texts: Vec<String> = all.iter().zip(all_outputs(&all)).filter(|(_, o)| o.is_some()).map(|(s, _)| s.clone()).collect();
        std::fs::write(&list, serde_json::to_string_pretty(&texts).unwrap() + "\n").unwrap();
        texts
    } else {
        serde_json::from_str(&std::fs::read_to_string(&list).expect("ranges_inputs.json (GOLDEN_UPDATE=1)")).unwrap()
    };
    let mut out = String::new();
    let mut n = 0;
    for (s, o) in texts.iter().zip(all_outputs(&texts)) {
        if let Some(o) = o {
            n += 1;
            let _ = writeln!(out, "{}\t{}\t{}", hash(s), escape(s), hash(&o));
        }
    }
    assert!(n > 500, "only {n} range texts found");
    check("ranges_roundtrip.tsv", &out);
}

#[test]
fn card_texts_parse_as_before() {
    let cases = [
        "As", "as", "AS", "aS", "Ts", "ts", "tS", "2c", "2C", "1c", "Ac ", " Ac", "A", "", "AsK", "Asd", "Xx", "Ł\u{0163}",
        "\u{0141}s", "A\u{0163}", "AsKd2c", "AsKd2c7h", "AsKd2c7h9s", "AsKd2c7h9s3d", "AsKd", "As Kd 2c", "As,Kd,2c",
        "as kd 2c", "AsAs2c", "AsKd2c 7h", "ASKD2C", "AsKd2c7h9s", "aSkD2C", "KhKdKc", "Ks7h2d", "KS7H2D", "Kd7h",
    ];
    let mut out = String::new();
    for s in cases {
        let core_card = theta_preflop::cards::parse_card(s);
        let core_set = theta_preflop::cards::parse_cards(s);
        let core_board = theta_preflop::cards::Board::parse(s).map(|b| b.streets);
        let pf_card = theta_postflop::cards::parse_card(s);
        let pf_board = theta_postflop::cards::parse_board(s).map_err(String::from);
        let mw_card = theta_postflop::cards::parse_card(s);
        let mw_board = theta_postflop::cards::parse_board(s).map_err(String::from);
        let _ = writeln!(
            out,
            "{}\tcore {:?} {:?} {:?}\tpostflop {:?} {:?}\tmultiway {:?} {:?}",
            escape(s),
            core_card,
            core_set,
            core_board,
            pf_card,
            pf_board,
            mw_card,
            mw_board
        );
    }
    for c in 0..52u8 {
        let _ = writeln!(out, "{c}\t{} {}", theta_preflop::cards::card_name(c), theta_postflop::cards::card_str(c));
    }
    check("cards.tsv", &out);
}
