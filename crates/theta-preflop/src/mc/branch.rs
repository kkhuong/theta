//! Work on the part of a tree below one of its decisions.
//!
//! * [`McSolver::branch`] and [`McSolver::run_branch`]: HRC's "Selected
//!   Subtree" sampling (`mn` created by `mn.a(..)` on an inner node). Only
//!   deals that reach the node are sampled: every player's hand is drawn
//!   from the range with which that player gets there.
//! * [`McSolver::replace_branch`]: HRC's "Add or Replace Action" (`js`,
//!   `jt`): one action of a decision gets a newly built tree below it.
//! * [`McSolver::reach_combos`]: the range of each player at a node on a
//!   board (`lq`), which is what a postflop calculation started from that
//!   node deals from.

use theta_runtime::err;
use crate::abstraction::BucketError;
use crate::node_error::NodeError;
use super::lookahead::Lookahead;
use super::ranges::GuideTable;
use super::{build, link, settle, Deal, Decision, EndQueue, McSolver, Node, NodeKind, Rng, SeedOf, Store, StoreKind, Tree, Worker, WHOLE_HAND};
use crate::betting::{ActionKind, Position};
use crate::cards::CardSet;
use crate::hands::{combos, NUM_CLASSES, NUM_COMBOS};
use crate::tree::{CheckRules, PostflopRules, TreeRules};
use std::sync::Arc;
use theta_runtime::error::{Case, Error};
use theta_runtime::fault::{said, Fault};

/// What sampling below a node needs (`mn` with its fields `a` (node), the
/// players who act below, the ranges and the range sampler `lw`).
#[derive(Clone)]
pub struct Branch {
    /// Index of the decision the sampling starts from.
    pub node: usize,
    /// The players with a decision at or below the node, in the order they
    /// first appear walking the tree.
    pub actors: Vec<usize>,
    /// For every player, the weight of each hand class at the node.
    pub ranges: Vec<Vec<f64>>,
    /// For every player, how much one deal counts where that player learns from it ([`super::together`]). Empty: 1.
    pub(super) counts: Vec<f64>,
    /// `None` for a player whose range is all hands with equal weight.
    samplers: Vec<Option<GuideTable>>,
    /// How the hands are dealt, one for each of the players [`Self::check_fits`] was asked about.
    pub(super) dealings: Vec<Dealing>,
    /// Asked while a deal is looked for, see [`Self::stop_when`].
    stop: Option<Stop>,
}

/// How the hands of a deal below a decision come about, see [`McSolver::deal_branch_hands`].
#[derive(Clone)]
pub(super) struct Dealing {
    /// Cards no hand has.
    dead: CardSet,
    /// Players whose ranges seldom fit together, dealt first.
    ahead: Option<Arc<Lookahead>>,
    /// Players drawn from their ranges one by one; a shared card drops the deal.
    drawn: Vec<usize>,
    /// Players who get any two cards that are left.
    any: Vec<usize>,
}

/// Whether the work is to stop: a caller's cancel flag.
pub type Stop = Arc<dyn Fn() -> bool + Send + Sync>;

/// Why no hands came for a deal below a decision.
#[derive(Debug)]
pub(super) enum NoDeal {
    /// The caller's [`Stop`] said so.
    Stopped,
    /// [`MAX_TRIES`] draws in a row shared a card.
    NeverFits,
}

impl std::fmt::Display for NoDeal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NoDeal::Stopped => theta_runtime::interrupt::STOPPED,
            NoDeal::NeverFits => "the ranges at this decision never fit together: no hands could be dealt",
        })
    }
}

impl std::error::Error for NoDeal {}

impl Case for NoDeal {
    fn fault(&self) -> Option<Fault> {
        matches!(self, NoDeal::Stopped).then(said::stopped)
    }
}

/// The draws of the trial before anything is dealt below a decision ([`Branch::check_fits`]). When none of them fits,
/// fewer than about one in a million does.
const TRIAL: u64 = 2_000_000;
/// The same for some of the players only, to find those whose ranges collide.
const TRIAL_FEW: u64 = 200_000;
/// Draws in a row for one deal. Ranges that pass the trial need about a million at the very most, so this is never met; it
/// is here so that no change of the ranges can make the loop endless again.
const MAX_TRIES: u64 = 1_000_000_000;
/// Ranges of which fewer than one draw in so many fits are dealt with a [`Lookahead`], whose deals cost about as much as 50 to
/// 100 draws (`results/rare_dealing_2026-12-31`).
const SELDOM: u64 = 100;
/// The fits that are waited for to tell how often ranges fit: enough to be right within a third.
const FITS_COUNTED: u64 = 50;
/// The most players of one [`Lookahead`], the tightest ranges: its table grows about fivefold with each.
const MAX_AHEAD: usize = 5;

impl Branch {
    /// Sampling below `node` with the weight of each hand class for every player. `seats`: their names, for a refusal.
    pub(super) fn new(node: usize, actors: Vec<usize>, ranges: Vec<Vec<f64>>, seats: &[String]) -> Result<Self, Error> {
        let class = &combos().class;
        let mut samplers = Vec::with_capacity(ranges.len());
        for (player, range) in ranges.iter().enumerate() {
            let max = range.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let min = range.iter().cloned().fold(f64::INFINITY, f64::min);
            if max == 0.0 {
                // HRC warns in its dialog and fails if one goes on.
                return Err(err!("{} never gets here with the current strategies", seats[player]));
            }
            samplers.push(if min == max {
                None
            } else {
                let weights: Vec<f64> = (0..NUM_COMBOS).map(|c| range[class[c] as usize]).collect();
                Some(GuideTable::new(&weights).ok_or_else(|| err!("a range has a weight that is not a number"))?)
            });
        }
        Ok(Branch { node, actors, ranges, counts: Vec::new(), samplers, dealings: Vec::new(), stop: None })
    }

    /// `stop` is asked again and again while hands that fit together are looked for: a run below a decision whose ranges
    /// seldom fit can then be stopped in the middle of its deals.
    pub fn stop_when(&mut self, stop: Stop) {
        self.stop = Some(stop);
    }

