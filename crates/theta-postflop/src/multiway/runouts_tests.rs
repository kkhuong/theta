//! Where a walk may stop before the end of the hand, against walking on. An all-in before the river priced once per board: against every order of
//! every card in every suit with each showdown counted deal by deal; and so what is kept of it (`kept.rs`). Our own fold (`Ctx::end_for`): against the walk that goes on after it.

use std::collections::HashSet;
use std::sync::Arc;

use super::*;
use crate::multiway::payoff::{EndValue, HandEnd, PayoffModel};
use crate::multiway::river::{price_all_in, Purpose};
use crate::multiway::showdown::{Kind, Terminal};
use crate::multiway::solver::{chance_factor, deal, estimate, Build, Ctx, Game};
use crate::multiway::tree::{Caps, TreeConfig, UNIT};
use theta_runtime::error::Error;

/// Chips, or something like prize money: twice the chips are worth less than twice as much, and what one has depends on what the others have.
struct Value {
    chips: bool,
}

impl EndValue for Value {
    fn value(&self, end: &HandEnd) -> Result<Vec<f64>, Error> {
        let chips = end.stacks.iter().map(|&s| s as f64 / UNIT as f64);
        let all: f64 = chips.clone().map(f64::sqrt).sum();
        Ok(if self.chips {
            chips.collect()
        } else {
            chips.map(|c| 100.0 * c.sqrt() / all).collect()
        })
    }

    fn chip_ev(&self) -> bool {
        self.chips
    }
}

/// All-in or nothing on `board`, stacks of four sizes' worth of side pots.
fn game(board: &str, players: usize, chips: bool, twins: bool) -> Game {
    let (cfg, ranges, payoff) = spot(board, players, chips, twins);
    Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 1 << 30, Some(false)).unwrap()
}

fn spot(
    board: &str,
    players: usize,
    chips: bool,
    twins: bool,
) -> (TreeConfig, Vec<Vec<f32>>, PayoffModel) {
    let few = ["AKs,77", "KQs,A5s", "QQ,T9s", "JTs,55"];
    spot_with(board, &few[..players], chips, twins)
}

/// The same with these ranges, one a player.
fn spot_with(
    board: &str,
    ranges: &[&str],
    chips: bool,
    twins: bool,
) -> (TreeConfig, Vec<Vec<f32>>, PayoffModel) {
    let players = ranges.len();
    let units = |x: f64| (x * UNIT as f64).round() as i64;
    let stacks = &[40.0, 12.0, 25.0, 25.0][..players];
    let only = crate::street_sizes::StreetSizes {
        allin: true,
        ..Default::default()
    };
    let cfg = TreeConfig {
        board: crate::cards::parse_board(board).unwrap(),
        pot: units(10.0),
        stacks: stacks.iter().map(|&x| units(x)).collect(),
        menus: vec![[only.clone(), only.clone(), only]; players],
        cap: 2,
        allin_threshold: 0.0,
        caps: Caps::default(),
        round_to: UNIT,
        chip: UNIT,
        sit_out: vec![false; players],
        iso_swaps: [twins; 6],
        allin_commit: [0.0; 3],
    };
    let ranges: Vec<Vec<f32>> = ranges
        .iter()
        .map(|t| theta_cards::combo_range::ComboRange::parse(t).unwrap().0)
        .collect();
    let payoff = PayoffModel {
        value: Arc::new(Value { chips }),
        seat: (0..players).collect(),
        behind: stacks.iter().map(|&x| units(x)).collect(),
        pot: units(10.0),
        before: Default::default(),
        rake: None,
        baseline: stacks.to_vec(),
    };
    (cfg, ranges, payoff)
}

/// The all-ins before a card is dealt with different payoffs, in the tree's order.
fn all_ins(g: &Game) -> Vec<&Node> {
    fn go<'n>(node: &'n Node, seen: &mut HashSet<u32>, out: &mut Vec<&'n Node>) {
        match all_in_payoff(node) {
            Some(pay) if seen.insert(pay) => out.push(node),
            Some(_) => {}
            None if matches!(node, Node::Chance(_)) => {}
            None => node.children().iter().for_each(|n| go(n, seen, out)),
        }
    }
    let mut out = vec![];
    go(&g.root, &mut HashSet::new(), &mut out);
    out
}

