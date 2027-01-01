//! What a decision looks like to the players at it.

use super::super::hand_buckets::BadugiHandBuckets;
use super::spec::{bets, Crowd, Pots, TableSpec};
use crate::rules::{Hand, Phase, Street};
use crate::MAX_PLAYERS;

/// Stands for nothing in a [`View`].
const NOTHING: u8 = 9;
/// What one card on the draw before the latest adds to [`Seen::In::drew`], which is at most [`NOTHING`] without.
const EARLIER: u8 = 10;

/// A seat as the others see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Seen {
    /// No such seat, or folded.
    Gone,
    In {
        /// Chips put in this round. In a crowd looked at less closely: bets to pay for the player to act, and for the
        /// others 1 if they owe any.
        put: u32,
        acted: bool,
        /// Cards drawn on the latest draw.
        drew: u8,
        all_in: bool,
        /// Chips it had when the round began, as far as they can still be bet: lines that leave more or less behind
        /// are not alike. Stacks no betting can use up all look the same.
        behind: u32,
    },
}

/// What a decision looks like: lines that look alike share a strategy. Seats count from the button.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct View {
    pub left: u8,
    pub draw: bool,
    pub actor: u8,
    /// Which bets are allowed, one bit each.
    pub bets: u8,
    /// Bets made this round, where the seats do not show it.
    made: u8,
    pub pot: u32,
    bettor: u8,
    pub seats: [Seen; MAX_PLAYERS],
}

impl View {
    /// At a draw, the cards each bucket's draw throws.
    pub fn throws<'a>(&self, buckets: &'a BadugiHandBuckets) -> Option<&'a [u8]> {
        self.draw.then(|| &buckets.count[self.left as usize][..])
    }
}

/// The seats of a [`View`], and the place in it of every player still in the hand.
struct Seats {
    places: [u8; MAX_PLAYERS],
    seen: [Seen; MAX_PLAYERS],
    /// Three or more players looked at less closely.
    crowded: bool,
}

impl Seats {
    fn of(h: &Hand, spec: &TableSpec) -> Seats {
        let n = h.n();
        let draw = h.phase() == Phase::Drawing;
        let round = h.street().index();
        // From the first to act after a draw round to the button.
        let live: Vec<usize> = (1..=n)
            .map(|i| (h.button() + i) % n)
            .filter(|&s| !h.folded(s))
            .collect();
        let crowded = spec.crowd == Crowd::Grouped && live.len() > 2;
        let detail = spec.detail(live.len());
        let to_come = Street::ALL[round + usize::from(draw)..]
            .iter()
            .map(|&s| h.stakes().bet(s))
            .sum::<u32>()
            * u32::from(spec.max_bets);
        let owes = |s: usize, put: u32| {
            let chips = h.bet_to().saturating_sub(put);
            // The player to act sees the price, in bets; of the others, whether they still have one to pay.
            if h.actor() == Some(s) {
                chips.div_ceil(h.stakes().bet(h.street()))
            } else {
                u32::from(chips > 0)
            }
        };
        let most = if live.len() > 4 && h.street() != Street::PreDraw {
            1
        } else {
            2
        };
        let look = |s: usize| {
            let put = if draw { 0 } else { h.street_put(s) };
            let drew = match (draw, round) {
                (true, _) if h.has_acted(s) => h.draw_count(s, round),
                (false, 1..) => h.draw_count(s, round - 1),
                _ => NOTHING,
            };
            // The draws before it, a base-5 digit each above the latest count.
            let latest = round + usize::from(draw);
            let (earlier, _) = (2..=1 + usize::from(detail.earlier_draws))
                .filter_map(|back| latest.checked_sub(back))
                .fold((0, EARLIER), |(sum, unit), d| {
                    (sum + unit * (1 + h.draw_count(s, d)), unit * 5)
                });
            Seen::In {
                put: if crowded && !draw { owes(s, put) } else { put },
                acted: h.has_acted(s),
                drew: if crowded && drew != NOTHING {
                    drew.min(most)
                } else {
                    drew
                } + earlier,
                all_in: h.stacks()[s] == 0,
                behind: (h.stacks()[s] + put).min(to_come),
            }
        };
        let mut out = Seats {
            places: [NOTHING; MAX_PLAYERS],
            seen: [Seen::Gone; MAX_PLAYERS],
            crowded,
        };
        let mut order: Vec<(usize, Seen)> = live.into_iter().map(|s| (s, look(s))).collect();
        let by_order = crowded && h.street() != Street::PreDraw;
        if by_order && order.len() > 3 {
            // The player to act stays in place; the others line up by what they did.
            let me = order.iter().position(|x| Some(x.0) == h.actor());
            let actor = me.map(|m| order.remove(m));
            order.sort_by_key(|x| x.1);
            if let (Some(m), Some(a)) = (me, actor) {
                order.insert(m, a);
            }
        }
        for (i, (s, seen)) in order.into_iter().enumerate() {
            let place = if by_order {
                i
            } else {
                (s + n - h.button()) % n
            };
            out.places[s] = place as u8;
            out.seen[place] = seen;
        }
        out
    }
}