    /// Whether `wanted` of `tries` attempts deal hands that fit together.
    fn fits(&self, dealing: &Dealing, tries: u64, wanted: u64) -> bool {
        // Numbers of its own: the run's generators are not touched.
        let mut rng = Rng::new([0x9E37_79B9_7F4A_7C15, 2, 3, 4]);
        let mut hands = vec![0; self.samplers.len()];
        let mut left = wanted;
        (0..tries).any(|_| {
            left -= u64::from(McSolver::try_branch_hands(self, dealing, &mut rng, &mut hands).is_some());
            left == 0
        })
    }

    /// `players` drawn from their ranges one by one, and any two cards for the others.
    pub(super) fn draw_by_draw(&self, players: &[usize], dead: CardSet) -> Dealing {
        let any = (0..self.samplers.len()).filter(|p| !players.contains(p)).collect();
        Dealing { dead, ahead: None, drawn: players.to_vec(), any }
    }

    /// The same with the tightest ranges of `players` dealt by a [`Lookahead`]. Every hand comes equally often.
    pub(super) fn looking_ahead(&self, players: &[usize], dead: CardSet) -> Dealing {
        // The chance that a player holds the same hand twice: high for a tight range.
        let tight = |player: usize| {
            let weights = || combos().class.iter().map(|&c| self.ranges[player][c as usize]);
            weights().map(|w| w * w).sum::<f64>() / weights().sum::<f64>().powi(2)
        };
        let mut order = players.to_vec();
        order.sort_by(|&a, &b| tight(b).total_cmp(&tight(a)));
        let drawn = order.split_off(order.len().min(MAX_AHEAD));
        let ahead = Lookahead::new(order.iter().map(|&p| (p, &self.ranges[p][..])), dead);
        Dealing { ahead: Some(Arc::new(ahead)), drawn, ..self.draw_by_draw(players, dead) }
    }

    /// Whether hands drawn in this way fit in at least one draw of [`SELDOM`].
    fn fits_readily(&self, dealing: &Dealing) -> bool {
        self.fits(dealing, SELDOM * FITS_COUNTED, FITS_COUNTED)
    }

    /// Draw by draw where that fits often enough, else looking ahead.
    fn dealing(&self, players: &[usize], dead: CardSet) -> Dealing {
        let drawn = self.draw_by_draw(players, dead);
        if self.fits_readily(&drawn) {
            drawn
        } else {
            self.looking_ahead(players, dead)
        }
    }

    /// The players who in turn get any two cards ([`McSolver::iterate_branch`]); `None` where everybody is dealt from the ranges.
    fn skipped(&self) -> Vec<Option<usize>> {
        if self.per_player() { self.actors.iter().map(|&p| Some(p)).collect() } else { vec![None] }
    }

    /// The players dealt from a range when `skip` gets any two cards.
    fn dealt_from_ranges(&self, skip: Option<usize>) -> Vec<usize> {
        (0..self.samplers.len()).filter(|&p| self.samplers[p].is_some() && Some(p) != skip).collect()
    }

    /// Settles that the hands are drawn one by one, where they fit readily ([`Self::fits_readily`]). False where it does not.
    pub(super) fn deals_readily(&mut self) -> bool {
        let ways = self.skipped().into_iter().map(|skip| self.draw_by_draw(&self.dealt_from_ranges(skip), 0));
        let ready: Option<Vec<Dealing>> = ways.map(|way| self.fits_readily(&way).then_some(way)).collect();
        self.dealings = ready.unwrap_or_default();
        !self.dealings.is_empty()
    }

    /// Settles how the hands are dealt, and refuses ranges that (nearly) never fit together: three players on only AA.
    /// HRC, and this port until 2026-12-30, would look for a deal for hours or for ever. `skip`: the players who in turn
    /// get any two cards ([`McSolver::iterate_branch`]), `None` where everybody is dealt from the ranges; each gets its
    /// entry of [`Self::dealings`]. No hand has a card of `dead`. The error names the fewest players whose ranges collide.
    pub(super) fn check_fits(&mut self, skip: &[Option<usize>], dead: CardSet, seats: &[String]) -> Result<(), Error> {
        self.dealings.clear();
        for &skip in skip {
            let players = self.dealt_from_ranges(skip);
            let dealing = self.dealing(&players, dead);
            if self.fits(&dealing, TRIAL, 1) {
                self.dealings.push(dealing);
                continue;
            }
            let mut groups: Vec<Vec<usize>> =
                (1..1u32 << players.len()).map(|m| (0..players.len()).filter(|i| m >> i & 1 == 1).map(|i| players[i]).collect()).collect();
            groups.sort_by_key(Vec::len);
            let collide = groups.into_iter().find(|g| g.len() < players.len() && !self.fits(&self.dealing(g, dead), TRIAL_FEW, 1)).unwrap_or(players);
            let named: Vec<String> = collide.iter().map(|&p| format!("{} ({})", seats[p], self.top_hands(p))).collect();
            return Err(err!(
                "this line practically never happens: in {TRIAL} tries the ranges of {} never fit together, because their \
                 hands need the same cards. To study the line, give one of them other hands there (a lock or a player model).",
                match named.split_last() {
                    Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
                    _ => named.concat(),
                }
            ));
        }
        Ok(())
    }

    /// The hands that make up most of a player's range at the node: "AA 67%, KK 33%".
    fn top_hands(&self, player: usize) -> String {
        let mut weights = [0.0; NUM_CLASSES];
        for &c in &combos().class {
            weights[c as usize] += self.ranges[player][c as usize];
        }
        let total: f64 = weights.iter().sum();
        let mut order: Vec<usize> = (0..NUM_CLASSES).filter(|&c| weights[c] >= 0.01 * total).collect();
        order.sort_by(|&a, &b| weights[b].total_cmp(&weights[a]));
        let names = crate::realize::class_names();
        let mut text: Vec<String> = order.iter().take(3).map(|&c| format!("{} {:.0}%", names[c], 100.0 * weights[c] / total)).collect();
        if order.len() > 3 {
            text.push("..".into());
        }
        text.join(", ")
    }
    /// HRC's two ways of sampling below a node. While every player who acts
    /// below has all hands (mode 1, `false`), a deal is one walk that
    /// updates every decision on its line, as for a whole tree. Otherwise
    /// (mode 2, `true`) each acting player in turn gets any two cards while
    /// the others are dealt from their ranges, and only that player's
    /// decisions are updated, weighted by how likely the player is to get
    /// here with those cards.
    pub fn per_player(&self) -> bool {
        self.actors.iter().any(|&p| self.samplers[p].is_some())
    }
}

