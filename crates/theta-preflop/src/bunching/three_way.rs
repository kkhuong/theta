//! What the folded players do to a three-way showdown: measured against the ranges that are in it, on deals drawn once.
//!
//! For one player of the showdown and each class `x` of theirs: how the 13 orders of finish shift when the folders' cards
//! are counted. A deal is the two others' hands (drawn from their ranges as they are) and a board; it counts
//! `prod_j P(folder j folds | the 11 cards seen are dead) / P(j folds)` times as often as with nobody's folded cards, and
//! [`FolderModel`]'s sums give each factor exactly by inclusion and exclusion: no folder is dealt. The shares of the orders
//! with and without that weight come from the SAME deals and only their difference is used ([`Shift::share`]), so the noise is
//! that of the weight's spread, not that of the showdown.
//!
//! Two folders never hold the same card either, which the product does not know: a card is dead in none of their hands with probability
//! `1 - sum_j q_j`, not `prod_j (1 - q_j)`, so each card seen brings the ratio of the two ([`beside_each_other`]).
//! Without it a twentieth of the shift was missing where five folders play many hands. How many deals are made follows from how far
//! their weights spread ([`NOISE`]): few behind tight folders, many behind wide ones. The deals are fixed: the boards and the places in the
//! ranges are made from the deal's number, so the same ranges give the same numbers on every machine, and ranges that moved
//! a little give the same deals but for a few.

use super::FolderModel;
use crate::betting::OUTCOMES_3WAY;
use crate::eval::evaluate;
use crate::hands::{class_of_cards, combo_index, combos, NUM_CLASSES, NUM_COMBOS};
use std::sync::OnceLock;

const N: usize = NUM_CLASSES;
/// Orders of finish.
const ORDERS: usize = OUTCOMES_3WAY.len();
/// The boards of the deals.
const BOARDS: usize = 4096;
/// Deals tried between two looks at whether they are enough.
const STEP: usize = 1024;
/// Enough: the spread of the deals' weights over the root of their number is below this. A share of the pot is then known to about half of it.
pub const NOISE: f64 = 0.0011;
/// Deals tried at most for each player looked at; about three in five have no card twice.
const MOST: usize = 24 * BOARDS;

/// What the folders do to one player's side of a three-way showdown.
#[derive(Debug, Clone, PartialEq)]
pub struct Shift {
    /// `[class * 13 + order]`: what is added to the share of each order of finish (a class's add up to nothing).
    pub share: Vec<f64>,
    /// How often each class is here with the folders' cards counted, against without (known up to one factor for all).
    pub often: Vec<f64>,
    /// The deals it is made from.
    pub deals: usize,
}

/// xorshift64*, for the boards.
fn draw(state: &mut u64) -> u64 {
    *state ^= *state >> 12;
    *state ^= *state << 25;
    *state ^= *state >> 27;
    state.wrapping_mul(0x2545_F491_4F6C_DD1D)
}

struct Board {
    cards: [u8; 5],
    set: u64,
    /// The strength of every hand on it ([`combo_index`]; a hand with a card of the board has none that is read).
    strength: Vec<i16>,
}

/// The boards, their hands ranked once.
fn boards() -> &'static [Board] {
    static B: OnceLock<Vec<Board>> = OnceLock::new();
    B.get_or_init(|| {
        let hands = combos();
        let mut state = 0x9E37_79B9_7F4A_7C15;
        (0..BOARDS)
            .map(|_| {
                let (mut cards, mut set) = ([0u8; 5], 0u64);
                for c in &mut cards {
                    *c = loop {
                        let c = (((draw(&mut state) >> 32) * 52) >> 32) as u8;
                        if set >> c & 1 == 0 {
                            break c;
                        }
                    };
                    set |= 1 << *c;
                }
                let strength = hands.cards.iter().map(|&h| if h & set == 0 { evaluate(set | h) } else { 0 }).collect();
                Board { cards, set, strength }
            })
            .collect()
    })
}

/// Bytes of the boards, once they are made.
pub fn boards_bytes() -> usize {
    BOARDS * (NUM_COMBOS * 2 + std::mem::size_of::<Board>())
}

/// The hands of a class that are left, by the suits left of its two ranks.
struct Left {
    count: u32,
    /// The suits of the higher and the lower card.
    suits: [(u8, u8); 12],
}

