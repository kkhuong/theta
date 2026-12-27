//! File-format goldens (docs/REFACTOR_2026-12.md, phase 0): what theta writes and reads in Pio's
//! `.cfr`, HRC's `.hrcz`, player-model files (profile versions 1 and 2) and HRC's library files is
//! pinned, so the refactor's phases cannot change a format by accident.
//!
//! - Writers: the bytes of each file written from a fixed solve are hashed and compared with
//!   `tests/golden/formats.json` (the `.theta.json` sidecar, model and library files are JSON and
//!   compared as normalised text, without their timestamps).
//! - Readers: files written by today's build are kept in `tests/golden/files/` (`river.cfr`,
//!   `hand.hrcz`, `model_v1.json`, `model_v2.json`, `ranges.json`, `structures.json`) next to HRC's
//!   own saves in `fixtures/`; what the reader makes of each is pinned, and reading then writing
//!   again gives the same bytes where the format allows it.
//! - `.theta` is theta's own format and may change freely before the first public release
//!   (the owner, 2026-12-15): it is only checked to round-trip with the current build (same numbers to
//!   the bit), never pinned.
//!
//! Run:    cargo test --release -p theta-api --test golden_formats
//! Record: GOLDEN_UPDATE=1 cargo test --release -p theta-api --test golden_formats (re-records
//!         formats.json and the files in tests/golden/files/; only for a deliberate format change,
//!         with the owner's OK).

use theta_runtime::tempdir::TempDir;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn files() -> PathBuf {
    root().join("tests/golden/files")
}

fn fixture(name: &str) -> String {
    theta_runtime::tempdir::canonical(&root().join("../../fixtures").join(name)).unwrap().display().to_string()
}

mod cfr_inside;

fn call(op: &str, args: Value) -> Value {
    cfr_inside::call(op, &args).unwrap_or_else(|e| panic!("{op}: {e}")).json
}

/// "same", or where two files first differ (without dumping them).
fn same_bytes(a: &Path, b: &Path) -> String {
    let (x, y) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    match x.iter().zip(&y).position(|(u, v)| u != v) {
        None if x.len() == y.len() => "same".into(),
        None => format!("lengths {} and {}", x.len(), y.len()),
        Some(i) => format!("differ from byte {i} (lengths {} and {})", x.len(), y.len()),
    }
}

/// The first place two values differ (a JSON pointer and both sides).
fn first_diff(a: &Value, b: &Value, p: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x
            .keys()
            .chain(y.keys())
            .find_map(|k| match (x.get(k), y.get(k)) {
                (Some(u), Some(v)) => first_diff(u, v, &format!("{p}/{k}")),
                (u, v) => Some(format!("{p}/{k}: {u:?} vs {v:?}")),
            }),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (u, v))| first_diff(u, v, &format!("{p}/{i}")))
        }
        _ => (a != b).then(|| format!("{p}: {} vs {}", a.to_string().chars().take(200).collect::<String>(), b.to_string().chars().take(200).collect::<String>())),
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(12).map(|b| format!("{b:02x}")).collect()
}

/// Numbers to 9 significant digits, timestamps and paths out: a stable text of a JSON value.
fn stable(v: &Value, tmp: &str) -> Value {
    match v {
        Value::Number(n) if n.is_f64() => {
            let x = n.as_f64().unwrap();
            if x == 0.0 || !x.is_finite() {
                v.clone()
            } else {
                json!(format!("{x:.8e}").parse::<f64>().unwrap())
            }
        }
        Value::String(s) => json!(s.replace(tmp, "{TMP}").replace(&root().join("tests/golden/files").display().to_string(), "{FILES}")),
        Value::Array(a) => Value::Array(a.iter().map(|x| stable(x, tmp)).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .map(|(k, x)| {
                    let masked = ["created", "updated", "seconds", "elapsed_ms", "check_times", "iterate_ms", "ms", "path", "file"].contains(&k.as_str())
                        || k.ends_with("_ms")
                        || k.ends_with("_seconds");
                    (k.clone(), if masked { json!("<masked>") } else { stable(x, tmp) })
                })
                .collect(),
        ),
        _ => v.clone(),
    }
}

fn digest(v: &Value, tmp: &str) -> String {
    sha(serde_json::to_string(&stable(v, tmp)).unwrap().as_bytes())
}

