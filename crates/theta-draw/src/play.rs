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

use crate::draw_solver::{choose_draw, discard_text, Continuation, DrawTable, Rng, OFF_POLICY};
use crate::hand::{BetAction, Hand, Phase, Setup, Street};
use crate::hands::combos;
use crate::last_round::{for_hand, Hands, LastRound, LastRoundSpot};
use crate::sampler::blueprint::{shared, Blueprint, Shared};
use crate::showdown::Kernel;
use crate::tree::Act;
use std::sync::{Arc, Mutex};
use theta_cards::badugi::{evaluate, hand_text};
use theta_cards::cards::Card;

const START: u32 = 200;

/// How hard the bot thinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Budget {
    pub last_iters: usize,
    pub street_iters: usize,
    /// Bets per round in the bot's tree. A raise past it makes the bot re-solve from there.
    pub max_bets: u8,
    /// Play-outs behind each reviewed blueprint decision.
    pub review_samples: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self { last_iters: 40, street_iters: 20, max_bets: 4, review_samples: 4000 }
    }
}

struct Solved {
    #[cfg(test)]
    ids: Option<Vec<usize>>,
    game: Arc<LastRound>,
    line: Vec<usize>,
    street: Street,
}

#[derive(Clone)]
enum Source {
    Quick,
    Shared,
    #[cfg(test)]
    Fixed(Arc<Blueprint>),
}

enum Judge {
    Round(Arc<LastRound>, Vec<usize>),
    Blueprint(Arc<Blueprint>, usize),
    None,
}

/// One decision of the human, kept for review.
struct Taken {
    street: &'static str,
    hole: [Card; 4],
    dead: u64,
    act: Act,
    judge: Judge,
    opp: Vec<f32>,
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

impl Solved {
    fn new(game: Arc<LastRound>, street: Street) -> Self {
        Self { #[cfg(test)] ids: None, game, line: Vec::new(), street }
    }

    fn freq(&self, node: usize, ai: usize) -> Vec<f32> {
        let f = self.game.action_freq(node, ai);
        #[cfg(test)]
        if let Some(ids) = &self.ids {
            let cl = crate::classes::Classes::get();
            let mut per = vec![0f32; cl.len()];
            for (&i, &x) in ids.iter().zip(&f) {
                per[cl.of[i] as usize] = x;
            }
            return cl.spread(&per);
        }
        f
    }
}

fn deal(seed: u64, hand_no: u32, stacks: [u32; 2], button: usize) -> Result<Hand, String> {
    let mut setup = Setup::heads_up(Rng::new(seed ^ ((hand_no as u64) << 32)).next());
    setup.stacks = stacks.to_vec();
    setup.button = button;
    Hand::start(setup)
}

fn draws_left(s: Street) -> usize {
    match s {
        Street::PreDraw => 3,
        Street::Draw1 => 2,
        Street::Draw2 => 1,
        Street::Draw3 => 0,
    }
}

fn leaf_for(s: Street) -> Option<Kernel> {
    let left = draws_left(s);
    (left > 0).then(|| DrawTable::get().leaf(left))
}

/// Pre-draw solves by button, effective stack and budget: that round starts the same every hand.
type PreDrawKey = (usize, u32, Budget);
static PREDRAW: Mutex<Vec<(PreDrawKey, Arc<LastRound>)>> = Mutex::new(Vec::new());

fn normalise(r: &mut [f64]) {
    let max = r.iter().copied().fold(0.0, f64::max);
    if max > 0.0 {
        r.iter_mut().for_each(|x| *x /= max);
    } else {
        r.iter_mut().for_each(|x| *x = 1.0);
    }
}

impl HuPlay {
    pub fn new(seed: u64) -> Result<Self, String> {
        Self::with_budget(seed, Budget::default())
    }

    pub fn with_budget(seed: u64, budget: Budget) -> Result<Self, String> {
        Self::open(seed, budget, Source::Quick)
    }

    /// Play against the shared blueprint. While it is still training, hands use the
    /// per-round solves; the first hand dealt after it is ready uses it.
    pub fn with_blueprint(seed: u64) -> Result<Self, String> {
        Self::open(seed, Budget::default(), Source::Shared)
    }

