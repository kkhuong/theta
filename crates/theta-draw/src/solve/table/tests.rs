//! Tests of the trainer, its views and its strategies together.

use super::spec::{after, bets};
use super::trainer::{add, OpponentRange, Ranges, Row, To, Update};
use super::view::{Seen, View};
use super::*;
use crate::hands::draw_value::Rng;
use crate::rules::{side_pots, BetAction, Hand, Phase, Setup, Street};
use crate::solve::blueprint::{checksum, Blueprint};
use crate::solve::pairs::SamplerSpec;
use crate::solve::strategy::Method;
use crate::solve::tree::{skip_to, Act};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

fn threads() -> usize {
    std::env::var("THREADS")
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(2)
}

/// "percent of a pot step (0: exact), 1 to remember the last bettor, earlier draws remembered".
fn detail(x: &str) -> Detail {
    let parts: Vec<u8> = x.split(',').map(|x| x.parse().unwrap()).collect();
    let (step, bettor) = (u32::from(parts[0]), parts[1]);
    Detail {
        pots: if step == 0 {
            Pots::Exact
        } else {
            Pots::Steps(step)
        },
        bettor: bettor == 1,
        earlier_draws: parts.get(2).copied().unwrap_or(0),
    }
}

fn set<T: std::str::FromStr>(name: &str, or: T) -> T {
    std::env::var(name)
        .ok()
        .and_then(|x| x.parse().ok())
        .unwrap_or(or)
}

/// What `players[0]` wins over `players[1]` in each seat, the others being `players[1]`: mean and standard error.
fn gains(spec: &TableSpec, new: &[&dyn Player], old: &dyn Player, hands: u64) -> Vec<(f64, f64)> {
    let n = spec.setup.stacks.len();
    let mut lost = [0; 2];
    let mut sum = vec![(0.0, 0.0); n];
    for i in 0..hands {
        let mut start = Hand::start(Setup {
            seed: 1_000_003 + i,
            ..spec.setup.clone()
        })
        .unwrap();
        skip_to(&mut start, spec.draws).unwrap();
        let same = play(&start, &vec![old; n], &mut Rng::new(i));
        lost[1] += same.1;
        for (s, &player) in new.iter().enumerate() {
            let mut who = vec![old; n];
            who[s] = player;
            let x = play(&start, &who, &mut Rng::new(i));
            lost[0] += x.1;
            let d = x.0[s] - same.0[s];
            sum[s].0 += d;
            sum[s].1 += d * d;
        }
    }
    eprintln!("  unanswered {lost:?} of {hands} hands");
    let m = hands as f64;
    sum.into_iter()
        .map(|(a, b)| (a / m, ((b / m - (a / m).powi(2)) / m).sqrt()))
        .collect()
}

