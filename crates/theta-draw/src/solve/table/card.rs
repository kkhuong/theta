//! [`super::duel`] for many spots at once on a graphics card, in CubeCL (feature `gpu-cubecl`): one source for CUDA, Vulkan
//! and Metal, on the device `theta_runtime::cubecl_device` chooses.
//!
//! The lines and what they pay are read off the trees of [`Duel`], and each pass does what [`Duel::pass`] does, in the same
//! order. Spots differ in ranges and chips alone. A tree falls into a few shapes that repeat: the round after draw 2 once,
//! the draws of the first and of the second to draw, and the round after draw 3 once for every way to get there. All of one
//! shape are worked on side by side. A row is a number for every bucket, and the work on rows is of few sorts:
//!
//! - [`bet_down`] and [`bet_up`], a thread for each bucket and round: a whole round of betting, first what the other player
//!   brings to each decision, then what everything is worth.
//! - [`settle`], a thread for each row: what a range meets and beats (`BadugiHandBuckets::clear`, `BadugiHandBuckets::settle`).
//! - [`draw_other`] with [`arrive`] and [`kept`], and [`draw_own`]: the other player's draw and the player's own.
//! - [`gather`]: the other's numbers of cards added up.

#![allow(clippy::too_many_arguments, clippy::assign_op_pattern)]

use super::super::hand_buckets::{BadugiHandBuckets, RANK};
use super::duel::{fade, Duel, Way};
use super::rest::Place;
use super::spec::TableSpec;
use cubecl::prelude::*;
use theta_runtime::cubecl_device::{device, no_panic, CubeBuf};
use theta_runtime::error::Error;
use theta_runtime::gpu_fault::DeviceError;

/// Decisions of a round at most, and choices of one.
const NODES: usize = 16;
const CHOICES: usize = 3;
/// Numbers of cards: none to three.
const CARDS: usize = 4;
/// Threads of a workgroup.
const GROUP: u32 = 64;

/// What a way of a round is, in the tables of [`Round`]: to another decision of it, to the end of the hand, or to what
/// follows the round.
const ON: u32 = 1;
const OVER: u32 = 2;
const OUT: u32 = 3;

/// What a walk is for (`duel::Walk`).
const LEARN: u32 = 0;
const AVERAGE: u32 = 1;
const BEST: u32 = 2;

/// What is known of a few choices (regrets, or sums), made a strategy. Where nothing is, every choice alike.
#[cube]
fn scale(policy: &mut Array<f32>, choices: u32) {
    let mut sum = 0.0f32;
    for c in 0..choices {
        policy[c as usize] = max(policy[c as usize], 0.0f32);
        sum += policy[c as usize];
    }
    for c in 0..choices {
        if sum > 0.0f32 {
            policy[c as usize] = policy[c as usize] / sum;
        } else {
            policy[c as usize] = 1.0f32 / f32::cast_from(choices);
        }
    }
}

/// A kernel over rows of `buckets` has a thread for each bucket of each row: whether this one has work, its row, and its
/// bucket.
#[cube]
fn is_work(rows: u32, buckets: u32) -> bool {
    ABSOLUTE_POS < rows as usize * buckets as usize
}
#[cube]
fn row_here(buckets: u32) -> usize {
    ABSOLUTE_POS / buckets as usize
}
#[cube]
fn bucket_here(buckets: u32) -> usize {
    ABSOLUTE_POS % buckets as usize
}

/// Brings `part` of a range down a way to decision `to`, or out of the round, to `at`.
#[cube]
fn bring(held: &mut Array<f32>, out: &mut [f32], what: u32, to: usize, at: usize, part: f32) {
    if what == ON {
        held[to] = part;
    }
    if what == OUT {
        out[at] = part;
    }
}

/// What way `c` of decision `node` is ([`ON`], [`OVER`], [`OUT`]).
#[cube]
fn what_is(ways: &[u32], node: usize, c: u32) -> u32 {
    ways[(node * CHOICES + c as usize) * 2]
}

/// To which decision, or which way out, it leads.
#[cube]
fn leads_to(ways: &[u32], node: usize, c: u32) -> usize {
    ways[(node * CHOICES + c as usize) * 2 + 1] as usize
}

/// Where bucket `bucket` of row `row` is, in rows of `buckets`.
#[cube]
fn cell(row: usize, buckets: u32, bucket: usize) -> usize {
    row * buckets as usize + bucket
}

/// How often a bucket takes each choice of a decision, whose rows start at row `row`: by its regrets when it
/// learns, and else by its sums.
#[cube]
fn chances(
    policy: &mut Array<f32>,
    regrets: &[f32],
    sums: &[f32],
    row: usize,
    buckets: u32,
    bucket: usize,
    choices: u32,
    walk: u32,
) {
    for c in 0..choices {
        let at = cell(row + c as usize, buckets, bucket);
        policy[c as usize] = if walk == LEARN { regrets[at] } else { sums[at] };
    }
    scale(policy, choices);
}

/// The factors of `row`'s part from bucket `from` up to `until`, as the processor's `total`.
#[cube]
fn total(all: &mut Array<f32>, row: &[f32], right: &[f32], at: usize, from: u32, until: u32) {
    for f in 0..RANK {
        all[f] = 0.0f32;
    }
    for i in from..until {
        let j = i as usize;
        let x = row[at + j];
        if x != 0.0f32 {
            for f in 0..RANK {
                all[f] += x * right[j * RANK + f];
            }
        }
    }
}

/// Bucket `j` against a set of factors.
#[cube]
fn against(left: &[f32], j: usize, with: &Array<f32>) -> f32 {
    let mut sum = 0.0f32;
    for f in 0..RANK {
        sum += left[j * RANK + f] * with[f];
    }
    sum
}

/// A regret after one more pass, in which the choice did better by `gain` than the strategy. `gain` comes as one number: a
/// small regret added to what the choice is worth would be lost in it, and a hand that had one choice left would play all.
#[cube]
fn learn(was: f32, gain: f32, gains: f32, losses: f32) -> f32 {
    select(was > 0.0f32, was * gains, was * losses) + gain
}

