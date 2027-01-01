//! Correctness: evaluators vs brute force, HU equivalence with theta-postflop, side pots, ICM sums,
//! bounties, rake and caps.

use serde_json::{json, Value};
use theta_postflop::cards::{combo_cards, parse_board};
use theta_api::postflop::multiway::parse;
use theta_postflop::multiway::payoff::code_of;
use theta_postflop::multiway::showdown::{Kind, Route, Terminal};
use theta_postflop::multiway::solver::{river_strengths, Game};
use theta_postflop::multiway::tree::{EndKey, UNIT};

/// Small deterministic generator.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn spot(equity: Value, stacks: [f64; 3], ranges: [&str; 3]) -> Value {
    json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": stacks[0], "range": ranges[0]},
            {"name": "B", "stack": stacks[1], "range": ranges[1]},
            {"name": "C", "stack": stacks[2], "range": ranges[2]},
        ],
        "others": [40, 25],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "equity": equity,
    })
}

const R1: &str = "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,K7s,T9s";
const R2: &str = "AA,KK,44,AK,KQ,KJ,QT,98s,87s,A2s,Q7s";
const R3: &str = "QQ,TT,22,AQ,KJ,QJ,JT,76s,54s,A4s,K4s,AJo";

/// Compare one evaluator against brute force at every end of a river tree, for random reaches.
fn check_evaluators(args: Value, expect_separable: Option<bool>) {
    let p = parse(&args).unwrap();
    let board = p.cfg.board.clone();
    let (strength, ns) = river_strengths(&board);
    let mut bm = 0u64;
    for &c in &board {
        bm |= 1 << c;
    }
    let g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    let hands = &g.ctx.hands;
    // The reaches drawn in the order one loop drew them (end by end, traverser by traverser), then the ends checked on
    // every core: the same inputs as one thread, a fraction of the time (this check was among the suite's slowest).
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut jobs = vec![];
    for (pay, folded) in g.ctx.payoffs.iter().zip(&g.ctx.folded) {
        for trav in 0..3 {
            let reach: Vec<Vec<f32>> = hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.15 { 0.0 } else { rng.next() }).collect()).collect();
            jobs.push((pay, folded, trav, reach));
        }
    }
    let check = |(pay, folded, trav, reach): &(&Vec<f32>, &Vec<bool>, usize, Vec<Vec<f32>>)| {
        let (pay, folded, trav) = (*pay, *folded, *trav);
        let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
        let zero = vec![0u16; 1326];
        let showdown = folded.iter().filter(|f| !**f).count() > 1;
        let t = Terminal {
            trav,
            hands,
            strength: if showdown { &strength } else { &zero },
            n_strength: if showdown { ns } else { 1 },
            reach: &refs,
            table: pay,
            folded,
            board: bm,
            order: None,
        };
        let n = hands[trav].len();
        let mut brute = vec![0f32; n];
        t.brute(&mut brute);
        let mut got = vec![0f32; n];
        if t.separable() {
            t.fast(&mut got);
        } else {
            if let Some(true) = expect_separable {
                panic!("chip EV payoff should be separable");
            }
            t.general(&mut got);
        }
        let mut general = vec![0f32; n];
        t.general(&mut general);
        // The default dispatch (fast, semi-separable or folded-traverser paths).
        let mut dispatch = vec![0f32; n];
        t.eval(Kind::Fast, &mut dispatch);
        // The kernels before 2026-12-16 (results/multiway_kernel_2026-12-16).
        let mut reference = vec![0f32; n];
        t.eval_reference(&mut reference);
        let scale = brute.iter().map(|x| x.abs()).fold(1.0f32, f32::max);
        for h in 0..n {
            assert!((dispatch[h] - reference[h]).abs() <= 1e-6 * scale, "end {folded:?} trav {trav} hand {h}: {} vs reference {}", dispatch[h], reference[h]);
        }
        for h in 0..n {
            assert!((got[h] - brute[h]).abs() <= 2e-4 * scale, "end {folded:?} trav {trav} hand {h}: {} vs brute {}", got[h], brute[h]);
            assert!((general[h] - brute[h]).abs() <= 2e-4 * scale, "general: {} vs {}", general[h], brute[h]);
            assert!((dispatch[h] - brute[h]).abs() <= 2e-4 * scale, "end {folded:?} trav {trav} hand {h} dispatch: {} vs {}", dispatch[h], brute[h]);
        }
    };
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    std::thread::scope(|scope| {
        for chunk in jobs.chunks(jobs.len().div_ceil(cores).max(1)) {
            scope.spawn(move || chunk.iter().for_each(check));
        }
    });
    assert!(jobs.len() > 10);
}

/// The showdown kernels against the reference kernels (before 2026-12-16) at every end of a river tree
/// with wide ranges (river_srp3's, 363 / 188 / 145 combos; too wide for brute force), random reaches with
/// zeros, by payoff model. Two players: the same bits.
fn check_reference(args: Value, two_players: bool) {
    let p = parse(&args).unwrap();
    let (strength, ns) = river_strengths(&p.cfg.board);
    let mut bm = 0u64;
    for &c in &p.cfg.board {
        bm |= 1 << c;
    }
    let g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    let hands = &g.ctx.hands;
    let np = hands.len();
    let mut rng = Rng(0x2545f4914f6cdd1d);
    let mut tested = 0;
    for (pay, folded) in g.ctx.payoffs.iter().zip(&g.ctx.folded) {
        for trav in 0..np {
            let reach: Vec<Vec<f32>> = hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.3 { 0.0 } else { rng.next() }).collect()).collect();
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let zero = vec![0u16; 1326];
            let showdown = folded.iter().filter(|f| !**f).count() > 1;
            let t = Terminal {
                trav,
                hands,
                strength: if showdown { &strength } else { &zero },
                n_strength: if showdown { ns } else { 1 },
                reach: &refs,
                table: pay,
                folded,
                board: bm,
                order: None,
            };
            let n = hands[trav].len();
            let (mut a, mut b) = (vec![0f32; n], vec![0f32; n]);
            t.eval(Kind::Fast, &mut a);
            t.eval_reference(&mut b);
            let scale = b.iter().map(|x| x.abs()).fold(1e-30f32, f32::max);
            for h in 0..n {
                if two_players {
                    assert_eq!(a[h].to_bits(), b[h].to_bits(), "end {folded:?} trav {trav} hand {h}: {} vs reference {}", a[h], b[h]);
                } else {
                    assert!((a[h] - b[h]).abs() <= 1e-6 * scale, "end {folded:?} trav {trav} hand {h}: {} vs reference {}", a[h], b[h]);
                }
            }
            tested += 1;
        }
    }
    assert!(tested > 10);
}

fn wide(equity: Value, players: usize) -> Value {
    let mut v = json!({
        "board": "Ks 8d 4c 7h 2s", "pot": 9, "ante": 0,
        "players": [
            {"name": "BB", "stack": 97.5, "range": "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,98s-96s,87s-85s,76s-74s,65s-64s,54s,53s,43s,ATo-A2o,KTo-K8o,QTo-Q9o,JTo-J9o,T9o,98o,87o"},
            {"name": "CO", "stack": 60, "range": "99-22,ATs-A2s,KTs+,K9s,QTs+,Q9s,J9s+,T8s+,97s+,86s+,75s+,64s+,54s,AJo-ATo,KJo+,QJo"},
            {"name": "BTN", "stack": 80, "range": "TT-22,AQs-A6s,KTs+,QTs+,J9s+,T8s+,98s,87s,76s,65s,AQo-AJo,KQo"},
        ],
        "others": [40, 25],
        "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 2,
        "equity": equity,
    });
    v["players"].as_array_mut().unwrap().truncate(players);
    v
}

