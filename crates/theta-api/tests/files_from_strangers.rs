//! A file may come from anyone: whatever is wrong with it, the readers say so in words. No panic, no size written in the file that sets memory
//! aside unchecked. Every reader gets small files of `data/saves` with something wrong in them, for a few seconds; what goes wrong is drawn from fixed
//! numbers, so a file that fails here fails again. (A piece of memory too large ends the program; to see smaller ones: `ulimit -v 4000000` before it.)

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Mutex;
use theta_runtime::stored::mangled::{self, Dice};
use theta_runtime::tempdir::TempDir;

static PANICS: Mutex<Vec<String>> = Mutex::new(vec![]);
/// One reader at a time: a panic is counted on every thread.
static ONE: Mutex<()> = Mutex::new(());

/// `op` on `names`, each time with something else wrong (`how`), for a few seconds.
fn strange(op: &str, names: &[&str], more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    let read = |n: &&str| (n.to_string(), std::fs::read(format!("{}/tests/data/saves/2026-12-26-format-1/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap());
    strange_files(op, names.iter().map(read).collect(), more, how);
}

mod cfr_inside;

fn strange_files(op: &str, files: Vec<(String, Vec<u8>)>, more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    // (THETA_TEST_SECONDS: longer, to look for more. What a busy machine reaches in four seconds is a part of what an idle one does.)
    let seconds = std::env::var("THETA_TEST_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(4u64);
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_MEMORY_MB", "300");
    std::env::set_var("THETA_CACHE", "off");
    std::panic::set_hook(Box::new(|p| PANICS.lock().unwrap().push(p.to_string())));
    let _ = std::panic::catch_unwind(|| panic!("counted"));
    assert_eq!(std::mem::take(&mut *PANICS.lock().unwrap()).len(), 1);
    let d = TempDir::new("strange-files");
    let names: Vec<&String> = files.iter().map(|f| &f.0).collect();
    let started = std::time::Instant::now();
    let (mut wrong, mut refused, mut seed) = (vec![], 0, 0u64);
    while started.elapsed().as_secs() < seconds || seed < 40 {
        seed += 1;
        let (name, file) = &files[seed as usize % files.len()];
        let at = d.join(name);
        std::fs::write(&at, how(file, &mut Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)))).unwrap();
        // A .cfr's settings lie beside it, and may be as wrong.
        if let Ok(mut beside) = std::fs::read(format!("{}/tests/data/saves/2026-12-26-format-1/{name}.theta.json", env!("CARGO_MANIFEST_DIR"))) {
            if seed % 2 == 0 {
                mangled::numbers(&mut beside, &mut Dice(seed));
            }
            std::fs::write(d.join(format!("{name}.theta.json")), beside).unwrap();
        }
        let mut args = more.clone();
        args[if op.starts_with("postflop_load") { "file" } else { "path" }] = json!(at.to_string_lossy());
        let answer = std::panic::catch_unwind(|| {
            // (What a list of many files reads of each.)
            let _ = theta_runtime::stored::read_summary(&mut std::fs::File::open(&at).unwrap());
            theta_api::call("file_kind", &json!({"path": at.to_string_lossy()})).unwrap();
            cfr_inside::call(op, &args)
        });
        refused += usize::from(matches!(answer, Ok(Err(_))));
        let panics = std::mem::take(&mut *PANICS.lock().unwrap());
        if !panics.is_empty() {
            wrong.push(format!("{name}, number {seed}: {}", panics.join(" | ")));
        }
    }
    let _ = std::panic::take_hook();
    eprintln!("{op} {names:?}: {seed} files, {refused} refused");
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(refused * 4 > seed as usize, "{refused} of {seed} refused: what is changed in the files is not read");
}

#[test]
fn two_players() {
    strange("postflop_load", &["f32-reduced.theta", "compact.theta", "strategy16.theta", "nodelocks-of-hands.theta", "icm.theta"], json!({"handle": "strange"}), mangled::theta);
}

#[test]
fn three_players() {
    strange("postflop_load_multiway", &["3way-f32.theta", "3way-16bit.theta", "3way-strategy16.theta", "3way-icm.theta"], json!({"threads": 1}), mangled::theta);
}

#[test]
fn before_the_flop() {
    strange("load", &["preflop.theta"], json!({"full": true}), mangled::theta);
}

#[test]
fn before_the_flop_shown_from_the_disk() {
    strange("load", &["preflop.theta"], json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 1}}), mangled::theta);
}

