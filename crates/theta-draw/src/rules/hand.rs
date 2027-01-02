//! One Badugi hand: blinds, limit betting, draws, showdown, side pots.

use super::deck::Deck;
use super::RuleError;
use crate::{MAX_PLAYERS, MIN_PLAYERS};
use theta_cards::badugi::evaluate;
use theta_cards::cards::Card;

/// Betting or drawing street.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Street {
    PreDraw,
    Draw1,
    Draw2,
    Draw3,
}

impl Street {
    pub const ALL: [Street; 4] = [Street::PreDraw, Street::Draw1, Street::Draw2, Street::Draw3];

    pub fn index(self) -> usize {
        self as usize
    }
    pub fn next(self) -> Option<Street> {
        match self {
            Street::PreDraw => Some(Street::Draw1),
            Street::Draw1 => Some(Street::Draw2),
            Street::Draw2 => Some(Street::Draw3),
            Street::Draw3 => None,
        }
    }
}

impl Street {
    /// Draws still to come.
    pub fn draws_left(self) -> usize {
        3 - self.index()
    }

    pub fn word(self) -> &'static str {
        match self {
            Street::PreDraw => "pre-draw",
            Street::Draw1 => "draw 1",
            Street::Draw2 => "draw 2",
            Street::Draw3 => "draw 3",
        }
    }
}

impl Phase {
    pub fn word(self) -> &'static str {
        match self {
            Phase::Betting => "betting",
            Phase::Drawing => "drawing",
            Phase::Showdown => "showdown",
            Phase::Over => "over",
        }
    }
}

/// Types that are shown by their `word`.
#[macro_export]
macro_rules! shown_by_word {
    ($($of:ty),+) => {$(
        impl std::fmt::Display for $of {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.word())
            }
        }
    )+};
}

shown_by_word!(Street, Phase, BetAction);

/// What the hand is waiting for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Betting,
    Drawing,
    Showdown,
    Over,
}

/// A betting action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BetAction {
    Fold,
    Check,
    Call,
    Bet,
    Raise,
}

impl BetAction {
    pub const ALL: [BetAction; 5] = [
        BetAction::Fold,
        BetAction::Check,
        BetAction::Call,
        BetAction::Bet,
        BetAction::Raise,
    ];

    pub fn word(self) -> &'static str {
        match self {
            BetAction::Fold => "fold",
            BetAction::Check => "check",
            BetAction::Call => "call",
            BetAction::Bet => "bet",
            BetAction::Raise => "raise",
        }
    }

    pub fn parse(s: &str) -> Option<BetAction> {
        Self::ALL.into_iter().find(|a| a.word() == s)
    }
}

/// The chips of a fixed-limit game. One number sets them all: the big blind is a small bet, the small blind half of it,
/// and the bets of the last two rounds are twice as large.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stakes {
    small_bet: u32,
}

impl Stakes {
    /// Limit 10/20, blinds 5/10.
    pub const TEN_TWENTY: Stakes = Stakes { small_bet: 10 };

    pub fn new(small_bet: u32) -> Result<Stakes, RuleError> {
        if small_bet == 0 || small_bet % 2 != 0 {
            return Err(RuleError::OddStakes(small_bet));
        }
        Ok(Stakes { small_bet })
    }

    pub fn small_blind(self) -> u32 {
        self.small_bet / 2
    }

    pub fn big_blind(self) -> u32 {
        self.small_bet
    }

    pub fn small_bet(self) -> u32 {
        self.small_bet
    }

    pub fn big_bet(self) -> u32 {
        2 * self.small_bet
    }

    /// The bet of a round.
    pub fn bet(self, street: Street) -> u32 {
        match street {
            Street::PreDraw | Street::Draw1 => self.small_bet(),
            Street::Draw2 | Street::Draw3 => self.big_bet(),
        }
    }
}

/// How to start a hand.
#[derive(Clone, Debug)]
pub struct Setup {
    pub stacks: Vec<u32>,
    pub button: usize,
    pub stakes: Stakes,
    /// Players still in the tournament, including those not in this hand. Cap uses this.
    pub players_left_in_event: usize,
    pub seed: u64,
}

impl Setup {
    /// Heads-up cash-style: 1000 chips, blinds 5/10, limits 10/20, event already heads-up.
    pub fn heads_up(seed: u64) -> Self {
        Self {
            stacks: vec![1000, 1000],
            button: 0,
            stakes: Stakes::TEN_TWENTY,
            players_left_in_event: 2,
            seed,
        }
    }

    /// 6-max, same blinds, cap on because the event still has 6.
    pub fn six_max(seed: u64) -> Self {
        Self {
            stacks: vec![1000; 6],
            button: 0,
            stakes: Stakes::TEN_TWENTY,
            players_left_in_event: 6,
            seed,
        }
    }
}

