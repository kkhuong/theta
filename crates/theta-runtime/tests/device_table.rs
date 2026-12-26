//! The CPU / GPU tables of README.md and docs/DEVICES.md are written from docs/devices.json and `theta_runtime::tuning_plan`, and
//! every device class `auto` can meet has its rows there (the owner 2026-12-25), so a feature that starts, stops or changes device
//! without its row fails here. `THETA_UPDATE_DEVICES=1 cargo test -p theta-runtime --test device_table` writes the tables.

use serde_json::Value;
use std::path::{Path, PathBuf};
use theta_runtime::device::Class;
use theta_runtime::tuning_plan::{self, every_class, measured_by, refused};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

fn rows(doc: &Value, table: &str) -> Vec<Value> {
    doc[table].as_array().unwrap_or_else(|| panic!("no {table}")).clone()
}

/// `path/players/street` of a row's `classes` (`*`: any table size).
fn is_of(place: &str, c: &Class) -> bool {
    let p: Vec<&str> = place.split('/').collect();
    p.len() == 3 && p[0] == c.path && (p[1] == "*" || p[1] == c.players.to_string()) && p[2] == c.street
}

/// What of `c` is a feature of its own: each needs a row of the features' table (`fields`).
fn fields(c: &Class) -> Vec<String> {
    let usual = if c.path == "solve" && c.players > 2 { "16bit" } else { "f32" };
    let mut out = Vec::new();
    if c.payoff != "chipev" {
        out.push(format!("payoff={}", c.payoff));
    }
    if c.bunching != "none" {
        out.push(format!("bunching={}", c.bunching));
    }
    if c.storage != usual {
        out.push(format!("storage={}", c.storage));
    }
    out.extend(c.extras.iter().map(|e| format!("extra={}", if e.starts_with("target=") { "target=" } else { e })));
    out
}

fn state(code: &str, why: &str) -> String {
    match code {
        "runs" => "yes".into(),
        "untimed" => "yes, not measured".into(),
        "unbuilt" => "**not built yet**".into(),
        "no" => format!("**on purpose not**: {why}"),
        "na" => "–".into(),
        other => panic!("state {other:?}: runs, untimed, unbuilt, no or na"),
    }
}

/// The solve a row of the first table is about: none of the features of the second (preflop has its default bunching, FGS its payoff).
fn plain(c: &Class) -> bool {
    fields(c).iter().all(|f| match f.as_str() {
        "payoff=icm" => c.path == "preflop.fgs",
        "bunching=folded" => true,
        f => f != "extra=locked" && !f.starts_with("bunching=") && !f.starts_with("storage="),
    })
}

/// What `auto` does with the kinds of solve a row is about.
fn auto(row: &Value) -> String {
    let places = text(row, "classes");
    if places.is_empty() {
        return text(row, "auto");
    }
    let all: Vec<Class> = every_class().into_iter().filter(|c| places.split(' ').any(|p| is_of(p, c)) && plain(c)).collect();
    let said = match all.iter().filter_map(measured_by).min() {
        Some(l) => format!("the one `{}` timed faster", l.command()),
        None => "the CPU".into(),
    };
    match row["auto_note"].as_str() {
        Some(n) => format!("{said}; {n}"),
        None => said,
    }
}

fn line(cells: &[String]) -> String {
    format!("| {} |\n", cells.join(" | "))
}

fn header(names: &[&str]) -> String {
    line(&names.iter().map(|n| n.to_string()).collect::<Vec<_>>()) + &format!("|{}\n", "---|".repeat(names.len()))
}