/// `[kind][suits left of the higher rank * 16 + of the lower]`, `kind` 0 a pair, 1 suited, 2 offsuit.
fn left() -> &'static [Vec<Left>; 3] {
    static L: OnceLock<[Vec<Left>; 3]> = OnceLock::new();
    L.get_or_init(|| {
        std::array::from_fn(|kind| {
            (0..256usize)
                .map(|m| {
                    let mut l = Left { count: 0, suits: [(0, 0); 12] };
                    for (a, b) in (0..4u8).flat_map(|a| (0..4u8).map(move |b| (a, b))) {
                        let fits = match kind {
                            0 => a > b,
                            1 => a == b,
                            _ => a != b,
                        };
                        if fits && m >> (4 + a) & 1 == 1 && m >> b & 1 == 1 {
                            l.suits[l.count as usize] = (a, b);
                            l.count += 1;
                        }
                    }
                    l
                })
                .collect()
        })
    })
}

/// The ranks and the kind of each class.
fn shapes() -> [(u8, u8, u8); N] {
    std::array::from_fn(|x| {
        let (row, col) = (x / 13, x % 13);
        let kind = if row == col { 0 } else { u8::from(row < col) + 1 };
        (row.max(col) as u8, row.min(col) as u8, kind)
    })
}

/// Folders worked on side by side; more go into another set of as many.
const LANES: usize = 8;
type Lanes = [f32; LANES];

/// Up to [`LANES`] folders, card by card; a lane without a folder brings a factor of 1.
struct Cards {
    /// `phi[c][d]`: how often each folds the hand of cards `c` and `d`.
    phi: Vec<[Lanes; 52]>,
    /// The same by class.
    class: [Lanes; N],
    /// Folded hands with card `c`.
    with: [Lanes; 52],
    total: Lanes,
    /// Turns the folded hands left into `P(folds | dead) / P(folds)`.
    scale: Lanes,
}

impl Cards {
    fn new(folders: &[FolderModel]) -> Self {
        let lanes = |of: &dyn Fn(&FolderModel) -> f64, none: f32| -> Lanes { std::array::from_fn(|l| folders.get(l).map_or(none, |f| of(f) as f32)) };
        Cards {
            phi: (0..52u8)
                .map(|c| std::array::from_fn(|d| if c as usize == d { [0.0; LANES] } else { lanes(&|f| f.phi[class_of_cards(c, d as u8)], 0.0) }))
                .collect(),
            class: std::array::from_fn(|x| lanes(&|f| f.phi[x], 0.0)),
            with: std::array::from_fn(|c| lanes(&|f| f.card[c / 4], 0.0)),
            total: lanes(&|f| f.total, 1.0),
            // 41 cards are left beside the 11 seen.
            scale: lanes(&|f| 1326.0 / (820.0 * f.total), 1.0),
        }
    }

    /// `weight[x]` times `prod_j P(folder j folds | the cards seen and those of x are dead) / P(j folds)`, `x` holding `h1[x]` and `h2[x]`.
    fn weigh(&self, seen: &[u8; 9], h1: &[u8; N], h2: &[u8; N], weight: &mut [f32; N]) {
        // Folded hands of each card with one of those seen, then: of each card with none of them.
        let mut hold = [[0.0f32; LANES]; 52];
        for &c in seen {
            for (h, p) in hold.iter_mut().zip(&self.phi[c as usize]) {
                for l in 0..LANES {
                    h[l] += p[l];
                }
            }
        }
        let mut base = self.total;
        for &c in seen {
            for l in 0..LANES {
                base[l] += hold[c as usize][l] / 2.0 - self.with[c as usize][l];
            }
        }
        for (h, w) in hold.iter_mut().zip(&self.with) {
            for l in 0..LANES {
                h[l] = w[l] - h[l];
            }
        }
        for x in 0..N {
            let (c, d, both) = (&hold[h1[x] as usize], &hold[h2[x] as usize], &self.class[x]);
            let mut left = [0.0f32; LANES];
            for l in 0..LANES {
                left[l] = (base[l] - c[l] - d[l] + both[l]).max(0.0) * self.scale[l];
            }
            let half: [f32; LANES / 2] = std::array::from_fn(|l| left[l] * left[l + LANES / 2]);
            weight[x] *= half.iter().product::<f32>();
        }
    }
}