/// Chips of every bucket against fixed ranges, added up one opponent hand at a time.
#[test]
fn pots_are_split_as_the_rules_split_them() {
    // Three players, the last one all in for less: a main pot for all and a side pot for two.
    let mut spec = TableSpec::whole_hand(4, 200, 3);
    spec.setup.stacks = vec![200, 200, 25, 200];
    let t = TableTrainer::new(spec.clone()).unwrap();
    let kd = &t.buckets;
    let mut h = Hand::start(spec.setup).unwrap();
    // First to act is seat 3: it raises and folds later, so its chips stay in.
    let mut first = true;
    while h.actor().is_some() {
        h = match h.phase() {
            Phase::Drawing => after(&h, Act::Draw(0)),
            _ => {
                let l = h.legal_bets();
                let s = h.actor().unwrap();
                let a = if s == 3 && !first && l.contains(&BetAction::Fold) {
                    BetAction::Fold
                } else if let Some(&r) = l
                    .iter()
                    .find(|a| matches!(a, BetAction::Bet | BetAction::Raise))
                    .filter(|_| h.bets_made() < 3)
                {
                    r
                } else if l.contains(&BetAction::Call) {
                    BetAction::Call
                } else {
                    BetAction::Check
                };
                first &= s != 3;
                after(&h, Act::Bet(a))
            }
        };
    }
    assert!(
        h.folded(3) && !h.folded(0) && h.contrib(2) < h.contrib(0),
        "{:?}",
        (0..4).map(|s| h.contrib(s)).collect::<Vec<_>>()
    );
    // Few buckets each, chosen so that two- and three-way ties happen.
    let strong = |k: usize| {
        kd.labels
            .of
            .iter()
            .position(|&o| o as usize == k)
            .map(|i| crate::hands::combos()[i].key)
            .unwrap()
    };
    let tied = (0..kd.len() - 1)
        .find(|&k| strong(k) == strong(k + 1))
        .unwrap();
    let range = |who: &[usize]| {
        let mut r = vec![0f32; kd.len()];
        who.iter().for_each(|&k| r[k] = 1.0 / who.len() as f32);
        r
    };
    let (a, b, gone) = (
        range(&[tied, tied + 1, 40, 700]),
        range(&[tied + 1, 300, 900]),
        range(&[5, 800]),
    );
    let r = Ranges {
        seats: std::array::from_fn(|s| match s {
            1 => Some(OpponentRange::new(a.clone())),
            2 => Some(OpponentRange::new(b.clone())),
            _ => None,
        }),
        clear: Arc::new(kd.clear(&gone)),
    };
    let got = t.settle(&h, 0, &r);
    let pots = side_pots(
        &(0..4).map(|s| h.contrib(s)).collect::<Vec<_>>(),
        &[false, false, false, true],
    );
    for i in [tied, tied + 1, 0, 41, 500, 899, kd.len() - 1] {
        let mut want = 0.0;
        for (x, wx) in a.iter().enumerate().filter(|x| *x.1 > 0.0) {
            for (y, wy) in b.iter().enumerate().filter(|x| *x.1 > 0.0) {
                let meet: f32 = kd.meet(i, x)
                    * kd.meet(i, y)
                    * gone
                        .iter()
                        .enumerate()
                        .filter(|g| *g.1 > 0.0)
                        .map(|(g, w)| w * kd.meet(i, g))
                        .sum::<f32>();
                let key = [strong(i), strong(x), strong(y)];
                let mut net = -(h.contrib(0) as f32);
                for (chips, who) in &pots {
                    let best = who.iter().map(|&s| key[s]).max().unwrap();
                    if key[0] == best {
                        net +=
                            *chips as f32 / who.iter().filter(|&&s| key[s] == best).count() as f32;
                    }
                }
                want += wx * wy * meet * net;
            }
        }
        assert!(
            (got[i] - want).abs() < 1e-2,
            "bucket {i}: {} for {want}",
            got[i]
        );
    }
}

/// What one pass adds still counts after a hundred million of them.
#[test]
fn late_passes_still_count() {
    let t = TableTrainer::new(TableSpec {
        draws: 1,
        ..TableSpec::whole_hand(2, 45, 1)
    })
    .unwrap();
    let view = View::of(&Hand::start(t.spec.setup.clone()).unwrap(), &t.spec).unwrap();
    let mut rows = HashMap::new();
    // Linear weights: the sum of all passes before, were each to add 1.
    let passes = 1e8f64;
    rows.insert(
        view,
        Row {
            sums: vec![passes * passes / 2.0],
            ..Row::default()
        },
    );
    for _ in 0..1000 {
        add(
            &mut rows,
            Update {
                view,
                to: To::Sums,
                add: vec![0.001],
            },
            passes as f32,
        );
    }
    let grown = rows[&view].sums[0] - passes * passes / 2.0;
    assert!(
        (grown / (1000.0 * passes * 0.001) - 1.0).abs() < 1e-3,
        "{grown}"
    );
}

#[test]
fn the_answer_does_not_depend_on_threads() {
    let run = |threads| {
        let mut t = TableTrainer::new(TableSpec {
            draws: 1,
            ..TableSpec::whole_hand(3, 200, 5)
        })
        .unwrap();
        t.train(8, threads);
        let mut rows: Vec<_> = t
            .rows
            .iter()
            .map(|(v, r)| (format!("{v:?}"), r.regrets.clone(), r.sums.clone()))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        rows
    };
    assert!(run(1) == run(3));
}