/// From the other's range at the start of each round to what it brings to every decision. `settled` takes, for each
/// decision, the chips that are sure there times the range (the range itself where the player acts), `shown` those the
/// better hand wins. `out` takes the range at each way out. A range of `reach` serves `share` rounds.
#[cube(launch)]
fn bet_down(
    reach: &[f32],
    regrets: &[f32],
    sums: &mut [f32],
    actor: &[u32],
    ways: &[u32],
    pays: &[f32],
    settled: &mut [f32],
    shown: &mut [f32],
    out: &mut [f32],
    rounds: u32,
    nodes: u32,
    buckets: u32,
    share: u32,
    outs: u32,
    player: u32,
    walk: u32,
    average: f32,
) {
    if is_work(rounds, buckets) {
        let round = row_here(buckets);
        let bucket = bucket_here(buckets);
        let mut held = Array::<f32>::new(NODES);
        held[0] = reach[cell(round / share as usize, buckets, bucket)];
        for n in 0..nodes {
            let node = n as usize;
            let here = held[node];
            let first = cell(round, nodes, node);
            let choices = actor[NODES + node];
            let mut sure = 0.0f32;
            let mut even = 0.0f32;
            if actor[node] == player {
                sure = here;
                even = here;
                for c in 0..choices {
                    let to = leads_to(ways, node, c);
                    let what = what_is(ways, node, c);
                    let at = cell(round * outs as usize + to, buckets, bucket);
                    bring(&mut held, out, what, to, at, here);
                }
            } else {
                let mut policy = Array::<f32>::new(CHOICES);
                let row = first * CHOICES;
                chances(
                    &mut policy,
                    regrets,
                    &*sums,
                    row,
                    buckets,
                    bucket,
                    choices,
                    walk,
                );
                for c in 0..choices {
                    let part = here * policy[c as usize];
                    let to = leads_to(ways, node, c);
                    let what = what_is(ways, node, c);
                    let at = cell(round * outs as usize + to, buckets, bucket);
                    bring(&mut held, out, what, to, at, part);
                    if what == OVER {
                        let pay = (first * CHOICES + c as usize) * 3;
                        sure += part * pays[pay + player as usize];
                        even += part * pays[pay + 2];
                    }
                    if walk == LEARN {
                        let at = cell(first * CHOICES + c as usize, buckets, bucket);
                        sums[at] = sums[at] * average + part;
                    }
                }
            }
            settled[cell(first, buckets, bucket)] = sure;
            shown[cell(first, buckets, bucket)] = even;
        }
    }
}

/// From what the ways of each round are worth to its start, and what the player learns. `after`: the worth of each way out.
#[cube(launch)]
fn bet_up(
    settled: &[f32],
    shown: &[f32],
    after: &[f32],
    regrets: &mut [f32],
    sums: &[f32],
    actor: &[u32],
    ways: &[u32],
    pays: &[f32],
    worth: &mut [f32],
    rounds: u32,
    nodes: u32,
    buckets: u32,
    outs: u32,
    player: u32,
    walk: u32,
    gains: f32,
    losses: f32,
) {
    if is_work(rounds, buckets) {
        let round = row_here(buckets);
        let bucket = bucket_here(buckets);
        let mut value = Array::<f32>::new(NODES);
        let mut each = Array::<f32>::new(CHOICES);
        // From the last decision to the first, by a list. (Mesa's lavapipe crashes on an index counted down.)
        for n in 0..nodes {
            let node = actor[2 * NODES + n as usize] as usize;
            let first = cell(round, nodes, node);
            let sure = settled[cell(first, buckets, bucket)];
            let even = shown[cell(first, buckets, bucket)];
            let choices = actor[NODES + node];
            let own = actor[node] == player;
            let mut all = 0.0f32;
            for c in 0..choices {
                let to = leads_to(ways, node, c);
                let what = what_is(ways, node, c);
                let mut v = 0.0f32;
                if what == ON {
                    v = value[to];
                }
                if what == OUT {
                    v = after[cell(round * outs as usize + to, buckets, bucket)];
                }
                if what == OVER && own {
                    let pay = (first * CHOICES + c as usize) * 3;
                    v = sure * pays[pay + player as usize] + even * pays[pay + 2];
                }
                each[c as usize] = v;
                all += v;
            }
            if own {
                if walk == BEST {
                    all = each[0];
                    for c in 1..choices {
                        all = max(all, each[c as usize]);
                    }
                } else {
                    let mut policy = Array::<f32>::new(CHOICES);
                    let row = first * CHOICES;
                    chances(
                        &mut policy,
                        &*regrets,
                        sums,
                        row,
                        buckets,
                        bucket,
                        choices,
                        walk,
                    );
                    all = 0.0f32;
                    for c in 0..choices {
                        all += policy[c as usize] * each[c as usize];
                    }
                }
                if walk == LEARN {
                    for c in 0..choices {
                        let at = cell(first * CHOICES + c as usize, buckets, bucket);
                        let was = regrets[at];
                        regrets[at] = learn(was, each[c as usize] - all, gains, losses);
                    }
                }
            } else {
                // What ended here was added up before it was settled.
                all += sure + even;
            }
            value[node] = all;
        }
        worth[cell(round, buckets, bucket)] = value[0];
    }
}

/// Of each row, in place: the part of `settled` every bucket shares no card with, and with a `showdown` what every bucket beats
/// of `shown` less what beats it. Neighbours of one strength make a group (`groups`: where each starts, and the end).
#[cube(launch)]
fn settle(
    settled: &mut [f32],
    shown: &mut [f32],
    left: &[f32],
    right: &[f32],
    groups: &[u32],
    rows: u32,
    strengths: u32,
    buckets: u32,
    showdown: u32,
) {
    if ABSOLUTE_POS < rows as usize {
        let at = ABSOLUTE_POS * buckets as usize;
        let mut all = Array::<f32>::new(RANK);
        total(&mut all, &*settled, right, at, 0u32, buckets);
        for i in 0..buckets {
            settled[at + i as usize] = against(left, i as usize, &all);
        }
        if showdown == 1u32 {
            // Weaker buckets come first: start by losing to everything, and win each strength once passed.
            let mut won = Array::<f32>::new(RANK);
            let mut gain = Array::<f32>::new(RANK);
            total(&mut won, &*shown, right, at, 0u32, buckets);
            for f in 0..RANK {
                won[f] = -won[f];
            }
            for g in 0..strengths {
                let from = groups[g as usize];
                let to = groups[g as usize + 1];
                total(&mut gain, &*shown, right, at, from, to);
                // No longer lost to, then tied with, then won against.
                for f in 0..RANK {
                    won[f] += gain[f];
                }
                for i in from..to {
                    shown[at + i as usize] = against(left, i as usize, &won);
                }
                for f in 0..RANK {
                    won[f] += gain[f];
                }
            }
        }
    }
}