    fn open(seed: u64, budget: Budget, source: Source) -> Result<Self, String> {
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
            (Some(s), _) if matches!(act, Act::Bet(_)) => Judge::Round(s.game.clone(), s.line.clone()),
            (_, Some((b, n))) => Judge::Blueprint(b, n),
            _ => Judge::None,
        };
        let opp = if matches!(judge, Judge::None) { vec![] } else { self.range[self.bot].iter().map(|&x| x as f32).collect() };
        let street = if matches!(act, Act::Draw(_)) { ["", "draw 3", "draw 2", "draw 1"][draws_left(self.hand.street())] } else { street_name(self.hand.street()) };
        self.taken.push(Taken { street, hole: self.hand.hole(self.human), dead: self.dead[self.human], act, judge, opp });
    }

    /// Follow the table in the blueprint after an action.
    fn step_tree(&mut self, a: Act) {
        if let Some((b, n)) = self.on_tree() {
            self.at = b.next(n, a).filter(|&k| b.find(&self.hand) == Some(k));
        }
    }

    pub fn deal_next(&mut self) -> Result<(), String> {
        if !matches!(self.hand.phase(), Phase::Over | Phase::Showdown) {
            return Err("finish this hand first".into());
        }
        // Every hand starts with the stacks the blueprint was solved for.
        self.won += self.hand.stacks()[self.human] as i64 - START as i64;
        self.log.push(format!("Total so far: {:+} chips. Stacks are {START} again.", self.won));
        self.hand_no += 1;
        let button = 1 - self.hand.button();
        self.hand = deal(self.seed, self.hand_no, [START, START], button)?;
        let ones = vec![1.0; combos().len()];
        self.range = [ones.clone(), ones];
        self.dead = [0; 2];
        self.solved = None;
        self.last_iters = 0;
        self.last_expl = None;
        let who = if button == self.human { "You have" } else { "Bot has" };
        self.log.push(format!("Hand {}. {who} the button.", self.hand_no));
        self.attach();
        self.advance()
    }

    pub fn human_bet(&mut self, action: BetAction) -> Result<(), String> {
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Betting {
            return Err("not your betting turn".into());
        }
        if !self.hand.legal_bets().contains(&action) {
            return Err(format!("{} is not legal now", action.word()));
        }
        self.keep(Act::Bet(action));
        self.bet(action)?;
        self.advance()
    }

    /// Throw the named cards of the human's current hole cards. Empty stands pat.
    pub fn human_discard(&mut self, discard: &str) -> Result<(), String> {
        let hole = self.hand.hole(self.human);
        let mut mask = 0u8;
        let chars: Vec<char> = discard.chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
        if chars.len() % 2 != 0 {
            return Err("discard cards come in rank-suit pairs".into());
        }
        for pair in chars.chunks(2) {
            let name: String = pair.iter().collect();
            let card = theta_cards::cards::parse_card(&name).ok_or_else(|| format!("could not parse card {name}"))?;
            let slot = hole.iter().position(|&c| c == card).ok_or_else(|| format!("{name} is not in your hand"))?;
            if mask & (1 << slot) != 0 {
                return Err(format!("{name} is named twice"));
            }
            mask |= 1 << slot;
        }
        self.human_draw(mask)
    }