/// A grouped table keeps two-way pots apart by who is in them, and three-way pots by nobody's seat.
#[test]
fn a_grouped_table_knows_who_is_in_a_pot_for_two() {
    let spec = TableSpec::deep(6);
    // Everyone folds but these, who call or check and draw one card each.
    let view = |stay: &[usize]| {
        let mut h = Hand::start(spec.setup.clone()).unwrap();
        while h.street() == Street::PreDraw {
            let s = h.actor().unwrap();
            let l = h.legal_bets();
            let a = match h.phase() {
                Phase::Drawing => Act::Draw(1),
                _ if l.contains(&BetAction::Check) => Act::Bet(BetAction::Check),
                _ => Act::Bet(if stay.contains(&s) {
                    BetAction::Call
                } else {
                    BetAction::Fold
                }),
            };
            h = after(&h, a);
        }
        View::of(&h, &spec).unwrap()
    };
    let (button, cutoff) = (view(&[0, 2]), view(&[5, 2]));
    assert_eq!(button.pot, cutoff.pot);
    assert_ne!(button, cutoff);
    assert_eq!(view(&[0, 3, 2]), view(&[5, 3, 2]));
    assert_eq!(button, View::from_bytes(&button.to_bytes()));
}

/// The bytes of the views of many lines at every table size. If this fails, files of earlier trainings would be read
/// wrongly: raise `VIEW_RULES`, and keep a way to read the old ones.
#[test]
fn views_are_made_as_they_always_were() {
    let mut sum = 0u64;
    for players in 2..=6 {
        let spec = TableSpec::kept(players);
        let mut rng = Rng::new(players as u64);
        for _ in 0..400 {
            let mut h = Hand::start(spec.setup.clone()).unwrap();
            while let Some(v) = View::of(&h, &spec) {
                sum = sum.rotate_left(5) ^ checksum(&v.to_bytes());
                assert_eq!(View::from_bytes(&v.to_bytes()), v);
                let b = bets(&h, &spec);
                // Folds are rarer than the rest, so that crowds get to the end too.
                let a = if b.is_empty() {
                    Act::Draw(rng.below(4) as u8)
                } else {
                    Act::Bet(
                        b[if b.len() > 1 && rng.below(5) > 0 {
                            1 + rng.below(b.len() - 1)
                        } else {
                            0
                        }],
                    )
                };
                h = after(&h, a);
            }
        }
    }
    assert_eq!(sum, 2710232872248152650);
}

#[test]
fn lines_that_cost_or_leave_different_chips_are_kept_apart() {
    let at = |spec: &TableSpec, line: &[BetAction]| {
        let h = line
            .iter()
            .fold(Hand::start(spec.setup.clone()).unwrap(), |h, &b| {
                after(&h, Act::Bet(b))
            });
        View::of(&h, spec).unwrap()
    };
    use BetAction::{Call, Fold, Raise};
    // The big blind facing a raise, and facing a raise of a raise.
    let four = TableSpec::deep(4);
    assert_ne!(
        at(&four, &[Call, Raise, Fold]),
        at(&four, &[Raise, Raise, Fold])
    );
    // After the first draw: one bet to pay, and two, with the same last raise.
    let price = |line: &[BetAction]| {
        let mut h = Hand::start(four.setup.clone()).unwrap();
        while h.street() == Street::PreDraw {
            let a = match h.phase() {
                Phase::Drawing => Act::Draw(1),
                _ if h.legal_bets().contains(&BetAction::Check) => Act::Bet(BetAction::Check),
                _ => Act::Bet(Call),
            };
            h = after(&h, a);
        }
        View::of(&line.iter().fold(h, |h, &b| after(&h, Act::Bet(b))), &four).unwrap()
    };
    use BetAction::{Bet, Check};
    assert_ne!(
        price(&[Bet, Call, Raise, Fold]),
        price(&[Check, Bet, Raise, Fold])
    );
    // Chips of a player who folded this round are in the pot.
    assert_eq!(at(&TableSpec::whole_hand(3, 400, 1), &[Raise, Fold]).pot, 5);
    // Short stacks show; deep ones do not.
    let stacks = |chips: u32, more: u32| {
        let mut spec = TableSpec::whole_hand(3, 400, 1);
        spec.setup.stacks = vec![chips, chips, chips + more];
        at(&spec, &[Call])
    };
    assert_ne!(stacks(100, 0), stacks(100, 30));
    assert_eq!(stacks(400, 0), stacks(400, 30));
}

