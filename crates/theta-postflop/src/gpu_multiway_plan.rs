//! **For two kernels**: `gpu_multiway.metal` (native Metal) and `gpu_multiway_cubecl.rs` (CubeCL). A rule both need goes here; a change to one
//! kernel is made in the other too, or refused there with the reason. `gpu_multiway_check` compares both with the CPU engine (`multiway`).
//!
//! The 3-player GPU solve's host plan, backend-free (compiled on every platform; Metal: `gpu_multiway`, CubeCL: the
//! same tables and pass order): the `multiway::Game` tree flattened breadth-first into flat tables, the reach-row and
//! value-slot layout, the per-depth work lists, the terminals' payoff-by-class tables, the per-river hand tables the
//! terminal kernel walks, the kernels' parameters ([`Params`]) and the order of the passes ([`iterate`], [`values_one`])
//! every backend runs through the [`Dispatch`] trait. Design: docs/design/gpu_multiway_2026-12-21.md; results:
//! results/gpu_3way_2026-12-21/README.md. The reference kernels are `gpu_multiway.metal`.
//!
//! - **Rows**: node `v`'s reach row of player `q` starts at `rr[v * 3 + q]` (floats into one reach buffer of
//!   `reach_len`): new at the root, for the acting player below a decision, for every player below a chance card,
//!   shared otherwise. `nz[v * 3 + q]` (a u32 per entry, written by `down` at the row's owner `v`): the row has a nonzero
//!   entry; readers find a node's flags through `nzi`. A value row
//!   (the traverser's hands) at `vs[v]` (one value buffer of `value_len`: two depths alternate, a depth's values are
//!   read only by the depth above). Regrets, strategy sums and the current strategy of decision `v` at `soff[v]`,
//!   `[action * hands + hand]` (`state_len` floats each).
//! - **Terminal tables** (one per terminal in flight, `term_table_floats` + `total_floats` each; values of `words()`
//!   floats: double-float hi, lo with `df`): `ctxs[cx * 3 + p]` =
//!   (first group strength in `gstr`, groups, first hand in `hg`, first of the 54 segment bounds in `sego`) for river
//!   context `cx` (`tctx` per terminal; the last context is the folds': every strength 0); `seg` entries
//!   `hand | strength << 16`, each card's hands (card 52: all) in strength order; `cstr[cx * 1326 + combo]`
//!   strengths; `utab[(pay * 3 + trav) * 10 ..]` the traverser's payoff by the opponents' classes (weaker, tied,
//!   stronger; `[x * 3 + z]`, then the largest |payoff|).
//! - **Payoffs that depend on who beats whom among the opponents** (ICM, bounties, FGS): `utab` holds the part by class
//!   ([`split_payoff`]) and `ptab[(pay * 3 + trav) * 5 ..]` what the ordered pairs of opponents' hands add; the terminals
//!   that have such a part for a traverser are in the lists `pair`, and `Dispatch::pairs` adds it to the value rows `term`
//!   and `term3` wrote (results/3way_icm_gpu_2026-12-24). Chip EV has none: the same passes, kernels and buffers as before.

use crate::cards::Card;
use crate::multiway::payoff::code_of;
use crate::multiway::showdown::Route;
use crate::multiway::solver::{Algorithm, Game};
use crate::multiway::tree::{ActionNode, Node};

/// Every index of the kernels in range, before the first launch.
#[cfg(any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl"))]
pub(crate) mod bounds;
pub mod locks;

pub const ACTION: u32 = 0;
pub const CHANCE: u32 = 1;
pub const TERM: u32 = 2;
pub const NONE: u32 = u32::MAX;
pub const NO16: u16 = u16::MAX;
/// Lanes of the terminal kernel's table walk: 53 cards (52 = all) x (j, k, j x k).
pub const TABLE_LANES: usize = 159;

/// One river context's tables for one player.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CtxEntry {
    pub goff: u32,
    pub ng: u32,
    pub hgoff: u32,
    pub segoff: u32,
}

/// The kernels' parameters (the shader's `P`; `repr(C)`, 16 four-byte fields).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    /// First entry of the dispatch in its list, entries.
    pub lo: u32,
    pub count: u32,
    pub trav: u32,
    /// `down` / `rm`: the player whose rows / strategies changed (3: all).
    pub only: u32,
    pub maxn: u32,
    pub n0: u32,
    pub n1: u32,
    pub n2: u32,
    /// Discounts of positive and negative regrets, of the strategy sums.
    pub pos: f32,
    pub neg: f32,
    pub gamma: f32,
    /// CFR+: regrets floored at 0.
    pub plus: u32,
    /// Strategy sums kept (not the last iterate).
    pub sums: u32,
    /// Terminal values under `snap x largest |payoff| x both opponents' masses` are set to 0 (exact ties for blocked
    /// hands, as the CPU's 1e-12 snap at f64).
    pub snap: f32,
    /// Entries per kind of a terminal table (`Plan3::tabg`).
    pub tabg: u32,
    /// `up`: 0 CFR (update the traverser's regrets and sums), 1 the strategy's value, 2 the best response.
    pub mode: u32,
}

impl Params {
    /// The fields as the shader's 32-bit words, in order. (Every field is named, so a new one cannot be left out.)
    pub fn words(&self) -> [u32; 16] {
        let Params { lo, count, trav, only, maxn, n0, n1, n2, pos, neg, gamma, plus, sums, snap, tabg, mode } = *self;
        [lo, count, trav, only, maxn, n0, n1, n2, pos.to_bits(), neg.to_bits(), gamma.to_bits(), plus, sums, snap.to_bits(), tabg, mode]
    }
}

/// Most bytes of the terminals' own value rows (`Plan3::fused`; results/gpu_speed_2026-12-24). A terminal's values depend
/// on the reaches only, so all of them can run side by side; on a river the wait for each depth's few was most of an
/// iteration. A flop's terminals fill the GPU depth by depth already, and their rows would take gigabytes.
const FUSED_BYTES: u64 = 128 << 20;

/// The default `Params::snap` (f32 noise of the terminal sums; results/gpu_3way_2026-12-21).
pub const SNAP: f32 = 2e-7;

/// The flattened game (see the module comment).
#[derive(Debug, Default)]
pub struct Plan3 {
    /// Hands per player.
    pub n: [u32; 3],
    pub maxn: u32,
    pub nodes: u32,
    pub kind: Vec<u32>,
    pub player: Vec<u32>,
    pub par: Vec<u32>,
    /// Action index below a decision, the card below a chance node.
    pub edge: Vec<u32>,
    pub fc: Vec<u32>,
    pub nch: Vec<u32>,
    pub soff: Vec<u32>,
    pub rr: Vec<u32>,
    /// `nz` entry of node v's row of player q (`nzi[v * 3 + q]` = owner * 3 + q, the owner being the node where the
    /// row is new): readers look rows' flags up there, so a shared row's flag is never stale.
    pub nzi: Vec<u32>,
    pub vs: Vec<u32>,
    /// 1 / cards that can come, per chance node (0 elsewhere), as the CPU computes it.
    pub cf: Vec<f32>,
    /// A chance node's left-out isomorphic cards: `iso[ioff[v] .. ioff[v + 1]]`, each `child index | swap << 16`.
    pub ioff: Vec<u32>,
    pub iso: Vec<u32>,
    /// `perm[(player * 6 + swap) * maxn + hand]`: the hand with the suits swapped (NONE: not in the range). After
    /// those 18 rows, one row of `maxn` per set of suit twins (`tree::Twins`): the hand each hand copies (itself: none).
    pub perm: Vec<u32>,
    /// Each depth's node range.
    pub levels: Vec<(u32, u32)>,
    /// Work lists (node ids) as ranges into `list`, per depth: `down_q[q]` nodes whose row of q is new (`down_all`
    /// every node below the root), `up` decisions and chance nodes, `term` terminals.
    pub list: Vec<u32>,
    pub down_all: Vec<(u32, u32)>,
    pub down_q: [Vec<(u32, u32)>; 3],
    pub up: Vec<(u32, u32)>,
    pub term: Vec<(u32, u32)>,
    /// Per depth, the first list index of its terminals with three hands live (`term`'s range holds the folds and the
    /// two-hand showdowns first).
    pub term3: Vec<u32>,
    /// Every terminal of the tree (ranges into `list`: the folds and two-hand showdowns, then the ones with three hands
    /// live), when each has a value row of its own (`FUSED_BYTES`): a pass then values them all at once, before its walk
    /// up, instead of depth by depth.
    pub fused: Option<[(u32, u32); 2]>,
    /// Decisions: all, and by player (ranges into `list`).
    pub act_all: (u32, u32),
    pub act_q: [(u32, u32); 3],
    /// The decisions with suit twins to keep equal (`tree::Twins`; none on a tree without left-out cards), as `act_all`
    /// and `act_q`.
    pub tie_all: (u32, u32),
    pub tie_q: [(u32, u32); 3],
    /// The decisions with nodelocked hands, as `act_all` and `act_q`, and their entries ([`locks`]).
    pub hold_all: (u32, u32),
    pub hold_q: [(u32, u32); 3],
    /// Per player and depth, its locked decisions there (`Dispatch::hold_best`).
    pub hold_at: [Vec<(u32, u32)>; 3],
    pub locks: locks::Locks,
    /// Per entry of `list`: for terminals (in the `term` ranges) their payoff index and river context (0 elsewhere).
    /// In the `tie` ranges `tpay` is where the decision's row of twins starts in `perm`, in the `hold` ranges where its
    /// entry starts in `locks.table`.
    pub tpay: Vec<u32>,
    pub tctx: Vec<u32>,
    /// Bunching (`multiway::bunching`, the marginal model; both empty without it). `mq`: per distinct terminal board a
    /// block of `n0 + n1 + n2 + 1` floats, every player's hand weights `rho(B + h) / rho(B)` (0 for a hand touching the
    /// board), then `rho(B)`. `tbd`: per entry of `list`, a terminal's block number (0 elsewhere). A terminal weights
    /// the opponents' reaches by their hands' weights and the traverser's values by its own and `rho(B)`.
    pub tbd: Vec<u32>,
    pub mq: Vec<f32>,
    pub utab: Vec<f32>,
    pub ctxs: Vec<CtxEntry>,
    pub gstr: Vec<u16>,
    pub hg: Vec<u16>,
    pub seg: Vec<u32>,
    pub sego: Vec<u32>,
    /// Per context (`cx`), traverser `i` and opponent `o`, from `rofs[cx * 9 + i * 3 + o]`: for each strength group g
    /// of i and card y < 52 (`g * 52 + y`), where i's strength falls among o's hands holding y (positions in that card
    /// segment): the first hand at it or above | the first above it << 8. Static, so a terminal looks its classes up
    /// instead of searching.
    pub rank: Vec<u16>,
    pub rofs: Vec<u32>,
    pub cstr: Vec<u16>,
    /// Every player's hands' combos (player q's from `hoff(q)`), each combo's hand index per player (`[q * 1326 +
    /// combo]`, NO16: none), each combo's cards (`lo | hi << 8`).
    pub hcombo: Vec<u16>,
    pub cidx: Vec<u16>,
    pub cc: Vec<u16>,
    /// Entries per kind (j, k, j x k) of a terminal table: the longest run of one context and player's 53 card
    /// segments (`sego[segoff]..sego[segoff + 53]`), each entry the mass of the segment's hands before it.
    pub tabg: u32,
    pub reach_len: u64,
    pub value_len: u64,
    pub state_len: u64,
    /// Root rows (copied into the reach buffer): `init[q]` at `rr[q]`; and the root's `nz`.
    pub init: Vec<Vec<f32>>,
    /// Decisions in flattening order (the write-back's order, breadth-first as `walk_decisions`).
    pub decisions: Vec<u32>,
    /// Whether the game keeps strategy sums (not the low-memory last iterate).
    pub sums: bool,
    pub algorithm: Option<Algorithm>,
    /// The terminal kernel's sums in double-float (two f32 per value; the default) rather than compensated f32.
    pub df: bool,
    /// Per traverser and depth, the terminals (ranges into `list`) whose payoff for that traverser depends on the
    /// opponents' order (`split_payoff`).
    pub pair: [Vec<(u32, u32)>; 3],
    /// `[(pay * 3 + trav) * PAIR_WORDS ..]`: `split_payoff`'s second part.
    pub ptab: Vec<f32>,
}