/// The other's draw: the part of its range that throws each number of cards, still holding them. A range of `reach` serves
/// `share` draws.
#[cube(launch)]
fn draw_other(
    reach: &[f32],
    regrets: &[f32],
    sums: &mut [f32],
    throws: &[u32],
    held: &mut [f32],
    draws: u32,
    buckets: u32,
    share: u32,
    walk: u32,
    average: f32,
) {
    if is_work(draws, buckets) {
        let draw = row_here(buckets);
        let bucket = bucket_here(buckets);
        let here = reach[cell(draw / share as usize, buckets, bucket)];
        let mut policy = Array::<f32>::new(CHOICES);
        // A hand with nothing to throw has one choice.
        let choices = select(throws[bucket] == 0u32, 1u32, 2u32);
        policy[1] = 0.0f32;
        chances(
            &mut policy,
            regrets,
            &*sums,
            draw * 2,
            buckets,
            bucket,
            choices,
            walk,
        );
        for c in 0..4u32 {
            let mut part = 0.0f32;
            if c == 0u32 {
                part = here * policy[0];
            } else if c == throws[bucket] {
                part = here * policy[1];
            }
            held[cell(draw * CARDS + c as usize, buckets, bucket)] = part;
        }
        if walk == LEARN {
            for c in 0..choices {
                let at = cell(draw * 2 + c as usize, buckets, bucket);
                sums[at] = sums[at] * average + here * policy[c as usize];
            }
        }
    }
}

/// What was held, after the replacements: `from[to[j]..to[j + 1]]` are the buckets that draw to `j`, with their chances.
#[cube(launch)]
fn arrive(
    held: &[f32],
    to: &[u32],
    from: &[u32],
    chance: &[f32],
    now: &mut [f32],
    draws: u32,
    buckets: u32,
) {
    if is_work(draws * CARDS as u32, buckets) {
        let row = row_here(buckets);
        let bucket = bucket_here(buckets);
        let mut sum = 0.0f32;
        if row % CARDS == 0 {
            sum = held[ABSOLUTE_POS];
        } else {
            for e in to[bucket]..to[bucket + 1] {
                sum += held[cell(row, buckets, from[e as usize] as usize)] * chance[e as usize];
            }
        }
        now[ABSOLUTE_POS] = sum;
    }
}

/// In `before`, the chance to meet the other's range before its draw, over that `after` it.
#[cube(launch)]
fn kept(before: &mut [f32], after: &[f32], cells: u32) {
    if ABSOLUTE_POS < cells as usize {
        let met = after[ABSOLUTE_POS];
        let was = before[ABSOLUTE_POS];
        before[ABSOLUTE_POS] = select(met > 0.0f32, was / max(met, 1.0e-30f32), 1.0f32);
    }
}

/// The other's numbers of cards added up: each row of `worth` times that of `share`.
#[cube(launch)]
fn gather(worth: &[f32], share: &[f32], sum: &mut [f32], rows: u32, buckets: u32) {
    if is_work(rows, buckets) {
        let row = row_here(buckets);
        let bucket = bucket_here(buckets);
        let mut all = 0.0f32;
        for c in 0..4u32 {
            let at = cell(row * CARDS + c as usize, buckets, bucket);
            all += worth[at] * share[at];
        }
        sum[ABSOLUTE_POS] = all;
    }
}

/// The player's own draw (`BadugiHandBuckets::before_draw`). `clear`: the part of the other's range each bucket can meet.
/// `into[to[i]..to[i + 1]]` are the buckets that bucket `i` draws to, with their chances.
#[cube(launch)]
fn draw_own(
    worth: &[f32],
    clear: &[f32],
    regrets: &mut [f32],
    sums: &[f32],
    throws: &[u32],
    to: &[u32],
    into: &[u32],
    chance: &[f32],
    value: &mut [f32],
    draws: u32,
    buckets: u32,
    walk: u32,
    gains: f32,
    losses: f32,
) {
    if is_work(draws, buckets) {
        let draw = row_here(buckets);
        let bucket = bucket_here(buckets);
        let throw = throws[bucket] as usize;
        let pat = worth[cell(draw * CARDS, buckets, bucket)];
        let mut all = pat;
        if throw > 0 {
            let mut sum = 0.0f32;
            let mut met = 0.0f32;
            for e in to[bucket]..to[bucket + 1] {
                let j = into[e as usize] as usize;
                sum += chance[e as usize] * worth[cell(draw * CARDS + throw, buckets, j)];
                met += chance[e as usize] * clear[cell(draw, buckets, j)];
            }
            let drawn = select(
                met > 0.0f32,
                sum * clear[cell(draw, buckets, bucket)] / max(met, 1.0e-30f32),
                0.0f32,
            );
            if walk == BEST {
                all = max(pat, drawn);
            } else {
                let mut policy = Array::<f32>::new(CHOICES);
                chances(
                    &mut policy,
                    &*regrets,
                    sums,
                    draw * 2,
                    buckets,
                    bucket,
                    2u32,
                    walk,
                );
                all = policy[0] * pat + policy[1] * drawn;
                if walk == LEARN {
                    for c in 0..2u32 {
                        let at = cell(draw * 2 + c as usize, buckets, bucket);
                        let was = regrets[at];
                        let gain = select(c == 0u32, pat, drawn) - all;
                        regrets[at] = learn(was, gain, gains, losses);
                    }
                }
            }
        }
        value[ABSOLUTE_POS] = all;
    }
}

#[cube(launch)]
fn copy(from: &[f32], to: &mut [f32], cells: u32) {
    if ABSOLUTE_POS < cells as usize {
        to[ABSOLUTE_POS] = from[ABSOLUTE_POS];
    }
}

/// What is known of the decisions of one shape: regrets and sums, a row for each choice.
struct Known {
    regrets: CubeBuf,
    sums: CubeBuf,
}

/// All rounds of one shape, and room for a walk through them.
struct Round {
    rounds: u32,
    nodes: u32,
    outs: u32,
    showdown: bool,
    /// Who acts at each decision, from [`NODES`] on between how many choices, and then the decisions from last to first.
    actor: CubeBuf,
    /// What each way is, and to which decision or way out.
    ways: CubeBuf,
    /// What each way that ends the hand pays: the two players for sure, and the better hand.
    pays: CubeBuf,
    known: Known,
    settled: CubeBuf,
    shown: CubeBuf,
    worth: CubeBuf,
}

/// The draws of the first or of the second to draw.
struct Draw {
    draws: u32,
    known: Known,
    /// By number of cards: the range that throws them, and then what its draw does to the chance to meet it.
    held: CubeBuf,
    now: CubeBuf,
    value: CubeBuf,
}

