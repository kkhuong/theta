//! Random pots worked out by hand against what every solver pays: rake (capped or not, on folds or not), side pots, uneven stacks, antes of each kind, ICM,
//! tournament ICM, bounties, satellites. Two players through the 2-way engine, the table its GPU kernels read (`payoff::terminal_coefs`) and the 3+ way
//! engine; three and four through the 3+ way one; two to nine through preflop's `end_state`.
//!
//! The count ([`settle`], [`worth`]) is this file's own, by the rules in words, and calls nothing of Theta: a pot in layers, one for each amount somebody put
//! in. The engines' trees say only what the players do. A pot that is paid otherwise is printed in words.

use serde_json::{json, Value};
use theta_postflop::multiway::solver::Algorithm;
use theta_postflop::multiway::tree::{Act, Node as ManyNode};
use theta_postflop::payoff::terminal_coefs;
use theta_postflop::tree::{Action, Node};
use theta_preflop::betting::{end_state, ActionKind, AnteType, HandSetup, Position, Rake, RakeType};

// ---------------------------------------------------------------- the count by hand

/// A hand that is over. Chips.
#[derive(Clone, Debug)]
struct Pot {
    /// Money that is nobody's: all who are in can win it.
    dead: f64,
    /// What each put in beside it, and has left. (A seat that was not dealt in: folded with nothing in.)
    put_in: Vec<f64>,
    left: Vec<f64>,
    folded: Vec<bool>,
    /// The higher the better.
    hand: Vec<u32>,
    /// A share of the pot and the most that is taken in the hand.
    rake: Option<(f64, f64)>,
}

struct Paid {
    after: Vec<f64>,
    /// By player: who won the last chips of one who has none left.
    out_by: Vec<Vec<usize>>,
}

/// The dead money first, then a layer for each amount put in: a layer that one player alone paid for goes back to him, every other is raked and shared by the
/// best hands among those who paid for all of it.
fn settle(p: &Pot) -> Paid {
    let n = p.put_in.len();
    let mut after = p.left.clone();
    let mut out_by = vec![vec![]; n];
    let mut taken = 0.0;
    let mut tops: Vec<f64> = p.put_in.iter().copied().filter(|x| *x > 0.0).collect();
    tops.sort_by(f64::total_cmp);
    tops.dedup();
    let mut below = 0.0;
    for (k, top) in std::iter::once(0.0).chain(tops).enumerate() {
        let paid: Vec<usize> = (0..n).filter(|&q| k == 0 || p.put_in[q] >= top).collect();
        let layer = if k == 0 { p.dead } else { (top - below) * paid.len() as f64 };
        below = top;
        if k > 0 && paid.len() == 1 {
            after[paid[0]] += layer;
            continue;
        }
        let fee = p.rake.map_or(0.0, |(share, most)| (layer * share).min(most - taken));
        taken += fee;
        let can_win: Vec<usize> = paid.iter().copied().filter(|&q| !p.folded[q]).collect();
        let best = can_win.iter().map(|&q| p.hand[q]).max().expect("somebody is in");
        let winners: Vec<usize> = can_win.iter().copied().filter(|&q| p.hand[q] == best).collect();
        winners.iter().for_each(|&w| after[w] += (layer - fee) / winners.len() as f64);
        // (His last chips are in the highest layer he paid for: the one that is written last.)
        can_win.iter().for_each(|&q| out_by[q] = if winners.contains(&q) { vec![] } else { winners.clone() });
    }
    (0..n).filter(|&q| after[q] > 1e-7).for_each(|q| out_by[q].clear());
    Paid { after, out_by }
}

#[derive(Clone, Debug)]
enum Bounty {
    None,
    Same(f64),
    /// Each player's, and the part of it that is paid at once: the rest goes on the winner's own head.
    Growing(Vec<f64>, f64),
}