impl Plan3 {
    pub fn hoff(&self, q: usize) -> usize {
        self.n[..q].iter().map(|&x| x as usize).sum()
    }

    /// Floats of one board's block in `mq`.
    pub fn mq_block(&self) -> usize {
        self.n.iter().map(|&x| x as usize).sum::<usize>() + 1
    }

    /// Floats per value of the terminal tables (2 in double-float).
    pub fn words(&self) -> usize {
        if self.df {
            2
        } else {
            1
        }
    }

    /// Floats of one terminal table (per terminal in flight), not counting the 159 totals (`total_floats`).
    pub fn term_table_floats(&self) -> usize {
        self.tabg as usize * 3 * self.words()
    }

    /// Floats of one terminal's 159 totals.
    pub fn total_floats(&self) -> usize {
        TABLE_LANES * self.words()
    }

    /// The largest number of terminals `Dispatch::pairs` can get at once (0: chip EV, it is never called).
    pub fn pair_terminals(&self) -> u32 {
        self.pair.iter().flatten().map(|&(a, b)| b - a).max().unwrap_or(0)
    }

    /// The list entry of node `v` in traverser `trav`'s `pair` lists (tests: one terminal alone).
    pub fn pair_entry(&self, v: u32, trav: u32) -> Option<u32> {
        self.pair[trav as usize].iter().flat_map(|&(a, b)| a..b).find(|&i| self.list[i as usize] == v)
    }

    /// Base parameters of a pass.
    pub fn params(&self, trav: u32) -> Params {
        Params {
            trav,
            only: 3,
            maxn: self.maxn,
            n0: self.n[0],
            n1: self.n[1],
            n2: self.n[2],
            sums: self.sums as u32,
            snap: SNAP,
            tabg: self.tabg,
            ..Default::default()
        }
    }

    /// The root's `nz` entries.
    pub fn root_nz(&self) -> [u32; 3] {
        std::array::from_fn(|q| self.init[q].iter().any(|&x| x != 0.0) as u32)
    }

    /// Bytes of the GPU buffers this plan needs with `slots` terminal tables in flight.
    pub fn bytes(&self, slots: usize) -> u64 {
        let f = 4u64;
        let state = self.state_len * f * if self.sums { 3 } else { 2 };
        let rows = (self.reach_len + self.value_len) * f;
        let nodes = self.nodes as u64 * 4 * 18 + self.list.len() as u64 * 12;
        let tables = (self.seg.len() + self.sego.len() + self.ctxs.len() * 4) as u64 * 4
            + (self.gstr.len() + self.hg.len() + self.cstr.len() + self.rank.len()) as u64 * 2
            + self.rofs.len() as u64 * 4
            + (self.perm.len() + self.tbd.len() + self.mq.len() + self.locks.table.len()) as u64 * 4;
        let scratch = slots as u64 * (self.term_table_floats() + self.total_floats()) as u64 * f;
        state + rows + nodes + tables + scratch
    }
}

/// Why `auto` keeps a game with nodelocks on the CPU (`None`: it has none): its measurements are of games without
/// (`gpu_multiway_route::auto_min_decisions`). **`gpu_multiway_route::solve` does not ask it**: a caller with `Device::Auto` asks first
/// (theta-api `postflop/multiway.rs`, the only one), until `theta tune` measures locked games as a class of their own.
pub fn auto_declines_locks(game: &Game) -> Option<String> {
    let mut locked = false;
    walk_decisions(&game.root, &mut |a| locked |= a.lock.is_some());
    locked.then(|| "auto: 3-way solves with nodelocks are not measured on the GPU yet (device gpu runs them there)".into())
}

/// Why the GPU does not take this game (`None`: it does). The CPU solves the others (`run.device_note`).
pub fn unsupported(game: &Game) -> Option<String> {
    let ctx = &game.ctx;
    if ctx.n != 3 {
        return Some(format!("{} players: the 3-way GPU kernel has 3 (2 and 4 run on the CPU)", ctx.n));
    }
    if ctx.kind != crate::multiway::showdown::Kind::Fast {
        return Some(format!("evaluator {:?} runs on the CPU", ctx.kind));
    }
    match game.algorithm {
        Algorithm::Dcfr | Algorithm::DcfrG3 | Algorithm::DcfrG4 | Algorithm::DcfrPf | Algorithm::CfrPlus | Algorithm::Linear | Algorithm::Vanilla | Algorithm::DcfrPlus => {}
        a => return Some(format!("algorithm {a:?} runs on the CPU (the 3-way GPU kernel has the non-predictive schedules)")),
    }
    if game.hold_from.is_some() {
        return Some("regrets kept whole from an iteration on (hold_from) run on the CPU".into());
    }
    if ctx.hands.iter().any(|h| h.is_empty() || h.len() > 1326) {
        return Some("a player without hands".into());
    }
    let mut why = None;
    fn walk(n: &Node, why: &mut Option<String>) {
        if why.is_some() {
            return;
        }
        match n {
            Node::Action(a) => {
                if !a.pred.is_empty() || !a.acc.is_empty() {
                    *why = Some("predictive CFR state runs on the CPU".into());
                }
                a.children.iter().for_each(|c| walk(c, why));
            }
            Node::Chance(c) => c.children.iter().for_each(|c| walk(c, why)),
            Node::Terminal(_) => {}
        }
    }
    walk(&game.root, &mut why);
    why
}

/// The traverser's payoff by the classes of opponents j, k (the players other than `trav`, in order) relative to its
/// hand, as the CPU's `payoff_by_class`, then the largest |payoff|.
pub fn by_class(table: &[f32], folded: &[bool], trav: usize) -> [f32; 10] {
    let opp: Vec<usize> = (0..3).filter(|&p| p != trav).collect();
    let me = if folded[trav] { None } else { Some(2u32) };
    let rep = [1u32, 2, 3];
    let mut u = [0f32; 10];
    for x in 0..3 {
        for z in 0..3 {
            let mut s = [None; 3];
            s[trav] = me;
            s[opp[0]] = (!folded[opp[0]]).then_some(rep[x]);
            s[opp[1]] = (!folded[opp[1]]).then_some(rep[z]);
            u[x * 3 + z] = table[code_of(&s) * 3 + trav];
        }
    }
    u[9] = u[..9].iter().fold(0f32, |m, x| m.max(x.abs()));
    u
}

/// Entries of `ptab` per (payoff, traverser).
pub const PAIR_WORDS: usize = 5;

/// Whether the traverser's payoff depends on who beats whom among its opponents (the CPU's `semi` and `folded_showdown`
/// evaluators; `Terminal::separable`): ICM, bounties, FGS.
pub fn needs_pairs(game: &Game, pay: usize, trav: usize) -> bool {
    matches!(game.ctx.routes[pay * 3 + trav], Route::Semi { .. } | Route::Folded { .. } | Route::General)
}

/// Whether any terminal of the game has such a payoff (`auto` keeps those games on the CPU, `gpu_multiway_route`).
pub fn any_pairs(game: &Game) -> bool {
    (0..game.ctx.payoffs.len()).any(|pay| (0..3).any(|trav| needs_pairs(game, pay, trav)))
}

