//! Heads-up badugi against a bot. The solvers are theta-draw's; nothing of them lives here.
//!
//! - [`session`]: one sitting, hand after hand.
//! - [`bot`]: how the bot picks its actions, and how ranges follow the line.
//! - [`review`]: what the human's decisions were worth.
//! - [`view`]: what to show.

mod bot;
mod review;
mod session;
mod view;

pub use bot::Budget;
pub use review::Reviewed;
pub use session::HuPlay;
pub use view::{HandView, PlayView};
