//! What Theta keeps of a GPU's memory between solves on CubeCL (feature `cubecl`; results/gpu_memory_2026-12-26).
//!
//! CubeCL has a store of memory for each of its streams, and each thread has a stream of its own (up to 128). A store keeps the pages
//! of buffers that are gone, for later buffers of the same stream, until it is asked for them. A website's every connection, every job
//! and FGS's every batch is a thread, so each left its pages behind and nobody could use them again: 18 small solves on threads of
//! their own took 363 MB of the device with nothing in use, and `theta tune` ran out of a 24 GB card's memory.
//!
//! So: a postflop kernel's solver holds a [`GivesBack`], and preflop calls [`give_back`] after a solve: that asks for the free pages of **every** stream when the solver's buffers are gone and
//! more than [`keeps`] lie free; [`make_room`] asks before a set-up that needs more than that, and [`once_more`] when the device
//! says it has no memory. Buffers that something still holds (a running solve's on another thread, a finished one's) are not
//! given back: CubeCL frees pages that nothing holds. Native Metal kernels do not come here: their buffers are the system's.

use crate::gpu_fault::DeviceError;
use cubecl::prelude::Client;

/// What this process has taken of the device's memory, over all of CubeCL's streams.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Streams with a store.
    pub streams: usize,
    /// Bytes of buffers that something holds.
    pub in_use: u64,
    /// Bytes taken from the device: those and the pages kept free.
    pub reserved: u64,
}

impl Held {
    pub fn free(&self) -> u64 {
        self.reserved.saturating_sub(self.in_use)
    }
}

/// [`Held`] now.
pub fn held(client: &Client) -> Held {
    held_in(client, cubecl::MemoryScope::Device)
}

/// The same of the calling thread's stream alone: what other tests of the process do at the same time is not in it.
#[doc(hidden)]
pub fn held_by_this_thread(client: &Client) -> Held {
    held_in(client, cubecl::MemoryScope::CurrentStream)
}

fn held_in(client: &Client, scope: cubecl::MemoryScope) -> Held {
    let report = client.memory_report(scope);
    let usage = report.usage();
    Held { streams: report.streams.len(), in_use: usage.bytes_in_use, reserved: usage.bytes_reserved }
}

/// The bytes that may lie free between solves, all streams together: 256 MB, or a 32nd of a card with less than 8 GB. Short solves that follow
/// one another stay under it and reuse their pages; one that needs more takes far longer than its pages do.
pub fn keeps(client: &Client) -> u64 {
    let memory = &client.properties().memory;
    kept_of(memory.max_memory().unwrap_or(memory.max_page_size))
}

fn kept_of(card: u64) -> u64 {
    (card / 32).min(256 << 20)
}

/// Gives the free pages of every stream back to the device when more than `over` bytes lie free. It waits for the work queued before
/// it. (A failure is no solve's: the pages stay, and the next set-up that finds no memory says so.)
pub fn give_back(client: &Client, over: u64) {
    let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if held(client).free() > over {
            client.memory_cleanup().map_err(|e| crate::cubecl_device::device_error(&e))
        } else {
            Ok(())
        }
    }));
    if let Ok(Err(e)) = asked {
        eprintln!("theta: GPU memory was not given back: {e}");
    }
}

/// Gives free pages back when it is dropped ([`keeps`] may stay). A solver's **last** field, and the first thing its set-up makes: its
/// buffers are then gone before it, also when the set-up fails half-way.
/// Never in a `thread_local`: its drop waits for CubeCL's thread, and at a thread's or the program's end that can hang. What lives there calls [`give_back`] itself.
pub struct GivesBack(Client);

impl GivesBack {
    pub fn new(client: &Client) -> GivesBack {
        GivesBack(client.clone())
    }
}

impl Drop for GivesBack {
    fn drop(&mut self) {
        give_back(&self.0, keeps(&self.0));
    }
}

