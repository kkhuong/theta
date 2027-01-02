//! The bunching effect's solver parts ([`crate::bunching`], [`Solver::set_bunching`]).

use super::*;
use crate::tree::GeneralRules;

fn evs(weight: f64) -> HandEvs {
    HandEvs {
        ev: vec![1.0; N],
        weight: vec![weight; N],
        kind: 3,
    }
}

/// Children that outweigh their node are broken bookkeeping, with the bunching effect too: until 2026-12-24 it let them, by
/// half the node's weight and more, because the showdowns' weights carried what the folders do and the folds' did not.
#[test]
fn an_excess_is_an_error() {
    let node = evs(1.0);
    let (small, tiny) = (evs(1.0 + 1e-8), evs(1.0 + 1e-10));
    let combine = |a: &HandEvs, b: &HandEvs, check| combine_for_other_player(&[a, b], true, check, "t", None);
    assert!(combine(&node, &small, Outweigh::Strict).is_err());
    assert!(combine(&node, &tiny, Outweigh::Strict).is_ok());
    assert!(combine(&evs(-0.1), &small, Outweigh::Strict).is_err());
    assert!(combine(&node, &evs(1.6), Outweigh::Off).is_ok());
    // Reading: the same, but where a child does not know the player's cards.
    assert!(combine(&node, &small, Outweigh::Known).is_err());
    let blind = HandEvs { kind: 2, ..evs(1.1) };
    assert!(combine(&node, &blind, Outweigh::Known).is_ok() && combine(&node, &blind, Outweigh::Strict).is_err());
    let w = |weight: f64| WeightedEv { ev: 1.0, weight };
    assert!(combine_totals(&[w(1.0), w(1.0001)]).is_err());
    assert!(combine_totals(&[w(1.0), w(1.000001)]).is_ok());
    assert!(combine_totals(&[w(0.0070), w(0.0071)]).is_err());
    assert!(combine_totals(&[w(-0.1), w(0.05)]).is_err());
}

/// A three-handed tree with raises (General rules), 15bb each, no ante, chip EV.
fn raise_tree(bunching: Bunching) -> Solver {
    let setup = HandSetup::new(vec![150_000; 3], 10_000, 5_000, 0);
    let rules = TreeRules::General(GeneralRules::default());
    let mut s = Solver::with_rules(
        setup,
        EquityModel::ChipEv { rake: None },
        3,
        AlgorithmKind::FictitiousPlay,
        &rules,
        CheckRules::default(),
    )
    .unwrap();
    s.set_bunching(bunching).unwrap();
    s
}

/// Two-way showdowns after a third player put chips in and then folded: the bunching effect counts that player
/// as a folder whose range is the product of their actions on the way (the raise or call, then the fold), next
/// to the players who only folded.
#[test]
fn third_player_who_folded_is_a_folder() {
    let mut s = raise_tree(Bunching::Folded);
    s.iterate(40).unwrap();
    // The tables are refreshed before each iteration's update; refresh them for the strategies as they are now.
    s.refresh_bunching().unwrap();
    let mut checked = 0;
    for (index, node) in s.nodes.iter().enumerate() {
        let NodeKind::End(end) = &node.kind else {
            continue;
        };
        let Some(triple) = &end.own.triple else { continue };
        if end.own.kind != EndKind::Showdown2 {
            continue;
        }
        let third = *triple
            .players
            .iter()
            .find(|p| !node.players().contains(p))
            .expect("a third player");
        let b = end
            .own.bunch
            .as_ref()
            .unwrap_or_else(|| panic!("{}: no bunching", node.path_string()));
        let i = b
            .folders
            .iter()
            .position(|f| s.nodes[f.last().unwrap().0].decision().unwrap().actor == third)
            .unwrap_or_else(|| panic!("{}: the third player is not a folder", node.path_string()));
        let actions = &b.folders[i];
        assert!(
            actions.len() >= 2,
            "{}: the third player put chips in before folding",
            node.path_string()
        );
        // The range the table was built from: the product of the actions' frequencies (within the refresh tolerance).
        let mut want = vec![1.0; N];
        for &(d, child) in actions {
            let d = s.nodes[d].decision().unwrap();
            assert_eq!(d.actor, third);
            for (w, f) in want.iter_mut().zip(&d.own.strategy[child]) {
                *w *= f;
            }
        }
        let have = &b.folds[i];
        assert!(
            want.iter()
                .zip(have)
                .all(|(w, h)| (w - h).abs() <= 0.002 + 1e-12),
            "{}: folder range",
            node.path_string()
        );
        assert!(index > 0);
        checked += 1;
    }
    assert!(
        checked > 0,
        "the tree has two-way showdowns after a third player folded"
    );
    for p in 0..3 {
        let x = s.exploitability(p).unwrap();
        assert!(x.is_finite(), "player {p}: {x}");
    }
}

