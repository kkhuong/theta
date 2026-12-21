//! Which Metal kernel runs a `device: "gpu"` solve (feature `gpu`, macOS; merged 2026-12-19,
//! results/gpu_subtree_2026-12-18/merge).
//!
//! Two kernels with the same interface (start from the game's regrets and sums, `iterate`, `sync_strategy_sums`,
//! `finish`):
//! - the **breadth-first** kernel (`gpu::GpuSolver`): one dispatch per tree level, prefix-sum showdowns (`term_ps`)
//!   since 2026-12-20 (results/gtopen_port_2026-12-20). The default wherever it measured faster (`subtree_slower`):
//!   ranges under `MIN_SUBTREE_HANDS` hands, flop trees, and since 2026-12-20 rivers and turns in every storage
//!   (results/gpu_speed_2026-12-20), and what the subtree kernel does not support yet (exact bunching).
//! - the **subtree-major** kernel (`gpu_subtree::SubtreeSolver`): a depth-first walk per threadgroup, about 16x less
//!   GPU working memory (results/gpu_subtree_2026-12-18). It runs where the breadth-first kernel's working rows
//!   (`breadth_first_bytes`) would not fit half the available memory, saying so in `GpuRun::note`.
//!
//! Neither runs locks, 16-bit storage, separable or marginal bunching or the trust-the-read game; those solve on the
//! CPU (the caller's choice, with the reason both kernels gave). `GpuRun::kernel` and `GpuRun::note` say which kernel
//! ran and why. The routing is host-side only.
//!
//! Without Metal (Linux, Windows; feature `gpu-wgpu`, 2026-12-19, results/gpu_xplat_2026-12-19) the run is the same
//! subtree kernel through wgpu (`gpu_wgpu::WgpuSolver`, `Kernel::Wgpu`, Vulkan / DX12), with no GPU fallback: what it
//! refuses solves on the CPU with its reason. A build with both features on macOS uses Metal. The run's steps return
//! the device's error (a lost device, a driver's watchdog), which the Metal kernels never give.

#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu::GpuSolver;
#[cfg(all(feature = "gpu", target_os = "macos"))]
use crate::gpu_subtree::SubtreeSolver;
#[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
use crate::gpu_wgpu::WgpuSolver;
use crate::Game;

/// Below this many hands (the larger range) the breadth-first kernel is faster: a 32-thread threadgroup of the
/// subtree kernel scans the 52 card segments one by one (river_polar, ~10 hands: 0.126 vs 0.055 ms per iteration).
/// River_srp (416 hands) is 2.07x the other way; nothing was measured in between, so the bound is the first
/// threadgroup size above one simdgroup's worth of hands (64), as the gate's README proposed.
pub const MIN_SUBTREE_HANDS: usize = 64;

/// The kernel a `GpuRun` uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kernel {
    /// `gpu_subtree::SubtreeSolver`.
    Subtree,
    /// `gpu::GpuSolver`.
    BreadthFirst,
    /// `gpu_wgpu::WgpuSolver` (Linux, Windows).
    Wgpu,
}

impl Kernel {
    /// The name in answers (`run.gpu_kernel`): "subtree" or "breadth_first".
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Subtree => "subtree",
            Kernel::BreadthFirst => "breadth_first",
            Kernel::Wgpu => "wgpu",
        }
    }
}

enum Inner {
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    Subtree(Box<SubtreeSolver>),
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    BreadthFirst(Box<GpuSolver>),
    #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
    Wgpu(Box<WgpuSolver>),
}

/// One call on whichever kernel runs: `each!(inner, s => expr)`.
macro_rules! each {
    ($inner:expr, $s:ident => $e:expr) => {
        match $inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree($s) => $e,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst($s) => $e,
            #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
            Inner::Wgpu($s) => $e,
        }
    };
}

/// A solve on the GPU with the kernel `start` chose.
pub struct GpuRun {
    inner: Inner,
    note: Option<String>,
}

/// Why the subtree kernel cannot run `game` (16-bit storage, bunching, locks), checked without building anything (its
/// `new` may still refuse later, for a tree whose threadgroup would not fit).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_unsupported(game: &Game) -> Option<String> {
    if game.is_compressed() {
        Some("16-bit storage is not on the subtree kernel".into())
    } else if game.bunching().is_some() {
        Some("bunching is not on the subtree kernel yet".into())
    } else if !game.strategy_locks().is_empty() || game.trust().is_some() {
        Some("locks are not on the subtree kernel".into())
    } else {
        None
    }
}

