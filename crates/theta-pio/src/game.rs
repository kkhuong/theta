//! theta's `Game` with the state Pio compatibility keeps beside it (refactor phase 3): the engine's node
//! types hold no Pio fields. Per decision (keyed by `ActionNode::id`, the decision's depth-first number):
//! the combo-lock bytes and the rows of the `v4_small` / `v4_large` walks. Per node (keyed by its path of
//! child indices from the root, so terminals and chance nodes too): Pio's `MARKED` and `DEAD_BRANCH` flags.
//! And the build-time switch of the suit-class average (`suit_iso`).
//!
//! The state belongs to one built tree: it is stamped with the game's `tree_stamp`, and a game whose tree
//! was rebuilt since (`Game::expand_isomorphic`, a new build) reads as having none, as the engine's nodes
//! dropped it before.

use std::collections::HashMap;
use std::sync::{RwLock, RwLockWriteGuard};

use theta_postflop::solver::Game;
use theta_postflop::tree::Node;

use crate::walk::{V4Large, V4Small};

/// A decision's Pio state (was `theta_postflop::tree::PioNode` on the node itself).
#[derive(Default)]
pub struct PioNode {
    /// Combo mask (`combo_lock_node`) when flag bit 7 is set and bit 0 is clear. `None` is bit 7 clear.
    /// 1326 low bytes. theta's kernels read the same lock as `ActionNode::frozen` (`walk::set_combo_lock`
    /// sets both). A v4 walk skips a hand whose byte is nonzero and still plays it.
    pub combo_lock: Option<Vec<u8>>,
    /// Packed `v4_small` row for two through sixteen actions. `auto` and `v4_small` build store the
    /// equal pack. A later visit stores it when build did not. One child, and seventeen or more actions,
    /// stay `None`.
    pub v4: Option<Box<V4Small>>,
    /// f32 planes for `iterate_v4_large`. `None` until that walk visits a node with two through sixteen
    /// actions.
    pub v4_large: Option<Box<V4Large>>,
}

/// One decision's slot: `None` until something stores Pio state on it.
pub type PioSlot = Option<Box<PioNode>>;

/// The decisions' Pio state, one slot per `ActionNode::id`. A slot is behind its own lock so the walks
/// (which visit every decision once, on several threads) can each take the one of the decision they visit.
///
/// The lock is an `RwLock` taken for writing only (exclusive, as a mutex), not a `std::sync::Mutex`: on macOS
/// std's `Mutex` is a pthread mutex that allocates a 64-byte block the first time it is locked, so a slot cost
/// 24 + 64 bytes; the `RwLock` (std's queue lock there; futex on Linux, SRW on Windows) is 24 bytes and never
/// allocates. That block per decision was the unexplained ~34 MB of the Pio walks' footprint on K72r (refactor
/// phase 6: results/refactor_phase6_small_2026-12-17).
#[derive(Default)]
pub struct PioNodes {
    slots: Vec<RwLock<PioSlot>>,
}

impl PioNodes {
    /// `n` empty slots (decision ids `0..n`).
    pub fn new(n: usize) -> PioNodes {
        PioNodes {
            slots: (0..n).map(|_| RwLock::new(None)).collect(),
        }
    }

    /// The slot of decision `id`. Every decision of the stamped tree has one.
    #[inline]
    pub fn slot(&self, id: u32) -> RwLockWriteGuard<'_, PioSlot> {
        let m = self
            .slots
            .get(id as usize)
            .expect("a decision of this tree");
        m.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Decision `id`'s state to read: its slot, or no state for an id this tree does not have (a state
    /// of a rebuilt tree reads as empty, `PioGame::nodes`).
    pub fn get(&self, id: u32) -> PioRef<'_> {
        match self.slots.get(id as usize) {
            Some(m) => PioRef::Slot(m.write().unwrap_or_else(|e| e.into_inner())),
            None => PioRef::Empty,
        }
    }

    /// Whether decision `id` holds `f` of its state (false for a slot that does not exist).
    pub fn has(&self, id: u32, f: impl FnOnce(&PioNode) -> bool) -> bool {
        self.slots.get(id as usize).is_some_and(|m| {
            m.write()
                .unwrap_or_else(|e| e.into_inner())
                .as_deref()
                .is_some_and(f)
        })
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

/// A decision's state to read (`PioNodes::get`): derefs to its slot.
pub enum PioRef<'a> {
    Slot(RwLockWriteGuard<'a, PioSlot>),
    Empty,
}

static NO_STATE: PioSlot = None;

impl std::ops::Deref for PioRef<'_> {
    type Target = PioSlot;
    fn deref(&self) -> &PioSlot {
        match self {
            PioRef::Slot(g) => g,
            PioRef::Empty => &NO_STATE,
        }
    }
}

/// Pio's node flags (`mark_node`, `kill_branch`).
pub const FLAG_MARKED: u8 = 1;
pub const FLAG_DEAD: u8 = 2;

