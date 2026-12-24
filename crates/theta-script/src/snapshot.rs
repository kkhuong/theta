//! A position that owns its copy of the hand setup ([`Snapshot`]), so that a context object a
//! script keeps beyond its call still answers, as in HRC.
//!
//! The one `unsafe` block of theta-script (docs/ARCHITECTURE.md, "Guardrails"; checked by
//! `scripts/check-arch.sh`): a self-reference. [`Position`] borrows its [`HandSetup`]; the snapshot
//! keeps the setup alive in an `Rc` beside the position that borrows it. The tests run under Miri
//! (`cargo +nightly miri test -p theta-script --lib snapshot`; docs/agents.md §9).
#![deny(
    clippy::undocumented_unsafe_blocks,
    clippy::multiple_unsafe_ops_per_block
)]

use std::rc::Rc;

use theta_preflop::betting::{HandSetup, Position};

pub(crate) struct Snapshot {
    // Declared before the setup it borrows: dropped first.
    pos: Position<'static>,
    _setup: Rc<HandSetup>,
}

impl Snapshot {
    pub(crate) fn new(setup: &Rc<HandSetup>, pos: &Position) -> Self {
        let setup = Rc::clone(setup);
        // SAFETY: the reference points into the Rc's allocation, which does not move, is never
        // mutated (nothing calls `Rc::get_mut` or `Rc::make_mut`; the field is private) and lives as
        // long as this struct holds its clone. `pos` is dropped before `_setup` (field order), and
        // `pos()` only lends the position for the lifetime of `&self`, so the 'static never escapes.
        let erased: &'static HandSetup = unsafe { &*Rc::as_ptr(&setup) };
        Snapshot {
            pos: pos.with_setup(erased),
            _setup: setup,
        }
    }

    pub(crate) fn pos(&self) -> &Position<'_> {
        &self.pos
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlives_the_setup_and_position_it_was_taken_from() {
        let setup = Rc::new(HandSetup::new(
            vec![100_000, 100_000, 100_000],
            10_000,
            5_000,
            0,
        ));
        let start = Position::new(&setup);
        let raised = start.raise_to(25_000);
        let snapshot = Rc::new(Snapshot::new(&setup, &raised));
        let (actor, min_raise, actions) = (raised.actor, raised.min_raise, raised.actions.len());
        drop(raised);
        drop(start);
        drop(setup);
        // Only the snapshot keeps the setup now.
        let pos = snapshot.pos();
        assert_eq!(pos.setup.stacks, vec![100_000; 3]);
        assert_eq!(
            (pos.actor, pos.min_raise, pos.actions.len()),
            (actor, min_raise, actions)
        );
        // A position built from the snapshot's borrows it for no longer than the snapshot lives.
        let called = pos.call();
        assert_eq!(called.setup.big_blind, 10_000);
        drop(called);
        drop(snapshot);
    }
}
