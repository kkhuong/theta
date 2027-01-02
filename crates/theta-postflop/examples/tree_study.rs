//! Bet-size tree study (results/tree_study_2026-12-22): what a simplified bet-size tree costs against a rich
//! reference tree, per player, in chips, measured exactly.
//!
//!   cargo run --release -p theta-postflop --example tree_study -- list
//!   cargo run --release -p theta-postflop --example tree_study -- estimate SPOT [TREE]
//!   cargo run --release -p theta-postflop --example tree_study -- run SPOT OUT_DIR [--trees a,b] [--accuracy PCT]
//!   cargo run --release -p theta-postflop --example tree_study -- probe SPOT TREE ITERS   # convergence check
//!   cargo run --release -p theta-postflop --example tree_study -- translate SPOT TREE PATH   # action translation check
//!
//! TREE: full, a preset (`list`), drop_N (full without bN) or s:N,N,.. (the aggressor's flop sizes).
//!
//! Method, per spot:
//! 1. The rich reference tree F (the preflop aggressor's flop bet at b20 b25 b33 b50 b70 b75 b80 b100 b150; the rest of
//!    the tree as `config` says) is solved to `--accuracy` % of the pot.
//! 2. Each simplified tree S (only the aggressor's flop sizes differ, a subset of F's) is solved to the same accuracy.
//! 3. For each player P, S's strategy for P is nodelocked into F at every decision of P (whole nodes, every runout),
//!    and the other player's best response in F is measured exactly (`Game::exploitability`, one walk; no solving).
//!    Where the other player takes an action S does not have (a size of F only), P answers as S answers the nearest
//!    size S has (bets by their size as a share of the pot after calling; all-in to all-in): action translation, as a
//!    player with the simplified tree would play. P's actions map back to F's actions the same way; S's sizes are F's
//!    own, so P's own actions map exactly.
//! 4. P's EV loss = the other player's best-response value against P's S strategy minus the same against P's own F
//!    strategy (chips; zero-sum chip EV, no rake). Both sides use exact best responses, so the only noise is how far
//!    F's own strategy is from F's equilibrium (F's per-player exploitability, printed beside it as the noise band).
//!
//! Chips: 1 bb = 10 chips. No ante (chip EV). Output: one JSON line per tree in OUT_DIR/SPOT.jsonl.

use theta_runtime::error::Error;
use theta_runtime::err;
use std::collections::HashMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

use serde_json::{json, Value};
use theta_postflop::cards::parse_board;
use theta_postflop::range::Range;
use theta_postflop::solver::BuildOptions;
use theta_postflop::tree::{StreetSizes, TreeConfig};
use theta_postflop::Game;

const BB: f64 = 10.0;

// Study ranges: fixed approximations of common 100bb / 40bb preflop ranges (written for this study; no outside solver's
// files). OOP first in each pair.
const BB_VS_BTN: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q5s,J9s-J7s,T9s-T7s,96s+,86s+,75s+,64s+,53s+,43s,A9o-A2o,K9o-K7o,Q8o+,J8o+,T8o+,98o,87o,76o";
const BTN_OPEN: &str = "22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A8o+,KTo+,QTo+,JTo";
const CO_OPEN: &str = "22+,A2s+,K8s+,Q9s+,J9s+,T8s+,97s+,87s,76s,65s,ATo+,KJo+,QJo";
const BTN_FLAT_VS_CO: &str =
    "22-JJ,A2s-AJs,K9s-KQs,Q9s+,J9s+,T8s+,97s+,86s+,76s,65s,54s,AJo-AQo,KJo+,QJo";
