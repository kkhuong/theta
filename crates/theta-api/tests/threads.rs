//! `line_stats`, `bunching` and `hand_histories` on several threads. Every thread has its own
//! random stream, so the samples differ from those of one thread; what they estimate must not.
//! The runs are repeatable (a seed and a number of threads give one result), so are these tests:
//! the differences they bound are printed with `--nocapture`.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::Instant;

fn fixture(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name).to_str().unwrap().to_string()
}

fn call(operation: &str, args: &Value) -> Value {
    theta_api::call(operation, args).unwrap_or_else(|e| panic!("{operation}: {e}")).json
}

/// Largest difference between two line samplings in standard errors: of the share of every
/// action, and of every player's mean result after every action and overall.
fn line_stats_z(one: &Value, many: &Value) -> f64 {
    let mut worst = 0f64;
    let n = one["hands"].as_f64().unwrap();
    assert_eq!(one["hands"], many["hands"]);
    let mut means = |a: &Value, b: &Value| {
        for (x, y) in a.as_array().unwrap().iter().zip(b.as_array().unwrap()) {
            let (nx, ny) = (x["n"].as_f64().unwrap(), y["n"].as_f64().unwrap());
            if nx < 2.0 || ny < 2.0 {
                continue;
            }
            let (sx, sy) = (x["sd"].as_f64().unwrap(), y["sd"].as_f64().unwrap());
            let error = (sx * sx / nx + sy * sy / ny).sqrt();
            if error > 0.0 {
                worst = worst.max((x["avg"].as_f64().unwrap() - y["avg"].as_f64().unwrap()).abs() / error);
            }
        }
    };
    means(&one["results"], &many["results"]);
    for (a, b) in one["actions"].as_array().unwrap().iter().zip(many["actions"].as_array().unwrap()) {
        means(&a["results"], &b["results"]);
    }
    for (a, b) in one["actions"].as_array().unwrap().iter().zip(many["actions"].as_array().unwrap()) {
        let (p, q) = (a["share"].as_f64().unwrap(), b["share"].as_f64().unwrap());
        let pooled = (p + q) / 2.0;
        let error = (2.0 * pooled * (1.0 - pooled) / n).sqrt();
        if error > 0.0 {
            worst = worst.max((p - q).abs() / error);
        }
    }
    worst
}

#[test]
fn line_stats_on_several_threads_estimates_the_same() {
    for (file, node, board) in [
        ("selfplay_3way_pko.hrcz", "", None),
        ("selfplay_3way_pko.hrcz", "1", Some("As9c7h")),
        ("selfplay_hu_raked_postflop.hrcz", "", None),
        ("subtree_hu_river.hrcz", "", None),
    ] {
        let mut args = json!({"path": fixture(file), "node": node, "hands": 300_000, "seed": 7});
        if let Some(board) = board {
            args["board"] = json!(board);
        }
        let with = |threads: usize| {
            let mut a = args.clone();
            a["threads"] = json!(threads);
            call("line_stats", &a)
        };
        let one = with(1);
        // One thread is the run of before there were threads: the default.
        assert_eq!(call("line_stats", &args), one);
        for threads in [2, 5] {
            let many = with(threads);
            assert_eq!(many["threads"], threads);
            // Every hand is counted once.
            let counted: u64 = many["actions"].as_array().unwrap().iter().map(|a| a["hands"].as_u64().unwrap()).sum();
            assert_eq!(counted, 300_000);
            assert_ne!(many["results"], one["results"], "other streams, other samples");
            let z = line_stats_z(&one, &many);
            println!("line_stats {file} node \"{node}\": {threads} threads against 1, largest difference {z:.2} standard errors");
            assert!(z < 4.5, "{file}: {threads} threads differ from one by {z} standard errors");
            // The line statistics are shares of counted hands: close, with this many hands.
            for (a, b) in one["stats"].as_array().unwrap().iter().zip(many["stats"].as_array().unwrap()) {
                for key in ["pfr", "vpip", "wtsd"] {
                    if let (Some(x), Some(y)) = (a[key].as_f64(), b[key].as_f64()) {
                        assert!((x - y).abs() < 0.01, "{file} {key}: {x} and {y}");
                    }
                }
            }
            // A seed and a number of threads give one result.
            assert_eq!(with(threads), many);
        }
    }
    // A generator state stands for one stream.
    let refused = theta_api::call("line_stats", &json!({"path": fixture("selfplay_3way_pko.hrcz"), "rng_state": [1, 2, 3, 4], "threads": 2}));
    assert_eq!(refused.unwrap_err(), "rng_state needs threads = 1");
}