/// What a card of each rank among those seen counts for beside the product over the folders: how likely none of them holds it when no two of them hold the
/// same card, over the product of their own likelihoods. `q_j`, how often folder `j` holds it, is then of a range in which a hand counts by the share of
/// its two ranks that the others leave, which depends on theirs in turn (the fixed point, by a few rounds). One folder: 1.
fn beside_each_other(folders: &[FolderModel]) -> [f64; 13] {
    let holds = |f: &[FolderModel]| f.iter().map(|f| std::array::from_fn(|r| f.holds(r))).collect::<Vec<[f64; 13]>>();
    let alone = holds(folders);
    let mut now = alone.clone();
    for _ in 0..6 {
        let weighed: Vec<FolderModel> = (0..folders.len())
            .map(|j| {
                let left: [f64; 13] = std::array::from_fn(|r| (1.0 - (0..folders.len()).filter(|&i| i != j).map(|i| now[i][r]).sum::<f64>()).max(0.0));
                let phi: Vec<f64> = folders[j].phi.iter().enumerate().map(|(x, p)| p * left[x / 13] * left[x % 13]).collect();
                FolderModel::new(&phi)
            })
            .collect();
        now = holds(&weighed);
    }
    std::array::from_fn(|r| {
        let none = (1.0 - now.iter().map(|q| q[r]).sum::<f64>()).max(0.0);
        let each: f64 = alone.iter().map(|q| 1.0 - q[r]).product();
        if each > 0.0 { none / each } else { 0.0 }
    })
}

/// A range to draw hands from: the place a number from 0 to 1 falls on.
struct Drawn(Vec<f64>);

impl Drawn {
    /// `None`: nothing is in it.
    fn new(range: &[f64]) -> Option<Self> {
        let hands = combos();
        let mut sum = 0.0;
        let mut upto = Vec::with_capacity(NUM_COMBOS);
        for (x, of_class) in hands.class_combos.iter().enumerate() {
            for _ in of_class {
                sum += range[x].max(0.0);
                upto.push(sum);
            }
        }
        (sum > 0.0).then(|| Drawn(upto.iter().map(|v| v / sum).collect()))
    }

    fn at(&self, u: f64, order: &[u16]) -> usize {
        order[self.0.partition_point(|&v| v <= u).min(NUM_COMBOS - 1)] as usize
    }
}

/// The hands class by class, as [`Drawn`] counts them.
fn by_class() -> &'static [u16] {
    static O: OnceLock<Vec<u16>> = OnceLock::new();
    O.get_or_init(|| combos().class_combos.iter().flatten().copied().collect())
}

/// `order[a][b][c]` of three comparisons (0 less, 1 the same, 2 more: first with second, first with third, second with third).
fn orders() -> &'static [[[u8; 3]; 3]; 3] {
    static O: OnceLock<[[[u8; 3]; 3]; 3]> = OnceLock::new();
    O.get_or_init(|| {
        let mut out = [[[0; 3]; 3]; 3];
        for (k, o) in OUTCOMES_3WAY.iter().enumerate() {
            // A smaller place is a stronger hand.
            let c = |a: u8, b: u8| 1 + usize::from(a < b) - usize::from(a > b);
            out[c(o[0], o[1])][c(o[0], o[2])][c(o[1], o[2])] = k as u8;
        }
        out
    })
}

#[inline(always)]
fn compare(a: i16, b: i16) -> usize {
    1 + usize::from(a > b) - usize::from(a < b)
}