/// With the bunching effect on, a raise tree's totals (`Solver::ev`, exploitability) broke HRC's check that a decision's
/// children do not outweigh it ("children outweigh the node: 0.0536 > 0.0519" on theta-batch-1222e). The check was loose
/// for a while; it is strict again.
#[test]
fn raise_tree_totals_with_bunching() {
    let mut s = raise_tree(Bunching::Folded);
    s.iterate(40).unwrap();
    for p in 0..3 {
        let ev = s.ev(p).unwrap();
        let x = s.exploitability(p).unwrap();
        assert!(ev.is_finite() && x.is_finite(), "player {p}: ev {ev}, exploitability {x}");
    }
}

/// This solve (6-max 25bb, 2.2bb / all-in, CFR+, BB ante 1bb posted first, from the stack, chip EV; the preflop GPU bench's
/// nash6_cfr) failed `ev` after 40 iterations with "children outweigh the node: 0.026295 > 0.025973" (1.2 % over), on the
/// CPU: the bunched showdowns' weights did not go with the folds'. They do now.
#[test]
fn bunched_totals_add_up() {
    use crate::tree::{SimpleRules, Sizings};
    let mut setup =
        HandSetup::new(vec![250_000; 6], 10_000, 5_000, 10_000);
    setup.ante_type = crate::betting::AnteType::BigBlindAnteFirst;
    let rules = TreeRules::Simple(SimpleRules {
        sizes: vec![Some(Sizings::parse("2.2bb").unwrap()), None, None, None],
        ..SimpleRules::default()
    });
    let model = EquityModel::ChipEv { rake: None };
    let algorithm = AlgorithmKind::CfrPlus { seed: 1 };
    let mut s =
        Solver::with_rules(setup, model, 3, algorithm, &rules, CheckRules::app(false)).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(40).unwrap();
    for p in 0..6 {
        let ev = s.ev(p).unwrap();
        assert!(ev.is_finite(), "player {p}: {ev}");
        assert!(s.exploitability(p).unwrap().is_finite());
    }
}

/// Chip EV in big blinds with raises and one flat, the big blind's ante posted after the blind; `in_pot` players at most.
fn raises_of(stacks: &[i64], sizes: &[&str], flats: Vec<u32>, in_pot: usize) -> Solver {
    use crate::tree::{SimpleRules, Sizings};
    let mut setup = HandSetup::new(stacks.iter().map(|s| s * 10_000).collect(), 10_000, 5_000, 10_000);
    setup.ante_type = crate::betting::AnteType::BigBlindBlindFirst;
    let rules = TreeRules::Simple(SimpleRules {
        sizes: sizes.iter().map(|x| Some(Sizings::parse(x).unwrap())).collect(),
        flats,
        sb_complete: true,
        ..Default::default()
    });
    let model = EquityModel::ChipEv { rake: None };
    let mut s = Solver::with_rules(setup, model, in_pot, AlgorithmKind::FictitiousPlay, &rules, CheckRules::app(false)).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s
}

fn raises(stacks: &[i64], sizes: &[&str]) -> Solver {
    raises_of(stacks, sizes, vec![1, 1], 2)
}

/// The hands the bookkeeping tests read, solved once for all of them; the last has three players in a pot, some of whom fold
/// after a raise. Nine players, because each folder added to the excess the showdowns had until
/// 2026-12-24 (up to 1.18 times each).
fn many_folders() -> [Solver; 3] {
    static SOLVED: OnceLock<[Solver; 3]> = OnceLock::new();
    SOLVED
        .get_or_init(|| {
            let mut hands = [
                raises(&[36, 29, 11, 21, 9, 24, 11, 29, 8], &["2.2bb"]),
                raises(&[30, 18, 51, 24, 39], &["2.2bb", "3x"]),
                raises_of(&[25, 14, 40, 18, 30], &["2.2bb"], vec![0, 1], 3),
            ];
            for (s, iterations) in hands.iter_mut().zip([24, 30, 20]) {
                s.iterate(iterations).unwrap();
            }
            hands
        })
        .clone()
}