/// Flop, turn and river from the cards not in `used` (`lu.a(rng, long[], long)`).
pub(super) fn deal_board(rng: &mut Rng, mut used: CardSet) -> [CardSet; 4] {
    let mut boards = [0u64; 4];
    let mut board = 0u64;
    for (street, cards) in [(1, 3), (2, 1), (3, 1)] {
        for _ in 0..cards {
            let card = loop {
                let c = 1u64 << rng.below(52);
                if c & used == 0 {
                    break c;
                }
            };
            used |= card;
            board |= card;
        }
        boards[street] = board;
    }
    boards
}

/// A reach range (HRC's `lq`) without the hands that the board at a
/// decision on `street` blocks. A preflop decision, or a board shorter than the street,
/// leaves it as it is.
pub fn remove_known_board(range: Vec<f64>, street: usize, boards: &[CardSet]) -> Vec<f64> {
    match boards.get(street) {
        Some(&board) if street > 0 => super::mask_range(&range, board),
        _ => range,
    }
}

/// Copies into `new` (a fresh store of the same kind) what `old` learned:
/// the counter, the node sums and each bucket's weight as they are, and the
/// regrets and strategy sums of action `a` from old action `from[a]`
/// (nothing for `None`: that action stays at zero).
fn carry_over(old: &Store, new: &Store, from: &[Option<usize>]) {
    use std::sync::atomic::Ordering::Relaxed;
    debug_assert_eq!(old.kind, new.kind);
    old.write_out();
    let (n, m) = (new.actions, old.actions);
    new.data[0].set(old.data[0].get());
    new.visits.store(old.visits.load(Relaxed), Relaxed);
    for (a, &was) in from.iter().enumerate() {
        let Some(o) = was else { continue };
        if new.kind.node_sums() {
            new.data[1 + a].set(old.data[1 + o].get());
        }
        if let (Some(to), Some(cell)) = (new.written.get(a), old.written.get(o)) {
            to.set(cell.get());
        }
    }
    for bucket in 0..new.buckets().min(old.buckets()) {
        let (to, at) = (new.regrets(bucket), old.regrets(bucket));
        if new.kind.weight() {
            new.data[to + n].set(old.data[at + m].get());
        }
        for (a, &was) in from.iter().enumerate() {
            let Some(o) = was else { continue };
            new.data[to + a].set(old.data[at + o].get());
            if let (Some(to), Some(at)) = (new.sums(bucket), old.sums(bucket)) {
                new.data[to + a].set(old.data[at + o].get());
            }
        }
    }
}

impl McSolver {
    /// The parent of every node (`None` for the root).
    pub fn parents(&self) -> Vec<Option<usize>> {
        let mut parents = vec![None; self.nodes.len()];
        for (index, node) in self.nodes.iter().enumerate() {
            for &child in node.decision().map_or(&[][..], |d| &d.children) {
                parents[child] = Some(index);
            }
        }
        parents
    }

    /// The decisions on the way from the root to `node`, each with the
    /// index of the action taken there; the root comes first.
    pub fn line_to(&self, node: usize) -> Vec<(usize, usize)> {
        self.line_by(&self.parents(), node)
    }

    /// The same when the parents ([`Self::parents`]) are known, for many nodes.
    pub fn line_by(&self, parents: &[Option<usize>], node: usize) -> Vec<(usize, usize)> {
        let mut line = Vec::new();
        let mut at = node;
        while let Some(parent) = parents[at] {
            let action = self.nodes[parent].decision().unwrap().children.iter().position(|&c| c == at).unwrap();
            line.push((parent, action));
            at = parent;
        }
        line.reverse();
        line
    }

    /// How often each bucket takes `action` at a decision (`mf.b(int)`).
    pub fn action_strategy(&self, node: usize, action: usize) -> Vec<f64> {
        let d = self.nodes[node].decision().expect("not a decision");
        (0..d.buckets()).map(|bucket| d.average(bucket)[action]).collect()
    }

    /// The weight of each hand class in `player`'s range at `node`
    /// (`TreeNode.f(int)`): all ones at the root, times the strategy of the
    /// action taken at each of the player's decisions on the way. All of
    /// those must be preflop decisions.
    pub fn reach_classes(&self, node: usize, player: usize) -> Vec<f64> {
        self.reach_along(&self.line_to(node), player)
    }

    /// [`Self::reach_classes`] at the end of a line ([`Self::line_to`]).
    pub fn reach_along(&self, line: &[(usize, usize)], player: usize) -> Vec<f64> {
        self.play_along(vec![1.0; NUM_CLASSES], line, player, |at, action| self.action_strategy(at, action))
    }

    /// `player`'s `range` at the end of a line, when each of that player's decisions on it plays its action as `strategy` says.
    pub(super) fn play_along(&self, mut range: Vec<f64>, line: &[(usize, usize)], player: usize, strategy: impl Fn(usize, usize) -> Vec<f64>) -> Vec<f64> {
        for &(at, action) in line.iter().filter(|&&(at, _)| self.nodes[at].decision().is_some_and(|d| d.actor == player)) {
            crate::reach::play_on(&mut range, &strategy(at, action));
        }
        range
    }

    /// How often each bucket takes `action` at a decision in the next deal: [`Self::action_strategy`] is the average of all deals.
    pub(super) fn strategy_now(&self, node: usize, action: usize) -> Vec<f64> {
        let d = self.nodes[node].decision().expect("not a decision");
        let mut row = vec![0.0; d.children.len()];
        (0..d.buckets()).map(|bucket| {
            d.current(bucket, &mut row);
            row[action]
        }).collect()
    }