/// The buckets on the card.
struct Tables {
    left: CubeBuf,
    right: CubeBuf,
    groups: CubeBuf,
    strengths: u32,
    throws: CubeBuf,
    /// The draw, row by row: where each bucket's row starts, the buckets it draws to, and their chances.
    from: [CubeBuf; 3],
    /// The same by the bucket it ends in.
    into: [CubeBuf; 3],
}

/// Spots solved side by side.
struct Batch {
    client: Client,
    buckets: u32,
    shapes: Vec<Shapes>,
    tables: Tables,
    /// After draw 2 and after draw 3.
    rounds: [Round; 2],
    /// Who draws first and who second.
    draws: [Draw; 2],
    ranges: [CubeBuf; 2],
    /// The other's range at the ways out of the round after draw 2, and what they are worth.
    out: CubeBuf,
    after: CubeBuf,
    spare: CubeBuf,
    /// Which player draws first.
    first: usize,
    passes: u32,
}

/// Workgroups for `threads`, in two dimensions, as one holds no more than 65,535.
fn groups(threads: usize) -> CubeCount {
    let n = threads.div_ceil(GROUP as usize) as u32;
    let wide = n.min(65_535);
    CubeCount::Static(wide, n.div_ceil(wide), 1)
}

fn group() -> CubeDim {
    CubeDim::new_1d(GROUP)
}

/// A decision of a spot, and the first of its rows on the card.
struct Decision {
    duel: usize,
    node: usize,
    row: usize,
}

/// The nodes of a [`Duel`] by shape: the rounds as lists of their nodes, parents first, and the draws.
struct Shapes {
    /// Of every node.
    choices: Vec<usize>,
    rounds: [Vec<Vec<usize>>; 2],
    draws: [Vec<usize>; 2],
}

impl Shapes {
    fn of(duel: &Duel) -> Shapes {
        let on = |way: &Way| match way {
            Way::On(node) => Some(*node),
            Way::Over(_) | Way::Leaf(_) => None,
        };
        let draws = |n: &usize| duel.nodes[*n].view.draw;
        let ways = |nodes: &[usize]| -> Vec<usize> {
            let ways = nodes.iter().flat_map(|&n| &duel.nodes[n].ways);
            ways.filter_map(on).collect()
        };
        let round = |root: usize| {
            let (mut nodes, mut at) = (vec![root], 0);
            while let Some(&n) = nodes.get(at) {
                nodes.extend(ways(&[n]).into_iter().filter(|x| !draws(x)));
                at += 1;
            }
            nodes
        };
        let top = round(0);
        let first: Vec<usize> = ways(&top).into_iter().filter(draws).collect();
        let second = ways(&first);
        let last = ways(&second).into_iter().map(round).collect();
        Shapes {
            choices: duel.nodes.iter().map(|n| n.choices).collect(),
            rounds: [vec![top], last],
            draws: [first, second],
        }
    }
}

impl Known {
    fn nothing(c: &Client, words: usize) -> Known {
        let zeros = || CubeBuf::from_words(c, words, |_| 0);
        Known {
            regrets: zeros(),
            sums: zeros(),
        }
    }
}

impl Round {
    /// The rounds after draw 2 (`r` 0) or after draw 3 (1) of all `duels`, whose trees are alike.
    fn new(c: &Client, duels: &[Duel], shapes: &[Shapes], r: usize, buckets: usize) -> Round {
        let one = &shapes[0].rounds[r][0];
        let (mut actor, mut ways) = (vec![0; 3 * NODES], vec![0; 2 * NODES * CHOICES]);
        let mut outs = 0;
        for (i, &n) in one.iter().enumerate() {
            let node = &duels[0].nodes[n];
            actor[i] = node.actor as u32;
            actor[NODES + i] = node.ways.len() as u32;
            actor[2 * NODES + i] = (one.len() - 1 - i) as u32;
            for (w, way) in node.ways.iter().enumerate() {
                let (what, to) = match way {
                    Way::Over(_) => (OVER, 0),
                    Way::Leaf(_) => unreachable!("a card plays every hand to its end"),
                    Way::On(x) => match one.iter().position(|y| y == x) {
                        Some(to) => (ON, to as u32),
                        None => {
                            outs += 1;
                            (OUT, outs - 1)
                        }
                    },
                };
                let at = 2 * (i * CHOICES + w);
                ways[at..at + 2].copy_from_slice(&[what, to]);
            }
        }
        let nodes = one.len();
        let every = duels.iter().zip(shapes);
        let every: Vec<(&Duel, &Vec<usize>)> = every
            .flat_map(|(d, s)| s.rounds[r].iter().map(move |x| (d, x)))
            .collect();
        let mut pays = vec![0.0; every.len() * nodes * CHOICES * 3];
        for (x, (duel, round)) in every.iter().enumerate() {
            for (i, &n) in round.iter().enumerate() {
                for (w, way) in duel.nodes[n].ways.iter().enumerate() {
                    if let Way::Over(end) = way {
                        let at = ((x * nodes + i) * CHOICES + w) * 3;
                        pays[at..at + 3].copy_from_slice(&[end.sure[0], end.sure[1], end.even]);
                    }
                }
            }
        }
        let cells = every.len() * nodes * buckets;
        Round {
            rounds: every.len() as u32,
            nodes: nodes as u32,
            outs,
            showdown: r == 1,
            actor: CubeBuf::of_words(c, &actor),
            ways: CubeBuf::of_words(c, &ways),
            pays: CubeBuf::of_floats(c, &pays),
            known: Known::nothing(c, cells * CHOICES),
            settled: CubeBuf::empty(c, cells),
            shown: CubeBuf::empty(c, cells),
            worth: CubeBuf::empty(c, every.len() * buckets),
        }
    }
}

impl Draw {
    fn new(c: &Client, draws: usize, buckets: usize) -> Draw {
        let room = |rows: usize| CubeBuf::empty(c, draws * rows * buckets);
        Draw {
            draws: draws as u32,
            known: Known::nothing(c, draws * 2 * buckets),
            held: room(CARDS),
            now: room(CARDS),
            value: room(1),
        }
    }
}