/// Where the breadth-first kernel measured faster than the subtree kernel alone: ranges under `MIN_SUBTREE_HANDS`
/// hands, flop trees (the serial top walk; the CPU+GPU split walks the top tree on the CPU, so this does not apply
/// to it), and since its prefix-sum showdowns (`term_ps`, results/gtopen_port_2026-12-20) rivers and turns too
/// (results/gpu_speed_2026-12-20). The memory check comes on top (`GpuRun::start`): where the breadth-first kernel's
/// working rows would not fit, the subtree kernel runs anyway.
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_slower(game: &Game) -> Option<String> {
    let maxh = game.t.hands[0].len().max(game.t.hands[1].len());
    if maxh < MIN_SUBTREE_HANDS {
        Some(format!("{maxh} hands: under {MIN_SUBTREE_HANDS} the breadth-first kernel is faster"))
    } else if game.cfg.board.len() < 4 {
        Some("a flop tree: the breadth-first kernel is faster (the subtree kernel walks its top tree in one threadgroup)".into())
    } else {
        let street = if game.cfg.board.len() == 4 { "turn" } else { "river" };
        Some(format!("a {street} tree: the breadth-first kernel with prefix-sum showdowns is faster"))
    }
}

/// Why `device: "gpu"` does not take the subtree kernel for `game`: `subtree_unsupported`, else `subtree_slower`
/// (before the memory check of `GpuRun::start`).
#[cfg(all(feature = "gpu", target_os = "macos"))]
pub fn subtree_refusal(game: &Game) -> Option<String> {
    subtree_unsupported(game).or_else(|| subtree_slower(game))
}

/// Bytes the breadth-first kernel would hold beyond the game's own rows (an upper bound of `GpuSolver::bytes`, from
/// the tree as built, without building anything): the current strategy and, where the arenas cannot be lent, copies
/// of the regrets and sums (at most 12 bytes per entry, the 8-bit rows' too), a value
/// row of the larger range and a reach row of both ranges per node (it keeps one per decision, chance node and
/// showdown), the node tables, and the prefix-sum showdowns' layouts. The subtree kernel needs about a sixteenth
/// (results/gpu_subtree_2026-12-18), so this decides where only the subtree kernel fits.
pub fn breadth_first_bytes(game: &Game) -> u64 {
    use crate::tree::Node;
    // (nodes, entries, showdowns) under `n`.
    fn walk(n: &Node, hands: [u64; 2], c: &mut [u64; 3]) {
        c[0] += 1;
        match n {
            Node::Action(a) => {
                c[1] += a.actions.len() as u64 * hands[a.player];
                a.children.iter().for_each(|x| walk(x, hands, c));
            }
            Node::Chance(ch) => match ch.shape() {
                // Shared river subtrees: every card's is the shape (the GPU builds them for good).
                Some(shape) => {
                    let mut one = [0; 3];
                    walk(shape, hands, &mut one);
                    let k = ch.cards.len() as u64;
                    (0..3).for_each(|i| c[i] += one[i] * k);
                }
                None => ch.built_children().iter().for_each(|x| walk(x, hands, c)),
            },
            Node::Showdown { .. } => c[2] += 1,
            Node::Fold { .. } => {}
        }
    }
    let hands = [game.t.hands[0].len() as u64, game.t.hands[1].len() as u64];
    let maxh = hands[0].max(hands[1]);
    let mut c = [0u64; 3];
    walk(&game.root, hands, &mut c);
    let [nodes, entries, showdowns] = c;
    let rivers: u64 = match game.cfg.board.len() {
        5 => 1,
        4 => 48,
        _ => 49 * 48 / 2,
    };
    let layouts = 1 + showdowns.min(rivers);
    12 * entries + nodes * (4 * maxh + 4 * (hands[0] + hands[1]) + 64) + layouts * (28 * (hands[0] + hands[1]) + 448)
}

/// Whether the breadth-first kernel's working rows fit `budget` bytes (None: no limit known).
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn breadth_first_fits(game: &Game, budget: Option<u64>) -> Result<(), String> {
    let Some(budget) = budget else { return Ok(()) };
    let need = breadth_first_bytes(game);
    if need <= budget {
        Ok(())
    } else {
        Err(format!("the breadth-first kernel would need about {} MB of working rows, over {} MB", need / 1_000_000, budget / 1_000_000))
    }
}

