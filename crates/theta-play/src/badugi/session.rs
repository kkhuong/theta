//! Heads-up Badugi Play vs a bot.
//!
//! Each betting round is solved once, when it starts, from both players' ranges. Ranges follow
//! the bets and the public draw counts. The last round is exact CFR. Earlier rounds use an
//! approximate leaf that scores each hand by its expected showdown value after the remaining
//! draws. Draws maximise that same value. `bunching: none`.
//!
//! With a [`Blueprint`], bets before the last round and draws come from that trained
//! full-hand strategy, and ranges follow it. The last round is still solved exactly. When the
//! line leaves the blueprint's tree, the rest of the hand uses the per-round solves.

use super::bot::{leaf_for, sample, weigh, BotKind, Budget, Solved, PREDRAW};
use super::error::PlayError;
use super::review::{review_one, Judge, JudgedBy, Reviewed, Taken};
use super::view::{cards_view, draw_counts, draws_done, PlayView};
use std::sync::Arc;
use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;
use theta_draw::hands::draw_value::{choose_draw, discard_text, Continuation, DrawTable, Rng};
use theta_draw::hands::{combos, range};
use theta_draw::rules::{BetAction, Hand, Phase, RuleError, Setup, Street};
use theta_draw::solve::blueprint::{shared, Blueprint, Shared, PLAY_STACK};
use theta_draw::solve::last_round::{for_hand, Hands, LastRound};
use theta_draw::solve::spot::Seat;
use theta_draw::solve::tree::Act;

const START: u32 = PLAY_STACK;

#[derive(Clone)]
enum Source {
    Quick,
    Shared,
    #[cfg(test)]
    Fixed(Arc<Blueprint>),
}

/// One heads-up Play session. The human always sits in seat 0; the button moves.
pub struct HuPlay {
    seed: u64,
    hand_no: u32,
    /// Chips the human has won over the finished hands.
    won: i64,
    hand: Hand,
    human: usize,
    bot: usize,
    log: Vec<String>,
    budget: Budget,
    solved: Option<Solved>,
    range: [Vec<f64>; 2],
    dead: [u64; 2],
    last_iters: usize,
    last_expl: Option<f64>,
    last_pot: f64,
    hint: Option<u8>,
    rng: Rng,
    source: Source,
    blue: Option<Arc<Blueprint>>,
    /// Blueprint decision matching the table; None once the line has left its tree.
    at: Option<usize>,
    taken: Vec<Taken>,
    reviewed: Option<Vec<Reviewed>>,
    /// Solve on one hand per suit class, for long test matches.
    #[cfg(test)]
    reduced: bool,
}

fn deal(seed: u64, hand_no: u32, stacks: [u32; 2], button: usize) -> Result<Hand, PlayError> {
    let mut setup = Setup::heads_up(Rng::new(seed ^ ((hand_no as u64) << 32)).next());
    setup.stacks = stacks.to_vec();
    setup.button = button;
    Ok(Hand::start(setup)?)
}

/// The named cards of a hand as a mask over it.
pub(super) fn discard_mask(hole: [Card; 4], discard: &str) -> Result<u8, PlayError> {
    let mut mask = 0u8;
    let chars: Vec<char> = discard
        .chars()
        .filter(|c| !c.is_whitespace() && *c != ',')
        .collect();
    if chars.len() % 2 != 0 {
        return Err(PlayError::DiscardText);
    }
    for pair in chars.chunks(2) {
        let name: String = pair.iter().collect();
        let card = theta_cards::cards::parse_card(&name)
            .ok_or_else(|| PlayError::NotACard(name.clone()))?;
        let slot = hole
            .iter()
            .position(|&c| c == card)
            .ok_or_else(|| PlayError::NotHeld(name.clone()))?;
        if mask & (1 << slot) != 0 {
            return Err(PlayError::NamedTwice(name));
        }
        mask |= 1 << slot;
    }
    Ok(mask)
}

impl HuPlay {
    pub fn new(seed: u64) -> Result<Self, PlayError> {
        Self::with_budget(seed, Budget::default())
    }

    pub fn with_budget(seed: u64, budget: Budget) -> Result<Self, PlayError> {
        Self::open(seed, budget, Source::Quick)
    }

    /// Play against the shared blueprint. While it is still training, hands use the
    /// per-round solves; the first hand dealt after it is ready uses it.
    pub fn with_blueprint(seed: u64) -> Result<Self, PlayError> {
        Self::open(seed, Budget::default(), Source::Shared)
    }

