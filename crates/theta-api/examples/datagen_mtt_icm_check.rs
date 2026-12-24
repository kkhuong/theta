//! Checks and times the ICM draw's spots (mix 6): each spot is solved the way a worker solves it (`datagen::solve`), and its
//! labels are held against the study solver's own answer to the same spot (`postflop_solve` with the whole field as
//! `mtt_icm`, which builds its payoffs by another route: the preflop engine's equity models). One JSON line per spot.
//! Nothing is kept as data: the numbers come from the reserved accuracy range. results/datagen_mtt_icm_2026-12-23.
//!
//!   RAYON_NUM_THREADS=1 cargo run --profile fast-test -p theta-api --example datagen_mtt_icm_check -- grid 0/4
//!   ... -- safe 0/4      near-safe satellites and big fields, both ways round
//!   ... -- worth         what valuing the field costs, without a solve
//!   ... -- sweep [6|8]   20,000 draws of a mix: how little a pot can be worth, how many spots are refused for it, and how much
//!                        losing the stack costs next to it
//!   ... -- stake 0/4     invented spots (mix 8) solved by how much losing the stack costs next to the pot, a decade at a time
//!
//! `K/N` takes every N-th case from K on: run N processes with one thread each. `--cost` leaves the direct solve out;
//! `--target T` stops both solves at T % of the pot (default: the mix's own, and 0.1 for the direct one).

use serde_json::{json, Value};
use theta_api::datagen::inputs::Inputs;
use theta_api::datagen::{arrays, mixes, record, solve};
use theta_postflop::realize::FlopDevice;
use theta_runtime::os::process_cpu_seconds;

/// Inside the reserved range 9,000,000-9,099,999 (datagen/blocks.json), clear of the pilot's and the eval sets' numbers.
const FIRST: u64 = 9_060_000;
const STAGES: [&str; 9] = ["early", "middle", "approach", "bubble", "in_money", "deep", "tables_3_2", "final_table", "heads_up"];
/// Effective stack behind, bb.
const DEPTHS: [(&str, f64, f64); 4] = [("short", 8.0, 14.0), ("middle", 20.0, 30.0), ("deep", 40.0, 60.0), ("100bb", 90.0, 120.0)];
const TEXTURES: [&str; 4] = ["rainbow", "two-tone", "monotone", "paired"];

fn texture(board: &str) -> &'static str {
    let b = board.as_bytes();
    let (r, s) = ([b[0], b[2], b[4]], [b[1], b[3], b[5]]);
    if r[0] == r[1] || r[1] == r[2] || r[0] == r[2] {
        "paired"
    } else if s[0] == s[1] && s[1] == s[2] {
        "monotone"
    } else if s[0] == s[1] || s[1] == s[2] || s[0] == s[2] {
        "two-tone"
    } else {
        "rainbow"
    }
}

/// The first spot of mix 6 with this stage, depth, flop and side covering.
fn find(stage: &str, depth: usize, flop: &str, covering: &str) -> (u64, Inputs) {
    let mix = mixes::find(mixes::builtin(), 6).expect("mix 6");
    let draw = mix.draw.as_ref().expect("a drawn mix");
    let (_, lo, hi) = DEPTHS[depth];
    for n in FIRST..FIRST + 40_000 {
        let s = draw.draw(n);
        let c = s.v3.as_ref().expect("int-v3");
        let eff = s.spr_centi as f64 * s.pot_bb as f64 / 100.0;
        if c.stage == stage && (lo..=hi).contains(&eff) && c.covering == covering && texture(&s.board) == flop {
            return (n, Inputs::new(mix, &s).expect("inputs"));
        }
    }
    panic!("no {stage} spot at {lo}-{hi} bb on a {flop} flop with {covering} covering");
}

