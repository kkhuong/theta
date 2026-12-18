//! Golden UPI output: fixed command scripts (`tests/golden/*.upi`) under every algorithm, with
//! the replies compared byte for byte to the recorded `tests/golden/<script>_<alg>.out`.
//!
//! Recorded on the engine before the arena layout (stream W31, 2026-12-15); any change of
//! storage or of the Pio compatibility layer must leave them identical. Record again (only for
//! an intended output change) with `THETA_GOLDEN_RECORD=1 cargo test --release -p theta-pio
//! --test golden`.

use std::path::{Path, PathBuf};

use theta_pio::{Outcome, Session};

const ALGORITHMS: [&str; 5] = ["auto", "v4_small", "v4_large", "pio_cfr", "original_pio"];

fn run(script: &str, alg: &str, tmp: &Path) -> String {
    let tmp_s = tmp.display().to_string();
    let mut s = Session::new();
    // `show_regrets` under pio_cfr appends output.txt: in the case's temporary folder, not the crate's.
    s.set_output_dir(tmp);
    let mut out = String::new();
    for line in script.lines() {
        let line = line.replace("{ALG}", alg).replace("{TMP}", &tmp_s);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        out.push_str("> ");
        out.push_str(&line.replace(&tmp_s, "{TMP}"));
        out.push('\n');
        match s.execute(&line) {
            Outcome::Reply(t) => {
                for l in t.replace(&tmp_s, "{TMP}").split_inclusive('\n') {
                    // The process's own memory (resident / peak RSS) is not the tree's.
                    out.push_str(if l.starts_with("process memory:") { "process memory: (not compared)\n" } else { l });
                }
            }
            Outcome::Silent => {}
            Outcome::Exit => break,
        }
    }
    out
}

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn check(name: &str) {
    let script = std::fs::read_to_string(dir().join(format!("{name}.upi"))).unwrap();
    let record = std::env::var_os("THETA_GOLDEN_RECORD").is_some();
    let mut bad = vec![];
    for alg in ALGORITHMS {
        let tmp = theta_runtime::tempdir::TempDir::new(&format!("golden-{name}-{alg}"));
        let got = run(&script, alg, &tmp);
        let path = dir().join(format!("{name}_{alg}.out"));
        if record {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_default();
        if got != want {
            let first = got.lines().zip(want.lines()).position(|(a, b)| a != b);
            bad.push(format!(
                "{name} {alg}: differs at line {first:?} (got {} lines, want {})",
                got.lines().count(),
                want.lines().count()
            ));
            let _ = std::fs::write(std::env::temp_dir().join(format!("theta_golden_{name}_{alg}.got")), &got);
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn golden_river() {
    check("river");
}

#[test]
fn golden_turn() {
    check("turn");
}
