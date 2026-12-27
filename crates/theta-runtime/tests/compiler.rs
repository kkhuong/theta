//! The compiler theta is built with (`rust-toolchain.toml`): it makes the right program of a case that rustc 1.97.0 got wrong (15 of 17 tests of the blinds
//! failed in an incremental build, 2026-12-27), in every setting theta or a developer builds with; and the workflows and scripts name the same version.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn the_compiler_makes_the_right_program_in_every_setting() {
    let dir = theta_runtime::tempdir::TempDir::new("compiler-case");
    let rustc = std::env::var_os("RUSTC").unwrap_or("rustc".into());
    // (A machine that only runs tests built elsewhere has none.)
    let Ok(version) = Command::new(&rustc).arg("-V").current_dir(root()).output() else {
        eprintln!("skipped: no rustc here");
        return;
    };
    let version = String::from_utf8_lossy(&version.stdout).trim().to_string();
    let incremental = format!("-Cincremental={}", dir.path().join("incremental").display());
    let settings: [&[&str]; 9] = [
        &["-Copt-level=0"], &["-Copt-level=1"], &["-Copt-level=2"], &["-Copt-level=s"], &["-Copt-level=z"],
        // The release build, the tests' (fast-test), and an incremental one.
        &["-Copt-level=3", "-Ccodegen-units=1", "-Clto=fat"], &["-Copt-level=3", "-Ccodegen-units=1"], &["-Copt-level=3", "-Ccodegen-units=16"], &["-Copt-level=3", "-Ccodegen-units=64", &incremental],
    ];
    let program = dir.path().join(format!("case{}", std::env::consts::EXE_SUFFIX));
    let case = root().join("crates/theta-runtime/tests/data/compiler_case.rs");
    let mut wrong = vec![];
    for with in settings {
        let built = Command::new(&rustc).args(["--edition", "2021", "-o"]).arg(&program).arg(&case).args(with).current_dir(root()).output().unwrap();
        assert!(built.status.success(), "{version} {with:?}: {}", String::from_utf8_lossy(&built.stderr));
        let said = Command::new(&program).output().unwrap();
        let said = String::from_utf8_lossy(&said.stdout).trim().to_string();
        if said != "0 5 0" {
            wrong.push(format!("{with:?}: {said}"));
        }
    }
    assert!(wrong.is_empty(), "{version} builds wrong code (right: 0 5 0): do not build theta with it. {}", wrong.join("; "));
}

#[test]
fn every_build_names_the_same_compiler() {
    let read = |p: &Path| std::fs::read_to_string(p).unwrap();
    let named = read(&root().join("rust-toolchain.toml"));
    let version = named.lines().find_map(|l| l.strip_prefix("channel = \"")?.strip_suffix('"')).expect("channel = \"..\"");
    let mut found = 0;
    for (folder, mark) in [(".github/workflows", "dtolnay/rust-toolchain@"), ("scripts", "--default-toolchain "), ("scripts/gpu-cloud", "--default-toolchain "), ("scripts", "THETA_DOCKER_IMAGE:-rust:")] {
        for file in std::fs::read_dir(root().join(folder)).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()) {
            let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
            for rest in text.split(mark).skip(1) {
                let other = rest.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')).next().unwrap();
                assert!(other == version || other == "nightly", "{}: {mark}{other}, and rust-toolchain.toml names {version}", file.display());
                found += 1;
            }
        }
    }
    assert!(found > 20, "{found}: the marks are not the files' any more");
}
