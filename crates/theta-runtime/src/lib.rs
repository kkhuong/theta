//! theta-runtime: the runtime foundation (layer 0, docs/ARCHITECTURE.md). Depends on no other theta crate.
//!
//! - [`tuning`]: speed knobs and the tuning file (`tuning.json`);
//! - [`resources`]: threads and the memory budget; [`sysinfo`]: cores, memory, CPU, GPU of this machine;
//! - [`interrupt`]: cancel tokens and phases of a running calculation; [`control`]: the cancel flag and
//!   progress function of the operation running on a thread;
//! - [`registry`]: the resource manager, every in-memory registry with its limits (memory budget, LRU,
//!   idle expiry);
//! - [`compat`]: HRC mode: the [`compat::Compat`] value engines take explicitly, and the process-wide mode (`THETA_COMPAT=hrc`) the edges turn into it;
//! - [`jmath`]: `exp`, `ln`, `pow` with Java's exact results (the same bits on every platform);
//! - [`amount`]: chips counted in whole millionths, for every tree;
//! - [`cache`]: theta's cache directory;
//! - [`environment`]: every `THETA_` variable, in one table, and the only place that reads them;
//! - [`files`]: files written whole and renamed into place, and names every system accepts (what Windows does differently);
//! - [`file_notes`]: what a `.theta` file says beside its game: full or strategies only, the machines, changes of method;
//! - [`stored`]: reading the parts of such a file, whoever made it;
//! - [`words`]: such a file's words read into the structs that know them, an error with the place in it where they do not fit;
//! - [`choice`]: settings that are one of a few words, as types;
//! - [`fault`]: what an error means to a person (code, field, plain sentence, fix), beside its text;
//! - [`gains`]: the largest gain of a solve, an error when it is not a finite number;
//! - [`rules`]: switches of the game's rules, shared by the engines;
//! - [`os`]: every call into the OS (memory, CPU time, stop signals); [`scoped`]: a borrowed callback lent to
//!   deeper calls on the same thread. The crate's only `unsafe` code is in these two (docs/ARCHITECTURE.md).
//! - [`tempdir`]: temporary folders removed on drop, also on a panic (`theta-test-*`; what every test uses).
//! - [`x86_level`]: which x86-64 level a build targets, and `select_build`, which starts the x86-64-v3 build next to a
//!   baseline one (on by default; `THETA_X86_LEVEL=baseline` turns it off; docs/PLATFORMS.md).

pub mod answers;
pub mod amount;
pub mod cache;
pub mod compat;
#[cfg(feature = "cubecl")]
pub mod cubecl_device;
#[cfg(feature = "cubecl")]
pub mod cubecl_memory;
pub mod control;
pub mod environment;
pub mod error;
pub mod file_notes;
pub mod files;
pub mod objects;
/// A failed GPU step never passes for one that ran: proof-of-work marks and injected failures (every GPU kernel;
/// moved from theta-postflop on 2026-12-22, shared with theta-preflop).
pub mod gpu_fault;
pub mod fault;
pub mod choice;
pub mod gains;
pub mod interrupt;
pub mod jmath;
/// Commits Metal command buffers and waits for them, status and error checked: the only place that does (feature `metal`).
#[cfg(all(feature = "metal", target_os = "macos"))]
pub mod metal_submit;
pub mod part_size;
pub mod programs;
/// Which poker game a file is of.
pub mod poker;
pub mod os;
pub mod registry;
pub mod resources;
pub mod rules;
pub mod scoped;
pub mod stored;
pub mod run_id;
pub mod sysinfo;
pub mod tempdir;
pub mod tuning;
pub mod tuning_plan;
pub mod unsaved;
pub mod warnings;
pub mod words;
pub mod device;
pub mod workers;
pub mod x86_level;
