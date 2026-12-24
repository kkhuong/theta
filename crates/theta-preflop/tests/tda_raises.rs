//! Short all-ins by TDA rules 45-A and 49-A, against a second calculation that shares no code with the engine or with the
//! random search's reference (`fuzz/chips.rs`): each player's own ledger of what he had in front when he last acted, and the wagers of
//! the street one by one. The hands are made to meet the rule: one or two deep stacks and short ones a little apart, players
//! who seldom fold and often go all-in.

use theta_preflop::betting::{AnteType, Compat, HandSetup, Position, Straddle};

/// xorshift64.
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// One street as a dealer sees it.
struct Street {
    /// Every wager in turn, as the level of betting after it, the blind (or straddle) first.
    levels: Vec<i64>,
    bet_minimum: i64,
    /// What each player owed nothing against when he last acted here: his chips in front then; none before he acts.
    settled: Vec<Option<i64>>,
}

impl Street {
    fn new(n: usize, blind: i64, bet_minimum: i64) -> Street {
        Street { levels: vec![blind], bet_minimum, settled: vec![None; n] }
    }

    /// "At least the size of the largest previous bet or raise": of those that were full ones.
    fn size(&self) -> i64 {
        let mut size = self.bet_minimum;
        for w in self.levels.windows(2) {
            if w[1] - w[0] >= size {
                size = w[1] - w[0];
            }
        }
        size
    }

    fn least(&self) -> i64 {
        self.levels.last().unwrap() + self.size()
    }

    /// 45-A: who has acted needs a full bet or raise in front of him, whoever's chips it is made of.
    fn open_for(&self, p: usize) -> bool {
        self.settled[p].is_none_or(|mine| self.levels.last().unwrap() - mine >= self.size())
    }

    /// The rule of before (HRC's): open unless the player acted after the last raise that was full against the last full one.
    fn open_by_hrc(&self, history: &[(usize, Option<i64>)], p: usize, blind: i64) -> (bool, i64) {
        let (mut level, mut size, mut acted) = (blind, self.bet_minimum, false);
        for &(who, to) in history {
            if let Some(to) = to.filter(|to| *to >= level + size) {
                (size, level, acted) = (to - level, to, false);
            }
            acted |= who == p;
        }
        (!acted, level + size)
    }
}

#[derive(Default, Debug)]
struct Met {
    decisions: usize,
    /// Who has acted faces a raise he may not raise again.
    closed: usize,
    /// Several short all-ins that add up to a full raise for who acted.
    added_up: usize,
    /// The rule of before says something else about who may raise, or about the least raise.
    other_who: usize,
    other_least: usize,
    after_flop: usize,
}

fn setup(rng: &mut Rng, compat: Compat) -> HandSetup {
    let n = 3 + rng.below(4) as usize;
    let base = 100 + rng.below(500) as i64;
    let mut stacks: Vec<i64> = (0..n).map(|_| base + 25 * rng.below(20) as i64).collect();
    for _ in 0..1 + rng.below(3) {
        let deep = rng.below(n as u64) as usize;
        stacks[deep] = 3_000 + 500 * rng.below(5) as i64;
    }
    if rng.below(4) == 0 {
        let short = n - 1 - rng.below(2) as usize;
        stacks[short] = 20 + 10 * rng.below(14) as i64;
    }
    let mut s = HandSetup::new(stacks, 100, 50, 0).with_compat(compat);
    (s.ante_type, s.ante) = [(AnteType::Regular, 0), (AnteType::Regular, 12), (AnteType::BigBlindBlindFirst, 100), (AnteType::BigBlindAnteFirst, 100)][rng.below(4) as usize];
    s.straddle = [Straddle::Off, Straddle::Off, Straddle::Off, Straddle::Single, Straddle::Button][rng.below(5) as usize];
    if n < 4 {
        s.straddle = Straddle::Off;
    }
    s.skip_sb = s.straddle == Straddle::Off && rng.below(8) == 0;
    s
}

