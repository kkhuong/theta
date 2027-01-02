//! The proof, on the host, that every index the Monte Carlo kernel forms lies inside its buffer. No device checks one:
//! CubeCL's "checked" launch checks nothing on CUDA and SPIR-V, and native Metal has no checked launch
//! (results/no_wgsl_2026-12-24, results/preflop_kernel_bounds_2026-12-24). A backend cannot launch without it: the
//! launch takes its numbers from a [`Fits`], which only [`Proven::admit`] and [`Admitted::fits`] make.
//!
//! **Three steps.** [`Proven::of`] checks the plan while its tables are uploaded and keeps their sizes ([`Plan`]'s fields
//! are public: one changed later is refused, not launched). [`Proven::admit`] checks what changes per launch. [`Admitted::fits`]
//! compares the buffers as they were really made with what the kernel reads and writes.
//!
//! **Every index** (`walk` in `cubecl_backend.rs`, `walk_one_deal` in `mc.metal`; both have the same):
//!
//! | buffer | index | bounded by |
//! |---|---|---|
//! | `nodes` | `4 node + 0..3` | `node` is 0, a child (`kids`), or one of these kept on the stack; [`Plan::check`]: children < nodes |
//! | `kids` | `first + a` | `a` < the decision's actions; `Plan::check` |
//! | `ends` | `off + i`, `off + k + i`, `off + ends[off + k + i]` | `i` < `k` players; `Plan::check`: order < `k` |
//! | `eq` | `eq_off + outcome * seats + player` | outcome < `3^(k-1)` (`k - 1` digits of 0 to 2), of the same end (`r_end`, `r_out` are set together); `Plan::check` |
//! | combos | `3 c + 0..2` | `c` < 1326: `below(1326)` (a product of the high word, always under its argument), the fallback's loop, or 0 |
//! | `hashoff` | `(sig >> 18) & 63` | the mask; 64 entries |
//! | `evtab` | `(111541 ^ r) >> 1`; `(sig ^ hashoff[sig >> 18]) >> 1` | constants (below); `Plan::check`: `hashoff[k] >> 18 == k` leaves 18 bits, 17 after the shift |
//! | `regrets` | `reg_off + class * n + a` | class < 169 (`Plan::check`), `a` < `n` actions, at least 2 (`weights` reads actions 1 and 2, the second behind `n == 3`) |
//! | `regrets`, a nodelocked decision | `reg_off + class * (n + 1) + a`, `a` up to `n` | the same; `Plan::check` counts its rows with `row_width` |
//! | `pexp` | `node` | as `nodes` |
//! | `out_ev` | `deal * seats + seat` | `deal` < `deals`, tested before anything else |
//! | `log` | `slot * stride + 0..stride` | `slot` < `capacity`, tested before the write; `stride = 3 + 2 amax` |
//! | `ctl` | 0, 1 | constant; entry 0 cannot wrap: `deals` x the most updates of a deal ([`updates`]) |
//! | `me` (per thread) | `HANDS` .. `ME` | constants (below): 10 seats, 15 extra boards, cards < 52 |
//! | `stk` | `field * dmax + frame` | the kernel tests `frame < dmax` before it adds one |
//! | `wv` | `frame * amax + a`, `(dmax + frame) * amax + a` | `2 dmax amax` words; `a` < `n` <= `amax`; the sampled action < `n` |
//!
//! Every product is 32-bit in the kernel; `Plan::check` and [`Proven::admit`] bound each.

// A build without a kernel proves a launch (the twin does) but has no buffers to compare.
#![cfg_attr(
    not(any(
        test,
        feature = "gpu-cubecl",
        all(feature = "gpu", target_os = "macos")
    )),
    allow(dead_code)
)]

use theta_runtime::err;
use theta_runtime::error::Error;
use super::*;