/// Any payoff of the traverser as a part by class (`by_class`'s layout, for `term` and `term3`) plus four weights on the
/// masses of ordered pairs of opponents' hands (b of the first opponent, c of the second, disjoint and avoiding h):
///
///   payoff(h, b, c) = u[class b][class c] + w[0] [c < b < h] + w[1] [c = b < h] + w[2] [c < b] + w[3] [c = b]
///
/// The order of b and c matters only when both are on the same side of h, or when the traverser has folded. With a and b
/// both stronger than h ("WW") written as every pair, less those both weaker ("LL"), less the cells between, whose
/// payoffs absorb the difference, no mass of WW is needed (the CPU's `semi`). `w[4]` is the largest |weight or cell|,
/// for the snap of the sum; `u[9]` is 0 so that the class part is not snapped alone.
pub fn split_payoff(table: &[f32], folded: &[bool], trav: usize) -> ([f32; 10], [f32; PAIR_WORDS]) {
    let opp: Vec<usize> = (0..3).filter(|&p| p != trav).collect();
    let at = |b: u32, c: u32| -> f64 {
        let mut s = [None; 3];
        s[trav] = (!folded[trav]).then_some(3);
        s[opp[0]] = (!folded[opp[0]]).then_some(b);
        s[opp[1]] = (!folded[opp[1]]).then_some(c);
        table[code_of(&s) * 3 + trav] as f64
    };
    let (mut u, w);
    if folded[trav] {
        // Only the opponents' order: the payoff for b < c, and what b > c and b = c add to it.
        u = [[at(1, 2); 3]; 3];
        w = [0.0, 0.0, at(2, 1) - at(1, 2), at(1, 1) - at(1, 2)];
    } else {
        // h is 3; one opponent weaker 1, tied 3, stronger 5; both on one side: 1 and 2, 4 and 5 (b < c in the cell).
        let rep = [1, 3, 5];
        u = std::array::from_fn(|x| {
            std::array::from_fn(|z| match (x, z) {
                (0, 0) => at(1, 2),
                (2, 2) => at(4, 5),
                _ => at(rep[x], rep[z]),
            })
        });
        let (ll_gt, ll_eq) = (at(2, 1) - u[0][0], at(1, 1) - u[0][0]);
        let (ww_gt, ww_eq) = (at(5, 4) - u[2][2], at(4, 4) - u[2][2]);
        u[2][0] -= ww_gt;
        u[2][1] -= ww_gt;
        u[1][0] -= ww_gt;
        u[1][1] -= ww_eq;
        w = [ll_gt - ww_gt, ll_eq - ww_eq, ww_gt, ww_eq];
    }
    let top = u.iter().flatten().chain(&w).fold(0f64, |m, x| m.max(x.abs()));
    let mut cells = [0f32; 10];
    for (c, x) in cells.iter_mut().zip(u.iter().flatten()) {
        *c = *x as f32;
    }
    (cells, [w[0] as f32, w[1] as f32, w[2] as f32, w[3] as f32, top as f32])
}

/// The discount schedule of iteration `t` (1-based), exactly as the CPU's `Game::iterate` computes it in f32:
/// (positive regrets, negative regrets, strategy sums, CFR+ floor).
pub fn discounts(alg: Algorithm, t: u32) -> (f32, f32, f32, bool) {
    let tf = t as f32;
    let ta = {
        let x = (tf - 1.0).max(0.0);
        x * x.sqrt()
    };
    let lin = (tf - 1.0) / tf;
    match alg {
        Algorithm::Dcfr => (ta / (ta + 1.0), 0.5, lin * lin, false),
        Algorithm::DcfrG3 => (ta / (ta + 1.0), 0.5, lin * lin * lin, false),
        Algorithm::DcfrG4 => (ta / (ta + 1.0), 0.5, lin * lin * lin * lin, false),
        Algorithm::DcfrPf => {
            let c = t - 1;
            let base4 = if c == 0 { 0 } else { 1u32 << ((31 - c.leading_zeros()) & !1) };
            let tg = (c - base4) as f32;
            let g = tg / (tg + 1.0);
            (ta / (ta + 1.0), 0.5, g * g * g, false)
        }
        Algorithm::CfrPlus => (1.0, 1.0, lin, true),
        Algorithm::Linear => (lin, lin, lin, false),
        Algorithm::DcfrPlus => (ta / (ta + 1.0), 0.0, lin * lin * lin * lin, true),
        _ => (1.0, 1.0, 1.0, false),
    }
}

/// Flatten `game` (which `unsupported` accepted).
pub fn build(game: &Game) -> Result<Plan3, String> {
    // Faster on CUDA and on Metal (M3 Pro: a river 3.6x, a turn 1.13x; results/gpu_speed_2026-12-24). `THETA_GPU3_FUSE=0`: by depth.
    build_with(game, std::env::var("THETA_GPU3_FUSE").map_or(true, |v| v != "0"))
}

/// What a solve keeps on native Metal beside the plan: terminal tables a launch keeps in flight, terminals of one `pairs` launch
/// (tournament payoffs), the floats of the table buffer both use, and the bytes of every buffer together.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) struct Room {
    pub slots: u32,
    pub pair_slots: u32,
    pub tab_floats: usize,
    pub need: u64,
}

#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
impl Plan3 {
    /// Floats of one table of Metal's `pairs`: four prefix tables, 212 totals, four values per hand (the shader's layout).
    pub(crate) fn pair_table_floats(&self) -> usize {
        (4 * self.tabg as usize + 212 + 4 * self.maxn as usize) * self.words()
    }

    /// The room for this plan with at most `scratch` bytes of tables in flight.
    pub(crate) fn room(&self, scratch: usize) -> Room {
        let per_slot = ((self.term_table_floats() + self.total_floats()) * 4).max(1);
        let terms = self.term.iter().chain(self.fused.iter().flatten()).map(|&(a, b)| b - a).max().unwrap_or(1).max(1) as usize;
        let slots = (scratch / per_slot).clamp(1, terms).min(65535) as u32;
        let pair_floats = self.pair_table_floats();
        let pair_slots = (scratch / (pair_floats * 4)).max(1).min(self.pair_terminals() as usize).min(65535) as u32;
        let own = slots as usize * self.term_table_floats();
        let tab_floats = own.max(pair_slots as usize * pair_floats).max(1);
        Room { slots, pair_slots, tab_floats, need: self.bytes(slots as usize) + 4 * (tab_floats - own) as u64 }
    }
}

/// Why a solve of `need` bytes is refused on a GPU that holds `working_set`.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn too_large(need: u64, working_set: u64) -> String {
    format!("the 3-way GPU solve needs {} MB of GPU memory, over half the GPU's working set ({} MB)", need >> 20, working_set >> 20)
}

/// `build` for a GPU that holds `working_set` bytes, of which a solve takes at most half ([`Plan3::room`]). Terminals at once take
/// more memory (a turn: 396 against 209 MB): a tree too large for that is planned depth by depth before it is refused.
#[cfg_attr(not(all(feature = "gpu", target_os = "macos")), allow(dead_code))]
pub(crate) fn build_within(game: &Game, df: bool, scratch: usize, working_set: u64) -> Result<Plan3, String> {
    let with = |mut p: Plan3| {
        p.df = df;
        let need = p.room(scratch).need;
        (p, need)
    };
    let (mut p, mut need) = with(build(game)?);
    if need > working_set / 2 && p.fused.is_some() {
        (p, need) = with(build_with(game, false)?);
    }
    if need > working_set / 2 {
        return Err(too_large(need, working_set));
    }
    Ok(p)
}

