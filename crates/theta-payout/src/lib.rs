//! theta-payout: the payout foundation (layer 0, docs/ARCHITECTURE.md). Depends only on theta-runtime.
//!
//! - [`equity`]: chip EV and chip units (stacks in hundredths of a chip), Malmuth-Harville ICM by place
//!   ([`equity::icm_by_place`], [`equity::icm`], the batched [`equity::icm_many`]), payouts of players busting in
//!   a hand and the next hand's seating;
//! - [`mtt`] (HRC's MTT ICM), [`mtt_de`] (DE-ICM, any field size), [`mttstacks`] (the stacks of the field), with
//!   [`quad`] (the integrator and normal distribution they use);
//! - [`bounty`]: knockout and progressive knockout bounties, mystery bounties;
//! - [`satellite`]: satellite seats (regular and milestone);
//! - [`evunits`]: ICM EV units (GTO Wizard's CSTE, CSTE % of pot, TEQ) from a $EV;
//! - [`pot`]: what a pot is worth to a player;
//! - [`ladder`]: payout ladders: the standard ladder of a field, and one given by place.

// The modules were written inside theta-preflop and name these as `crate::...`.
use theta_runtime::{jmath, resources, tuning};


theta_runtime::as_text!(evunits::UnitsError, icm_error::IcmError, ladder::LadderError, mttstacks::StacksError);

pub mod bounty;
pub mod equity;
pub mod evunits;
pub mod icm_error;
pub mod ladder;
pub mod mtt;
pub mod mtt_de;
pub mod mttstacks;
pub mod pot;
pub mod quad;
pub mod satellite;