/// How chips at the end are valued.
#[derive(Clone, Debug)]
enum Prizes {
    Chips,
    /// Prizes, best first; the stacks at the other tables; bounties.
    Icm(Vec<f64>, Vec<f64>, Bounty),
    /// Seats, what one is worth, cash for the places after them, the stack that wins a seat at once.
    Seats(usize, f64, Vec<f64>, f64),
}

/// What everybody can expect of the prizes: first place in proportion to chips, then the next among those who are left.
fn icm(chips: &[f64], prizes: &[f64]) -> Vec<f64> {
    let n = chips.len();
    let (mut out, mut placed) = (vec![0.0; n], vec![0.0; 1 << n]);
    placed[0] = 1.0;
    for who in 0..(1usize << n) - 1 {
        let rest: f64 = (0..n).filter(|i| who >> i & 1 == 0).map(|i| chips[i]).sum();
        for i in (0..n).filter(|i| who >> i & 1 == 0) {
            let p = placed[who] * chips[i] / rest;
            out[i] += p * prizes.get(who.count_ones() as usize).unwrap_or(&0.0);
            placed[who | 1 << i] += p;
        }
    }
    out
}

/// What each has once the hand is over. `began`: the stacks before it.
fn worth(prizes: &Prizes, began: &[f64], paid: &Paid) -> Vec<f64> {
    let n = began.len();
    let (list, elsewhere, bounty) = match prizes {
        Prizes::Chips => return paid.after.clone(),
        Prizes::Icm(list, elsewhere, bounty) => (list.clone(), elsewhere.clone(), bounty.clone()),
        Prizes::Seats(seats, value, extra, _) => ([vec![*value; *seats], extra.clone()].concat(), vec![], Bounty::None),
    };
    let still: Vec<usize> = (0..n).filter(|&q| paid.after[q] > 1e-7).collect();
    let mut out = vec![0.0; n];
    // The places below those who still have chips: the bigger stack before the hand first, equal ones share.
    for q in (0..n).filter(|q| !still.contains(q)) {
        let gone = |f: &dyn Fn(f64) -> bool| (0..n).filter(|&o| !still.contains(&o) && f(began[o])).count();
        let (ahead, same) = (gone(&|x| x > began[q] + 1e-9), gone(&|x| (x - began[q]).abs() <= 1e-9));
        let first = still.len() + elsewhere.len() + ahead;
        out[q] = (first..first + same).map(|k| list.get(k).unwrap_or(&0.0)).sum::<f64>() / same as f64;
    }
    let mut heads: Vec<f64> = match &bounty {
        Bounty::None => vec![0.0; n],
        Bounty::Same(x) => vec![*x; n],
        Bounty::Growing(x, _) => x.clone(),
    };
    let at_once = if let Bounty::Growing(_, part) = &bounty { *part } else { 1.0 };
    let before = heads.clone();
    for (q, by) in paid.out_by.iter().enumerate() {
        for &w in by {
            out[w] += before[q] * at_once / by.len() as f64;
            heads[w] += before[q] * (1.0 - at_once) / by.len() as f64;
        }
    }
    let chips: Vec<f64> = still.iter().map(|&q| paid.after[q]).chain(elsewhere.iter().copied()).collect();
    let equity = match prizes {
        Prizes::Seats(seats, value, extra, target) => {
            // Who has the stack takes a seat and leaves; the others play for what is left.
            let has: Vec<bool> = chips.iter().map(|x| *x >= *target).collect();
            let others: Vec<f64> = chips.iter().zip(&has).filter(|x| !x.1).map(|x| *x.0).collect();
            let left = [vec![*value; seats - (chips.len() - others.len())], extra.clone()].concat();
            let mut theirs = icm(&others, &left).into_iter();
            has.iter().map(|h| if *h { *value } else { theirs.next().unwrap() }).collect()
        }
        _ => icm(&chips, &list),
    };
    // The bounties still to be won are everybody's by his chips. (Those at other tables have the same one each.)
    let there = if let Bounty::Same(x) = &bounty { elsewhere.len() as f64 * x } else { 0.0 };
    let pool = still.iter().map(|&q| heads[q]).sum::<f64>() + there;
    let all: f64 = chips.iter().sum();
    for (k, &q) in still.iter().enumerate() {
        out[q] += equity[k] + pool * chips[k] / all;
    }
    out
}