/// Where player `p` sits in the view of `h`.
pub(super) fn place(h: &Hand, spec: &TableSpec, p: usize) -> usize {
    Seats::of(h, spec).places[p] as usize
}

impl View {
    pub fn of(h: &Hand, spec: &TableSpec) -> Option<View> {
        let actor = h.actor()?;
        let Seats {
            places,
            seen,
            crowded,
        } = Seats::of(h, spec);
        let draw = h.phase() == Phase::Drawing;
        let round = h.street().index();
        // Chips of this round still show at the seats, but for those who folded.
        let before = h.pot()
            - if draw {
                0
            } else {
                (0..h.n())
                    .filter(|&s| !h.folded(s))
                    .map(|s| h.street_put(s))
                    .sum()
            };
        let past = if draw {
            Some(round)
        } else {
            round.checked_sub(1)
        };
        let detail = spec.detail((0..h.n()).filter(|&s| !h.folded(s)).count());
        let bettor = past
            .filter(|_| detail.bettor)
            .and_then(|r| h.bettor(Street::ALL[r]))
            .filter(|&s| !h.folded(s));
        Some(View {
            left: h.street().draws_left() as u8,
            draw,
            actor: places[actor],
            made: if crowded && !draw { h.bets_made() } else { 0 },
            bets: bets(h, spec).iter().fold(0, |m, &b| m | 1 << b as u8),
            pot: match detail.pots {
                Pots::Exact => before,
                Pots::Steps(percent) => {
                    let blinds = before.max(1) as f64 / h.stakes().big_blind() as f64;
                    (blinds.max(1.0).ln() / (1.0 + percent as f64 / 100.0).ln()).round() as u32
                }
            },
            bettor: bettor.map_or(NOTHING, |s| places[s]),
            seats: seen,
        })
    }
}

/// Bytes of a [`View`] in a file.
pub(super) const VIEW_BYTES: usize = HEAD_BYTES + SEAT_BYTES * MAX_PLAYERS;
const HEAD_BYTES: usize = 10;
const SEAT_BYTES: usize = 12;

impl View {
    pub fn to_bytes(self) -> [u8; VIEW_BYTES] {
        let mut out = [0u8; VIEW_BYTES];
        let (head, seats) = out.split_at_mut(HEAD_BYTES);
        head[..6].copy_from_slice(&[
            self.left,
            u8::from(self.draw),
            self.actor,
            self.bets,
            self.made,
            self.bettor,
        ]);
        head[6..].copy_from_slice(&self.pot.to_le_bytes());
        for (o, s) in seats
            .as_chunks_mut::<SEAT_BYTES>()
            .0
            .iter_mut()
            .zip(self.seats)
        {
            if let Seen::In {
                put,
                acted,
                drew,
                all_in,
                behind,
            } = s
            {
                o[..4].copy_from_slice(&[1, u8::from(acted), drew, u8::from(all_in)]);
                o[4..8].copy_from_slice(&put.to_le_bytes());
                o[8..].copy_from_slice(&behind.to_le_bytes());
            }
        }
        out
    }

    pub fn from_bytes(b: &[u8; VIEW_BYTES]) -> View {
        let word =
            |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let seat = |s: usize| {
            let b = &b[HEAD_BYTES + SEAT_BYTES * s..];
            if b[0] == 0 {
                Seen::Gone
            } else {
                Seen::In {
                    put: word(b, 4),
                    acted: b[1] != 0,
                    drew: b[2],
                    all_in: b[3] != 0,
                    behind: word(b, 8),
                }
            }
        };
        View {
            left: b[0],
            draw: b[1] != 0,
            actor: b[2],
            bets: b[3],
            made: b[4],
            bettor: b[5],
            pot: word(b, 6),
            seats: std::array::from_fn(seat),
        }
    }
}