    fn open(seed: u64, budget: Budget, source: Source) -> Result<Self, PlayError> {
        let ones = vec![1.0; combos().len()];
        let mut s = Self {
            seed,
            hand_no: 1,
            won: 0,
            hand: deal(seed, 1, [START, START], 0)?,
            human: 0,
            bot: 1,
            log: vec!["Hand 1. You have the button.".into()],
            budget,
            solved: None,
            range: [ones.clone(), ones],
            dead: [0; 2],
            last_iters: 0,
            last_expl: None,
            last_pot: 0.0,
            hint: None,
            rng: Rng::new(seed ^ 0xBADC_0FFE),
            source,
            blue: None,
            at: None,
            taken: Vec::new(),
            reviewed: None,
            #[cfg(test)]
            reduced: false,
        };
        s.attach();
        s.advance()?;
        Ok(s)
    }

    fn attach(&mut self) {
        self.blue = match &self.source {
            Source::Quick => None,
            #[cfg(test)]
            Source::Fixed(b) => Some(b.clone()),
            Source::Shared => match shared(START) {
                Shared::Ready(b) => Some(b),
                _ => None,
            },
        };
        self.at = self.blue.as_ref().and_then(|b| b.find(&self.hand));
        self.taken.clear();
        self.reviewed = None;
    }

    /// The blueprint and its decision for the table now.
    fn on_tree(&self) -> Option<(Arc<Blueprint>, usize)> {
        Some((self.blue.clone()?, self.at?))
    }

    fn keep(&mut self, act: Act) {
        if self.hand.actor() != Some(self.human) {
            return;
        }
        let judge = match (&self.solved, self.on_tree()) {
            (Some(s), _) if matches!(act, Act::Bet(_)) => {
                Judge::Round(s.game.clone(), s.line.clone())
            }
            (_, Some((b, n))) => Judge::Blueprint(b, n),
            _ => Judge::None,
        };
        let opp = if matches!(judge, Judge::None) {
            vec![]
        } else {
            self.range[self.bot].iter().map(|&x| x as f32).collect()
        };
        // A draw is named by the round it leads to.
        let street = if matches!(act, Act::Draw(_)) {
            self.hand.street().next().unwrap_or(Street::Draw3)
        } else {
            self.hand.street()
        };
        self.taken.push(Taken {
            street,
            pot: self.hand.pot(),
            hole: self.hand.hole(self.human),
            dead: self.dead[self.human],
            act,
            judge,
            opp,
        });
    }

    /// Follow the table in the blueprint after an action.
    fn step_tree(&mut self, a: Act) {
        if let Some((b, n)) = self.on_tree() {
            self.at = b.next(n, a).filter(|&k| b.find(&self.hand) == Some(k));
        }
    }

    pub fn deal_next(&mut self) -> Result<(), PlayError> {
        if !matches!(self.hand.phase(), Phase::Over | Phase::Showdown) {
            return Err(PlayError::HandNotOver);
        }
        // Every hand starts with the stacks the blueprint was solved for.
        self.won += self.hand.stacks()[self.human] as i64 - START as i64;
        self.log.push(format!(
            "Total so far: {:+} chips. Stacks are {START} again.",
            self.won
        ));
        self.hand_no += 1;
        let button = 1 - self.hand.button();
        self.hand = deal(self.seed, self.hand_no, [START, START], button)?;
        let ones = vec![1.0; combos().len()];
        self.range = [ones.clone(), ones];
        self.dead = [0; 2];
        self.solved = None;
        self.last_iters = 0;
        self.last_expl = None;
        let who = if button == self.human {
            "You have"
        } else {
            "Bot has"
        };
        self.log
            .push(format!("Hand {}. {who} the button.", self.hand_no));
        self.attach();
        self.advance()
    }

    pub fn human_bet(&mut self, action: BetAction) -> Result<(), PlayError> {
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Betting {
            return Err(PlayError::NotYourBet);
        }
        if !self.hand.legal_bets().contains(&action) {
            return Err(RuleError::IllegalBet(action).into());
        }
        self.keep(Act::Bet(action));
        self.bet(action)?;
        self.advance()
    }

    /// Throw the named cards of the human's current hole cards. Empty stands pat.
    pub fn human_discard(&mut self, discard: &str) -> Result<(), PlayError> {
        let hole = self.hand.hole(self.human);
        self.human_draw(discard_mask(hole, discard)?)
    }