#[test]
fn kernels_match_reference_wide_ranges() {
    check_reference(wide(json!({"model": "chip_ev"}), 3), false);
    check_reference(wide(json!({"model": "icm", "payouts": [50, 30, 20]}), 3), false);
    check_reference(wide(json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 5, 10, 10]}}), 3), false);
    check_reference(wide(json!({"model": "chip_ev"}), 2), true);
}

#[test]
fn fast_and_general_match_brute_force_chip_ev_side_pots() {
    // Unequal stacks: side pots at the all-ins.
    check_evaluators(spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]), Some(true));
}

#[test]
fn general_matches_brute_force_icm_and_pko() {
    check_evaluators(spot(json!({"model": "icm", "payouts": [50, 30, 20]}), [40.0, 100.0, 70.0], [R1, R2, R3]), None);
    check_evaluators(
        spot(
            json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 5, 10, 10]}}),
            [40.0, 100.0, 70.0],
            [R1, R2, R3],
        ),
        None,
    );
}

/// (b) Tiny river game: the solve with the fast evaluator and with brute force give the same values,
/// and exploitability falls.
#[test]
fn tiny_river_solve_matches_brute_force_solve() {
    let args = spot(json!({"model": "chip_ev"}), [60.0, 100.0, 80.0], ["KK,65s,AQ", "QQ,AK,KJs", "AA,K7s,T9s"]);
    let p = parse(&args).unwrap();
    let mut a = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    let mut b = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Brute, 1 << 30).unwrap();
    for _ in 0..1000 {
        a.iterate();
        b.iterate();
    }
    let (ea, ga) = a.exploitability();
    let (eb, gb) = b.exploitability();
    for i in 0..3 {
        assert!((ea[i] - eb[i]).abs() < 1e-3, "ev {ea:?} vs {eb:?}");
        assert!((ga[i] - gb[i]).abs() < 1e-3, "gain {ga:?} vs {gb:?}");
        assert!(ga[i] > -1e-3, "a best response can't lose to the average strategy: {ga:?}");
    }
    // Chip EV is constant-sum: the values add up to the pot.
    assert!((ea.iter().sum::<f64>() - 30.0).abs() < 1e-3, "{ea:?}");
    // Multiplayer CFR need not reach a Nash equilibrium, so the gains are not ~0; check that they are
    // real: playing the installed best response earns exactly the best-response value.
    for p in 0..3 {
        let mut g = Game::new(a.ctx.cfg.clone(), &parse(&args).unwrap().ranges, &parse(&args).unwrap().payoff, Kind::Fast, 1 << 30).unwrap();
        for _ in 0..1000 {
            g.iterate();
        }
        let (ev0, _) = g.exploitability();
        let br = g.install_best_response(p);
        let ev1 = g.ev();
        assert!((ev1[p] - br).abs() < 1e-3, "player {p}: plays the BR for {} but its value is {br}", ev1[p]);
        assert!((br - ev0[p] - ga[p]).abs() < 1e-3);
        eprintln!("player {p}: average {:.4}, best response {:.4}", ev0[p], br);
    }
}

/// (a) A third player who folds at once (and holds a combo nobody else can hold) leaves the
/// 2-way game of the other two: same values as theta-postflop.
#[test]
fn folded_third_player_equals_heads_up_theta_postflop() {
    let oop = "KK,QQ,AK,AQ,KJs,65s,54s,A5s,QJs";
    let ip = "AA,KQ,QJ,JT,T9s,77";
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0,
        "players": [
            {"name": "X", "stack": 100, "range": "3h3s", "sit_out": true},
            {"name": "OOP", "stack": 100, "range": oop},
            {"name": "IP", "stack": 100, "range": ip},
        ],
        "bets": {"bet": [50], "raise": [100], "allin": true},
        "cap": 3,
    });
    let p = parse(&args).unwrap();
    let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    for _ in 0..1500 {
        g.iterate();
    }
    let (ev, gain) = g.exploitability();

    use theta_postflop::range::Range;
    use theta_postflop::tree::TreeConfig;
    let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 100.0, eff_stack: 100.0, cap: 3, ..Default::default() };
    for pl in 0..2 {
        cfg.sizes[pl][2].bet = vec![50.0];
        cfg.sizes[pl][2].raise = vec![100.0];
        cfg.sizes[pl][2].allin = true;
    }
    let ro = Range::parse(oop).unwrap();
    let ri = Range::parse(ip).unwrap();
    let mut h = theta_postflop::Game::new(cfg, [&ro, &ri]).unwrap();
    for _ in 0..1500 {
        h.iterate();
    }
    let hev = h.ev();
    let (hx, _) = h.exploitability();
    eprintln!("multiway ev {ev:?} gain {gain:?}; 2-way ev {hev:?} exploitability {hx}");
    assert!(ev[0].abs() < 1e-6, "the folder loses nothing postflop: {}", ev[0]);
    // Both solvers are within ~0.1% pot of equilibrium; the values must agree to that.
    assert!((ev[1] - hev[0]).abs() < 0.3, "OOP {} vs {}", ev[1], hev[0]);
    assert!((ev[2] - hev[1]).abs() < 0.3, "IP {} vs {}", ev[2], hev[1]);
    assert!(gain[1] < 0.3 && gain[2] < 0.3);
}

fn key(invested: [f64; 3], folded: [bool; 3]) -> EndKey {
    EndKey { invested: invested.iter().map(|&x| (x * UNIT as f64) as i64).collect(), folded: folded.to_vec() }
}

/// (c) Side pots: A (40 behind) all-in, B and C (100, 70) all-in; pot 30.
#[test]
fn side_pots() {
    let args = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    let p = parse(&args).unwrap();
    let k = key([40.0, 70.0, 70.0], [false; 3]);
    // A best: main pot 30 + 3*40 = 150; side pot 2*30 = 60 to the better of B, C.
    let (e, _) = p.payoff.end_state(&k, &[Some(3), Some(1), Some(2)]);
    assert_eq!(e.stacks[..3], [15000, 3000, 6000]);
    assert_eq!(e.busted_by[0], None);
    assert_eq!(e.busted_by[2], None, "C wins the side pot");
    // B best: everything (210) to B; A and C busted by B.
    let (e, _) = p.payoff.end_state(&k, &[Some(1), Some(3), Some(2)]);
    assert_eq!(e.stacks[..3], [0, 3000 + 21000, 0]);
    assert_eq!(e.busted_by[0], Some(vec![1]));
    assert_eq!(e.busted_by[2], Some(vec![1]));
    // A and C tie best: main pot 150 split, side pot 60 to C.
    let (e, _) = p.payoff.end_state(&k, &[Some(3), Some(1), Some(3)]);
    assert_eq!(e.stacks[..3], [7500, 3000, 7500 + 6000]);
    assert!(e.split);
    // Uncalled: B bets 60, A folds after investing 10, C calls 30 all-in? C has 70: say C calls 60.
    let k = key([10.0, 90.0, 60.0], [true, false, false]);
    let (e, _) = p.payoff.end_state(&k, &[None, Some(1), Some(2)]);
    // B's uncalled 30 goes back; pot 30 + 10 + 60 + 60 = 160 to C.
    assert_eq!(e.stacks[..3], [3000, 1000 + 3000, 1000 + 16000]);
    // Chips are conserved.
    let total: i64 = e.stacks.iter().sum();
    // (Players who are not in the pot have no part in chip EV: the table is the three of it.)
    assert_eq!(total, (40 + 100 + 70 + 30) * UNIT);
}