// ---------------------------------------------------------------- the random pots

struct Dice(u64);

impl Dice {
    /// 0 to `n` - 1.
    fn roll(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.roll(100) < percent
    }
    /// From `a` to `b` chips: whole ones, hundredths or ten thousandths (`parts`).
    fn chips(&mut self, a: u64, b: u64, parts: u64) -> f64 {
        (a * parts + self.roll((b - a) * parts + 1)) as f64 / parts as f64
    }
}

/// A spot on the river, and what its ends pay by the count.
struct Spot {
    pot: f64,
    behind: Vec<f64>,
    /// What each put into the pot.
    share: Vec<f64>,
    others: Vec<f64>,
    rake: Option<(f64, Option<f64>)>,
    on_folds: bool,
    prizes: Prizes,
    parts: u64,
}

/// Hands on Kh9h5d2d3c, one line for each strength, the best first.
const HANDS: [&[&str]; 5] = [&["JcJd", "JhJs"], &["TcTd", "ThTs"], &["8c8d", "8h8s"], &["AcQc", "AdQd", "AhQh", "AsQs"], &["7c6c", "7d6d", "7h6h", "7s6s"]];

impl Spot {
    fn draw(d: &mut Dice, n: usize) -> Spot {
        let parts = [1, 100, 10_000][d.roll(3) as usize];
        let behind: Vec<f64> = if d.chance(20) { vec![d.chips(10, 60, parts); n] } else { (0..n).map(|_| d.chips(5, 90, parts)).collect() };
        // Two players: half the pot each is what the 2-way engine takes. More: uneven, with something of those who folded before.
        let share: Vec<f64> = if n == 2 { vec![d.chips(3, 20, parts); 2] } else { (0..n).map(|_| d.chips(1, 12, parts)).collect() };
        let pot = ((share.iter().sum::<f64>() + if n == 2 { 0.0 } else { d.chips(0, 9, parts) }) * 1e4).round() / 1e4;
        let others: Vec<f64> = (0..d.roll(3)).map(|_| d.chips(4, 80, parts)).collect();
        let seated = n + others.len();
        let money = |d: &mut Dice, k: usize| {
            let mut x: Vec<f64> = (0..k).map(|_| d.chips(0, 60, 1)).collect();
            x.sort_by(|a, b| b.total_cmp(a));
            x[0] += 10.0;
            x
        };
        let prizes = match d.roll(8) {
            0..=2 => Prizes::Chips,
            3 => Prizes::Icm(money(d, seated), vec![], Bounty::None),
            4 => Prizes::Icm(money(d, seated - 1), vec![], Bounty::Same(d.chips(1, 30, 1))),
            5 => Prizes::Icm(money(d, seated), vec![], Bounty::Growing((0..seated).map(|_| d.chips(1, 30, 1)).collect(), [0.5, 0.3][d.roll(2) as usize])),
            6 => {
                let elsewhere: Vec<f64> = (0..1 + d.roll(2)).map(|_| d.chips(5, 80, parts)).collect();
                let bounty = if d.chance(50) { Bounty::Same(7.0) } else { Bounty::None };
                Prizes::Icm(money(d, seated + elsewhere.len()), elsewhere, bounty)
            }
            _ => {
                let seats = 1 + d.roll(seated as u64 - 1) as usize;
                // A stack that wins a seat at once: so high that there is one for everybody who gets there (two players only).
                let all = behind.iter().chain(&others).sum::<f64>() + pot;
                let target = if n == 2 && d.chance(50) { (all / seats as f64).ceil() } else { f64::INFINITY };
                Prizes::Seats(seats, 100.0, if d.chance(50) { vec![30.0] } else { vec![] }, target)
            }
        };
        let rake = d.chance(60).then(|| ([0.03, 0.05, 0.1][d.roll(3) as usize], d.chance(60).then(|| d.chips(1, 5, parts))));
        // (Rake is for cash games.)
        let rake = rake.filter(|_| matches!(prizes, Prizes::Chips));
        Spot { pot, behind, share, others, rake, on_folds: d.chance(60), prizes, parts }
    }