const BB_3BET_VS_BTN: &str = "TT+,AJs+,KQs,AQo+,A5s-A2s,KTs-KJs,QTs+,JTs,T9s,98s,87s,76s,65s";
const BTN_CALL_3BET: &str = "77-QQ,A9s-AQs,KTs+,QTs+,JTs,T9s,98s,87s,AJo-AQo,KQo";
const BTN_3BET_VS_CO: &str = "TT+,AJs+,KQs,AKo,A5s-A3s,KTs-KJs,QTs+,JTs,T9s,98s,87s";
const CO_CALL_3BET: &str = "77-QQ,ATs-AQs,KJs+,QJs,JTs,T9s,AJo-AQo,KQo";
const BTN_OPEN_40: &str =
    "22+,A2s+,K4s+,Q7s+,J8s+,T8s+,97s+,86s+,75s+,65s,54s,A4o+,K9o+,Q9o+,J9o+,T9o";
const BB_VS_BTN_40: &str = "99-22,A9s-A2s,K9s-K2s,Q9s-Q4s,J9s-J6s,T9s-T6s,95s+,85s+,74s+,64s+,53s+,43s,A9o-A2o,KTo-K5o,Q8o+,J8o+,T8o+,97o+,87o,76o";

struct Spot {
    name: &'static str,
    about: &'static str,
    board: &'static str,
    pot_bb: f64,
    stack_bb: f64,
    oop: &'static str,
    ip: &'static str,
    /// The preflop aggressor (0 OOP, 1 IP): their flop bet menu is what the trees vary.
    agg: usize,
}

const SPOTS: &[Spot] = &[
    Spot {
        name: "srp100_btn_bb_k72r",
        about: "SRP BTN (2.5bb) vs BB, 100bb",
        board: "Kh7d2c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        agg: 1,
    },
    Spot {
        name: "srp100_btn_bb_a83r",
        about: "SRP BTN (2.5bb) vs BB, 100bb",
        board: "As8h3d",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        agg: 1,
    },
    Spot {
        name: "srp100_btn_bb_t98tt",
        about: "SRP BTN (2.5bb) vs BB, 100bb",
        board: "Th9h8c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        agg: 1,
    },
    Spot {
        name: "srp100_btn_bb_554r",
        about: "SRP BTN (2.5bb) vs BB, 100bb",
        board: "5s5d4c",
        pot_bb: 5.5,
        stack_bb: 97.5,
        oop: BB_VS_BTN,
        ip: BTN_OPEN,
        agg: 1,
    },
    Spot {
        name: "srp100_co_btn_q64r",
        about: "SRP CO (2.5bb) vs BTN call, 100bb",
        board: "Qd6s4h",
        pot_bb: 6.5,
        stack_bb: 97.5,
        oop: CO_OPEN,
        ip: BTN_FLAT_VS_CO,
        agg: 1,
    },
    Spot {
        name: "srp100_co_btn_j95tt",
        about: "SRP CO (2.5bb) vs BTN call, 100bb",
        board: "Js9s5d",
        pot_bb: 6.5,
        stack_bb: 97.5,
        oop: CO_OPEN,
        ip: BTN_FLAT_VS_CO,
        agg: 1,
    },
    Spot {
        name: "3bp100_bb_btn_a94r",
        about: "3-bet pot BB (11bb) vs BTN call, 100bb",
        board: "Ac9d4h",
        pot_bb: 22.5,
        stack_bb: 89.0,
        oop: BB_3BET_VS_BTN,
        ip: BTN_CALL_3BET,
        agg: 0,
    },
    Spot {
        name: "3bp100_bb_btn_k72r",
        about: "3-bet pot BB (11bb) vs BTN call, 100bb",
        board: "Kh7d2c",
        pot_bb: 22.5,
        stack_bb: 89.0,
        oop: BB_3BET_VS_BTN,
        ip: BTN_CALL_3BET,
        agg: 0,
    },
    Spot {
        name: "3bp100_co_btn_t84r",
        about: "3-bet pot BTN (8bb) vs CO call, 100bb (CO OOP)",
        board: "Ts8c4d",
        pot_bb: 17.5,
        stack_bb: 92.0,
        oop: CO_CALL_3BET,
        ip: BTN_3BET_VS_CO,
        agg: 1,
    },
    Spot {
        name: "srp40_btn_bb_k72r",
        about: "SRP BTN (2.2bb) vs BB, 40bb",
        board: "Kh7d2c",
        pot_bb: 4.9,
        stack_bb: 37.8,
        oop: BB_VS_BTN_40,
        ip: BTN_OPEN_40,
        agg: 1,
    },
    Spot {
        name: "srp40_btn_bb_865tt",
        about: "SRP BTN (2.2bb) vs BB, 40bb",
        board: "8h6h5c",
        pot_bb: 4.9,
        stack_bb: 37.8,
        oop: BB_VS_BTN_40,
        ip: BTN_OPEN_40,
        agg: 1,
    },
];

