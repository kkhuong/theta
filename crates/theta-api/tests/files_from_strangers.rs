//! A file may come from anyone: whatever is wrong with it, the readers say so in words. No panic, no size written in the file that sets memory
//! aside unchecked. Every reader gets small files of `data/saves` with something wrong in them, for a few seconds; what goes wrong is drawn from fixed
//! numbers, so a file that fails here fails again. Three things are asked of every one: no panic; no more memory than `MOST_MEMORY` (the most this
//! program ever held); and, of a file that was damaged and not made over (`damaged_*`), that it is refused or gives the answer of the whole file.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::Mutex;
use theta_runtime::stored::mangled::{self, Dice};
use theta_runtime::tempdir::TempDir;

static PANICS: Mutex<Vec<String>> = Mutex::new(vec![]);
/// One reader at a time: a panic is counted on every thread.
static ONE: Mutex<()> = Mutex::new(());

/// What the readers are allowed here (THETA_MEMORY_MB), and what this program may ever hold: that, as much for what it is unpacked from and into, and the rest.
const MEMORY_MB: u64 = 300;
const MOST_MEMORY: u64 = (3 * MEMORY_MB) << 20;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/saves/2026-12-26-format-1");

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FOLDER}/{name}")).unwrap()
}

/// The readers of the three kinds: a file of each, and how it is opened.
fn kinds() -> [(&'static str, &'static str, Value); 4] {
    [
        ("f32-reduced.theta", "postflop_load", json!({"handle": "strange"})),
        ("3way-f32.theta", "postflop_load_multiway", json!({"threads": 1, "hand_evs": true})),
        ("preflop.theta", "load", json!({"full": true})),
        ("preflop.theta", "load", json!({"lazy": true, "nodes": {"open": ["[]"], "depth": 1}})),
    ]
}

/// One at a time, the settings of these tests, and a hook that counts panics on every thread.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("THETA_MEMORY_MB", MEMORY_MB.to_string());
    std::env::set_var("THETA_CACHE", "off");
    std::panic::set_hook(Box::new(|p| PANICS.lock().unwrap().push(p.to_string())));
    PANICS.lock().unwrap().clear();
    one
}

fn peak() -> u64 {
    theta_runtime::os::peak_rss_bytes().unwrap_or(0)
}

/// `op` on the file `at`: its answer (None: refused) or what went wrong (a panic, too much memory).
fn opened(op: &str, at: &std::path::Path, more: &Value) -> Result<Option<Value>, String> {
    Ok(answered(op, at, more)?.ok())
}

/// The same with the words of a refusal.
fn answered(op: &str, at: &std::path::Path, more: &Value) -> Result<Result<Value, String>, String> {
    let mut args = more.clone();
    args[if op.starts_with("postflop_load") { "file" } else { "path" }] = json!(at.to_string_lossy());
    let before = peak();
    let answer = std::panic::catch_unwind(|| theta_api::call(op, &args).map(|o| o.json));
    let held = peak();
    let panics = std::mem::take(&mut *PANICS.lock().unwrap());
    if !panics.is_empty() {
        return Err(panics.join(" | "));
    }
    if held > before && held > MOST_MEMORY {
        return Err(format!("this program held {} MB, {} before", held >> 20, before >> 20));
    }
    Ok(answer.unwrap())
}

/// An answer without what is another every time: times and memory.
fn lasting(v: &Value) -> Value {
    fn go(v: &mut Value) {
        match v {
            Value::Object(m) => {
                m.retain(|k, _| !(k.ends_with("_ms") || k.ends_with("_s") || k.contains("seconds") || k.contains("memory") || k.contains("bytes")));
                m.values_mut().for_each(go);
            }
            Value::Array(l) => l.iter_mut().for_each(go),
            _ => {}
        }
    }
    let mut v = v.clone();
    go(&mut v);
    v
}