/// (c) Rake: 10% up to 5 on the whole contested pot (main + side pots), an uncontested pot too.
#[test]
fn rake_whole_pot_up_to_cap() {
    let mut args = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    args["rake"] = json!({"fraction": 0.1, "cap": 5});
    let p = parse(&args).unwrap();
    let k = key([10.0, 10.0, 10.0], [false; 3]);
    let (e, raked) = p.payoff.end_state(&k, &[Some(3), Some(1), Some(2)]);
    assert_eq!(raked, 5 * UNIT, "60 pot, 10% = 6, capped at 5");
    assert_eq!(e.stacks[0], (30 + 55) * UNIT);
    let k = key([0.0, 0.0, 0.0], [true, true, false]);
    let (_, raked) = p.payoff.end_state(&k, &[None, None, Some(1)]);
    assert_eq!(raked, 3 * UNIT, "postflop pots are raked even uncontested");
    args["rake"] = json!({"fraction": 0.0, "cap": 5});
    let p0 = parse(&args).unwrap();
    let mut a = Game::new(p0.cfg.clone(), &p0.ranges, &p0.payoff, Kind::Fast, 1 << 30).unwrap();
    let mut no = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    no["rake"] = Value::Null;
    let pn = parse(&no).unwrap();
    let mut b = Game::new(pn.cfg.clone(), &pn.ranges, &pn.payoff, Kind::Fast, 1 << 30).unwrap();
    for _ in 0..50 {
        a.iterate();
        b.iterate();
    }
    assert_eq!(a.ev(), b.ev(), "rake 0 changes nothing");
}

/// The table of [`spot`] with the players in these seats (the others in the rest, in order).
fn seated(args: &mut Value, seats: [usize; 3]) {
    args["ante"] = json!(0);
    let mut table = vec![0.0; 5];
    let mut others = [40.0, 25.0].into_iter();
    for (s, t) in table.iter_mut().enumerate() {
        match seats.iter().position(|&x| x == s) {
            Some(p) => *t = args["players"][p]["stack"].as_f64().unwrap(),
            None => *t = others.next().unwrap(),
        }
    }
    for (p, &s) in seats.iter().enumerate() {
        args["players"][p]["seat"] = json!(s);
    }
    args["table_stacks"] = json!(table);
    args.as_object_mut().unwrap().remove("others");
}

/// FGS values the next hands by seat (who is on the button, who posts the blinds), so it needs the seating; action
/// order then `others` used to stand in for it (the first player to act on the button).
#[test]
fn fgs_needs_the_seating() {
    let fgs = json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1});
    let err = parse(&spot(fgs.clone(), [40.0, 100.0, 70.0], [R1, R2, R3])).err().unwrap();
    assert!(err.contains("table_stacks"), "{err}");
    // The seating matters: the same end of the hand is worth something else with the players in the blinds.
    let value = |seats: [usize; 3]| {
        let mut args = spot(fgs.clone(), [40.0, 100.0, 70.0], [R1, R2, R3]);
        seated(&mut args, seats);
        let p = parse(&args).unwrap();
        let end = key([40.0, 40.0, 0.0], [false, false, true]);
        let mut cache = Default::default();
        p.payoff.table(&end, &mut cache).unwrap()
    };
    assert_ne!(value([0, 1, 2]), value([3, 4, 2]), "fgs does not depend on the seating");
    // So do who posts the ante and, once the big blind (seat 4, all-in for his 40) busted, the button rule.
    let with = |key_: &str, v: Value| {
        let mut args = spot(fgs.clone(), [40.0, 100.0, 70.0], [R1, R2, R3]);
        seated(&mut args, [4, 1, 2]);
        args.as_object_mut().unwrap().extend([("big_blind", json!(10)), ("small_blind", json!(5)), ("ante", json!(2)), ("ante_type", json!("regular")), (key_, v)].map(|(k, v)| (k.to_string(), v)));
        parse(&args).map(|p| p.payoff.table(&key([40.0, 40.0, 0.0], [false, false, true]), &mut Default::default()).unwrap())
    };
    let plain = with("moving_button", Value::Null).ok().unwrap();
    assert_eq!(with("moving_button", json!(false)).ok().unwrap(), plain);
    assert_eq!(with("ante_type", json!("regular")).ok().unwrap(), plain);
    assert_ne!(with("moving_button", json!(true)).ok().unwrap(), plain);
    assert_ne!(with("ante_type", json!("bb_ante_first")).ok().unwrap(), plain);
    assert!(with("moving_button", json!("yes")).is_err() && with("ante_type", json!("half")).is_err());
}

/// A negative pot, blind or `invested` was taken as given (a pot the winner pays into, blinds that pay the players).
#[test]
fn negative_amounts_are_refused() {
    let base = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    let mut bad = vec![];
    let mut a = base.clone();
    a["pot"] = json!(-30);
    bad.push(a);
    let mut a = base.clone();
    a["players"][0]["invested"] = json!(-5);
    bad.push(a);
    for blinds in [json!({"big_blind": -1}), json!({"big_blind": 0}), json!({"big_blind": 2, "small_blind": -1}), json!({"big_blind": 2, "ante": -0.5}), json!({"small_blind": 1}), json!({"blinds": {"big_blind": 2}})] {
        let mut a = base.clone();
        a.as_object_mut().unwrap().extend(blinds.as_object().unwrap().clone());
        bad.push(a);
    }
    for args in bad {
        assert!(theta_api::call("postflop_solve_multiway", &args).is_err(), "{args}");
    }
    assert!(parse(&base).is_ok());
}

/// (d) ICM values add up to the prize pool at every end; with bounties, prize pool + bounties.
#[test]
fn icm_sums_to_prize_pool() {
    let cases = [
        (json!({"model": "icm", "payouts": [50, 30, 20]}), 100.0),
        (json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}), 150.0),
        (json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [10, 20, 5, 10, 10]}}), 155.0),
        (json!({"model": "mtt_icm", "payouts": [50, 30, 20, 10, 5], "other_stacks": [100, 80]}), 115.0),
        (json!({"model": "fgs", "payouts": [50, 30, 20], "depth": 1}), 100.0),
        (json!({"model": "satellite", "seats": 2, "seat_value": 100}), 200.0),
    ];
    for (eq, pool) in cases {
        let mut args = spot(eq.clone(), [40.0, 100.0, 70.0], [R1, R2, R3]);
        if eq["model"] == "fgs" {
            seated(&mut args, [0, 1, 2]);
        }
        let p = parse(&args).unwrap();
        let ends = [
            key([40.0, 70.0, 70.0], [false; 3]),
            key([40.0, 40.0, 0.0], [false, false, true]),
            key([0.0, 0.0, 0.0], [true, true, false]),
            key([40.0, 100.0, 70.0], [false; 3]),
        ];
        for k in &ends {
            let m = k.folded.iter().filter(|f| !**f).count();
            for code in 0..m.pow(m as u32) {
                let mut s = vec![None; 3];
                let mut x = code;
                for (pl, f) in k.folded.iter().enumerate() {
                    if !f {
                        s[pl] = Some((x % m) as u32);
                        x /= m;
                    }
                }
                let v = p.payoff.total_value(k, &s).unwrap();
                // MTT ICM: the players at this table hold their share of the whole prize pool.
                if eq["model"] == "mtt_icm" {
                    assert!(v > 0.0 && v < pool, "{eq}: {v}");
                } else {
                    assert!((v - pool).abs() < 1e-6, "{eq}: {v} vs {pool} at {k:?} {s:?}");
                }
            }
            let mut cache = Default::default();
            let table = p.payoff.table(k, &mut cache).unwrap();
            assert!(table.iter().all(|x| x.is_finite()));
            let _ = code_of(&[Some(1), None, Some(2)]);
        }
    }
}

