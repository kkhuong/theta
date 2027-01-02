//! The compact storage's shared river subtrees (2026-12-19, results/compact_river_2026-12-19).
//!
//! Under a turn line every river card's subtree is the same tree: the same decisions, menus, pots and terminals; only
//! the regrets, the showdown table and the hands the board blocks differ. A compact build (`tree::build_compact`)
//! keeps that subtree once per river deal ([`Rivers::shape`]: ordinary nodes without rows, the decisions numbered
//! 0, 1, ... depth-first) and per river card only what differs ([`Run`]): its decisions' 8-bit rows (one row of the
//! tree's 8-bit arena, depth-first, so the arena's layout is the unshared tree's), their scales, its showdown table
//! and the hands its board leaves out of the rows (`tree::Live`). On the GTO Wizard-exact Ks7d2c flop this takes the
//! river's node metadata (1.45 GB of bodies, child slots and 8-bit bodies) to a shape per deal and a few bytes per
//! card and decision.
//!
//! The walks see an ordinary subtree: a chance node with shared rivers hands each card's subtree to its walk as an
//! instance (`Shape::instance`: the shape's nodes with the card's rows copied into an arena of its own, built for
//! the visit) and, for a walk that changes regrets, copies the rows and scales back afterwards (`rivers::retire`).
//! So every walk, reader and kernel does exactly what it does on the unshared tree, on the same numbers in the same
//! order: the same bits (tests `shared_rivers_give_the_unshared_bits`). The cost is the copy of a runout's rows and the
//! instance's metadata per visit, small against the walk of that runout's rows (results/compact_river_2026-12-19).
//! `ChanceNode::par_children` / `par_children_mut` / `children_iter` hand out the children this way; `children()`
//! (the built children as nodes) panics on shared rivers, so no reader can miss them: what needs the nodes
//! themselves (UPI commands, path readers, locks, the GPU's flattening, isomorphic expansion) unshares first
//! (`Game::unshare_rivers`, `Game::unshare_along`: each card's subtree built for good, as an unshared compact build
//! has it).
//!
//! Safe code only (arena handles and copies).

use std::sync::Arc;

use crate::arena::{Arena, NodeArena, Row, Seq};
use crate::cards::Card;
use crate::tree::{ActionNode, Board, Live, Node, Packed, Showdown};

/// One river deal's shared subtree and its cards' rows (`ChanceNode::rivers`).
pub struct Rivers {
    pub(crate) shape: Shape,
    /// Each card's decisions' scales: card `i`'s are `scales[i * decisions..(i + 1) * decisions]`, by decision id.
    pub(crate) scales: Seq<f32>,
    /// One per card of the chance node, in `ChanceNode::cards`' order.
    pub(crate) runs: Seq<Run>,
}

/// The river subtree every card of a deal has.
pub struct Shape {
    /// Its first card's subtree, built without rows (no `packed` bodies, empty `regrets`), the decisions numbered 0..
    /// depth-first (here `ActionNode::id` is the index of their scales; an instance's is its own in the tree, `first`); its showdowns hold the first card's table and its
    /// boards the first card (an instance has its own card's).
    pub(crate) root: Node,
    /// Decisions in `root` (at least one: a deal without decisions, an all-in runout, is not shared).
    pub(crate) decisions: usize,
    /// The tree's number of the first card's first decision: the cards' decisions follow one another as in the unshared tree, so a decision has one
    /// number, shared or not.
    pub(crate) first: u32,
    /// Hands of each player (a full row's width).
    pub(crate) hands: [usize; 2],
    /// Node-metadata bytes of an instance (the shape's nodes and an 8-bit body per decision).
    pub(crate) meta: usize,
}