/// `file` as a bad disk, a broken download or a wrong copy leaves it; `other`: another file, whose bytes can end up in it.
fn damage(file: &[u8], other: &[u8], dice: &mut Dice) -> (&'static str, Vec<u8>) {
    let mut out = file.to_vec();
    let n = file.len();
    let some = |dice: &mut Dice, most: usize| 1 + dice.below(most.min(n / 3));
    let what = match dice.below(10) {
        0 => {
            out.truncate(dice.below(n));
            "cut"
        }
        1 => {
            out.truncate(n - some(dice, 16));
            "cut by a few bytes"
        }
        2 | 3 => {
            for _ in 0..1 + dice.below(3) {
                out[dice.below(n)] ^= 1 << dice.below(8);
            }
            "bits flipped"
        }
        4 | 5 => {
            let most = [4, 64, n][dice.below(3)];
            let len = some(dice, most);
            let a = dice.below(n - 2 * len + 1);
            let b = a + len + dice.below(n - a - 2 * len + 1);
            for i in 0..len {
                out.swap(a + i, b + i);
            }
            "two pieces swapped"
        }
        6 => {
            let len = some(dice, 4096);
            let at = dice.below(n - len + 1);
            out[at..at + len].fill(0);
            "a piece of zeros"
        }
        7 => {
            let (at, len) = (dice.below(n), some(dice, 64));
            let more: Vec<u8> = (0..len).map(|_| dice.below(256) as u8).collect();
            out.splice(at..at, more);
            "bytes put in"
        }
        8 => {
            let len = some(dice, n);
            let from = dice.below(n - len + 1);
            if dice.below(2) == 0 {
                out.extend_from_slice(&file[from..from + len]);
            } else {
                out.splice(from..from, file[from..from + len].iter().copied());
            }
            "longer by a piece of itself"
        }
        _ => {
            let at = dice.below(n.min(other.len()));
            out.truncate(at);
            out.extend_from_slice(&other[at..]);
            "the end of another file"
        }
    };
    (what, out)
}

