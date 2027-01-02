//! What the choices of one hand win, by playing each of them out many times: at any decision of any table.
//!
//! The others hold what the line leaves them, each dealt in turn from its range, and everyone goes on by the strategy. A
//! count to the end ([`super::rest`]) is exact where it can be made; this costs the same everywhere and says how sure it is.

use super::super::error::SolveError;
use super::super::side_by_side::numbered;
use super::super::spot::{apply, Choice};
use super::super::stop::go_on;
use super::super::tree::Act;
use super::rest::Place;
use super::strategy::{act_on, play, Player, TableStrategy};
use crate::hands::combos;
use crate::hands::draw_value::Rng;
use crate::rules::Hand;
use crate::MAX_PLAYERS;
use theta_cards::cards::Card;

/// Hands played on one thread between two looks whether somebody still waits.
const AT_ONCE: usize = 250;
/// Deals tried for one in which nobody holds another's card: of six whole ranges one in 285 is such a deal, and one that is
/// never found leaves the decision unjudged.
const DEALS: usize = 200_000;

/// One choice of a hand, and what it wins.
#[derive(Clone, Copy, Debug)]
pub struct Tried {
    /// A draw is a mask over the cards of the hand.
    pub act: Act,
    /// How often the strategy does it.
    pub chance: f64,
    /// Chips from here on, on average: folding is 0.
    pub wins: f64,
    /// The standard error of `wins`.
    pub wins_error: f64,
    /// The standard error of the gap to the best choice: smaller, as all choices meet the same cards.
    pub error: f64,
}

/// The choices of a hand, and whether the strategy itself ever comes here with it.
#[derive(Clone, Debug)]
pub struct AllTried {
    pub choices: Vec<Tried>,
    /// It does, not less than one time in [`SELDOM`] that it is dealt. Where it does not it has hardly learned to go on
    /// from here with this hand, and every choice may be worth more than is said.
    pub known: bool,
}

/// See [`AllTried::known`].
const SELDOM: f32 = 50.0;

/// The hands a player can hold, to deal from.
struct Held {
    seat: usize,
    /// Running sums of the range by bucket.
    upto: Vec<f64>,
}

/// Deals a decision anew: the hand asked about to the player to act, and to the others what the line leaves them.
struct Dealer {
    now: Hand,
    me: usize,
    hole: [Card; 4],
    thrown: u64,
    others: Vec<Held>,
    /// The hands of each bucket.
    hands: Vec<Vec<u32>>,
}

impl Dealer {
    fn of(place: &Place, now: Hand, me: usize, hole: [Card; 4], thrown: u64) -> Dealer {
        let others = (0..now.n())
            .filter(|&seat| seat != me && !now.folded(seat))
            .map(|seat| {
                let mut sum = 0.0;
                let upto = place.ranges[seat].iter().map(|&share| {
                    sum += f64::from(share);
                    sum
                });
                Held {
                    seat,
                    upto: upto.collect(),
                }
            })
            .collect();
        let mut hands = vec![Vec::new(); place.buckets.len()];
        for (i, &bucket) in place.buckets.labels.of.iter().enumerate() {
            hands[bucket as usize].push(i as u32);
        }
        Dealer {
            now,
            me,
            hole,
            thrown,
            others,
            hands,
        }
    }

    /// None where no deal is found in which nobody holds another's card, or one that was thrown.
    fn deal(&self, rng: &mut Rng) -> Option<Hand> {
        let mine = self
            .hole
            .iter()
            .fold(self.thrown, |mask, &card| mask | 1 << card);
        (0..DEALS).find_map(|_| {
            let (mut holes, mut used) = ([None; MAX_PLAYERS], mine);
            holes[self.me] = Some(self.hole);
            for other in &self.others {
                let point = rng.unit() * other.upto.last()?;
                let bucket = other.upto.partition_point(|&sum| sum <= point);
                let of = self.hands.get(bucket)?;
                let hand = &combos()[of[rng.below(of.len())] as usize];
                if hand.mask & used != 0 {
                    return None;
                }
                used |= hand.mask;
                holes[other.seat] = Some(hand.cards);
            }
            let holes = &holes[..self.now.n()];
            Some(self.now.redealt(holes, self.thrown, rng.next()))
        })
    }
}