/// The bunching effect leaves the bookkeeping alone: every node of a hand solved with it passes HRC's strict check, for every
/// class and the totals, the money adds up at every node, and the weights are the ones the plain tables give for the same
/// strategies.
#[test]
fn the_weights_are_the_plain_tables() {
    for mut s in many_folders() {
        let players = s.setup.players();
        let chips = s.setup.stacks.iter().sum::<i64>() as f64 / 100.0;
        let weights = |s: &Solver| -> Vec<Vec<HandEvs>> {
            (0..s.nodes.len()).map(|i| (0..players).map(|p| s.hand_evs(i, p, false).unwrap()).collect()).collect()
        };
        for i in 0..s.nodes.len() {
            let values: Vec<WeightedEv> = (0..players).map(|p| s.total_ev(i, p).unwrap()).collect();
            if values[0].weight > 1e-6 {
                let sum: f64 = values.iter().map(|v| v.ev).sum();
                assert!((sum - chips).abs() < 1e-6 * chips, "{}: {sum} of {chips}", s.nodes[i].path_string());
            }
        }
        let bunched = weights(&s);
        s.set_bunching(Bunching::None).unwrap();
        // Read as with the bunching effect: HRC's check refuses the players who act after some of a node's children only.
        s.bunching = Bunching::Folded;
        let plain = weights(&s);
        for (i, (a, b)) in bunched.iter().flatten().zip(plain.iter().flatten()).enumerate() {
            let far = a.weight.iter().zip(&b.weight).map(|(x, y)| (x - y).abs()).fold(0.0, f64::max);
            assert!(far < 1e-11, "{}: {far}", s.nodes[i / players].path_string());
        }
    }
}

/// How often each action is taken is conditioned on the folders on both sides, the fold and the call: at decisions with two
/// ranges in the pot the shares are those of the exact pair weights ([`bunch::pair_weights`], every pair of classes with the
/// folders' cards out of the deck), over all hands and against each class. Until 2026-12-24 the last player's fold had the
/// plain weight and the call the folders': 3 points and more off here.
#[test]
fn a_fold_and_a_call_know_the_same_folders() {
    let mut checked = 0;
    let mut plain_off = 0.0f64;
    for s in many_folders() {
        for i in 0..s.nodes.len() {
            let node = &s.nodes[i];
            let Some(d) = node.decision() else { continue };
            // One raiser (or limper) against the actor, who has a range or not; all the others have folded, none after a raise.
            if node.players().len() > 2 {
                continue;
            }
            let Some(&other) = node.players().iter().find(|&&p| p != d.actor) else { continue };
            let folders: Vec<bunch::FolderModel> = node
                .path
                .iter()
                .filter(|a| a.kind == ActionKind::Fold)
                .map(|a| {
                    // Folders here never put chips in: their fold is their only action.
                    let (mut at, mut range) = (i, None);
                    while let Some((parent, position)) = s.nodes[at].parent() {
                        if s.nodes[parent].decision().unwrap().actor == a.player as usize {
                            assert!(range.is_none());
                            range = Some(s.nodes[parent].decision().unwrap().own.strategy[position].clone());
                        }
                        at = parent;
                    }
                    bunch::FolderModel::new(&range.unwrap())
                })
                .collect();
            if folders.len() + 2 != s.setup.players() || node.players().len() + folders.len() < s.setup.players() - 1 {
                continue;
            }
            let w = s.node_weight(i, other).unwrap();
            if w < 1e-4 {
                continue;
            }
            let pairs = bunch::pair_weights(&folders);
            let (mine, theirs) = (s.reach_classes(i, d.actor), s.reach_classes(i, other));
            let results = two_way();
            for c in 1..d.children.len() {
                let (mut taken, mut all, mut plain_taken, mut plain) = (0.0, 0.0, 0.0, 0.0);
                for x in 0..N {
                    for h in 0..N {
                        let co: f64 = results[(x * N + h) * 3..(x * N + h) * 3 + 3].iter().sum::<f64>() * mine[x] * theirs[h];
                        let m = co * pairs[x.max(h) * (x.max(h) + 1) / 2 + x.min(h)];
                        all += m;
                        taken += m * d.own.strategy[c][x];
                        plain += co;
                        plain_taken += co * d.own.strategy[c][x];
                    }
                }
                let share = s.node_weight(d.children[c], other).unwrap() / w;
                assert!((share - taken / all).abs() < 0.004, "{} action {c}: {share} for {}", node.path_string(), taken / all);
                plain_off = plain_off.max((plain_taken / plain - taken / all).abs());
                checked += 1;
            }
        }
    }
    assert!(checked >= 20, "{checked}");
    assert!(plain_off > 0.03, "the folders matter too little here for the test to mean something: {plain_off}");
}