fn readme(doc: &Value) -> String {
    let mut out = String::from("**What you solve** (the CPU runs every row)\n\n");
    out += &header(&["", "Street", "Mac GPU (Metal)", "NVIDIA (CUDA)", "Other GPUs (Vulkan)", "Faster", "`auto` takes"]);
    for r in rows(doc, "solve") {
        let why = text(&r, "why");
        out += &line(&[text(&r, "what"), text(&r, "street"), state(&text(&r, "metal"), &why), state(&text(&r, "cuda"), &why), state(&text(&r, "vulkan"), &why), text(&r, "faster"), auto(&r)]);
    }
    out += "\n**Features** (does a GPU run it; the CPU runs all of them; –: does not apply)\n\n";
    out += &header(&["", "Street", "2-way", "3-way", "4-way", "Preflop", "Cost or gain against the same solve without it", "Changes which device is faster"]);
    for r in rows(doc, "features") {
        let why = text(&r, "why");
        let cell = |k: &str| state(&text(&r, k), &why);
        let dash = |k: &str| if text(&r, k).is_empty() { "–".to_string() } else { text(&r, k) };
        out += &line(&[text(&r, "what"), text(&r, "street"), cell("two"), cell("three"), cell("four"), cell("preflop"), dash("cost"), dash("changes")]);
    }
    out
}

/// What `auto` goes by for a class.
fn goes_by(c: &Class) -> String {
    match (measured_by(c), refused(c)) {
        (Some(l), _) => format!("timed by `{}`", l.command()),
        (_, Some(why)) => format!("the CPU: {why}"),
        _ => format!("not timed: {}", tuning_plan::not_tuned(c).unwrap_or("?")),
    }
}

/// Every combination, one line where the sizes (and table sizes) of it go by different things.
fn grid(doc: &Value) -> String {
    let mut lines: Vec<(Class, Vec<(String, Vec<String>)>)> = Vec::new();
    let preflop = |c: &Class| c.street == "preflop";
    for c in every_class() {
        let same = |x: &Class| x.path == c.path && (preflop(&c) || x.players == c.players) && x.street == c.street && x.payoff == c.payoff && x.bunching == c.bunching && x.storage == c.storage && x.extras == c.extras;
        let at = lines.iter().position(|(x, _)| same(x)).unwrap_or_else(|| {
            lines.push((c.clone(), Vec::new()));
            lines.len() - 1
        });
        let which = if preflop(&c) { format!("{} players", c.players) } else { c.size.clone() };
        let how = goes_by(&c);
        let list = &mut lines[at].1;
        match list.iter_mut().find(|(h, _)| *h == how) {
            Some((_, w)) if !w.contains(&which) => w.push(which),
            Some(_) => {}
            None => list.push((how, vec![which])),
        }
    }
    let mut out = header(&["Solve", "Street", "Payoffs", "Bunching", "Storage", "And", "`auto` goes by"]);
    for (c, list) in lines {
        let what = match c.path.as_str() {
            "solve" => format!("{}-way", c.players),
            p => p.to_string(),
        };
        let by = if list.len() == 1 { list[0].0.clone() } else { list.iter().map(|(h, w)| format!("{}: {h}", w.join(", "))).collect::<Vec<_>>().join("; ") };
        out += &line(&[what, c.street.clone(), if c.payoff == "icm" { "ICM, bounties, FGS".into() } else { "chip EV".into() }, c.bunching.clone(), c.storage.clone(), c.extras.join(", ").replace("locked", "nodelocks"), by]);
    }
    out.push('\n');
    for r in rows(doc, "features").iter().filter(|r| r["note"].is_string()) {
        out += &format!("- **{}** ({}): {}\n", text(r, "what"), text(r, "street"), text(r, "note"));
    }
    out += "\nFeatures without a class of their own: `auto` goes by another's.\n\n";
    let mut said: Vec<(String, String)> = Vec::new();
    for r in rows(doc, "features").iter().filter(|r| r["shares"].is_string()) {
        let line = (text(r, "what"), text(r, "shares"));
        if !said.contains(&line) {
            out += &format!("- **{}**: {}\n", line.0, line.1);
            said.push(line);
        }
    }
    out
}