    fn began(&self) -> Vec<f64> {
        self.behind.iter().zip(&self.share).map(|(a, b)| a + b).chain(self.others.iter().copied()).collect()
    }

    fn equity(&self) -> Value {
        let paid_out = |b: &Bounty| match b {
            Bounty::None => Value::Null,
            Bounty::Same(x) => json!({"type": "knockout", "amount": x}),
            Bounty::Growing(x, part) => json!({"type": "progressive", "bounties": x, "factor": part}),
        };
        match &self.prizes {
            Prizes::Chips => json!({"model": "chip_ev"}),
            Prizes::Icm(list, elsewhere, b) if elsewhere.is_empty() => json!({"model": "icm", "payouts": list, "bounty": paid_out(b)}),
            Prizes::Icm(list, elsewhere, b) => {
                let each = if let Bounty::Same(x) = b { *x } else { 0.0 };
                json!({"model": "mtt_icm", "payouts": list, "other_stacks": elsewhere, "bounty": paid_out(b), "other_bounty": each, "method": "de"})
            }
            Prizes::Seats(seats, value, extra, target) => {
                let mut v = json!({"model": "satellite", "seats": seats, "seat_value": value, "extra": extra});
                if target.is_finite() {
                    v["milestone"] = json!({"target": target});
                }
                v
            }
        }
    }

    /// The end where each has put `put_in` in on the river, as the players' payoffs are counted: chips won or lost, or all that they have.
    fn pays(&self, put_in: &[f64], folded: &[bool], hand: &[u32]) -> Vec<f64> {
        let (n, k) = (self.behind.len(), self.others.len());
        let by_fold = folded.iter().filter(|f| !**f).count() == 1;
        let rake = self.rake.filter(|_| self.on_folds || !by_fold).map(|(share, most)| (share, most.unwrap_or(f64::INFINITY)));
        let left = self.behind.iter().zip(put_in).map(|(a, b)| if (a - b).abs() < 1e-7 { 0.0 } else { a - b }).chain(self.others.iter().copied());
        let end = settle(&Pot {
            dead: self.pot,
            put_in: [put_in, &vec![0.0; k]].concat(),
            left: left.collect(),
            folded: [folded, &vec![true; k]].concat(),
            hand: [hand, &vec![0; k]].concat(),
            rake,
        });
        let v = worth(&self.prizes, &self.began(), &end);
        (0..n).map(|q| if matches!(self.prizes, Prizes::Chips) { v[q] - self.behind[q] } else { v[q] }).collect()
    }

    /// How far a payoff may be off: the tables are f32, and rake and shares are rounded to the parts of a chip that are counted.
    fn near(&self) -> f64 {
        let all: f64 = self.began().iter().sum::<f64>() + self.pot;
        let money = match &self.prizes {
            Prizes::Chips => all,
            Prizes::Icm(list, _, b) => list.iter().sum::<f64>() + if matches!(b, Bounty::None) { 0.0 } else { 300.0 },
            Prizes::Seats(seats, value, extra, _) => *seats as f64 * value + extra.iter().sum::<f64>(),
        };
        let part = self.behind.len() as f64 / self.parts.max(100) as f64;
        1e-6 * money + part * if matches!(self.prizes, Prizes::Chips) { 1.0 } else { 2.0 * money / all }
    }

    fn in_words(&self) -> String {
        let rake = match self.rake {
            None => "no rake".into(),
            Some((share, most)) => format!("rake {}% {}, {}", share * 100.0, most.map_or("without a cap".into(), |m| format!("up to {m}")), if self.on_folds { "folds too" } else { "not on folds" }),
        };
        format!("pot {}, behind {:?}, each put in {:?} before, not in the hand {:?}, {rake}, {:?}", self.pot, self.behind, self.share, self.others, self.prizes)
    }
}

