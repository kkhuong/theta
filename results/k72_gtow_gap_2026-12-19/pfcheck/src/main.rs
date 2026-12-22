// Independent cross-check of theta's Ks7d2c4h turn solve with b-inary's postflop-solver (vendor copy, read-only,
// built from a scratch copy). The tree is built rule by rule to match theta's request exactly: per-player bet lists,
// raise lists by raise level, min-raise, cap (bets + raises per street), allin_commit on the turn; amounts rounded to
// whole chips (1bb = 100).
//   pfcheck RANGES_FILE TARGET_PCT MAX_IT OOP_RIVER_BET OOP_RIVER_RAISE IP_RIVER_BET IP_RIVER_RAISE [--tree-only]
use postflop_solver::*;
use std::fmt::Write as _;

#[derive(Clone, Debug)]
struct List {
    pcts: Vec<f64>,
    allin: bool,
}
fn parse_list(s: &str) -> List {
    let mut l = List { pcts: vec![], allin: false };
    for t in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        if t == "a" {
            l.allin = true
        } else {
            l.pcts.push(t.parse().unwrap())
        }
    }
    l
}
#[derive(Clone, Debug)]
struct Menu {
    bet: List,
    raise: Vec<List>,
}
fn menu(bet: &str, raise: &str) -> Menu {
    Menu { bet: parse_list(bet), raise: raise.split('|').map(parse_list).collect() }
}

struct Cfg {
    turn: [Menu; 2],
    river: [Menu; 2],
    commit_turn: f64,
    cap: usize,
}

#[derive(Clone)]
struct N {
    river: bool,
    pot: i32,
    behind: i32,
    inv: [i32; 2],
    player: usize,
    nbets: usize,
    facing: i32,
    prev_to: i32,
    oop_checked: bool,
}

fn expected(c: &Cfg, n: &N) -> Vec<Action> {
    let p = n.player;
    let m = if n.river { &c.river[p] } else { &c.turn[p] };
    let pot_now = n.pot + n.inv[0] + n.inv[1];
    let mut out = vec![];
    let fix = |to: i32| -> Action {
        let put = to - n.inv[p];
        let left = n.behind - n.inv[p];
        if to >= n.behind || (!n.river && c.commit_turn > 0.0 && put as f64 >= c.commit_turn * left as f64) {
            Action::AllIn(n.behind)
        } else if n.facing > 0 {
            Action::Raise(to)
        } else {
            Action::Bet(to)
        }
    };
    if n.facing > n.inv[p] {
        out.push(Action::Fold);
        out.push(Action::Call);
        if n.facing < n.behind && n.nbets < c.cap {
            let l = &m.raise[(n.nbets - 1).min(m.raise.len() - 1)];
            let call = n.facing - n.inv[p];
            let min_to = n.facing + (n.facing - n.prev_to);
            for &pct in &l.pcts {
                let to = (n.facing as f64 + pct / 100.0 * (pot_now + call) as f64).round() as i32;
                out.push(fix(to.max(min_to)));
            }
            if l.allin {
                out.push(Action::AllIn(n.behind));
            }
        }
    } else {
        out.push(Action::Check);
        for &pct in &m.bet.pcts {
            let to = ((pct / 100.0 * pot_now as f64).round() as i32).max(1);
            out.push(fix(to));
        }
        if m.bet.allin {
            out.push(Action::AllIn(n.behind));
        }
    }
    let mut d = vec![];
    for a in out {
        if !d.contains(&a) {
            d.push(a)
        }
    }
    d
}

fn code(a: &Action) -> String {
    match a {
        Action::Fold => "F".into(),
        Action::Check => "X".into(),
        Action::Call => "C".into(),
        Action::Bet(x) | Action::Raise(x) => format!("R{}", *x as f64 / 100.0),
        Action::AllIn(_) => "RAI".into(),
        _ => "?".into(),
    }
}