#[test]
fn bunching_on_several_threads_estimates_the_same() {
    let args = json!({"path": fixture("selfplay_3way_pko.hrcz"), "node": "1", "action": 0, "samples": 3_000_000, "seed": 3});
    let with = |threads: usize| {
        let mut a = args.clone();
        a["threads"] = json!(threads);
        call("bunching", &a)
    };
    let one = with(1);
    assert_eq!(call("bunching", &args), one);
    for threads in [2, 5] {
        let many = with(threads);
        assert_eq!(many["samples"], one["samples"]);
        assert_eq!(with(threads), many);
        let mut worst = 0f64;
        let mut worst_cards = 0f64;
        for (a, b) in one["steps"].as_array().unwrap().iter().zip(many["steps"].as_array().unwrap()) {
            // The first action of the line is tested by every sample.
            let (ta, tb) = (a["tested"].as_f64().unwrap(), b["tested"].as_f64().unwrap());
            let (p, q) = (a["passed"].as_f64().unwrap() / ta, b["passed"].as_f64().unwrap() / tb);
            let pooled = (p + q) / 2.0;
            let error = (pooled * (1.0 - pooled) * (1.0 / ta + 1.0 / tb)).sqrt();
            if error > 0.0 {
                worst = worst.max((p - q).abs() / error);
            }
            // Cards left per rank: a count of 0 to 4, so a deviation of at most 2 per sample.
            let passed = a["passed"].as_f64().unwrap().min(b["passed"].as_f64().unwrap());
            for (x, y) in a["remaining"].as_array().unwrap().iter().zip(b["remaining"].as_array().unwrap()) {
                let difference = (x.as_f64().unwrap() - y.as_f64().unwrap()).abs();
                worst_cards = worst_cards.max(difference);
                assert!(difference < 4.5 * (2.0 / passed).sqrt(), "cards left differ by {difference} with {passed} samples");
            }
        }
        println!("bunching: {threads} threads against 1, matched share differs by at most {worst:.2} standard errors, cards left per rank by at most {worst_cards:.5}");
        assert!(worst < 4.5, "{threads} threads differ from one by {worst} standard errors");
    }
}

