//! 3-player solves under theta-preflop's own valuations (ICM, tournament ICM, progressive and plain knockouts, satellite,
//! FGS) on the 3-way GPU kernel (results/3way_icm_gpu_2026-12-24). theta-postflop's tests build such payoffs from
//! theta-payout; FGS, which plays the next hands, exists only here.
//!
//! The spots: river Ks8d4c7h2s, pot 9, stacks 40 / 25 / 60 (side pots), three seats out of the hand; no ante in the pot
//! named, FGS's next hands with a 1 bb big blind, 0.5 small blind and a big-blind ante of 1.
#![cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]

use serde_json::{json, Value};

/// What a folded player holds.
const FOLDS: &str =
    "22-66,A2s-A9s,K2s-K9s,Q2s+,J2s+,T2s+,92s+,82s+,72s+,62s+,52s+,42s+,32s,A2o-ATo,K2o+,Q2o+,J2o+,T2o+,92o+,82o+,72o+,62o+,52o+,42o+,32o";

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
        "table_stacks": [20, 45, 60, 110, 40, 25], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "regular", "equity": equity,
        "players": [{"name": "SB", "stack": 40, "seat": 4, "range": "AA,KK,88,AK,KQ,KJ,QJ,JT,T9s"},
            {"name": "BB", "stack": 25, "seat": 5, "range": "KQ,KT,87s,76s,A8s,QJ,JT,44"},
            {"name": "CO", "stack": 60, "seat": 2, "range": "AK,AQ,K9s,88,77,JT,T9s,A5s"}],
        "bets": {"bet": [50], "raise": [100], "allin": true}})
}

/// One iteration on the device from the CPU's state against the CPU's own next one: every decision's regrets. Without
/// bunching and with three folded players' cards modelled.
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
    let folds = theta_postflop::range::Range::parse(FOLDS).unwrap();
    let board = theta_postflop::cards::parse_board("Ks8d4c7h2s").unwrap();
    let method = theta_postflop::bunching::BunchingMethod::Marginal;
    let tables = theta_postflop::bunching::Bunching::build(&vec![folds; 3], &board, method, theta_postflop::bunching::Counting::Auto).unwrap();
    fn game(equity: &Value) -> Game {
        let p = theta_api::postflop::multiway::parse(&spot(equity, "cpu")).unwrap();
        Game::new_with(p.cfg, &p.ranges, &p.payoff, Kind::Fast, 1 << 30, Some(false)).unwrap()
    }
    for (name, equity, bunched) in models().into_iter().flat_map(|(n, e)| [(n, e.clone(), false), (n, e, true)]) {
        for at in [0, 1, 10, 100] {
            let make = || {
                let mut g = game(&equity);
                if bunched {
                    g.set_bunching(3, &|dead| tables.rho_mask(dead)).unwrap();
                }
                g
            };
            let mut g = make();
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
            let mut d = make();
            s.write_back(&mut d).unwrap();
            g.iterate();
            let (cpu, gpu) = (state(&g), state(&d));
            let top = cpu.iter().fold(0f32, |m, x| m.max(x.abs())) as f64;
            let worst = cpu.iter().zip(&gpu).fold(0f64, |m, (a, b)| m.max((*a as f64 - *b as f64).abs())) / top;
            eprintln!("{name}{} step {at}: regrets within {worst:.2e} of the largest (double-float {df})", if bunched { " with bunching" } else { "" });
            assert!(top > 0.0 && worst < if df { 1e-5 } else { 1e-4 }, "{name} step {at}: {worst:.2e}");
        }
    }
}

/// The operation with `device: gpu`: on a GPU the CPU's EVs, without one the reason; `auto` keeps a tree this small on the CPU and says so.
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
        let auto = call(spot(&equity, "auto"));
        assert_eq!(auto["run"]["device"], "cpu", "{name}: {}", auto["run"]);
        assert!(auto["run"]["device_note"].as_str().unwrap().contains("not measured on this machine"), "{}", auto["run"]);
        eprintln!("{name}: {} EVs as the CPU's", gpu["run"]["gpu_kernel"]);
    }
}