/// One dealt hand.
#[derive(Clone, Debug)]
pub struct Hand {
    n: usize,
    button: usize,
    sb: usize,
    bb: usize,
    stacks: Vec<u32>,
    hole: Vec<[Card; 4]>,
    folded: Vec<bool>,
    all_in: Vec<bool>,
    contrib: Vec<u32>,
    street_put: Vec<u32>,
    acted: Vec<bool>,
    street: Street,
    phase: Phase,
    to_act: usize,
    bet_to: u32,
    raises: u8,
    /// The bet of this round in whole bets. An all-in of less than half a bet does not move it.
    full_to: u32,
    stakes: Stakes,
    cap: bool,
    deck: Deck,
    draw_counts: Vec<[u8; 3]>,
    /// Who bet or raised last in each round.
    bettor: [Option<usize>; 4],
    /// Discard mask waiting for replacements. Cards stay in the hand until the round is delivered.
    pending: Vec<Option<u8>>,
    winners: Vec<u32>,
}

impl Hand {
    /// Deal and post blinds.
    pub fn start(setup: Setup) -> Result<Self, RuleError> {
        let n = setup.stacks.len();
        if !(MIN_PLAYERS..=MAX_PLAYERS).contains(&n) {
            return Err(RuleError::Players(n));
        }
        if setup.button >= n {
            return Err(RuleError::NoSuchButton(setup.button));
        }
        if setup.players_left_in_event < n {
            return Err(RuleError::EventTooSmall {
                left: setup.players_left_in_event,
                seated: n,
            });
        }
        let (sb, bb) = if n == 2 {
            (setup.button, (setup.button + 1) % n)
        } else {
            ((setup.button + 1) % n, (setup.button + 2) % n)
        };
        let mut hand = Hand {
            n,
            button: setup.button,
            sb,
            bb,
            stacks: setup.stacks,
            hole: vec![[0; 4]; n],
            folded: vec![false; n],
            all_in: vec![false; n],
            contrib: vec![0; n],
            street_put: vec![0; n],
            acted: vec![false; n],
            street: Street::PreDraw,
            phase: Phase::Betting,
            to_act: 0,
            bet_to: setup.stakes.big_blind(),
            raises: 1,
            full_to: setup.stakes.big_blind(),
            stakes: setup.stakes,
            cap: setup.players_left_in_event > 2,
            deck: Deck::shuffled(setup.seed),
            draw_counts: vec![[0; 3]; n],
            bettor: [None; 4],
            pending: vec![None; n],
            winners: vec![0; n],
        };
        hand.post(sb, setup.stakes.small_blind())?;
        hand.post(bb, setup.stakes.big_blind())?;
        deal_fixed(&mut hand)?;
        hand.to_act = hand.first_to_act();
        if hand.live_count() < 2 {
            hand.finish_uncontested();
        } else if hand.betting_closed() {
            hand.close_street()?;
        } else if !hand.can_act(hand.to_act) {
            hand.advance_betting()?;
        }
        Ok(hand)
    }

    fn post(&mut self, seat: usize, amount: u32) -> Result<(), RuleError> {
        let put = amount.min(self.stacks[seat]);
        if put == 0 {
            return Err(RuleError::NothingToPost { seat });
        }
        self.stacks[seat] -= put;
        self.contrib[seat] += put;
        self.street_put[seat] += put;
        if self.stacks[seat] == 0 {
            self.all_in[seat] = true;
        }
        Ok(())
    }

    fn bet_size(&self) -> u32 {
        self.stakes.bet(self.street)
    }

    fn live(&self, seat: usize) -> bool {
        !self.folded[seat]
    }

    fn live_count(&self) -> usize {
        (0..self.n).filter(|&s| self.live(s)).count()
    }

    fn can_act(&self, seat: usize) -> bool {
        self.live(seat) && !self.all_in[seat]
    }

    fn next_from(&self, seat: usize) -> usize {
        (seat + 1) % self.n
    }

    fn first_left_of_button(&self) -> usize {
        let mut s = self.next_from(self.button);
        for _ in 0..self.n {
            if self.can_act(s) {
                return s;
            }
            s = self.next_from(s);
        }
        self.button
    }

    fn first_to_act(&self) -> usize {
        if self.street == Street::PreDraw {
            if self.n == 2 {
                self.sb
            } else {
                let mut s = self.next_from(self.bb);
                for _ in 0..self.n {
                    if self.can_act(s) {
                        return s;
                    }
                    s = self.next_from(s);
                }
                self.bb
            }
        } else {
            self.first_left_of_button()
        }
    }

