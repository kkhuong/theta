//! What is kept of a tree's decisions beside the tree: one place for each, by its number (`tree::ActionNode::id`). The predictions of the rules that
//! predict, theta-pio's Pio state.

use std::sync::{RwLock, RwLockWriteGuard};

/// A decision's place: `None` until something is kept there.
pub type Slot<T> = Option<Box<T>>;

/// A place for every decision of a tree, each behind its own lock: the walks, which visit every decision once, on several threads, can each take the
/// one of the decision they visit.
///
/// The lock is an `RwLock` taken for writing only (exclusive, as a mutex), not a `std::sync::Mutex`: on macOS std's `Mutex` is a pthread mutex that
/// allocates a 64-byte block the first time it is locked, so a slot cost 24 + 64 bytes; the `RwLock` (std's queue lock there; futex on Linux, SRW on
/// Windows) is 24 bytes and never allocates (results/refactor_phase6_small_2026-12-17).
pub struct ByDecision<T> {
    slots: Vec<RwLock<Slot<T>>>,
}

impl<T> Default for ByDecision<T> {
    fn default() -> Self {
        ByDecision::none()
    }
}

impl<T> ByDecision<T> {
    /// Without a place, for no tree.
    pub const fn none() -> ByDecision<T> {
        ByDecision { slots: Vec::new() }
    }

    /// Empty places for the decisions `0..decisions` (`tree::decisions` counts a tree's).
    pub fn new(decisions: usize) -> ByDecision<T> {
        ByDecision {
            slots: (0..decisions).map(|_| RwLock::new(None)).collect(),
        }
    }

    /// The place of decision `id`. Every decision of the tree has one.
    #[inline]
    pub fn slot(&self, id: u32) -> RwLockWriteGuard<'_, Slot<T>> {
        let slot = self
            .slots
            .get(id as usize)
            .expect("a decision of this tree");
        slot.write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What is kept of decision `id`, to read; nothing for a number this tree does not have.
    pub fn get(&self, id: u32) -> Kept<'_, T> {
        Kept(((id as usize) < self.slots.len()).then(|| self.slot(id)))
    }

    /// [`ByDecision::get`] of what may be kept of no decision at all.
    pub(crate) fn of(all: Option<&Self>, id: u32) -> Kept<'_, T> {
        all.map_or(Kept(None), |all| all.get(id))
    }

    /// Keeps `what` of decision `id` in `all`, which has places for the tree's `decisions` from the first one on.
    pub(crate) fn put(all: &mut Option<Self>, decisions: usize, id: u32, what: Option<T>) {
        if let Some(what) = what {
            *all.get_or_insert_with(|| ByDecision::new(decisions))
                .slot(id) = Some(Box::new(what));
        }
    }

    /// Whether what is kept of decision `id` is `so` (false where nothing is).
    pub fn has(&self, id: u32, so: impl FnOnce(&T) -> bool) -> bool {
        self.get(id).as_deref().is_some_and(so)
    }

    /// `change` of everything kept.
    pub(crate) fn each(&mut self, mut change: impl FnMut(&mut T)) {
        for slot in &mut self.slots {
            if let Some(kept) = slot
                .get_mut()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
            {
                change(kept);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Bytes of the places and of what is kept there; `beyond`: what one of them holds outside itself.
    pub(crate) fn bytes(&self, beyond: impl Fn(&T) -> usize) -> usize {
        let kept = |slot: &RwLock<Slot<T>>| {
            let slot = slot.read().unwrap_or_else(|poisoned| poisoned.into_inner());
            slot.as_deref()
                .map_or(0, |kept| std::mem::size_of::<T>() + beyond(kept))
        };
        std::mem::size_of::<RwLock<Slot<T>>>() * self.slots.len()
            + self.slots.iter().map(kept).sum::<usize>()
    }
}

/// What is kept of a decision, to read (`ByDecision::get`).
pub struct Kept<'a, T>(Option<RwLockWriteGuard<'a, Slot<T>>>);

impl<T> std::ops::Deref for Kept<'_, T> {
    type Target = Slot<T>;
    fn deref(&self) -> &Slot<T> {
        match &self.0 {
            Some(slot) => slot,
            None => &None,
        }
    }
}