/// What `node` is worth card by card, each showdown deal by deal. For a tree with every suit.
fn in_every_order(ctx: &Ctx, node: &Node, trav: usize, reach: &[Vec<f32>], board: u64) -> Vec<f64> {
    match node {
        Node::Terminal(t) => {
            let refs: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
            let river = &ctx.rivers[t.river as usize];
            let end = Terminal {
                trav,
                hands: &ctx.hands,
                strength: &river.strength,
                n_strength: river.n_strength,
                reach: &refs,
                table: &ctx.payoffs[t.pay as usize],
                folded: &ctx.folded[t.pay as usize],
                board,
                order: None,
            };
            let mut out = vec![0.0; ctx.hands[trav].len()];
            crate::multiway::bunching::eval(ctx.bunching.as_deref(), &end, Kind::Brute, &mut out);
            out.iter().map(|&x| x as f64).collect()
        }
        Node::Chance(c) => {
            assert!(c.iso.is_empty());
            let mut sum = vec![0.0; ctx.hands[trav].len()];
            for (child, &card) in c.children.iter().zip(c.cards.iter()) {
                let mut v =
                    in_every_order(ctx, child, trav, &deal(ctx, reach, card), board | 1 << card);
                ctx.card_hands[trav][card as usize]
                    .iter()
                    .for_each(|&h| v[h as usize] = 0.0);
                sum.iter_mut()
                    .zip(v)
                    .for_each(|(s, x)| *s += x * chance_factor(ctx, board) as f64);
            }
            sum
        }
        Node::Action(_) => unreachable!("an all-in"),
    }
}

/// How often each hand comes: by its ranks and whether it is suited, so the same for suit twins; or with the suits told apart.
fn reaches(ctx: &Ctx, apart: bool) -> Vec<Vec<f32>> {
    let cards = crate::multiway::showdown::combo_cards_table();
    let of = |p: usize, c: u16| {
        let (a, b) = cards[c as usize];
        let suits = if apart {
            (3 * (a & 3) + (b & 3)) as usize
        } else {
            0
        };
        [1.0, 0.3, 0.0, 0.7, 0.55][((a >> 2) as usize + 3 * (b >> 2) as usize + p + suits) % 5]
    };
    (0..ctx.n)
        .map(|p| ctx.hands[p].iter().map(|&c| of(p, c)).collect())
        .collect()
}