struct Pins {
    update: bool,
    want: BTreeMap<String, String>,
    got: BTreeMap<String, String>,
    bad: Vec<String>,
}

impl Pins {
    fn pin(&mut self, key: &str, value: String) {
        if !self.update {
            match self.want.get(key) {
                Some(w) if *w == value => {}
                Some(w) => self.bad.push(format!("{key}: got {value}, want {w}")),
                None => self.bad.push(format!("{key}: not recorded (GOLDEN_UPDATE=1)")),
            }
        }
        self.got.insert(key.to_string(), value);
    }

    /// A file kept in tests/golden/files: copied there when recording, read from there otherwise.
    fn keep(&self, written: &Path, name: &str) -> PathBuf {
        let kept = files().join(name);
        if self.update {
            std::fs::create_dir_all(files()).unwrap();
            std::fs::copy(written, &kept).unwrap();
        }
        kept
    }
}

fn river(handle: &str) -> Value {
    json!({"board": "Ks9d5c2h2d", "pot": 20, "ante": 0, "stack": 40, "handle": handle,
           "oop_range": "AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s", "ip_range": "AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s",
           "bets": {"river": {"bet": "50,100", "raise": "100"}}, "accuracy": 0.2, "max_iterations": 400})
}

fn nodes_of(handle: &str) -> Value {
    json!(["", "check", "bet 50", "check, bet 100"]
        .iter()
        .map(|l| {
            let mut n = call("postflop_node", json!({"handle": handle, "line": l, "hands": true}));
            n.as_object_mut().unwrap().remove("handle");
            n
        })
        .collect::<Vec<_>>())
}

