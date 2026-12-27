//! The solver id (src/datagen/source_id.rs): everything a label depends on is in it, by cargo's own word, and it is the same
//! whatever the machine's paths, folder order and line ends are.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use theta_api::datagen::source_id::{solver_id, theta_folder, GENERATOR, NOT_LABELS};
use theta_runtime::tempdir::TempDir;

fn theta() -> PathBuf {
    theta_folder(env!("CARGO_MANIFEST_DIR"))
}

/// The theta crates `names` need, by `cargo metadata` (tests' own dependencies left out).
fn closure(names: &[&str]) -> BTreeSet<String> {
    let out = std::process::Command::new(env!("CARGO")).args(["metadata", "--format-version", "1", "--no-deps", "--offline"]).current_dir(theta()).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stderr)));
    let mut todo: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    let mut done = BTreeSet::new();
    while let Some(n) = todo.pop() {
        if !done.insert(n.clone()) {
            continue;
        }
        let p = v["packages"].as_array().unwrap().iter().find(|p| p["name"] == n.as_str()).unwrap_or_else(|| panic!("no crate {n}"));
        todo.extend(p["dependencies"].as_array().unwrap().iter().filter(|d| d["kind"] != "dev" && d["path"].is_string()).map(|d| d["name"].as_str().unwrap().to_string()));
    }
    done
}

fn sources(dir: &Path, at: &str, out: &mut Vec<String>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = format!("{at}/{}", e.file_name().to_str().unwrap());
        if e.path().is_dir() { sources(&e.path(), &name, out) } else if !name.contains("/.") { out.push(name) }
    }
}

#[test]
fn every_crate_a_solve_uses_is_in_the_id() {
    let files: BTreeSet<String> = solver_id(&theta(), &[]).unwrap().1.into_iter().collect();
    let crates = closure(&["theta-cards", "theta-payout", "theta-preflop", "theta-postflop", "theta-runtime", "theta-study"]);
    assert!(crates.len() > 6, "{crates:?}");
    let mut missing = Vec::new();
    for c in &crates {
        let mut all = vec![format!("crates/{c}/Cargo.toml")];
        sources(&theta().join(format!("crates/{c}/src")), &format!("crates/{c}/src"), &mut all);
        all.extend(Some(format!("crates/{c}/build.rs")).filter(|b| theta().join(b).exists()));
        missing.extend(all.into_iter().filter(|f| !files.contains(f)));
    }
    assert!(missing.is_empty(), "a label depends on these, the solver id does not: {missing:?}");
    for f in ["Cargo.toml", "Cargo.lock", "crates/theta-preflop/data/2wh.tdat", "datagen/ladders/ladders.json", "crates/theta-postflop/src/gpu_df.metal"] {
        assert!(files.contains(f), "{f}");
    }
    assert!(NOT_LABELS.iter().all(|n| !files.contains(n.0)));
    // What only stores and checks records, and the list the id is looked up in, change no label.
    for f in ["crates/theta-api/src/datagen/record.rs", "crates/theta-api/src/datagen/worker.rs", "datagen/label_versions.json"] {
        assert!(!files.contains(f), "{f}");
    }
}

/// The generator's files use no module of theta-api that is not among them.
#[test]
fn every_module_the_generator_uses_is_in_the_id() {
    // Modules that a listed file names and no label comes from, each with why.
    let harmless = ["record", "facts", "labels", "cli", "worker", "export", "features"]; // named in comments and in links of the documentation
    let api = theta().join("crates/theta-api/src");
    let files: BTreeSet<String> = solver_id(&theta(), &[]).unwrap().1.into_iter().collect();
    for f in GENERATOR.iter().filter(|f| f.ends_with(".rs") && f.contains("/src/")) {
        let text = std::fs::read_to_string(theta().join(f)).unwrap();
        let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        for (word, dir) in [("super::", api.join("datagen")), ("crate::", api.clone())] {
            for m in code.split(word).skip(1).map(|t| t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).next().unwrap()) {
                let at = dir.join(format!("{m}.rs"));
                let name = format!("crates/theta-api/{}", at.strip_prefix(theta().join("crates/theta-api")).unwrap().to_str().unwrap().replace('\\', "/"));
                assert!(!at.exists() || files.contains(&name) || harmless.contains(&m), "{f} uses {word}{m}, which is not in the solver id");
            }
        }
    }
}