/// `file` with what stands between its marks replaced by `new`; without `THETA_UPDATE_DEVICES` only compared.
fn hold(file: &str, mark: &str, new: &str) {
    let path = root().join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{file}: {e}")).replace("\r\n", "\n");
    let (begin, end) = (format!("<!-- {mark}: written by crates/theta-runtime/tests/device_table.rs from docs/devices.json -->\n"), format!("<!-- end of {mark} -->"));
    let from = text.find(&begin).unwrap_or_else(|| panic!("{file}: no {begin}")) + begin.len();
    let to = from + text[from..].find(&end).unwrap_or_else(|| panic!("{file}: no {end}"));
    if std::env::var_os("THETA_UPDATE_DEVICES").is_some() {
        std::fs::write(&path, format!("{}{new}{}", &text[..from], &text[to..])).unwrap();
        return;
    }
    let first = text[from..to].lines().zip(new.lines()).find(|(a, b)| a != b);
    assert!(text[from..to] == *new, "{file}: the table is not what docs/devices.json and tuning_plan say; THETA_UPDATE_DEVICES=1 cargo test -p theta-runtime --test device_table writes it. First difference: {first:#?}");
}

fn document() -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("docs/devices.json")).unwrap()).unwrap()
}

#[test]
fn the_tables_are_what_the_list_says() {
    let doc = document();
    hold("README.md", "device tables", &readme(&doc));
    hold("docs/DEVICES.md", "device grid", &grid(&doc));
}

/// Every class has the row of what is solved on its street, and a row for each feature in it; no row names a place or a feature that
/// does not exist.
#[test]
fn every_class_has_its_rows() {
    let doc = document();
    let (solve, features) = (rows(&doc, "solve"), rows(&doc, "features"));
    let places: Vec<String> = solve.iter().flat_map(|r| text(r, "classes").split_whitespace().map(str::to_string).collect::<Vec<_>>()).collect();
    let listed: Vec<String> = features.iter().flat_map(|r| r["fields"].as_array().cloned().unwrap_or_default()).filter_map(|f| f.as_str().map(str::to_string)).collect();
    let all = every_class();
    for c in &all {
        assert!(places.iter().any(|p| is_of(p, c)), "{}: no row of what is solved (docs/devices.json, `solve`)", c.key());
        for f in fields(c) {
            assert!(listed.contains(&f), "{}: no row for {f} (docs/devices.json, `features`)", c.key());
        }
    }
    for p in &places {
        assert!(all.iter().any(|c| is_of(p, c)), "{p}: no such class");
    }
    let real: Vec<String> = all.iter().flat_map(fields).collect();
    for f in listed.iter().filter(|f| *f != "storage=f32") {
        assert!(real.contains(f), "{f}: no class has it");
    }
}

/// Nothing without a source: a number, or "runs" (timed), names the results it is from, which exist; a row without one says that it
/// was not measured.
#[test]
fn every_number_has_its_source() {
    let doc = document();
    for r in rows(&doc, "solve").into_iter().chain(rows(&doc, "features")) {
        let what = format!("{} ({})", text(&r, "what"), text(&r, "street"));
        let sources = r["sources"].as_array().cloned().unwrap_or_default();
        for s in &sources {
            assert!(root().join(s.as_str().unwrap()).is_file(), "{what}: no {s}");
        }
        let states: Vec<String> = ["metal", "cuda", "vulkan", "two", "three", "four", "preflop"].iter().map(|k| text(&r, k)).collect();
        let timed = states.iter().any(|s| s == "runs");
        let number = ["faster", "cost", "changes"].iter().any(|k| text(&r, k).contains("x ") || text(&r, k).contains('%'));
        assert!(!sources.is_empty() || !(timed || number), "{what}: timed or a number, and no source");
        // What a GPU runs is measured in some class: its own, or one it shares, with the reason.
        let on_a_gpu = states.iter().any(|s| s == "runs" || s == "untimed");
        let class = !text(&r, "classes").is_empty() || r["fields"].as_array().is_some_and(|f| !f.is_empty()) || text(&r, "shares").len() > 10;
        assert!(!on_a_gpu || class, "{what}: a GPU runs it and it names no class (`fields`) nor why it shares one (`shares`)");
        assert!(!states.iter().any(|s| s == "no") || !text(&r, "why").is_empty(), "{what}: on purpose not, and no reason");
    }
}
