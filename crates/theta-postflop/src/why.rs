//! Why a hand bets: what one action gains over another (a bet over a check, a raise over a
//! call, a call over a fold, one bet size over another) at a decision, split by what the
//! opponent holds and how he answers.
//!
//! The idea is GTOpen's WHY view (github.com/MatthewPDingle/GTOpen, Apache-2.0,
//! `crates/solver/src/reasons.rs`), reimplemented on theta's walks. With both strategies fixed,
//! a hand's counterfactual value is linear in the opponent's reach. So the opponent's range is
//! cut into pieces and the values are walked per piece: the pieces add back up to the EV
//! difference of the two actions exactly, later streets included; nothing is estimated. The
//! pieces are walked 16 at a time (`fast::why_walk`, GTOpen PR #229's idea of walking many at
//! once), with the same numbers as one walk per piece (`why_by_pieces`, the reference).
//!
//! **The play after each action** is the average strategy where that is worth as much to the hand as
//! the best it can do (`PLAYS_WELL`), else the best reply to the other's whole range, held fixed
//! against each piece so that the pieces still add up (the best reply is GTOpen's way; here the walk
//! carries the whole range as one more column and plays what is best against it, `fast::why_walk`).
//! The average strategy after an action that a hand never takes was never trained: tens that never bet
//! a turn "lost" 3.1 by the bet and lose 1.1.
//! Where the range takes one of the two actions under `PLAYED` of the time, nobody's play after it was
//! trained: there the average stands, and hand by hand the numbers are not solved play
//! (`base_solved` / `target_solved` say so). With the separable and the exact bunching weights the
//! average stands everywhere (`best_later`).
//!
//! A piece is one opponent combo, or on a suit-isomorphic tree (`BuildOptions::isomorphic`, or
//! the fast isomorphism) its orbit under the suit swaps the node keeps (`tree::live_pairs`: a turn
//! card breaks every swap of its suit), so that the reach stays symmetric where the walks mirror
//! runouts.
//!
//! For every (hand, piece, reply) the gain over the base action falls in one of nine parts by
//! the reply, the sign of the gain and who is ahead on raw all-in equity against the piece:
//!
//! | reply | gains                        | costs                           |
//! |-------|------------------------------|---------------------------------|
//! | fold  | ahead: denial, behind: bluff | lost (it pays more after a check) |
//! | call  | ahead: value, behind: draw   | behind: pays, ahead: bloat      |
//! | raise | ahead: value, behind: draw (river: draw and bluff, below) | raised |
//!
//! **Level** (GTOpen 1.56.1, 44a8976bd, re-implemented): a piece the hand splits the pot with on
//! most runouts, neither side a favourite ([`is_level`]: AK against AK, or two hands that both
//! play the board), is neither ahead nor behind. Raw equity would put it behind at exactly a half
//! (or ahead on a backdoor flush draw), and AK would "fold out better ace high". A level piece
//! counts under its own group in `who`, [`SAME_HAND`], whatever the caller's label says, and its
//! gains and costs go: folds that gain, denial (it takes the share of the pot it would split);
//! calls and raises that gain, the ninth part `split`; calls that cost, bloat (nothing better
//! called: the bigger pot costs later); folds that cost, lost; raises that cost, raised.
//!
//! **River raises by a better hand** (GTOpen 1.56.2, 76927b3d3, re-implemented): a hand that bets
//! the river, is raised by a better hand and still gains over the base action gains in two ways.
//! What FOLDING to the raise gains over the base (the hand loses its bet, where after a check it
//! would have called a bigger one) is the cheaper price of a block: draw; nobody folded. Only what
//! it earns on top of folding to the raise (by raising back and folding the better hand out) can
//! be bluff ([`raised_behind`]). Before, all of it was bluff: top pair that bet and folded to a
//! straight's raise "folded out straights".
//!
//! **Any two actions** (GTOpen 1.52.0, e41e18efe, `reasons_plan`; re-implemented here): the action
//! explained (`target`) is the louder of the two, in the order fold, check or call, then bets and
//! raises by size ([`loudness`]); the other (`base`) can be any quieter one, so a call is explained
//! against the fold, a raise against the call, a big bet against a small one. A call ends the
//! betting, so the other player has no reply to it: it gets one stand-in reply that every hand of
//! his takes, counted as a call (`WhySplit::closes`), and its gain falls in the four call parts:
//! value (ahead: over half of the all-in equity), draw (behind, still gains), pays (behind, loses)
//! and bloat (ahead, still loses). A fold is always solved (nothing follows it).

use theta_runtime::error::Error;
use theta_runtime::err;
use rayon::prelude::*;

use super::fast::{self, why_walk::Whole};
use super::{permute_in, Game, Node};
use crate::cards::Card;
use crate::tree::Action;

/// The parts of a gain, in the order every `parts` array uses.
pub const PARTS: [&str; NP] = ["value", "denial", "bluff", "draw", "lost", "pays", "bloat", "raised", "split"];
const VALUE: usize = 0;
const DENIAL: usize = 1;
const BLUFF: usize = 2;
const DRAW: usize = 3;
const LOST: usize = 4;
const PAYS: usize = 5;
const BLOAT: usize = 6;
const RAISED: usize = 7;
const SPLIT: usize = 8;
/// The number of parts (`PARTS`).
pub const NP: usize = 9;

/// The group, in `WhySplit::who`, of the opponent's pieces LEVEL with the hand (module notes):
/// no kind of hand, so past every caller's own labels, which must stay below it.
pub const SAME_HAND: u16 = u16::MAX;

/// A piece is level with a hand when the two split the pot on more than half of the runouts and
/// the hand's raw equity is within this of a half (AK against AK with a backdoor flush draw is 2
/// to 4 points off; with a made flush draw it is a freeroll, 15 or more off, and not level).
pub const LEVEL_EDGE: f64 = 0.05;

/// Whether a hand is level with a piece: `win`, `tie` and `valid` are the runouts it wins, ties
/// and can be dealt against the piece, weighted by the piece's reach (`valid` above 0).
pub fn is_level(win: f64, tie: f64, valid: f64) -> bool {
    let equity = (win + 0.5 * tie) / valid;
    tie > 0.5 * valid && (equity - 0.5).abs() < LEVEL_EDGE
}