// What holds by the constants alone. The scratch of a deal (`me`) in `cubecl_backend.rs`'s and `mc.metal`'s layout (the test
// `the_kernels_have_the_proofs_constants` holds both to it): each part ends before the next begins.
pub(super) const SCRATCH: [(&str, usize, usize); 13] = [
    ("HANDS", 0, MAX_SEATS),
    ("BOARD", 10, 5),
    ("MAIN", 15, MAX_SEATS),
    ("EXTRA", 25, 5 * (MAX_RUNOUTS as usize - 1)),
    ("EXSTR", 100, MAX_SEATS * (MAX_RUNOUTS as usize - 1)),
    // Cards below 52: the words `card >> 5` of a set are 0 and 1.
    ("TAKEN", 250, 2),
    ("RNG", 252, 4),
    ("C7", 256, 7),
    // Suits below 4 (masks, counts), ranks below 13.
    ("SCR", 263, 4 + 4 + 13),
    ("FLAGS", 284, 1),
    ("USED", 290, 2),
    ("T2", 292, 2),
    ("ME", 296, 0),
];
const _: () = {
    let mut i = 1;
    while i < SCRATCH.len() {
        assert!(SCRATCH[i - 1].1 + SCRATCH[i - 1].2 <= SCRATCH[i].1);
        i += 1;
    }
    // A flush's index: 13 rank bits leave 111541 below 2^17, so half of it is inside the table.
    assert!((111_541 | 0x1FFF) >> 1 < EVTAB);
    // Any other hand's: 18 bits (`hashoff`), halved.
    assert!((1 << 18) >> 1 == EVTAB);
};
/// Words of the evaluator's table.
pub(super) const EVTAB: usize = 131_072;

/// The most launches' groups of 64 threads side by side (CubeCL's grid).
const GRID: u32 = 65_535;

/// Words (or floats) of each buffer of a launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Buffers {
    pub nodes: usize,
    pub kids: usize,
    pub ends: usize,
    pub eq: usize,
    pub combos: usize,
    pub evtab: usize,
    pub hashoff: usize,
    pub regrets: usize,
    pub pexp: usize,
    pub ev: usize,
    pub log: usize,
    pub ctl: usize,
}

fn bad<T>(what: String) -> Result<T, Error> {
    Err(err!("the preflop Monte Carlo kernel's bounds: {what}"))
}

/// A plan whose tables passed: what a backend keeps beside the tables it uploaded.
#[derive(Clone, Debug)]
pub(super) struct Proven {
    serial: u64,
    shape: Sizes,
    /// Words of the tables, in [`Buffers`]' order (`nodes` .. `hashoff`).
    tables: [usize; 7],
    /// The most log entries one deal can write.
    updates: u32,
}

/// The numbers of a plan the kernel gets, and what it takes from them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Sizes {
    pub seats: usize,
    pub amax: usize,
    pub dmax: usize,
    pub runouts: u32,
    pub inv: u32,
    pub sampling: u32,
    pub reg_len: usize,
}

impl Sizes {
    fn of(plan: &Plan) -> Sizes {
        Sizes {
            seats: plan.seats,
            amax: plan.amax,
            dmax: plan.dmax,
            runouts: plan.runouts,
            inv: plan.inv_runouts.to_bits(),
            sampling: plan.sampling,
            reg_len: plan.reg_len,
        }
    }
}

fn tables(plan: &Plan) -> [usize; 7] {
    [
        plan.nodes.len(),
        plan.kids.len(),
        plan.ends.len(),
        plan.eq.len(),
        plan.combos.len(),
        plan.evtab.len(),
        plan.hashoff.len(),
    ]
}

/// The most log entries one deal can write (saturating): every visit of a decision whose actions are all valued writes one.
/// The first walk values every action of a decision: the sampled one (and one time in a hundred the check beside a fold) as itself, the
/// others for the player to act; there that player's decisions value every action, everyone else's only the sampled one.
fn updates(plan: &Plan) -> u32 {
    let seats = plan.seats;
    // Per node: as the first walk, then for each player.
    let mut most = vec![0u32; plan.node_count() * (1 + seats)];
    // Children come after their parents (`Plan::check`).
    for i in (0..plan.node_count()).rev() {
        let w = &plan.nodes[i * NODE_STRIDE..(i + 1) * NODE_STRIDE];
        if w[0] & 0xFF != DECISION {
            continue;
        }
        let (n, actor) = ((w[1] & 0xFF) as usize, (w[1] >> 8) as usize);
        let kids = &plan.kids[w[2] as usize..w[2] as usize + n];
        let (mine, after) = most.split_at_mut((i + 1) * (1 + seats));
        let mine = &mut mine[i * (1 + seats)..];
        let of = |kid: u32, who: usize| after[(kid as usize - i - 1) * (1 + seats) + who];
        let (mut own, mut first_walk) = (1u32, 0u32);
        for &kid in kids {
            own = own.saturating_add(of(kid, 1 + actor));
            first_walk = first_walk.max(of(kid, 0).saturating_sub(of(kid, 1 + actor)));
        }
        if w[0] & FLAG_CHECK_CONTINUES != 0 {
            let extra = of(kids[0], 0).saturating_sub(of(kids[0], 1 + actor));
            first_walk = first_walk.saturating_add(extra);
        }
        mine[0] = own.saturating_add(first_walk);
        for p in 0..seats {
            mine[1 + p] = if p == actor {
                own
            } else {
                kids.iter().map(|&k| of(k, 1 + p)).max().unwrap_or(0)
            };
        }
    }
    most[0]
}

