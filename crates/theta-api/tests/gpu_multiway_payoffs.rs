//! 3-player solves under theta-preflop's own valuations (ICM, tournament ICM, progressive and plain knockouts, satellite,
//! FGS) on the 3-way GPU kernel (results/3way_icm_gpu_2026-12-24). theta-postflop's tests build such payoffs from
//! theta-payout; FGS, which plays the next hands, exists only here.
//!
//! The spots: river Ks8d4c7h2s, pot 9, stacks 40 / 25 / 60 (side pots), three seats out of the hand; no ante in the pot
//! named, FGS's next hands with a 1 bb big blind, 0.5 small blind and a big-blind ante of 1.
#![cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]

use serde_json::{json, Value};

fn models() -> Vec<(&'static str, Value)> {
    let payouts = json!([40, 25, 15, 10, 6, 4]);
    let field: Vec<u32> = (0..18).map(|i| 15 + 7 * i).collect();
    vec![
        ("icm", json!({"model": "icm", "payouts": payouts})),
        ("pko", json!({"model": "icm", "payouts": payouts, "bounty": {"type": "progressive", "bounties": [12, 4, 7, 5, 5, 9]}})),
        ("knockout", json!({"model": "icm", "payouts": payouts, "bounty": {"type": "knockout", "amount": 6}})),
        ("satellite", json!({"model": "satellite", "seats": 3, "seat_value": 50})),
        ("mtt_icm", json!({"model": "mtt_icm", "payouts": [250, 170, 120, 90, 70, 55, 45, 36, 30, 26, 23, 20], "other_stacks": field})),
        ("fgs", json!({"model": "fgs", "payouts": payouts, "depth": 1})),
        ("fgs_pko", json!({"model": "fgs", "payouts": payouts, "depth": 1, "bounty": {"type": "progressive", "bounties": [12, 4, 7, 5, 5, 9]}})),
    ]
}

/// `device`'s arguments for one model. Preflop order LJ HJ CO BTN SB BB; SB, BB and CO see the flop.
fn spot(equity: &Value, device: &str) -> Value {
    json!({"board": "Ks8d4c7h2s", "pot": 9, "iterations": 300, "check_every": 300, "threads": 2, "device": device, "compress": false,
        "table_stacks": [20, 45, 60, 110, 40, 25], "blinds": {"big_blind": 1, "small_blind": 0.5, "ante": 1}, "equity": equity,
        "players": [{"name": "SB", "stack": 40, "seat": 4, "range": "AA,KK,88,AK,KQ,KJ,QJ,JT,T9s"},
            {"name": "BB", "stack": 25, "seat": 5, "range": "KQ,KT,87s,76s,A8s,QJ,JT,44"},
            {"name": "CO", "stack": 60, "seat": 2, "range": "AK,AQ,K9s,88,77,JT,T9s,A5s"}],
        "bets": {"bet": [50], "raise": [100], "allin": true}})
}

/// One iteration on the device from the CPU's state against the CPU's own next one: every decision's regrets.
/// (On CubeCL directly, so that software Vulkan, whose double-float the solver refuses, runs it in compensated f32.)
#[cfg(feature = "gpu-cubecl")]
#[test]
fn every_valuation_steps_as_on_the_cpu() {
    use theta_postflop::gpu_multiway_cubecl::GpuMultiwayCubecl;
    use theta_postflop::gpu_multiway_plan as plan;
    use theta_postflop::multiway::{showdown::Kind, solver::Game};
    let client = match theta_postflop::gpu_cubecl::device() {
        Ok((c, _)) => c,
        Err(e) => {
            assert_ne!(std::env::var("THETA_GPU_TEST").as_deref(), Ok("1"), "no device: {e}");
            eprintln!("skipped: {e}");
            return;
        }
    };
    let df = theta_postflop::gpu_multiway_route::gpu_refusal(&game(&models()[0].1)).is_none();
    fn game(equity: &Value) -> Game {
        let p = theta_api::postflop::multiway::parse(&spot(equity, "cpu")).unwrap();
        Game::new_with(p.cfg, &p.ranges, &p.payoff, Kind::Fast, 1 << 30, Some(false)).unwrap()
    }
    for (name, equity) in models() {
        for at in [0, 1, 10, 100] {
            let mut g = game(&equity);
            assert!(plan::any_pairs(&g), "{name}: the opponents' order should matter");
            (0..at).for_each(|_| g.iterate());
            let state = |g: &Game| {
                let p = plan::build(g).unwrap();
                let mut r = vec![0f32; p.state_len as usize];
                plan::gather_state(g, &p, &mut r, &mut vec![0f32; p.state_len as usize]);
                r
            };
            let mut s = GpuMultiwayCubecl::with_options(client.clone(), &g, df).unwrap();
            s.iterate(1).unwrap();
            let mut d = game(&equity);
            s.write_back(&mut d).unwrap();
            g.iterate();
            let (cpu, gpu) = (state(&g), state(&d));
            let top = cpu.iter().fold(0f32, |m, x| m.max(x.abs())) as f64;
            let worst = cpu.iter().zip(&gpu).fold(0f64, |m, (a, b)| m.max((*a as f64 - *b as f64).abs())) / top;
            eprintln!("{name} step {at}: regrets within {worst:.2e} of the largest (double-float {df})");
            assert!(top > 0.0 && worst < if df { 1e-5 } else { 1e-4 }, "{name} step {at}: {worst:.2e}");
        }
    }
}

