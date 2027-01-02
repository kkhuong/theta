//! The betting rules of a street after the flop, written once: who acts next, who may raise, to how much, what a live game's caps leave of it and what an
//! action does, and which of a menu's sizes ([`StreetSizes`]) are offered. The 2-way builder, its counter (`crate::tree`) and the builder for more players
//! (`crate::multiway::tree`) ask here; side pots, runouts and menus per runout are theirs. Any number of players. An amount is a whole number of the tree's own units ([`Chips`]): millionths of a
//! chip there, hundredths or finer here. `reference/fuzz` has the rules written apart on purpose, as the referee: nothing of this file belongs there.

use crate::street_sizes::StreetSizes;
use theta_runtime::error::Error;
use theta_runtime::err;
use std::ops::{Add, Sub};
use theta_runtime::rules::TDA_RAISES;

/// Whole units of money.
pub trait Money: Copy + Ord + Default + Add<Output = Self> + Sub<Output = Self> {}
impl<T: Copy + Ord + Default + Add<Output = T> + Sub<Output = T>> Money for T {}

/// How a tree counts: the only roundings of the rules.
pub trait Chips<T: Money> {
    /// `base` and `percent` of `of`, to the nearest total a bet may have.
    fn share(&self, base: T, percent: f64, of: T) -> T;
    /// Whether a bet that leaves `behind` in a pot of `pot` with it becomes the all-in.
    fn near_all_in(&self, behind: T, pot: T) -> bool;
    /// `share` of `of`, to the nearest unit.
    fn part(&self, of: T, share: f64) -> T;
    /// The largest whole number of the tree's steps (`chip_unit`, `round_to`) that is not above `x`.
    fn whole(&self, x: T) -> T;
    /// The largest multiple of the caps' increment that is not above `x`, and the smallest not below it.
    fn down(&self, x: T) -> T;
    fn up(&self, x: T) -> T;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Play<T> {
    Fold,
    Check,
    Call,
    /// Bet or raise to this street total.
    Bet(T),
}

/// A player on this street.
#[derive(Clone, Copy, Debug)]
pub struct Seat<T> {
    /// Put in on this street.
    pub bet: T,
    pub behind: T,
    pub folded: bool,
    /// Still has to act, or to answer a bet.
    pub pending: bool,
    pub acted: bool,
}

impl<T: Money> Seat<T> {
    pub fn new(behind: T) -> Seat<T> {
        Seat { bet: T::default(), behind, folded: false, pending: true, acted: false }
    }