    /// Seat to act, or none when the hand is over or at showdown.
    pub fn actor(&self) -> Option<usize> {
        match self.phase {
            Phase::Betting | Phase::Drawing => Some(self.to_act),
            _ => None,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }
    pub fn street(&self) -> Street {
        self.street
    }
    pub fn hole(&self, seat: usize) -> [Card; 4] {
        self.hole[seat]
    }
    /// Give a seat chosen cards in place of the dealt ones. The stub is not searched for them, so the caller keeps
    /// them apart from everyone else's.
    pub fn set_hole(&mut self, seat: usize, cards: [Card; 4]) {
        self.hole[seat] = cards;
    }
    /// The same hand so far with other cards: `holes` for the seats that have one there, and a fresh stub of all that nobody
    /// holds and nobody `thrown`. Who has drawn this round holds the new cards already.
    pub fn redealt(&self, holes: &[Option<[Card; 4]>], thrown: u64, seed: u64) -> Hand {
        let mut hand = self.clone();
        let mut held = 0u64;
        for (seat, cards) in holes.iter().enumerate() {
            let Some(cards) = cards else { continue };
            hand.hole[seat] = *cards;
            held |= cards.iter().fold(0, |mask, &card| mask | 1 << card);
            if let Some(mask) = &mut hand.pending[seat] {
                *mask = 0;
            }
        }
        hand.deck = Deck::without(held, thrown, seed);
        hand
    }
    pub fn stacks(&self) -> &[u32] {
        &self.stacks
    }
    pub fn pot(&self) -> u32 {
        self.contrib.iter().sum()
    }
    pub fn folded(&self, seat: usize) -> bool {
        self.folded[seat]
    }
    pub fn draw_count(&self, seat: usize, draw: usize) -> u8 {
        self.draw_counts[seat][draw]
    }
    /// Who bet or raised last in a round. The posted blinds are nobody's bet.
    pub fn bettor(&self, round: Street) -> Option<usize> {
        self.bettor[round.index()]
    }
    pub fn cap_on(&self) -> bool {
        self.cap
    }
    pub fn payouts(&self) -> &[u32] {
        &self.winners
    }
    pub fn button(&self) -> usize {
        self.button
    }
    pub fn n(&self) -> usize {
        self.n
    }
    pub fn bet_to(&self) -> u32 {
        self.bet_to
    }
    pub fn street_put(&self, seat: usize) -> u32 {
        self.street_put[seat]
    }
    pub fn bets_made(&self) -> u8 {
        self.raises
    }
    pub fn has_acted(&self, seat: usize) -> bool {
        self.acted[seat]
    }
    /// Cards left in the stub. Tests use this to see the burn.
    #[cfg(test)]
    pub(crate) fn cards_left(&self) -> usize {
        self.deck.stub_len()
    }
    /// The next card off the stub, if any.
    #[cfg(test)]
    pub(crate) fn next_card(&self) -> Option<Card> {
        self.deck.peek()
    }
    pub fn contrib(&self, seat: usize) -> u32 {
        self.contrib[seat]
    }
    pub fn stakes(&self) -> Stakes {
        self.stakes
    }

    /// Legal betting actions for the actor.
    pub fn legal_bets(&self) -> Vec<BetAction> {
        if self.phase != Phase::Betting {
            return Vec::new();
        }
        let s = self.to_act;
        let mut out = Vec::new();
        let facing = self.bet_to.saturating_sub(self.street_put[s]);
        if facing > 0 {
            out.push(BetAction::Fold);
            out.push(BetAction::Call);
            if self.can_raise(s) {
                out.push(BetAction::Raise);
            }
        } else {
            out.push(BetAction::Check);
            if self.can_raise(s) {
                // Pre-draw the big blind is already in: the option is a raise, not a second opening bet.
                if self.street_put[s] > 0 {
                    out.push(BetAction::Raise);
                } else {
                    out.push(BetAction::Bet);
                }
            }
        }
        out
    }

    fn can_raise(&self, seat: usize) -> bool {
        if self.stacks[seat] == 0 {
            return false;
        }
        if self.cap && self.raises >= 5 {
            return false;
        }
        // A raise needs chips beyond the call and someone left who could call it.
        if self.street_put[seat] + self.stacks[seat] <= self.bet_to {
            return false;
        }
        let covered = (0..self.n).any(|o| {
            o != seat && self.can_act(o) && self.street_put[o] + self.stacks[o] > self.bet_to
        });
        if !covered {
            return false;
        }
        // A raise clears everyone else's `acted`; an all-in of less than half a bet does not, and
        // leaves those who acted before it a fold or a call.
        !self.acted[seat]
    }

    /// Apply a betting action.
    pub fn bet(&mut self, action: BetAction) -> Result<(), RuleError> {
        if self.phase != Phase::Betting {
            return Err(RuleError::NotBetting);
        }
        if !self.legal_bets().contains(&action) {
            return Err(RuleError::IllegalBet(action));
        }
        let s = self.to_act;
        match action {
            BetAction::Fold => {
                self.folded[s] = true;
                self.deck.muck_hand(self.hole[s]);
            }
            BetAction::Check => {}
            BetAction::Call => {
                let need = self.bet_to.saturating_sub(self.street_put[s]);
                self.put(s, need);
            }
            BetAction::Bet | BetAction::Raise => {
                let size = self.bet_size();
                // After a short all-in this completes the bet, or raises from the whole bet it stands for.
                let need = (self.full_to + size - self.street_put[s]).min(self.stacks[s]);
                let new_to = self.street_put[s] + need;
                self.put(s, need);
                self.bet_to = self.bet_to.max(new_to);
                self.bettor[self.street.index()] = Some(s);
                // Limit rule: half a bet or more counts as a bet.
                if 2 * new_to.saturating_sub(self.full_to) >= size {
                    self.full_to += size;
                    self.acted = vec![false; self.n];
                    self.raises = self.raises.saturating_add(1);
                }
            }
        }
        self.acted[s] = true;
        self.advance_betting()
    }

    fn put(&mut self, seat: usize, amount: u32) {
        let put = amount.min(self.stacks[seat]);
        self.stacks[seat] -= put;
        self.contrib[seat] += put;
        self.street_put[seat] += put;
        if self.stacks[seat] == 0 {
            self.all_in[seat] = true;
        }
    }

    fn betting_closed(&self) -> bool {
        let live: Vec<usize> = (0..self.n).filter(|&s| self.live(s)).collect();
        if live.len() < 2 {
            return true;
        }
        let actors: Vec<usize> = live.iter().copied().filter(|&s| self.can_act(s)).collect();
        if actors.is_empty() {
            return true;
        }
        // One player left with chips and nothing to call: nobody can bet into an all-in.
        if actors.len() == 1 {
            let s = actors[0];
            let most = live
                .iter()
                .filter(|&&o| o != s)
                .map(|&o| self.street_put[o])
                .max()
                .unwrap_or(0);
            if self.street_put[s] >= most {
                return true;
            }
        }
        actors
            .iter()
            .all(|&s| self.acted[s] && self.street_put[s] == self.bet_to)
    }

    fn advance_betting(&mut self) -> Result<(), RuleError> {
        if self.live_count() < 2 {
            self.finish_uncontested();
            return Ok(());
        }
        if self.betting_closed() {
            return self.close_street();
        }
        let mut s = self.next_from(self.to_act);
        for _ in 0..self.n {
            if self.can_act(s) && (!self.acted[s] || self.street_put[s] < self.bet_to) {
                self.to_act = s;
                return Ok(());
            }
            s = self.next_from(s);
        }
        self.close_street()
    }

    fn close_street(&mut self) -> Result<(), RuleError> {
        if self.street == Street::Draw3 || self.live_count() < 2 {
            self.showdown();
            return Ok(());
        }
        // All-in players still choose their draws.
        // Betting used `acted`; drawing reuses it, so clear it or the second player is skipped.
        self.acted = vec![false; self.n];
        self.pending = vec![None; self.n];
        self.phase = Phase::Drawing;
        self.to_act = self.first_drawer();
        Ok(())
    }

    fn can_draw(&self, seat: usize) -> bool {
        self.live(seat)
    }

    fn first_drawer(&self) -> usize {
        let mut s = self.next_from(self.button);
        for _ in 0..self.n {
            if self.can_draw(s) {
                return s;
            }
            s = self.next_from(s);
        }
        self.button
    }

    /// Discard cards by mask: bit i throws hole card i. 0 stands pat.
    /// Replacements wait until every live player has discarded or stood pat.
    pub fn draw(&mut self, mask: u8) -> Result<(), RuleError> {
        if self.phase != Phase::Drawing {
            return Err(RuleError::NotDrawing);
        }
        if mask > 15 {
            return Err(RuleError::DiscardMask(mask));
        }
        let s = self.to_act;
        let mut count = 0u8;
        for i in 0..4 {
            if mask & (1 << i) != 0 {
                self.deck.discard(self.hole[s][i]);
                count += 1;
            }
        }
        let di = match self.street {
            Street::PreDraw => 0,
            Street::Draw1 => 1,
            Street::Draw2 => 2,
            Street::Draw3 => return Err(RuleError::NoDrawLeft),
        };
        self.draw_counts[s][di] = count;
        self.pending[s] = Some(mask);
        self.acted[s] = true;
        self.advance_draw()
    }

    /// Burn one card, then deal replacements in draw order. A pat round still burns.
    fn deliver_draws(&mut self) -> Result<(), RuleError> {
        let mut order = Vec::new();
        let mut s = self.first_drawer();
        for _ in 0..self.n {
            if self.can_draw(s) {
                order.push(s);
            }
            s = self.next_from(s);
        }
        let mut need: usize = order
            .iter()
            .map(|&p| self.pending[p].unwrap_or(0).count_ones() as usize)
            .sum();
        self.deck.burn(need + 1)?;
        for p in order {
            let mask = self.pending[p].unwrap_or(0);
            for i in 0..4 {
                if mask & (1 << i) != 0 {
                    self.hole[p][i] = self.deck.take(need)?;
                    need -= 1;
                }
            }
            self.pending[p] = None;
        }
        Ok(())
    }

    fn advance_draw(&mut self) -> Result<(), RuleError> {
        let mut s = self.next_from(self.to_act);
        for _ in 0..self.n {
            if self.can_draw(s) && !self.acted[s] {
                self.to_act = s;
                return Ok(());
            }
            s = self.next_from(s);
        }
        self.deliver_draws()?;
        self.deck.end_draw_round();
        let next = self.street.next().ok_or(RuleError::NoDrawLeft)?;
        self.street = next;
        self.phase = Phase::Betting;
        self.street_put = vec![0; self.n];
        self.acted = vec![false; self.n];
        self.bet_to = 0;
        self.raises = 0;
        self.full_to = 0;
        self.to_act = self.first_to_act();
        if self.betting_closed() {
            return self.close_street();
        }
        Ok(())
    }

    fn finish_uncontested(&mut self) {
        let pot = self.pot();
        if let Some(s) = (0..self.n).find(|&s| self.live(s)) {
            self.stacks[s] += pot;
            self.winners[s] = pot;
        }
        self.phase = Phase::Over;
    }

    fn showdown(&mut self) {
        for (amount, eligible) in self.side_pots() {
            if eligible.is_empty() || amount == 0 {
                continue;
            }
            let mut best = None;
            for &s in &eligible {
                let v = evaluate(self.hole[s]);
                best = Some(match best {
                    None => v,
                    Some(b) if v > b => v,
                    Some(b) => b,
                });
            }
            let best = best.unwrap();
            // Compare strength only: tied hands can use different card slots.
            let mut winners: Vec<usize> = eligible
                .into_iter()
                .filter(|&s| evaluate(self.hole[s]).cmp(&best) == std::cmp::Ordering::Equal)
                .collect();
            // The odd chip goes to the first winner left of the button.
            winners.sort_by_key(|&s| (s + self.n - self.button - 1) % self.n);
            let share = amount / winners.len() as u32;
            let mut rem = amount % winners.len() as u32;
            for s in winners {
                let extra = if rem > 0 {
                    rem -= 1;
                    1
                } else {
                    0
                };
                self.stacks[s] += share + extra;
                self.winners[s] += share + extra;
            }
        }
        self.phase = Phase::Showdown;
    }

    /// The pots, the main pot first: the chips of each, and the seats that can win it.
    pub(crate) fn side_pots(&self) -> Vec<(u32, Vec<usize>)> {
        side_pots(&self.contrib, &self.folded)
    }

    /// The player to act and the next seat still in, who is its opponent when two are left.
    pub(crate) fn facing(&self) -> Option<[usize; 2]> {
        let first = self.actor()?;
        let other = (0..self.n).find(|&s| s != first && !self.folded(s))?;
        Some([first, other])
    }

    /// Rank name of a seat's current hand.
    pub fn hand_name(&self, seat: usize) -> String {
        evaluate(self.hole[seat]).name()
    }
}

fn side_pots(contrib: &[u32], folded: &[bool]) -> Vec<(u32, Vec<usize>)> {
    let mut levels: Vec<u32> = contrib.iter().copied().filter(|&c| c > 0).collect();
    levels.sort_unstable();
    levels.dedup();
    let mut prev = 0;
    let mut pots: Vec<(u32, Vec<usize>)> = Vec::new();
    for level in levels {
        let slice = level - prev;
        let payers = contrib.iter().filter(|&&c| c >= level).count() as u32;
        let amount = slice * payers;
        let eligible: Vec<usize> = (0..contrib.len())
            .filter(|&s| !folded[s] && contrib[s] >= level)
            .collect();
        prev = level;
        // Who folded for less than the others makes no pot of its own, or its odd chip would be given out apart.
        match pots.last_mut() {
            Some((chips, same)) if *same == eligible => *chips += amount,
            _ => pots.push((amount, eligible)),
        }
    }
    pots
}

/// Deal one card at a time, four orbits, starting at the small blind.
fn deal_fixed(hand: &mut Hand) -> Result<(), RuleError> {
    hand.hole = vec![[255; 4]; hand.n];
    for orbit in 0..4 {
        let mut seat = hand.sb;
        for _ in 0..hand.n {
            hand.hole[seat][orbit] = hand.deck.take(1)?;
            seat = (seat + 1) % hand.n;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use theta_cards::badugi::parse_hand;

    /// Chips of players who folded for less go into the pot of those who can win it, with one odd chip at most.
    #[test]
    fn players_make_side_pots_and_folded_chips_do_not() {
        let (out, still) = (true, false);
        assert_eq!(
            side_pots(&[1, 2, 3, 5, 5], &[out, out, out, still, still]),
            [(16, vec![3, 4])]
        );
        assert_eq!(
            side_pots(&[5, 10, 10, 3], &[still, still, still, out]),
            [(18, vec![0, 1, 2]), (10, vec![1, 2])]
        );
    }

    /// Three who folded for 5, 13 and 10 and two who tie for the rest: 54 to both and 7 back to who put in more. The pot is
    /// one, so it is halved without an odd chip.
    #[test]
    fn a_tie_is_paid_from_one_pot() {
        let mut setup = Setup::six_max(1);
        setup.stacks = vec![1000; 5];
        let mut h = Hand::start(setup).unwrap();
        h.button = 0;
        h.contrib = vec![20, 5, 13, 13, 10];
        h.folded = vec![false, true, false, true, true];
        h.hole[0] = parse_hand("As2h3d4c").unwrap();
        h.hole[2] = parse_hand("Ah2s3c4d").unwrap();
        h.winners = vec![0; 5];
        h.showdown();
        assert_eq!(h.winners, [34, 0, 27, 0, 0]);
    }

    /// Three players after the first draw; the big blind (seat 2) has `short` chips left and raises the small
    /// blind's bet all-in, and the button calls.
    fn short_raise(short: u32) -> Hand {
        let mut setup = Setup::six_max(1);
        setup.stacks = vec![200, 200, 10 + short];
        let mut h = Hand::start(setup).unwrap();
        for a in [BetAction::Call, BetAction::Call, BetAction::Check] {
            h.bet(a).unwrap();
        }
        (0..3).for_each(|_| h.draw(0).unwrap());
        for a in [BetAction::Bet, BetAction::Raise, BetAction::Call] {
            h.bet(a).unwrap();
        }
        assert_eq!((h.actor(), h.bet_to()), (Some(1), short));
        h
    }

    #[test]
    fn an_all_in_of_less_than_half_a_bet_does_not_reopen_the_betting() {
        assert_eq!(
            short_raise(13).legal_bets(),
            [BetAction::Fold, BetAction::Call]
        );
        assert_eq!(short_raise(13).bets_made(), 1);
        let mut h = short_raise(16);
        assert_eq!(
            h.legal_bets(),
            [BetAction::Fold, BetAction::Call, BetAction::Raise]
        );
        assert_eq!(h.bets_made(), 2);
        h.bet(BetAction::Raise).unwrap();
        // It stood for the bet to 20, so the next one is to 30.
        assert_eq!(h.bet_to(), 30);
    }

    /// A player who has not acted yet may complete a short all-in to the whole bet.
    #[test]
    fn a_short_opening_all_in_is_completed() {
        let mut setup = Setup::six_max(1);
        setup.stacks = vec![200, 13, 200];
        let mut h = Hand::start(setup).unwrap();
        for a in [BetAction::Call, BetAction::Call, BetAction::Check] {
            h.bet(a).unwrap();
        }
        (0..3).for_each(|_| h.draw(0).unwrap());
        h.bet(BetAction::Bet).unwrap();
        assert_eq!(h.bet_to(), 3);
        h.bet(BetAction::Raise).unwrap();
        assert_eq!((h.bet_to(), h.bets_made()), (10, 1));
    }

    #[test]
    fn eight_players_can_draw_the_deck_dry() {
        for seed in 0..40 {
            let mut setup = Setup::six_max(seed);
            setup.stacks = vec![1000; 8];
            setup.players_left_in_event = 8;
            let mut h = Hand::start(setup).unwrap();
            while let Some(s) = h.actor() {
                if h.phase() == Phase::Drawing {
                    h.draw([7, 3, 7, 15][(s + seed as usize) % 4]).unwrap();
                    continue;
                }
                let free = h.legal_bets().contains(&BetAction::Check);
                h.bet(if free {
                    BetAction::Check
                } else {
                    BetAction::Call
                })
                .unwrap();
            }
            let all = (0..8).flat_map(|s| h.hole(s)).fold(0u64, |m, c| m | 1 << c);
            assert_eq!(all.count_ones(), 32);
        }
    }

    #[test]
    fn bet_words_round_trip() {
        for a in BetAction::ALL {
            assert_eq!(a.word(), format!("{a:?}").to_lowercase());
            assert_eq!(BetAction::parse(a.word()), Some(a));
        }
        assert_eq!(BetAction::parse("jam"), None);
    }

    fn limp_check_to_draw(h: &mut Hand) {
        // Everyone calls or checks until the draw.
        while h.phase() == Phase::Betting {
            let legal = h.legal_bets();
            if legal.contains(&BetAction::Check) {
                h.bet(BetAction::Check).unwrap();
            } else {
                h.bet(BetAction::Call).unwrap();
            }
        }
    }

    fn pat_all(h: &mut Hand) {
        while h.phase() == Phase::Drawing {
            h.draw(0).unwrap();
        }
    }

    #[test]
    fn both_players_draw_after_betting() {
        let mut h = Hand::start(Setup::heads_up(2)).unwrap();
        limp_check_to_draw(&mut h);
        assert_eq!(h.phase(), Phase::Drawing);
        let first = h.actor().unwrap();
        h.draw(0).unwrap();
        assert_eq!(
            h.phase(),
            Phase::Drawing,
            "the other player still has to draw"
        );
        assert_ne!(h.actor(), Some(first));
        h.draw(0).unwrap();
        assert_eq!(h.phase(), Phase::Betting);
        assert_eq!(h.street(), Street::Draw1);
    }

    #[test]
    fn a_pat_round_still_burns_one_card() {
        let mut h = Hand::start(Setup::heads_up(4)).unwrap();
        limp_check_to_draw(&mut h);
        let left = h.cards_left();
        let held = [h.hole(0), h.hole(1)];
        h.draw(0).unwrap();
        assert_eq!(
            h.cards_left(),
            left,
            "no burn until both players have acted"
        );
        assert_eq!([h.hole(0), h.hole(1)], held);
        h.draw(0).unwrap();
        assert_eq!(h.cards_left(), left - 1);
        assert_eq!([h.hole(0), h.hole(1)], held);
    }

    #[test]
    fn replacements_wait_for_every_discard_and_skip_the_burn() {
        let mut h = Hand::start(Setup::heads_up(5)).unwrap();
        limp_check_to_draw(&mut h);
        let left = h.cards_left();
        let first = h.actor().unwrap();
        let before = h.hole(first);
        h.draw(1).unwrap();
        assert_eq!(
            h.hole(first),
            before,
            "replacements wait until the other player draws"
        );
        assert_eq!(h.cards_left(), left);
        let burn = h.next_card().unwrap();
        h.draw(1).unwrap();
        assert_eq!(h.cards_left(), left - 3);
        assert_ne!(h.hole(0)[0], burn);
        assert_ne!(h.hole(1)[0], burn);
        assert!(!h.hole(0).contains(&burn) && !h.hole(1).contains(&burn));
    }

    #[test]
    fn bb_option_raise_reopens_predraw() {
        let mut h = Hand::start(Setup::heads_up(1)).unwrap();
        assert_eq!(h.actor(), Some(0));
        h.bet(BetAction::Call).unwrap();
        assert_eq!(h.actor(), Some(1), "BB still has the option after a limp");
        let legal = h.legal_bets();
        assert!(legal.contains(&BetAction::Check));
        assert!(legal.contains(&BetAction::Raise), "{legal:?}");
        h.bet(BetAction::Raise).unwrap();
        assert_eq!(h.actor(), Some(0), "SB must answer the raise");
        assert_eq!(h.phase(), Phase::Betting);
        assert!(h.pot() > 20);
    }

    #[test]
    fn refuse_nine() {
        let mut s = Setup::six_max(1);
        s.stacks = vec![1000; 9];
        s.players_left_in_event = 9;
        assert_eq!(Hand::start(s).unwrap_err(), RuleError::Players(9));
    }

    #[test]
    fn heads_up_button_acts_first_predraw() {
        let h = Hand::start(Setup::heads_up(1)).unwrap();
        assert_eq!(h.actor(), Some(0));
        assert_eq!(h.sb, 0);
        assert_eq!(h.bb, 1);
        assert!(!h.cap_on());
    }

    /// Between two, the button is the small blind: first before the draw, and last in all betting and drawing after.
    #[test]
    fn heads_up_big_blind_acts_first_after_a_draw() {
        let mut h = Hand::start(Setup::heads_up(1)).unwrap();
        let mut order = Vec::new();
        while let Some(seat) = h.actor() {
            order.push((h.street().index(), h.phase() == Phase::Betting, seat));
            if h.phase() != Phase::Betting {
                h.draw(0).unwrap();
            } else if h.legal_bets().contains(&BetAction::Check) {
                h.bet(BetAction::Check).unwrap();
            } else {
                h.bet(BetAction::Call).unwrap();
            }
        }
        let mut want = vec![(0, true, 0), (0, true, 1)];
        for street in 0..4 {
            if street > 0 {
                want.extend([(street, true, 1), (street, true, 0)]);
            }
            if street < 3 {
                want.extend([(street, false, 1), (street, false, 0)]);
            }
        }
        assert_eq!(order, want);
    }

    #[test]
    fn six_max_utg_acts_first() {
        let h = Hand::start(Setup::six_max(1)).unwrap();
        // button 0, SB 1, BB 2, first actor 3
        assert_eq!(h.actor(), Some(3));
        assert!(h.cap_on());
    }

    #[test]
    fn cap_stays_on_when_hand_is_hu_but_event_is_not() {
        let mut s = Setup::heads_up(1);
        s.players_left_in_event = 3;
        let h = Hand::start(s).unwrap();
        assert!(h.cap_on());
    }

    #[test]
    fn nuts_beat_king_pat() {
        let a = parse_hand("As2h3d4c").unwrap();
        let b = parse_hand("KsQhJdTc").unwrap();
        assert!(evaluate(a) > evaluate(b));
        assert_eq!(theta_cards::badugi::showdown(a, b).unwrap(), 1);
    }

    #[test]
    fn heads_up_bb_acts_first_after_draw() {
        let mut h = Hand::start(Setup::heads_up(3)).unwrap();
        limp_check_to_draw(&mut h);
        assert_eq!(h.phase(), Phase::Drawing);
        pat_all(&mut h);
        assert_eq!(h.street(), Street::Draw1);
        assert_eq!(h.phase(), Phase::Betting);
        assert_eq!(h.actor(), Some(1), "BB acts first after the draw");
    }

    #[test]
    fn cap_stops_the_fifth_raise() {
        let mut s = Setup::heads_up(4);
        s.players_left_in_event = 4;
        let mut h = Hand::start(s).unwrap();
        assert!(h.cap_on());
        // Pre-draw BB is the bet. Four raises reach the cap.
        h.bet(BetAction::Raise).unwrap();
        h.bet(BetAction::Raise).unwrap();
        h.bet(BetAction::Raise).unwrap();
        h.bet(BetAction::Raise).unwrap();
        assert!(!h.legal_bets().contains(&BetAction::Raise));
        assert!(h.legal_bets().contains(&BetAction::Call));
    }

    #[test]
    fn heads_up_event_has_no_cap() {
        let mut h = Hand::start(Setup::heads_up(5)).unwrap();
        for _ in 0..6 {
            h.bet(BetAction::Raise).unwrap();
        }
        assert!(h.legal_bets().contains(&BetAction::Raise));
    }

    #[test]
    fn walk_heads_up_to_showdown() {
        let mut h = Hand::start(Setup::heads_up(7)).unwrap();
        for _ in 0..4 {
            limp_check_to_draw(&mut h);
            if h.phase() == Phase::Drawing {
                pat_all(&mut h);
            }
        }
        assert_eq!(h.phase(), Phase::Showdown);
        let paid: u32 = h.payouts().iter().sum();
        assert_eq!(paid, 20, "two big blinds of 10");
        assert_eq!(h.stacks().iter().sum::<u32>(), 2000);
    }

    #[test]
    fn fold_awards_the_pot() {
        let mut h = Hand::start(Setup::heads_up(11)).unwrap();
        h.bet(BetAction::Fold).unwrap();
        assert_eq!(h.phase(), Phase::Over);
        assert_eq!(h.payouts()[1], 15);
        assert_eq!(h.stacks()[1], 1005);
    }

    #[test]
    fn short_stack_makes_a_side_pot() {
        let mut hu = Setup::heads_up(13);
        hu.stacks = vec![15, 1000];
        let mut h = Hand::start(hu).unwrap();
        h.bet(BetAction::Raise).unwrap(); // SB raises to 20, all-in 15 total
        h.bet(BetAction::Call).unwrap();
        // both all-in or BB called; betting should close and draws or showdown
        while h.phase() == Phase::Drawing {
            h.draw(0).unwrap();
        }
        while h.phase() == Phase::Betting {
            let legal = h.legal_bets();
            if legal.contains(&BetAction::Check) {
                h.bet(BetAction::Check).unwrap();
            } else if legal.contains(&BetAction::Call) {
                h.bet(BetAction::Call).unwrap();
            } else {
                break;
            }
            while h.phase() == Phase::Drawing {
                h.draw(0).unwrap();
            }
        }
        assert!(matches!(h.phase(), Phase::Showdown | Phase::Over));
        assert_eq!(h.stacks().iter().sum::<u32>(), 1015);
    }

    #[test]
    fn tied_hands_split_whatever_the_card_order() {
        let mut h = Hand::start(Setup::heads_up(5)).unwrap();
        h.hole[0] = parse_hand("As2h3dKd").unwrap();
        h.hole[1] = parse_hand("KcAh2s3c").unwrap();
        assert_ne!(evaluate(h.hole[0]).live, evaluate(h.hole[1]).live);
        while matches!(h.phase(), Phase::Betting | Phase::Drawing) {
            limp_check_to_draw(&mut h);
            pat_all(&mut h);
        }
        assert_eq!(h.payouts(), &[10, 10]);
    }

    #[test]
    fn no_betting_after_an_all_in_call() {
        let mut s = Setup::heads_up(13);
        s.stacks = vec![20, 200];
        let mut h = Hand::start(s).unwrap();
        h.bet(BetAction::Raise).unwrap();
        assert_eq!(h.legal_bets(), vec![BetAction::Fold, BetAction::Call]);
        h.bet(BetAction::Call).unwrap();
        for _ in 0..6 {
            assert_eq!(h.phase(), Phase::Drawing);
            h.draw(0).unwrap();
        }
        assert_eq!(h.phase(), Phase::Showdown);
    }

    #[test]
    fn dealt_hands_have_four_distinct_cards() {
        let h = Hand::start(Setup::six_max(9)).unwrap();
        let mut seen = 0u64;
        for s in 0..6 {
            let cards = h.hole(s);
            for &c in &cards {
                assert!(c < 52);
                assert_eq!(seen & (1u64 << c), 0);
                seen |= 1u64 << c;
            }
        }
    }
}