fn build(t: &mut ActionTree, c: &Cfg, n: &N, line: &mut Vec<Action>, key: &mut Vec<String>, dump: &mut String) {
    let exp = expected(c, n);
    t.apply_history(line).unwrap();
    let have: Vec<Action> = t.available_actions().to_vec();
    for a in &have {
        if !exp.contains(a) {
            panic!("unexpected action {a:?} at {line:?} (expected {exp:?})");
        }
    }
    for a in &exp {
        if !have.contains(a) {
            let mut l = line.clone();
            l.push(*a);
            t.add_line(&l).unwrap_or_else(|e| panic!("add {l:?}: {e}"));
        }
    }
    t.apply_history(line).unwrap();
    let got: Vec<Action> = t.available_actions().to_vec();
    let mut want = exp.clone();
    want.sort();
    let mut g2 = got.clone();
    g2.sort();
    assert_eq!(want, g2, "at {line:?}");
    let street = if n.river { "RIVER" } else { "TURN" };
    let _ = writeln!(dump, "{street}\t{}\t{}\t{}", key.join("-"), if n.player == 0 { "BB" } else { "BTN" },
        exp.iter().map(code).collect::<Vec<_>>().join(" "));
    for a in exp {
        let mut m = n.clone();
        let p = n.player;
        let next_street = |m: &mut N, pot: i32, behind: i32| -> bool {
            if m.river || behind == 0 {
                return false;
            }
            *m = N { river: true, pot, behind, inv: [0, 0], player: 0, nbets: 0, facing: 0, prev_to: 0, oop_checked: false };
            true
        };
        let cont = match a {
            Action::Fold => false,
            Action::Check => {
                if p == 0 {
                    m.player = 1;
                    m.oop_checked = true;
                    true
                } else {
                    next_street(&mut m, n.pot, n.behind)
                }
            }
            Action::Call => {
                let pot = n.pot + 2 * n.facing;
                let behind = n.behind - n.facing;
                next_street(&mut m, pot, behind)
            }
            Action::Bet(x) | Action::Raise(x) | Action::AllIn(x) => {
                m.inv[p] = x;
                m.prev_to = n.facing;
                m.facing = x;
                m.nbets += 1;
                m.player = 1 - p;
                true
            }
            _ => unreachable!(),
        };
        if !cont {
            continue;
        }
        // river dumps only below turn X-X (the line GTOW's saved river sits on)
        let to_river = !n.river && m.river;
        line.push(a);
        key.push(code(&a));
        if to_river {
            key.push("|".into());
        }
        let mut sub = String::new();
        build(t, c, &m, line, key, &mut sub);
        dump.push_str(&sub);
        if to_river {
            key.pop();
        }
        key.pop();
        line.pop();
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let ranges = std::fs::read_to_string(&a[1]).unwrap();
    let target_pct: f32 = a[2].parse().unwrap();
    let max_it: u32 = a[3].parse().unwrap();
    let tree_only = a.iter().any(|x| x == "--tree-only");
    let c = Cfg {
        turn: [menu("20,50,a", "33.19,55.04,a | 33.08,55.05,a | a"), menu("20,32.94,55.29,82.94,124.71,200,a", "33.19,55.04,a | 33,55,a | a")],
        river: [menu(&a[4], &a[5]), menu(&a[6], &a[7])],
        commit_turn: 0.65,
        cap: 4,
    };
    let empty = BetSizeOptions::default();
    let tc = TreeConfig {
        initial_state: BoardState::Turn,
        starting_pot: 850,
        effective_stack: 3650,
        rake_rate: 0.0,
        rake_cap: 0.0,
        flop_bet_sizes: [empty.clone(), empty.clone()],
        turn_bet_sizes: [empty.clone(), empty.clone()],
        river_bet_sizes: [empty.clone(), empty.clone()],
        turn_donk_sizes: None,
        river_donk_sizes: None,
        add_allin_threshold: 0.0,
        force_allin_threshold: 0.0,
        merging_threshold: 0.0,
    };
    let mut t = ActionTree::new(tc).unwrap();
    let root = N { river: false, pot: 850, behind: 3650, inv: [0, 0], player: 0, nbets: 0, facing: 0, prev_to: 0, oop_checked: false };
    let mut dump = String::new();
    build(&mut t, &c, &root, &mut vec![], &mut vec![], &mut dump);
    t.back_to_root();
    std::fs::write(format!("{}.tree.txt", a[1]), &dump).unwrap();
    if tree_only {
        println!("tree written");
        return;
    }
    let mut rg = [Range::new(), Range::new()];
    for (p, l) in ranges.lines().take(2).enumerate() {
        let w: Vec<f32> = l.split_whitespace().map(|x| x.parse().unwrap()).collect();
        assert_eq!(w.len(), 1326);
        let mut k = 0;
        for i in 1..52u8 {
            for j in 0..i {
                if w[k] > 0.0 {
                    rg[p].set_weight_by_cards(i, j, w[k]);
                }
                k += 1;
            }
        }
    }
    let cc = CardConfig {
        range: rg,
        flop: flop_from_str("Ks7d2c").unwrap(),
        turn: card_from_str("4h").unwrap(),
        river: NOT_DEALT,
    };
    let mut game = PostFlopGame::with_config(cc, t).unwrap();
    let (mem, _) = game.memory_usage();
    eprintln!("memory {:.0} MB", mem as f64 / 1048576.0);
    game.allocate_memory(false);
    let t0 = std::time::Instant::now();
    let ex = solve(&mut game, max_it, 850.0 * target_pct / 100.0, true);
    let secs = t0.elapsed().as_secs_f64();
    let mut out = String::new();
    let _ = writeln!(out, "exploitability_pct {}", ex / 850.0 * 100.0);
    let _ = writeln!(out, "seconds {secs}");
    for node in 0..2 {
        game.back_to_root();
        if node == 1 {
            game.play(0);
        }
        game.cache_normalized_weights();
        let pl = game.current_player();
        let acts = game.available_actions();
        let strat = game.strategy();
        let nh = game.private_cards(pl).len();
        let w = game.normalized_weights(pl).to_vec();
        let tot: f64 = w.iter().map(|&x| x as f64).sum();
        let freqs: Vec<f64> = (0..acts.len())
            .map(|i| (0..nh).map(|h| strat[i * nh + h] as f64 * w[h] as f64).sum::<f64>() / tot * 100.0)
            .collect();
        let _ = writeln!(out, "node {node} player {pl} actions {}", acts.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(","));
        let _ = writeln!(out, "freq {}", freqs.iter().map(|x| format!("{x:.4}")).collect::<Vec<_>>().join(" "));
        for q in 0..2 {
            let ev = game.expected_values(q);
            let eq = game.equity(q);
            let wq = game.normalized_weights(q);
            let _ = writeln!(out, "player {q} ev {} eq {}", compute_average(&ev, wq), compute_average(&eq, wq));
        }
        if node == 0 {
            let cards = holes_to_strings(game.private_cards(pl)).unwrap();
            let raw = game.weights(pl);
            for h in 0..nh {
                let _ = writeln!(out, "hand {} {} {}", cards[h], raw[h], (0..acts.len()).map(|i| format!("{:.5}", strat[i * nh + h])).collect::<Vec<_>>().join(" "));
            }
        }
    }
    print!("{out}");
}