/// Whatever is damaged is said, or did not matter: no damaged file opens as another hand or spot.
fn damaged(k: usize, other: &str) {
    let seconds = std::env::var("THETA_TEST_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3u64);
    let _one = alone();
    let (name, op, more) = &kinds()[k];
    let d = TempDir::new("damaged-files");
    let at = d.join(name);
    let (file, other) = (fixture(name), fixture(other));
    let whole = || {
        std::fs::write(&at, &file).unwrap();
        let answer = answered(op, &at, more).and_then(|a| a);
        lasting(&answer.unwrap_or_else(|e| {
            let _ = std::panic::take_hook();
            panic!("{name}: the whole file does not open: {e}")
        }))
    };
    let right = whole();
    assert_eq!(whole(), right, "{name}: two answers of one file");
    let (mut wrong, mut refused, mut seed, mut same) = (vec![], 0, 0u64, std::collections::BTreeMap::<&str, usize>::new());
    let started = std::time::Instant::now();
    while started.elapsed().as_secs() < seconds || seed < 60 {
        seed += 1;
        let (what, bytes) = damage(&file, &other, &mut Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        // (Another file from its first bytes on is that file.)
        if bytes == file || bytes == other {
            continue;
        }
        std::fs::write(&at, bytes).unwrap();
        match opened(op, &at, more) {
            Err(e) => wrong.push(format!("{name}, number {seed}, {what}: {e}")),
            Ok(None) => refused += 1,
            Ok(Some(answer)) if lasting(&answer) == right => *same.entry(what).or_default() += 1,
            Ok(Some(_)) => wrong.push(format!("{name}, number {seed}, {what}: opens with another answer")),
        }
    }
    let _ = std::panic::take_hook();
    eprintln!("{op} {name}: {seed} damaged files, {refused} refused; opened, with the right answer: {same:?}");
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(refused * 2 > seed as usize, "{refused} of {seed} refused");
}

#[test]
fn damaged_two_players() {
    damaged(0, "icm.theta");
}

#[test]
fn damaged_three_players() {
    damaged(1, "3way-icm.theta");
}

#[test]
fn damaged_before_the_flop() {
    damaged(2, "f32-reduced.theta");
}

#[test]
fn damaged_before_the_flop_shown_from_the_disk() {
    damaged(3, "f32-reduced.theta");
}

/// What a person is told of a damaged file is that it is damaged: not that it is of another version, or that a file beside it is missing, and no words of the
/// unpacker. The first bytes, the version and the kind each have a reader of their own.
#[test]
#[ignore = "a damaged directory is said without the code file_unreadable (two players, three, before the flop)"]
fn a_damaged_file_is_said_to_be_damaged() {
    let _one = alone();
    let d = TempDir::new("damage-in-words");
    let mut wrong = std::collections::BTreeSet::new();
    for (name, op, more) in kinds() {
        let file = fixture(name);
        let at = d.join(name);
        let word = |at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap()) as usize;
        let (dir, len) = (word(16), word(24));
        let flips = [("the first byte", 0), ("the version", 8), ("the kind", 10), ("the summary's length", 12), ("the directory's place", 16), ("the free bytes", 50), ("the checksum", 60),
            ("the summary", 70), ("the directory's first byte", dir), ("the directory", dir + len / 2)];
        let mut bad: Vec<(&str, Vec<u8>)> = flips.iter().map(|&(what, i)| (what, file.iter().enumerate().map(|(k, b)| if k == i { b ^ 1 } else { *b }).collect())).collect();
        bad.extend([("cut in the header", 20), ("cut in the summary", 80), ("cut in half", file.len() / 2), ("empty", 0)].map(|(what, n)| (what, file[..n].to_vec())));
        for (what, bytes) in bad {
            std::fs::write(&at, bytes).unwrap();
            let e = answered(op, &at, &more).unwrap().expect_err(what);
            let code = theta_runtime::fault::of(&e).map(|f| f.json()["code"].clone());
            let other = ["theta.json", "first release", "update Theta", "newer", "zstd", "frame", "corruption", "Destination", "expected value", "line 1"].iter().find(|w| e.contains(**w));
            if code != Some(json!("file_unreadable")) || other.is_some() {
                wrong.insert(format!("{op} {name}, {what}: {code:?} {e}"));
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(wrong.is_empty(), "{}", wrong.into_iter().collect::<Vec<_>>().join("\n"));
}

/// `file` with the frame of its directory exchanged for `packed`, and a checksum that fits.
fn with_directory(file: &[u8], packed: &[u8]) -> Vec<u8> {
    let word = |at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap()) as usize;
    let mut out = file[..word(16)].to_vec();
    out[24..32].copy_from_slice(&(packed.len() as u64).to_le_bytes());
    // (No notes: they would lie behind it.)
    out[32..44].fill(0);
    out.extend_from_slice(packed);
    theta_runtime::stored::header::seal(&mut out);
    out
}

/// Every size and place in the header, every number of the directory and every place in its tables, each made as wrong as it can be, with checksums that fit:
/// what somebody does with intent. A wrong header is refused or did not matter; none of it takes memory or ends the program.
#[test]
fn sizes_made_up_are_refused() {
    let _one = alone();
    let d = TempDir::new("crafted-sizes");
    let mut wrong = vec![];
    let mut tried = 0;
    for (name, op, more) in kinds() {
        let file = fixture(name);
        let n = file.len() as u64;
        let at = d.join(name);
        let mut open = |bytes: &[u8]| {
            tried += 1;
            std::fs::write(&at, bytes).unwrap();
            opened(op, &at, &more)
        };
        let right = open(&file).unwrap().as_ref().map(lasting);
        let word = |at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap());
        let sizes = [0, 1, 63, 64, n - 1, n, n + 1, 1 << 31, u32::MAX as u64, 1 << 40, 1 << 63, u64::MAX - 63, u64::MAX];
        for (place, bytes) in [(12, 4), (16, 8), (24, 8), (32, 8), (40, 4)] {
            for size in sizes {
                let mut bad = file.clone();
                bad[place..place + bytes].copy_from_slice(&size.to_le_bytes()[..bytes]);
                if bad == file {
                    continue;
                }
                // (A summary that reaches past the end has no checksum to fit.)
                if place != 12 || (size as usize) < file.len() - 64 {
                    theta_runtime::stored::header::seal(&mut bad);
                }
                match open(&bad) {
                    Ok(None) => {}
                    // (The user's notes lie there: a damaged note closes no file, and some answers say so.)
                    Ok(Some(_)) if place >= 32 => {}
                    Ok(a) if a.as_ref().map(lasting) == right => {}
                    Ok(_) => wrong.push(format!("{op} {name}: header byte {place} = {size}: opens with another answer")),
                    Err(e) => wrong.push(format!("{op} {name}: header byte {place} = {size}: {e}")),
                }
            }
        }
        // The directory: a JSON text with its length in front, then tables.
        let raw = zstd::stream::decode_all(&file[word(16) as usize..(word(16) + word(24)) as usize]).unwrap();
        let tables = 4 + u32::from_le_bytes(raw[..4].try_into().unwrap()) as usize;
        let meta = String::from_utf8(raw[4..tables].to_vec()).unwrap();
        let mut bad = vec![];
        // Each number at the top of the words: the counts of nodes, chunks, planes and decisions are there.
        for (k, v) in serde_json::from_str::<Value>(&meta).unwrap().as_object().unwrap() {
            if v.is_number() {
                for size in ["0", "4294967295", "1099511627776", "18446744073709551615", "-1", "1e300"] {
                    let mut m: Value = serde_json::from_str(&meta).unwrap();
                    m[k] = serde_json::from_str(size).unwrap();
                    let m = m.to_string().into_bytes();
                    bad.push((format!("{k} = {size}"), [&(m.len() as u32).to_le_bytes()[..], &m, &raw[tables..]].concat()));
                }
            }
        }
        // The length of the words, and words of the tables: the first ones, the last ones and some between.
        let places = (0..12).map(|i| i * 4).chain((1..12).map(|i| (raw.len() - tables) * i / 12)).chain((1..8).map(|i| (raw.len() - tables).saturating_sub(4 * i)));
        for place in std::iter::once(0).chain(places.map(|p| tables + p)).filter(|p| p + 4 <= raw.len()) {
            for size in [0u32, 1 << 16, 1 << 31, u32::MAX] {
                let mut b = raw.clone();
                b[place..place + 4].copy_from_slice(&size.to_le_bytes());
                bad.push((format!("byte {place} of the directory = {size}"), b));
            }
        }
        for (what, raw) in bad {
            if let Err(e) = open(&with_directory(&file, &theta_runtime::stored::pack(&raw, 3).unwrap())) {
                wrong.push(format!("{op} {name}: {what}: {e}"));
            }
        }
    }
    let _ = std::panic::take_hook();
    eprintln!("{tried} files with sizes made up");
    wrong.truncate(20);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A few hundred bytes that unpack to gigabytes, and a text that is many times larger as numbers than as text.
#[test]
fn a_small_file_that_unpacks_to_a_large_one_is_refused() {
    let _one = alone();
    // (More than `MOST_MEMORY`, so that what is refused is seen. With its size named, as Theta's own frames, and without.)
    let bomb = |named: bool| {
        let mut e = zstd::stream::write::Encoder::new(vec![], 1).unwrap();
        e.set_pledged_src_size(named.then_some(1000 << 20)).unwrap();
        let piece = vec![b' '; 1 << 20];
        (0..1000).for_each(|_| e.write_all(&piece).unwrap());
        e.finish().unwrap()
    };
    let (named, unnamed) = (bomb(true), bomb(false));
    assert_eq!([&named, &unnamed].map(|b| zstd::zstd_safe::get_frame_content_size(b).unwrap()), [Some(1000 << 20), None]);
    bombs(&[("1000 MB of blanks", &named), ("1000 MB of blanks, size not named", &unnamed)]);
}

/// The words of a directory, with their length in front and no table: a few MB of text that are hundreds as values.
#[test]
#[ignore = "the readers take a directory's words as JSON without counting its values: 12 million numbers (a small file) hold about 850 MB under a limit of 300"]
fn words_that_are_many_times_larger_as_values_are_refused() {
    let _one = alone();
    let words = |entry: &str, n: usize| {
        let text = format!(r#"{{"later":[{}0]}}"#, entry.repeat(n));
        zstd::bulk::compress(&[&(text.len() as u32).to_le_bytes()[..], text.as_bytes()].concat(), 1).unwrap()
    };
    let (list, lists) = (words("0,", 12 << 20), words("[[0]],", (5 << 20) / 6));
    bombs(&[("12 million numbers", &list), ("5 MB of nested lists", &lists)]);
}

fn bombs(packed: &[(&str, &Vec<u8>)]) {
    let d = TempDir::new("bombs");
    let mut wrong = vec![];
    for (name, op, more) in kinds() {
        let file = fixture(name);
        let at = d.join(name);
        for (what, packed) in packed {
            std::fs::write(&at, with_directory(&file, packed)).unwrap();
            match opened(op, &at, &more) {
                Ok(None) => {}
                Ok(Some(_)) => wrong.push(format!("{op} {name}: {what}: opens")),
                Err(e) => wrong.push(format!("{op} {name}: {what}: {e}")),
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// `op` on `names`, each time with something else wrong (`how`), for a few seconds.
fn strange(op: &str, names: &[&str], more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    let read = |n: &&str| (n.to_string(), std::fs::read(format!("{}/tests/data/saves/2026-12-26-format-1/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap());
    strange_files(op, names.iter().map(read).collect(), more, how);
}

fn strange_files(op: &str, files: Vec<(String, Vec<u8>)>, more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    // (THETA_TEST_SECONDS: longer, to look for more. What a busy machine reaches in four seconds is a part of what an idle one does.)
    let seconds = std::env::var("THETA_TEST_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(4u64);
    let _one = alone();
    let _ = std::panic::catch_unwind(|| panic!("counted"));
    // (Not in the assert: the hook would wait for its own lock.)
    let counted = std::mem::take(&mut *PANICS.lock().unwrap()).len();
    assert_eq!(counted, 1);
    let d = TempDir::new("strange-files");
    let names: Vec<&String> = files.iter().map(|f| &f.0).collect();
    let started = std::time::Instant::now();
    let before = peak();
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
            theta_api::call(op, &args)
        });
        refused += usize::from(matches!(answer, Ok(Err(_))));
        let panics = std::mem::take(&mut *PANICS.lock().unwrap());
        if !panics.is_empty() {
            wrong.push(format!("{name}, number {seed}: {}", panics.join(" | ")));
        }
        if peak() > MOST_MEMORY && peak() > before {
            wrong.push(format!("{name}, number {seed}: this program held {} MB", peak() >> 20));
            break;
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
    theta_api::call("postflop_report_save", &json!({"path": path, "flop": report, "request": request, "title": "Two flops"})).unwrap();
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