/// What losing the pot and the effective stack costs a player beyond losing the pot, in pots (of what the pot is worth to that
/// player): the larger of the two players'.
fn stake(icm: &theta_postflop::realize::FlopIcm, pot: f64) -> f64 {
    let w = icm.worth(pot).expect("numbers");
    let eff = icm.behind[0].min(icm.behind[1]);
    let of = |p: usize| {
        let mut end = icm.behind.to_vec();
        end[p] -= eff;
        end[1 - p] += pot + eff;
        let v = theta_payout::mtt_de::equities_less(&icm.payouts, &[end], &icm.others, w[p].base).expect("equities")[0][p];
        (w[p].lose - v) / w[p].swing
    };
    of(0).max(of(1))
}

fn weighted(order: &[usize], w: &[f32], v: impl Fn(usize) -> f64) -> f64 {
    let (mut num, mut den) = (0.0, 0.0);
    for (k, &c) in order.iter().enumerate() {
        num += w[c] as f64 * v(k);
        den += w[c] as f64;
    }
    num / den
}

/// `postflop_solve` of the inputs' spot; `bets` false: the check-down.
fn direct(i: &Inputs, accuracy: f64, bets: bool) -> Result<(Value, Value), String> {
    let w = i.solver_weights()?;
    let stacks = i.payoff.stacks_bb.clone().expect("ICM");
    let icm = i.flop_icm()?.expect("ICM");
    let street = |b: &str| if bets { json!({"bet": b, "raise": "a"}) } else { json!({"bet": "", "raise": ""}) };
    let args = json!({
        "board": i.board, "pot": i.pot_bb, "stack": i.eff_stack_bb(), "chip_unit": 0.01, "cap": i.tree.cap,
        "oop_range": {"combos": w[0]}, "ip_range": {"combos": w[1]},
        "bets": {"flop": street("33,a"), "turn": street("75,a"), "river": street("a")},
        "equity": {"model": "mtt_icm", "method": "de", "payouts": icm.payouts, "other_stacks": icm.others},
        "table": {"stacks": [stacks[0], stacks[1]]},
        "accuracy": accuracy, "max_iterations": if bets { 3000 } else { 10 }, "device": "cpu", "cache": false, "handle": "direct",
    });
    let solved = theta_api::call("postflop_solve", &args)?.json;
    let node = theta_api::call("postflop_node", &json!({"handle": "direct", "line": "", "hands": true}))?.json;
    theta_api::call("postflop_close", &json!({"handle": "direct"}))?;
    Ok((solved, node))
}

/// The record's labels against the direct solve's $ EVs, per player, in % of the pot (chips of that player's swing).
fn compare(i: &Inputs, o: &solve::Outputs, accuracy: f64) -> Result<Value, String> {
    let order = arrays::unblocked_combos(&arrays::board_cards(&i.board)?);
    let w = i.solver_weights()?;
    let ((solved, node), (_, down)) = (direct(i, accuracy, true)?, direct(i, accuracy, false)?);
    let mut out = json!({"direct_iterations": solved["iterations"], "direct_exploitability_pct": solved["exploitability_pct"],
        "pot_value_ratio": solved["pot_value"].as_f64().unwrap_or(f64::NAN) / ((i.payoff.swing[0] + i.payoff.swing[1]) / 2.0)});
    for (p, who) in ["oop", "ip"].into_iter().enumerate() {
        let (lose, swing) = (i.payoff.lose[p], i.payoff.swing[p]);
        let pct = |v: &Value, k: usize| (v["players"][who]["hand_ev"][order[k]].as_f64().unwrap_or(f64::NAN) - lose) / swing * 100.0;
        let get = |s: &str| arrays::to_f32s(s).map(|v| v.into_iter().map(|x| x as f64 / i.pot_bb * 100.0).collect::<Vec<f64>>());
        let (ev, cd, br) = (get(&o.players[p].ev)?, get(&o.players[p].checkdown)?, get(o.players[p].br.as_ref().expect("br"))?);
        let gain = solved["gain"][who].as_f64().unwrap_or(f64::NAN) / swing * 100.0;
        let worst = |v: &dyn Fn(usize) -> f64| (0..order.len()).filter(|&k| w[p][order[k]] >= 0.5).map(v).fold(0.0, f64::max);
        out[who] = json!({
            "ev_mean_abs_pct": weighted(&order, &w[p], |k| (ev[k] - pct(&node, k)).abs()),
            "ev_mean_pct": weighted(&order, &w[p], |k| ev[k] - pct(&node, k)),
            "ev_worst_pct": worst(&|k| (ev[k] - pct(&node, k)).abs()),
            "checkdown_worst_pct": worst(&|k| (cd[k] - pct(&down, k)).abs()),
            "record_gain_pct": weighted(&order, &w[p], |k| br[k] - ev[k]),
            "direct_gain_pct": gain,
        });
    }
    // How often out of position checks at the root, in the record and in the direct solve.
    let root = o.root.as_ref().expect("root");
    let s = arrays::to_u16s(&root.strategy)?;
    let check = weighted(&order, &w[0], |k| s[k] as f64 / 655.35);
    let actions = node["actions"].as_array().cloned().unwrap_or_default();
    out["root_first_action_pct"] = json!([root.actions, check, actions.first()]);
    out["same_actions"] = json!(actions.len() == root.actions.len());
    Ok(out)
}