#[test]
fn file_formats() {
    std::env::set_var("THETA_THREADS", "4");
    std::env::set_var("THETA_CACHE", "off");
    std::env::set_var("THETA_TUNE", "off");
    std::env::set_var("THETA_MEMORY_MB", "4096");
    // theta's own behaviour, as users get it: `cargo test` sets THETA_COMPAT=hrc (.cargo/config.toml).
    for k in ["THETA_COMPAT", "THETA_FGS", "THETA_ICM", "THETA_ENDS", "RAYON_NUM_THREADS"] {
        std::env::remove_var(k);
    }
    let guard = TempDir::new("golden-formats");
    let tmp_dir = theta_runtime::tempdir::canonical(&guard).unwrap();
    let tmp = tmp_dir.display().to_string();
    let t = |name: &str| tmp_dir.join(name).display().to_string();
    let pins_path = root().join("tests/golden/formats.json");
    let update = std::env::var_os("GOLDEN_UPDATE").is_some_and(|v| v == "1");
    let want: BTreeMap<String, String> =
        std::fs::read_to_string(&pins_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let mut p = Pins { update, want, got: BTreeMap::new(), bad: vec![] };

    // ---- Pio .cfr: written from a fixed solve; read back; a kept file read and written again.
    call("postflop_solve", river("fmt-river"));
    let solved = nodes_of("fmt-river");
    let cfr = t("river.cfr");
    call("postflop_save", json!({"handle": "fmt-river", "save": cfr}));
    p.pin("cfr.write.bytes", sha(&std::fs::read(&cfr).unwrap()));
    let mut sidecar: Value = serde_json::from_str(&std::fs::read_to_string(format!("{cfr}.theta.json")).unwrap()).unwrap();
    // How the averages were weighted: written in every settings file since 2026-12-25 (before, only where it was not t^2). It is all that
    // changed: without it the file is the one pinned before.
    let note = sidecar.as_object_mut().unwrap().remove("averaging");
    p.pin("cfr.write.sidecar.averaging", note.unwrap_or_default().to_string());
    // The digest of the tree's sizes, since 2026-12-26: likewise.
    p.pin("cfr.write.sidecar.tree", sidecar.as_object_mut().unwrap().remove("tree").unwrap_or_default().to_string());
    p.pin("cfr.write.sidecar", digest(&sidecar, &tmp));
    let kept = p.keep(Path::new(&cfr), "river.cfr");
    if update {
        std::fs::copy(format!("{cfr}.theta.json"), files().join("river.cfr.theta.json")).unwrap();
    }
    let loaded = call("postflop_load", json!({"file": kept.display().to_string(), "handle": "fmt-cfr"}));
    p.pin("cfr.read.load", digest(&loaded, &tmp));
    p.pin("cfr.read.nodes", digest(&nodes_of("fmt-cfr"), &tmp));
    let again = t("again.cfr");
    call("postflop_save", json!({"handle": "fmt-cfr", "save": again}));
    p.pin("cfr.read_write.bytes", sha(&std::fs::read(&again).unwrap()));
    p.pin("cfr.read_write.same_as_kept", same_bytes(Path::new(&again), &kept));

    // ---- theta's .theta (postflop): round trip with this build only, every number to the bit.
    let th = t("river.theta");
    call("postflop_save", json!({"handle": "fmt-river", "save": th}));
    call("postflop_load", json!({"file": th, "handle": "fmt-theta"}));
    let back = nodes_of("fmt-theta");
    if let Some(d) = first_diff(&back, &solved, "") {
        panic!(".theta round trip (postflop) is not exact: {d}");
    }
    call("postflop_close", json!({"handle": "all"}));

    // ---- HRC .hrcz: written by nash (Monte Carlo, one thread, fixed seed); HRC's own saves read;
    // .hrcz -> .theta -> .hrcz the same bytes.
    let hand = json!({"stacks": [2000, 2000], "big_blind": 100, "small_blind": 50, "ante": 0, "engine": "monte_carlo", "threads": 1,
                      "iterations": 2000, "seed": 7,
                      "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0, 0, 0], "allow_sb_complete": true}});
    let hrcz = t("hand.hrcz");
    let mut args = hand.clone();
    args["save"] = json!(hrcz);
    call("nash", args);
    p.pin("hrcz.write.bytes", sha(&std::fs::read(&hrcz).unwrap()));
    let kept = p.keep(Path::new(&hrcz), "hand.hrcz");
    // A .hrcz theta wrote goes through .theta and back byte for byte.
    let (th, back) = (t("hand_kept.theta"), t("hand_back.hrcz"));
    call("convert", json!({"input": kept.display().to_string(), "output": th}));
    call("convert", json!({"input": th, "output": back}));
    assert_eq!(same_bytes(Path::new(&back), &kept), "same", "theta's .hrcz -> .theta -> .hrcz");
    let read = call("load", json!({"path": kept.display().to_string()}));
    p.pin("hrcz.read.theta_written", digest(&read, &tmp));
    for name in ["mc_hu_simple_tree.hrcz", "subtree_hu_river.hrcz", "selfplay_3way_pko.hrcz", "selfplay_hu_raked_postflop.hrcz"] {
        let r = call("load", json!({"path": fixture(name)}));
        p.pin(&format!("hrcz.read.hrc.{name}"), digest(&r, &tmp));
        // Through theta's own format and back: what theta writes for HRC's file (HRC's own zip
        // settings are not theta's, so the bytes are pinned, not required equal), then read again.
        let (th, back) = (t(&format!("{name}.theta")), t(&format!("back_{name}")));
        call("convert", json!({"input": fixture(name), "output": th}));
        call("convert", json!({"input": th, "output": back}));
        p.pin(&format!("hrcz.via_theta.{name}"), sha(&std::fs::read(&back).unwrap()));
        let again = call("load", json!({"path": back}));
        assert_eq!(again["nodes"], r["nodes"], "{name}: .hrcz -> .theta -> .hrcz shows the same hand");
        let via_theta = call("load", json!({"path": th}));
        assert_eq!(via_theta["nodes"], r["nodes"], "{name}: load from .theta shows the same hand");
    }
    // A viewer save (.hrcv) written by HRC.
    p.pin("hrcv.read.hrc", digest(&call("load", json!({"path": fixture("mc_hu_postflop_viewer.hrcv")})), &tmp));
    // load and save again (no sampling): the same file.
    let resaved = t("resaved.hrcz");
    call("load", json!({"path": kept.display().to_string(), "save": resaved}));
    p.pin("hrcz.read_write.bytes", sha(&std::fs::read(&resaved).unwrap()));

    // ---- Player models: version 1 (no version field, W27) and version 2 (raise corrections).
    let models = tmp_dir.join("models");
    std::fs::create_dir_all(&models).unwrap();
    let v1_src = root().join("../../results/models_2026-12-15/e5_vault_population.json");
    let v1_profile: Value = serde_json::from_str::<Value>(&std::fs::read_to_string(&v1_src).unwrap()).unwrap()["profile"].clone();
    if update {
        std::fs::write(files().join("model_v1.json"), serde_json::to_string_pretty(&v1_profile).unwrap() + "\n").unwrap();
    }
    std::fs::copy(files().join("model_v1.json"), models.join("old v1.json")).unwrap();
    let dir = models.display().to_string();
    let g1 = call("model_get", json!({"name": "old v1", "dir": dir}));
    p.pin("model.v1.read", digest(&g1, &tmp));
    let n = |x: f64| json!({"value": x, "evidence": "measured", "n": 30});
    let v2 = json!({"version": 2, "description": "format golden",
                    "preflop": {"BB": {"vs_open": {"fold": n(0.6), "call": n(0.4)}}},
                    "postflop": {"flop": {"cbet": n(0.7), "fold_to_bet": 0.4}},
                    "corrections": {"BB": {"vs_open": {"base": {"fold": n(0.6), "call": n(0.4)},
                                                       "cells": [{"raiser": "BTN", "fold": n(0.5), "call": n(0.5)}]}}}});
    call("model_save", json!({"name": "new v2", "profile": v2, "dir": dir}));
    let written: Value = serde_json::from_str(&std::fs::read_to_string(models.join("new v2.json")).unwrap()).unwrap();
    p.pin("model.v2.write", digest(&written, &tmp));
    let kept = p.keep(&models.join("new v2.json"), "model_v2.json");
    std::fs::copy(&kept, models.join("kept v2.json")).unwrap();
    p.pin("model.v2.read", digest(&call("model_get", json!({"name": "kept v2", "dir": dir})), &tmp));
    // v1 saved again by this build stays version 1 (no version field, no corrections).
    call("model_save", json!({"name": "v1 again", "profile": v1_profile, "dir": dir}));
    let again: Value = serde_json::from_str(&std::fs::read_to_string(models.join("v1 again.json")).unwrap()).unwrap();
    assert!(again.get("version").is_none() && again.get("corrections").is_none(), "a version 1 profile is written as version 1");
    p.pin("model.v1.write", digest(&again, &tmp));

    // ---- HRC library files: ranges (rangesdata/custom.json) and structures (structuredata/custom.json).
    let ranges = t("ranges.json");
    call("saved_ranges", json!({"file": ranges, "add_name": "6max/UTG open", "add_range": "22+, ATs+"}));
    call("library_edit", json!({"file": ranges, "kind": "ranges", "action": "new_category", "name": "MTT"}));
    call("library_edit", json!({"file": ranges, "kind": "ranges", "action": "add", "selected": "1", "name": "BB defend", "range": "22+,A2+,K2s+"}));
    p.pin("library.ranges.write", sha(&std::fs::read(&ranges).unwrap()));
    let kept = p.keep(Path::new(&ranges), "ranges.json");
    p.pin("library.ranges.read", digest(&call("library_edit", json!({"file": kept.display().to_string(), "kind": "ranges"})), &tmp));
    p.pin("library.ranges.saved_ranges", digest(&call("saved_ranges", json!({"file": kept.display().to_string()})), &tmp));
    let structs = t("structures.json");
    call("structure", json!({"structure": "50,30,20", "name": "MTT/Three", "save_to": structs}));
    call("structure", json!({"structure": "50,30,20", "bounty_type": "pko", "progressive_factor": 0.5, "name": "PKO/Three", "save_to": structs}));
    p.pin("library.structures.write", sha(&std::fs::read(&structs).unwrap()));
    let kept = p.keep(Path::new(&structs), "structures.json");
    p.pin("library.structures.read", digest(&call("structures", json!({"library": kept.display().to_string()})), &tmp));
    // Saving a library as HRC writes it gives the same bytes back.
    let copy = t("ranges_copy.json");
    std::fs::copy(&files().join("ranges.json"), &copy).unwrap();
    call("library_edit", json!({"file": copy, "kind": "ranges", "action": "save"}));
    p.pin("library.ranges.save_same_bytes", same_bytes(Path::new(&copy), &files().join("ranges.json")));

    if update {
        std::fs::write(&pins_path, serde_json::to_string_pretty(&p.got).unwrap() + "\n").unwrap();
    }
    assert!(p.bad.is_empty(), "file-format goldens differ:\n{}", p.bad.join("\n"));
}