/// What the choices won, each time with the same cards for all of them.
struct Sums {
    n: f64,
    wins: Vec<f64>,
    /// By each pair of choices, the sum of the products.
    products: Vec<f64>,
}

impl Sums {
    fn of(choices: usize) -> Sums {
        Sums {
            n: 0.0,
            wins: vec![0.0; choices],
            products: vec![0.0; choices * choices],
        }
    }

    fn add(&mut self, wins: &[f64]) {
        self.n += 1.0;
        self.wins
            .iter_mut()
            .zip(wins)
            .for_each(|(sum, more)| *sum += more);
        let pairs = wins
            .iter()
            .flat_map(|sum| wins.iter().map(move |more| sum * more));
        self.products
            .iter_mut()
            .zip(pairs)
            .for_each(|(sum, more)| *sum += more);
    }

    fn join(&mut self, other: &Sums) {
        self.n += other.n;
        self.wins
            .iter_mut()
            .zip(&other.wins)
            .for_each(|(sum, more)| *sum += more);
        self.products
            .iter_mut()
            .zip(&other.products)
            .for_each(|(sum, more)| *sum += more);
    }

    fn mean(&self, choice: usize) -> f64 {
        self.wins[choice] / self.n
    }

    fn best(&self) -> usize {
        let all = 0..self.wins.len();
        all.max_by(|&one, &other| self.mean(one).total_cmp(&self.mean(other)))
            .unwrap_or(0)
    }

    /// The standard error of what `k` wins, or of how much that is beside `other`.
    fn error(&self, choice: usize, other: Option<usize>) -> f64 {
        let of = |one: usize, two: usize| {
            self.products[one * self.wins.len() + two] / self.n - self.mean(one) * self.mean(two)
        };
        let spread = match other {
            Some(beside) => of(choice, choice) + of(beside, beside) - 2.0 * of(choice, beside),
            None => of(choice, choice),
        };
        (spread.max(0.0) / self.n).sqrt()
    }
}