/// The operation with `device: gpu`: on a GPU the CPU's EVs, without one the reason; `auto` stays on the CPU and says so.
#[test]
fn the_operation_runs_tournament_payoffs_on_the_gpu() {
    let call = |a: Value| theta_api::call("postflop_solve_multiway", &a).unwrap().json;
    let num = |v: &Value| v.as_f64().unwrap();
    for (name, equity) in models() {
        let gpu = call(spot(&equity, "gpu"));
        let note = gpu["run"]["device_note"].as_str().unwrap_or("");
        if gpu["run"]["device"] != "gpu" {
            assert!(!note.is_empty() && !note.contains("chip EV"), "{name}: {}", gpu["run"]);
            eprintln!("{name}: no GPU here ({})", note.lines().next().unwrap_or(""));
            return;
        }
        let cpu = call(spot(&equity, "cpu"));
        for p in 0..3 {
            let ev = |r: &Value| num(&r["players"][p]["ev"]);
            // $: the prize pool is about 100, the pot worth one or two.
            assert!((ev(&gpu) - ev(&cpu)).abs() < 0.01, "{name} player {p}: EV {} on the GPU, {} on the CPU", ev(&gpu), ev(&cpu));
        }
        // (This tree is under the size `auto` asks for anyway: `auto_keeps_a_large_icm_tree_on_the_cpu`.)
        let auto = call(spot(&equity, "auto"));
        assert_eq!(auto["run"]["device"], "cpu", "{name}: {}", auto["run"]);
        assert!(auto["run"]["device_note"].as_str().unwrap().starts_with("auto: "), "{}", auto["run"]);
        eprintln!("{name}: {} EVs as the CPU's", gpu["run"]["gpu_kernel"]);
    }
}

/// A turn tree above `auto`'s smallest (10,000 decisions on CUDA): chip EV goes to the GPU, ICM stays on the CPU and says why.
#[test]
fn auto_keeps_a_large_icm_tree_on_the_cpu() {
    let run = |equity: Value| {
        let a = json!({"board": "Qh9c5d2s", "pot": 12, "iterations": 1, "check_every": 1, "device": "auto", "compress": false, "equity": equity,
            "others": [20, 45, 110],
            "players": [{"name": "SB", "stack": 60, "range": "QQ,JT,A9s"}, {"name": "BB", "stack": 60, "range": "99,KQ,T8s"}, {"name": "CO", "stack": 60, "range": "AQ,55,KJs"}],
            "bets": {"turn": {"bet": [66], "raise": [], "allin": true}, "river": {"bet": [75], "raise": [], "allin": true}}, "cap": 2});
        theta_api::call("postflop_solve_multiway", &a).unwrap().json
    };
    let chips = run(json!({"model": "chip_ev"}));
    let icm = run(json!({"model": "icm", "payouts": [40, 25, 15, 10, 6, 4]}));
    assert!(chips["action_nodes"].as_u64().unwrap() >= 10_000, "{}", chips["action_nodes"]);
    assert_eq!(icm["run"]["device"], "cpu", "{}", icm["run"]);
    if chips["run"]["device"] == "gpu" {
        assert!(icm["run"]["device_note"].as_str().unwrap().contains("ICM, bounties or FGS"), "{}", icm["run"]);
    }
    eprintln!("auto, {} decisions: chip EV {}, ICM {}", chips["action_nodes"], chips["run"], icm["run"]);
}
