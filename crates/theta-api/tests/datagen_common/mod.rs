//! Shared by the data-fleet tests: outputs that keep every rule of the validator without a solve, records and their lines.
#![allow(dead_code)]

use theta_api::datagen::arrays;
use theta_api::datagen::blocks::Blocks;
use theta_api::datagen::inputs::Inputs;
use theta_api::datagen::labels::{Built, Labels};
use theta_api::datagen::mixes::{self, Mix};
use theta_api::datagen::record::{self, validate_line, Expect, Record, Refusal};
use theta_api::datagen::solve::{Decision, Outputs, PlayerOut, Solved, SolvedWith};

pub const GIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// A solver id that is listed under label version 1.
pub fn listed_solver() -> String {
    Labels::builtin().versions[0].solvers[0].solver.clone()
}

/// A program of a clean checkout whose solver is listed.
pub fn built() -> Built {
    Built { version: "0.1.0".into(), git: GIT.into(), clean: true, solver: listed_solver(), target: "test".into(), cpu: "".into(), features: "".into(), compiler: "rustc".into() }
}

/// Tests run in HRC mode (.cargo/config.toml); records are made with the fixed rules.
pub fn fixed_rules() {
    theta_runtime::compat::set(theta_runtime::compat::Compat::Fixed);
}

pub fn blocks() -> &'static Blocks {
    Blocks::builtin()
}

pub fn mix(id: u32) -> &'static Mix {
    mixes::find(mixes::builtin(), id).unwrap()
}

/// Outputs that keep every rule: everyone checks to the next card; the first player's hands are worth `value` more than an
/// even share of the pot and the last one's `value` less (so chips still add up), the best responses half the target above
/// them (`converged`), or three times the target.
pub fn fake_outputs(i: &Inputs, value: f64, converged: bool) -> Outputs {
    let order = arrays::unblocked_combos(&arrays::board_cards(&i.board).unwrap());
    let (n, k) = (order.len(), i.players.len());
    let weights = i.solver_weights().unwrap();
    let prizes = i.payoff.kind != "chip";
    let even = if prizes { 0.0 } else { i.pot_bb / k as f64 };
    let pct = i.solver.target_pct * if converged { 0.5 } else { 3.0 };
    let gain = pct / 100.0 * i.pot_bb;
    let of = |p: usize, x: f64| arrays::f32s_of(&order.iter().map(|&c| if weights[p][c] > 0.0 { x } else { f64::NAN }).collect::<Vec<_>>());
    let ev = |p: usize| even + if p == 0 { value } else if p == k - 1 { -value } else { 0.0 };
    let players = (0..k)
        .map(|p| PlayerOut {
            ev: of(p, ev(p)),
            checkdown: of(p, even),
            br: Some(of(p, ev(p) + gain)),
            snap: Some(of(p, ev(p))),
            chip_ev: prizes.then(|| of(p, ev(p))),
            ev_total: ev(p),
            checkdown_total: even,
            gain,
        })
        .collect();
    let decisions = (0..k)
        .map(|p| Decision {
            line: vec!["c"; p].join(":"),
            player: p,
            actions: vec!["c".into()],
            strategy: arrays::u16s(&order.iter().map(|&c| if weights[p][c] > 0.0 { 65_535 } else { 0 }).collect::<Vec<u16>>()),
            action_ev: of(p, ev(p)),
        })
        .collect();
    let s = &i.solver;
    Outputs {
        level: "combo".into(),
        combo_order: "theta-cards-v1".into(),
        n,
        players,
        decisions,
        solved_with: SolvedWith {
            rules: s.rules.clone(),
            algorithm: s.algorithm.clone(),
            averaging: s.averaging,
            storage: s.storage.clone(),
            rounding: s.rounding.clone(),
            suits_reduced: false,
            rivers_merged: false,
            bunching: i.bunching.method.clone(),
        },
        exploitability_pct: pct,
        curve: vec![(20, 3.0 * pct), (40, pct)],
        iterations: 40,
        converged,
        stalled: false,
        snap_iteration: 20,
        seconds: 1.0,
        peak_rss_bytes: None,
        tree_bytes: None,
    }
}

pub fn fake_solved(i: &Inputs, value: f64, converged: bool) -> Solved {
    Solved { outputs: fake_outputs(i, value, converged), device: "cpu", gpu_refused: None, gpu_sums: None }
}

/// The record of these inputs (block from the number, slot 0 of 1).
pub fn record_of(mx: &Mix, n: u64, inputs: Inputs) -> Record {
    let outputs = fake_outputs(&inputs, 0.0, true);
    Record {
        schema: record::SCHEMA,
        requires: inputs.requires(),
        mix: mx.id(),
        mix_sha256: mx.entry.sha256.clone(),
        n,
        block: blocks().block_of(n),
        slot: 0,
        of: 1,
        tags: mx.tags.clone(),
        inputs,
        outputs: Some(outputs),
        error: None,
        code: built(),
        label_version: mx.label_version,
        device: "cpu".into(),
        gpu_refused: None,
        gpu_sums: None,
        gpu_kernel: None,
        machine: "test".into(),
        started: 1.0,
        finished: 2.0,
        imported: None,
        sha256: String::new(),
    }
}

/// A valid record of mix `m` for number `n`.
pub fn good_record(m: u32, n: u64) -> Record {
    record_of(mix(m), n, Inputs::new(mix(m), n).unwrap())
}

pub fn line(r: &Record) -> String {
    record::to_line(r).unwrap()
}

/// A line edited as JSON with its checksum made again: what a faulty or a later writer would write.
pub fn edited(r: &Record, f: impl FnOnce(&mut serde_json::Value)) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&line(r)).unwrap();
    v.as_object_mut().unwrap().shift_remove("sha256");
    f(&mut v);
    let open = v.to_string();
    let sum = mixes::sha256_hex(open.as_bytes());
    format!("{},\"sha256\":\"{sum}\"}}", open.strip_suffix('}').unwrap())
}

pub fn check_line(l: &str, expect: &Expect) -> Result<record::Valid, Refusal> {
    validate_line(l, mixes::builtin(), blocks(), expect)
}

pub fn check(r: &Record, expect: &Expect) -> Result<record::Valid, Refusal> {
    check_line(&line(r), expect)
}

pub fn refusal(r: &Record, expect: &Expect) -> &'static str {
    check(r, expect).map(|_| ()).unwrap_err().code()
}
