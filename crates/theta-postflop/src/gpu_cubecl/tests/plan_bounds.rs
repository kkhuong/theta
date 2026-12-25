//! `bounds::check`, the condition of CubeCL's unchecked launch (audit 2026-12-22): every plan the solver builds passes
//! (f32, low_memory, compact 8-bit rows with every lever, 16-bit, exact bunching, node locks; river and turn; several
//! cuts and thread shapes), and a plan with one index out of range is refused. Host only: no GPU needed.

use super::*;
use crate::bunching::{Bunching, BunchingMethod};
use crate::subtree_plan::{BunchingTables, UNIT_ROOT};

/// A built plan as `with_variant` builds it, its bunching tables and the buffers' lengths.
struct Built {
    plan: Plan,
    bun: Option<BunchingTables>,
    shape: Shape,
    lens: bounds::Lens,
}

fn built(g: Game, units: Option<usize>, tg: usize) -> Built {
    built_with(g, units, None, tg)
}

fn built_with(mut g: Game, units: Option<usize>, tier: Option<(usize, usize)>, tg: usize) -> Built {
    // As `with_variant`: a suit-isomorphic tree stays reduced except with exact bunching.
    let keep_reduced = !subtree_plan::exact_bunching(&g);
    let li = subtree_plan::prepare_full(&mut g, true, true, keep_reduced, true).unwrap();
    let order = subtree_plan::preorder(&g);
    let (plan, bun) = plan_of(&g, &order, units, usize::MAX, li, Some(128), tier, 0).unwrap();
    let hpt = plan.maxh.div_ceil(tg);
    let shape = shape_of(&plan, bun.is_some(), tg, hpt, 2, false, 0, false, false, 0, false);
    let fp8 = if shape.r16 { plan.fp16_len } else { plan.fp8_len.div_ceil(2) }.max(1);
    let sc8 = if shape.r16 { 2 * plan.sc16.len() } else { plan.sc8.len() }.max(1);
    let bmat = bun.as_ref().map_or(plan.mq.len().max(1), |b| b.mats.len());
    let lens = lens_of(&plan, fp8, sc8, bmat);
    Built { plan, bun, shape, lens }
}

/// Both subtree kernels solve a 16-bit tree reduced, as it is; one whose suit twins come in with different codes gets them tied first,
/// as the CPU's next iteration would, because nothing on the device brings them together again.
#[test]
fn a_16_bit_tree_stays_reduced_for_every_kernel() {
    fn codes(n: &Node, out: &mut Vec<(i16, u16)>) {
        match n {
            Node::Action(a) => {
                let pk = a.packed.as_deref().unwrap();
                out.extend(pk.regrets.iter().copied().zip(pk.strat.iter().copied()));
                a.children.iter().for_each(|c| codes(c, out));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| codes(c, out)),
            _ => {}
        }
    }
    for untied in [false, true] {
        let mut g = crate::bunching_spots::spots(false).into_iter().find(|s| s.name == "two-tone turn 16bit").unwrap().make(true);
        g.untied = untied;
        (0..30).for_each(|_| g.iterate());
        g.untied = false;
        assert_eq!(g.check_twin_codes().is_err(), untied);
        let (mut before, mut after) = (vec![], vec![]);
        codes(&g.root, &mut before);
        subtree_plan::prepare_full(&mut g, true, true, true, false).unwrap();
        codes(&g.root, &mut after);
        assert!(g.is_isomorphic() && g.is_compressed());
        assert_eq!(g.check_twin_codes(), Ok(()));
        assert_eq!(before != after, untied, "tied rows stay as they are");
    }
}