/// The reference tree's flop sizes for the preflop aggressor (% of the pot). Every simplified tree is a subset.
/// b200 is back in (2026-12-23): the stall it caused beside the smaller sizes was a solver bug (CFR walks froze the
/// traverser's decisions below nodes the opponent no longer reached), fixed on theta-zero-reach-fix; see
/// results/b200_stall_2026-12-23.
const RICH_FLOP: &[f64] = &[
    20.0, 25.0, 33.0, 50.0, 70.0, 75.0, 80.0, 100.0, 150.0, 200.0,
];
/// Every tree's turn and river: one bet size and all-in for both players; raises all-in only.
const LATER: &[f64] = &[75.0];
/// Flop raises (both players): one size (% of the pot after calling) and all-in; a re-raise is all-in only.
const FLOP_RAISE: &[f64] = &[60.0];

/// (name, the aggressor's flop bets). `drop_N` trees (F without flop size bN) are made by `tree()`.
const TREES: &[(&str, &[f64])] = &[
    ("b20", &[20.0]),
    ("b25", &[25.0]),
    ("b33", &[33.0]),
    ("b50", &[50.0]),
    ("b75", &[75.0]),
    ("b20_b75", &[20.0, 75.0]),
    ("b25_b75", &[25.0, 75.0]),
    ("b33_b75", &[33.0, 75.0]),
    ("b33_b150", &[33.0, 150.0]),
    ("b25_b100", &[25.0, 100.0]),
    ("b200", &[200.0]),
    ("b150", &[150.0]),
];

/// The aggressor's flop bets of the tree named `name`: "full", one of TREES, or "drop_N".
fn tree(name: &str) -> Result<Vec<f64>, Error> {
    if name == "full" || name == "self" {
        return Ok(RICH_FLOP.to_vec());
    }
    if let Some(list) = name.strip_prefix("s:") {
        return list
            .split(',')
            .map(|x| x.parse::<f64>().map_err(|_| err!("bad size {x}")))
            .collect();
    }
    if let Some(x) = name.strip_prefix("drop_") {
        let x: f64 = x.parse().map_err(|_| err!("bad tree {name}"))?;
        if !RICH_FLOP.contains(&x) {
            return Err(err!(
                "{name}: b{x} is not a flop size of the reference tree"
            ));
        }
        return Ok(RICH_FLOP.iter().copied().filter(|&s| s != x).collect());
    }
    let t = TREES
        .iter()
        .find(|t| t.0 == name)
        .ok_or_else(|| err!("unknown tree {name}"))?;
    Ok(t.1.to_vec())
}