/// Bounty test: the covering player (B) calls an all-in wider with a PKO bounty than under ICM.
#[test]
fn pko_covering_player_calls_wider() {
    let call_freq = |equity: Value| -> f64 {
        let args = json!({
            "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
            "players": [
                {"name": "C", "stack": 3, "range": "3h3s", "sit_out": true},
                {"name": "A", "stack": 40, "range": "KK,QQ,77,AK,AQ,KQ,QJs,JTs,65s,A5s,T9s,98s,J9s"},
                {"name": "B", "stack": 150, "range": "AA,AK,KQ,KJ,QJ,QT,JT,T9,A7s,K7s,76s,99,88"},
            ],
            "others": [60, 60],
            "bets": {"bet": [], "raise": [], "allin": true},
            "equity": equity,
        });
        let p = parse(&args).unwrap();
        let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        for _ in 0..400 {
            g.iterate();
        }
        // Node: C folds, A all-in, B to act.
        let theta_postflop::multiway::tree::Node::Action(root) = &g.root else { panic!() };
        let theta_postflop::multiway::tree::Node::Action(a) = &root.children[0] else { panic!() };
        let allin = a.actions.iter().position(|x| matches!(x, theta_postflop::multiway::tree::Act::Bet(_))).unwrap();
        let theta_postflop::multiway::tree::Node::Action(b) = &a.children[allin] else { panic!() };
        let nh = g.ctx.hands[2].len();
        let avg = b.average_strategy(nh);
        let call = b.actions.iter().position(|x| *x == theta_postflop::multiway::tree::Act::Call).unwrap();
        (0..nh).map(|h| avg[call * nh + h] as f64).sum::<f64>() / nh as f64
    };
    let icm = call_freq(json!({"model": "icm", "payouts": [50, 30, 20]}));
    let pko = call_freq(json!({"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "progressive", "bounties": [20, 20, 20, 20, 20]}}));
    eprintln!("B calls the all-in: ICM {icm:.3}, PKO {pko:.3}");
    assert!(pko > icm + 0.02, "PKO {pko} vs ICM {icm}");
}

/// Caps: no wager above the cap, at most bet + max_raises raises per street.
#[test]
fn washington_caps() {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 900, "range": "AA"},
            {"name": "B", "stack": 900, "range": "KK"},
            {"name": "C", "stack": 900, "range": "QQ"},
        ],
        "bets": {"bet": [75], "raise": [100], "allin": true},
        "cap": 10,
        "caps": {"max_bet": 300, "max_raises_per_street": 3, "bet_increment": 1},
    });
    let p = parse(&args).unwrap();
    let built = theta_postflop::multiway::tree::build(&p.cfg, 10_000_000).unwrap();
    fn check(n: &theta_postflop::multiway::tree::Node, max_bet: i64, raises: u32) {
        use theta_postflop::multiway::tree::{Act, Node};
        match n {
            Node::Action(a) => {
                let mut prev_top = None;
                for (act, c) in a.actions.iter().zip(&a.children) {
                    if let Act::Bet(t) = act {
                        assert!(raises < 4, "a fifth wager on the street");
                        assert_eq!(t % 100, 0, "whole dollars");
                        let _ = prev_top.replace(*t);
                        let _ = max_bet;
                        check(c, max_bet, raises + 1);
                    } else {
                        check(c, max_bet, raises);
                    }
                }
            }
            Node::Chance(c) => c.children.iter().for_each(|x| check(x, max_bet, 0)),
            Node::Terminal(_) => {}
        }
    }
    check(&built.root, 300 * UNIT, 0);
    // Increments: every bet is at most 300 over the street's largest bet.
    let mut worst = 0;
    fn incs(n: &theta_postflop::multiway::tree::Node, top: i64, worst: &mut i64) {
        use theta_postflop::multiway::tree::{Act, Node};
        match n {
            Node::Action(a) => {
                for (act, c) in a.actions.iter().zip(&a.children) {
                    match act {
                        Act::Bet(t) => {
                            *worst = (*worst).max(t - top);
                            incs(c, *t, worst)
                        }
                        _ => incs(c, top, worst),
                    }
                }
            }
            Node::Chance(c) => c.children.iter().for_each(|x| incs(x, 0, worst)),
            Node::Terminal(_) => {}
        }
    }
    incs(&built.root, 0, &mut worst);
    assert!(worst <= 300 * UNIT && worst > 0, "largest increment {worst}");
    let _ = combo_cards(0);
}

/// Node locking: BB locked to always check at the root = BB without bet options; a partial lock
/// keeps the unlocked combos learning; unlocking continues the solve.
#[test]
fn lock_check_equals_no_bets() {
    let base = |locked: bool| -> Value {
        let mut v = json!({
            "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
            "players": [
                {"name": "BB", "stack": 100, "range": R1},
                {"name": "CO", "stack": 100, "range": R2},
                {"name": "BTN", "stack": 100, "range": R3},
            ],
            "bets": {"bet": [50, 100], "raise": [], "allin": false},
            "iterations": 300, "check_every": 300,
        });
        if locked {
            v["locks"] = json!([{"line": "", "player": "BB", "strategy": {"x": R1}}]);
        } else {
            v["players"][0]["bets"] = json!({"bet": [], "raise": [], "allin": false});
        }
        v
    };
    let a = theta_api::postflop::multiway::solve(base(true)).unwrap();
    let b = theta_api::postflop::multiway::solve(base(false)).unwrap();
    for p in 0..3 {
        let (x, y) = (a["players"][p]["ev"].as_f64().unwrap(), b["players"][p]["ev"].as_f64().unwrap());
        assert!((x - y).abs() < 1e-3, "player {p}: locked {x} vs no bets {y}");
    }
    assert_eq!(a["nodes"][0]["frequencies"][0].as_f64().unwrap(), 1.0);
    // Partial lock: only KK checks; the rest learns. Then unlocked at iteration 100.
    let mut v = base(false);
    v["players"][0].as_object_mut().unwrap().remove("bets");
    v["locks"] = json!([{"line": "", "player": "BB", "strategy": {"x": "KK"}, "until_iteration": 100}]);
    v["detail_depth"] = json!(1);
    let c = theta_api::postflop::multiway::solve(v.clone()).unwrap();
    assert_eq!(c["iterations"], 300);
    v["locks"][0].as_object_mut().unwrap().remove("until_iteration");
    let d = theta_api::postflop::multiway::solve(v).unwrap();
    let kk = d["nodes"][0]["strategy"]["KhKd"][0].as_f64().unwrap();
    assert_eq!(kk, 1.0, "KK locked to check");
    let other = d["nodes"][0]["strategy"]["AhKh"][0].as_f64().unwrap();
    assert!(other < 1.0, "unlocked combos learn (AhKh checks {other})");
}

/// `estimate_only` reports the size before allocating; a solve over `memory_limit_mb` is refused with it.
#[test]
fn estimate_and_memory_limit() {
    let mut args = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    args["estimate_only"] = json!(true);
    let e = theta_api::postflop::multiway::solve(args.clone()).unwrap();
    assert!(e["fits_in_memory"].as_bool().unwrap());
    assert!(e["bytes"].as_u64().unwrap() > 0 && e["est_seconds"].as_f64().unwrap() > 0.0);
    args["estimate_only"] = json!(false);
    args["memory_limit_mb"] = json!(0.001);
    let err = theta_api::postflop::multiway::solve(args).unwrap_err();
    assert!(err.contains("over the") && err.contains("MB"), "{err}");
}

