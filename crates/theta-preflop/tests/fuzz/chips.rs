//! The hand by the rules of no-limit hold'em, written without the engine: a path of actions replayed chip by chip,
//! every action checked for legality, and the pots shared out for a showdown. Amounts in hundredths of a chip.

use theta_runtime::err;
use theta_runtime::error::Error;
use theta_preflop::betting::{Action, ActionKind, AnteType, HandSetup, Straddle};

#[derive(Clone, Debug)]
pub struct Hand {
    pub behind: Vec<i64>,
    /// Chips in front of each player (before the flop: blinds and bets, not antes).
    pub front: Vec<i64>,
    /// Antes paid by each player themselves.
    pub antes: Vec<i64>,
    /// Money without an owner: the ante the big blind pays for the table, the splash pot.
    pub dead: i64,
    pub folded: Vec<bool>,
    pub acted: Vec<bool>,
    /// The bet to raise over (the blind or straddle in full, however short it was posted), and the size of the last full raise.
    level: i64,
    step: i64,
    /// Somebody has raised, all-in for less too.
    raised: bool,
    /// Who acts first after the flop: the small blind, heads-up and without one the big blind.
    first: usize,
}

fn pay(from: &mut i64, amount: i64) -> i64 {
    let paid = amount.clamp(0, *from);
    *from -= paid;
    paid
}

impl Hand {
    pub fn deal(s: &HandSetup) -> Hand {
        let n = s.stacks.len();
        let mut h = Hand {
            behind: s.stacks.clone(),
            front: vec![0; n],
            antes: vec![0; n],
            dead: 0,
            folded: vec![false; n],
            acted: vec![false; n],
            level: 0,
            step: 0,
            raised: false,
            first: if s.skip_sb || n == 2 { n - 1 } else { n - 2 },
        };
        if s.ante_type == AnteType::Regular {
            for p in 0..n {
                h.antes[p] = pay(&mut h.behind[p], s.ante);
            }
        }
        if s.ante_type == AnteType::BigBlindAnteFirst {
            h.dead = pay(&mut h.behind[n - 1], s.ante);
        }
        if !s.skip_sb {
            h.front[n - 2] = pay(&mut h.behind[n - 2], s.small_blind);
        }
        h.front[n - 1] = pay(&mut h.behind[n - 1], s.big_blind);
        if s.ante_type == AnteType::BigBlindBlindFirst {
            h.dead = pay(&mut h.behind[n - 1], s.ante);
        }
        h.dead += s.splash;
        let straddles: Vec<(usize, i64)> = match s.straddle {
            Straddle::Off => vec![],
            Straddle::Single => vec![(0, 2)],
            Straddle::Double => vec![(0, 2), (1, 4)],
            Straddle::Button => vec![(if s.skip_sb { n - 2 } else { n - 3 }, 2)],
        };
        let mut top = s.big_blind;
        for (p, times) in straddles {
            let more = times * s.big_blind - h.front[p];
            h.front[p] += pay(&mut h.behind[p], more);
            top = times * s.big_blind;
        }
        h.level = top;
        h.step = top;
        h
    }

    /// The bet to match: the largest of a player still in. (Whoever folded a free check leaves dead money.)
    pub fn top(&self) -> i64 {
        (0..self.front.len()).filter(|&p| !self.folded[p]).map(|p| self.front[p]).max().unwrap_or(0)
    }

    /// What a player must have in front to stay in: at least a whole big blind, however short the blinds are.
    pub fn price(&self, big_blind: i64) -> i64 {
        self.top().max(big_blind)
    }

    /// Whether `p` still has a decision to make.
    pub fn owes(&self, p: usize) -> bool {
        !self.folded[p] && self.behind[p] > 0 && (!self.acted[p] || self.front[p] < self.top())
    }

    /// The most `p` can win from anyone: what the richest opponent still in could put in front.
    pub fn reach(&self, p: usize) -> i64 {
        (0..self.front.len()).filter(|&q| q != p && !self.folded[q]).map(|q| self.front[q] + self.behind[q]).max().unwrap_or(0)
    }

    pub fn may_raise(&self, p: usize) -> bool {
        let others = (0..self.front.len()).filter(|&q| q != p && !self.folded[q] && self.behind[q] > 0).count();
        // Rule 49A of the TDA: whoever has acted must face a full raise, in one piece or several.
        // Without a raise so far, whoever acts again does so because a short big blind was completed to a full one.
        let open = !self.acted[p] || !self.raised || self.top() - self.front[p] >= self.step;
        open && self.front[p] + self.behind[p] > self.top() && self.reach(p) > self.top() && others > 0
    }