impl TableStrategy {
    /// What the player to act after `line` wins with `hole` by each of its choices, and by `also` if that is none of them.
    /// `thrown`: the cards it has thrown, which nobody else holds. Each is played out `times` times, with the same cards.
    pub fn tried(
        &self,
        line: &[Choice],
        hole: [Card; 4],
        thrown: u64,
        also: Option<Act>,
        times: usize,
        seed: u64,
    ) -> Result<AllTried, SolveError> {
        // Who acts, by the rules alone: what it did before may be nothing the strategy does.
        let mut now = Hand::start(self.spec().setup.clone())?;
        line.iter()
            .try_for_each(|&choice| apply(&mut now, choice))?;
        let me = now.actor().ok_or(SolveError::NotADecision)?;
        let place = self.walk_with(line, Some(me))?.place;
        let mut now = place.hand.clone();
        now.set_hole(me, hole);
        let chances = self.chances(&now, hole);
        self.still_read()?;
        let chances = chances.ok_or(SolveError::NeverPlayed)?;
        let mut choices = chances;
        if let Some(act) =
            also.filter(|act| choices.iter().all(|known_choice| known_choice.0 != *act))
        {
            choices.push((act, 0.0));
        }
        let bucket = place.buckets.labels.of[crate::hands::combo_index(hole)] as usize;
        let known = place.ranges[me][bucket] * SELDOM >= place.buckets.share[bucket]
            && self.walk(line).is_ok();
        let dealer = Dealer::of(&place, now.clone(), me, hole, thrown);
        let paid = f64::from(now.contrib(me));
        let some = |part: usize| -> Option<Sums> {
            let all: Vec<&dyn Player> = vec![self; now.n()];
            let mut rng = Rng::new(seed ^ (part as u64) << 32);
            let mut sums = Sums::of(choices.len());
            let mut wins = vec![0.0; choices.len()];
            for _ in 0..AT_ONCE {
                let (start, luck) = (dealer.deal(&mut rng)?, rng.next());
                for ((act, _), to) in choices.iter().zip(&mut wins) {
                    let mut hand = start.clone();
                    act_on(&mut hand, *act).ok()?;
                    *to = play(&hand, &all, &mut Rng::new(luck)).0[me] + paid;
                }
                sums.add(&wins);
            }
            Some(sums)
        };
        let threads = theta_runtime::resources::threads();
        let (parts, mut sums) = (times.div_ceil(AT_ONCE), Sums::of(choices.len()));
        for from in (0..parts).step_by(threads) {
            go_on()?;
            let many = threads.min(parts - from);
            for part in numbered(many, threads, |part| some(from + part)) {
                let part = part.ok_or(SolveError::RangeEmpty)?;
                sums.join(&part);
            }
        }
        self.still_read()?;
        let best = sums.best();
        let told = choices
            .iter()
            .enumerate()
            .map(|(choice, &(act, chance))| Tried {
                act,
                chance,
                wins: sums.mean(choice),
                wins_error: sums.error(choice, None),
                error: sums.error(choice, Some(best)),
            });
        Ok(AllTried {
            choices: told.collect(),
            known,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::{TableSpec, TableTrainer};
    use super::*;
    use crate::rules::{BetAction::*, Street};
    use crate::solve::draw_three::tests::most_played;
    use Choice::Bet as B;

    /// Played out often enough, every choice wins what the count to the end says.
    #[test]
    fn played_out_and_counted_to_the_end_agree() {
        let mut spec = TableSpec::whole_hand(2, 400, 1);
        spec.max_bets = 1;
        let mut t = TableTrainer::new(spec).unwrap();
        t.train(400, 2);
        let s = t.strategy();
        let line = most_played(&s, Street::Draw2);
        let spot = s.line_with_values(&line).unwrap().spot().unwrap();
        let pot = f64::from(spot.pot);
        // The rows with the most hands, from weak to strong: each by one of its hands.
        let mut rows: Vec<_> = spot.rows.iter().collect();
        rows.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        for row in &rows[..3] {
            let key = |c: &crate::hands::Combo| crate::solve::spot::live(c.cards) == row.live;
            let hands: Vec<_> = combos().iter().filter(|c| key(c)).collect();
            let mut wins = vec![0.0; spot.choices.len()];
            let some: Vec<_> = hands.iter().step_by(hands.len().div_ceil(8)).collect();
            for hand in &some {
                let tried = s
                    .tried(&line, hand.cards, 0, None, 2_000, 7)
                    .unwrap()
                    .choices;
                for (to, x) in wins.iter_mut().zip(&tried) {
                    *to += x.wins / some.len() as f64;
                }
            }
            for (v, w) in row.values.iter().zip(&wins) {
                let v = v.unwrap();
                assert!((v - w).abs() < 0.08 * pot, "{row:?} {wins:?} pot {pot}");
            }
        }
    }

    /// Whole hands dealt from a full deck, each with the chance that the strategy goes along `line` with it: what each choice
    /// then wins on average, what [`TableStrategy::tried`] says of such hands, and how far apart the two may be by luck (one
    /// standard error). No range and no walk is in the first. Draws: standing pat, and the draw the hand makes.
    fn dealt_and_tried(
        s: &TableStrategy,
        line: &[Choice],
        most: usize,
        deals: usize,
    ) -> Vec<[f64; 3]> {
        let of = |act: Act| match act {
            Act::Draw(mask) => Choice::Draw(mask.count_ones() as u8),
            Act::Bet(b) => B(b),
        };
        struct Came {
            weight: f64,
            wins: Vec<f64>,
            hole: [Card; 4],
            thrown: u64,
        }
        let one = |seed: u64| -> Option<Came> {
            // Numbers far apart for the deck and for the play: neither may know of the other, or of the hand before.
            let mut far = Rng::new(seed);
            let mut h = Hand::start(crate::rules::Setup {
                seed: far.next(),
                ..s.spec().setup.clone()
            })
            .unwrap();
            let (mut weight, mut thrown) = (1.0, vec![0u64; h.n()]);
            for &to in line {
                let me = h.actor().unwrap();
                let hole = h.hole(me);
                let chances = s.chances(&h, hole)?;
                let along = || chances.iter().filter(|x| of(x.0) == to);
                weight *= along().map(|x| x.1).sum::<f64>();
                if weight == 0.0 {
                    return None;
                }
                let act = along().next()?.0;
                if let Act::Draw(mask) = act {
                    let out = (0..4).filter(|i| mask >> i & 1 == 1);
                    out.for_each(|i| thrown[me] |= 1 << hole[i]);
                }
                act_on(&mut h, act).unwrap();
            }
            let me = h.actor()?;
            let (hole, luck) = (h.hole(me), far.next());
            let all: Vec<&dyn Player> = vec![s; h.n()];
            let wins = s.chances(&h, hole)?.into_iter().map(|(act, _)| {
                let mut h = h.clone();
                let paid = f64::from(h.contrib(me));
                act_on(&mut h, act).unwrap();
                play(&h, &all, &mut Rng::new(luck)).0[me] + paid
            });
            Some(Came {
                weight,
                wins: wins.collect(),
                hole,
                thrown: thrown[me],
            })
        };
        let threads = theta_runtime::resources::threads();
        let some = |k: usize| -> Vec<_> {
            let k = k as u64 * 1_000;
            (k + 1..=k + 1_000).filter_map(one).collect()
        };
        let came: Vec<Came> = numbered(deals / 1_000, threads, some)
            .into_iter()
            .flatten()
            .collect();
        let all: f64 = came.iter().map(|x| x.weight).sum();
        // `most` of them, each as often as it weighs.
        let (mut next, mut upto, mut few) = (0.5 * all / most as f64, 0.0, Vec::new());
        for x in &came {
            upto += x.weight;
            while next < upto {
                few.push(x);
                next += all / most as f64;
            }
        }
        // A seed of its own for each, or all of them would meet the same few deals.
        let said = numbered(few.len(), 1, |i| {
            let x = few[i];
            s.tried(line, x.hole, x.thrown, None, 250, (i as u64 + 1) * 7919)
                .unwrap()
                .choices
        });
        (0..came[0].wins.len())
            .map(|k| {
                let won = came.iter().map(|x| x.weight * x.wins[k]).sum::<f64>() / all;
                let off = came.iter().map(|x| (x.weight * (x.wins[k] - won)).powi(2));
                let off = off.sum::<f64>().sqrt() / all;
                let m = said.len() as f64;
                let told = said.iter().map(|x| x[k].wins).sum::<f64>() / m;
                let apart = said.iter().map(|x| (x[k].wins - told).powi(2)).sum::<f64>();
                [won, told, off.hypot(apart.sqrt() / m)]
            })
            .collect()
    }

    /// With three and four players in the pot, before and after a draw: no count to the end there is to compare with.
    #[test]
    fn what_is_said_of_many_players_is_what_dealt_hands_win() {
        use crate::rules::BetAction::Raise;
        for (players, stack) in [(3, 400), (3, 60), (4, 400)] {
            let mut t = TableTrainer::new(TableSpec::whole_hand(players, stack, 1)).unwrap();
            t.train(300, 2);
            let s = t.strategy();
            let called = [vec![B(Raise)], vec![B(Call); players - 1]].concat();
            // Then the draws most of them make.
            let mut drawn = called.clone();
            for _ in 0..players {
                let x = s
                    .line(&drawn)
                    .and_then(crate::solve::spot::Line::spot)
                    .unwrap();
                let often = |i: usize| x.rows.iter().map(|r| r.weight * r.chances[i]).sum::<f64>();
                let most = (0..x.choices.len()).max_by(|&i, &j| often(i).total_cmp(&often(j)));
                drawn.push(x.choices[most.unwrap()]);
            }
            for line in [called, drawn] {
                for [won, said, off] in dealt_and_tried(&s, &line, 1_500, 100_000) {
                    let what = format!("{players} with {stack}, {line:?}: {won} {said} ± {off}");
                    assert!(off < 1.7, "too few hands go along: {what}");
                    assert!((won - said).abs() < 4.0 * off, "{what}");
                }
            }
        }
    }

    /// Nobody holds or draws a card that was thrown, or one of the hand asked about.
    #[test]
    fn cards_thrown_are_gone() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        t.train(40, 2);
        let s = t.strategy();
        let cards = |s: &str| theta_cards::cards::parse_cards(s).unwrap();
        let line = [B(Call), B(Call), B(Check)];
        let place = s.walk(&line).unwrap().place;
        let (now, me) = (place.hand.clone(), place.hand.actor().unwrap());
        let hole = ["As", "2h", "3d", "4c"].map(|s| theta_cards::cards::parse_card(s).unwrap());
        let gone = |thrown: u64| -> bool {
            let dealer = Dealer::of(&place, now.clone(), me, hole, thrown);
            let mut rng = Rng::new(5);
            (0..400).any(|_| {
                let mut h = dealer.deal(&mut rng).unwrap();
                // Everybody draws three, whoever it is.
                while h.phase() == crate::rules::Phase::Drawing {
                    let mask = if h.actor() == Some(me) { 0 } else { 0b111 };
                    act_on(&mut h, Act::Draw(mask)).unwrap();
                }
                (0..h.n()).any(|p| h.hole(p).iter().any(|&c| cards("Ac5h7d9sKs") >> c & 1 == 1))
            })
        };
        assert!(gone(0), "somebody holds one of them otherwise");
        assert!(!gone(cards("Ac5h7d9sKs")));
    }

    /// With six hands out most deals clash, and every decision is still judged.
    #[test]
    fn the_first_of_six_players_is_judged() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(6, 40, 1)).unwrap();
        t.train(2, 2);
        let hole = ["As", "2h", "3d", "4c"].map(|s| theta_cards::cards::parse_card(s).unwrap());
        let tried = t.strategy().tried(&[], hole, 0, None, 4_000, 1);
        assert!(tried.unwrap().choices.len() > 1);
    }