/// `build`, with the terminals of a pass valued at once where their rows fit ([`Plan3::fused`]) or always by depth.
pub fn build_with(game: &Game, fuse: bool) -> Result<Plan3, String> {
    if let Some(why) = unsupported(game) {
        return Err(why);
    }
    let ctx = &game.ctx;
    let n = [ctx.hands[0].len() as u32, ctx.hands[1].len() as u32, ctx.hands[2].len() as u32];
    let maxn = *n.iter().max().unwrap();
    let mut p = Plan3 { n, maxn, sums: !game.last_iterate, algorithm: Some(game.algorithm), df: true, ..Default::default() };
    // Breadth-first: (node, parent, edge, depth, board).
    let mut queue: std::collections::VecDeque<(&Node, u32, u32, u32, u64)> = std::collections::VecDeque::new();
    queue.push_back((&game.root, NONE, 0, 0, ctx.board_mask));
    let mut pushed = 1u64;
    let mut reach_len = 0u64;
    let mut state_len = 0u64;
    let mut depth_of: Vec<u32> = vec![];
    let mut tinfo: Vec<(u32, u32)> = vec![];
    // Bunching: each terminal node's block in `mq`, by board.
    let mut tboard: Vec<u32> = vec![];
    let mut blocks: std::collections::HashMap<u64, u32> = Default::default();
    // The distinct sets of suit twins, and each decision's (NONE: none).
    let mut sets: Vec<&crate::multiway::tree::Twins> = vec![];
    let mut set_of: Vec<u32> = vec![];
    let mut v = 0u32;
    let too_big = |what: &str| format!("the 3-way GPU plan's {what} pass 2^32 entries");
    while let Some((node, par, edge, depth, board)) = queue.pop_front() {
        p.par.push(par);
        p.edge.push(edge);
        depth_of.push(depth);
        p.ioff.push(p.iso.len() as u32);
        let mut rr = [0u32; 3];
        let mut nzi = [0u32; 3];
        let fresh: [bool; 3] = if par == NONE {
            [true; 3]
        } else {
            let pu = par as usize;
            rr.copy_from_slice(&p.rr[pu * 3..pu * 3 + 3]);
            nzi.copy_from_slice(&p.nzi[pu * 3..pu * 3 + 3]);
            if p.kind[pu] == ACTION {
                std::array::from_fn(|q| q as u32 == p.player[pu])
            } else {
                [true; 3]
            }
        };
        for q in 0..3 {
            if fresh[q] {
                rr[q] = reach_len as u32;
                nzi[q] = v * 3 + q as u32;
                reach_len += n[q] as u64;
            }
        }
        if reach_len > u32::MAX as u64 {
            return Err(too_big("reach rows"));
        }
        p.rr.extend_from_slice(&rr);
        p.nzi.extend_from_slice(&nzi);
        let (mut pay, mut cx, mut bd) = (0, 0, 0);
        set_of.push(NONE);
        match node {
            Node::Action(a) => {
                if let Some(t) = &a.twins {
                    let k = sets.iter().position(|s| std::ptr::eq(*s, &**t)).unwrap_or_else(|| {
                        sets.push(t);
                        sets.len() - 1
                    });
                    set_of[v as usize] = k as u32;
                }
                p.kind.push(ACTION);
                p.player.push(a.player as u32);
                p.fc.push(pushed as u32);
                p.nch.push(a.children.len() as u32);
                p.soff.push(state_len as u32);
                p.cf.push(0.0);
                state_len += (a.actions.len() * ctx.hands[a.player].len()) as u64;
                if state_len > u32::MAX as u64 {
                    return Err(too_big("regrets"));
                }
                p.locks.add(v, a)?;
                p.decisions.push(v);
                for (i, c) in a.children.iter().enumerate() {
                    queue.push_back((c, v, i as u32, depth + 1, board));
                    pushed += 1;
                }
            }
            Node::Chance(c) => {
                p.kind.push(CHANCE);
                p.player.push(NONE);
                p.fc.push(pushed as u32);
                p.nch.push(c.children.len() as u32);
                p.soff.push(NONE);
                p.cf.push(1.0 / (52 - board.count_ones() as usize - 2 * ctx.n) as f32);
                for &(_, i, sw) in c.iso.iter() {
                    p.iso.push(i | (sw as u32) << 16);
                }
                for (child, &card) in c.children.iter().zip(c.cards.iter()) {
                    let card: Card = card;
                    queue.push_back((child, v, card as u32, depth + 1, board | 1 << card));
                    pushed += 1;
                }
            }
            Node::Terminal(t) => {
                p.kind.push(TERM);
                p.player.push(NONE);
                p.fc.push(NONE);
                p.nch.push(0);
                p.soff.push(NONE);
                p.cf.push(0.0);
                pay = t.pay;
                cx = if t.river == u32::MAX { ctx.rivers.len() as u32 } else { t.river };
                if let Some(w) = ctx.bunching.as_deref() {
                    let next = blocks.len() as u32;
                    bd = *blocks.entry(board).or_insert(next);
                    if bd == next {
                        let b = w.boards.get(&board).ok_or("bunching weights missing for a board of the game")?;
                        p.mq.extend(b.q.iter().flatten());
                        p.mq.push(b.rb as f32);
                    }
                }
            }
        }
        tinfo.push((pay, cx));
        tboard.push(bd);
        if pushed > u32::MAX as u64 {
            return Err(too_big("nodes"));
        }
        v += 1;
    }
    p.ioff.push(p.iso.len() as u32);
    p.nodes = v;
    p.reach_len = reach_len;
    p.state_len = state_len;
    // Depth ranges (breadth-first: depths are contiguous and in order).
    let maxd = *depth_of.iter().max().unwrap_or(&0) as usize;
    p.levels = vec![(u32::MAX, 0); maxd + 1];
    for (i, &d) in depth_of.iter().enumerate() {
        let l = &mut p.levels[d as usize];
        l.0 = l.0.min(i as u32);
        l.1 = i as u32 + 1;
    }
    // Value slots: two alternating regions of the widest depth.
    let widest = p.levels.iter().map(|&(a, b)| b - a).max().unwrap_or(1) as u64;
    p.value_len = 2 * widest * maxn as u64;
    if p.value_len > u32::MAX as u64 {
        return Err(too_big("value rows"));
    }
    p.vs = (0..p.nodes as usize)
        .map(|i| {
            let d = depth_of[i] as usize;
            (((d & 1) as u64 * widest + (i as u64 - p.levels[d].0 as u64)) * maxn as u64) as u32
        })
        .collect();
    // Work lists.
    fn range(list: &mut Vec<u32>, ids: impl Iterator<Item = u32>) -> (u32, u32) {
        let lo = list.len() as u32;
        list.extend(ids);
        (lo, list.len() as u32)
    }
    let mut list = vec![];
    for d in 0..=maxd {
        let (lo, hi) = p.levels[d];
        let below = d > 0;
        p.down_all.push(range(&mut list, (lo..hi).filter(|_| below)));
        for q in 0..3u32 {
            let r = range(
                &mut list,
                (lo..hi).filter(|&i| {
                    below && {
                        let u = p.par[i as usize] as usize;
                        p.kind[u] == CHANCE || p.player[u] == q
                    }
                }),
            );
            p.down_q[q as usize].push(r);
        }
        p.up.push(range(&mut list, (lo..hi).filter(|&i| p.kind[i as usize] != TERM)));
        let live3 = |i: u32| ctx.folded[tinfo[i as usize].0 as usize].iter().all(|f| !f);
        let few = range(&mut list, (lo..hi).filter(|&i| p.kind[i as usize] == TERM && !live3(i)));
        let all = range(&mut list, (lo..hi).filter(|&i| p.kind[i as usize] == TERM && live3(i)));
        p.term.push((few.0, all.1));
        p.term3.push(all.0);
    }
    let terminals = p.kind.iter().filter(|&&k| k == TERM).count() as u64;
    let own_len = p.value_len + terminals * maxn as u64;
    if terminals * maxn as u64 * 4 <= FUSED_BYTES && own_len <= u32::MAX as u64 && fuse {
        let of = |full: bool| -> Vec<u32> {
            p.term.iter().zip(&p.term3).flat_map(|(&(lo, hi), &mid)| if full { mid..hi } else { lo..mid }).map(|i| list[i as usize]).collect()
        };
        let (few, all) = (of(false), of(true));
        for (i, &v) in few.iter().chain(&all).enumerate() {
            p.vs[v as usize] = (p.value_len + i as u64 * maxn as u64) as u32;
        }
        p.fused = Some([range(&mut list, few.into_iter()), range(&mut list, all.into_iter())]);
        p.value_len = own_len;
    }
    p.act_all = range(&mut list, p.decisions.iter().copied());
    for q in 0..3u32 {
        p.act_q[q as usize] = range(&mut list, p.decisions.iter().copied().filter(|&v| p.player[v as usize] == q));
    }
    let tied = |v: &u32| set_of[*v as usize] != NONE;
    p.tie_all = range(&mut list, p.decisions.iter().copied().filter(tied));
    for q in 0..3u32 {
        p.tie_q[q as usize] = range(&mut list, p.decisions.iter().copied().filter(|v| tied(v) && p.player[*v as usize] == q));
    }
    // (`locks.at` is in the order of the decisions.)
    p.hold_all = range(&mut list, p.locks.at.iter().map(|&(v, _)| v));
    for q in 0..3u32 {
        p.hold_q[q as usize] = range(&mut list, p.locks.at.iter().map(|&(v, _)| v).filter(|&v| p.player[v as usize] == q));
        for &(lo, hi) in &p.levels {
            p.hold_at[q as usize].push(range(&mut list, p.locks.at.iter().map(|&(v, _)| v).filter(|&v| (lo..hi).contains(&v) && p.player[v as usize] == q)));
        }
    }
    for d in 0..=maxd {
        for trav in 0..3 {
            let ids: Vec<u32> = (p.levels[d].0..p.levels[d].1)
                .filter(|&i| p.kind[i as usize] == TERM && needs_pairs(game, tinfo[i as usize].0 as usize, trav))
                .collect();
            p.pair[trav].push(range(&mut list, ids.into_iter()));
        }
    }
    p.tpay = list.iter().map(|&v| tinfo[v as usize].0).collect();
    for i in p.tie_all.0..p.tie_q[2].1 {
        p.tpay[i as usize] = (18 + set_of[list[i as usize] as usize]) * maxn;
    }
    let entry: std::collections::HashMap<u32, u32> = p.locks.at.iter().copied().collect();
    for (a, b) in p.hold_q.iter().chain(p.hold_at.iter().flatten()).copied().chain([p.hold_all]) {
        (a..b).for_each(|i| p.tpay[i as usize] = entry[&list[i as usize]]);
    }
    p.tctx = list.iter().map(|&v| tinfo[v as usize].1).collect();
    if ctx.bunching.is_some() {
        p.tbd = list.iter().map(|&v| tboard[v as usize]).collect();
    }
    p.list = list;
    for (pay, (table, folded)) in ctx.payoffs.iter().zip(&ctx.folded).enumerate() {
        for trav in 0..3 {
            let (cells, weights) =
                if needs_pairs(game, pay, trav) { split_payoff(table, folded, trav) } else { (by_class(table, folded, trav), [0.0; PAIR_WORDS]) };
            p.utab.extend_from_slice(&cells);
            p.ptab.extend_from_slice(&weights);
        }
    }
    // Hands.
    let cct = crate::multiway::showdown::combo_cards_table();
    p.cc = cct.iter().map(|&(a, b)| (a.min(b) as u16) | (a.max(b) as u16) << 8).collect();
    p.cidx = vec![NO16; 3 * 1326];
    for q in 0..3 {
        for (i, &c) in ctx.hands[q].iter().enumerate() {
            p.hcombo.push(c);
            p.cidx[q * 1326 + c as usize] = i as u16;
        }
    }
    p.perm = vec![NONE; 3 * 6 * maxn as usize];
    for q in 0..3 {
        for sw in 0..6 {
            if let Some(row) = ctx.perm[q].get(sw) {
                for (h, &x) in row.iter().enumerate() {
                    p.perm[(q * 6 + sw) * maxn as usize + h] = x;
                }
            }
        }
    }
    for t in sets {
        let at = p.perm.len();
        p.perm.extend(0..maxn);
        for &(h, from) in &t.0 {
            p.perm[at + h as usize] = from;
        }
    }
    // River contexts, then the folds' (every strength 0, the hands in their own order).
    let zero = vec![0u16; 1326];
    let nctx = ctx.rivers.len() + 1;
    for cx in 0..nctx {
        let (strength, order): (&[u16], &[Vec<u32>]) =
            if cx < ctx.rivers.len() { (&ctx.rivers[cx].strength, &ctx.rivers[cx].order) } else { (&zero, &ctx.natural) };
        p.cstr.extend_from_slice(&strength[..1326]);
        for (q, ord) in order.iter().enumerate().take(3) {
            let hands = &ctx.hands[q];
            let st = |h: u32| strength[hands[h as usize] as usize];
            let goff = p.gstr.len() as u32;
            let hgoff = p.hg.len() as u32;
            p.hg.resize(p.hg.len() + hands.len(), 0);
            let mut ng = 0u32;
            let mut last = None;
            for &h in ord {
                let s = st(h);
                if last != Some(s) {
                    p.gstr.push(s);
                    ng += 1;
                    last = Some(s);
                }
                p.hg[hgoff as usize + h as usize] = (ng - 1) as u16;
            }
            let segoff = p.sego.len() as u32;
            for y in 0..53u32 {
                p.sego.push(p.seg.len() as u32);
                for &h in ord {
                    let (a, b) = cct[hands[h as usize] as usize];
                    if y == 52 || a as u32 == y || b as u32 == y {
                        p.seg.push(h | (st(h) as u32) << 16);
                    }
                }
            }
            p.sego.push(p.seg.len() as u32);
            p.tabg = p.tabg.max(p.seg.len() as u32 - p.sego[segoff as usize]);
            p.ctxs.push(CtxEntry { goff, ng, hgoff, segoff });
        }
    }
    // Where each traverser strength group falls in each opponent card segment.
    for cx in 0..nctx {
        for i in 0..3 {
            let ci = p.ctxs[cx * 3 + i];
            for o in 0..3 {
                p.rofs.push(p.rank.len() as u32);
                if o == i {
                    continue;
                }
                let so = p.ctxs[cx * 3 + o].segoff as usize;
                let base = p.rank.len();
                p.rank.resize(base + ci.ng as usize * 52, 0);
                for y in 0..52 {
                    let seg = &p.seg[p.sego[so + y] as usize..p.sego[so + y + 1] as usize];
                    let (mut lo, mut hi) = (0usize, 0usize);
                    for g in 0..ci.ng as usize {
                        let s = p.gstr[ci.goff as usize + g] as u32;
                        while lo < seg.len() && seg[lo] >> 16 < s {
                            lo += 1;
                        }
                        hi = hi.max(lo);
                        while hi < seg.len() && seg[hi] >> 16 == s {
                            hi += 1;
                        }
                        p.rank[base + g * 52 + y] = lo as u16 | (hi as u16) << 8;
                    }
                }
            }
        }
    }
    if p.rank.len() > u32::MAX as usize {
        return Err(too_big("strength ranks"));
    }
    p.init = ctx.init.clone();
    one_class_payoffs(&p)?;
    Ok(p)
}