    /// Prepares sampling below `node` (`mn.a(mm, mf, lW, BooleanSupplier,
    /// long[])` for a node that is not the root). HRC offers this for a
    /// decision of a whole-hand calculation whose parent is a preflop
    /// decision; so does this.
    pub fn branch(&self, node: usize) -> Result<Branch, Error> {
        let branch = self.branch_ranges(node)?;
        Ok(self.ready(branch)?)
    }

    /// The branch with its dealing settled; refused where no deal is possible.
    pub(super) fn ready(&self, mut branch: Branch) -> Result<Branch, Error> {
        if branch.per_player() && self.nodes[branch.node].decision().unwrap().street > 0 {
            // `mn.a(int, mc, md)`: "Sampling mode not yet implemented for postflop".
            return Err(err!("HRC cannot sample below a node after the flop unless every player acting there has all hands"));
        }
        branch.check_fits(&branch.skipped(), 0, &self.seats())?;
        Ok(branch)
    }

    /// The seats' names, for the words of a refusal.
    pub(super) fn seats(&self) -> Vec<String> {
        crate::named::seats_of(&self.setup)
    }

    /// The ranges by hand class with which the players reach `node`, and
    /// samplers for them (`McRunner.m1950_a`): what [`Self::branch`] samples
    /// with, and what hands played out from a node are dealt from.
    pub(super) fn branch_ranges(&self, node: usize) -> Result<Branch, Error> {
        self.can_branch(node, &self.line_to(node))?;
        self.class_branch(node)
    }

    /// Whether deals can be aimed at `node`, at the end of `line`, whatever the ranges.
    pub(super) fn can_branch(&self, node: usize, line: &[(usize, usize)]) -> Result<(), Error> {
        if self.dealer.is_some() {
            return Err(err!("sampling below a node is for calculations of a whole hand (HRC has it for those only)"));
        }
        self.find_decision(node)?;
        let Some(&(parent, _)) = line.last() else {
            return Err(err!("the root needs no branch: sample the whole tree"));
        };
        if self.nodes[parent].decision().unwrap().street > 0 {
            return Err(err!("sampling below a node is not available after the flop; choose an earlier action of the line"));
        }
        Ok(())
    }

    /// The same for any decision reached by preflop decisions only, the
    /// root included (`RangeSampler.m1789_a` on `TreeNode.m1709_f`).
    pub(super) fn class_branch(&self, node: usize) -> Result<Branch, Error> {
        let line = self.line_to(node);
        self.branch_with(node, (0..self.setup.players()).map(|p| self.reach_along(&line, p)).collect())
    }

    pub(super) fn branch_with(&self, node: usize, ranges: Vec<Vec<f64>>) -> Result<Branch, Error> {
        let mut actors = Vec::new();
        let mut stack = vec![node];
        while let Some(index) = stack.pop() {
            if let Some(d) = self.nodes[index].decision() {
                if !actors.contains(&d.actor) {
                    actors.push(d.actor);
                }
                stack.extend(d.children.iter().rev());
            }
        }
        Ok(Branch::new(node, actors, ranges, &self.seats())?)
    }

    /// One attempt to deal the hands of the players with a range (`lw.a(int[], long, int)`, whose number is the one left
    /// out): the cards gone after it.
    #[inline(always)]
    fn try_branch_hands(branch: &Branch, dealing: &Dealing, rng: &mut Rng, hands: &mut [usize]) -> Option<CardSet> {
        let cards = &combos().cards;
        let mut used = match &dealing.ahead {
            Some(ahead) => ahead.attempt(rng, hands, dealing.dead)?,
            None => dealing.dead,
        };
        for &player in &dealing.drawn {
            let combo = branch.samplers[player].as_ref().expect("a player with a range").sample(rng);
            if cards[combo] & used != 0 {
                return None;
            }
            hands[player] = combo;
            used |= cards[combo];
        }
        Some(used)
    }

    /// Hole cards for everyone as `dealing` (one of the branch's) says: from the ranges, and any two cards for the
    /// others (`lw.a(int[], long, int, BooleanSupplier)`).
    ///
    /// Everything that deals below a decision before the flop deals here (`solve_branch`, `line_stats`,
    /// `hand_histories`), after [`Branch::check_fits`]. The search ends when the branch's [`Stop`] says so.
    pub(super) fn deal_branch_hands(branch: &Branch, dealing: &Dealing, rng: &mut Rng, hands: &mut [usize]) -> Result<CardSet, NoDeal> {
        let cards = &combos().cards;
        let mut tries = 0u64;
        let mut used = loop {
            if let Some(used) = Self::try_branch_hands(branch, dealing, rng, hands) {
                break used;
            }
            tries += 1;
            if tries % 256 == 0 {
                if branch.stop.as_ref().is_some_and(|stop| stop()) {
                    return Err(NoDeal::Stopped);
                }
                if tries >= MAX_TRIES {
                    return Err(NoDeal::NeverFits);
                }
            }
        };
        for &player in &dealing.any {
            hands[player] = loop {
                let c = rng.below(NUM_COMBOS as u32) as usize;
                if cards[c] & used == 0 {
                    break c;
                }
            };
            used |= cards[hands[player]];
        }
        Ok(used)
    }

    fn branch_deal(worker: &Worker, boards: [CardSet; 4]) -> Deal {
        let class = &combos().class;
        let classes = worker.hands.iter().map(|&h| class[h] as usize).collect();
        Deal { buckets: [Some(classes), None, None, None], hands: worker.hands.clone(), boards, strength: Vec::new(), runouts: None }
    }

    /// One iteration of `mn`'s loop in mode 1 or 2.
    fn iterate_branch(&self, branch: &Branch, worker: &mut Worker) -> Result<(), NoDeal> {
        if !branch.per_player() {
            let used = Self::deal_branch_hands(branch, &branch.dealings[0], &mut worker.rng, &mut worker.hands)?;
            let boards = deal_board(&mut worker.rng, used);
            let mut deal = Self::branch_deal(worker, boards);
            self.walk_all(worker, &mut deal, branch.node, 0);
            return Ok(());
        }
        let class = &combos().class;
        for (&player, dealing) in branch.actors.iter().zip(&branch.dealings) {
            let used = Self::deal_branch_hands(branch, dealing, &mut worker.rng, &mut worker.hands)?;
            let boards = deal_board(&mut worker.rng, used);
            let mut deal = Self::branch_deal(worker, boards);
            worker.weight = branch.counts.get(player).copied().unwrap_or(1.0);
            let reach = branch.ranges[player][class[worker.hands[player]] as usize];
            self.walk_line(worker, &mut deal, branch.node, player, reach, 0);
        }
        Ok(())
    }

