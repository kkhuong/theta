//! A slot that lends a borrowed callback to code deeper on the same thread while a closure runs
//! ([`ScopedHook`]): the caller of [`ScopedHook::during`] keeps its `&mut` closure on its stack, and
//! code that closure's work calls (several frames down, with no way to pass the callback through)
//! reaches it with [`ScopedHook::call`]. This is what `scoped-tls` does for shared references,
//! for an `FnMut` taking `&A`.
//!
//! The one `unsafe` block is here (docs/ARCHITECTURE.md, "Guardrails"; checked by
//! `scripts/check-arch.sh`): the slot holds the callback with its lifetime erased, and the API makes
//! sure it is only reached while it is alive. The tests run under Miri
//! (`cargo +nightly miri test -p theta-runtime --lib scoped`; docs/agents.md §9).
//!
//! [`for_now`] is the same for a plain setting of the thread (a flag, a budget, a choice): every setting for the length of a call goes through it.
//!
//! [`ScopedHook`] is used by theta-api's `control::between_chunks` (a live Monte Carlo session answers viewers between
//! two chunks of deals).
#![deny(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::cell::{Cell, RefCell};
use std::thread::LocalKey;

/// A `Cell` or `RefCell` of a `thread_local!`, for [`for_now`].
pub trait Slot: 'static {
    type Value;
    fn put(&self, value: Self::Value) -> Self::Value;
}

impl<T: 'static> Slot for Cell<T> {
    type Value = T;
    fn put(&self, value: T) -> T {
        self.replace(value)
    }
}

impl<T: 'static> Slot for RefCell<T> {
    type Value = T;
    fn put(&self, value: T) -> T {
        self.replace(value)
    }
}

/// A setting of this thread for a while: `slot` holds `value` until the guard is dropped, then what it held before. Also after a panic, so
/// that no later call on the thread runs with a setting nobody asked for. Calls nest.
///
/// ```
/// thread_local! { static LOW_MEMORY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// fn with_low_memory<R>(build: impl FnOnce() -> R) -> R {
///     let _for_this_build = theta_runtime::scoped::for_now(&LOW_MEMORY, true);
///     build()
/// }
/// assert!(with_low_memory(|| LOW_MEMORY.get()) && !LOW_MEMORY.get());
/// ```
#[must_use = "the setting ends when this is dropped: keep it in a variable (`let _for_now = ..`)"]
pub fn for_now<S: Slot>(slot: &'static LocalKey<S>, value: S::Value) -> ForNow<S> {
    ForNow { slot, before: Some(slot.with(|s| s.put(value))), _this_thread: std::marker::PhantomData }
}

/// Puts back what a slot held before [`for_now`].
pub struct ForNow<S: Slot> {
    slot: &'static LocalKey<S>,
    before: Option<S::Value>,
    /// (The slot is this thread's: not to be sent to another.)
    _this_thread: std::marker::PhantomData<*const ()>,
}

impl<S: Slot> Drop for ForNow<S> {
    fn drop(&mut self) {
        if let Some(before) = self.before.take() {
            drop(self.slot.with(|s| s.put(before)));
        }
    }
}

/// Runs `f` with `switch` on for this thread; afterwards (also when `f` panics) it is as it was before.
pub fn switched_on<R>(switch: &'static std::thread::LocalKey<Cell<bool>>, f: impl FnOnce() -> R) -> R {
    struct Restore(&'static std::thread::LocalKey<Cell<bool>>, bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            self.0.set(self.1);
        }
    }
    let _restore = Restore(switch, switch.replace(true));
    f()
}

type Erased<A> = *mut (dyn FnMut(&A) + 'static);

/// A slot for one borrowed `FnMut(&A)`; meant for a `thread_local!`
/// (`static HOOK: ScopedHook<T> = const { ScopedHook::new() };`). Not `Sync`, so it is only ever
/// reached from one thread.
pub struct ScopedHook<A: ?Sized + 'static> {
    hook: Cell<Option<Erased<A>>>,
}

impl<A: ?Sized + 'static> Default for ScopedHook<A> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A: ?Sized + 'static> ScopedHook<A> {
    pub const fn new() -> Self {
        ScopedHook { hook: Cell::new(None) }
    }