#[test]
fn hand_histories_are_the_same_on_any_number_of_threads() {
    for (file, hands, batch) in [("selfplay_3way_pko.hrcz", 1030, 100), ("selfplay_hu_raked_postflop.hrcz", 500, 500), ("subtree_hu_river.hrcz", 64, 7)] {
        let with = |threads: usize| {
            call("hand_histories", &json!({
                "path": fixture(file), "hands": hands, "batch_size": batch, "seed": 5, "first_hand": 1000, "tournament": 77,
                "date": "2026/01/02 03:04:05 UTC", "threads": threads,
            }))
        };
        let one = with(1);
        assert_eq!(one["files"].as_array().unwrap().len() as u64, (hands as u64).div_ceil(batch));
        // Hand numbers run through the files in order.
        let text = one["text"].as_str().unwrap();
        let numbers: Vec<u64> = text.lines().filter(|l| l.starts_with("PokerStars ")).map(|l| l.split('#').nth(1).unwrap().split(':').next().unwrap().parse().unwrap()).collect();
        assert_eq!(numbers, (1000..1000 + hands as u64).collect::<Vec<_>>());
        for threads in [0, 3, 16] {
            assert_eq!(with(threads), one, "{file}: {threads} threads");
        }
        // The archive: on several threads every thread compresses its own files. The same
        // entries in the same order, holding the text that is returned without an archive.
        let entries = |threads: usize| -> Vec<(String, String)> {
            let path = std::env::temp_dir().join(format!("pie-threads-{}-{threads}-{}.zip", std::process::id(), file));
            let out = call("hand_histories", &json!({
                "path": fixture(file), "hands": hands, "batch_size": batch, "seed": 5, "first_hand": 1000, "tournament": 77,
                "date": "2026/01/02 03:04:05 UTC", "threads": threads, "output": path.to_str().unwrap(),
            }));
            assert_eq!(out["files"], one["files"]);
            let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
            let read = (0..archive.len())
                .map(|i| {
                    let mut entry = archive.by_index(i).unwrap();
                    let mut text = String::new();
                    std::io::Read::read_to_string(&mut entry, &mut text).unwrap();
                    (entry.name().unwrap().to_string(), text)
                })
                .collect();
            std::fs::remove_file(path).unwrap();
            read
        };
        let packed = entries(1);
        let names: Vec<String> = one["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect();
        assert_eq!(packed.iter().map(|(name, _)| name.clone()).collect::<Vec<_>>(), names);
        assert_eq!(packed.iter().map(|(_, text)| text.as_str()).collect::<String>(), text);
        for threads in [0, 3] {
            assert_eq!(entries(threads), packed, "{file}: the archive of {threads} threads");
        }
    }
}

/// Prints the speed-up (`cargo test --release -p theta-api --test threads -- --nocapture speed`).
/// Nothing is asserted about it: it depends on the machine and on what else runs there, and it
/// takes a minute or two, so it runs only when asked for (`-- --ignored`).
#[test]
#[ignore]
fn speed_by_threads() {
    use std::sync::{Arc, Mutex};
    let cores = std::thread::available_parallelism().map_or(1, |t| t.get());
    // Samples per second of the sampling alone, as the operation's last progress report has it
    // (reading the file and setting up are the same for every number of threads); the best of three.
    let rate = |operation: &str, args: &Value, threads: usize| -> f64 {
        let mut a = args.clone();
        a["threads"] = json!(threads);
        (0..3)
            .map(|_| {
                let last = Arc::new(Mutex::new(0.0));
                let seen = last.clone();
                let control = theta_api::control::Control {
                    progress: Some(Arc::new(move |p: &Value| *seen.lock().unwrap() = p["deals_per_second"].as_f64().unwrap_or(0.0))),
                    ..Default::default()
                };
                theta_api::control::call_with(operation, &a, control).unwrap();
                let rate = *last.lock().unwrap();
                rate
            })
            .fold(0.0, f64::max)
    };
    let cases = [
        ("line_stats, 3 players before the flop", "line_stats", json!({"path": fixture("selfplay_3way_pko.hrcz"), "hands": 24_000_000})),
        ("line_stats, heads-up with betting after the flop", "line_stats", json!({"path": fixture("selfplay_hu_raked_postflop.hrcz"), "hands": 40_000_000})),
        ("bunching", "bunching", json!({"path": fixture("selfplay_3way_pko.hrcz"), "node": "1", "action": 0, "samples": 400_000_000})),
    ];
    for (name, operation, args) in cases {
        let mut line = format!("{name}:");
        let mut base = 0.0;
        for threads in [1, 2, 4, cores] {
            let rate = rate(operation, &args, threads);
            if threads == 1 {
                base = rate;
            }
            line += &format!("  {threads} threads {:.2} million/s (x{:.1})", rate / 1e6, rate / base);
        }
        println!("{line}");
    }
    // Hand histories report no progress; their set-up is a few milliseconds.
    let out = std::env::temp_dir().join(format!("pie-threads-{}.zip", std::process::id()));
    let mut line = String::from("hand_histories, 160000 hands in files of 5000, into an archive:");
    let mut base = 0.0;
    for threads in [1, 2, 4, cores] {
        let args = json!({"path": fixture("selfplay_3way_pko.hrcz"), "output": out.to_str().unwrap(), "hands": 160_000, "threads": threads});
        let seconds = (0..3)
            .map(|_| {
                let started = Instant::now();
                call("hand_histories", &args);
                started.elapsed().as_secs_f64()
            })
            .fold(f64::MAX, f64::min);
        if threads == 1 {
            base = seconds;
        }
        line += &format!("  {threads} threads {seconds:.2} s (x{:.1})", base / seconds);
    }
    println!("{line}");
    let _ = std::fs::remove_file(out);
}