    /// `iterations` deals below the node of `branch` with one worker: how many were dealt, fewer than asked when the
    /// branch's [`Stop`] said so.
    fn iterate_branch_times(&self, branch: &Branch, worker: &mut Worker, iterations: u64) -> Result<u64, Error> {
        for done in 0..iterations {
            match self.iterate_branch(branch, worker) {
                Ok(()) => {}
                Err(NoDeal::Stopped) => return Ok(done),
                Err(never @ NoDeal::NeverFits) => return Err(never.into()),
            }
        }
        Ok(iterations)
    }

    /// The per-player walk below a node: as [`Self::walk_all`] does for every
    /// player, `player`'s decisions on the sampled line are always valued and updated, the
    /// other actions of each by [`Self::walk_one`] (pruned sampling applies there, as in a walk
    /// over the whole tree). So the node, and every decision of `player` on the line, is
    /// updated once per deal that reaches it. Returns `player`'s value of the line.
    fn walk_line(&self, worker: &mut Worker, deal: &mut Deal, index: usize, player: usize, reach: f64, at: usize) -> f64 {
        let d = match &self.nodes[index].kind {
            NodeKind::End(end) => {
                let outcome = deal.outcome(end);
                return self.equity_at((index, outcome), player, deal);
            }
            NodeKind::Decision(d) => d,
        };
        let n = d.children.len();
        let below = at + 2 * n;
        let bucket = deal.bucket(&*self.abstraction, d.street, d.actor);
        let sampled = self.prepare(worker, d, bucket, at);
        if d.actor != player {
            return self.walk_line(worker, deal, d.children[sampled], player, reach, below);
        }
        for a in 0..n {
            worker.buffer[at + n + a] = if a == sampled {
                self.walk_line(worker, deal, d.children[a], player, reach, below)
            } else {
                self.walk_one(worker, deal, d.children[a], player, 0, 0.0, below)
            };
        }
        d.store.update(&mut worker.rng, &worker.buffer, at, bucket, worker.weight, reach, worker.shared);
        worker.buffer[at + n + sampled]
    }

    /// Samples `iterations` deals below the node of `branch` on the calling
    /// thread; with the same generator state as HRC's loop, the same deals.
    /// The sampled EVs of the hand are not touched: HRC keeps those of the
    /// last run over the whole tree. Returns the number of deals: fewer than
    /// `iterations` when it was stopped ([`Branch::stop_when`]).
    pub fn run_branch(&mut self, branch: &Branch, iterations: u64) -> Result<u64, Error> {
        let mut worker = Worker::new(self.rng.clone(), false, self.setup.players());
        let done = self.iterate_branch_times(branch, &mut worker, iterations);
        self.rng = worker.rng;
        done
    }

    /// The seed [`Self::branch_generators`] starts from at `node`: `seed` itself where nothing was learnt, else mixed with the
    /// node's updates, apart from the counts of the runs over the whole tree ([`Self::run_seed`]).
    pub fn branch_seed(&self, node: usize, seed: u64) -> u64 {
        match self.nodes[node].decision().map_or(0, |d| d.store.visits.load(std::sync::atomic::Ordering::Relaxed)) {
            0 => seed,
            visits => Self::seed_after(seed, visits, SeedOf::Branch),
        }
    }

    /// The generators of a sampling below `branch` on `threads` threads ([`Self::run_branch_on`]). A later sampling of the same node
    /// with the same seed draws new numbers ([`Self::branch_seed`]).
    pub fn branch_generators(&self, branch: &Branch, threads: usize, seed: u64) -> Vec<Rng> {
        let seed = self.branch_seed(branch.node, seed);
        (0..threads.max(1) as u64).map(|t| Rng::for_worker(seed, t)).collect()
    }