/// Both players' menus: the aggressor's flop bets as given; the other player has no flop lead when OOP (it
/// checks to the raiser; check-raise to 60 % only) and a b33 stab after a check when IP; turn and river b75 and
/// all-in for both, raises all-in only.
fn config(spot: &Spot, agg_flop: &[f64]) -> TreeConfig {
    let later = StreetSizes {
        bet: LATER.to_vec(),
        raise: vec![],
        reraise: vec![],
        donk: None,
        allin: true,
    };
    let flop_agg = StreetSizes {
        bet: agg_flop.to_vec(),
        raise: FLOP_RAISE.to_vec(),
        reraise: vec![vec![]],
        donk: None,
        allin: true,
    };
    let flop_other = if spot.agg == 1 {
        StreetSizes {
            bet: vec![],
            raise: FLOP_RAISE.to_vec(),
            reraise: vec![vec![]],
            donk: None,
            allin: false,
        }
    } else {
        StreetSizes {
            bet: vec![33.0],
            raise: FLOP_RAISE.to_vec(),
            reraise: vec![vec![]],
            donk: None,
            allin: true,
        }
    };
    let streets = |flop: StreetSizes| [flop, later.clone(), later.clone()];
    let sizes = if spot.agg == 1 {
        [streets(flop_other), streets(flop_agg)]
    } else {
        [streets(flop_agg), streets(flop_other)]
    };
    TreeConfig {
        board: parse_board(spot.board).unwrap(),
        pot: spot.pot_bb * BB,
        eff_stack: spot.stack_bb * BB,
        sizes,
        cap: 3,
        allin_threshold: 0.0,
        caps: Default::default(),
        chip_unit: 1.0,
        allin_commit: [0.0; 3],
        ..Default::default()
    }
}

fn ranges(spot: &Spot) -> (Range, Range) {
    (
        Range::parse(spot.oop).unwrap(),
        Range::parse(spot.ip).unwrap(),
    )
}

/// `low_memory`: f32 regrets without strategy sums, DCFR+ and the last iterate as the answer (half the memory; the
/// nodelock walk and the best response read the last iterate, `fast::average_of`).
fn build(spot: &Spot, t: &[f64], low_memory: bool) -> Game {
    let (o, i) = ranges(spot);
    let make = || {
        Game::with_options(
            config(spot, t),
            [&o, &i],
            BuildOptions {
                compressed: false,
                isomorphic: true,
            },
        )
        .unwrap()
    };
    if !low_memory {
        return make();
    }
    let mut g = theta_postflop::tree::build_without_sums(make);
    g.set_kernel_options(theta_postflop::kernel::KernelOptions {
        variant: theta_postflop::kernel::CfrVariant::DcfrPlus,
        prune: None,
        last_iterate: true,
    });
    g
}

/// Solves to `pct` % of the pot (checked every 20 iterations, at most `max` iterations): (iterations, exploitability
/// in chips, seconds).
fn solve(g: &mut Game, pct: f64, max: u32) -> (u32, f64, f64) {
    let t0 = Instant::now();
    let target = pct / 100.0 * g.cfg.pot;
    let mut it = 0;
    loop {
        g.iterate();
        it += 1;
        if it % 20 == 0 || it >= max {
            let e = g.exploitability_fast().0;
            if e <= target || it >= max {
                return (it, e, t0.elapsed().as_secs_f64());
            }
        }
    }
}

fn peak_rss_bytes() -> u64 {
    theta_runtime::os::peak_rss_bytes().unwrap_or(0)
}

/// Betting state along a path: pot before the street, chips in on the street, who acts.
#[derive(Clone, Copy)]
struct St {
    pot: f64,
    inv: [f64; 2],
    actor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Fold,
    Call,
    Bet { frac: f64, allin: bool },
}

fn is_action(tok: &str) -> bool {
    tok == "f" || tok == "c" || (tok.starts_with('b') && tok[1..].parse::<f64>().is_ok())
}

impl St {
    fn start(pot: f64) -> St {
        St {
            pot,
            inv: [0.0; 2],
            actor: 0,
        }
    }
    /// `b<to>` tokens are chips invested since the root (all streets), so `inv` is never reset: a card only hands the
    /// first action of the new street to OOP.
    fn kind(&self, tok: &str, stack0: f64) -> Kind {
        match tok {
            "f" => Kind::Fold,
            "c" => Kind::Call,
            _ => {
                let to: f64 = tok[1..].parse().unwrap();
                let (me, op) = (self.actor, 1 - self.actor);
                let after_call =
                    self.pot + self.inv[0] + self.inv[1] + (self.inv[op] - self.inv[me]).max(0.0);
                let frac = (to - self.inv[op]) / after_call;
                Kind::Bet {
                    frac,
                    allin: stack0 - to < 0.5,
                }
            }
        }
    }
    fn apply(&mut self, tok: &str) {
        if !is_action(tok) {
            self.actor = 0;
            return;
        }
        match tok {
            "f" => {}
            "c" => self.inv[self.actor] = self.inv[1 - self.actor],
            _ => self.inv[self.actor] = tok[1..].parse().unwrap(),
        }
        self.actor ^= 1;
    }
}