/// Before a solve makes buffers of `need` bytes: the free pages of other streams are no use to it, and how much the card has left cannot be
/// asked everywhere, so all of them go back when it needs more than may lie free ([`keeps`]).
pub fn make_room(client: &Client, need: u64) {
    if need > keeps(client) {
        give_back(client, 0);
    }
}

/// `run`, which leaves nothing behind when it fails; when the device has no memory for it, all free pages go back and it is tried once
/// more. The second error stands.
pub fn once_more<T>(client: &Client, mut run: impl FnMut() -> Result<T, DeviceError>) -> Result<T, DeviceError> {
    match run() {
        Err(DeviceError::NoMemory(_)) => {
            give_back(client, 0);
            run()
        }
        done => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cubecl_device::{device, CubeBuf};

    fn dev() -> Option<Client> {
        match device() {
            Ok((c, _)) => Some(c),
            Err(e) if std::env::var("THETA_GPU_TEST").is_ok_and(|v| v == "1") => panic!("THETA_GPU_TEST=1 and no CubeCL device: {e}"),
            Err(_) => None,
        }
    }

    #[test]
    fn a_small_card_keeps_less() {
        assert_eq!(kept_of(24 << 30), 256 << 20);
        assert_eq!(kept_of(4 << 30), 128 << 20);
    }

    /// Buffers on 30 threads one after another: what is taken from the device stays under the limit and one thread's buffers, a buffer that
    /// is still held keeps its words, and a device that says "no memory" is asked again after the pages went back. One test: the
    /// report is the whole process's.
    #[test]
    fn free_pages_go_back_and_held_ones_stay() {
        let Some(c) = dev() else { return };
        let words = 24 << 18; // 24 MB
        let held_one = CubeBuf::from_words(&c, 1000, |i| i as u32 * 3);
        let before = held(&c);
        let limit = keeps(&c);
        for t in 0..30 {
            std::thread::scope(|s| {
                s.spawn(|| {
                    let _back = GivesBack::new(&c);
                    let b = CubeBuf::from_words(&c, words, |i| i as u32 ^ t);
                    assert_eq!(b.read_u32(&c, 2).unwrap(), [t, 1 ^ t]);
                });
            });
            let now = held(&c);
            assert!(now.free() <= limit, "after thread {t}: {now:?}, {limit} may lie free");
        }
        assert!(held(&c).streams > before.streams + 20, "every thread has its own stream: {:?}", held(&c));
        // Pages another thread left, under the limit: a large need takes them first.
        let leave = || std::thread::scope(|s| s.spawn(|| CubeBuf::from_words(&c, words, |_| 1).read_u32(&c, 1).unwrap()).join().unwrap());
        leave();
        assert!(held(&c).free() > 24 << 20, "{:?}", held(&c));
        make_room(&c, limit);
        assert!(held(&c).free() > 24 << 20, "{:?}", held(&c));
        make_room(&c, limit + 1);
        assert!(held(&c).free() < 24 << 20, "{:?}", held(&c));
        // No memory: once more, with the pages back; the second answer stands. Another error is not tried again.
        let (full, lost) = (DeviceError::no_memory("0 bytes left"), DeviceError::from("lost"));
        for (error, runs, ends) in [(&full, 2, Ok(7)), (&lost, 1, Err(lost.clone()))] {
            leave();
            let mut free = Vec::new();
            let got = once_more(&c, || {
                free.push(held(&c).free());
                if free.len() == 1 { Err(error.clone()) } else { Ok(7) }
            });
            assert_eq!((got, free.len()), (ends, runs));
            assert!(free[0] > 24 << 20 && free.get(1).is_none_or(|f| *f < 24 << 20), "{free:?}");
        }
        assert_eq!(once_more(&c, || Err::<(), _>(full.clone())), Err(full.clone()));
        assert_eq!(held_one.read_u32(&c, 1000).unwrap(), (0..1000).map(|i| i * 3).collect::<Vec<u32>>());
    }
}