    pub fn human_draw(&mut self, mask: u8) -> Result<(), PlayError> {
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Drawing {
            return Err(PlayError::NotYourDraw);
        }
        if mask <= 15 {
            self.keep(Act::Draw(mask));
        }
        self.draw(mask)?;
        self.advance()
    }

    fn who(&self, seat: usize) -> &'static str {
        if seat == self.human {
            "You"
        } else {
            "Bot"
        }
    }

    fn bet(&mut self, action: BetAction) -> Result<(), PlayError> {
        let seat = self.hand.actor().ok_or(PlayError::OutOfStep)?;
        self.hand.bet(action)?;
        self.log
            .push(format!("{}: {}.", self.who(seat), action.word()));
        if let (None, Some((b, n))) = (&self.solved, self.on_tree()) {
            if let Some(freq) = b.bet_freq(n, action) {
                weigh(&mut self.range[seat], freq.into_iter());
            }
        }
        self.step_tree(Act::Bet(action));
        if let Some(s) = &mut self.solved {
            let node = s.game.follow(&s.line)?;
            match s.game.action_index(node, action) {
                Some(ai) if s.game.actor_at(node) == Some(seat) => {
                    s.line.push(ai);
                    let freq = s.freq(node, ai);
                    weigh(&mut self.range[seat], freq.into_iter().map(f64::from));
                }
                _ => self.solved = None,
            }
        }
        if self.hand.phase() != Phase::Betting {
            self.solved = None;
        }
        Ok(())
    }

    fn draw(&mut self, mask: u8) -> Result<(), PlayError> {
        let seat = self.hand.actor().ok_or(PlayError::OutOfStep)?;
        let hole = self.hand.hole(seat);
        let left = self.hand.street().draws_left();
        self.hand.draw(mask)?;
        hole.iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .for_each(|(_, c)| self.dead[seat] |= 1 << c);
        let n = mask.count_ones() as u8;
        self.log.push(if n == 0 {
            format!("{}: stand pat.", self.who(seat))
        } else {
            format!("{}: draw {n}.", self.who(seat))
        });
        let mut r = match self.on_tree() {
            Some((b, k)) => b.advance(k, &self.range[seat], n),
            None => DrawTable::get().advance(&self.range[seat], left, Some(n), 3),
        };
        self.step_tree(Act::Draw(n));
        range::scale(&mut r);
        self.range[seat] = r;
        Ok(())
    }

    fn choose(&mut self, seat: usize) -> u8 {
        if let Some(st) = self
            .on_tree()
            .and_then(|(b, n)| b.strategy(n, self.hand.hole(seat)))
        {
            let a = if seat == self.human {
                st.iter()
                    .copied()
                    .max_by(|x, y| x.1.total_cmp(&y.1))
                    .unwrap()
                    .0
            } else {
                sample(&mut self.rng, &st)
            };
            if let Act::Draw(m) = a {
                return m;
            }
        }
        let seed = self.rng.next();
        let table = DrawTable::get();
        let left = self.hand.street().draws_left();
        let (hole, dead) = (self.hand.hole(seat), self.dead[seat]);
        if left > 1 {
            return choose_draw(table, hole, left as u8, dead, None, seed).best;
        }
        // Last draw: score hands against the opponent's range, drawn through if still to draw.
        let o = 1 - seat;
        let opp = if self.hand.has_acted(o) {
            self.range[o].clone()
        } else {
            table.advance(&self.range[o], 1, None, 2)
        };
        let ev = table.showdown_against(&opp);
        choose_draw(table, hole, 1, dead, Some(&Continuation { ev: &ev }), seed).best
    }

    fn ensure_solved(&mut self) -> Result<(), PlayError> {
        let street = self.hand.street();
        if self.solved.as_ref().is_some_and(|s| s.street == street) {
            return Ok(());
        }
        // Mid-round only after a raise past the tree: look two bets further.
        let made = self.hand.bets_made();
        let limit = if self.hand.has_acted(0) || self.hand.has_acted(1) {
            made.saturating_add(2)
        } else {
            self.budget.max_bets
        };
        let fresh = !self.hand.has_acted(0) && !self.hand.has_acted(1);
        let total = |p: usize| self.hand.stacks()[p] + self.hand.contrib(p);
        let key = (self.hand.button(), total(0).min(total(1)), self.budget);
        #[cfg(test)]
        if self.reduced {
            let cl = theta_draw::hands::classes::Classes::get();
            let mut ids: Vec<usize> = cl.rep.iter().map(|&i| i as usize).collect();
            for p in 0..2 {
                let i = theta_draw::hands::combo_index(self.hand.hole(p));
                let k = cl.of[i] as usize;
                if p == 1 && ids[k] == theta_draw::hands::combo_index(self.hand.hole(0)) {
                    ids.push(i);
                } else {
                    ids[k] = i;
                }
            }
            let reach = [0, 1].map(|p| {
                let m = cl.mean(&self.range[p]);
                ids.iter()
                    .enumerate()
                    .map(|(j, &i)| {
                        if j < cl.count() {
                            m[j] * cl.size[j] as f64
                        } else {
                            self.range[p][i]
                        }
                    })
                    .collect()
            });
            let left = street.draws_left();
            let leaf = (left > 0).then(|| DrawTable::get().leaf_on(left, &ids));
            let hands = Hands::new(ids.iter().map(|&i| combos()[i]).collect());
            let mut game = for_hand(&self.hand, hands, leaf, reach, Some(limit))?;
            game.iterate(if left == 0 {
                self.budget.last_iters
            } else {
                self.budget.street_iters
            });
            let mut s = Solved::new(Arc::new(game), street);
            s.ids = Some(ids);
            self.solved = Some(s);
            return Ok(());
        }
        let cacheable = fresh && street == Street::PreDraw;
        if cacheable {
            if let Some((_, g)) = PREDRAW.lock().unwrap().iter().find(|(k, _)| *k == key) {
                self.solved = Some(Solved::new(g.clone(), street));
                return Ok(());
            }
        }
        let mut game = for_hand(
            &self.hand,
            Hands::all(),
            leaf_for(street),
            self.range.clone(),
            Some(limit),
        )?;
        if street == Street::Draw3 {
            let e = game.solve(self.budget.last_iters, 0.01);
            self.last_iters = game.iterations();
            self.last_expl = Some(e);
            self.last_pot = game.pot();
        } else {
            game.iterate(self.budget.street_iters);
        }
        let game = Arc::new(game);
        if cacheable {
            let mut c = PREDRAW.lock().unwrap();
            if c.len() >= 4 {
                c.remove(0);
            }
            c.push((key, game.clone()));
        }
        self.solved = Some(Solved::new(game, street));
        Ok(())
    }

    fn bot_bet(&mut self) -> Result<BetAction, PlayError> {
        let legal = self.hand.legal_bets();
        let s = self.solved.as_ref().ok_or(PlayError::OutOfStep)?;
        let node = s.game.follow(&s.line)?;
        if s.game.actor_at(node) != Some(self.bot) {
            return Err(PlayError::OutOfStep);
        }
        let strat = s.game.strategy_for(node, self.hand.hole(self.bot))?;
        let options: Vec<(BetAction, f64)> = strat
            .into_iter()
            .filter(|(a, _)| legal.contains(a))
            .collect();
        let total: f64 = options.iter().map(|o| o.1).sum();
        if total <= 0.0 {
            return Ok(legal[0]);
        }
        let mut pick = self.rng.unit() * total;
        for &(a, p) in &options {
            pick -= p;
            if pick <= 0.0 {
                return Ok(a);
            }
        }
        Ok(options[options.len() - 1].0)
    }

    fn advance(&mut self) -> Result<(), PlayError> {
        self.hint = None;
        loop {
            match self.hand.phase() {
                Phase::Over | Phase::Showdown => {
                    self.finish_log();
                    return Ok(());
                }
                Phase::Betting => {
                    if self.hand.street() != Street::Draw3 && self.solved.is_none() {
                        if let Some((b, n)) = self.on_tree() {
                            if self.hand.actor() == Some(self.human) {
                                return Ok(());
                            }
                            if let Some(st) = b.strategy(n, self.hand.hole(self.bot)) {
                                if let Act::Bet(a) = sample(&mut self.rng, &st) {
                                    self.bet(a)?;
                                    continue;
                                }
                            }
                        }
                    }
                    self.ensure_solved()?;
                    if self.hand.actor() == Some(self.human) {
                        return Ok(());
                    }
                    let a = self.bot_bet()?;
                    self.bet(a)?;
                }
                Phase::Drawing => {
                    if self.hand.actor() == Some(self.human) {
                        self.hint = Some(self.choose(self.human));
                        return Ok(());
                    }
                    let m = self.choose(self.bot);
                    self.draw(m)?;
                }
            }
        }
    }

    /// Review of the human's decisions in the hand just finished.
    pub fn review(&mut self) -> Result<Vec<Reviewed>, PlayError> {
        if !matches!(self.hand.phase(), Phase::Over | Phase::Showdown) {
            return Err(PlayError::HandNotOver);
        }
        if let Some(r) = &self.reviewed {
            return Ok(r.clone());
        }
        // (Decisions of one round share its solve, which is measured once.)
        let mut measured: Vec<(&Arc<LastRound>, f64)> = vec![];
        let mut out: Vec<Reviewed> = Vec::with_capacity(self.taken.len());
        for (index, taken) in self.taken.iter().enumerate() {
            let seed = self.seed ^ ((self.hand_no as u64) << 20) ^ index as u64;
            let mut review = review_one(taken, self.budget.review_samples, seed);
            if let (JudgedBy::ExactRound, Judge::Round(game, _)) = (review.source, &taken.judge) {
                let known = measured
                    .iter()
                    .find(|(solved, _)| Arc::ptr_eq(solved, game));
                let off = known.map_or_else(|| game.largest_gain() / game.pot(), |known| known.1);
                measured.push((game, off));
                review.off = Some(off);
            }
            out.push(review);
        }
        self.reviewed = Some(out.clone());
        Ok(out)
    }

    fn bot_training(&self) -> bool {
        self.blue.is_none()
            && matches!(self.source, Source::Shared)
            && matches!(shared(START), Shared::Training { .. })
    }

    fn bot_status(&self) -> String {
        if let Some(b) = &self.blue {
            let off = if self.at.is_none() && self.hand.actor().is_some() {
                " This line is outside its tree, so the rest of the hand uses per-round solves."
            } else {
                ""
            };
            return format!("Blueprint bot: a solve of the whole hand at {} chips, {} passes over every hand.{off}", b.stack(), b.passes());
        }
        match &self.source {
            Source::Shared => match shared(START) {
                Shared::Training { done, of } => format!(
                    "Training the blueprint bot, {:.0}% done. Until then the quick bot plays.",
                    100.0 * done as f64 / of as f64
                ),
                Shared::Ready(_) => {
                    "The blueprint bot is ready and plays from the next hand.".into()
                }
                Shared::Failed(e) => {
                    format!("The blueprint bot could not be trained ({e}). The quick bot plays.")
                }
                Shared::Missing => "Quick bot.".into(),
            },
            _ => "Quick bot.".into(),
        }
    }

    fn finish_log(&mut self) {
        let net = self.hand.payouts()[self.human] as i64 - self.hand.contrib(self.human) as i64;
        let result = match net {
            n if n > 0 => format!("You win {n}."),
            n if n < 0 => format!("You lose {}.", -n),
            _ => "Split pot.".into(),
        };
        if self.hand.phase() == Phase::Showdown {
            let b = self.hand.hole(self.bot);
            self.log.push(format!(
                "Showdown: bot has {} ({}). {result}",
                hand_text(b),
                evaluate(b).name()
            ));
        } else {
            self.log.push(result);
        }
    }

    pub fn view(&self) -> PlayView {
        let phase = self.hand.phase();
        let actor = self.hand.actor();
        let hole = self.hand.hole(self.human);
        let over = matches!(phase, Phase::Showdown | Phase::Over);
        PlayView {
            hand_no: self.hand_no,
            street: self.hand.street(),
            phase,
            pot: if over { 0 } else { self.hand.pot() },
            stacks: self.hand.stacks().to_vec(),
            seats: vec![Seat::of(&self.hand, 0), Seat::of(&self.hand, 1)],
            folded: vec![self.hand.folded(0), self.hand.folded(1)],
            shown: [0, 1]
                .map(|s| {
                    let shows = phase == Phase::Showdown && s == self.bot;
                    shows.then(|| cards_view(self.hand.hole(s)))
                })
                .to_vec(),
            button: self.hand.button(),
            human: self.human,
            actor,
            hero: cards_view(hole),
            legal: self.hand.legal_bets(),
            drawing: phase == Phase::Drawing && actor == Some(self.human),
            draw_hint: self.hint.map(|m| {
                if m == 0 {
                    "stand pat".into()
                } else {
                    format!("throw {}", discard_text(hole, m))
                }
            }),
            your_turn: actor == Some(self.human),
            draw_counts: draw_counts(&self.hand),
            log: self.log.clone(),
            last_iterations: self.last_iters,
            last_exploitability: self.last_expl,
            last_pot: self.last_pot,
            draws_done: draws_done(&self.hand),
            cap: self.hand.cap_on(),
            bot_kind: if self.blue.is_some() {
                BotKind::Blueprint
            } else {
                BotKind::Quick
            },
            bot_status: self.bot_status(),
            bot_training: self.bot_training(),
        }
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