/// Two players: against the heads-up trainer after as many passes.
#[test]
#[ignore = "a minute or more"]
fn two_players_play_like_the_heads_up_trainer() {
    let (draws, passes) = (set("DRAWS", 1u8), set("PASSES", 2000u64));
    let spec = TableSpec {
        draws,
        ..TableSpec::whole_hand(2, 200, 1)
    };
    let at = Instant::now();
    let mut t = TableTrainer::new(spec.clone()).unwrap();
    eprintln!("buckets {:?}", at.elapsed());
    let at = Instant::now();
    t.train(passes, threads());
    eprintln!(
        "table {passes} passes {:?}, {} views",
        at.elapsed(),
        t.views()
    );
    let at = Instant::now();
    let old = Blueprint::train(
        Method::Ranges,
        SamplerSpec {
            draws,
            ..SamplerSpec::long_training(200, 1)
        },
        passes,
        threads(),
        |_| (),
    )
    .unwrap();
    eprintln!("heads-up {:?}", at.elapsed());
    let new = t.strategy();
    eprintln!(
        "new over old, by seat: {:?}",
        gains(&spec, &[&new, &new], &old, set("HANDS", 200_000))
    );
    eprintln!(
        "old over new, by seat: {:?}",
        gains(&spec, &[&old, &old], &new, set("HANDS", 200_000))
    );
}

/// How much a player who knows the others' strategy wins over it, in each seat.
#[test]
#[ignore = "minutes"]
fn what_a_responder_wins() {
    let (players, draws) = (set("PLAYERS", 3usize), set("DRAWS", 1u8));
    let pots = detail(&set("LOOK", "0,1".to_string()));
    let spec = TableSpec {
        draws,
        two_way: pots,
        multiway: pots,
        ..TableSpec::whole_hand(players, 200, 1)
    };
    let mut t = TableTrainer::new(spec.clone()).unwrap();
    let passes = set("PASSES", 1000u64);
    let at = Instant::now();
    t.train(passes, threads());
    eprintln!(
        "{players} players {draws} draws {pots:?}: {passes} passes {:?}, {} views",
        at.elapsed(),
        t.views()
    );
    let s = Arc::new(t.strategy());
    let made: Vec<TableStrategy> = (0..players)
        .map(|p| {
            let mut r = TableTrainer::responder(s.clone(), p, 9).unwrap();
            r.train(passes, threads());
            r.strategy()
        })
        .collect();
    let made: Vec<&dyn Player> = made.iter().map(|x| x as &dyn Player).collect();
    eprintln!(
        "responder wins {:?}",
        gains(&spec, &made, &*s, set("HANDS", 200_000))
    );
}

/// Decisions of a whole hand for each table size and way of looking, and the memory their rows take.
#[test]
#[ignore = "a minute"]
fn how_many_views() {
    for players in set("FROM", 2)..=set("TO", 4usize) {
        for (two, three, max_bets, stack) in [
            ("50,1", "50,0", 4, 400),
            ("25,1", "50,0", 4, 400),
            ("0,1", "50,0", 4, 400),
            ("25,1", "50,1", 4, 400),
            ("25,1", "50,0", 5, 400),
            ("0,1", "0,1", 4, 200),
            ("0,1", "0,1", 8, 200),
            ("0,1", "0,1", 8, 400),
        ] {
            if (stack == 200 || max_bets == 8) != (players == 2) {
                continue;
            }
            let crowd = if players > 3 {
                Crowd::Grouped
            } else {
                Crowd::Exact
            };
            let spec = TableSpec {
                crowd,
                two_way: detail(two),
                multiway: detail(three),
                max_bets,
                ..TableSpec::whole_hand(players, stack, 1)
            };
            let (mut seen, mut actions, mut live) = (std::collections::HashSet::new(), 0, 0);
            let mut left = vec![Hand::start(spec.setup.clone()).unwrap()];
            while let Some(h) = left.pop() {
                let Some(view) = View::of(&h, &spec).filter(|_| seen.len() < 1_500_000) else {
                    continue;
                };
                if !seen.insert(view) {
                    continue;
                }
                live += view.seats.iter().filter(|s| **s != Seen::Gone).count();
                if view.draw {
                    actions += 2;
                    left.extend((0..=spec.max_draw).map(|c| after(&h, Act::Draw(c))));
                } else {
                    let b = bets(&h, &spec);
                    actions += b.len();
                    left.extend(b.into_iter().map(|b| after(&h, Act::Bet(b))));
                }
            }
            let mut by = std::collections::BTreeMap::new();
            seen.iter().for_each(|v| {
                *by.entry((
                    3 - v.left,
                    v.draw,
                    v.seats.iter().filter(|s| **s != Seen::Gone).count(),
                ))
                .or_insert(0) += 1
            });
            if set("SPLIT", 0) > 0 {
                eprintln!("  (street, drawing, players in): views {by:?}");
            }
            let bytes = 1145 * (8 * actions + 2 * live);
            eprintln!("{players}-max, two-way {two}, multiway {three}, {max_bets} bets, {stack} chips: {} views, {:.1} GB", seen.len(), bytes as f64 / 1e9);
        }
    }
}