/// The index in `cands` that plays the role of `want`: the same kind; a bet the all-in where both are all-ins, else the
/// nearest size (ratio of the shares of the pot), else the all-in; no bet left: call.
fn nearest(want: Kind, cands: &[Kind]) -> Option<usize> {
    let find = |f: &dyn Fn(&Kind) -> bool| cands.iter().position(f);
    match want {
        Kind::Fold => find(&|k| *k == Kind::Fold),
        Kind::Call => find(&|k| *k == Kind::Call),
        Kind::Bet { frac, allin } => {
            let allin_i = find(&|k| matches!(k, Kind::Bet { allin: true, .. }));
            if allin {
                if let Some(i) = allin_i {
                    return Some(i);
                }
            }
            let sized = cands
                .iter()
                .enumerate()
                .filter_map(|(i, k)| match k {
                    Kind::Bet {
                        frac: f,
                        allin: false,
                    } => Some((i, (f / frac).ln().abs())),
                    _ => None,
                })
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|x| x.0);
            sized.or(allin_i).or_else(|| find(&|k| *k == Kind::Call))
        }
    }
}

/// S's strategy for the decision of F at `path` (F's actions `f_tokens`), mapped onto F's actions; None where the
/// translated line in S does not reach a decision of the same player.
struct Translator<'a> {
    s: &'a Game,
    pot0: f64,
    stack0: f64,
    children: HashMap<String, Vec<String>>,
    fallbacks: usize,
    mapped: usize,
    trace: bool,
}

impl Translator<'_> {
    fn s_children(&mut self, path: &str) -> Option<Vec<String>> {
        if let Some(c) = self.children.get(path) {
            return Some(c.clone());
        }
        let c = self.s.children_at(path).ok()?;
        self.children.insert(path.to_string(), c.clone());
        Some(c)
    }

    fn rows(
        &mut self,
        path: &str,
        player: usize,
        f_tokens: &[String],
        nh: usize,
    ) -> Result<Vec<f32>, Error> {
        let toks = theta_postflop::tree::path_tokens(path)?;
        let (mut sf, mut ss) = (St::start(self.pot0), St::start(self.pot0));
        let mut s_path = String::from("r:0");
        for t in &toks {
            if is_action(t) {
                let want = sf.kind(t, self.stack0);
                let cands = self
                    .s_children(&s_path)
                    .ok_or_else(|| err!("no node {s_path} in S"))?;
                // S's translated line already closed the street (a deal comes next) where F's goes on betting: no
                // counterpart decision (a card token is not an action and has no size).
                if !cands.iter().all(|c| is_action(c)) {
                    return Err(err!("{s_path} is a deal in S, F still acts ({t})"));
                }
                let kinds: Vec<Kind> = cands.iter().map(|c| ss.kind(c, self.stack0)).collect();
                let i = nearest(want, &kinds)
                    .ok_or_else(|| err!("{s_path}: nothing like {t} among {cands:?}"))?;
                if self.trace {
                    println!(
                        "{s_path}: {t} {want:?} -> {} among {cands:?} {kinds:?}",
                        cands[i]
                    );
                }
                sf.apply(t);
                ss.apply(&cands[i]);
                s_path.push(':');
                s_path.push_str(&cands[i]);
            } else {
                sf.apply(t);
                ss.apply(t);
                s_path.push(':');
                s_path.push_str(t);
            }
        }
        let (p, srow) = self.s.strategy_at(&s_path)?;
        if p != player {
            return Err(err!("{s_path} is the other player's decision"));
        }
        let s_tokens = self.s_children(&s_path).ok_or("no children")?;
        let f_kinds: Vec<Kind> = f_tokens.iter().map(|c| sf.kind(c, self.stack0)).collect();
        let mut out = vec![0f32; f_tokens.len() * nh];
        for (j, st) in s_tokens.iter().enumerate() {
            let k = nearest(ss.kind(st, self.stack0), &f_kinds)
                .ok_or_else(|| err!("{s_path}: {st} has no match in {f_tokens:?}"))?;
            for h in 0..nh {
                out[k * nh + h] += srow[j * nh + h];
            }
        }
        Ok(out)
    }
}

