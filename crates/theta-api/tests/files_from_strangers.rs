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

/// `op` on `names`, each time with something else wrong (`how`), for `SECONDS`.
fn strange(op: &str, names: &[&str], more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    let read = |n: &&str| (n.to_string(), std::fs::read(format!("{}/tests/data/saves/2026-12-25/{n}", env!("CARGO_MANIFEST_DIR"))).unwrap());
    strange_files(op, names.iter().map(read).collect(), more, how);
}

fn strange_files(op: &str, files: Vec<(String, Vec<u8>)>, more: Value, how: impl Fn(&[u8], &mut Dice) -> Vec<u8>) {
    const SECONDS: u64 = 4;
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
    while started.elapsed().as_secs() < SECONDS || seed < 40 {
        seed += 1;
        let (name, file) = &files[seed as usize % files.len()];
        let at = d.join(name);
        std::fs::write(&at, how(file, &mut Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15)))).unwrap();
        // A .cfr's settings lie beside it, and may be as wrong.
        if let Ok(mut beside) = std::fs::read(format!("{}/tests/data/saves/2026-12-25/{name}.theta.json", env!("CARGO_MANIFEST_DIR"))) {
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
            2 => out[8 + dice.below(24)] = dice.below(256) as u8,
            n => {
                let mut text = zstd::stream::decode_all(&file[at..at + len]).unwrap();
                if n == 3 { mangled::bytes(&mut text, dice) } else { mangled::numbers(&mut text, dice) }
                let body = zstd::bulk::compress(&text, 3).unwrap();
                out = [&file[..24], &(body.len() as u64).to_le_bytes()[..], &body, &file[at + len..]].concat();
            }
        }
        out
    });
}