impl Tables {
    fn new(c: &Client, buckets: &BadugiHandBuckets) -> Tables {
        // One draw is left.
        let draws = &buckets.draws[1];
        let meets = buckets.meets();
        let mut starts = Vec::new();
        for run in &buckets.runs {
            let all = run.buckets.clone().map(|i| i as u32);
            starts.extend(all.take(if run.tied { 1 } else { usize::MAX }));
        }
        let strengths = starts.len() as u32;
        starts.push(buckets.len() as u32);
        let mut back = vec![Vec::new(); buckets.len()];
        for (i, row) in draws.iter().enumerate() {
            for &(j, p) in row {
                back[j as usize].push((i as u16, p));
            }
        }
        let rows = |rows: &[Vec<(u16, f32)>]| {
            let mut at = vec![0];
            for r in rows {
                at.push(at[at.len() - 1] + r.len() as u32);
            }
            let all = rows.iter().flatten().map(|&(j, p)| (u32::from(j), p));
            let (who, chance): (Vec<u32>, Vec<f32>) = all.unzip();
            [
                CubeBuf::of_words(c, &at),
                CubeBuf::of_words(c, &who),
                CubeBuf::of_floats(c, &chance),
            ]
        };
        let throws: Vec<u32> = buckets.count[1].iter().map(|&c| u32::from(c)).collect();
        Tables {
            left: CubeBuf::of_floats(c, &meets.left.concat()),
            right: CubeBuf::of_floats(c, &meets.right.concat()),
            groups: CubeBuf::of_words(c, &starts),
            strengths,
            throws: CubeBuf::of_words(c, &throws),
            from: rows(draws),
            into: rows(&back),
        }
    }
}

impl Batch {
    /// Room on the card for `duels`, at least one. Only what they pay may differ, as the card knows one tree.
    fn new(duels: &[Duel]) -> Result<Batch, Error> {
        if !duels[1..].iter().all(|d| duels[0].goes_like(d)) {
            return Err("spots whose betting does not go alike".into());
        }
        let (client, _) = device()?;
        let c = &client;
        let k = duels[0].buckets.len();
        let shapes: Vec<Shapes> = duels.iter().map(Shapes::of).collect();
        let draws = [0, 1].map(|d| {
            let all = shapes.iter().map(|s| s.draws[d].len()).sum();
            Draw::new(c, all, k)
        });
        let ranges = [0, 1].map(|p| {
            let all: Vec<f32> = duels
                .iter()
                .flat_map(|d| d.ranges[p].iter().copied())
                .collect();
            CubeBuf::of_floats(c, &all)
        });
        let outs = draws[0].draws as usize * k;
        Ok(Batch {
            buckets: k as u32,
            tables: Tables::new(c, &duels[0].buckets),
            rounds: [0, 1].map(|r| Round::new(c, duels, &shapes, r, k)),
            ranges,
            out: CubeBuf::empty(c, outs),
            after: CubeBuf::empty(c, outs),
            spare: CubeBuf::empty(c, draws[1].draws as usize * CARDS * k),
            first: duels[0].nodes[shapes[0].draws[0][0]].actor,
            passes: 0,
            draws,
            shapes,
            client,
        })
    }

    fn settle(&self, settled: &CubeBuf, shown: Option<&CubeBuf>, rows: u32) {
        let t = &self.tables;
        settle::launch(
            &self.client,
            groups(rows as usize),
            group(),
            settled.arg(),
            shown.unwrap_or(&self.after).arg(),
            t.left.arg(),
            t.right.arg(),
            t.groups.arg(),
            rows,
            t.strengths,
            self.buckets,
            u32::from(shown.is_some()),
        );
    }

    /// A round from its start, where each range of `reach` serves `share` rounds, to what the other brings everywhere.
    fn down(&self, r: usize, reach: &CubeBuf, share: u32, player: usize, walk: u32, average: f32) {
        let x = &self.rounds[r];
        bet_down::launch(
            &self.client,
            groups((x.rounds * self.buckets) as usize),
            group(),
            reach.arg(),
            x.known.regrets.arg(),
            x.known.sums.arg(),
            x.actor.arg(),
            x.ways.arg(),
            x.pays.arg(),
            x.settled.arg(),
            x.shown.arg(),
            self.out.arg(),
            x.rounds,
            x.nodes,
            self.buckets,
            share,
            x.outs,
            player as u32,
            walk,
            average,
        );
        let shown = x.showdown.then_some(&x.shown);
        self.settle(&x.settled, shown, x.rounds * x.nodes);
    }

    fn up(&self, r: usize, player: usize, walk: u32, [gains, losses, _]: [f32; 3]) {
        let x = &self.rounds[r];
        bet_up::launch(
            &self.client,
            groups((x.rounds * self.buckets) as usize),
            group(),
            x.settled.arg(),
            x.shown.arg(),
            self.after.arg(),
            x.known.regrets.arg(),
            x.known.sums.arg(),
            x.actor.arg(),
            x.ways.arg(),
            x.pays.arg(),
            x.worth.arg(),
            x.rounds,
            x.nodes,
            self.buckets,
            x.outs,
            player as u32,
            walk,
            gains,
            losses,
        );
    }

    /// The other draws, each range of `reach` in `share` places: its ranges after it in `now`, and in `held` what that does
    /// to the chance to meet it.
    fn other(&self, d: usize, reach: &CubeBuf, share: u32, walk: u32, average: f32) {
        let (x, t, c) = (&self.draws[d], &self.tables, &self.client);
        let rows = x.draws * CARDS as u32;
        let cells = (rows * self.buckets) as usize;
        draw_other::launch(
            c,
            groups((x.draws * self.buckets) as usize),
            group(),
            reach.arg(),
            x.known.regrets.arg(),
            x.known.sums.arg(),
            t.throws.arg(),
            x.held.arg(),
            x.draws,
            self.buckets,
            share,
            walk,
            average,
        );
        let [to, from, chance] = &t.into;
        arrive::launch(
            c,
            groups(cells),
            group(),
            x.held.arg(),
            to.arg(),
            from.arg(),
            chance.arg(),
            x.now.arg(),
            x.draws,
            self.buckets,
        );
        self.copy(&x.now, &self.spare, cells);
        self.settle(&x.held, None, rows);
        self.settle(&self.spare, None, rows);
        kept::launch(
            c,
            groups(cells),
            group(),
            x.held.arg(),
            self.spare.arg(),
            cells as u32,
        );
    }

    /// The player draws: from the worth of each number of cards to that of the draw, in `value`.
    fn own(
        &self,
        d: usize,
        worth: &CubeBuf,
        clear: &CubeBuf,
        walk: u32,
        [gains, losses, _]: [f32; 3],
    ) {
        let (x, t) = (&self.draws[d], &self.tables);
        let [to, into, chance] = &t.from;
        draw_own::launch(
            &self.client,
            groups((x.draws * self.buckets) as usize),
            group(),
            worth.arg(),
            clear.arg(),
            x.known.regrets.arg(),
            x.known.sums.arg(),
            t.throws.arg(),
            to.arg(),
            into.arg(),
            chance.arg(),
            x.value.arg(),
            x.draws,
            self.buckets,
            walk,
            gains,
            losses,
        );
    }

