//! A table of two to eight against bots who play a trained strategy.
//!
//! The button keeps its chair and the human moves one seat on after every hand: seats are what a strategy knows by heart.
//! Every hand starts with the stacks it was trained for.

use super::bot::BotKind;
use super::error::PlayError;
use super::review::{act_word, judge, JudgedBy, Reviewed};
use super::session::discard_mask;
use super::view::{cards_view, PlayView};
use std::sync::Arc;
use theta_cards::badugi::hand_text;
use theta_cards::cards::Card;
use theta_draw::hands::draw_value::{discard_text, Rng};
use theta_draw::rules::{BetAction, Hand, Phase, RuleError, Setup, Street};
use theta_draw::solve::spot::{Choice, Seat};
use theta_draw::solve::table::{act_on, choice_of, passive, Player, TableStrategy};
use theta_draw::solve::tree::Act;
use theta_draw::solve::SolveError;

/// Hands played out for the review of one decision: some tenths of a big blind sure.
const TIMES: usize = 20_000;

/// One decision of the human, kept for the review.
struct Taken {
    /// Everything done before it.
    line: usize,
    street: Street,
    pot: u32,
    hole: [Card; 4],
    thrown: u64,
    act: Act,
}

pub struct TablePlay {
    strategy: Arc<TableStrategy>,
    seed: u64,
    hand_no: u32,
    /// Chips the human has won over the finished hands.
    won: i64,
    hand: Hand,
    human: usize,
    log: Vec<String>,
    rng: Rng,
    line: Vec<Choice>,
    thrown: u64,
    /// How many draws each seat has made.
    draws: Vec<usize>,
    taken: Vec<Taken>,
    reviewed: Option<Vec<Reviewed>>,
    times: usize,
}

impl TablePlay {
    /// Play with the strategy's own number of players and stacks.
    pub fn new(seed: u64, strategy: Arc<TableStrategy>) -> Result<Self, PlayError> {
        let hand = deal(&strategy, seed, 1)?;
        let mut play = Self {
            strategy,
            seed,
            hand_no: 1,
            won: 0,
            human: hand.button(),
            draws: vec![0; hand.n()],
            hand,
            log: Vec::new(),
            rng: Rng::new(seed ^ 0xBADC_0FFE),
            line: Vec::new(),
            thrown: 0,
            taken: Vec::new(),
            reviewed: None,
            times: TIMES,
        };
        play.say_hand();
        play.bots()?;
        Ok(play)
    }

    fn over(&self) -> bool {
        matches!(self.hand.phase(), Phase::Over | Phase::Showdown)
    }

    fn name(&self, seat: usize) -> String {
        if seat == self.human {
            "You".into()
        } else {
            Seat::of(&self.hand, seat).word().into()
        }
    }

    fn say_hand(&mut self) {
        let seat = Seat::of(&self.hand, self.human).word();
        self.log
            .push(format!("Hand {}. You are the {seat}.", self.hand_no));
    }

    pub fn deal_next(&mut self) -> Result<(), PlayError> {
        if !self.over() {
            return Err(PlayError::HandNotOver);
        }
        self.won += self.net();
        self.log
            .push(format!("Total so far: {:+} chips.", self.won));
        self.hand_no += 1;
        self.hand = deal(&self.strategy, self.seed, self.hand_no)?;
        self.human = (self.human + 1) % self.hand.n();
        self.line.clear();
        self.draws.fill(0);
        self.taken.clear();
        (self.thrown, self.reviewed) = (0, None);
        self.say_hand();
        self.bots()
    }

    pub fn human_bet(&mut self, action: BetAction) -> Result<(), PlayError> {
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Betting {
            return Err(PlayError::NotYourBet);
        }
        // The strategy's own bets, fewer than the rules allow: past them the bots have no answer.
        if !self.strategy.bets(&self.hand).contains(&action) {
            return Err(RuleError::IllegalBet(action).into());
        }
        self.human_act(Act::Bet(action))
    }

    /// Throw the named cards. Empty stands pat.
    pub fn human_discard(&mut self, discard: &str) -> Result<(), PlayError> {
        let mask = discard_mask(self.hand.hole(self.human), discard)?;
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Drawing {
            return Err(PlayError::NotYourDraw);
        }
        let most = self.strategy.spec().max_draw;
        if mask.count_ones() > u32::from(most) {
            return Err(PlayError::TooManyCards(most));
        }
        self.human_act(Act::Draw(mask))
    }