/// Tournament payouts with bunching, through the operation, the folds from the charts: every device's answer has the weights in it. A GPU's EVs
/// are the CPU's; a solve that stays on the CPU is the CPU's to the bit and says why, never for the bunching; `gpu_only` is an error there.
#[test]
fn tournament_payoffs_with_bunching_are_never_solved_without_the_weights() {
    let ask = |equity: &Value, device: &str, bunched: bool| {
        let mut a = spot(equity, device);
        // Few iterations: between 30 and 100 this spot is unsettled, and the CPU's own EVs move by up to 0.038 when the bounty moves by 1e-5
        // (knockout, RTX 4090 at 50: 0.029 from the CPU; both 0.00000 at 10 and 0.0001 at 1000).
        a["iterations"] = json!(10);
        a["check_every"] = json!(10);
        if bunched {
            a["bunching"] = json!({"default": "8max", "in_pot": ["CO", "SB", "BB"], "depth_bb": 40});
        }
        theta_api::call("postflop_solve_multiway", &a).map(|r| r.json)
    };
    let evs = |r: &Value| (0..3).map(|p| r["players"][p]["ev"].as_f64().unwrap()).collect::<Vec<_>>();
    for (name, equity) in models() {
        let (cpu, plain) = (ask(&equity, "cpu", true).unwrap(), ask(&equity, "cpu", false).unwrap());
        assert_ne!(evs(&cpu), evs(&plain), "{name}: the weights should move this spot");
        let apart = |r: &Value| evs(r).iter().zip(evs(&cpu)).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
        let far = apart(&plain);
        for device in ["gpu", "auto", "gpu_only"] {
            let r = match ask(&equity, device, true) {
                Ok(r) => r,
                Err(e) => {
                    assert!(device == "gpu_only" && !e.contains("bunching") && !e.contains("failed during the solve"), "{name} {device}: {e}");
                    continue;
                }
            };
            assert_eq!(r["bunching"]["method"], "marginal", "{name} {device}: {}", r["bunching"]);
            // (A kernel that broke is not one that refused.)
            assert!(r["run"]["gpu_failure"].is_null(), "{name} {device}: {}", r["run"]);
            if r["run"]["device"] == "gpu" {
                let near = apart(&r);
                eprintln!("{name} {device}: within {near:.5} of the CPU, without the weights {far:.5}");
                assert!(device != "auto" && near < 0.001 && far > 10.0 * near, "{name} {device}: {near} from the CPU, without the weights {far}");
            } else {
                let note = r["run"]["device_note"].as_str().unwrap_or("");
                // auto's choice names what was not measured, bunching with it; a refusal must have another reason.
                let chosen = device == "auto" && note.contains("is not measured on this machine");
                assert!(device != "gpu_only" && !note.is_empty() && (chosen || !note.contains("bunching")), "{name} {device}: {}", r["run"]);
                assert_eq!(evs(&r), evs(&cpu), "{name} {device}");
            }
        }
        eprintln!("{name}: without the weights {far:.5} away");
    }
}

