//! Replays one hand of a Play session from its settings, seed, hand number and the human's moves, and prints the
//! review of every human decision with the solves behind them (results/settled_root_2026-12-18: hand 10 of a
//! session whose flop reviews came from a one-iteration solve). theta plays again with the given settings; where its
//! new play leaves the stored line, the replay stops at the first human move the table no longer allows.
//!
//!   cargo run --profile fast-test -p theta-play --example replay_review -- '<settings JSON>' SEED HAND check,check,fold
//!
//! Moves: fold, check, call, rTO (a bet or raise to TO chips, a 200-chip big blind). The deal is the session's (seed,
//! hand number); the hands before it are stand-ins (a cash-style session starts every hand at full stacks). Blueprints
//! are solved into a temporary folder.

use theta_play::rules::Move;
use theta_play::session::{Session, Settings, HUMAN};

fn parse(m: &str) -> Move {
    match m.trim() {
        "fold" | "f" => Move::Fold,
        "check" | "x" => Move::Check,
        "call" | "c" => Move::Call,
        r if r.starts_with('r') => Move::RaiseTo(r[1..].parse().expect("rTO: chips")),
        other => panic!("not a move: {other}"),
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    if a.len() < 5 {
        eprintln!("usage: replay_review '<settings JSON>' SEED HAND MOVES");
        std::process::exit(2);
    }
    let settings: Settings = serde_json::from_str(&a[1]).expect("settings JSON");
    let seed: u64 = a[2].parse().expect("seed");
    let hand: u64 = a[3].parse().expect("hand");
    let moves: Vec<Move> = a[4].split(',').map(parse).collect();
    let dir = theta_runtime::tempdir::TempDir::new("replay-review");
    std::env::set_var("THETA_PLAY_DIR", &*dir);
    let mut s = Session::new(settings.clone(), seed).expect("session");
    s.deal().expect("deal");
    if hand > 1 {
        // Stand-ins for the hands before: only their count matters to the deal.
        let mut h = s.current.take().unwrap();
        h.finished = true;
        for n in 1..hand {
            let mut x = h.clone();
            x.number = n;
            s.hands.push(x);
        }
        s.deal().expect("deal");
    }
    let mut stopped = None;
    for mv in moves {
        let h = s.current.as_ref().unwrap();
        if h.finished || h.table.to_act != Some(HUMAN) {
            stopped = Some(format!("the hand left the stored line before {mv:?}"));
            break;
        }
        if h.table.clone().apply(mv).is_err() {
            stopped = Some(format!("{mv:?} is not legal on the replayed line"));
            break;
        }
        s.act(mv).expect("act");
    }
    let h = s.current.as_ref().unwrap();
    let out = serde_json::json!({
        "settings": settings, "seed": seed, "hand": h.number, "ante": s.settings.ante_text(),
        "log": h.table.log, "stopped": stopped,
        // Every postflop solve: (street, ms, iterations, exploitability % of the pot).
        "solves": h.solve_ms,
        "decisions": h.human.iter().map(|d| serde_json::json!({
            "street": d.street, "line": d.line, "combo": d.combo, "chosen": d.chosen_label, "verdict": d.verdict,
            "settled": d.settled, "movement_pp": d.movement_pp, "ev_loss_bb": d.ev_loss_bb, "counted_loss_bb": d.counted_loss_bb,
            "source": d.source,
            "actions": d.actions.iter().map(|x| serde_json::json!({"action": x.action, "frequency": x.frequency, "ev_bb": x.ev_bb})).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "stats": theta_play::stats(&s),
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