    fn human_act(&mut self, act: Act) -> Result<(), PlayError> {
        let hole = self.hand.hole(self.human);
        // A draw is named by the round it leads to.
        let street = match act {
            Act::Draw(_) => self.hand.street().next().unwrap_or(Street::Draw3),
            Act::Bet(_) => self.hand.street(),
        };
        self.taken.push(Taken {
            line: self.line.len(),
            street,
            pot: self.hand.pot(),
            hole,
            thrown: self.thrown,
            act,
        });
        if let Act::Draw(mask) = act {
            let out = (0..4).filter(|card| mask & (1 << card) != 0);
            out.for_each(|card| self.thrown |= 1 << hole[card]);
        }
        self.act(act)?;
        self.bots()
    }

    fn act(&mut self, act: Act) -> Result<(), PlayError> {
        let seat = self.hand.actor().ok_or(PlayError::OutOfStep)?;
        let who = self.name(seat);
        act_on(&mut self.hand, act)?;
        let (choice, said) = match act {
            Act::Bet(bet) => (Choice::Bet(bet), bet.word().to_string()),
            Act::Draw(0) => (Choice::Draw(0), "stand pat".into()),
            Act::Draw(mask) => {
                let cards = mask.count_ones() as u8;
                (Choice::Draw(cards), format!("draw {cards}"))
            }
        };
        if matches!(choice, Choice::Draw(_)) {
            self.draws[seat] += 1;
        }
        self.line.push(choice);
        self.log.push(format!("{who}: {said}."));
        Ok(())
    }

    /// The bots act until it is the human's turn or the hand is over.
    fn bots(&mut self) -> Result<(), PlayError> {
        while let Some(seat) = self.hand.actor().filter(|&seat| seat != self.human) {
            debug_assert!(!self.hand.folded(seat));
            let act = choice_of(&*self.strategy, &self.hand, &mut self.rng);
            // No answer because the file fails is not the same as a spot that was never trained.
            self.strategy.still_read()?;
            self.act(act.unwrap_or_else(|| passive(&self.hand)))?;
        }
        if self.over() {
            self.say_end();
        }
        Ok(())
    }

    /// Chips the human has won in this hand.
    fn net(&self) -> i64 {
        self.hand.payouts()[self.human] as i64 - self.hand.contrib(self.human) as i64
    }

    fn say_end(&mut self) {
        if self.hand.phase() == Phase::Showdown {
            for seat in (0..self.hand.n()).filter(|&seat| !self.hand.folded(seat)) {
                let (who, cards) = (self.name(seat), hand_text(self.hand.hole(seat)));
                let won = match self.hand.payouts()[seat] {
                    0 => String::new(),
                    chips => format!(" and takes {chips}"),
                };
                let shows = if seat == self.human { "show" } else { "shows" };
                let name = self.hand.hand_name(seat);
                let won = if seat == self.human {
                    won.replace("takes", "take")
                } else {
                    won
                };
                self.log
                    .push(format!("{who} {shows} {cards} ({name}){won}."));
            }
        }
        self.log.push(match self.net() {
            0 => "You neither win nor lose.".into(),
            chips if chips > 0 => format!("You win {chips}."),
            chips => format!("You lose {}.", -chips),
        });
    }

    /// Review of the human's decisions in the hand just finished.
    pub fn review(&mut self) -> Result<Vec<Reviewed>, PlayError> {
        if !self.over() {
            return Err(PlayError::HandNotOver);
        }
        if let Some(known) = &self.reviewed {
            return Ok(known.clone());
        }
        let all: Result<Vec<_>, PlayError> = (0..self.taken.len())
            .map(|decision| self.judged(decision))
            .collect();
        let all = all?;
        self.reviewed = Some(all.clone());
        Ok(all)
    }