/// The memory `GpuRun::start` lets the breadth-first kernel's working rows take: half of what is available now.
#[cfg(all(feature = "gpu", target_os = "macos"))]
fn default_budget() -> Option<u64> {
    theta_runtime::sysinfo::available_memory().map(|a| a / 2)
}

impl GpuRun {
    /// Whether this machine has a GPU for the run (a Metal device; with `gpu-wgpu` only, a wgpu adapter).
    pub fn available() -> bool {
        #[cfg(all(feature = "gpu", target_os = "macos"))]
        return SubtreeSolver::available();
        #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
        return WgpuSolver::available();
    }

    /// Puts `game` on the GPU: the faster kernel that accepts it. The breadth-first one where it measured faster
    /// (`subtree_slower`) and its working rows fit half the available memory, or where the subtree kernel does not
    /// take the game; else the subtree kernel. An error (none accepts it) gives the reasons; the game is then as the
    /// last kernel's `new` leaves it on a refusal.
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn start(game: &mut Game) -> Result<GpuRun, String> {
        Self::start_with_budget(game, default_budget())
    }

    /// `start` with `budget` bytes for the breadth-first kernel's working rows (None: no limit).
    #[cfg(all(feature = "gpu", target_os = "macos"))]
    pub fn start_with_budget(game: &mut Game, budget: Option<u64>) -> Result<GpuRun, String> {
        let (refusal, mut note) = match subtree_unsupported(game) {
            Some(why) => (Some(why), None),
            None => match subtree_slower(game) {
                Some(slower) => match breadth_first_fits(game, budget) {
                    Ok(()) => (Some(slower), None),
                    // Only the subtree kernel fits: it runs, saying why.
                    Err(e) => (None, Some(format!("subtree GPU kernel: {e}"))),
                },
                None => (None, None),
            },
        };
        let why = match refusal.clone() {
            None => match SubtreeSolver::new(game) {
                Ok(s) => return Ok(GpuRun { inner: Inner::Subtree(Box::new(s)), note: note.take() }),
                Err(e) => e,
            },
            Some(why) => why,
        };
        match GpuSolver::new(game) {
            Ok(s) => Ok(GpuRun { inner: Inner::BreadthFirst(Box::new(s)), note: Some(format!("breadth-first GPU kernel: {why}")) }),
            Err(e) => {
                // Preferred for speed but refused: the subtree kernel, when it takes the game and was not tried yet.
                if refusal.is_some() && subtree_unsupported(game).is_none() {
                    if let Ok(s) = SubtreeSolver::new(game) {
                        return Ok(GpuRun { inner: Inner::Subtree(Box::new(s)), note: Some(format!("subtree GPU kernel: the breadth-first kernel refused: {e}")) });
                    }
                }
                Err(if e == why { e } else { format!("{e} (subtree kernel: {why})") })
            }
        }
    }

    /// Puts `game` on the GPU through wgpu (no breadth-first fallback off macOS).
    #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
    pub fn start(game: &mut Game) -> Result<GpuRun, String> {
        let s = WgpuSolver::new(game)?;
        let note = format!("wgpu kernel on {} ({:?})", s.adapter().name, s.adapter().backend);
        Ok(GpuRun { inner: Inner::Wgpu(Box::new(s)), note: Some(note) })
    }

    /// The kernel that runs.
    pub fn kernel(&self) -> Kernel {
        match self.inner {
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::Subtree(_) => Kernel::Subtree,
            #[cfg(all(feature = "gpu", target_os = "macos"))]
            Inner::BreadthFirst(_) => Kernel::BreadthFirst,
            #[cfg(all(feature = "gpu-wgpu", not(all(feature = "gpu", target_os = "macos"))))]
            Inner::Wgpu(_) => Kernel::Wgpu,
        }
    }

    /// Why the breadth-first kernel runs, why the subtree kernel runs where the breadth-first one is faster (memory),
    /// or which adapter the wgpu kernel uses (None on the Metal subtree kernel otherwise).
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// `count` iterations.
    pub fn iterate(&mut self, count: u32) -> Result<(), String> {
        each!(&mut self.inner, s => wrap(s.iterate(count)))
    }

    /// The strategy sums (last-iterate mode: what stands in for them) into the game, for its readers.
    pub fn sync_strategy_sums(&self, game: &mut Game) -> Result<(), String> {
        each!(&self.inner, s => wrap(s.sync_strategy_sums(game)))
    }

    /// The regrets and sums into the game (it can then iterate on the CPU, be locked or saved).
    pub fn write_back(&self, game: &mut Game) -> Result<(), String> {
        each!(&self.inner, s => wrap(s.write_back(game)))
    }