/// A tree that leads back into itself, and a decision of a seat or street the hand does not have: said by every reader. The one that shows a hand from the
/// disk went round until the memory was full.
#[test]
fn a_tree_that_goes_in_circles_is_refused() {
    let d = TempDir::new("circles");
    let whole = theta_save::Save::read_theta(std::fs::File::open(format!("{}/tests/data/saves/2026-12-26-format-1/preflop.theta", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
    let decision = |save: &theta_save::Save| save.nodes.iter().skip(1).position(|n| matches!(n.body, theta_save::Body::Decision { .. })).unwrap() + 1;
    for viewer in [false, true] {
        for what in ["back to the root", "back to itself", "one twice", "seat", "street"] {
            let mut save = if viewer { theta_hrc::HrcSave::viewer(&whole) } else { whole.clone() };
            let id = decision(&save);
            let theta_save::Body::Decision { street, player, children, .. } = &mut save.nodes[id].body else { panic!() };
            match what {
                "back to the root" => children[0] = Some(0),
                "back to itself" => children[0] = Some(id),
                "one twice" => children[0] = children[1],
                "seat" => *player = 9,
                _ => *street = 7,
            }
            for name in ["circle.theta", "circle.hrcz"] {
                let file = d.join(name);
                theta_hrc::HrcSave::write_file(&save, &file).unwrap();
                for more in [json!({}), json!({"full": true}), json!({"evs": true}), json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 5}})] {
                    let mut a = json!({"path": file.to_string_lossy()});
                    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                    let e = theta_api::call("load", &a).map(|o| o.json);
                    assert!(e.is_err(), "{what}, viewer {viewer}, {name}, {more}: {}", e.unwrap());
                }
            }
        }
    }
}

/// A row for one bucket where the 169 hands are read: said, whichever way the file is opened; and a nodelock of an action that is not there.
#[test]
fn rows_that_do_not_fit_the_tree_are_refused() {
    let d = TempDir::new("short-rows");
    let whole = theta_save::Save::read_theta(std::fs::File::open(format!("{}/tests/data/saves/2026-12-26-format-1/preflop.theta", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap();
    let file = d.join("short.theta").to_string_lossy().into_owned();
    for (what, viewer) in [("one bucket", false), ("one bucket", true), ("a nodelock", false), ("a nodelock", true)] {
        let mut save = if viewer { theta_hrc::HrcSave::viewer(&whole) } else { whole.clone() };
        let theta_save::Body::Decision { data: Some(data), children, .. } = &mut save.nodes[0].body else { panic!() };
        if what == "one bucket" {
            data.values.truncate(theta_hrc::edit::store_len(data.kind, children.len(), 1).unwrap());
            data.buckets = 1;
        } else {
            data.locked.push((children.len(), vec![1.0; data.buckets]));
        }
        save.write_theta_file(&file, Default::default()).unwrap();
        for more in [json!({}), json!({"full": true}), json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 0}})] {
            let mut a = json!({"path": file});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let e = theta_api::call("load", &a).unwrap_err();
            assert!(e.contains("for every hand and action"), "{what}, viewer {viewer}, {more}: {e}");
        }
    }
}

#[test]
fn before_the_flop_from_hrc() {
    strange("load", &["preflop.hrcz"], json!({"full": true}), |file, dice| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(file)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        let bad = dice.below(zip.len() + 1);
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let mut bytes = vec![];
            entry.read_to_end(&mut bytes).unwrap();
            if i == bad && entry.name().unwrap().ends_with("json") && dice.below(4) > 0 {
                mangled::numbers(&mut bytes, dice);
            } else if i == bad {
                mangled::bytes(&mut bytes, dice);
            }
            out.start_file(entry.name().unwrap(), zip::write::SimpleFileOptions::default()).unwrap();
            out.write_all(&bytes).unwrap();
        }
        let mut out = out.finish().unwrap().into_inner();
        if bad == zip.len() {
            mangled::bytes(&mut out, dice);
        }
        out
    });
}