/// Where the memory limit leaves no room for the kept all-ins, the estimate and the answer say so, and only there; the EVs are those of a solve with them.
#[test]
fn an_answer_says_when_there_was_no_memory_for_the_all_ins() {
    let solve = |more: Value| {
        let mut args = json!({"board": "Kc Qd 7h 4s", "pot": 30, "ante": 0, "bets": {"bet": [50], "allin": true}, "cap": 2, "iterations": 10, "compress": true, "device": "cpu",
            "players": [{"name": "A", "stack": 40, "range": "KK,AK"}, {"name": "B", "stack": 100, "range": "QQ,AQ"}, {"name": "C", "stack": 70, "range": "AA,77"}]});
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        theta_api::postflop::multiway::solve(args).unwrap()
    };
    let says = |answer: &Value| answer["warnings"].as_array().is_some_and(|all| all.iter().any(|w| w["code"] == "all_ins_not_kept"));
    let roomy = solve(json!({}));
    let tight = json!({"memory_limit_mb": roomy["memory_mb"].as_f64().unwrap() - 0.001});
    let short = solve(tight.clone());
    assert!(!says(&roomy) && says(&short), "{}", short["warnings"]);
    assert!(short["memory_mb"].as_f64() < roomy["memory_mb"].as_f64());
    for (a, b) in roomy["players"].as_array().unwrap().iter().zip(short["players"].as_array().unwrap()) {
        assert!((a["ev"].as_f64().unwrap() - b["ev"].as_f64().unwrap()).abs() < 1e-2, "{a}, {b}");
    }
    let mut estimate = tight;
    estimate["estimate_only"] = json!(true);
    let said = solve(estimate.clone());
    assert!(says(&said) && said["fits_in_memory"] == true, "{said}");
    // An evaluator that never keeps any misses none.
    estimate["evaluator"] = json!("general");
    let said = solve(estimate);
    assert!(!says(&said) && said["memory_mb_compressed"].as_f64() < roomy["memory_mb"].as_f64(), "{said}");
}

/// 4-way river: solves, chip EV values add up to the pot, gains are small.
#[test]
fn four_way_river() {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0,
        "players": [
            {"name": "SB", "stack": 100, "range": "KK,65s"},
            {"name": "BB", "stack": 100, "range": "QQ,AK"},
            {"name": "CO", "stack": 60, "range": "AA,T9s"},
            {"name": "BTN", "stack": 100, "range": "77,KJs"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "iterations": 300, "check_every": 300,
    });
    let r = theta_api::postflop::multiway::solve(args).unwrap();
    let ev: f64 = (0..4).map(|p| r["players"][p]["ev"].as_f64().unwrap()).sum();
    assert!((ev - 40.0).abs() < 1e-3, "values add up to the pot: {ev}");
    for p in 0..4 {
        let g = r["players"][p]["best_response_gain"].as_f64().unwrap();
        assert!(g > -1e-3 && g < 2.0, "player {p} gain {g}");
    }
}

/// `lines` reports a turn decision after a dealt river card, weighted by the player's range there.
#[test]
fn line_reports() {
    let args = json!({
        "board": "Kc Qd 7h 4s", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 50, "range": "KK,AK,65s"},
            {"name": "B", "stack": 50, "range": "QQ,AQ"},
            {"name": "C", "stack": 50, "range": "AA,JTs"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": false},
        "cap": 1, "iterations": 30, "check_every": 30,
        "lines": ["x-x-x-/2c", "x-x-x-/2c-x", "x-x-x"],
    });
    let r = theta_api::postflop::multiway::solve(args).unwrap();
    let l = &r["lines"];
    assert_eq!(l[0]["player"], "A");
    assert_eq!(l[0]["cards_dealt"][0], "2c");
    let f: f64 = l[0]["frequencies"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
    assert!((f - 1.0).abs() < 1e-6);
    assert_eq!(l[1]["player"], "B");
    // Node EVs: chip EV over the players still in adds up to the pot (no bets yet on this line).
    let ev: f64 = l[0]["ev"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).sum();
    assert!((ev - 30.0).abs() < 1e-2, "node EVs add up to the pot: {ev}");
    assert!(l[0]["classes"]["KK"]["ev"].as_f64().is_some());
    // The root's EVs equal the players' EVs.
    for p in 0..3 {
        let (a, b) = (r["nodes"][0]["ev"][p].as_f64().unwrap(), r["players"][p]["ev"].as_f64().unwrap());
        assert!((a - b).abs() < 1e-3, "root ev {a} vs {b}");
    }
    assert!(l[2]["chance"].as_bool().unwrap());
    assert!(theta_api::postflop::multiway::solve(json!({"board": "Kc Qd 7h 4s", "pot": 30, "players": [
        {"stack": 50, "range": "KK"}, {"stack": 50, "range": "QQ"}, {"stack": 50, "range": "AA"}],
        "iterations": 1, "lines": ["x-x-x-/Kc"]})).is_err(), "Kc is on the board");
}

#[test]
fn schema_lists_every_top_level_key() {
    let s = theta_api::postflop::multiway::schema();
    for k in ["board", "pot", "players", "bets", "caps", "rake", "equity", "locks", "estimate_only", "lines", "memory_limit_mb"] {
        assert!(s["properties"].get(k).is_some(), "{k}");
    }
}

/// 16-bit storage: same game values to within a small fraction of the pot.
#[test]
fn compressed_storage_close_to_f32() {
    let mut args = spot(json!({"model": "chip_ev"}), [60.0, 100.0, 80.0], [R1, R2, R3]);
    args["iterations"] = json!(200);
    args["check_every"] = json!(200);
    args["compress"] = json!(false);
    let a = theta_api::postflop::multiway::solve(args.clone()).unwrap();
    args["compress"] = json!(true);
    let b = theta_api::postflop::multiway::solve(args).unwrap();
    assert_eq!(b["compressed"], true);
    assert!(b["memory_mb"].as_f64().unwrap() < a["memory_mb"].as_f64().unwrap());
    for p in 0..3 {
        let (x, y) = (a["players"][p]["ev"].as_f64().unwrap(), b["players"][p]["ev"].as_f64().unwrap());
        assert!((x - y).abs() < 0.01 * 30.0, "player {p}: f32 {x} vs 16-bit {y}");
        let g = b["players"][p]["best_response_gain_pct_pot"].as_f64().unwrap();
        assert!(g < 2.0, "16-bit gain {g}% pot");
    }
}

/// A turn tree (chance node, card removal across streets): fast evaluators = brute force, values add up to the pot. The same strategies are valued by both,
/// within 1e-4, after 40 rounds. Two solves, one with each, are compared after 5: on this spot any last digit grows over the rounds, and after 40 a whole range
/// times 1.0000001 moves a value by up to 0.07 (results/multiway_walk_2027-01-01).
#[test]
fn turn_solve_matches_brute_force() {
    let args = json!({
        "board": "Kc Qd 7h 4s", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 40, "range": "KK,AK,65s"},
            {"name": "B", "stack": 100, "range": "QQ,AQ,JTs"},
            {"name": "C", "stack": 70, "range": "AA,77,T9s"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "cap": 2,
    });
    for eq in [json!({"model": "chip_ev"}), json!({"model": "icm", "payouts": [50, 30, 20]})] {
        let mut a = args.clone();
        a["equity"] = eq.clone();
        a["others"] = json!([50]);
        let p = parse(&a).unwrap();
        let mut f = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        let mut b = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Brute, 1 << 30).unwrap();
        for _ in 0..5 {
            f.iterate();
            b.iterate();
        }
        let ((ef, gf), (eb, gb)) = (f.exploitability(), b.exploitability());
        for i in 0..3 {
            assert!((ef[i] - eb[i]).abs() < 1e-4 && (gf[i] - gb[i]).abs() < 1e-4, "{eq}: two solves: {ef:?}, {gf:?} and {eb:?}, {gb:?}");
        }
        for _ in 5..40 {
            f.iterate();
        }
        let (ef, gf) = f.exploitability();
        f.ctx.kind = Kind::Brute;
        let (eb, gb) = f.exploitability();
        for i in 0..3 {
            assert!((ef[i] - eb[i]).abs() < 1e-4, "{eq}: ev {ef:?} vs {eb:?}");
            assert!((gf[i] - gb[i]).abs() < 1e-4, "{eq}: gain {gf:?} vs {gb:?}");
        }
        if eq["model"] == "chip_ev" {
            assert!((ef.iter().sum::<f64>() - 30.0).abs() < 1e-3, "{ef:?}");
        }
    }
}