/// The hands a random deal gives to `n` players: names, and strengths (the higher the better).
fn deal(d: &mut Dice, n: usize) -> (Vec<&'static str>, Vec<u32>) {
    let mut used = [0; 5];
    (0..n)
        .map(|_| loop {
            let k = d.roll(5) as usize;
            if let Some(name) = HANDS[k].get(used[k]) {
                used[k] += 1;
                break (*name, 5 - k as u32);
            }
        })
        .unzip()
}

fn check(what: &str, spot: &Spot, end: &str, theirs: &[f64], by_hand: &[f64]) {
    let near = spot.near();
    assert!(theirs.len() == by_hand.len() && theirs.iter().zip(by_hand).all(|(a, b)| (a - b).abs() <= near), "{what} pays {theirs:?}, by hand it is {by_hand:?} (to {near:.1e})\n{end}\n{}", spot.in_words());
}

/// Ranks of `m` hands, ties too, 0 the best: every order there is.
fn orders(m: usize) -> Vec<Vec<u32>> {
    let all = (0..m.pow(m as u32)).map(|mut x| (0..m).map(|_| (x % m, x /= m).0 as u32).collect::<Vec<u32>>());
    all.filter(|r| (0..=*r.iter().max().unwrap()).all(|k| r.contains(&k))).collect()
}

// ---------------------------------------------------------------- the engines

/// (`cargo test` runs in HRC's mode, which counts in hundredths of a chip and leaves its faults in.)
fn by_the_rules() {
    theta_preflop::compat::set(theta_preflop::compat::Compat::Fixed);
}

fn menu(d: &mut Dice) -> Value {
    let bet = ["50,a", "33,120,a"][d.roll(2) as usize];
    json!({"bet": bet, "raise": "60,a"})
}

/// The 2-way engine's EVs when both choose at random at each decision, and each end of its table for the GPUs.
fn two_players(d: &mut Dice, spot: &Spot) {
    let (names, hand) = deal(d, 2);
    let mut v = json!({"board": "Kh9h5d2d3c", "pot": spot.pot, "stack": spot.behind[0].min(spot.behind[1]), "ante": 0, "oop_range": names[0], "ip_range": names[1],
        "bets": {"river": menu(d)}, "cap": 3, "equity": spot.equity(), "bunching": "none"});
    if !matches!(spot.prizes, Prizes::Chips) {
        v["table"] = json!({"stacks": spot.behind, "other_stacks": spot.others});
    }
    if let Some((fraction, cap)) = spot.rake {
        v["rake"] = json!({"fraction": fraction, "cap": cap});
    }
    let mut list = theta_study::spots::resolved::Inputs::of_call(&v).unwrap_or_else(|e| panic!("{e}: {v}"));
    list.rake.iter_mut().for_each(|r| r.on_folds = spot.on_folds);
    let game = list.game(Default::default()).unwrap_or_else(|e| panic!("{e}: {v}"));

    type End<'a> = &'a mut dyn FnMut(&Node, f64, [f64; 2], [bool; 2]);
    fn walk(node: &Node, reach: f64, f: End) {
        match node {
            Node::Action(a) => {
                let k = a.children.len() as f64;
                assert!(a.actions.iter().any(|x| matches!(x, Action::Check | Action::Call)));
                a.children.iter().for_each(|c| walk(c, reach / k, f));
            }
            Node::Fold { folder, invested, .. } => f(node, reach, *invested, [*folder == 0, *folder == 1]),
            Node::Showdown { invested, .. } => f(node, reach, *invested, [false; 2]),
            Node::Chance(_) => unreachable!("the river is dealt"),
        }
    }
    let mut evs = [0.0; 2];
    walk(&game.root, 1.0, &mut |node, reach, put_in, folded| {
        let table = terminal_coefs(&game, node);
        for order in [[1, 0], [0, 1], [1, 1]] {
            let by_hand = spot.pays(&put_in, &folded, &order);
            let theirs = [0, 1].map(|p| {
                let [fold, win, lose, tie] = table[p].map(f64::from);
                let zero = game.payoff.as_ref().map_or(0.0, |t| t.zero(p));
                zero + if folded != [false; 2] { fold } else { tie + if order[p] > order[1 - p] { win } else if order[p] < order[1 - p] { lose } else { 0.0 } }
            });
            check("the GPUs' table of two players", spot, &format!("put in on the river {put_in:?}, folded {folded:?}, hands {order:?} (the higher the better)"), &theirs, &by_hand);
        }
        spot.pays(&put_in, &folded, &hand).iter().zip(&mut evs).for_each(|(x, ev)| *ev += reach * x);
    });
    check("the 2-way engine", spot, &format!("on average over all lines, every action as likely as the others, with {names:?} on Kh9h5d2d3c"), &game.ev_fast(), &evs);
}