    fn can_act(&self) -> bool {
        !self.folded && self.behind > T::default()
    }
}

/// The street's bets and raises so far, and what the last full raise went up by (the opening bet: from nothing).
#[derive(Clone, Copy, Debug, Default)]
pub struct Wagers<T> {
    pub count: u32,
    pub last: T,
}

/// What a tree allows on every street.
#[derive(Clone, Debug)]
pub struct Limits<T> {
    /// Bets and raises a street, the tree's cap and a live game's (its raises come after the opening bet).
    pub wagers: u32,
    /// The least a bet or raise goes up by, whatever came before.
    pub least: T,
    /// The smallest bet, and the least a full raise goes up by: as typed, rounded up to a whole step (as a largest one is rounded down).
    pub min_bet: T,
    /// The most a bet or raise goes up by, and the most a player has in on a street, as typed: an all-in of exactly that is within it, a size stops at the
    /// last whole step.
    pub max_bet: Option<T>,
    pub max_total: Option<T>,
    /// Whether any live-game cap is set.
    pub capped: bool,
}

/// The wagers a street may have by the tree's `cap` and `max_raises` after the opening bet.
pub fn most_wagers(cap: u32, max_raises: Option<u32>) -> u32 {
    cap.min(max_raises.map_or(u32::MAX, |m| m.saturating_add(1)))
}

/// Refuses a largest bet, or most on a street, that is less than the smallest bet there is: `limits` in chips, bets are multiples of `unit`.
pub fn check_limits(limits: [Option<f64>; 2], unit: f64) -> Result<(), Error> {
    for (name, limit) in ["max_bet", "max_bet_total"].into_iter().zip(limits) {
        if let Some(x) = limit.filter(|&x| x < unit) {
            return Err(err!("{name} {x}: less than the smallest bet, {unit} (bets are multiples of it), so nobody could bet. Give a larger {name} or smaller steps"));
        }
    }
    Ok(())
}

/// A new street: nobody has bet, everyone with chips has to act. The first of them, or `None` where fewer than two could bet.
pub fn new_street<T: Money>(seats: &mut [Seat<T>], wagers: &mut Wagers<T>) -> Option<usize> {
    *wagers = Wagers::default();
    for s in seats.iter_mut() {
        *s = Seat { bet: T::default(), pending: s.can_act(), acted: false, ..*s };
    }
    let first = seats.iter().position(Seat::can_act)?;
    seats[first + 1..].iter().any(Seat::can_act).then_some(first)
}

/// The next player after `p`, around the table, who still has to act; `None`: the street is over.
pub fn next_to_act<T>(seats: &[Seat<T>], p: usize) -> Option<usize> {
    (p + 1..seats.len()).chain(0..=p).find(|&q| seats[q].pending)
}

/// Player `p` does `play`. A call puts in what is left where that is less. After a bet or raise everyone with chips must answer; an all-in for less than a
/// full raise leaves the size of a full one as it was.
pub fn act<T: Money>(seats: &mut [Seat<T>], p: usize, play: Play<T>, wagers: &mut Wagers<T>) {
    let top = largest(seats);
    let me = &mut seats[p];
    (me.pending, me.acted) = (false, true);
    let add = match play {
        Play::Fold => return me.folded = true,
        Play::Check => return,
        Play::Call => (top - me.bet).min(me.behind),
        Play::Bet(total) => total - me.bet,
    };
    (me.bet, me.behind) = (me.bet + add, me.behind - add);
    if let Play::Bet(total) = play {
        let up = total - top;
        *wagers = Wagers { count: wagers.count + 1, last: wagers.last.max(up) };
        for (_, s) in seats.iter_mut().enumerate().filter(|&(q, _)| q != p) {
            s.pending |= s.can_act();
        }
    }
}

/// The largest bet of the street.
fn largest<T: Money>(seats: &[Seat<T>]) -> T {
    seats.iter().fold(T::default(), |m, s| m.max(s.bet))
}

/// What a player has to choose from on a street, beside what the rules allow.
pub struct Offer<'a> {
    pub sizes: &'a StreetSizes,
    /// Bets (raises, where there is a bet) offered beside those, as they are written there.
    pub more_sizes: &'a [f64],
    /// Who bet or raised last on the street before (None: nobody, or the tree starts on this street).
    pub last_aggressor: Option<usize>,
    /// A bet or raise that puts in at least this share of the chips behind (of those an opponent still in can call) is all-in; 0: off.
    pub allin_commit: f64,
}

/// A player's turn: what the rules ask about.
pub struct Turn<'a, T> {
    seats: &'a [Seat<T>],
    wagers: Wagers<T>,
    limits: &'a Limits<T>,
    /// Everything put in so far, this street's bets too.
    pot: T,
    me: Seat<T>,
    /// The largest bet.
    faced: T,
    player: usize,
    /// The largest total that means anything: the whole stack, or what the deepest opponent still in can call.
    top: T,
}

impl<'a, T: Money> Turn<'a, T> {
    pub fn new(seats: &'a [Seat<T>], player: usize, wagers: Wagers<T>, limits: &'a Limits<T>, pot: T) -> Self {
        let me = seats[player];
        let reach = seats.iter().enumerate().filter(|&(q, s)| q != player && !s.folded).fold(T::default(), |m, (_, s)| m.max(s.bet + s.behind));
        Turn { seats, wagers, limits, pot, me, faced: largest(seats), player, top: (me.bet + me.behind).min(reach) }
    }

    /// What a full raise goes up by: the last one again, at least a live game's smallest.
    fn full_raise(&self) -> T {
        self.wagers.last.max(self.limits.min_bet)
    }

    /// Whether the player may bet or raise: with chips beyond the call, wagers left, an opponent who has chips and can put in more than the largest bet.
    /// Who has acted needs to face a full raise, by one all-in or several together (TDA rule 49-A).
    pub fn may_raise(&self) -> bool {
        let facing = self.faced - self.me.bet;
        let answers = self.seats.iter().enumerate().any(|(q, s)| q != self.player && s.can_act());
        self.me.behind > facing && self.wagers.count < self.limits.wagers && answers && self.top > self.faced && (!TDA_RAISES || !self.me.acted || facing >= self.full_raise())
    }

