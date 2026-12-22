//! The spike detector (`theta_postflop::convergence`) on real check histories of this repo's earlier runs:
//! tests/data/check_histories.tsv, extracted by results/spike_guard_2026-12-18/extract_histories.sn from
//! results/speed_pass_2026-12-17/compact (flop_small: DCFR average, f32 and compact last iterates; turn_srp: the
//! storage formats tried for compact) and results/experiments_2026-12-14 (experiment E3, repeat 0: DCFR average,
//! DCFR and DCFR+ last iterates on six spots). Exploitability in % of the pot; target 0.3 % as those runs used.

use std::collections::BTreeMap;

use theta_postflop::convergence::{assess, Check, Detector, Guard, GuardConfig, Limit, State};

const TARGET: f64 = 0.3;

fn histories() -> BTreeMap<(String, String), Vec<Check>> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/check_histories.tsv")).unwrap();
    let mut out: BTreeMap<(String, String), Vec<Check>> = BTreeMap::new();
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        out.entry((f[0].to_string(), f[1].to_string())).or_default().push(Check { iteration: f[2].parse().unwrap(), pct: f[3].parse().unwrap() });
    }
    assert!(out.len() >= 28);
    out
}

fn states(h: &[Check]) -> Vec<State> {
    assess(h, TARGET, &Detector::default()).into_iter().map(|a| a.state).collect()
}

fn state_at(all: &BTreeMap<(String, String), Vec<Check>>, source: &str, series: &str, iteration: u64) -> State {
    let h = &all[&(source.to_string(), series.to_string())];
    let i = h.iter().position(|c| c.iteration == iteration).unwrap();
    states(h)[i]
}

/// DCFR's average strategy never spikes; every series but the broken 8-bit linear storage has few spike checks.
#[test]
fn averages_never_spike_and_spikes_are_rare() {
    for ((source, series), h) in histories() {
        let s = states(&h);
        let spikes = s.iter().filter(|&&x| x == State::Spike).count();
        if series == "dcfr" {
            assert_eq!(spikes, 0, "{source} {series}: {s:?}");
        }
        // 8-bit linear (q8) is the storage that blew up (0.06 % -> 15 % at 360 and a slow decay): left out.
        if series != "q8" {
            assert!(spikes * 100 <= 15 * h.len(), "{source} {series}: {spikes} spikes in {} checks", h.len());
        }
    }
}

/// The spikes the notes describe are caught at their peaks.
#[test]
fn known_spikes_are_caught() {
    let all = histories();
    for (source, series, iteration) in [
        ("speed_pass/formats_turn_srp", "f32", 110),  // 7.5 % after 0.93 %
        ("speed_pass/formats_turn_srp", "q8", 360),   // 8-bit linear: 15 % after 0.06 %
        ("speed_pass/formats_turn_srp", "log8", 120), // 7.3 %
        ("e3/turn_srp", "dcfr+/li", 110),             // 16.2 % after 0.96 %
        ("e3/icm_turn", "dcfr+/li", 185),             // 8.6 % after 0.3 %
        ("e3/icm_turn", "dcfr/li", 100),              // 16.9 %
        ("e3/river_srp", "dcfr+/li", 45),
        ("e3/flop_small", "dcfr+/li", 50),
    ] {
        assert_eq!(state_at(&all, source, series, iteration), State::Spike, "{source} {series} at {iteration}");
    }
    // And the decay after a spike stays flagged until it is back near the best: turn_srp's DCFR+ 110-120.
    for it in [115, 120] {
        assert_eq!(state_at(&all, "e3/turn_srp", "dcfr+/li", it), State::Spike);
    }
    assert_ne!(state_at(&all, "e3/turn_srp", "dcfr+/li", 125), State::Spike);
}

/// The polarised river toy, whose last iterate oscillates at 1-2 % of the pot (E3's failure case), reads as a
/// plateau, not as spikes.
#[test]
fn the_oscillating_river_is_a_plateau() {
    let all = histories();
    for series in ["dcfr/li", "dcfr+/li"] {
        let h = &all[&("e3/river_polar".to_string(), series.to_string())];
        let s = states(h);
        let late: Vec<State> = h.iter().zip(&s).filter(|(c, _)| c.iteration >= 300).map(|(_, &x)| x).collect();
        let plateau = late.iter().filter(|&&x| x == State::Plateau).count();
        assert!(plateau * 100 >= 75 * late.len(), "{series}: {plateau} of {}", late.len());
        assert!(late.iter().filter(|&&x| x == State::Spike).count() <= 2, "{series}");
    }
}

/// Replays the guard on every last-iterate history with a cap at each of its checks (the history's own spacing
/// past the cap): no capped run ends mid-spike unless flagged (mid-spike: at least 3x the best check before and
/// 0.5 % of the pot above it, a rule independent of the detector's), and some runs without the guard do.
#[test]
fn replayed_caps_never_end_mid_spike_unflagged() {
    let mid = |h: &[Check]| {
        let (last, before) = h.split_last().unwrap();
        let best = before.iter().map(|c| c.pct).fold(f64::INFINITY, f64::min);
        last.pct >= 3.0 * best && last.pct - best >= 0.5
    };
    let (mut unguarded, mut flagged, mut runs) = (0, 0, 0);
    for ((source, series), h) in histories() {
        if !series.ends_with("/li") && !matches!(series.as_str(), "f32" | "compact" | "q16" | "q12" | "q8" | "log8" | "bfp8") {
            continue;
        }
        for cap_at in 4..h.len() {
            let cap = h[cap_at].iteration;
            if h[..=cap_at].iter().any(|c| c.pct <= TARGET) {
                break; // a solve would have stopped at the target
            }
            runs += 1;
            if mid(&h[..=cap_at]) {
                unguarded += 1;
            }
            let mut g = Guard::new(GuardConfig::for_last_iterate(true), TARGET);
            let mut end = 0;
            let mut limit = cap;
            for (i, c) in h.iter().enumerate() {
                if c.iteration > limit {
                    break;
                }
                end = i;
                g.record(c.iteration, c.pct);
                if c.pct <= TARGET || g.settled() {
                    break;
                }
                if c.iteration >= limit && g.extend(Limit::Iterations, c.iteration, 0.0, cap, None) {
                    limit = g.iteration_cap(cap);
                }
            }
            let r = g.finish(h[end].iteration, 0.0, false);
            if r.warning.is_some() {
                flagged += 1;
            }
            assert!(!mid(&h[..=end]) || r.warning.is_some(), "{source} {series} cap {cap}: ended at {} mid-spike unflagged", h[end].iteration);
        }
    }
    println!("{runs} capped runs: {unguarded} end mid-spike without the guard, {flagged} flagged with it");
    assert!(unguarded >= 10, "{unguarded}");
    assert!(flagged * 4 <= unguarded, "{flagged} flagged of {unguarded}");
}
