//! Heads-up badugi against a bot. The solvers are theta-draw's; nothing of them lives here.
//!
//! - [`session`]: one sitting, hand after hand. [`sessions`]: those a program holds open.
//! - [`bot`]: how the bot picks its actions, and how ranges follow the line.
//! - [`review`]: what the human's decisions were worth.
//! - [`view`]: what to show.

mod bot;
mod error;
mod review;
mod session;
pub mod sessions;
mod view;

pub use bot::{BotKind, Budget};
pub use error::PlayError;
pub use review::{JudgedBy, Reviewed, Verdict};
pub use session::HuPlay;
pub use view::{HandView, PlayView};