/// The same count for the hands that are kept, by stack.
#[test]
#[ignore = "minutes"]
fn how_many_views_by_stack() {
    let players = set("PLAYERS", 2usize);
    for stack in set("STACKS", "5 8 12 20 60".to_string())
        .split(' ')
        .map(|x| x.parse().unwrap())
    {
        let spec = TableSpec::kept_with(players, stack);
        let (mut seen, mut floats) = (std::collections::HashSet::new(), 0);
        let mut left = vec![Hand::start(spec.setup.clone()).unwrap()];
        while let Some(h) = left.pop() {
            let Some(view) = View::of(&h, &spec) else {
                continue;
            };
            if !seen.insert(view) {
                continue;
            }
            let b = bets(&h, &spec);
            floats += if view.draw { 2 } else { b.len() };
            if view.draw {
                left.extend((0..=spec.max_draw).map(|c| after(&h, Act::Draw(c))))
            } else {
                left.extend(b.into_iter().map(|b| after(&h, Act::Bet(b))))
            }
        }
        eprintln!(
            "{players}-max, {stack} big blinds: {} views, {:.1} GB",
            seen.len(),
            1145.0 * (8 * floats + 2 * players * seen.len()) as f64 / 1e9
        );
    }
}

/// Two ways of looking at a table, each trained for SECS: what one player of the first wins over a table of the
/// second, and the other way round. A and B: what is remembered of two-way pots; of
/// larger ones; 1 for a grouped crowd.
#[test]
#[ignore = "minutes"]
fn views_head_to_head() {
    let (players, draws, secs) = (
        set("PLAYERS", 3usize),
        set("DRAWS", 1u8),
        set("SECS", 30.0f64),
    );
    let make = |name: &str, or: &str| {
        let text = set(name, or.to_string());
        let x: Vec<&str> = text.split(';').collect();
        let crowd = if x[2] == "1" {
            Crowd::Grouped
        } else {
            Crowd::Exact
        };
        let spec = TableSpec {
            draws,
            two_way: detail(x[0]),
            multiway: detail(x[1]),
            crowd,
            ..TableSpec::whole_hand(players, set("STACK", 400), 1)
        };
        let mut t = TableTrainer::new(spec.clone()).unwrap();
        let at = Instant::now();
        while at.elapsed().as_secs_f64() < secs {
            t.train(4, threads());
        }
        eprintln!("{name} {text}: {} passes, {} views", t.passes(), t.views());
        (spec, t.strategy())
    };
    let ((spec, a), (_, b)) = (make("A", "0,1;0,1;0"), make("B", "50,1;50,1;0"));
    let hands = set("HANDS", 200_000);
    eprintln!(
        "A among B {:.3?}",
        gains(&spec, &vec![&a as &dyn Player; players], &b, hands)
    );
    eprintln!(
        "B among A {:.3?}",
        gains(&spec, &vec![&b as &dyn Player; players], &a, hands)
    );
}

