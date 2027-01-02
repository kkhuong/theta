//! `int-v4`: one draw for every kind of spot theta solves: two to ten players with their own ranges and stacks, a flop, turn or
//! river, chips, ICM (a table or a whole field, satellites), FGS or bounties, any ante, rake, folded players. What varies is in
//! the recipe, so a new kind is a new recipe and no new code. Integers only, as the other draws: the same number is the same
//! spot on every chip.

use theta_runtime::err;
use theta_runtime::error::Error;
use super::arrays;
use super::draw::{canonical_flops, cards_text, class_range, log_uniform, other_stack, per_combo, pick_flop, prizes, suit_perms, IntRng, TournamentV1};
use super::drawn::{Ante, Blinds, DrawInfo, Drawn, Folded, Payoff, Rake, Table, COMBO1326, MAX_PLAYERS, ANTES};
use super::mixes::Tags;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DrawV4 {
    pub version: String,
    pub seed: u64,
    /// The 169 classes from strongest to weakest.
    pub class_order: Vec<usize>,
    /// flop, turn or river.
    pub street: String,
    pub pot_bb: u64,
    /// The shortest stack behind over the pot, hundredths, log-uniform.
    pub spr_centi: [u64; 2],
    /// The other players' stacks: with this chance (permille) deeper than the shortest, by this factor (permille).
    pub deeper_permille: u64,
    pub deeper_by_permille: [u64; 2],
    /// The players in the pot, in the order they act.
    pub players: Vec<PlayerV4>,
    /// Weights: the last part of a range (from this share of its width, 1/10,000) at half, this share of classes at a random
    /// part, and in `combo_noise_permille` of the spots suits apart (int-v2's rules).
    pub mixed_from_bp: u64,
    pub noise_permille: u64,
    pub combo_noise_permille: u64,
    pub suit_offset_permille: u64,
    pub combo_jitter_permille: u64,
    /// Players who folded before the spot.
    pub folded: Vec<FoldV4>,
    pub table: TableV4,
    pub payoff: PayV4,
    pub rake: Option<RakeV4>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerV4 {
    pub seat: String,
    /// The share of hands played (1/10,000), and with which chance (permille) how much of the top is missing.
    pub width_bp: [u64; 2],
    pub capped_permille: u64,
    pub cap_bp: [u64; 2],
}

/// A folded player: folds every class but the best `plays_bp` of hands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoldV4 {
    pub seat: String,
    pub plays_bp: [u64; 2],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableV4 {
    /// Players dealt in, 2 to 10.
    pub seats: u32,
    /// (kind, size in 1/1,000 bb, share in permille), shares adding up to 1,000. The pot has the ante in it.
    pub antes_permille: Vec<(String, u64, u64)>,
    /// Small and big blind, 1/1,000 bb.
    pub blinds_milli: [u64; 2],
    /// Every seat's name in preflop order, the big blind last (payoffs that play the next hands need it).
    pub order: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PayV4 {
    /// chip, icm, fgs or bounty.
    pub kind: String,
    /// The players left at one table (their number, prizes and stacks: int-v1's shapes, satellites among them).
    pub tournament: Option<TournamentV1>,
    /// Instead: a whole field, this many players left, `paid_permille` of them paid with prizes falling as 1 / (place + 2).
    pub field: Option<FieldV4>,
    /// fgs: hands played out before ICM.
    pub depth: Option<u64>,
    /// fgs: three-way pots are played out below this depth.
    pub depth_3way: Option<u64>,
    pub bounty: Option<BountyV4>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldV4 {
    pub left: [u64; 2],
    pub paid_permille: u64,
    pub average_centi: [u64; 2],
    pub spread_permille: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BountyV4 {
    /// knockout (the same on every head) or progressive (each head its own, half of it paid).
    pub kind: String,
    /// The bounties' share of the prizes, per player left.
    pub share_permille: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RakeV4 {
    pub pct_centi: u64,
    pub cap_centi: u64,
}

impl DrawV4 {
    pub fn check(&self) -> Result<(), Error> {
        let ordered = |r: [u64; 2], max: u64| r[0] <= r[1] && r[1] <= max;
        let bad = |s: String| Err(err!("int-v4: {s}"));
        let mut seen = [false; 169];
        if self.version != "int-v4" || self.class_order.len() != 169 || !self.class_order.iter().all(|&c| c < 169 && !std::mem::replace(&mut seen[c], true)) {
            return bad("version int-v4, class_order the 169 classes once each".into());
        }
        let n = self.players.len();
        if !["flop", "turn", "river"].contains(&self.street.as_str()) || !(2..=MAX_PLAYERS).contains(&n) || self.pot_bb == 0 || self.spr_centi[0] == 0 || !ordered(self.spr_centi, 100_000) {
            return bad("street flop, turn or river; 2 to 10 players; pot_bb above 0; spr_centi 1 to 100,000".into());
        }
        if self.deeper_permille > 1000 || self.deeper_by_permille[0] < 1000 || !ordered(self.deeper_by_permille, 100_000) {
            return bad("deeper_permille at most 1,000, deeper_by_permille from 1,000".into());
        }
        if n == 2 && self.payoff.kind == "chip" && self.deeper_permille > 0 {
            return bad("two players for chips play for the smaller stack: deeper_permille 0".into());
        }
        if self.players.iter().any(|p| p.seat.is_empty() || !ordered(p.width_bp, 10_000) || !ordered(p.cap_bp, 10_000) || p.width_bp[0] == 0 || p.capped_permille > 1000) || self.folded.iter().any(|f| f.seat.is_empty() || !ordered(f.plays_bp, 9_900)) {
            return bad("a player's width_bp, cap_bp or capped_permille, or a folded player's plays_bp (at most 9,900)".into());
        }
        if self.mixed_from_bp > 10_000 || [self.noise_permille, self.combo_noise_permille].iter().any(|x| *x > 1000) || [self.suit_offset_permille, self.combo_jitter_permille].iter().any(|x| *x > 500) {
            return bad("mixed_from_bp, noise_permille, combo_noise_permille, suit_offset_permille or combo_jitter_permille".into());
        }
        let t = &self.table;
        if !(2..=MAX_PLAYERS as u32).contains(&t.seats) || n + self.folded.len() > t.seats as usize {
            return bad(format!("{} seats for {n} players in the pot and {} folded", t.seats, self.folded.len()));
        }
        if t.antes_permille.iter().map(|a| a.2).sum::<u64>() != 1000 || t.antes_permille.iter().any(|a| !ANTES.contains(&a.0.as_str()) || (a.0 == "none") != (a.1 == 0)) {
            return bad("antes_permille: none, all, bb or bb_blind_first with their sizes, shares adding up to 1,000".into());
        }
        if t.blinds_milli[1] == 0 || t.blinds_milli[0] > t.blinds_milli[1] {
            return bad(format!("blinds_milli {:?}", t.blinds_milli));
        }
        let names: Vec<&str> = self.players.iter().map(|p| p.seat.as_str()).chain(self.folded.iter().map(|f| f.seat.as_str())).collect();
        if (1..names.len()).any(|i| names[..i].contains(&names[i])) {
            return bad("a seat named twice".into());
        }
        if t.order.as_ref().is_some_and(|o| o.len() != t.seats as usize || names.iter().any(|s| !o.iter().any(|x| x == s))) {
            return bad("table.order names every seat once, the players' among them".into());
        }
        let p = &self.payoff;
        let one_table = p.tournament.is_some();
        match p.kind.as_str() {
            "chip" if !one_table && p.field.is_none() && p.depth.is_none() && p.depth_3way.is_none() && p.bounty.is_none() => {}
            "icm" if one_table != p.field.is_some() && p.depth.is_none() && p.depth_3way.is_none() && p.bounty.is_none() => {}
            "fgs" if one_table && p.field.is_none() && p.depth.is_some_and(|d| (1..=20).contains(&d)) && p.depth_3way.is_some_and(|d| d <= 20) && p.bounty.is_none() && t.order.is_some() => {}
            "bounty" if one_table && p.field.is_none() && p.depth.is_none() && p.depth_3way.is_none() && p.bounty.as_ref().is_some_and(|b| ["knockout", "progressive"].contains(&b.kind.as_str()) && b.share_permille > 0) => {}
            k => return bad(format!("payoff {k:?}: chip alone; icm with a tournament or a field; fgs with a tournament, depth, depth_3way and table.order; bounty with a tournament and the bounty")),
        }
        if let Some(x) = &p.tournament {
            if x.players[0] < n.max(3) as u64 || x.players[1] > x.top_weights.len() as u64 || x.players[0] > x.players[1] || x.top_weights.contains(&0) || x.average_centi[0] == 0 || !ordered(x.average_centi, 1_000_000) || x.spread_permille > 3000 {
                return bad("tournament: at least the players in the pot (and 3) left, a weight per place, an average stack".into());
            }
            if x.players[0] < t.seats as u64 {
                return bad(format!("tournament.players from {}, but {} are dealt in: everyone at the table is still in the tournament", x.players[0], t.seats));
            }
            let k = x.kind_permille;
            if k[0] > k[1] || k[1] > k[2] || k[2] > 1000 || x.top_weights.windows(2).any(|w| w[1] > w[0]) {
                return bad(format!("tournament: kind_permille {k:?} are thresholds, each at least the one before and at most 1,000 (final table, bubble, satellite, the rest winner-take-all), and no place pays more than a better one"));
            }
            if t.order.is_some() && x.players != [t.seats as u64; 2] {
                return bad("tournament.players must be the seats of table.order: the table is the whole field left".into());
            }
        }
        if let Some(f) = &p.field {
            if f.left[0] <= MAX_PLAYERS as u64 || !ordered(f.left, 100_000) || f.paid_permille == 0 || f.paid_permille > 1000 || f.average_centi[0] == 0 || !ordered(f.average_centi, 1_000_000) || f.spread_permille > 3000 {
                return bad("field: more than 10 players left, a share paid, an average stack".into());
            }
        }
        if self.rake.is_some() && p.kind != "chip" {
            return bad("rake goes with chips".into());
        }
        Ok(())
    }

    /// The tags must say what this draws.
    pub fn agrees(&self, t: &Tags) -> Result<(), Error> {
        let left = self.payoff.tournament.as_ref().map(|x| x.players).or(self.payoff.field.as_ref().map(|f| f.left)).map(|x| x.map(|v| v as u32));
        let same = t.pot_players as usize == self.players.len() && t.start == self.street && t.payoff == self.payoff.kind && t.table_size == self.table.seats.to_string() && t.players_left == left;
        if same { Ok(()) } else { Err(err!("tags pot_players, start, payoff, table_size and players_left must be the draw's: {}, {}, {}, {}, {left:?}", self.players.len(), self.street, self.payoff.kind, self.table.seats)) }
    }

    pub fn drawn(&self, n: u64) -> Result<Drawn, Error> {
        let mut rng = IntRng::for_spot(self.seed, n);
        let mut prov = json!({"players": []});
        // The board: a canonical flop by its count, dealt under one of the 24 suit permutations, then the later cards.
        let (flop_index, flop_total) = pick_flop(&mut rng);
        let (canonical, flop_weight) = canonical_flops()[flop_index];
        let perm = suit_perms()[rng.below(24) as usize];
        let mut board: Vec<u8> = canonical.iter().map(|&c| (c / 4) * 4 + perm[(c % 4) as usize]).collect();
        for _ in 0..["flop", "turn", "river"].iter().position(|s| *s == self.street).unwrap_or(0) {
            let left: Vec<u8> = (0..52).filter(|c| !board.contains(c)).collect();
            board.push(left[rng.below(left.len() as u64) as usize]);
        }
        // Ranges.
        let noisy = rng.below(1000) < self.combo_noise_permille;
        let mut ranges = Vec::new();
        for p in &self.players {
            let c = class_range(&mut rng, &self.class_order, p.width_bp, p.capped_permille, p.cap_bp, self.mixed_from_bp, self.noise_permille);
            let (w, noise) = per_combo(&mut rng, &c.weights, noisy.then_some([self.suit_offset_permille, self.combo_jitter_permille]));
            prov["players"].as_array_mut().expect("a list").push(json!({"width_bp": c.width_bp, "cap_bp": c.cap_bp, "class_noise": c.noise, "suit_offsets_permille": noise.map(|x| x.0)}));
            ranges.push(w);
        }
        // Stacks: one player has the shortest, any other the same or more.
        let spr_centi = log_uniform(&mut rng, self.spr_centi[0], self.spr_centi[1]);
        let short = spr_centi * self.pot_bb;
        let shortest = rng.below(self.players.len() as u64) as usize;
        let behind: Vec<u64> = (0..self.players.len())
            .map(|p| {
                let (deeper, by) = (rng.below(1000) < self.deeper_permille, rng.between(self.deeper_by_permille[0], self.deeper_by_permille[1]));
                if p != shortest && deeper { short * by / 1000 } else { short }
            })
            .collect();
        // Folded players: every class whose middle is past what they play.
        let combos = theta_preflop::hands::combos();
        let folded = self
            .folded
            .iter()
            .map(|f| {
                let plays = rng.between(f.plays_bp[0], f.plays_bp[1]) * 2 * 1326;
                let (mut w, mut cum) = (vec![0u16; 169], 0u64);
                for &c in &self.class_order {
                    let k = combos.class_combos[c].len() as u64;
                    if (2 * cum + k) * 10_000 > plays {
                        w[c] = 10_000;
                    }
                    cum += k;
                }
                Folded { seat: f.seat.clone(), range: arrays::u16s(&w) }
            })
            .collect();
        let mut x = rng.below(1000);
        let ante = self
            .table
            .antes_permille
            .iter()
            .find(|a| {
                let here = x < a.2;
                x = x.saturating_sub(a.2);
                here
            })
            .expect("shares add up to 1,000");
        let bb = |centi: u64| centi as f64 / 100.0;
        // The tournament: the players in the pot, then everyone else.
        let mut others: Vec<u64> = Vec::new();
        let mut ladder: Vec<u64> = Vec::new();
        if let Some(t) = &self.payoff.tournament {
            let left = rng.between(t.players[0], t.players[1]) as usize;
            let (kind, w) = prizes(&mut rng, t, left);
            let average = rng.between(t.average_centi[0], t.average_centi[1]);
            others = (0..left - self.players.len()).map(|_| other_stack(&mut rng, average, t.spread_permille)).collect();
            prov["tournament_kind"] = json!(kind);
            ladder = w;
        }
        if let Some(f) = &self.payoff.field {
            let left = log_uniform(&mut rng, f.left[0], f.left[1]);
            let average = rng.between(f.average_centi[0], f.average_centi[1]);
            others = (0..left - self.players.len() as u64).map(|_| other_stack(&mut rng, average, f.spread_permille)).collect();
            ladder = (0..(left * f.paid_permille / 1000).max(1)).map(|k| 1_000_000 / (k + 2)).collect();
        }
        let stacks: Vec<f64> = behind.iter().chain(&others).map(|&c| bb(c)).collect();
        let payoff = if self.payoff.kind == "chip" {
            Payoff { kind: "chip".into(), ladder: None, players_left: None, stacks_bb: None, model: None }
        } else {
            let mut model = match self.payoff.depth {
                Some(d) => json!({"model": "fgs", "payouts": ladder, "depth": d, "depth_3way": self.payoff.depth_3way}),
                None => json!({"model": "icm", "payouts": ladder}),
            };
            if let Some(b) = &self.payoff.bounty {
                // Each head's part of the bounties, in the units of the prizes (thousandths kept).
                let head = ladder.iter().sum::<u64>() * b.share_permille / stacks.len() as u64;
                let part = |x: u64| x as f64 / 1000.0;
                model["bounty"] = if b.kind == "knockout" {
                    json!({"type": "knockout", "amount": part(head)})
                } else {
                    json!({"type": "progressive", "factor": 0.5, "bounties": stacks.iter().map(|_| part(head * rng.between(500, 3000) / 1000)).collect::<Vec<_>>()})
                };
            }
            Payoff {
                kind: self.payoff.kind.clone(),
                ladder: Some(ladder.iter().map(|&w| w as f64).collect()),
                players_left: Some(stacks.len() as u32),
                stacks_bb: Some(stacks.clone()),
                model: (self.payoff.kind != "icm").then_some(model),
            }
        };
        // Every seat's stack in preflop order, where the recipe names the seats.
        let mut spare = others.iter();
        let seated: Option<(Vec<f64>, Vec<usize>)> = self.table.order.as_ref().filter(|_| self.payoff.kind != "chip").map(|o| {
            let place = |s: &str| o.iter().position(|x| x == s).expect("checked");
            let at: Vec<usize> = self.players.iter().map(|p| place(&p.seat)).collect();
            let all = (0..o.len()).map(|i| bb(at.iter().position(|&a| a == i).map_or_else(|| *spare.next().expect("a stack per seat"), |p| behind[p]))).collect();
            (all, at)
        });
        let seated: (Option<Vec<f64>>, Option<Vec<usize>>) = seated.map_or((None, None), |(a, b)| (Some(a), Some(b)));
        let suits = ['c', 'd', 'h', 's'];
        prov["combo_noise"] = json!(noisy);
        prov["shortest"] = Value::from(shortest);
        Ok(Drawn {
            board: cards_text(&board),
            canonical_board: Some(cards_text(&canonical)),
            suit_perm: Some(perm.iter().map(|&s| suits[s as usize]).collect()),
            players: self.players.iter().zip(behind).zip(ranges).map(|((p, b), r)| (p.seat.clone(), bb(b), r)).collect(),
            pot_bb: self.pot_bb as f64,
            table: Table {
                seats: Some(self.table.seats),
                ante: Ante { kind: ante.0.clone(), bb: ante.1 as f64 / 1000.0 },
                blinds: {
                    let [sb, bb] = self.table.blinds_milli.map(|x| x as f64 / 1000.0);
                    Blinds { sb, bb, dead_sb: false, straddle: None, other_dead_bb: 0.0 }
                },
                stacks_bb: seated.0,
                places: seated.1,
                moving_button: false,
            },
            folded,
            range_format: COMBO1326.into(),
            payoff,
            rake: self.rake.as_ref().map(|r| Rake { pct: r.pct_centi as f64 / 100.0, cap_bb: Some(r.cap_centi as f64 / 100.0), on_folds: true }),
            draw: DrawInfo { version: self.version.clone(), flop_index: Some(flop_index), flop_weight: Some(flop_weight), flop_total: Some(flop_total), spr_centi: Some(spr_centi), provenance: prov },
            context: None,
        })
    }
}