    fn judged(&self, decision: usize) -> Result<Reviewed, PlayError> {
        let taken = &self.taken[decision];
        let seed = self.seed ^ (u64::from(self.hand_no) << 20) ^ decision as u64;
        let mut judged = Reviewed::not_yet(taken.street, taken.pot, taken.hole, taken.act);
        let line = &self.line[..taken.line];
        let tried = match self.strategy.tried(
            line,
            taken.hole,
            taken.thrown,
            Some(taken.act),
            self.times,
            seed,
        ) {
            Ok(tried) => tried,
            // A line the strategy never plays leaves the others no range to hold.
            Err(SolveError::NeverPlayed | SolveError::RangeEmpty | SolveError::NoSuchLine) => {
                return Ok(judged)
            }
            Err(error) => return Err(error.into()),
        };
        judged.source = JudgedBy::Table;
        judged.rough = !tried.known;
        judged.error = tried
            .choices
            .iter()
            .map(|choice| choice.error)
            .fold(0.0, f64::max);
        let named = tried
            .choices
            .iter()
            .map(|choice| (act_word(taken.hole, choice.act), choice.chance, choice.wins));
        judged.options = named.collect();
        judge(&mut judged);
        Ok(judged)
    }

    pub fn view(&self) -> PlayView {
        let (hand, players) = (&self.hand, self.hand.n());
        let actor = hand.actor();
        let hole = hand.hole(self.human);
        let yours = actor == Some(self.human);
        let drawing = yours && hand.phase() == Phase::Drawing;
        let shows = |seat: usize| {
            hand.phase() == Phase::Showdown && seat != self.human && !hand.folded(seat)
        };
        let hint = drawing
            .then(|| self.strategy.chances(hand, hole))
            .flatten()
            .and_then(|all| {
                all.into_iter()
                    .max_by(|one, other| one.1.total_cmp(&other.1))
            })
            .map(|choice| match choice.0 {
                Act::Draw(mask) if mask > 0 => format!("throw {}", discard_text(hole, mask)),
                _ => "stand pat".into(),
            });
        PlayView {
            hand_no: self.hand_no,
            street: hand.street(),
            phase: hand.phase(),
            pot: if self.over() { 0 } else { hand.pot() },
            stacks: hand.stacks().to_vec(),
            seats: (0..players).map(|seat| Seat::of(hand, seat)).collect(),
            folded: (0..players).map(|seat| hand.folded(seat)).collect(),
            shown: (0..players)
                .map(|seat| shows(seat).then(|| cards_view(hand.hole(seat))))
                .collect(),
            button: hand.button(),
            human: self.human,
            actor,
            hero: cards_view(hole),
            legal: if yours {
                self.strategy.bets(hand)
            } else {
                vec![]
            },
            drawing,
            draw_hint: hint,
            your_turn: yours,
            draw_counts: super::view::draw_counts(hand),
            draws_done: self.draws.clone(),
            log: self.log.clone(),
            last_iterations: 0,
            last_exploitability: None,
            last_pot: 0.0,
            cap: hand.cap_on(),
            bot_kind: BotKind::Table,
            bot_status: format!(
                "The bots play the trained {players}-max strategy, {} passes: at most {} bets a round and {} cards a draw.",
                self.strategy.passes(),
                self.strategy.spec().max_bets,
                self.strategy.spec().max_draw
            ),
            bot_training: false,
        }
    }
}

fn deal(strategy: &TableStrategy, seed: u64, hand_no: u32) -> Result<Hand, PlayError> {
    let seed = Rng::new(seed ^ (u64::from(hand_no) << 32)).next();
    Ok(Hand::start(Setup {
        seed,
        ..strategy.spec().setup.clone()
    })?)
}

#[cfg(test)]
mod tests {
    use super::super::Verdict;
    use super::*;
    use theta_draw::solve::table::{TableSpec, TableTrainer};

    fn table(players: usize, passes: u64) -> TablePlay {
        let mut t = TableTrainer::new(TableSpec::whole_hand(players, 200, 1)).unwrap();
        t.train(passes, 2);
        let mut play = TablePlay::new(5, Arc::new(t.strategy())).unwrap();
        play.times = 500;
        play
    }