    /// Runs `f` with `hook` in the slot; afterwards (also when `f` panics) the slot holds what it held
    /// before, so calls nest.
    pub fn during<R>(&self, hook: &mut (dyn FnMut(&A) + '_), f: impl FnOnce() -> R) -> R {
        struct Restore<'s, A: ?Sized + 'static>(&'s ScopedHook<A>, Option<Erased<A>>);
        impl<A: ?Sized + 'static> Drop for Restore<'_, A> {
            fn drop(&mut self) {
                self.0.hook.set(self.1);
            }
        }
        // SAFETY: only the lifetime is erased (same pointee type and vtable). The pointer is
        // dereferenced only by `call`, which takes it out of the slot first. It sits in the slot only
        // from here until `Restore` drops at the end of this function (normal return or unwind),
        // while `hook`'s exclusive borrow, which outlives this function, keeps it alive and keeps
        // every other user of it away; the slot is `!Sync`, so no other thread sees it.
        let erased: Erased<A> = unsafe { std::mem::transmute::<*mut (dyn FnMut(&A) + '_), Erased<A>>(hook) };
        let _restore = Restore(self, self.hook.replace(Some(erased)));
        f()
    }

    /// Calls the hook in the slot, if there is one, with `arg`; true if it did. While the hook runs
    /// the slot is empty, so a hook whose own work calls `call` again does not call itself (no two
    /// `&mut` to it at once).
    pub fn call(&self, arg: &A) -> bool {
        let Some(hook) = self.hook.take() else {
            return false;
        };
        struct PutBack<'s, A: ?Sized + 'static>(&'s ScopedHook<A>, Erased<A>);
        impl<A: ?Sized + 'static> Drop for PutBack<'_, A> {
            fn drop(&mut self) {
                self.0.hook.set(Some(self.1));
            }
        }
        let _put_back = PutBack(self, hook);
        // SAFETY: the pointer came from `during`, whose frame is still on this thread's stack (the slot
        // is emptied again when it returns), so the closure it points to is alive and borrowed by
        // nothing else; it was taken out of the slot, so this is the only `&mut` to it.
        unsafe { (*hook)(arg) };
        true
    }

    /// Whether a hook is in the slot now.
    pub fn is_set(&self) -> bool {
        // Cell<Option<*mut _>>: a copy of the pointer, never dereferenced here.
        self.hook.get().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::{for_now, ScopedHook};

    thread_local! {
        static COUNT: std::cell::Cell<u8> = const { std::cell::Cell::new(1) };
        static NAME: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }

    #[test]
    fn a_setting_for_now_nests_and_ends_with_a_panic_too() {
        let now = || (COUNT.get(), NAME.with_borrow(String::clone));
        {
            let _count = for_now(&COUNT, 2);
            let _name = for_now(&NAME, "a".into());
            assert_eq!(now(), (2, "a".into()));
            let caught = std::panic::catch_unwind(|| {
                let _count = for_now(&COUNT, 3);
                let _name = for_now(&NAME, "b".into());
                assert_eq!(now(), (3, "b".into()));
                panic!("inside");
            });
            assert!(caught.is_err());
            assert_eq!(now(), (2, "a".into()));
        }
        assert_eq!(now(), (1, String::new()));
    }

    thread_local! {
        static SLOT: ScopedHook<Vec<u32>> = const { ScopedHook::new() };
    }

    fn deep_down(v: &Vec<u32>) -> bool {
        SLOT.with(|slot| slot.call(v))
    }

    #[test]
    fn lends_a_borrowed_closure_to_deeper_calls() {
        let mut seen = Vec::new();
        assert!(!deep_down(&vec![0]));
        let mut hook = |v: &Vec<u32>| seen.extend_from_slice(v);
        let r = SLOT.with(|slot| {
            slot.during(&mut hook, || {
                assert!(deep_down(&vec![1, 2]));
                assert!(deep_down(&vec![3]));
                7
            })
        });
        assert_eq!(r, 7);
        assert!(!SLOT.with(|slot| slot.is_set()));
        assert!(!deep_down(&vec![4]));
        assert_eq!(seen, vec![1, 2, 3]);
    }

    #[test]
    fn nests_and_does_not_call_itself() {
        let mut outer_calls = 0;
        let mut inner_calls = 0;
        let mut inner = |_: &Vec<u32>| inner_calls += 1;
        let mut outer = |v: &Vec<u32>| {
            outer_calls += 1;
            // Inside the hook the slot is empty: this call finds nothing.
            assert!(!deep_down(v));
        };
        SLOT.with(|slot| {
            slot.during(&mut outer, || {
                assert!(deep_down(&vec![1]));
                SLOT.with(|slot| slot.during(&mut inner, || assert!(deep_down(&vec![2]))));
                // The outer hook is back.
                assert!(deep_down(&vec![3]));
            })
        });
        assert_eq!((outer_calls, inner_calls), (2, 1));
    }

    #[test]
    fn a_panic_leaves_the_slot_as_it_was() {
        let mut calls = 0;
        let mut hook = |_: &Vec<u32>| calls += 1;
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            SLOT.with(|slot| slot.during(&mut hook, || -> () { panic!("inside") }))
        }));
        assert!(caught.is_err());
        assert!(!SLOT.with(|slot| slot.is_set()));
        assert!(!deep_down(&vec![1]));
        assert_eq!(calls, 0);
        // A hook that panics is put back for the rest of `during`.
        let mut panicky = |v: &Vec<u32>| assert!(v.is_empty(), "not empty");
        SLOT.with(|slot| {
            slot.during(&mut panicky, || {
                let r = std::panic::catch_unwind(|| deep_down(&vec![1]));
                assert!(r.is_err());
                assert!(SLOT.with(|slot| slot.is_set()));
                assert!(deep_down(&vec![]));
            })
        });
    }
}