    /// As [`Self::run_branch`], on a thread for each of the `generators`, sharing the regrets; the next part of the same sampling goes on with them.
    pub fn run_branch_on(&mut self, branch: &Branch, iterations: u64, generators: &mut [Rng]) -> Result<u64, theta_runtime::error::Error> {
        let (players, threads) = (self.setup.players(), generators.len() as u64);
        let this = &*self;
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..threads)
                .zip(generators)
                .map(|(t, rng)| scope.spawn(move || {
                    let share = iterations / threads + u64::from(t < iterations % threads);
                    let mut worker = Worker::new(rng.clone(), true, players);
                    let done = this.iterate_branch_times(branch, &mut worker, share);
                    *rng = worker.rng;
                    Ok(done?)
                }))
                .collect();
            workers.into_iter().map(|w| w.join().expect("a sampling thread panicked")).sum()
        })
    }

    /// The decision `node`, or why it is none.
    pub(crate) fn find_decision(&self, node: usize) -> Result<&Decision, NodeError> {
        self.nodes.get(node).and_then(Node::decision).ok_or(NodeError::NotADecision(node))
    }

    /// The betting position at a decision, on the decision's street.
    fn position_at<'a>(&self, setup: &'a crate::betting::HandSetup, node: usize) -> Result<Position<'a>, Error> {
        let d = self.find_decision(node)?;
        let mut pos = Position::new(setup);
        for &action in &self.nodes[node].path {
            pos = pos.replay(action)?;
        }
        while (pos.state.street as usize) < d.street {
            pos = pos.next_street();
        }
        Ok(pos)
    }

    /// HRC's "Add or Replace Action" (`js`, `jt`): gives the decision
    /// `node` the action `kind` (for a raise: to `amount` in total, moved
    /// into the legal range) with a tree below it built by the given rules.
    /// An existing action that is the same is replaced with everything
    /// below it; otherwise the new one is inserted where it belongs in the
    /// order fold, check, call, raises by size.
    ///
    /// Only the new or rebuilt action starts from zero (its
    /// regrets and strategy sums, of the node and of every bucket); the
    /// other actions keep theirs, the update counter and the bucket weights
    /// are kept, and every action that is still there keeps its lock, the
    /// rebuilt one included (a lock says how often the decision takes the
    /// action, which has not changed). Of a decision with a frequency lock
    /// the lock is removed, the action added, and
    /// the lock set again with the target and edge of every action still
    /// there, none for an inserted one: what HRC's own commands (remove the
    /// frequency lock, add the action, set it again) give. The new nodes are empty
    /// and the rest of the tree keeps what it has learned. Returns the
    /// index of the new action's node; indices of other nodes may have
    /// changed.
    #[allow(clippy::too_many_arguments)]
    pub fn replace_branch(
        &mut self,
        node: usize,
        kind: ActionKind,
        amount: i64,
        max_active: usize,
        rules: &TreeRules,
        postflop: &PostflopRules,
        check: CheckRules,
    ) -> Result<usize, Error> {
        let setup = self.setup.clone();
        let pos = self.position_at(&setup, node)?;
        let d = self.nodes[node].decision().unwrap();
        // A frequency lock is set again afterwards (see below).
        let targets = d.targets();
        let next = match kind {
            ActionKind::Fold if !pos.can_check() => pos.fold(),
            ActionKind::Call if !pos.can_check() => pos.call(),
            ActionKind::Check if pos.can_check() => pos.check(),
            ActionKind::Raise if pos.can_raise() && amount > 0 => pos.raise_to(pos.clamp_raise(amount)),
            _ => {
                let what = match kind {
                    ActionKind::Fold => "fold",
                    ActionKind::Check => "check",
                    ActionKind::Call => "call",
                    ActionKind::Raise => "raise",
                };
                return Err(err!("the player cannot {what} after {}", self.nodes[node].path_string()));
            }
        };
        let action = *next.actions.last().unwrap();
        // `jt.run`: a whole hand keeps its kinds of store, a postflop
        // calculation those of its abstraction.
        let root_street = self.nodes[0].decision().map_or(0, |d| d.street);
        let stores = if root_street == 0 {
            WHOLE_HAND
        } else {
            let of = |street: usize| {
                if self.abstraction.count(street) > 0 {
                    StoreKind::NodeAndBucketSums
                } else {
                    StoreKind::Full
                }
            };
            [StoreKind::BucketSums, of(1), of(2), of(3)]
        };
        let mut sub = Vec::new();
        {
            let tree = Tree {
                setup: &setup,
                valuation: &self.valuation,
                max_active,
                rules,
                postflop,
                check,
                abstraction: &*self.abstraction,
                stores,
                queue: EndQueue::wanted(&self.valuation).then(Default::default),
            };
            build(&mut sub, settle(next, postflop), self.nodes[node].path.len(), true, &tree)?;
            if let Some(queue) = tree.queue {
                queue.into_inner().fill(&mut sub, &setup, &self.valuation)?;
            }
        }
        if sub[0].decision().is_none() {
            // "Tree creation failed: No unforced actions"
            return Err(err!("{action} ends the hand: there is nothing to build below it (HRC refuses such a branch)"));
        }

        // Where the action goes among the decision's children (`jt.run`).
        let rank = |k: ActionKind| match k {
            ActionKind::Fold => 0,
            ActionKind::Check => 1,
            ActionKind::Call => 2,
            ActionKind::Raise => 3,
        };
        let mut plan: Vec<Option<usize>> = d.children.iter().map(|&c| Some(c)).collect();
        // For each new action, the old action it was (`None` for an inserted one).
        let mut origin: Vec<Option<usize>> = (0..d.children.len()).map(Some).collect();
        let there = d.children.iter().position(|&child| self.nodes[child].edge[0].is(&action));
        if let Some(i) = there {
            plan[i] = None;
        }
        let mut placed = there.is_some();
        for (i, &child) in d.children.iter().enumerate().filter(|_| there.is_none()) {
            let first = self.nodes[child].edge[0];
            if rank(first.kind) >= rank(action.kind) && (first.kind != action.kind || first.amount >= action.amount) {
                plan.insert(i, None);
                origin.insert(i, None);
                placed = true;
                break;
            }
        }
        if !placed {
            plan.push(None);
            origin.push(None);
        }

        if targets.is_some() {
            // Removed first, as HRC's command would: the node gets back the store it had before.
            let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
            d.drop_targets();
        }
        let d = self.nodes[node].decision().unwrap();
        let (buckets, store_kind, actions) = (d.buckets(), d.store.kind, plan.len());
        let mut old: Vec<Option<Node>> = std::mem::take(&mut self.nodes).into_iter().map(Some).collect();
        let mut out = Vec::with_capacity(old.len() + sub.len());
        let mut sub = Some(sub);
        let mut added = 0;
        emit(&mut old, &mut out, 0, node, &plan, &mut sub, &mut added);
        self.nodes = out;
        let children = self.nodes[node].decision().unwrap().children.clone();
        let NodeKind::Decision(d) = &mut self.nodes[node].kind else { unreachable!() };
        let old_store = std::mem::replace(&mut d.store, Store::new(buckets, actions, store_kind));
        let old_locks = std::mem::replace(&mut d.locks, vec![None; actions]);
        // Only the action whose tree was rebuilt (or that was added)
        // starts again; the others keep what they learned and their locks.
        let fresh: Vec<Option<usize>> = plan.iter().zip(&origin).map(|(kept, &was)| kept.and(was)).collect();
        carry_over(&old_store, &d.store, &fresh);
        for (lock, was) in d.locks.iter_mut().zip(&origin) {
            *lock = was.and_then(|o| old_locks[o].clone());
        }
        if let Some(targets) = &targets {
            // The frequency lock is set again, as by HRC's command: every action that is still
            // there keeps its target and edge (the rebuilt one too: how often the decision takes
            // it has not changed), the inserted one has neither.
            let wanted: Vec<Option<f64>> = origin.iter().map(|was| was.and_then(|o| targets[o].0)).collect();
            let edge: Vec<f64> = origin.iter().map(|was| was.map_or(0.0, |o| targets[o].1)).collect();
            d.set_targets(&wanted, &edge)?;
        }
        link(&mut self.nodes, node, children);
        Ok(added)
    }

    /// Every player's range at the decision `node` on `boards` ([`Self::reach_combos`]), to deal hands from. A player who never gets there cannot be
    /// dealt a hand: that is the error `never_here(seat)`.
    pub(super) fn ranges_to_deal(&self, node: usize, boards: &[CardSet], buckets: &mut super::BucketsOf, never_here: impl Fn(usize) -> Error) -> Result<Vec<Option<Vec<f64>>>, Error> {
        let of = |player| {
            let range = self.reach_combos(node, player, boards, buckets)?;
            if range.iter().all(|&w| w == 0.0) { Err(never_here(player)) } else { Ok(Some(range)) }
        };
        (0..self.setup.players()).map(of).collect()
    }

    /// The weight of each of the 1326 combos in `player`'s range at the
    /// decision `node` when the board is `boards` (`lq.a(DecisionNode, oj,
    /// long[], int)`): the range at the parent times the strategy of the
    /// action taken there if it was the player's, without the hands that
    /// share a card with the board.
    ///
    /// `boards` are the cumulative boards `[0, flop, turn, river]` as far
    /// as known; `buckets(street, player)` gives the bucket of every combo
    /// on that street's board (-1 for none), as the calculation's
    /// abstraction has it. For a node of a whole hand the range at the root
    /// is every hand; for a postflop calculation it is the calculation's
    /// range.
    ///
    /// Every card of the board at the node's street is removed
    /// ([`remove_known_board`]).
    pub fn reach_combos(
        &self,
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut super::BucketsOf,
    ) -> Result<Vec<f64>, Error> {
        let line = self.line_to(node);
        let range = self.reach_combos_on(&line, node, player, boards, buckets)?;
        let street = self.find_decision(node)?.street;
        Ok(remove_known_board(range, street, boards))
    }

    fn reach_combos_on(
        &self,
        line: &[(usize, usize)],
        node: usize,
        player: usize,
        boards: &[CardSet],
        buckets: &mut super::BucketsOf,
    ) -> Result<Vec<f64>, Error> {
        let table = combos();
        let board = |street: usize| boards.get(street).copied().ok_or(BucketError::NoCards(street));
        let street = self.find_decision(node)?.street;
        let expand = |classes: &[f64], dead: CardSet| -> Vec<f64> {
            (0..NUM_COMBOS).map(|c| if table.cards[c] & dead == 0 { classes[table.class[c] as usize] } else { 0.0 }).collect()
        };
        let Some((&(parent, action), above)) = line.split_last() else {
            // The root: all hands, or the ranges the calculation was given.
            return match &self.dealer {
                None if street == 0 => Ok(expand(&vec![1.0; NUM_CLASSES], board(1)?)),
                None => Err(err!("a calculation that starts after the flop has no ranges")),
                Some(dealer) => {
                    let range = dealer.subtree.ranges[player].clone().unwrap_or_else(|| vec![1.0; NUM_COMBOS]);
                    Ok(super::mask_range(&range, board(street)?))
                }
            };
        };
        let p = self.nodes[parent].decision().unwrap();
        if p.street == 0 {
            // Up to here the ranges are by hand class.
            return Ok(expand(&self.reach_classes(node, player), board(1)?));
        }
        let mut range = self.reach_combos_on(above, parent, player, boards, buckets)?;
        if p.actor != player {
            return Ok(super::mask_range(&range, board(street)?));
        }
        let bucket = buckets(p.street, player)?;
        let strategy = self.action_strategy(parent, action);
        let dead = board(p.street)?;
        for (c, r) in range.iter_mut().enumerate() {
            if table.cards[c] & dead == 0 && bucket[c] >= 0 {
                *r *= strategy[bucket[c] as usize];
            } else {
                *r = 0.0;
            }
        }
        Ok(range)
    }
}