/// Suit isomorphism: on a board with a suit symmetry (Ks8s4s7d: clubs and hearts are interchangeable) and
/// symmetric ranges, solving each mirrored river once gives the same values and gains as solving all.
#[test]
fn isomorphism_same_values() {
    let mut args = json!({
        "board": "Ks 8s 4s 7d", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 60, "range": "KK,AK,65s,QJs"},
            {"name": "B", "stack": 100, "range": "QQ,AQ,JTs,99"},
            {"name": "C", "stack": 80, "range": "AA,77,T9s,A5s"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true}, "cap": 2,
        // Identical to 7 decimals for the first iterations; later, f32 rounding differences grow (the largest EV / gain
        // gap at 12 iterations 3.6e-5 / 1.9e-5, at 20 8e-4 / 1.7e-3, at 30 7e-4 / 2.6e-3 and 1.5e-2 / 2.1e-2 before the
        // zero-reach fix: results/multiway_zero_reach_2026-12-23). So 12 iterations: the reduced tree must give the
        // same game, not the same rounding drift.
        "iterations": 12, "check_every": 12,
        "lines": ["x-x-x-/Ac"],
        // f32: 16-bit rounding (the default) would differ between the two trees by more than 1e-3.
        "compress": false,
    });
    let on = theta_api::postflop::multiway::solve(args.clone()).unwrap();
    // The heart river is solved as the club one.
    let err = theta_api::postflop::multiway::solve({
        let mut a = args.clone();
        a["iterations"] = json!(1);
        a["lines"] = json!(["x-x-x-/Ah"]);
        a
    });
    let msg = err.err().unwrap_or_default();
    assert!(msg.contains("isomorphic") && msg.contains("Ac"), "{msg}");
    args["isomorphism"] = json!(false);
    let off = theta_api::postflop::multiway::solve(args).unwrap();
    assert!(on["action_nodes"].as_u64().unwrap() < off["action_nodes"].as_u64().unwrap());
    for p in 0..3 {
        let (x, y) = (on["players"][p]["ev"].as_f64().unwrap(), off["players"][p]["ev"].as_f64().unwrap());
        assert!((x - y).abs() < 1e-3, "player {p}: ev {x} with isomorphism vs {y} without");
        let (x, y) = (on["players"][p]["best_response_gain"].as_f64().unwrap(), off["players"][p]["best_response_gain"].as_f64().unwrap());
        eprintln!("player {p}: gain {x} with isomorphism vs {y} without ({:.2e})", (x - y).abs());
        assert!((x - y).abs() < 1e-3, "player {p}: gain {x} vs {y}");
    }
}

/// Two players: the same game as theta-postflop's 2-way solver (values within the solvers' accuracy).
#[test]
fn heads_up_equals_theta_postflop() {
    let oop = "KK,QQ,AK,AQ,KJs,65s,54s,A5s,QJs";
    let ip = "AA,KQ,QJ,JT,T9s,77";
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 100, "ante": 0,
        "players": [{"name": "OOP", "stack": 100, "range": oop}, {"name": "IP", "stack": 100, "range": ip}],
        "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 3,
    });
    let p = parse(&args).unwrap();
    let mut g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    for _ in 0..1500 {
        g.iterate();
    }
    let (ev, gain) = g.exploitability();
    use theta_postflop::range::Range;
    use theta_postflop::tree::TreeConfig;
    let mut cfg = TreeConfig { board: parse_board("Kc Qd 7h 4s 2c").unwrap(), pot: 100.0, eff_stack: 100.0, cap: 3, ..Default::default() };
    for pl in 0..2 {
        cfg.sizes[pl][2].bet = vec![50.0];
        cfg.sizes[pl][2].raise = vec![100.0];
        cfg.sizes[pl][2].allin = true;
    }
    let mut h = theta_postflop::Game::new(cfg, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()]).unwrap();
    for _ in 0..1500 {
        h.iterate();
    }
    let hev = h.ev();
    assert!((ev[0] - hev[0]).abs() < 0.3 && (ev[1] - hev[1]).abs() < 0.3, "{ev:?} vs {hev:?}");
    assert!(gain[0] < 0.3 && gain[1] < 0.3, "{gain:?}");
}

/// A player all-in preflop (0 behind, `invested` given): never acts, contests the main pot only.
#[test]
fn all_in_preflop_player() {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 30, "ante": 0,
        "players": [
            {"name": "A", "stack": 0, "invested": 8, "range": "AA,KK,QQ,AK"},
            {"name": "B", "stack": 100, "invested": 11, "range": R2},
            {"name": "C", "stack": 100, "invested": 11, "range": R3},
        ],
        "equity": {"model": "icm", "payouts": [50, 30, 20]},
        "others": [40],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "iterations": 100, "check_every": 100,
    });
    let r = theta_api::postflop::multiway::solve(args).unwrap();
    assert_eq!(r["nodes"][0]["player"], "B", "A has no chips and never acts");
    let total: f64 = (0..3).map(|p| r["players"][p]["ev"].as_f64().unwrap()).sum();
    assert!(total > 0.0 && total < 100.0, "{total}");
}

/// 4 players, chip EV with side pots: the count by class equals brute force at every terminal of a tree.
#[test]
fn four_way_evaluator_matches_brute_force() {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0,
        "players": [
            {"name": "A", "stack": 30, "range": "KK,QQ,AK,AQ,65s,T9s"},
            {"name": "B", "stack": 100, "range": "AA,77,KQ,KJs,A5s"},
            {"name": "C", "stack": 60, "range": "44,AK,QJs,JTs,98s"},
            {"name": "D", "stack": 80, "range": "22,KQs,AQs,76s,K7s"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true},
    });
    let p = parse(&args).unwrap();
    let g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
    let (strength, ns) = river_strengths(&p.cfg.board);
    let mut bm = 0u64;
    for &c in &p.cfg.board {
        bm |= 1 << c;
    }
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut tested = 0;
    for (pay, folded) in g.ctx.payoffs.iter().zip(&g.ctx.folded) {
        for trav in 0..4 {
            let reach: Vec<Vec<f32>> = g.ctx.hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.15 { 0.0 } else { rng.next() }).collect()).collect();
            let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
            let zero = vec![0u16; 1326];
            let showdown = folded.iter().filter(|f| !**f).count() > 1;
            let t = Terminal {
                trav,
                hands: &g.ctx.hands,
                strength: if showdown { &strength } else { &zero },
                n_strength: if showdown { ns } else { 1 },
                reach: &refs,
                table: pay,
                folded,
                board: bm,
                order: None,
            };
            assert!(matches!(t.route(Kind::Fast), Route::Four { .. }));
            let n = g.ctx.hands[trav].len();
            let (mut a, mut b) = (vec![0f32; n], vec![0f32; n]);
            t.brute(&mut a);
            t.eval(Kind::Fast, &mut b);
            let scale = a.iter().map(|x| x.abs()).fold(1.0f32, f32::max);
            for h in 0..n {
                assert!((a[h] - b[h]).abs() <= 2e-4 * scale, "end {folded:?} trav {trav} hand {h}: four {} vs brute {}", b[h], a[h]);
            }
            tested += 1;
        }
    }
    assert!(tested > 20);
}

