//! Badugi against bots, heads-up or at a table. The solvers are theta-draw's; nothing of them lives here.
//!
//! - [`session`]: one heads-up sitting, hand after hand. [`table`]: one at a table of two or more, against a trained strategy.
//!   [`sessions`]: those a program holds open.
//! - [`bot`]: how the bot picks its actions, and how ranges follow the line.
//! - [`review`]: what the human's decisions were worth.
//! - [`view`]: what to show.

mod bot;
mod error;
mod review;
mod session;
pub mod sessions;
mod table;
mod view;

pub use bot::{BotKind, Budget};
pub use error::PlayError;
pub use review::{JudgedBy, Reviewed};
pub use theta_grade::verdict::Verdict;
pub use session::HuPlay;
pub use sessions::Game;
pub use table::TablePlay;
pub use view::{HandView, PlayView};