/// Copies the tree below old node `index` to `out` in pre-order. The
/// children of `target` are those of `plan`, where `None` stands for the
/// new subtree `sub` (indices relative to its first node); the index its
/// root gets is written to `added`.
fn emit(
    old: &mut [Option<Node>],
    out: &mut Vec<Node>,
    index: usize,
    target: usize,
    plan: &[Option<usize>],
    sub: &mut Option<Vec<Node>>,
    added: &mut usize,
) -> usize {
    let node = old[index].take().expect("a node is reached twice");
    let kids: Vec<Option<usize>> = match (&node.kind, index == target) {
        (NodeKind::End(_), _) => Vec::new(),
        (_, true) => plan.to_vec(),
        (NodeKind::Decision(d), false) => d.children.iter().map(|&c| Some(c)).collect(),
    };
    let at = out.len();
    out.push(node);
    let mut children = Vec::with_capacity(kids.len());
    for kid in kids {
        match kid {
            Some(child) => children.push(emit(old, out, child, target, plan, sub, added)),
            None => {
                let base = out.len();
                for mut node in sub.take().expect("one new subtree") {
                    if let NodeKind::Decision(d) = &mut node.kind {
                        d.children.iter_mut().for_each(|c| *c += base);
                    }
                    out.push(node);
                }
                *added = base;
                children.push(base);
            }
        }
    }
    if let NodeKind::Decision(d) = &mut out[at].kind {
        d.children = children;
    }
    at
}

impl McSolver {
    /// Number of buckets all players share on a street; 0 where each player
    /// has a numbering of its own (`oj.a(int)` being negative in HRC).
    pub fn shared_buckets(&self, street: usize) -> usize {
        if street == 0 {
            NUM_CLASSES
        } else {
            self.abstraction.count(street)
        }
    }
}