/// Two players all-in after a raiser folded to them: the live hands block nearly all of what the raiser folds, and a class that
/// counts by the three ranges had no value in the bunched table ("best-response gain is NaN", the whole solve refused).
#[test]
fn a_class_the_folder_blocks_has_a_value() {
    let stacks = [108_287, 330_017, 291_161, 545_194, 518_534, 465_854];
    let mut setup = HandSetup::new(stacks.to_vec(), 15_000, 7_500, 1_875);
    setup.ante_type = crate::betting::AnteType::BigBlindBlindFirst;
    let rules = TreeRules::General(GeneralRules::default());
    let model = EquityModel::ChipEv { rake: None };
    let mut s = Solver::with_rules(setup, model, 3, AlgorithmKind::FictitiousPlay, &rules, CheckRules::app(false)).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    let mut blocked = 0;
    for _ in 0..30 {
        s.iterate(1).unwrap();
        for node in &s.nodes {
            let NodeKind::End(end) = &node.kind else { continue };
            if end.own.kind != EndKind::Showdown2 || end.own.triple.is_none() {
                continue;
            }
            for (local, &p) in node.players().iter().enumerate() {
                let evs = end.hand_evs(p, Some(local));
                let (low, high) = end.own.equity[p].iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
                for h in (0..N).filter(|&h| evs.weight[h] > EPS) {
                    assert!(evs.ev[h] >= low - 1e-9 && evs.ev[h] <= high + 1e-9, "{}: {}", node.path_string(), evs.ev[h]);
                    blocked += usize::from(end.own.table[local][h * 3..h * 3 + 3].iter().sum::<f64>() <= EPS);
                }
            }
        }
    }
    assert!(blocked > 0, "the hand no longer has such a class");
    for p in 0..6 {
        assert!(s.exploitability(p).unwrap().is_finite());
    }
}

/// The same for all hands together: the two live hands block everything the folders' table knows of a raiser's folds (aces, and both hold aces), and
/// the raiser has begun to fold a little else since. The showdown counts, and the table has nothing for it: the value was 0 / 0 for everybody
/// (a raked cash game with 8 or 9 players ended in "best-response gain is NaN").
#[test]
fn a_showdown_the_folder_blocks_has_a_value() {
    let mut s = raise_tree(Bunching::Folded);
    let aces = crate::hands::class_index("AA").unwrap();
    let target = (0..s.nodes.len())
        .find(|&i| s.nodes[i].end().is_some_and(|e| e.own.kind == EndKind::Showdown2 && e.own.triple.is_some()))
        .expect("a showdown after a third player folded");
    let live = s.nodes[target].players().to_vec();
    // Plays towards the showdown with these frequencies, and any other action with the rest.
    let play = |s: &mut Solver, node: usize, towards: usize, often: &dyn Fn(usize) -> f64| {
        let n = s.nodes[node].decision().unwrap().children.len();
        let other = usize::from(towards == 0);
        let row = |h: usize| (0..n).map(|a| if a == towards { often(h) } else if a == other { 1.0 - often(h) } else { 0.0 }).collect();
        s.set_class_strategies(node, &(0..N).map(row).collect::<Vec<Vec<f64>>>()).unwrap();
    };
    let (mut at, mut fold) = (target, None);
    while let Some((parent, position)) = s.nodes[at].parent() {
        let actor = s.nodes[parent].decision().unwrap().actor;
        let folds = s.folds_at(parent, position);
        if folds {
            fold = Some((parent, position));
        }
        play(&mut s, parent, position, &|h| f64::from(h == aces || !(folds || live.contains(&actor))));
        at = parent;
    }
    s.iterate(0).unwrap();
    let (parent, position) = fold.expect("the third player folded");
    play(&mut s, parent, position, &|h| if h == aces { 1.0 } else { 0.001 });

    let end = s.nodes[target].end().unwrap();
    assert!(end.own.total <= EPS && end.weight() > EPS, "the showdown is no longer one of these: {} {}", end.own.total, end.weight());
    for p in 0..3 {
        let even = live.iter().position(|&l| l == p).map(|local| end.hand_evs(p, Some(local)).ev[aces]);
        let all = end.ev(p).ev;
        // Aces against aces: the class is everything there is.
        assert!(even.is_none_or(|e| (e - all).abs() < 1e-9), "seat {p}: {even:?} for the class, {all} for all hands");
        assert!(end.hand_evs(p, None).ev.iter().all(|e| e.is_finite()) && all.is_finite(), "seat {p}");
        assert!(s.exploitability(p).unwrap().is_finite(), "seat {p}");
    }
    let sum: f64 = (0..3).map(|p| end.ev(p).ev).sum();
    assert!((sum - s.start_equity().unwrap().iter().sum::<f64>()).abs() < 1e-6, "{sum}");
}