/// No kernel ties a river decision's hands: no card is dealt below it. (Until 2026-12-25 it cost two waits per action.)
#[test]
fn a_river_decision_keeps_no_swap() {
    fn walk(n: &Node, g: &Game, seen: &mut [usize; 3]) {
        match n {
            Node::Action(a) => {
                let mask = subtree_plan::board_sym_mask(&a.board, &g.t);
                let live = crate::tree::live_pairs(&a.board[g.t.root_cards..], &g.t.sym).contains(&true);
                let river = a.board.len() == 5;
                assert_eq!(mask != 0, live && !river);
                seen[if !live { 0 } else { 1 + river as usize }] += 1;
                a.children.iter().for_each(|c| walk(c, g, seen));
            }
            Node::Chance(c) => c.built_children().iter().for_each(|c| walk(c, g, seen)),
            _ => {}
        }
    }
    let g = iso("Kh 9h 5d 2d", false);
    let mut seen = [0; 3];
    walk(&g.root, &g, &mut seen);
    assert!(seen.iter().all(|&n| n > 0), "{seen:?}: no swap, a turn's, a river's");
}

impl Built {
    fn check(&self) -> Result<(), String> {
        check(&self.plan, &self.shape, self.bun.as_ref(), self.lens)
    }
}

pub(super) fn bunched(board: &str, li: bool) -> Game {
    let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+", "55+,A8s+,KTs+,QJs,AJo+,KQo"].iter().map(|r| Range::parse(r).unwrap()).collect();
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = vec![50.0];
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,77,22,AK,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s").unwrap();
    let b = Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap();
    let mut g = if li {
        let mut g = crate::tree::build_without_sums(|| Game::new(cfg.clone(), [&r, &r]).unwrap());
        g.set_kernel_options(LI);
        g
    } else {
        Game::new(cfg, [&r, &r]).unwrap()
    };
    g.set_bunching(&b).unwrap();
    g
}

fn locked(board: &str) -> Game {
    let mut g = game(board, &[50.0], 2, false);
    let (p, mut st) = g.strategy_at("r:0").unwrap();
    let n = g.t.hands[p].len();
    st.iter_mut().enumerate().for_each(|(i, x)| *x = 1.0 + ((i / n + i % n) % 3) as f32);
    let mask: Vec<bool> = (0..n).map(|h| h % 4 != 0).collect();
    g.lock_strategy("r:0", &st, Some(&mask)).unwrap();
    g
}

/// Every kind of plan the solver builds.
fn makes() -> Vec<(String, Box<dyn Fn() -> Game>)> {
    use crate::tree::CompactLevers;
    let mut v: Vec<(String, Box<dyn Fn() -> Game>)> = vec![];
    for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h"] {
        v.push((format!("{board} f32"), Box::new(move || game(board, &[33.0, 75.0], 2, false))));
        v.push((format!("{board} low_memory"), Box::new(move || li_game_with(board, false, CompactLevers::OFF, 1.0))));
        for levers in CompactLevers::ALL {
            v.push((format!("{board} compact {levers:?}"), Box::new(move || li_game_with(board, true, levers, 1.0))));
        }
        v.push((format!("{board} 16-bit"), Box::new(move || game16(board, 1.0))));
        v.push((format!("{board} bunching"), Box::new(move || bunched(board, false))));
        v.push((format!("{board} bunching li"), Box::new(move || bunched(board, true))));
        v.push((format!("{board} locked"), Box::new(move || locked(board))));
    }
    for s in crate::bunching_spots::spots(true) {
        v.push((format!("marginal bunching, {}", s.name), Box::new(move || s.make(true))));
    }
    v.push(("wide river".into(), Box::new(|| game("Ks 7d 2c 5h 9s", &[50.0], 2, true))));
    // Reduced (suit-isomorphic) trees, kept reduced (2026-12-22): orbits at decisions, left-out cards at chance nodes.
    for board in ["Kh 9h 5d 2d", "7c 7d 7h", "Ks Kd 5h"] {
        v.push((format!("{board} reduced"), Box::new(move || iso(board, false))));
        v.push((format!("{board} reduced li"), Box::new(move || iso(board, true))));
    }
    // Dead-card rivers (2026-12-23): identity mirrors (suit pair 6) at river deals, a turn and a flop.
    for board in ["Ks 7d 2c 4h", "Ks 7d 2c"] {
        v.push((
            format!("{board} dead rivers"),
            Box::new(move || crate::gpu_dead_rivers_tests::dead_game(board, false, true)),
        ));
        v.push((
            format!("{board} dead rivers li"),
            Box::new(move || crate::gpu_dead_rivers_tests::dead_game(board, true, true)),
        ));
    }
    v
}