    /// The human by the strategy too: every hand ends, chips only change hands, and every decision can be looked at.
    #[test]
    fn hands_are_played_to_their_end_from_every_seat() {
        for players in [2, 3, 4] {
            let mut play = table(players, 20);
            let (mut seats, mut judged) = (Vec::new(), 0);
            for hand in 0..3 * players {
                let mut turns = 0;
                while !play.over() {
                    let v = play.view();
                    assert!(v.your_turn && v.hero.cards.len() == 8);
                    if v.drawing {
                        assert!(play.human_bet(BetAction::Check).is_err());
                        let throws = if turns % 2 == 0 {
                            &v.hero.cards[..2]
                        } else {
                            ""
                        };
                        play.human_discard(throws).unwrap();
                    } else {
                        let calls = [BetAction::Check, BetAction::Call];
                        let act = v.legal.iter().find(|a| calls.contains(a)).unwrap();
                        play.human_bet(*act).unwrap();
                    }
                    turns += 1;
                }
                let v = play.view();
                assert_eq!(v.stacks.iter().sum::<u32>(), 200 * players as u32);
                assert_eq!(v.seats.len(), players);
                assert!(v.shown[v.human].is_none());
                seats.push(v.seats[v.human]);
                if hand < 3 {
                    let r = play.review().unwrap();
                    assert_eq!(r.len(), turns);
                    for x in r.iter().filter(|x| x.source == JudgedBy::Table) {
                        assert!(
                            x.loss.unwrap() >= 0.0 && x.options.iter().any(|o| o.0 == x.action)
                        );
                        judged += 1;
                    }
                }
                play.deal_next().unwrap();
            }
            assert!(judged > 0);
            // Every seat comes round.
            assert!(seats[..players]
                .iter()
                .all(|s| seats.iter().filter(|x| *x == s).count() == 3));
        }
    }

    /// The strategy knows four bets a round and three cards a draw, though the rules allow more: past that the bots would
    /// have no answer. So a player who always raises and throws all it may is never offered more, and refused it.
    #[test]
    fn a_player_cannot_leave_the_game_the_bots_know() {
        let mut play = table(3, 20);
        let (mut capped, mut drew) = (0, 0);
        for _ in 0..12 {
            while !play.over() {
                let view = play.view();
                if view.drawing {
                    assert!(play.human_discard(&view.hero.cards).is_err(), "four cards");
                    play.human_discard(&view.hero.cards[..6]).unwrap();
                    drew += 1;
                    continue;
                }
                let more = [BetAction::Bet, BetAction::Raise];
                let raise = view.legal.iter().find(|bet| more.contains(bet)).copied();
                if play.hand.bets_made() >= play.strategy.spec().max_bets {
                    assert_eq!(raise, None, "{:?}", view.legal);
                    assert!(play.human_bet(BetAction::Raise).is_err(), "a fifth bet");
                    capped += usize::from(play.hand.legal_bets().contains(&BetAction::Raise));
                }
                let calls = [BetAction::Check, BetAction::Call];
                let call = view.legal.iter().find(|bet| calls.contains(bet));
                play.human_bet(raise.or(call.copied()).unwrap()).unwrap();
            }
            let taken = play.taken.len();
            assert_eq!(play.review().unwrap().len(), taken);
            play.deal_next().unwrap();
        }
        assert!(capped > 0 && drew > 0, "{capped} {drew}");
    }

    #[test]
    fn throwing_the_best_hand_away_is_a_mistake_in_any_company() {
        let mut play = table(3, 300);
        // Until the human draws.
        while !play.view().drawing {
            if play.over() {
                play.deal_next().unwrap();
                continue;
            }
            let v = play.view();
            let act = v.legal.iter().find(|a| **a != BetAction::Fold).unwrap();
            play.human_bet(*act).unwrap();
        }
        let card = |s: &str| theta_cards::cards::parse_card(s).unwrap();
        let best = ["As", "2h", "3d", "4c"].map(card);
        play.hand.set_hole(play.human, best);
        play.taken.clear();
        play.human_discard("As2h3d").unwrap();
        play.times = 4_000;
        while !play.over() {
            let v = play.view();
            if v.drawing {
                play.human_discard("").unwrap();
            } else {
                play.human_bet(*v.legal.last().unwrap()).unwrap();
            }
        }
        let r = &play.review().unwrap()[0];
        assert_eq!(r.verdict, Verdict::Mistake, "{r:?}");
        assert!(r.loss.unwrap() > 5.0);
    }
}