/// Rake (5 % up to a cap, side pots): every evaluator, and the default dispatch, equal brute force (three players).
#[test]
fn evaluators_match_brute_force_with_rake() {
    let mut a = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], [R1, R2, R3]);
    a["rake"] = json!({"fraction": 0.05, "cap": 3});
    check_evaluators(a, None);
}

/// Four players: the default dispatch (by class, or by pairs where the order of the hands matters)
/// equals brute force at every terminal, with rake and under ICM; the values add up to the pot (chip EV, no rake).
#[test]
fn four_way_dispatch_matches_brute_force_rake_and_icm() {
    let base = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0,
        "players": [
            {"name": "A", "stack": 30, "range": "KK,QQ,AK,AQ,65s,T9s"},
            {"name": "B", "stack": 100, "range": "AA,77,KQ,KJs,A5s"},
            {"name": "C", "stack": 60, "range": "44,AK,QJs,JTs,98s"},
            {"name": "D", "stack": 80, "range": "22,KQs,AQs,76s,K7s"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true},
    });
    let mut raked = base.clone();
    raked["rake"] = json!({"fraction": 0.05, "cap": 3});
    let mut icm = base.clone();
    icm["equity"] = json!({"model": "icm", "payouts": [50, 30, 20]});
    icm["others"] = json!([40, 25]);
    for args in [raked, icm] {
        let p = parse(&args).unwrap();
        let g = Game::new(p.cfg.clone(), &p.ranges, &p.payoff, Kind::Fast, 1 << 30).unwrap();
        let (strength, ns) = river_strengths(&p.cfg.board);
        let bm = p.cfg.board.iter().fold(0u64, |m, &c| m | 1 << c);
        let mut rng = Rng(0x0bad_cafe_1234_5678);
        for (pay, folded) in g.ctx.payoffs.iter().zip(&g.ctx.folded) {
            for trav in 0..4 {
                let reach: Vec<Vec<f32>> = g.ctx.hands.iter().map(|h| h.iter().map(|_| if rng.next() < 0.15 { 0.0 } else { rng.next() }).collect()).collect();
                let refs: Vec<&[f32]> = reach.iter().map(|v| v.as_slice()).collect();
                let zero = vec![0u16; 1326];
                let showdown = folded.iter().filter(|f| !**f).count() > 1;
                let t = Terminal {
                    trav,
                    hands: &g.ctx.hands,
                    strength: if showdown { &strength } else { &zero },
                    n_strength: if showdown { ns } else { 1 },
                    reach: &refs,
                    table: pay,
                    folded,
                    board: bm,
                    order: None,
                };
                let n = g.ctx.hands[trav].len();
                let (mut a, mut b) = (vec![0f32; n], vec![0f32; n]);
                t.brute(&mut a);
                t.eval(Kind::Fast, &mut b);
                let scale = a.iter().map(|x| x.abs()).fold(1.0f32, f32::max);
                for h in 0..n {
                    assert!((a[h] - b[h]).abs() <= 2e-4 * scale, "{}: end {folded:?} trav {trav} hand {h}: {} vs brute {}", args["equity"], b[h], a[h]);
                }
            }
        }
    }
}

/// 4-way river with rake and side pots (one short stack): the values add up to the pot minus what the rake takes, at
/// most the cap, and the gains are small.
#[test]
fn four_way_river_with_rake() {
    let args = json!({
        "board": "Kc Qd 7h 4s 2c", "pot": 40, "ante": 0,
        "players": [
            {"name": "SB", "stack": 100, "range": "KK,65s"},
            {"name": "BB", "stack": 100, "range": "QQ,AK"},
            {"name": "CO", "stack": 15, "range": "AA,T9s"},
            {"name": "BTN", "stack": 100, "range": "77,KJs"},
        ],
        "bets": {"bet": [50], "raise": [], "allin": true},
        "rake": {"fraction": 0.05, "cap": 3},
        "iterations": 300, "check_every": 300,
    });
    let r = theta_api::postflop::multiway::solve(args).unwrap();
    let ev: f64 = (0..4).map(|p| r["players"][p]["ev"].as_f64().unwrap()).sum();
    assert!((40.0 - 3.0 - 1e-6..40.0 - 1e-6).contains(&ev), "values add up to the pot minus the rake: {ev}");
    for p in 0..4 {
        let g = r["players"][p]["best_response_gain"].as_f64().unwrap();
        assert!(g > -1e-3 && g < 2.0, "player {p} gain {g}");
    }
}

/// Boards with many ties (a board that plays for most hands, a double-paired board, a four-flush): every evaluator,
/// and the default dispatch, equal brute force, three players, chip EV with side pots and rake, and ICM.
#[test]
fn evaluators_match_brute_force_on_tied_boards() {
    let ranges = ["22+,A2s+,K9s+,QTs,JTs,ATo+,KJo+,QJo", "33+,A5s+,KTs+,Q9s+,J9s+,T9s,A9o+,KTo+,QTo+,JTo", "22-99,A2s-A9s,K2s+,54s,65s,76s,A2o-A9o,K9o+"];
    for board in ["Ac Ad Kh Kd Qc", "9h 9c 5d 5s 2c", "Ah Kh 8h 4h 2c", "Ts Js Qs Ks As"] {
        let mut chips = spot(json!({"model": "chip_ev"}), [40.0, 100.0, 70.0], ranges);
        chips["board"] = json!(board);
        chips["rake"] = json!({"fraction": 0.05, "cap": 3});
        check_evaluators(chips, None);
        let mut icm = spot(json!({"model": "icm", "payouts": [50, 30, 20]}), [40.0, 100.0, 70.0], ranges);
        icm["board"] = json!(board);
        check_evaluators(icm, None);
    }
}

/// `allin_threshold` beside a largest bet, 3-way: a size it would turn into an all-in that the largest bet does not allow stays that size (a raise to
/// 282 became one to 416).
#[test]
fn a_threshold_makes_no_all_in_of_a_size_under_a_largest_bet() {
    let sizes = |caps: serde_json::Value| {
        let r = theta_api::call("postflop_solve_multiway", &serde_json::json!({"board": "Kh9h5d2d3c", "pot": 100, "ante": 0, "iterations": 1, "bunching": "none", "device": "cpu", "threads": 1,
            "players": [{"name": "A", "stack": 500, "range": "AsAd"}, {"name": "B", "stack": 500, "range": "QsQd"}, {"name": "C", "stack": 500, "range": "JsJd"}],
            "bets": {"bet": [50, 250], "raise": [], "allin": false}, "allin_threshold": 1.0, "caps": caps})).unwrap().json;
        r["nodes"][0]["actions"].as_array().unwrap().iter().filter_map(|a| a.as_str().and_then(|t| t.strip_prefix('b')).map(String::from)).collect::<Vec<_>>()
    };
    // 250 leaves 250 behind a pot of 350: all-in, without a cap and with one that allows it.
    assert_eq!(sizes(serde_json::json!({})), ["50", "500"]);
    assert_eq!(sizes(serde_json::json!({"max_bet": 500})), ["50", "500"]);
    assert_eq!(sizes(serde_json::json!({"max_bet": 300})), ["50", "250"]);
    assert_eq!(sizes(serde_json::json!({"max_bet": 200})), ["50", "200"]);
}