/// One river card's part of a shared river subtree.
pub struct Run {
    /// Every decision's 8-bit row (`Packed`'s words, without the hands `live` leaves out), depth-first, each on whole
    /// words.
    pub(crate) words: Row<i16>,
    /// The card's showdown table.
    pub(crate) table: Arc<Showdown>,
    /// The hands the card's board leaves out of each player's rows.
    pub(crate) live: [Option<Arc<Live>>; 2],
}

/// Node-metadata bytes of an instance of a shape with these node-metadata bytes and decisions.
pub(crate) fn instance_meta(shape_meta: u64, decisions: u64) -> u64 {
    shape_meta + decisions * std::mem::size_of::<Packed>() as u64
}

/// Words of a card's rows: each decision's (player, actions) of `rows` with that card's left-out hands.
pub(crate) fn run_words(rows: &[(usize, usize)], hands: [usize; 2], live: &[Option<Arc<Live>>; 2]) -> usize {
    rows.iter().map(|&(p, acts)| Packed::words8(acts * hands[p], live[p].as_deref())).sum()
}

/// The (player, actions) of each decision of `n`, depth-first.
pub(crate) fn rows_of(n: &Node, out: &mut Vec<(usize, usize)>) {
    if let Node::Action(a) = n {
        out.push((a.player, a.actions.len()));
        a.children.iter().for_each(|c| rows_of(c, out));
    }
}

impl Rivers {
    /// Card `i`'s parts: its run and its scales.
    pub(crate) fn card(&self, i: usize) -> (&Run, &[f32]) {
        let d = self.shape.decisions;
        (&self.runs[i], &self.scales[i * d..(i + 1) * d])
    }
}

impl Shape {
    /// The tree's number of card `i`'s first decision.
    pub(crate) fn first_of(&self, i: usize) -> u32 {
        self.first + (i * self.decisions) as u32
    }

    /// Card `card`'s river subtree as ordinary nodes: the shape with `run`'s rows (copied into an arena of their own),
    /// `scales` and table, the card on every board, the decisions numbered from `first`.
    pub(crate) fn instance(&self, run: &Run, scales: &[f32], card: Card, first: u32) -> Node {
        let mut nodes = NodeArena::with_capacity(self.meta);
        let mut rows: Arena<i16> = Arena::with_capacity(run.words.len());
        let mut at = 0usize;
        let n = self.build(&self.root, run, scales, (card, first), &mut nodes, &mut rows, &mut at);
        debug_assert_eq!(at, run.words.len(), "an instance takes the run's rows");
        debug_assert_eq!(nodes.used(), self.meta, "an instance's metadata is counted exactly");
        n
    }

    #[allow(clippy::too_many_arguments)]
    fn build(&self, n: &Node, run: &Run, scales: &[f32], (card, first): (Card, u32), nodes: &mut NodeArena, rows: &mut Arena<i16>, at: &mut usize) -> Node {
        match n {
            Node::Action(a) => {
                let p = a.player;
                let entries = a.actions.len() * self.hands[p];
                let live = run.live[p].clone();
                let w = Packed::words8(entries, live.as_deref());
                let mut row = rows.row(w);
                row.copy_from_slice(&run.words[*at..*at + w]);
                *at += w;
                // The builder's order: the body, its 8-bit body, the children's slots, then each child's subtree.
                let body = nodes.reserve::<ActionNode>();
                let mut pk = Packed::new8(row, entries, live);
                pk.regret_scale = scales[a.id as usize];
                let packed = Some(nodes.boxed(pk));
                let mut children = nodes.reserve_seq::<Node>(a.children.len());
                for c in a.children.iter() {
                    children.push(self.build(c, run, scales, (card, first), nodes, rows, at));
                }
                Node::Action(body.init(ActionNode {
                    player: p,
                    actions: a.actions.clone(),
                    children: children.finish(),
                    regrets: Row::new(),
                    strat_sum: Row::new(),
                    pot: a.pot,
                    invested: a.invested,
                    board: with_river(&a.board, card),
                    id: first + a.id,
                    locked: false,
                    packed,
                    extra: None,
                }))
            }
            Node::Fold { folder, pot, invested } => Node::Fold { folder: *folder, pot: *pot, invested: *invested },
            Node::Showdown { pot, invested, .. } => Node::Showdown { pot: *pot, invested: *invested, table: run.table.clone() },
            Node::Chance(_) => unreachable!("a river subtree deals no card"),
        }
    }
}