    #[test]
    fn a_fold_is_worth_nothing_and_a_throw_of_ones_own_can_be_tried() {
        let mut t = TableTrainer::new(TableSpec::whole_hand(3, 400, 1)).unwrap();
        t.train(40, 2);
        let s = t.strategy();
        // A 2 3 4 of four suits, and K K K Q.
        let card = |s: &str| theta_cards::cards::parse_card(s).unwrap();
        let (best, bad) = (
            ["As", "2h", "3d", "4c"].map(card),
            ["Ks", "Kh", "Kd", "Qd"].map(card),
        );
        for hole in [best, bad] {
            let tried = s.tried(&[], hole, 0, None, 4_000, 1).unwrap().choices;
            let fold = tried.iter().find(|x| x.act == Act::Bet(Fold)).unwrap();
            assert_eq!(fold.wins, 0.0);
            let most = tried.iter().map(|x| x.wins).fold(f64::MIN, f64::max);
            assert_eq!(most > 5.0, hole == best, "{tried:?}");
        }
        let line = [B(Call), B(Call), B(Check)];
        let broken = Act::Draw(0b1111);
        let place = s.walk(&line).unwrap().place.hand;
        assert!(place.actor().is_some());
        let tried = s
            .tried(&line, best, 0, Some(broken), 4_000, 1)
            .unwrap()
            .choices;
        let of = |a: Act| tried.iter().find(|x| x.act == a).unwrap();
        assert!(of(Act::Draw(0)).wins > of(broken).wins + 5.0, "{tried:?}");
    }
}
