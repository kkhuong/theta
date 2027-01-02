//! What the choices of one hand win, by playing each of them out many times: at any decision of any table.
//!
//! The others hold what the line leaves them, each dealt in turn from its range, and everyone goes on by the strategy. A
//! count to the end ([`super::rest`]) is exact where it can be made; this costs the same everywhere and says how sure it is.

use super::super::error::SolveError;
use super::super::side_by_side::numbered;
use super::super::spot::{apply, Choice};
use super::super::stop::go_on;
use super::super::tree::Act;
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
    /// How sure that is beside the first choice: the standard error of the gap between the two.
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
        line.iter().try_for_each(|&x| apply(&mut now, x))?;
        let me = now.actor().ok_or(SolveError::NotADecision)?;
        let place = self.walk_with(line, Some(me))?.place;
        let mut now = place.hand.clone();
        now.set_hole(me, hole);
        let chances = self.chances(&now, hole).ok_or(SolveError::NeverPlayed)?;
        let mut choices = chances;
        if let Some(act) = also.filter(|a| choices.iter().all(|c| c.0 != *a)) {
            choices.push((act, 0.0));
        }
        let bucket = place.buckets.labels.of[crate::hands::combo_index(hole)] as usize;
        let known = place.ranges[me][bucket] * SELDOM >= place.buckets.share[bucket]
            && self.walk(line).is_ok();
        let others: Vec<Held> = (0..now.n())
            .filter(|&s| s != me && !now.folded(s))
            .map(|seat| {
                let mut sum = 0.0;
                let upto = place.ranges[seat].iter().map(|&x| {
                    sum += f64::from(x);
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
        let mine = hole.iter().fold(thrown, |m, &c| m | 1 << c);
        let deal = |rng: &mut Rng| -> Option<Hand> {
            (0..DEALS).find_map(|_| {
                let (mut holes, mut used) = ([None; MAX_PLAYERS], mine);
                holes[me] = Some(hole);
                for x in &others {
                    let u = rng.unit() * x.upto.last()?;
                    let bucket = x.upto.partition_point(|&sum| sum <= u);
                    let of = hands.get(bucket)?;
                    let hand = &combos()[of[rng.below(of.len())] as usize];
                    if hand.mask & used != 0 {
                        return None;
                    }
                    used |= hand.mask;
                    holes[x.seat] = Some(hand.cards);
                }
                Some(now.redealt(&holes[..now.n()], thrown, rng.next()))
            })
        };
        let paid = f64::from(now.contrib(me));
        let some = |part: usize| -> Option<Vec<[f64; 3]>> {
            let all: Vec<&dyn Player> = vec![self; now.n()];
            let mut rng = Rng::new(seed ^ (part as u64) << 32);
            let mut sums = vec![[0.0; 3]; choices.len()];
            for _ in 0..AT_ONCE {
                let (start, luck) = (deal(&mut rng)?, rng.next());
                let mut first = 0.0;
                for (k, ((act, _), sum)) in choices.iter().zip(&mut sums).enumerate() {
                    let mut h = start.clone();
                    act_on(&mut h, *act).ok()?;
                    let wins = play(&h, &all, &mut Rng::new(luck)).0[me] + paid;
                    if k == 0 {
                        first = wins;
                    }
                    let gap = wins - first;
                    sum[0] += wins;
                    sum[1] += gap;
                    sum[2] += gap * gap;
                }
            }
            Some(sums)
        };
        let threads = theta_runtime::resources::threads();
        let (parts, mut sums) = (times.div_ceil(AT_ONCE), vec![[0.0; 3]; choices.len()]);
        for from in (0..parts).step_by(threads) {
            go_on()?;
            let many = threads.min(parts - from);
            for part in numbered(many, threads, |x| some(from + x)) {
                let part = part.ok_or(SolveError::RangeEmpty)?;
                for (sum, x) in sums.iter_mut().zip(part) {
                    sum.iter_mut().zip(x).for_each(|(a, b)| *a += b);
                }
            }
        }
        let n = (parts * AT_ONCE) as f64;
        let told = choices.iter().zip(sums).map(|(&(act, chance), x)| {
            let gap = x[1] / n;
            Tried {
                act,
                chance,
                wins: x[0] / n,
                error: ((x[2] / n - gap * gap).max(0.0) / n).sqrt(),
            }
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