    /// The largest total the caps allow, and whether that is all-in. (All-in is held to the limits as typed: 42 behind are in under a limit of 42.)
    fn most(&self, chips: &impl Chips<T>) -> (T, bool) {
        let by = self.limits.max_bet.map(|by| self.faced + by);
        match by.into_iter().chain(self.limits.max_total).min() {
            Some(most) if most < self.top => (chips.whole(most), false),
            _ => (self.top, true),
        }
    }

    /// Whether the caps let the player go all-in. Where they do not there is no all-in for a size to become.
    pub fn all_in_allowed(&self, chips: &impl Chips<T>) -> bool {
        self.most(chips).1
    }

    /// The totals of the menu's `percents` of the pot after calling, and all-in. A size is lifted to the smallest raise, cut to what can be called and to the
    /// caps, and then all-in where it leaves (nearly) nothing of what can be called: the size really played decides. Each once, in the menu's order; smallest
    /// first under caps.
    pub fn sizes(&self, chips: &impl Chips<T>, percents: &[f64], all_in: bool) -> Vec<T> {
        let own = self.me.bet;
        let least = self.faced + self.full_raise().max(self.limits.least);
        let allowed = self.all_in_allowed(chips);
        let mut out = Vec::with_capacity(percents.len() + 1);
        let mut add = |t: T| {
            if t > self.faced && !out.contains(&t) {
                out.push(t);
            }
        };
        let nearly = |t: T| t < self.top && allowed && chips.near_all_in(self.top - t, self.pot + t - own);
        for &percent in percents {
            let t = chips.share(self.faced, percent, self.pot + self.faced - own).max(least);
            if let Some(t) = self.capped(chips, t.min(self.top), least) {
                add(if nearly(t) { self.top } else { t });
            }
        }
        if let Some(t) = self.capped(chips, self.top, least).filter(|_| all_in) {
            add(t);
        }
        if self.limits.capped {
            out.sort_unstable();
        }
        out
    }

    /// `x` under a live game's caps: the nearest multiple of the increment, from `least` rounded up to the largest bet rounded down. Where none lies between,
    /// all-in for less, or no size where the caps do not allow that. An all-in within the caps stays the exact stack.
    fn capped(&self, chips: &impl Chips<T>, x: T, least: T) -> Option<T> {
        if !self.limits.capped {
            return Some(x);
        }
        let (most, all_in) = self.most(chips);
        let (low, high) = (chips.up(least), chips.down(most));
        if all_in && (x >= most || low > high) {
            return Some(self.top);
        }
        let wanted = x.min(most);
        let (down, up) = (chips.down(wanted), chips.up(wanted));
        let nearest = if up - wanted <= wanted - down { up } else { down };
        (low <= high).then(|| nearest.max(low).min(high))
    }

    /// Whether a bet here is a donk bet: nobody has bet on this street, and `last_aggressor`, who bet or raised last on the street before, still has to act.
    /// (Of two players: the one out of position bets into the one in position. An aggressor who is all-in has nothing left to act with.)
    pub fn leads_into(&self, last_aggressor: Option<usize>) -> bool {
        self.wagers.count == 0 && last_aggressor.is_some_and(|q| q != self.player && self.seats[q].pending)
    }

    /// Every action: fold and call, or check, then the bets or raises of `offer`.
    pub fn plays(&self, chips: &impl Chips<T>, offer: &Offer) -> Vec<Play<T>> {
        let menu = offer.sizes;
        let open = self.faced <= self.me.bet;
        // (Raise level: the street's opening bet and every raise so far.)
        let percents = if open { menu.bet_sizes(self.leads_into(offer.last_aggressor)) } else { menu.raise_sizes(self.wagers.count) };
        let more = [percents, offer.more_sizes].concat();
        let percents = if offer.more_sizes.is_empty() { percents } else { &more };
        let mut out = Vec::with_capacity(percents.len() + 3);
        out.extend_from_slice(if open { &[Play::Check] } else { &[Play::Fold, Play::Call] });
        if self.may_raise() {
            let totals = self.sizes(chips, percents, menu.allin);
            out.extend(self.committed(chips, totals, offer.allin_commit).into_iter().map(Play::Bet));
        }
        out
    }