/// A small theta folder: the generator's files and one crate.
fn small(root: &Path, cr: bool, order: bool) {
    let end = if cr { "\r\n" } else { "\n" };
    let mut files: Vec<(String, String)> = GENERATOR.iter().filter(|f| f.ends_with(".rs")).map(|f| (f.to_string(), format!("use theta_one::x;{end}// a file{end}"))).collect();
    files.extend([
        ("crates/theta-api/src/postflop/multiway.rs".into(), format!("fn a() {{}}{end}")),
        ("crates/theta-one/src/lib.rs".into(), format!("const D: &str = include_str!(\"../data/d.txt\");{end}")),
        ("crates/theta-one/data/d.txt".into(), format!("1{end}2{end}")),
        ("crates/theta-one/Cargo.toml".into(), format!("[dependencies]{end}theta-two = {{ path = \"../theta-two\" }}{end}[dev-dependencies]{end}theta-three = {{ path = \"../theta-three\" }}{end}")),
        ("crates/theta-two/src/lib.rs".into(), format!("pub fn two() {{}}{end}")),
        ("crates/theta-two/Cargo.toml".into(), format!("[dependencies]{end}")),
        ("crates/theta-three/src/lib.rs".into(), String::new()),
        ("crates/theta-three/Cargo.toml".into(), String::new()),
        ("crates/theta-api/Cargo.toml".into(), format!("[features]{end}")),
        ("Cargo.toml".into(), format!("[workspace]{end}")),
        ("Cargo.lock".into(), format!("version = 4{end}")),
    ]);
    if order {
        files.reverse();
    }
    for (f, text) in files {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

#[test]
fn the_id_is_the_contents_alone() {
    let (a, b) = (TempDir::new("solver-id"), TempDir::new("solver-id-of-another-machine"));
    small(a.path(), false, false);
    small(&b.path().join("deeper/theta"), true, true);
    let id = |root: &Path, f: &[&str]| solver_id(root, &f.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
    let first = id(a.path(), &[]);
    assert_eq!(first, id(&b.path().join("deeper/theta"), &[]), "another folder, another order of making, Windows line ends");
    assert!(first.1.contains(&"crates/theta-two/src/lib.rs".to_string()) && !first.1.iter().any(|f| f.contains("theta-three")), "{:?}", first.1);
    assert_eq!(id(a.path(), &["gpu", "all"]).0, id(a.path(), &["all", "gpu"]).0);
    assert_ne!(id(a.path(), &["gpu"]).0, first.0);
    // Any change of any file changes it: a comment, an embedded file, a dependency's dependency, a new file.
    for f in ["crates/theta-api/src/datagen/solve.rs", "crates/theta-one/data/d.txt", "crates/theta-two/src/lib.rs", "Cargo.lock", "crates/theta-two/src/new.rs"] {
        let p = a.path().join(f);
        let old = std::fs::read(&p).ok();
        std::fs::write(&p, [old.clone().unwrap_or_default(), b"// more\n".to_vec()].concat()).unwrap();
        assert_ne!(id(a.path(), &[]).0, first.0, "{f}");
        match old {
            Some(o) => std::fs::write(&p, o).unwrap(),
            None => std::fs::remove_file(&p).unwrap(),
        }
        assert_eq!(id(a.path(), &[]).0, first.0);
    }
    // A file only a dependency of the tests has changes nothing.
    std::fs::write(a.path().join("crates/theta-three/src/lib.rs"), "x").unwrap();
    assert_eq!(id(a.path(), &[]).0, first.0);
}