/// The kernels of terminals with at most two hands live (Metal's `term`, CubeCL's `term2`) read one opponent's class: every
/// payoff they get must depend on no more than one, exactly. Refused otherwise (the CPU solves) rather than solved wrong.
fn one_class_payoffs(p: &Plan3) -> Result<(), String> {
    for (&(lo, _), &mid) in p.term.iter().zip(&p.term3) {
        for i in lo..mid {
            let pay = p.tpay[i as usize] as usize;
            for trav in 0..3 {
                let u = &p.utab[(pay * 3 + trav) * 10..][..9];
                let by_j = (0..3).any(|z| u[z] != u[3 + z] || u[z] != u[6 + z]);
                let by_k = (0..3).any(|x| u[x * 3] != u[x * 3 + 1] || u[x * 3] != u[x * 3 + 2]);
                if by_j && by_k {
                    return Err(format!("payoff {pay} with at most two hands live depends on both opponents' hands"));
                }
            }
        }
    }
    Ok(())
}

/// `p.locks` filled again from the game as it is now ([`Solver3::relock`]).
pub fn locks_again(game: &Game, p: &Plan3) -> Result<locks::Locks, String> {
    p.locks.again(|f| {
        let mut k = 0usize;
        walk_decisions(&game.root, &mut |a| {
            f(p.decisions[k], a);
            k += 1;
        });
    })
}

/// Every decision's regrets and strategy sums (decoded from 16-bit storage), at the plan's `soff`.
pub fn gather_state(game: &Game, p: &Plan3, regrets: &mut [f32], sums: &mut [f32]) {
    let mut k = 0usize;
    walk_decisions(&game.root, &mut |a| {
        let o = p.soff[p.decisions[k] as usize] as usize;
        k += 1;
        let (r, s) = a.state();
        regrets[o..o + r.len()].copy_from_slice(&r);
        if !s.is_empty() && !sums.is_empty() {
            sums[o..o + s.len()].copy_from_slice(&s);
        }
    });
}

/// Write regrets and strategy sums back into the game (16-bit storage: encoded as the CPU does after an update).
pub fn scatter_state(game: &mut Game, p: &Plan3, regrets: &[f32], sums: &[f32]) {
    let mut k = 0usize;
    walk_decisions_mut(&mut game.root, &mut |a| {
        let o = p.soff[p.decisions[k] as usize] as usize;
        k += 1;
        a.update(|r, s| {
            let m = r.len();
            r.copy_from_slice(&regrets[o..o + m]);
            if !s.is_empty() && !sums.is_empty() {
                s.copy_from_slice(&sums[o..o + m]);
            }
        });
    });
}

/// Decisions in breadth-first order (the plan's).
pub fn walk_decisions(root: &Node, f: &mut dyn FnMut(&ActionNode)) {
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root);
    while let Some(n) = queue.pop_front() {
        match n {
            Node::Action(a) => {
                f(a);
                queue.extend(a.children.iter());
            }
            Node::Chance(c) => queue.extend(c.children.iter()),
            Node::Terminal(_) => {}
        }
    }
}

pub(crate) fn walk_decisions_mut(root: &mut Node, f: &mut dyn FnMut(&mut ActionNode)) {
    let mut queue = std::collections::VecDeque::new();
    queue.push_back(root);
    while let Some(n) = queue.pop_front() {
        match n {
            Node::Action(a) => {
                f(a);
                queue.extend(a.children.iter_mut());
            }
            Node::Chance(c) => queue.extend(c.children.iter_mut()),
            Node::Terminal(_) => {}
        }
    }
}

/// A player's per-deal value of its root value row, as the CPU's `per_deal` (`norm` = `Game::norm(p)`).
pub fn per_deal(game: &Game, norm: &[f64], p: usize, v: &[f32]) -> f64 {
    let init = &game.ctx.init[p];
    let total: f64 = norm.iter().zip(init).map(|(x, &w)| x * w as f64).sum();
    v.iter().zip(init).map(|(&x, &w)| x as f64 * w as f64).sum::<f64>() / total
}

/// What a backend dispatches. Each call encodes one kernel over the list entries `[p.lo, p.lo + p.count)` (of
/// `Plan3::list`); calls run in order (each sees the previous ones' writes). `term` is called with `count <=
/// slots()`, table slot = the entry's index in the call.
pub trait Dispatch {
    /// Terminal tables in flight.
    fn slots(&self) -> u32;
    /// Regret matching of decisions (one thread per decision and hand).
    fn rm(&mut self, p: &Params);
    /// The average strategy into the current-strategy rows (sums normalised; without sums the regret match).
    fn avg(&mut self, p: &Params);
    /// Suit twins' entries of the current-strategy rows made equal, after `rm` or `avg` (one thread per decision and
    /// hand; the entries are a `tie` range's). The CPU ties the stored rows (`ActionNode::tie`); here the regrets of a
    /// copied hand are never read, its reach and strategy sums come out equal, and `scatter_state` ties what goes back.
    fn tie(&mut self, p: &Params);
    /// Nodelocked hands' entries of the current-strategy rows replaced by the locked ones, after `rm` or `avg` and `tie` (one thread
    /// per decision and hand; the entries are a `hold` range's). Never called for a game without nodelocks, nor is `held`.
    fn hold(&mut self, p: &Params);
    /// After `up` of a best response: the traverser's locked decisions of one depth valued by their locked rows (one thread per
    /// decision and hand), which it adds to the counter of `held`.
    fn hold_best(&mut self, p: &Params);
    /// The proof ([`locks`]): adds what the locked hands' strategy rows hold to the backend's counter (one thread per decision),
    /// which its next wait compares with [`locks::Locks::expected`] ([`locks::proven`]).
    fn held(&mut self, p: &Params);
    /// Reach rows of one depth (one threadgroup per node).
    fn down(&mut self, p: &Params);
    /// Terminal values of one depth (one threadgroup per terminal).
    fn term(&mut self, p: &Params);
    /// The same for terminals with three hands live only (`term` is then called with the others: at most two hands
    /// live, whose payoff depends on at most one opponent's class). Default: one kernel takes both.
    fn term3(&mut self, p: &Params) {
        self.term(p)
    }
    /// What the order of the opponents' hands adds to the value rows of terminals `term` or `term3` has just written
    /// (`Plan3::pair`, `ptab`), for at most `pair_slots()` of them. Never called for chip EV.
    fn pairs(&mut self, p: &Params);
    /// Tables of `pairs` in flight.
    fn pair_slots(&self) -> u32;
    /// Values (and with mode 0 the updates) of one depth's decisions and chance nodes (one thread per node and hand).
    fn up(&mut self, p: &Params);
}