#[test]
fn from_pio() {
    strange("postflop_load", &["pio.cfr"], json!({"handle": "strange"}), |file, dice| {
        let mut out = file.to_vec();
        // Most of a .cfr is numbers; its shape is at the start.
        let mut head = out.drain(..if dice.below(2) == 0 { file.len().min(2000) } else { file.len() }).collect::<Vec<_>>();
        mangled::bytes(&mut head, dice);
        [head, out].concat()
    });
}

/// A report, with something wrong in the file as it lies or in its document, which is packed again.
#[test]
fn a_report() {
    let d = TempDir::new("strange-report");
    let path = d.join("report.theta").to_string_lossy().into_owned();
    let request = json!({"spot": {"pot": 20, "stack": 60, "oop_range": "KK,A5s", "ip_range": "AA,99", "bets": {"flop": {"bet": "50"}, "turn": {"bet": "66"}, "river": {"bet": "66"}},
        "max_iterations": 10, "threads": 1}, "flops": ["Kh9h5d", "As7d2c"], "device": "cpu"});
    let report = {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        theta_api::call("postflop_report", &request).unwrap().json
    };
    cfr_inside::call("postflop_report_save", &json!({"path": path, "flop": report, "request": request, "title": "Two flops"})).unwrap();
    let file = std::fs::read(&path).unwrap();
    strange_files("postflop_report_load", vec![("report.theta".into(), file)], json!({}), |file, dice| {
        let mut out = file.to_vec();
        let word = |at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap()) as usize;
        let (at, len) = (word(16), word(24));
        match dice.below(6) {
            0 => mangled::bytes(&mut out, dice),
            1 => out.truncate(dice.below(file.len())),
            2 => {
                out[8 + dice.below(56)] = dice.below(256) as u8;
                theta_runtime::stored::header::seal(&mut out);
            }
            n => {
                let mut text = zstd::stream::decode_all(&file[at..at + len]).unwrap();
                if n == 3 { mangled::bytes(&mut text, dice) } else { mangled::numbers(&mut text, dice) }
                let body = zstd::bulk::compress(&text, 3).unwrap();
                out = [&file[..24], &(body.len() as u64).to_le_bytes()[..], &file[32..at], &body, &file[at + len..]].concat();
                theta_runtime::stored::header::seal(&mut out);
            }
        }
        out
    });
}

/// A file made so that many decisions point to one record: each would be unpacked into its own copy. Refused by where the records lie, before any is read.
#[test]
fn records_that_share_bytes_are_refused() {
    let d = TempDir::new("shared-records");
    for (name, op, key) in [("f32-reduced.theta", "postflop_load", "file"), ("3way-f32.theta", "postflop_load_multiway", "file"), ("preflop.theta", "load", "path")] {
        let b = std::fs::read(format!("{}/tests/data/saves/2026-12-26-format-1/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let word = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as usize;
        let mut dir = zstd::stream::decode_all(&b[word(16)..word(16) + word(24)]).unwrap();
        let n = u32::from_le_bytes(dir[..4].try_into().unwrap()) as usize;
        let meta: Value = serde_json::from_slice(&dir[4..4 + n]).unwrap();
        // The second record's place is the first one's.
        let (first, step) = match meta["nodes"].as_u64() {
            Some(nodes) => (dir.len() - 12 * nodes as usize, 12),
            None => {
                let at = 4 + n + 16 * meta["chunks"].as_u64().unwrap() as usize;
                (at, 14 + u16::from_le_bytes([dir[at + 12], dir[at + 13]]) as usize)
            }
        };
        let place: [u8; 12] = dir[first..first + 12].try_into().unwrap();
        dir[first + step..first + step + 12].copy_from_slice(&place);
        let dir = zstd::bulk::compress(&dir, 3).unwrap();
        let mut out = b[..word(16)].to_vec();
        out[24..32].copy_from_slice(&(dir.len() as u64).to_le_bytes());
        out.extend(dir);
        theta_runtime::stored::header::seal(&mut out);
        let file = d.join(name).to_string_lossy().into_owned();
        std::fs::write(&file, out).unwrap();
        let e = theta_api::call(op, &json!({key: file})).unwrap_err();
        assert!(e.contains("one behind the other"), "{name}: {e}");
    }
}