    pub fn human_draw(&mut self, mask: u8) -> Result<(), String> {
        if self.hand.actor() != Some(self.human) || self.hand.phase() != Phase::Drawing {
            return Err("not your draw turn".into());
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

    fn bet(&mut self, action: BetAction) -> Result<(), String> {
        let seat = self.hand.actor().ok_or("nobody to act")?;
        self.hand.bet(action)?;
        self.log.push(format!("{}: {}.", self.who(seat), action.word()));
        if let (None, Some((b, n))) = (&self.solved, self.on_tree()) {
            if let Some(freq) = b.bet_freq(n, action) {
                weigh(&mut self.range[seat], freq.into_iter());
            }
        }
        self.step_tree(Act::Bet(action));
        if let Some(s) = &mut self.solved {
            let node = s.game.follow(&s.line)?;
            match s.game.action_index(node, action.word()) {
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

    fn draw(&mut self, mask: u8) -> Result<(), String> {
        let seat = self.hand.actor().ok_or("nobody to act")?;
        let hole = self.hand.hole(seat);
        let left = draws_left(self.hand.street());
        self.hand.draw(mask)?;
        for i in 0..4 {
            if mask & (1 << i) != 0 {
                self.dead[seat] |= 1 << hole[i];
            }
        }
        let n = mask.count_ones() as u8;
        self.log.push(if n == 0 { format!("{}: stand pat.", self.who(seat)) } else { format!("{}: draw {n}.", self.who(seat)) });
        let mut r = match self.on_tree() {
            Some((b, k)) => b.advance(k, &self.range[seat], n),
            None => DrawTable::get().advance(&self.range[seat], left, Some(n), 3),
        };
        self.step_tree(Act::Draw(n));
        normalise(&mut r);
        self.range[seat] = r;
        Ok(())
    }

    fn choose(&mut self, seat: usize) -> u8 {
        if let Some(st) = self.on_tree().and_then(|(b, n)| b.strategy(n, self.hand.hole(seat))) {
            let a = if seat == self.human { st.iter().copied().max_by(|x, y| x.1.total_cmp(&y.1)).unwrap().0 } else { sample(&mut self.rng, &st) };
            if let Act::Draw(m) = a {
                return m;
            }
        }
        let seed = self.rng.next();
        let table = DrawTable::get();
        let left = draws_left(self.hand.street());
        let (hole, dead) = (self.hand.hole(seat), self.dead[seat]);
        if left > 1 {
            return choose_draw(table, hole, left as u8, dead, None, seed).best;
        }
        // Last draw: score hands against the opponent's range, drawn through if still to draw.
        let o = 1 - seat;
        let opp = if self.hand.has_acted(o) { self.range[o].clone() } else { table.advance(&self.range[o], 1, None, 2) };
        let ev = table.showdown_against(&opp);
        choose_draw(table, hole, 1, dead, Some(&Continuation { ev: &ev }), seed).best
    }

    fn ensure_solved(&mut self) -> Result<(), String> {
        let street = self.hand.street();
        if self.solved.as_ref().is_some_and(|s| s.street == street) {
            return Ok(());
        }
        // Mid-round only after a raise past the tree: look two bets further.
        let made = self.hand.bets_made();
        let limit = if self.hand.has_acted(0) || self.hand.has_acted(1) { made.saturating_add(2) } else { self.budget.max_bets };
        let fresh = !self.hand.has_acted(0) && !self.hand.has_acted(1);
        let total = |p: usize| self.hand.stacks()[p] + self.hand.contrib(p);
        let key = (self.hand.button(), total(0).min(total(1)), self.budget);
        #[cfg(test)]
        if self.reduced {
            let cl = crate::classes::Classes::get();
            let mut ids: Vec<usize> = cl.rep.iter().map(|&i| i as usize).collect();
            for p in 0..2 {
                let i = crate::hands::combo_index(self.hand.hole(p));
                let k = cl.of[i] as usize;
                if p == 1 && ids[k] == crate::hands::combo_index(self.hand.hole(0)) {
                    ids.push(i);
                } else {
                    ids[k] = i;
                }
            }
            let reach = [0, 1].map(|p| {
                let m = cl.mean(&self.range[p]);
                ids.iter().enumerate().map(|(j, &i)| if j < cl.len() { m[j] * cl.size[j] as f64 } else { self.range[p][i] }).collect()
            });
            let left = draws_left(street);
            let leaf = (left > 0).then(|| DrawTable::get().leaf_on(left, &ids));
            let hands = Hands::new(ids.iter().map(|&i| combos()[i]).collect());
            let mut game = for_hand(&self.hand, hands, leaf, reach, Some(limit))?;
            game.iterate(if left == 0 { self.budget.last_iters } else { self.budget.street_iters });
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
        let mut game = for_hand(&self.hand, Hands::all(), leaf_for(street), self.range.clone(), Some(limit))?;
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

    fn bot_bet(&mut self) -> Result<BetAction, String> {
        let legal = self.hand.legal_bets();
        let s = self.solved.as_ref().ok_or("no solve")?;
        let node = s.game.follow(&s.line)?;
        if s.game.actor_at(node) != Some(self.bot) {
            return Err("solver tree and table disagree on who acts".into());
        }
        let strat = s.game.strategy_for(node, self.hand.hole(self.bot))?;
        let options: Vec<(BetAction, f64)> =
            strat.iter().filter_map(|(a, p)| BetAction::parse(a).filter(|b| legal.contains(b)).map(|b| (b, *p))).collect();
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

    fn advance(&mut self) -> Result<(), String> {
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
    pub fn review(&mut self) -> Result<Vec<Reviewed>, String> {
        if !matches!(self.hand.phase(), Phase::Over | Phase::Showdown) {
            return Err("finish this hand first".into());
        }
        if let Some(r) = &self.reviewed {
            return Ok(r.clone());
        }
        let out: Vec<Reviewed> = self.taken.iter().enumerate().map(|(k, t)| review_one(t, self.budget.review_samples, self.seed ^ ((self.hand_no as u64) << 20) ^ k as u64)).collect();
        self.reviewed = Some(out.clone());
        Ok(out)
    }

    fn bot_status(&self) -> String {
        if let Some(b) = &self.blue {
            let acc = b.gain.map_or(String::new(), |(g, e)| format!(", a trained opponent wins at least {g:.2} ± {e:.2} chips per hand from it"));
            let off = if self.at.is_none() && self.hand.actor().is_some() { " This line is outside its tree, so the rest of the hand uses per-round solves." } else { "" };
            return format!("Blueprint bot: sampled full-hand solve at {} chips, {} iterations, {} strength buckets{acc}.{off}", b.stack(), b.iterations(), b.buckets());
        }
        match &self.source {
            Source::Shared => match shared(START) {
                Shared::Training { done, of } => format!("Training the blueprint bot, {:.0}% done. Until then the quick bot plays.", 100.0 * done as f64 / of as f64),
                Shared::Ready(_) => "The blueprint bot is ready and plays from the next hand.".into(),
                Shared::Failed(e) => format!("The blueprint bot could not be trained ({e}). The quick bot plays."),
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
            self.log.push(format!("Showdown: bot has {} ({}). {result}", hand_text(b), evaluate(b).name()));
        } else {
            self.log.push(result);
        }
    }

    fn draws_done(&self, seat: usize) -> usize {
        let before = 3 - draws_left(self.hand.street());
        before + usize::from(self.hand.phase() == Phase::Drawing && self.hand.has_acted(seat))
    }

    pub fn view(&self) -> PlayView {
        let phase = self.hand.phase();
        let actor = self.hand.actor();
        let hole = self.hand.hole(self.human);
        let over = matches!(phase, Phase::Showdown | Phase::Over);
        let counts = |s| [self.hand.draw_count(s, 0), self.hand.draw_count(s, 1), self.hand.draw_count(s, 2)];
        PlayView {
            hand_no: self.hand_no,
            street: street_name(self.hand.street()),
            phase: phase_name(phase),
            pot: if over { 0 } else { self.hand.pot() },
            stacks: [self.hand.stacks()[0], self.hand.stacks()[1]],
            button: self.hand.button(),
            human: self.human,
            actor,
            hero: cards_view(hole),
            bot: (phase == Phase::Showdown).then(|| cards_view(self.hand.hole(self.bot))),
            legal: self.hand.legal_bets().into_iter().map(BetAction::word).collect(),
            drawing: phase == Phase::Drawing && actor == Some(self.human),
            draw_hint: self.hint.map(|m| if m == 0 { "stand pat".into() } else { format!("throw {}", discard_text(hole, m)) }),
            your_turn: actor == Some(self.human),
            draw_counts: [counts(0), counts(1)],
            log: self.log.clone(),
            last_iterations: self.last_iters,
            last_exploitability: self.last_expl,
            last_pot: self.last_pot,
            draws_done: [self.draws_done(0), self.draws_done(1)],
            bunching: "none",
            cap: self.hand.cap_on(),
            bot_kind: if self.blue.is_some() { "blueprint" } else { "quick" },
            bot_status: self.bot_status(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct HandView {
    pub cards: String,
    pub name: String,
    pub size: u8,
    pub live: u8,
}

fn cards_view(cards: [Card; 4]) -> HandView {
    let h = evaluate(cards);
    HandView { cards: hand_text(cards), name: h.name(), size: h.size, live: h.live }
}

#[derive(Clone, Debug)]
pub struct PlayView {
    pub hand_no: u32,
    pub street: &'static str,
    pub phase: &'static str,
    pub pot: u32,
    pub stacks: [u32; 2],
    pub button: usize,
    pub human: usize,
    pub actor: Option<usize>,
    pub hero: HandView,
    pub bot: Option<HandView>,
    pub legal: Vec<&'static str>,
    pub drawing: bool,
    pub draw_hint: Option<String>,
    pub your_turn: bool,
    pub draw_counts: [[u8; 3]; 2],
    pub log: Vec<String>,
    pub last_iterations: usize,
    pub last_exploitability: Option<f64>,
    /// Pot at the start of that solve.
    pub last_pot: f64,
    /// How many of `draw_counts` have happened.
    pub draws_done: [usize; 2],
    pub bunching: &'static str,
    pub cap: bool,
    /// "blueprint" or "quick": the bot playing this hand.
    pub bot_kind: &'static str,
    pub bot_status: String,
}

/// One reviewed decision. Values are net chips for the human.
#[derive(Clone, Debug)]
pub struct Reviewed {
    pub street: &'static str,
    pub draw: bool,
    pub cards: String,
    pub action: String,
    /// What judged it: "exact", "blueprint", "check-down" or "none".
    pub source: &'static str,
    /// Action, how often the solver takes it, its value.
    pub options: Vec<(String, f64, f64)>,
    /// Value of the best option less the value of the one taken; 0 when too small to tell
    /// apart. None when not judged.
    pub loss: Option<f64>,
    /// Sampling error of the values; 0 for exact ones.
    pub error: f64,
    pub verdict: &'static str,
}

fn act_word(hole: [Card; 4], a: Act) -> String {
    match a {
        Act::Bet(b) => b.word().into(),
        Act::Draw(0) => "stand pat".into(),
        Act::Draw(m) => format!("throw {}", discard_text(hole, m)),
    }
}

fn review_one(t: &Taken, samples: usize, seed: u64) -> Reviewed {
    // The bot cannot hold a card the human threw.
    let opp: Vec<f64> = t.opp.iter().zip(combos()).map(|(&x, c)| if c.mask & t.dead == 0 { x as f64 } else { 0.0 }).collect();
    let mut r = Reviewed { street: t.street, draw: matches!(t.act, Act::Draw(_)), cards: hand_text(t.hole), action: act_word(t.hole, t.act), source: "none", options: vec![], loss: None, error: 0.0, verdict: "not judged" };
    let judged = match &t.judge {
        Judge::None => None,
        Judge::Round(g, line) => (|| {
            let st = g.strategy_for(g.follow(line).ok()?, t.hole).ok()?;
            let v = g.action_values(line, t.hole, &opp).ok()?;
            Some((if t.street == "draw 3" { "exact" } else { "check-down" }, st.iter().zip(v).map(|(s, v)| (s.0.to_string(), s.1, v.1)).collect::<Vec<_>>(), 0.0))
        })(),
        Judge::Blueprint(b, n) => (|| {
            let st = b.strategy(*n, t.hole)?;
            let v = b.values(*n, t.hole, t.dead, &opp, samples, seed)?;
            let err = v.iter().map(|x| x.2).fold(0.0, f64::max);
            Some(("blueprint", st.iter().zip(v).map(|(s, v)| (act_word(t.hole, s.0), s.1, v.1)).collect(), err))
        })(),
    };
    let Some((source, options, err)) = judged else { return r };
    r.source = source;
    r.error = err;
    r.options = options;
    let Some(mine) = r.options.iter().find(|o| o.0 == r.action) else {
        r.verdict = "outside the solver's choices";
        return r;
    };
    let best = r.options.iter().map(|o| o.2).fold(f64::NEG_INFINITY, f64::max);
    let loss = best - mine.2;
    r.loss = Some(loss);
    // By value alone: where a strategy was hardly trained, how often it takes an action says nothing.
    r.verdict = if loss <= (2.0 * err).max(0.5) {
        r.loss = Some(0.0);
        "good"
    } else if loss < 5.0 {
        "small mistake"
    } else {
        "mistake"
    };
    r
}

fn sample(rng: &mut Rng, st: &[(Act, f64)]) -> Act {
    let mut u = rng.unit() * st.iter().map(|x| x.1).sum::<f64>();
    for &(a, p) in st {
        u -= p;
        if u < 0.0 {
            return a;
        }
    }
    st[st.len() - 1].0
}

/// Keep a little of every hand, so an unexpected action leaves a range.
fn weigh(r: &mut [f64], freq: impl Iterator<Item = f64>) {
    for (x, f) in r.iter_mut().zip(freq) {
        *x *= (1.0 - OFF_POLICY) * f + OFF_POLICY;
    }
    normalise(r);
}

fn street_name(s: Street) -> &'static str {
    match s {
        Street::PreDraw => "pre-draw",
        Street::Draw1 => "draw 1",
        Street::Draw2 => "draw 2",
        Street::Draw3 => "draw 3",
    }
}

fn phase_name(p: Phase) -> &'static str {
    match p {
        Phase::Betting => "betting",
        Phase::Drawing => "drawing",
        Phase::Showdown => "showdown",
        Phase::Over => "over",
    }
}

/// Solve the last round between two ranges that drew three times from a random deal, and
/// return the strategy of one hand at the first action.
pub fn solve_last_round_hand(cards: [Card; 4], iterations: usize, cap: bool) -> Result<LastRoundReport, String> {
    let spot = if cap { LastRoundSpot::small() } else { LastRoundSpot::play(8.0, 2.0, 20.0, 20.0, false) };
    let mut r = DrawTable::get().final_range().to_vec();
    normalise(&mut r);
    let mut lr = LastRound::build(Hands::all(), None, spot, 1, [0.0; 2], [r.clone(), r])?;
    lr.iterate(iterations.clamp(1, 500));
    let strat = lr.strategy_for(lr.root(), cards)?;
    Ok(LastRoundReport {
        cards: hand_text(cards),
        name: evaluate(cards).name(),
        iterations: lr.iterations(),
        exploitability: lr.exploitability(),
        pot: lr.pot(),
        actions: strat.into_iter().map(|(a, p)| (a.to_string(), p)).collect(),
        bunching: "none",
        hands: lr.hands(),
    })
}

#[derive(Clone, Debug)]
pub struct LastRoundReport {
    pub cards: String,
    pub name: String,
    pub iterations: usize,
    pub exploitability: f64,
    pub pot: f64,
    pub actions: Vec<(String, f64)>,
    pub bunching: &'static str,
    pub hands: usize,
}

#[cfg(test)]
mod tests {
    /// An action taken often is still a mistake when its value says so, and the bot cannot hold a thrown card.
    #[test]
    fn a_review_judges_by_value() {
        let h = |s: &str| theta_cards::badugi::parse_hand(s).unwrap();
        let mut setup = Setup::heads_up(1);
        setup.stacks = vec![200; 2];
        let mut hand = Hand::start(setup).unwrap();
        crate::tree::skip_to(&mut hand, 0).unwrap();
        hand.bet(BetAction::Bet).unwrap();
        // Not trained at all: every action a third of the time.
        let hole = h("As2h3d4c");
        let taken = |act, dead, opp: Vec<f32>| {
            let ones = vec![1.0; combos().len()];
            let g = for_hand(&hand, Hands::all(), None, [ones.clone(), ones], Some(4)).unwrap();
            Taken { street: "draw 3", hole, dead, act: Act::Bet(act), judge: Judge::Round(Arc::new(g), vec![]), opp }
        };
        let fold = review_one(&taken(BetAction::Fold, 0, vec![1.0; combos().len()]), 1, 1);
        assert!(fold.options[0].1 > 0.1, "{fold:?}");
        assert_eq!(fold.verdict, "mistake");
        assert!(fold.loss.unwrap() > 15.0);
        // The only hand that ties is ruled out by a thrown card, so a call wins the whole pot.
        let mut opp = vec![0f32; combos().len()];
        for s in ["Ah2s3c4d", "KsQhJdTc"] {
            opp[crate::hands::combo_index(h(s))] = 1.0;
        }
        let call = |dead| review_one(&taken(BetAction::Call, dead, opp.clone()), 1, 1).options[1].2;
        assert!(call(theta_cards::cards::mask_of(&[h("Ah2s3c4d")[0]])) > call(0) + 5.0);
    }

    use super::*;

    const QUICK: Budget = Budget { last_iters: 4, street_iters: 4, max_bets: 3, review_samples: 200 };

    fn blue(seed: u64) -> HuPlay {
        HuPlay::open(seed, QUICK, Source::Fixed(crate::sampler::blueprint::small())).unwrap()
    }

    #[test]
    fn blueprint_bot_plays_its_strategy_from_both_seats() {
        let b = crate::sampler::blueprint::small();
        let mut g = blue(4);
        assert!(g.review().is_err());
        for hand in 0..4 {
            if hand > 0 {
                g.deal_next().unwrap();
            }
            assert_eq!(g.view().bot_kind, "blueprint");
            let mut k = 0;
            while g.view().your_turn {
                let v = g.view();
                if g.hand.street() != Street::Draw3 && !v.drawing {
                    assert!(g.solved.is_none(), "earlier rounds come from the blueprint");
                    assert_eq!(b.find(&g.hand), g.at);
                    assert!(g.at.is_some());
                }
                if v.drawing {
                    assert!(v.draw_hint.is_some());
                }
                passive(&mut g);
                k += 1;
            }
            let r = g.review().unwrap();
            assert_eq!(r.len(), k);
            assert_eq!(r[0].source, "blueprint");
            for x in &r {
                if x.source != "none" {
                    assert!(x.loss.unwrap() >= 0.0, "{x:?}");
                    assert!((x.options.iter().map(|o| o.1).sum::<f64>() - 1.0).abs() < 1e-4);
                }
            }
        }
        // The bot on the button takes an action its strategy allows, and its range follows.
        let mut seen = 0;
        for seed in 0..6 {
            let mut g = blue(seed);
            g.human_bet(BetAction::Fold).unwrap();
            g.deal_next().unwrap();
            let first = g.log.iter().rev().find(|l| l.starts_with("Bot:")).unwrap().clone();
            let a = BetAction::parse(first.trim_start_matches("Bot: ").trim_end_matches('.')).unwrap();
            let st = b.strategy(0, g.hand.hole(1)).unwrap();
            assert!(st.iter().any(|x| x.0 == Act::Bet(a) && x.1 > 0.0));
            let f = b.bet_freq(0, a).unwrap();
            let mut want = vec![1.0; f.len()];
            weigh(&mut want, f.into_iter());
            assert_eq!(g.range[1], want);
            seen += 1;
        }
        assert_eq!(seen, 6);
    }

    #[test]
    fn leaving_the_blueprint_tree_falls_back() {
        let mut g = blue(1);
        g.human_bet(BetAction::Call).unwrap();
        assert!(g.view().drawing);
        g.human_draw(15).unwrap();
        assert!(g.at.is_none());
        assert!(g.view().bot_status.contains("outside its tree"));
        finish(&mut g);
        let r = g.review().unwrap();
        assert_eq!(r[1].verdict, "outside the solver's choices");
        assert_eq!(r[2].source, "check-down");
    }

    #[test]
    fn reduced_solves_play_out() {
        let mut g = HuPlay::with_budget(6, QUICK).unwrap();
        g.reduced = true;
        g.solved = None;
        g.ensure_solved().unwrap();
        let s = g.solved.as_ref().unwrap();
        let i = crate::hands::combo_index(g.hand.hole(0));
        let st = s.game.strategy_for(s.game.root(), g.hand.hole(0)).unwrap();
        assert!((s.freq(s.game.root(), 1)[i] as f64 - st[1].1).abs() < 1e-6);
        finish(&mut g);
        g.deal_next().unwrap();
        finish(&mut g);
    }

    #[test]
    fn review_marks_a_folded_monster() {
        let mut g = blue(2);
        g.hand.set_hole(0, theta_cards::badugi::parse_hand("As2h3d4c").unwrap());
        g.human_bet(BetAction::Fold).unwrap();
        let r = g.review().unwrap();
        assert_eq!(r[0].options[0].2, -5.0);
        assert_eq!(r[0].verdict, "mistake");
    }

    fn passive(g: &mut HuPlay) {
        let v = g.view();
        if v.drawing {
            let m = g.hint.unwrap();
            g.human_draw(m).unwrap();
        } else {
            g.human_bet(if v.legal.contains(&"check") { BetAction::Check } else { BetAction::Call }).unwrap();
        }
    }

    fn finish(g: &mut HuPlay) {
        for _ in 0..100 {
            let v = g.view();
            if v.phase == "showdown" || v.phase == "over" {
                return;
            }
            assert!(v.your_turn);
            let s = g.solved.as_ref();
            if !v.drawing {
                let s = s.expect("a solve for this round");
                assert_eq!(s.game.actor_at(s.game.follow(&s.line).unwrap()), Some(g.human));
            } else {
                assert!(v.draw_hint.is_some());
            }
            passive(g);
        }
        panic!("hand did not finish");
    }

    #[test]
    fn the_human_keeps_the_seat_and_every_hand_starts_alike() {
        let mut g = HuPlay::with_budget(1, QUICK).unwrap();
        g.human_bet(BetAction::Fold).unwrap();
        assert_eq!(g.view().stacks, [195, 205]);
        assert!(g.view().bot.is_none(), "a folded hand is not shown");
        g.deal_next().unwrap();
        let v = g.view();
        assert_eq!((v.human, v.button), (0, 1));
        assert_eq!(g.hand.stacks()[0] + g.hand.contrib(0), 200);
        assert_eq!(g.won, -5);
        assert_eq!(v.hero.cards, hand_text(g.hand.hole(0)));
    }

    #[test]
    fn bot_answers_the_action_taken() {
        let mut g = HuPlay::with_budget(2, QUICK).unwrap();
        let s = g.solved.as_ref().unwrap();
        assert_eq!(s.game.action_names(s.game.root()), ["fold", "call", "raise"]);
        g.bet(BetAction::Raise).unwrap();
        let s = g.solved.as_ref().unwrap();
        let node = s.game.follow(&s.line).unwrap();
        assert_eq!(s.game.actor_at(node), Some(1));
        assert_eq!(s.game.action_names(node), ["fold", "call", "raise"]);
    }

    #[test]
    fn whole_hands_play_out_and_raises_past_the_tree_are_answered() {
        let mut g = HuPlay::with_budget(3, QUICK).unwrap();
        for _ in 0..6 {
            if g.view().legal.contains(&"raise") {
                g.human_bet(BetAction::Raise).unwrap();
            }
        }
        finish(&mut g);
        for _ in 0..3 {
            g.deal_next().unwrap();
            finish(&mut g);
            assert_eq!(g.view().stacks.iter().sum::<u32>(), 2 * START);
        }
    }

    /// Train the shared blueprint, then let it play the quick bot. Each deal is played twice
    /// with the cards swapped.
    #[test]
    #[ignore]
    fn blueprint_against_quick() {
        let b = loop {
            match shared(START) {
                Shared::Ready(b) => break b,
                Shared::Failed(e) => panic!("{e}"),
                _ => std::thread::sleep(std::time::Duration::from_secs(5)),
            }
        };
        eprintln!("B gain {:?}", b.gain);
        let budget = Budget { last_iters: 20, street_iters: 20, max_bets: 4, review_samples: 1 };
        let hands: u32 = std::env::var("HANDS").ok().and_then(|x| x.parse().ok()).unwrap_or(200);
        let run = |w: u32| -> Vec<f64> {
            let mut g = HuPlay::with_budget(9 + w as u64, budget).unwrap();
            g.reduced = true;
            let mut out = vec![];
            for k in (w..hands).step_by(8) {
                let mut x = 0.0;
                for swap in [false, true] {
                    g.hand = deal(9, k, [START, START], (k / 8 % 2) as usize).unwrap();
                    if swap {
                        let (a, c) = (g.hand.hole(0), g.hand.hole(1));
                        g.hand.set_hole(0, c);
                        g.hand.set_hole(1, a);
                    }
                    g.range = [vec![1.0; combos().len()], vec![1.0; combos().len()]];
                    g.dead = [0; 2];
                    g.solved = None;
                    g.log.clear();
                    g.advance().unwrap();
                    while g.hand.actor() == Some(0) {
                        let st = b.find(&g.hand).and_then(|n| b.strategy(n, g.hand.hole(0)));
                        match st.map(|st| sample(&mut g.rng, &st)) {
                            Some(Act::Bet(a)) => g.bet(a).unwrap(),
                            Some(Act::Draw(m)) => g.draw(m).unwrap(),
                            None if g.hand.phase() == Phase::Drawing => g.draw(g.hint.unwrap()).unwrap(),
                            None => {
                                let l = g.hand.legal_bets();
                                g.bet(if l.contains(&BetAction::Check) { BetAction::Check } else { BetAction::Call }).unwrap();
                            }
                        }
                        g.advance().unwrap();
                    }
                    x += (g.hand.payouts()[0] as f64 - g.hand.contrib(0) as f64) / 2.0;
                }
                eprintln!("B deal {k}: {x}");
                out.push(x);
            }
            out
        };
        let all: Vec<f64> = std::thread::scope(|sc| {
            let run = &run;
            let hs: Vec<_> = (0..8).map(|w| sc.spawn(move || run(w))).collect();
            hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        let n = all.len() as f64;
        let m = all.iter().sum::<f64>() / n;
        let var = all.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n;
        eprintln!("B {n} deals: {m:.2} +- {:.2}", (var / n).sqrt());
    }

    #[test]
    #[ignore]
    fn play_timing() {
        let t = std::time::Instant::now();
        DrawTable::get();
        eprintln!("draw table {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let mut g = HuPlay::new(5).unwrap();
        eprintln!("first deal {:?}", t.elapsed());
        for _ in 0..4 {
            while g.view().your_turn {
                let t = std::time::Instant::now();
                passive(&mut g);
                let v = g.view();
                if t.elapsed().as_millis() > 200 {
                    let e = v.last_exploitability.map(|e| 100.0 * e / v.last_pot);
                    eprintln!("  {:?} -> {} ({} iterations, {e:?}% pot)", t.elapsed(), v.street, v.last_iterations);
                }
            }
            g.deal_next().unwrap();
        }
        eprintln!("{}", g.log.join("\n"));
    }

    #[test]
    fn last_round_solve_returns_a_mix() {
        let cards = theta_cards::badugi::parse_hand("As2h3d4c").unwrap();
        let r = solve_last_round_hand(cards, 3, true).unwrap();
        assert_eq!(r.hands, 270_725);
        let sum: f64 = r.actions.iter().map(|(_, p)| p).sum();
        assert!((sum - 1.0).abs() < 1e-6);
    }
}