    fn gather(&self, worth: &CubeBuf, share: &CubeBuf, sum: &CubeBuf, rows: u32) {
        gather::launch(
            &self.client,
            groups((rows * self.buckets) as usize),
            group(),
            worth.arg(),
            share.arg(),
            sum.arg(),
            rows,
            self.buckets,
        );
    }

    fn copy(&self, from: &CubeBuf, to: &CubeBuf, cells: usize) {
        copy::launch(
            &self.client,
            groups(cells),
            group(),
            from.arg(),
            to.arg(),
            cells as u32,
        );
    }

    /// As [`Duel::pass`] walks for one player, for every spot: what they are worth is left in the first round.
    fn walk(&self, player: usize, walk: u32, fade: [f32; 3]) {
        let [first, second] = &self.draws;
        let last = &self.rounds[1];
        let cards = CARDS as u32;
        self.down(0, &self.ranges[1 - player], 1, player, walk, fade[2]);
        if player == self.first {
            // The other sees how many cards the player throws, and has an answer to each number.
            self.other(1, &self.out, cards, walk, fade[2]);
            self.down(1, &second.now, 1, player, walk, fade[2]);
            self.up(1, player, walk, fade);
            self.gather(&last.worth, &second.held, &self.spare, second.draws);
            self.settle(&self.out, None, first.draws);
            self.own(0, &self.spare, &self.out, walk, fade);
            let cells = (first.draws * self.buckets) as usize;
            self.copy(&first.value, &self.after, cells);
        } else {
            self.other(0, &self.out, 1, walk, fade[2]);
            self.down(1, &first.now, cards, player, walk, fade[2]);
            self.up(1, player, walk, fade);
            self.settle(&first.now, None, second.draws);
            self.own(1, &last.worth, &first.now, walk, fade);
            self.gather(&second.value, &first.held, &self.after, first.draws);
        }
        self.up(0, player, walk, fade);
    }

    /// Where the card keeps what it knows of every decision, by the part it is in: the two rounds and the two draws.
    fn decisions(&self) -> [(&Known, Vec<Decision>); 4] {
        let every = || self.shapes.iter().enumerate();
        let round = |r: usize| {
            let rounds = every().flat_map(|(s, x)| x.rounds[r].iter().map(move |round| (s, round)));
            let of = |(at, (duel, round)): (usize, (usize, &Vec<usize>))| {
                let first = at * round.len();
                let one = |(i, &node)| Decision {
                    duel,
                    node,
                    row: (first + i) * CHOICES,
                };
                round.iter().enumerate().map(one).collect::<Vec<_>>()
            };
            (
                &self.rounds[r].known,
                rounds.enumerate().flat_map(of).collect(),
            )
        };
        let draw = |d: usize| {
            let nodes = every().flat_map(|(s, x)| x.draws[d].iter().map(move |&node| (s, node)));
            let of = |(at, (duel, node))| Decision {
                duel,
                node,
                row: at * 2,
            };
            (&self.draws[d].known, nodes.enumerate().map(of).collect())
        };
        [round(0), round(1), draw(0), draw(1)]
    }

    /// The card then knows what `duels` do.
    fn put(&mut self, duels: &[Duel]) {
        let k = self.buckets as usize;
        let parts = self.decisions().map(|(known, all)| {
            let [mut regrets, mut sums] = [0, 1].map(|_| vec![0f32; known.regrets.len()]);
            for at in all {
                let known = duels[at.duel].nodes[at.node].known();
                let cells = at.row * k..at.row * k + known.sums.len();
                regrets[cells.clone()].copy_from_slice(&known.regrets);
                sums[cells].copy_from_slice(&known.sums);
            }
            Known {
                regrets: CubeBuf::of_floats(&self.client, &regrets),
                sums: CubeBuf::of_floats(&self.client, &sums),
            }
        });
        let [one, two, first, second] = parts;
        (self.rounds[0].known, self.rounds[1].known) = (one, two);
        (self.draws[0].known, self.draws[1].known) = (first, second);
    }

    /// Shows what the card knows of each decision: regrets and sums, a row of buckets a choice.
    fn take(&self, mut show: impl FnMut(&Decision, [&[f32]; 2])) -> Result<(), DeviceError> {
        let k = self.buckets as usize;
        for (known, all) in self.decisions() {
            let [regrets, sums] = [&known.regrets, &known.sums].map(|x| x.read_f32(&self.client));
            let (regrets, sums) = (regrets?, sums?);
            for at in all {
                let cells = at.row * k..(at.row + self.shapes[at.duel].choices[at.node]) * k;
                show(&at, [&regrets[cells.clone()], &sums[cells]]);
            }
        }
        Ok(())
    }

    /// Both players learn once.
    fn pass(&mut self) {
        self.passes += 1;
        (0..2).for_each(|p| self.walk(p, LEARN, fade(self.passes)));
    }

    /// What every spot is worth to each bucket of both players, a row a spot (`Duel::worth`).
    fn worth(&self, walk: u32) -> Result<[Vec<f32>; 2], DeviceError> {
        let of = |p: usize| {
            self.walk(p, walk, [1.0; 3]);
            self.rounds[0].worth.read_f32(&self.client)
        };
        Ok([of(0)?, of(1)?])
    }
}

/// One player's row of spot `s`.
fn row(all: &[f32], s: usize, buckets: usize) -> &[f32] {
    &all[s * buckets..(s + 1) * buckets]
}

fn laid_out(spec: &TableSpec, spots: &[&Place]) -> Result<Vec<Duel>, Error> {
    let duels: Result<_, _> = spots.iter().map(|at| Duel::new(spec, at)).collect();
    Ok(duels?)
}

/// What the average strategy of each spot and the best answer to it are worth, after `passes` passes.
fn learned(duels: &[Duel], passes: u32) -> Result<[[Vec<f32>; 2]; 2], Error> {
    // A card that runs out of memory may panic, and who waits for lessons would wait for ever.
    let solved = no_panic(|| {
        let mut batch = Batch::new(duels).map_err(DeviceError::from)?;
        (0..passes).for_each(|_| batch.pass());
        Ok([batch.worth(AVERAGE)?, batch.worth(BEST)?])
    });
    solved.map_err(Error::from)
}