/// A gain `g` against a better hand that RAISES on the river, as (bluff, draw). `rest`: what the
/// hand earns against that hand on top of folding to the raise; only that can come from folding
/// the better hand out later. The rest of `g` is what folding to the raise gains over the base
/// action, the cheaper price of a block. Where one of the two is a loss the other takes the whole
/// (net) gain, so the two always add up to `g`.
pub fn raised_behind(g: f64, rest: f64) -> (f64, f64) {
    let bluff = rest.clamp(0.0, g.max(0.0));
    // Rounding of two walks that should give the same number.
    let bluff = if bluff < 1e-9 * g.abs().max(1.0) { 0.0 } else { bluff };
    (bluff, g - bluff)
}

/// The part of a gain (`gains`) or a cost against a piece, by the reply, who is ahead and whether
/// the two are level (the tables in the module notes). A river raise by a better hand that gains is
/// BLUFF here; `raised_behind` takes out of it what is no bluff.
fn part_of(reply: Reply, gains: bool, ahead: bool, level: bool, river: bool) -> usize {
    if level {
        return match (reply, gains) {
            (Reply::Fold, true) => DENIAL,
            (Reply::Fold, false) => LOST,
            (Reply::Call | Reply::Raise, true) => SPLIT,
            (Reply::Call, false) => BLOAT,
            (Reply::Raise, false) => RAISED,
        };
    }
    match (reply, gains, ahead) {
        (Reply::Fold, true, true) => DENIAL,
        (Reply::Fold, true, false) => BLUFF,
        (Reply::Fold, false, _) => LOST,
        (Reply::Call | Reply::Raise, true, true) => VALUE,
        (Reply::Call, true, false) => DRAW,
        (Reply::Raise, true, false) => {
            if river {
                BLUFF
            } else {
                DRAW
            }
        }
        (Reply::Call, false, true) => BLOAT,
        (Reply::Call, false, false) => PAYS,
        (Reply::Raise, false, _) => RAISED,
    }
}

/// What holds for a hand holds only if it does for all its suit twins.
fn all_or_none(twins: &crate::twins::Class, holds: &mut [bool]) {
    for group in &twins.groups {
        let all = group.iter().all(|&h| holds[h as usize]);
        group.iter().for_each(|&h| holds[h as usize] = all);
    }
}

/// Pieces per batched walk (`fast::why_walk`). Every walk works out the best reply to the whole range anew, so a wide batch shares it among many pieces:
/// by 16 it cost a flop decision 70 % more time, by 48 18 %, and by 63 no less.
const WHY_BATCH: usize = 48;

/// Share of the range that must take an action for the line after it to count as solved.
pub const PLAYED: f64 = 0.05;

/// Whether the play after an action is solved, by the share of the range that takes it.
pub fn is_learned(share: f64) -> bool {
    share >= PLAYED
}

#[derive(Clone, Copy, PartialEq)]
enum Reply {
    Fold,
    Call,
    Raise,
}

/// The split at one decision, per hand of the acting player in this game's hand order.
#[derive(Clone, Debug, Default)]
pub struct WhySplit {
    pub player: usize,
    pub base: usize,
    pub target: usize,
    pub river: bool,
    pub pieces: usize,
    /// The acting player's reach to the decision (own strategy only).
    pub reach: Vec<f64>,
    /// How often each hand takes the target and the base action.
    pub freq: Vec<f64>,
    pub base_freq: Vec<f64>,
    /// EV of the target minus EV of the base action (per unit of the opponent's compatible
    /// reach, as `node_hand_evs`); NaN where no opponent hand is compatible.
    pub gain: Vec<f64>,
    /// The gain in `PARTS`; adds up to `gain`.
    pub parts: Vec<[f64; NP]>,
    /// Per hand and part, the opponent groups (the caller's labels) it comes from; the pieces level
    /// with the hand (the same hand) are group [`SAME_HAND`].
    pub who: Vec<Vec<Vec<(u16, f64)>>>,
    pub base_share: f64,
    pub target_share: f64,
    /// The target is a call: no reply follows, one stand-in reply (a call) stands for it.
    pub closes: bool,
    /// The base action is a fold (always solved: nothing follows it).
    pub base_fold: bool,
    /// The player plays on after both actions as well as can be against the other's solved strategy ([`Later::Best`]).
    pub best_later: bool,
}

/// How the acting player plays on after the two actions.
#[derive(Clone, Copy, PartialEq)]
enum Later {
    /// The average strategy.
    Own,
    /// The average strategy where it is worth as much as the best reply to the other player's whole range, to `within` (a share of the pot); else that
    /// best reply, held fixed against each of his hands. After an action the range takes under [`PLAYED`] of the time the average strategy, for there
    /// the other player's answer is not solved and the best reply would live off it.
    Best { within: f64 },
}

/// A hand's own play after an action stands when it gives up no more than this share of the pot. (A best reply is one of several that are worth the same,
/// and each has other reasons: 44 on a board straight folds or calls a raise alike. The solve's mix is the better reason where it was trained.)
const PLAYS_WELL: f64 = 0.002;

impl WhySplit {
    pub fn base_solved(&self) -> bool {
        self.base_fold || is_learned(self.base_share)
    }
    pub fn target_solved(&self) -> bool {
        is_learned(self.target_share)
    }
}

/// How loud an action is: fold 0, check or call 1, a bet or raise 2 + its amount. `Game::why`
/// explains the louder of two actions against the quieter.
pub fn loudness(a: &Action) -> f64 {
    match a {
        Action::Fold => 0.0,
        Action::Check | Action::Call => 1.0,
        Action::Bet(x) => 2.0 + x,
    }
}

/// Each hand's strength on every runout of `board` (5 cards in all), `u32::MAX` for a hand
/// that meets the runout's cards.
fn strengths(hands: &[(Card, Card)], board: &[Card]) -> Vec<Vec<u32>> {
    let used = board.iter().fold(0u64, |m, &c| m | 1 << c);
    let free: Vec<Card> = (0..52u8).filter(|c| used & 1 << c == 0).collect();
    let mut runs: Vec<Vec<Card>> = Vec::new();
    match board.len() {
        5 => runs.push(board.to_vec()),
        4 => runs.extend(free.iter().map(|&c| [board, &[c]].concat())),
        _ => {
            for (i, &a) in free.iter().enumerate() {
                for &b in &free[i + 1..] {
                    runs.push([board, &[a, b]].concat());
                }
            }
        }
    }
    runs.par_iter()
        .map(|run| {
            let m = run.iter().fold(0u64, |m, &c| m | 1 << c);
            hands
                .iter()
                .map(|&(a, b)| {
                    if m & (1 << a | 1 << b) != 0 {
                        u32::MAX
                    } else {
                        let mut seven = run.clone();
                        seven.push(a);
                        seven.push(b);
                        crate::eval::eval(&seven)
                    }
                })
                .collect()
        })
        .collect()
}