/// Every way to read a node says the same: the classes' values, averaged over the hands a player has there, are the node's value,
/// and their weights the node's (theta-study's range plots add them up). The classes know the cards of both ranges and the
/// totals only how often the actor's range is left, hence the margins: 2 % of a node's weight, 0.2 % of the chips on the table
/// (measured: 1.3 % and 0.1 %, at pots of three reached once in 700 hands; 0.01 % and 0.002 chips at the common ones).
#[test]
fn values_at_every_node_agree() {
    for s in many_folders() {
        let chips = s.setup.stacks.iter().sum::<i64>() as f64 / 100.0;
        for i in 0..s.nodes.len() {
            for &p in s.nodes[i].players() {
                // A fold's weight stands for everything that did not go on, not for the hands folded.
                let folded = s.nodes[i].path.iter().any(|a| a.kind == ActionKind::Fold && a.player as usize == p);
                let weight = s.node_weight(i, p).unwrap();
                if folded || weight < 1e-3 {
                    continue;
                }
                let (evs, weights) = s.hand_evs_of(i, p, p).unwrap();
                let reach = s.reach_classes(i, p);
                let (mut sum, mut value) = (0.0, 0.0);
                for h in (0..N).filter(|&h| weights[h] * reach[h] > 0.0 && !evs[h].is_nan()) {
                    sum += weights[h] * reach[h];
                    value += weights[h] * reach[h] * evs[h];
                }
                let path = s.nodes[i].path_string();
                let node = s.node_ev(i, p).unwrap();
                assert!((sum / weight - 1.0).abs() < 0.02, "{path}, seat {p}: {sum} of {weight}");
                assert!((value / sum - node).abs() < 0.002 * chips, "{path}, seat {p}: {} for {node}", value / sum);
            }
        }
    }
}

/// The reported gain is what a player earns who really plays the best response: their best action at every decision, found from
/// the action values from the last decisions up, the others as they were.
#[test]
fn a_best_response_earns_its_gain() {
    for s in many_folders() {
        for p in [0, 2, s.setup.players() - 1] {
            let gain = s.exploitability(p).unwrap();
            let mut best = s.clone();
            for i in (0..s.nodes.len()).rev() {
                let Some(d) = s.nodes[i].decision().filter(|d| d.actor == p) else { continue };
                let evs = best.action_evs(i).unwrap();
                let mut rows = vec![vec![0.0; N]; d.children.len()];
                for h in 0..N {
                    let mut top = 0;
                    for a in 1..rows.len() {
                        if better(evs[a][h], evs[top][h]) {
                            top = a;
                        }
                    }
                    rows[top][h] = 1.0;
                }
                best.set_strategy(i, &rows).unwrap();
            }
            best.refresh_bunching().unwrap();
            let earned = best.ev(p).unwrap() - s.ev(p).unwrap();
            assert!((earned - gain).abs() < 0.05 * gain + 0.05, "seat {p}: {earned} earned, {gain} reported");
        }
    }
}

/// The decisions weigh their actions by the same folders as the showdown right below them has in its table: those who never put
/// chips in. (Who counts as one, and their ranges, come from two walks through the tree.)
#[test]
fn the_tilt_knows_the_tables_folders() {
    let mut checked = 0;
    for s in many_folders() {
        for node in &s.nodes {
            let Some(end) = node.end() else { continue };
            let (Some(b), Some((parent, position))) = (&end.own.bunch, node.parent()) else { continue };
            if s.folds_at(parent, position) {
                continue;
            }
            let in_pot = |f: &&Vec<(usize, usize)>| {
                let folder = s.nodes[f[0].0].decision().unwrap().actor;
                end.own.triple.as_ref().is_some_and(|t| t.players.contains(&folder))
            };
            let models: Vec<bunch::FolderModel> =
                b.folders.iter().zip(&b.folds).filter(|(f, _)| !in_pot(f)).map(|(_, r)| bunch::FolderModel::new(r)).collect();
            let tilt = &s.nodes[parent].decision().unwrap().own.tilt;
            if models.is_empty() {
                assert!(tilt.is_none(), "{}", node.path_string());
                continue;
            }
            let (have, want) = (&tilt.as_ref().unwrap().single, bunch::single_weights(&models));
            let scale = have.iter().zip(prior()).map(|(s, p)| s * p).sum::<f64>();
            for h in 0..N {
                assert!((have[h] / scale - want[h]).abs() < 0.01, "{} class {h}: {} for {}", node.path_string(), have[h] / scale, want[h]);
            }
            checked += 1;
        }
    }
    assert!(checked > 100, "{checked}");
}