/// [`super::duel::worth`] of many spots of one game at once, after `passes` passes: what each is worth to every bucket of its
/// two players, and what a perfect opponent still wins on average, as a share of the pot.
pub(in crate::solve) fn worth_all(
    spec: &TableSpec,
    spots: &[&Place],
    passes: u32,
) -> Result<Vec<([Vec<f32>; 2], f64)>, Error> {
    let duels = laid_out(spec, spots)?;
    let [played, best] = learned(&duels, passes)?;
    let solved = duels.iter().zip(spots).enumerate().map(|(s, (duel, at))| {
        let of = |all: &[Vec<f32>; 2]| [0, 1].map(|p| row(&all[p], s, duel.buckets.len()).to_vec());
        let played = of(&played);
        let off = duel.loss_by(&played, &of(&best)) / f64::from(at.hand.pot());
        (played, off)
    });
    Ok(solved.collect())
}

/// The card's answer to a spot, looked at by the processor.
#[derive(Clone, Copy, Debug)]
pub struct CardGrade {
    /// What a perfect opponent wins of the pot against the card's average strategy.
    pub off: f64,
    /// By how many pots the card is wrong, in the worst bucket, about what its own strategy is worth.
    pub misread: f32,
}

/// `passes` passes of the processor, each half of them done by the card too, from what the processor knew before it: the
/// most they differ afterwards in anything either learned, in pots, spot by spot. Rounding cannot add up here, as it
/// does where each goes its own way: two ways equally good are then told apart by the last digit, and all after differs.
pub(in crate::solve) fn card_steps(
    spec: &TableSpec,
    spots: &[&Place],
    passes: u32,
) -> Result<Vec<f32>, Error> {
    let duels = walked_whole(spec, spots)?;
    let most = no_panic(|| {
        let mut batch = Batch::new(&duels).map_err(DeviceError::from)?;
        let mut most = vec![0f32; duels.len()];
        for (pass, p) in (1..=passes).flat_map(|pass| [(pass, 0), (pass, 1)]) {
            batch.put(&duels);
            batch.walk(p, LEARN, fade(pass));
            duels.iter().for_each(|d| d.learn(p, pass));
            batch.take(|at, [regrets, sums]| {
                let known = duels[at.duel].nodes[at.node].known();
                let all = known.regrets.iter().zip(regrets);
                for (x, y) in all.chain(known.sums.iter().zip(sums)) {
                    let far = (x - y).abs();
                    // What is no number must not pass for none.
                    let most = &mut most[at.duel];
                    *most = if far.is_nan() {
                        f32::INFINITY
                    } else {
                        most.max(far)
                    };
                }
            })?;
        }
        Ok(most)
    });
    let in_pots = |(far, at): (f32, &&Place)| far / at.hand.pot() as f32;
    Ok(most?.into_iter().zip(spots).map(in_pots).collect())
}

/// What the processor finds in the card's strategies after `passes` passes.
pub(in crate::solve) fn card_grades(
    spec: &TableSpec,
    spots: &[&Place],
    passes: u32,
) -> Result<Vec<CardGrade>, Error> {
    let duels = walked_whole(spec, spots)?;
    let claimed = no_panic(|| {
        let mut batch = Batch::new(&duels).map_err(DeviceError::from)?;
        (0..passes).for_each(|_| batch.pass());
        batch.take(|at, [regrets, sums]| {
            let mut known = duels[at.duel].nodes[at.node].known();
            known.regrets.copy_from_slice(regrets);
            known.sums.copy_from_slice(sums);
        })?;
        batch.worth(AVERAGE)
    });
    let claimed = claimed?;
    let grade = |(s, (duel, at)): (usize, (&Duel, &&Place))| {
        let pot = at.hand.pot() as f32;
        let (played, best) = (duel.worth(false), duel.worth(true));
        let mut misread = 0f32;
        for p in 0..2 {
            let met = duel.buckets.clear(&duel.ranges[1 - p]);
            let said = row(&claimed[p], s, met.len());
            for ((x, y), m) in said.iter().zip(&played[p]).zip(met) {
                let far = (x - y).abs() / m / pot;
                misread = if far.is_nan() {
                    f32::INFINITY
                } else {
                    misread.max(far)
                };
            }
        }
        CardGrade {
            off: duel.loss_by(&played, &best) / f64::from(pot),
            misread,
        }
    };
    Ok(duels.iter().zip(spots).enumerate().map(grade).collect())
}