impl Game {
    /// The split of the gain of action `target` over action `base` at the decision `path`, the
    /// target louder than the base ([`loudness`]; defaults: the first check or call; the bet or
    /// raise the range uses most; a call given alone is compared with the fold). `groups`
    /// labels every opponent hand (this game's order) for `who`.
    pub fn why(&self, path: &str, base: Option<usize>, target: Option<usize>, groups: &[u16]) -> Result<WhySplit, Error> {
        self.why_with(path, base, target, groups, true, Later::Best { within: PLAYS_WELL })
    }

    /// `why` with the play the player's own average strategy goes on with.
    #[doc(hidden)]
    pub fn why_of_own_play(&self, path: &str, base: Option<usize>, target: Option<usize>, groups: &[u16]) -> Result<WhySplit, Error> {
        self.why_with(path, base, target, groups, true, Later::Own)
    }

    /// `why_of_own_play` the way it was computed before the batched walk: one walk per piece and action.
    /// The same numbers (test `why_walk_matches_the_piece_walks`); kept as the reference for the
    /// test and `examples/why_bench.rs`.
    #[doc(hidden)]
    pub fn why_by_pieces(&self, path: &str, base: Option<usize>, target: Option<usize>, groups: &[u16]) -> Result<WhySplit, Error> {
        self.why_with(path, base, target, groups, false, Later::Own)
    }