/// Where a solve is between passes: the iteration count and the player whose strategies changed since the current
/// strategy rows were matched (3: all, as on the first pass and after `values`).
#[derive(Clone, Copy, Debug)]
pub struct PassState {
    pub iteration: u32,
    pub changed: u32,
}

impl PassState {
    pub fn new(iteration: u32) -> PassState {
        PassState { iteration, changed: 3 }
    }
}

fn with(base: &Params, r: (u32, u32)) -> Params {
    Params { lo: r.0, count: r.1 - r.0, ..*base }
}

/// After the strategies of `only` (3: everyone's) were matched or averaged: the suit twins made equal, then the nodelocks put
/// on, in the CPU's order (`ActionNode::current_strategy`).
fn tie_and_hold(plan: &Plan3, d: &mut dyn Dispatch, base: &Params, only: u32) {
    let of = |all: (u32, u32), q: &[(u32, u32); 3]| if only == 3 { all } else { q[only as usize] };
    let r = of(plan.tie_all, &plan.tie_q);
    if r.1 > r.0 {
        d.tie(&with(base, r));
    }
    let r = of(plan.hold_all, &plan.hold_q);
    if r.1 > r.0 {
        d.hold(&with(base, r));
    }
}

/// The proof that the strategies the passes just read hold the nodelocks.
fn held(plan: &Plan3, d: &mut dyn Dispatch, base: &Params) {
    if !plan.locks.is_empty() {
        d.held(&with(base, plan.hold_all));
    }
}

/// `only`: the player whose rows go down (3: every player's; `None`: no row changed).
fn down_and_up(plan: &Plan3, d: &mut dyn Dispatch, base: &Params, only: Option<u32>) {
    if let Some(only) = only {
        let downs = if only == 3 { &plan.down_all } else { &plan.down_q[only as usize] };
        let pd = Params { only, ..*base };
        for &r in downs.iter().skip(1) {
            if r.1 > r.0 {
                d.down(&with(&pd, r));
            }
        }
    }
    let slots = d.slots().max(1);
    let terminals = |d: &mut dyn Dispatch, full: bool, (mut at, end): (u32, u32)| {
        while at < end {
            let c = (end - at).min(slots);
            let p = with(base, (at, at + c));
            if full {
                d.term3(&p)
            } else {
                d.term(&p)
            }
            at += c;
        }
    };
    if let Some([few, all]) = plan.fused {
        terminals(d, false, few);
        terminals(d, true, all);
    }
    for depth in (0..plan.levels.len()).rev() {
        let ((lo, hi), mid) = (plan.term[depth], plan.term3[depth]);
        if plan.fused.is_none() {
            terminals(d, false, (lo, mid));
            terminals(d, true, (mid, hi));
        }
        let (mut at, end) = plan.pair[base.trav as usize][depth];
        while at < end {
            let c = (end - at).min(d.pair_slots().max(1));
            d.pairs(&with(base, (at, at + c)));
            at += c;
        }
        let r = plan.up[depth];
        if r.1 > r.0 {
            d.up(&with(base, r));
        }
        // (No lock: no list has an entry.)
        let r = plan.hold_at[base.trav as usize][depth];
        if base.mode == 2 && r.1 > r.0 {
            d.hold_best(&with(base, r));
        }
    }
}

/// One iteration (the CPU's `Game::iterate`): for each traverser 0, 1, 2: regret matching of the player whose
/// regrets changed (every decision when `s.changed` is 3), that player's reach rows down depth by depth, then from the
/// deepest depth up: the depth's terminals (in batches of `slots`), its decisions and chance nodes (mode 0).
pub fn iterate(plan: &Plan3, d: &mut dyn Dispatch, s: &mut PassState) {
    s.iteration += 1;
    let (pos, neg, gamma, plus) = discounts(plan.algorithm.unwrap_or(Algorithm::Dcfr), s.iteration);
    for trav in 0..3u32 {
        let base = Params { pos, neg, gamma, plus: plus as u32, mode: 0, ..plan.params(trav) };
        let only = s.changed;
        let acts = if only == 3 { plan.act_all } else { plan.act_q[only as usize] };
        if acts.1 > acts.0 {
            d.rm(&with(&base, acts));
        }
        tie_and_hold(plan, d, &base, only);
        down_and_up(plan, d, &base, Some(only));
        s.changed = trav;
    }
    // Every player's rows are still the ones the passes above read.
    held(plan, d, &plan.params(2));
}

/// Traverser `trav`'s pass of the values of the average strategies (`mode` 1) or of its best response to the others'
/// average strategies (`mode` 2). The pass of traverser 0 first puts the average strategy into the current-strategy
/// rows and every reach row down; the others reuse them, so call 0, 1, 2 in order with nothing between. Afterwards the
/// root's value row (`vs[0]`, the traverser's hands) holds the values; `s.changed` is 3 (the next iteration matches
/// every decision again).
pub fn values_one(plan: &Plan3, d: &mut dyn Dispatch, s: &mut PassState, mode: u32, trav: u32) {
    let base = Params { mode, ..plan.params(trav) };
    if trav == 0 {
        d.avg(&with(&base, plan.act_all));
        tie_and_hold(plan, d, &base, 3);
    }
    down_and_up(plan, d, &base, (trav == 0).then_some(3));
    held(plan, d, &base);
    s.changed = 3;
}