/// Each end of the 3+ way engine's tables, and its EVs when everybody chooses at random.
fn many_players(d: &mut Dice, spot: &Spot) {
    let n = spot.behind.len();
    let (names, hand) = deal(d, n);
    let players: Vec<Value> = (0..n).map(|p| json!({"stack": spot.behind[p], "invested": spot.share[p], "range": names[p]})).collect();
    let mut v = json!({"board": "Kh9h5d2d3c", "pot": spot.pot, "ante": 0, "players": players, "bets": {"bet": [60], "raise": if n < 4 { vec![70] } else { vec![] }, "allin": true},
        "cap": if n < 4 { 3 } else { 2 }, "equity": spot.equity(), "bunching": "none"});
    if !matches!(spot.prizes, Prizes::Chips) {
        v["others"] = json!(spot.others);
    }
    if let Some((fraction, cap)) = spot.rake {
        v["rake"] = json!({"fraction": fraction, "cap": cap});
    }
    let list = theta_api::postflop::multiway::inputs::Inputs::of_call(&v).unwrap_or_else(|e| panic!("{e}: {v}"));
    let game = list.game(Algorithm::Dcfr, 1 << 30, Some(false)).unwrap_or_else(|e| panic!("{e}: {v}"));
    let chip = game.ctx.cfg.chip as f64;

    type End<'a> = &'a mut dyn FnMut(usize, f64, &[f64], &[bool]);
    fn walk(node: &ManyNode, chip: f64, behind: &[f64], reach: f64, put_in: &[f64], folded: &[bool], f: End) {
        match node {
            ManyNode::Action(a) => {
                let most = put_in.iter().copied().fold(0.0, f64::max);
                for (act, child) in a.actions.iter().zip(a.children.iter()) {
                    let (mut put_in, mut folded) = (put_in.to_vec(), folded.to_vec());
                    match act {
                        Act::Fold => folded[a.player] = true,
                        Act::Check => {}
                        Act::Call => put_in[a.player] = most.min(behind[a.player]),
                        Act::Bet(to) => put_in[a.player] = *to as f64 / chip,
                    }
                    walk(child, chip, behind, reach / a.children.len() as f64, &put_in, &folded, f);
                }
            }
            ManyNode::Terminal(t) => f(t.pay as usize, reach, put_in, folded),
            ManyNode::Chance(_) => unreachable!("the river is dealt"),
        }
    }
    let mut evs = vec![0.0; n];
    // (What the table leaves out is added to what the engine reports: `Ctx::add_back`.)
    let zero = &game.ctx.add_back;
    let mut seen = std::collections::HashSet::new();
    walk(&game.root, chip, &spot.behind, 1.0, &vec![0.0; n], &vec![false; n], &mut |pay, reach, put_in, folded| {
        spot.pays(put_in, folded, &hand).iter().zip(&mut evs).for_each(|(x, ev)| *ev += reach * x);
        if !seen.insert(pay) {
            return;
        }
        let inside: Vec<usize> = (0..n).filter(|&p| !folded[p]).collect();
        for order in orders(inside.len()) {
            let mut better = vec![0; n];
            let mut code = 0;
            for (&p, &rank) in inside.iter().zip(&order) {
                better[p] = 9 - rank;
                code += rank as usize * 4usize.pow(p as u32);
            }
            let theirs: Vec<f64> = (0..n).map(|p| zero[p] + f64::from(game.ctx.payoffs[pay][code * n + p])).collect();
            let end = format!("put in on the river {put_in:?}, folded {folded:?}, hands {better:?} (the higher the better)");
            check(&format!("the 3+ way engine's table of {n} players"), spot, &end, &theirs, &spot.pays(put_in, folded, &better));
        }
    });
    check(&format!("the 3+ way engine with {n} players"), spot, &format!("on average over all lines, every action as likely as the others, with {names:?} on Kh9h5d2d3c"), &game.ev(), &evs);
}