    fn why_with(&self, path: &str, base: Option<usize>, target: Option<usize>, groups: &[u16], batched: bool, later: Later) -> Result<WhySplit, Error> {
        let v = self.walk_path(path)?;
        let Node::Action(a) = v.node else {
            return Err("nobody acts here".into());
        };
        let p = a.player;
        let o = 1 - p;
        let (np, no) = (self.t.hands[p].len(), self.t.hands[o].len());
        if groups.len() != no {
            return Err(err!("{} groups for {no} opponent hands", groups.len()));
        }
        let na = a.actions.len();
        let aggressive = |x: &Action| matches!(x, Action::Bet(_));
        let passive = |x: &Action| matches!(x, Action::Check | Action::Call);
        // Into the node's frame (below a card the isomorphic build left out, hands relabelled).
        let to_frame = |x: &[f32], who: usize| match &v.perm {
            Some(q) => permute_in(x, &q[who]),
            None => x.to_vec(),
        };
        let at = |who: usize, h: usize| v.perm.as_ref().map_or(h, |q| q[who][h] as usize);
        let reach_p = to_frame(&v.reach[p], p);
        let reach_o = to_frame(&v.reach[o], o);
        let mut sigma = vec![0f32; na * np];
        fast::average_of(a, np, &mut sigma);
        let loud = |k: usize| loudness(&a.actions[k]);
        if let Some(k) = base.into_iter().chain(target).find(|&k| k >= na) {
            return Err(err!("action {k}: the decision has {na}"));
        }
        let mass = |k: usize| (0..np).map(|h| reach_p[h] as f64 * sigma[k * np + h] as f64).sum::<f64>();
        // The defaults: the base, the first check or call quieter than the target (else the fold);
        // the target, the bet or raise the range uses most among those louder than the base.
        let base = match (base, target) {
            (Some(b), _) => b,
            // A check alone is the quietest action there is: nothing to explain it against.
            (None, Some(t)) if matches!(a.actions[t], Action::Check) => return Err("the action to explain must be a bet or a raise".into()),
            (None, Some(t)) => (0..na)
                .find(|&k| passive(&a.actions[k]) && loud(k) < loud(t))
                .or_else(|| (0..na).find(|&k| matches!(a.actions[k], Action::Fold)))
                .ok_or("the action to explain must be a bet or a raise, or a call")?,
            (None, None) => a.actions.iter().position(passive).ok_or("no check or call here to compare a bet with")?,
        };
        let target = match target {
            Some(t) => t,
            None => (0..na)
                .filter(|&k| aggressive(&a.actions[k]) && loud(k) > loud(base))
                .max_by(|&x, &y| mass(x).total_cmp(&mass(y)).then(y.cmp(&x)))
                .ok_or("no bet or raise at this decision")?,
        };
        if loud(target) <= loud(base) {
            return Err("the action to explain must be louder than the one it is compared with (fold, then check or call, then bets and raises by size)".into());
        }
        // The other player's replies to the target, or (a call: the betting ends) one stand-in
        // reply, a call that every hand of his takes.
        let reply_node = match &a.children[target] {
            Node::Action(t) if t.player == o => Some(&**t),
            _ if matches!(a.actions[target], Action::Call) => None,
            _ => return Err("the other player has no reply to this action".into()),
        };
        let closes = reply_node.is_none();
        let replies: Vec<Reply> = match reply_node {
            Some(t) => t
                .actions
                .iter()
                .map(|x| match x {
                    Action::Fold => Reply::Fold,
                    Action::Check | Action::Call => Reply::Call,
                    _ => Reply::Raise,
                })
                .collect(),
            None => vec![Reply::Call],
        };
        let nr = replies.len();
        let mut sigma_o = vec![1f32; nr * no];
        if let Some(t) = reply_node {
            fast::average_of(t, no, &mut sigma_o);
        }
        // The subtree after each reply (the target's own subtree for the stand-in reply).
        let after = |q: usize| match reply_node {
            Some(t) => &t.children[q],
            None => &a.children[target],
        };
        let river = v.board.len() == 5;
        // On the river, after a raise: the node where the acting player has folded to it
        // (`raised_behind` needs what folding brings).
        let folds: Vec<Option<&Node>> = (0..nr)
            .map(|q| match after(q) {
                Node::Action(r) if river && replies[q] == Reply::Raise && r.player == p => r.actions.iter().position(|x| matches!(x, Action::Fold)).map(|f| &r.children[f]),
                _ => None,
            })
            .collect();
        let total: f64 = (0..na).map(mass).sum();
        let share = |k: usize| if total > 0.0 { mass(k) / total } else { 0.0 };
        let tree_board: Vec<Card> = v.board.iter().map(|&c| v.map[c as usize]).collect();
        let pay = self.pay_at(&tree_board);
        // Pieces: opponent hands with reach, each with its suit twins when the walks mirror. Twins only under the swaps
        // this node keeps (`tree::live_pairs`): below a turn that broke one, the two hands are different hands (on
        // JsJd4c 3s, AsTs has a flush draw and AdTd nothing; results/why_hands_check_2026-12-23).
        let mut parent: Vec<usize> = (0..no).collect();
        fn root(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        if self.reduced || self.t.fast_iso {
            let sym = crate::tree::live_pairs(&tree_board[self.t.root_cards..], &self.t.sym);
            for (k, on) in sym.iter().enumerate() {
                if !on {
                    continue;
                }
                let q = self.t.suit_perm[o][k].as_ref().unwrap();
                for j in 0..no {
                    let (x, y) = (root(&mut parent, j), root(&mut parent, q[j] as usize));
                    if x != y {
                        parent[x.max(y)] = x.min(y);
                    }
                }
            }
        }
        let mut orbits: Vec<Vec<usize>> = Vec::new();
        let mut index = vec![usize::MAX; no];
        for j in 0..no {
            if reach_o[j] <= 0.0 {
                continue;
            }
            let r = root(&mut parent, j);
            if index[r] == usize::MAX {
                index[r] = orbits.len();
                orbits.push(Vec::new());
            }
            orbits[index[r]].push(j);
        }
        let hs = strengths(&self.t.hands[p], &tree_board);
        let os = strengths(&self.t.hands[o], &tree_board);
        // Raw equity of each hand against each piece, and whether the two are level (`is_level`).
        let eqs: Vec<Vec<(f32, bool)>> = orbits
            .par_iter()
            .map(|members| {
                (0..np)
                    .map(|h| {
                        let (mut win, mut tie, mut den) = (0f64, 0f64, 0f64);
                        for &j in members {
                            let r = reach_o[j];
                            for (hr, or) in hs.iter().zip(&os) {
                                let (x, y) = (hr[h], or[j]);
                                if x == u32::MAX || y == u32::MAX {
                                    continue;
                                }
                                let (a1, a2) = self.t.hands[p][h];
                                let (b1, b2) = self.t.hands[o][j];
                                if a1 == b1 || a1 == b2 || a2 == b1 || a2 == b2 {
                                    continue;
                                }
                                den += r as f64;
                                if x > y {
                                    win += r as f64;
                                } else if x == y {
                                    tie += r as f64;
                                }
                            }
                        }
                        if den > 0.0 {
                            (((win + 0.5 * tie) / den) as f32, is_level(win, tie, den))
                        } else {
                            (f32::NAN, false)
                        }
                    })
                    .collect()
            })
            .collect();
        // Each piece's values after the base action and after each reply to the target.
        struct Piece {
            base: Vec<f32>,
            replies: Vec<Vec<f32>>,
            /// After folding to a river raise, per reply (`folds`).
            folded: Vec<Option<Vec<f32>>>,
        }
        let batched = batched && self.t.bunching.as_deref().is_none_or(|b| b.method == crate::bunching::BunchingMethod::Marginal);
        let m = self.match_weights(p, &reach_o, &tree_board);
        // The other player's whole range after each of his replies to the target.
        let all_replies: Vec<Vec<f32>> = (0..nr).map(|q| (0..no).map(|j| reach_o[j] * sigma_o[q * no + j]).collect()).collect();
        // The hands whose own play after an action is as good as the best; none: all of them play it.
        let own_after = |k: usize| -> Option<Vec<bool>> {
            let within = match later {
                Later::Best { within } if batched && is_learned(share(k)) => within,
                _ => return None,
            };
            let worth = |avg: bool| {
                let mut out = vec![0f32; np];
                fast::br_walk(&self.t, &a.children[k], p, &reach_o, pay, self.measure(avg), &mut out);
                out
            };
            let (own, best) = (worth(true), worth(false));
            let pot = self.payoff.as_deref().map_or(self.cfg.pot, |t| t.swing(p).abs());
            let mut good: Vec<bool> = (0..np).map(|h| (best[h] - own[h]) as f64 <= within * pot * m[h]).collect();
            // Suit twins alike: the walks read one from the other.
            all_or_none(super::model_lock::twin_class(&self.t, p, &tree_board), &mut good);
            Some(good)
        };
        let (own_base, own_target) = (own_after(base), own_after(target));
        let pieces: Vec<Piece> = if batched {
            // Many pieces per walk (`fast::why_walk`); the same numbers as the piece walks.
            let hmask = fast::why_walk::masks(&self.t, p);
            orbits
                .par_chunks(WHY_BATCH)
                .flat_map_iter(|batch| {
                    let mut off = vec![0usize];
                    let mut members: Vec<u32> = Vec::new();
                    for m in batch {
                        members.extend(m.iter().map(|&j| j as u32));
                        off.push(members.len());
                    }
                    let cols = fast::why_walk::Cols::new(&self.t, p, members.clone(), &off, &hmask);
                    let k = batch.len();
                    let r: Vec<f32> = members.iter().map(|&j| reach_o[j as usize]).collect();
                    let walk = |node: &Node, r: &[f32], whole: Option<Whole>| {
                        let mut out = vec![0f32; (k + usize::from(whole.is_some())) * np];
                        fast::why_walk::walk(&self.t, node, p, &cols, r, whole, pay, &self.apart, &mut out);
                        out
                    };
                    let b = walk(&a.children[base], &r, own_base.as_deref().map(|own| Whole { reach: &reach_o, own }));
                    let (rows, folded): (Vec<Vec<f32>>, Vec<Option<Vec<f32>>>) = (0..nr)
                        .map(|q| {
                            let rk: Vec<f32> = members.iter().map(|&j| reach_o[j as usize] * sigma_o[q * no + j as usize]).collect();
                            (walk(after(q), &rk, own_target.as_deref().map(|own| Whole { reach: &all_replies[q], own })), folds[q].map(|node| walk(node, &rk, None)))
                        })
                        .unzip();
                    let col = |x: &[f32], c: usize| x[c * np..(c + 1) * np].to_vec();
                    (0..k)
                        .map(|c| Piece {
                            base: col(&b, c),
                            replies: rows.iter().map(|x| col(x, c)).collect(),
                            folded: folded.iter().map(|x| x.as_ref().map(|x| col(x, c))).collect(),
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        } else {
            orbits
                .par_iter()
                .map(|members| {
                    let mut r = vec![0f32; no];
                    for &j in members {
                        r[j] = reach_o[j];
                    }
                    let mut b = vec![0f32; np];
                    fast::br_walk(&self.t, &a.children[base], p, &r, pay, self.measure(true), &mut b);
                    let (replies, folded) = (0..nr)
                        .map(|k| {
                            let mut rk = vec![0f32; no];
                            for &j in members {
                                rk[j] = r[j] * sigma_o[k * no + j];
                            }
                            let walk = |node: &Node| {
                                let mut out = vec![0f32; np];
                                fast::br_walk(&self.t, node, p, &rk, pay, self.measure(true), &mut out);
                                out
                            };
                            (walk(after(k)), folds[k].map(walk))
                        })
                        .unzip();
                    Piece { base: b, replies, folded }
                })
                .collect()
        };
        let ng = groups.iter().copied().max().map_or(1, |g| g as usize + 1);
        if ng > SAME_HAND as usize {
            return Err(err!("opponent groups must be below {SAME_HAND}"));
        }
        // The caller's groups and, last, the pieces level with the hand (`SAME_HAND`).
        let same = ng;
        let ng = ng + 1;
        let mut parts = vec![[0f64; NP]; np];
        let mut who = vec![vec![vec![0f64; ng]; NP]; np];
        let (mut cfv_b, mut cfv_t) = (vec![0f64; np], vec![0f64; np]);
        for ((members, piece), eq) in orbits.iter().zip(&pieces).zip(&eqs) {
            // Labels are given in this game's order; the piece's members are frame hands.
            let j0 = members[0];
            let game_j = match &v.perm {
                Some(q) => q[o].iter().position(|&x| x as usize == j0).unwrap_or(j0),
                None => j0,
            };
            for h in 0..np {
                let (eq, level) = eq[h];
                if eq.is_nan() {
                    continue;
                }
                let ahead = eq > 0.5;
                // A level piece is no better or worse hand of its kind.
                let group = if level { same } else { groups[game_j] as usize };
                let base = piece.base[h] as f64;
                cfv_b[h] += base;
                for k in 0..nr {
                    let val = piece.replies[k][h] as f64;
                    cfv_t[h] += val;
                    let g = val - sigma_o[k * no + j0] as f64 * base;
                    if g == 0.0 {
                        continue;
                    }
                    let part = part_of(replies[k], g > 0.0, ahead, level, river);
                    let mut add = |part: usize, x: f64| {
                        if x != 0.0 {
                            parts[h][part] += x;
                            who[h][part][group] += x;
                        }
                    };
                    match &piece.folded[k] {
                        // Raised on the river by a better hand, and still gains: only what it earns
                        // on top of folding to the raise is bluff.
                        Some(giving_up) if part == BLUFF && replies[k] == Reply::Raise => {
                            let (bluff, draw) = raised_behind(g, val - giving_up[h] as f64);
                            add(BLUFF, bluff);
                            add(DRAW, draw);
                        }
                        _ => add(part, g),
                    }
                }
            }
        }
        let mut view = WhySplit {
            player: p,
            base,
            target,
            river,
            pieces: orbits.len(),
            base_share: share(base),
            target_share: share(target),
            closes,
            base_fold: matches!(a.actions[base], Action::Fold),
            best_later: batched && later != Later::Own,
            ..Default::default()
        };
        for h in 0..np {
            let f = at(p, h);
            let d = m[f];
            let live = d > 1e-12;
            view.reach.push(reach_p[f] as f64);
            view.freq.push(sigma[target * np + f] as f64);
            view.base_freq.push(sigma[base * np + f] as f64);
            view.gain.push(if live { (cfv_t[f] - cfv_b[f]) / d } else { f64::NAN });
            view.parts.push(if live { parts[f].map(|x| x / d) } else { [0.0; NP] });
            view.who.push(
                who[f]
                    .iter()
                    .map(|row| row.iter().enumerate().filter(|(_, &x)| live && x != 0.0).map(|(g, &x)| (if g == same { SAME_HAND } else { g as u16 }, x / d)).collect())
                    .collect(),
            );
        }
        Ok(view)
    }
}

#[cfg(test)]
mod tests {
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;
    use crate::Game;

    /// Hands 0, 1 and 2 are twins, 3 and 4 are, 5 is alone: what one of a group lacks, all of it lacks.
    #[test]
    fn a_group_holds_only_whole() {
        let class = crate::twins::Class::new(&[&[1, 0, 2, 4, 3, 5], &[0, 2, 1, 3, 4, 5]]);
        let mut holds = [true, true, false, true, true, true];
        super::all_or_none(&class, &mut holds);
        assert_eq!(holds, [false, false, false, true, true, true]);
    }

    fn game(board: &str) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
            }
        }
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        Game::new(cfg, [&oop, &ip]).unwrap()
    }

    /// The parts add up to the difference of the two actions' EVs (`node_hand_evs` on the
    /// children), hand by hand.
    fn adds_up(mut g: Game, iters: usize) {
        for _ in 0..iters {
            g.iterate();
        }
        let no = g.t.hands[1].len();
        let groups: Vec<u16> = (0..no).map(|j| (j % 3) as u16).collect();
        let w = g.why_of_own_play("r:0", None, None, &groups).unwrap();
        let (ev_b, _) = g.node_hand_evs(&format!("r:0:{}", "c"), 0).unwrap();
        let tok = g.children_at("r:0").unwrap()[w.target].clone();
        let (ev_t, _) = g.node_hand_evs(&format!("r:0:{tok}"), 0).unwrap();
        let mut checked = 0;
        for h in 0..w.gain.len() {
            if !w.gain[h].is_finite() || !ev_b[h].is_finite() {
                continue;
            }
            let sum: f64 = w.parts[h].iter().sum();
            assert!((sum - w.gain[h]).abs() < 1e-3, "hand {h}: parts {sum} vs gain {}", w.gain[h]);
            assert!((w.gain[h] - (ev_t[h] - ev_b[h])).abs() < 2e-3, "hand {h}: gain {} vs EVs {}", w.gain[h], ev_t[h] - ev_b[h]);
            let by_who: f64 = w.who[h].iter().flatten().map(|x| x.1).sum();
            assert!((by_who - sum).abs() < 1e-3);
            checked += 1;
        }
        assert!(checked > 100, "{checked}");
    }

    /// The batched walk gives the piece walks' numbers bit for bit: river (one-combo pieces),
    /// a reduced turn tree and an isomorphic flop (suit orbits, mirrored runouts).
    #[test]
    fn why_walk_matches_the_piece_walks() {
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        let games = [
            (game("Ks9d5c2h2d"), 100),
            (Game::with_options(game("Ks9s5s2h").cfg.clone(), [&oop, &ip], Default::default()).unwrap(), 30),
            (Game::with_options(game("Ks9s5d").cfg.clone(), [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap(), 10),
        ];
        // The same three with marginal bunching (six folded players), then without.
        let bunched = games.iter().map(|(g, iters)| {
            let board: String = g.cfg.board.iter().map(|&c| crate::cards::card_str(c)).collect();
            let mut b = Game::with_options(g.cfg.clone(), [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: g.is_isomorphic() }).unwrap();
            b.set_bunching(&crate::bunching_spots::weights(&board, 6)).unwrap();
            (b, *iters)
        });
        for (mut g, iters) in bunched.collect::<Vec<_>>().into_iter().chain(games) {
            for _ in 0..iters {
                g.iterate();
            }
            for line in ["r:0", "r:0:c"] {
                let opp = match g.walk_path(line).unwrap().node {
                    crate::tree::Node::Action(a) => 1 - a.player,
                    _ => unreachable!(),
                };
                let groups: Vec<u16> = (0..g.t.hands[opp].len()).map(|j| (j % 5) as u16).collect();
                let a = g.why_of_own_play(line, None, None, &groups).unwrap();
                let b = g.why_by_pieces(line, None, None, &groups).unwrap();
                assert_eq!(a.pieces, b.pieces);
                let same = |x: f64, y: f64| x.to_bits() == y.to_bits() || (x.is_nan() && y.is_nan());
                for h in 0..a.gain.len() {
                    assert!(same(a.gain[h], b.gain[h]), "{line} hand {h}: {} vs {}", a.gain[h], b.gain[h]);
                    for k in 0..super::NP {
                        assert!(same(a.parts[h][k], b.parts[h][k]), "{line} hand {h} part {k}");
                        assert_eq!(a.who[h][k].len(), b.who[h][k].len());
                        for (x, y) in a.who[h][k].iter().zip(&b.who[h][k]) {
                            assert!(x.0 == y.0 && same(x.1, y.1));
                        }
                    }
                }
            }
        }
    }

    /// WHY by the best play afterwards, found in another way: the other player's every decision locked at the average, the best response written into
    /// the player's strategy, and that game split by his own play, a walk per piece. And its gains are what the actions are worth by
    /// `node_best_response`. A river, a turn with every suit written out and the same turn reduced, with and without marginal bunching.
    #[test]
    fn the_best_play_afterwards_is_the_best_response() {
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        let (mut checked, mut moved, mut kept) = (0, 0, 0);
        for (board, isomorphic, bunched) in [("Ks9d5c2h2d", false, false), ("Ks9s5s2h", false, false), ("Ks9s5s2h", true, false), ("Ks9s5s2h", true, true)] {
            let solved = || {
                let mut g = Game::with_options(game(board).cfg.clone(), [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic }).unwrap();
                if bunched {
                    g.set_bunching(&crate::bunching_spots::weights(board, 6)).unwrap();
                }
                (0..60).for_each(|_| g.iterate());
                g
            };
            let g = solved();
            for line in ["r:0", "r:0:c", "r:0:c:b10"] {
                let crate::tree::Node::Action(a) = g.walk_path(line).unwrap().node else { panic!("{line}") };
                let p = a.player;
                let groups: Vec<u16> = (0..g.t.hands[1 - p].len()).map(|j| (j % 5) as u16).collect();
                let w = g.why_with(line, None, None, &groups, true, super::Later::Best { within: -1.0 }).unwrap();
                assert!(w.best_later);
                let shown = g.why(line, None, None, &groups).unwrap();
                let mut answer = solved();
                answer.lock_player_with(1 - p, &|_| false, &|_, average, _| (Some(average.to_vec()), ())).unwrap();
                answer.install_best_response(p).unwrap();
                let other = answer.why_by_pieces(line, Some(w.base), Some(w.target), &groups).unwrap();
                let own = g.why_of_own_play(line, Some(w.base), Some(w.target), &groups).unwrap();
                let (worth, _) = g.node_best_response(line, p).unwrap();
                if !(w.base_solved() && w.target_solved()) {
                    continue;
                }
                for h in (0..w.gain.len()).filter(|&h| w.gain[h].is_finite()) {
                    let at = format!("{board} {line} hand {h}");
                    assert!((w.gain[h] - other.gain[h]).abs() < 2e-3, "{at}: {} and {}", w.gain[h], other.gain[h]);
                    assert!((w.gain[h] - (worth[w.target][h] - worth[w.base][h])).abs() < 2e-3, "{at}");
                    for k in 0..super::NP {
                        assert!((w.parts[h][k] - other.parts[h][k]).abs() < 5e-3, "{at} part {k}: {} and {}", w.parts[h][k], other.parts[h][k]);
                    }
                    // What is shown: the same to twice `PLAYS_WELL`, and the hand's own reasons wherever its own play is that good.
                    assert!((shown.gain[h] - w.gain[h]).abs() < 2.0 * super::PLAYS_WELL * g.cfg.pot + 2e-3, "{at}: shown {}, by the best play {}", shown.gain[h], w.gain[h]);
                    assert!((shown.parts[h].iter().sum::<f64>() - shown.gain[h]).abs() < 1e-3, "{at}");
                    kept += usize::from(shown.parts[h] == own.parts[h]);
                    checked += 1;
                    moved += usize::from((w.gain[h] - own.gain[h]).abs() > 0.5);
                }
            }
        }
        assert!(checked > 1000 && moved > 20 && kept > 100, "{checked} hands, {moved} worth something else by their own play, {kept} shown by it");
    }

    /// Below a turn that breaks a suit swap of the flop, the isomorphic tree's split is the full tree's: the hands the
    /// swap paired on the flop are pieces of their own there (one has a flush draw, the other none), for the turn the
    /// tree holds and for its left-out twin.
    #[test]
    fn a_turn_that_breaks_a_swap_parts_the_twins() {
        let oop = Range::parse("JJ-77,AJs-ATs,KQs,KTs,QTs,T9s,98s,87s,AQo").unwrap();
        let ip = Range::parse("QQ-77,AQs-ATs,KQs-KTs,QTs,T9s,98s,AQo").unwrap();
        let solved = |isomorphic: bool| {
            let mut g = Game::with_options(game("JsJd4c").cfg.clone(), [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic }).unwrap();
            for _ in 0..20 {
                g.iterate();
            }
            g
        };
        let (iso, full) = (solved(true), solved(false));
        assert!(iso.t.sym_pairs().iter().any(|&x| x), "no swap on this flop: the test checks nothing");
        for turn in ["3s", "3d", "3c"] {
            let line = format!("r:0:c:c:{turn}");
            let board = parse_board(&format!("JsJd4c{turn}")).unwrap();
            let suit = board[3] & 3;
            // Group 1: two cards of the turn's suit (a flush draw on 3s and 3d).
            let groups: Vec<u16> = iso.t.hands[1].iter().map(|&(a, b)| u16::from(a & 3 == suit && b & 3 == suit)).collect();
            assert_eq!(iso.t.hands, full.t.hands);
            let (a, b) = (iso.why(&line, None, None, &groups).unwrap(), full.why(&line, None, None, &groups).unwrap());
            let mut checked = 0;
            for h in 0..a.gain.len() {
                if !a.gain[h].is_finite() || !b.gain[h].is_finite() {
                    continue;
                }
                for k in 0..super::NP {
                    assert!((a.parts[h][k] - b.parts[h][k]).abs() < 0.02, "{line} hand {h} {}: {} against {}", super::PARTS[k], a.parts[h][k], b.parts[h][k]);
                    let of = |w: &super::WhySplit, g: u16| w.who[h][k].iter().filter(|e| e.0 == g).map(|e| e.1).sum::<f64>();
                    for g in [0, 1, super::SAME_HAND] {
                        assert!((of(&a, g) - of(&b, g)).abs() < 0.02, "{line} hand {h} {} from group {g}: {} against {}", super::PARTS[k], of(&a, g), of(&b, g));
                    }
                }
                checked += 1;
            }
            assert!(checked > 40, "{line}: {checked}");
        }
    }

    /// `adds_up` for any two actions at `line`: the parts of `target` over `base` add up to the
    /// difference of the two children's EVs for the player to act, hand by hand. Returns the split.
    fn adds_up_at(g: &Game, line: &str, base: usize, target: usize) -> crate::solver::why::WhySplit {
        let p = match g.walk_path(line).unwrap().node {
            crate::tree::Node::Action(a) => a.player,
            _ => unreachable!(),
        };
        let groups: Vec<u16> = (0..g.t.hands[1 - p].len()).map(|j| (j % 3) as u16).collect();
        let w = g.why_of_own_play(line, Some(base), Some(target), &groups).unwrap();
        let toks = g.children_at(line).unwrap();
        let (ev_b, _) = g.node_hand_evs(&format!("{line}:{}", toks[base]), p).unwrap();
        let (ev_t, _) = g.node_hand_evs(&format!("{line}:{}", toks[target]), p).unwrap();
        let mut checked = 0;
        for h in 0..w.gain.len() {
            if !w.gain[h].is_finite() || !ev_b[h].is_finite() || !ev_t[h].is_finite() {
                continue;
            }
            let sum: f64 = w.parts[h].iter().sum();
            assert!((sum - w.gain[h]).abs() < 1e-3, "{line} hand {h}: parts {sum} vs gain {}", w.gain[h]);
            assert!((w.gain[h] - (ev_t[h] - ev_b[h])).abs() < 2e-3, "{line} hand {h}: gain {} vs EVs {}", w.gain[h], ev_t[h] - ev_b[h]);
            let by_who: f64 = w.who[h].iter().flatten().map(|x| x.1).sum();
            assert!((by_who - sum).abs() < 1e-3);
            checked += 1;
        }
        assert!(checked > 50, "{line}: {checked}");
        w
    }

    /// Every pair of actions (GTOpen 1.52's comparisons): a call against the fold (one stand-in
    /// reply, only the four call parts), a raise against the fold and the call, a bet against a
    /// smaller bet, on a river and on a turn (later streets inside the call's value).
    #[test]
    fn any_two_actions_add_up() {
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        for (board, iters) in [("Ks9d5c2h2d", 100), ("Ks9s5d2h", 40)] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![33.0, 75.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                }
            }
            let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
            for _ in 0..iters {
                g.iterate();
            }
            // OOP at the root: check, bet 33, bet 75 (and all-in when it is not one of them).
            let root = g.children_at("r:0").unwrap();
            assert_eq!(root[0], "c");
            let w = adds_up_at(&g, "r:0", 1, 2);
            assert!(!w.closes && !w.base_fold);
            // IP facing the small bet: fold, call, raise.
            let line = format!("r:0:{}", root[1]);
            let kids = g.children_at(&line).unwrap();
            let (f, c, r) = (kids.iter().position(|t| t == "f").unwrap(), kids.iter().position(|t| t == "c").unwrap(), 2);
            let w = adds_up_at(&g, &line, f, c);
            assert!(w.closes && w.base_fold && w.base_solved());
            for h in 0..w.parts.len() {
                // A call's split has no fold or raise parts.
                for k in [super::DENIAL, super::BLUFF, super::LOST, super::RAISED] {
                    assert_eq!(w.parts[h][k], 0.0, "{board} call vs fold, hand {h}, part {k}");
                }
            }
            let w = adds_up_at(&g, &line, f, r);
            assert!(!w.closes && w.base_fold);
            adds_up_at(&g, &line, c, r);
            // The quieter action cannot be explained against the louder.
            let groups: Vec<u16> = vec![0; g.t.hands[0].len()];
            assert!(g.why(&line, Some(c), Some(f), &groups).is_err());
            // A call alone is compared with the fold.
            let w = g.why(&line, None, Some(c), &groups).unwrap();
            assert_eq!((w.base, w.target), (f, c));
        }
    }

    /// IP's combos of `names` (e.g. "AK") get group 1, every other hand group 0.
    fn mark(g: &Game, who: usize, names: &[&str]) -> Vec<u16> {
        let r = |c: crate::cards::Card| b"23456789TJQKA"[(c / 4) as usize] as char;
        g.t.hands[who]
            .iter()
            .map(|&(a, b)| {
                let (x, y) = if a / 4 >= b / 4 { (r(a), r(b)) } else { (r(b), r(a)) };
                u16::from(names.iter().any(|n| n.starts_with(x) && n[1..].starts_with(y)))
            })
            .collect()
    }

    /// The acting player's hands whose ranks are one of `names` (e.g. "AK"), as indices.
    fn hands_of(g: &Game, p: usize, names: &[&str]) -> Vec<usize> {
        let marks = mark(g, p, names);
        (0..marks.len()).filter(|&h| marks[h] == 1).collect()
    }

    /// Ties are neither ahead nor behind (GTOpen 1.56.1, re-implemented): AK against the other
    /// player's AK splits the pot, so a bet's gain against it is no bluff (folds out "better ace
    /// high"), no draw, and a call against it pays nothing better. Its pieces are the same hand in
    /// `who` (`SAME_HAND`), never the caller's group of AK. On the river (an exact chop) and on a
    /// flop (AK against AK with a backdoor flush draw: 2 to 4 points off a half).
    #[test]
    fn the_same_hand_is_neither_ahead_nor_behind() {
        let oop = Range::parse("AK,AQ,KQ,JT,J9,T9,88,55,76s").unwrap();
        let ip = Range::parse("AK,AQ,KQ,JT,J9,99,88,55,65s").unwrap();
        let mut found = 0;
        for (board, iters, iso) in [("Jc8d5h3s2c", 300, false), ("Jc8d5h", 20, true)] {
            let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
            for p in 0..2 {
                for st in 0..3 {
                    cfg.sizes[p][st].bet = vec![50.0];
                    cfg.sizes[p][st].raise = vec![100.0];
                }
            }
            let mut g = if iso {
                Game::with_options(cfg, [&oop, &ip], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
            } else {
                Game::new(cfg, [&oop, &ip]).unwrap()
            };
            for _ in 0..iters {
                g.iterate();
            }
            // OOP's bet over the check (IP folds, calls or raises), and IP's call over the fold.
            let bet = g.children_at("r:0").unwrap()[1].clone();
            for (line, p) in [("r:0".to_string(), 0), (format!("r:0:{bet}"), 1)] {
                let groups = mark(&g, 1 - p, &["AK"]);
                let w = if p == 1 {
                    let kids = g.children_at(&line).unwrap();
                    let c = kids.iter().position(|t| t == "c").unwrap();
                    g.why(&line, None, Some(c), &groups).unwrap()
                } else {
                    g.why(&line, None, None, &groups).unwrap()
                };
                for h in hands_of(&g, p, &["AK"]) {
                    for part in 0..super::NP {
                        let x: f64 = w.who[h][part].iter().filter(|e| e.0 == 1).map(|e| e.1).sum();
                        assert_eq!(x, 0.0, "{board} {line}: AK hand {h}, part {}: {x} from AK, counted as another hand", super::PARTS[part]);
                    }
                    for part in [super::BLUFF, super::DRAW, super::PAYS] {
                        let x: f64 = w.who[h][part].iter().filter(|e| e.0 == super::SAME_HAND).map(|e| e.1).sum();
                        assert_eq!(x, 0.0, "{board} {line}: AK hand {h}: {x} of the same hand in {}", super::PARTS[part]);
                    }
                    found += w.who[h].iter().flatten().filter(|e| e.0 == super::SAME_HAND && e.1 != 0.0).count();
                }
            }
        }
        assert!(found > 0, "no gain against the same hand anywhere: the test checks nothing");
    }

    /// A river bet raised by a better hand that still gains over the check (GTOpen 1.56.2,
    /// re-implemented): top pair bets a third of the pot, the straight raises all in, top pair
    /// folds and has lost a third of the pot where after a check it would have called three
    /// quarters. That gain is the cheaper price of a block (draw), not a bluff: nothing folded.
    #[test]
    fn a_better_hands_river_raise_is_no_fold() {
        let oop = Range::parse("AK,KQ,KJ,KT,98,A9,QJ,JT").unwrap();
        let ip = Range::parse("76,KQ,KJ,QJ,JT,99,88,A9,AQ").unwrap();
        let mut cfg = TreeConfig { board: parse_board("Ks9d8c2h5s").unwrap(), pot: 20.0, eff_stack: 40.0, cap: 2, ..Default::default() };
        cfg.sizes[0][2].bet = vec![33.0];
        cfg.sizes[1][2].bet = vec![75.0];
        for p in 0..2 {
            cfg.sizes[p][2].raise = vec![100.0];
        }
        let mut g = Game::new(cfg, [&oop, &ip]).unwrap();
        // IP facing the bet, nodelocked: the straight always raises (no fold of it in the average to blur the test;
        // a fold of the straight would be a bluff's gain, rightly).
        let groups = mark(&g, 1, &["76"]);
        let bet = g.children_at("r:0").unwrap()[1].clone();
        let line = format!("r:0:{bet}");
        let kids = g.children_at(&line).unwrap();
        assert_eq!(kids.len(), 3, "{kids:?}");
        let n = groups.len();
        // Every other hand calls: only straights raise, so top pair folds to the raise.
        let mut rows = vec![0f32; 3 * n];
        for (j, &x) in groups.iter().enumerate() {
            rows[if x == 1 { 2 } else { 1 } * n + j] = 1.0;
        }
        g.lock_strategy(&line, &rows, None).unwrap();
        for _ in 0..400 {
            g.iterate();
        }
        let w = g.why("r:0", None, None, &groups).unwrap();
        let mut block = 0.0;
        for h in hands_of(&g, 0, &["KQ", "KJ", "KT"]) {
            let bluff: f64 = w.who[h][super::BLUFF].iter().filter(|e| e.0 == 1).map(|e| e.1).sum();
            assert!(bluff == 0.0, "top pair hand {h}: bluff {bluff} against the straight (folds out straights)");
            block += w.who[h][super::DRAW].iter().filter(|e| e.0 == 1).map(|e| e.1).sum::<f64>();
        }
        assert!(block > 0.0, "no block gain against the straight: the test checks nothing");
        adds_up_at(&g, "r:0", 0, 1);
    }

    #[test]
    fn levels() {
        // An exact chop; AK against AK with a backdoor flush draw (3 points); a freeroll (15).
        assert!(super::is_level(0.0, 1.0, 1.0));
        assert!(super::is_level(0.06, 0.9, 1.0));
        assert!(!super::is_level(0.3, 0.7, 1.0));
        // Neither side ahead but few ties: a coin flip is not the same hand.
        assert!(!super::is_level(0.5, 0.0, 1.0));
    }

    #[test]
    fn river_parts_add_up() {
        adds_up(game("Ks9d5c2h2d"), 100);
    }

    #[test]
    fn turn_parts_add_up_on_a_reduced_tree() {
        let cfg = game("Ks9s5s2h").cfg.clone();
        let oop = Range::parse("AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s").unwrap();
        let ip = Range::parse("AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s").unwrap();
        let g = Game::with_options(cfg, [&oop, &ip], Default::default()).unwrap();
        assert!(g.is_isomorphic());
        adds_up(g, 60);
    }
}