/// Frequencies of the decision at `path` over the acting player's range: (token, share).
fn freqs(g: &Game, path: &str) -> Value {
    let Ok((p, row)) = g.strategy_at(path) else {
        return Value::Null;
    };
    let toks = g.children_at(path).unwrap_or_default();
    let w = &g.t.weights[p];
    let hands = &g.t.hands[p];
    let board = &g.cfg.board;
    let live: Vec<f64> = (0..w.len())
        .map(|h| {
            if board.contains(&hands[h].0) || board.contains(&hands[h].1) {
                0.0
            } else {
                w[h] as f64
            }
        })
        .collect();
    let tw: f64 = live.iter().sum();
    let nh = w.len();
    let mut m = serde_json::Map::new();
    for (k, t) in toks.iter().enumerate() {
        let f: f64 = (0..nh)
            .map(|h| row[k * nh + h] as f64 * live[h])
            .sum::<f64>()
            / tw;
        m.insert(t.clone(), json!((f * 10000.0).round() / 10000.0));
    }
    Value::Object(m)
}

fn spot_of(name: &str) -> &'static Spot {
    SPOTS
        .iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("unknown spot {name}; `list` shows them"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("list") => {
            for s in SPOTS {
                println!("{:22} {:7} pot {:5}bb stack {:5}bb  {}", s.name, s.board, s.pot_bb, s.stack_bb, s.about);
            }
            println!("trees: full, {}, drop_N for N in {:?}", TREES.iter().map(|t| t.0).collect::<Vec<_>>().join(", "), RICH_FLOP);
        }
        Some("estimate") => {
            let spot = spot_of(&args[1]);
            let t = tree(args.get(2).map(String::as_str).unwrap_or("full")).unwrap();
            let (o, i) = ranges(spot);
            let e = theta_postflop::estimate::estimate(&config(spot, &t), [&o, &i], 0, 0.3).unwrap();
            println!(
                "{} hands {:?} isomorphic f32 {:.2} GB, 16-bit {:.2} GB, s/iter {:.3}",
                spot.name,
                e.hands,
                e.bytes_isomorphic as f64 / 1e9,
                e.bytes_isomorphic_compressed as f64 / 1e9,
                e.seconds_per_iteration_isomorphic
            );
        }
        Some("run") => run(&args[1..]),
        Some("translate") => {
            // translate SPOT TREE PATH: how F's line PATH maps into TREE (a check of the action translation).
            let spot = spot_of(&args[1]);
            let s = build(spot, &tree(&args[2]).unwrap(), false);
            println!("cfg pot {} stack {} allin_threshold {}", s.cfg.pot, s.cfg.eff_stack, s.cfg.allin_threshold);
            let path = &args[3];
            let mut tr = Translator {
                s: &s,
                pot0: spot.pot_bb * BB,
                stack0: spot.stack_bb * BB,
                children: HashMap::new(),
                fallbacks: 0,
                mapped: 0,
                trace: true,
            };
            let toks = s.children_at(path).unwrap_or_default();
            println!("{:?}", tr.rows(path, 0, &toks, 1).map(|r| r.len()));
        }
        Some("probe") => {
            // probe SPOT TREE ITERS: exploitability every 50 iterations (a convergence check).
            let spot = spot_of(&args[1]);
            let t = tree(&args[2]).unwrap();
            let n: u32 = args[3].parse().unwrap();
            let mut g = build(spot, &t, false);
            let t0 = Instant::now();
            for it in 1..=n {
                g.iterate();
                if it % 50 == 0 {
                    let (e, br) = g.exploitability_fast();
                    let ev = g.ev_fast();
                    println!("{it} {:.3}% pot gaps {:.2} {:.2} chips {:.0}s", e / g.cfg.pot * 100.0, br[0] - ev[0], br[1] - ev[1], t0.elapsed().as_secs_f64());
                }
            }
        }
        _ => eprintln!("usage: tree_study list | estimate SPOT [TREE] | run SPOT OUT_DIR [--trees a,b] [--accuracy PCT] [--max-iters N] [--low-memory] | probe SPOT TREE ITERS | translate SPOT TREE PATH"),
    }
}