    pub fn play(&mut self, a: &Action, big_blind: i64) -> Result<(), Error> {
        let p = a.player as usize;
        if self.folded[p] {
            return Err(err!("{a}: seat {p} folded before"));
        }
        let (top, total) = (self.top(), self.front[p] + self.behind[p]);
        match a.kind {
            ActionKind::Fold => {
                if self.behind[p] == 0 {
                    return Err(err!("seat {p} is all-in and folds"));
                }
                self.folded[p] = true;
            }
            ActionKind::Check => {
                if self.front[p] < top {
                    return Err(err!("seat {p} checks facing {top} with {}", self.front[p]));
                }
                self.acted[p] = true;
            }
            ActionKind::Call => {
                // A free check of a player with no chips is written as a call of nothing.
                let due = if self.front[p] >= top { 0 } else { (self.price(big_blind) - self.front[p]).min(self.behind[p]) };
                if a.amount != due {
                    return Err(err!("seat {p} calls {} and owes {due}", a.amount));
                }
                self.behind[p] -= due;
                self.front[p] += due;
                self.acted[p] = true;
            }
            ActionKind::Raise => {
                if !self.may_raise(p) {
                    return Err(err!("seat {p} may not raise ({self:?})"));
                }
                if a.amount <= top || a.amount > total {
                    return Err(err!("seat {p} raises to {} with {total} over {top}", a.amount));
                }
                let whole = a.amount == total || a.amount >= self.reach(p);
                if a.amount < self.level + self.step && !whole {
                    return Err(err!("seat {p} raises to {}, the least is {}", a.amount, self.level + self.step));
                }
                if a.amount > self.reach(p) && a.amount != total {
                    return Err(err!("seat {p} raises to {}, nobody can put in more than {}", a.amount, self.reach(p)));
                }
                self.raised = true;
                self.behind[p] -= a.amount - self.front[p];
                self.front[p] = a.amount;
                self.acted[p] = true;
                if a.amount >= self.level + self.step {
                    self.step = a.amount - self.level;
                }
                self.level = self.level.max(a.amount);
            }
        }
        Ok(())
    }

    pub fn left(&self) -> Vec<usize> {
        (0..self.folded.len()).filter(|&p| !self.folded[p]).collect()
    }

    /// The stacks after a showdown in which the players left finish at `place` (1 the best, equal numbers tie), and for
    /// each busted player who won the last pot they were in. No rake.
    pub fn settle(&self, place: &[u8]) -> (Vec<i64>, Vec<Option<Vec<usize>>>) {
        let n = self.front.len();
        let left = self.left();
        let mut paid: Vec<i64> = (0..n).map(|p| self.front[p] + self.antes[p]).collect();
        let mut stacks = self.behind.clone();
        // What nobody matched goes back first.
        let top = (0..n).max_by_key(|&p| paid[p]).unwrap();
        let second = (0..n).filter(|&p| p != top).map(|p| paid[p]).max().unwrap();
        stacks[top] += paid[top] - second.min(paid[top]);
        paid[top] = second.min(paid[top]);
        let broke: Vec<bool> = stacks.iter().map(|&s| s == 0).collect();
        let mut bust: Vec<Option<Vec<usize>>> = vec![None; n];
        // The layers of the pot: up to each amount a player left has in, lowest first. The dead money lies in the lowest.
        let mut levels: Vec<i64> = left.iter().map(|&p| paid[p]).collect();
        levels.sort_unstable();
        levels.dedup();
        let won = |level: i64| -> Vec<usize> {
            let inside: Vec<usize> = (0..left.len()).filter(|&i| paid[left[i]] >= level).collect();
            let best = inside.iter().map(|&i| place[i]).min().unwrap();
            inside.iter().filter(|&&i| place[i] == best).map(|&i| left[i]).collect()
        };
        let mut carried = 0;
        let mut below = 0;
        for (k, &level) in levels.iter().enumerate() {
            let mut pot: i64 = paid.iter().map(|&x| x.min(level) - x.min(below)).sum();
            if k == 0 {
                pot += self.dead;
            }
            let winners = won(level);
            // Layers with the same winners are one pot.
            pot += std::mem::take(&mut carried);
            let next: Vec<usize> = levels.get(k + 1).map_or(vec![], |&l| won(l));
            if next == winners {
                carried = std::mem::take(&mut pot);
            }
            // One hundredth after the other to the next winner round the table, from the first to act after the flop on, until the pot is gone.
            let round: Vec<usize> = (0..n).map(|k| (self.first + k) % n).filter(|p| winners.contains(p)).collect();
            let even = pot / round.len() as i64;
            round.iter().for_each(|&w| stacks[w] += even);
            round.iter().take((pot - even * round.len() as i64) as usize).for_each(|&w| stacks[w] += 1);
            for p in 0..n {
                // The last chips of `p` lie in this layer.
                let last = paid[p] <= level && (paid[p] > below || k == 0);
                if last && broke[p] && !winners.contains(&p) {
                    bust[p] = Some(winners.clone());
                }
            }
            below = level;
        }
        for p in 0..n {
            stacks[p] += (paid[p] - below).max(0);
            if stacks[p] > 0 {
                bust[p] = None;
            }
        }
        (stacks, bust)
    }
}