    /// `totals` with those that put in at least `share` of what can be called made all-in (kept once, last). Where the caps keep the all-in out of the menu
    /// nothing is.
    fn committed(&self, chips: &impl Chips<T>, mut totals: Vec<T>, share: f64) -> Vec<T> {
        if share > 0.0 && self.all_in_allowed(chips) {
            let own = self.me.bet;
            let least = chips.part(self.top - own, share);
            let before = totals.len();
            totals.retain(|&t| t < self.top && t - own < least);
            if totals.len() < before {
                totals.push(self.top);
            }
        }
        totals
    }
}

/// Whether a street that starts with `pot` and nobody's bet has other actions under the first limits than under the second. `menu`: a player's sizes. (Donk bets and
/// `allin_commit` are left out.) Walked in step, so that it ends at the first difference.
pub fn plays_differ<'m, T: Money>(chips: &impl Chips<T>, limits: [&Limits<T>; 2], stacks: &[T], pot: T, menu: &impl Fn(usize) -> &'m StreetSizes) -> bool {
    let (mut seats, mut wagers): (Vec<_>, _) = (stacks.iter().map(|&x| Seat::new(x)).collect(), Wagers::default());
    new_street(&mut seats, &mut wagers).is_some_and(|p| differ_from(chips, limits, &seats, p, wagers, pot, menu))
}