/// A nodelock, or a strategy set by hand, brings the tilts below it up to date at once, and `iterate(0)` the showdowns' tables: what is
/// read next is what a solver with those strategies from the start says.
#[test]
fn a_lock_moves_the_tilt() {
    let mut s = raises(&[30, 18, 51, 24, 39], &["2.2bb", "3x"]);
    s.iterate(20).unwrap();
    // The first player opens every hand they have an ace or a pair with, and nothing else.
    let strong: Vec<f64> = (0..N).map(|h| f64::from(h % 14 == 0 || h / 13 == 12 || h % 13 == 12)).collect();
    let next = s.nodes[0].decision().unwrap().children[0];
    let before = s.nodes[next].decision().unwrap().own.tilt.clone().unwrap();
    s.lock(0, s.nodes[0].decision().unwrap().children.len() - 1, &strong).unwrap();
    let after = s.nodes[next].decision().unwrap().own.tilt.clone().unwrap();
    assert!(before.moved(&after.single, &[]), "the first player folds other hands now");
    let mut fresh = s.clone();
    for node in &mut fresh.nodes {
        match &mut node.kind {
            NodeKind::Decision(d) => d.own.tilt = None,
            NodeKind::End(e) => {
                if let Some(b) = &mut e.own.bunch {
                    b.table = Arc::new(Vec::new());
                }
            }
        }
    }
    fresh.refresh_bunching().unwrap();
    // How far the showdowns' tables are from the fresh ones, at most.
    let off = |s: &Solver| {
        let tables = |s: &Solver| s.nodes.iter().filter_map(Node::end).filter_map(|e| e.own.bunch.as_ref()).map(|b| b.table.clone()).collect::<Vec<_>>();
        let pairs = tables(s).into_iter().zip(tables(&fresh));
        pairs.flat_map(|(a, b)| a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs() / y.abs().max(1e-6)).collect::<Vec<_>>()).fold(0.0, f64::max)
    };
    let stale = off(&s);
    let iterations = s.iterations;
    s.iterate(0).unwrap();
    assert_eq!(s.iterations, iterations);
    assert!(stale > 0.01 && off(&s) < 0.1 * stale, "the tables: {stale} off after the lock, {} brought up to date", off(&s));
    for p in 0..5 {
        let (a, b) = (s.ev(p).unwrap(), fresh.ev(p).unwrap());
        assert!((a - b).abs() < 0.05, "seat {p}: {a} for {b}");
    }
}

/// A range plot sets all 169 classes: the tilts below are brought up to date once, and the hand is the one that setting class after
/// class leaves (without the bunching effect to the last bit).
#[test]
fn a_whole_strategy_refreshes_the_tilts_once() {
    for bunching in [Bunching::Folded, Bunching::None] {
        let mut one = raises(&[30, 18, 51, 24], &["2.2bb"]);
        one.set_bunching(bunching).unwrap();
        one.iterate(10).unwrap();
        let mut all = one.clone();
        let actions = one.nodes[0].decision().unwrap().children.len();
        let rows: Vec<Vec<f64>> = (0..N).map(|h| (0..actions).map(|a| f64::from(a == h % actions)).collect()).collect();
        let count = || tilt::REFRESHES.with(std::cell::Cell::get);
        let before = count();
        all.set_class_strategies(0, &rows).unwrap();
        assert_eq!(count() - before, usize::from(bunching == Bunching::Folded));
        for (h, row) in rows.iter().enumerate() {
            one.set_class_strategy(0, h, row).unwrap();
        }
        for p in 0..4 {
            let (a, b) = (all.ev(p).unwrap(), one.ev(p).unwrap());
            let same = if bunching == Bunching::None { a.to_bits() == b.to_bits() } else { (a - b).abs() < 0.05 };
            assert!(same, "seat {p}: {a} for {b}");
        }
        assert!(all.set_class_strategies(0, &rows[1..]).is_err());
    }
}

fn bits(s: &Solver) -> Vec<u64> {
    let mut out: Vec<u64> = s.nodes.iter().filter_map(Node::decision).flat_map(|d| d.own.strategy.iter().flatten()).map(|x| x.to_bits()).collect();
    out.extend((0..s.setup.players()).flat_map(|p| [s.ev(p).unwrap().to_bits(), s.exploitability(p).unwrap().to_bits()]));
    out
}