/// Four players, hands that can hardly be dealt: nearly all of the others' weight lies on hands that block them. The quick count is a
/// small difference of large numbers there: without more care an EV of -11 comes out as 0. Against the count of every deal.
#[test]
fn four_way_hands_that_can_hardly_be_dealt() {
    let players = |ranges: [String; 4], stacks: [u32; 4]| -> Value {
        ranges.iter().zip(stacks).map(|(range, stack)| json!({"range": range, "stack": stack})).collect()
    };
    let rare = |w: &str| {
        // Everybody else nearly always has an ace with the As, the first player's own card.
        ["AsQs,KhQh".into(), format!("AsAh,QhJh:{w},7c7d:{w},Tc9c:{w}"), format!("AsAd,JdTd:{w},5c5d:{w},Kc7c:{w}"), format!("AsAc,6c6d:{w},QcJc:{w},8h7h:{w}")]
    };
    let tiny = ["QhTd,8c6c", "Jd8s:0.001,8s7h", "ThTc:0.000001,Th8s", "7h6c:0.001,Td7h"].map(String::from);
    let mut spots = vec![("AhKdQcJhTs", 4, players(tiny, [80, 80, 35, 50]))];
    for w in ["0.0001", "0.00003", "0.000001"] {
        spots.push(("Ks9d4c2h8d", 40, players(rare(w), [60, 60, 60, 60])));
    }
    for (board, pot, players) in spots {
        for equity in [json!({"model": "chip_ev"}), json!({"model": "icm", "payouts": [50, 30, 20]})] {
            let solved = |evaluator: &str| {
                theta_api::postflop::multiway::solve(json!({
                    "board": board, "pot": pot, "ante": 0, "players": players, "equity": equity, "evaluator": evaluator,
                    "bets": {"bet": [], "raise": [], "allin": true}, "cap": 1, "iterations": 40, "check_every": 40, "hand_evs": true,
                }))
                .unwrap()
            };
            let (quick, judge) = (solved("fast"), solved("brute"));
            for (p, (q, j)) in quick["players"].as_array().unwrap().iter().zip(judge["players"].as_array().unwrap()).enumerate() {
                let evs = |x: &Value| x["hand_evs"].as_object().unwrap_or_else(|| panic!("{x}")).clone();
                for (hand, ev) in evs(j) {
                    let (ev, got) = (ev.as_f64(), evs(q)[&hand].as_f64());
                    let near = |a: f64, b: f64| (a - b).abs() < 1e-2;
                    assert!(ev.is_none() && got.is_none() || ev.zip(got).is_some_and(|(a, b)| near(a, b)), "{board} {equity}, player {p}, {hand}: {got:?}, every deal counted {ev:?}");
                }
            }
        }
    }
}

/// Every EV that is shown, at the root and deep in the tree, against the same solve read out with every deal counted. The ranges: likely hands that block each other
/// with weights of their own, and all others down to one in a hundred thousand millions; lines that hardly anybody takes come by themselves.
#[test]
fn four_way_shown_evs_are_those_of_every_deal_counted() {
    let uneven = |hands: &str, seat: usize| {
        let each = hands.split(' ').enumerate().map(|(i, hand)| format!("{hand}:{}", 0.3 + 0.1 * ((3 * i + 5 * seat) % 8) as f64));
        each.collect::<Vec<_>>().join(",")
    };
    let ace_king = "AhKh AhKd AhKc AdKh AdKd AdKc AcKh AcKd AcKc";
    let others = ["QhQc", "QdJd", "7h7c", "JhTh", "Tc9c"];
    let mut spots = vec![];
    for weight in ["0.00001", "0.00000001", "0.000000001", "0.0000000001", "0.00000000001"] {
        for (board, likely) in [("AsKs9d4c2h", ace_king), ("Ks9d4c2h8d", "QhJd QdTh JhTd")] {
            let ranges = [0, 1, 2, 3].map(|seat| {
                let rare = others.iter().filter(|hand| !likely.contains(*hand)).map(|hand| format!("{hand}:{weight}"));
                format!("{},{}", uneven(likely, seat), rare.collect::<Vec<_>>().join(","))
            });
            spots.push((board, ranges, 20));
        }
    }
    let turn = ["AhKh,QhQd,8h7h", "AdKd,JhJd,Th9h", "AcKc,TcTd,QcJc", "AsKs,9c9s,6c5c"].map(String::from);
    spots.push(("Qs7d4c2h", turn, 60));
    let names = ["A", "B", "C", "D"].map(String::from);
    for (board, ranges, iterations) in spots {
        for equity in [json!({"model": "chip_ev"}), json!({"model": "icm", "payouts": [50, 30, 20]})] {
            let players: Value = ranges.iter().zip([60, 15, 35, 20]).map(|(range, stack)| json!({"range": range, "stack": stack})).collect();
            let args = json!({"board": board, "pot": 30, "ante": 0, "players": players, "equity": equity, "bets": {"bet": [50], "raise": [], "allin": true}, "cap": 2});
            let parsed = parse(&args).unwrap();
            let mut game = Game::new_with(parsed.cfg.clone(), &parsed.ranges, &parsed.payoff, Kind::Fast, 1 << 32, Some(false)).unwrap();
            (0..iterations).for_each(|_| game.iterate());
            let mut lines = vec![];
            theta_postflop::multiway::tree::walk(&game.root, parsed.cfg.chip, &mut vec![], &mut |path, _| lines.push(path.join("-")));
            let lines: Vec<String> = lines.iter().step_by(lines.len().div_ceil(40)).cloned().collect();
            let mut read = |kind: Kind| -> Vec<Value> {
                game.ctx.kind = kind;
                lines.iter().map(|line| theta_api::postflop::multiway::report(&game, &names, line, true).unwrap()["hand_ev"].clone()).collect()
            };
            let (shown, counted) = (read(Kind::Fast), read(Kind::Brute));
            let mut seen = 0;
            for ((line, shown), counted) in lines.iter().zip(&shown).zip(&counted) {
                let Some(counted) = counted.as_object() else { continue };
                for (hand, want) in counted {
                    let got = &shown[hand];
                    let near = got.as_f64().zip(want.as_f64()).is_some_and(|(a, b)| (a - b).abs() < 1e-3);
                    assert!(near || got.is_null() && want.is_null(), "{board} {ranges:?} {equity}, line '{line}', {hand}: shown {got}, every deal counted {want}");
                    seen += 1;
                }
            }
            assert!(seen > 20, "{board}: {seen} hands compared");
        }
    }
}

/// Stop on a river whose first iteration is long (made up: an ace of hearts or clubs nearly always, all other hands one in a hundred thousand millions): the iteration is given up at the
/// next end of a hand, not waited for.
#[test]
fn four_way_stop_does_not_wait_for_a_long_first_iteration() {
    let players: Value = (0..4).map(|_| json!({"stack": 60, "range": "AdKc,AdKh,AdQc,AdQh,AdJc,AdJh,AcKd,AcKh,AcQd,AcQh,AcJd,AcJh,22-TT:0.00000000001,76s:0.00000000001,98s:0.00000000001,JTs:0.00000000001,QJs:0.00000000001,KQs:0.00000000001"})).collect();
    let args = json!({"board": "AsAh7c4d2s", "pot": 40, "ante": 0, "players": players, "bets": {"bet": [50], "raise": [100], "allin": true}, "cap": 3});
    let parsed = parse(&args).unwrap();
    let mut seconds = vec![];
    for stop_at_once in [false, true] {
        let mut game = Game::new_with(parsed.cfg.clone(), &parsed.ranges, &parsed.payoff, Kind::Fast, 1 << 32, Some(false)).unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(stop_at_once));
        let started = std::time::Instant::now();
        assert_eq!(game.iterate_or_give_up(&stop).is_err(), stop_at_once);
        seconds.push(started.elapsed().as_secs_f64());
    }
    println!("an iteration {:.2} s, given up after {:.3} s", seconds[0], seconds[1]);
    assert!(seconds[1] < 0.2 * seconds[0], "{seconds:?}");
}