/// theta's `Game` and the Pio state beside it. Derefs to the game.
pub struct PioGame {
    pub game: Game,
    /// Flop and turn suit-class average inside `pio_cfr`, `original_pio` and the v4 walks. `build_tree`
    /// sets it from `set_isomorphism`; off for a game made with `PioGame::new` until the caller turns it
    /// on (was `Game::suit_iso`).
    pub suit_iso: bool,
    /// The average stays out although `suit_iso` is on: a lock treats two suits of a board differently
    /// (`look_at_suits`).
    pub(crate) suits_differ: bool,
    stamp: u64,
    /// One slot per decision of the stamped tree (`parts`, `nodes`).
    pub(crate) nodes: PioNodes,
    flags: HashMap<Vec<u32>, u8>,
}

impl std::ops::Deref for PioGame {
    type Target = Game;
    #[inline]
    fn deref(&self) -> &Game {
        &self.game
    }
}

impl std::ops::DerefMut for PioGame {
    #[inline]
    fn deref_mut(&mut self) -> &mut Game {
        &mut self.game
    }
}

impl From<Game> for PioGame {
    fn from(game: Game) -> PioGame {
        PioGame::new(game)
    }
}

/// One more than the largest decision id of the tree.
fn decision_slots(n: &Node) -> usize {
    match n {
        Node::Action(a) => a
            .children
            .iter()
            .map(decision_slots)
            .max()
            .unwrap_or(0)
            .max(a.id as usize + 1),
        // Shared river subtrees (compact storage) number their decisions from 0: below the tree's.
        Node::Chance(c) => c
            .built_children()
            .iter()
            .map(decision_slots)
            .max()
            .unwrap_or(0),
        _ => 0,
    }
}

static EMPTY: PioNodes = PioNodes { slots: Vec::new() };

impl PioGame {
    pub fn new(game: Game) -> PioGame {
        let stamp = game.tree_stamp();
        PioGame {
            stamp,
            game,
            suit_iso: false,
            suits_differ: false,
            nodes: PioNodes::default(),
            flags: HashMap::new(),
        }
    }

    /// Drop the state of a tree that is gone.
    fn sync(&mut self) {
        let stamp = self.game.tree_stamp();
        if self.stamp != stamp {
            self.nodes = PioNodes::default();
            self.flags.clear();
            self.stamp = stamp;
        }
    }

    /// The game and its decisions' Pio state, to walk or change both. The slots are made on the first
    /// call for a tree (one per decision), so a game that never holds Pio state (theta's own solves
    /// through a UPI session) never pays for them.
    pub fn parts(&mut self) -> (&mut Game, &PioNodes) {
        self.sync();
        if self.nodes.is_empty() {
            self.nodes = PioNodes::new(decision_slots(&self.game.root));
        }
        (&mut self.game, &self.nodes)
    }

    /// The decisions' Pio state, read only (empty when the tree was rebuilt since it was stored).
    pub fn nodes(&self) -> &PioNodes {
        if self.stamp == self.game.tree_stamp() {
            &self.nodes
        } else {
            &EMPTY
        }
    }

    /// Pio's flags of the node at `path` (child indices from the root): `FLAG_MARKED`, `FLAG_DEAD`.
    pub fn flags(&self, path: &[u32]) -> u8 {
        if self.stamp != self.game.tree_stamp() {
            return 0;
        }
        self.flags.get(path).copied().unwrap_or(0)
    }

    /// Set `flag` on the node at `path`.
    pub fn set_flag(&mut self, path: &[u32], flag: u8) {
        self.sync();
        *self.flags.entry(path.to_vec()).or_insert(0) |= flag;
    }
}

impl PioGame {
    /// The actions `kill_branch` took out of the solve: per decision id, one bool per action (true = dead).
    /// A dead flag on the root or under a chance node's card is not an action and is skipped. Empty when no
    /// branch is dead (then every walk runs exactly as before).
    pub fn dead_actions(&self) -> crate::walk::DeadActions {
        let mut out = crate::walk::DeadActions::new();
        if self.stamp != self.game.tree_stamp() {
            return out;
        }
        for (path, f) in &self.flags {
            if f & FLAG_DEAD == 0 {
                continue;
            }
            let Some((&last, parent)) = path.split_last() else {
                continue;
            };
            let mut n = &self.game.root;
            let mut found = true;
            for &i in parent {
                let next = match n {
                    Node::Action(a) => a.children.get(i as usize),
                    Node::Chance(c) => c.children().get(i as usize),
                    _ => None,
                };
                match next {
                    Some(c) => n = c,
                    None => {
                        found = false;
                        break;
                    }
                }
            }
            if !found {
                continue;
            }
            if let Node::Action(a) = n {
                let k = a.actions.len();
                if (last as usize) < k {
                    out.entry(a.id).or_insert_with(|| vec![false; k])[last as usize] = true;
                }
            }
        }
        out
    }
}