fn report(name: Value, n: Option<u64>, i: &Inputs, with_direct: bool) {
    let args: Vec<String> = std::env::args().collect();
    let target = args.iter().position(|a| a == "--target").map(|k| args[k + 1].parse::<f64>().expect("--target T"));
    let c = i.context.as_ref().expect("v2");
    let mut row = json!({"case": name, "n": n, "stage": c.stage, "players_left": c.players_left, "seats": c.seats_taken,
        "board": i.board, "flop": texture(&i.board), "behind": i.behind_bb, "model": c.icm_model, "stack_source": c.stack_source,
        "swing": i.payoff.swing, "lose": i.payoff.lose});
    let t = process_cpu_seconds();
    match solve::solve_inputs_at(i, FlopDevice::Cpu, target.unwrap_or(i.solver.target_pct)) {
        Err(e) => row["refused"] = json!(e),
        Ok(s) => {
            row["cpu_seconds"] = json!(process_cpu_seconds() - t);
            row["seconds"] = json!(s.outputs.seconds);
            row["iterations"] = json!(s.outputs.iterations);
            row["converged"] = json!(s.outputs.converged);
            row["retried"] = json!(s.outputs.retried);
            row["exploitability_pct"] = json!(s.outputs.exploitability_pct);
            row["tree_mb"] = json!(s.outputs.tree_bytes.unwrap_or(0) as f64 / 1e6);
            row["valid"] = match record::check_outputs(i, &s.outputs, false) {
                Ok(()) => json!(true),
                Err(e) => json!(e.to_string()),
            };
            if with_direct {
                row["direct"] = compare(i, &s.outputs, target.unwrap_or(0.1)).unwrap_or_else(|e| json!({"error": e}));
            }
        }
    }
    println!("{row}");
}