/// How the folders shift the orders of finish for every class of the player at `local` (0 to 2) of a three-way showdown with
/// ranges `ranges` (theirs is not read), to `noise` ([`NOISE`]: as finely as it is ever needed). `None`: nothing to count, as nobody folded or one of the others
/// is never here.
pub fn measure(local: usize, ranges: [&[f64]; 3], folders: &[FolderModel], noise: f64) -> Option<Shift> {
    let folders: Vec<FolderModel> = folders.iter().filter(|f| f.folds()).cloned().collect();
    let beside = beside_each_other(&folders).map(|v| v as f32);
    let folders: Vec<Cards> = folders.chunks(LANES).map(Cards::new).collect();
    if folders.is_empty() {
        return None;
    }
    let others: [usize; 2] = [[1, 2], [0, 2], [0, 1]][local];
    let (first, second) = (Drawn::new(ranges[others[0]])?, Drawn::new(ranges[others[1]])?);
    let (hands, by_class, orders, left, shapes, boards) = (combos(), by_class(), orders(), left(), shapes(), boards());
    let mut plain = vec![[0.0f64; ORDERS]; N];
    let mut with = vec![[0.0f64; ORDERS]; N];
    let (mut h1, mut h2) = ([0u8; N], [0u8; N]);
    let mut count = [0.0f32; N];
    let mut weight = [0.0f32; N];
    // Deals kept; their weights squared, over the hands they were made for.
    let (mut kept, mut squares) = (0, 0.0f64);
    for deal in 0..MOST {
        if deal % STEP == 0 && kept > STEP / 2 {
            // How far the weights of one class spread: what sets its classes apart is no noise.
            let (mut n, mut sum, mut between) = (0.0, 0.0, 0.0);
            for (p, w) in plain.iter().zip(&with) {
                let (p, w) = (p.iter().sum::<f64>(), w.iter().sum::<f64>());
                if p > 0.0 {
                    (n, sum, between) = (n + p, sum + w, between + w * w / p);
                }
            }
            if (squares - between) * n <= (noise * sum).powi(2) * kept as f64 {
                break;
            }
        }
        // Evenly spread over the square, whatever the number of deals (the plastic number's two powers).
        let place = |by: f64| ((deal as f64 + 0.5) * by).fract();
        let a = first.at(place(0.754_877_666_246_692_8), by_class);
        let b = second.at(place(0.569_840_290_998_053_3), by_class);
        let board = &boards[deal % BOARDS];
        let (ca, cb) = (hands.cards[a], hands.cards[b]);
        if ca & cb != 0 || (ca | cb) & board.set != 0 {
            continue;
        }
        let dead = !(ca | cb | board.set);
        let mut roll = (deal as u32).wrapping_mul(0x9E37_79B1);
        for (x, &(hi, lo, kind)) in shapes.iter().enumerate() {
            let suits = |r: u8| (dead >> (4 * r) & 15) as usize;
            let l = &left[kind as usize][suits(hi) * 16 + suits(lo)];
            roll = roll.wrapping_mul(0x0019_660D).wrapping_add(0x3C6E_F35F);
            let (s1, s2) = l.suits[(((roll >> 16) * l.count) >> 16) as usize];
            (h1[x], h2[x]) = (4 * hi + s1, 4 * lo + s2);
            count[x] = l.count as f32;
        }
        let seen = [hands.high[a], hands.low[a], hands.high[b], hands.low[b], board.cards[0], board.cards[1], board.cards[2], board.cards[3], board.cards[4]];
        let shared: f32 = seen.iter().map(|&c| beside[c as usize / 4]).product();
        for x in 0..N {
            weight[x] = count[x] * shared * beside[shapes[x].0 as usize] * beside[shapes[x].1 as usize];
        }
        for f in &folders {
            f.weigh(&seen, &h1, &h2, &mut weight);
        }
        kept += 1;
        for (c, w) in count.iter().zip(&weight).filter(|x| *x.0 > 0.0) {
            squares += f64::from(w * w / c);
        }
        let (sa, sb) = (board.strength[a], board.strength[b]);
        let between = compare(sa, sb);
        for x in 0..N {
            if count[x] == 0.0 {
                continue;
            }
            let s = board.strength[combo_index(h1[x], h2[x])];
            let (to_a, to_b) = (compare(s, sa), compare(s, sb));
            // The comparisons in the seats' order.
            let k = match local {
                0 => orders[to_a][to_b][between],
                1 => orders[2 - to_a][between][to_b],
                _ => orders[between][2 - to_a][2 - to_b],
            } as usize;
            plain[x][k] += f64::from(count[x]);
            with[x][k] += f64::from(weight[x]);
        }
    }
    let mut shift = Shift { share: vec![0.0; N * ORDERS], often: vec![1.0; N], deals: kept };
    for x in 0..N {
        let (p, w) = (plain[x].iter().sum::<f64>(), with[x].iter().sum::<f64>());
        if p > 0.0 && w > 0.0 {
            shift.often[x] = w / p;
            for k in 0..ORDERS {
                shift.share[x * ORDERS + k] = with[x][k] / w - plain[x][k] / p;
            }
        }
    }
    Some(shift)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hands::class_index;
    use crate::preflop3::{self, Order};
    use crate::compat::Compat;

    /// The folds, the jam and the call of the spot of results/bunching_3way_2026-12-22.
    fn spot() -> (Vec<FolderModel>, Vec<f64>, Vec<f64>) {
        let mut rows = include_str!("ranges_8max_20bb.txt").lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').map(|v| v.parse::<f64>().unwrap() / 1e4).collect::<Vec<_>>());
        let folds = rows.by_ref().take(5).map(|f| FolderModel::new(&f)).collect();
        (folds, rows.next().unwrap(), rows.next().unwrap())
    }

    /// The big blind's share of the pot against the CO's jam and the BTN's call: the numbers of that note's Monte Carlo, which dealt every folder's cards
    /// (standard error 0.0004); the plain table is up to 0.008 away.
    #[test]
    fn the_monte_carlo_that_deals_the_folders() {
        let (folds, jam, call) = spot();
        let all = vec![1.0; N];
        let shift = measure(2, [&jam, &call, &all], &folds, NOISE).unwrap();
        let table = preflop3::table(Compat::Fixed).unwrap();
        for (hand, dealt) in [("TT", 0.3895), ("AKo", 0.3833), ("76s", 0.2598), ("22", 0.2499)] {
            let x = class_index(hand).unwrap();
            let mut row = [0.0; ORDERS];
            for (a, ra) in jam.iter().enumerate() {
                for (b, rb) in call.iter().enumerate().filter(|r| ra * r.1 > 0.0) {
                    table.add_results(x, a, b, &mut row, ra * rb);
                }
            }
            let sum: f64 = row.iter().sum();
            let share: f64 = (0..ORDERS)
                .filter(|&k| OUTCOMES_3WAY[k][2] == 1)
                .map(|k| (row[Order::P312.map()[k]] / sum + shift.share[x * ORDERS + k]) / OUTCOMES_3WAY[k].iter().filter(|&&p| p == 1).count() as f64)
                .sum();
            assert!((share - dealt).abs() < 0.0015, "{hand}: {share:.4} for {dealt}");
        }
    }

    /// A folder who folds every hand alike says nothing of the cards left; nobody who folded, or nobody to meet: nothing to measure.
    #[test]
    fn nothing_to_count() {
        let (folds, jam, call) = spot();
        let ranges = [&jam[..], &call[..], &jam[..]];
        assert!(measure(0, ranges, &[], NOISE).is_none());
        assert!(measure(0, [&jam, &[0.0; N], &jam], &folds, NOISE).is_none());
        for local in 0..3 {
            let any = measure(local, ranges, &[FolderModel::new(&[0.7; N]), FolderModel::new(&[1.0; N])], NOISE).unwrap();
            assert!(any.share.iter().all(|s| s.abs() < 1e-5) && any.often.iter().all(|o| (o - any.often[0]).abs() < 1e-5));
            // Fewer deals where less is to be learnt; every class's shares add up to nothing.
            let real = measure(local, ranges, &folds, NOISE).unwrap();
            assert!(any.deals < real.deals && real.share.chunks(ORDERS).all(|c| c.iter().sum::<f64>().abs() < 1e-12));
        }
    }

    /// The weight of a deal is each folder's chance to fold, counted hand by hand over the 41 cards left.
    #[test]
    fn the_weight_is_the_count_of_the_hands_left() {
        let (folds, ..) = spot();
        let seen = [0u8, 13, 22, 24, 31, 35, 40, 46, 51];
        let shapes = shapes();
        let free = |r: u8, not: u8| (0..4).map(|s| 4 * r + s).find(|c| !seen.contains(c) && *c != not).unwrap();
        // (Of whatever class: only the cards count, so the class is read off them.)
        let mut h1 = [0u8; N];
        let mut h2 = [0u8; N];
        for x in 0..N {
            h1[x] = free(shapes[x].0, 99);
            h2[x] = (0..4).map(|s| 4 * shapes[x].1 + s).find(|&c| !seen.contains(&c) && c != h1[x] && class_of_cards(h1[x], c) == x).unwrap_or(h1[x]);
        }
        let mut weight = [1.0f32; N];
        folds.chunks(LANES).for_each(|f| Cards::new(f).weigh(&seen, &h1, &h2, &mut weight));
        let hands = combos();
        for x in (0..N).filter(|&x| h1[x] != h2[x]) {
            let dead = seen.iter().chain([&h1[x], &h2[x]]).fold(0u64, |d, c| d | 1 << c);
            let counted: f64 = folds.iter().map(|f| {
                let of = |dead: u64| (0..NUM_COMBOS).filter(|&c| hands.cards[c] & dead == 0).map(|c| f.phi[hands.class[c] as usize]).sum::<f64>();
                of(dead) / 820.0 / (of(0) / 1326.0)
            }).product();
            assert!((f64::from(weight[x]) - counted).abs() < 1e-4 * counted, "class {x}: {} for {counted}", weight[x]);
        }
        // One folder shares no cards with another; five leave the ranks they fold less often to hold.
        assert!(beside_each_other(&folds[..1]).iter().all(|b| (b - 1.0).abs() < 1e-12));
        let b = beside_each_other(&folds);
        assert!(b[0] < b[12], "a deuce {} and an ace {}", b[0], b[12]);
    }
}