/// Iterations asked for one at a time (a live session) are the same solve, and so are other thread counts.
#[test]
fn one_by_one_is_the_same_solve() {
    let solve = |calls: usize, each: usize| {
        let mut s = raises_of(&[25, 14, 40, 18], &["2.2bb"], vec![0, 1], 3);
        for _ in 0..calls {
            s.iterate(each).unwrap();
        }
        bits(&s)
    };
    let whole = solve(1, 14);
    assert!(whole == solve(14, 1), "one at a time");
    assert!(whole == crate::resources::with_threads(1, || solve(1, 14)), "one thread");
    assert!(whole == crate::resources::with_threads(3, || solve(1, 14)), "three threads");
}

/// The GPU kernel computes the three-way updates only. What it is handed, and what comes of it, does not depend on the bunching
/// effect: the folders' tables and the tilts are the CPU's, applied to either device's results.
#[test]
fn the_gpu_is_handed_plain_work() {
    let setup = HandSetup::new(vec![150_000; 5], 10_000, 5_000, 1_250);
    let mut s = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(12).unwrap();
    assert!(s.gpu_refusal().is_none() && s.nodes.iter().any(|n| n.decision().is_some_and(|d| d.own.tilt.is_some())));
    let mut plain = s.clone();
    plain.set_bunching(Bunching::None).unwrap();
    let mut tasks = Vec::new();
    for s in [&mut s, &mut plain] {
        // One step to other strategies, the same for both.
        for node in &mut s.nodes {
            let NodeKind::Decision(d) = &mut node.kind else { continue };
            if d.own.strategy.len() < 2 {
                continue;
            }
            d.own.locked.iter_mut().for_each(|l| *l = true);
            for h in 0..N {
                let moved = 0.1 * d.own.strategy[0][h];
                d.own.strategy[0][h] -= moved;
                d.own.strategy[1][h] += moved;
            }
        }
        let slots = s.reach_slots();
        s.update(0, &vec![None; slots]).unwrap();
        tasks.push(s.tasks.clone());
        s.flush().unwrap();
    }
    assert!(!tasks[0].is_empty() && tasks[0].len() == tasks[1].len());
    for pair in tasks[0].iter().zip(&tasks[1]) {
        match pair {
            (Task::Table(a), Task::Table(b)) => {
                assert!((a.node, a.local, a.first) == (b.node, b.local, b.first) && a.delta == b.delta && a.other == b.other && a.target_reach == b.target_reach)
            }
            (Task::Triple(a), Task::Triple(b)) => assert!(a.delta == b.delta && a.reach_c == b.reach_c && a.reach_d == b.reach_d),
            _ => panic!("another kind of task"),
        }
    }
    for (a, b) in s.nodes.iter().zip(&plain.nodes) {
        if let (Some(a), Some(b)) = (a.end(), b.end()) {
            assert!(a.own.kind != EndKind::Showdown3 || a.own.table == b.own.table && a.own.total == b.own.total);
        }
    }
}

fn four_handed(iterations: usize) -> Solver {
    let setup = HandSetup::new(vec![80_000; 4], 10_000, 5_000, 1_250);
    let mut s = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
    s.set_bunching(Bunching::Folded).unwrap();
    s.iterate(iterations).unwrap();
    s
}

/// Per three-way showdown: `None` without folders to count, else whether each side is shifted. (Behind three all-ins the last player must fold every
/// hand, which says nothing of the cards: those ends are left out.)
fn shifts(s: &Solver) -> Vec<Option<bool>> {
    let three = s.nodes.iter().filter_map(Node::end).filter(|e| e.own.kind == EndKind::Showdown3);
    let three = three.filter(|e| !e.own.shift.as_ref().is_some_and(|x| !x.ranges.is_empty() && x.ranges[..x.folders.len()].iter().flatten().all(|&f| f == 1.0)));
    three.map(|e| e.own.shift.as_ref().map(|_| (0..3).all(|l| (0..N).any(|h| e.shifted(l, h, &(0..13).map(f64::from).collect::<Vec<_>>()) != 0.0)))).collect()
}