/// A drawn spot moved into another tournament: `left` players for `prizes`, the two in the pot with `behind`.
fn moved(base: &Inputs, left: usize, prizes: Vec<f64>, behind: [f64; 2]) -> Inputs {
    let mut i = base.clone();
    let mut stacks = behind.to_vec();
    stacks.extend((0..left - 2).map(|k| 10.0 + (k * 53 % 60) as f64));
    let c = i.context.as_mut().expect("v2");
    let seats = (c.seats_taken as usize).min(left);
    c.players_left = left as u64;
    c.seats_taken = seats as u64;
    c.table_centi = stacks[..seats].iter().map(|x| (x * 100.0).round() as u64).collect();
    (c.stage, c.field_size, c.recipe, c.share_left_bp) = ("invented".into(), left as u64, "invented".into(), 10_000);
    i.behind_bb = behind.to_vec();
    (i.payoff.stacks_bb, i.payoff.players_left, i.payoff.ladder) = (Some(stacks), Some(left as u32), Some(prizes));
    let w = i.flop_icm().expect("stacks").expect("ICM").worth(i.pot_bb).expect("numbers");
    i.payoff.lose = w.map(|w| w.base + w.lose).to_vec();
    i.payoff.swing = w.map(|w| w.swing).to_vec();
    i
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let what = args.first().map(String::as_str).unwrap_or("grid");
    let (k, of) = args.iter().find_map(|a| a.split_once('/')).map_or((0, 1), |(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap()));
    let with_direct = !args.iter().any(|a| a == "--cost");
    let mine = |j: usize| j % of == k;
    match what {
        // Every stage at every depth, one spot with each side covering; the flops go round the four textures.
        "grid" => {
            let mut j = 0;
            for (d, depth) in DEPTHS.iter().enumerate() {
                for (s, stage) in STAGES.iter().enumerate() {
                    let side = usize::from(args.iter().any(|a| a == "--other-side"));
                    if mine(j) {
                        let covering = ["oop", "ip"][(s + d + side) % 2];
                        let (n, i) = find(stage, d, TEXTURES[(s + 2 * d + side) % 4], covering);
                        report(json!([depth.0, format!("{covering} covers")]), Some(n), &i, with_direct);
                    }
                    j += 1;
                }
            }
        }
        // Near-safe satellites, big fields and extreme covers, both ways round.
        "safe" => {
            let (_, base) = find("bubble", 0, "two-tone", "oop");
            let seats = |n: usize| vec![1.0; n];
            let steep: Vec<f64> = (0..300).map(|k| 1000.0 / (1.0 + k as f64)).collect();
            let cases: Vec<(&str, usize, Vec<f64>, [f64; 2])> = vec![
                ("satellite 150 left, 100 seats: 300 against 12 bb", 150, seats(100), [300.0, 12.0]),
                ("satellite 150 left, 100 seats: 12 against 300 bb", 150, seats(100), [12.0, 300.0]),
                ("satellite 150 left, 100 seats: 900 against 12 bb", 150, seats(100), [900.0, 12.0]),
                ("satellite 150 left, 100 seats: 12 against 1,100 bb", 150, seats(100), [12.0, 1100.0]),
                ("satellite 150 left, 100 seats: both safe, 400 against 500 bb", 150, seats(100), [400.0, 500.0]),
                ("satellite 9 left, 7 seats: 700 against 12 bb", 9, seats(7), [700.0, 12.0]),
                ("satellite 9 left, 7 seats: 12 against 700 bb", 9, seats(7), [12.0, 700.0]),
                ("satellite 101 left, 100 seats: 25 against 12 bb", 101, seats(100), [25.0, 12.0]),
                ("2,000 left, 300 paid, steep: 12 against 90 bb", 2000, steep.clone(), [12.0, 90.0]),
                ("2,000 left, 300 paid, steep: 5,000 against 12 bb", 2000, steep, [5000.0, 12.0]),
                ("2,000 left, 1,200 seats: 60 against 12 bb", 2000, seats(1200), [60.0, 12.0]),
                ("every place left pays the same", 50, seats(60), [30.0, 12.0]),
            ];
            for (j, (name, left, prizes, behind)) in cases.into_iter().enumerate() {
                if mine(j) {
                    report(json!(name), None, &moved(&base, left, prizes, behind), with_direct);
                }
            }
        }
        "worth" => {
            for stage in STAGES {
                let (n, i) = find(stage, 1, "rainbow", "oop");
                let icm = i.flop_icm().unwrap().unwrap();
                let t = std::time::Instant::now();
                icm.worth(i.pot_bb).unwrap();
                println!("{}", json!({"stage": stage, "n": n, "players_left": icm.others.len() + 2, "worth_seconds": t.elapsed().as_secs_f64(), "inputs_bytes": serde_json::to_string(&i).unwrap().len()}));
            }
        }
        "sweep" => {
            for id in [6u32, 8].into_iter().filter(|id| args.get(1).is_none_or(|a| *a == id.to_string())) {
                let draw = mixes::find(mixes::builtin(), id).expect("a mix").draw.as_ref().expect("a drawn mix");
                // Per stage: spots, refused, and each spot's smaller pot worth against its chip share of the prizes left.
                let mut by = std::collections::BTreeMap::<String, (usize, usize, Vec<f64>, Vec<f64>)>::new();
                for n in FIRST..FIRST + 20_000 {
                    let s = draw.draw(n);
                    let (icm, c) = (s.flop_icm().expect("ICM"), s.v3.as_ref().expect("int-v3"));
                    let pot = s.pot_bb as f64;
                    let w = icm.worth(pot).expect("numbers");
                    let left = icm.others.len() + 2;
                    let prize = |k: usize| icm.payouts.get(k).copied().unwrap_or(0.0);
                    let (low, high) = (0..left).map(prize).fold((f64::INFINITY, 0.0f64), |(l, h), x| (l.min(x), h.max(x)));
                    let chips: f64 = icm.others.iter().chain(&icm.behind).sum::<f64>() + pot;
                    let at_stake: f64 = (0..left).map(|k| prize(k) - low).sum();
                    let row = by.entry(c.stage.clone()).or_default();
                    row.0 += 1;
                    let least = w[0].swing.min(w[1].swing);
                    row.1 += usize::from(high <= low || least < theta_postflop::realize::MIN_POT_WORTH * (high - low));
                    row.2.push(least / (at_stake * pot / chips).max(f64::MIN_POSITIVE));
                    row.3.push(stake(&icm, pot));
                }
                for (stage, (spots, refused, mut share, mut stake)) in by {
                    share.sort_by(f64::total_cmp);
                    stake.sort_by(f64::total_cmp);
                    let q = |x: f64| share[((share.len() - 1) as f64 * x) as usize];
                    let s = |x: f64| stake[((stake.len() - 1) as f64 * x) as usize];
                    let over: Vec<usize> = (2..9).map(|d| stake.iter().filter(|&&r| r >= 10f64.powi(d)).count()).collect();
                    println!("{}", json!({"mix": id, "stage": stage, "spots": spots, "refused": refused, "pot_worth_over_chip_share": {"min": q(0.0), "p1": q(0.01), "p10": q(0.1), "p50": q(0.5)},
                        "stack_loss_in_pots": {"p50": s(0.5), "p90": s(0.9), "p99": s(0.99), "max": s(1.0)}, "spots_from_1e2_to_1e8": over}));
                }
            }
        }
        // Cheap spots (a monotone flop, ranges that treat suits alike), first cap only: does the solve still converge?
        "stake" => {
            let mix = mixes::find(mixes::builtin(), 8).expect("mix 8");
            let draw = mix.draw.as_ref().expect("a drawn mix");
            for d in (0..9).filter(|&d| mine(d)) {
                let (lo, hi) = (10f64.powi(d as i32), 10f64.powi(d as i32 + 1));
                let found = (FIRST..FIRST + 39_999).find_map(|n| {
                    let s = draw.draw(n);
                    if s.provenance.combo_noise || texture(&s.board) != "monotone" {
                        return None;
                    }
                    let r = stake(&s.flop_icm()?, s.pot_bb as f64);
                    (lo..hi).contains(&r).then_some((n, s, r))
                });
                let Some((n, s, r)) = found else {
                    println!("{}", json!({"case": format!("no spot from {lo:e} to {hi:e}")}));
                    continue;
                };
                let mut i = Inputs::new(mix, &s).expect("inputs");
                i.solver.retry_max_iterations = 0;
                report(json!({"stack_loss_in_pots": r}), Some(n), &i, false);
            }
        }
        other => panic!("{other:?}: grid, safe, worth, sweep or stake"),
    }
}
