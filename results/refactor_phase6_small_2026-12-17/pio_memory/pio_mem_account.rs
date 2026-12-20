//! Live heap bytes (requested sizes, counting allocator over the system allocator) after each UPI command of a
//! script: theta-pio's Pio state before and after refactor phase 3 (results/refactor_phase6_small_2026-12-17).
//!   pio_mem_account SCRIPT
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::Relaxed};

struct Counting;
static LIVE: AtomicIsize = AtomicIsize::new(0);
static PEAK: AtomicIsize = AtomicIsize::new(0);
static BLOCKS: AtomicIsize = AtomicIsize::new(0);
static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = System.alloc(l);
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size() as isize, Relaxed) + l.size() as isize;
            PEAK.fetch_max(now, Relaxed);
            BLOCKS.fetch_add(1, Relaxed);
            ALLOCS.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l);
        LIVE.fetch_sub(l.size() as isize, Relaxed);
        BLOCKS.fetch_sub(1, Relaxed);
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = System.alloc_zeroed(l);
        if !p.is_null() {
            let now = LIVE.fetch_add(l.size() as isize, Relaxed) + l.size() as isize;
            PEAK.fetch_max(now, Relaxed);
            BLOCKS.fetch_add(1, Relaxed);
            ALLOCS.fetch_add(1, Relaxed);
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = System.realloc(p, l, n);
        if !q.is_null() {
            let now = LIVE.fetch_add(n as isize - l.size() as isize, Relaxed) + n as isize - l.size() as isize;
            PEAK.fetch_max(now, Relaxed);
            ALLOCS.fetch_add(1, Relaxed);
        }
        q
    }
}

#[global_allocator]
static A: Counting = Counting;

fn main() {
    let script = std::fs::read_to_string(std::env::args().nth(1).expect("script")).unwrap();
    let mut s = theta_pio::Session::new();
    println!("command\tlive_bytes\tlive_blocks\tpeak_bytes\tallocations");
    for line in script.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let word = t.split_whitespace().next().unwrap();
        let _ = s.execute(t);
                if word == "build_tree" {
            fn count(n: &theta_pio::theta_postflop::tree::Node, c: &mut [usize; 3]) {
                use theta_pio::theta_postflop::tree::Node;
                match n {
                    Node::Action(a) => {
                        c[0] += 1;
                        a.children.iter().for_each(|x| count(x, c));
                    }
                    Node::Chance(ch) => {
                        c[1] += 1;
                        ch.children.iter().for_each(|x| count(x, c));
                    }
                    _ => c[2] += 1,
                }
            }
            let c = s.with_game(|g| {
                let mut c = [0; 3];
                count(&g.root, &mut c);
                c
            });
            eprintln!("tree: decisions, chance, terminals = {c:?}");
        }
        if ["build_tree", "wait_for_solver", "calc_results", "estimate_tree"].contains(&word) {
            println!("{word}\t{}\t{}\t{}\t{}", LIVE.load(Relaxed), BLOCKS.load(Relaxed), PEAK.load(Relaxed), ALLOCS.load(Relaxed));
        }
    }
}