/// Flops of one suit (every change of three suits), of two and of three, and a turn; chips and prizes; three and four players; side pots and
/// players who folded; with and without the cards of players who folded before the flop.
#[test]
fn each_board_once_is_worth_what_every_order_is() {
    for (board, players, chips, bunching) in [
        ("Qh9h5h", 3, true, false),
        ("Qh9h5h", 3, false, true),
        ("Qh9h5d", 3, false, false),
        ("Qh9h5d", 4, true, true),
        ("Qh9h5h", 4, false, false),
        ("Qh9c5d", 3, true, false),
        ("Qh9h5h2h", 3, true, true),
        ("Qh9h5h2h", 4, false, false),
    ] {
        let what = format!("{board}, {players} players, chips {chips}, bunching {bunching}");
        let (mut full, mut twins) = (
            game(board, players, chips, false),
            game(board, players, chips, true),
        );
        if bunching {
            let aces_and_queens = crate::cards::parse_cards("AcAdAhAsQcQdQhQs").unwrap();
            let weight = move |dead: u64| 1.0 - 0.06 * (dead & aces_and_queens).count_ones() as f64;
            full.set_bunching(3, &weight).unwrap();
            twins.set_bunching(3, &weight).unwrap();
        }
        // (With bunching nothing is kept.)
        let (full_kept, twins_kept) = (
            game(board, players, chips, false),
            game(board, players, chips, true),
        );
        for (g, kept) in [(&mut full, &full_kept), (&mut twins, &twins_kept)] {
            assert!(
                kept.ctx.kept_on(kept.ctx.board_mask).is_some(),
                "{what}: nothing is kept"
            );
            g.ctx.kept.clear();
        }
        let (long, short) = (all_ins(&full), all_ins(&twins));
        assert!(!long.is_empty() && long.len() == short.len(), "{what}");
        for apart in [false, true] {
            let reach = reaches(&full.ctx, apart);
            let refs: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
            // (Enough of them: a few lines of each kind of end.)
            for (a, b) in long.iter().zip(&short).step_by(1 + long.len() / 6) {
                for trav in 0..players {
                    let want = in_every_order(&full.ctx, a, trav, &reach, full.ctx.board_mask);
                    let scale = want.iter().fold(0.0, |m: f64, x| m.max(x.abs()));
                    for (suits, g, node) in [("every suit", &full, a), ("twins", &twins, b)] {
                        let mut got = vec![9.0; want.len()];
                        let walked = g.left_out_walks();
                        assert!(price_all_in(
                            &g.ctx,
                            node,
                            trav,
                            &refs,
                            &mut got,
                            g.ctx.board_mask,
                            Purpose::Measure
                        ));
                        let close = |got: &[f32], how: &str| {
                            for (h, (&x, &y)) in got.iter().zip(&want).enumerate() {
                                assert!((x as f64 - y).abs() <= 2e-6 * scale, "{what}, {suits}, {how}, twins apart {apart}, player {trav}, hand {h}: {x}, every order {y}");
                                assert!(y != 0.0 || x == 0.0, "{what}, {suits}, {how}, player {trav}, hand {h}: {x} where no deal is");
                            }
                        };
                        close(&got, "priced");
                        if !bunching {
                            let mut kept = vec![9.0; want.len()];
                            let g = if suits == "twins" {
                                &twins_kept
                            } else {
                                &full_kept
                            };
                            assert!(price_all_in(
                                &g.ctx,
                                node,
                                trav,
                                &refs,
                                &mut kept,
                                g.ctx.board_mask,
                                Purpose::Measure
                            ));
                            close(&kept, "kept");
                        }
                        if !apart {
                            assert_eq!(
                                g.left_out_walks(),
                                walked,
                                "{what}: equal twins are read from each other"
                            );
                            let mut solving = vec![9.0; want.len()];
                            assert!(price_all_in(
                                &g.ctx,
                                node,
                                trav,
                                &refs,
                                &mut solving,
                                g.ctx.board_mask,
                                Purpose::Learn
                            ));
                            assert_eq!(solving, got, "{what}: a solving walk");
                        } else if !g.ctx.runouts[&g.ctx.board_mask]
                            .parts
                            .iter()
                            .all(|p| p.twins.is_empty())
                        {
                            assert!(
                                g.left_out_walks() > walked,
                                "{what}: twins played apart went unnoticed"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// Every board there is, once: priced or read from one that is; with one card to come exactly the tree's cards and its left-out ones, in its order.
#[test]
fn the_list_has_every_board_once() {
    for (board, twins, priced) in [
        ("Qh9c5d", true, 1176),
        ("Qh9h5h", false, 1176),
        ("Qh9h5h", true, 344),
        ("Qh9h5h2h", true, 22),
    ] {
        let g = game(board, 3, true, twins);
        let list = &g.ctx.runouts[&g.ctx.board_mask];
        let mut seen = HashSet::new();
        for part in &list.parts {
            part.finals
                .iter()
                .for_each(|f| assert!(seen.insert(f.board), "{board}: twice"));
            for t in &part.twins {
                // (The way back leads from the priced board to this one.)
                let cards = part.finals[t.of].board & !g.ctx.board_mask;
                assert!(
                    seen.insert(g.ctx.board_mask | g.ctx.suits.cards_back(t.renaming, cards)),
                    "{board}: twice"
                );
            }
        }
        let left = 52 - g.ctx.board_mask.count_ones() as usize;
        assert_eq!(
            seen.len(),
            if left == 49 { 49 * 48 / 2 } else { left },
            "{board}"
        );
        assert_eq!(
            list.parts.iter().map(|p| p.finals.len()).sum::<usize>(),
            priced,
            "{board}"
        );
        if let (48, Node::Chance(c)) = (left, all_ins(&g)[0]) {
            let part = &list.parts[0];
            assert!(part
                .finals
                .iter()
                .map(|f| f.cards[0])
                .eq(c.cards.iter().copied()));
            assert!(part
                .twins
                .iter()
                .map(|t| (t.of as u32, t.renaming))
                .eq(c.iso.iter().map(|&(_, of, swap)| (of, swap))));
        }
    }
}

/// For chips a walk that stops where the player has folded gives the values of one that goes on, and a round teaches the same; for prizes, where the
/// fold is not the end of it, and with bunching no walk stops there.
#[test]
fn a_fold_is_settled_for_chips_and_open_for_prizes() {
    for (board, players) in [
        ("Qh9h5h2h", 3),
        ("Qh9h5h2h", 4),
        ("Qh9h5d2c7s", 4),
        ("Qh9h5h", 3),
    ] {
        assert!(
            !game(board, players, false, true).ctx.folds_settled,
            "{board}, {players} players: prizes"
        );
        let (mut stops, mut goes_on) = (
            game(board, players, true, true),
            game(board, players, true, true),
        );
        assert!(stops.ctx.folds_settled, "{board}, {players} players: chips");
        goes_on.ctx.folds_settled = false;
        for round in 0..3 {
            let (a, b) = (stops.gains(), goes_on.gains());
            for p in 0..players {
                assert!(
                    (a.ev[p] - b.ev[p]).abs() < 1e-4 && (a.best[p] - b.best[p]).abs() < 1e-4,
                    "{board}, {players} players, round {round}: {a:?}, {b:?}"
                );
                for (h, (x, y)) in stops
                    .hand_evs_from(p, &a.root[p])
                    .iter()
                    .zip(goes_on.hand_evs_from(p, &b.root[p]))
                    .enumerate()
                {
                    assert!(
                        (x - y).abs() < 1e-3,
                        "{board}, {players} players, round {round}, player {p}, hand {h}: {x}, {y}"
                    );
                }
            }
            stops.iterate();
            goes_on.iterate();
        }
        let root = stops.root.first_pay();
        assert!(
            (0..players).all(|p| stops.ctx.folded[root as usize][p]
                || stops.ctx.end_for(&stops.root, p).is_none()),
            "nobody has folded yet"
        );
        stops.set_bunching(2, &|_| 1.0).unwrap();
        fn stopped(g: &Game, node: &Node) -> bool {
            !matches!(node, Node::Terminal(_))
                && ((0..g.ctx.n).any(|p| g.ctx.end_for(node, p).is_some())
                    || node.children().iter().any(|n| stopped(g, n)))
        }
        assert!(
            !stopped(&stops, &stops.root),
            "{board}, {players} players: bunching"
        );
        stops.clear_bunching();
        assert!(
            stopped(&stops, &stops.root),
            "{board}, {players} players: no walk stops"
        );
    }
}

/// A game keeps its all-ins only where there is memory for them, says so in its size, and gives the same answer without; the evaluators that the quick
/// one is checked against never keep any.
#[test]
fn without_memory_nothing_is_kept_and_the_answer_is_the_same() {
    let (cfg, ranges, payoff) = spot("Qh9h5h2h", 3, true, true);
    let build = |kind, memory| {
        Game::new_with(cfg.clone(), &ranges, &payoff, kind, memory, Some(false)).unwrap()
    };
    let mut with = build(Kind::Fast, 1 << 30);
    let mut without = build(Kind::Fast, with.memory_bytes - 1);
    assert!(
        !with.ctx.kept.is_empty()
            && without.ctx.kept.is_empty()
            && without.memory_bytes < with.memory_bytes
    );
    assert!(
        build(Kind::General, 1 << 30).ctx.kept.is_empty()
            && build(Kind::Brute, 1 << 30).ctx.kept.is_empty()
    );
    for _ in 0..20 {
        with.iterate();
        without.iterate();
    }
    let (a, b) = (with.gains(), without.gains());
    assert!(
        a.ev.iter()
            .zip(&b.ev)
            .chain(a.gain.iter().zip(&b.gain))
            .all(|(x, y)| (x - y).abs() < 1e-3),
        "{a:?}, {b:?}"
    );
}

/// The plan says to the byte what its tables take, for every kind of them: turns and flops, two and more players in, three and four players.
#[test]
fn the_plan_knows_the_size_of_its_tables() {
    for (board, players) in [
        ("Qh9h5h2h", 3),
        ("Qh9h5h2h", 4),
        ("Qh9c5d", 3),
        ("Qh9c5d", 4),
    ] {
        let (cfg, ranges, payoff) = spot(board, players, true, true);
        let how = Build {
            evaluator: Kind::Fast,
            bunching: false,
            max_memory: 1 << 30,
            compress: Some(true),
        };
        let said = estimate(&cfg, &ranges, &payoff, &how).unwrap();
        let without = estimate(
            &cfg,
            &ranges,
            &payoff,
            &Build {
                bunching: true,
                ..how
            },
        )
        .unwrap();
        let mut g = Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 1 << 30, Some(true)).unwrap();
        let bytes = |g: &Game| {
            g.ctx
                .kept
                .values()
                .map(|all_ins| all_ins.bytes())
                .sum::<usize>()
        };
        assert!(
            bytes(&g) > 0 && bytes(&g) == said.keep.bytes,
            "{board}, {players} players: {} said, {} taken",
            said.keep.bytes,
            bytes(&g)
        );
        assert_eq!(
            said.needed_bytes, g.memory_bytes,
            "{board}, {players} players"
        );
        g.set_bunching(2, &|_| 1.0).unwrap();
        assert_eq!(
            (bytes(&g), g.memory_bytes),
            (0, without.needed_bytes),
            "{board}, {players} players: with bunching"
        );
        assert!(
            (without.not_kept_bytes, without.keep.bytes) == (0, 0) && without.work > said.work,
            "{board}, {players} players: with bunching"
        );
    }
}

/// Wide enough that a round of the solve counts nearly every end by the weights of pairs (`showdown/three_way.rs`).
const WIDE: [&str; 3] = [
    "22+,A2s+,KTs+,QTs+,JTs,ATo+,KJo+",
    "55+,A8s+,KTs+,QTs+,JTs,T9s,AJo+,KQo",
    "22+,A5s+,K9s+,Q9s+,J9s+,T9s,AJo+,KQo",
];

/// Whole solves of a turn with wide ranges, with and without pairs: nearly in equilibrium both, and the same EVs within what can still be gained.
#[test]
fn a_solve_by_pairs_ends_where_one_without_does() {
    for chips in [true, false] {
        let solved = |pairs: bool| {
            let (cfg, ranges, payoff) = spot_with("Qh9h5d2s", &WIDE, chips, true);
            let mut g =
                Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 1 << 30, Some(false)).unwrap();
            g.ctx.pairs = pairs;
            (0..100).for_each(|_| g.iterate());
            g.exploitability()
        };
        let ((with, gain), (without, gain_without)) = (solved(true), solved(false));
        assert!(with != without, "chips {chips}: nothing went by pairs");
        let most = |gains: &[f64]| gains.iter().fold(0f64, |m, &x| m.max(x));
        let (gain, gain_without) = (most(&gain), most(&gain_without));
        // (The pot is 10, and 97 chips or 100 in prizes are at the table.)
        assert!(
            gain < 0.05 && gain_without < 0.05,
            "chips {chips}: gains {gain} and {gain_without}"
        );
        for (x, y) in with.iter().zip(&without) {
            assert!(
                (x - y).abs() < gain + gain_without,
                "chips {chips}: {with:?} and {without:?}"
            );
        }
    }
}

/// A round of the solve prices an all-in as the measuring walk does, with wide ranges: with the cards of players who folded before the flop to the bit,
/// for they are left to the kernels that know them, and without but for the last digits of an f32.
#[test]
fn a_round_prices_the_game_that_is_measured() {
    for (board, chips) in [
        ("Qh9h5d", true),
        ("Qh9h5d", false),
        ("Qh9h5d2s", true),
        ("Qh9h5d2s", false),
    ] {
        for bunching in [false, true] {
            let what = format!("{board}, chips {chips}, bunching {bunching}");
            let (cfg, ranges, payoff) = spot_with(board, &WIDE, chips, true);
            let mut g =
                Game::new_with(cfg, &ranges, &payoff, Kind::Fast, 1 << 30, Some(false)).unwrap();
            if bunching {
                let aces_and_queens = crate::cards::parse_cards("AcAdAhAsQcQdQhQs").unwrap();
                let weight =
                    move |dead: u64| 1.0 - 0.06 * (dead & aces_and_queens).count_ones() as f64;
                g.set_bunching(3, &weight).unwrap();
            }
            g.ctx.kept.clear();
            let reach = reaches(&g.ctx, false);
            let refs: Vec<&[f32]> = reach.iter().map(Vec::as_slice).collect();
            let ends = all_ins(&g);
            let mut by_pairs = false;
            for node in ends.iter().step_by(1 + ends.len() / 4) {
                for trav in 0..3 {
                    let price = |purpose| {
                        let mut out = vec![9.0; g.ctx.hands[trav].len()];
                        let board = g.ctx.board_mask;
                        assert!(price_all_in(
                            &g.ctx, node, trav, &refs, &mut out, board, purpose
                        ));
                        out
                    };
                    let (solving, measured) = (price(Purpose::Learn), price(Purpose::Measure));
                    by_pairs |= solving != measured;
                    let scale = measured.iter().fold(0f32, |m, x| m.max(x.abs()));
                    let within = if bunching { 0.0 } else { 1e-5 * scale };
                    for (h, (x, y)) in solving.iter().zip(&measured).enumerate() {
                        assert!(
                            (x - y).abs() <= within,
                            "{what}, player {trav}, hand {h}: {x}, measured {y}"
                        );
                    }
                }
            }
            assert_eq!(by_pairs, !bunching, "{what}: ends counted by pairs");
        }
    }
}