/// A turn tree of 10,000 decisions without a tuning file: the default (the GPU from 3,000 on NVIDIA, the CPU elsewhere) is the same
/// under chip EV and ICM, and each note says that the class was not measured.
#[test]
fn auto_takes_a_large_tree_by_the_default_under_every_payoff() {
    let run = |equity: Value| {
        let a = json!({"board": "Qh9c5d2s", "pot": 12, "ante": 0, "iterations": 1, "check_every": 1, "device": "auto", "compress": false, "equity": equity,
            "others": [20, 45, 110],
            "players": [{"name": "SB", "stack": 60, "range": "QQ,JT,A9s"}, {"name": "BB", "stack": 60, "range": "99,KQ,T8s"}, {"name": "CO", "stack": 60, "range": "AQ,55,KJs"}],
            "bets": {"turn": {"bet": [66], "raise": [], "allin": true}, "river": {"bet": [75], "raise": [], "allin": true}}, "cap": 2});
        theta_api::call("postflop_solve_multiway", &a).unwrap().json
    };
    let chips = run(json!({"model": "chip_ev"}));
    let icm = run(json!({"model": "icm", "payouts": [40, 25, 15, 10, 6, 4]}));
    assert!(chips["action_nodes"].as_u64().unwrap() >= 10_000, "{}", chips["action_nodes"]);
    assert_eq!(icm["run"]["device"], chips["run"]["device"], "{}", icm["run"]);
    for r in [&chips["run"], &icm["run"]] {
        let note = r["device_note"].as_str().unwrap_or("");
        assert!(!note.is_empty(), "{r}");
        if r["device"] == "gpu" {
            assert!(note.starts_with("auto chose the GPU") && note.contains("not measured on this machine"), "{r}");
        }
    }
    eprintln!("auto, {} decisions: chip EV {}, ICM {}", chips["action_nodes"], chips["run"], icm["run"]);
}

/// The folded players of the operation's `bunching` argument: LJ, HJ and BTN, each with a wide folding range.
fn folded() -> Value {
    let seats: Vec<Value> = ["LJ", "HJ", "BTN"].iter().map(|seat| json!({"seat": seat, "range": FOLDS})).collect();
    json!({"folded": seats})
}

/// With bunching, under every valuation: `device: gpu` gives the CPU's EVs, which are not those without bunching.
#[test]
fn the_operation_runs_tournament_payoffs_with_bunching_on_the_gpu() {
    let call = |a: Value| theta_api::call("postflop_solve_multiway", &a).unwrap().json;
    let ev = |r: &Value, p: usize| r["players"][p]["ev"].as_f64().unwrap();
    for (name, equity) in models() {
        let with = |device: &str, b: Value| {
            let mut a = spot(&equity, device);
            a["bunching"] = b;
            call(a)
        };
        let gpu = with("gpu", folded());
        assert_eq!(gpu["bunching"]["method"], "marginal", "{}", gpu["bunching"]);
        if gpu["run"]["device"] != "gpu" {
            let note = gpu["run"]["device_note"].as_str().unwrap_or("");
            assert!(!note.is_empty() && !note.contains("bunching"), "{name}: {}", gpu["run"]);
            eprintln!("{name}: no GPU here ({})", note.lines().next().unwrap_or(""));
            return;
        }
        let (cpu, none) = (with("cpu", folded()), with("cpu", json!("none")));
        let near = (0..3).map(|p| (ev(&gpu, p) - ev(&cpu, p)).abs()).fold(0.0, f64::max);
        let far = (0..3).map(|p| (ev(&none, p) - ev(&cpu, p)).abs()).fold(0.0, f64::max);
        eprintln!("{name} with bunching: the GPU's EVs within {near:.5}, without bunching {far:.5}");
        assert!(near < 0.01 && far > 2.0 * near, "{name}: {near} from the CPU, no bunching {far}");
    }
}

/// `exact` and `separable` are 2-player methods: a 3-way solve uses `marginal` for them on every device, and says so.
#[test]
fn other_bunching_methods_are_answered_with_the_marginal_one() {
    let call = |method: &str, device: &str| {
        let mut a = spot(&models()[0].1, device);
        a["iterations"] = json!(20);
        a["check_every"] = json!(20);
        a["bunching"] = folded();
        a["bunching"]["method"] = json!(method);
        theta_api::call("postflop_solve_multiway", &a).unwrap().json
    };
    for device in ["cpu", "gpu"] {
        let marginal = call("marginal", device);
        for method in ["exact", "separable"] {
            let r = call(method, device);
            assert_eq!(r["bunching"]["method"], "marginal", "{method} on {device}: {}", r["bunching"]);
            assert_eq!(r["players"], marginal["players"], "{method} on {device}");
        }
    }
}