/// Copy an instance's rows and scales (as a walk left them) back into its card's `run` and `scales`.
pub(crate) fn retire(run: &mut Run, scales: &mut [f32], inst: &Node) {
    // (`scale`: the decision's place in `scales`, depth-first.)
    fn go(n: &Node, words: &mut [i16], scales: &mut [f32], at: &mut usize, scale: &mut usize) {
        if let Node::Action(a) = n {
            let pk = a.packed.as_deref().expect("an instance's decisions are 8-bit");
            let w = pk.regrets.len();
            words[*at..*at + w].copy_from_slice(&pk.regrets);
            *at += w;
            scales[*scale] = pk.regret_scale;
            *scale += 1;
            a.children.iter().for_each(|c| go(c, words, scales, at, scale));
        }
    }
    let mut at = 0;
    go(inst, &mut run.words, scales, &mut at, &mut 0);
    debug_assert_eq!(at, run.words.len());
}

/// `board` (a river board) with its last card `card`.
fn with_river(board: &Board, card: Card) -> Board {
    let mut b = Board::new(&board[..board.len() - 1]);
    b.push(card);
    b
}

/// A child of a chance node for reading (`ChanceNode::par_children`, `children_iter`): a built subtree, or a shared
/// river card's, built when read.
pub enum Child<'a> {
    Built(&'a Node),
    Shared { shape: &'a Shape, run: &'a Run, scales: &'a [f32], card: Card, first: u32 },
}

impl Child<'_> {
    /// `f` of the subtree (a shared river card's: an instance for the call).
    pub fn with<R>(self, f: impl FnOnce(&Node) -> R) -> R {
        match self {
            Child::Built(n) => f(n),
            Child::Shared { shape, run, scales, card, first } => f(&shape.instance(run, scales, card, first)),
        }
    }

    /// The player of the subtree's first decision (`None`: a terminal or a chance node), without building it.
    pub fn first_player(&self) -> Option<usize> {
        match self {
            Child::Built(Node::Action(a)) => Some(a.player),
            Child::Built(_) => None,
            Child::Shared { shape, .. } => match &shape.root {
                Node::Action(a) => Some(a.player),
                _ => None,
            },
        }
    }
}