    /// The end of the run: `write_back` and the iteration count into the game.
    pub fn finish(self, game: &mut Game) -> Result<(), String> {
        each!(self.inner, s => wrap(s.finish(game)))
    }

    /// Bytes held on the GPU beyond the game's own storage (wgpu: its copies of the rows included).
    pub fn bytes(&self) -> usize {
        each!(&self.inner, s => s.bytes())
    }

    /// Whether the GPU's buffers wrap the game's own arenas (no copies).
    pub fn is_shared(&self) -> bool {
        each!(&self.inner, s => s.is_shared())
    }

    /// Whether the run is DCFR+ last iterate without strategy sums.
    pub fn is_last_iterate(&self) -> bool {
        each!(&self.inner, s => s.is_last_iterate())
    }
}

/// A step's result as `Result`: the Metal kernels' steps return `()`, the wgpu kernel's the device's error.
trait Step {
    fn into_result(self) -> Result<(), String>;
}
impl Step for () {
    fn into_result(self) -> Result<(), String> {
        Ok(())
    }
}
impl Step for Result<(), String> {
    fn into_result(self) -> Result<(), String> {
        self
    }
}
fn wrap(x: impl Step) -> Result<(), String> {
    x.into_result()
}

#[cfg(all(test, feature = "gpu", target_os = "macos"))]
mod tests {
    use super::*;
    use crate::bunching::{Bunching, BunchingMethod};
    use crate::cards::parse_board;
    use crate::range::Range;
    use crate::tree::TreeConfig;

    const OOP: &str = "AA,KK,QQ,77,22,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s,K7s,Q7s";
    const IP: &str = "AA,KK,JJ,TT,77,AK,AQ,AJ,KQ,KJ,KT,QJ,JT,T9s,98s,87s,A4s,K9s";

    fn game(board: &str, oop: &str, ip: &str) -> Game {
        let mut cfg = TreeConfig { board: parse_board(board).unwrap(), pot: 100.0, eff_stack: 150.0, cap: 2, ..Default::default() };
        for p in 0..2 {
            for st in 0..3 {
                cfg.sizes[p][st].bet = vec![50.0];
                cfg.sizes[p][st].raise = vec![100.0];
                cfg.sizes[p][st].allin = true;
            }
        }
        Game::new(cfg, [&Range::parse(oop).unwrap(), &Range::parse(ip).unwrap()]).unwrap()
    }

    /// The routing rules: the breadth-first kernel where it measured faster (rivers, turns, flops, small ranges) and
    /// its working rows fit, else the subtree kernel saying why; the breadth-first one for exact bunching (with the
    /// reason); an error with both reasons when neither accepts the game. Both kernels' answers agree with the CPU.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn routes_to_the_faster_kernel_and_falls_back_with_the_reason() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let board = "Ks 7d 2c 5h 9s";
        let mut cpu = game(board, OOP, IP);
        for _ in 0..60 {
            cpu.iterate();
        }
        let ec = cpu.exploitability_fast().0;
        // Wide enough ranges, plain chip EV: the breadth-first kernel (faster on rivers and turns since its prefix-sum
        // showdowns), saying why; with no memory for its working rows, the subtree kernel, saying why.
        for (budget, kernel, says) in [(None, Kernel::BreadthFirst, "river tree"), (Some(0), Kernel::Subtree, "working rows")] {
            let mut g = game(board, OOP, IP);
            assert!(g.t.hands[0].len().min(g.t.hands[1].len()) >= MIN_SUBTREE_HANDS);
            let mut run = GpuRun::start_with_budget(&mut g, budget).unwrap();
            assert_eq!(run.kernel(), kernel);
            assert!(run.note().is_some_and(|n| n.contains(says)), "{:?}", run.note());
            run.iterate(60).unwrap();
            run.finish(&mut g).unwrap();
            let eg = g.exploitability_fast().0;
            assert!((ec - eg).abs() <= 1e-3 * ec.abs().max(1e-3), "{kernel:?}: exploitability CPU {ec} vs GPU {eg}");
        }
        // A budget the working rows fit: the breadth-first kernel.
        let mut g = game(board, OOP, IP);
        let need = breadth_first_bytes(&g);
        assert_eq!(GpuRun::start_with_budget(&mut g, Some(need)).unwrap().kernel(), Kernel::BreadthFirst);
        let mut g = game(board, OOP, IP);
        assert_eq!(GpuRun::start_with_budget(&mut g, Some(need - 1)).unwrap().kernel(), Kernel::Subtree);