fn differ_from<'m, T: Money>(chips: &impl Chips<T>, limits: [&Limits<T>; 2], seats: &[Seat<T>], p: usize, wagers: Wagers<T>, pot: T, menu: &impl Fn(usize) -> &'m StreetSizes) -> bool {
    let offer = Offer { sizes: menu(p), more_sizes: &[], last_aggressor: None, allin_commit: 0.0 };
    let [ours, theirs] = limits.map(|l| Turn::new(seats, p, wagers, l, pot).plays(chips, &offer));
    if ours.len() != theirs.len() || ours.iter().any(|x| !theirs.contains(x)) {
        return true;
    }
    ours.into_iter().any(|play| {
        let (mut next, mut now) = (seats.to_vec(), wagers);
        act(&mut next, p, play, &mut now);
        let pot = pot + (next[p].bet - seats[p].bet);
        next_to_act(&next, p).is_some_and(|q| differ_from(chips, limits, &next, q, now, pot, menu))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole chips; all-in where less than a tenth of the pot is left; an increment of 5.
    struct Whole;
    impl Chips<i64> for Whole {
        fn share(&self, base: i64, percent: f64, of: i64) -> i64 {
            base + (percent / 100.0 * of as f64).round() as i64
        }
        fn near_all_in(&self, behind: i64, pot: i64) -> bool {
            10 * behind < pot
        }
        fn part(&self, of: i64, share: f64) -> i64 {
            (of as f64 * share).round() as i64
        }
        fn whole(&self, x: i64) -> i64 {
            x
        }
        fn down(&self, x: i64) -> i64 {
            x.div_euclid(5) * 5
        }
        fn up(&self, x: i64) -> i64 {
            self.down(x + 4)
        }
    }

    const NO_LIMIT: Limits<i64> = Limits { wagers: 9, least: 1, min_bet: 0, max_bet: None, max_total: None, capped: false };

    /// A street with 100 in the pot played so far; the player to act, if any.
    fn street(stacks: &[i64], plays: &[Play<i64>]) -> (Vec<Seat<i64>>, Wagers<i64>, Option<usize>) {
        let (mut seats, mut wagers): (Vec<_>, _) = (stacks.iter().map(|&x| Seat::new(x)).collect(), Wagers::default());
        let mut to_act = new_street(&mut seats, &mut wagers);
        for &play in plays {
            let p = to_act.unwrap();
            act(&mut seats, p, play, &mut wagers);
            to_act = next_to_act(&seats, p);
        }
        (seats, wagers, to_act)
    }

    fn turn<R>(stacks: &[i64], limits: &Limits<i64>, plays: &[Play<i64>], ask: impl FnOnce(Turn<i64>) -> R) -> R {
        let (seats, wagers, to_act) = street(stacks, plays);
        ask(Turn::new(&seats, to_act.unwrap(), wagers, limits, 100 + seats.iter().map(|s| s.bet).sum::<i64>()))
    }

    use Play::{Bet, Call, Check, Fold};

    #[test]
    fn who_acts_next() {
        let next = |stacks: &[i64], plays: &[Play<i64>]| street(stacks, plays).2;
        // Who is all-in is passed over; a bet comes back to who checked; the street ends with the last answer.
        assert_eq!(next(&[0, 50, 50], &[]), Some(1));
        assert_eq!(next(&[50, 0, 50], &[Check]), Some(2));
        assert_eq!(next(&[50, 50, 50], &[Check, Bet(10), Fold]), Some(0));
        assert_eq!(next(&[50, 50, 50], &[Check, Bet(10), Fold, Call]), None);
        assert_eq!(next(&[50, 0, 0], &[]), None, "nobody to bet against");
        // Nine players: a bet of the fifth is answered by the eight others, in turn.
        let mut plays = vec![Check; 4];
        plays.push(Bet(10));
        for q in [5, 6, 7, 8, 0, 1, 2, 3] {
            assert_eq!(next(&[50; 9], &plays), Some(q));
            plays.push(Call);
        }
        assert_eq!(next(&[50; 9], &plays), None);
    }

    /// TDA rule 49, example 1 (2026 addendum): A bets 100, B all-in 125, C calls, D all-in 200.
    #[test]
    fn who_may_raise() {
        let may = |plays: &[Play<i64>]| turn(&[5000, 125, 5000, 200], &NO_LIMIT, plays, |t| (t.player, t.may_raise()));
        let first = [Bet(100), Bet(125), Call, Bet(200)];
        assert_eq!(may(&first), (0, true), "faces 100, a full raise by two all-ins");
        assert_eq!(may(&[&first[..], &[Call]].concat()), (2, false), "faces 75");
        assert_eq!(may(&[&first[..], &[Bet(300)]].concat()), (2, true), "faces 175");
        assert_eq!(may(&[Bet(100), Bet(125)]), (2, true), "has not acted");
        // Nobody left to answer, no wagers left, no chips beyond the call.
        assert!(!turn(&[500, 100], &NO_LIMIT, &[Check, Bet(100)], |t| t.may_raise()));
        assert!(!turn(&[500, 500], &Limits { wagers: most_wagers(9, Some(0)), ..NO_LIMIT }, &[Bet(100)], |t| t.may_raise()));
        assert!(!turn(&[500, 100], &NO_LIMIT, &[Bet(100)], |t| t.may_raise()));
    }

    #[test]
    fn sizes_by_hand() {
        let sizes = |stacks: &[i64], limits: &Limits<i64>, plays: &[Play<i64>], percents: &[f64], all_in| turn(stacks, limits, plays, |t| t.sizes(&Whole, percents, all_in));
        // Of 100; 230 leaves 20 of 250, less than a tenth of 330. Each once.
        assert_eq!(sizes(&[250; 2], &NO_LIMIT, &[], &[75.0, 50.0, 230.0, 75.0], true), [75, 50, 250]);
        // A bet of 50 called: 200. 50 + 100 % of 200; 10 % is lifted to the smallest raise.
        assert_eq!(sizes(&[1000; 2], &NO_LIMIT, &[Bet(50)], &[10.0, 100.0], false), [100, 250]);
        // All-in for less than a raise, and no more than the deepest opponent can call.
        assert_eq!(sizes(&[1000, 80], &NO_LIMIT, &[Bet(50)], &[10.0], false), [80]);
        assert_eq!(sizes(&[1000, 300, 200], &NO_LIMIT, &[], &[400.0], true), [300]);
        assert_eq!(sizes(&[1000, 300, 200], &NO_LIMIT, &[Check, Check, Bet(20)], &[400.0], true), [300]);
    }

    #[test]
    fn caps_by_hand() {
        let caps = Limits { capped: true, max_bet: Some(62), ..NO_LIMIT };
        let sizes = |stack: i64, limits: &Limits<i64>, plays: &[Play<i64>], percents: &[f64]| turn(&[stack; 2], limits, plays, |t| (t.sizes(&Whole, percents, true), t.all_in_allowed(&Whole)));
        // At most 62, so 60; 33 is 35; no all-in, unless the stack is within the cap: then exact.
        assert_eq!(sizes(500, &caps, &[], &[33.0, 75.0]), (vec![35, 60], false));
        assert_eq!(sizes(61, &caps, &[], &[33.0, 75.0]), (vec![35, 61], true));
        // A raise of 50 to 62 over a bet of 50: 100 to 112, so 110.
        assert_eq!(sizes(500, &caps, &[Bet(50)], &[10.0, 100.0]), (vec![100, 110], false));
        // No raise fits under a total of 90; a smallest bet of 20.
        assert_eq!(sizes(500, &Limits { max_total: Some(90), ..caps.clone() }, &[Bet(50)], &[50.0]).0, [0; 0]);
        assert_eq!(sizes(500, &Limits { min_bet: 20, ..caps.clone() }, &[], &[3.0]).0, [20, 60]);
    }

    #[test]
    fn where_a_smallest_bet_changes_a_street() {
        let differ = |stack: i64, sizes: &[f64], min_bet: i64| {
            let menu = StreetSizes { bet: sizes.to_vec(), raise: sizes.to_vec(), allin: true, ..Default::default() };
            plays_differ(&Whole, [&Limits { min_bet, ..NO_LIMIT }, &NO_LIMIT], &[stack; 3], 100, &|_| &menu)
        };
        assert!(!differ(1000, &[33.0, 75.0], 30), "every bet and raise is legal by itself");
        assert!(differ(1000, &[33.0, 75.0], 40), "33");
        // (A raise by 10 % of 100 + 2 x 80 over a bet of 80 is by 80 in both.)
        assert!(!differ(1000, &[10.0, 80.0], 5));
        assert!(!differ(20, &[33.0], 40), "all-in for less either way");
    }

    #[test]
    fn an_action_moves_the_chips() {
        let (seats, wagers, _) = street(&[500, 120, 60], &[Bet(50), Bet(120), Call]);
        assert_eq!(seats.iter().map(|s| (s.bet, s.behind, s.pending)).collect::<Vec<_>>(), [(50, 450, true), (120, 0, false), (60, 0, false)]);
        assert_eq!((wagers.count, wagers.last), (2, 70));
        // An all-in for less: 30 more, the full raise is still 50.
        assert_eq!(street(&[500, 80, 500], &[Bet(50), Bet(80)]).1.last, 50);
        let menu = StreetSizes { bet: vec![50.0], raise: vec![100.0], ..Default::default() };
        let offer = Offer { sizes: &menu, more_sizes: &[], last_aggressor: None, allin_commit: 0.0 };
        assert_eq!(turn(&[500; 2], &NO_LIMIT, &[Bet(50)], |t| t.plays(&Whole, &offer)), [Fold, Call, Bet(250)]);
        assert_eq!(turn(&[500; 2], &NO_LIMIT, &[], |t| t.plays(&Whole, &offer)), [Check, Bet(50)]);
        // 250 is half of what is behind: all-in from half on.
        assert_eq!(turn(&[500; 2], &NO_LIMIT, &[Bet(50)], |t| t.plays(&Whole, &Offer { allin_commit: 0.5, ..offer })), [Fold, Call, Bet(500)]);
    }

    /// Three players; the third, the second or the first bet last on the street before.
    #[test]
    fn a_donk_bet_is_one_before_the_last_aggressor_has_acted() {
        let menu = StreetSizes { bet: vec![50.0], donk: Some(vec![20.0]), ..Default::default() };
        let first_bet = |stacks: [i64; 3], plays: &[Play<i64>], last_aggressor: Option<usize>| {
            turn(&stacks, &NO_LIMIT, plays, |t| t.plays(&Whole, &Offer { sizes: &menu, more_sizes: &[], last_aggressor, allin_commit: 0.0 })[1])
        };
        let (donk, bet, deep) = (Bet(20), Bet(50), [500; 3]);
        assert_eq!([first_bet(deep, &[], Some(2)), first_bet(deep, &[Check], Some(2)), first_bet(deep, &[Check, Check], Some(2))], [donk, donk, bet]);
        assert_eq!([first_bet(deep, &[], Some(1)), first_bet(deep, &[Check], Some(1)), first_bet(deep, &[Check, Check], Some(1))], [donk, bet, bet]);
        assert_eq!([first_bet(deep, &[], Some(0)), first_bet(deep, &[], None)], [bet, bet]);
        assert_eq!(first_bet([500, 500, 0], &[], Some(2)), bet, "the aggressor is all-in");
    }
}