/// A child of a chance node for a walk that may change it (`ChanceNode::par_children_mut`, `children_iter_mut`).
pub enum ChildMut<'a> {
    Built(&'a mut Node),
    Shared { shape: &'a Shape, run: &'a mut Run, scales: &'a mut [f32], card: Card, first: u32 },
}

impl ChildMut<'_> {
    /// `f` of the subtree (a shared river card's: an instance for the call, whose rows and scales are copied back).
    pub fn with<R>(self, f: impl FnOnce(&mut Node) -> R) -> R {
        match self {
            ChildMut::Built(n) => f(n),
            ChildMut::Shared { shape, run, scales, card, first } => {
                let mut inst = shape.instance(run, scales, card, first);
                let r = f(&mut inst);
                retire(run, scales, &inst);
                r
            }
        }
    }

    /// The player of the subtree's first decision (`Child::first_player`).
    pub fn first_player(&self) -> Option<usize> {
        match self {
            ChildMut::Built(Node::Action(a)) => Some(a.player),
            ChildMut::Built(_) => None,
            ChildMut::Shared { shape, .. } => match &shape.root {
                Node::Action(a) => Some(a.player),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::cards::parse_board;
    use crate::kernel::{CfrVariant, KernelOptions};
    use crate::range::Range;
    use crate::solver::BuildOptions;
    use crate::tree::{Node, TreeConfig};
    use crate::Game;

    /// A compact game on `board` (a turn or flop root), isomorphic or not, with both memory levers.
    fn game(board: &str, isomorphic: bool) -> Game {
        game_with(board, isomorphic, crate::tree::CompactLevers::ON)
    }

    fn game_with(board: &str, isomorphic: bool, levers: crate::tree::CompactLevers) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 300.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = if st == 2 { vec![50.0, 120.0] } else { vec![60.0] };
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        let oop = Range::parse("99-22,A9s-A2s,K9s-K7s,QJs,JTs,T9s,98s,87s,76s,A9o-A7o,KQo").unwrap();
        let ip = Range::parse("TT+,AJs+,KQs,QJs,JTs,T9s,AQo+,KQo,55,44").unwrap();
        crate::tree::build_compact_with(levers, || Game::with_options(cfg, [&oop, &ip], BuildOptions { compressed: false, isomorphic }).unwrap())
    }

    fn shared_deals(n: &Node) -> usize {
        match n {
            Node::Action(a) => a.children.iter().map(shared_deals).sum(),
            Node::Chance(c) if c.is_shared() => 1,
            Node::Chance(c) => c.children().iter().map(shared_deals).sum(),
            _ => 0,
        }
    }

    /// Every regret the game holds, in tree order: f32 rows' bits, and each 8-bit row's scale and codes (shared river
    /// subtrees read through their instances).
    fn state(g: &Game) -> Vec<u32> {
        fn go(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    // The regrets (a last-iterate game's answer; an install also writes sums beside them).
                    out.extend(a.regrets.iter().map(|x| x.to_bits()));
                    if let Some(pk) = a.packed.as_deref() {
                        out.push(pk.regret_scale.to_bits());
                        out.extend(pk.fp8_codes().into_iter().map(u32::from));
                    }
                    a.children.iter().for_each(|c| go(c, out));
                }
                Node::Chance(c) => c.children_iter().for_each(|(_, x)| x.with(|x| go(x, out))),
                _ => {}
            }
        }
        let mut out = vec![];
        go(&g.root, &mut out);
        out
    }

    /// Shared river subtrees give the bits of the same game with every card's subtree built (`unshare_rivers`): the
    /// walks see the same nodes and numbers in the same order. Turn and flop roots, an isomorphic flop, DCFR+ and a
    /// predictive variant (per-node predictions kept beside the tree), and the readers (fast and f64 exploitability,
    /// EVs). The shared build's metadata is smaller.
    #[test]
    fn shared_rivers_give_the_unshared_bits() {
        for (board, iso, variant, iters) in [
            ("Kh 7d 2c 5s", false, CfrVariant::DcfrPlus, 30),
            ("Kh 7d 2c 5s", false, CfrVariant::PcfrPlus, 12),
            ("Kh 7d 2c", false, CfrVariant::DcfrPlus, 6),
            ("Kh 7h 2c", true, CfrVariant::DcfrPlus, 6),
        ] {
            let (mut a, mut b) = (game(board, iso), game(board, iso));
            assert!(a.is_compact() && shared_deals(&a.root) > 0, "{board}: shared rivers");
            b.unshare_rivers();
            assert_eq!(shared_deals(&b.root), 0);
            assert!(b.is_compact());
            assert_eq!(state(&a), state(&b), "{board}: the same tree");
            let o = KernelOptions { variant, prune: None, last_iterate: true };
            a.set_kernel_options(o);
            b.set_kernel_options(o);
            for _ in 0..iters {
                a.iterate();
                b.iterate();
            }
            let (sa, sb) = (state(&a), state(&b));
            assert!(sa.iter().any(|&x| x != 0));
            assert!(sa == sb, "{board} {variant:?}: shared and unshared differ");
            assert_eq!(a.exploitability_fast().0.to_bits(), b.exploitability_fast().0.to_bits(), "{board}");
            assert_eq!(a.ev_fast().map(f64::to_bits), b.ev_fast().map(f64::to_bits), "{board}");
            assert_eq!(a.exploitability().0.to_bits(), b.exploitability().0.to_bits(), "{board}");
            assert_eq!(a.storage_bytes(), b.storage_bytes(), "{board}");
            println!("{board} {variant:?}: exploitability {:.4} (pot 100) after {iters}", a.exploitability_fast().0);
        }
    }

    /// A decision has one number, by which what is kept beside the tree is found (`by_decision.rs`): depth-first from 0, no two alike, the same whether its
    /// river is shared, was shared, or never was. A rule that predicts goes on with the same bits when rivers are built in the middle of a solve.
    #[test]
    fn a_decision_has_one_number_shared_or_not() {
        fn numbers(n: &Node, out: &mut Vec<u32>) {
            match n {
                Node::Action(a) => {
                    out.push(a.id);
                    a.children.iter().for_each(|c| numbers(c, out));
                }
                Node::Chance(c) => c.children_iter().for_each(|(_, child)| child.with(|child| numbers(child, out))),
                _ => {}
            }
        }
        let of = |g: &Game| {
            let mut out = vec![];
            numbers(&g.root, &mut out);
            assert_eq!(out.len(), crate::tree::decisions(&g.root));
            out
        };
        for (board, iso) in [("Kh 7d 2c 5s", false), ("Kh 7h 2c", true)] {
            let mut g = game(board, iso);
            assert!(shared_deals(&g.root) > 0);
            let shared = of(&g);
            assert!(shared.iter().enumerate().all(|(i, &id)| id == i as u32), "{board}: not depth-first from 0");
            assert!(shared == of(&game_with(board, iso, crate::tree::CompactLevers::OFF)), "{board}: another number in a tree that never shared");
            g.unshare_rivers();
            assert!(shared == of(&g), "{board}: another number once unshared");
        }
        for variant in [CfrVariant::PcfrPlus, CfrVariant::ApcfrPlus, CfrVariant::IregPrmPlus] {
            let (mut a, mut b) = (game("Kh 7d 2c 5s", false), game("Kh 7d 2c 5s", false));
            for g in [&mut a, &mut b] {
                g.set_kernel_options(KernelOptions { variant, prune: None, last_iterate: true });
            }
            for t in 0..9 {
                match t {
                    3 => b.unshare_along("r:0:c:c:Qs").unwrap(),
                    6 => b.unshare_rivers(),
                    _ => {}
                }
                a.iterate();
                b.iterate();
            }
            assert!(state(&a) == state(&b), "{variant:?}: unshared on the way, another solve");
        }
    }

    /// The count's `meta_bytes` of a shared build is its node arena (`Builder::build` asserts it), and less than an
    /// unshared compact build's; the rows are the same.
    #[test]
    fn shared_rivers_take_less_metadata() {
        for board in ["Kh 7d 2c 5s", "Kh 7d 2c"] {
            let g = game(board, false);
            let shared = crate::tree::Builder::new(&g.cfg, &g.t.hands).compact(true).levers(crate::tree::CompactLevers::ON).count();
            let unshared = crate::tree::Builder::new(&g.cfg, &g.t.hands).compact(true).levers(crate::tree::CompactLevers::ON).share_rivers(false).count();
            println!("{board}: node metadata shared {} B, unshared {} B", shared.meta_bytes, unshared.meta_bytes);
            assert!(shared.meta_bytes * 3 < unshared.meta_bytes, "{board}");
            assert_eq!((shared.river_words, shared.entries), (unshared.river_words, unshared.entries));
        }
    }

    /// A save of a shared game installs into a shared and into an unshared game with the same bits, and readers that
    /// need nodes (a path into a river deal) unshare only that deal.
    #[test]
    fn shared_rivers_save_install_and_unshare_along() {
        let mut g = game("Kh 7d 2c 5s", false);
        g.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        for _ in 0..15 {
            g.iterate();
        }
        let mut file = std::io::Cursor::new(Vec::new());
        crate::save::save(&g, "{}", &mut file, crate::save::Options::default()).unwrap();
        for unshared in [false, true] {
            let mut fresh = game("Kh 7d 2c 5s", false);
            fresh.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            if unshared {
                fresh.unshare_rivers();
            }
            file.set_position(0);
            crate::save::install(&mut fresh, &mut file).unwrap();
            let (x, y) = (state(&fresh), state(&g));
            let first = x.iter().zip(&y).position(|(a, b)| a != b);
            assert!(x == y, "installed (unshared {unshared}): {} vs {} numbers, first difference at {first:?}: {:?}", x.len(), y.len(), first.map(|i| (x[i], y[i], &y[i.saturating_sub(3)..i + 3])));
            assert_eq!(fresh.exploitability_fast().0.to_bits(), g.exploitability_fast().0.to_bits());
        }
        let deals = shared_deals(&g.root);
        let before = state(&g);
        let e = g.exploitability_fast().0;
        g.unshare_along("r:0:c:c:Qs").unwrap();
        assert_eq!(shared_deals(&g.root), deals - 1, "one deal unshared");
        assert!(crate::tree::find(&g.root, "r:0:c:c:Qs:c").is_ok());
        assert!(state(&g) == before);
        assert_eq!(g.exploitability_fast().0, e);
        // The unshared deal and the shared ones iterate on as before.
        let mut h = game("Kh 7d 2c 5s", false);
        h.set_kernel_options(KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true });
        for _ in 0..20 {
            h.iterate();
        }
        for _ in 0..5 {
            g.iterate();
        }
        assert!(state(&g) == state(&h));
    }

    /// Saves load across the memory levers (a solve picks them by its memory limit, so a file may be saved with
    /// them and loaded without, or the other way): a save of a game with both levers installs into a game without
    /// them with the same codes (the left-out hands' are 0 on both sides) and the same answer; a save of a game without
    /// them installs into one with both, keeping every reachable hand's codes (the answer the same within rounding of
    /// the blocked hands' values, which never reach a decision).
    #[test]
    fn saves_load_across_the_levers() {
        use crate::tree::CompactLevers;
        let o = KernelOptions { variant: CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        for (from, to) in [(CompactLevers::ON, CompactLevers::OFF), (CompactLevers::OFF, CompactLevers::ON)] {
            let mut g = game_with("Kh 7d 2c 5s", false, from);
            assert_eq!(g.compact_levers(), from);
            g.set_kernel_options(o);
            for _ in 0..15 {
                g.iterate();
            }
            let mut file = std::io::Cursor::new(Vec::new());
            crate::save::save(&g, "{}", &mut file, crate::save::Options::default()).unwrap();
            let mut fresh = game_with("Kh 7d 2c 5s", false, to);
            assert_eq!(fresh.compact_levers(), to);
            fresh.set_kernel_options(o);
            file.set_position(0);
            crate::save::install(&mut fresh, &mut file).unwrap();
            let (e, f) = (g.exploitability_fast().0, fresh.exploitability_fast().0);
            assert!((e - f).abs() <= 1e-6 * e.abs().max(1.0), "{from:?} -> {to:?}: exploitability {e} vs {f}");
            assert_eq!(g.ev_fast().map(|x| (x * 1e6).round()), fresh.ev_fast().map(|x| (x * 1e6).round()), "{from:?} -> {to:?}");
            if from == CompactLevers::ON {
                assert!(state(&fresh) == state(&g), "{from:?} -> {to:?}: the same codes");
            }
            // And it solves on from there.
            for _ in 0..3 {
                fresh.iterate();
            }
            assert!(fresh.exploitability_fast().0.is_finite());
        }
    }
}