/// The strategy of a bucket from the values and locked actions of a saved
/// node, as HRC's viewer shows it (`qf.b(int)` builds a node from the record
/// and asks it): [`super::average_of`], with the locked actions at their
/// frequencies and the others sharing the rest. `None` for a layout this
/// port does not know.
pub fn saved_strategy(kind: u32, actions: usize, values: &[f64], locked: &[(usize, Vec<f64>)], bucket: usize) -> Option<Vec<f64>> {
    if locked.is_empty() {
        return super::average_of(kind, actions, values, bucket);
    }
    let kind = StoreKind::from_code(kind)?;
    let regrets = kind.prefix(actions) + kind.header(actions) + kind.row(actions) * bucket;
    let base = if kind.bucket_sums() { regrets + actions + usize::from(kind.weight()) } else { regrets };
    let learnt = values.get(base..base + actions)?;
    let mut fixed = vec![super::NOT_SOLVED; actions];
    for (action, frequencies) in locked {
        *fixed.get_mut(*action)? = *frequencies.get(bucket)?;
    }
    let (flags, fixed, total) = super::locked_in(fixed);
    if !flags.contains(&true) {
        return super::average_of(kind.code(), actions, values, bucket);
    }
    Some(super::locked_strategy(learnt, &flags, &fixed, total, false))
}

/// Where the update counter is among the saved values of a node.
pub fn saved_prefix(kind: u32, actions: usize) -> usize {
    StoreKind::from_code(kind).map_or(0, |kind| kind.prefix(actions))
}

#[cfg(test)]
mod seed_tests {
    use crate::betting::{ActionKind, HandSetup};
    use crate::mc::{ClassBuckets, McSolver, Rng, Sampling};
    use crate::nash::EquityModel;
    use crate::tree::{BasicPostflop, CheckRules, PostflopRules, SimpleRules, Sizings, TreeRules};

    /// A tree from a file of before 2027-01-01 (or HRC's) names an all-in by the whole stack, 11bb, where a new one names what can be called, 9bb:
    /// replacing it by any of its names leaves one all-in there, with the locks of the decision.
    #[test]
    fn an_all_in_by_another_name_is_replaced() {
        let setup = HandSetup::new(vec![70_000, 110_000, 90_000, 80_000], 10_000, 5_000, 0);
        let (rules, postflop, check) = (TreeRules::PushFold, PostflopRules::Basic(BasicPostflop::default()), CheckRules::default());
        for to in [90_000, 100_000, 110_000, 150_000] {
            let (model, seed) = (EquityModel::ChipEv { rake: None }, Rng::new([3, 1, 4, 1]));
            let mut mc = McSolver::with_postflop(setup.clone(), model, 4, &rules, &postflop, check, Box::new(ClassBuckets), Sampling::Explore, seed).unwrap();
            let jam = |mc: &McSolver| (0..mc.nodes.len()).find(|&i| mc.nodes[i].decision().is_some() && mc.nodes[i].path_string() == "[R700]").unwrap();
            let node = jam(&mc);
            for a in mc.nodes.iter_mut().flat_map(|n| n.path.iter_mut().chain(&mut n.edge)).filter(|a| a.player == 1 && a.amount == 90_000) {
                a.amount = 110_000;
            }
            let crate::mc::NodeKind::Decision(d) = &mut mc.nodes[node].kind else { unreachable!() };
            d.lock(1, &[0.25; crate::hands::NUM_CLASSES]).unwrap();
            mc.replace_branch(node, ActionKind::Raise, to, 4, &rules, &postflop, check).unwrap();
            let d = mc.nodes[jam(&mc)].decision().unwrap();
            let named: Vec<String> = d.children.iter().map(|&c| mc.nodes[c].edge[0].to_string()).collect();
            assert_eq!(named, ["F", "R900"], "R{to}");
            assert!(d.locks[1].is_some() && d.locks[0].is_none());
        }
    }

    /// The buckets (hand classes) of the node whose regrets or sums `f` changes: the hands dealt to its player.
    fn touched(mc: &mut McSolver, node: usize, f: impl FnOnce(&mut McSolver)) -> Vec<usize> {
        let bits = |mc: &McSolver| mc.nodes[node].decision().unwrap().store.data.iter().map(|c| c.get().to_bits()).collect::<Vec<_>>();
        let before = bits(mc);
        f(mc);
        let after = bits(mc);
        let store = &mc.nodes[node].decision().unwrap().store;
        let (header, row) = (store.kind.header(store.actions), store.kind.row(store.actions));
        let mut buckets: Vec<usize> = (header..before.len()).filter(|&i| before[i] != after[i]).map(|i| (i - header) / row).collect();
        buckets.dedup();
        buckets
    }

    /// Two runs below a node with the same seed deal different hands: the second starts from the node's update count.
    /// Each sampling of a node with the same seed deals new hands.
    #[test]
    fn branch_runs_with_one_seed_deal_new_hands() {
        let setup = HandSetup::new(vec![200_000, 200_000], 10_000, 5_000, 0);
        let sizes = vec![Some(Sizings::parse("2.5bb").unwrap()), None, None, None];
        let rules = TreeRules::Simple(SimpleRules { sizes, sb_complete: true, flats: vec![1, 1, 0, 0, 0], ..SimpleRules::default() });
        let mut mc = McSolver::with_postflop(
            setup,
            EquityModel::ChipEv { rake: None },
            2,
            &rules,
            &PostflopRules::Basic(BasicPostflop::default()),
            CheckRules::default(),
            Box::new(ClassBuckets),
            Sampling::Explore,
            Rng::new([3, 1, 4, 1]),
        )
        .unwrap();
        mc.run(2_000);
        let node = (0..mc.nodes.len())
            .find(|&i| {
                let path = &mc.nodes[i].path;
                mc.nodes[i].decision().is_some() && path.len() == 1 && path[0].kind == ActionKind::Raise
            })
            .expect("the big blind facing a raise");
        let branch = mc.branch(node).unwrap();
        let runs: Vec<Vec<usize>> = (0..6).map(|_| touched(&mut mc, node, |mc| {
            let mut generators = mc.branch_generators(&branch, 1, 77);
            mc.run_branch_on(&branch, 1, &mut generators).map(drop).unwrap()
        })).collect();
        assert!(runs.iter().all(|r| !r.is_empty()), "every deal updates the node: {runs:?}");
        assert!(runs.windows(2).any(|w| w[0] != w[1]), "six one-deal runs with seed 77 dealt the same hands: {runs:?}");
    }
}