impl Proven {
    /// The plan's own part, for the tables made from this very `plan`.
    pub fn of(plan: &Plan) -> Result<Proven, Error> {
        plan.check()?;
        Ok(Proven {
            serial: plan.serial,
            shape: Sizes::of(plan),
            tables: tables(plan),
            updates: updates(plan),
        })
    }

    /// Whether these are the tables of `plan` (its serial).
    pub fn is_of(&self, plan: &Plan) -> bool {
        self.serial == plan.serial
    }

    /// A launch against the tables proven: the snapshot, the products the kernel forms in 32 bits, and that `plan` still is what was
    /// uploaded.
    pub fn admit(&self, plan: &Plan, snap: &Snapshot, launch: &Launch) -> Result<Admitted, Error> {
        if !self.is_of(plan) || self.shape != Sizes::of(plan) || self.tables != tables(plan) {
            return bad("the plan is not the one whose tables were uploaded".into());
        }
        snap.check(plan)?;
        let (deals, capacity) = (launch.deals as usize, launch.capacity as usize);
        let (ev, stride) = (deals * plan.seats, plan.stride());
        if launch.deals == 0 || launch.deals.div_ceil(64) > GRID {
            return bad(format!("a launch of {deals} deals"));
        }
        if ev > u32::MAX as usize
            || capacity
                .checked_mul(stride)
                .is_none_or(|w| w > u32::MAX as usize)
        {
            return bad(format!(
                "{deals} deals of {} seats, {capacity} log entries of {stride} words: past 32 bits",
                plan.seats
            ));
        }
        if launch.deals.checked_mul(self.updates).is_none() {
            return bad(format!(
                "{deals} deals of up to {} updates: the log's counter could wrap",
                self.updates
            ));
        }
        let [nodes, kids, ends, eq, combos, evtab, hashoff] = self.tables;
        Ok(Admitted {
            need: Buffers {
                nodes,
                kids,
                ends,
                eq,
                combos,
                evtab,
                hashoff,
                regrets: plan.reg_len,
                pexp: plan.node_count(),
                ev,
                log: capacity * stride,
                ctl: 2,
            },
            go: Fits {
                sizes: self.shape,
                key: launch.key,
                deals: launch.deals,
                capacity: launch.capacity,
                stride: stride as u32,
                _proven: (),
            },
        })
    }
}

/// A launch that may go once its buffers are known to be long enough.
#[derive(Debug)]
pub(super) struct Admitted {
    /// What the kernel reads and writes, in words.
    pub need: Buffers,
    go: Fits,
}

impl Admitted {
    /// The last step, on the lengths of the buffers as they were made.
    pub fn fits(self, have: &Buffers) -> Result<Fits, Error> {
        let n = &self.need;
        for (what, need, have) in [
            ("nodes", n.nodes, have.nodes),
            ("kids", n.kids, have.kids),
            ("ends", n.ends, have.ends),
            ("eq", n.eq, have.eq),
            ("combos", n.combos, have.combos),
            ("evtab", n.evtab, have.evtab),
            ("hashoff", n.hashoff, have.hashoff),
            ("regrets", n.regrets, have.regrets),
            ("pexp", n.pexp, have.pexp),
            ("ev", n.ev, have.ev),
            ("log", n.log, have.log),
            ("ctl", n.ctl, have.ctl),
        ] {
            if have < need {
                return bad(format!("the buffer `{what}` has {have} words of {need}"));
            }
        }
        Ok(self.go)
    }
}

/// The scalars of a launch that is proven: a backend launches with these, not with the plan's.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fits {
    pub sizes: Sizes,
    pub key: [u32; 2],
    pub deals: u32,
    pub capacity: u32,
    pub stride: u32,
    /// Private: only this module can make one.
    _proven: (),
}

#[cfg(test)]
mod tests;
