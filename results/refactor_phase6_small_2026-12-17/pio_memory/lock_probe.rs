use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
struct C;
static N: AtomicUsize = AtomicUsize::new(0);
static B: AtomicUsize = AtomicUsize::new(0);
unsafe impl GlobalAlloc for C {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { N.fetch_add(1, Relaxed); B.fetch_add(l.size(), Relaxed); System.alloc(l) }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { System.dealloc(p, l) }
}
#[global_allocator]
static A: C = C;
fn main() {
    let v: Vec<std::sync::RwLock<Option<Box<u64>>>> = (0..1000).map(|_| std::sync::RwLock::new(None)).collect();
    let (n0, b0) = (N.load(Relaxed), B.load(Relaxed));
    for m in &v { drop(m.write().unwrap()); }
    let (n1, b1) = (N.load(Relaxed), B.load(Relaxed));
    println!("size_of Mutex<Option<Box<u64>>> = {}; locking 1000 fresh mutexes allocated {} blocks, {} bytes", std::mem::size_of::<std::sync::RwLock<Option<Box<u64>>>>(), n1 - n0, b1 - b0);
}