fn play(rng: &mut Rng, compat: Compat, met: &mut Met) {
    let setup = setup(rng, compat);
    let n = setup.stacks.len();
    let top_blind = if setup.straddle == Straddle::Off { 100 } else { 200 };
    let mut pos = Position::new(&setup);
    for street in 0..4 {
        let blind = if street == 0 { top_blind } else { 0 };
        let mut table = Street::new(n, blind, top_blind);
        let mut history: Vec<(usize, Option<i64>)> = vec![];
        while let Some(p) = pos.actor {
            met.decisions += 1;
            let (front, behind) = (pos.state.bets.clone(), pos.state.stacks.clone());
            let live: Vec<usize> = (0..n).filter(|&q| !pos.state.is_folded(q)).collect();
            if live.len() < 2 {
                assert!(!pos.can_raise(), "a raise at nobody: {setup:?} {:?}", pos.actions);
                break;
            }
            let top = live.iter().map(|&q| front[q]).max().unwrap();
            let reach = live.iter().filter(|&&q| q != p).map(|&q| front[q] + behind[q]).max().unwrap();
            let someone = live.iter().any(|&q| q != p && behind[q] > 0);
            let possible = front[p] + behind[p] > top && reach > top && someone;
            let raised = table.levels.len() > 1;
            let (hrc_open, hrc_least) = table.open_by_hrc(&history, p, blind);
            let tda = compat == Compat::Fixed && theta_runtime::rules::TDA_RAISES;
            // Before anybody raised, who acts again does so because a short blind was made up to a whole one.
            let open = !raised || if tda { table.open_for(p) } else { hrc_open };
            let least = if tda { table.least() } else { hrc_least };
            let at = || format!("{setup:?}\n{:?}, seat {p}, {front:?} in front, {behind:?} behind, wagers {:?}, settled {:?}", pos.actions, table.levels, table.settled);
            assert_eq!(pos.can_raise(), possible && open, "who may raise: {}", at());
            if pos.can_raise() {
                assert_eq!(pos.min_raise, least, "the least raise: {}", at());
                assert_eq!(pos.max_raise, (front[p] + behind[p]).min(reach), "the most: {}", at());
            }
            if possible && raised && table.settled[p].is_some() {
                met.closed += usize::from(!table.open_for(p));
                let short = table.levels.windows(2).rev().take_while(|w| w[1] - w[0] < table.size()).count();
                met.added_up += usize::from(table.open_for(p) && short > 1);
                met.other_who += usize::from(table.open_for(p) != hrc_open);
                met.after_flop += usize::from(street > 0);
            }
            met.other_least += usize::from(possible && table.least() != hrc_least);

            let choice = rng.below(20);
            let next = if pos.can_raise() && (choice < 9 || (table.levels.len() < 3 && choice < 13)) {
                let to = match rng.below(4) {
                    0 | 1 => pos.max_raise,
                    2 => pos.clamp_raise(pos.min_raise),
                    _ => pos.clamp_raise(pos.min_raise + 25 * rng.below(8) as i64),
                };
                pos.raise_to(to)
            } else if pos.can_check() {
                pos.check()
            } else if choice < 18 {
                pos.call()
            } else {
                pos.fold()
            };
            let now = next.state.bets[p];
            let wager = next.actions.last().is_some_and(|a| a.kind == theta_preflop::betting::ActionKind::Raise);
            if wager {
                // A short stack over a short blind can "raise" to less than a whole blind: the level stays.
                table.levels.push(now.max(*table.levels.last().unwrap()));
            }
            history.push((p, wager.then_some(now)));
            table.settled[p] = Some(now);
            pos = next;
        }
        if street == 3 || pos.state.live_players() < 2 || (0..n).filter(|&q| !pos.state.is_folded(q)).count() < 2 {
            break;
        }
        pos = pos.next_street();
    }
}

fn many(compat: Compat, seed: u64, hands: usize) -> Met {
    let (mut rng, mut met) = (Rng(seed), Met::default());
    for _ in 0..hands {
        play(&mut rng, compat, &mut met);
    }
    println!("{compat:?}: {met:?}");
    met
}

#[test]
fn legal_raises_by_a_dealers_ledger() {
    let met = many(Compat::Fixed, 0x7da_2026, 300_000);
    assert!(met.closed > 10_000 && met.added_up > 1_000 && met.other_who > 1_000 && met.other_least > 50_000 && met.after_flop > 10_000, "the hands hardly meet the rule: {met:?}");
}

/// HRC mode keeps HRC's rule, on the same hands.
#[test]
fn hrc_mode_measures_as_hrc() {
    many(Compat::Hrc, 0x7da_2026, 300_000);
}