        // A turn: the breadth-first kernel.
        let mut g = game("Ks 7d 2c 5h", OOP, IP);
        let run = GpuRun::start_with_budget(&mut g, None).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("turn tree")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // A small range: breadth-first, saying why.
        let mut g = game("Kc Qd 7h 4s 2c", "KK,65s", "QQ");
        let run = GpuRun::start(&mut g).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("under 64")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Exact bunching: breadth-first, whatever the budget (the subtree kernel does not take it).
        let folds: Vec<Range> = ["22+,A2s+,K9s+,QTs+,JTs,ATo+,KJo+"].iter().map(|r| Range::parse(r).unwrap()).collect();
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Exact).unwrap()).unwrap();
        let run = GpuRun::start_with_budget(&mut g, Some(0)).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("bunching")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // Neither: separable bunching, both reasons.
        let mut g = game(board, OOP, IP);
        g.set_bunching(&Bunching::new(&folds, &parse_board(board).unwrap(), BunchingMethod::Separable).unwrap()).unwrap();
        let e = GpuRun::start(&mut g).err().unwrap();
        assert!(e.contains("exact bunching only") && e.contains("subtree kernel"), "{e}");

        // A flop tree: breadth-first (measured faster), saying why.
        let mut g = game("Ks 7d 2c", "AA,KK,QQ,AK,AQ,KQ,KJ,QJ,JT,T9s,98s,A5s,76s,65s", "AA,KK,JJ,AK,AJ,KQ,KT,QJ,JT,T9s,87s,A4s,K9s,54s");
        assert!(subtree_unsupported(&g).is_none());
        let run = GpuRun::start_with_budget(&mut g, None).unwrap();
        assert_eq!(run.kernel(), Kernel::BreadthFirst);
        assert!(run.note().is_some_and(|n| n.contains("flop")), "{:?}", run.note());
        run.finish(&mut g).unwrap();

        // The compact storage (8-bit river rows): breadth-first, or the subtree kernel when only it fits.
        for (budget, kernel) in [(None, Kernel::BreadthFirst), (Some(0), Kernel::Subtree)] {
            let mut g = crate::tree::build_compact(|| game(board, OOP, IP));
            g.set_kernel_options(crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true });
            let run = GpuRun::start_with_budget(&mut g, budget).unwrap();
            assert_eq!(run.kernel(), kernel);
            run.finish(&mut g).unwrap();
        }
    }

    /// `breadth_first_bytes` (counted before the run, from the tree as built) bounds what the breadth-first kernel holds
    /// (`GpuSolver::bytes`), and not by much: f32, low_memory and compact, river and turn, the full and the
    /// suit-isomorphic tree.
    #[test]
    #[cfg_attr(miri, ignore = "Metal")]
    fn breadth_first_bytes_bound_the_kernel() {
        if !GpuRun::available() {
            eprintln!("no Metal device: skipped");
            return;
        }
        let li = crate::kernel::KernelOptions { variant: crate::kernel::CfrVariant::DcfrPlus, prune: None, last_iterate: true };
        let iso = |board: &str| {
            let mut cfg = game(board, OOP, IP).cfg.clone();
            cfg.board = parse_board(board).unwrap();
            Game::with_options(cfg, [&Range::parse(OOP).unwrap(), &Range::parse(IP).unwrap()], crate::solver::BuildOptions { compressed: false, isomorphic: true }).unwrap()
        };
        for board in ["Ks 7d 2c 5h 9s", "Ks 7d 2c 5h", "Kh 9h 5d 2d"] {
            let games: Vec<(&str, Game)> = vec![
                ("f32", game(board, OOP, IP)),
                ("iso", iso(board)),
                ("low_memory", {
                    let mut g = crate::tree::build_without_sums(|| game(board, OOP, IP));
                    g.set_kernel_options(li);
                    g
                }),
                ("compact", {
                    let mut g = crate::tree::build_compact(|| game(board, OOP, IP));
                    g.set_kernel_options(li);
                    g
                }),
            ];
            for (what, mut g) in games {
                let want = breadth_first_bytes(&g);
                let s = GpuSolver::new(&mut g).unwrap();
                let got = s.bytes() as u64;
                assert!(want >= got && want <= 3 * got, "{board} {what}: estimate {want} vs held {got}");
                s.finish(&mut g);
            }
        }
    }
}