/// A 3-player GPU backend's solve, as the shared loops ([`run`], [`solve_to`]) drive it (Metal: `GpuMultiway`,
/// CubeCL: its own). Every call may fail (a launch, a lost device); the loops pass the error up.
pub trait Solver3 {
    /// Iterations done (the game's count when built, plus `iterate`'s).
    fn iteration(&self) -> u32;
    /// `count` iterations (each: three traverser passes, as `Game::iterate`).
    fn iterate(&mut self, count: u32) -> Result<(), String>;
    /// Most iterations [`run`] asks of one `iterate` call. 1 where a call is one command the system may cut off for its
    /// length (a Metal command buffer).
    fn most_per_call(&self) -> u32 {
        1
    }
    /// Every player's EV and best-response gain against the average strategies (chips; `norm`: `Game::norm`).
    fn exploitability(&mut self, game: &Game, norm: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String>;
    /// Take `game`'s nodelocks again (some of those the backend was built with were lifted: `Game::unlock`).
    fn relock(&mut self, game: &Game) -> Result<(), String>;
    /// The regrets, strategy sums and iteration count back into `game` (the game the backend was built from).
    fn write_back(&mut self, game: &mut Game) -> Result<(), String>;
}

/// Iterate `s` up to `iterations` in total (from its own count), then write the state back into `game`: the one call
/// a caller that iterates the game itself needs (tests, the leaf-net label generator).
pub fn solve_to<S: Solver3 + ?Sized>(s: &mut S, game: &mut Game, iterations: u32) -> Result<(), String> {
    if iterations > s.iteration() {
        s.iterate(iterations - s.iteration())?;
    }
    s.write_back(game)
}

/// The largest gain; an error when an EV or a gain is not a finite number (`f64::max` would skip a NaN and read 0).
pub fn largest_gain(ev: &[f64], gain: &[f64]) -> Result<f64, String> {
    if gain.is_empty() || !ev.iter().chain(gain).all(|x| x.is_finite()) {
        return Err(format!("the 3-way GPU solve returned values that are not numbers (EVs {ev:?}, gains {gain:?})"));
    }
    Ok(gain.iter().cloned().fold(0.0, f64::max))
}

/// What the starting pot is worth in the payoff's own unit (chips, or $ under a tournament model) and the largest
/// |payoff|: the scales of `agree`. The pot's worth is the least any showdown puts at stake: over the payoffs with
/// two hands or more live, the smallest of the players' largest payoff differences.
pub(crate) fn stakes(game: &Game) -> (f64, f64) {
    let ctx = &game.ctx;
    let (mut worth, mut top) = (f64::INFINITY, 0f64);
    for (table, folded) in ctx.payoffs.iter().zip(&ctx.folded) {
        let mut span = [(f64::INFINITY, f64::NEG_INFINITY); 3];
        // Every weak order of three hands (codes that cannot occur hold 0 and are not read).
        for o in 0..27u32 {
            let s: [Option<u32>; 3] = std::array::from_fn(|p| (!folded[p]).then_some(o / 3u32.pow(p as u32) % 3));
            for (p, (lo, hi)) in span.iter_mut().enumerate() {
                let x = table[code_of(&s) * 3 + p] as f64;
                (*lo, *hi) = (lo.min(x), hi.max(x));
                top = top.max(x.abs());
            }
        }
        if folded.iter().filter(|f| !**f).count() >= 2 {
            worth = worth.min(span.iter().map(|(lo, hi)| hi - lo).fold(0.0, f64::max));
        }
    }
    (if worth.is_finite() { worth } else { 0.0 }, top)
}

/// The backend's largest gain against the CPU's of the same strategies: f32 sums and 16-bit write-back move it a
/// little, a failed GPU command by any amount. More than twice the backend's plus 0.5 % of the pot (`stakes`: its worth
/// in the payoff's unit, chips or $; at least the f32 noise of the largest payoff) is an error.
pub(crate) fn agree(gpu: f64, cpu: f64, (pot, top): (f64, f64), iteration: u32) -> Result<(), String> {
    if cpu <= 2.0 * gpu + (0.005 * pot).max(1e-6 * top) {
        return Ok(());
    }
    let pct = |x: f64| 100.0 * x / pot.max(1e-6 * top);
    Err(format!(
        "the 3-way GPU solve is wrong at iteration {iteration}: it measured a largest gain of {:.3} % of the pot, the CPU {:.3} %",
        pct(gpu),
        pct(cpu)
    ))
}

/// The solve loop of `multiway::run::run` on a GPU backend: iterate, measure every player's gain every `plan.every`
/// iterations from the backend's own values, stop at the target or the count, with the spike guard; then write the
/// state back. `cpu_final`: the returned EVs and gains are measured again by the CPU from the written-back game (f64
/// terminal sums; costs about two CPU iterations), else the last GPU measurement. Timed unlocks (`plan.unlock_at`) lift the
/// lock in `game` and on the backend before the same iteration as the CPU's loop.
///
/// A backend whose commands failed may return zeros, stale values or NaN, so its own word is not enough to call a
/// spot solved: gains that are not finite are an error, a largest gain of exactly 0 (a failed evaluation, or a tree
/// without decisions) counts only once the CPU measures the same, and with `cpu_final` a final gain far above the
/// backend's is an error too.
pub fn run<S: Solver3 + ?Sized>(
    s: &mut S,
    game: &mut Game,
    plan: &crate::multiway::run::Plan,
    cpu_final: bool,
    on_check: &mut dyn FnMut(&crate::multiway::run::Check),
) -> Result<crate::multiway::run::Outcome, String> {
    use crate::convergence::Limit;
    use crate::multiway::run::{Check, Outcome};
    let norm: Vec<Vec<f64>> = (0..3).map(|p| game.norm(p)).collect();
    let every = plan.every.max(1);
    let (mut ev, mut gain) = (vec![], vec![]);
    let mut guard = plan.new_guard();
    let mut cap = plan.iterations;
    let mut next_check: Option<u32> = None;
    let t0 = std::time::Instant::now();
    while s.iteration() < cap {
        // The iterations up to the next check, as many a call as the backend takes: nothing is read between them.
        let now = s.iteration();
        let mut lifted = false;
        for line in plan.unlocks(now) {
            game.unlock(line)?;
            lifted = true;
        }
        if lifted {
            s.relock(game)?;
            guard = plan.new_guard();
        }
        let stop = next_check.unwrap_or((now / every + 1) * every).max(now + 1).min(cap);
        let stop = if next_check.is_none() && now < plan.iterations { stop.min(plan.iterations) } else { stop };
        let stop = plan.next_unlock(now).map_or(stop, |u| stop.min(u));
        s.iterate((stop - now).min(s.most_per_call().max(1)))?;
        let it = s.iteration();
        let check = match next_check {
            Some(n) => it >= n || it == cap,
            None => it.is_multiple_of(every) || it == plan.iterations,
        };
        if check {
            (ev, gain) = s.exploitability(game, &norm)?;
            let mut worst = largest_gain(&ev, &gain)?;
            if worst == 0.0 {
                s.write_back(game)?;
                (ev, gain) = game.exploitability();
                worst = largest_gain(&ev, &gain)?;
                agree(0.0, worst, stakes(game), it)?;
            }
            let pct = 100.0 * worst / plan.pot;
            on_check(&Check { iteration: it, max_gain: worst, max_gain_pct_pot: pct });
            guard.record(it as u64, pct);
            let pending = plan.unlock_pending(it);
            if plan.stop_at_target && pct <= plan.target_pct && !pending {
                break;
            }
            if guard.settled() && !pending {
                break;
            }
            if it >= cap && guard.extend(Limit::Iterations, it as u64, t0.elapsed().as_secs_f64(), plan.iterations as u64, None) {
                cap = u32::try_from(guard.iteration_cap(cap as u64)).unwrap_or(u32::MAX);
            }
            if guard.extending() {
                next_check = Some(it.saturating_add(guard.spacing(every as u64) as u32));
            }
        }
    }
    s.write_back(game)?;
    if cpu_final || ev.is_empty() {
        let measured = if ev.is_empty() { None } else { Some(largest_gain(&ev, &gain)?) };
        (ev, gain) = game.exploitability();
        let worst = largest_gain(&ev, &gain)?;
        if let Some(gpu) = measured {
            agree(gpu, worst, stakes(game), s.iteration())?;
        }
    }
    // No root values: the backend measured them in f32 (or the CPU did through `exploitability`), so a caller asking
    // for hand EVs walks the written-back game once more.
    Ok(Outcome { ev, gain, guard: guard.finish(s.iteration() as u64, t0.elapsed().as_secs_f64(), false), root_values: vec![] })
}

/// The solve loop against backends that fail without saying so (no GPU needed).
#[cfg(all(test, any(all(feature = "gpu", target_os = "macos"), feature = "gpu-cubecl")))]
mod tests {
    use super::*;
    use crate::multiway::run::Plan;

    /// A tree that only fits depth by depth is planned so, not refused; one that fits either way keeps its terminals at once.
    #[test]
    fn a_tree_too_large_for_terminals_at_once_is_planned_by_depth() {
        // Chip EV, and a tournament payoff, whose pairs' tables count too.
        for g in [crate::gpu_multiway_check::river_growing().game(false), crate::gpu_multiway_pays::turn_mtt().game(false)] {
            let scratch = 256 << 20;
            let bytes = |fuse: bool| build_with(&g, fuse).unwrap().room(scratch).need;
            let (once, by_depth) = (bytes(true), bytes(false));
            assert!(by_depth < once, "{by_depth} and {once}");
            let fused = |half: u64| build_within(&g, true, scratch, 2 * half).map(|p| p.fused.is_some());
            assert_eq!(fused(once), Ok(true));
            assert_eq!(fused(once - 1), Ok(false));
            assert_eq!(fused(by_depth), Ok(false));
            assert!(fused(by_depth - 1).unwrap_err().contains("over half"));
        }
    }

    /// The kernels value a terminal with two hands live by one opponent's class. A payoff there that depends on both opponents, though its
    /// route says it does not, is refused when the plan is made, for every backend.
    #[test]
    fn a_two_hand_payoff_of_both_opponents_is_refused_in_every_plan() {
        let mut g = crate::gpu_multiway_check::river_growing().game(false);
        build_with(&g, true).unwrap();
        let folds = |g: &Game, pay: usize| (0..3).find(|&q| g.ctx.folded[pay][q] && !needs_pairs(g, pay, q)).filter(|_| g.ctx.folded[pay].iter().filter(|f| **f).count() == 1);
        let (pay, trav) = (0..g.ctx.folded.len()).find_map(|pay| folds(&g, pay).map(|q| (pay, q))).expect("a showdown of two");
        // The folded player's payoff by who wins the showdown: another number for each order of the two.
        for (code, cell) in g.ctx.payoffs[pay].chunks_mut(3).enumerate() {
            cell[trav] = code as f32;
        }
        for fuse in [false, true] {
            assert!(build_with(&g, fuse).unwrap_err().contains("both opponents"));
        }
    }

    /// "Iterates" without touching the strategy and reports `says` as every EV and gain.
    struct Broken {
        done: u32,
        says: f64,
    }

    impl Solver3 for Broken {
        fn iteration(&self) -> u32 {
            self.done
        }
        fn iterate(&mut self, count: u32) -> Result<(), String> {
            self.done += count;
            Ok(())
        }
        fn exploitability(&mut self, _: &Game, _: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
            Ok((vec![self.says; 3], vec![self.says; 3]))
        }
        fn relock(&mut self, _: &Game) -> Result<(), String> {
            Ok(())
        }
        fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
            game.iterations = self.done;
            Ok(())
        }
    }

    /// Writes down what `down_and_up` asks for: (kernel, first entry, count).
    struct Calls {
        slots: [u32; 2],
        got: Vec<(&'static str, u32, u32)>,
    }

    impl Dispatch for Calls {
        fn slots(&self) -> u32 {
            self.slots[0]
        }
        fn pair_slots(&self) -> u32 {
            self.slots[1]
        }
        fn rm(&mut self, _: &Params) {}
        fn avg(&mut self, _: &Params) {}
        fn down(&mut self, _: &Params) {}
        fn tie(&mut self, _: &Params) {}
        fn hold(&mut self, p: &Params) {
            self.got.push(("hold", p.lo, p.count));
        }
        fn hold_best(&mut self, p: &Params) {
            self.got.push(("hold_best", p.lo, p.count));
        }
        fn held(&mut self, p: &Params) {
            self.got.push(("held", p.lo, p.count));
        }
        fn term(&mut self, p: &Params) {
            self.got.push(("term", p.lo, p.count));
        }
        fn pairs(&mut self, p: &Params) {
            self.got.push(("pairs", p.lo, p.count));
        }
        fn up(&mut self, p: &Params) {
            self.got.push(("up", p.lo, p.count));
        }
    }