#[test]
fn deep_tables_are_never_all_in() {
    assert!((3..=6).all(|n| TableSpec::kept(n).never_all_in()));
    assert!(!TableSpec::kept(2).never_all_in());
    // Four bets in each round come to 240 chips, 24 big blinds.
    assert!(TableSpec::kept_with(6, 25).never_all_in());
    assert!(!TableSpec::kept_with(6, 24).never_all_in());
}

/// Trains a table from nothing and keeps its strategy: PLAYERS, PASSES, BETS, EARLIER, OUT.
#[test]
#[ignore = "an experiment"]
fn train_with_memory() {
    let mut spec = TableSpec::kept(set("PLAYERS", 2));
    spec.two_way.earlier_draws = set("EARLIER", 0);
    spec.max_bets = set("BETS", spec.max_bets);
    let mut t = TableTrainer::new(spec).unwrap();
    let at = std::time::Instant::now();
    t.train(set("PASSES", 1_000), set("THREADS", 1));
    eprintln!("{} views in {:?}", t.views(), at.elapsed());
    let out: String = set("OUT", String::new());
    t.strategy().save(out.as_ref()).unwrap();
}

/// How many views a table has for 0, 1 and 2 earlier draws remembered: one hand of each is played on. PLAYERS.
#[test]
#[ignore = "a count"]
fn views_by_memory() {
    for earlier in 0..=2 {
        let mut spec = TableSpec::kept(set("PLAYERS", 2));
        spec.two_way.earlier_draws = earlier;
        spec.max_bets = set("BETS", spec.max_bets);
        let (mut seen, mut todo) = (std::collections::HashSet::new(), Vec::new());
        todo.push(Hand::start(spec.setup.clone()).unwrap());
        while let Some(h) = todo.pop() {
            let Some(v) = View::of(&h, &spec) else {
                continue;
            };
            assert_eq!(View::from_bytes(&v.to_bytes()), v);
            if !seen.insert(v) {
                continue;
            }
            let b = bets(&h, &spec);
            if b.is_empty() {
                todo.extend((0..=spec.max_draw).map(|c| after(&h, Act::Draw(c))));
            } else {
                todo.extend(b.into_iter().map(|b| after(&h, Act::Bet(b))));
            }
        }
        eprintln!("{earlier} earlier draws: {} views", seen.len());
    }
}

/// A responder who may only leave the strategy from draw 2 on learns nothing of the rounds before.
#[test]
fn a_responder_starts_where_it_is_told() {
    let mut t = TableTrainer::new(TableSpec::whole_hand(2, 400, 1)).unwrap();
    t.train(8, 2);
    let mut r = TableTrainer::responder(Arc::new(t.strategy()), 0, 3).unwrap();
    r.respond_from(Street::Draw2);
    r.train(24, 2);
    let learned = |from: u8| {
        let has = |x: &(&View, &Row)| !x.1.regrets.is_empty() && x.0.left <= from;
        r.rows.iter().filter(has).count()
    };
    assert!(learned(1) > 0);
    assert_eq!(learned(1), learned(3));
}

/// A solved rest of a hand: how good it gets and how soon. FILE, PLAYERS.
#[test]
#[ignore = "needs a trained file"]
fn the_rest_is_solved() {
    use crate::solve::spot::Choice::{Bet as B, Draw as D};
    use BetAction::{Bet, Call, Fold, Raise};
    let players = set("PLAYERS", 2);
    let file: String = set("FILE", String::new());
    let s = TableStrategy::open_filed(TableSpec::kept(players), file.as_ref()).unwrap();
    let mut line = vec![B(Fold); players - 2];
    line.extend([B(Raise), B(Call), D(1), D(1), B(Bet), B(Call), D(1), D(1)]);
    for passes in [10, 20, 50, 100, 200] {
        let at = s.walk(&line).unwrap().place;
        let begun = std::time::Instant::now();
        let (found, off) = solve(s.spec(), &at, 0.0, passes).unwrap();
        let took = begun.elapsed();
        let checked = loss(&found, &at, Street::Draw3).unwrap() / f64::from(at.hand.pot());
        eprintln!(
            "{passes} passes in {took:?}: {:.3}% of the pot, {:.3}% as kept",
            100.0 * off,
            100.0 * checked
        );
    }
    eprintln!(
        "trained: {:.2}%",
        100.0 * s.loss_after(&line, Street::Draw3).unwrap()
    );
}