/// A suit-isomorphic game (`BuildOptions::isomorphic`): a turn with a bet per street, or a flop with no flop or turn
/// bets (gpu_check's flop spot, small enough for host tests).
pub(super) fn iso(board: &str, li: bool) -> Game {
    let flop = parse_board(board).unwrap().len() == 3;
    let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
    for p in 0..2 {
        for st in 0..3 {
            cfg.sizes[p][st].bet = if flop && st < 2 { vec![] } else { vec![50.0] };
            cfg.sizes[p][st].raise = vec![100.0];
            cfg.sizes[p][st].allin = true;
        }
    }
    let r = Range::parse("AA,KK,QQ,77,55,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,76s,65s").unwrap();
    let build = || Game::with_options(cfg.clone(), [&r, &r], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap();
    let g = if li {
        let mut g = crate::tree::build_without_sums(build);
        g.set_kernel_options(LI);
        g
    } else {
        build()
    };
    assert!(g.is_isomorphic(), "{board}: not a reduced tree");
    g
}

#[test]
fn every_plan_the_solver_builds_passes() {
    for (what, make) in makes() {
        for units in [Some(1), Some(6), None] {
            for tg in [32, 256, 1024] {
                let b = built(make(), units, tg);
                if b.shape.hpt > 4 {
                    continue;
                }
                b.check().unwrap_or_else(|e| panic!("{what} units {units:?} tg {tg}: {e}"));
            }
        }
    }
}

/// `f` breaks one index of a passing plan; the check must refuse it.
fn refused(what: &str, make: &dyn Fn() -> Game, f: &dyn Fn(&mut Built) -> bool) {
    breaks(what, built(make(), Some(6), 256), f);
}

/// The same with the smallest units and tiers of upper walks.
fn refused_tiers(what: &str, make: &dyn Fn() -> Game, f: &dyn Fn(&mut Built) -> bool) {
    let b = built_with(make(), None, Some((1, 2)), 256);
    assert!(b.plan.passes.len() > 1, "{what}: no tiers");
    breaks(what, b, f);
}

fn breaks(what: &str, mut b: Built, f: &dyn Fn(&mut Built) -> bool) {
    b.check().unwrap_or_else(|e| panic!("{what}: the unbroken plan: {e}"));
    assert!(f(&mut b), "{what}: nothing to break in this plan");
    let e = b.check().expect_err(&format!("{what}: a broken plan passed"));
    eprintln!("{what}: {e}");
}

/// The first node of `kind` (and `pred`) in the full table.
fn first(b: &Built, pred: impl Fn(&subtree_plan::GNode) -> bool) -> Option<usize> {
    b.plan.nodes.iter().position(pred)
}

#[test]
fn a_plan_with_an_index_out_of_range_is_refused() {
    use crate::subtree_plan::{ACTION, FOLD, LOCK, R8, SHOW};
    let river = || game("Ks 7d 2c 5h 9s", &[33.0, 75.0], 2, false);
    let turn = || game("Ks 7d 2c 5h", &[50.0], 2, false);
    let decision = |b: &Built| first(b, |g| g.kp & 15 == ACTION && g.kp & (R8 | LOCK) == 0);
    refused("f32 row past the regrets", &river, &|b| {
        let Some(v) = decision(b) else { return false };
        b.plan.nodes[v].roff = b.lens.regrets as u32;
        true
    });
    refused("buffers shorter than the rows", &river, &|b| {
        b.lens.regrets -= 1;
        b.lens.ssum -= 1;
        true
    });
    refused("too many actions", &river, &|b| {
        let Some(v) = decision(b) else { return false };
        b.plan.nodes[v].kp += (b.plan.amax as u32) << 16;
        true
    });
    refused("terminal coefficients", &river, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == FOLD) else { return false };
        b.plan.nodes[v].aux = b.plan.coefs.len() as u32;
        true
    });
    refused("showdown layout", &river, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == SHOW) else { return false };
        b.plan.nodes[v].lc = (b.plan.nodes[v].lc & !0xFF_FFFF) | (b.plan.loff.len() / 4) as u32;
        true
    });
    refused("card segments out of order", &river, &|b| {
        b.plan.seg.swap(3, 4);
        b.plan.seg[3] = b.plan.seg[4];
        true
    });
    refused("sorted place past the row", &river, &|b| {
        b.plan.oh[0].ps = b.plan.maxh as u16;
        true
    });
    refused("card segment place", &river, &|b| {
        b.plan.th[0].ena = (2 * b.plan.maxh + 52) as u16;
        true
    });
    refused("a child outside its subtree", &river, &|b| {
        let Some(v) = decision(b) else { return false };
        b.plan.nodes[v + 1].size = 0;
        true
    });
    refused("unit value slot", &river, &|b| {
        let u = b.plan.units[0] as usize;
        b.plan.nodes[u].vslot = b.plan.slots;
        true
    });
    refused("value rows buffer", &river, &|b| {
        b.lens.vrow = b.plan.slots as usize * b.plan.maxh - 1;
        true
    });
    refused("a top leaf's value slot", &turn, &|b| {
        let Some(v) = b.plan.topt.iter().skip(1).position(|g| g.kp & UNIT_ROOT != 0) else { return false };
        b.plan.topt[v + 1].vslot = b.plan.slots;
        true
    });
    // The upper walks of the tiered cut.
    refused("cards marked as leaves that are not", &turn, &|b| {
        let Some(v) = b.plan.topt.iter().position(|g| g.kp & subtree_plan::LEAVES != 0) else { return false };
        b.plan.topt[v + 2].vslot += 1;
        true
    });
    refused_tiers("an upper walk past its table", &turn, &|b| {
        let n = b.plan.topt.len() as u32;
        b.plan.tops.iter_mut().for_each(|t| *t = n);
        true
    });
    refused_tiers("a last pass that is not the root's walk alone", &turn, &|b| {
        b.plan.passes.pop();
        true
    });
    // What `flat` needs beyond `visit` (its arrays are indexed by the level, and it opens a node before it counts its children).
    refused_tiers("a chance node without children", &turn, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == subtree_plan::CHANCE) else { return false };
        b.plan.nodes[v].kp &= 0xFFFF;
        true
    });
    refused("a depth that hides a level", &turn, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == SHOW) else { return false };
        b.plan.nodes[v].de -= 1;
        true
    });
    refused_tiers("an upper walk's depth that is not its node's", &turn, &|b| {
        let Some(&t) = b.plan.tops.iter().find(|&&t| b.plan.topt[t as usize].de & 0xFFFF != 0) else { return false };
        let at = t as usize..(t + b.plan.topt[t as usize].size) as usize;
        b.plan.topt[at].iter_mut().for_each(|g| g.de += 1);
        true
    });
    refused_tiers("an upper walk that starts at a leaf", &turn, &|b| {
        let t = b.plan.tops[0] as usize;
        b.plan.topt[t].kp |= UNIT_ROOT;
        true
    });
    refused("too few levels (a subtree would be worth 0)", &turn, &|b| {
        b.shape.levels -= 1;
        true
    });
    refused("too few hands per thread", &river, &|b| {
        b.shape.hpt = 1;
        b.shape.tg = 32;
        b.plan.maxh > 32
    });
    refused("unit layout", &river, &|b| {
        b.plan.ulay[0] = (b.plan.loff.len() / 4) as u32;
        true
    });
    // 8-bit rows.
    let compact = || li_game_with("Ks 7d 2c 5h", true, crate::tree::CompactLevers::OFF, 1.0);
    let trimmed = || li_game_with("Ks 7d 2c 5h", true, crate::tree::CompactLevers { trim: true, share: false }, 1.0);
    refused("8-bit row past the words", &compact, &|b| {
        let Some(v) = first(b, |g| g.kp & R8 != 0) else { return false };
        b.plan.nodes[v].roff = 2 * b.lens.fp8 as u32;
        true
    });
    refused("8-bit scale", &compact, &|b| {
        let Some(v) = first(b, |g| g.kp & R8 != 0) else { return false };
        b.plan.nodes[v].aux = b.plan.sc8.len() as u32;
        true
    });
    refused("8-bit rows on a shape without them", &compact, &|b| {
        b.shape.r8 = false;
        true
    });
    refused("kept-hands index past the kept count", &trimmed, &|b| {
        let Some(&lo) = b.plan.lo8.iter().find(|&&l| l != u32::MAX) else { return false };
        let lo = lo as usize;
        let k = b.plan.lt8[lo];
        let n = b.plan.maxh.min(b.plan.lt8.len() - lo - 1);
        let Some(j) = b.plan.lt8[lo + 1..lo + 1 + n].iter().position(|&j| j != u32::MAX) else { return false };
        b.plan.lt8[lo + 1 + j] = k;
        true
    });
    // 16-bit rows.
    let sixteen = || game16("Ks 7d 2c 5h 9s", 1.0);
    refused("16-bit row past the words", &sixteen, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == ACTION) else { return false };
        b.plan.nodes[v].roff = b.plan.fp16_len as u32;
        true
    });
    refused("16-bit scale", &sixteen, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == ACTION) else { return false };
        b.plan.nodes[v].aux = b.plan.sc16.len() as u32;
        true
    });
    refused("a decision of a 16-bit tree that is not a 16-bit row", &sixteen, &|b| {
        b.plan.act_r8[0] = u32::MAX;
        true
    });
    // Exact bunching.
    let bun = || bunched("Ks 7d 2c 5h 9s", false);
    refused("board matrix past the weights", &bun, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == SHOW) else { return false };
        let nn = b.plan.n[0] as usize * b.plan.n[1] as usize;
        b.plan.nodes[v].roff = (b.lens.bmat / (2 * nn)) as u32;
        true
    });
    refused("strengths of a layout", &bun, &|b| {
        let Some(t) = b.bun.as_mut() else { return false };
        t.strength.truncate(t.strength.len() - 1);
        true
    });
    // Marginal bunching.
    let marg = || crate::bunching_spots::spots(false).swap_remove(0).make(true);
    refused("hand weights past the table", &marg, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == SHOW) else { return false };
        b.plan.nodes[v].roff = b.plan.mq.len() as u32;
        true
    });
    refused("hand weights past their buffer", &marg, &|b| {
        b.lens.bmat -= 1;
        true
    });
    refused("weights on a shape without them", &marg, &|b| {
        b.shape.mq = false;
        true
    });
    // Locks.
    let lk = || locked("Ks 7d 2c 5h 9s");
    refused("lock entry past the locks", &lk, &|b| {
        let Some(v) = first(b, |g| g.kp & LOCK != 0) else { return false };
        b.plan.nodes[v].aux = b.plan.lk.len() as u32;
        true
    });
    refused("a lock on a shape without locks", &lk, &|b| {
        b.shape.locks = false;
        true
    });    // Reduced trees: the twins' tables (`bounds::mirrors`).
    let reduced = || iso("Kh 9h 5d 2d", false);
    let masked = |b: &Built| first(b, |g| g.kp & 15 == ACTION && g.lc & 63 != 0);
    let listed = |b: &Built| first(b, |g| g.kp & 15 == subtree_plan::CHANCE && g.lc & 0xFF_FFFF != 0);
    refused("an orbit entry past the row", &reduced, &|b| {
        if masked(b).is_none() || b.plan.orb.is_empty() {
            return false;
        }
        let i = b.plan.orb.len() - 1;
        b.plan.orb[i] = b.plan.maxh as u32;
        true
    });
    // (Two ranges of different length.)
    let ranges = || crate::bunching_spots::spots(false).into_iter().find(|s| s.name == "two-tone turn 16bit").unwrap().make(false);
    refused("a first twin that is no hand of the player's", &ranges, &|b| {
        let (Some(_), Some(q)) = (masked(b), (0..2).find(|&q| (b.plan.n[q] as usize) < b.plan.maxh)) else {
            return false;
        };
        let at = q * 64 * b.plan.maxh;
        b.plan.orb[at] = b.plan.n[q];
        true
    });
    refused("an orbit table too short for a decision's mask", &reduced, &|b| {
        if masked(b).is_none() {
            return false;
        }
        b.plan.orb.truncate(64 * b.plan.maxh);
        true
    });
    refused("a suit permutation entry past the row", &reduced, &|b| {
        if listed(b).is_none() {
            return false;
        }
        b.plan.perm[0] = b.plan.maxh as u32;
        true
    });
    refused("a mirror list past the table", &reduced, &|b| {
        let Some(v) = listed(b) else { return false };
        b.plan.nodes[v].lc = (b.plan.nodes[v].lc & !0xFF_FFFF) | (b.plan.mir.len() as u32 + 1);
        true
    });
    refused("a mirror list's count past the table", &reduced, &|b| {
        let Some(v) = listed(b) else { return false };
        let ms = (b.plan.nodes[v].lc & 0xFF_FFFF) as usize - 1;
        b.plan.mir[ms] = b.plan.mir.len() as u32;
        true
    });
    refused("a mirror entry's suit pair", &reduced, &|b| {
        let Some(v) = listed(b) else { return false };
        let ms = (b.plan.nodes[v].lc & 0xFF_FFFF) as usize - 1;
        if b.plan.mir[ms] == 0 {
            return false;
        }
        b.plan.mir[ms + 1] = (b.plan.mir[ms + 1] & !0xFF00) | (subtree_plan::PERM_ROWS as u32) << 8;
        true
    });
    refused("a mirror entry's card", &reduced, &|b| {
        let Some(v) = listed(b) else { return false };
        let ms = (b.plan.nodes[v].lc & 0xFF_FFFF) as usize - 1;
        if b.plan.mir[ms] == 0 {
            return false;
        }
        b.plan.mir[ms + 1] = (b.plan.mir[ms + 1] & 0xFFFF) | 52 << 16;
        true
    });
    // Dead-card rivers: the identity row (pair 6) is read and checked like a suit swap's.
    let dead = || crate::gpu_dead_rivers_tests::dead_game("Ks 7d 2c 4h", false, true);
    let identity = |b: &Built| {
        let pair = crate::tree::IDENTITY_PAIR as u32;
        b.plan
            .nodes
            .iter()
            .filter(|g| g.kp & 15 == subtree_plan::CHANCE && g.lc & 0xFF_FFFF != 0)
            .find_map(|g| {
                let ms = (g.lc & 0xFF_FFFF) as usize - 1;
                (ms + 1..ms + 1 + b.plan.mir[ms] as usize)
                    .find(|&e| (b.plan.mir[e] >> 8) & 255 == pair)
            })
    };
    refused(
        "a permutation table of the six suit swaps only (no identity row)",
        &dead,
        &|b| {
            if identity(b).is_none() {
                return false;
            }
            b.plan.perm.truncate(2 * 6 * b.plan.maxh);
            true
        },
    );
    refused("an identity row entry past the row", &dead, &|b| {
        if identity(b).is_none() {
            return false;
        }
        b.plan.perm
            [(subtree_plan::PERM_ROWS + crate::tree::IDENTITY_PAIR as usize) * b.plan.maxh] =
            b.plan.maxh as u32;
        true
    });
    refused("a dead river's mirror past the identity row", &dead, &|b| {
        let Some(e) = identity(b) else { return false };
        b.plan.mir[e] = (b.plan.mir[e] & !0xFF00) | (subtree_plan::PERM_ROWS as u32) << 8;
        true
    });
}