    /// However few tables are in flight, every pair terminal gets `pairs` exactly once a pass, after its own class
    /// kernel (which overwrites the row) and before the values of its depth go up; no call asks for more than the tables.
    #[test]
    #[cfg_attr(miri, ignore = "builds a turn: too slow under Miri")]
    fn pair_terminals_are_added_once_and_in_order_in_any_batches() {
        let g = crate::gpu_multiway_pays::turn_mtt().game(false);
        let plan = build(&g).unwrap();
        assert!(plan.pair_terminals() > 7);
        for slots in [[1, 1], [5, 3], [2, 7], [1 << 20, 1 << 20]] {
            for trav in 0..3 {
                let mut calls = Calls { slots, got: vec![] };
                down_and_up(&plan, &mut calls, &plan.params(trav), None);
                let (mut valued, mut added) = (std::collections::HashSet::new(), std::collections::HashSet::new());
                for (what, lo, count) in calls.got {
                    for &v in &plan.list[lo as usize..(lo + count) as usize] {
                        match what {
                            "term" => assert!(count <= slots[0] && valued.insert(v), "node {v} valued twice"),
                            "pairs" => assert!(count <= slots[1] && valued.contains(&v) && added.insert(v), "node {v} added twice or too early"),
                            _ => {
                                // The children's rows are read now.
                                for c in plan.fc[v as usize]..plan.fc[v as usize] + plan.nch[v as usize] {
                                    let due = plan.pair_entry(c, trav).is_some();
                                    assert!(plan.kind[c as usize] != TERM || (valued.contains(&c) && added.contains(&c) == due), "node {c} read unfinished");
                                }
                            }
                        }
                    }
                }
                let all: usize = plan.pair[trav as usize].iter().map(|r| (r.1 - r.0) as usize).sum();
                assert_eq!(added.len(), all);
            }
        }
    }

    fn solve(says: f64, stop: bool) -> Result<crate::multiway::run::Outcome, String> {
        let mut g = crate::gpu_multiway_check::river_growing().game(false);
        let guard = crate::convergence::GuardConfig::for_last_iterate(false);
        let plan = Plan { iterations: 20, every: 10, target_pct: 0.3, stop_at_target: stop, pot: 9.0, mccfr_samples: 0, unlock_at: vec![], guard };
        run(&mut Broken { done: 0, says }, &mut g, &plan, true, &mut |_| {})
    }

    /// `hold_from`: the same solve up to its iteration, another after it, and never on the GPU.
    #[test]
    #[cfg_attr(miri, ignore = "solves a river: too slow under Miri")]
    fn hold_from_starts_at_its_iteration_and_stays_on_the_cpu() {
        let new = |hold| {
            let mut g = crate::gpu_multiway_check::river_growing().game(false);
            g.hold_from = hold;
            g
        };
        let (mut a, mut b) = (new(None), new(Some(9)));
        assert!(unsupported(&a).is_none());
        assert!(unsupported(&b).is_some_and(|w| w.contains("hold_from")));
        let regrets = |g: &Game| match &g.root {
            Node::Action(n) => n.regrets.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            _ => panic!("the root decides"),
        };
        for _ in 0..8 {
            a.iterate();
            b.iterate();
        }
        assert!(regrets(&a) == regrets(&b), "changed before its iteration");
        a.iterate();
        b.iterate();
        assert!(regrets(&a) != regrets(&b), "no effect at its iteration");
    }

    /// The passes of a locked game: the locks are put on right after the strategies they change, before anything reads them, the
    /// locked decisions of a best response are valued after `up` of their depth, and every pass ends with the proof. A game
    /// without a lock dispatches none of it.
    /// Metal reads a source from the top: a function used above its definition does not compile, and then no 3-way solve runs on a
    /// Mac. (2026-12-25: `hold_best` stood above `alive`; no machine without a Mac compiles this file.)
    #[test]
    fn gpu3_metal_functions_are_defined_before_they_are_used() {
        // The first function of `source` used above its definition.
        fn early(source: &str) -> Option<&str> {
            let code: Vec<&str> = source.lines().map(|l| l.split("//").next().unwrap()).collect();
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let defined = |l: &'_ str| l.starts_with("inline ").then(|| l.split('(').next().unwrap().rsplit(|c| !word(c)).next().unwrap().len());
            code.iter().find_map(|l| {
                let head = l.split('(').next().unwrap();
                let name = &head[head.len() - defined(l).filter(|&n| n > 0)?..];
                let first = code.iter().find(|l| l.match_indices(name).any(|(at, _)| !l[..at].ends_with(word) && l[at + name.len()..].starts_with('('))).unwrap();
                (defined(first) != Some(name.len()) || !first.split('(').next().unwrap().ends_with(name)).then_some(name)
            })
        }
        assert_eq!(early("kernel void k() {\n    if (f(1)) return;\n}\ninline bool f(uint x) {"), Some("f"));
        assert_eq!(early(include_str!("gpu_multiway.metal")), None);
        assert_eq!(early(include_str!("gpu_df.metal")), None);
    }

    #[test]
    fn gpu3_nodelocks_are_in_every_pass() {
        use crate::gpu_multiway_check::{lock_game, river_growing, LockAt};
        let calls = |g: &Game| {
            let p = build_with(g, true).unwrap();
            let mut all = vec![];
            for mode in 0..3u32 {
                let mut d = Calls { slots: [1000, 1000], got: vec![] };
                let mut s = PassState::new(0);
                if mode == 0 {
                    iterate(&p, &mut d, &mut s);
                } else {
                    (0..3).for_each(|trav| values_one(&p, &mut d, &mut s, mode, trav));
                }
                all.push(d.got);
            }
            (p, all)
        };
        let mut g = river_growing().game(false);
        let locks = ["hold", "hold_best", "held"];
        assert!(calls(&g).1.iter().flatten().all(|c| !locks.contains(&c.0)));
        lock_game(&mut g, LockAt::Player(1), &|c| c % 2 == 0, false);
        let (p, all) = calls(&g);
        let of = |mode: usize, what: &str| all[mode].iter().filter(|c| c.0 == what).map(|c| (c.1, c.2)).collect::<Vec<_>>();
        let range = |r: (u32, u32)| (r.0, r.1 - r.0);
        // An iteration: everyone's strategies at first, then the ones player 1 changed (the others have no lock).
        assert_eq!(of(0, "hold"), [range(p.hold_all), range(p.hold_q[1])]);
        assert_eq!((of(1, "hold"), of(2, "hold")), (vec![range(p.hold_all)], vec![range(p.hold_all)]));
        assert_eq!(all[0][0].0, "hold", "before the terminals and the values");
        for (mode, runs) in [(0, 1), (1, 3), (2, 3)] {
            assert_eq!(of(mode, "held"), vec![range(p.hold_all); runs]);
            assert_eq!(all[mode].last().unwrap().0, "held");
        }
        let depths = p.hold_at[1].iter().filter(|r| r.1 > r.0).count();
        assert!(depths > 1 && of(0, "hold_best").is_empty() && of(1, "hold_best").is_empty());
        assert_eq!(of(2, "hold_best").len(), depths);
        for w in all[2].windows(2).filter(|w| w[1].0 == "hold_best") {
            assert_eq!(w[0].0, "up");
        }
    }

    /// A solve whose gain (chips) follows `gain(iteration, lifts so far)`.
    struct Scripted {
        done: u32,
        lifts: u32,
        gain: fn(u32, u32) -> f64,
    }

    impl Solver3 for Scripted {
        fn iteration(&self) -> u32 {
            self.done
        }
        fn iterate(&mut self, count: u32) -> Result<(), String> {
            self.done += count;
            Ok(())
        }
        fn exploitability(&mut self, _: &Game, _: &[Vec<f64>]) -> Result<(Vec<f64>, Vec<f64>), String> {
            Ok((vec![0.0; 3], vec![(self.gain)(self.done, self.lifts); 3]))
        }
        fn relock(&mut self, _: &Game) -> Result<(), String> {
            self.lifts += 1;
            Ok(())
        }
        fn write_back(&mut self, game: &mut Game) -> Result<(), String> {
            game.iterations = self.done;
            Ok(())
        }
    }

    /// (iterations run, lifts, whether the guard extended the run, whether it warned)
    fn guarded(unlock: u32, gain: fn(u32, u32) -> f64) -> (u32, u32, bool, bool) {
        let mut g = crate::gpu_multiway_check::river_growing().game(false);
        let guard = crate::convergence::GuardConfig::for_last_iterate(true);
        let plan = Plan { iterations: 100, every: 10, target_pct: 0.1, stop_at_target: false, pot: 9.0, mccfr_samples: 0, unlock_at: vec![(unlock, String::new())], guard };
        let mut s = Scripted { done: 0, lifts: 0, gain };
        let o = run(&mut s, &mut g, &plan, false, &mut |_| {}).unwrap();
        (s.done, s.lifts, o.guard.extension.is_some(), o.guard.warning.is_some())
    }

    /// The spike guard and timed unlocks: an unlock at or past the limit does not come while the guard extends the run
    /// (it lifted the lock for the last iterations and lost the warning), and the jump of the gain after a lift is no spike.
    #[test]
    #[cfg_attr(miri, ignore = "builds a river: too slow under Miri")]
    fn gpu3_the_spike_guard_and_timed_unlocks() {
        for unlock in [100, 110, 999] {
            assert_eq!(guarded(unlock, |it, _| if it < 100 { 0.05 } else { 0.9 }), (125, 0, true, true), "unlock at {unlock}");
        }
        assert_eq!(guarded(95, |_, lifts| if lifts == 0 { 0.05 } else { 0.9 }), (100, 1, false, false));
    }

    #[test]
    #[cfg_attr(miri, ignore = "solves a river: too slow under Miri")]
    fn gpu3_a_failed_backend_is_an_error_not_a_solved_spot() {
        for stop in [true, false] {
            let zero = solve(0.0, stop).map(|o| o.gain).unwrap_err();
            assert!(zero.contains("is wrong at iteration 10"), "{zero}");
            let nan = solve(f64::NAN, stop).map(|o| o.gain).unwrap_err();
            assert!(nan.contains("not numbers"), "{nan}");
            // Stale values that look solved: the CPU's final evaluation.
            let stale = solve(0.01, stop).map(|o| o.gain).unwrap_err();
            assert!(stale.contains("is wrong at iteration"), "{stale}");
        }
    }
}