/// Three-way showdowns: with a folder on the way all three sides are measured; nobody folded, or no bunching effect: the plain table, to the bit.
#[test]
fn three_way_showdowns_count_who_folded() {
    let mut s = four_handed(8);
    let all = shifts(&s);
    assert!(!all.is_empty() && all.iter().all(|m| *m == Some(true)), "{all:?}");
    s.set_bunching(Bunching::None).unwrap();
    assert!(shifts(&s).iter().all(Option::is_none));
    let three = |b| {
        let setup = HandSetup::new(vec![80_000; 3], 10_000, 5_000, 1_250);
        let mut s = Solver::new(setup, EquityModel::ChipEv { rake: None }, 3, AlgorithmKind::FictitiousPlay).unwrap();
        s.set_bunching(b).unwrap();
        s.iterate(8).unwrap();
        let end = s.nodes.iter().position(|n| n.end().is_some_and(|e| e.own.kind == EndKind::Showdown3)).unwrap();
        assert!(shifts(&s).iter().all(Option::is_none));
        // (The strategies differ by the two-way showdowns: the end of the same ranges.)
        s.set_bunching(Bunching::Folded).unwrap();
        let with = s.hand_evs(end, 2, false).unwrap().ev;
        s.set_bunching(Bunching::None).unwrap();
        (with, s.hand_evs(end, 2, false).unwrap().ev)
    };
    for b in [Bunching::Folded, Bunching::None] {
        let (with, plain) = three(b);
        assert!(with.iter().zip(&plain).all(|(a, b)| a.to_bits() == b.to_bits()));
    }
}

/// The accuracy shown is that of the game that is solved: what a player gains by the best response is what they get when their strategy is set to it.
#[test]
fn the_exploitability_is_what_playing_the_best_response_brings() {
    let s = four_handed(6);
    let chips: f64 = (0..4).map(|p| s.ev(p).unwrap()).sum();
    assert!((chips / (0..4).map(|p| s.start_equity().unwrap()[p]).sum::<f64>() - 1.0).abs() < 1e-9, "chips are made or lost: {chips}");
    for p in 0..4 {
        let gain = s.exploitability(p).unwrap();
        let mut best = s.clone();
        // From the last decision up: each class takes the action worth most.
        for i in (0..s.nodes.len()).rev() {
            let Some(d) = s.nodes[i].decision().filter(|d| d.actor == p && d.children.len() == 2) else { continue };
            let evs: Vec<Hands> = d.children.iter().map(|&c| best.hand_evs(c, p, false).unwrap().ev).collect();
            let rows: Vec<Vec<f64>> = (0..N).map(|h| if better(evs[1][h], evs[0][h]) { vec![0.0, 1.0] } else { vec![1.0, 0.0] }).collect();
            best.set_class_strategies(i, &rows).unwrap();
        }
        let played = best.ev(p).unwrap() - s.ev(p).unwrap();
        assert!((played - gain).abs() < 0.03 * gain, "seat {p}: {played} by playing it, {gain} said");
    }
}

#[derive(Default)]
struct Words(std::collections::VecDeque<u64>, bool);

impl state::Tape for Words {
    fn floats(&mut self, values: &mut [f64]) -> Result<(), theta_runtime::error::Error> {
        for v in values {
            if self.1 { *v = f64::from_bits(self.0.pop_front().ok_or("the end")?) } else { self.0.push_back(v.to_bits()) }
        }
        Ok(())
    }
    fn word(&mut self, value: &mut u64) -> Result<(), theta_runtime::error::Error> {
        if self.1 { *value = self.0.pop_front().ok_or("the end")? } else { self.0.push_back(*value) }
        Ok(())
    }
}

fn opened(mut s: Solver) -> Solver {
    let mut tape = Words::default();
    s.state(&mut tape, false).unwrap();
    tape.1 = true;
    let mut o = Solver::from_tree(s.setup.clone(), s.valuation.model.clone(), &s.tree(), s.algorithm_kind, Bunching::Folded).unwrap();
    o.state(&mut tape, true).unwrap();
    assert!(tape.0.is_empty());
    o
}

/// Opened: the same bits, and solved on as never closed, also after a strategy was set by hand.
#[test]
fn three_way_shifts_are_saved() {
    let mut s = four_handed(9);
    let mut o = opened(s.clone());
    assert!(bits(&s) == bits(&o));
    let rows: Vec<Vec<f64>> = (0..N).map(|h| vec![f64::from(h % 3 != 0), f64::from(h % 3 == 0)]).collect();
    s.set_class_strategies(0, &rows).unwrap();
    o.set_class_strategies(0, &rows).unwrap();
    let mut again = opened(o.clone());
    for x in [&mut s, &mut o, &mut again] {
        x.iterate(5).unwrap();
    }
    assert!(bits(&s) == bits(&o) && bits(&s) == bits(&again));
}