fn run(args: &[String]) {
    let spot = spot_of(&args[0]);
    let out_dir = std::path::PathBuf::from(&args[1]);
    std::fs::create_dir_all(&out_dir).unwrap();
    let mut trees: Vec<String> = TREES.iter().map(|t| t.0.to_string()).collect();
    let mut pct = 0.3;
    let mut max = 1500u32;
    let mut c16 = false;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--trees" => trees = args[i + 1].split(',').map(String::from).collect(),
            "--accuracy" => pct = args[i + 1].parse().unwrap(),
            "--max-iters" => max = args[i + 1].parse().unwrap(),
            "--low-memory" => {
                c16 = true;
                i += 1;
                continue;
            }
            o => panic!("unknown option {o}"),
        }
        i += 2;
    }
    let pot = spot.pot_bb * BB;
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(out_dir.join(format!("{}.jsonl", spot.name)))
        .unwrap();
    let common = json!({"spot": spot.name, "about": spot.about, "board": spot.board, "pot_bb": spot.pot_bb, "stack_bb": spot.stack_bb,
                        "ante": "none (chip EV; blinds and open only)", "chips_per_bb": BB, "accuracy_pct": pct, "storage": if c16 { "f32 low_memory (last iterate)" } else { "f32" }, "threads": rayon::current_num_threads()});

    // 1. The reference tree.
    let full_t = tree("full").unwrap();
    let t0 = Instant::now();
    let mut f = build(spot, &full_t, c16);
    let f_build = t0.elapsed().as_secs_f64();
    let f_mem = f.memory_bytes();
    let (f_it, f_expl, f_secs) = solve(&mut f, pct, max);
    let (f_expl2, f_br) = f.exploitability_fast();
    let f_ev = f.ev_fast();
    let snap = out_dir.join(format!(".{}.full.theta", spot.name));
    theta_postflop::save::save(
        &f,
        "{}",
        std::fs::File::create(&snap).unwrap(),
        Default::default(),
    )
    .unwrap();
    let line = json!({"common": common, "tree": "full", "sizes": full_t, "iterations": f_it, "exploitability_pct": f_expl / pot * 100.0,
                      "exploitability_exact_pct": f_expl2 / pot * 100.0, "br_chips": f_br, "ev_chips": f_ev,
                      "per_player_gap_bb": [(f_br[0] - f_ev[0]) / BB, (f_br[1] - f_ev[1]) / BB],
                      "solve_s": f_secs, "build_s": f_build, "memory_bytes": f_mem, "peak_rss_bytes": peak_rss_bytes(),
                      "oop_root": freqs(&f, "r:0"), "ip_after_check": freqs(&f, "r:0:c")});
    writeln!(out, "{line}").unwrap();
    out.flush().unwrap();
    eprintln!(
        "{}: full {f_it} it, {:.3}% pot, {f_secs:.0}s, {:.2} GB",
        spot.name,
        f_expl / pot * 100.0,
        f_mem as f64 / 1e9
    );

    // 2-4. Each simplified tree.
    for name in &trees {
        let st = tree(name).unwrap();
        let t0 = Instant::now();
        let mut s = build(spot, &st, c16);
        let s_build = t0.elapsed().as_secs_f64();
        let s_mem = s.memory_bytes();
        // "self": F's own solved strategy as S (the method's check: every player must lose exactly 0).
        let (s_it, s_expl, s_secs) = if name == "self" {
            theta_postflop::save::install(&mut s, &mut std::fs::File::open(&snap).unwrap())
                .unwrap();
            (f_it, f_expl, 0.0)
        } else {
            solve(&mut s, pct, max)
        };
        let mut loss = [0.0f64; 2];
        let mut info = vec![];
        for p in 0..2 {
            let tr = Translator {
                s: &s,
                pot0: pot,
                stack0: spot.stack_bb * BB,
                children: HashMap::new(),
                fallbacks: 0,
                mapped: 0,
                trace: false,
            };
            let nh = f.t.hands[p].len();
            // The function is called from the walk's threads (`lock_decisions` walks the deals in parallel): the
            // translator (its cache and counts) behind a lock.
            let shared = Mutex::new(tr);
            let locked = f
                .lock_decisions(p, &|_| false, &|d| {
                    let mut tr = shared.lock().unwrap();
                    let steps: Vec<String> = (0..d.actions.len()).map(|action| d.step(action).to_string()).collect();
                match tr.rows(d.path, p, &steps, nh) {
                        Ok(r) => {
                            tr.mapped += 1;
                            (Some(r), ())
                        }
                        Err(why) => {
                            if tr.fallbacks < 3 {
                                eprintln!("  left at the reference strategy: {} ({why})", d.path);
                            }
                            tr.fallbacks += 1;
                            (None, ())
                        }
                    }
                })
                .unwrap();
            let tr = shared.into_inner().unwrap();
            let (_, br) = f.exploitability_fast();
            loss[p] = br[1 - p] - f_br[1 - p];
            info.push(json!({"player": if p == 0 { "OOP" } else { "IP" }, "decisions_locked": locked.locked.len(), "translated": tr.mapped,
                             "left_at_reference_strategy": tr.fallbacks, "opponent_br_chips": br[1 - p]}));
            // Back to F's own strategy: locks off, F's numbers from the snapshot (a fresh build if the locks expanded the
            // suit-isomorphic tree).
            f.unlock_decisions(p, &|_| false);
            if !f.is_isomorphic() {
                f = build(spot, &full_t, c16);
            }
            theta_postflop::save::install(&mut f, &mut std::fs::File::open(&snap).unwrap())
                .unwrap();
        }
        let line = json!({"common": common, "tree": name, "sizes": st, "iterations": s_it, "exploitability_pct": s_expl / pot * 100.0,
                          "solve_s": s_secs, "build_s": s_build, "memory_bytes": s_mem, "peak_rss_bytes": peak_rss_bytes(),
                          "ev_loss_bb": [loss[0] / BB, loss[1] / BB], "ev_loss_pct_pot": [loss[0] / pot * 100.0, loss[1] / pot * 100.0],
                          "noise_band_bb": [(f_br[1] - f_ev[1]).max(0.0) / BB, (f_br[0] - f_ev[0]).max(0.0) / BB],
                          "time_saved_pct": (1.0 - s_secs / f_secs) * 100.0, "memory_saved_pct": (1.0 - s_mem as f64 / f_mem as f64) * 100.0,
                          "locks": info, "oop_root": freqs(&s, "r:0"), "ip_after_check": freqs(&s, "r:0:c")});
        writeln!(out, "{line}").unwrap();
        out.flush().unwrap();
        eprintln!(
            "{}: {name} {s_it} it {s_secs:.0}s, loss OOP {:.3}bb IP {:.3}bb",
            spot.name,
            loss[0] / BB,
            loss[1] / BB
        );
    }
    let _ = std::fs::remove_file(&snap);
}
