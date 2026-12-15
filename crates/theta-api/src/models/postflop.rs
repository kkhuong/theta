//! Play as model on a postflop spot: the code lives beside the postflop engine
//! (`crate::postflop::model`, which reaches the open spots); this names it among the models.

pub(crate) use crate::postflop::model::{run, schema};