/// What the review of 2026-12-24 found the proof did not cover (results/no_wgsl_2026-12-24, "Independent review").
#[test]
fn a_plan_the_first_proof_let_through_is_refused() {
    use crate::subtree_plan::{CHANCE, R8, SHOW};
    let mut passed: Vec<&str> = vec![];
    let broken = |passed: &mut Vec<&str>, what: &'static str, make: &dyn Fn() -> Game, f: &dyn Fn(&mut Built) -> bool| {
        let mut b = built(make(), Some(6), 256);
        b.check().unwrap_or_else(|e| panic!("{what}: the unbroken plan: {e}"));
        assert!(f(&mut b), "{what}: nothing to break in this plan");
        match b.check() {
            Ok(()) => passed.push(what),
            Err(e) => eprintln!("{what}: {e}"),
        }
    };
    let turn = || game("Ks 7d 2c 5h", &[50.0], 2, false);
    let compact = || li_game_with("Ks 7d 2c 5h", true, crate::tree::CompactLevers::OFF, 1.0);
    // `keep_of` reads the scale at `aux` of every node with the bit, and a chance node's `aux` is its weight.
    broken(&mut passed, "the 8-bit row bit on a chance node", &compact, &|b| {
        let Some(v) = first(b, |g| g.kp & 15 == CHANCE) else { return false };
        b.plan.nodes[v].kp |= R8;
        true
    });
    // With the node cache a unit's records are read at `v - s0` of workgroup memory: a subtree may not leave its unit.
    broken(&mut passed, "a last child that ends after its parent", &turn, &|b| {
        let inside = |&&u: &&u32| u as usize + (b.plan.nodes[u as usize].size as usize) < b.plan.nodes.len() && b.plan.nodes[u as usize].size > 1;
        let Some(&v) = b.plan.units.iter().find(inside) else { return false };
        let v = v as usize;
        let (na, mut ch) = (b.plan.nodes[v].kp >> 16, v + 1);
        for _ in 1..na {
            ch += b.plan.nodes[ch].size as usize;
        }
        b.plan.nodes[ch].size += 1;
        true
    });
    // The cache copies the coefficients of every terminal record, a terminal unit's leaf in the top tree too.
    broken(&mut passed, "a top leaf that is a terminal, past the coefficients", &turn, &|b| {
        let Some(v) = b.plan.topt.iter().skip(1).position(|g| g.kp & UNIT_ROOT != 0) else { return false };
        b.plan.topt[v + 1].kp = SHOW | UNIT_ROOT;
        b.plan.topt[v + 1].aux = b.plan.coefs.len() as u32;
        true
    });
    broken(&mut passed, "sweep rows too short for the split sums' second half", &turn, &|b| {
        b.shape.split = true;
        true
    });
    // (The one above fails on the row's length already: here the rows are right, and only the units are too many.)
    broken(&mut passed, "more units than the split sums' second half holds", &turn, &|b| {
        b.shape.split = true;
        b.shape.sweep = sweep_floats(b.shape.maxh, true);
        b.shape.tg = b.shape.lo_at() + 1;
        true
    });
    assert!(passed.is_empty(), "broken plans passed: {passed:?}");
}

/// The kernel multiplies in u32: a buffer whose indices (an 8-bit row's in bytes) pass 2^32 is refused, not wrapped into range.
#[test]
fn indices_past_32_bits_are_refused() {
    use crate::subtree_plan::LIMIT32;
    let refused_at = |what: &str, make: &dyn Fn() -> Game, len: &dyn Fn(&Built) -> usize| {
        let b = built(make(), Some(6), 256);
        let n = len(&b);
        LIMIT32.with(|c| c.set(Some(n as u64)));
        let at = b.check();
        LIMIT32.with(|c| c.set(Some(n as u64 - 1)));
        let past = b.check();
        LIMIT32.with(|c| c.set(None));
        at.unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(past.expect_err(what).contains("32-bit"), "{what}");
    };
    let compact = || li_game_with("Ks 7d 2c 5h", true, crate::tree::CompactLevers::OFF, 1.0);
    let bun = || bunched("Ks 7d 2c 5h 9s", false);
    refused_at("8-bit rows in bytes", &compact, &|b| 4 * b.lens.fp8);
    refused_at("bunching weights", &bun, &|b| b.lens.bmat);
}