#[test]
fn two_players_are_paid_by_both_engines_and_the_gpus_as_counted_by_hand() {
    by_the_rules();
    let mut d = Dice(20_261_227);
    for _ in 0..240 {
        let mut spot = Spot::draw(&mut d, 2);
        two_players(&mut d, &spot);
        // (The 3+ way engine rakes every pot, and has no satellite with a target stack.)
        spot.on_folds = true;
        if !matches!(spot.prizes, Prizes::Seats(.., target) if target.is_finite()) {
            many_players(&mut d, &spot);
        }
    }
}

#[test]
fn three_and_four_players_are_paid_as_counted_by_hand() {
    by_the_rules();
    let mut d = Dice(3);
    for k in 0..90 {
        let mut spot = Spot::draw(&mut d, if k % 3 == 2 { 4 } else { 3 });
        spot.on_folds = true;
        many_players(&mut d, &spot);
    }
}

/// Hands before the flop, played at random by the rules (`Position` says only what may be done), every chip written down here: antes and blinds of short stacks too.
#[test]
fn two_to_nine_players_before_the_flop_are_paid_as_counted_by_hand() {
    by_the_rules();
    let mut d = Dice(9);
    let (mut raked, mut spared, mut layered) = (0, 0, 0);
    for k in 0..6000 {
        let n = 2 + k % 8;
        // In hundredths: 100 / 200 with an ante of up to 200, stacks from less than a blind.
        let stacks: Vec<i64> = (0..n).map(|_| if d.chance(25) { 1 + d.roll(40_000) as i64 } else { 40_000 + d.roll(400_000) as i64 }).collect();
        let (big, small, ante) = (20_000, 10_000, [0, 2_500, 20_000][d.roll(3) as usize]);
        let mut setup = HandSetup::new(stacks.clone(), big, small, ante);
        setup.ante_type = [AnteType::Regular, AnteType::BigBlindAnteFirst, AnteType::BigBlindBlindFirst][d.roll(3) as usize];
        setup.splash = if d.chance(10) { 5_000 } else { 0 };

        // What everybody posts.
        let (sb, bb) = (n - 2, n - 1);
        let (mut left, mut put_in, mut street) = (stacks.clone(), vec![0; n], vec![0; n]);
        let mut dead = setup.splash;
        let from = |left: &mut Vec<i64>, who: usize, x: i64| {
            let x = x.min(left[who]);
            left[who] -= x;
            x
        };
        match setup.ante_type {
            AnteType::Regular => (0..n).for_each(|q| put_in[q] = from(&mut left, q, ante)),
            AnteType::BigBlindAnteFirst => dead += from(&mut left, bb, ante),
            AnteType::BigBlindBlindFirst => {}
        }
        street[sb] = from(&mut left, sb, small);
        street[bb] = from(&mut left, bb, big);
        if setup.ante_type == AnteType::BigBlindBlindFirst {
            dead += from(&mut left, bb, ante);
        }

        let mut pos = Position::new(&setup);
        let mut folded = vec![false; n];
        let (mut raises, mut flop) = (0, false);
        let mut said = vec![];
        loop {
            let Some(who) = pos.actor else {
                let live = (0..n).filter(|&q| !folded[q] && left[q] > 0).count();
                if flop || live < 2 || d.chance(50) {
                    break;
                }
                // The flop: bets go in, and from here on every pot is raked.
                flop = true;
                (0..n).for_each(|q| put_in[q] += std::mem::take(&mut street[q]));
                pos = pos.next_street();
                continue;
            };
            pos = match d.roll(10) {
                _ if left[who] == 0 => pos.call(),
                0..=3 if !pos.can_check() => pos.fold(),
                4..=6 if pos.can_raise() => {
                    let room = (pos.max_raise - pos.min_raise).max(0) as u64;
                    pos.raise_to(if d.chance(40) { pos.max_raise } else { pos.min_raise + d.roll(room / 3 + 1) as i64 })
                }
                _ if pos.can_check() => pos.check(),
                _ => pos.call(),
            };
            let act = *pos.actions.last().unwrap();
            let most = street.iter().copied().max().unwrap().max(if flop { 0 } else { big });
            let more = match act.kind {
                ActionKind::Fold => {
                    folded[who] = true;
                    0
                }
                ActionKind::Check => 0,
                ActionKind::Call => (most - street[who]).min(left[who]),
                ActionKind::Raise => {
                    raises += 1;
                    act.amount - street[who]
                }
            };
            left[who] -= more;
            street[who] += more;
            said.push(format!("{who} {:?} {}", act.kind, street[who]));
        }
        (0..n).for_each(|q| put_in[q] += street[q]);

        let kind = [RakeType::NoFlopNoDrop, RakeType::GgNetwork, RakeType::Full][d.roll(3) as usize];
        let rake = d.chance(70).then(|| Rake { fraction: 0.05, cap: if d.chance(50) { 10_000 } else { i64::MAX / 4 }, kind });
        let by_fold = folded.iter().filter(|f| !**f).count() == 1;
        // A hand that ends before the flop without a showdown: never, after a second raise, always.
        let takes = !by_fold || flop || kind == RakeType::Full || kind == RakeType::GgNetwork && raises > 1;
        let hand: Vec<u32> = (0..n).map(|_| 1 + d.roll(4) as u32).collect();
        let chips = |x: &[i64]| x.iter().map(|x| *x as f64).collect::<Vec<f64>>();
        let pot = Pot { dead: dead as f64, put_in: chips(&put_in), left: chips(&left), folded: folded.clone(), hand: hand.clone(), rake: rake.filter(|_| takes).map(|r| (r.fraction, r.cap as f64)) };
        let by_hand = settle(&pot);
        let ranks: Vec<i32> = (0..n).filter(|&q| !folded[q]).map(|q| hand[q] as i32).collect();
        let end = end_state(&pos.state, &ranks, rake.as_ref(), &pos.actions);
        let out: Vec<Vec<usize>> = end.busted_by.iter().map(|b| b.clone().unwrap_or_default()).collect();
        // (Each pot's rake and shares are rounded to a hundredth.)
        let same = end.stacks.iter().zip(&by_hand.after).all(|(a, b)| (*a as f64 - b).abs() <= 2.0 * n as f64) && out == by_hand.out_by;
        assert!(
            same,
            "{n} players before the flop, hundredths of a chip: Theta leaves them {:?} and out by {out:?}, by hand it is {:?} and {:?}\nstacks {stacks:?}, blinds {small} / {big}, ante {ante} {:?}, splash {}, {rake:?}\n{}{}\n{pot:?}",
            end.stacks, by_hand.after, by_hand.out_by, setup.ante_type, setup.splash, said.join(", "), if flop { ", with a flop" } else { "" }
        );
        raked += usize::from(rake.is_some() && takes && by_fold);
        spared += usize::from(rake.is_some() && !takes);
        layered += usize::from(by_hand.out_by.iter().filter(|b| !b.is_empty()).count() > 1);
    }
    assert!(raked > 100 && spared > 100 && layered > 100, "{raked} raked folds, {spared} spared, {layered} hands with two out");
}