/// Spots whose every way the processor walks, as the card does.
fn walked_whole(spec: &TableSpec, spots: &[&Place]) -> Result<Vec<Duel>, Error> {
    let mut duels = laid_out(spec, spots)?;
    duels.iter_mut().for_each(|d| d.skips = -1.0);
    Ok(duels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{BetAction, Hand, Street};
    use crate::solve::hand_buckets::buckets;
    use crate::solve::table::spec::{after, bets};
    use crate::solve::tree::Act;

    /// Three spots after draw 2 of three players: the small blind folded and nobody bet since; the button folded, with more
    /// chips and a strong range; and the same between two who hold little but the best and the worst, so that some ways
    /// are all but never taken and regrets there are small beside what the hands are worth.
    fn spots() -> (TableSpec, Vec<Place>) {
        let spec = TableSpec::whole_hand(3, 400, 1);
        let buckets = buckets(spec.max_draw);
        let n = buckets.len() as f32;
        let spot = |folds: usize, raise: bool, sharp: bool| {
            let mut hand = Hand::start(spec.setup.clone()).unwrap();
            while hand.street() != Street::Draw2 {
                let b = bets(&hand, &spec);
                let quiet = |b: &&BetAction| matches!(b, BetAction::Check | BetAction::Call);
                let act = if b.is_empty() {
                    Act::Draw(1)
                } else if hand.actor() == Some(folds) {
                    Act::Bet(BetAction::Fold)
                } else if raise && hand.bets_made() < 2 {
                    Act::Bet(*b.last().unwrap())
                } else {
                    Act::Bet(*b.iter().find(quiet).unwrap())
                };
                hand = after(&hand, act);
            }
            let high = |i: usize| i as f32 / n;
            let range = |t: &dyn Fn(usize) -> f32| -> Vec<f32> {
                let all: Vec<f32> = buckets
                    .share
                    .iter()
                    .enumerate()
                    .map(|(i, x)| x * t(i))
                    .collect();
                let sum: f32 = all.iter().sum();
                all.iter().map(|x| x / sum).collect()
            };
            Place {
                hand,
                ranges: if sharp {
                    vec![
                        range(&|i| high(i).powi(40)),
                        range(&|i| high(i).powi(40)),
                        range(&|i| high(i).powi(20) + (1.0 - high(i)).powi(20)),
                    ]
                } else if raise {
                    vec![range(&|_| 1.0), range(&high), range(&|_| 1.0)]
                } else {
                    vec![range(&|_| 1.0); 3]
                },
                buckets: buckets.clone(),
            }
        };
        let spots = vec![
            spot(1, false, false),
            spot(0, true, false),
            spot(0, true, true),
        ];
        (spec.clone(), spots)
    }

    /// How far two solves of one spot are from each other, in pots: for the hands held, and in the worst bucket.
    #[derive(Clone, Copy, Debug, Default)]
    struct Apart {
        held: f32,
        worst: f32,
    }

    /// The card against the processor, and the processor against itself when its ranges change by a millionth. What is equal
    /// but for rounding can be far apart in both, where a hand has two ways equally good.
    #[derive(Clone, Copy, Debug)]
    struct CardGap {
        card: Apart,
        nudged: Apart,
    }

    impl CardGap {
        /// Further off than `least` and ten times as far as the processor is from itself: no rounding does that.
        fn is_wrong(&self, least: f32) -> bool {
            self.card.worst.is_nan() || self.card.worst > least.max(10.0 * self.nudged.worst)
        }
    }

    /// How far the card is from the processor in each spot after `passes` passes of both, for the average strategy and for the
    /// best answer to it.
    fn card_gaps(spec: &TableSpec, spots: &[&Place], passes: u32) -> Result<Vec<CardGap>, Error> {
        let duels = laid_out(spec, spots)?;
        let card = learned(&duels, passes)?;
        let one = |(s, (duel, at)): (usize, (&Duel, &&Place))| -> Result<CardGap, Error> {
            // The card walks every way, and so must the processor to know the same.
            let solve = |nudge: f32| -> Result<[[Vec<f32>; 2]; 2], Error> {
                let mut d = Duel::new(spec, at).map_err(Error::from_cause)?;
                d.skips = -1.0;
                for (i, x) in d.ranges.iter_mut().flatten().enumerate() {
                    *x *= 1.0 + nudge * (i * 7919 % 13) as f32;
                }
                (1..=passes).for_each(|pass| d.pass(pass));
                Ok([d.worth(false), d.worth(true)])
            };
            let met = [1, 0].map(|other: usize| duel.buckets.clear(&duel.ranges[other]));
            let pot = at.hand.pot() as f32;
            let apart = |a: &dyn Fn(usize, usize) -> Vec<f32>, b: &[[Vec<f32>; 2]; 2]| {
                let mut out = Apart::default();
                for (walk, p) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let far = a(walk, p).into_iter().zip(&b[walk][p]).zip(&met[p]);
                    let far: Vec<f32> = far.map(|((x, y), m)| (x - y).abs() / m / pot).collect();
                    let held = far.iter().zip(&duel.ranges[p]).map(|(x, r)| x * r).sum();
                    out.held = out.held.max(held);
                    // What is no number must not pass for none.
                    for x in far {
                        out.worst = if x.is_nan() {
                            f32::INFINITY
                        } else {
                            out.worst.max(x)
                        };
                    }
                }
                out
            };
            let (plain, up, down) = (solve(0.0)?, solve(1e-7)?, solve(-1e-7)?);
            let of_card = |w: usize, p: usize| row(&card[w][p], s, met[p].len()).to_vec();
            let [up, down] = [up, down].map(|x| apart(&|w, p| x[w][p].clone(), &plain));
            Ok(CardGap {
                card: apart(&of_card, &plain),
                nudged: Apart {
                    held: up.held.max(down.held),
                    worst: up.worst.max(down.worst),
                },
            })
        };
        duels.iter().zip(spots).enumerate().map(one).collect()
    }

    fn no_card() -> bool {
        let Err(e) = device() else {
            return false;
        };
        assert!(!theta_runtime::environment::GPU_TEST.on(), "no card: {e}");
        eprintln!("skipped: no card ({e})");
        true
    }

    /// In one batch the button is in and out, so that other seats act first. Later than this, rounding grows: a processor
    /// that is given its ranges changed by a millionth ends as far from itself as a card does.
    #[test]
    fn a_card_learns_what_the_processor_learns() {
        if no_card() {
            return;
        }
        let (spec, spots) = spots();
        for gap in card_gaps(&spec, &spots.iter().collect::<Vec<_>>(), 20).unwrap() {
            assert!(!gap.is_wrong(2e-4), "{gap:?}");
        }
    }

    #[test]
    fn a_step_of_the_card_is_a_step_of_the_processor() {
        if no_card() {
            return;
        }
        let (spec, spots) = spots();
        for far in card_steps(&spec, &spots.iter().collect::<Vec<_>>(), 12).unwrap() {
            assert!(far < 1e-5, "{far} of the pot");
        }
    }

    #[test]
    fn a_batch_is_solved_well() {
        if no_card() {
            return;
        }
        let (spec, spots) = spots();
        let spots: Vec<&Place> = spots.iter().collect();
        let claimed = worth_all(&spec, &spots, 60).unwrap();
        for (grade, (_, off)) in card_grades(&spec, &spots, 60).unwrap().iter().zip(claimed) {
            assert!(grade.off < 0.012 && grade.misread < 1e-4, "{grade:?}");
            assert!((grade.off - off).abs() < 1e-4, "{grade:?}, not {off}");
        }
    }

    #[test]
    fn spots_of_another_game_are_refused() {
        let (spec, spots) = spots();
        let fewer = TableSpec {
            max_bets: 2,
            ..spec.clone()
        };
        let duels = [(&spec, 0), (&fewer, 1)].map(|(s, i)| Duel::new(s, &spots[i]).unwrap());
        assert!(!duels[0].goes_like(&duels[1]));
    }

    /// How fast: SPOTS side by side, PASSES.
    #[test]
    #[ignore = "timing"]
    fn card_times() {
        let set = |name: &str, or: u32| std::env::var(name).map_or(or, |x| x.parse().unwrap());
        let (spec, spots) = spots();
        let many: Vec<Place> = (0..set("SPOTS", 64) as usize)
            .map(|i| spots[i % 2].clone())
            .collect();
        let duels: Vec<Duel> = many.iter().map(|x| Duel::new(&spec, x).unwrap()).collect();
        let mut batch = Batch::new(&duels).unwrap();
        let passes = set("PASSES", 20);
        batch.pass();
        batch.worth(AVERAGE).unwrap();
        let at = std::time::Instant::now();
        (0..passes).for_each(|_| batch.pass());
        batch.worth(AVERAGE).unwrap();
        let took = at.elapsed().as_secs_f64();
        let each = 1000.0 * took / f64::from(passes + 1) / many.len() as f64;
        eprintln!(
            "{} spots: {each:.3} ms a spot and pass, {:.0} spots of 60 passes an hour",
            many.len(),
            3.6e6 / each / 60.0
        );
    }
}
